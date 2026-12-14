//! A fade schedule counts the frames its player takes an `MPlayMain` turn in
//! (`FadeOutBody` runs inside it, `m4a_1.s:1154`-`:1169`, `m4a.c:692`-`:776`),
//! not the calls the host makes: a call that only finishes a yielded tick
//! takes no step. A zero speed disables the schedule (`m4a.c:698`-`:701`).
//!
//! Every expectation is a hand-written step table fed to a bare
//! [`MultiSequencer`] or [`Sequencer`], never a schedule the code under test
//! generated.

use audio::{Event, FadeStep, Sequencer, Song};
use platform::AudioOutput;

use super::super::{MusicPlayer, SessionSlot, SlotActivity};
use super::session_fade::{
    cue, fade_in_steps, held, ordinary_steps, pcm, peak, silent, temporary_steps, Twin, BGM, SE1,
};

/// Commands one call of a track's run executes before it yields
/// (`TRACK_COMMANDS_PER_TICK` in the audio crate).
const COMMANDS_PER_CALL: usize = 1 << 16;

/// A tied note, `lead_waits` ticks of waiting, then a run of finite `Pan`
/// commands long enough that the tick yields on its first and second call and
/// completes on its third, then long waits. 150 BPM is one tick per call.
fn burst_song(lead_waits: u8) -> Song {
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 0,
        },
    ];
    if lead_waits > 0 {
        track.push(Event::Wait(lead_waits));
    }
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        2 * COMMANDS_PER_CALL + 10,
    ));
    track.extend([Event::Wait(96), Event::Wait(96), Event::Fine]);
    Song::new(vec![pcm(20)], vec![track], 150)
}

/// The host call a schedule's `k`-th step lands on when its player's first
/// tick yields on calls 1 and 2 and completes on call 3: step 1 is taken in
/// the first turn, and the next turn is call 4.
fn after_burst(k: usize) -> usize {
    if k == 1 {
        1
    } else {
        k + 2
    }
}

/// Drives `twin` for `calls` host calls, feeding the reference `steps[k - 1]`
/// on call `landing(k)`, and returns `(finished, activity)` after each call.
fn drive(
    twin: &mut Twin,
    steps: &[FadeStep],
    landing: impl Fn(usize) -> usize,
    calls: usize,
) -> Vec<(bool, SlotActivity)> {
    (1..=calls)
        .map(|call| {
            let step = (1..=steps.len())
                .find(|&k| landing(k) == call)
                .map(|k| (BGM, steps[k - 1]));
            twin.frame(step);
            (twin.session.bgm_fade_finished(), twin.bgm())
        })
        .collect()
}

#[test]
fn an_ordinary_fade_takes_no_step_while_its_first_tick_is_finished() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.start(SessionSlot::Bgm, BGM, burst_song(0));
    twin.session.fade_out_bgm(1);
    let seen = drive(&mut twin, &ordinary_steps(), after_burst, 19);
    for (index, (finished, activity)) in seen.iter().enumerate() {
        let call = index + 1;
        assert_eq!(*finished, call >= 18, "finished after call {call}");
        assert_eq!(
            *activity,
            if call >= 18 {
                SlotActivity::Stopped
            } else {
                SlotActivity::Playing
            },
            "activity after call {call}"
        );
    }
}

#[test]
fn a_temporary_fade_takes_no_step_while_its_first_tick_is_finished() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.start(SessionSlot::Bgm, BGM, burst_song(0));
    twin.session.fade_out_bgm_temporarily(1);
    let seen = drive(&mut twin, &temporary_steps(), after_burst, 20);
    for (index, (finished, activity)) in seen.iter().enumerate() {
        let call = index + 1;
        assert_eq!(*finished, call >= 19, "finished after call {call}");
        assert_eq!(
            *activity,
            if call >= 19 {
                SlotActivity::Stopped
            } else {
                SlotActivity::Playing
            },
            "activity after call {call}"
        );
    }
}

