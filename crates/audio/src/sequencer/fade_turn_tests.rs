//! When a fade step or a control takes effect relative to a player's
//! `MPlayMain` turns (`m4a_1.s:1130`-`:1169`, `m4a.c:692`-`:776`): a fade
//! schedule steps once per new turn and never while a suspended tick is
//! resumed, a replaced schedule leaves no queued step behind, and the newest
//! control wins.

use super::super::test_support::{test_song, tied_note};
use super::super::{Sequencer, TRACK_COMMANDS_PER_TICK};
use super::*;
use crate::mixer::TrackOwner;
use crate::sequence::Event;
use crate::song::Song;

const FIRST: TrackOwner = TrackOwner::new(0);
const SECOND: TrackOwner = TrackOwner::new(1);

/// A tied note, then a finite run of `Pan` commands long enough to yield twice
/// (the first call and the second resume it, the third completes it), then a
/// long wait. 150 BPM is one tick per frame.
fn two_yield_song() -> Song {
    let mut track = vec![Event::Voice(0), Event::Volume(127), tied_note(60)];
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        2 * TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([Event::Wait(96), Event::Wait(96), Event::Fine]);
    test_song(vec![track], 150)
}

fn long_hold() -> Song {
    test_song(
        vec![vec![
            Event::Voice(0),
            Event::Volume(127),
            tied_note(64),
            Event::Wait(96),
            Event::Wait(96),
            Event::Fine,
        ]],
        150,
    )
}

fn frame(group: &mut MultiSequencer, fade: Option<(TrackOwner, FadeStep)>) {
    let mut out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    group.render_frame_with_fade(&mut out, fade);
}

/// One scheduled frame; returns how many times the schedule ran.
fn scheduled(group: &mut MultiSequencer, owner: TrackOwner, step: FadeStep) -> usize {
    let mut out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    let mut calls = 0;
    group.render_frame_with_schedule(&mut out, owner, || {
        calls += 1;
        step
    });
    calls
}

#[test]
fn a_newer_control_after_a_stop_is_not_overwritten_by_an_older_deferred_one() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_yield_song());
    frame(&mut group, None);
    assert!(group.player_status(FIRST).unwrap().tick_suspended);

    group.pan_control(FIRST, 127);
    group.volume_control(FIRST, 256);
    assert!(group.stop(FIRST));
    group.pan_control(FIRST, -64);
    group.volume_control(FIRST, 128);
    frame(&mut group, None);
    assert_eq!(group.players[&FIRST].tracks[0].pan_x, -64);
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 32);

    assert!(group.begin_fade_in(FIRST));
    frame(&mut group, None);
    frame(&mut group, None);
    assert_eq!(group.players[&FIRST].tracks[0].pan_x, -64);
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 32);
}

#[test]
fn a_replaced_schedule_discards_a_terminal_step_waiting_on_a_suspended_tick() {
    for terminal in [FadeStep::Finish, FadeStep::Suspend, FadeStep::Volume(0)] {
        let mut group = MultiSequencer::new();
        group.start(FIRST, two_yield_song());
        frame(&mut group, None);
        frame(&mut group, Some((FIRST, terminal)));
        assert!(group.player_status(FIRST).unwrap().tick_suspended);

        group.discard_fade_steps(FIRST);
        frame(&mut group, None);
        let status = group.player_status(FIRST).unwrap();
        assert!(!status.tick_suspended, "{terminal:?}: the tick completed");
        assert!(!status.paused, "{terminal:?}: nothing paused the player");
        assert!(status.tracks_live, "{terminal:?}: the track survived");
        assert_eq!(group.players[&FIRST].tracks[0].vol_x, 64);
    }
}

#[test]
fn a_replaced_schedule_discards_a_step_waiting_for_its_players_turn() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_yield_song());
    group.start(SECOND, long_hold());
    frame(&mut group, None);
    frame(&mut group, Some((SECOND, FadeStep::Finish)));
    assert!(!group.player_status(SECOND).unwrap().paused);

    group.discard_fade_steps(SECOND);
    frame(&mut group, None);
    assert!(!group.player_status(SECOND).unwrap().paused);
    assert!(group.player_status(SECOND).unwrap().tracks_live);
}

#[test]
fn a_finish_step_already_applied_survives_a_later_discard() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, long_hold());
    frame(&mut group, None);
    frame(&mut group, Some((FIRST, FadeStep::Finish)));
    group.discard_fade_steps(FIRST);
    assert!(group.player_status(FIRST).unwrap().paused);
    assert!(group.players[&FIRST].tracks_ended());
}

/// `FadeOutBody` runs inside the player's own `MPlayMain`
/// (`m4a_1.s:1154`-`:1169`): a call that only resumes an earlier tick is not
/// a turn and does not run the schedule.
#[test]
fn a_schedule_runs_at_each_new_turn_and_not_while_a_tick_is_resumed() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_yield_song());
    let calls: Vec<usize> = (0..6)
        .map(|_| scheduled(&mut group, FIRST, FadeStep::Idle))
        .collect();
    assert_eq!(calls, [1, 0, 0, 1, 1, 1]);
}

