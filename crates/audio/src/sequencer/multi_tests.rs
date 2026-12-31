//! Independent songs advance into one shared mixer and render one frame.
//!
//! Every contention scenario compares the multi-player render with a single
//! [`Sequencer`] playing both songs as the two tracks of one song. Within one
//! player upstream already shares voices, CGB slots, reverb and clocks across
//! tracks, so the two renders must be sample-for-sample identical when the
//! first player's track orders before the second's (`m4a_1.s:20-62`,
//! `:1628-1713`).

use std::sync::Arc;

use super::super::test_support::tied_note;
use super::super::{Sequencer, TRACK_COMMANDS_PER_TICK};
use super::*;
use crate::cgb_envelope::CgbAdsr;
use crate::cgb_voice::CgbVoice;
use crate::envelope::Adsr;
use crate::mixer::TrackOwner;
use crate::sample::WaveData;
use crate::sequence::Event;
use crate::song::{Instrument, SquareTone, ToneData};
use crate::DEFAULT_MASTER_VOLUME;

const FIRST: TrackOwner = TrackOwner::new(0);
const SECOND: TrackOwner = TrackOwner::new(1);

/// Voice bank slots every fixture song shares.
const QUIET_PCM: u8 = 0;
const LOUD_PCM: u8 = 1;
const SQUARE_ONE: u8 = 2;
const SQUARE_TWO: u8 = 3;

const FIRST_KEY: u8 = 60;
const SECOND_KEY: u8 = 64;
const THIRD_KEY: u8 = 72;
const HIGH_PRIORITY: u8 = 30;
const HOLD_TICKS: usize = 3;

fn constant_pcm(sample: i8) -> Instrument {
    Instrument::DirectSound(ToneData::new(
        Arc::new(WaveData::looping(1 << 20, 0, vec![sample; 16])),
        Adsr::flat(),
    ))
}

fn square() -> SquareTone {
    SquareTone {
        duty: 2,
        sweep: 0,
        adsr: CgbAdsr::flat(),
        fixed_rate: false,
        length: 0,
    }
}

fn bank() -> Vec<Instrument> {
    vec![
        constant_pcm(6),
        constant_pcm(20),
        Instrument::CgbSquare1(square()),
        Instrument::CgbSquare2(square()),
    ]
}

/// A track that starts every `(voice, key)` pair on its first tick and holds
/// them tied until the song is dropped.
fn holding(priority: u8, notes: &[(u8, u8)]) -> Vec<Event> {
    let mut track = vec![Event::Volume(127), Event::Priority(priority)];
    for &(voice, key) in notes {
        track.push(Event::Voice(voice));
        track.push(tied_note(key));
    }
    track.extend(std::iter::repeat_n(Event::Wait(96), HOLD_TICKS));
    track.push(Event::Fine);
    track
}

/// A track whose notes end on their own after `gate` ticks and whose track
/// then finishes.
fn gated(voice: u8, key: u8, gate: u8) -> Vec<Event> {
    vec![
        Event::Voice(voice),
        Event::Volume(127),
        Event::Note {
            key,
            velocity: 127,
            gate,
        },
        Event::Wait(gate),
        Event::Fine,
    ]
}

fn song(track: Vec<Event>) -> Song {
    Song::new(bank(), vec![track], 150)
}

struct Pair {
    group: MultiSequencer,
    merged: Sequencer,
}

impl Pair {
    fn new(max_voices: usize, reverb: u8, first: Vec<Event>, second: Vec<Event>) -> Self {
        let mut group = MultiSequencer::with_config(DEFAULT_MASTER_VOLUME, max_voices, reverb);
        group.start(FIRST, song(first.clone()));
        group.start(SECOND, song(second.clone()));
        let merged = Sequencer::with_resolved_reverb(
            Song::new(bank(), vec![first, second], 150),
            DEFAULT_MASTER_VOLUME,
            max_voices,
            reverb,
        );
        Self { group, merged }
    }

    /// Renders one frame of both, asserting they match, and returns it.
    fn render_one_matching(&mut self) -> Vec<f32> {
        let mut group_out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
        let mut merged_out = vec![0.0; Sequencer::FRAME_SAMPLES];
        self.group.render_frame(&mut group_out);
        self.merged.render_frame(&mut merged_out);
        assert_eq!(group_out, merged_out, "the group diverged from one song");
        group_out
    }

