//! Admission status and per-player fade steps of the shared-mixer group.

use super::super::test_support::{test_song, tied_note};
use super::super::{Sequencer, TRACK_COMMANDS_PER_TICK};
use super::*;
use crate::mixer::TrackOwner;
use crate::sequence::Event;

const FIRST: TrackOwner = TrackOwner::new(0);
const SECOND: TrackOwner = TrackOwner::new(1);
const FADE_STEPS: [Option<u8>; 6] = [None, Some(64), Some(60), Some(32), Some(8), Some(0)];

fn holding_note(key: u8) -> Vec<Event> {
    vec![
        Event::Voice(0),
        Event::Volume(127),
        tied_note(key),
        Event::Wait(96),
        Event::Wait(96),
        Event::Wait(96),
        Event::Fine,
    ]
}

fn held(key: u8) -> Song {
    test_song(vec![holding_note(key)], 150)
}

/// A first tick that yields part-way: more commands than one tick may run.
fn yielding(key: u8) -> Song {
    let mut track = vec![Event::Voice(0), Event::Volume(127), tied_note(key)];
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([Event::Wait(48), Event::Fine]);
    test_song(vec![track], 150)
}

fn frame(group: &mut MultiSequencer, fade: Option<(TrackOwner, u8)>) -> Vec<f32> {
    let mut out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    group.render_frame_with_fade(&mut out, fade);
    out
}

fn volume_of(group: &MultiSequencer, key: u8) -> (u8, u8) {
    group
        .mixer
        .voices()
        .iter()
        .find(|voice| voice.midi_key() == key)
        .map(|voice| voice.base_volume())
        .expect("the key is sounding")
}

#[test]
fn a_lone_owner_fades_exactly_as_a_single_sequencer_does() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    let mut alone = Sequencer::new(held(60));
    let mut alone_out = vec![0.0; Sequencer::FRAME_SAMPLES];
    for step in FADE_STEPS {
        let grouped = frame(&mut group, step.map(|vol| (FIRST, vol)));
        alone.render_frame_with_fade(&mut alone_out, step);
        assert_eq!(grouped, alone_out, "fade step {step:?}");
    }
    assert!(group.player_status(FIRST).unwrap().paused);
}

#[test]
fn a_fade_step_attenuates_only_its_own_player() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, held(64));
    frame(&mut group, None);
    let (first_before, second_before) = (volume_of(&group, 60), volume_of(&group, 64));
    frame(&mut group, Some((SECOND, 16)));
    frame(&mut group, None);
    assert_eq!(volume_of(&group, 60), first_before);
    assert!(volume_of(&group, 64) < second_before);
}

#[test]
fn a_terminal_fade_step_stops_only_its_own_player() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, held(64));
    frame(&mut group, None);
    frame(&mut group, Some((SECOND, 0)));
    assert!(group.player_status(SECOND).unwrap().paused);
    assert!(!group.player_status(FIRST).unwrap().paused);
    assert!(group.is_playing(FIRST));
    assert!(!group.is_playing(SECOND));
}

#[test]
fn a_fade_step_for_an_owner_without_a_song_is_ignored() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    let mut twin = MultiSequencer::new();
    twin.start(FIRST, held(60));
    assert_eq!(frame(&mut group, Some((SECOND, 0))), frame(&mut twin, None));
}

/// The later player's tick yields, so the whole group holds its mix; a step
/// for the earlier player, which already ran, waits for the committed frame
/// instead of changing a tick that was already paid for.
#[test]
fn a_step_for_a_player_that_already_ran_waits_for_the_group_to_commit() {
    let mut group = MultiSequencer::new();
    let mut twin = MultiSequencer::new();
    for side in [&mut group, &mut twin] {
        side.start(FIRST, held(60));
        side.start(SECOND, yielding(64));
    }
    assert_eq!(frame(&mut group, None), frame(&mut twin, None));
    assert!(group.players[&SECOND].suspended_tick.is_some());

    let committed = frame(&mut group, Some((FIRST, 0)));
    assert_eq!(committed, frame(&mut twin, None), "the first mix is whole");
    assert!(
        group.player_status(FIRST).unwrap().paused,
        "the terminal step lands after the mix"
    );
}

