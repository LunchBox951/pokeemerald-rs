//! `m4aMPlayPitchControl` over every track (`m4a.c:1279`-`:1312`): the
//! signed high byte and the low byte of the control value become the coarse
//! and fine external pitch, which `TrkVolPitSet` adds to the track pitch
//! (`m4a.c:791`-`:805`), and the first tick clears both
//! (`m4a_1.s:1214`-`:1227`).

use std::sync::Arc;

use super::super::test_support::tied_note;
use super::super::{track_pitch, TrackState, TRACK_COMMANDS_PER_TICK};
use super::*;
use crate::cgb_envelope::CgbAdsr;
use crate::cgb_voice::CgbChannelNumber;
use crate::envelope::Adsr;
use crate::mixer::TrackOwner;
use crate::pitch::SAMPLES_PER_FRAME;
use crate::sample::WaveData;
use crate::sequence::Event;
use crate::song::{Instrument, Song, SquareTone, ToneData};

const FIRST: TrackOwner = TrackOwner::new(0);
const SECOND: TrackOwner = TrackOwner::new(1);

/// Frames a bounded scenario renders; one tick per frame at 150 BPM.
const FRAMES: usize = 3;

/// One looping PCM voice, so a held note outlasts every bounded render.
fn held(key: u8) -> Song {
    looping_song(vec![hold_track(key)])
}

fn looping_song(tracks: Vec<Vec<Event>>) -> Song {
    let wave = Arc::new(WaveData::looping(1 << 20, 0, vec![100; SAMPLES_PER_FRAME]));
    Song::new(
        vec![Instrument::DirectSound(ToneData::new(wave, Adsr::flat()))],
        tracks,
        150,
    )
}

fn hold_track(key: u8) -> Vec<Event> {
    vec![
        Event::Voice(0),
        Event::Volume(127),
        tied_note(key),
        Event::Wait(96),
        Event::Wait(96),
        Event::Fine,
    ]
}

fn held_square(key: u8) -> Song {
    let voices = vec![Instrument::CgbSquare1(SquareTone {
        duty: 2,
        sweep: 0,
        adsr: CgbAdsr::flat(),
        fixed_rate: false,
        length: 0,
    })];
    Song::new(voices, vec![hold_track(key)], 150)
}

fn render(group: &mut MultiSequencer, frames: usize) {
    let mut out = vec![0.0; MultiSequencer::FRAME_SAMPLES];
    for _ in 0..frames {
        group.render_frame(&mut out);
    }
}

/// A started, initialised player whose note has sounded for one frame.
fn sounding(song: Song) -> MultiSequencer {
    let mut group = MultiSequencer::new();
    group.start(FIRST, song);
    group.init_immediately(FIRST);
    render(&mut group, 1);
    group
}

fn frequency_of(group: &MultiSequencer, key: u8) -> u32 {
    group
        .mixer
        .voices()
        .iter()
        .find(|voice| voice.midi_key() == key)
        .map(|voice| voice.frequency())
        .expect("the key is sounding")
}

/// The note-on ordinal the mixer stamped on the sounding voice: a retrigger
/// would take a new one.
fn note_ordinal_of(group: &MultiSequencer, key: u8) -> u64 {
    group
        .mixer
        .voices()
        .iter()
        .find(|voice| voice.midi_key() == key)
        .map(|voice| voice.seq())
        .expect("the key is sounding")
}

fn square_ordinal(group: &MultiSequencer) -> u64 {
    group.mixer.cgb_voices()[CgbChannelNumber::Square1.slot()]
        .as_ref()
        .map(crate::cgb_voice::CgbVoice::seq)
        .expect("square 1 is sounding")
}

fn square_frequency(group: &MultiSequencer) -> u16 {
    group.mixer.cgb_voices()[CgbChannelNumber::Square1.slot()]
        .as_ref()
        .and_then(crate::cgb_voice::CgbVoice::square_frequency)
        .expect("square 1 is sounding")
}

/// The `(key offset, fine adjustment)` the first track now computes.
fn pitch_of(group: &MultiSequencer, owner: TrackOwner) -> (i32, u8) {
    track_pitch(&group.players[&owner].tracks[0])
}