    /// Renders `frames` frames of both, asserting equality at every frame.
    fn render_matching(&mut self, frames: usize) -> Vec<Vec<f32>> {
        (0..frames).map(|_| self.render_one_matching()).collect()
    }
}

fn direct_sound_keys(group: &MultiSequencer) -> Vec<u8> {
    let mut keys: Vec<u8> = group.mixer.voices().iter().map(|v| v.midi_key()).collect();
    keys.sort_unstable();
    keys
}

fn cgb_key(group: &MultiSequencer, slot: usize) -> Option<u8> {
    group.mixer.cgb_voices()[slot]
        .as_ref()
        .map(CgbVoice::midi_key)
}

fn render(group: &mut MultiSequencer, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    for _ in 0..frames {
        group.render_frame(&mut out);
    }
    out
}

fn render_alone(seq: &mut Sequencer, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    for _ in 0..frames {
        seq.render_frame(&mut out);
    }
    out
}

// --- Colliding track indices ----------------------------------------------

#[test]
fn two_songs_with_the_same_local_track_index_both_sound_and_sum() {
    let first = holding(0, &[(QUIET_PCM, FIRST_KEY)]);
    let second = holding(0, &[(LOUD_PCM, SECOND_KEY)]);
    let mut pair = Pair::new(crate::DEFAULT_MAX_VOICES, 0, first.clone(), second.clone());
    let frames = pair.render_matching(HOLD_TICKS);

    assert_eq!(direct_sound_keys(&pair.group), [FIRST_KEY, SECOND_KEY]);
    assert!(
        pair.group
            .mixer
            .voices()
            .iter()
            .all(|v| v.track() == Some(0)),
        "both voices carry local track index zero"
    );

    // Without contention or clipping the shared mix is the sum of each song
    // rendered alone.
    let mut alone_first = Sequencer::new(song(first));
    let mut alone_second = Sequencer::new(song(second));
    let mut buffer = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut expected_was_audible = false;
    for expected in frames {
        let mut sum = vec![0.0_f32; Sequencer::FRAME_SAMPLES];
        alone_first.render_frame(&mut buffer);
        sum.iter_mut().zip(&buffer).for_each(|(s, b)| *s += b);
        alone_second.render_frame(&mut buffer);
        sum.iter_mut().zip(&buffer).for_each(|(s, b)| *s += b);
        expected_was_audible |= sum.iter().any(|&s| s != 0.0);
        assert_eq!(expected, sum);
    }
    assert!(expected_was_audible, "the sum is not silence");
}

// --- One DirectSound voice limit ------------------------------------------

#[test]
fn the_direct_sound_voice_limit_is_common_to_both_players() {
    let first = holding(0, &[(QUIET_PCM, FIRST_KEY), (QUIET_PCM, 62)]);
    let second = holding(0, &[(LOUD_PCM, SECOND_KEY)]);
    let mut pair = Pair::new(2, 0, first, second);
    pair.render_matching(HOLD_TICKS);

    assert_eq!(
        pair.group.voice_count(),
        2,
        "the cap is shared, not doubled"
    );
    assert_eq!(
        direct_sound_keys(&pair.group),
        [FIRST_KEY, 62],
        "an equal-priority note of the later player does not displace the earlier"
    );
}

#[test]
fn a_higher_priority_note_of_the_other_player_takes_a_full_pools_voice() {
    let first = holding(0, &[(QUIET_PCM, FIRST_KEY), (QUIET_PCM, 62)]);
    let second = holding(HIGH_PRIORITY, &[(LOUD_PCM, SECOND_KEY)]);
    let mut pair = Pair::new(2, 0, first, second);
    pair.render_matching(HOLD_TICKS);

    assert_eq!(pair.group.voice_count(), 2);
    let keys = direct_sound_keys(&pair.group);
    assert!(
        keys.contains(&SECOND_KEY),
        "the interrupter sounds: {keys:?}"
    );
}

