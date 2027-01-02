//! Mom's fresh-save message reader tests over a synthetic ROM.
//!
//! The fixture plants an invented stream, Mom's script (deliberately
//! unaligned) with its `msgbox` naming that stream, and the moving-in script
//! that opens with the same `msgbox`. The failure tests break one root, stream,
//! or witness byte at a time. No upstream text appears here.

use assets::pack::MomFreshSaveMessageError;
use assets::MomFreshSaveMessage;
use pack_format::{parse_directory, EntryKind, PackWriter};

use super::{
    decode_mom_fresh_save_message_payload, is_witness, write, MESSAGE_POINTER_OFFSET, PACK_ID,
    SCRIPT_LEN,
};
use crate::error::ImportError;
use crate::fixture::RomFixture;
use crate::reader::{GbaPtr, ROM_BASE};
use crate::rom::{Rom, ROM_SIZE};
use crate::roots::{MomFreshSaveMessageRoot, Roots};

const STREAM: usize = 0x2000;
/// A second, identical copy of the invented stream.
const COPY: usize = 0x2100;
const SCRIPT: usize = 0x1001;
/// The moving-in script: the same `msgbox`, first.
const MOVING_IN: usize = 0x1800;

/// An invented stream: two letters, the player placeholder, one letter, `EOS`.
const MESSAGE: [u8; 6] = [0xC1, 0xC2, 0xFD, 0x01, 0xC3, 0xFF];

fn at(off: usize) -> GbaPtr {
    GbaPtr::at(ROM_BASE + u32::try_from(off).expect("a fixture offset fits in u32"))
}

fn root() -> MomFreshSaveMessageRoot {
    MomFreshSaveMessageRoot {
        addr: at(STREAM),
        script: at(SCRIPT),
    }
}

fn rom_of(rom: RomFixture) -> Rom {
    Rom::from_bytes(rom.finish()).expect("the fixture header is valid")
}

/// Mom's script as the source describes it, every jump aimed at `0x0800_0100`.
fn script(text: GbaPtr) -> Vec<u8> {
    let jump = 0x0800_0100u32.to_le_bytes();
    let mut bytes = vec![0x6A, 0x5A];
    for guard in [
        &[0x21, 0x82, 0x40, 0x04, 0x00][..],
        &[0x21, 0x8C, 0x40, 0x04, 0x00][..],
    ] {
        bytes.extend_from_slice(guard);
        bytes.extend_from_slice(&[0x06, 0x01]);
        bytes.extend_from_slice(&jump);
    }
    for flag in [&[0x2B, 0x2F, 0x01][..], &[0x2B, 0x52, 0x00][..]] {
        bytes.extend_from_slice(flag);
        bytes.extend_from_slice(&[0x06, 0x01]);
        bytes.extend_from_slice(&jump);
    }
    for guard in [
        &[0x21, 0x01, 0x40, 0x01, 0x00][..],
        &[0x21, 0x92, 0x40, 0x07, 0x00][..],
    ] {
        bytes.extend_from_slice(guard);
        bytes.extend_from_slice(&[0x06, 0x01]);
        bytes.extend_from_slice(&jump);
    }
    bytes.extend_from_slice(&[0x0F, 0x00]);
    bytes.extend_from_slice(&text.raw().to_le_bytes());
    bytes.extend_from_slice(&[0x09, 0x04, 0x6C, 0x02]);
    bytes
}

/// The moving-in script: the `msgbox` first, then other commands.
fn moving_in(text: GbaPtr) -> Vec<u8> {
    let mut bytes = vec![0x0F, 0x00];
    bytes.extend_from_slice(&text.raw().to_le_bytes());
    bytes.extend_from_slice(&[0x09, 0x04, 0x6C, 0x02]);
    bytes.resize(SCRIPT_LEN, 0x02);
    bytes
}

fn fixture() -> RomFixture {
    RomFixture::new()
        .emerald_header()
        // Not an `EOS`: the string follows other data, not another string.
        .write(STREAM - 1, &[0xC0])
        .write(STREAM, &MESSAGE)
        .write(COPY - 1, &[0xC0])
        .write(COPY, &MESSAGE)
        .write(SCRIPT, &script(at(STREAM)))
        .write(MOVING_IN, &moving_in(at(STREAM)))
}

fn written(
    rom: &Rom,
    root: Option<MomFreshSaveMessageRoot>,
) -> Result<Vec<(String, EntryKind, Vec<u8>)>, ImportError> {
    let roots = Roots {
        mom_fresh_save_message: root,
        ..Roots::NONE
    };
    let mut writer = PackWriter::new();
    write(rom, &roots, &mut writer)?;
    let bytes = writer.finish().expect("the queued entries are valid");
    let directory = parse_directory(&bytes).expect("the pack parses");
    Ok(directory
        .into_iter()
        .map(|entry| {
            let payload = bytes[entry.offset..entry.offset + entry.length].to_vec();
            (entry.id, entry.kind, payload)
        })
        .collect())
}

