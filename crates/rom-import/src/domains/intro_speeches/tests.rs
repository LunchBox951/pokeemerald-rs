//! Intro-speech reader tests over a synthetic ROM with invented streams.
//!
//! The fixture plants eight distinct invented streams (the two name messages
//! carry the `{PLAYER}` token) and reads them back through `assets`' own
//! decoder. The failure tests break one root or one stream at a time.

use assets::pack::{IntroSpeechError, IntroSpeechTable, INTRO_SPEECH_LABELS};
use pack_format::{parse_directory, EntryKind, PackWriter};

use super::{decode_intro_speech_payload, write, PACK_ID};
use crate::error::ImportError;
use crate::fixture::RomFixture;
use crate::reader::{GbaPtr, ROM_BASE};
use crate::rom::{Rom, ROM_SIZE};
use crate::roots::{IntroSpeechRoot, Roots};

/// Where the fixture plants the first stream; each later one sits `STRIDE`
/// bytes on, after a spacer `EOS`.
const FIRST: usize = 0x2000;
const STRIDE: usize = 0x20;
/// Positions whose stream must keep the player placeholder.
const PLAYER_POSITIONS: [usize; 2] = [5, 6];

fn at(off: usize) -> GbaPtr {
    GbaPtr::at(ROM_BASE + u32::try_from(off).expect("a fixture offset fits in u32"))
}

fn offset(position: usize) -> usize {
    FIRST + position * STRIDE
}

/// A distinct invented stream per position.
fn stream(position: usize) -> Vec<u8> {
    let glyph = 0xC0 + u8::try_from(position).expect("a position fits in u8");
    if PLAYER_POSITIONS.contains(&position) {
        vec![glyph, 0xFD, 0x01, glyph, 0xFB, 0xFF]
    } else {
        vec![glyph, glyph, 0xFE, 0xFF]
    }
}

fn roots_with(addr_of: impl Fn(usize) -> GbaPtr) -> &'static [IntroSpeechRoot] {
    let roots: Vec<IntroSpeechRoot> = INTRO_SPEECH_LABELS
        .into_iter()
        .enumerate()
        .map(|(position, symbol)| IntroSpeechRoot {
            symbol,
            addr: addr_of(position),
        })
        .collect();
    Box::leak(roots.into_boxed_slice())
}

fn roots() -> &'static [IntroSpeechRoot] {
    roots_with(|position| at(offset(position)))
}

fn rom_of(rom: RomFixture) -> Rom {
    Rom::from_bytes(rom.finish()).expect("the fixture header is valid")
}

fn fixture() -> RomFixture {
    let mut rom = RomFixture::new().emerald_header();
    for position in 0..INTRO_SPEECH_LABELS.len() {
        rom = rom
            .write(offset(position) - 1, &[0xFF])
            .write(offset(position), &stream(position));
    }
    rom
}

/// What the domain queued: each entry's id, kind, and payload.
type Written = Vec<(String, EntryKind, Vec<u8>)>;

