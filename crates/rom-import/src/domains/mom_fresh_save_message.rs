//! Mom's fresh-save message: `mom-fresh-save-message/table`.
//!
//! The assembler compiles the `.string` label as raw GBA charmap bytes ending
//! in `EOS` (`0xFF`), with nothing around it. Text alone does not say which
//! script shows it: `PlayersHouse_1F_EventScript_EnterHouseMovingIn` opens
//! with the same `msgbox`, so the profile records the message and Mom's own
//! script, and this reader requires the script's `msgbox` to name the message.
//!
//! `msgbox` is `loadword 0, <text>` then `callstd MSGBOX_DEFAULT`, and Mom's
//! `msgbox` is the last command of a chain of guards that comes first, so the
//! witness is the whole of Mom's script up to and including it. Only the
//! chain's jump destinations are free; every opcode, variable, flag and
//! comparison is held to the one upstream assembles for
//! `PlayersHouse_1F_EventScript_Mom` (`data/scripts/players_house.inc`). The
//! witness is revision-specific on purpose: a changed script or revision fails
//! closed. [`MomFreshSaveMessage`] validates the stream and owns the canonical
//! encoding, so the checkout extractor and this reader cannot drift on the wire
//! format.

use assets::pack::MomFreshSaveMessageError;
use assets::MomFreshSaveMessage;
use pack_format::{raw_entry, PackWriter};

use super::battle_messages::stream;
use crate::error::ImportError;
use crate::reader::{GbaPtr, RomReader};
use crate::rom::Rom;
use crate::roots::{MomFreshSaveMessageRoot, Roots};

/// The pack id this domain produces.
pub const PACK_ID: &str = "mom-fresh-save-message/table";

