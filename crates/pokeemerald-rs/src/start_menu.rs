//! Field start-menu state: item selection, SAVE delegation, and composition
//! over the overworld frame.
//!
//! Only [`StartMenuItem::Bag`], [`StartMenuItem::Save`],
//! [`StartMenuItem::TakeItem`] and [`StartMenuItem::Exit`] are supported; see
//! [`ITEMS`] for why. [`chrome`] owns this menu's window geometry and
//! palettes; [`save_dialog`] owns the SAVE flow this menu delegates to once
//! selected.
//!
//! An open menu locks field input exactly as an open
//! [`crate::overworld::NpcDialog`] does. [`crate::flow::overworld_phase`]'s
//! `start_menu` module owns the gate that decides when [`open`] may run.

use crate::palette_overlay::stage_overlay;
use assets::pack::PackError;
use engine::text::render::RevealedGlyph;
use platform::{ButtonState, Buttons};
use rendering::{Framebuffer, PaletteStage};

mod chrome;
mod save_dialog;
mod take_mail_dialog;
mod text;

use chrome::{
    menu_height, StartMenuChrome, YesNoMenu, CURSOR_ORIGIN, LABEL_ORIGIN, MENU_TILEMAP_LEFT,
    MENU_TILEMAP_TOP, MENU_WIDTH, OPTION_HEIGHT_PX, SELECTOR_ARROW, YES_NO_CURSOR_ORIGIN,
    YES_NO_HEIGHT, YES_NO_LABEL_ORIGIN, YES_NO_TILEMAP_LEFT, YES_NO_TILEMAP_TOP, YES_NO_WIDTH,
};
use save_dialog::{SaveDialog, SaveDialogOutcome};
pub(crate) use save_dialog::{SaveMode, SaveTarget};
pub(crate) use take_mail_dialog::{ReturnMailToBag, SendMailToPc, TakeMailTarget};
use take_mail_dialog::{TakeMailDialog, TakeMailOutcome};
#[cfg(test)]
pub(crate) use text::MailMessage;
use text::StartMenuMessages;

/// An action selectable from the field start menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartMenuItem {
    /// Opens the bag screen (`StartMenuBagCallback`,
    /// `pokeemerald/src/start_menu.c:670-682`).
    Bag,
    Save,
    /// Takes the lead's held item into the bag, or, for a lead holding mail, runs
    /// `CursorCb_TakeMail`'s flow (`party_menu.c:3399`, reached when
    /// `SetPartyMonFieldSelectionActions` offers `MENU_MAIL`, `:2631-2634`).
    /// Upstream has no such start-menu
    /// entry: the action is the party menu's `CursorCb_TakeItem`
    /// (`pokeemerald/src/party_menu.c:3273`), reached through `POKéMON`, then
    /// the Pokémon, then ITEM, then TAKE. This stands in until that menu
    /// exists, so a lead whose item `battle` does not model has a way to the
    /// bag.
    TakeItem,
    Exit,
}

impl StartMenuItem {
    const fn label(self) -> &'static str {
        match self {
            Self::Bag => "BAG",
            Self::Save => "SAVE",
            // Short enough for the seven-tile window, where "TAKE ITEM" would
            // not fit.
            Self::TakeItem => "TAKE",
            Self::Exit => "EXIT",
        }
    }
}

/// The menu's items, in upstream's own order among the five this port omits
/// (`pokeemerald/src/start_menu.c:315-337`): every other destination opens a
/// screen this port has not built, so listing it would read as a bug.
/// [`StartMenuItem::TakeItem`] is the one entry upstream lacks; it sits before
/// EXIT, which stays last, and goes when the party menu owns the action.
const ITEMS: [StartMenuItem; 4] = [
    StartMenuItem::Bag,
    StartMenuItem::Save,
    StartMenuItem::TakeItem,
    StartMenuItem::Exit,
];

/// Why building a [`StartMenu`] failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StartMenuError {
    /// The pack failed to load (missing file, bad magic, unsupported
    /// version, truncated directory) or a required entry was missing,
    /// of the wrong kind, or malformed (the message inventory included).
    Pack(PackError),
    /// The font glyph sheet fetched from the pack didn't decode.
    Font(assets::AssetError),
    /// A packed start-menu message is not printable Gen-3 text.
    Text(engine::text::TextError),
}

impl std::fmt::Display for StartMenuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pack(err) => write!(f, "start menu: {err}"),
            Self::Font(err) => write!(f, "start menu: {err}"),
            Self::Text(err) => write!(f, "start menu: a packed message does not decode: {err}"),
        }
    }
}

impl std::error::Error for StartMenuError {}