#[test]
fn a_schedule_waits_for_an_earlier_players_yielded_tick_to_reach_its_turn() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_yield_song());
    group.start(SECOND, long_hold());
    let calls: Vec<usize> = (0..5)
        .map(|_| scheduled(&mut group, SECOND, FadeStep::Volume(32)))
        .collect();
    assert_eq!(calls, [0, 0, 1, 1, 1]);
    assert_eq!(group.players[&SECOND].tracks[0].vol_x, 32);
}

/// The schedule belongs to the player's turn, not to the host call, so a
/// player that already ran in the held frame does not step again.
#[test]
fn a_schedule_does_not_run_for_a_player_that_already_ran_in_the_held_frame() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, long_hold());
    group.start(SECOND, two_yield_song());
    let calls: Vec<usize> = (0..5)
        .map(|_| scheduled(&mut group, FIRST, FadeStep::Idle))
        .collect();
    assert_eq!(calls, [1, 0, 0, 1, 1]);
}

#[test]
fn a_schedule_does_not_run_for_a_paused_player() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, long_hold());
    frame(&mut group, None);
    assert!(group.stop(FIRST));
    assert_eq!(scheduled(&mut group, FIRST, FadeStep::Volume(8)), 0);
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 64);
}

#[test]
fn a_scheduled_terminal_step_pauses_before_the_tick() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, long_hold());
    frame(&mut group, None);
    assert_eq!(scheduled(&mut group, FIRST, FadeStep::Finish), 1);
    let status = group.player_status(FIRST).unwrap();
    assert!(status.paused);
    assert!(group.players[&FIRST].tracks_ended());
}

#[test]
fn a_single_players_schedule_runs_at_each_new_turn_and_not_while_a_tick_is_resumed() {
    let mut sequencer = Sequencer::new(two_yield_song());
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut calls = Vec::new();
    for _ in 0..6 {
        let mut count = 0;
        sequencer.render_frame_with_schedule(&mut out, || {
            count += 1;
            FadeStep::Volume(32)
        });
        calls.push(count);
    }
    assert_eq!(calls, [1, 0, 0, 1, 1, 1]);
    assert!(!sequencer.is_paused());
}

#[test]
fn a_single_players_schedule_does_not_run_while_paused() {
    let mut sequencer = Sequencer::new(long_hold());
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    sequencer.render_frame_with_schedule(&mut out, || FadeStep::Finish);
    assert!(sequencer.is_paused());
    let mut ran = false;
    sequencer.render_frame_with_schedule(&mut out, || {
        ran = true;
        FadeStep::Idle
    });
    assert!(!ran);
}

/// The control ran between two `MPlayMain` passes, before the fade step, so
/// the step is the newer write and keeps its gain.
#[test]
fn a_newer_fade_step_is_not_overwritten_by_an_older_deferred_volume_control() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_yield_song());
    frame(&mut group, None);
    assert!(group.player_status(FIRST).unwrap().tick_suspended);

    group.volume_control(FIRST, 256);
    frame(&mut group, Some((FIRST, FadeStep::Volume(32))));
    assert!(group.player_status(FIRST).unwrap().tick_suspended);
    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().tick_suspended);
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 32);
}

/// And the other way round: a control written after the step waits behind it
/// and wins.
#[test]
fn a_newer_deferred_volume_control_is_not_overwritten_by_an_older_fade_step() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_yield_song());
    frame(&mut group, None);
    frame(&mut group, Some((FIRST, FadeStep::Volume(32))));
    group.volume_control(FIRST, 96);
    frame(&mut group, None);
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 24);
}

/// SECOND already sounds, its `volX` set by `second_step`, when FIRST's tick
/// yields ahead of it.
fn held_ahead_of_second(second_step: FadeStep) -> MultiSequencer {
    let mut group = MultiSequencer::new();
    group.start(SECOND, long_hold());
    // So that the first tick keeps `second_step`.
    group.init_immediately(SECOND);
    frame(&mut group, Some((SECOND, second_step)));
    group.start(FIRST, two_yield_song());
    frame(&mut group, None);
    assert!(group.player_status(FIRST).unwrap().tick_suspended);
    assert!(!group.player_status(SECOND).unwrap().tick_suspended);
    group
}

/// Renders one frame of each group; whether they match in the mix and in the
/// voice frequencies the constant test wave hides in it.
fn render_alike(left: &mut MultiSequencer, right: &mut MultiSequencer) -> bool {
    let [left, right] = [left, right].map(|group| {
        let mut out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
        group.render_frame(&mut out);
        let voices = group.mixer.voices().into_iter();
        let frequencies: Vec<u32> = voices.map(crate::voice::Voice::frequency).collect();
        (out, frequencies)
    });
    left == right
}

