//! The start-menu message token table: `start-menu-message/table`.
//!
//! The ROM holds the twelve [`StartMenuMessage`] strings as bare
//! `EOS`-terminated (`0xFF`) charmap streams the profile addresses one by one:
//! the six save-dialog labels sit back to back in one assembly block, the six
//! take-mail strings stand alone. This reader takes each stream through its
//! `EOS` and hands the lot to [`StartMenuMessageTable`], which validates the
//! inventory and owns the canonical encoding, so the checkout extractor and
//! this reader cannot drift on the wire format.
//!
//! A stream's end is its first `0xFF` at a token boundary, so a `0xFF`
//! control operand (`FC 08 FF FF` is `{PAUSE 255}` then `EOS`) does not end it
//! early; the shared `stream` helper walks the tokens. A control sequence the
//! charmap does not assign, or a missing `{PLAYER}` where a message needs one,
//! is a typed [`ImportError::StartMenuMessage`] from the table's own token
//! walk, and one the image ends inside is [`ImportError::Truncated`].

use assets::pack::{StartMenuMessage, StartMenuMessageTable};
use pack_format::{raw_entry, PackWriter};

use super::battle_messages::stream;
use crate::error::ImportError;
use crate::reader::{GbaPtr, RomReader};
use crate::rom::Rom;
use crate::roots::{Roots, StartMenuMessageRoot};

/// The pack id this domain produces.
pub const PACK_ID: &str = "start-menu-message/table";

/// Write the start-menu message table, if the profile records one.
///
/// A profile with no start-menu roots writes nothing, like any other domain
/// with no roots. A profile with some is held to all of them.
///
/// # Errors
///
/// As [`decode_start_menu_message_payload`].
pub(crate) fn write(rom: &Rom, roots: &Roots, writer: &mut PackWriter) -> Result<(), ImportError> {
    if roots.start_menu_messages.is_empty() {
        return Ok(());
    }
    let payload = decode_start_menu_message_payload(&rom.reader(), roots.start_menu_messages)?;
    writer.push(raw_entry(PACK_ID.to_owned(), payload));
    Ok(())
}

/// The canonical `start-menu-message/table` payload one set of roots yields.
///
/// Public so `cargo xtask gen-rom-profile` can run the importer's own reader
/// over a finished plan and compare it with the checkout pack, as it does for
/// the field-message table.
///
/// # Errors
///
/// [`ImportError::StructMismatch`] if the roots are not exactly the
/// inventory's, in order, or one is unset; [`ImportError::Truncated`] if a
/// stream runs off the image unterminated; [`ImportError::StartMenuMessage`]
/// if the schema rejects the streams the ROM yields.
pub fn decode_start_menu_message_payload(
    reader: &RomReader<'_>,
    roots: &[StartMenuMessageRoot],
) -> Result<Vec<u8>, ImportError> {
    check_roots(roots)?;
    let mut streams = Vec::with_capacity(roots.len());
    for (message, root) in StartMenuMessage::ALL.into_iter().zip(roots) {
        streams.push((message.symbol(), stream(reader, root.addr)?));
    }
    StartMenuMessageTable::from_entries(streams)
        .map(|table| table.encode())
        .map_err(|source| ImportError::StartMenuMessage {
            id: PACK_ID,
            source,
        })
}

/// Require exactly the inventory's roots, in order, each with an address.
fn check_roots(roots: &[StartMenuMessageRoot]) -> Result<(), ImportError> {
    let mismatch = |field| ImportError::StructMismatch {
        root: PACK_ID,
        field,
    };
    if roots.len() != StartMenuMessage::ALL.len() {
        return Err(mismatch("start-menu message roots"));
    }
    for (root, message) in roots.iter().zip(StartMenuMessage::ALL) {
        if root.symbol != message.symbol() {
            return Err(mismatch("start-menu message symbol"));
        }
        if root.addr == GbaPtr::AT_BASE {
            return Err(mismatch("start-menu message address"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