#[test]
fn a_fade_in_takes_no_step_while_its_first_tick_is_finished() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.start(SessionSlot::Bgm, BGM, burst_song(0));
    twin.reference.begin_fade_in(BGM);
    twin.session.fade_in_bgm(1);
    let seen = drive(&mut twin, &fade_in_steps(), after_burst, 19);
    for (index, (finished, _)) in seen.iter().enumerate() {
        let call = index + 1;
        assert_eq!(*finished, call >= 18, "finished after call {call}");
    }
}

/// The background player already ran in the held frame, so the effect
/// player's yielded tick holds calls 2 and 3 without giving the background
/// player a new turn: a `tick_suspended` test on the background player alone
/// would miss this.
#[test]
fn a_fade_takes_no_step_while_an_effect_players_tick_holds_the_frame() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.start(SessionSlot::Se1, SE1, burst_song(0));
    twin.session.fade_out_bgm(1);
    let seen = drive(&mut twin, &ordinary_steps(), after_burst, 19);
    for (index, (finished, _)) in seen.iter().enumerate() {
        let call = index + 1;
        assert_eq!(*finished, call >= 18, "finished after call {call}");
    }
}

/// Upstream cannot take a fade call halfway through a player's `MPlayMain`,
/// so replacing a schedule while the old one's terminal step sits behind a
/// yielded tick leaves nothing of the old schedule to run: the replacement
/// counts from the next turn, and the song survives to the new schedule's own
/// terminal step.
#[test]
fn a_replaced_fade_drops_its_terminal_step_waiting_on_a_suspended_tick() {
    let mut twin = Twin::new(held(20, 60, 400));
    // Fifteen waiting ticks, so the burst falls in the turn of the old
    // schedule's fifteenth step.
    twin.start(SessionSlot::Bgm, BGM, burst_song(14));
    twin.session.fade_out_bgm(1);
    let ordinary = ordinary_steps();
    let temporary = temporary_steps();

    let mut stopped_at = None;
    for call in 1..=60_usize {
        if call == 17 {
            // Calls 15 and 16 yielded the tick the fifteenth step opened; the
            // sixteenth, terminal step would have landed in the turn after
            // call 17 completes it.
            twin.session.fade_out_bgm_temporarily(2);
        }
        let step = match call {
            1..=15 => Some(ordinary[call - 1]),
            // The temporary schedule's counter runs 2 then 1 in turns 18 and
            // 19, so its k-th step lands on call 17 + 2k.
            19..=51 if call % 2 == 1 => Some(temporary[(call - 17) / 2 - 1]),
            _ => None,
        };
        twin.frame(step.map(|step| (BGM, step)));
        if stopped_at.is_none() && twin.bgm() == SlotActivity::Stopped {
            stopped_at = Some(call);
        }
        if call == 16 {
            assert_eq!(twin.bgm(), SlotActivity::Playing);
        }
    }
    assert_eq!(
        stopped_at,
        Some(51),
        "the temporary fade's seventeenth step"
    );
    assert!(twin.session.bgm_fade_finished());
}

#[test]
fn a_zero_speed_leaves_the_music_untouched_and_unfinished() {
    for temporary in [false, true] {
        let mut twin = Twin::new(held(20, 60, 400));
        assert!(peak(&twin.frame(None)) > 0.0, "the song sounds");
        if temporary {
            twin.session.fade_out_bgm_temporarily(0);
        } else {
            twin.session.fade_out_bgm(0);
        }
        for call in 0..100 {
            twin.frame(None);
            assert!(!twin.session.bgm_fade_finished(), "call {call}");
            assert_eq!(twin.bgm(), SlotActivity::Playing, "call {call}");
        }
    }
}

#[test]
fn a_zero_speed_keeps_the_volume_an_earlier_fade_reached() {
    let mut twin = Twin::new(held(20, 60, 400));
    let full = peak(&twin.frame(None));
    twin.session.fade_out_bgm(1);
    let ordinary = ordinary_steps();
    let mut attenuated = full;
    for call in 1..=4 {
        attenuated = peak(&twin.frame(Some((BGM, ordinary[call - 1]))));
    }
    assert!(attenuated < full, "the fade attenuated the song");
    // Requested again with a zero speed: replaces the running ordinary fade
    // before its next step, and the reference takes no further step.
    twin.session.fade_out_bgm(0);
    for _ in 0..40 {
        let frame = twin.frame(None);
        assert!(
            (peak(&frame) - attenuated).abs() < f32::EPSILON,
            "volume stays where the fade left it"
        );
    }
    assert!(!twin.session.bgm_fade_finished());
}

