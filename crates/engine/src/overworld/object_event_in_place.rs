//! `MovementType_WalkInPlace` and `MovementType_JogInPlace`: an object that animates on its tile
//! facing its authored direction, forever, with no draw from the field's random stream.
//!
//! Both callbacks queue the same movement action again each time the last one ends
//! (`event_object_movement.c:4420-4448`, `MovementType_MoveInPlace_Step1`, `:4412-4418`): a
//! normal walk in place for the walker and a fast one for the jogger, in the facing the object
//! holds when the action is queued. A step that queues an action returns `TRUE` and the
//! executing step runs in the same callback, so the action's first frame is the frame it was
//! queued; the action ends on its last frame and the callback queues the next one on the
//! following frame.

use super::LiveObjectEvent;

/// The callback phases (the sprite's `sTypeFuncId`): drop any leftover action, queue the
/// action, and run it to its end.
const START: u8 = 0;
const QUEUE: u8 = 1;
const RUNNING: u8 = 2;

/// The pace of the movement action a movement type keeps queueing.
#[derive(Clone, Copy)]
pub(super) enum InPlacePace {
    /// `GetWalkInPlaceNormalMovementAction`, sixteen frames (`:1017-1022`).
    Normal,
    /// `GetWalkInPlaceFastMovementAction`, eight frames (`:1024-1029`).
    Fast,
}

impl LiveObjectEvent {
    /// One call of `MovementType_{WalkInPlace,JogInPlace}_Step0` or `MovementType_MoveInPlace_Step1`;
    /// `true` runs the next step this frame.
    ///
    /// Step 0 drops any running action (`ClearObjectEventMovement`, `:4486-4493`), so a walk
    /// begun under the previous movement type does not outlive it. The action never moves the
    /// object, so its tile stays held and its elevation is not touched.
    pub(super) fn in_place_step(&mut self, pace: InPlacePace) -> bool {
        match self.type_func_id() {
            START => {
                self.state.clear_step();
                self.set_type_func_id(QUEUE);
                true
            }
            QUEUE => {
                let direction = self.state.facing();
                match pace {
                    InPlacePace::Normal => self.state.begin_normal_walk_in_place(direction),
                    InPlacePace::Fast => self.state.begin_fast_walk_in_place(direction),
                }
                self.set_type_func_id(RUNNING);
                false
            }
            _ => {
                if self.state.advance_step() {
                    self.set_type_func_id(START);
                }
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "object_event_in_place_tests.rs"]
mod tests;
