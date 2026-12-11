//! Typed intro-speech table: the eight messages the new-game intro displays
//! today (upstream `data/text/birch_speech.inc` and `src/strings.c`). The
//! gender-selection prompt and the unused `gText_Birch_Pokemon` are not part
//! of it.
//!
//! The payload holds the raw charmap token stream of each message, ending in
//! `EOS` (`0xFF`) as the assembler's `$` and the `_()` macro terminate it.
//! Control sequences and the `{PLAYER}` placeholder stay tokens: the module
//! validates and returns bytes, and neither sequences dialog nor substitutes a
//! name. Records are keyed by the upstream symbol and held in
//! [`INTRO_SPEECH_LABELS`] order, the order the intro shows them.
//!
//! The pack id is private so callers cannot request other assets through this
//! type. A hand-built or corrupt pack bypasses extraction, so
//! [`AssetPack::intro_speeches`] validates the whole payload on each call.
//!
//! # Canonical encoding
//!
//! Little-endian. Header: magic `INSP`, `schema_version: u16` (1),
//! `record_count: u16` (8). Then one record per label in
//! [`INTRO_SPEECH_LABELS`] order, each `key_len: u16`, the UTF-8 symbol,
//! `byte_len: u32`, `bytes`. A decoder refuses records in any other order.

use std::fmt;

use super::text_tokens::{has_player_placeholder, validate_string};
use super::{AssetPack, PackError};

const TABLE_PACK_ID: &str = "intro-speech/table";
const MAGIC: [u8; 4] = *b"INSP";
const SCHEMA_VERSION: u16 = 1;
const HEADER_BYTES: usize = 8;

/// The number of intro messages.
pub const INTRO_SPEECH_COUNT: usize = INTRO_SPEECH_LABELS.len();

/// The upstream symbols whose messages the table holds, in canonical (display)
/// record order.
pub const INTRO_SPEECH_LABELS: [&str; 8] = [
    "gText_Birch_Welcome",
    "gText_ThisIsAPokemon",
    "gText_Birch_MainSpeech",
    "gText_Birch_AndYouAre",
    "gText_Birch_WhatsYourName",
    "gText_Birch_SoItsPlayer",
    "gText_Birch_YourePlayer",
    "gText_Birch_AreYouReady",
];

/// Whether the message at `position` addresses the player by name, so its
/// stream must keep the `{PLAYER}` placeholder rather than a baked-in name.
const fn needs_player(position: usize) -> bool {
    matches!(position, 5 | 6)
}

/// A structural failure decoding, building, or querying an
/// [`IntroSpeechTable`]. Positions index [`INTRO_SPEECH_LABELS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntroSpeechError {
    /// The payload does not begin with the `INSP` magic.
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
    UnknownLabel,
    /// Two records carry the same label.
    DuplicateLabel {
        /// Inventory position of the repeated label.
        position: usize,
    },
    /// An inventory label has no record.
    MissingLabel {
        /// Inventory position of the first absent label.
        position: usize,
    },
    /// A record is not at its label's canonical position.
    OutOfOrder {
        /// Record position that holds the wrong label.
        position: usize,
    },
    /// A record's token stream is not one well-formed `EOS`-terminated string.
    MalformedString {
        /// Inventory position of the label.
        position: usize,
        /// What is wrong.
        detail: &'static str,
    },
    /// A message that addresses the player by name has no `{PLAYER}` token.
    MissingPlayerPlaceholder {
        /// Inventory position of the label.
        position: usize,
    },
}

impl fmt::Display for IntroSpeechError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "missing `INSP` magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported schema version {v}"),
            Self::HeaderMismatch { found } => {
                write!(f, "record count is {found}, not the inventory size")
            }
            Self::Truncated => write!(f, "payload is truncated"),
            Self::TrailingBytes => write!(f, "bytes follow the last record"),
            Self::UnknownLabel => write!(f, "a record names no inventory message"),
            Self::DuplicateLabel { position } => {
                write!(
                    f,
                    "message {} is duplicated",
                    INTRO_SPEECH_LABELS[*position]
                )
            }
            Self::MissingLabel { position } => {
                write!(f, "message {} is missing", INTRO_SPEECH_LABELS[*position])
            }
            Self::OutOfOrder { position } => {
                write!(f, "record {position} is not at its canonical position")
            }
            Self::MalformedString { position, detail } => {
                write!(f, "message {}: {detail}", INTRO_SPEECH_LABELS[*position])
            }
            Self::MissingPlayerPlaceholder { position } => {
                write!(
                    f,
                    "message {} has no player placeholder",
                    INTRO_SPEECH_LABELS[*position]
                )
            }
        }
    }
}

impl std::error::Error for IntroSpeechError {}

/// The eight intro messages, as charmap token streams.
///
/// Each stream ends in `EOS`; controls and `{PLAYER}` are tokens, not text.
/// [`AssetPack::intro_speeches`] yields one validated against the whole
/// inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntroSpeechTable<'a> {
    streams: [&'a [u8]; INTRO_SPEECH_COUNT],
}