#[test]
fn a_zero_speed_request_replaces_a_pending_terminal_step_and_a_later_request_starts() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.session.fade_out_bgm(0);
    for _ in 0..5 {
        twin.frame(None);
    }
    // A disabled schedule does not hold off a real one.
    twin.session.fade_out_bgm(1);
    let ordinary = ordinary_steps();
    for (index, step) in ordinary.iter().enumerate() {
        twin.frame(Some((BGM, *step)));
        assert_eq!(twin.session.bgm_fade_finished(), index == 15);
    }
    assert_eq!(twin.bgm(), SlotActivity::Stopped);
}

#[test]
fn a_zero_speed_fade_in_clears_the_pause_and_leaves_the_volume_alone() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.session.fade_out_bgm_temporarily(1);
    let temporary = temporary_steps();
    for step in &temporary {
        twin.frame(Some((BGM, *step)));
    }
    assert_eq!(twin.bgm(), SlotActivity::Stopped);

    twin.reference.begin_fade_in(BGM);
    twin.session.fade_in_bgm(0);
    for call in 0..60 {
        let frame = twin.frame(None);
        assert_eq!(twin.bgm(), SlotActivity::Playing, "call {call}");
        assert!(silent(&frame), "volX is still zero on call {call}");
        assert!(!twin.session.bgm_fade_finished(), "call {call}");
    }
}

#[test]
fn a_zero_speed_new_background_song_stays_silent_and_unfinished() {
    let mut twin = Twin::new(held(20, 60, 400));
    for _ in 0..5 {
        twin.frame(None);
    }
    let song = held(50, 64, 400);
    let _ = twin
        .session
        .fade_in_new_bgm(&mut twin.context, cue(SessionSlot::Bgm, song.clone()), 0);
    twin.reference.start(BGM, song);
    twin.reference.init_immediately(BGM);
    twin.reference.volume_control(BGM, 0);
    twin.reference.stop(BGM);
    twin.reference.begin_fade_in(BGM);
    for call in 0..60 {
        let frame = twin.frame(None);
        assert!(silent(&frame), "call {call}");
        assert_eq!(twin.bgm(), SlotActivity::Playing, "call {call}");
        assert!(!twin.session.bgm_fade_finished(), "call {call}");
    }
}

/// The single-player title fade takes its steps on turns as well.
#[test]
fn the_single_players_fade_takes_no_step_while_its_first_tick_is_finished() {
    let song = burst_song(0);
    let capacity_frames = Sequencer::FRAME_SAMPLES / usize::from(AudioOutput::CHANNELS);
    let mut player = MusicPlayer::start(song.clone(), AudioOutput::null(capacity_frames))
        .expect("the null backend never errors");
    let mut reference = Sequencer::new(song);
    player.fade_out(1);
    // Fifteen volumes, then the terminal step: a bare `0`.
    let steps: [u8; 16] = [60, 56, 52, 48, 44, 40, 36, 32, 28, 24, 20, 16, 12, 8, 4, 0];
    let mut expected = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut live = vec![0.0; Sequencer::FRAME_SAMPLES];
    for call in 1..=19_usize {
        let step = (1..=steps.len())
            .find(|&k| after_burst(k) == call)
            .map(|k| steps[k - 1]);
        reference.render_frame_with_fade(&mut expected, step);
        player.advance_frame();
        player.drain_null_for_test(&mut live);
        assert_eq!(live, expected, "call {call}");
        assert_eq!(player.fade_finished(), call >= 18, "finished after {call}");
    }
}

