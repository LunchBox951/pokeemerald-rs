//! Caller-owned script bytecode execution.
//!
//! [`ScriptContext`] owns a script cursor, return stack, scratch registers,
//! comparison result, and dispatch mode. Commands and native steps receive a
//! mutable host alongside that state instead of accessing a global world.
//!
//! Command tables and script bytes have independent lifetimes. The
//! higher-ranked [`Command`] and [`NativeStep`] pointers let a long-lived table
//! execute short-lived script data.

use std::fmt;

pub mod commands;
pub mod specials;
pub mod std_script;

const CALL_STACK_SLOTS: usize = 20;
const MAX_CALL_DEPTH: usize = CALL_STACK_SLOTS - 1;
const DATA_REGISTER_COUNT: usize = 4;

/// A bytecode command that returns whether execution should yield.
///
/// Commands may read operands and mutate both the context and caller-owned
/// host. Elided lifetimes keep the command table independent of script data.
pub type Command<H> = fn(&mut ScriptContext<'_, '_, H>, &mut H) -> bool;

/// A step function that reports whether bytecode is ready to resume.
///
/// [`setup_native`](ScriptContext::setup_native) resumes on the next
/// [`run`](ScriptContext::run) call; [`setup_gate`](ScriptContext::setup_gate)
/// resumes within the same call. See each method for which applies.
pub type NativeStep<H> = fn(&mut ScriptContext<'_, '_, H>, &mut H) -> bool;

/// Failures from script stack, dispatch, target, and operand operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptError {
    /// The return stack is at its Emerald-compatible effective limit.
    StackOverflow,
    /// The return stack is empty.
    StackUnderflow,
    /// The opcode has no command-table entry.
    OpcodeOutOfRange(u8),
    /// No script is loaded, or the byte offset is outside it.
    InvalidJumpTarget(u32),
    /// The cursor does not contain a complete operand.
    UnexpectedEnd,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StackOverflow => {
                write!(f, "script call stack is full (max depth {MAX_CALL_DEPTH})")
            }
            Self::StackUnderflow => write!(f, "script call stack is empty"),
            Self::OpcodeOutOfRange(op) => {
                write!(f, "opcode {op:#04x} has no command table entry")
            }
            Self::InvalidJumpTarget(offset) => {
                write!(f, "jump-target offset {offset:#010x} is out of range")
            }
            Self::UnexpectedEnd => write!(f, "script cursor ran out of bytes"),
        }
    }
}

impl std::error::Error for ScriptError {}

#[derive(Debug)]
enum Mode<H> {
    Stopped,
    /// Held while a native or gate step runs, so `run` can tell whether the step
    /// replaced the mode through the context it was handed.
    InStep,
    Bytecode,
    Native(NativeStep<H>),
    Gate(NativeStep<H>),
}

/// Execution state for one script.
///
/// `'commands` and `'script` are independent. `H` is caller-owned state passed
/// to each command and native step.
#[derive(Debug)]
pub struct ScriptContext<'commands, 'script, H> {
    commands: &'commands [Command<H>],
    mode: Mode<H>,
    comparison_result: u8,
    cursor: Option<&'script [u8]>,
    script_base: Option<&'script [u8]>,
    return_stack: [&'script [u8]; CALL_STACK_SLOTS],
    return_stack_depth: usize,
    data_registers: [u32; DATA_REGISTER_COUNT],
}

impl<'commands, 'script, H> ScriptContext<'commands, 'script, H> {
    /// Creates a stopped context with no loaded script.
    #[must_use]
    pub const fn new(commands: &'commands [Command<H>]) -> Self {
        Self {
            commands,
            mode: Mode::Stopped,
            comparison_result: 0,
            cursor: None,
            script_base: None,
            return_stack: [&[]; CALL_STACK_SLOTS],
            return_stack_depth: 0,
            data_registers: [0; DATA_REGISTER_COUNT],
        }
    }

    /// Loads a script, resets its offset base, and enters bytecode mode.
    pub fn setup_bytecode(&mut self, script: &'script [u8]) {
        self.cursor = Some(script);
        self.script_base = Some(script);
        self.mode = Mode::Bytecode;
    }

