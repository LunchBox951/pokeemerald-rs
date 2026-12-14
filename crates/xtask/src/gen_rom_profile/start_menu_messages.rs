//! Locating the start-menu message token table (`data/text/save.inc` and
//! `src/strings.c`).
//!
//! The pack's `start-menu-message/table` entry is the expectation: the fixed
//! [`StartMenuMessage`] inventory, each an `EOS`-terminated charmap token
//! stream. The ROM stores each as a bare string. Nothing here records a
//! stream's bytes; only addresses leave this module.
//!
//! Equal bytes alone do not name the intended string, because upstream keeps
//! equal copies of two save messages elsewhere (the union-room chat strings,
//! the hall-of-fame saving text and the power-off saving text), and the
//! assembler lays the first label of `save.inc` on a word boundary, not after
//! an `EOS`. So the six save messages are located as the one block `save.inc`
//! declares: its six strings back to back in source order, beginning on a
//! word boundary. Exactly one such block must exist, and each save root is the
//! block start plus the lengths of the strings before it, so a copy outside the
//! block is never chosen. The six take-mail messages are unique strings, each
//! found where its stream begins a string (the byte before it is an `EOS`) and
//! exactly one such place holds it. An absent or repeated block or message is
//! refused rather than guessed at. The importer's own reader then runs over the
//! finished plan and must yield the pack's payload byte for byte.

use assets::pack::{StartMenuMessage, StartMenuMessageTable};

use super::audio::raw_payload;
use super::error::GenRomProfileError;
use super::inventory;
use super::locate::exactly_one;
use super::plan::{ReportLine, Resolution, StartMenuMessagePlan, StartMenuMessageRootPlan};
use super::search::MATCH_LIMIT;
use super::Context;

const PACK_ID: &str = rom_import::START_MENU_MESSAGE_PACK_ID;
const PACK_PREFIX: &str = "start-menu-message/";
const EOS: u8 = 0xFF;
const SAVE_BLOCK: &str = "start-menu save-dialog block";

/// The save messages in the order `data/text/save.inc` declares them, which is
/// their order in the ROM.
const SAVE_BLOCK_ORDER: [StartMenuMessage; 6] = [
    StartMenuMessage::ConfirmSave,
    StartMenuMessage::AlreadySavedFile,
    StartMenuMessage::SavingDontTurnOff,
    StartMenuMessage::PlayerSavedGame,
    StartMenuMessage::DifferentSaveFile,
    StartMenuMessage::SaveError,
];

