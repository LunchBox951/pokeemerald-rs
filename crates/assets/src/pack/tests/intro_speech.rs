use super::super::{
    AssetPack, IntroSpeechError, IntroSpeechTable, PackError, INTRO_SPEECH_COUNT,
    INTRO_SPEECH_LABELS,
};
use super::shared::{pack_bytes, write_pack, Entry, PALETTE_KIND_TAG, RAW_KIND_TAG};

const TABLE_PACK_ID: &str = "intro-speech/table";

/// Hand-listed rather than read from the crate, so a reordered or renamed
/// inventory fails here.
const LABELS: [&str; 8] = [
    "gText_Birch_Welcome",
    "gText_ThisIsAPokemon",
    "gText_Birch_MainSpeech",
    "gText_Birch_AndYouAre",
    "gText_Birch_WhatsYourName",
    "gText_Birch_SoItsPlayer",
    "gText_Birch_YourePlayer",
    "gText_Birch_AreYouReady",
];

/// The two messages that must keep the player placeholder.
const PLAYER_POSITIONS: [usize; 2] = [5, 6];

/// A distinct invented stream per position, so a lookup that returns the wrong
/// record fails. The two name messages carry the `{PLAYER}` token.
fn stream(position: usize) -> Vec<u8> {
    let glyph = 0xC0 + u8::try_from(position).unwrap();
    if PLAYER_POSITIONS.contains(&position) {
        vec![glyph, 0xFD, 0x01, 0xFF]
    } else {
        vec![glyph, 0xFF]
    }
}

fn streams() -> Vec<Vec<u8>> {
    (0..8).map(stream).collect()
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
    let mut out = b"INSP".to_vec();
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&u16::try_from(records.len()).unwrap().to_le_bytes());
    for record in records {
        out.extend_from_slice(record);
    }
    out
}

fn records(streams: &[Vec<u8>]) -> Vec<Vec<u8>> {
    LABELS
        .iter()
        .zip(streams)
        .map(|(key, stream)| record(key, stream))
        .collect()
}

fn canonical(streams: &[Vec<u8>]) -> Vec<u8> {
    wire(&records(streams))
}

fn entries(streams: &[Vec<u8>]) -> Vec<(&'static str, &[u8])> {
    LABELS
        .iter()
        .copied()
        .zip(streams.iter().map(Vec::as_slice))
        .collect()
}

#[test]
fn inventory_is_the_eight_intro_messages_in_display_order() {
    assert_eq!(INTRO_SPEECH_COUNT, 8);
    assert_eq!(INTRO_SPEECH_LABELS, LABELS);
    // The unused upstream message and the gender-selection text are not part of it.
    for excluded in ["gText_Birch_Pokemon", "gText_Birch_BoyOrGirl"] {
        assert!(!LABELS.contains(&excluded), "{excluded}");
    }
}

#[test]
fn canonical_bytes_decode_and_reencode_identically() {
    let streams = streams();
    let bytes = canonical(&streams);
    let table = IntroSpeechTable::decode(&bytes).unwrap();
    assert_eq!(table.encode(), bytes);
    for (label, stream) in LABELS.iter().zip(&streams) {
        assert_eq!(table.speech(label), Some(stream.as_slice()), "{label}");
    }
    for unknown in [
        "gText_Birch_Nobody",
        "gText_Birch_Pokemon",
        "gtext_birch_welcome",
        "gText_Birch_Welcome ",
        "",
    ] {
        assert_eq!(table.speech(unknown), None, "{unknown:?}");
    }
}

#[test]
fn from_entries_encodes_canonically_in_any_order() {
    let streams = streams();
    let forward = IntroSpeechTable::from_entries(entries(&streams)).unwrap();
    let mut items = entries(&streams);
    items.reverse();
    let reversed = IntroSpeechTable::from_entries(items).unwrap();
    assert_eq!(forward.encode(), canonical(&streams));
    assert_eq!(reversed.encode(), forward.encode());
}

#[test]
fn constructor_refuses_missing_duplicate_and_unknown_labels() {
    let streams = streams();
    for drop in 0..8 {
        let mut items = entries(&streams);
        items.remove(drop);
        assert_eq!(
            IntroSpeechTable::from_entries(items),
            Err(IntroSpeechError::MissingLabel { position: drop })
        );
    }
    for repeat in 0..8 {
        let mut items = entries(&streams);
        items.push((LABELS[repeat], streams[repeat].as_slice()));
        assert_eq!(
            IntroSpeechTable::from_entries(items),
            Err(IntroSpeechError::DuplicateLabel { position: repeat })
        );
    }
    for unknown in [
        "gText_Birch_Nobody",
        "gText_Birch_Pokemon",
        "gText_Birch_BoyOrGirl",
        "gText_Birch_welcome",
        "gText_Birch_Welcome ",
        "",
    ] {
        let mut items = entries(&streams);
        items[3].0 = unknown;
        assert_eq!(
            IntroSpeechTable::from_entries(items),
            Err(IntroSpeechError::UnknownLabel),
            "{unknown:?}"
        );
    }
}