#[test]
fn a_lower_priority_note_of_the_other_player_cannot_interrupt() {
    let first = holding(HIGH_PRIORITY, &[(QUIET_PCM, FIRST_KEY)]);
    let second = holding(0, &[(LOUD_PCM, SECOND_KEY)]);
    let mut pair = Pair::new(1, 0, first, second);
    pair.render_matching(HOLD_TICKS);

    assert_eq!(direct_sound_keys(&pair.group), [FIRST_KEY]);
}

// --- CGB slot contention --------------------------------------------------

#[test]
fn both_players_contend_for_one_cgb_hardware_slot() {
    let first = holding(0, &[(SQUARE_ONE, FIRST_KEY)]);
    let second = holding(0, &[(SQUARE_ONE, THIRD_KEY)]);
    let mut pair = Pair::new(5, 0, first, second);
    pair.render_matching(HOLD_TICKS);

    assert_eq!(
        cgb_key(&pair.group, 0),
        Some(FIRST_KEY),
        "equal priority keeps the earlier player's note in the slot"
    );
}

#[test]
fn a_higher_priority_cgb_note_interrupts_the_other_players_note() {
    let first = holding(0, &[(SQUARE_ONE, FIRST_KEY)]);
    let second = holding(HIGH_PRIORITY, &[(SQUARE_ONE, THIRD_KEY)]);
    let mut pair = Pair::new(5, 0, first, second);
    pair.render_matching(HOLD_TICKS);

    assert_eq!(cgb_key(&pair.group, 0), Some(THIRD_KEY));
}

#[test]
fn players_on_different_cgb_channels_do_not_contend() {
    let first = holding(0, &[(SQUARE_ONE, FIRST_KEY)]);
    let second = holding(0, &[(SQUARE_TWO, THIRD_KEY)]);
    let mut pair = Pair::new(5, 0, first, second);
    pair.render_matching(HOLD_TICKS);

    assert_eq!(cgb_key(&pair.group, 0), Some(FIRST_KEY));
    assert_eq!(cgb_key(&pair.group, 1), Some(THIRD_KEY));
}

// --- One reverb ring ------------------------------------------------------

#[test]
fn both_players_feed_and_hear_one_reverb_tail() {
    const REVERB: u8 = 100;
    const FRAMES: usize = 40;
    let mut pair = Pair::new(
        5,
        REVERB,
        gated(QUIET_PCM, FIRST_KEY, 2),
        gated(LOUD_PCM, SECOND_KEY, 2),
    );
    let mut voices_gone_at = None;
    let mut tail_heard_at = None;
    for frame in 0..FRAMES {
        let out = pair.render_one_matching();
        let sounding = pair.group.voice_count() != 0;
        if voices_gone_at.is_none() && !sounding && frame > 0 {
            voices_gone_at = Some(frame);
        }
        if voices_gone_at.is_some_and(|gone| frame > gone)
            && tail_heard_at.is_none()
            && out.iter().any(|&s| s != 0.0)
        {
            tail_heard_at = Some(frame);
        }
    }
    assert!(
        tail_heard_at.is_some(),
        "the one ring still sounds after every voice is gone"
    );
    assert!(pair.group.is_finished(), "tail drained by the end");
}

#[test]
fn the_reverb_override_of_a_started_song_sets_the_shared_level() {
    let mut group = MultiSequencer::with_config(DEFAULT_MASTER_VOLUME, 5, 0);
    group.start(FIRST, song(gated(QUIET_PCM, FIRST_KEY, 2)).with_reverb(90));
    let mut out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    let mut tail = false;
    for _ in 0..30 {
        group.render_frame(&mut out);
        tail |= group.voice_count() == 0 && out.iter().any(|&s| s != 0.0);
    }
    assert!(tail, "the song's SET reverb reaches the shared mixer");
}

// --- Stopping one player --------------------------------------------------

#[test]
fn stopping_one_player_leaves_the_other_playing_unchanged() {
    let first = holding(0, &[(QUIET_PCM, FIRST_KEY)]);
    let second = holding(0, &[(LOUD_PCM, SECOND_KEY)]);
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(first));
    group.start(SECOND, song(second.clone()));
    let mut alone = Sequencer::new(song(second));

    render(&mut group, 2);
    render_alone(&mut alone, 2);
    assert!(group.is_playing(FIRST) && group.is_playing(SECOND));
    assert!(group.stop(FIRST));
    assert!(!group.is_playing(FIRST));
    assert!(group.is_playing(SECOND));

    // The stopped player's voice is vacated at once and the survivor renders
    // exactly what it renders alone.
    let mut expected = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut actual = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    for _ in 0..3 {
        alone.render_frame(&mut expected);
        group.render_frame(&mut actual);
        assert_eq!(actual, expected);
    }
    assert_eq!(direct_sound_keys(&group), [SECOND_KEY]);
}