impl From<PackError> for StartMenuError {
    fn from(err: PackError) -> Self {
        Self::Pack(err)
    }
}

impl From<engine::text::TextError> for StartMenuError {
    fn from(err: engine::text::TextError) -> Self {
        Self::Text(err)
    }
}

impl From<assets::AssetError> for StartMenuError {
    fn from(err: assets::AssetError) -> Self {
        Self::Font(err)
    }
}

/// What [`StartMenu::tick`] decided this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartMenuOutcome {
    /// The menu still owns field input.
    Open,
    /// The menu is done; the caller drops it and resumes field control.
    Closed,
    /// [`StartMenuItem::TakeItem`] was selected. For a lead holding an item,
    /// the caller drops the menu, takes the item into the bag and resumes field
    /// control. For a lead holding mail it calls [`StartMenu::begin_take_mail`]
    /// and keeps the menu open for `CursorCb_TakeMail`'s prompts. The menu
    /// cannot decide either itself; the party and bag belong to the caller.
    TakeItem,
    /// [`StartMenuItem::Bag`] was selected. The menu stays open on BAG while
    /// the caller runs the bag's fade sequence, and ticks it again once that
    /// sequence returns (`pokeemerald/src/start_menu.c:670-682`).
    Bag,
}

/// State of an open field start menu.
#[derive(Debug)]
pub(crate) struct StartMenu {
    chrome: StartMenuChrome,
    /// The save and take-mail messages, decoded from the pack when the menu
    /// opened.
    messages: StartMenuMessages,
    items: Vec<StartMenuItem>,
    /// Rendered labels, one per [`Self::items`] entry in that order.
    labels: Vec<Vec<RevealedGlyph>>,
    cursor_glyphs: Vec<RevealedGlyph>,
    yes_no_glyphs: Vec<RevealedGlyph>,
    cursor: usize,
    /// `Some` while the SAVE flow owns the menu; `None` while item input
    /// does.
    save: Option<SaveDialog>,
    /// `Some` while the TAKE MAIL flow owns the menu.
    mail: Option<TakeMailDialog>,
    /// Whether EXIT was selected and is waiting for the next tick to close
    /// the menu (see [`Self::tick`]).
    exit_pending: bool,
}

impl StartMenu {
    /// Builds the menu around already-decoded `chrome` and `messages`, with
    /// `cursor` clamped to the item list so a retained position can never index
    /// out of bounds.
    fn assemble(chrome: StartMenuChrome, messages: StartMenuMessages, cursor: usize) -> Self {
        let items = ITEMS.to_vec();
        let labels = items
            .iter()
            .map(|item| chrome.render_label(item.label()))
            .collect();
        let cursor_glyphs = chrome.render_label(&SELECTOR_ARROW.to_string());
        let yes_no_glyphs = chrome.render_label("YES\nNO");
        let cursor = cursor.min(items.len() - 1);
        Self {
            chrome,
            messages,
            items,
            labels,
            cursor_glyphs,
            yes_no_glyphs,
            cursor,
            save: None,
            mail: None,
            exit_pending: false,
        }
    }

    /// Advances the menu by one frame.
    ///
    /// [`Self::exit_pending`] closes the menu first; otherwise, while the
    /// SAVE flow is open it exclusively owns the frame -- item input is not
    /// read at all, so a D-pad press meant for a Yes/No prompt can never
    /// also move the item cursor behind it
    /// (`pokeemerald/src/start_menu.c:593-637`).
    ///
    /// Direction and A are independent tests, not a chain: a frame that
    /// reports DOWN and A together moves the cursor and *then* selects the
    /// item it landed on, and A returns before START/B are checked, so a
    /// same-frame START cannot also close the menu behind the selection
    /// (`pokeemerald/src/start_menu.c:593-634`).
    pub(crate) fn tick(
        &mut self,
        buttons: ButtonState,
        target: &mut (impl SaveTarget + TakeMailTarget),
    ) -> StartMenuOutcome {
        if self.exit_pending {
            return StartMenuOutcome::Closed;
        }
        if let Some(dialog) = &mut self.mail {
            return match dialog.run(buttons, &self.chrome, &self.messages, target) {
                TakeMailOutcome::InProgress => StartMenuOutcome::Open,
                TakeMailOutcome::Done => {
                    self.mail = None;
                    StartMenuOutcome::Closed
                }
            };
        }
        if let Some(dialog) = &mut self.save {
            return match dialog.run(buttons, &self.chrome, &self.messages, target) {
                SaveDialogOutcome::InProgress => StartMenuOutcome::Open,
                SaveDialogOutcome::Canceled => {
                    self.save = None;
                    StartMenuOutcome::Open
                }
                // Success and error share one arm: the menu closes either
                // way (`pokeemerald/src/start_menu.c:828-834`).
                SaveDialogOutcome::Success | SaveDialogOutcome::Error => StartMenuOutcome::Closed,
            };
        }

        if buttons.is_newly_pressed(Buttons::UP) {
            self.move_cursor(-1);
        }
        if buttons.is_newly_pressed(Buttons::DOWN) {
            self.move_cursor(1);
        }
        if buttons.is_newly_pressed(Buttons::A) {
            match self.items[self.cursor] {
                StartMenuItem::Bag => return StartMenuOutcome::Bag,
                StartMenuItem::Save => self.save = Some(SaveDialog::new()),
                StartMenuItem::TakeItem => return StartMenuOutcome::TakeItem,
                StartMenuItem::Exit => self.exit_pending = true,
            }
            return StartMenuOutcome::Open;
        }
        if buttons.is_newly_pressed(Buttons::START) || buttons.is_newly_pressed(Buttons::B) {
            return StartMenuOutcome::Closed;
        }
        StartMenuOutcome::Open
    }

