//! Fake save medium and input helpers shared by start-menu test suites.

use super::{
    synthetic_start_menu_at, ReturnMailToBag, SaveMode, SaveTarget, SendMailToPc, StartMenu,
    TakeMailTarget,
};
use crate::game_save::SaveFileStatus;
use engine::text::render::TextSpeed;
use engine::text::Token;
use platform::{ButtonState, Buttons};

pub(super) fn pressed(button: Buttons) -> ButtonState {
    let mut state = ButtonState::new();
    state.update(button);
    state
}

/// A button held without a fresh press: the shape of an already-held button.
pub(super) fn held(button: Buttons) -> ButtonState {
    let mut state = pressed(button);
    state.update(button);
    state
}

/// A save medium that records what it was asked to do instead of touching a
/// file.
#[derive(Debug)]
pub(super) struct FakeTarget {
    boot_status: SaveFileStatus,
    /// The saved player name the completion message shows.
    pub(super) name: String,
    pub(super) different_save_file: bool,
    pub(super) write_succeeds: bool,
    /// Every mode `try_saving_data` was called with, in order.
    pub(super) writes: Vec<SaveMode>,
    /// What the next mail transfers report.
    pub(super) send_result: SendMailToPc,
    pub(super) return_result: ReturnMailToBag,
    /// How many times each mail transfer ran.
    pub(super) sends: u32,
    pub(super) returns: u32,
}

impl FakeTarget {
    pub(super) fn new(boot_status: SaveFileStatus, different_save_file: bool) -> Self {
        Self {
            boot_status,
            name: "STU".to_owned(),
            different_save_file,
            write_succeeds: true,
            writes: Vec::new(),
            send_result: SendMailToPc::Sent,
            return_result: ReturnMailToBag::Taken,
            sends: 0,
            returns: 0,
        }
    }
}

impl SaveTarget for FakeTarget {
    fn boot_status(&self) -> SaveFileStatus {
        self.boot_status
    }

    fn different_save_file(&self) -> bool {
        self.different_save_file
    }

    fn player_name(&self) -> Vec<Token> {
        self.name.chars().map(Token::Char).collect()
    }

    /// Fixed at MID: every frame budget in this file assumes MID's cadence.
    /// `crate::flow::save_continue_text_speed_tests` covers text-speed
    /// plumbing against the real `PhaseSaveTarget`.
    fn player_text_speed(&self) -> TextSpeed {
        TextSpeed::Mid
    }

    /// Clears `different_save_file` on an overwrite attempt even when the
    /// write fails, matching [`SaveTarget::try_saving_data`]'s contract.
    fn try_saving_data(&mut self, mode: SaveMode) -> bool {
        self.writes.push(mode);
        if matches!(mode, SaveMode::OverwriteDifferentFile { .. }) {
            self.different_save_file = false;
        }
        self.write_succeeds
    }
}

impl TakeMailTarget for FakeTarget {
    fn mail_text_speed(&self) -> TextSpeed {
        TextSpeed::Mid
    }

    fn send_mail_to_pc(&mut self) -> SendMailToPc {
        self.sends += 1;
        self.send_result
    }

    fn return_mail_to_bag(&mut self) -> ReturnMailToBag {
        self.returns += 1;
        self.return_result
    }
}

/// Frames one flow gets before a test calls it wedged -- generous enough for
/// the multi-page overwrite warning at `TextSpeed::Mid`, even with the longer
/// text of a real pack (`crate::flow::save_continue_support` documents the
/// arithmetic).
pub(super) const FRAME_BUDGET: usize = 4_000;

/// A synthetic menu with the cursor on SAVE, the second item.
pub(super) fn save_selected_menu() -> StartMenu {
    synthetic_start_menu_at(1)
}