#[test]
fn the_control_value_splits_into_a_signed_coarse_and_a_fine_byte() {
    // (control value, coarse `keyShiftX`, fine `pitX`)
    let cases: [(i16, i8, u8); 6] = [
        (0, 0, 0),
        (256, 1, 0),
        (-1, -1, 255),
        (-256, -1, 0),
        (i16::MIN, -128, 0),
        (i16::MAX, 127, 255),
    ];
    for (pitch, coarse, fine) in cases {
        let mut group = sounding(held(60));
        group.pitch_control(FIRST, pitch);
        let track = &group.players[&FIRST].tracks[0];
        assert_eq!(
            (track.key_shift_x, track.pit_x),
            (coarse, fine),
            "control value {pitch}",
        );
        assert!(track.pitch_dirty, "control value {pitch} marks pitch dirty");
        // The sum alone is the track pitch: coarse * 256 + fine, unsaturated.
        assert_eq!(
            pitch_of(&group, FIRST),
            (i32::from(coarse), fine),
            "control value {pitch}",
        );
    }
}

#[test]
fn the_external_pitch_adds_to_tune_bend_key_shift_and_modulation() {
    let mut track = TrackState::new();
    track.tune = 10;
    track.key_shift = 1;
    track.pit_x = 200;
    // 10 * 4 + 1 * 256 + 200 = 496 = 1 * 256 + 240.
    assert_eq!(track_pitch(&track), (1, 240));

    track.key_shift_x = 2;
    track.bend = 3;
    track.bend_range = 2;
    track.modulation = 16;
    // (10 + 6) * 4 + (1 + 2) * 256 + 200 + 16 * 16 = 1288 = 5 * 256 + 8.
    assert_eq!(track_pitch(&track), (5, 8));
}

#[test]
fn the_sum_wraps_through_the_key_byte_and_does_not_saturate() {
    let mut track = TrackState::new();
    track.key_shift = 127;
    track.key_shift_x = 127;
    track.pit_x = 255;
    // 254 * 256 + 255: the key byte wraps to -2, as a signed byte.
    assert_eq!(track_pitch(&track), (-2, 255));

    track.key_shift = -128;
    track.key_shift_x = -128;
    track.pit_x = 0;
    // -256 * 256: the key byte wraps to 0.
    assert_eq!(track_pitch(&track), (0, 0));
}

#[test]
fn a_control_retunes_a_sounding_direct_sound_voice_without_a_retrigger() {
    let mut group = sounding(held(60));
    let base = frequency_of(&group, 60);
    let mut reference = sounding(held(61));
    let one_key_up = frequency_of(&reference, 61);
    assert!(one_key_up > base);

    let ordinal = note_ordinal_of(&group, 60);
    let position = group.mixer.voices()[0].source_index();
    group.pitch_control(FIRST, 256);
    assert_eq!(
        frequency_of(&group, 60),
        base,
        "nothing applies before a tick"
    );
    render(&mut group, 1);
    assert_eq!(group.voice_count(), 1, "the note is not retriggered");
    assert_eq!(
        note_ordinal_of(&group, 60),
        ordinal,
        "the same voice sounds"
    );
    assert_ne!(
        group.mixer.voices()[0].source_index(),
        position,
        "the voice kept playing from where it was",
    );
    assert_eq!(frequency_of(&group, 60), one_key_up);

    group.pitch_control(FIRST, 128);
    render(&mut group, 1);
    let half_key_up = frequency_of(&group, 60);
    assert!(base < half_key_up && half_key_up < one_key_up);

    group.pitch_control(FIRST, 0);
    render(&mut group, 1);
    assert_eq!(frequency_of(&group, 60), base);
    reference.pitch_control(FIRST, -256);
    render(&mut reference, 1);
    assert_eq!(frequency_of(&reference, 61), base);
}

#[test]
fn a_control_retunes_a_sounding_cgb_voice_without_a_retrigger() {
    let mut group = sounding(held_square(60));
    let base = square_frequency(&group);
    let reference = sounding(held_square(61));
    let one_key_up = square_frequency(&reference);
    assert_ne!(base, one_key_up);

    let ordinal = square_ordinal(&group);
    group.pitch_control(FIRST, 256);
    render(&mut group, 1);
    assert_eq!(group.mixer.cgb_voices().iter().flatten().count(), 1);
    assert_eq!(square_ordinal(&group), ordinal, "the same voice sounds");
    assert_eq!(square_frequency(&group), one_key_up);

    group.pitch_control(FIRST, 0);
    render(&mut group, 1);
    assert_eq!(square_frequency(&group), base);
}

