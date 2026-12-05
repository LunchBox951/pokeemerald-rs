//! Native handlers for Emerald's field-script bytecode.
//!
//! [`COMMAND_TABLE`] preserves the opcode assignments through `random` from
//! `data/script_cmd_table.inc`. Unsupported opcodes trap with their identity
//! instead of aliasing a handler or failing silently.
//!
//! The interpreter uses byte offsets instead of ROM pointers. Variable access
//! similarly goes through checked [`EventData`] methods; valid field scripts
//! observe the same values, while malformed identifiers trap instead of
//! dereferencing arbitrary memory. Operands passed through `VarGet` upstream
//! still accept either a literal or a variable identifier here.
//!
//! Standard-script labels and special-function identifiers are typed even when
//! their target implementation is unavailable, so traps retain the requested
//! identity. `waitstate` represents upstream's global waiting status with a
//! host-owned resume flag polled through [`ScriptContext::setup_gate`].

use crate::event_data::{EventData, EventDataError, SPECIAL_VARS_START};
use crate::rng::Rng;
use crate::script::specials::{SpecialId, SPECIAL_TABLE};
use crate::script::std_script::StdScript;
use crate::script::{Command, ScriptContext, ScriptError};

/// State owned by the field-script command handlers.
#[derive(Debug, Default)]
pub struct ScriptHost {
    /// Emerald's event flags and variables.
    pub event_data: EventData,
    /// Emerald's deterministic pseudorandom number generator.
    pub rng: Rng,
    /// Whether a `waitstate` command is blocking bytecode execution.
    pub waiting: bool,
    /// The last command failure. Callers clear it after handling the trap.
    pub trap: Option<CommandTrap>,
}

/// Why a field-script command halted the interpreter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandTrap {
    /// The opcode has no native command implementation.
    Unimplemented(u8),
    /// A conditional command contained an unknown comparison operator.
    InvalidCondition(u8),
    /// A flag or variable operand could not be resolved.
    EventData(EventDataError),
    /// Bytecode decoding, stack access, or jump resolution failed.
    Script(ScriptError),
    /// A known standard-script label has no compiled bytecode target.
    StdScript(StdScript),
    /// A special-function index is outside the known table.
    InvalidSpecial(u16),
    /// A known special-function identifier has no callback.
    UnimplementedSpecial(SpecialId),
    /// A `random` command resolved its modulus to zero.
    DivideByZero,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum CompareResult {
    Less = 0,
    Equal = 1,
    Greater = 2,
}

fn compare_u16(a: u16, b: u16) -> CompareResult {
    match a.cmp(&b) {
        std::cmp::Ordering::Less => CompareResult::Less,
        std::cmp::Ordering::Equal => CompareResult::Equal,
        std::cmp::Ordering::Greater => CompareResult::Greater,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum ScriptCondition {
    LessThan = 0,
    Equal = 1,
    GreaterThan = 2,
    LessThanOrEqual = 3,
    GreaterThanOrEqual = 4,
    NotEqual = 5,
}

#[derive(Clone, Copy)]
struct MatchingResults {
    less: bool,
    equal: bool,
    greater: bool,
}

impl MatchingResults {
    const fn includes(self, result: CompareResult) -> bool {
        match result {
            CompareResult::Less => self.less,
            CompareResult::Equal => self.equal,
            CompareResult::Greater => self.greater,
        }
    }
}

// `src/scrcmd.c:sScriptConditionTable` is the authority for these rows.
const CONDITION_TABLE: [(ScriptCondition, MatchingResults); 6] = [
    (
        ScriptCondition::LessThan,
        MatchingResults {
            less: true,
            equal: false,
            greater: false,
        },
    ),
    (
        ScriptCondition::Equal,
        MatchingResults {
            less: false,
            equal: true,
            greater: false,
        },
    ),
    (
        ScriptCondition::GreaterThan,
        MatchingResults {
            less: false,
            equal: false,
            greater: true,
        },
    ),
    (
        ScriptCondition::LessThanOrEqual,
        MatchingResults {
            less: true,
            equal: true,
            greater: false,
        },
    ),
    (
        ScriptCondition::GreaterThanOrEqual,
        MatchingResults {
            less: false,
            equal: true,
            greater: true,
        },
    ),
    (
        ScriptCondition::NotEqual,
        MatchingResults {
            less: true,
            equal: false,
            greater: true,
        },
    ),
];

impl ScriptCondition {
    fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::LessThan),
            1 => Some(Self::Equal),
            2 => Some(Self::GreaterThan),
            3 => Some(Self::LessThanOrEqual),
            4 => Some(Self::GreaterThanOrEqual),
            5 => Some(Self::NotEqual),
            _ => None,
        }
    }

    fn matches(self, result: CompareResult) -> bool {
        let (condition, matching_results) = CONDITION_TABLE[self as usize];
        debug_assert_eq!(condition, self);
        matching_results.includes(result)
    }
}

