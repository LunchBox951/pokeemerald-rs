//! The music session: one output, one mixed frame per game frame, packed
//! routing, `MPlayStart` admission, and logical activity.

use std::sync::Arc;

use audio::mixer::TrackOwner;
use audio::{
    Adsr, Event, Instrument, MultiSequencer, Song, ToneData, WaveData, DEFAULT_MASTER_VOLUME,
    DEFAULT_MAX_VOICES,
};
use platform::AudioOutput;

use super::super::{
    MusicContext, MusicSession, ResolvedCue, SessionSlot, SlotActivity, StartOutcome,
    TITLE_FADE_OUT_SPEED,
};
use super::shared::RING_CAPACITY_SAMPLES;

pub(super) const FRAME: usize = MultiSequencer::FRAME_SAMPLES;

pub(super) fn pcm(sample: i8) -> Instrument {
    Instrument::DirectSound(ToneData::new(
        Arc::new(WaveData::looping(1 << 20, 0, vec![sample; 16])),
        Adsr::flat(),
    ))
}

/// A tied note of `sample` held for `ticks` frames, then `Fine`.
pub(super) fn held(sample: i8, key: u8, ticks: usize) -> Song {
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key,
            velocity: 127,
            gate: 0,
        },
    ];
    track.extend(std::iter::repeat_n(Event::Wait(1), ticks));
    track.push(Event::Fine);
    Song::new(vec![pcm(sample)], vec![track], 150)
}

/// `Fine` on the first tick: complete one tick later.
pub(super) fn instant(sample: i8) -> Song {
    Song::new(vec![pcm(sample)], vec![vec![Event::Fine]], 150)
}

pub(super) fn cue(slot: SessionSlot, song: Song) -> ResolvedCue {
    ResolvedCue::new(slot, song)
}

pub(super) fn session(bgm: Song) -> (MusicSession, MusicContext) {
    let mut context = MusicContext::new();
    let output = AudioOutput::null(super::super::RING_CAPACITY_FRAMES);
    let session =
        MusicSession::start_with_context(&mut context, cue(SessionSlot::Bgm, bgm), output)
            .expect("the null backend never errors");
    (session, context)
}

pub(super) fn advance(session: &mut MusicSession, frames: usize) {
    for _ in 0..frames {
        session.advance_frame();
    }
}

/// Drains the whole ring and returns what it held.
pub(super) fn take_ring(session: &mut MusicSession) -> Vec<f32> {
    let queued = RING_CAPACITY_SAMPLES - session.ring_free_for_test();
    let mut out = vec![0.0; queued];
    session.drain_null_for_test(&mut out);
    out
}

pub(super) fn prefill_frames() -> usize {
    (RING_CAPACITY_SAMPLES / 2) / FRAME
}

#[test]
fn every_player_is_mixed_into_one_frame_per_advance() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let mut reference = MultiSequencer::with_config(DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES, 0);
    reference.start(TrackOwner::new(0), held(20, 60, 400));
    let mut scratch = vec![0.0; FRAME];
    for _ in 0..prefill_frames() {
        reference.render_frame(&mut scratch);
    }
    let prefill = take_ring(&mut live);
    assert_eq!(prefill.len(), prefill_frames() * FRAME);

    for (slot, sample, key) in [(SessionSlot::Se1, 6, 64), (SessionSlot::Se2, 9, 67)] {
        assert_eq!(
            live.start_cue(&mut context, cue(slot, held(sample, key, 400))),
            StartOutcome::Started
        );
        reference.start(slot.owner_for_test(), held(sample, key, 400));
    }
    let free_before = live.ring_free_for_test();
    live.advance_frame();
    assert_eq!(
        free_before - live.ring_free_for_test(),
        FRAME,
        "three players push one frame, not three"
    );
    reference.render_frame(&mut scratch);
    assert_eq!(take_ring(&mut live), scratch);
}

#[test]
fn starting_a_cue_renders_and_pushes_nothing() {
    let (mut live, mut context) = session(held(20, 60, 50));
    let free = live.ring_free_for_test();
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, held(6, 64, 50)));
    assert_eq!(live.ring_free_for_test(), free);
}