#[test]
fn a_step_for_a_suspended_player_waits_and_the_latest_wins() {
    let mut track = vec![Event::Voice(0), Event::Volume(127), tied_note(60)];
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        3 * TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([Event::Wait(48), Event::Fine]);
    let song = test_song(vec![track], 150);
    let mut group = MultiSequencer::new();
    let mut control = MultiSequencer::new();
    for side in [&mut group, &mut control] {
        side.start(FIRST, song.clone());
    }
    frame(&mut group, None);
    frame(&mut control, None);
    assert!(group.players[&FIRST].suspended_tick.is_some());

    for step in [16, 32] {
        frame(&mut group, Some((FIRST, step)));
        frame(&mut control, None);
        assert!(group.players[&FIRST].suspended_tick.is_some());
        assert_eq!(
            group.players[&FIRST].tracks[0].vol_x, 64,
            "step {step} waits"
        );
    }

    assert_eq!(
        frame(&mut group, None),
        frame(&mut control, None),
        "the completed tick's first mix is unfaded"
    );
    assert!(group.players[&FIRST].suspended_tick.is_none());
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 32, "the latest wins");

    frame(&mut group, None);
    frame(&mut control, None);
    assert_eq!(volume_of(&control, 60), (126, 124));
    assert_eq!(volume_of(&group, 60), (62, 62));
    assert!(volume_of(&group, 60) < (127, 127));
}

/// A terminal step handed to a player started during a held frame waits for
/// that player's first turn; it must not apply when the held frame commits.
#[test]
fn a_fade_for_an_owner_started_in_a_held_frame_waits_for_its_first_turn() {
    let mut group = MultiSequencer::new();
    group.start(SECOND, yielding(64));
    frame(&mut group, None);
    assert!(group.players[&SECOND].suspended_tick.is_some());

    group.start(FIRST, held(60));
    frame(&mut group, Some((FIRST, 0)));
    assert!(group.players[&SECOND].suspended_tick.is_none());
    let status = group.player_status(FIRST).unwrap();
    assert!(
        !status.paused && status.first_tick_pending,
        "the terminal step applied before the new player's first turn: {status:?}"
    );

    frame(&mut group, None);
    assert!(group.player_status(FIRST).unwrap().paused);
}

#[test]
fn restoring_full_volume_cancels_a_fade_but_not_a_pause() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, held(64));
    frame(&mut group, None);
    let full = volume_of(&group, 60);
    frame(&mut group, Some((FIRST, 16)));
    frame(&mut group, None);
    assert!(volume_of(&group, 60) < full);
    group.restore_full_volume(FIRST);
    frame(&mut group, None);
    assert_eq!(volume_of(&group, 60), full);

    frame(&mut group, Some((SECOND, 0)));
    group.restore_full_volume(SECOND);
    assert!(group.player_status(SECOND).unwrap().paused);
}

#[test]
fn an_owner_without_a_song_has_no_status() {
    assert_eq!(MultiSequencer::new().player_status(FIRST), None);
}

#[test]
fn status_carries_the_header_priority_not_a_track_command() {
    let mut group = MultiSequencer::new();
    let song = held(60).with_priority(77);
    group.start(FIRST, song);
    assert_eq!(group.player_status(FIRST).unwrap().priority, 77);
}

#[test]
fn a_started_song_is_pending_until_its_first_tick_begins() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, test_song(vec![holding_note(60)], 0));
    let status = group.player_status(FIRST).unwrap();
    assert!(status.start_pending && !status.tracks_live && status.is_running());
    frame(&mut group, None);
    assert!(
        group.player_status(FIRST).unwrap().start_pending,
        "a zero tempo never begins the first tick"
    );
}