fn decode(rom: &Rom, root: MomFreshSaveMessageRoot) -> Result<Vec<u8>, ImportError> {
    decode_mom_fresh_save_message_payload(&rom.reader(), &root)
}

fn mismatch(err: &ImportError, expected: &str) -> bool {
    matches!(err, ImportError::StructMismatch { root: PACK_ID, field } if *field == expected)
}

#[test]
fn a_matching_root_yields_the_canonical_record() {
    let rom = rom_of(fixture());
    let entries = written(&rom, Some(root())).expect("a consistent record");
    let [(id, kind, payload)] = entries.as_slice() else {
        panic!("one entry, got {}", entries.len())
    };
    assert_eq!(id, PACK_ID);
    assert_eq!(*kind, EntryKind::Raw);
    let message = MomFreshSaveMessage::decode(payload).expect("canonical bytes");
    assert_eq!(message.tokens(), MESSAGE);
    assert_eq!(*payload, decode(&rom, root()).expect("a record"));
}

#[test]
fn a_profile_without_the_root_writes_nothing() {
    let rom = rom_of(fixture());
    assert!(written(&rom, None).expect("no root is no work").is_empty());
}

#[test]
fn the_witness_is_the_upstream_script() {
    assert_eq!(SCRIPT_LEN, 74);
    assert_eq!(MESSAGE_POINTER_OFFSET, 66);
    assert!(is_witness(&script(at(STREAM))));
    // Only the destinations are free.
    let mut other_jumps = script(at(STREAM));
    for offset in [9, 20, 29, 38, 49, 60] {
        other_jumps[offset..offset + 4].copy_from_slice(&0x0812_3456u32.to_le_bytes());
    }
    assert!(is_witness(&other_jumps));
    other_jumps[MESSAGE_POINTER_OFFSET..MESSAGE_POINTER_OFFSET + 4]
        .copy_from_slice(&0x0900_0000u32.to_le_bytes());
    assert!(is_witness(&other_jumps));
}

#[test]
fn every_fixed_witness_byte_is_checked() {
    let good = script(at(STREAM));
    let free = [9, 20, 29, 38, 49, 60, 66];
    let mut checked = 0;
    for position in 0..SCRIPT_LEN {
        if free
            .iter()
            .any(|start| (*start..*start + 4).contains(&position))
        {
            continue;
        }
        let mut bad = good.clone();
        bad[position] ^= 0x01;
        assert!(!is_witness(&bad), "byte {position}");
        checked += 1;
    }
    assert_eq!(checked, SCRIPT_LEN - free.len() * 4);
    assert!(!is_witness(&good[..SCRIPT_LEN - 1]));
    assert!(!is_witness(&[]));
}

#[test]
fn a_script_with_a_changed_command_is_refused() {
    for (position, byte) in [
        (0, 0x6B),
        (1, 0x5B),
        (3, 0x83),
        (66 - 2, 0x01),
        (SCRIPT_LEN - 1, 0x03),
    ] {
        let mut bytes = script(at(STREAM));
        bytes[position] = byte;
        let rom = rom_of(fixture().write(SCRIPT, &bytes));
        let err = decode(&rom, root()).unwrap_err();
        assert!(
            mismatch(&err, "mom fresh save message script witness"),
            "{position}: {err}"
        );
    }
}

#[test]
fn the_moving_in_script_is_not_moms() {
    // It names the same text with the same `msgbox`, and still is not Mom.
    let rom = rom_of(fixture());
    let wrong = MomFreshSaveMessageRoot {
        script: at(MOVING_IN),
        ..root()
    };
    let err = decode(&rom, wrong).unwrap_err();
    assert!(
        mismatch(&err, "mom fresh save message script witness"),
        "{err}"
    );

    // Nor is the final `msgbox` alone.
    let wrong = MomFreshSaveMessageRoot {
        script: at(SCRIPT + MESSAGE_POINTER_OFFSET - 2),
        ..root()
    };
    let err = decode(&rom, wrong).unwrap_err();
    assert!(
        mismatch(&err, "mom fresh save message script witness"),
        "{err}"
    );
}

#[test]
fn a_root_naming_other_text_than_the_command_is_refused() {
    // Two identical copies: equal bytes do not excuse an unequal address.
    let rom = rom_of(fixture());
    let other = MomFreshSaveMessageRoot {
        addr: at(COPY),
        ..root()
    };
    let err = decode(&rom, other).unwrap_err();
    assert!(
        mismatch(&err, "mom fresh save message text pointer"),
        "{err}"
    );

    let rom = rom_of(fixture().write(SCRIPT, &script(at(COPY))));
    assert_eq!(
        decode(&rom, other).expect("the command names the copy"),
        decode(&rom_of(fixture()), root()).expect("the original")
    );
}

