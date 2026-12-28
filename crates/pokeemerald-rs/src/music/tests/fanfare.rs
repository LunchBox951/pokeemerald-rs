//! The fanfare task: BGM suspension, the per-frame counter, and its
//! completion step (`PlayFanfare`, `Task_Fanfare`, `IsFanfareTaskInactive`,
//! `sound.c:180`-`:255`). Every test advances frames by hand; none reads a
//! device clock.

use audio::mixer::TrackOwner;
use audio::{Event, MultiSequencer, Song, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES};
use platform::AudioOutput;

use super::super::{
    FanfareId, MusicContext, MusicError, MusicSession, SessionSlot, SlotActivity, StartOutcome,
};
use super::session::{advance, cue, held, instant, pcm, prefill_frames, session, take_ring, FRAME};
use super::session_routing::pack_with;

const BGM: TrackOwner = TrackOwner::new(0);
const SE2: TrackOwner = TrackOwner::new(2);

fn start_fanfare(
    live: &mut MusicSession,
    context: &mut MusicContext,
    song: audio::Song,
    frames: u16,
) -> StartOutcome {
    live.start_fanfare_cue(context, cue(SessionSlot::Se2, song), frames)
}

/// A short note every fifth tick, so audio resumes only where the track's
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

/// `sFanfares` as upstream lists it (`sound.c:37`-`:55`), against the
/// `MUS_*` numbers of `songs.h`.
#[test]
fn the_table_holds_every_upstream_row() {
    let expected: [(u16, &str, u16); 18] = [
        (367, "mus_level_up", 80),
        (370, "mus_obtain_item", 160),
        (371, "mus_evolved", 220),
        (372, "mus_obtain_tmhm", 220),
        (368, "mus_heal", 160),
        (369, "mus_obtain_badge", 340),
        (378, "mus_move_deleted", 180),
        (387, "mus_obtain_berry", 120),
        (388, "mus_awaken_legend", 710),
        (389, "mus_slots_jackpot", 250),
        (390, "mus_slots_win", 150),
        (391, "mus_too_bad", 160),
        (550, "mus_rg_poke_flute", 450),
        (530, "mus_rg_obtain_key_item", 170),
        (529, "mus_rg_dex_rating", 196),
        (459, "mus_obtain_b_points", 313),
        (466, "mus_obtain_symbol", 318),
        (460, "mus_register_match_call", 135),
    ];
    let actual: Vec<_> = FanfareId::ALL
        .into_iter()
        .map(|fanfare| (fanfare.song_num(), fanfare.name(), fanfare.frames()))
        .collect();
    assert_eq!(actual, expected);
    for fanfare in FanfareId::ALL {
        assert_eq!(FanfareId::from_song_num(fanfare.song_num()), fanfare);
    }
}

/// An unlisted song plays the first row (`sound.c:226`-`:228`); `MUS_DUMMY`
/// is song 0, not `FANFARE_LEVEL_UP`'s index, and no row holds it.
#[test]
fn an_unlisted_song_falls_back_to_the_first_row() {
    for song_num in [0, 1, 366, 373, u16::MAX] {
        assert_eq!(FanfareId::from_song_num(song_num), FanfareId::LevelUp);
    }
}

#[test]
fn no_task_runs_until_a_fanfare_starts() {
    let (mut live, _context) = session(held(20, 60, 400));
    assert!(live.is_fanfare_task_inactive());
    advance(&mut live, 5);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

#[test]
fn starting_a_fanfare_suspends_the_bgm_and_plays_the_song_on_its_player() {
    let (mut live, mut context) = session(held(20, 60, 400));
    advance(&mut live, 3);
    let free = live.ring_free_for_test();
    let outcome = start_fanfare(&mut live, &mut context, held(9, 67, 50), 80);
    assert_eq!(outcome, StartOutcome::Started);
    assert!(!live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Playing);
    assert_eq!(live.ring_free_for_test(), free, "a request renders nothing");
}

/// `Task_Fanfare` decrements a nonzero counter and completes on the call
/// after it reaches zero (`sound.c:240`-`:251`).
#[test]
fn the_task_completes_on_the_frame_after_the_counter_reaches_zero() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 3);
    for frame in 1..=3 {
        advance(&mut live, 1);
        assert!(!live.is_fanfare_task_inactive(), "frame {frame}");
        assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    }
    advance(&mut live, 1);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// The background music continues from where the stop left it, and ticks in