/// `MPlayStart` zeroes the status word the queries read, while admission
/// still protects the song (`m4a.c:629`, `:646`).
#[test]
fn a_pending_song_is_protected_but_reads_no_track_bit() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    let status = group.player_status(FIRST).unwrap();
    assert!(status.is_running() && !status.reads_track_bit() && !status.reads_as_playing());
    frame(&mut group, None);
    let status = group.player_status(FIRST).unwrap();
    assert!(status.reads_track_bit() && status.reads_as_playing());
    assert!(group.stop(FIRST));
    let status = group.player_status(FIRST).unwrap();
    assert!(status.reads_track_bit() && !status.reads_as_playing());
}

#[test]
fn a_suspended_first_tick_reads_the_track_bit() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, yielding(60));
    assert!(!group.player_status(FIRST).unwrap().reads_track_bit());
    frame(&mut group, None);
    assert!(group.player_status(FIRST).unwrap().reads_as_playing());
}

/// The mask upstream commits after a tick holds the tracks that existed when
/// the tick began, so the `Fine` tick still reads as running.
#[test]
fn the_track_status_clears_one_tick_after_the_last_track_ends() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, test_song(vec![vec![Event::Fine]], 150));
    frame(&mut group, None);
    let status = group.player_status(FIRST).unwrap();
    assert!(!status.start_pending && status.tracks_live && status.is_running());
    assert!(!group.is_playing(FIRST), "every track already ended");
    frame(&mut group, None);
    let status = group.player_status(FIRST).unwrap();
    assert!(!status.tracks_live && !status.is_running());
}

#[test]
fn a_yielded_tick_commits_no_status_until_it_completes() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, yielding(60));
    frame(&mut group, None);
    let status = group.player_status(FIRST).unwrap();
    assert!(!status.start_pending && !status.tracks_live);
    assert!(
        status.tick_suspended && status.is_running(),
        "mid-tick is running"
    );
    frame(&mut group, None);
    assert!(group.player_status(FIRST).unwrap().tracks_live);
}

#[test]
fn stopping_pauses_the_status_and_keeps_a_pending_start_protected() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, test_song(vec![holding_note(60)], 0));
    assert!(group.stop(FIRST));
    let status = group.player_status(FIRST).unwrap();
    assert!(status.paused && status.start_pending && !status.is_running());
}

/// A stop leaves the status mask as it was, while an ordinary fade's terminal
/// step overwrites it with the bare pause bit (`m4a.c:668`..`:688`, `:740`).
#[test]
fn a_terminal_fade_clears_the_status_a_stop_keeps() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, held(64));
    frame(&mut group, None);
    assert!(group.stop(FIRST));
    frame(&mut group, Some((SECOND, 0)));
    let stopped = group.player_status(FIRST).unwrap();
    let faded = group.player_status(SECOND).unwrap();
    assert!(stopped.paused && stopped.tracks_live);
    assert!(faded.paused && !faded.tracks_live && !faded.start_pending);
}

fn paced_notes() -> Song {
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    for step in 0..8 {
        track.push(Event::Note {
            key: 60 + step,
            velocity: 127,
            gate: 1,
        });
        track.push(Event::Wait(4));
    }
    track.push(Event::Fine);
    test_song(vec![track], 150)
}

