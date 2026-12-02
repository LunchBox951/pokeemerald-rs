//! Field-message locator tests over a synthetic ROM and pack.
//!
//! The fixture plants five invented strings, each after an `EOS`, and builds
//! the pack entry the extractor would write for them. Each failure test breaks
//! one fact: a missing or duplicated string, a malformed or surplus entry.

use assets::pack::{FieldMessage, FieldMessageTable};
use pack_format::{image_entry, raw_entry, PackEntry};
use rom_import::fixture::RomFixture;
use rom_import::ROM_BASE;

use super::error::GenRomProfileError;
use super::field_messages::locate;
use super::plan::{FieldMessagePlan, ReportLine, Resolution, SymbolExpectation};
use super::tests::with_context;

const PACK_ID: &str = rom_import::FIELD_MESSAGE_PACK_ID;
/// Where the first message lives; the suffix and duplicate tests plant their
/// copies of it around this offset.
const STRING: usize = 0x2000;
/// Where each message lives, in [`FieldMessage::ALL`] order.
const OFFSETS: [usize; FieldMessage::ALL.len()] = [STRING, 0x3000, 0x3040, 0x3080, 0x30C0];

/// Invented token streams in [`FieldMessage::ALL`] order, each ending in `EOS`.
const STREAMS: [&[u8]; FieldMessage::ALL.len()] = [
    &[0xFD, 0x02, 0x00, 0xD5, 0xD6, 0xB0, 0xFB, 0xFE, 0xFF],
    &[0xD6, 0xD5, 0xFE, 0xD8, 0xD9, 0xB0, 0xD7, 0xD6, 0xAB, 0xFF],
    &[0xFD, 0x02, 0x00, 0xD7, 0xD5, 0xD9, 0xAD, 0xFC, 0x09, 0xFF],
    &[
        0xD8, 0xFD, 0x03, 0xFE, 0xD8, 0xFD, 0x02, 0xAD, 0xFC, 0x09, 0xFF,
    ],
    &[0xD9, 0xAB, 0xD5, 0xD6, 0xD7, 0xD8, 0xFC, 0x09, 0xFF],
];

fn payload(streams: [&[u8]; FieldMessage::ALL.len()]) -> Vec<u8> {
    FieldMessageTable::from_entries(
        FieldMessage::ALL
            .into_iter()
            .map(|message| message.id())
            .zip(streams),
    )
    .expect("the fixture streams are valid")
    .encode()
}

fn pack() -> Vec<PackEntry> {
    vec![raw_entry(PACK_ID.to_owned(), payload(STREAMS))]
}

/// The first message's stream at `offset`, after an `EOS` that ends the string
/// before it.
fn with_string(rom: RomFixture, offset: usize) -> RomFixture {
    rom.write(offset - 1, &[0xFF]).write(offset, STREAMS[0])
}

/// Every message at its own offset except the one at index `skip`, if any.
fn rom_without(skip: Option<usize>) -> RomFixture {
    let mut rom = RomFixture::new().emerald_header();
    for (index, (offset, stream)) in OFFSETS.into_iter().zip(STREAMS).enumerate() {
        if skip != Some(index) {
            rom = rom.write(offset - 1, &[0xFF]).write(offset, stream);
        }
    }
    rom
}

fn full_rom() -> RomFixture {
    rom_without(None)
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
fn each_string_is_located_once_with_its_global_symbol() {
    let (plan, report) = locate_in("fm-ok", full_rom(), pack()).expect("matching strings");
    assert_eq!(plan.messages.len(), FieldMessage::ALL.len());
    assert_eq!(report.len(), FieldMessage::ALL.len());
    for (index, message) in FieldMessage::ALL.into_iter().enumerate() {
        assert_eq!(plan.messages[index].symbol, message.symbol());
        assert_eq!(plan.messages[index].addr, bus(OFFSETS[index]));

        let line = &report[index];
        assert_eq!(line.id, PACK_ID);
        assert_eq!(line.addr, bus(OFFSETS[index]));
        assert_eq!(usize::try_from(line.len), Ok(STREAMS[index].len()));
        assert_eq!(line.resolution, Resolution::UniqueSignature);
        assert_eq!(
            line.symbol,
            SymbolExpectation::Exact(message.symbol().to_owned())
        );
    }
}

#[test]
fn a_longer_string_ending_in_the_stream_is_not_a_second_start() {
    // "…" then the stream: it matches as a suffix but does not begin a string.
    let rom = full_rom()
        .write(STRING + 0x100, &[0xAD])
        .write(STRING + 0x101, STREAMS[0]);
    let (plan, _) = locate_in("fm-suffix", rom, pack()).expect("only the string start counts");
    assert_eq!(plan.messages[0].addr, bus(STRING));
}

#[test]
fn a_string_absent_from_the_rom_is_not_found() {
    for (index, message) in FieldMessage::ALL.into_iter().enumerate() {
        let err = locate_in("fm-absent", rom_without(Some(index)), pack()).unwrap_err();
        assert!(
            matches!(&err, GenRomProfileError::NotFound { id } if id == message.symbol()),
            "{err}"
        );
    }
}

#[test]
fn a_string_found_twice_is_ambiguous_not_guessed() {
    let rom = with_string(full_rom(), STRING + 0x800);
    let err = locate_in("fm-twice", rom, pack()).unwrap_err();
    match err {
        GenRomProfileError::Ambiguous { id, addrs } => {
            assert_eq!(id, "gText_PkmnFainted_FldPsn");
            assert_eq!(addrs, [bus(STRING), bus(STRING + 0x800)]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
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
    let mut truncated = payload(STREAMS);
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

/// Plant `count` suffix-only copies of the stream (each preceded by a
/// non-`EOS` byte), starting just past [`STRING`].
fn with_suffix_matches(mut rom: RomFixture, count: usize) -> RomFixture {
    for i in 0..count {
        let at = STRING + 0x100 + i * 0x20;
        rom = rom.write(at, &[0xAD]).write(at + 1, STREAMS[0]);
    }
    rom
}

#[test]
fn suffix_matches_past_the_search_cap_do_not_hide_a_second_start() {
    // One string start, fifteen suffix matches, then a second string start:
    // the second start is the sixteenth-plus raw hit.
    let rom = with_string(with_suffix_matches(full_rom(), 15), STRING + 0x800);
    let err = locate_in("fm-capped", rom, pack()).map(|(plan, _)| plan.messages[0].addr);
    match err {
        Err(GenRomProfileError::Ambiguous { addrs, .. }) => {
            assert_eq!(addrs, [bus(STRING), bus(STRING + 0x800)]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
}

#[test]
fn sixteen_leading_suffix_matches_do_not_hide_the_only_start() {
    // The suffix matches sit at lower offsets than the only real start, so
    // they would fill the raw-hit cap before the start is reached.
    let mut rom = rom_without(Some(0));
    for i in 0..16 {
        let at = 0x1000 + i * 0x20;
        rom = rom.write(at, &[0xAD]).write(at + 1, STREAMS[0]);
    }
    let rom = with_string(rom, STRING);
    let (plan, _) = locate_in("fm-leading", rom, pack()).expect("the only start is found");
    assert_eq!(plan.messages[0].addr, bus(STRING));
}
