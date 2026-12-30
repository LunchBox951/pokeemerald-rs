//! Locating the intro-speech token table (`data/text/birch_speech.inc` and
//! `src/strings.c`).
//!
//! The pack's `intro-speech/table` entry is the expectation: the fixed
//! [`INTRO_SPEECH_LABELS`] inventory, each an `EOS`-terminated charmap token
//! stream. The ROM stores each as a bare string. Nothing here records a
//! stream's bytes; only addresses leave this module.
//!
//! A message is found where its whole stream, terminator included, begins a
//! string (the byte before it is an `EOS`, or it starts the image) and exactly
//! one such place holds it. A message that appears in several places, or in
//! none, is refused rather than guessed at, and two messages may not claim one
//! address. The importer's own reader then runs over the finished plan and
//! must yield the pack's payload byte for byte, so a root that fits a stream
//! but is not the stream, or a stream the reader reads differently from the
//! extractor, is refused too.

use assets::pack::{IntroSpeechTable, INTRO_SPEECH_LABELS};

use super::audio::raw_payload;
use super::error::GenRomProfileError;
use super::inventory;
use super::locate::exactly_one;
use super::plan::{IntroSpeechPlan, IntroSpeechRootPlan, ReportLine, Resolution};
use super::search::MATCH_LIMIT;
use super::Context;

const PACK_ID: &str = rom_import::INTRO_SPEECH_PACK_ID;
/// The pack-id prefix the importer's one entry lives under.
const PACK_PREFIX: &str = "intro-speech/";
/// The end-of-string byte every stream carries.
const EOS: u8 = 0xFF;

/// Locate the intro-speech roots.
///
/// # Errors
///
/// [`GenRomProfileError::StructMismatch`] if the pack holds anything under
/// `intro-speech/` but the one table, two messages resolve to one address, or
/// the ROM's messages differ from the pack's; [`GenRomProfileError::MissingPackEntry`],
/// [`GenRomProfileError::WrongPackEntryKind`], or
/// [`GenRomProfileError::EntryShape`] for a pack entry that is absent, not
/// raw, or not a valid table; [`GenRomProfileError::NotFound`] or
/// [`GenRomProfileError::Ambiguous`] for a message the ROM does not hold
/// exactly once.
pub fn locate(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<IntroSpeechPlan, GenRomProfileError> {
    inventory::require_intro_speeches(ctx.pack)?;
    let ids = ctx.pack.ids_with_prefix(PACK_PREFIX);
    if ids != [PACK_ID] {
        return Err(GenRomProfileError::StructMismatch {
            id: format!("{PACK_PREFIX}*"),
            reason: format!("only [\"{PACK_ID}\"] is supported, the pack holds {ids:?}"),
        });
    }
    let payload = raw_payload(ctx, PACK_ID)?;
    let expected =
        IntroSpeechTable::decode(payload).map_err(|err| GenRomProfileError::EntryShape {
            id: PACK_ID.to_owned(),
            reason: err.to_string(),
        })?;

    let mut lines = Vec::with_capacity(INTRO_SPEECH_LABELS.len());
    let mut messages = Vec::with_capacity(INTRO_SPEECH_LABELS.len());
    for label in INTRO_SPEECH_LABELS {
        let stream = expected
            .speech(label)
            .expect("a decoded table holds every inventory label");
        // The string-start test runs inside the search, before the hit cap:
        // suffix-only matches at lower offsets must not use up the cap and
        // hide a second start or the only one.
        let hits: Vec<u32> = ctx
            .raw
            .find_all_up_to_where(&[stream.to_vec()], MATCH_LIMIT, |at| {
                starts_string(ctx.rom, at)
            })
            .into_iter()
            .flatten()
            .collect();
        let addr = exactly_one(label, &hits)?;
        let len = u32::try_from(stream.len()).expect("a stream fits in u32");
        lines.push(
            ReportLine::unique(PACK_ID, addr, len)
                .with(Resolution::UniqueSignature)
                .symbol(label),
        );
        messages.push(IntroSpeechRootPlan {
            symbol: label,
            addr,
        });
    }
    check_distinct(&messages)?;
    let plan = IntroSpeechPlan { messages };
    check_plan(ctx, &plan, payload)?;
    report.append(&mut lines);
    Ok(plan)
}

/// Strings are packed back to back, so a real start follows the previous
/// string's `EOS`; the image's first byte starts one too.
fn starts_string(rom: &[u8], at: u32) -> bool {
    let at = usize::try_from(at).expect("a ROM offset fits in usize");
    at == 0 || rom.get(at - 1) == Some(&EOS)
}

/// Refuse two messages that resolve to one address: each root must name its
/// own string.
pub(super) fn check_distinct(messages: &[IntroSpeechRootPlan]) -> Result<(), GenRomProfileError> {
    for (at, message) in messages.iter().enumerate() {
        if let Some(other) = messages[..at]
            .iter()
            .find(|other| other.addr == message.addr)
        {
            return Err(GenRomProfileError::StructMismatch {
                id: message.symbol.to_owned(),
                reason: format!(
                    "shares {:08X} with {}; each message needs its own string",
                    message.addr, other.symbol
                ),
            });
        }
    }
    Ok(())
}

/// Run the importer's own reader over the plan and compare with the pack.
pub(super) fn check_plan(
    ctx: &Context<'_>,
    plan: &IntroSpeechPlan,
    payload: &[u8],
) -> Result<(), GenRomProfileError> {
    let roots: Vec<rom_import::IntroSpeechRoot> = plan
        .messages
        .iter()
        .map(|message| {
            let addr = rom_import::GbaPtr::new(message.addr).ok_or_else(|| {
                GenRomProfileError::StructMismatch {
                    id: message.symbol.to_owned(),
                    reason: format!("{:08X} is outside the ROM", message.addr),
                }
            })?;
            Ok(rom_import::IntroSpeechRoot {
                symbol: message.symbol,
                addr,
            })
        })
        .collect::<Result<_, GenRomProfileError>>()?;
    let reader = rom_import::RomReader::new(ctx.rom);
    let decoded = rom_import::decode_intro_speech_payload(&reader, &roots).map_err(|err| {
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
