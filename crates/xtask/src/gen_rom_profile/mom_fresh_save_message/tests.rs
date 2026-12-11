//! Mom's fresh-save message locator tests over a synthetic ROM and pack.
//!
//! The fixture plants an invented stream after a non-`EOS` byte, Mom's script
//! naming it (deliberately unaligned), and the moving-in script that opens with
//! the same `msgbox`. Each failure test breaks one fact: a missing, duplicated
//! or misleading script, or a malformed or surplus pack entry.

use assets::MomFreshSaveMessage;
use pack_format::{image_entry, raw_entry, PackEntry};
use rom_import::fixture::RomFixture;
use rom_import::{ROM_BASE, ROM_SIZE};

use super::super::error::GenRomProfileError;
use super::super::plan::{MomFreshSaveMessagePlan, ReportLine, Resolution, SymbolExpectation};
use super::super::tests::with_context;
use super::locate;

const PACK_ID: &str = rom_import::MOM_FRESH_SAVE_MESSAGE_PACK_ID;
const STREAM_AT: usize = 0x2000;
/// A second, identical copy of the stream.
const COPY_AT: usize = 0x2100;
const SCRIPT_AT: usize = 0x1001;
const MOVING_IN_AT: usize = 0x1800;
/// A second full witness, for the ambiguity test.
const SECOND_AT: usize = 0x5001;
const SCRIPT_LEN: usize = rom_import::MOM_FRESH_SAVE_MESSAGE_SCRIPT_LEN;

/// An invented stream: two letters, the player placeholder, a letter, `EOS`.
const STREAM: [u8; 6] = [0xC1, 0xC2, 0xFD, 0x01, 0xC3, 0xFF];

fn payload() -> Vec<u8> {
    MomFreshSaveMessage::from_stream(&STREAM)
        .expect("the fixture stream is valid")
        .encode()
}

fn pack() -> Vec<PackEntry> {
    vec![raw_entry(PACK_ID.to_owned(), payload())]
}

fn bus(offset: usize) -> u32 {
    ROM_BASE + u32::try_from(offset).expect("fits")
}

/// Mom's script as the source describes it, naming the text at bus `text`.
fn script(text: u32) -> Vec<u8> {
    let jump = bus(0x7000).to_le_bytes();
    let mut bytes = vec![0x6A, 0x5A];
    for guard in [
        &[0x21, 0x82, 0x40, 0x04, 0x00, 0x06, 0x01][..],
        &[0x21, 0x8C, 0x40, 0x04, 0x00, 0x06, 0x01][..],
        &[0x2B, 0x2F, 0x01, 0x06, 0x01][..],
        &[0x2B, 0x52, 0x00, 0x06, 0x01][..],
        &[0x21, 0x01, 0x40, 0x01, 0x00, 0x06, 0x01][..],
        &[0x21, 0x92, 0x40, 0x07, 0x00, 0x06, 0x01][..],
    ] {
        bytes.extend_from_slice(guard);
        bytes.extend_from_slice(&jump);
    }
    bytes.extend_from_slice(&[0x0F, 0x00]);
    bytes.extend_from_slice(&text.to_le_bytes());
    bytes.extend_from_slice(&[0x09, 0x04, 0x6C, 0x02]);
    assert_eq!(bytes.len(), SCRIPT_LEN);
    bytes
}

/// The moving-in script: the same `msgbox` first, then other commands.
fn moving_in(text: u32) -> Vec<u8> {
    let mut bytes = vec![0x0F, 0x00];
    bytes.extend_from_slice(&text.to_le_bytes());
    bytes.extend_from_slice(&[0x09, 0x04, 0x6C, 0x02]);
    bytes.resize(SCRIPT_LEN, 0x02);
    bytes
}

/// A string at `offset`, after a byte that is not an `EOS`.
fn with_string(rom: RomFixture, offset: usize) -> RomFixture {
    rom.write(offset - 1, &[0xC0]).write(offset, &STREAM)
}

fn full_rom() -> RomFixture {
    with_string(
        with_string(RomFixture::new().emerald_header(), STREAM_AT),
        COPY_AT,
    )
    .write(SCRIPT_AT, &script(bus(STREAM_AT)))
    .write(MOVING_IN_AT, &moving_in(bus(STREAM_AT)))
}