#[test]
fn every_truncated_prefix_is_refused() {
    let bytes = canonical(&streams());
    for len in 0..bytes.len() {
        assert_eq!(
            IntroSpeechTable::decode(&bytes[..len]),
            Err(IntroSpeechError::Truncated),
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
        IntroSpeechTable::decode(&bad),
        Err(IntroSpeechError::BadMagic)
    );
    let mut bad = good.clone();
    bad[4] = 2;
    assert_eq!(
        IntroSpeechTable::decode(&bad),
        Err(IntroSpeechError::UnsupportedVersion(2))
    );
    for count in [0u8, 7, 9] {
        let mut bad = good.clone();
        bad[6] = count;
        assert_eq!(
            IntroSpeechTable::decode(&bad),
            Err(IntroSpeechError::HeaderMismatch {
                found: u16::from(count)
            })
        );
    }
    // The first record's key length claims more bytes than the payload holds.
    let mut bad = good.clone();
    bad[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(
        IntroSpeechTable::decode(&bad),
        Err(IntroSpeechError::Truncated)
    );
    let stream_len_at = 8 + 2 + LABELS[0].len();
    let mut bad = good.clone();
    bad[stream_len_at..stream_len_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        IntroSpeechTable::decode(&bad),
        Err(IntroSpeechError::Truncated)
    );
    let mut bad = good;
    bad.push(0);
    assert_eq!(
        IntroSpeechTable::decode(&bad),
        Err(IntroSpeechError::TrailingBytes)
    );
}

#[test]
fn records_missing_duplicated_unknown_or_out_of_order_on_the_wire_are_refused() {
    let streams = streams();
    let good = records(&streams);

    let mut swapped = good.clone();
    swapped.swap(1, 4);
    assert_eq!(
        IntroSpeechTable::decode(&wire(&swapped)),
        Err(IntroSpeechError::OutOfOrder { position: 1 })
    );
    let mut rotated = good.clone();
    rotated.rotate_left(1);
    assert_eq!(
        IntroSpeechTable::decode(&wire(&rotated)),
        Err(IntroSpeechError::OutOfOrder { position: 0 })
    );

    let mut duplicated = good.clone();
    duplicated[4] = good[3].clone();
    assert_eq!(
        IntroSpeechTable::decode(&wire(&duplicated)),
        Err(IntroSpeechError::DuplicateLabel { position: 3 })
    );

    let mut unknown = good.clone();
    unknown[4] = record("gText_Birch_Nobody", &streams[4]);
    assert_eq!(
        IntroSpeechTable::decode(&wire(&unknown)),
        Err(IntroSpeechError::UnknownLabel)
    );
    let mut not_utf8 = good.clone();
    let mut odd = vec![2, 0, 0xFF, 0xFE];
    odd.extend_from_slice(&2u32.to_le_bytes());
    odd.extend_from_slice(&[0xC0, 0xFF]);
    not_utf8[4] = odd;
    assert_eq!(
        IntroSpeechTable::decode(&wire(&not_utf8)),
        Err(IntroSpeechError::UnknownLabel)
    );

    // Seven records behind a count of seven are a short inventory.
    assert_eq!(
        IntroSpeechTable::decode(&wire(&good[..7])),
        Err(IntroSpeechError::HeaderMismatch { found: 7 })
    );
    // Seven records behind a count of eight run off the end.
    let mut short = wire(&good[..7]);
    short[6] = 8;
    assert_eq!(
        IntroSpeechTable::decode(&short),
        Err(IntroSpeechError::Truncated)
    );
}

#[test]
fn token_streams_are_walked_by_token() {
    let with = |stream: &[u8]| {
        let mut streams = streams();
        streams[4] = stream.to_vec();
        canonical(&streams)
    };
    // Controls stay tokens, including an `0xFF` operand that is not the terminator.
    let ok: &[&[u8]] = &[
        &[0xFF],
        &[0xFD, 0x05, 0xFF],
        &[0xFC, 0x08, 0x20, 0xFF],
        &[0xFC, 0x08, 0xFF, 0xC0, 0xFF],
        &[0xFA, 0xFB, 0xFE, 0xC0, 0xFF],
    ];
    for stream in ok {
        let bytes = with(stream);
        let table =
            IntroSpeechTable::decode(&bytes).unwrap_or_else(|e| panic!("{stream:02X?}: {e}"));
        assert_eq!(table.speech("gText_Birch_WhatsYourName"), Some(*stream));
    }
    let bad: &[&[u8]] = &[
        &[],
        &[0xC0],
        &[0xFD],
        &[0xFD, 0x01],
        &[0xFC],
        &[0xFC, 0x99, 0xFF],
        &[0xFF, 0xC0],
        &[0xFF, 0xFF],
        &[0xFD, 0xFF],
    ];
    for stream in bad {
        assert!(
            matches!(
                IntroSpeechTable::decode(&with(stream)),
                Err(IntroSpeechError::MalformedString { position: 4, .. })
            ),
            "{stream:02X?}"
        );
        let mut items = streams();
        items[4] = stream.to_vec();
        assert!(
            matches!(
                IntroSpeechTable::from_entries(entries(&items)),
                Err(IntroSpeechError::MalformedString { position: 4, .. })
            ),
            "{stream:02X?}"
        );
    }
}

#[test]
fn name_messages_must_keep_the_player_placeholder() {
    for position in PLAYER_POSITIONS {
        // A baked-in name is plain glyphs, which is exactly what is refused.
        for stream in [
            vec![0xC1, 0xC2, 0xC3, 0xFF],
            vec![0xFF],
            // The two bytes sit inside an extended-control argument, not at a token boundary.
            vec![0xFC, 0x0B, 0xFD, 0x01, 0xFF],
        ] {
            let mut items = streams();
            items[position] = stream.clone();
            assert_eq!(
                IntroSpeechTable::from_entries(entries(&items)),
                Err(IntroSpeechError::MissingPlayerPlaceholder { position }),
                "{position}: {stream:02X?}"
            );
            assert_eq!(
                IntroSpeechTable::decode(&canonical(&items)),
                Err(IntroSpeechError::MissingPlayerPlaceholder { position })
            );
        }
        // A genuine token anywhere in the stream is enough, including after that control.
        let mut items = streams();
        items[position] = vec![0xC1, 0xFC, 0x0B, 0xFD, 0x01, 0xFD, 0x01, 0xFD, 0x05, 0xFF];
        IntroSpeechTable::decode(&canonical(&items)).unwrap();
        // Full validation precedes the placeholder check.
        items[position] = vec![0xFD, 0x01, 0xFC, 0x99, 0xFF];
        assert!(matches!(
            IntroSpeechTable::decode(&canonical(&items)),
            Err(IntroSpeechError::MalformedString { .. })
        ));
    }
    // The other messages are not required to hold the placeholder.
    let table_bytes = canonical(&streams());
    let table = IntroSpeechTable::decode(&table_bytes).unwrap();
    assert_eq!(table.speech("gText_Birch_Welcome"), Some(&[0xC0, 0xFF][..]));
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
    let pack = load("insp-ok", &pack_with(RAW_KIND_TAG, canonical(&streams())));
    assert_eq!(
        pack.intro_speeches()
            .unwrap()
            .speech("gText_Birch_AreYouReady"),
        Some(stream(7).as_slice())
    );

    // A pack without the entry still loads; only the accessor refuses.
    let pack = load("insp-missing", &pack_bytes(vec![]));
    assert!(matches!(
        pack.intro_speeches(),
        Err(PackError::UnknownAsset(_))
    ));

    let pack = load("insp-kind", &pack_with(PALETTE_KIND_TAG, vec![0; 4]));
    assert!(matches!(
        pack.intro_speeches(),
        Err(PackError::WrongKind { .. })
    ));

    let mut bad = canonical(&streams());
    bad.truncate(bad.len() - 1);
    let pack = load("insp-bad", &pack_with(RAW_KIND_TAG, bad));
    let err = pack.intro_speeches().unwrap_err();
    assert!(matches!(
        err,
        PackError::IntroSpeechDecode {
            source: IntroSpeechError::Truncated,
            ..
        }
    ));
    assert!(std::error::Error::source(&err).is_some());

    // An unselected record that is malformed refuses the whole table.
    let mut open = streams();
    open[0] = vec![0xC0];
    let pack = load("insp-open", &pack_with(RAW_KIND_TAG, canonical(&open)));
    assert!(matches!(
        pack.intro_speeches(),
        Err(PackError::IntroSpeechDecode {
            source: IntroSpeechError::MalformedString { position: 0, .. },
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
        IntroSpeechTable::decode(&bytes),
        Err(IntroSpeechError::MalformedString { position: 0, .. })
    ));
    bytes.push(0);
    assert_eq!(
        IntroSpeechTable::decode(&bytes),
        Err(IntroSpeechError::TrailingBytes)
    );

    let mut swapped = records(&streams);
    swapped.swap(0, 1);
    assert!(matches!(
        IntroSpeechTable::decode(&wire(&swapped)),
        Err(IntroSpeechError::MalformedString { position: 0, .. })
    ));
}
