use super::super::{
    AssetPack, PackError, StartMenuMessage, StartMenuMessageError, StartMenuMessageTable,
    START_MENU_MESSAGE_COUNT,
};
use super::shared::{pack_bytes, write_pack, Entry, PALETTE_KIND_TAG, RAW_KIND_TAG};

const TABLE_PACK_ID: &str = "start-menu-message/table";

/// Hand-listed rather than read from the crate, so a reordered or renamed
/// inventory fails here.
const SYMBOLS: [&str; 12] = [
    "gText_AlreadySavedFile",
    "gText_BagFullCouldNotRemoveItem",
    "gText_ConfirmSave",
    "gText_DifferentSaveFile",
    "gText_MailMessageWillBeLost",
    "gText_MailSentToPC",
    "gText_MailTakenFromPkmn",
    "gText_PCMailboxFull",
    "gText_PlayerSavedGame",
    "gText_SaveError",
    "gText_SavingDontTurnOff",
    "gText_SendMailToPC",
];

/// The inventory position of the one message that names the player.
const PLAYER: usize = 8;

/// A distinct stream per position, so a lookup that returns the wrong record
/// fails; the player message carries its placeholder token.
fn stream(position: usize) -> Vec<u8> {
    let glyph = 0xA1 + u8::try_from(position).unwrap();
    if position == PLAYER {
        vec![0xFD, 0x01, glyph, 0xFF]
    } else {
        vec![glyph, 0xFF]
    }
}

fn streams() -> Vec<Vec<u8>> {
    (0..12).map(stream).collect()
}

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn record(key: &str, stream: &[u8]) -> Vec<u8> {
    let mut out = u16::try_from(key.len()).unwrap().to_le_bytes().to_vec();
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
    out.extend_from_slice(stream);
    out
}

fn wire(records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"SMMT".to_vec();
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&u16::try_from(records.len()).unwrap().to_le_bytes());
    for record in records {
        out.extend_from_slice(record);
    }
    out
}

fn records(streams: &[Vec<u8>]) -> Vec<Vec<u8>> {
    SYMBOLS
        .iter()
        .zip(streams)
        .map(|(key, stream)| record(key, stream))
        .collect()
}

fn canonical(streams: &[Vec<u8>]) -> Vec<u8> {
    wire(&records(streams))
}

fn entries(streams: &[Vec<u8>]) -> Vec<(&'static str, &[u8])> {
    SYMBOLS
        .iter()
        .copied()
        .zip(streams.iter().map(Vec::as_slice))
        .collect()
}

#[test]
fn inventory_is_the_twelve_messages_in_canonical_order() {
    assert_eq!(START_MENU_MESSAGE_COUNT, 12);
    let listed: Vec<&str> = StartMenuMessage::ALL.iter().map(|m| m.symbol()).collect();
    assert_eq!(listed, SYMBOLS);
    let mut sorted = SYMBOLS;
    sorted.sort_unstable();
    assert_eq!(sorted, SYMBOLS);
    // Only the player-saved message names the player; none of the `_Chat`
    // copies or the power-off save label is part of the inventory.
    for (position, message) in StartMenuMessage::ALL.into_iter().enumerate() {
        assert_eq!(message.needs_player_name(), position == PLAYER);
    }
    assert!(!SYMBOLS
        .iter()
        .any(|s| s.contains("Chat") || s.ends_with("Power")));
}

#[test]
fn canonical_bytes_decode_and_reencode_identically() {
    let streams = streams();
    let bytes = canonical(&streams);
    let table = StartMenuMessageTable::decode(&bytes).unwrap();
    assert_eq!(table.encode(), bytes);
    for (message, stream) in StartMenuMessage::ALL.into_iter().zip(&streams) {
        assert_eq!(table.tokens(message), stream.as_slice(), "{message:?}");
    }
}

#[test]
fn from_entries_encodes_canonically_in_any_order() {
    let streams = streams();
    let forward = StartMenuMessageTable::from_entries(entries(&streams)).unwrap();
    let mut items = entries(&streams);
    items.reverse();
    let reversed = StartMenuMessageTable::from_entries(items).unwrap();
    assert_eq!(forward.encode(), canonical(&streams));
    assert_eq!(reversed.encode(), forward.encode());
}

#[test]
fn constructor_refuses_missing_duplicate_and_unknown_messages() {
    let streams = streams();
    for drop in 0..12 {
        let mut items = entries(&streams);
        items.remove(drop);
        assert_eq!(
            StartMenuMessageTable::from_entries(items),
            Err(StartMenuMessageError::MissingMessage { position: drop })
        );
    }
    for repeat in 0..12 {
        let mut items = entries(&streams);
        items.push((SYMBOLS[repeat], streams[repeat].as_slice()));
        assert_eq!(
            StartMenuMessageTable::from_entries(items),
            Err(StartMenuMessageError::DuplicateMessage { position: repeat })
        );
    }
    for unknown in [
        "gText_SavingDontTurnOffPower",
        "gText_ConfirmSave_Chat",
        "gText_confirmsave",
        "gText_ConfirmSave ",
        "",
    ] {
        let mut items = entries(&streams);
        items[3].0 = unknown;
        assert_eq!(
            StartMenuMessageTable::from_entries(items),
            Err(StartMenuMessageError::UnknownMessage),
            "{unknown:?}"
        );
    }
}