#[test]
fn a_higher_priority_request_replaces_a_guarded_player() {
    admission_case(50, 51, StartOutcome::Started);
}

#[test]
fn an_equal_priority_request_replaces_a_guarded_player() {
    admission_case(50, 50, StartOutcome::Started);
}

#[test]
fn a_lower_priority_request_is_refused_by_a_guarded_player() {
    admission_case(50, 49, StartOutcome::Rejected);
}

fn admission_case(held_priority: u8, new_priority: u8, expected: StartOutcome) {
    for slot in [SessionSlot::Se1, SessionSlot::Se2] {
        let (mut live, mut context) = session(held(20, 60, 400));
        let (mut control, mut control_context) = session(held(20, 60, 400));
        let incumbent = held(6, 64, 400).with_priority(held_priority);
        for (session, context) in [
            (&mut live, &mut context),
            (&mut control, &mut control_context),
        ] {
            assert_eq!(
                session.start_cue(context, cue(slot, incumbent.clone())),
                StartOutcome::Started
            );
            advance(session, 3);
        }
        let outcome = live.start_cue(
            &mut context,
            cue(slot, held(30, 72, 400).with_priority(new_priority)),
        );
        assert_eq!(
            outcome, expected,
            "{slot:?}: {held_priority} then {new_priority}"
        );
        advance(&mut live, 6);
        advance(&mut control, 6);
        let same = take_ring(&mut live) == take_ring(&mut control);
        assert_eq!(
            same,
            expected == StartOutcome::Rejected,
            "{slot:?}: a refused request must leave the incumbent playing untouched"
        );
    }
}

#[test]
fn background_and_special_players_are_not_priority_guarded() {
    for slot in [SessionSlot::Bgm, SessionSlot::Se3] {
        let (mut live, mut context) = session(held(20, 60, 400).with_priority(50));
        let _ = live.start_cue(
            &mut context,
            cue(SessionSlot::Se3, held(6, 64, 400).with_priority(50)),
        );
        advance(&mut live, 3);
        let outcome = live.start_cue(&mut context, cue(slot, held(30, 72, 400).with_priority(49)));
        assert_eq!(outcome, StartOutcome::Started, "{slot:?}");
    }
}

#[test]
fn a_finished_or_stopped_incumbent_admits_a_lower_priority_request() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let high = |song: Song| song.with_priority(200);
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, high(instant(6))));
    advance(&mut live, 4);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Complete);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se1, held(30, 72, 400))),
        StartOutcome::Started
    );

    let _ = live.start_cue(&mut context, cue(SessionSlot::Se2, high(held(6, 64, 400))));
    advance(&mut live, 4);
    assert!(live.stop_slot(SessionSlot::Se2));
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se2, held(30, 72, 400))),
        StartOutcome::Started
    );
}

/// `MPlayStart` protects a song whose first tick has not begun, whatever its
/// status mask says, even after the player was stopped (`m4a.c:622`).
#[test]
fn a_song_awaiting_its_first_tick_refuses_a_lower_priority_request() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let high = held(6, 64, 400).with_priority(50);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se1, high)),
        StartOutcome::Started
    );
    let low = || cue(SessionSlot::Se1, held(30, 72, 400).with_priority(49));
    assert_eq!(live.start_cue(&mut context, low()), StartOutcome::Rejected);
    assert!(live.stop_slot(SessionSlot::Se1));
    assert_eq!(live.start_cue(&mut context, low()), StartOutcome::Rejected);
    let equal = cue(SessionSlot::Se1, held(30, 72, 400).with_priority(50));
    assert_eq!(live.start_cue(&mut context, equal), StartOutcome::Started);
}

/// The status mask upstream commits lags the tracks by one tick, so the
/// `Fine` tick still reads as active and still guards the song.
/// A guarded song mid-way through a first tick the command budget split is
/// still running, so it refuses a lower-priority request.
#[test]
fn a_song_midway_through_a_yielded_first_tick_refuses_a_lower_priority_request() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    track.extend(std::iter::repeat_n(Event::Pan(0), 70_000));
    track.push(Event::Fine);
    let long = Song::new(vec![pcm(6)], vec![track], 150).with_priority(50);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se1, long)),
        StartOutcome::Started
    );
    advance(&mut live, 1);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
    let low = cue(SessionSlot::Se1, held(30, 72, 400).with_priority(49));
    assert_eq!(live.start_cue(&mut context, low), StartOutcome::Rejected);
}