fn written(rom: &Rom, intro_speeches: &'static [IntroSpeechRoot]) -> Result<Written, ImportError> {
    let roots = Roots {
        intro_speeches,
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

/// Roots whose stream at `position` is read from `addr` instead.
fn moved(position: usize, addr: GbaPtr) -> &'static [IntroSpeechRoot] {
    roots_with(|at_position| {
        if at_position == position {
            addr
        } else {
            at(offset(at_position))
        }
    })
}

fn schema_error(err: &ImportError) -> Option<&IntroSpeechError> {
    match err {
        ImportError::IntroSpeech {
            id: PACK_ID,
            source,
        } => Some(source),
        _ => None,
    }
}

#[test]
fn matching_roots_yield_the_canonical_table() {
    let rom = rom_of(fixture());
    let entries = written(&rom, roots()).expect("a consistent table");
    let [(id, kind, payload)] = entries.as_slice() else {
        panic!("one entry, got {}", entries.len())
    };
    assert_eq!(id, PACK_ID);
    assert_eq!(*kind, EntryKind::Raw);

    let table = IntroSpeechTable::decode(payload).expect("canonical bytes");
    for (position, label) in INTRO_SPEECH_LABELS.into_iter().enumerate() {
        // Each stream stops at its own `EOS`; the spacer after it is not read.
        assert_eq!(
            table.speech(label),
            Some(stream(position).as_slice()),
            "{label}"
        );
    }
}

#[test]
fn the_payload_reader_and_the_domain_agree() {
    let rom = rom_of(fixture());
    let payload = decode_intro_speech_payload(&rom.reader(), roots()).expect("a table");
    let entries = written(&rom, roots()).expect("a table");
    assert_eq!(entries[0].2, payload);
}

#[test]
fn a_profile_without_intro_speeches_writes_nothing() {
    let rom = rom_of(fixture());
    let entries = written(&rom, &[]).expect("no roots is no work");
    assert!(entries.is_empty());
    let err = decode_intro_speech_payload(&rom.reader(), &[]).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::StructMismatch {
                root: PACK_ID,
                field: "intro speech roots"
            }
        ),
        "{err}"
    );
}

#[test]
fn roots_outside_the_inventory_are_refused() {
    let rom = rom_of(fixture());
    let all = roots();
    let partial: &'static [IntroSpeechRoot] = Box::leak(all[..7].to_vec().into_boxed_slice());
    let mut surplus_roots = all.to_vec();
    surplus_roots.push(all[0]);
    let surplus: &'static [IntroSpeechRoot] = Box::leak(surplus_roots.into_boxed_slice());
    let mut reordered_roots = all.to_vec();
    reordered_roots.swap(0, 1);
    let reordered: &'static [IntroSpeechRoot] = Box::leak(reordered_roots.into_boxed_slice());
    let mut duplicate_roots = all.to_vec();
    duplicate_roots[1] = all[0];
    let duplicate: &'static [IntroSpeechRoot] = Box::leak(duplicate_roots.into_boxed_slice());
    let mut renamed_roots = all.to_vec();
    renamed_roots[3].symbol = "gText_Other";
    let renamed: &'static [IntroSpeechRoot] = Box::leak(renamed_roots.into_boxed_slice());
    let unset = moved(4, GbaPtr::AT_BASE);
    for (bad, expected) in [
        (partial, "intro speech roots"),
        (surplus, "intro speech roots"),
        (reordered, "intro speech symbol"),
        (duplicate, "intro speech symbol"),
        (renamed, "intro speech symbol"),
        (unset, "intro speech address"),
    ] {
        let err = written(&rom, bad).unwrap_err();
        assert!(
            matches!(&err, ImportError::StructMismatch { root: PACK_ID, field } if *field == expected),
            "{expected}: {err}"
        );
    }
}

#[test]
fn an_address_outside_the_rom_window_cannot_be_a_root() {
    assert!(GbaPtr::new(0).is_none());
    assert!(GbaPtr::new(ROM_BASE - 1).is_none());
}

#[test]
fn an_address_off_the_image_or_an_unterminated_tail_is_refused() {
    let rom = rom_of(fixture());
    let err = written(&rom, moved(2, at(ROM_SIZE))).unwrap_err();
    assert!(
        matches!(err, ImportError::Truncated { at, .. } if at == ROM_SIZE),
        "{err}"
    );

    // The last bytes of the image hold a string with no terminator.
    let rom = rom_of(fixture().write(ROM_SIZE - 3, &[0xC0, 0xC1, 0xC2]));
    for position in [0, 1, 7] {
        let err = written(&rom, moved(position, at(ROM_SIZE - 3))).unwrap_err();
        assert!(
            matches!(err, ImportError::Truncated { at, .. } if at == ROM_SIZE - 3),
            "{position}: {err}"
        );
    }
}