#[test]
fn the_single_players_zero_speed_fade_is_disabled_and_a_later_request_starts() {
    let capacity_frames = Sequencer::FRAME_SAMPLES / usize::from(AudioOutput::CHANNELS);
    let song = held(20, 60, 400);
    let mut player = MusicPlayer::start(song.clone(), AudioOutput::null(capacity_frames))
        .expect("the null backend never errors");
    let mut reference = Sequencer::new(song);
    let mut expected = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut live = vec![0.0; Sequencer::FRAME_SAMPLES];
    player.fade_out(0);
    for call in 0..30 {
        reference.render_frame(&mut expected);
        player.advance_frame();
        player.drain_null_for_test(&mut live);
        assert_eq!(live, expected, "call {call}");
        assert!(!player.fade_finished());
    }
    player.fade_out(1);
    let steps: [u8; 16] = [60, 56, 52, 48, 44, 40, 36, 32, 28, 24, 20, 16, 12, 8, 4, 0];
    for (index, step) in steps.iter().enumerate() {
        reference.render_frame_with_fade(&mut expected, Some(*step));
        player.advance_frame();
        player.drain_null_for_test(&mut live);
        assert_eq!(live, expected, "step {}", index + 1);
    }
    assert!(player.fade_finished());
}

/// A finite song of four ticks, so a player restarts it every few frames.
fn short_song() -> Song {
    Song::new(
        vec![pcm(20)],
        vec![vec![
            Event::Voice(0),
            Event::Volume(127),
            Event::Note {
                key: 60,
                velocity: 127,
                gate: 2,
            },
            Event::Wait(3),
            Event::Fine,
        ]],
        150,
    )
}

/// A finite song the player restarts keeps the volume the fade had reached:
/// the restart replaces the sequencer, whose tracks start at full `volX`, and
/// the frames between two steps hand it no step.
#[test]
fn a_restarted_finite_song_keeps_the_volume_its_fade_reached() {
    let song = short_song();
    let capacity_frames = Sequencer::FRAME_SAMPLES / usize::from(AudioOutput::CHANNELS);
    let mut player = MusicPlayer::start(song.clone(), AudioOutput::null(capacity_frames))
        .expect("the null backend never errors");
    let mut reference = Sequencer::new(song.clone());
    let volumes: [u8; 15] = [60, 56, 52, 48, 44, 40, 36, 32, 28, 24, 20, 16, 12, 8, 4];
    let mut expected = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut live = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut volume = 64;
    let mut restarts = 0;
    player.fade_out(4);
    for call in 1..=40_usize {
        if reference.is_finished() && !reference.is_paused() {
            reference = Sequencer::new(song.clone());
            reference.init_immediately();
            restarts += 1;
        }
        if call % 4 == 0 {
            volume = volumes[call / 4 - 1];
        }
        reference.render_frame_with_fade(&mut expected, Some(volume));
        player.advance_frame();
        player.drain_null_for_test(&mut live);
        assert!(live == expected, "call {call}");
    }
    assert!(restarts >= 2, "the song restarted {restarts} times");
}

/// A fade replaced by a disabled one leaves the volume it had reached, and a
/// restart of the finite song keeps that volume and not the schedule's seed.
#[test]
fn a_restarted_finite_song_keeps_the_volume_a_replaced_fade_left() {
    let song = short_song();
    let capacity_frames = Sequencer::FRAME_SAMPLES / usize::from(AudioOutput::CHANNELS);
    let mut player = MusicPlayer::start(song.clone(), AudioOutput::null(capacity_frames))
        .expect("the null backend never errors");
    let mut reference = Sequencer::new(song.clone());
    let mut expected = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut live = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut volume = 64;
    let mut restarts = 0;
    player.fade_out(4);
    for call in 1..=40_usize {
        if call == 9 {
            player.fade_out(0);
        }
        if reference.is_finished() && !reference.is_paused() {
            reference = Sequencer::new(song.clone());
            reference.init_immediately();
            restarts += 1;
        }
        if call == 4 || call == 8 {
            volume -= 4;
        }
        reference.render_frame_with_fade(&mut expected, Some(volume));
        player.advance_frame();
        player.drain_null_for_test(&mut live);
        assert!(live == expected, "call {call}");
    }
    assert_eq!(volume, 56);
    assert!(restarts >= 2, "the song restarted {restarts} times");
}
