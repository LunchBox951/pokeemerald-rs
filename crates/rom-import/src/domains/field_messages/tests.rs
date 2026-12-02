//! Field-message reader tests over a synthetic ROM.
//!
//! The fixture plants five invented strings and reads them back through
//! `assets`' own decoder. The failure tests break one root or one stream at a
//! time.

use assets::pack::{FieldMessage, FieldMessageError, FieldMessageTable};
use pack_format::{parse_directory, EntryKind, PackWriter};

use super::{decode_field_message_payload, write, PACK_ID};
use crate::error::ImportError;
use crate::fixture::RomFixture;
use crate::reader::{GbaPtr, ROM_BASE};
use crate::rom::{Rom, ROM_SIZE};
use crate::roots::{FieldMessageRoot, Roots};

/// Where the fixture plants the first string; the rest follow at [`STRIDE`].
const STRING: usize = 0x2000;
const STRIDE: usize = 0x40;

/// Invented streams in [`FieldMessage::ALL`] order, each ending in `EOS`.
const STREAMS: [&[u8]; FieldMessage::ALL.len()] = [
    &[0xFD, 0x02, 0x00, 0xD5, 0xD6, 0xB0, 0xFB, 0xFE, 0xFF],
    &[0xD6, 0xD5, 0xFE, 0xD8, 0xFF],
    &[0xFD, 0x02, 0x00, 0xD7, 0xFC, 0x09, 0xFF],
    &[
        0xD8, 0xFD, 0x03, 0xFE, 0xD8, 0xFD, 0x02, 0xAD, 0xFC, 0x09, 0xFF,
    ],
    &[0xD9, 0xAB, 0xFC, 0x09, 0xFF],
];

fn at(off: usize) -> GbaPtr {
    GbaPtr::at(ROM_BASE + u32::try_from(off).expect("a fixture offset fits in u32"))
}

fn string_at(index: usize) -> usize {
    STRING + index * STRIDE
}

/// The inventory's roots, in order, with the root at `index` replaced by
/// `change`'s result. Leaked so each can be the `'static` slice [`Roots`] holds.
fn roots_with(
    index: usize,
    change: impl FnOnce(FieldMessageRoot) -> FieldMessageRoot,
) -> &'static [FieldMessageRoot] {
    let mut roots: Vec<_> = FieldMessage::ALL
        .into_iter()
        .enumerate()
        .map(|(i, message)| FieldMessageRoot {
            symbol: message.symbol(),
            addr: at(string_at(i)),
        })
        .collect();
    roots[index] = change(roots[index]);
    Box::leak(roots.into_boxed_slice())
}

fn roots() -> &'static [FieldMessageRoot] {
    roots_with(0, |root| root)
}

fn rom_of(rom: RomFixture) -> Rom {
    Rom::from_bytes(rom.finish()).expect("the fixture header is valid")
}

fn fixture() -> RomFixture {
    let mut rom = RomFixture::new().emerald_header();
    for (index, stream) in STREAMS.into_iter().enumerate() {
        let start = string_at(index);
        rom = rom
            .write(start - 1, &[0xFF])
            .write(start, stream)
            .write(start + stream.len(), &[0xD5, 0xD5, 0xFF]);
    }
    rom
}

/// What the domain queued: each entry's id, kind, and payload.
type Written = Vec<(String, EntryKind, Vec<u8>)>;

