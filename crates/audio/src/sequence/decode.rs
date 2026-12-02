use std::collections::HashMap;

use super::{reader::CommandReader, DecodeError, Event};

const MAX_CONTEXTS: usize = 1 << 20;
const MAX_PATTERN_DEPTH: usize = 3;

#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
struct Context {
    offset: usize,
    status: Option<u8>,
    key: u8,
    velocity: u8,
    returns: Vec<usize>,
    repeat: u8,
}

struct Branch {
    context: Context,
    event: usize,
}

pub(super) fn decode(bytes: &[u8]) -> Result<Vec<Event>, DecodeError> {
    Compiler::new(bytes, MAX_CONTEXTS).run()
}

struct Compiler<'a> {
    bytes: &'a [u8],
    limit: usize,
    events: Vec<Event>,
    entries: HashMap<Context, usize>,
    branches: Vec<Branch>,
}

impl<'a> Compiler<'a> {
    fn new(bytes: &'a [u8], limit: usize) -> Self {
        Self {
            bytes,
            limit,
            events: Vec::new(),
            entries: HashMap::new(),
            branches: Vec::new(),
        }
    }

    fn run(mut self) -> Result<Vec<Event>, DecodeError> {
        self.block(Context::default(), None)?;
        while let Some(branch) = self.branches.pop() {
            self.block(branch.context, Some(branch.event))?;
        }
        Ok(self.events)
    }

    fn block(
        &mut self,
        mut context: Context,
        mut branch: Option<usize>,
    ) -> Result<(), DecodeError> {
        let is_branch = branch.is_some();
        loop {
            if context.offset == self.bytes.len() {
                if is_branch || !self.branches.is_empty() {
                    self.events.push(Event::Fine);
                }
                return Ok(());
            }
            let offset = context.offset;
            let mut reader = CommandReader::new(
                self.bytes,
                offset,
                context.status,
                context.key,
                context.velocity,
                context.returns.len() < MAX_PATTERN_DEPTH,
            );
            let event = reader.read()?;
            context.status = reader.status;
            context.key = reader.key;
            context.velocity = reader.velocity;
            // Inputs overwritten by this command cannot distinguish its output or continuation.
            if let Some(&target) = self.entries.get(&context) {
                if let Some(branch) = branch {
                    self.resolve_branch(branch, target);
                } else {
                    self.events.push(Event::Goto(target));
                }
                return Ok(());
            }
            if self.entries.len() >= self.limit {
                return Err(DecodeError::ExpansionLimit { limit: self.limit });
            }
            if let Some(branch) = branch.take() {
                self.resolve_branch(branch, self.events.len());
            }
            self.entries.insert(context.clone(), self.events.len());
            context.offset = reader.cursor;
            match event {
                Event::Fine => {
                    self.events.push(Event::Fine);
                    return Ok(());
                }
                Event::Goto(target) => {
                    self.validate_target(offset, target)?;
                    context.offset = target;
                }
                Event::Pattern(target) => {
                    self.validate_target(offset, target)?;
                    context.returns.push(context.offset);
                    context.offset = target;
                }
                Event::PatternEnd => {
                    if let Some(target) = context.returns.pop() {
                        context.offset = target;
                    }
                }
                Event::Repeat { count, target } => {
                    // Only a taken repeat uses the target.
                    if count == 0 {
                        self.validate_target(offset, target)?;
                        context.offset = target;
                    } else {
                        context.repeat = context.repeat.wrapping_add(1);
                        if context.repeat < count {
                            self.validate_target(offset, target)?;
                            context.offset = target;
                        } else {
                            context.repeat = 0;
                        }
                    }
                }
                Event::MemAcc {
                    op,
                    addr,
                    value,
                    target: Some(target),
                } => {
                    self.validate_target(offset, target)?;
                    self.queue_branch(
                        &context,
                        target,
                        Event::MemAcc {
                            op,
                            addr,
                            value,
                            target: Some(usize::MAX),
                        },
                    );
                }
                // The rewind target is a byte offset until the block that
                // starts there emits its first event; the completion path
                // simply continues past the payload.
                Event::XwaitRewind { len, rewind } => self.queue_branch(
                    &context,
                    rewind,
                    Event::XwaitRewind {
                        len,
                        rewind: usize::MAX,
                    },
                ),
                event => self.events.push(event),
            }
        }
    }

    /// Pushes `placeholder` and queues the block at byte `offset`, entered
    /// with `context`'s state, to patch its jump slot once it has an event.
    fn queue_branch(&mut self, context: &Context, offset: usize, placeholder: Event) {
        let mut target = context.clone();
        target.offset = offset;
        self.branches.push(Branch {
            context: target,
            event: self.events.len(),
        });
        self.events.push(placeholder);
    }

    fn resolve_branch(&mut self, branch: usize, target: usize) {
        match &mut self.events[branch] {
            Event::MemAcc { target: slot, .. } => *slot = Some(target),
            Event::XwaitRewind { rewind, .. } => *rewind = target,
            _ => unreachable!("only memory conditions and xWAIT rewinds queue branches"),
        }
    }

    fn validate_target(&self, offset: usize, target: usize) -> Result<(), DecodeError> {
        if target >= self.bytes.len() {
            return Err(DecodeError::UnresolvedJump {
                offset,
                target: u32::try_from(target).expect("jump operands are 32-bit offsets"),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_expansion_has_an_explicit_limit() {
        assert_eq!(
            Compiler::new(&[0x81, 0x81, 0x81, 0xb1], 2).run(),
            Err(DecodeError::ExpansionLimit { limit: 2 })
        );
    }

    #[test]
    fn repeated_contexts_do_not_consume_more_expansion_budget() {
        assert_eq!(
            Compiler::new(&[0x81, 0xb2, 0, 0, 0, 0], 2).run().unwrap(),
            [Event::Wait(1), Event::Goto(0)]
        );
    }

    #[test]
    fn running_status_xwait_resolves_its_rewind_byte_to_an_event() {
        let bytes = [0xCD, 0x0C, 0, 0, 0x81, 0x0C, 1, 0, 0xB1];
        assert_eq!(
            Compiler::new(&bytes, 16).run().unwrap(),
            [
                Event::Xcmd {
                    kind: 0x0C,
                    value: 0
                },
                Event::Wait(1),
                Event::XwaitRewind { len: 1, rewind: 1 },
                Event::Fine,
            ]
        );
    }

    #[test]
    fn running_status_xwait_rewinding_into_a_new_context_compiles_that_byte() {
        // The rewind lands on the 0x00 len byte at offset 3, which running
        // XCMD dispatches as the track-ending kind 0.
        let bytes = [0xCD, 0x0C, 0, 0, 0x0C, 1, 0];
        assert_eq!(
            Compiler::new(&bytes, 16).run().unwrap(),
            [
                Event::Xcmd {
                    kind: 0x0C,
                    value: 0
                },
                Event::XwaitRewind { len: 1, rewind: 3 },
                Event::Fine,
                Event::Fine,
            ]
        );
    }

    #[test]
    fn zero_length_running_status_xwait_has_no_rewind_context() {
        let bytes = [0xCD, 0x0C, 0, 0, 0x0C, 0, 0, 0xB1];
        let xwait = Event::Xcmd {
            kind: 0x0C,
            value: 0,
        };
        assert_eq!(
            Compiler::new(&bytes, 3).run().unwrap(),
            [xwait.clone(), xwait, Event::Fine]
        );
    }
}
