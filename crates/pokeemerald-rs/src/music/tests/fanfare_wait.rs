//! The caller-driven fanfare wait: a fanfare started without the task, and
//! `WaitFanfare`'s counter and `stop` path (`PlayFanfareByFanfareNum`,
//! `WaitFanfare`, `sound.c:180`-`:205`). Every test advances frames by hand;
//! none reads a device clock.

use audio::mixer::TrackOwner;
use audio::{Event, MultiSequencer, Song, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES};

use super::super::{
    FanfareId, FanfareWait, MusicContext, MusicError, MusicSession, SessionSlot, SlotActivity,
    StartOutcome,
};
use super::session::{advance, cue, held, instant, pcm, prefill_frames, session, take_ring, FRAME};
use super::session_routing::pack_with;

const BGM: TrackOwner = TrackOwner::new(0);
const SE2: TrackOwner = TrackOwner::new(2);

fn start_manual(
    live: &mut MusicSession,
    context: &mut MusicContext,
    song: Song,
    frames: u16,
) -> StartOutcome {
    live.start_fanfare_cue_without_task(context, cue(SessionSlot::Se2, song), frames)
}

/// `mus_dummy`: no tracks at all.
fn silence() -> Song {
    Song::new(vec![pcm(0)], Vec::new(), 150)
}

fn wait(live: &mut MusicSession, context: &mut MusicContext, stop: bool) -> FanfareWait {
    live.wait_fanfare_with(context, stop, || Ok(cue(SessionSlot::Bgm, silence())))
        .expect("the silent song resolves")
}

/// A short note every fifth tick, so a continued song is audible where its
/// next note command falls.
fn pulsing(sample: i8) -> Song {
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    for step in 0..60 {
        track.push(Event::Note {
            key: 60 + step % 7,
            velocity: 127,
            gate: 2,
        });
        track.push(Event::Wait(5));
    }
    track.push(Event::Fine);
    Song::new(vec![pcm(sample)], vec![track], 150)
}

/// The standalone start suspends the music, plays the song and creates no
/// task, so no frame ever counts the counter down or continues the music.
#[test]
fn a_fanfare_without_the_task_suspends_the_bgm_and_runs_no_task() {
    let (mut live, mut context) = session(held(20, 60, 400));
    advance(&mut live, 3);
    let free = live.ring_free_for_test();
    let outcome = start_manual(&mut live, &mut context, held(9, 67, 50), 2);
    assert_eq!(outcome, StartOutcome::Started);
    assert_eq!(live.ring_free_for_test(), free, "a request renders nothing");
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Playing);
    advance(&mut live, 50);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(
        live.slot_activity(SessionSlot::Bgm),
        SlotActivity::Stopped,
        "frames alone never continue the music"
    );
    // The frames did not use up the count either: two waits still count.
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Finished);
}

/// `WaitFanfare(FALSE)` over a count of `n`: `n` calls decrement and report
/// `FALSE`, the call after them reports `TRUE` and continues the music.
#[test]
fn the_counter_boundary_without_stop_continues_the_music() {
    for count in [0_u16, 1, 2, 5] {
        let (mut live, mut context) = session(held(20, 60, 400));
        let _ = start_manual(&mut live, &mut context, held(9, 67, 50), count);
        for call in 0..count {
            assert_eq!(
                wait(&mut live, &mut context, false),
                FanfareWait::Waiting,
                "count {count}, call {call}"
            );
            assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
            advance(&mut live, 1);
        }
        assert_eq!(
            wait(&mut live, &mut context, false),
            FanfareWait::Finished,
            "count {count}"
        );
        assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
        assert!(live.is_bgm_playing());
    }
}