    /// Enters native mode and runs `step` on the next [`run`](Self::run) call.
    pub fn setup_native(&mut self, step: NativeStep<H>) {
        self.mode = Mode::Native(step);
    }

    /// Parks bytecode dispatch behind a scheduler gate polled by `step`; a ready gate
    /// resumes dispatch within the same [`run`](Self::run) call, since `CONTEXT_WAITING`
    /// only short-circuits `ScriptContext_RunScript` (`pokeemerald/src/script.c`).
    pub fn setup_gate(&mut self, step: NativeStep<H>) {
        self.mode = Mode::Gate(step);
    }

    /// Stops execution and clears the cursor.
    pub fn stop(&mut self) {
        self.mode = Mode::Stopped;
        self.cursor = None;
    }

    /// Returns whether execution has stopped.
    #[must_use]
    pub const fn is_stopped(&self) -> bool {
        matches!(self.mode, Mode::Stopped)
    }

    /// Returns the current return-stack depth.
    #[must_use]
    pub const fn stack_depth(&self) -> usize {
        self.return_stack_depth
    }

    /// Returns the unread script suffix, or `None` when no script is loaded.
    #[must_use]
    pub const fn cursor(&self) -> Option<&'script [u8]> {
        self.cursor
    }

    /// Returns the command scratch registers.
    #[must_use]
    pub const fn data(&self) -> [u32; DATA_REGISTER_COUNT] {
        self.data_registers
    }

    /// Returns mutable access to the command scratch registers.
    pub fn data_mut(&mut self) -> &mut [u32; DATA_REGISTER_COUNT] {
        &mut self.data_registers
    }

    /// Returns the comparison result used by conditional commands.
    #[must_use]
    pub const fn comparison_result(&self) -> u8 {
        self.comparison_result
    }

    /// Sets the comparison result used by conditional commands.
    pub fn set_comparison_result(&mut self, value: u8) {
        self.comparison_result = value;
    }

    /// Returns the command registered for `opcode`.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::OpcodeOutOfRange`] when the command table has no
    /// matching entry.
    pub fn lookup_command(&self, opcode: u8) -> Result<Command<H>, ScriptError> {
        self.commands
            .get(usize::from(opcode))
            .copied()
            .ok_or(ScriptError::OpcodeOutOfRange(opcode))
    }

    /// Pushes a return address.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::StackOverflow`] at Emerald's effective maximum
    /// depth. `ScriptPush` in `pokeemerald/src/script.c` rejects the next push
    /// before filling `ScriptContext::stack[20]` from `include/script.h`.
    pub fn push(&mut self, return_address: &'script [u8]) -> Result<(), ScriptError> {
        if self.return_stack_depth >= MAX_CALL_DEPTH {
            return Err(ScriptError::StackOverflow);
        }
        self.return_stack[self.return_stack_depth] = return_address;
        self.return_stack_depth += 1;
        Ok(())
    }

