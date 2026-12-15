//! The twelve start-menu messages, decoded from the pack's
//! `start-menu-message/table` entry.
//!
//! [`StartMenuMessages`] owns the token streams. [`StartMenuMessages::from_pack`]
//! reads the validated inventory through
//! [`assets::pack::AssetPack::start_menu_messages`] and decodes every stream
//! with [`engine::text::decode`] when the menu opens, so a missing, wrong-kind,
//! malformed, or undecodable table is an error then and never partway through a
//! dialog. The crate holds no text of its own to fall back on.
//!
//! Page clears, scrolls, pauses, and the player-name placeholder stay tokens;
//! the dialogs sequence them and [`super::save_dialog`] substitutes the name
//! each time a message opens.

use assets::pack::{AssetPack, StartMenuMessage, StartMenuMessageTable};
use engine::text::{decode, TextError, Token};

use super::StartMenuError;

/// A message `CursorCb_TakeMail` shows (`pokeemerald/src/strings.c:387-400`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailMessage {
    /// `gText_SendMailToPC`.
    SendMailToPc,
    /// `gText_MailMessageWillBeLost`.
    MessageWillBeLost,
    /// `gText_MailSentToPC`.
    SentToPc,
    /// `gText_PCMailboxFull`.
    MailboxFull,
    /// `gText_MailTakenFromPkmn`.
    TakenFromPokemon,
    /// `gText_BagFullCouldNotRemoveItem`, what `BufferBagFullCantTakeItemMessage`
    /// puts in `gStringVar4`.
    BagFull,
}

impl MailMessage {
    /// The packed inventory entry this message is read from.
    const fn key(self) -> StartMenuMessage {
        match self {
            Self::SendMailToPc => StartMenuMessage::SendMailToPc,
            Self::MessageWillBeLost => StartMenuMessage::MailMessageWillBeLost,
            Self::SentToPc => StartMenuMessage::MailSentToPc,
            Self::MailboxFull => StartMenuMessage::PcMailboxFull,
            Self::TakenFromPokemon => StartMenuMessage::MailTakenFromPkmn,
            Self::BagFull => StartMenuMessage::BagFullCouldNotRemoveItem,
        }
    }
}

/// Prompt or status message shown by the save dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SaveMessage {
    ConfirmSave,
    AlreadySavedFile,
    DifferentSaveFile,
    Saving,
    PlayerSavedGame,
    SaveError,
}

impl SaveMessage {
    /// The packed inventory entry this message is read from.
    const fn key(self) -> StartMenuMessage {
        match self {
            Self::ConfirmSave => StartMenuMessage::ConfirmSave,
            Self::AlreadySavedFile => StartMenuMessage::AlreadySavedFile,
            Self::DifferentSaveFile => StartMenuMessage::DifferentSaveFile,
            Self::Saving => StartMenuMessage::SavingDontTurnOff,
            Self::PlayerSavedGame => StartMenuMessage::PlayerSavedGame,
            Self::SaveError => StartMenuMessage::SaveError,
        }
    }
}

/// The start menu's messages as decoded tokens, each ending in
/// [`Token::End`], placeholders unexpanded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartMenuMessages {
    /// One decoded stream per [`StartMenuMessage::ALL`] entry, in that order.
    decoded: Vec<Vec<Token>>,
}

impl StartMenuMessages {
    /// Reads and decodes the pack's start-menu message inventory.
    ///
    /// # Errors
    ///
    /// [`StartMenuError::Pack`] when the entry is missing, is not a raw entry,
    /// or fails the inventory's validation; [`StartMenuError::Text`] when a
    /// stream is not printable Gen-3 text.
    pub(super) fn from_pack(pack: &AssetPack) -> Result<Self, StartMenuError> {
        Self::from_table(&pack.start_menu_messages()?).map_err(StartMenuError::Text)
    }

    /// Decodes every message of a validated `table`.
    ///
    /// # Errors
    ///
    /// The first [`TextError`] from a stream that does not decode.
    pub(super) fn from_table(table: &StartMenuMessageTable<'_>) -> Result<Self, TextError> {
        let decoded = StartMenuMessage::ALL
            .into_iter()
            .map(|message| decode(table.tokens(message)))
            .collect::<Result<_, _>>()?;
        Ok(Self { decoded })
    }

    fn get(&self, message: StartMenuMessage) -> &[Token] {
        // `StartMenuMessage::ALL` is in discriminant order.
        &self.decoded[message as usize]
    }

    /// A save-dialog message's tokens, `{PLAYER}` unexpanded.
    pub(super) fn save(&self, message: SaveMessage) -> &[Token] {
        self.get(message.key())
    }

    /// A take-mail message's tokens.
    pub(crate) fn mail(&self, message: MailMessage) -> &[Token] {
        self.get(message.key())
    }

    /// The bag-full refusal as the ordinary TAKE ITEM field message shows it.
    ///
    /// Both flows print `gText_BagFullCouldNotRemoveItem`. The take-mail flow
    /// waits on the message's own pause control; the field message box adds its
    /// own final wait, so that control is dropped here.
    pub(crate) fn bag_full_for_field_message(&self) -> Vec<Token> {
        self.mail(MailMessage::BagFull)
            .iter()
            .filter(|token| {
                !matches!(
                    token,
                    Token::ExtCtrl { sub, .. }
                        if *sub == engine::text::EXT_CTRL_CODE_PAUSE_UNTIL_PRESS
                )
            })
            .cloned()
            .collect()
    }
}
