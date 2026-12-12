//! Typed fresh-save message from Mom (upstream
//! `data/maps/LittlerootTown_BrendansHouse_1F/scripts.inc`,
//! `PlayersHouse_1F_Text_IsntItNiceInHere`).
//!
//! The payload holds that one message as its raw charmap token stream, ending
//! in `EOS` (`0xFF`) as the assembler's `$` terminator emits it. The player
//! placeholder stays the `{PLAYER}` control token (`FD 01`); this module
//! validates and returns bytes, and neither substitutes a name nor sequences
//! dialog. The record is a narrow interim for this one message, not a script
//! store: the addressed event-script contract (#1671) is where the label would
//! later be reached as a data symbol.
//!
//! The pack id is private so callers cannot request other assets through this
//! type. A hand-built or corrupt pack bypasses extraction, so
//! [`AssetPack::mom_fresh_save_message`] validates the whole payload on each
//! call.
//!
//! # Canonical encoding
//!
//! Little-endian. Header: magic `MFSM`, `schema_version: u16` (1),
//! `record_count: u16` (1). Then the single record: `key_len: u16`, the UTF-8
//! upstream label ([`MOM_FRESH_SAVE_MESSAGE_LABEL`]), `byte_len: u32`, `bytes`.

use std::fmt;

use super::text_tokens::{has_player_placeholder, validate_string};
use super::{AssetPack, PackError};

const TABLE_PACK_ID: &str = "mom-fresh-save-message/table";
const MAGIC: [u8; 4] = *b"MFSM";
const SCHEMA_VERSION: u16 = 1;
const RECORD_COUNT: u16 = 1;

/// The upstream message label the record is keyed by.
pub const MOM_FRESH_SAVE_MESSAGE_LABEL: &str = "PlayersHouse_1F_Text_IsntItNiceInHere";

/// A structural failure decoding or building a [`MomFreshSaveMessage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MomFreshSaveMessageError {
    /// The payload does not begin with the `MFSM` magic.
    BadMagic,
    /// The schema version is not 1.
    UnsupportedVersion(u16),
    /// The record count is not 1.
    HeaderMismatch {
        /// Stored record count.
        found: u16,
    },
    /// The payload ends inside the header or the record.
    Truncated,
    /// Bytes follow the record.
    TrailingBytes,
    /// The record's key is not [`MOM_FRESH_SAVE_MESSAGE_LABEL`].
    UnknownKey,
    /// The token stream is not one well-formed `EOS`-terminated string.
    MalformedString {
        /// What is wrong.
        detail: &'static str,
    },
    /// The token stream holds no `{PLAYER}` placeholder token.
    MissingPlayerPlaceholder,
}

impl fmt::Display for MomFreshSaveMessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "missing `MFSM` magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported schema version {v}"),
            Self::HeaderMismatch { found } => write!(f, "record count is {found}, not 1"),
            Self::Truncated => write!(f, "payload is truncated"),
            Self::TrailingBytes => write!(f, "bytes follow the record"),
            Self::UnknownKey => write!(f, "the record is not `{MOM_FRESH_SAVE_MESSAGE_LABEL}`"),
            Self::MalformedString { detail } => {
                write!(f, "`{MOM_FRESH_SAVE_MESSAGE_LABEL}`: {detail}")
            }
            Self::MissingPlayerPlaceholder => write!(
                f,
                "`{MOM_FRESH_SAVE_MESSAGE_LABEL}` holds no player placeholder token"
            ),
        }
    }
}

impl std::error::Error for MomFreshSaveMessageError {}

/// Mom's fresh-save message as a charmap token stream.
///
/// The stream ends in `EOS` and keeps the player placeholder as a token.
/// [`AssetPack::mom_fresh_save_message`] yields one validated from the pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MomFreshSaveMessage<'a> {
    stream: &'a [u8],
}