#[test]
fn a_song_in_its_last_tick_still_refuses_a_lower_priority_request() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = live.start_cue(
        &mut context,
        cue(SessionSlot::Se1, instant(6).with_priority(50)),
    );
    advance(&mut live, 1);
    let low = || cue(SessionSlot::Se1, held(30, 72, 400).with_priority(49));
    assert_eq!(live.start_cue(&mut context, low()), StartOutcome::Rejected);
    advance(&mut live, 1);
    assert_eq!(live.start_cue(&mut context, low()), StartOutcome::Started);
}

#[test]
fn a_refused_request_leaves_the_carried_reverb_alone() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = live.start_cue(
        &mut context,
        cue(SessionSlot::Se1, held(6, 64, 400).with_priority(50)),
    );
    advance(&mut live, 2);
    let loud_reverb = held(30, 72, 400).with_priority(10).with_reverb(90);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se1, loud_reverb.clone())),
        StartOutcome::Rejected
    );
    assert_eq!(context.master_reverb, 0);
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se2, loud_reverb));
    assert_eq!(context.master_reverb, 90, "an accepted override is carried");
}

#[test]
fn a_finished_effect_stays_complete_and_never_restarts() {
    let (mut live, mut context) = session(held(20, 60, 4000));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, instant(6)));
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
    advance(&mut live, 3);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Complete);

    // Once the effect's release has sounded, the mix is the background music
    // alone: a restarted effect would differ from a session that never had it.
    let (mut control, _control_context) = session(held(20, 60, 4000));
    advance(&mut control, 3);
    drop(take_ring(&mut live));
    drop(take_ring(&mut control));
    for frame in 0..150 {
        advance(&mut live, 1);
        advance(&mut control, 1);
        assert_eq!(
            take_ring(&mut live),
            take_ring(&mut control),
            "frame {frame}"
        );
    }
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Complete);
    assert!(!live.is_se_playing());

    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se1, instant(6))),
        StartOutcome::Started
    );
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
}

/// Completion is the song's own status. A ring nobody drains neither
/// completes a song nor stalls its status.
#[test]
fn logical_activity_does_not_depend_on_the_output_ring() {
    let (mut live, mut context) = session(held(20, 60, 4000));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, held(6, 64, 40)));
    // Never drained: the ring fills and overruns, yet the effect finishes.
    advance(&mut live, 30);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
    advance(&mut live, 30);
    assert!(live.overruns() > 0, "the ring really was full");
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Complete);

    // And a ring drained dry does not end a song that is still playing.
    drop(take_ring(&mut live));
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// A first tick too long for one frame is still the song running: the
/// session must keep rendering until it finishes.
#[test]
fn a_song_midway_through_a_long_first_tick_is_still_playing() {
    let (mut live, mut context) = session(instant(20));
    advance(&mut live, 4);
    assert!(!live.is_busy(), "the lone background song finished");
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    track.extend(std::iter::repeat_n(Event::Pan(0), 70_000));
    track.push(Event::Fine);
    let long = Song::new(vec![pcm(6)], vec![track], 150);
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, long));
    advance(&mut live, 1);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
    assert!(live.is_busy());
}

#[test]
fn slot_activity_distinguishes_vacant_playing_complete_and_stopped() {
    let (mut live, mut context) = session(held(20, 60, 400));
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Vacant);
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se2, held(6, 64, 400)));
    advance(&mut live, 2);
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Playing);
    assert!(live.stop_slot(SessionSlot::Se2));
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Stopped);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