#[test]
fn a_stream_with_an_unassigned_control_is_a_schema_error() {
    // `0xFC 0x7F` is no extended control the charmap assigns.
    for position in [0, 3, 5] {
        let rom = rom_of(fixture().write(offset(position), &[0xFC, 0x7F, 0xFF]));
        let err = written(&rom, roots()).unwrap_err();
        assert!(
            matches!(
                schema_error(&err),
                Some(IntroSpeechError::MalformedString { position: at, detail })
                    if *at == position && *detail == "unknown extended control"
            ),
            "{position}: {err}"
        );
    }
}

#[test]
fn a_control_operand_of_ff_is_read_through_to_the_real_eos() {
    // `{PAUSE 255}` then `EOS`, and the same around text; the filler after
    // each is also `0xFF`.
    for planted in [
        &[0xFC, 0x08, 0xFF, 0xFF][..],
        &[0x01, 0xFC, 0x08, 0xFF, 0x02, 0xFF][..],
        &[0x01, 0xFD, 0xFF, 0x02, 0xFF][..],
    ] {
        let rom = rom_of(fixture().write(offset(2), planted));
        let entries = written(&rom, roots()).expect("a valid stream with an FF operand");
        let table = IntroSpeechTable::decode(&entries[0].2).expect("canonical bytes");
        assert_eq!(
            table.speech(INTRO_SPEECH_LABELS[2]),
            Some(planted),
            "{planted:02X?}"
        );
    }
}

#[test]
fn a_control_sequence_cut_by_the_end_of_the_image_is_refused() {
    for cut in [
        &[0xFC][..],
        &[0xFC, 0x08][..],
        &[0xFC, 0x04, 0xFF, 0xFF][..],
        &[0xFD][..],
        &[0xFD, 0x01][..],
    ] {
        let at_end = ROM_SIZE - cut.len();
        let rom = rom_of(fixture().write(at_end, cut));
        let err = written(&rom, moved(6, at(at_end))).unwrap_err();
        assert!(
            matches!(err, ImportError::Truncated { at, .. } if at == at_end),
            "{cut:02X?}: {err}"
        );
    }
}

#[test]
fn the_player_placeholder_is_required_where_a_message_names_the_player() {
    for position in PLAYER_POSITIONS {
        // Present: the token in a different place still counts.
        let rom = rom_of(fixture().write(offset(position), &[0xFD, 0x01, 0xC0, 0xFF]));
        written(&rom, roots()).expect("a real placeholder token");

        // Absent, or only the same two bytes inside a control operand.
        for planted in [&[0xC0, 0xC1, 0xFF][..], &[0xFC, 0x08, 0xFD, 0xFF][..]] {
            let rom = rom_of(fixture().write(offset(position), planted));
            let err = written(&rom, roots()).unwrap_err();
            assert!(
                matches!(
                    schema_error(&err),
                    Some(IntroSpeechError::MissingPlayerPlaceholder { position: at })
                        if *at == position
                ),
                "{position} {planted:02X?}: {err}"
            );
        }
        // `FD 01` as the operand of a pause is not a placeholder.
        let rom = rom_of(fixture().write(offset(position), &[0xFC, 0x08, 0xFD, 0x01, 0xFF]));
        let err = written(&rom, roots()).unwrap_err();
        assert!(
            matches!(
                schema_error(&err),
                Some(IntroSpeechError::MissingPlayerPlaceholder { .. })
            ),
            "{err}"
        );
    }
}

#[test]
fn a_placeholder_in_an_unrelated_message_is_kept_not_substituted() {
    let rom = rom_of(fixture().write(offset(0), &[0xC0, 0xFD, 0x01, 0xFF]));
    let entries = written(&rom, roots()).expect("a placeholder anywhere is a token");
    let table = IntroSpeechTable::decode(&entries[0].2).expect("canonical bytes");
    assert_eq!(
        table.speech(INTRO_SPEECH_LABELS[0]),
        Some(&[0xC0, 0xFD, 0x01, 0xFF][..])
    );
}
