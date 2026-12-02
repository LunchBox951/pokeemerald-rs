use super::super::{
    AssetPack, FieldMessage, FieldMessageError, FieldMessageTable, PackError, FIELD_MESSAGE_COUNT,
};
use super::shared::{
    pack_bytes, write_pack, write_synthetic_pack, Entry, PALETTE_KIND_TAG, RAW_KIND_TAG,
};

const TABLE_PACK_ID: &str = "field-message/table";

/// Invented streams, one per record in ID order: charmap bytes with a
/// `{STR_VAR_1}`, `{STR_VAR_2}`, `\p`, newline, pause and `EOS` between them.
const STREAMS: [&[u8]; FIELD_MESSAGE_COUNT] = [
    &[0xFD, 0x02, 0xBB, 0xFB, 0xFE, 0xFF],
    &[0xBC, 0xFE, 0xBD, 0xFF],
    &[0xFD, 0x02, 0xBE, 0xFC, 0x09, 0xFF],
    &[0xBF, 0xFD, 0x03, 0xFE, 0xFD, 0x02, 0xFF],
    &[0xC0, 0xFF],
];

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn canonical(streams: [&[u8]; FIELD_MESSAGE_COUNT]) -> Vec<u8> {
    let mut out = b"FMSG".to_vec();
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&5u16.to_le_bytes());
    for (id, stream) in (0u16..).zip(streams) {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
        out.extend_from_slice(stream);
    }
    out
}

fn with_stream(id: usize, stream: &'static [u8]) -> Vec<u8> {
    let mut streams = STREAMS;
    streams[id] = stream;
    canonical(streams)
}

fn entries() -> Vec<(u16, &'static [u8])> {
    (0u16..).zip(STREAMS).collect()
}

#[test]
fn inventory_is_the_poison_faint_and_take_item_symbols() {
    assert_eq!(FIELD_MESSAGE_COUNT, 5);
    let symbols = [
        "gText_PkmnFainted_FldPsn",
        "gText_NoPokemon",
        "gText_PkmnNotHolding",
        "gText_ReceivedItemFromPkmn",
        "gText_BagFullCouldNotRemoveItem",
    ];
    for (index, (message, symbol)) in (0u16..).zip(FieldMessage::ALL.into_iter().zip(symbols)) {
        assert_eq!(message.id(), index);
        assert_eq!(message.symbol(), symbol);
    }
}

#[test]
fn canonical_bytes_decode_and_reencode_identically() {
    let bytes = canonical(STREAMS);
    assert_eq!(bytes.len(), 8 + 5 * 6 + 6 + 4 + 6 + 7 + 2);
    let table = FieldMessageTable::decode(&bytes).unwrap();
    assert_eq!(table.encode(), bytes);
    for (message, stream) in FieldMessage::ALL.into_iter().zip(STREAMS) {
        assert_eq!(table.string(message), stream);
    }
}

#[test]
fn from_entries_encodes_canonically_in_any_order() {
    let table = FieldMessageTable::from_entries(entries()).unwrap();
    assert_eq!(table.encode(), canonical(STREAMS));
    let reversed = FieldMessageTable::from_entries(entries().into_iter().rev()).unwrap();
    assert_eq!(reversed, table);
}

#[test]
fn constructor_refuses_missing_duplicate_and_unknown_ids() {
    assert_eq!(
        FieldMessageTable::from_entries([]),
        Err(FieldMessageError::MissingId { id: 0 })
    );
    for omitted in 0..FIELD_MESSAGE_COUNT {
        let items = entries()
            .into_iter()
            .filter(|(id, _)| usize::from(*id) != omitted);
        assert_eq!(
            FieldMessageTable::from_entries(items),
            Err(FieldMessageError::MissingId {
                id: u16::try_from(omitted).unwrap()
            })
        );
    }
    let mut duplicated = entries();
    duplicated.push((4, STREAMS[4]));
    assert_eq!(
        FieldMessageTable::from_entries(duplicated),
        Err(FieldMessageError::DuplicateId { id: 4 })
    );
    let mut unknown = entries();
    unknown.push((5, STREAMS[0]));
    assert_eq!(
        FieldMessageTable::from_entries(unknown),
        Err(FieldMessageError::IdOutOfRange { id: 5 })
    );
}

#[test]
fn every_truncated_prefix_is_refused() {
    let bytes = canonical(STREAMS);
    for len in 0..bytes.len() {
        assert_eq!(
            FieldMessageTable::decode(&bytes[..len]),
            Err(FieldMessageError::Truncated),
            "prefix {len}"
        );
    }
}

#[test]
fn header_and_record_faults_are_refused() {
    let good = canonical(STREAMS);
    let mut bad = good.clone();
    bad[0] = b'B';
    assert_eq!(
        FieldMessageTable::decode(&bad),
        Err(FieldMessageError::BadMagic)
    );
    let mut bad = good.clone();
    bad[4] = 2;
    assert_eq!(
        FieldMessageTable::decode(&bad),
        Err(FieldMessageError::UnsupportedVersion(2))
    );
    let mut bad = good.clone();
    bad[6] = 1;
    assert_eq!(
        FieldMessageTable::decode(&bad),
        Err(FieldMessageError::HeaderMismatch { found: 1 })
    );
    let mut bad = good.clone();
    bad[8] = 5;
    assert_eq!(
        FieldMessageTable::decode(&bad),
        Err(FieldMessageError::IdOutOfRange { id: 5 })
    );
    let mut bad = good.clone();
    bad[10..14].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        FieldMessageTable::decode(&bad),
        Err(FieldMessageError::Truncated)
    );
    let mut bad = good;
    bad.push(0);
    assert_eq!(
        FieldMessageTable::decode(&bad),
        Err(FieldMessageError::TrailingBytes)
    );
}

