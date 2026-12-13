//! Field-message locator tests over a synthetic ROM and pack.
//!
//! The fixture invents one stream per [`FieldMessage`] in `FieldMessage::ALL`,
//! plants each after an `EOS` at its own slot, and builds the pack entry the
//! extractor would write for them. Nothing here names a message or assumes how
//! many the inventory holds. Each failure test breaks one fact about one
//! message (a missing or duplicated string, a malformed or surplus entry) while
//! every other message stays present, and runs once per inventory member.

use assets::pack::{FieldMessage, FieldMessageTable};
use pack_format::{image_entry, raw_entry, PackEntry};
use rom_import::fixture::RomFixture;
use rom_import::ROM_BASE;

use super::error::GenRomProfileError;
use super::field_messages::locate;
use super::plan::{FieldMessagePlan, ReportLine, Resolution, SymbolExpectation};
use super::tests::with_context;

const PACK_ID: &str = rom_import::FIELD_MESSAGE_PACK_ID;
/// ROM offset of the first message's slot.
const STRING: usize = 0x2000;
/// Bytes between consecutive message slots.
const SLOT: usize = 0x40;
/// Where the extra copies a test plants begin: past every message slot, with
/// room for sixty-four messages.
const SPARE: usize = STRING + 0x1000;
/// Charmap byte of the letter `A`; the invented streams count up from it.
const LETTER_A: u8 = 0xBB;
const LETTERS: usize = 26;
const EOS: u8 = 0xFF;
/// What every invented stream ends with before its `EOS`: a `{STR_VAR_1}`
/// placeholder, letters, a `\p` paragraph break, and a `\n` newline, so the
/// locator and the importer's reader see the control tokens a real message has.
const TAIL: [u8; 9] = [0xFD, 0x02, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xFB, 0xFE];
/// The raw search returns nothing for a needle shorter than this.
const MIN_STREAM: usize = 8;

/// The invented stream of `message`: two letters naming its inventory index,
/// a common tail, then `EOS`. No stream is a suffix of, or contained in,
/// another, so a message's stream matches the ROM only where that message was
/// planted. The tail makes it at least [`MIN_STREAM`] bytes, which the raw
/// search needs to find it at all.
fn stream(message: FieldMessage) -> Vec<u8> {
    let index = usize::from(message.id());
    let letter = |n: usize| LETTER_A + u8::try_from(n % LETTERS).expect("a letter index");
    let mut bytes = vec![letter(index), letter(index / LETTERS)];
    bytes.extend_from_slice(&TAIL);
    bytes.push(EOS);
    bytes
}

/// The ROM offset of `message`'s string.
fn slot(message: FieldMessage) -> usize {
    STRING + usize::from(message.id()) * SLOT
}

fn payload(streams: &[(FieldMessage, Vec<u8>)]) -> Vec<u8> {
    FieldMessageTable::from_entries(
        streams
            .iter()
            .map(|(message, stream)| (message.id(), stream.as_slice())),
    )
    .expect("the fixture streams are valid")
    .encode()
}

fn streams() -> Vec<(FieldMessage, Vec<u8>)> {
    FieldMessage::ALL
        .into_iter()
        .map(|message| (message, stream(message)))
        .collect()
}

fn pack() -> Vec<PackEntry> {
    vec![raw_entry(PACK_ID.to_owned(), payload(&streams()))]
}

/// `message`'s stream at `offset`, after an `EOS` that ends the string before it.
fn with_string(rom: RomFixture, message: FieldMessage, offset: usize) -> RomFixture {
    rom.write(offset - 1, &[EOS])
        .write(offset, &stream(message))
}

/// Every message's string at its slot.
fn full_rom() -> RomFixture {
    FieldMessage::ALL
        .into_iter()
        .fold(RomFixture::new().emerald_header(), |rom, message| {
            with_string(rom, message, slot(message))
        })
}

/// Every message's string at its slot except `absent`'s.
fn rom_without(absent: FieldMessage) -> RomFixture {
    FieldMessage::ALL
        .into_iter()
        .filter(|message| *message != absent)
        .fold(RomFixture::new().emerald_header(), |rom, message| {
            with_string(rom, message, slot(message))
        })
}

type Located = Result<(FieldMessagePlan, Vec<ReportLine>), GenRomProfileError>;

fn locate_in(name: &str, rom: RomFixture, entries: Vec<PackEntry>) -> Located {
    with_context(name, &rom.finish(), entries, |ctx| {
        let mut report = Vec::new();
        locate(ctx, &mut report).map(|plan| (plan, report))
    })
}

fn bus(offset: usize) -> u32 {
    ROM_BASE + u32::try_from(offset).expect("fits")
}

#[test]
fn every_message_is_located_once_with_its_global_symbol() {
    let (plan, report) = locate_in("fm-ok", full_rom(), pack()).expect("matching strings");
    assert_eq!(plan.messages.len(), FieldMessage::ALL.len());
    assert_eq!(report.len(), FieldMessage::ALL.len());
    for ((message, root), line) in FieldMessage::ALL
        .into_iter()
        .zip(&plan.messages)
        .zip(&report)
    {
        assert_eq!(root.symbol, message.symbol());
        assert_eq!(root.addr, bus(slot(message)));

        assert_eq!(line.id, PACK_ID);
        assert_eq!(line.addr, bus(slot(message)));
        assert_eq!(
            line.len,
            u32::try_from(stream(message).len()).expect("fits")
        );
        assert_eq!(line.resolution, Resolution::UniqueSignature);
        assert_eq!(
            line.symbol,
            SymbolExpectation::Exact(message.symbol().to_owned())
        );
    }
}