/// Locate the start-menu message roots.
///
/// # Errors
///
/// [`GenRomProfileError::StructMismatch`] if the pack holds anything under
/// `start-menu-message/` but the one table, or the ROM's messages differ from
/// the pack's; [`GenRomProfileError::MissingPackEntry`],
/// [`GenRomProfileError::WrongPackEntryKind`], or
/// [`GenRomProfileError::EntryShape`] for a pack entry that is absent, not
/// raw, or not a valid table; [`GenRomProfileError::NotFound`] or
/// [`GenRomProfileError::Ambiguous`] for the save block or a mail message the
/// ROM does not hold exactly once.
pub fn locate(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<StartMenuMessagePlan, GenRomProfileError> {
    inventory::require_start_menu_messages(ctx.pack)?;
    let ids = ctx.pack.ids_with_prefix(PACK_PREFIX);
    if ids != [PACK_ID] {
        return Err(GenRomProfileError::StructMismatch {
            id: format!("{PACK_PREFIX}*"),
            reason: format!("only [\"{PACK_ID}\"] is supported, the pack holds {ids:?}"),
        });
    }
    let payload = raw_payload(ctx, PACK_ID)?;
    let expected =
        StartMenuMessageTable::decode(payload).map_err(|err| GenRomProfileError::EntryShape {
            id: PACK_ID.to_owned(),
            reason: err.to_string(),
        })?;

    let block = save_block(ctx, &expected)?;

    let mut messages = Vec::with_capacity(StartMenuMessage::ALL.len());
    for message in StartMenuMessage::ALL {
        let stream = expected.tokens(message);
        let len = u32::try_from(stream.len()).expect("a stream fits in u32");
        let (addr, line) = if let Some(addr) = block.addr_of(message) {
            let line = ReportLine::unique(PACK_ID, addr, len)
                .with(Resolution::StructDerived)
                .note(format!(
                    "inside the one word-aligned save-dialog block at {:08X}; \
                     equal copies elsewhere are not chosen",
                    block.start
                ));
            (addr, line)
        } else {
            // The string-start test runs inside the search, before the hit
            // cap: suffix-only matches at lower offsets must not use up the
            // cap and hide a second start or the only one.
            let hits: Vec<u32> = ctx
                .raw
                .find_all_up_to_where(&[stream.to_vec()], MATCH_LIMIT, |at| {
                    starts_string(ctx.rom, at)
                })
                .into_iter()
                .flatten()
                .collect();
            let addr = exactly_one(message.symbol(), &hits)?;
            let line = ReportLine::unique(PACK_ID, addr, len).with(Resolution::UniqueSignature);
            (addr, line)
        };
        report.push(line.symbol(message.symbol()));
        messages.push(StartMenuMessageRootPlan {
            symbol: message.symbol(),
            addr,
        });
    }
    let plan = StartMenuMessagePlan { messages };
    check_plan(ctx, &plan, payload)?;
    Ok(plan)
}

/// Where the one save-dialog block sits and how its strings lie inside it.
struct SaveBlock {
    /// The block's bus address.
    start: u32,
    /// Each save message and its bus address.
    members: Vec<(StartMenuMessage, u32)>,
}

impl SaveBlock {
    fn addr_of(&self, message: StartMenuMessage) -> Option<u32> {
        self.members
            .iter()
            .find(|(member, _)| *member == message)
            .map(|(_, addr)| *addr)
    }
}

/// Find the save messages as one word-aligned block in source order.
fn save_block(
    ctx: &Context<'_>,
    expected: &StartMenuMessageTable<'_>,
) -> Result<SaveBlock, GenRomProfileError> {
    let block: Vec<u8> = SAVE_BLOCK_ORDER
        .iter()
        .flat_map(|message| expected.tokens(*message).iter().copied())
        .collect();
    // The alignment test runs inside the search, before the hit cap, for the
    // same reason as the string-start test below.
    let hits: Vec<u32> = ctx
        .raw
        .find_all_up_to_where(&[block], MATCH_LIMIT, |at| at % 4 == 0)
        .into_iter()
        .flatten()
        .collect();
    let start = exactly_one(SAVE_BLOCK, &hits)?;
    let mut addr = start;
    let mut members = Vec::with_capacity(SAVE_BLOCK_ORDER.len());
    for message in SAVE_BLOCK_ORDER {
        members.push((message, addr));
        let len = u32::try_from(expected.tokens(message).len()).expect("a stream fits in u32");
        addr = addr
            .checked_add(len)
            .ok_or_else(|| GenRomProfileError::StructMismatch {
                id: message.symbol().to_owned(),
                reason: "the save block runs past the address space".to_owned(),
            })?;
    }
    Ok(SaveBlock { start, members })
}

/// Whether the byte before ROM offset `at` is an `EOS`, or `at` is the start.
fn starts_string(rom: &[u8], at: u32) -> bool {
    let at = usize::try_from(at).expect("a ROM offset fits in usize");
    at == 0 || rom.get(at - 1) == Some(&EOS)
}

/// Run the importer's own reader over the plan and compare with the pack.
fn check_plan(
    ctx: &Context<'_>,
    plan: &StartMenuMessagePlan,
    payload: &[u8],
) -> Result<(), GenRomProfileError> {
    let roots: Vec<rom_import::StartMenuMessageRoot> = plan
        .messages
        .iter()
        .map(|message| {
            let addr = rom_import::GbaPtr::new(message.addr).ok_or_else(|| {
                GenRomProfileError::StructMismatch {
                    id: message.symbol.to_owned(),
                    reason: format!("{:08X} is outside the ROM", message.addr),
                }
            })?;
            Ok(rom_import::StartMenuMessageRoot {
                symbol: message.symbol,
                addr,
            })
        })
        .collect::<Result<_, GenRomProfileError>>()?;
    let reader = rom_import::RomReader::new(ctx.rom);
    let decoded =
        rom_import::decode_start_menu_message_payload(&reader, &roots).map_err(|err| {
            GenRomProfileError::StructMismatch {
                id: PACK_ID.to_owned(),
                reason: format!("the ROM's messages do not decode: {err}"),
            }
        })?;
    if decoded != payload {
        return Err(GenRomProfileError::StructMismatch {
            id: PACK_ID.to_owned(),
            reason: "the ROM's decoded messages differ from the pack entry".to_owned(),
        });
    }
    Ok(())
}