/// SECOND's `(panX, keyShiftX, pitX, volX)`.
fn second_controls(group: &MultiSequencer) -> (i8, i8, u8, u8) {
    let track = &group.players[&SECOND].tracks[0];
    (track.pan_x, track.key_shift_x, track.pit_x, track.vol_x)
}

/// A control runs between whole `MPlayMain` passes, so one written while an
/// earlier player's yielded tick holds the frame belongs to the next frame,
/// also for a player whose turn in the held frame has not come yet.
#[test]
fn a_control_for_an_unreached_player_waits_for_the_held_frame_to_complete() {
    type Control = fn(&mut MultiSequencer);
    let controls: [(&str, Control); 3] = [
        ("pan", |group| group.pan_control(SECOND, 127)),
        ("pitch", |group| group.pitch_control(SECOND, 256)),
        ("volume", |group| group.volume_control(SECOND, 64)),
    ];
    let mut early = Vec::new();
    for (name, control) in controls {
        let mut controlled = held_ahead_of_second(FadeStep::Idle);
        let mut reference = held_ahead_of_second(FadeStep::Idle);
        control(&mut controlled);
        assert!(render_alike(&mut controlled, &mut reference), "{name}");
        assert!(controlled.player_status(FIRST).unwrap().tick_suspended);

        let completed = render_alike(&mut controlled, &mut reference);
        assert!(!controlled.player_status(FIRST).unwrap().tick_suspended);
        if !completed {
            early.push(name);
        }
        assert!(
            !render_alike(&mut controlled, &mut reference),
            "{name}: the control reaches the frame after the held one",
        );
    }
    assert!(early.is_empty(), "altered the held frame: {early:?}");
}

/// The unreached player's `FadeOutBody` still belongs to the held frame, so the
/// control follows it whichever the host handed over first.
#[test]
fn a_control_in_a_held_frame_follows_that_frames_fade_step() {
    let fade = Some((SECOND, FadeStep::Volume(32)));
    for fade_first in [true, false] {
        let mut controlled = held_ahead_of_second(FadeStep::Idle);
        let mut faded = held_ahead_of_second(FadeStep::Idle);
        if !fade_first {
            controlled.volume_control(SECOND, 96);
        }
        frame(&mut controlled, fade);
        frame(&mut faded, fade);
        if fade_first {
            controlled.volume_control(SECOND, 96);
        }
        assert!(
            render_alike(&mut controlled, &mut faded),
            "altered the held frame, fade first: {fade_first}",
        );
        assert_eq!(second_controls(&controlled).3, 24);
        assert!(!render_alike(&mut controlled, &mut faded));
    }
}

/// Stopping the yielded player ends its hold on the mix, not the frame.
#[test]
fn a_control_waits_out_a_held_frame_whose_yielded_player_stopped() {
    let mut controlled = held_ahead_of_second(FadeStep::Idle);
    let mut reference = held_ahead_of_second(FadeStep::Idle);
    assert!(controlled.stop(FIRST));
    assert!(reference.stop(FIRST));
    controlled.volume_control(SECOND, 64);
    assert!(render_alike(&mut controlled, &mut reference));
    assert!(!render_alike(&mut controlled, &mut reference));

    // The frame completed, so the next control is immediate again.
    controlled.pan_control(SECOND, -64);
    assert_eq!(second_controls(&controlled).0, -64);
}

/// A player stopped before its turn still takes the control with the frame's
/// mix, not one frame after it is continued.
#[test]
fn a_waiting_control_is_not_stranded_on_a_stopped_player() {
    let mut group = held_ahead_of_second(FadeStep::Idle);
    group.pan_control(SECOND, 127);
    group.pitch_control(SECOND, 256);
    group.volume_control(SECOND, 64);
    assert!(group.stop(SECOND));
    frame(&mut group, None);
    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().tick_suspended);
    assert_eq!(second_controls(&group), (127, 1, 0, 16));
}

/// `restore_full_volume` is a volume control, so it waits like one.
#[test]
fn a_full_volume_restore_for_an_unreached_player_waits_for_the_held_frame() {
    let mut restored = held_ahead_of_second(FadeStep::Volume(32));
    let mut reference = held_ahead_of_second(FadeStep::Volume(32));
    restored.restore_full_volume(SECOND);
    assert!(render_alike(&mut restored, &mut reference));
    assert!(render_alike(&mut restored, &mut reference));
    assert_eq!(second_controls(&restored).3, 64);
    assert!(!render_alike(&mut restored, &mut reference));
}

/// A song started during the hold takes its controls with its start, so no tick
/// of it can sound without them.
#[test]
fn a_control_for_a_song_started_during_a_held_frame_goes_in_with_it() {
    let mut group = held_ahead_of_second(FadeStep::Idle);
    group.start(SECOND, long_hold());
    group.init_immediately(SECOND);
    group.pan_control(SECOND, 127);
    assert_eq!(second_controls(&group).0, 127);
}