impl<'a> IntroSpeechTable<'a> {
    /// The token stream of `label`, `EOS` included, or `None` for a symbol
    /// outside [`INTRO_SPEECH_LABELS`].
    #[must_use]
    pub fn speech(&self, label: &str) -> Option<&'a [u8]> {
        position(label.as_bytes()).map(|position| self.streams[position])
    }

    /// Build a table from `(symbol, stream)` items in any order.
    ///
    /// # Errors
    ///
    /// Any [`IntroSpeechError`] naming an unknown, duplicate, missing, or
    /// malformed record.
    pub fn from_entries<'k>(
        items: impl IntoIterator<Item = (&'k str, &'a [u8])>,
    ) -> Result<Self, IntroSpeechError> {
        Self::build(
            items
                .into_iter()
                .map(|(label, stream)| (label.as_bytes(), stream)),
        )
    }

    fn build<'k>(
        items: impl IntoIterator<Item = (&'k [u8], &'a [u8])>,
    ) -> Result<Self, IntroSpeechError> {
        let mut streams: [Option<&'a [u8]>; INTRO_SPEECH_COUNT] = [None; INTRO_SPEECH_COUNT];
        for (label, stream) in items {
            let position = position(label).ok_or(IntroSpeechError::UnknownLabel)?;
            if streams[position].is_some() {
                return Err(IntroSpeechError::DuplicateLabel { position });
            }
            validate_string(stream)
                .map_err(|detail| IntroSpeechError::MalformedString { position, detail })?;
            if needs_player(position) && !has_player_placeholder(stream) {
                return Err(IntroSpeechError::MissingPlayerPlaceholder { position });
            }
            streams[position] = Some(stream);
        }
        let mut filled = [&[][..]; INTRO_SPEECH_COUNT];
        for (position, slot) in streams.into_iter().enumerate() {
            filled[position] = slot.ok_or(IntroSpeechError::MissingLabel { position })?;
        }
        Ok(Self { streams: filled })
    }

    /// Strictly decode the canonical encoding.
    ///
    /// # Errors
    ///
    /// Any [`IntroSpeechError`]; nothing is repaired, and records out of
    /// canonical order are refused.
    pub fn decode(bytes: &'a [u8]) -> Result<Self, IntroSpeechError> {
        let mut reader = Reader { bytes, pos: 0 };
        if reader.take(MAGIC.len())? != MAGIC {
            return Err(IntroSpeechError::BadMagic);
        }
        let version = reader.u16()?;
        if version != SCHEMA_VERSION {
            return Err(IntroSpeechError::UnsupportedVersion(version));
        }
        let count = reader.u16()?;
        if usize::from(count) != INTRO_SPEECH_COUNT {
            return Err(IntroSpeechError::HeaderMismatch { found: count });
        }
        let mut records = Vec::with_capacity(INTRO_SPEECH_COUNT);
        for _ in 0..INTRO_SPEECH_COUNT {
            let key_len = usize::from(reader.u16()?);
            let key = reader.take(key_len)?;
            let len = usize::try_from(reader.u32()?).map_err(|_| IntroSpeechError::Truncated)?;
            records.push((key, reader.take(len)?));
        }
        if reader.pos != bytes.len() {
            return Err(IntroSpeechError::TrailingBytes);
        }
        let table = Self::build(records.iter().copied())?;
        for (at, (key, _)) in records.iter().enumerate() {
            if *key != INTRO_SPEECH_LABELS[at].as_bytes() {
                return Err(IntroSpeechError::OutOfOrder { position: at });
            }
        }
        Ok(table)
    }

    /// The canonical encoding, independent of construction order.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_BYTES);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&SCHEMA_VERSION.to_le_bytes());
        out.extend_from_slice(
            &u16::try_from(INTRO_SPEECH_COUNT)
                .unwrap_or(u16::MAX)
                .to_le_bytes(),
        );
        for (label, stream) in INTRO_SPEECH_LABELS.into_iter().zip(self.streams) {
            out.extend_from_slice(&u16::try_from(label.len()).unwrap_or(u16::MAX).to_le_bytes());
            out.extend_from_slice(label.as_bytes());
            out.extend_from_slice(
                &u32::try_from(stream.len())
                    .unwrap_or(u32::MAX)
                    .to_le_bytes(),
            );
            out.extend_from_slice(stream);
        }
        out
    }
}

fn position(label: &[u8]) -> Option<usize> {
    INTRO_SPEECH_LABELS
        .iter()
        .position(|known| known.as_bytes() == label)
}

impl AssetPack {
    /// The validated intro-speech token table.
    ///
    /// # Errors
    ///
    /// [`PackError::UnknownAsset`] or [`PackError::WrongKind`] for a missing or
    /// non-raw entry; [`PackError::IntroSpeechDecode`] when the payload is
    /// truncated, malformed, sparse, duplicated, out of order, has an
    /// unterminated string, or lacks `{PLAYER}` where a message needs it.
    pub fn intro_speeches(&self) -> Result<IntroSpeechTable<'_>, PackError> {
        let bytes = self.raw(TABLE_PACK_ID)?;
        IntroSpeechTable::decode(bytes).map_err(|source| PackError::IntroSpeechDecode {
            id: TABLE_PACK_ID.to_owned(),
            source,
        })
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], IntroSpeechError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(IntroSpeechError::Truncated)?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(IntroSpeechError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn u16(&mut self) -> Result<u16, IntroSpeechError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, IntroSpeechError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}
