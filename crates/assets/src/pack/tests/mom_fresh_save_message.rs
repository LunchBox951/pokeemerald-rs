use super::super::{
    AssetPack, MomFreshSaveMessage, MomFreshSaveMessageError, PackError,
    MOM_FRESH_SAVE_MESSAGE_LABEL,
};
use super::shared::{pack_bytes, write_pack, Entry, PALETTE_KIND_TAG, RAW_KIND_TAG};

const TABLE_PACK_ID: &str = "mom-fresh-save-message/table";
/// Hand-listed rather than read from the crate, so a renamed label fails here.
const KEY: &str = "PlayersHouse_1F_Text_IsntItNiceInHere";

/// Invented glyph bytes around the player placeholder token, then `EOS`.
fn stream() -> Vec<u8> {
    vec![0xC0, 0xFD, 0x01, 0xFE, 0xC1, 0xFF]
}

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn wire(key: &str, stream: &[u8]) -> Vec<u8> {
    let mut out = b"MFSM".to_vec();
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&u16::try_from(key.len()).unwrap().to_le_bytes());
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
    out.extend_from_slice(stream);
    out
}

fn canonical(stream: &[u8]) -> Vec<u8> {
    wire(KEY, stream)
}

#[test]
fn the_label_is_the_upstream_message_label() {
    assert_eq!(MOM_FRESH_SAVE_MESSAGE_LABEL, KEY);
}

#[test]
fn canonical_bytes_decode_and_reencode_identically() {
    let bytes = canonical(&stream());
    let message = MomFreshSaveMessage::decode(&bytes).unwrap();
    assert_eq!(message.tokens(), stream().as_slice());
    assert_eq!(message.encode(), bytes);
    assert_eq!(message.encode(), message.encode());
    let owned = stream();
    let built = MomFreshSaveMessage::from_stream(&owned).unwrap();
    assert_eq!(built, message);
    assert_eq!(built.encode(), bytes);
}

#[test]
fn every_truncated_prefix_is_refused() {
    let bytes = canonical(&stream());
    for len in 0..bytes.len() {
        assert_eq!(
            MomFreshSaveMessage::decode(&bytes[..len]),
            Err(MomFreshSaveMessageError::Truncated),
            "{len}"
        );
    }
}

#[test]
fn a_bad_header_or_trailing_bytes_are_refused() {
    let good = canonical(&stream());
    let mut bytes = good.clone();
    bytes[0] = b'X';
    assert_eq!(
        MomFreshSaveMessage::decode(&bytes),
        Err(MomFreshSaveMessageError::BadMagic)
    );
    let mut bytes = good.clone();
    bytes[4..6].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(
        MomFreshSaveMessage::decode(&bytes),
        Err(MomFreshSaveMessageError::UnsupportedVersion(2))
    );
    for count in [0u16, 2] {
        let mut bytes = good.clone();
        bytes[6..8].copy_from_slice(&count.to_le_bytes());
        assert_eq!(
            MomFreshSaveMessage::decode(&bytes),
            Err(MomFreshSaveMessageError::HeaderMismatch { found: count })
        );
    }
    let mut bytes = good;
    bytes.push(0);
    assert_eq!(
        MomFreshSaveMessage::decode(&bytes),
        Err(MomFreshSaveMessageError::TrailingBytes)
    );
}

#[test]
fn a_record_with_another_key_is_refused() {
    for key in [
        "PlayersHouse_1F_Text_Nobody",
        "playershouse_1f_text_isntitniceinhere",
        "PlayersHouse_1F_Text_IsntItNiceInHere ",
        "",
    ] {
        assert_eq!(
            MomFreshSaveMessage::decode(&wire(key, &stream())),
            Err(MomFreshSaveMessageError::UnknownKey),
            "{key:?}"
        );
    }
    let mut bytes = canonical(&stream());
    bytes[10] = 0xFF;
    assert_eq!(
        MomFreshSaveMessage::decode(&bytes),
        Err(MomFreshSaveMessageError::UnknownKey)
    );
}