#[test]
fn the_invented_streams_are_distinct_and_none_ends_another() {
    // The failure tests below plant one message's stream and expect no other
    // message to match it.
    let all = streams();
    for (message, stream) in &all {
        assert!(
            stream.len() >= MIN_STREAM,
            "{} is too short",
            message.symbol()
        );
    }
    for (a, stream_a) in &all {
        for (b, stream_b) in &all {
            assert!(
                a == b || !stream_b.ends_with(stream_a),
                "{} ends in {}'s stream",
                b.symbol(),
                a.symbol()
            );
        }
    }
}

#[test]
fn a_longer_string_ending_in_the_stream_is_not_a_second_start() {
    for message in FieldMessage::ALL {
        // A non-`EOS` byte, then the stream: it matches as a suffix but does not begin a string.
        let rom = full_rom()
            .write(SPARE, &[0xAD])
            .write(SPARE + 1, &stream(message));
        let (plan, _) = locate_in("fm-suffix", rom, pack()).expect("only the string start counts");
        assert_eq!(plan.messages.len(), FieldMessage::ALL.len());
        assert_eq!(
            plan.messages[usize::from(message.id())].addr,
            bus(slot(message)),
            "{}",
            message.symbol()
        );
    }
}

#[test]
fn a_string_absent_from_the_rom_is_not_found() {
    for message in FieldMessage::ALL {
        let err = locate_in("fm-absent", rom_without(message), pack()).unwrap_err();
        assert!(
            matches!(&err, GenRomProfileError::NotFound { id } if id == message.symbol()),
            "{}: {err}",
            message.symbol()
        );
    }
}

#[test]
fn a_string_found_twice_is_ambiguous_not_guessed() {
    for message in FieldMessage::ALL {
        let rom = with_string(full_rom(), message, SPARE);
        let err = locate_in("fm-twice", rom, pack()).unwrap_err();
        match err {
            GenRomProfileError::Ambiguous { id, addrs } => {
                assert_eq!(id, message.symbol());
                assert_eq!(addrs, [bus(slot(message)), bus(SPARE)]);
            }
            other => panic!("{}: expected Ambiguous, got {other:?}", message.symbol()),
        }
    }
}

#[test]
fn a_pack_without_the_table_entry_is_refused() {
    let err = locate_in("fm-no-entry", full_rom(), Vec::new()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::MissingPackEntry(id) if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_table_entry_of_the_wrong_kind_is_refused() {
    let entry = image_entry(PACK_ID.to_owned(), 1, 1, 8, vec![0]).expect("an image entry");
    let err = locate_in("fm-wrong-kind", full_rom(), vec![entry]).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::WrongPackEntryKind { id, .. } if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_malformed_table_entry_is_refused_as_an_entry_shape() {
    let mut truncated = payload(&streams());
    truncated.truncate(truncated.len() - 3);
    let entries = vec![raw_entry(PACK_ID.to_owned(), truncated)];
    let err = locate_in("fm-truncated", full_rom(), entries).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::EntryShape { id, .. } if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_pack_entry_the_domain_does_not_cover_is_refused() {
    let mut entries = pack();
    entries.push(raw_entry("field-message/extra".to_owned(), vec![0xFF]));
    let err = locate_in("fm-extra", full_rom(), entries).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { id, .. } if id == "field-message/*"),
        "{err}"
    );
}

/// Plant `count` suffix-only copies of `message`'s stream (each preceded by a
/// non-`EOS` byte) from `base`, `0x20` bytes apart.
fn with_suffix_matches(
    mut rom: RomFixture,
    message: FieldMessage,
    base: usize,
    count: usize,
) -> RomFixture {
    for i in 0..count {
        let at = base + i * 0x20;
        rom = rom.write(at, &[0xAD]).write(at + 1, &stream(message));
    }
    rom
}

#[test]
fn suffix_matches_past_the_search_cap_do_not_hide_a_second_start() {
    for message in FieldMessage::ALL {
        // One string start, fifteen suffix matches, then a second string start:
        // the second start is the sixteenth-plus raw hit.
        let rom = with_string(
            with_suffix_matches(full_rom(), message, SPARE + 0x100, 15),
            message,
            SPARE + 0x800,
        );
        let err = locate_in("fm-capped", rom, pack()).map(|(plan, _)| plan.messages.len());
        match err {
            Err(GenRomProfileError::Ambiguous { id, addrs }) => {
                assert_eq!(id, message.symbol());
                assert_eq!(addrs, [bus(slot(message)), bus(SPARE + 0x800)]);
            }
            other => panic!("{}: expected Ambiguous, got {other:?}", message.symbol()),
        }
    }
}

#[test]
fn sixteen_leading_suffix_matches_do_not_hide_the_only_start() {
    for message in FieldMessage::ALL {
        // The suffix matches sit at lower offsets than the only real start, so
        // they would fill the raw-hit cap before the start is reached.
        let rom = with_suffix_matches(rom_without(message), message, 0x1000, 16);
        let rom = with_string(rom, message, slot(message));
        let (plan, _) = locate_in("fm-leading", rom, pack()).expect("the only start is found");
        assert_eq!(
            plan.messages[usize::from(message.id())].addr,
            bus(slot(message)),
            "{}",
            message.symbol()
        );
    }
}
