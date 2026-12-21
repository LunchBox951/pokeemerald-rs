//! The title screen's input-reading task chain (I-2): `Task_TitleScreenPhase1`,
//! `Task_TitleScreenPhase2` and `Task_TitleScreenPhase3`
//! (`pokeemerald/src/title_screen.c:684-787`), reduced to the state that
//! decides when a press counts.
//!
//! `CB2_InitTitleScreen` state 2 creates the Phase 1 task with a counter of 256
//! and no skip (`:620-627`), but tasks only run once `MainCB2` calls
//! `RunTasks`, from S35 (`:673-680`). Each call runs the current phase once:
//!
//! - Phases 1 and 2 first set the skip flag and zero their counter when
//!   `JOY_NEW(A_B_START_SELECT)` or the flag is already set (`:688-692`,
//!   `:741-746`). A nonzero counter then counts down; at zero Phase 1 hands over
//!   to Phase 2 with a counter of 144 and the flag as it stands, and Phase 2
//!   sets the flag and hands over to Phase 3.
//! - A hand-over only changes which function the task runs next: Phase 3 first
//!   runs on the *following* call, so the press that finishes Phase 2 is spent.
//! - Phase 3 alone reads the press that leaves the title (`:780-787`).
//!
//! Not modelled: what the phases present (logo shine, slide, banners).

use platform::{ButtonState, Buttons};

/// Phase 1's starting counter (`title_screen.c:624`).
const PHASE_ONE_FRAMES: u16 = 256;
/// Phase 2's starting counter (`title_screen.c:722`).
const PHASE_TWO_FRAMES: u16 = 144;

/// The buttons whose fresh press skips Phases 1 and 2 (`A_B_START_SELECT`).
const SKIP_BUTTONS: [Buttons; 4] = [Buttons::A, Buttons::B, Buttons::START, Buttons::SELECT];

/// Which phase function the title task runs next, with its `data` fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TitleTask {
    /// `Task_TitleScreenPhase1`: `tCounter`, `tSkipToNext`.
    First { counter: u16, skip: bool },
    /// `Task_TitleScreenPhase2`: `tCounter`, `tSkipToNext`.
    Second { counter: u16, skip: bool },
    /// `Task_TitleScreenPhase3`: the settled title that reads the press.
    Third,
}

impl TitleTask {
    /// The task state `CB2_InitTitleScreen`'s state 2 creates.
    pub(crate) const fn created() -> Self {
        Self::First {
            counter: PHASE_ONE_FRAMES,
            skip: false,
        }
    }

    /// One `RunTasks` call over this task, given this frame's `buttons`.
    /// Returns whether Phase 3 ran in it, which is when the frame's A or Start
    /// press leaves the title.
    pub(crate) fn run(&mut self, buttons: ButtonState) -> bool {
        let fresh = SKIP_BUTTONS
            .into_iter()
            .any(|button| buttons.is_newly_pressed(button));
        match *self {
            Self::First { counter, skip } => {
                let skipping = fresh || skip;
                let counter = if skipping { 0 } else { counter };
                *self = if counter == 0 {
                    Self::Second {
                        counter: PHASE_TWO_FRAMES,
                        skip: skipping,
                    }
                } else {
                    Self::First {
                        counter: counter - 1,
                        skip: false,
                    }
                };
                false
            }
            Self::Second { counter, skip } => {
                let counter = if fresh || skip { 0 } else { counter };
                *self = if counter == 0 {
                    Self::Third
                } else {
                    Self::Second {
                        counter: counter - 1,
                        skip: false,
                    }
                };
                false
            }
            Self::Third => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle() -> ButtonState {
        ButtonState::new()
    }

    fn press(button: Buttons) -> ButtonState {
        let mut state = ButtonState::new();
        state.update(button);
        state
    }

    #[test]
    fn untouched_phases_count_257_then_145_calls_before_phase_three_runs() {
        let mut task = TitleTask::created();
        let state = idle();
        for call in 1..=257 {
            assert!(!task.run(state), "Phase 1 call {call}");
        }
        assert_eq!(
            task,
            TitleTask::Second {
                counter: 144,
                skip: false
            },
            "Phase 1 hands over without the skip flag"
        );
        for call in 1..=145 {
            assert!(!task.run(state), "Phase 2 call {call}");
        }
        assert_eq!(task, TitleTask::Third);
        assert!(task.run(state), "Phase 3 runs on the next call");
    }

    #[test]
    fn a_fresh_press_skips_phase_one_and_the_flag_carries_into_phase_two() {
        let mut task = TitleTask::created();
        assert!(!task.run(press(Buttons::SELECT)));
        assert_eq!(
            task,
            TitleTask::Second {
                counter: 144,
                skip: true
            }
        );
        assert!(!task.run(idle()), "Phase 2 finishes on the retained flag");
        assert_eq!(task, TitleTask::Third);
        assert!(task.run(idle()));
    }

    #[test]
    fn a_fresh_press_in_phase_two_skips_it() {
        let mut task = TitleTask::Second {
            counter: 100,
            skip: false,
        };
        assert!(!task.run(press(Buttons::B)));
        assert_eq!(task, TitleTask::Third);
    }
}