type Located = Result<(MomFreshSaveMessagePlan, Vec<ReportLine>), GenRomProfileError>;

fn locate_in(name: &str, rom: RomFixture, entries: Vec<PackEntry>) -> Located {
    with_context(name, &rom.finish(), entries, |ctx| {
        let mut report = Vec::new();
        locate(ctx, &mut report).map(|plan| (plan, report))
    })
}

fn not_found(err: &GenRomProfileError) -> bool {
    matches!(err, GenRomProfileError::NotFound { id } if id == assets::MOM_FRESH_SAVE_MESSAGE_LABEL)
}

#[test]
fn the_message_is_located_through_moms_script() {
    let (plan, report) = locate_in("mfsm-ok", full_rom(), pack()).expect("a matching ROM");
    assert_eq!(plan.addr, bus(STREAM_AT));
    assert_eq!(plan.script, bus(SCRIPT_AT));
    let [line] = report.as_slice() else {
        panic!("one report line, got {}", report.len())
    };
    assert_eq!(line.id, PACK_ID);
    assert_eq!(
        line.symbol,
        SymbolExpectation::Local(assets::MOM_FRESH_SAVE_MESSAGE_LABEL.to_owned())
    );
    assert_eq!(usize::try_from(line.len).unwrap(), STREAM.len());
    assert_eq!(line.resolution, Resolution::StructDerived);
    assert_eq!(line.addr, plan.addr);
}

#[test]
fn a_string_that_follows_other_data_is_located() {
    // The label follows movement commands in the ROM, not another string.
    for before in [0x00, 0xC0, 0xFC] {
        let rom = full_rom().write(STREAM_AT - 1, &[before]);
        assert!(
            locate_in("mfsm-before", rom, pack()).is_ok(),
            "{before:02X}"
        );
    }
}

#[test]
fn the_moving_in_script_is_never_selected() {
    let (plan, _) = locate_in("mfsm-moving-in", full_rom(), pack()).expect("a matching ROM");
    assert_ne!(plan.script, bus(MOVING_IN_AT));

    // With only the moving-in script present, Mom's script is not found.
    let rom = full_rom().write(SCRIPT_AT, &[0xFF; SCRIPT_LEN]);
    let err = locate_in("mfsm-only-moving-in", rom, pack()).unwrap_err();
    assert!(not_found(&err), "{err}");
}

#[test]
fn a_missing_script_is_not_found() {
    let rom = full_rom().write(SCRIPT_AT, &[0xFF; SCRIPT_LEN]);
    let err = locate_in("mfsm-no-script", rom, pack()).unwrap_err();
    assert!(not_found(&err), "{err}");
}

#[test]
fn a_script_with_a_changed_command_is_not_the_witness() {
    let good = script(bus(STREAM_AT));
    let free = [9, 20, 29, 38, 49, 60, 66];
    for index in 0..SCRIPT_LEN {
        if free
            .iter()
            .any(|start| (*start..*start + 4).contains(&index))
        {
            continue;
        }
        let mut bad = good.clone();
        bad[index] ^= 1;
        let err = locate_in("mfsm-witness", full_rom().write(SCRIPT_AT, &bad), pack()).unwrap_err();
        assert!(not_found(&err), "{index}: {err}");
    }
}

#[test]
fn a_script_naming_other_text_is_not_found() {
    // Equal text elsewhere does not help; the pointer must address the stream.
    for other in [bus(STREAM_AT + 1), bus(STREAM_AT - 1), bus(0x7000)] {
        let rom = full_rom().write(SCRIPT_AT, &script(other));
        let err = locate_in("mfsm-other-text", rom, pack()).unwrap_err();
        assert!(not_found(&err), "{other:08X}: {err}");
    }
    let rom = full_rom()
        .write(0x3000, &[0xC1, 0xC2, 0xFD, 0x01, 0xC4, 0xFF])
        .write(SCRIPT_AT, &script(bus(0x3000)));
    let err = locate_in("mfsm-wrong-stream", rom, pack()).unwrap_err();
    assert!(not_found(&err), "{err}");
}