/// `m4aMPlayContinue` clears only the pause bit (`m4a.c:48`..`:55`): the
/// tracks, tempo accumulator and waits stay where `TrackStop` left them.
#[test]
fn resume_continues_from_the_saved_position() {
    let mut group = MultiSequencer::new();
    let mut twin = MultiSequencer::new();
    group.start(FIRST, paced_notes());
    twin.start(FIRST, paced_notes());
    for _ in 0..7 {
        frame(&mut group, None);
        frame(&mut twin, None);
    }
    assert!(group.stop(FIRST));
    for _ in 0..40 {
        frame(&mut group, None);
    }
    assert_eq!(
        group.voice_count(),
        0,
        "the stop vacated the player's voices"
    );
    assert!(group.resume(FIRST));
    assert!(!group.player_status(FIRST).unwrap().paused);
    assert_eq!(group.players[&FIRST].tracks, twin.players[&FIRST].tracks);
    assert_eq!(group.players[&FIRST].tempo_c, twin.players[&FIRST].tempo_c);
    for _ in 0..30 {
        frame(&mut group, None);
        frame(&mut twin, None);
        assert_eq!(group.players[&FIRST].tracks, twin.players[&FIRST].tracks);
    }
    assert!(group.players[&FIRST].tracks_ended());
}

#[test]
fn resume_leaves_an_absent_owner_vacant() {
    let mut group = MultiSequencer::new();
    assert!(!group.resume(FIRST));
    assert!(group.player_status(FIRST).is_none());
}

#[test]
fn resume_is_idempotent_on_a_running_player() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, paced_notes());
    frame(&mut group, None);
    let before = group.players[&FIRST].tracks.clone();
    assert!(group.resume(FIRST));
    assert_eq!(group.players[&FIRST].tracks, before);
    assert!(!group.player_status(FIRST).unwrap().paused);
}

#[test]
fn resume_does_not_restart_a_finished_song() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, test_song(vec![vec![Event::Fine]], 150));
    frame(&mut group, None);
    assert!(group.players[&FIRST].tracks_ended());
    assert!(group.stop(FIRST));
    assert!(group.resume(FIRST));
    for _ in 0..4 {
        frame(&mut group, None);
    }
    assert!(group.players[&FIRST].tracks_ended());
    assert!(!group.is_playing(FIRST));
}

/// The terminal fade step zeroes every track's flags (`m4a.c:724`..`:742`),
/// so a later continue finds no live track and plays nothing.
#[test]
fn resume_does_not_revive_the_tracks_a_terminal_fade_ended() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    frame(&mut group, None);
    frame(&mut group, Some((FIRST, 0)));
    assert!(group.resume(FIRST));
    for _ in 0..4 {
        frame(&mut group, None);
    }
    assert_eq!(group.voice_count(), 0);
    assert!(!group.is_playing(FIRST));
}

/// A track that waits `wait` ticks, then holds `key` at track priority
/// `priority`.
fn prioritised(priority: u8, wait: u8, key: u8) -> Song {
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Priority(priority),
    ];
    if wait > 0 {
        track.push(Event::Wait(wait));
    }
    track.extend([
        tied_note(key),
        Event::Wait(96),
        Event::Wait(96),
        Event::Fine,
    ]);
    test_song(vec![track], 150)
}

fn sounding_keys(group: &MultiSequencer) -> Vec<u8> {
    group.mixer.voices().iter().map(|v| v.midi_key()).collect()
}

/// `FadeOutBody` runs inside each player's own `MPlayMain`, after the players
/// ahead of it (`m4a_1.s:1140`..`:1144`, `:1163`). The earlier player's
/// low-priority note therefore meets the later player's held voice and is
/// refused before that player's terminal step stops it.
#[test]
fn a_terminal_step_frees_its_voices_only_at_its_own_turn() {
    let mut group = MultiSequencer::with_config(crate::DEFAULT_MASTER_VOLUME, 1, 0);
    group.start(FIRST, prioritised(1, 1, 60));
    group.start(SECOND, prioritised(20, 0, 64));
    frame(&mut group, None);
    assert_eq!(sounding_keys(&group), [64]);

    frame(&mut group, Some((SECOND, 0)));
    assert!(group.player_status(SECOND).unwrap().paused);
    assert_eq!(
        sounding_keys(&group),
        [] as [u8; 0],
        "the earlier player's note met the occupied voice"
    );
}