/// One element of Mom's script: opcode and operand bytes the ROM must hold, or
/// a four-byte pointer operand it may hold anything in.
enum Step {
    Fixed(&'static [u8]),
    Pointer,
}

/// Mom's script from its first byte to its `msgbox` (`data/scripts/players_house.inc`,
/// `PlayersHouse_1F_EventScript_Mom`), in script bytes.
///
/// Opcodes are `data/script_cmd_table.inc`'s, operand widths
/// `asm/macros/event.inc`'s. `goto_if_eq var, value, dest` is
/// `compare_var_to_value var, value` (`0x21`, u16, u16) then `goto_if EQUAL,
/// dest` (`0x06`, `1`, pointer). `goto_if_set flag, dest` is `checkflag flag`
/// (`0x2B`, u16) then `goto_if TRUE, dest`. `msgbox text, MSGBOX_DEFAULT` is
/// `loadword 0, text` (`0x0F`, `0`, pointer) then `callstd 4` (`0x09`, `4`).
const STEPS: &[Step] = &[
    // lock, faceplayer
    Step::Fixed(&[0x6A, 0x5A]),
    // goto_if_eq VAR_LITTLEROOT_HOUSES_STATE_MAY (0x4082), 4
    Step::Fixed(&[0x21, 0x82, 0x40, 0x04, 0x00, 0x06, 0x01]),
    Step::Pointer,
    // goto_if_eq VAR_LITTLEROOT_HOUSES_STATE_BRENDAN (0x408C), 4
    Step::Fixed(&[0x21, 0x8C, 0x40, 0x04, 0x00, 0x06, 0x01]),
    Step::Pointer,
    // goto_if_set FLAG_HAS_MATCH_CALL (0x12F)
    Step::Fixed(&[0x2B, 0x2F, 0x01, 0x06, 0x01]),
    Step::Pointer,
    // goto_if_set FLAG_RESCUED_BIRCH (0x52)
    Step::Fixed(&[0x2B, 0x52, 0x00, 0x06, 0x01]),
    Step::Pointer,
    // goto_if_eq VAR_TEMP_1 (0x4001), 1
    Step::Fixed(&[0x21, 0x01, 0x40, 0x01, 0x00, 0x06, 0x01]),
    Step::Pointer,
    // goto_if_eq VAR_LITTLEROOT_INTRO_STATE (0x4092), 7
    Step::Fixed(&[0x21, 0x92, 0x40, 0x07, 0x00, 0x06, 0x01]),
    Step::Pointer,
    // msgbox <text>, MSGBOX_DEFAULT: loadword 0, then callstd 4
    Step::Fixed(&[0x0F, 0x00]),
    Step::Pointer,
    Step::Fixed(&[0x09, 0x04]),
    // release, end
    Step::Fixed(&[0x6C, 0x02]),
];

const POINTER_LEN: usize = 4;

/// `callstd 4`, `release`, `end`: what follows the `msgbox` pointer.
const TAIL_LEN: usize = 4;

const fn script_len() -> usize {
    let mut total = 0;
    let mut i = 0;
    while i < STEPS.len() {
        total += match &STEPS[i] {
            Step::Fixed(bytes) => bytes.len(),
            Step::Pointer => POINTER_LEN,
        };
        i += 1;
    }
    total
}

/// The width of Mom's script, from its first byte through `end`.
pub const SCRIPT_LEN: usize = script_len();
/// Where the `msgbox`'s text pointer sits in Mom's script.
pub const MESSAGE_POINTER_OFFSET: usize = SCRIPT_LEN - TAIL_LEN - POINTER_LEN;

/// Whether `script` begins with Mom's script, every jump destination aside.
///
/// A slice shorter than [`SCRIPT_LEN`] is not Mom's script. Public so
/// `cargo xtask gen-rom-profile` searches for the same witness the reader
/// checks.
#[must_use]
pub fn is_witness(script: &[u8]) -> bool {
    let mut at = 0;
    for step in STEPS {
        let width = match step {
            Step::Fixed(bytes) => {
                if script.get(at..at + bytes.len()) != Some(bytes) {
                    return false;
                }
                bytes.len()
            }
            Step::Pointer => {
                if script.get(at..at + POINTER_LEN).is_none() {
                    return false;
                }
                POINTER_LEN
            }
        };
        at += width;
    }
    true
}

/// Write Mom's fresh-save message record, if the profile records one.
///
/// A profile with no root writes nothing, like any other domain with no roots.
///
/// # Errors
///
/// As [`decode_mom_fresh_save_message_payload`].
pub(crate) fn write(rom: &Rom, roots: &Roots, writer: &mut PackWriter) -> Result<(), ImportError> {
    let Some(root) = roots.mom_fresh_save_message else {
        return Ok(());
    };
    let payload = decode_mom_fresh_save_message_payload(&rom.reader(), &root)?;
    writer.push(raw_entry(PACK_ID.to_owned(), payload));
    Ok(())
}

/// The canonical `mom-fresh-save-message/table` payload one root yields.
///
/// Public so `cargo xtask gen-rom-profile` can run the importer's own reader
/// over a finished plan and compare it with the checkout pack.
///
/// # Errors
///
/// [`ImportError::StructMismatch`] if a root is unset, the script is not the
/// one upstream assembles for Mom, or its `msgbox` names other text than the
/// root; [`ImportError::Truncated`] or [`ImportError::PointerOutOfRange`] if a
/// read runs off the image or the `msgbox` operand is no cartridge address;
/// [`ImportError::MomFreshSaveMessage`] if the schema rejects the stream the
/// ROM yields.
pub fn decode_mom_fresh_save_message_payload(
    reader: &RomReader<'_>,
    root: &MomFreshSaveMessageRoot,
) -> Result<Vec<u8>, ImportError> {
    let mismatch = |field| ImportError::StructMismatch {
        root: PACK_ID,
        field,
    };
    if root.addr == GbaPtr::AT_BASE {
        return Err(mismatch("mom fresh save message address"));
    }
    if root.script == GbaPtr::AT_BASE {
        return Err(mismatch("mom fresh save message script"));
    }
    if !is_witness(reader.slice(root.script, SCRIPT_LEN)?) {
        return Err(mismatch("mom fresh save message script witness"));
    }
    if reader.ptr(root.script.offset() + MESSAGE_POINTER_OFFSET)? != root.addr {
        return Err(mismatch("mom fresh save message text pointer"));
    }
    MomFreshSaveMessage::from_stream(stream(reader, root.addr)?)
        .map(|message| message.encode())
        .map_err(
            |source: MomFreshSaveMessageError| ImportError::MomFreshSaveMessage {
                id: PACK_ID,
                source,
            },
        )
}

#[cfg(test)]
mod tests;
