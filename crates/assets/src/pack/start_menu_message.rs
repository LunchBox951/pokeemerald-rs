//! Typed start-menu message table (upstream `data/text/save.inc` and
//! `src/strings.c`).
//!
//! The payload holds the raw charmap token stream of each of the twelve
//! messages the start menu prints: the six save-dialog labels and the six
//! take-mail strings. Every stream ends in `EOS` (`0xFF`), whether the assembler's
//! `$` or the `_()` macro supplied it. Page and scroll controls, pause
//! controls and the `{PLAYER}` placeholder (`FD 01`) stay tokens; this module
//! validates and returns bytes, and neither sequences dialog nor substitutes a
//! name. The record is a narrow fixed inventory, not a general text store.
//!
//! The pack id is private so callers cannot request other assets through this
//! type. A hand-built or corrupt pack bypasses extraction, so
//! [`AssetPack::start_menu_messages`] validates the whole payload on each call.
//!
//! # Canonical encoding
//!
//! Little-endian. Header: magic `SMMT`, `schema_version: u16` (1),
//! `record_count: u16` (12). Then one record per message in
//! [`StartMenuMessage::ALL`] order, each `key_len: u16`, the UTF-8 upstream
//! symbol, `byte_len: u32`, `bytes`. A decoder refuses records in any other
//! order.

use std::fmt;

use super::keyed_records::{
    decode_records, encode_records, first_out_of_order, impl_from_codec_error,
};
use super::text_tokens::{has_player_placeholder, validate_string};
use super::{AssetPack, PackError};

const TABLE_PACK_ID: &str = "start-menu-message/table";
const MAGIC: [u8; 4] = *b"SMMT";
const SCHEMA_VERSION: u16 = 1;

/// The number of start-menu messages.
pub const START_MENU_MESSAGE_COUNT: usize = StartMenuMessage::ALL.len();

/// One of the twelve start-menu messages, keyed by its upstream symbol.
///
/// Variants are declared in canonical (lexicographic by symbol) record order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMenuMessage {
    /// `gText_AlreadySavedFile` (`data/text/save.inc`).
    AlreadySavedFile,
    /// `gText_BagFullCouldNotRemoveItem` (`src/strings.c`).
    BagFullCouldNotRemoveItem,
    /// `gText_ConfirmSave` (`data/text/save.inc`).
    ConfirmSave,
    /// `gText_DifferentSaveFile` (`data/text/save.inc`).
    DifferentSaveFile,
    /// `gText_MailMessageWillBeLost` (`src/strings.c`).
    MailMessageWillBeLost,
    /// `gText_MailSentToPC` (`src/strings.c`).
    MailSentToPc,
    /// `gText_MailTakenFromPkmn` (`src/strings.c`).
    MailTakenFromPkmn,
    /// `gText_PCMailboxFull` (`src/strings.c`).
    PcMailboxFull,
    /// `gText_PlayerSavedGame` (`data/text/save.inc`).
    PlayerSavedGame,
    /// `gText_SaveError` (`data/text/save.inc`).
    SaveError,
    /// `gText_SavingDontTurnOff` (`data/text/save.inc`).
    SavingDontTurnOff,
    /// `gText_SendMailToPC` (`src/strings.c`).
    SendMailToPc,
}

impl StartMenuMessage {
    /// Every message, in canonical record order.
    pub const ALL: [Self; 12] = [
        Self::AlreadySavedFile,
        Self::BagFullCouldNotRemoveItem,
        Self::ConfirmSave,
        Self::DifferentSaveFile,
        Self::MailMessageWillBeLost,
        Self::MailSentToPc,
        Self::MailTakenFromPkmn,
        Self::PcMailboxFull,
        Self::PlayerSavedGame,
        Self::SaveError,
        Self::SavingDontTurnOff,
        Self::SendMailToPc,
    ];