#[test]
fn a_control_changes_only_its_own_player() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.start(SECOND, held(64));
    group.init_immediately(FIRST);
    group.init_immediately(SECOND);
    render(&mut group, 1);
    let first_base = frequency_of(&group, 60);
    let second_base = frequency_of(&group, 64);

    group.pitch_control(SECOND, 256);
    render(&mut group, FRAMES);
    assert_eq!(frequency_of(&group, 60), first_base);
    assert!(frequency_of(&group, 64) > second_base);
    assert_eq!(pitch_of(&group, FIRST), (0, 0));
    assert_eq!(pitch_of(&group, SECOND), (1, 0));

    group.pitch_control(FIRST, -256);
    render(&mut group, FRAMES);
    assert!(frequency_of(&group, 60) < first_base);
    assert_eq!(
        pitch_of(&group, SECOND),
        (1, 0),
        "SECOND keeps its own value"
    );
}

#[test]
fn a_control_for_an_unknown_player_is_ignored() {
    let mut group = sounding(held(60));
    let base = frequency_of(&group, 60);
    group.pitch_control(SECOND, i16::MAX);
    render(&mut group, FRAMES);
    assert_eq!(frequency_of(&group, 60), base);
    assert_eq!(pitch_of(&group, FIRST), (0, 0));
}

#[test]
fn an_ended_track_keeps_its_pitch() {
    let live = hold_track(60);
    let mut group = MultiSequencer::new();
    group.start(FIRST, looping_song(vec![live, vec![Event::Fine]]));
    group.init_immediately(FIRST);
    render(&mut group, 2);
    assert!(group.players[&FIRST].tracks[1].ended);

    group.pitch_control(FIRST, 0x0123);
    let tracks = &group.players[&FIRST].tracks;
    assert_eq!((tracks[0].key_shift_x, tracks[0].pit_x), (1, 0x23));
    assert_eq!((tracks[1].key_shift_x, tracks[1].pit_x), (0, 0));
    assert!(!tracks[1].pitch_dirty);
}

#[test]
fn a_fresh_track_starts_with_no_external_pitch() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    let track = &group.players[&FIRST].tracks[0];
    assert_eq!((track.key_shift_x, track.pit_x), (0, 0));
    assert!(!track.pitch_dirty);
}

#[test]
fn a_control_written_after_the_immediate_init_survives_the_first_tick() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.init_immediately(FIRST);
    group.pitch_control(FIRST, 256);
    render(&mut group, 1);
    let track = &group.players[&FIRST].tracks[0];
    assert_eq!((track.key_shift_x, track.pit_x), (1, 0));

    let mut reference = sounding(held(61));
    assert_eq!(frequency_of(&group, 60), frequency_of(&reference, 61));
    render(&mut reference, 1);
}

#[test]
fn a_control_written_before_the_immediate_init_is_cleared_by_the_first_tick() {
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.pitch_control(FIRST, i16::MAX);
    render(&mut group, 1);
    let track = &group.players[&FIRST].tracks[0];
    assert_eq!((track.key_shift_x, track.pit_x), (0, 0));
    assert_eq!(
        frequency_of(&group, 60),
        frequency_of(&sounding(held(60)), 60)
    );

    // The immediate init clears it just the same, ahead of the tick.
    let mut group = MultiSequencer::new();
    group.start(FIRST, held(60));
    group.pitch_control(FIRST, i16::MAX);
    group.init_immediately(FIRST);
    let track = &group.players[&FIRST].tracks[0];
    assert_eq!((track.key_shift_x, track.pit_x), (0, 0));
    assert!(!track.pitch_dirty, "the init clears the dirty flag too");
}

#[test]
fn a_control_during_a_suspended_tick_waits_for_the_completed_frame() {
    let mut track = vec![Event::Voice(0), Event::Volume(127), tied_note(60)];
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        2 * TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([Event::Wait(96), Event::Wait(96), Event::Fine]);
    let mut group = MultiSequencer::new();
    group.start(FIRST, looping_song(vec![track]));
    group.init_immediately(FIRST);
    render(&mut group, 1);
    assert!(group.player_status(FIRST).unwrap().tick_suspended);

    group.pitch_control(FIRST, 256);
    assert_eq!(group.players[&FIRST].tracks[0].key_shift_x, 0);
    render(&mut group, FRAMES);
    assert!(!group.player_status(FIRST).unwrap().tick_suspended);
    assert_eq!(group.players[&FIRST].tracks[0].key_shift_x, 1);
    assert_eq!(
        frequency_of(&group, 60),
        frequency_of(&sounding(held(61)), 61),
    );
}