#[test]
fn an_unset_root_is_refused() {
    let rom = rom_of(fixture());
    let no_text = MomFreshSaveMessageRoot {
        addr: GbaPtr::AT_BASE,
        ..root()
    };
    let no_script = MomFreshSaveMessageRoot {
        script: GbaPtr::AT_BASE,
        ..root()
    };
    assert!(mismatch(
        &decode(&rom, no_text).unwrap_err(),
        "mom fresh save message address"
    ));
    assert!(mismatch(
        &decode(&rom, no_script).unwrap_err(),
        "mom fresh save message script"
    ));
}

#[test]
fn an_invalid_message_pointer_is_refused() {
    // The operand is no cartridge address.
    let mut bytes = script(at(STREAM));
    bytes[MESSAGE_POINTER_OFFSET..MESSAGE_POINTER_OFFSET + 4]
        .copy_from_slice(&0x0200_0000u32.to_le_bytes());
    let rom = rom_of(fixture().write(SCRIPT, &bytes));
    let err = decode(&rom, root()).unwrap_err();
    assert!(
        matches!(err, ImportError::PointerOutOfRange { at, raw: 0x0200_0000 } if at == SCRIPT + MESSAGE_POINTER_OFFSET),
        "{err}"
    );

    // A cartridge address past the image, root and command agreeing.
    let off_image = MomFreshSaveMessageRoot {
        addr: at(ROM_SIZE),
        ..root()
    };
    let rom = rom_of(fixture().write(SCRIPT, &script(at(ROM_SIZE))));
    let err = decode(&rom, off_image).unwrap_err();
    assert!(matches!(err, ImportError::Truncated { .. }), "{err}");
}

#[test]
fn a_script_cut_by_the_end_of_the_image_is_refused() {
    let start = ROM_SIZE - SCRIPT_LEN + 1;
    let bytes = script(at(STREAM));
    let rom = rom_of(fixture().write(start, &bytes[..SCRIPT_LEN - 1]));
    let cut = MomFreshSaveMessageRoot {
        script: at(start),
        ..root()
    };
    let err = decode(&rom, cut).unwrap_err();
    assert!(matches!(err, ImportError::Truncated { .. }), "{err}");
}

#[test]
fn a_stream_cut_by_the_end_of_the_image_is_refused() {
    // No terminator, a placeholder lead with no operand, and control
    // sequences missing operands, each at the very end of the image.
    for cut in [
        &[0xC1, 0xC2][..],
        &[0xC1, 0xFD][..],
        &[0xFC][..],
        &[0xFC, 0x08][..],
        &[0xFC, 0x04, 0xFF, 0xFF][..],
    ] {
        let at_end = ROM_SIZE - cut.len();
        let rom = rom_of(
            fixture()
                .write(at_end, cut)
                .write(SCRIPT, &script(at(at_end))),
        );
        let tail = MomFreshSaveMessageRoot {
            addr: at(at_end),
            ..root()
        };
        let err = decode(&rom, tail).unwrap_err();
        assert!(
            matches!(err, ImportError::Truncated { at, .. } if at == at_end),
            "{cut:02X?}: {err}"
        );
    }
}

#[test]
fn a_control_operand_equal_to_eos_does_not_end_the_stream() {
    // `{PAUSE 255}`, a letter, the placeholder, `EOS`.
    let planted = [0xFC, 0x08, 0xFF, 0xC1, 0xFD, 0x01, 0xFF];
    let rom = rom_of(fixture().write(STREAM, &planted));
    let payload = decode(&rom, root()).expect("a valid stream");
    let message = MomFreshSaveMessage::decode(&payload).expect("canonical bytes");
    assert_eq!(message.tokens(), planted);
}

#[test]
fn a_stream_the_schema_rejects_is_a_schema_error() {
    // An unassigned extended control.
    let rom = rom_of(fixture().write(STREAM, &[0xC1, 0xFD, 0x01, 0xFC, 0x7F, 0xFF]));
    let err = decode(&rom, root()).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::MomFreshSaveMessage {
                id: PACK_ID,
                source: MomFreshSaveMessageError::MalformedString { .. }
            }
        ),
        "{err}"
    );

    // Well formed, but no player placeholder.
    let rom = rom_of(fixture().write(STREAM, &[0xC1, 0xC2, 0xFF]));
    let err = decode(&rom, root()).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::MomFreshSaveMessage {
                id: PACK_ID,
                source: MomFreshSaveMessageError::MissingPlayerPlaceholder
            }
        ),
        "{err}"
    );
}