    /// The upstream symbol the record is keyed by.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::AlreadySavedFile => "gText_AlreadySavedFile",
            Self::BagFullCouldNotRemoveItem => "gText_BagFullCouldNotRemoveItem",
            Self::ConfirmSave => "gText_ConfirmSave",
            Self::DifferentSaveFile => "gText_DifferentSaveFile",
            Self::MailMessageWillBeLost => "gText_MailMessageWillBeLost",
            Self::MailSentToPc => "gText_MailSentToPC",
            Self::MailTakenFromPkmn => "gText_MailTakenFromPkmn",
            Self::PcMailboxFull => "gText_PCMailboxFull",
            Self::PlayerSavedGame => "gText_PlayerSavedGame",
            Self::SaveError => "gText_SaveError",
            Self::SavingDontTurnOff => "gText_SavingDontTurnOff",
            Self::SendMailToPc => "gText_SendMailToPC",
        }
    }

    /// Whether the message must hold the `{PLAYER}` placeholder token.
    #[must_use]
    pub const fn needs_player_name(self) -> bool {
        matches!(self, Self::PlayerSavedGame)
    }

    /// The message's inventory position, which is its record position.
    const fn position(self) -> usize {
        self as usize
    }

    fn from_symbol(symbol: &[u8]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|message| message.symbol().as_bytes() == symbol)
    }
}

/// A structural failure decoding, building, or querying a
/// [`StartMenuMessageTable`]. Positions index [`StartMenuMessage::ALL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMenuMessageError {
    /// The payload does not begin with the `SMMT` magic.
    BadMagic,
    /// The schema version is not 1.
    UnsupportedVersion(u16),
    /// The record count differs from the fixed inventory size.
    HeaderMismatch {
        /// Stored record count.
        found: u16,
    },
    /// The payload ends inside a header, record header, or record body.
    Truncated,
    /// Bytes follow the last record.
    TrailingBytes,
    /// A record's key names no inventory message.
    UnknownMessage,
    /// Two records carry the same message.
    DuplicateMessage {
        /// Inventory position of the repeated message.
        position: usize,
    },
    /// An inventory message has no record.
    MissingMessage {
        /// Inventory position of the first absent message.
        position: usize,
    },
    /// A record is not at its message's canonical position.
    OutOfOrder {
        /// Record position that holds the wrong message.
        position: usize,
    },
    /// A record's token stream is not one well-formed `EOS`-terminated string.
    MalformedString {
        /// Inventory position of the message.
        position: usize,
        /// What is wrong.
        detail: &'static str,
    },
    /// A message that prints the player's name holds no `{PLAYER}` token.
    MissingPlayerPlaceholder {
        /// Inventory position of the message.
        position: usize,
    },
}

impl fmt::Display for StartMenuMessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "missing `SMMT` magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported schema version {v}"),
            Self::HeaderMismatch { found } => {
                write!(f, "record count is {found}, not the inventory size")
            }
            Self::Truncated => write!(f, "payload is truncated"),
            Self::TrailingBytes => write!(f, "bytes follow the last record"),
            Self::UnknownMessage => write!(f, "a record names no inventory message"),
            Self::DuplicateMessage { position } => {
                write!(
                    f,
                    "message {} is duplicated",
                    StartMenuMessage::ALL[*position].symbol()
                )
            }
            Self::MissingMessage { position } => {
                write!(
                    f,
                    "message {} is missing",
                    StartMenuMessage::ALL[*position].symbol()
                )
            }
            Self::OutOfOrder { position } => {
                write!(f, "record {position} is not at its canonical position")
            }
            Self::MalformedString { position, detail } => {
                write!(
                    f,
                    "message {}: {detail}",
                    StartMenuMessage::ALL[*position].symbol()
                )
            }
            Self::MissingPlayerPlaceholder { position } => {
                write!(
                    f,
                    "message {} holds no player placeholder token",
                    StartMenuMessage::ALL[*position].symbol()
                )
            }
        }
    }
}

impl std::error::Error for StartMenuMessageError {}

impl_from_codec_error!(StartMenuMessageError);

