//! Token-stream validation shared by the raw text schemas.
//!
//! A stream is one charmap token sequence ending in `EOS` (`0xFF`), as
//! upstream's `_()` strings assemble. Validation walks token boundaries so an
//! `0xFF` control argument is not mistaken for the terminator.

const EOS: u8 = 0xFF;

/// Operand bytes following an extended-control (`0xFC`) subcode, per the
/// charmap (`charmap.txt:413-436`); `None` for an unassigned subcode.
const fn ext_ctrl_operands(sub: u8) -> Option<usize> {
    match sub {
        0x00 | 0x07 | 0x09 | 0x0A | 0x0F | 0x15..=0x18 => Some(0),
        0x01..=0x03 | 0x05 | 0x06 | 0x08 | 0x0C..=0x0E | 0x11..=0x14 => Some(1),
        0x0B | 0x10 => Some(2),
        0x04 => Some(3),
        _ => None,
    }
}

/// Why [`token_width`] cannot size a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenWidthError {
    /// The slice ends inside the control sequence its lead byte opens.
    Incomplete,
    /// An extended control (`0xFC`) names a subcode the charmap does not assign.
    UnknownExtended,
}

impl TokenWidthError {
    /// The reason a schema reports for this fault.
    const fn message(self) -> &'static str {
        match self {
            Self::Incomplete => "incomplete control sequence",
            Self::UnknownExtended => "unknown extended control",
        }
    }
}

/// The width in bytes of the token at the start of `bytes`: the single source
/// of control-code operand counts for the pack schemas and the ROM importer.
///
/// A placeholder, dynamic, keypad-icon, or extra-symbol lead (`0xFD`,
/// `0xF7`..=`0xF9`) takes one operand byte, an extended control (`0xFC`) takes
/// its subcode plus the operands the charmap gives, and every other byte,
/// `EOS` included, is one wide. An operand may hold `0xFF`, so a walker steps
/// by this width rather than scanning for the terminator.
///
/// # Errors
///
/// [`TokenWidthError::Incomplete`] if `bytes` is empty or ends before the
/// sequence does; [`TokenWidthError::UnknownExtended`] for an unassigned
/// extended-control subcode, which has no width to step by.
pub fn token_width(bytes: &[u8]) -> Result<usize, TokenWidthError> {
    let Some(&lead) = bytes.first() else {
        return Err(TokenWidthError::Incomplete);
    };
    let width = match lead {
        0xFD | 0xF7..=0xF9 => 2,
        0xFC => {
            let sub = *bytes.get(1).ok_or(TokenWidthError::Incomplete)?;
            2 + ext_ctrl_operands(sub).ok_or(TokenWidthError::UnknownExtended)?
        }
        _ => 1,
    };
    if width > bytes.len() {
        return Err(TokenWidthError::Incomplete);
    }
    Ok(width)
}

/// Walks token boundaries so an `0xFF` control argument is not mistaken for `EOS`.
pub(super) fn validate_string(stream: &[u8]) -> Result<(), &'static str> {
    // `encode` writes each length as a u32, so a longer stream could not round-trip.
    if u32::try_from(stream.len()).is_err() {
        return Err("stream is longer than the wire format can store");
    }
    if string_len(stream)? == stream.len() {
        Ok(())
    } else {
        Err("bytes follow the terminator")
    }
}

/// The length of the token string at the start of `bytes`, `EOS` included.
///
/// Walks token boundaries like [`validate_string`] but accepts bytes after the
/// terminator, so a fixed-width ROM row can be split into its string and its
/// padding.
pub(super) fn string_len(bytes: &[u8]) -> Result<usize, &'static str> {
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte == EOS {
            return Ok(i + 1);
        }
        i += token_len(bytes, i)?;
    }
    Err("missing terminator")
}

/// The width of the non-`EOS` token starting at `bytes[at]`.
fn token_len(bytes: &[u8], at: usize) -> Result<usize, &'static str> {
    token_width(&bytes[at..]).map_err(TokenWidthError::message)
}

/// Whether the token string `stream` holds the `{PLAYER}` placeholder token
/// (`FD 01` in the charmap) at a token boundary, so the same two bytes inside
/// an extended-control argument do not count.
///
/// A malformed stream reports `false`; [`validate_string`] names the fault.
pub(super) fn has_player_placeholder(stream: &[u8]) -> bool {
    const PLAYER: [u8; 2] = [0xFD, 0x01];
    let mut i = 0;
    while let Some(&byte) = stream.get(i) {
        if byte == EOS {
            return false;
        }
        if stream[i..].starts_with(&PLAYER) {
            return true;
        }
        match token_len(stream, i) {
            Ok(width) => i += width,
            Err(_) => return false,
        }
    }
    false
}
