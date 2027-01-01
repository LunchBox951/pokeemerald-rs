//! Packed player assignments route cues to session slots, with track
//! capacities and explicit failures (`m4aSongNumStart`, `m4a.c:107`-`:115`).

use assets::{MusicPlayerId, SongEvent, VoiceGroupId};

use super::super::{load_cue_from_pack, MusicError, SessionSlot};
use super::shared::{fixed_rate_voicegroup, write_pack, TempPackGuard};

const VOICEGROUP: &str = "audio/voicegroup/session_fixture";
const WAVE: &str = "audio/sample/session_fixture_wave";

fn song_entry(player: u16, tracks: usize) -> Vec<u8> {
    let track = vec![SongEvent::Voice(0), SongEvent::Fine];
    assets::Song::new(
        VoiceGroupId(VOICEGROUP.to_owned()),
        MusicPlayerId(player),
        0,
        None,
        vec![track; tracks],
    )
    .expect("a few tiny tracks are well-formed")
    .encode()
}

pub(super) fn pack_with(
    test_name: &str,
    songs: &[(&str, u16, usize)],
) -> (assets::AssetPack, TempPackGuard) {
    let wave = assets::Sample::ProgrammableWave(assets::ProgrammableWave { table: [0x88; 16] });
    let song_ids: Vec<String> = songs
        .iter()
        .map(|(name, ..)| format!("audio/song/{name}"))
        .collect();
    let mut entries: Vec<(&str, Vec<u8>)> = songs
        .iter()
        .zip(&song_ids)
        .map(|(&(_, player, tracks), id)| (id.as_str(), song_entry(player, tracks)))
        .collect();
    entries.push((VOICEGROUP, fixed_rate_voicegroup(WAVE).encode()));
    entries.push((WAVE, wave.encode()));
    let guard = write_pack(test_name, &entries);
    let pack = assets::AssetPack::load(guard.path()).expect("the synthetic pack must parse");
    (pack, guard)
}

#[test]
fn packed_player_indexes_name_the_four_table_players_in_order() {
    let slots: Vec<_> = (0..4)
        .map(|id| SessionSlot::from_player_id(MusicPlayerId(id)))
        .collect();
    assert_eq!(
        slots,
        [
            Some(SessionSlot::Bgm),
            Some(SessionSlot::Se1),
            Some(SessionSlot::Se2),
            Some(SessionSlot::Se3)
        ]
    );
    // An index past the table never aliases a slot, including one whose low
    // byte would.
    assert_eq!(SessionSlot::from_player_id(MusicPlayerId(4)), None);
    assert_eq!(SessionSlot::from_player_id(MusicPlayerId(0x0102)), None);
}

#[test]
fn a_cue_routes_to_the_player_its_pack_entry_names() {
    let (pack, _guard) = pack_with(
        "routing-slots",
        &[
            ("bgm", 0, 1),
            ("se_a", 1, 1),
            ("se_b", 2, 1),
            ("se_c", 3, 1),
        ],
    );
    let routed: Vec<_> = ["bgm", "se_a", "se_b", "se_c"]
        .into_iter()
        .map(|name| {
            load_cue_from_pack(&pack, name)
                .expect("the cue loads")
                .slot()
        })
        .collect();
    assert_eq!(routed, SessionSlot::ALL);
}

#[test]
fn a_cue_keeps_only_the_tracks_its_player_holds() {
    let (pack, _guard) = pack_with(
        "routing-capacity",
        &[
            ("bgm", 0, 12),
            ("se_a", 1, 5),
            ("se_b", 2, 12),
            ("se_c", 3, 4),
        ],
    );
    let counts: Vec<_> = ["bgm", "se_a", "se_b", "se_c"]
        .into_iter()
        .map(|name| {
            load_cue_from_pack(&pack, name)
                .expect("the cue loads")
                .song()
                .track_count()
        })
        .collect();
    // NUM_TRACKS_BGM, _SE1, _SE2, _SE3 (`sound/music_player_table.inc:2`).
    assert_eq!(counts, [10, 3, 9, 1]);
}

#[test]
fn a_missing_cue_is_an_explicit_error() {
    let (pack, _guard) = pack_with("routing-missing", &[("bgm", 0, 1)]);
    match load_cue_from_pack(&pack, "se_ledge") {
        Err(MusicError::MissingCue { name }) => assert_eq!(name, "se_ledge"),
        other => panic!("expected MissingCue, got {other:?}"),
    }
}

#[test]
fn a_player_index_past_the_table_is_an_explicit_error() {
    let (pack, _guard) = pack_with("routing-unsupported", &[("odd", 4, 1)]);
    match load_cue_from_pack(&pack, "odd") {
        Err(MusicError::UnsupportedPlayer { name, player }) => {
            assert_eq!((name.as_str(), player), ("odd", 4));
        }
        other => panic!("expected UnsupportedPlayer, got {other:?}"),
    }
}

/// Only the cue itself is "missing"; a dangling voicegroup is a broken pack.
#[test]
fn a_missing_voicegroup_is_a_pack_error_not_a_missing_cue() {
    let guard = write_pack(
        "routing-no-voicegroup",
        &[("audio/song/bgm", song_entry(0, 1))],
    );
    let pack = assets::AssetPack::load(guard.path()).expect("the synthetic pack must parse");
    assert!(matches!(
        load_cue_from_pack(&pack, "bgm"),
        Err(MusicError::Pack(assets::PackError::UnknownAsset(_)))
    ));
}