fn written(rom: &Rom, field_messages: &'static [FieldMessageRoot]) -> Result<Written, ImportError> {
    let roots = Roots {
        field_messages,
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

#[test]
fn matching_roots_yield_the_canonical_table() {
    let rom = rom_of(fixture());
    let entries = written(&rom, roots()).expect("a consistent table");
    let [(id, kind, payload)] = entries.as_slice() else {
        panic!("one entry, got {}", entries.len())
    };
    assert_eq!(id, PACK_ID);
    assert_eq!(*kind, EntryKind::Raw);

    let table = FieldMessageTable::decode(payload).expect("canonical bytes");
    // Each stream stops at its own `EOS`; the bytes planted after it are not read.
    for (message, stream) in FieldMessage::ALL.into_iter().zip(STREAMS) {
        assert_eq!(table.string(message), stream, "{}", message.symbol());
    }
}

#[test]
fn the_payload_reader_and_the_domain_agree() {
    let rom = rom_of(fixture());
    let payload = decode_field_message_payload(&rom.reader(), roots()).expect("a table");
    let entries = written(&rom, roots()).expect("a table");
    assert_eq!(entries[0].2, payload);
}

#[test]
fn a_profile_without_field_messages_writes_nothing() {
    let rom = rom_of(fixture());
    let entries = written(&rom, &[]).expect("no roots is no work");
    assert!(entries.is_empty());
    let err = decode_field_message_payload(&rom.reader(), &[]).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::StructMismatch {
                root: PACK_ID,
                field: "field message roots"
            }
        ),
        "{err}"
    );
}

#[test]
fn roots_outside_the_inventory_are_refused() {
    let rom = rom_of(fixture());
    let mut surplus = roots().to_vec();
    surplus.push(roots()[0]);
    let surplus: &'static [FieldMessageRoot] = Box::leak(surplus.into_boxed_slice());
    let short: &'static [FieldMessageRoot] = &roots()[..roots().len() - 1];
    for (bad, expected) in [
        (surplus, "field message roots"),
        (short, "field message roots"),
    ] {
        let err = written(&rom, bad).unwrap_err();
        assert!(
            matches!(&err, ImportError::StructMismatch { root: PACK_ID, field } if *field == expected),
            "{err}"
        );
    }
    for index in 0..FieldMessage::ALL.len() {
        let renamed = roots_with(index, |root| FieldMessageRoot {
            symbol: "gText_Other",
            ..root
        });
        let unset = roots_with(index, |root| FieldMessageRoot {
            addr: GbaPtr::AT_BASE,
            ..root
        });
        for (bad, expected) in [
            (renamed, "field message symbol"),
            (unset, "field message address"),
        ] {
            let err = written(&rom, bad).unwrap_err();
            assert!(
                matches!(&err, ImportError::StructMismatch { root: PACK_ID, field } if *field == expected),
                "{index}: {err}"
            );
        }
    }
}

#[test]
fn an_address_off_the_image_or_an_unterminated_tail_is_refused() {
    let rom = rom_of(fixture());
    for index in 0..FieldMessage::ALL.len() {
        let off_image = roots_with(index, |root| FieldMessageRoot {
            addr: at(ROM_SIZE),
            ..root
        });
        assert!(written(&rom, off_image).is_err(), "{index}");
    }

    // The last bytes of the image hold a string with no terminator.
    for index in 0..FieldMessage::ALL.len() {
        let rom = rom_of(fixture().write(ROM_SIZE - 3, &[0xFD, 0x02, 0x00]));
        let tail = roots_with(index, |root| FieldMessageRoot {
            addr: at(ROM_SIZE - 3),
            ..root
        });
        let err = written(&rom, tail).unwrap_err();
        assert!(
            matches!(err, ImportError::Truncated { at, .. } if at == ROM_SIZE - 3),
            "{index}: {err}"
        );
    }
}

#[test]
fn a_stream_cut_inside_a_control_sequence_is_a_schema_error() {
    // `{PAUSE}` takes an argument byte; here `EOS` ends the stream first.
    for index in 0..FieldMessage::ALL.len() {
        let rom = rom_of(fixture().write(string_at(index), &[0xFC, 0x08, 0xFF]));
        let err = written(&rom, roots()).unwrap_err();
        assert!(
            matches!(
                err,
                ImportError::FieldMessage {
                    id: PACK_ID,
                    source: FieldMessageError::MalformedString { id, .. }
                } if usize::from(id) == index
            ),
            "{index}: {err}"
        );
    }
}