    /// Moves the cursor by `delta`, wrapping at both ends
    /// (`pokeemerald/src/menu.c:948-962`) -- unlike [`YesNoMenu`], which
    /// does not wrap.
    fn move_cursor(&mut self, delta: isize) {
        let count = self.items.len();
        let last = count - 1;
        self.cursor = match (self.cursor, delta) {
            (0, -1) => last,
            (pos, -1) => pos - 1,
            (pos, _) if pos == last => 0,
            (pos, _) => pos + 1,
        };
    }

    /// Starts the TAKE MAIL flow (`CursorCb_TakeMail`) over the open menu. The
    /// caller does this after [`StartMenuOutcome::TakeItem`] when the lead
    /// holds mail, and keeps the menu open.
    pub(crate) fn begin_take_mail(&mut self) {
        self.mail = Some(TakeMailDialog::new());
    }

    /// The bag-full refusal for the ordinary TAKE ITEM field message
    /// ([`StartMenuMessages::bag_full_for_field_message`]).
    pub(crate) fn bag_full_field_message(&self) -> Vec<engine::text::Token> {
        self.messages.bag_full_for_field_message()
    }

    /// The TAKE MAIL messages opened so far, in order; empty with no flow.
    #[cfg(test)]
    pub(crate) fn mail_messages_shown(&self) -> Vec<MailMessage> {
        self.mail
            .as_ref()
            .map(|mail| mail.shown().to_vec())
            .unwrap_or_default()
    }

    /// Whether the TAKE MAIL flow owns the menu.
    #[cfg(test)]
    pub(crate) const fn taking_mail(&self) -> bool {
        self.mail.is_some()
    }

    #[cfg(test)]
    pub(crate) fn selected(&self) -> StartMenuItem {
        self.items[self.cursor]
    }

    /// How many actions the menu lists (`sNumStartMenuActions`,
    /// `pokeemerald/src/start_menu.c`).
    pub(crate) const fn item_count(&self) -> usize {
        self.items.len()
    }

    /// Returns the cursor position, for the caller to retain and pass back
    /// into the next [`Self::assemble`] across a close and reopen.
    pub(crate) const fn cursor_position(&self) -> usize {
        self.cursor
    }

    #[cfg(test)]
    pub(crate) const fn saving(&self) -> bool {
        self.save.is_some()
    }

    /// Returns the open Yes/No prompt's cursor row (`0` = YES, `1` = NO),
    /// or `None` when no prompt is open.
    #[cfg(test)]
    pub(crate) fn yes_no_cursor(&self) -> Option<u8> {
        let save = self.save.as_ref().and_then(|save| save.yes_no());
        let mail = self.mail.as_ref().and_then(TakeMailDialog::yes_no);
        save.or(mail).map(|menu| menu.cursor)
    }

    /// Composites the menu, and whatever the SAVE flow has open, over an
    /// already-composed overworld frame. Every window is BG, so `palette`'s
    /// BG transform maps the pixels the menu paints and `base` stays as given.
    pub(crate) fn compose_over(
        &self,
        mut base: Framebuffer,
        palette: PaletteStage<'_>,
    ) -> Framebuffer {
        stage_overlay(&mut base, palette.bg, |fb| {
            *fb = self.paint_over(std::mem::take(fb));
        });
        base
    }