#[test]
fn the_effect_queries_read_the_players_upstream_reads() {
    let (mut live, mut context) = session(held(20, 60, 400));
    advance(&mut live, 1);
    assert!(live.is_bgm_playing());
    assert!(!live.is_se_playing() && !live.is_special_se_playing());
    assert!(!live.is_any_effect_playing());

    let _ = live.start_cue(&mut context, cue(SessionSlot::Se3, held(6, 64, 400)));
    advance(&mut live, 2);
    assert!(live.is_special_se_playing());
    assert!(!live.is_se_playing(), "IsSEPlaying reads SE1 and SE2 only");
    assert!(live.is_any_effect_playing());

    let _ = live.start_cue(&mut context, cue(SessionSlot::Se2, held(9, 67, 400)));
    advance(&mut live, 2);
    assert!(live.is_se_playing());
    // A player that never held a song has the pause bit set (`m4a.c:586`),
    // so stopping the only running player leaves both paused: not playing,
    // though the stopped one keeps the track status it had.
    assert!(live.stop_slot(SessionSlot::Se2));
    assert!(!live.is_se_playing());
    // One running player is enough, whatever the other is.
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, held(9, 67, 400)));
    advance(&mut live, 2);
    assert!(live.is_se_playing());
    assert!(live.stop_slot(SessionSlot::Se1));
    assert!(!live.is_se_playing(), "both effect players are stopped");
}

/// A finished song stores the bare pause bit (`m4a_1.s:1345`-`:1349`), so a
/// stopped player beside it is not "playing" either.
#[test]
fn a_finished_effect_player_counts_as_paused_for_is_se_playing() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, instant(6)));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se2, held(9, 67, 400)));
    advance(&mut live, 4);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Complete);
    assert!(live.stop_slot(SessionSlot::Se2));
    assert!(!live.is_se_playing());
}

/// `MPlayStart` zeroes the status and each query reads it only (`m4a.c:629`,
/// `sound.c:606`-`:631`), so a song reads as not playing until the next
/// `MPlayMain`, while the session still treats it as the running song it is.
#[test]
fn the_queries_read_false_until_the_first_tick() {
    let (mut live, mut context) = session(held(20, 60, 400));
    // The session prefills its ring, so the first song has already ticked;
    // each of these replaces a song that has not.
    for slot in [SessionSlot::Bgm, SessionSlot::Se1, SessionSlot::Se3] {
        assert_eq!(
            live.start_cue(&mut context, cue(slot, held(6, 64, 400))),
            StartOutcome::Started
        );
    }
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
    assert_eq!(live.slot_activity(SessionSlot::Se3), SlotActivity::Playing);
    assert!(live.is_any_effect_playing());
    assert_eq!(
        (
            live.is_bgm_playing(),
            live.is_se_playing(),
            live.is_special_se_playing()
        ),
        (false, false, false)
    );

    advance(&mut live, 1);
    assert_eq!(
        (
            live.is_bgm_playing(),
            live.is_se_playing(),
            live.is_special_se_playing()
        ),
        (true, true, true)
    );
}

/// A tick the command budget splits is one upstream tick, so the song is
/// already past `MPlayMain` and reads as playing.
#[test]
fn a_song_midway_through_a_yielded_first_tick_reads_as_playing() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    track.extend(std::iter::repeat_n(Event::Pan(0), 70_000));
    track.push(Event::Fine);
    let long = Song::new(vec![pcm(6)], vec![track], 150);
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, long));
    assert!(!live.is_se_playing());
    advance(&mut live, 1);
    assert!(live.is_se_playing());
}

#[test]
fn a_stopped_song_that_never_ticked_reads_as_not_playing() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se3, held(6, 64, 400)));
    assert!(live.stop_slot(SessionSlot::Se3));
    assert!(!live.is_special_se_playing());
}

/// A song with `tracks` tracks, of which only the last holds a note.
fn last_track_holds(tracks: usize) -> Song {
    let mut all = vec![vec![Event::Fine]; tracks - 1];
    all.push(vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 64,
            velocity: 127,
            gate: 0,
        },
        Event::Wait(96),
        Event::Wait(96),
        Event::Wait(96),
        Event::Fine,
    ]);
    Song::new(vec![pcm(6)], all, 150)
}