#[test]
fn a_record_repeating_an_id_is_refused() {
    let mut bad = canonical(STREAMS);
    let second_record = 8 + 6 + STREAMS[0].len();
    bad[second_record..second_record + 2].copy_from_slice(&0u16.to_le_bytes());
    assert_eq!(
        FieldMessageTable::decode(&bad),
        Err(FieldMessageError::DuplicateId { id: 0 })
    );
}

#[test]
fn token_streams_are_walked_by_token_in_every_record() {
    let ok: &[&[u8]] = &[
        &[0xFF],
        STREAMS[2],
        &[0xFD, 0xFF, 0xFF],
        &[0xFC, 0x08, 0x20, 0xFF],
    ];
    let bad: &[&[u8]] = &[
        &[],
        &[0xFD],
        &[0xFC],
        &[0xFC, 0x99, 0xFF],
        &[0xFF, 0xFF],
        &[0xFD, 0x02, 0x00],
        &[0xFD, 0xFF],
    ];
    for id in 0..FIELD_MESSAGE_COUNT {
        for stream in ok {
            FieldMessageTable::decode(&with_stream(id, stream))
                .unwrap_or_else(|e| panic!("{id} {stream:02X?}: {e}"));
        }
        for stream in bad {
            assert!(
                matches!(
                    FieldMessageTable::decode(&with_stream(id, stream)),
                    Err(FieldMessageError::MalformedString { id: found, .. })
                        if usize::from(found) == id
                ),
                "{id} {stream:02X?}"
            );
        }
    }
}

fn pack_with(kind_tag: u8, payload: Vec<u8>) -> Vec<u8> {
    pack_bytes(vec![Entry {
        id: TABLE_PACK_ID,
        kind_tag,
        meta: if kind_tag == PALETTE_KIND_TAG {
            2u16.to_le_bytes().to_vec()
        } else {
            vec![]
        },
        payload,
    }])
}

fn load(name: &str, bytes: &[u8]) -> AssetPack {
    let path = write_pack(name, bytes);
    let pack = AssetPack::load(&path).unwrap();
    let _ = std::fs::remove_file(path);
    pack
}

#[test]
fn accessor_valid_missing_wrong_kind_and_malformed() {
    let pack = load("fmsg-ok", &pack_with(RAW_KIND_TAG, canonical(STREAMS)));
    let table = pack.field_messages().unwrap();
    for (message, stream) in FieldMessage::ALL.into_iter().zip(STREAMS) {
        assert_eq!(table.string(message), stream);
    }

    let pack = load("fmsg-missing", &pack_bytes(vec![]));
    assert!(matches!(
        pack.field_messages(),
        Err(PackError::UnknownAsset(_))
    ));

    let pack = load("fmsg-kind", &pack_with(PALETTE_KIND_TAG, vec![0; 4]));
    assert!(matches!(
        pack.field_messages(),
        Err(PackError::WrongKind { .. })
    ));

    let mut bad = canonical(STREAMS);
    bad.truncate(bad.len() - 1);
    let pack = load("fmsg-bad", &pack_with(RAW_KIND_TAG, bad));
    assert!(matches!(
        pack.field_messages(),
        Err(PackError::FieldMessageDecode {
            source: FieldMessageError::Truncated,
            ..
        })
    ));

    let pack = load(
        "fmsg-open",
        &pack_with(RAW_KIND_TAG, with_stream(4, &[0xC0])),
    );
    assert!(matches!(
        pack.field_messages(),
        Err(PackError::FieldMessageDecode {
            source: FieldMessageError::MalformedString { .. },
            ..
        })
    ));
}

#[test]
fn a_pack_from_the_format_without_field_messages_is_refused_on_load() {
    const PREVIOUS_FORMAT_VERSION: u32 = 11;
    let path = write_synthetic_pack("field-message-previous-version");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[8..12].copy_from_slice(&PREVIOUS_FORMAT_VERSION.to_le_bytes());
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(
        AssetPack::load(&path).map(|_| ()),
        Err(PackError::UnsupportedVersion(PREVIOUS_FORMAT_VERSION))
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_pack_whose_field_message_table_holds_one_record_is_refused_on_load() {
    const PREVIOUS_FORMAT_VERSION: u32 = 15;
    let path = write_synthetic_pack("field-message-one-record-version");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[8..12].copy_from_slice(&PREVIOUS_FORMAT_VERSION.to_le_bytes());
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(
        AssetPack::load(&path).map(|_| ()),
        Err(PackError::UnsupportedVersion(PREVIOUS_FORMAT_VERSION))
    );
    let _ = std::fs::remove_file(path);
}