    fn paint_over(&self, mut base: Framebuffer) -> Framebuffer {
        // The item window is removed only once its replacement save message
        // exists, never a frame earlier
        // (`pokeemerald/src/start_menu.c:978-993`).
        let message = self
            .save
            .as_ref()
            .and_then(SaveDialog::message)
            .or_else(|| self.mail.as_ref().and_then(TakeMailDialog::message));
        if message.is_none() {
            self.draw_items(&mut base);
        }
        if let Some(message) = message {
            base = message.compose_over(base);
        }
        let yes_no = self
            .save
            .as_ref()
            .and_then(SaveDialog::yes_no)
            .or_else(|| self.mail.as_ref().and_then(TakeMailDialog::yes_no));
        if let Some(yes_no) = yes_no {
            self.draw_yes_no(&mut base, yes_no);
        }
        base
    }

    fn draw_items(&self, fb: &mut Framebuffer) {
        let height = menu_height(self.items.len());
        let window = (MENU_TILEMAP_LEFT, MENU_TILEMAP_TOP, MENU_WIDTH, height);
        self.chrome
            .draw_window(fb, window.0, window.1, window.2, window.3);
        for (index, glyphs) in self.labels.iter().enumerate() {
            let row = i32::try_from(index).unwrap_or(0) * OPTION_HEIGHT_PX;
            self.chrome
                .draw_text(fb, window, (LABEL_ORIGIN.0, LABEL_ORIGIN.1 + row), glyphs);
        }
        let cursor_row = i32::try_from(self.cursor).unwrap_or(0) * OPTION_HEIGHT_PX;
        self.chrome.draw_text(
            fb,
            window,
            (CURSOR_ORIGIN.0, CURSOR_ORIGIN.1 + cursor_row),
            &self.cursor_glyphs,
        );
    }

    fn draw_yes_no(&self, fb: &mut Framebuffer, menu: &YesNoMenu) {
        let window = (
            YES_NO_TILEMAP_LEFT,
            YES_NO_TILEMAP_TOP,
            YES_NO_WIDTH,
            YES_NO_HEIGHT,
        );
        self.chrome
            .draw_window(fb, window.0, window.1, window.2, window.3);
        self.chrome
            .draw_text(fb, window, YES_NO_LABEL_ORIGIN, &self.yes_no_glyphs);
        let row = i32::from(menu.cursor) * OPTION_HEIGHT_PX;
        self.chrome.draw_text(
            fb,
            window,
            (YES_NO_CURSOR_ORIGIN.0, YES_NO_CURSOR_ORIGIN.1 + row),
            &self.cursor_glyphs,
        );
    }
}

/// Loads `source`'s pack and opens a start menu at `cursor`, bordered with
/// `window_frame` (the live save's `optionsWindowFrameType`).
///
/// # Errors
///
/// Returns [`StartMenuError`] when the pack fails to load, a required entry
/// is missing or of the wrong kind, the start-menu message inventory is
/// malformed, a packed message does not decode, or the font glyph sheet fails
/// to decode. No text is substituted for a message the pack cannot supply.
pub(crate) fn open(
    source: &crate::pack_source::PackSource,
    cursor: usize,
    window_frame: u8,
) -> Result<StartMenu, StartMenuError> {
    let pack = source.load()?;
    Ok(StartMenu::assemble(
        StartMenuChrome::from_pack(&pack, window_frame)?,
        StartMenuMessages::from_pack(&pack)?,
        cursor,
    ))
}

/// Builds a [`StartMenu`] over blank chrome, with the cursor on BAG.
#[cfg(test)]
pub(crate) fn synthetic_start_menu() -> StartMenu {
    synthetic_start_menu_at(0)
}

/// The invented start-menu messages of
/// [`crate::pack_test_support::invented_start_menu_messages`], decoded the way
/// [`open`] decodes the pack's.
#[cfg(test)]
pub(crate) fn invented_messages() -> StartMenuMessages {
    let bytes = crate::pack_test_support::invented_start_menu_message_payload();
    let table = assets::pack::StartMenuMessageTable::decode(&bytes)
        .expect("the invented inventory is a valid table");
    StartMenuMessages::from_table(&table).expect("the invented messages decode")
}

/// [`synthetic_start_menu`], with the cursor seeded at a chosen position.
#[cfg(test)]
pub(crate) fn synthetic_start_menu_at(cursor: usize) -> StartMenu {
    StartMenu::assemble(StartMenuChrome::synthetic(), invented_messages(), cursor)
}

#[cfg(test)]
mod dialog_timing_tests;
#[cfg(test)]
mod framebuffer_tests;
#[cfg(test)]
mod message_pack_tests;
#[cfg(test)]
pub(crate) mod pack_fixture;
#[cfg(test)]
mod palette_tests;
#[cfg(test)]
mod save_input_tests;
#[cfg(test)]
mod take_mail_tests;
#[cfg(test)]
mod test_support;