fn trap(
    ctx: &mut ScriptContext<'_, '_, ScriptHost>,
    host: &mut ScriptHost,
    why: CommandTrap,
) -> bool {
    host.trap = Some(why);
    ctx.stop();
    false
}

fn read_u16_pair(ctx: &mut ScriptContext<'_, '_, ScriptHost>) -> Result<(u16, u16), ScriptError> {
    let a = ctx.read_u16()?;
    let b = ctx.read_u16()?;
    Ok((a, b))
}

fn read_target<'script>(
    ctx: &mut ScriptContext<'_, 'script, ScriptHost>,
) -> Result<&'script [u8], ScriptError> {
    let offset = ctx.read_u32()?;
    ctx.resolve(offset)
}

fn nop(_ctx: &mut ScriptContext<'_, '_, ScriptHost>, _host: &mut ScriptHost) -> bool {
    false
}

fn nop1(_ctx: &mut ScriptContext<'_, '_, ScriptHost>, _host: &mut ScriptHost) -> bool {
    false
}

fn end(ctx: &mut ScriptContext<'_, '_, ScriptHost>, _host: &mut ScriptHost) -> bool {
    ctx.stop();
    false
}

fn script_return(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    match ctx.script_return() {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::Script(e)),
    }
}

fn call(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let target = match read_target(ctx) {
        Ok(target) => target,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    match ctx.call(target) {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::Script(e)),
    }
}

fn goto(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    match read_target(ctx) {
        Ok(target) => {
            ctx.jump(target);
            false
        }
        Err(e) => trap(ctx, host, CommandTrap::Script(e)),
    }
}

fn goto_if(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    conditional(ctx, host, ConditionalAction::Jump)
}