    /// Pops the most recently pushed return address.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::StackUnderflow`] when the stack is empty.
    pub fn pop(&mut self) -> Result<&'script [u8], ScriptError> {
        if self.return_stack_depth == 0 {
            return Err(ScriptError::StackUnderflow);
        }
        self.return_stack_depth -= 1;
        Ok(self.return_stack[self.return_stack_depth])
    }

    /// Moves the cursor to `target` without changing the return stack.
    pub fn jump(&mut self, target: &'script [u8]) {
        self.cursor = Some(target);
    }

    /// Pushes the current cursor and moves it to `target`.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::StackOverflow`] without moving the cursor when
    /// the return stack is full.
    pub fn call(&mut self, target: &'script [u8]) -> Result<(), ScriptError> {
        self.push(self.cursor.unwrap_or(&[]))?;
        self.cursor = Some(target);
        Ok(())
    }

    /// Pops a return address and moves the cursor to it.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::StackUnderflow`] when the return stack is empty.
    pub fn script_return(&mut self) -> Result<(), ScriptError> {
        let return_address = self.pop()?;
        self.cursor = Some(return_address);
        Ok(())
    }

    /// Resolves a byte offset from the most recently loaded script's start.
    ///
    /// Offsets preserve the four-byte `ScriptReadWord` operand from
    /// `pokeemerald/src/script.c` while replacing `ScriptContext::scriptPtr`'s
    /// raw address space from `include/script.h` with a target bounded by the
    /// script slice `(oop-boundaries)`.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::InvalidJumpTarget`] when no script is loaded or
    /// `offset` exceeds its length.
    pub fn resolve(&self, offset: u32) -> Result<&'script [u8], ScriptError> {
        self.script_base
            .and_then(|script| {
                usize::try_from(offset)
                    .ok()
                    .and_then(|offset| script.get(offset..))
            })
            .ok_or(ScriptError::InvalidJumpTarget(offset))
    }

    /// Reads one byte and advances the cursor.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::UnexpectedEnd`] when no byte remains.
    pub fn read_u8(&mut self) -> Result<u8, ScriptError> {
        let cursor = self.cursor.ok_or(ScriptError::UnexpectedEnd)?;
        let (&value, rest) = cursor.split_first().ok_or(ScriptError::UnexpectedEnd)?;
        self.cursor = Some(rest);
        Ok(value)
    }

    /// Reads a little-endian `u16` and advances the cursor.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::UnexpectedEnd`] when fewer than two bytes remain.
    pub fn read_u16(&mut self) -> Result<u16, ScriptError> {
        let cursor = self.cursor.ok_or(ScriptError::UnexpectedEnd)?;
        let bytes = cursor.get(..2).ok_or(ScriptError::UnexpectedEnd)?;
        let value = u16::from_le_bytes([bytes[0], bytes[1]]);
        self.cursor = Some(&cursor[2..]);
        Ok(value)
    }

    /// Reads a little-endian `u32` and advances the cursor.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::UnexpectedEnd`] when fewer than four bytes remain.
    pub fn read_u32(&mut self) -> Result<u32, ScriptError> {
        let cursor = self.cursor.ok_or(ScriptError::UnexpectedEnd)?;
        let bytes = cursor.get(..4).ok_or(ScriptError::UnexpectedEnd)?;
        let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        self.cursor = Some(&cursor[4..]);
        Ok(value)
    }

    /// Runs until a command yields, one native step runs, or execution stops.
    ///
    /// Returns `true` while work remains. Native mode always yields for one
    /// call; matching `RunScriptCommand` in `pokeemerald/src/script.c`, a
    /// completed native step resumes bytecode on the next call, while a ready
    /// gate resumes it in this one ([`setup_gate`](Self::setup_gate)). A step
    /// that changes the mode itself, by stopping or installing another step,
    /// keeps that change instead of resuming bytecode.
    /// Exhausted bytecode and unknown opcodes stop execution and return `false`.
    pub fn run(&mut self, host: &mut H) -> bool {
        match self.mode {
            Mode::Stopped | Mode::InStep => false,
            Mode::Native(step) => {
                self.mode = Mode::InStep;
                let ready = step(self, host);
                if matches!(self.mode, Mode::InStep) {
                    self.mode = if ready {
                        Mode::Bytecode
                    } else {
                        Mode::Native(step)
                    };
                }
                true
            }
            Mode::Gate(step) => {
                self.mode = Mode::InStep;
                let ready = step(self, host);
                if !matches!(self.mode, Mode::InStep) {
                    return !self.is_stopped();
                }
                if ready {
                    self.mode = Mode::Bytecode;
                    self.run(host)
                } else {
                    self.mode = Mode::Gate(step);
                    true
                }
            }
            Mode::Bytecode => loop {
                let Some(cursor) = self.cursor else {
                    self.mode = Mode::Stopped;
                    break false;
                };
                let Some((&opcode, rest)) = cursor.split_first() else {
                    self.mode = Mode::Stopped;
                    break false;
                };
                self.cursor = Some(rest);
                let Ok(command) = self.lookup_command(opcode) else {
                    self.mode = Mode::Stopped;
                    break false;
                };
                if command(self, host) {
                    break true;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests;