#[test]
fn a_stopped_player_runs_no_tick_while_the_mixer_keeps_rendering() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(holding(0, &[(QUIET_PCM, FIRST_KEY)])));
    group.start(SECOND, song(holding(0, &[(LOUD_PCM, SECOND_KEY)])));
    render(&mut group, 1);
    group.stop(FIRST);
    let waiting = |group: &MultiSequencer, owner| group.players[&owner].tracks[0].wait;
    let (first_wait, second_wait) = (waiting(&group, FIRST), waiting(&group, SECOND));
    assert!(first_wait > 0 && second_wait > 0, "both songs are mid-wait");

    render(&mut group, 2);

    assert_eq!(waiting(&group, FIRST), first_wait, "no tick ran");
    assert_eq!(group.players[&FIRST].tempo_c, 0);
    assert_eq!(
        waiting(&group, SECOND),
        second_wait - 2,
        "the other player ticked"
    );
}

#[test]
fn stopping_an_unknown_player_reports_nothing_to_stop() {
    let mut group = MultiSequencer::new();
    assert!(!group.stop(FIRST));
    assert!(!group.is_playing(FIRST));
}

#[test]
fn restarting_a_player_vacates_only_its_own_voices() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(holding(0, &[(QUIET_PCM, FIRST_KEY)])));
    group.start(SECOND, song(holding(0, &[(LOUD_PCM, SECOND_KEY)])));
    render(&mut group, 2);
    assert_eq!(direct_sound_keys(&group), [FIRST_KEY, SECOND_KEY]);

    group.start(FIRST, song(holding(0, &[(QUIET_PCM, THIRD_KEY)])));
    assert_eq!(direct_sound_keys(&group), [SECOND_KEY]);
    render(&mut group, 1);
    assert_eq!(direct_sound_keys(&group), [SECOND_KEY, THIRD_KEY]);
}

// --- Execution order and suspension --------------------------------------

#[test]
fn players_run_in_ascending_rank_whatever_order_they_started_in() {
    let mut group = MultiSequencer::new();
    group.start(SECOND, song(holding(0, &[(LOUD_PCM, SECOND_KEY)])));
    group.start(FIRST, song(holding(0, &[(QUIET_PCM, FIRST_KEY)])));
    render(&mut group, 1);

    let ordinal = |key| {
        group
            .mixer
            .voices()
            .iter()
            .find(|voice| voice.midi_key() == key)
            .map(|voice| voice.seq())
    };
    assert_eq!(
        ordinal(FIRST_KEY),
        Some(0),
        "the lower rank allocates first"
    );
    assert_eq!(ordinal(SECOND_KEY), Some(1));
}