fn call_if(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    conditional(ctx, host, ConditionalAction::Call)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConditionalAction {
    Jump,
    Call,
}

fn conditional(
    ctx: &mut ScriptContext<'_, '_, ScriptHost>,
    host: &mut ScriptHost,
    action: ConditionalAction,
) -> bool {
    let condition_byte = match ctx.read_u8() {
        Ok(b) => b,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    // `ScrCmd_goto_if` and `ScrCmd_call_if` consume the target before testing
    // the condition, so a truncated target still fails on a false branch.
    let offset = match ctx.read_u32() {
        Ok(o) => o,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let Some(condition) = ScriptCondition::from_byte(condition_byte) else {
        return trap(ctx, host, CommandTrap::InvalidCondition(condition_byte));
    };
    if condition.matches(current_compare_result(ctx)) {
        let target = match ctx.resolve(offset) {
            Ok(target) => target,
            Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
        };
        match action {
            ConditionalAction::Jump => ctx.jump(target),
            ConditionalAction::Call => {
                if let Err(e) = ctx.call(target) {
                    return trap(ctx, host, CommandTrap::Script(e));
                }
            }
        }
    }
    false
}

fn current_compare_result(ctx: &ScriptContext<'_, '_, ScriptHost>) -> CompareResult {
    match ctx.comparison_result() {
        0 => CompareResult::Less,
        1 => CompareResult::Equal,
        // Command handlers only store 0, 1, or 2. Treat corrupted host state
        // as the final table column instead of indexing out of bounds.
        _ => CompareResult::Greater,
    }
}

fn gotostd(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let index = match ctx.read_u8() {
        Ok(i) => i,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    dispatch_std_script(ctx, host, index)
}

fn callstd(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    gotostd(ctx, host)
}

fn gotostd_if(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    std_conditional(ctx, host)
}

fn callstd_if(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    std_conditional(ctx, host)
}

fn std_conditional(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let condition_byte = match ctx.read_u8() {
        Ok(b) => b,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let index = match ctx.read_u8() {
        Ok(i) => i,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let Some(condition) = ScriptCondition::from_byte(condition_byte) else {
        return trap(ctx, host, CommandTrap::InvalidCondition(condition_byte));
    };
    if condition.matches(current_compare_result(ctx)) {
        dispatch_std_script(ctx, host, index)
    } else {
        false
    }
}

fn dispatch_std_script(
    ctx: &mut ScriptContext<'_, '_, ScriptHost>,
    host: &mut ScriptHost,
    index: u8,
) -> bool {
    // All four upstream standard-script commands ignore indices at or beyond
    // `gStdScripts_End` (`src/scrcmd.c`).
    match StdScript::from_index(index) {
        Some(id) => trap(ctx, host, CommandTrap::StdScript(id)),
        None => false,
    }
}

fn setvar(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let (dest, value) = match read_u16_pair(ctx) {
        Ok(pair) => pair,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    match host.event_data.var_set(dest, value) {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

fn addvar(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let (dest, literal) = match read_u16_pair(ctx) {
        Ok(pair) => pair,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let current = match host.event_data.var_get(dest) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    // `ScrCmd_addvar` deliberately treats its second operand as a literal;
    // unlike `subvar`, it does not call `VarGet` (`src/scrcmd.c`).
    match host.event_data.var_set(dest, current.wrapping_add(literal)) {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

fn subvar(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let (dest, source) = match read_u16_pair(ctx) {
        Ok(pair) => pair,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let subtrahend = match host.event_data.var_get(source) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    let current = match host.event_data.var_get(dest) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    match host
        .event_data
        .var_set(dest, current.wrapping_sub(subtrahend))
    {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

fn copyvar(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let (dest, source) = match read_u16_pair(ctx) {
        Ok(pair) => pair,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let value = match host.event_data.var_get(source) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    match host.event_data.var_set(dest, value) {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

fn setorcopyvar(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    copyvar(ctx, host)
}

fn compare(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let (var, value) = match read_u16_pair(ctx) {
        Ok(pair) => pair,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let a = match host.event_data.var_get(var) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    ctx.set_comparison_result(compare_u16(a, value) as u8);
    false
}

fn comparevars(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let (var1, var2) = match read_u16_pair(ctx) {
        Ok(pair) => pair,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let a = match host.event_data.var_get(var1) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    let b = match host.event_data.var_get(var2) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    ctx.set_comparison_result(compare_u16(a, b) as u8);
    false
}

fn setflag(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let id = match ctx.read_u16() {
        Ok(id) => id,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    match host.event_data.flag_set(id) {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

fn clearflag(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let id = match ctx.read_u16() {
        Ok(id) => id,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    match host.event_data.flag_clear(id) {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

fn checkflag(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let id = match ctx.read_u16() {
        Ok(id) => id,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    match host.event_data.flag_get(id) {
        Ok(set) => {
            ctx.set_comparison_result(u8::from(set));
            false
        }
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

const VAR_RESULT: u16 = SPECIAL_VARS_START + 0xD;

fn random(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let operand = match ctx.read_u16() {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let limit = match host.event_data.var_get(operand) {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::EventData(e)),
    };
    if limit == 0 {
        return trap(ctx, host, CommandTrap::DivideByZero);
    }
    let value = host.rng.next_u16() % limit;
    match host.event_data.var_set(VAR_RESULT, value) {
        Ok(()) => false,
        Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
    }
}

fn special(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let raw = match ctx.read_u16() {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let Some(id) = SpecialId::from_index(raw) else {
        return trap(ctx, host, CommandTrap::InvalidSpecial(raw));
    };
    match SPECIAL_TABLE[usize::from(id.index())] {
        Some(f) => {
            f(host);
            false
        }
        None => trap(ctx, host, CommandTrap::UnimplementedSpecial(id)),
    }
}

fn specialvar(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    let dest = match ctx.read_u16() {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let raw = match ctx.read_u16() {
        Ok(v) => v,
        Err(e) => return trap(ctx, host, CommandTrap::Script(e)),
    };
    let Some(id) = SpecialId::from_index(raw) else {
        return trap(ctx, host, CommandTrap::InvalidSpecial(raw));
    };
    match SPECIAL_TABLE[usize::from(id.index())] {
        Some(f) => {
            let value = f(host);
            match host.event_data.var_set(dest, value) {
                Ok(()) => false,
                Err(e) => trap(ctx, host, CommandTrap::EventData(e)),
            }
        }
        None => trap(ctx, host, CommandTrap::UnimplementedSpecial(id)),
    }
}

fn waitstate(ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    host.waiting = true;
    ctx.setup_gate(step_waitstate);
    true
}

fn step_waitstate(_ctx: &mut ScriptContext<'_, '_, ScriptHost>, host: &mut ScriptHost) -> bool {
    !host.waiting
}

fn unimplemented<const OP: u8>(
    ctx: &mut ScriptContext<'_, '_, ScriptHost>,
    host: &mut ScriptHost,
) -> bool {
    trap(ctx, host, CommandTrap::Unimplemented(OP))
}

macro_rules! define_command_table {
    ($($name:ident = $opcode:literal $(=> $handler:expr)?),+ $(,)?) => {
        /// Handlers indexed by Emerald field-script opcode.
        ///
        /// The table covers `NOP` through `RANDOM`. Entries without an explicit
        /// handler trap as [`CommandTrap::Unimplemented`].
        pub const COMMAND_TABLE: [Command<ScriptHost>; 0x90] = {
            let mut expected_opcode = 0u8;
            $(
                assert!($opcode == expected_opcode, concat!("non-sequential opcode: ", stringify!($name)));
                expected_opcode += 1;
            )+
            assert!(expected_opcode == 0x90);
            [$(define_command_table!(@handler $opcode $(=> $handler)?)),+]
        };
    };
    (@handler $opcode:literal => $handler:expr) => { $handler };
    (@handler $opcode:literal) => { unimplemented::<$opcode> };
}

define_command_table! {
    NOP = 0x00 => nop,
    NOP1 = 0x01 => nop1,
    END = 0x02 => end,
    RETURN = 0x03 => script_return,
    CALL = 0x04 => call,
    GOTO = 0x05 => goto,
    GOTO_IF = 0x06 => goto_if,
    CALL_IF = 0x07 => call_if,
    GOTO_STD = 0x08 => gotostd,
    CALL_STD = 0x09 => callstd,
    GOTO_STD_IF = 0x0a => gotostd_if,
    CALL_STD_IF = 0x0b => callstd_if,
    RETURN_RAM = 0x0c,
    END_RAM = 0x0d,
    SET_MYSTERY_EVENT_STATUS = 0x0e,
    LOAD_WORD = 0x0f,
    LOAD_BYTE = 0x10,
    SET_PTR = 0x11,
    LOAD_BYTE_FROM_PTR = 0x12,
    SET_PTR_BYTE = 0x13,
    COPY_LOCAL = 0x14,
    COPY_BYTE = 0x15,
    SET_VAR = 0x16 => setvar,
    ADD_VAR = 0x17 => addvar,
    SUB_VAR = 0x18 => subvar,
    COPY_VAR = 0x19 => copyvar,
    SET_OR_COPY_VAR = 0x1a => setorcopyvar,
    COMPARE_LOCAL_TO_LOCAL = 0x1b,
    COMPARE_LOCAL_TO_VALUE = 0x1c,
    COMPARE_LOCAL_TO_PTR = 0x1d,
    COMPARE_PTR_TO_LOCAL = 0x1e,
    COMPARE_PTR_TO_VALUE = 0x1f,
    COMPARE_PTR_TO_PTR = 0x20,
    COMPARE_VAR_TO_VALUE = 0x21 => compare,
    COMPARE_VAR_TO_VAR = 0x22 => comparevars,
    CALL_NATIVE = 0x23,
    GOTO_NATIVE = 0x24,
    SPECIAL = 0x25 => special,
    SPECIAL_VAR = 0x26 => specialvar,
    WAIT_STATE = 0x27 => waitstate,
    DELAY = 0x28,
    SET_FLAG = 0x29 => setflag,
    CLEAR_FLAG = 0x2a => clearflag,
    CHECK_FLAG = 0x2b => checkflag,
    INIT_CLOCK = 0x2c,
    DO_TIME_BASED_EVENTS = 0x2d,
    GET_TIME = 0x2e,
    PLAY_SE = 0x2f,
    WAIT_SE = 0x30,
    PLAY_FANFARE = 0x31,
    WAIT_FANFARE = 0x32,
    PLAY_BGM = 0x33,
    SAVE_BGM = 0x34,
    FADE_DEFAULT_BGM = 0x35,
    FADE_NEW_BGM = 0x36,
    FADE_OUT_BGM = 0x37,
    FADE_IN_BGM = 0x38,
    WARP = 0x39,
    WARP_SILENT = 0x3a,
    WARP_DOOR = 0x3b,
    WARP_HOLE = 0x3c,
    WARP_TELEPORT = 0x3d,
    SET_WARP = 0x3e,
    SET_DYNAMIC_WARP = 0x3f,
    SET_DIVE_WARP = 0x40,
    SET_HOLE_WARP = 0x41,
    GET_PLAYER_XY = 0x42,
    GET_PARTY_SIZE = 0x43,
    ADD_ITEM = 0x44,
    REMOVE_ITEM = 0x45,
    CHECK_ITEM_SPACE = 0x46,
    CHECK_ITEM = 0x47,
    CHECK_ITEM_TYPE = 0x48,
    ADD_PC_ITEM = 0x49,
    CHECK_PC_ITEM = 0x4a,
    ADD_DECORATION = 0x4b,
    REMOVE_DECORATION = 0x4c,
    CHECK_DECOR = 0x4d,
    CHECK_DECOR_SPACE = 0x4e,
    APPLY_MOVEMENT = 0x4f,
    APPLY_MOVEMENT_AT = 0x50,
    WAIT_MOVEMENT = 0x51,
    WAIT_MOVEMENT_AT = 0x52,
    REMOVE_OBJECT = 0x53,
    REMOVE_OBJECT_AT = 0x54,
    ADD_OBJECT = 0x55,
    ADD_OBJECT_AT = 0x56,
    SET_OBJECT_XY = 0x57,
    SHOW_OBJECT_AT = 0x58,
    HIDE_OBJECT_AT = 0x59,
    FACE_PLAYER = 0x5a,
    TURN_OBJECT = 0x5b,
    TRAINER_BATTLE = 0x5c,
    DO_TRAINER_BATTLE = 0x5d,
    GOTO_POST_BATTLE_SCRIPT = 0x5e,
    GOTO_BEATEN_SCRIPT = 0x5f,
    CHECK_TRAINER_FLAG = 0x60,
    SET_TRAINER_FLAG = 0x61,
    CLEAR_TRAINER_FLAG = 0x62,
    SET_OBJECT_XY_PERMANENT = 0x63,
    COPY_OBJECT_XY_TO_PERMANENT = 0x64,
    SET_OBJECT_MOVEMENT_TYPE = 0x65,
    WAIT_MESSAGE = 0x66,
    MESSAGE = 0x67,
    CLOSE_MESSAGE = 0x68,
    LOCK_ALL = 0x69,
    LOCK = 0x6a,
    RELEASE_ALL = 0x6b,
    RELEASE = 0x6c,
    WAIT_BUTTON_PRESS = 0x6d,
    YES_NO_BOX = 0x6e,
    MULTICHOICE = 0x6f,
    MULTICHOICE_DEFAULT = 0x70,
    MULTICHOICE_GRID = 0x71,
    DRAW_BOX = 0x72,
    ERASE_BOX = 0x73,
    DRAW_BOX_TEXT = 0x74,
    SHOW_MON_PIC = 0x75,
    HIDE_MON_PIC = 0x76,
    SHOW_CONTEST_PAINTING = 0x77,
    BRAILLE_MESSAGE = 0x78,
    GIVE_MON = 0x79,
    GIVE_EGG = 0x7a,
    SET_MON_MOVE = 0x7b,
    CHECK_PARTY_MOVE = 0x7c,
    BUFFER_SPECIES_NAME = 0x7d,
    BUFFER_LEAD_MON_SPECIES_NAME = 0x7e,
    BUFFER_PARTY_MON_NICKNAME = 0x7f,
    BUFFER_ITEM_NAME = 0x80,
    BUFFER_DECORATION_NAME = 0x81,
    BUFFER_MOVE_NAME = 0x82,
    BUFFER_NUMBER_STRING = 0x83,
    BUFFER_STD_STRING = 0x84,
    BUFFER_STRING = 0x85,
    POKEMART = 0x86,
    POKEMART_DECORATION = 0x87,
    POKEMART_DECORATION_2 = 0x88,
    PLAY_SLOT_MACHINE = 0x89,
    SET_BERRY_TREE = 0x8a,
    CHOOSE_CONTEST_MON = 0x8b,
    START_CONTEST = 0x8c,
    SHOW_CONTEST_RESULTS = 0x8d,
    CONTEST_LINK_TRANSFER = 0x8e,
    RANDOM = 0x8f => random,
}

#[cfg(test)]
mod tests;