/// the very frame the task completes: the task runs before that frame mixes
/// (`overworld.c:1465`-`:1473`, `main.c:153`-`:167`).
#[test]
fn the_bgm_continues_from_its_saved_position_on_the_completion_frame() {
    let song = || pulsing(20);
    let fanfare = || held(9, 67, 400);
    let (mut live, mut context) = session(song());
    let mut reference = MultiSequencer::with_config(DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES, 0);
    reference.start(BGM, song());
    let mut scratch = vec![0.0; FRAME];
    for _ in 0..prefill_frames() + 4 {
        reference.render_frame(&mut scratch);
    }
    advance(&mut live, 4);
    let _ = take_ring(&mut live);

    let _ = start_fanfare(&mut live, &mut context, fanfare(), 6);
    assert!(reference.stop(BGM));
    reference.start(SE2, fanfare());

    let mut expected = Vec::new();
    for frame in 0..40 {
        if frame == 6 {
            assert!(reference.resume(BGM));
        }
        reference.render_frame(&mut scratch);
        expected.extend_from_slice(&scratch);
    }
    let mut actual = Vec::new();
    for _ in 0..40 {
        advance(&mut live, 1);
        actual.extend(take_ring(&mut live));
    }
    assert_eq!(actual, expected);
    assert!(
        actual[6 * FRAME..].iter().any(|&sample| sample != 0.0),
        "the music is audible again after the continue"
    );
}

#[test]
fn a_repeated_request_reuses_the_task_and_restarts_its_count() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 5);
    advance(&mut live, 3);
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 5);
    advance(&mut live, 5);
    assert!(!live.is_fanfare_task_inactive(), "a full new count remains");
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    advance(&mut live, 1);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// A request while the counter is at zero, before the completion step,
/// finds the task and keeps it (`CreateFanfareTask`, `sound.c:258`-`:262`).
#[test]
fn a_request_at_the_zero_boundary_keeps_the_task_alive() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 2);
    advance(&mut live, 2);
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 2);
    advance(&mut live, 2);
    assert!(!live.is_fanfare_task_inactive());
    advance(&mut live, 1);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

#[test]
fn the_task_stays_inactive_after_it_completes() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 1);
    advance(&mut live, 2);
    assert!(live.is_fanfare_task_inactive());
    advance(&mut live, 20);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// The task counts frames, not song playback: an effect that ends at once
/// leaves the task running, and a song longer than the count outlives it.
#[test]
fn task_activity_is_independent_of_the_fanfare_song_finishing() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_fanfare(&mut live, &mut context, instant(9), 10);
    advance(&mut live, 3);
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Complete);
    assert!(!live.is_fanfare_task_inactive());
    assert!(live.is_busy(), "the suspended bgm waits on the task");
    advance(&mut live, 8);
    assert!(live.is_fanfare_task_inactive());

    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 300), 4);
    advance(&mut live, 5);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Playing);
}

/// The task is not device state: a full ring changes nothing about it.
#[test]
fn task_activity_does_not_depend_on_the_output_ring() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 6);
    for frame in 1..=6 {
        advance(&mut live, 1);
        if frame % 2 == 0 {
            let _ = take_ring(&mut live);
        }
        assert!(!live.is_fanfare_task_inactive(), "frame {frame}");
    }
    advance(&mut live, 1);
    assert!(live.is_fanfare_task_inactive());
}

/// `PlayFanfareByFanfareNum` stops the background music before it asks for
/// the song, so a refused song still leaves the music suspended and the
/// task running (`sound.c:180`-`:187`, `m4a.c:622`-`:628`).
#[test]
fn a_refused_fanfare_song_still_suspends_the_bgm() {
    let (mut live, mut context) = session(held(20, 60, 400));
    let incumbent = held(6, 64, 400).with_priority(50);
    assert_eq!(
        live.start_cue(&mut context, cue(SessionSlot::Se2, incumbent)),
        StartOutcome::Started
    );
    advance(&mut live, 2);
    let outcome = start_fanfare(
        &mut live,
        &mut context,
        held(9, 67, 50).with_priority(10),
        3,
    );
    assert_eq!(outcome, StartOutcome::Rejected);
    assert!(!live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    advance(&mut live, 4);
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// A paused player skips `FadeOutBody` (`m4a_1.s:1154`-`:1167`), so a title
/// fade does not advance while a fanfare suspends the music.
#[test]
fn a_fade_does_not_advance_while_the_fanfare_suspends_the_bgm() {
    let (mut live, mut context) = session(held(20, 60, 400));
    live.fade_out_bgm(1);
    advance(&mut live, 10);
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 300), 100);
    advance(&mut live, 100);
    assert!(!live.bgm_fade_finished(), "a 64-step fade was frozen");
    advance(&mut live, 1);
    advance(&mut live, 60);
    assert!(live.bgm_fade_finished());
}

/// A fade that already reached silence ended every track
/// (`m4a.c:724`-`:742`); the continue finds nothing to play.
#[test]
fn a_faded_out_bgm_stays_silent_after_the_fanfare() {
    let (mut live, mut context) = session(held(20, 60, 400));
    live.fade_out_bgm(1);
    advance(&mut live, 80);
    assert!(live.bgm_fade_finished());
    let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 3);
    advance(&mut live, 4);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Complete);
    assert!(!live.is_bgm_playing());
}