/// The twelve start-menu messages as charmap token streams.
///
/// Each stream ends in `EOS`; controls are tokens, not text.
/// [`AssetPack::start_menu_messages`] yields one validated against the whole
/// inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartMenuMessageTable<'a> {
    streams: [&'a [u8]; START_MENU_MESSAGE_COUNT],
}

impl<'a> StartMenuMessageTable<'a> {
    /// The token stream of `message`, `EOS` included.
    #[must_use]
    pub const fn tokens(&self, message: StartMenuMessage) -> &'a [u8] {
        self.streams[message.position()]
    }

    /// Build a table from `(upstream symbol, stream)` items in any order.
    ///
    /// # Errors
    ///
    /// Any [`StartMenuMessageError`] naming an unknown, duplicate, missing, or
    /// malformed record.
    pub fn from_entries<'k>(
        items: impl IntoIterator<Item = (&'k str, &'a [u8])>,
    ) -> Result<Self, StartMenuMessageError> {
        Self::build(
            items
                .into_iter()
                .map(|(symbol, stream)| (symbol.as_bytes(), stream)),
        )
    }

    fn build<'k>(
        items: impl IntoIterator<Item = (&'k [u8], &'a [u8])>,
    ) -> Result<Self, StartMenuMessageError> {
        let mut streams: [Option<&'a [u8]>; START_MENU_MESSAGE_COUNT] =
            [None; START_MENU_MESSAGE_COUNT];
        for (symbol, stream) in items {
            let message = StartMenuMessage::from_symbol(symbol)
                .ok_or(StartMenuMessageError::UnknownMessage)?;
            let position = message.position();
            if streams[position].is_some() {
                return Err(StartMenuMessageError::DuplicateMessage { position });
            }
            validate_string(stream)
                .map_err(|detail| StartMenuMessageError::MalformedString { position, detail })?;
            if message.needs_player_name() && !has_player_placeholder(stream) {
                return Err(StartMenuMessageError::MissingPlayerPlaceholder { position });
            }
            streams[position] = Some(stream);
        }
        let mut filled = [&[][..]; START_MENU_MESSAGE_COUNT];
        for (position, slot) in streams.into_iter().enumerate() {
            filled[position] = slot.ok_or(StartMenuMessageError::MissingMessage { position })?;
        }
        Ok(Self { streams: filled })
    }

    /// Strictly decode the canonical encoding.
    ///
    /// # Errors
    ///
    /// Any [`StartMenuMessageError`]; nothing is repaired, and records out of
    /// canonical order are refused.
    pub fn decode(bytes: &'a [u8]) -> Result<Self, StartMenuMessageError> {
        let records = decode_records(bytes, MAGIC, SCHEMA_VERSION, START_MENU_MESSAGE_COUNT)?;
        let table = Self::build(records.iter().copied())?;
        if let Some(position) = first_out_of_order(
            &records,
            StartMenuMessage::ALL.map(|message| message.symbol().as_bytes()),
        ) {
            return Err(StartMenuMessageError::OutOfOrder { position });
        }
        Ok(table)
    }

    /// The canonical encoding, independent of construction order.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        encode_records(
            MAGIC,
            SCHEMA_VERSION,
            StartMenuMessage::ALL
                .into_iter()
                .zip(self.streams)
                .map(|(message, stream)| (message.symbol().as_bytes(), stream)),
        )
    }
}

impl AssetPack {
    /// The validated start-menu message token table.
    ///
    /// # Errors
    ///
    /// [`PackError::UnknownAsset`] or [`PackError::WrongKind`] for a missing or
    /// non-raw entry; [`PackError::StartMenuMessageDecode`] when the payload is
    /// truncated, malformed, sparse, duplicated, out of order, has an
    /// unterminated string, or lacks the player placeholder where a message
    /// needs it.
    pub fn start_menu_messages(&self) -> Result<StartMenuMessageTable<'_>, PackError> {
        let bytes = self.raw(TABLE_PACK_ID)?;
        StartMenuMessageTable::decode(bytes).map_err(|source| PackError::StartMenuMessageDecode {
            id: TABLE_PACK_ID.to_owned(),
            source,
        })
    }
}