fn long_burst_track() -> Vec<Event> {
    let mut track = vec![Event::Voice(QUIET_PCM), Event::Volume(127)];
    track.extend(std::iter::repeat_n(
        Event::Volume(127),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([Event::Wait(96), Event::Fine]);
    track
}

#[test]
fn a_suspended_tick_holds_the_whole_frame_until_it_completes() {
    let second = holding(0, &[(LOUD_PCM, SECOND_KEY)]);
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(long_burst_track()));
    group.start(SECOND, song(second.clone()));
    let mut alone = Sequencer::new(song(second));

    // The first player's burst yields: nothing is mixed and the later player
    // waits, as a later track waits within one player.
    let stalled = render(&mut group, 1);
    assert!(group.players[&FIRST].suspended_tick.is_some());
    assert!(stalled.iter().all(|&s| s == 0.0));
    assert_eq!(group.players[&SECOND].tracks[0].cursor, 0);
    assert_eq!(group.voice_count(), 0);

    // The next frame finishes that tick, runs the later player's first tick
    // and mixes once.
    let resumed = render(&mut group, 1);
    assert!(group.players[&FIRST].suspended_tick.is_none());
    assert_eq!(resumed, render_alone(&mut alone, 1));
}

#[test]
#[should_panic(expected = "one frame")]
fn a_frame_buffer_of_the_wrong_length_is_refused() {
    let mut group = MultiSequencer::new();
    group.render_frame(&mut [0.0; 3]);
}

#[test]
fn mix_into_renders_whole_frames_in_order() {
    let mut whole = MultiSequencer::new();
    let mut stepped = MultiSequencer::new();
    for group in [&mut whole, &mut stepped] {
        group.start(FIRST, song(holding(0, &[(QUIET_PCM, FIRST_KEY)])));
        group.start(SECOND, song(holding(0, &[(LOUD_PCM, SECOND_KEY)])));
    }
    let mut all = vec![0.0; MultiSequencer::FRAME_SAMPLES * 3];
    whole.mix_into(&mut all);
    let mut frame = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    for expected in all.chunks(MultiSequencer::FRAME_SAMPLES) {
        stepped.render_frame(&mut frame);
        assert_eq!(frame, expected);
    }
}

// --- Shared MEMACC area (adjudication) -------------------------------------

/// Upstream points every table player at one `gMPlayMemAccArea`
/// (`m4a.c:20`, `:88`): a cell the first player writes is the cell the
/// second player's conditional reads.
#[test]
fn a_memacc_cell_one_player_writes_is_read_by_another_player() {
    let writer = memacc_writer();
    let reader = memacc_reader(1);
    // One player holding both tracks shares its one area: the branch is taken.
    let mut merged = Sequencer::new(Song::new(bank(), vec![writer.clone(), reader.clone()], 150));
    render_alone(&mut merged, 2);
    assert_eq!(
        merged.voice_count(),
        1,
        "control: one shared area takes the branch"
    );

    let mut group = MultiSequencer::new();
    group.start(FIRST, song(writer));
    group.start(SECOND, song(reader));
    render(&mut group, 2);
    assert_eq!(
        direct_sound_keys(&group),
        vec![FIRST_KEY],
        "the second player must see the first player's MEMACC write"
    );
}

/// Sets cell 0 to 1, then ends.
fn memacc_writer() -> Vec<Event> {
    vec![
        Event::MemAcc {
            op: 0,
            addr: 0,
            value: 1,
            target: None,
        },
        Event::Fine,
    ]
}

/// Sounds a tied note only if cell 0 equals `expected`.
fn memacc_reader(expected: u8) -> Vec<Event> {
    vec![
        Event::Voice(QUIET_PCM),
        Event::Volume(127),
        Event::MemAcc {
            op: 6,
            addr: 0,
            value: expected,
            target: Some(4),
        },
        Event::Fine,
        tied_note(FIRST_KEY),
        Event::Wait(96),
        Event::Fine,
    ]
}

/// Upstream's `MPlayStart` neither replaces the area pointer nor clears the
/// cells (`m4a.c:611`..`:666`), so a replaced song's writes stay.
#[test]
fn memacc_cells_survive_replacing_a_players_song() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(memacc_writer()));
    render(&mut group, 1);
    assert_eq!(group.mem_acc.read(0), Some(1));

    group.start(FIRST, song(memacc_reader(1)));
    assert_eq!(group.mem_acc.read(0), Some(1), "start must not clear cells");
    render(&mut group, 2);
    assert_eq!(direct_sound_keys(&group), vec![FIRST_KEY]);
}

/// A player started on a never-used owner joins the group's existing area,
/// not a recovered or fresh one.
#[test]
fn a_late_started_owner_joins_the_existing_memacc_area() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(memacc_writer()));
    render(&mut group, 1);
    group.start(SECOND, song(memacc_reader(1)));
    render(&mut group, 2);
    assert_eq!(direct_sound_keys(&group), vec![FIRST_KEY]);
}

#[test]
fn memacc_cells_are_private_to_each_multi_sequencer() {
    let mut first = MultiSequencer::new();
    first.start(FIRST, song(memacc_writer()));
    render(&mut first, 1);
    // Built after `first` already wrote a cell, so shared storage would leak.
    let mut second = MultiSequencer::new();
    second.start(FIRST, song(memacc_reader(1)));
    first.start(FIRST, song(memacc_reader(1)));
    render(&mut first, 2);
    render(&mut second, 2);
    assert_eq!(first.mem_acc.read(0), Some(1));
    assert_eq!(second.mem_acc.read(0), Some(0));
    assert_eq!(direct_sound_keys(&first), vec![FIRST_KEY]);
    assert_eq!(direct_sound_keys(&second), Vec::<u8>::new());
}

