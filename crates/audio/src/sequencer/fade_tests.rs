//! The typed fade steps and the per-player controls `m4aMPlayFadeIn`,
//! `m4aMPlayPanpotControl`, `m4aMPlayVolumeControl` and `m4aMPlayImmInit`
//! give a shared-mixer group (`m4a.c:202`-`:255`, `:692`-`:776`,
//! `:1245`-`:1343`).

use super::super::test_support::{direct_sound, test_song, tied_note};
use super::*;
use crate::mixer::TrackOwner;
use crate::sequence::Event;
use crate::song::Song;
use crate::voice::{channel_volume, pan_terms};

const FIRST: TrackOwner = TrackOwner::new(0);
const SECOND: TrackOwner = TrackOwner::new(1);

/// Note A (sample 30) for 20 ticks, then note B (sample 90) for 100: the
/// sample that sounds names the sequence position. 150 BPM is one tick per
/// frame.
fn two_notes() -> Song {
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        tied_note(60),
        Event::Wait(20),
        Event::EndOfTie { key: Some(60) },
        Event::Voice(1),
        tied_note(64),
        Event::Wait(100),
        Event::Fine,
    ];
    Song::new(vec![direct_sound(30), direct_sound(90)], vec![track], 150)
}

fn held(key: u8) -> Song {
    test_song(
        vec![vec![
            Event::Voice(0),
            Event::Volume(127),
            tied_note(key),
            Event::Wait(96),
            Event::Wait(96),
            Event::Fine,
        ]],
        150,
    )
}

fn frame(group: &mut MultiSequencer, fade: Option<(TrackOwner, FadeStep)>) -> Vec<f32> {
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

fn silent(frame: &[f32]) -> bool {
    frame.iter().all(|&sample| sample == 0.0)
}

#[test]
fn a_suspend_step_stops_the_tracks_but_keeps_their_position() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_notes());
    for _ in 0..5 {
        frame(&mut group, None);
    }
    frame(&mut group, Some((FIRST, FadeStep::Suspend)));
    let status = group.player_status(FIRST).unwrap();
    assert!(status.paused);
    assert!(status.tracks_live, "a stop leaves the track status");
    assert!(!group.players[&FIRST].tracks_ended());
    assert_eq!(group.voice_count(), 0, "TrackStop vacated the voices");
}

#[test]
fn a_finish_step_leaves_no_track_to_carry_on() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, two_notes());
    for _ in 0..5 {
        frame(&mut group, None);
    }
    frame(&mut group, Some((FIRST, FadeStep::Finish)));
    assert!(group.player_status(FIRST).unwrap().paused);
    assert!(group.players[&FIRST].tracks_ended());

    assert!(group.begin_fade_in(FIRST));
    for _ in 0..60 {
        assert!(silent(&frame(&mut group, None)), "nothing is left to play");
    }
    assert!(!group.player_status(FIRST).unwrap().tracks_live);
}

#[test]
fn a_volume_step_of_zero_is_a_volume_and_not_the_terminal_step() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    frame(&mut group, None);
    frame(&mut group, Some((FIRST, FadeStep::Volume(0))));
    frame(&mut group, None);
    assert!(!group.player_status(FIRST).unwrap().paused);
    assert_eq!(volume_of(&group, 60), (0, 0));
}

#[test]
fn an_idle_step_changes_nothing_and_a_bare_zero_is_still_terminal() {
    let mut idle = MultiSequencer::new();
    let mut plain = MultiSequencer::new();
    idle.start(FIRST, held(60));
    plain.start(FIRST, held(60));
    for _ in 0..4 {
        assert_eq!(
            frame(&mut idle, Some((FIRST, FadeStep::Idle))),
            frame(&mut plain, None)
        );
    }
    assert_eq!(FadeStep::from(0), FadeStep::Finish);
    assert_eq!(FadeStep::from(7), FadeStep::Volume(7));
}

/// `MPlayMain` returns on the pause bit before `FadeOutBody` runs
/// (`m4a_1.s:1154`-`:1163`).
#[test]
fn a_paused_player_takes_no_volume_step() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    frame(&mut group, None);
    group.stop(FIRST);
    frame(&mut group, Some((FIRST, FadeStep::Volume(8))));
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 64);
}

