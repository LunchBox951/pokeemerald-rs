//! Start-menu message reader tests over a synthetic ROM.
//!
//! Every message body is invented: a letter or two, a newline, and the
//! terminator, with the controls the schema walks planted where a test needs
//! them. The fixture plants twelve streams, reads them back through `assets`'
//! own decoder, and each failure test breaks one root or one stream at a
//! time. No upstream text and no ROM bytes appear here.

use assets::pack::{StartMenuMessage, StartMenuMessageError, StartMenuMessageTable};
use pack_format::{parse_directory, EntryKind, PackWriter};

use super::{decode_start_menu_message_payload, write, PACK_ID};
use crate::error::ImportError;
use crate::fixture::RomFixture;
use crate::reader::{GbaPtr, ROM_BASE};
use crate::rom::{Rom, ROM_SIZE};
use crate::roots::{Roots, StartMenuMessageRoot};

/// Where the fixture plants the first stream, and the gap between streams.
const FIRST: usize = 0x2000;
const STRIDE: usize = 0x40;

/// The canonical position of the one message that must hold `{PLAYER}`.
const PLAYER_POSITION: usize = 8;
/// The canonical position the fixture gives a `{PAUSE_UNTIL_PRESS}`.
const PAUSE_POSITION: usize = 5;

fn at(off: usize) -> GbaPtr {
    GbaPtr::at(ROM_BASE + u32::try_from(off).expect("a fixture offset fits in u32"))
}

fn offset_of(position: usize) -> usize {
    FIRST + position * STRIDE
}

/// An invented stream for the message at `position`: distinct per position.
fn stream_of(position: usize) -> Vec<u8> {
    let letter = 0xBB + u8::try_from(position).expect("a small position");
    match position {
        // `{PLAYER}` then a letter.
        PLAYER_POSITION => vec![0xFD, 0x01, letter, 0xFF],
        // A letter, `{PAUSE_UNTIL_PRESS}`, a letter, a newline.
        PAUSE_POSITION => vec![letter, 0xFC, 0x09, letter, 0xFE, 0xFF],
        _ => vec![letter, letter, 0xFE, letter, 0xFF],
    }
}

fn root(position: usize, addr: GbaPtr) -> StartMenuMessageRoot {
    StartMenuMessageRoot {
        symbol: StartMenuMessage::ALL[position].symbol(),
        addr,
    }
}

fn root_list() -> Vec<StartMenuMessageRoot> {
    (0..StartMenuMessage::ALL.len())
        .map(|position| root(position, at(offset_of(position))))
        .collect()
}

fn leak(roots: Vec<StartMenuMessageRoot>) -> &'static [StartMenuMessageRoot] {
    Box::leak(roots.into_boxed_slice())
}

fn roots() -> &'static [StartMenuMessageRoot] {
    leak(root_list())
}

/// `roots()` with the root at `position` replaced.
fn roots_with(position: usize, addr: GbaPtr) -> &'static [StartMenuMessageRoot] {
    let mut list = root_list();
    list[position] = root(position, addr);
    leak(list)
}

fn rom_of(rom: RomFixture) -> Rom {
    Rom::from_bytes(rom.finish()).expect("the fixture header is valid")
}

/// Twelve streams, each after an `EOS`, each followed by invented filler.
fn fixture() -> RomFixture {
    let mut rom = RomFixture::new().emerald_header();
    for position in 0..StartMenuMessage::ALL.len() {
        let planted = stream_of(position);
        let at = offset_of(position);
        rom = rom
            .write(at - 1, &[0xFF])
            .write(at, &planted)
            .write(at + planted.len(), &[0xD5, 0xD5, 0xFF]);
    }
    rom
}

/// What the domain queued: each entry's id, kind, and payload.
type Written = Vec<(String, EntryKind, Vec<u8>)>;

