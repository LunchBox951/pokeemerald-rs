//! Locating Mom's fresh-save message (`data/scripts/players_house.inc` and
//! `data/maps/LittlerootTown_BrendansHouse_1F/scripts.inc`).
//!
//! The pack's `mom-fresh-save-message/table` entry is the expectation: one
//! `EOS`-terminated charmap token stream. The ROM stores it as a bare string.
//! Nothing here records the stream's bytes; only addresses leave this module.
//!
//! Text alone cannot say which script shows it: the moving-in script opens
//! with the same `msgbox`. The message is found through Mom's own script
//! instead. Her script's command chain is unaligned, as script bytes are, so
//! it is searched byte by byte for the importer's witness; among the matches,
//! the one whose `msgbox` pointer addresses the whole expected stream is
//! Mom's, and exactly one may. The stream is held to its bytes through its
//! `EOS` but not to a string before it, because the label follows movement
//! commands, not another string. The importer's own reader then runs over the
//! finished plan, checks that witness again, and must yield the pack's
//! payload byte for byte.

use assets::pack::MomFreshSaveMessageError;
use assets::{MomFreshSaveMessage, MOM_FRESH_SAVE_MESSAGE_LABEL};

use super::audio::raw_payload;
use super::error::GenRomProfileError;
use super::inventory;
use super::locate::{exactly_one, to_offset, u32_at};
use super::plan::{MomFreshSaveMessagePlan, ReportLine, Resolution};
use super::Context;

const PACK_ID: &str = rom_import::MOM_FRESH_SAVE_MESSAGE_PACK_ID;
/// The pack-id prefix the importer's one entry lives under.
const PACK_PREFIX: &str = "mom-fresh-save-message/";

/// Locate Mom's fresh-save message root.
///
/// # Errors
///
/// [`GenRomProfileError::StructMismatch`] if the pack holds anything under
/// `mom-fresh-save-message/` but the one record, or the ROM's message differs
/// from the pack's; [`GenRomProfileError::MissingPackEntry`],
/// [`GenRomProfileError::WrongPackEntryKind`], or
/// [`GenRomProfileError::EntryShape`] for a pack entry that is absent, not
/// raw, or not a valid record; [`GenRomProfileError::NotFound`] or
/// [`GenRomProfileError::Ambiguous`] for a script whose `msgbox` naming the
/// expected text the ROM does not hold exactly once.
pub fn locate(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<MomFreshSaveMessagePlan, GenRomProfileError> {
    inventory::require_mom_fresh_save_message(ctx.pack)?;
    let ids = ctx.pack.ids_with_prefix(PACK_PREFIX);
    if ids != [PACK_ID] {
        return Err(GenRomProfileError::StructMismatch {
            id: format!("{PACK_PREFIX}*"),
            reason: format!("only [\"{PACK_ID}\"] is supported, the pack holds {ids:?}"),
        });
    }
    let payload = raw_payload(ctx, PACK_ID)?;
    let expected =
        MomFreshSaveMessage::decode(payload).map_err(|err: MomFreshSaveMessageError| {
            GenRomProfileError::EntryShape {
                id: PACK_ID.to_owned(),
                reason: err.to_string(),
            }
        })?;
    let stream = expected.tokens();

    let scripts: Vec<u32> = ctx
        .rom
        .windows(rom_import::MOM_FRESH_SAVE_MESSAGE_SCRIPT_LEN)
        .enumerate()
        .filter(|(_, window)| rom_import::is_mom_fresh_save_message_witness(window))
        .map(|(offset, _)| u32::try_from(offset).expect("a ROM offset fits in u32"))
        .filter(|offset| names_stream(ctx.rom, *offset, stream))
        .collect();
    let script = exactly_one(MOM_FRESH_SAVE_MESSAGE_LABEL, &scripts)?;
    let offset = to_offset(script).expect("the script was found inside the ROM");
    let addr = u32_at(
        ctx.rom,
        offset + rom_import::MOM_FRESH_SAVE_MESSAGE_POINTER_OFFSET,
    )
    .expect("the script was bounds-checked");
    let plan = MomFreshSaveMessagePlan { addr, script };
    check_plan(ctx, &plan, payload)?;
    let len = u32::try_from(stream.len()).expect("a stream fits in u32");
    // The message is assembler-local, so a linker map cannot list it.
    report.push(
        ReportLine::unique(PACK_ID, addr, len)
            .with(Resolution::StructDerived)
            .local_symbol(MOM_FRESH_SAVE_MESSAGE_LABEL)
            .note(format!("named by the msgbox of the script at {script:08X}")),
    );
    Ok(plan)
}

/// Whether the witness at ROM offset `script` has a `msgbox` pointer that
/// addresses all of `stream`.
fn names_stream(rom: &[u8], script: u32, stream: &[u8]) -> bool {
    let Some(pointer) = usize::try_from(script)
        .ok()
        .and_then(|script| script.checked_add(rom_import::MOM_FRESH_SAVE_MESSAGE_POINTER_OFFSET))
        .and_then(|at| u32_at(rom, at))
    else {
        return false;
    };
    let Some(offset) = to_offset(pointer) else {
        return false;
    };
    rom.get(offset..offset.saturating_add(stream.len())) == Some(stream)
}

/// Run the importer's own reader over the plan and compare with the pack.
fn check_plan(
    ctx: &Context<'_>,
    plan: &MomFreshSaveMessagePlan,
    payload: &[u8],
) -> Result<(), GenRomProfileError> {
    let outside = |addr: u32| GenRomProfileError::StructMismatch {
        id: PACK_ID.to_owned(),
        reason: format!("{addr:08X} is outside the ROM"),
    };
    let root = rom_import::MomFreshSaveMessageRoot {
        addr: rom_import::GbaPtr::new(plan.addr).ok_or_else(|| outside(plan.addr))?,
        script: rom_import::GbaPtr::new(plan.script).ok_or_else(|| outside(plan.script))?,
    };
    let reader = rom_import::RomReader::new(ctx.rom);
    let decoded =
        rom_import::decode_mom_fresh_save_message_payload(&reader, &root).map_err(|err| {
            GenRomProfileError::StructMismatch {
                id: PACK_ID.to_owned(),
                reason: format!("the ROM's message does not decode: {err}"),
            }
        })?;
    if decoded != payload {
        return Err(GenRomProfileError::StructMismatch {
            id: PACK_ID.to_owned(),
            reason: "the ROM's decoded message differs from the pack entry".to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