/// `MPlayStart` keeps `i < trackCount` of the player's own tracks
/// (`m4a.c:643`), whichever way the cue reached the session.
#[test]
fn a_direct_cue_keeps_only_the_tracks_its_player_holds() {
    for (slot, capacity) in [
        (SessionSlot::Se3, 1),
        (SessionSlot::Se1, 3),
        (SessionSlot::Se2, 9),
        (SessionSlot::Bgm, 10),
    ] {
        for (extra, expected) in [(0, SlotActivity::Playing), (1, SlotActivity::Complete)] {
            let (mut live, mut context) = session(held(20, 60, 400));
            // The only note sits on the last track: it starts only if the
            // player holds that track.
            let song = last_track_holds(capacity + extra);
            assert_eq!(
                live.start_cue(&mut context, cue(slot, song)),
                StartOutcome::Started
            );
            advance(&mut live, 3);
            assert_eq!(
                live.slot_activity(slot),
                expected,
                "{slot:?} with {extra} track(s) past its capacity"
            );
        }
    }
}

#[test]
fn the_title_fade_silences_only_the_background_player() {
    let (mut live, mut context) = session(held(20, 60, 2000));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, held(6, 64, 2000)));
    live.fade_out_bgm(TITLE_FADE_OUT_SPEED);
    let steps = 16 * usize::from(TITLE_FADE_OUT_SPEED);
    advance(&mut live, steps - 1);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
    advance(&mut live, 1);
    assert!(live.bgm_fade_finished());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
    assert!(live.is_busy(), "the effect keeps the session working");
}

#[test]
fn cancelling_the_fade_keeps_the_background_player_alive() {
    let (mut live, _context) = session(held(20, 60, 2000));
    live.fade_out_bgm(TITLE_FADE_OUT_SPEED);
    advance(&mut live, 20);
    live.cancel_bgm_fade();
    advance(&mut live, 200);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
    assert!(!live.bgm_fade_finished());
}

#[test]
fn restarting_the_background_cue_replaces_its_fade_and_leaves_effects() {
    let (mut live, mut context) = session(held(20, 60, 2000));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se1, held(6, 64, 2000)));
    live.fade_out_bgm(TITLE_FADE_OUT_SPEED);
    advance(&mut live, 70);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Bgm, held(20, 60, 2000))),
        StartOutcome::Started
    );
    advance(&mut live, 200);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Playing);
}

#[test]
fn a_cue_missing_from_the_pack_opens_no_output() {
    let guard = super::shared::write_pack("session-missing-cue", &[]);
    let pack = assets::AssetPack::load(guard.path()).expect("an empty pack parses");
    let mut opened = false;
    let result = MusicSession::start_from_pack_with_context(
        &mut MusicContext::new(),
        &pack,
        "mus_title",
        || {
            opened = true;
            Ok(AudioOutput::null(super::super::RING_CAPACITY_FRAMES))
        },
    );
    assert!(matches!(
        result,
        Err(crate::music::MusicError::MissingCue { .. })
    ));
    assert!(!opened);
}

#[test]
fn a_missing_effect_is_an_error_and_changes_nothing() {
    let guard = super::shared::write_pack("session-missing-effect", &[]);
    let pack = assets::AssetPack::load(guard.path()).expect("an empty pack parses");
    let (mut live, mut context) = session(held(20, 60, 400));
    let result = live.play_sound_effect(&mut context, &pack, crate::music::SoundEffectCue::LEDGE);
    assert!(matches!(
        result,
        Err(crate::music::MusicError::MissingCue { name }) if name == "se_ledge"
    ));
    assert_eq!(live.slot_activity(SessionSlot::Se1), SlotActivity::Vacant);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

#[test]
fn a_packed_effect_plays_on_its_assigned_player_and_reports_real_activity() {
    let track = vec![
        SongEventAlias::Voice(0),
        SongEventAlias::Note {
            key: 60,
            velocity: 127,
            gate: 2,
        },
        SongEventAlias::Wait(4),
        SongEventAlias::Fine,
    ];
    let song = assets::Song::new(
        assets::VoiceGroupId("audio/voicegroup/fx".to_owned()),
        assets::MusicPlayerId(2),
        0,
        None,
        vec![track],
    )
    .expect("a small song is well-formed");
    let wave = assets::Sample::ProgrammableWave(assets::ProgrammableWave { table: [0x88; 16] });
    let guard = super::shared::write_pack(
        "session-effect-plays",
        &[
            ("audio/song/se_select", song.encode()),
            (
                "audio/voicegroup/fx",
                super::shared::fixed_rate_voicegroup("audio/sample/fx_wave").encode(),
            ),
            ("audio/sample/fx_wave", wave.encode()),
        ],
    );
    let pack = assets::AssetPack::load(guard.path()).expect("the synthetic pack must parse");
    let (mut live, mut context) = session(held(20, 60, 400));
    let outcome = live
        .play_sound_effect(&mut context, &pack, crate::music::SoundEffectCue::SELECT)
        .expect("the effect resolves");
    assert_eq!(outcome, StartOutcome::Started);
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Playing);
    assert!(
        !live.is_se_playing(),
        "no MPlayMain has run since the start"
    );
    advance(&mut live, 1);
    assert!(live.is_se_playing());
    advance(&mut live, 11);
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Complete);
    assert!(!live.is_se_playing());
}