impl<'a> MomFreshSaveMessage<'a> {
    /// The message's token stream, `EOS` included.
    #[must_use]
    pub const fn tokens(&self) -> &'a [u8] {
        self.stream
    }

    /// Build the record from its token stream.
    ///
    /// # Errors
    ///
    /// [`MomFreshSaveMessageError::MalformedString`] for a stream that is not
    /// one terminated token string, or
    /// [`MomFreshSaveMessageError::MissingPlayerPlaceholder`] when it holds no
    /// player placeholder token.
    pub fn from_stream(stream: &'a [u8]) -> Result<Self, MomFreshSaveMessageError> {
        validate_string(stream)
            .map_err(|detail| MomFreshSaveMessageError::MalformedString { detail })?;
        if !has_player_placeholder(stream) {
            return Err(MomFreshSaveMessageError::MissingPlayerPlaceholder);
        }
        Ok(Self { stream })
    }

    /// Strictly decode the canonical encoding.
    ///
    /// # Errors
    ///
    /// Any [`MomFreshSaveMessageError`]; nothing is repaired.
    pub fn decode(bytes: &'a [u8]) -> Result<Self, MomFreshSaveMessageError> {
        let mut reader = Reader { bytes, pos: 0 };
        if reader.take(MAGIC.len())? != MAGIC {
            return Err(MomFreshSaveMessageError::BadMagic);
        }
        let version = reader.u16()?;
        if version != SCHEMA_VERSION {
            return Err(MomFreshSaveMessageError::UnsupportedVersion(version));
        }
        let count = reader.u16()?;
        if count != RECORD_COUNT {
            return Err(MomFreshSaveMessageError::HeaderMismatch { found: count });
        }
        let key_len = usize::from(reader.u16()?);
        let key = reader.take(key_len)?;
        let len =
            usize::try_from(reader.u32()?).map_err(|_| MomFreshSaveMessageError::Truncated)?;
        let stream = reader.take(len)?;
        if reader.pos != bytes.len() {
            return Err(MomFreshSaveMessageError::TrailingBytes);
        }
        if key != MOM_FRESH_SAVE_MESSAGE_LABEL.as_bytes() {
            return Err(MomFreshSaveMessageError::UnknownKey);
        }
        Self::from_stream(stream)
    }

    /// The canonical encoding.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.stream.len() + 64);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&SCHEMA_VERSION.to_le_bytes());
        out.extend_from_slice(&RECORD_COUNT.to_le_bytes());
        out.extend_from_slice(
            &u16::try_from(MOM_FRESH_SAVE_MESSAGE_LABEL.len())
                .unwrap_or(u16::MAX)
                .to_le_bytes(),
        );
        out.extend_from_slice(MOM_FRESH_SAVE_MESSAGE_LABEL.as_bytes());
        out.extend_from_slice(
            &u32::try_from(self.stream.len())
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        out.extend_from_slice(self.stream);
        out
    }
}

impl AssetPack {
    /// The validated fresh-save message token record.
    ///
    /// # Errors
    ///
    /// [`PackError::UnknownAsset`] or [`PackError::WrongKind`] for a missing or
    /// non-raw entry; [`PackError::MomFreshSaveMessageDecode`] when the payload
    /// is truncated, malformed, keyed wrongly, unterminated, or holds no player
    /// placeholder.
    pub fn mom_fresh_save_message(&self) -> Result<MomFreshSaveMessage<'_>, PackError> {
        let bytes = self.raw(TABLE_PACK_ID)?;
        MomFreshSaveMessage::decode(bytes).map_err(|source| PackError::MomFreshSaveMessageDecode {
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
    fn take(&mut self, len: usize) -> Result<&'a [u8], MomFreshSaveMessageError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(MomFreshSaveMessageError::Truncated)?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(MomFreshSaveMessageError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn u16(&mut self) -> Result<u16, MomFreshSaveMessageError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, MomFreshSaveMessageError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}