#[test]
fn beginning_a_fade_in_clears_the_pause_and_reports_an_unknown_owner() {
    let mut group = MultiSequencer::new();
    assert!(!group.begin_fade_in(FIRST));
    group.start(FIRST, held(60));
    group.stop(FIRST);
    assert!(group.player_status(FIRST).unwrap().paused);
    assert!(group.begin_fade_in(FIRST));
    assert!(!group.player_status(FIRST).unwrap().paused);
}

/// The saved sequence position: the tied note A that the suspend stopped does
/// not come back, and note B starts on the same song tick as it does in a
/// song that never paused.
#[test]
fn a_suspended_song_carries_on_at_its_saved_position() {
    let mut paused = MultiSequencer::new();
    let mut straight = MultiSequencer::new();
    paused.start(FIRST, two_notes());
    straight.start(FIRST, two_notes());
    // Ticks 1..=5 run, then the suspend step lands before tick 6.
    for _ in 0..5 {
        assert_eq!(frame(&mut paused, None), frame(&mut straight, None));
    }
    frame(&mut paused, Some((FIRST, FadeStep::Suspend)));
    for _ in 0..30 {
        assert!(silent(&frame(&mut paused, None)), "a paused song is silent");
    }

    assert!(paused.begin_fade_in(FIRST));
    // The suspend landed after tick 5. Note B starts on tick 21, the tick
    // after A's 20 waits, however many frames the pause held.
    let mut ticks = 5;
    let tick_of_b = loop {
        frame(&mut paused, None);
        ticks += 1;
        if paused
            .mixer
            .voices()
            .iter()
            .any(|voice| voice.midi_key() == 64)
        {
            break ticks;
        }
        assert!(ticks < 60, "note B never sounds");
    };
    assert_eq!(tick_of_b, 21);

    let mut straight_tick = 5;
    while !straight
        .mixer
        .voices()
        .iter()
        .any(|voice| voice.midi_key() == 64)
    {
        frame(&mut straight, None);
        straight_tick += 1;
    }
    assert_eq!(straight_tick, tick_of_b, "the pause cost no song ticks");
}

#[test]
fn panning_changes_only_the_addressed_player() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, held(64));
    frame(&mut group, None);
    let (first, second) = (volume_of(&group, 60), volume_of(&group, 64));
    assert_eq!(first, second, "both start centred");

    group.pan_control(SECOND, -64);
    frame(&mut group, None);
    assert_eq!(
        volume_of(&group, 60),
        first,
        "the other player is untouched"
    );
    // `y = 2 * pan + panX` = -64 on `v = (127 * 64) >> 5`: right
    // `(64 * v) >> 8`, left `(191 * v) >> 8` (`m4a.c:775`-`:789`).
    let v = (127_u32 * 64) >> 5;
    let side = |term: u32| u8::try_from((term * v) >> 8).unwrap();
    let (right, left) = pan_terms(0);
    assert_eq!(
        volume_of(&group, 64),
        (
            channel_volume(side(64), right, 127),
            channel_volume(side(191), left, 127)
        )
    );

    group.pan_control(SECOND, 127);
    frame(&mut group, None);
    assert_eq!(
        volume_of(&group, 64),
        (channel_volume(side(255), right, 127), 0),
        "hard right silences the left channel"
    );
}

#[test]
fn a_pan_reaches_notes_started_after_it() {
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Wait(3),
        tied_note(60),
        Event::Wait(50),
        Event::Fine,
    ];
    let mut group = MultiSequencer::new();
    group.start(FIRST, test_song(vec![track], 150));
    frame(&mut group, None);
    group.pan_control(FIRST, 127);
    for _ in 0..6 {
        frame(&mut group, None);
    }
    assert_eq!(volume_of(&group, 60).1, 0);
}