#[test]
fn a_packed_fanfare_plays_on_its_assigned_player() {
    let (pack, _guard) = pack_with("fanfare-packed", &[("mus_level_up", 2, 1)]);
    let (mut live, mut context) = session(held(20, 60, 400));
    let outcome = live
        .play_fanfare(&mut context, &pack, FanfareId::LevelUp)
        .expect("the fanfare resolves");
    assert_eq!(outcome, StartOutcome::Started);
    assert!(!live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Stopped);
    assert_eq!(live.slot_activity(SessionSlot::Se2), SlotActivity::Playing);
    advance(&mut live, usize::from(FanfareId::LevelUp.frames()) + 1);
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);
}

/// A table row the pack lacks is a failure, not a fallback to another
/// row, and nothing changes: the music keeps playing and no task starts.
#[test]
fn a_fanfare_missing_from_the_pack_is_an_error_and_changes_nothing() {
    let (pack, _guard) = pack_with("fanfare-missing", &[("mus_level_up", 2, 1)]);
    let (mut live, mut context) = session(held(20, 60, 400));
    let result = live.play_fanfare(&mut context, &pack, FanfareId::ObtainItem);
    assert!(matches!(
        result,
        Err(MusicError::MissingCue { name }) if name == "mus_obtain_item"
    ));
    assert!(live.is_fanfare_task_inactive());
    assert_eq!(live.slot_activity(SessionSlot::Bgm), SlotActivity::Playing);

    let _ = live.play_fanfare(&mut context, &pack, FanfareId::LevelUp);
    advance(&mut live, 10);
    let result = live.play_fanfare(&mut context, &pack, FanfareId::ObtainItem);
    assert!(result.is_err());
    advance(&mut live, 71);
    assert!(
        live.is_fanfare_task_inactive(),
        "a failed repeat leaves the running count alone"
    );
}

/// Every tick runs more than two command budgets, so each tick spans three
/// frames: a fresh frame that yields, a resumed frame that yields again, and
/// a resumed frame that completes.
fn twice_yielding_loop(sample: i8) -> Song {
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 0,
        },
    ];
    track.extend(std::iter::repeat_n(Event::Pan(0), 2 * (1 << 16) + 10));
    track.push(Event::Wait(1));
    track.push(Event::Goto(3));
    Song::new(vec![pcm(sample)], vec![track], 150)
}

/// A background fade that finished on any frame of a yielded tick stays
/// silent through a fanfare: the task's continue must not revive it.
///
/// The session fades through `render_frame_with_schedule`, which produces
/// and applies the terminal step on the player's own turn, so no step is
/// ever waiting when the fanfare stops the player. This is the session-level
/// outcome only. The waiting-step boundary belongs to the audio group's
/// `render_frame_with_fade` handoff and is pinned there by
/// `a_waiting_terminal_step_survives_a_stop_and_applies_after_resume`.
#[test]
fn terminal_fade_survives_a_fanfare_on_a_yielded_tick() {
    for offset in 0..3 {
        let (mut live, mut context) = session(twice_yielding_loop(20));
        advance(&mut live, offset);
        live.fade_out_bgm(1);
        let mut frames = 0;
        while !live.bgm_fade_finished() {
            live.advance_frame();
            frames += 1;
            assert!(frames < 400, "fade never finished");
        }
        let _ = start_fanfare(&mut live, &mut context, held(9, 67, 50), 3);
        advance(&mut live, 10);
        assert!(live.is_fanfare_task_inactive());
        assert!(
            !live.is_bgm_playing(),
            "offset {offset}: BGM resumed after its fade reached silence ({:?})",
            live.slot_activity(SessionSlot::Bgm)
        );
    }
}

/// A session opened with no song is silent, and the fanfare it is then given
/// reads as a playing effect from its first tick to its last
/// (`MPlayStart` zeroes the status, `m4a.c:629`).
#[test]
fn an_idle_session_plays_the_fanfare_it_is_given() {
    let mut context = MusicContext::new();
    let output = AudioOutput::null(crate::music::RING_CAPACITY_FRAMES);
    let mut live =
        MusicSession::open_with_context(&context, output).expect("the null backend never errors");
    assert!(!live.is_se_playing() && !live.is_busy());

    let outcome = live.start_fanfare_cue(&mut context, cue(SessionSlot::Se2, held(9, 67, 10)), 80);

    assert_eq!(outcome, StartOutcome::Started);
    assert!(!live.is_se_playing());
    advance(&mut live, 1);
    assert!(live.is_se_playing());
    advance(&mut live, 20);
    assert!(!live.is_se_playing());
}