fn written(
    rom: &Rom,
    start_menu_messages: &'static [StartMenuMessageRoot],
) -> Result<Written, ImportError> {
    let roots = Roots {
        start_menu_messages,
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

fn assert_mismatch(err: &ImportError, expected: &str) {
    assert!(
        matches!(err, ImportError::StructMismatch { root: PACK_ID, field } if *field == expected),
        "{err}"
    );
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

    let table = StartMenuMessageTable::decode(payload).expect("canonical bytes");
    for (position, message) in StartMenuMessage::ALL.into_iter().enumerate() {
        // Each stream stops at its own `EOS`; the filler planted after it is
        // not read.
        assert_eq!(table.tokens(message), stream_of(position), "{message:?}");
    }
}

#[test]
fn the_payload_reader_and_the_domain_agree() {
    let rom = rom_of(fixture());
    let payload = decode_start_menu_message_payload(&rom.reader(), roots()).expect("a table");
    let entries = written(&rom, roots()).expect("a table");
    assert_eq!(entries[0].2, payload);
}

#[test]
fn a_profile_without_start_menu_messages_writes_nothing() {
    let rom = rom_of(fixture());
    let entries = written(&rom, &[]).expect("no roots is no work");
    assert!(entries.is_empty());
    let err = decode_start_menu_message_payload(&rom.reader(), &[]).unwrap_err();
    assert_mismatch(&err, "start-menu message roots");
}

#[test]
fn roots_outside_the_inventory_are_refused() {
    let rom = rom_of(fixture());
    let list = root_list();

    let mut surplus = list.clone();
    surplus.push(list[0]);
    let missing = list[..list.len() - 1].to_vec();

    let mut swapped = list.clone();
    swapped.swap(0, 1);

    let mut renamed = list.clone();
    renamed[3].symbol = "gText_Other";

    let mut duplicated = list.clone();
    duplicated[4] = duplicated[3];

    let mut unset = list;
    unset[7].addr = GbaPtr::AT_BASE;

    for (bad, expected) in [
        (surplus, "start-menu message roots"),
        (missing, "start-menu message roots"),
        (swapped, "start-menu message symbol"),
        (renamed, "start-menu message symbol"),
        (duplicated, "start-menu message symbol"),
        (unset, "start-menu message address"),
    ] {
        let err = written(&rom, leak(bad)).unwrap_err();
        assert_mismatch(&err, expected);
    }
}

#[test]
fn an_address_off_the_image_or_an_unterminated_tail_is_refused() {
    let rom = rom_of(fixture());
    let err = written(&rom, roots_with(2, at(ROM_SIZE))).unwrap_err();
    assert!(matches!(err, ImportError::Truncated { .. }), "{err}");

    // The last bytes of the image hold a string with no terminator.
    let rom = rom_of(fixture().write(ROM_SIZE - 3, &[0xBB, 0xBC, 0xBD]));
    let err = written(&rom, roots_with(2, at(ROM_SIZE - 3))).unwrap_err();
    assert!(
        matches!(err, ImportError::Truncated { at, .. } if at == ROM_SIZE - 3),
        "{err}"
    );
}

#[test]
fn a_stream_with_an_unassigned_control_is_a_schema_error() {
    // `0xFC 0x7F` is no extended control the charmap assigns.
    for position in [0, 6, 11] {
        let rom = rom_of(fixture().write(offset_of(position), &[0xFC, 0x7F, 0xFF]));
        let err = written(&rom, roots()).unwrap_err();
        assert!(
            matches!(
                err,
                ImportError::StartMenuMessage {
                    id: PACK_ID,
                    source: StartMenuMessageError::MalformedString { position: at, .. }
                } if at == position
            ),
            "{position}: {err}"
        );
    }
}

#[test]
fn a_player_message_without_the_placeholder_is_refused() {
    let rom = rom_of(fixture().write(offset_of(PLAYER_POSITION), &[0xBB, 0xBC, 0xFF]));
    let err = written(&rom, roots()).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::StartMenuMessage {
                id: PACK_ID,
                source: StartMenuMessageError::MissingPlayerPlaceholder {
                    position: PLAYER_POSITION
                }
            }
        ),
        "{err}"
    );
}

#[test]
fn a_player_lookalike_inside_another_operand_is_not_the_placeholder() {
    // `{PAUSE 1}` then a letter: the `FD 01` is not here, only operand bytes
    // that could be mistaken for it by a byte search.
    let planted = [0xFC, 0x08, 0xFD, 0x01, 0xBB, 0xFF];
    let rom = rom_of(fixture().write(offset_of(PLAYER_POSITION), &planted));
    let result = written(&rom, roots());
    // `FC 08` takes one operand (`FD`), so `01` stands alone as a character
    // and the stream holds no placeholder token.
    let err = result.unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::StartMenuMessage {
                source: StartMenuMessageError::MissingPlayerPlaceholder { .. },
                ..
            }
        ),
        "{err}"
    );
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
        let rom = rom_of(fixture().write(offset_of(0), planted));
        let entries = written(&rom, roots()).expect("a valid stream with an FF operand");
        let table = StartMenuMessageTable::decode(&entries[0].2).expect("canonical bytes");
        assert_eq!(
            table.tokens(StartMenuMessage::ALL[0]),
            planted,
            "{planted:02X?}"
        );
    }
}

#[test]
fn a_pause_until_press_with_adjacent_text_is_kept_as_written() {
    let rom = rom_of(fixture());
    let entries = written(&rom, roots()).expect("a table");
    let table = StartMenuMessageTable::decode(&entries[0].2).expect("canonical bytes");
    let tokens = table.tokens(StartMenuMessage::ALL[PAUSE_POSITION]);
    assert_eq!(tokens, stream_of(PAUSE_POSITION));
    assert!(tokens.windows(2).any(|pair| pair == [0xFC, 0x09]));
}

#[test]
fn a_control_sequence_cut_by_the_end_of_the_image_is_refused() {
    for cut in [
        &[0xFC][..],
        &[0xFC, 0x08][..],
        &[0xFC, 0x04, 0xFF, 0xFF][..],
        &[0xFD][..],
    ] {
        let at_end = ROM_SIZE - cut.len();
        let rom = rom_of(fixture().write(at_end, cut));
        let err = written(&rom, roots_with(10, at(at_end))).unwrap_err();
        assert!(
            matches!(err, ImportError::Truncated { at, .. } if at == at_end),
            "{cut:02X?}: {err}"
        );
    }
}