/// `Clear64byte` zeroes `panX` and `volX` when a song's first tick finds its
/// `START` flag (`m4a_1.s:1214`-`:1230`), so a control written before that
/// tick is lost unless `m4aMPlayImmInit` ran first.
#[test]
fn a_pan_written_before_the_first_tick_survives_only_after_an_immediate_init() {
    let centred = {
        let mut group = MultiSequencer::new();
        group.start(FIRST, held(60));
        frame(&mut group, None);
        volume_of(&group, 60)
    };

    let mut lost = MultiSequencer::new();
    lost.start(FIRST, held(60));
    lost.pan_control(FIRST, 127);
    frame(&mut lost, None);
    assert_eq!(
        volume_of(&lost, 60),
        centred,
        "the first tick cleared the pan"
    );

    let mut kept = MultiSequencer::new();
    kept.start(FIRST, held(60));
    kept.init_immediately(FIRST);
    kept.pan_control(FIRST, 127);
    frame(&mut kept, None);
    assert_eq!(volume_of(&kept, 60).1, 0);
}

#[test]
fn an_immediate_init_ends_the_start_guard_and_ignores_a_running_song() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    assert!(group.player_status(FIRST).unwrap().start_pending);
    group.init_immediately(FIRST);
    assert!(!group.player_status(FIRST).unwrap().start_pending);

    // A running song keeps its pan: there is no `START` track to clear.
    group.start(SECOND, held(64));
    frame(&mut group, None);
    group.pan_control(SECOND, 127);
    group.init_immediately(SECOND);
    frame(&mut group, None);
    assert_eq!(volume_of(&group, 64).1, 0);
}

#[test]
fn a_volume_control_sets_volx_to_a_quarter_of_its_argument() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.init_immediately(FIRST);
    group.volume_control(FIRST, 0);
    frame(&mut group, None);
    assert_eq!(volume_of(&group, 60), (0, 0));
    group.volume_control(FIRST, 130);
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 32);
    group.volume_control(SECOND, 130);
}

/// Upstream's control runs between whole `MPlayMain` passes, so a pan written
/// while a tick is suspended must reach both notes of that tick alike.
#[test]
fn a_pan_control_during_a_suspended_tick_reaches_both_notes_of_the_tick() {
    let mut track = vec![Event::Voice(0), Event::Volume(127), tied_note(60)];
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        super::super::TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([tied_note(64), Event::Wait(48), Event::Fine]);
    let mut group = MultiSequencer::new();
    group.start(FIRST, test_song(vec![track], 150));
    frame(&mut group, None);
    assert!(
        group.players[&FIRST].suspended_tick.is_some(),
        "tick yielded"
    );
    group.pan_control(FIRST, 127);
    frame(&mut group, None);
    assert!(
        group.players[&FIRST].suspended_tick.is_none(),
        "tick completed"
    );
    frame(&mut group, None);
    frame(&mut group, None);
    assert_eq!(
        volume_of(&group, 60),
        volume_of(&group, 64),
        "both notes of one tick share the pan control"
    );
}

/// Upstream's `START` branch stores `volX = 0x40` (`m4a_1.s:1214`-`:1225`),
/// so a volume control written before the first tick, without
/// `m4aMPlayImmInit`, is lost just like a pan.
#[test]
fn a_volume_written_before_the_first_tick_is_lost_without_an_immediate_init() {
    let full = {
        let mut group = MultiSequencer::new();
        group.start(FIRST, held(60));
        frame(&mut group, None);
        volume_of(&group, 60)
    };
    let mut lost = MultiSequencer::new();
    lost.start(FIRST, held(60));
    lost.volume_control(FIRST, 0);
    frame(&mut lost, None);
    assert_eq!(lost.players[&FIRST].tracks[0].vol_x, 64);
    assert_eq!(volume_of(&lost, 60), full, "the first tick reset volX");
}

/// The fade step a standalone player's restart hands its new sequencer has no
/// upstream case (upstream never restarts a song), and survives the first
/// tick; only a volume control is lost to the `START` branch.
#[test]
fn a_fade_step_before_the_first_tick_survives_it() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    frame(&mut group, Some((FIRST, FadeStep::Volume(32))));
    assert_eq!(group.players[&FIRST].tracks[0].vol_x, 32);
    let mut plain = MultiSequencer::new();
    plain.start(FIRST, held(60));
    frame(&mut plain, None);
    assert!(volume_of(&group, 60).0 < volume_of(&plain, 60).0);
}