/// `WaitFanfare(TRUE)` has the same counter, but at zero it starts the silent
/// song on the background player: the suspended song is replaced, so it never
/// plays again.
#[test]
fn the_counter_boundary_with_stop_replaces_the_suspended_song() {
    for count in [0_u16, 1, 2, 5] {
        let (mut live, mut context) = session(held(20, 60, 400));
        let _ = start_manual(&mut live, &mut context, held(9, 67, 50), count);
        for call in 0..count {
            assert_eq!(
                wait(&mut live, &mut context, true),
                FanfareWait::Waiting,
                "count {count}, call {call}"
            );
            assert_eq!(
                live.slot_activity(SessionSlot::Bgm),
                SlotActivity::Stopped,
                "a counting call starts nothing"
            );
            advance(&mut live, 1);
        }
        assert_eq!(
            wait(&mut live, &mut context, true),
            FanfareWait::Finished,
            "count {count}"
        );
        // The silent song waits for its first tick, then has nothing to run.
        assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
        advance(&mut live, 2);
        assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Complete);
        advance(&mut live, 40);
        assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Complete);
        assert!(!live.is_bgm_playing());
    }
}

/// The continued song resumes exactly where the stop left it; the replaced
/// one is gone. Both are checked against a reference mixer driven the way
/// upstream drives the players.
#[test]
fn the_audio_after_the_wait_matches_a_continue_or_a_replacement() {
    for stop in [false, true] {
        let song = || pulsing(20);
        let fanfare = || held(9, 67, 400);
        let (mut live, mut context) = session(song());
        let mut reference =
            MultiSequencer::with_config(DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES, 0);
        reference.start(BGM, song());
        let mut scratch = vec![0.0; FRAME];
        for _ in 0..prefill_frames() + 4 {
            reference.render_frame(&mut scratch);
        }
        advance(&mut live, 4);
        let _ = take_ring(&mut live);

        let _ = start_manual(&mut live, &mut context, fanfare(), 2);
        assert!(reference.stop(BGM));
        reference.start(SE2, fanfare());

        let mut expected = Vec::new();
        let mut actual = Vec::new();
        for frame in 0..40 {
            if frame == 3 {
                // Two counting calls, then the one that ends the wait.
                assert_eq!(wait(&mut live, &mut context, stop), FanfareWait::Waiting);
                assert_eq!(wait(&mut live, &mut context, stop), FanfareWait::Waiting);
                assert_eq!(wait(&mut live, &mut context, stop), FanfareWait::Finished);
                if stop {
                    reference.start(BGM, silence());
                } else {
                    assert!(reference.resume(BGM));
                }
            }
            reference.render_frame(&mut scratch);
            expected.extend_from_slice(&scratch);
            advance(&mut live, 1);
            actual.extend(take_ring(&mut live));
        }
        assert_eq!(actual, expected, "stop {stop}");
        let audible_tail = actual[10 * FRAME..].iter().any(|&sample| sample != 0.0);
        assert!(audible_tail, "the fanfare keeps sounding (stop {stop})");
    }
}

/// With `stop` the call does not continue first: the old song's position is
/// never restored, even for a frame.
#[test]
fn a_stopped_wait_never_resumes_the_old_song() {
    let (mut live, mut context) = session(pulsing(20));
    advance(&mut live, 4);
    let _ = start_manual(&mut live, &mut context, instant(9), 0);
    assert_eq!(wait(&mut live, &mut context, true), FanfareWait::Finished);
    let _ = take_ring(&mut live);
    advance(&mut live, 30);
    let ring = take_ring(&mut live);
    assert!(
        ring.iter().all(|&sample| sample == 0.0),
        "the replaced song stays silent"
    );
}

/// `WaitFanfare` past the end keeps answering `TRUE` and repeats its effect.
#[test]
fn a_wait_past_the_end_keeps_finishing() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_manual(&mut live, &mut context, held(9, 67, 50), 0);
    for _ in 0..3 {
        assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Finished);
    }
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);

    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_manual(&mut live, &mut context, held(9, 67, 50), 0);
    for _ in 0..3 {
        assert_eq!(wait(&mut live, &mut context, true), FanfareWait::Finished);
        advance(&mut live, 2);
        assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Complete);
    }
}

/// A new request resets the count, with or without the task.
#[test]
fn a_repeated_standalone_request_restarts_the_count() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_manual(&mut live, &mut context, held(9, 67, 50), 3);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    let _ = start_manual(&mut live, &mut context, held(9, 67, 50), 3);
    for _ in 0..3 {
        assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    }
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Finished);
}