#[test]
fn a_malformed_stream_is_refused_on_both_paths() {
    let bad: [&[u8]; 7] = [
        &[],
        &[0xC0, 0xFD, 0x01],
        &[0xC0, 0xFD],
        &[0xFD, 0x01, 0xFC],
        &[0xFD, 0x01, 0xFC, 0x99, 0xFF],
        &[0xFD, 0x01, 0xFF, 0xC0],
        &[0xFD, 0x01, 0xFC, 0x01],
    ];
    for stream in bad {
        assert!(
            matches!(
                MomFreshSaveMessage::decode(&canonical(stream)),
                Err(MomFreshSaveMessageError::MalformedString { .. })
            ),
            "decode {stream:02X?}"
        );
        assert!(
            matches!(
                MomFreshSaveMessage::from_stream(stream),
                Err(MomFreshSaveMessageError::MalformedString { .. })
            ),
            "build {stream:02X?}"
        );
    }
}

#[test]
fn the_player_placeholder_token_is_required_at_a_token_boundary() {
    for stream in [&[0xC0, 0xFF][..], &[0xFF], &[0xFD, 0x02, 0xFF]] {
        assert_eq!(
            MomFreshSaveMessage::decode(&canonical(stream)),
            Err(MomFreshSaveMessageError::MissingPlayerPlaceholder),
            "{stream:02X?}"
        );
        assert_eq!(
            MomFreshSaveMessage::from_stream(stream),
            Err(MomFreshSaveMessageError::MissingPlayerPlaceholder)
        );
    }
    // `FD 01` as the two arguments of an extended control is not the token.
    let inside_args = [0xFC, 0x0B, 0xFD, 0x01, 0xFF];
    assert_eq!(
        MomFreshSaveMessage::from_stream(&inside_args),
        Err(MomFreshSaveMessageError::MissingPlayerPlaceholder)
    );
    // An `EOS`-valued argument does not end the string before a real token.
    let after_eos_arg = [0xFC, 0x01, 0xFF, 0xFD, 0x01, 0xFF];
    assert!(MomFreshSaveMessage::from_stream(&after_eos_arg).is_ok());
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
    let pack = load("mfsm-ok", &pack_with(RAW_KIND_TAG, canonical(&stream())));
    assert_eq!(
        pack.mom_fresh_save_message().unwrap().tokens(),
        stream().as_slice()
    );

    let pack = load("mfsm-missing", &pack_bytes(vec![]));
    assert!(matches!(
        pack.mom_fresh_save_message(),
        Err(PackError::UnknownAsset(_))
    ));

    let pack = load("mfsm-kind", &pack_with(PALETTE_KIND_TAG, vec![0; 4]));
    assert!(matches!(
        pack.mom_fresh_save_message(),
        Err(PackError::WrongKind { .. })
    ));

    let mut bad = canonical(&stream());
    bad.truncate(bad.len() - 1);
    let pack = load("mfsm-bad", &pack_with(RAW_KIND_TAG, bad));
    let err = pack.mom_fresh_save_message().unwrap_err();
    assert!(matches!(
        err,
        PackError::MomFreshSaveMessageDecode {
            source: MomFreshSaveMessageError::Truncated,
            ..
        }
    ));
    assert!(std::error::Error::source(&err).is_some());
    assert!(err.to_string().contains(TABLE_PACK_ID), "{err}");

    let pack = load("mfsm-open", &pack_with(RAW_KIND_TAG, canonical(&[0xC0])));
    assert!(matches!(
        pack.mom_fresh_save_message(),
        Err(PackError::MomFreshSaveMessageDecode {
            source: MomFreshSaveMessageError::MalformedString { .. },
            ..
        })
    ));
}

/// A version-16 pack (written before `mom-fresh-save-message/table` existed)
/// is refused at load as stale, not accepted and failed at lookup.
#[test]
fn a_pack_from_before_the_message_table_is_refused_on_load() {
    const PREVIOUS_FORMAT_VERSION: u32 = 16;
    let path = super::shared::write_synthetic_pack("mom-fresh-save-message-previous-version");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[8..12].copy_from_slice(&PREVIOUS_FORMAT_VERSION.to_le_bytes());
    std::fs::write(&path, bytes).unwrap();
    let loaded = AssetPack::load(&path);
    let _ = std::fs::remove_file(&path);
    assert!(
        matches!(
            loaded,
            Err(PackError::UnsupportedVersion(PREVIOUS_FORMAT_VERSION))
        ),
        "a version-16 pack must be refused at load"
    );
}