use assets::SongEvent as SongEventAlias;

/// A zero-track song sets no `MPT_FLG_START` (`m4a.c:643`-`:656`), so the
/// guarded player admits a lower-priority request before any frame.
#[test]
fn an_empty_cue_admits_a_lower_priority_request() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let empty = Song::new(vec![pcm(6)], Vec::new(), 150).with_priority(50);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se1, empty)),
        StartOutcome::Started
    );
    let low = cue(SessionSlot::Se1, held(30, 72, 400).with_priority(49));
    assert_eq!(live.start_cue(&mut context, low), StartOutcome::Started);
}

/// `MPlayStart` zeroes SE1's status (`m4a.c:629`) even for a trackless song,
/// so its pause bit is clear; SE2, stopped, keeps its track bit. Upstream
/// `IsSEPlaying` (`sound.c:606`-`:613`) therefore returns TRUE.
#[test]
fn a_trackless_cue_awaiting_its_first_tick_is_not_paused() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = live.start_cue(&mut context, cue(SessionSlot::Se2, held(9, 67, 400)));
    advance(&mut live, 2);
    assert!(live.stop_slot(SessionSlot::Se2));
    let empty = Song::new(vec![pcm(6)], Vec::new(), 150);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se1, empty)),
        StartOutcome::Started
    );
    assert!(
        live.is_se_playing(),
        "upstream IsSEPlaying returns TRUE here"
    );
}

/// Polls `drained` with the ring empty until it answers `true`.
fn drain_to_true(session: &mut MusicSession) {
    take_ring(session);
    for _ in 0..=super::super::DEVICE_TAIL_FLOOR_FRAMES {
        if session.drained() {
            return;
        }
    }
    panic!("an empty null ring drains within the device tail");
}

/// A fade-in resumes a suspended song, so the audio it queues needs the
/// device tail again: an earlier drain does not cover it.
#[test]
fn a_fade_in_restarts_the_drain_wait() {
    // Note A, then note B at tick 60, after the temporary fade stopped A.
    let tied = |key| Event::Note {
        key,
        velocity: 127,
        gate: 0,
    };
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        tied(60),
        Event::Wait(60),
        Event::EndOfTie { key: Some(60) },
        tied(64),
        Event::Wait(200),
        Event::Fine,
    ];
    let (mut session, _context) = session(Song::new(vec![pcm(30)], vec![track], 150));
    session.fade_out_bgm_temporarily(1);
    advance(&mut session, 40);
    assert!(session.bgm_fade_finished());
    drain_to_true(&mut session);

    session.fade_in_bgm(1);
    // The callback takes each frame as it is pushed, so the ring is empty
    // at every later poll.
    let mut audible = false;
    for _ in 0..60 {
        session.advance_frame();
        audible |= take_ring(&mut session).iter().any(|&s| s != 0.0);
    }
    assert!(session.is_busy());
    assert!(audible, "the resumed song is audible");
    session.fade_out_bgm_temporarily(1);
    assert!(
        !session.drained(),
        "the samples just taken still need the device tail to sound"
    );
}
