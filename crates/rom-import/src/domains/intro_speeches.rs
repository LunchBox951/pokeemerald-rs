//! The intro-speech token table: `intro-speech/table`.
//!
//! The assembler compiles each `.string` label in `data/text/birch_speech.inc`
//! and the C `_()` definition in `src/strings.c` as raw GBA charmap bytes
//! ending in `EOS` (`0xFF`). The ROM holds the eight messages of
//! [`INTRO_SPEECH_LABELS`] as bare strings the profile addresses one by one.
//! This reader takes each stream through its `EOS` and hands the lot to
//! [`IntroSpeechTable`], which validates the inventory (every label once,
//! every stream terminated, the `{PLAYER}` placeholder kept where a message
//! names the player) and owns the canonical encoding, so the checkout
//! extractor and this reader cannot drift on the wire format.
//!
//! A stream's end is its first `0xFF` at a token boundary, so a `0xFF`
//! control operand (`FC 08 FF FF` is `{PAUSE 255}` then `EOS`) does not end
//! it early; the shared `stream` helper walks the tokens. A control sequence
//! the charmap does not assign is a typed [`ImportError::IntroSpeech`] from
//! [`IntroSpeechTable`]'s own token walk, and one the image ends inside is
//! [`ImportError::Truncated`].
//!
//! Which bytes a root names is the profile's claim, not this reader's: a bare
//! address and label cannot tell two well-formed texts apart. `cargo xtask
//! gen-rom-profile` proves each root unique and byte-equal to the checkout
//! pack before it records it.

use assets::pack::{IntroSpeechTable, INTRO_SPEECH_COUNT, INTRO_SPEECH_LABELS};
use pack_format::{raw_entry, PackWriter};

use super::battle_messages::stream;
use crate::error::ImportError;
use crate::reader::{GbaPtr, RomReader};
use crate::rom::Rom;
use crate::roots::{IntroSpeechRoot, Roots};

/// The pack id this domain produces.
pub const PACK_ID: &str = "intro-speech/table";

/// Write the intro-speech table, if the profile records one.
///
/// A profile with no intro-speech roots writes nothing, like any other domain
/// with no roots. A profile with some is held to all of them.
///
/// # Errors
///
/// As [`decode_intro_speech_payload`].
pub(crate) fn write(rom: &Rom, roots: &Roots, writer: &mut PackWriter) -> Result<(), ImportError> {
    if roots.intro_speeches.is_empty() {
        return Ok(());
    }
    let payload = decode_intro_speech_payload(&rom.reader(), roots.intro_speeches)?;
    writer.push(raw_entry(PACK_ID.to_owned(), payload));
    Ok(())
}

/// The canonical `intro-speech/table` payload one set of roots yields.
///
/// Public so `cargo xtask gen-rom-profile` can run the importer's own reader
/// over a finished plan and compare it with the checkout pack.
///
/// # Errors
///
/// [`ImportError::StructMismatch`] if the roots are not exactly the
/// inventory's, in order, or one is unset; [`ImportError::Truncated`] if a
/// stream starts off the image or runs off it unterminated (including inside a
/// control sequence); [`ImportError::IntroSpeech`] if the schema rejects the
/// streams the ROM yields.
pub fn decode_intro_speech_payload(
    reader: &RomReader<'_>,
    roots: &[IntroSpeechRoot],
) -> Result<Vec<u8>, ImportError> {
    check_roots(roots)?;
    let mut streams = Vec::with_capacity(roots.len());
    for root in roots {
        streams.push((root.symbol, stream(reader, root.addr)?));
    }
    IntroSpeechTable::from_entries(streams)
        .map(|table| table.encode())
        .map_err(|source| ImportError::IntroSpeech {
            id: PACK_ID,
            source,
        })
}

/// Require exactly the inventory's roots, in order, each with an address.
fn check_roots(roots: &[IntroSpeechRoot]) -> Result<(), ImportError> {
    let mismatch = |field| ImportError::StructMismatch {
        root: PACK_ID,
        field,
    };
    if roots.len() != INTRO_SPEECH_COUNT {
        return Err(mismatch("intro speech roots"));
    }
    for (root, label) in roots.iter().zip(INTRO_SPEECH_LABELS) {
        if root.symbol != label {
            return Err(mismatch("intro speech symbol"));
        }
        if root.addr == GbaPtr::AT_BASE {
            return Err(mismatch("intro speech address"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