/// An earlier player's yielded tick holds the frame before the faded player
/// runs. Upstream's tick never yields, so the step lands after that tick
/// completes, at the faded player's turn in the resumed frame.
#[test]
fn a_terminal_step_waits_behind_an_earlier_players_yielded_tick() {
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Priority(1),
        Event::Wait(1),
    ];
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([tied_note(60), Event::Wait(96), Event::Fine]);
    let mut group = MultiSequencer::with_config(crate::DEFAULT_MASTER_VOLUME, 1, 0);
    group.start(FIRST, test_song(vec![track], 150));
    group.start(SECOND, prioritised(20, 0, 64));
    frame(&mut group, None);
    assert_eq!(sounding_keys(&group), [64]);

    frame(&mut group, Some((SECOND, 0)));
    assert!(group.players[&FIRST].suspended_tick.is_some());
    assert!(
        !group.player_status(SECOND).unwrap().paused,
        "the faded player has not had its turn"
    );
    assert_eq!(sounding_keys(&group), [64]);

    frame(&mut group, None);
    assert!(group.player_status(SECOND).unwrap().paused);
    assert_eq!(sounding_keys(&group), [] as [u8; 0]);
}

/// A stopped player's `MPlayMain` returns on the pause bit before
/// `FadeOutBody` (`m4a_1.s:1154`..`:1157`, `:1163`), so a fade step that
/// reaches it changes nothing: the status the stop kept stays, including the
/// track bit of a tick the stop caught mid-way.
#[test]
fn a_terminal_step_after_a_stop_keeps_the_stopped_status() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, yielding(64));
    frame(&mut group, None);
    assert!(group.players[&SECOND].suspended_tick.is_some());
    assert!(group.stop(FIRST));
    assert!(group.stop(SECOND));
    let before = (
        group.player_status(FIRST).unwrap(),
        group.player_status(SECOND).unwrap(),
    );
    assert!(before.0.tracks_live && before.1.reads_track_bit());

    frame(&mut group, Some((FIRST, 0)));
    frame(&mut group, Some((SECOND, 0)));
    assert_eq!(group.player_status(FIRST).unwrap(), before.0);
    assert_eq!(group.player_status(SECOND).unwrap(), before.1);
}

/// A terminal step that waits on a suspended tick is not lost to a stop that
/// lands before the tick commits: upstream leaves a fade armed while the
/// player is paused (`m4a_1.s:1154`..`:1163`), so it ends the song once the
/// player continues.
#[test]
fn a_waiting_terminal_step_survives_a_stop_and_applies_after_resume() {
    let mut track = vec![Event::Voice(0), Event::Volume(127), tied_note(64)];
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        2 * TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([Event::Wait(48), Event::Fine]);
    let mut group = MultiSequencer::new();
    group.start(FIRST, test_song(vec![track], 150));
    frame(&mut group, None);
    frame(&mut group, Some((FIRST, 0)));
    assert!(group.players[&FIRST].suspended_tick.is_some());
    assert!(group.stop(FIRST));
    for _ in 0..4 {
        frame(&mut group, None);
    }
    assert!(group.player_status(FIRST).unwrap().reads_track_bit());

    assert!(group.resume(FIRST));
    for _ in 0..4 {
        frame(&mut group, None);
    }
    let status = group.player_status(FIRST).unwrap();
    assert!(status.paused && !status.reads_track_bit());
    assert!(!group.is_playing(FIRST));
}

/// Replacing a player that already ran the held frame must not run the
/// replacement inside that frame: the frame resumes at the suspended player
/// and the replacement takes its first turn in the next frame.
#[test]
fn replacing_a_player_that_already_ran_waits_for_the_held_frame() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, yielding(64));
    frame(&mut group, None);
    assert!(group.players[&SECOND].suspended_tick.is_some());

    group.start(FIRST, held(72));
    frame(&mut group, None);
    assert!(group.players[&SECOND].suspended_tick.is_none());
    assert!(
        group.player_status(FIRST).unwrap().first_tick_pending,
        "the replacement ran inside the held frame"
    );

    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().first_tick_pending);
    assert!(sounding_keys(&group).contains(&72));
}