/// `sFanfareCounter` is one value: the task's frames and a caller's waits
/// count the same counter down.
#[test]
fn the_task_and_the_wait_share_one_counter() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = live.start_fanfare_cue(&mut context, cue(SessionSlot::Se2, held(9, 67, 50)), 5);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    // Three counts remain: three frames count down, the fourth completes.
    advance(&mut live, 3);
    assert!(!live.is_fanfare_task_inactive());
    advance(&mut live, 1);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// A refused song still leaves the music suspended and the count set, as
/// upstream stops the music before it asks for the song.
#[test]
fn a_refused_standalone_fanfare_still_suspends_and_counts() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let incumbent = held(6, 64, 400).with_priority(50);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se2, incumbent)),
        StartOutcome::Started
    );
    advance(&mut live, 2);
    let outcome = start_manual(
        &mut live,
        &mut context,
        held(9, 67, 50).with_priority(10),
        1,
    );
    assert_eq!(outcome, StartOutcome::Rejected);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Waiting);
    assert_eq!(wait(&mut live, &mut context, false), FanfareWait::Finished);
}

/// The silent song is only looked up where `stop` asks for it.
#[test]
fn only_a_finishing_stop_wait_needs_the_silent_song() {
    let (pack, _guard) = pack_with("fanfare-wait-no-dummy", &[("mus_level_up", 2, 1)]);
    let (mut live, mut context) = session(held(20, 60, 400));
    let outcome = live
        .play_fanfare_without_task(&mut context, &pack, FanfareId::LevelUp)
        .expect("the fanfare resolves");
    assert_eq!(outcome, StartOutcome::Started);
    assert!(live.is_fanfare_task_inactive());

    // Counting with `stop` asks for nothing, and `stop` off never does.
    assert_eq!(
        live.wait_fanfare(&mut context, &pack, true)
            .expect("the pack resolves it"),
        FanfareWait::Waiting
    );
    let _ = live.start_fanfare_cue_without_task(&mut context, cue(SessionSlot::Se2, instant(9)), 0);
    let result = live.wait_fanfare(&mut context, &pack, true);
    assert!(matches!(
        result,
        Err(MusicError::MissingCue { name }) if name == "mus_dummy"
    ));
    assert_eq!(
        live.slot_activity(SessionSlot::Bgm),
        SlotActivity::Stopped,
        "a failed stop leaves the music suspended"
    );
    assert_eq!(
        live.wait_fanfare(&mut context, &pack, false)
            .expect("the pack resolves it"),
        FanfareWait::Finished
    );
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// The packed path: `mus_dummy` routes to the background player and replaces
/// the suspended song.
#[test]
fn a_packed_silent_song_replaces_the_suspended_bgm() {
    let (pack, _guard) = pack_with(
        "fanfare-wait-packed",
        &[("mus_level_up", 2, 1), ("mus_dummy", 0, 0)],
    );
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = live.play_fanfare_without_task(&mut context, &pack, FanfareId::LevelUp);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    for _ in 0..FanfareId::LevelUp.frames() {
        assert_eq!(
            live.wait_fanfare(&mut context, &pack, true)
                .expect("the pack resolves it"),
            FanfareWait::Waiting
        );
    }
    assert_eq!(
        live.wait_fanfare(&mut context, &pack, true)
            .expect("the pack resolves it"),
        FanfareWait::Finished
    );
    advance(&mut live, 2);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Complete);
    assert!(!live.is_bgm_playing());
}

/// A song the pack lacks fails the standalone start and changes nothing.
#[test]
fn a_standalone_fanfare_missing_from_the_pack_changes_nothing() {
    let (pack, _guard) = pack_with("fanfare-wait-missing", &[("mus_level_up", 2, 1)]);
    let (mut live, mut context) = session(held(20, 60, 400));
    let result = live.play_fanfare_without_task(&mut context, &pack, FanfareId::ObtainItem);
    assert!(matches!(
        result,
        Err(MusicError::MissingCue { name }) if name == "mus_obtain_item"
    ));
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}