#[test]
fn a_stream_cut_short_of_its_eos_is_not_found() {
    let rom = full_rom().write(STREAM_AT + STREAM.len() - 1, &[0xC3]);
    let err = locate_in("mfsm-cut-stream", rom, pack()).unwrap_err();
    assert!(not_found(&err), "{err}");
}

#[test]
fn a_pointer_off_the_cartridge_or_a_cut_script_is_not_the_witness() {
    let rom = full_rom().write(SCRIPT_AT, &script(0x0200_0000));
    let err = locate_in("mfsm-off-cartridge", rom, pack()).unwrap_err();
    assert!(not_found(&err), "{err}");

    // The script ends one byte past the image.
    let start = ROM_SIZE - SCRIPT_LEN + 1;
    let rom = full_rom()
        .write(SCRIPT_AT, &[0xFF; SCRIPT_LEN])
        .write(start, &script(bus(STREAM_AT))[..SCRIPT_LEN - 1]);
    let err = locate_in("mfsm-cut", rom, pack()).unwrap_err();
    assert!(not_found(&err), "{err}");
}

#[test]
fn two_scripts_naming_the_text_are_ambiguous() {
    // Sharing the text, or naming a duplicate copy of it.
    for text in [STREAM_AT, COPY_AT] {
        let rom = full_rom().write(SECOND_AT, &script(bus(text)));
        let err = locate_in("mfsm-two-scripts", rom, pack()).unwrap_err();
        match err {
            GenRomProfileError::Ambiguous { id, addrs } => {
                assert_eq!(id, assets::MOM_FRESH_SAVE_MESSAGE_LABEL);
                assert_eq!(addrs, [bus(SCRIPT_AT), bus(SECOND_AT)]);
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }
}

#[test]
fn a_pack_without_the_record_is_refused() {
    let err = locate_in("mfsm-no-entry", full_rom(), Vec::new()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::MissingPackEntry(id) if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_record_of_the_wrong_kind_is_refused() {
    let entry = image_entry(PACK_ID.to_owned(), 1, 1, 8, vec![0]).expect("an image entry");
    let err = locate_in("mfsm-wrong-kind", full_rom(), vec![entry]).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::WrongPackEntryKind { id, .. } if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_malformed_record_is_refused_as_an_entry_shape() {
    let mut truncated = payload();
    truncated.truncate(truncated.len() - 3);
    let entries = vec![raw_entry(PACK_ID.to_owned(), truncated)];
    let err = locate_in("mfsm-truncated", full_rom(), entries).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::EntryShape { id, .. } if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_pack_entry_the_domain_does_not_cover_is_refused() {
    let mut entries = pack();
    entries.push(raw_entry(
        "mom-fresh-save-message/extra".to_owned(),
        vec![0xFF],
    ));
    let err = locate_in("mfsm-extra", full_rom(), entries).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { id, .. } if id == "mom-fresh-save-message/*"),
        "{err}"
    );
}

#[test]
fn a_failed_location_appends_no_report_lines() {
    let rom = full_rom().write(SCRIPT_AT, &[0xFF; SCRIPT_LEN]);
    let result = with_context("mfsm-no-lines", &rom.finish(), pack(), |ctx| {
        let mut report = Vec::new();
        let result = locate(ctx, &mut report);
        (result.is_err(), report.len())
    });
    assert_eq!(result, (true, 0));
}

#[test]
fn the_plan_is_the_one_the_importer_reads_back() {
    let (plan, _) = locate_in("mfsm-round-trip", full_rom(), pack()).expect("a matching ROM");
    let rom = full_rom().finish();
    let reader = rom_import::RomReader::new(&rom);
    let root = rom_import::MomFreshSaveMessageRoot {
        addr: rom_import::GbaPtr::new(plan.addr).unwrap(),
        script: rom_import::GbaPtr::new(plan.script).unwrap(),
    };
    assert_eq!(
        rom_import::decode_mom_fresh_save_message_payload(&reader, &root).unwrap(),
        payload()
    );
    assert_eq!(plan.script - ROM_BASE, u32::try_from(SCRIPT_AT).unwrap());
}