/// A player started on a previously absent, earlier-ranked owner while a
/// later player's tick is suspended does not take voices ahead of that tick:
/// the suspended player's note meets the lone voice free, and the newcomer's
/// higher-priority note only takes it in the next frame.
#[test]
fn a_new_earlier_owner_started_in_a_held_frame_waits_for_the_frame() {
    let mut late_track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Priority(1),
        Event::Wait(1),
    ];
    late_track.extend(std::iter::repeat_n(
        Event::Pan(0),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    late_track.extend([tied_note(64), Event::Wait(96), Event::Fine]);
    let mut group = MultiSequencer::with_config(crate::DEFAULT_MASTER_VOLUME, 1, 0);
    group.start(SECOND, test_song(vec![late_track], 150));
    frame(&mut group, None);
    frame(&mut group, None);
    assert!(group.players[&SECOND].suspended_tick.is_some());
    assert!(group.player_status(FIRST).is_none());

    group.start(FIRST, prioritised(20, 0, 60));
    frame(&mut group, None);
    assert!(group.players[&SECOND].suspended_tick.is_none());
    assert!(group.player_status(FIRST).unwrap().first_tick_pending);
    assert_eq!(sounding_keys(&group), [64], "the newcomer ran early");

    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().first_tick_pending);
    assert_eq!(sounding_keys(&group), [60]);
}

/// Replacing the player whose tick holds the frame does not let the
/// replacement tick inside that frame either: the frame commits without it.
#[test]
fn replacing_the_suspended_player_waits_for_the_held_frame() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, yielding(60));
    frame(&mut group, None);
    assert!(group.players[&FIRST].suspended_tick.is_some());

    group.start(FIRST, held(72));
    frame(&mut group, None);
    assert!(
        group.player_status(FIRST).unwrap().first_tick_pending,
        "the replacement ran inside the held frame"
    );

    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().first_tick_pending);
    assert!(sounding_keys(&group).contains(&72));
}

/// Stopping the suspended player and then starting a replacement must wait
/// for the held frame exactly as a direct replacement does.
#[test]
fn a_replacement_after_stopping_the_suspended_player_waits_for_the_held_frame() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, yielding(60));
    frame(&mut group, None);
    assert!(group.players[&FIRST].suspended_tick.is_some());

    group.stop(FIRST);
    group.start(FIRST, held(72));
    frame(&mut group, None);
    assert!(
        group.player_status(FIRST).unwrap().first_tick_pending,
        "the replacement ran inside the held frame"
    );

    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().first_tick_pending);
    assert!(sounding_keys(&group).contains(&72));
}

/// A stopped holder no longer holds the mix, but its frame is still open: a
/// different owner started now takes its first turn in the next frame, and the
/// frame's remaining players still run and commit.
#[test]
fn a_new_owner_after_stopping_the_suspended_player_waits_for_the_held_frame() {
    let mut group = MultiSequencer::new();
    group.start(SECOND, yielding(64));
    group.start(TrackOwner::new(2), held(67));
    frame(&mut group, None);
    assert!(group.players[&SECOND].suspended_tick.is_some());
    assert!(
        group
            .player_status(TrackOwner::new(2))
            .unwrap()
            .first_tick_pending
    );

    group.stop(SECOND);
    group.start(FIRST, held(60));
    frame(&mut group, None);
    assert!(
        group.player_status(FIRST).unwrap().first_tick_pending,
        "the new owner ran inside the held frame"
    );
    assert!(
        !group
            .player_status(TrackOwner::new(2))
            .unwrap()
            .first_tick_pending,
        "the held frame's later player completed its turn"
    );
    assert_eq!(sounding_keys(&group), [67]);

    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().first_tick_pending);
    assert!(sounding_keys(&group).contains(&60));
}