#[test]
fn every_truncated_prefix_is_refused() {
    let bytes = canonical(&streams());
    for len in 0..bytes.len() {
        assert_eq!(
            StartMenuMessageTable::decode(&bytes[..len]),
            Err(StartMenuMessageError::Truncated),
            "prefix {len}"
        );
    }
}

#[test]
fn header_and_record_faults_are_refused() {
    let good = canonical(&streams());
    let mut bad = good.clone();
    bad[0] = b'B';
    assert_eq!(
        StartMenuMessageTable::decode(&bad),
        Err(StartMenuMessageError::BadMagic)
    );
    let mut bad = good.clone();
    bad[4] = 2;
    assert_eq!(
        StartMenuMessageTable::decode(&bad),
        Err(StartMenuMessageError::UnsupportedVersion(2))
    );
    let mut bad = good.clone();
    bad[6] = 11;
    assert_eq!(
        StartMenuMessageTable::decode(&bad),
        Err(StartMenuMessageError::HeaderMismatch { found: 11 })
    );
    // The first record's key length claims more bytes than the payload holds.
    let mut bad = good.clone();
    bad[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(
        StartMenuMessageTable::decode(&bad),
        Err(StartMenuMessageError::Truncated)
    );
    let stream_len_at = 8 + 2 + SYMBOLS[0].len();
    let mut bad = good.clone();
    bad[stream_len_at..stream_len_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        StartMenuMessageTable::decode(&bad),
        Err(StartMenuMessageError::Truncated)
    );
    let mut bad = good;
    bad.push(0);
    assert_eq!(
        StartMenuMessageTable::decode(&bad),
        Err(StartMenuMessageError::TrailingBytes)
    );
}

#[test]
fn records_duplicated_unknown_or_out_of_order_on_the_wire_are_refused() {
    let streams = streams();
    let good = records(&streams);

    let mut swapped = good.clone();
    swapped.swap(2, 6);
    assert_eq!(
        StartMenuMessageTable::decode(&wire(&swapped)),
        Err(StartMenuMessageError::OutOfOrder { position: 2 })
    );
    let mut rotated = good.clone();
    rotated.rotate_left(1);
    assert_eq!(
        StartMenuMessageTable::decode(&wire(&rotated)),
        Err(StartMenuMessageError::OutOfOrder { position: 0 })
    );

    let mut duplicated = good.clone();
    duplicated[4] = good[3].clone();
    assert_eq!(
        StartMenuMessageTable::decode(&wire(&duplicated)),
        Err(StartMenuMessageError::DuplicateMessage { position: 3 })
    );

    let mut unknown = good.clone();
    unknown[4] = record("gText_SavingDontTurnOffPower", &streams[4]);
    assert_eq!(
        StartMenuMessageTable::decode(&wire(&unknown)),
        Err(StartMenuMessageError::UnknownMessage)
    );

    // Eleven records behind a count of twelve run off the end.
    assert_eq!(
        StartMenuMessageTable::decode(&{
            let mut bytes = wire(&good[..11]);
            bytes[6] = 12;
            bytes
        }),
        Err(StartMenuMessageError::Truncated)
    );
}

#[test]
fn token_streams_are_walked_by_token() {
    let with = |stream: &[u8]| {
        let mut streams = streams();
        streams[4] = stream.to_vec();
        canonical(&streams)
    };
    // Page, scroll and pause controls stay tokens, including an `0xFF`
    // operand that is not the terminator.
    let ok: &[&[u8]] = &[
        &[0xFF],
        &[0xA1, 0xFB, 0xA2, 0xFA, 0xA3, 0xFF],
        &[0xFC, 0x09, 0xFF],
        &[0xFC, 0x08, 0x20, 0xFF],
        &[0xFC, 0x08, 0xFF, 0xA1, 0xFF],
    ];
    for stream in ok {
        let bytes = with(stream);
        let table =
            StartMenuMessageTable::decode(&bytes).unwrap_or_else(|e| panic!("{stream:02X?}: {e}"));
        assert_eq!(
            table.tokens(StartMenuMessage::MailMessageWillBeLost),
            *stream
        );
    }
    let bad: &[&[u8]] = &[
        &[],
        &[0xFD],
        &[0xFD, 0x01],
        &[0xFC, 0x99, 0xFF],
        &[0xFF, 0xFF],
        &[0xFD, 0xFF],
    ];
    for stream in bad {
        assert!(
            matches!(
                StartMenuMessageTable::decode(&with(stream)),
                Err(StartMenuMessageError::MalformedString { position: 4, .. })
            ),
            "{stream:02X?}"
        );
    }
}

#[test]
fn the_player_placeholder_must_sit_at_a_token_boundary_where_needed() {
    let with = |stream: &[u8]| {
        let mut streams = streams();
        streams[PLAYER] = stream.to_vec();
        canonical(&streams)
    };
    assert!(StartMenuMessageTable::decode(&with(&[0xA1, 0xFD, 0x01, 0xFF])).is_ok());
    let missing: &[&[u8]] = &[
        &[0xA1, 0xFF],
        &[0xFF],
        // `FD 01` only as the operand bytes of an extended control.
        &[0xFC, 0x08, 0xFD],
        // A different placeholder is not the player's name.
        &[0xFD, 0x05, 0xA1, 0xFF],
    ];
    for stream in missing {
        let bytes = with(stream);
        let result = StartMenuMessageTable::decode(&bytes);
        assert!(
            matches!(
                result,
                Err(
                    StartMenuMessageError::MissingPlayerPlaceholder { position: PLAYER }
                        | StartMenuMessageError::MalformedString {
                            position: PLAYER,
                            ..
                        }
                )
            ),
            "{stream:02X?}: {result:?}"
        );
    }
    // The operand-bytes case, well-formed: `FC 0C` takes one argument byte.
    assert_eq!(
        StartMenuMessageTable::decode(&with(&[0xFC, 0x0C, 0xFD, 0x01, 0xFF])),
        Err(StartMenuMessageError::MissingPlayerPlaceholder { position: PLAYER })
    );
    // Other messages are not required to name the player.
    assert!(StartMenuMessageTable::decode(&canonical(&streams())).is_ok());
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
    let pack = load("smmt-ok", &pack_with(RAW_KIND_TAG, canonical(&streams())));
    let table = pack.start_menu_messages().unwrap();
    assert_eq!(
        table.tokens(StartMenuMessage::SendMailToPc),
        stream(11).as_slice()
    );
    assert_eq!(
        table.tokens(StartMenuMessage::PlayerSavedGame),
        stream(PLAYER).as_slice()
    );

    let pack = load("smmt-missing", &pack_bytes(vec![]));
    assert!(matches!(
        pack.start_menu_messages(),
        Err(PackError::UnknownAsset(_))
    ));

    let pack = load("smmt-kind", &pack_with(PALETTE_KIND_TAG, vec![0; 4]));
    assert!(matches!(
        pack.start_menu_messages(),
        Err(PackError::WrongKind { .. })
    ));

    let mut bad = canonical(&streams());
    bad.truncate(bad.len() - 1);
    let pack = load("smmt-bad", &pack_with(RAW_KIND_TAG, bad));
    assert!(matches!(
        pack.start_menu_messages(),
        Err(PackError::StartMenuMessageDecode {
            source: StartMenuMessageError::Truncated,
            ..
        })
    ));

    let mut open = streams();
    open[0] = vec![0xA1];
    let pack = load("smmt-open", &pack_with(RAW_KIND_TAG, canonical(&open)));
    assert!(matches!(
        pack.start_menu_messages(),
        Err(PackError::StartMenuMessageDecode {
            source: StartMenuMessageError::MalformedString { position: 0, .. },
            ..
        })
    ));

    let mut nameless = streams();
    nameless[PLAYER] = vec![0xA1, 0xFF];
    let pack = load(
        "smmt-nameless",
        &pack_with(RAW_KIND_TAG, canonical(&nameless)),
    );
    assert!(matches!(
        pack.start_menu_messages(),
        Err(PackError::StartMenuMessageDecode {
            source: StartMenuMessageError::MissingPlayerPlaceholder { position: PLAYER },
            ..
        })
    ));
}

/// Framing faults outrank record faults, and record faults outrank order.
#[test]
fn faults_are_reported_in_a_fixed_precedence() {
    let mut streams = streams();
    streams[0] = vec![0xA1];
    let mut bytes = canonical(&streams);
    assert!(matches!(
        StartMenuMessageTable::decode(&bytes),
        Err(StartMenuMessageError::MalformedString { position: 0, .. })
    ));
    bytes.push(0);
    assert_eq!(
        StartMenuMessageTable::decode(&bytes),
        Err(StartMenuMessageError::TrailingBytes)
    );

    let mut swapped = records(&streams);
    swapped.swap(0, 1);
    assert!(matches!(
        StartMenuMessageTable::decode(&wire(&swapped)),
        Err(StartMenuMessageError::MalformedString { position: 0, .. })
    ));
}