/// A yielded tick holds the later player back, so the reader sees the
/// writer's final cell, not the intermediate one.
#[test]
fn a_suspended_writer_publishes_its_final_cell_before_the_reader_runs() {
    let set = |value| Event::MemAcc {
        op: 0,
        addr: 0,
        value,
        target: None,
    };
    let mut writer = vec![set(1)];
    writer.extend(std::iter::repeat_n(
        Event::Volume(127),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    writer.extend([set(2), Event::Fine]);

    let mut group = MultiSequencer::new();
    group.start(FIRST, song(writer));
    group.start(SECOND, song(memacc_reader(2)));

    let stalled = render(&mut group, 1);
    assert!(stalled.iter().all(|&s| s == 0.0));
    assert!(group.players[&FIRST].suspended_tick.is_some());
    assert_eq!(group.players[&SECOND].tracks[0].cursor, 0);
    assert_eq!(group.mem_acc.read(0), Some(1));
    assert!(direct_sound_keys(&group).is_empty());

    render(&mut group, 1);
    assert!(group.players[&FIRST].suspended_tick.is_none());
    assert_eq!(group.mem_acc.read(0), Some(2));
    assert_eq!(direct_sound_keys(&group), vec![FIRST_KEY]);
}

#[test]
fn engines_stay_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Sequencer>();
    assert_send_sync::<MultiSequencer>();
}

/// Yields right after its `ADD` takes cell 0 from 0 to 1, then counts the
/// cell up to 255, sounds a tied note and waits: a finite zero-wait run.
fn yielding_counter() -> Vec<Event> {
    let memacc = |op, value, target| Event::MemAcc {
        op,
        addr: 0,
        value,
        target,
    };
    let add = TRACK_COMMANDS_PER_TICK as usize - 1;
    let mut track = vec![Event::Wait(0); add];
    track[0] = Event::Volume(127);
    track.extend([
        memacc(1, 1, None),
        memacc(6, 255, Some(add + 3)),
        Event::Goto(add),
        tied_note(FIRST_KEY),
        Event::Wait(96),
        Event::Fine,
    ]);
    track[1] = Event::Voice(QUIET_PCM);
    track
}

fn clear_cell() -> Vec<Event> {
    vec![
        Event::MemAcc {
            op: 0,
            addr: 0,
            value: 0,
            target: None,
        },
        Event::Fine,
    ]
}

fn assert_counter_finished(group: &MultiSequencer, owner: TrackOwner) {
    assert_eq!(
        group.mem_acc.read(0),
        Some(255),
        "the counter was cut short"
    );
    assert!(group.is_playing(owner));
    assert_eq!(direct_sound_keys(group), vec![FIRST_KEY]);
}

#[test]
fn a_yielded_counter_reaches_its_wait() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(yielding_counter()));
    render(&mut group, 1);
    assert_eq!(group.mem_acc.read(0), Some(1));
    group.stop(FIRST);
    render(&mut group, 1);
    group.resume(FIRST);
    render(&mut group, 1);
    assert_counter_finished(&group, FIRST);
}

#[test]
fn another_players_write_invalidates_a_stopped_players_cycle_snapshot() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, song(yielding_counter()));
    group.start(SECOND, song(clear_cell()));
    render(&mut group, 1);
    assert_eq!(group.mem_acc.read(0), Some(1));
    group.stop(FIRST);
    render(&mut group, 1);
    assert_eq!(group.mem_acc.read(0), Some(0));
    group.resume(FIRST);
    render(&mut group, 1);
    assert_counter_finished(&group, FIRST);
}

#[test]
fn an_earlier_player_started_mid_tick_invalidates_the_cycle_snapshot() {
    let mut group = MultiSequencer::new();
    group.start(SECOND, song(yielding_counter()));
    render(&mut group, 1);
    assert_eq!(group.mem_acc.read(0), Some(1));
    group.start(FIRST, song(clear_cell()));
    render(&mut group, 1);
    assert_counter_finished(&group, SECOND);
}
