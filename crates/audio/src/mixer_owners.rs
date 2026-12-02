//! Two music players that both use track zero share one mixer without
//! releasing, stopping, retuning, or reordering each other's voices.

use std::sync::Arc;

use super::test_support::*;
use super::*;
use crate::cgb_envelope::CgbAdsr;
use crate::cgb_voice::CgbChannelNumber;
use crate::envelope::Adsr;
use crate::sample::WaveData;

const FIRST: TrackOwner = TrackOwner::new(0);
const SECOND: TrackOwner = TrackOwner::new(1);
const SHARED_TRACK: usize = 0;
const KEY: u8 = 60;
const PRIORITY: u8 = 60;
const ONE_TICK_GATE: u16 = 1;
const OCTAVE: i32 = 12;
const PROBE_FRAMES: usize = 4;

fn pcm(track: usize, key: u8) -> Voice {
    keyed_voice(50, track, key, FULL_TRACK_VOLUME, FULL_TRACK_VOLUME).with_priority(PRIORITY)
}

fn gated_pcm(track: usize) -> Voice {
    let wave = Arc::new(WaveData::one_shot(0, vec![50; SAMPLES_PER_FRAME + 4]));
    Voice::new(
        wave,
        Adsr::flat(),
        unity_freq(),
        FULL_TRACK_VOLUME,
        FULL_TRACK_VOLUME,
        TEST_VELOCITY,
        ONE_TICK_GATE,
        KEY,
        track,
        0,
        0,
    )
    .with_priority(PRIORITY)
}

fn cgb(channel: CgbChannelNumber, track: usize, gate_time: u16) -> CgbVoice {
    CgbVoice::square(
        channel,
        2,
        None,
        CgbAdsr::flat(),
        KEY,
        0,
        FULL_TRACK_VOLUME,
        FULL_TRACK_VOLUME,
        TEST_VELOCITY,
        gate_time,
        KEY,
        track,
        0,
        0,
        0,
    )
    .with_priority(PRIORITY)
}

fn tied_cgb(track: usize) -> CgbVoice {
    cgb(CgbChannelNumber::Square1, track, TIED_GATE_TIME)
}

fn direct_sound_at(mixer: &Mixer, slot: usize) -> &Voice {
    mixer.direct_sound_slots[slot]
        .as_ref()
        .expect("slot must be occupied")
}

fn pcm_pair() -> Mixer {
    let mut mixer = Mixer::default();
    assert!(mixer.add_voice_for(FIRST, pcm(SHARED_TRACK, 60)));
    assert!(mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, 61)));
    mixer
}

fn cgb_pair() -> Mixer {
    let mut mixer = Mixer::default();
    assert!(mixer.add_cgb_voice_for(FIRST, tied_cgb(SHARED_TRACK)));
    assert!(mixer.add_cgb_voice_for(
        SECOND,
        cgb(CgbChannelNumber::Square2, SHARED_TRACK, TIED_GATE_TIME)
    ));
    mixer
}

fn cgb_at(mixer: &Mixer, channel: CgbChannelNumber) -> &CgbVoice {
    mixer.cgb_voices()[channel.slot()]
        .as_ref()
        .expect("channel must be occupied")
}

fn render(mixer: &mut Mixer) -> Vec<f32> {
    let mut rendered = Vec::new();
    for _ in 0..PROBE_FRAMES {
        let mut out = vec![0.0; SAMPLES_PER_FRAME * 2];
        mixer.mix_frame(&mut out);
        rendered.extend(out);
    }
    rendered
}

fn lone_cgb(owner: TrackOwner) -> Mixer {
    let mut mixer = Mixer::default();
    assert!(mixer.add_cgb_voice_for(owner, tied_cgb(SHARED_TRACK)));
    mixer
}

#[test]
fn a_bare_index_addresses_the_default_owner() {
    let mut mixer = Mixer::default();
    assert!(mixer.add_voice(pcm(SHARED_TRACK, KEY)));
    mixer.note_off_track(TrackKey::new(TrackOwner::default(), SHARED_TRACK), KEY);
    assert!(direct_sound_at(&mixer, 0).is_stopping());
}

#[test]
fn pcm_gates_tick_only_for_their_own_owner() {
    let mut mixer = Mixer::default();
    assert!(mixer.add_voice_for(FIRST, gated_pcm(SHARED_TRACK)));
    assert!(mixer.add_voice_for(SECOND, gated_pcm(SHARED_TRACK)));

    mixer.tick_gates(TrackKey::new(SECOND, SHARED_TRACK));

    assert!(!direct_sound_at(&mixer, 0).is_stopping());
    assert!(direct_sound_at(&mixer, 1).is_stopping());
}

#[test]
fn cgb_gates_tick_only_for_their_own_owner() {
    let mut mixer = Mixer::default();
    assert!(mixer.add_cgb_voice_for(
        FIRST,
        cgb(CgbChannelNumber::Square1, SHARED_TRACK, ONE_TICK_GATE)
    ));
    assert!(mixer.add_cgb_voice_for(
        SECOND,
        cgb(CgbChannelNumber::Square2, SHARED_TRACK, ONE_TICK_GATE)
    ));

    mixer.tick_gates(TrackKey::new(FIRST, SHARED_TRACK));

    assert!(cgb_at(&mixer, CgbChannelNumber::Square1).is_stopping());
    assert!(!cgb_at(&mixer, CgbChannelNumber::Square2).is_stopping());
}

#[test]
fn pcm_note_off_releases_only_its_own_owner() {
    let mut mixer = Mixer::default();
    assert!(mixer.add_voice_for(FIRST, pcm(SHARED_TRACK, KEY)));
    assert!(mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, KEY)));

    mixer.note_off_track(TrackKey::new(FIRST, SHARED_TRACK), KEY);

    assert!(direct_sound_at(&mixer, 0).is_stopping());
    assert!(!direct_sound_at(&mixer, 1).is_stopping());
}

#[test]
fn cgb_note_off_releases_only_its_own_owner() {
    let mut mixer = cgb_pair();

    mixer.note_off_track(TrackKey::new(SECOND, SHARED_TRACK), KEY);

    assert!(!cgb_at(&mixer, CgbChannelNumber::Square1).is_stopping());
    assert!(cgb_at(&mixer, CgbChannelNumber::Square2).is_stopping());
}

#[test]
fn pcm_stop_vacates_only_its_own_owner() {
    let mut mixer = pcm_pair();

    mixer.stop_track(TrackKey::new(FIRST, SHARED_TRACK));

    assert!(mixer.direct_sound_slots[0].is_none());
    assert_eq!(direct_sound_at(&mixer, 1).midi_key(), 61);
}

#[test]
fn cgb_stop_vacates_only_its_own_owner() {
    let mut mixer = cgb_pair();

    mixer.stop_track(TrackKey::new(SECOND, SHARED_TRACK));

    assert!(mixer.cgb_voices()[CgbChannelNumber::Square1.slot()].is_some());
    assert!(mixer.cgb_voices()[CgbChannelNumber::Square2.slot()].is_none());
}

#[test]
fn release_detaches_only_its_own_owner() {
    let mut mixer = pcm_pair();
    assert!(mixer.add_cgb_voice_for(FIRST, tied_cgb(SHARED_TRACK)));
    assert!(mixer.add_cgb_voice_for(
        SECOND,
        cgb(CgbChannelNumber::Square2, SHARED_TRACK, TIED_GATE_TIME)
    ));

    mixer.release_track(TrackKey::new(FIRST, SHARED_TRACK));

    assert!(direct_sound_at(&mixer, 0).is_stopping());
    assert_eq!(direct_sound_at(&mixer, 0).track(), None);
    assert!(!direct_sound_at(&mixer, 1).is_stopping());
    assert_eq!(direct_sound_at(&mixer, 1).track(), Some(SHARED_TRACK));
    assert!(cgb_at(&mixer, CgbChannelNumber::Square1).is_stopping());
    assert!(!cgb_at(&mixer, CgbChannelNumber::Square2).is_stopping());
    assert_eq!(
        cgb_at(&mixer, CgbChannelNumber::Square2).track(),
        Some(SHARED_TRACK)
    );
}

#[test]
fn pcm_volume_reaches_only_its_own_owner() {
    let mut mixer = pcm_pair();
    let untouched = direct_sound_at(&mixer, 0).base_volume();

    mixer.set_track_volume(TrackKey::new(SECOND, SHARED_TRACK), 0, 0);

    assert_eq!(direct_sound_at(&mixer, 0).base_volume(), untouched);
    assert_eq!(direct_sound_at(&mixer, 1).base_volume(), (0, 0));
}

#[test]
fn pcm_pitch_reaches_only_its_own_owner() {
    let mut mixer = pcm_pair();
    let first = direct_sound_at(&mixer, 0).frequency();
    let second = direct_sound_at(&mixer, 1).frequency();

    mixer.set_track_pitch(TrackKey::new(SECOND, SHARED_TRACK), OCTAVE, 0);

    assert_eq!(direct_sound_at(&mixer, 0).frequency(), first);
    assert_ne!(direct_sound_at(&mixer, 1).frequency(), second);
}

#[test]
fn cgb_volume_reaches_only_its_own_owner() {
    let mut control = lone_cgb(FIRST);
    let mut mixer = lone_cgb(FIRST);
    mixer.set_track_volume(TrackKey::new(SECOND, SHARED_TRACK), 1, 1);
    assert_eq!(render(&mut mixer), render(&mut control));

    let mut retuned = lone_cgb(FIRST);
    retuned.set_track_volume(TrackKey::new(FIRST, SHARED_TRACK), 1, 1);
    let mut baseline = lone_cgb(FIRST);
    assert_ne!(render(&mut retuned), render(&mut baseline));
}

#[test]
fn cgb_pitch_reaches_only_its_own_owner() {
    let mut control = lone_cgb(FIRST);
    let mut mixer = lone_cgb(FIRST);
    mixer.set_track_pitch(TrackKey::new(SECOND, SHARED_TRACK), OCTAVE, 0);
    assert_eq!(render(&mut mixer), render(&mut control));

    let mut retuned = lone_cgb(FIRST);
    retuned.set_track_pitch(TrackKey::new(FIRST, SHARED_TRACK), OCTAVE, 0);
    let mut baseline = lone_cgb(FIRST);
    assert_ne!(render(&mut retuned), render(&mut baseline));
}

#[test]
fn pcm_equal_priority_steals_the_latest_owner_before_the_latest_index() {
    let mut mixer = Mixer::new(DEFAULT_MASTER_VOLUME, 2);
    assert!(mixer.add_voice_for(FIRST, pcm(2, 60)));
    assert!(mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, 61)));

    assert!(mixer.add_voice_for(FIRST, pcm(1, 70)));

    assert_eq!(direct_sound_at(&mixer, 0).midi_key(), 60);
    assert_eq!(direct_sound_at(&mixer, 1).midi_key(), 70);
}

#[test]
fn pcm_equal_priority_cannot_displace_an_earlier_owner_with_a_later_index() {
    let mut mixer = Mixer::new(DEFAULT_MASTER_VOLUME, 2);
    assert!(mixer.add_voice_for(FIRST, pcm(5, 60)));
    assert!(mixer.add_voice_for(FIRST, pcm(7, 61)));

    assert!(!mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, 70)));

    assert_eq!(direct_sound_at(&mixer, 0).midi_key(), 60);
    assert_eq!(direct_sound_at(&mixer, 1).midi_key(), 61);
}

#[test]
fn pcm_equal_priority_displaces_its_own_owner_and_index() {
    let mut mixer = Mixer::new(DEFAULT_MASTER_VOLUME, 2);
    assert!(mixer.add_voice_for(FIRST, pcm(SHARED_TRACK, 60)));
    assert!(mixer.add_voice_for(SECOND, pcm(3, 61)));

    assert!(mixer.add_voice_for(SECOND, pcm(3, 70)));

    assert_eq!(direct_sound_at(&mixer, 0).midi_key(), 60);
    assert_eq!(direct_sound_at(&mixer, 1).midi_key(), 70);
}

#[test]
fn pcm_equal_priority_between_owners_with_the_same_index_favours_the_earlier_owner() {
    let mut refused = Mixer::new(DEFAULT_MASTER_VOLUME, 1);
    assert!(refused.add_voice_for(FIRST, pcm(SHARED_TRACK, 60)));
    assert!(!refused.add_voice_for(SECOND, pcm(SHARED_TRACK, 70)));

    let mut stolen = Mixer::new(DEFAULT_MASTER_VOLUME, 1);
    assert!(stolen.add_voice_for(SECOND, pcm(SHARED_TRACK, 60)));
    assert!(stolen.add_voice_for(FIRST, pcm(SHARED_TRACK, 70)));
    assert_eq!(direct_sound_at(&stolen, 0).midi_key(), 70);
}

#[test]
fn a_higher_priority_note_of_any_owner_still_steals() {
    let mut mixer = Mixer::new(DEFAULT_MASTER_VOLUME, 1);
    assert!(mixer.add_voice_for(FIRST, pcm(SHARED_TRACK, 60)));

    assert!(mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, 70).with_priority(PRIORITY + 1)));

    assert_eq!(direct_sound_at(&mixer, 0).midi_key(), 70);
}

#[test]
fn pcm_released_voices_tie_on_owner_before_index() {
    let mut mixer = Mixer::new(DEFAULT_MASTER_VOLUME, 2);
    assert!(mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, 60)));
    assert!(mixer.add_voice_for(FIRST, pcm(3, 61)));
    mixer.note_off_track(TrackKey::new(SECOND, SHARED_TRACK), 60);
    mixer.note_off_track(TrackKey::new(FIRST, 3), 61);

    assert!(mixer.add_voice_for(FIRST, pcm(SHARED_TRACK, 70)));

    assert_eq!(direct_sound_at(&mixer, 0).midi_key(), 70);
    assert_eq!(direct_sound_at(&mixer, 1).midi_key(), 61);
}

#[test]
fn a_detached_released_voice_outlasts_an_owned_one_of_any_owner() {
    let mut mixer = Mixer::new(DEFAULT_MASTER_VOLUME, 2);
    assert!(mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, 60)));
    assert!(mixer.add_voice_for(FIRST, pcm(9, 61)));
    mixer.release_track(TrackKey::new(SECOND, SHARED_TRACK));
    mixer.note_off_track(TrackKey::new(FIRST, 9), 61);

    assert!(mixer.add_voice_for(SECOND, pcm(SHARED_TRACK, 70)));

    assert_eq!(direct_sound_at(&mixer, 0).midi_key(), 60);
    assert_eq!(direct_sound_at(&mixer, 1).midi_key(), 70);
}

#[test]
fn cgb_equal_priority_orders_owners_before_indices() {
    let mut refused = Mixer::default();
    assert!(refused.add_cgb_voice_for(FIRST, tied_cgb(5)));
    assert!(!refused.add_cgb_voice_for(SECOND, tied_cgb(SHARED_TRACK)));
    assert_eq!(cgb_at(&refused, CgbChannelNumber::Square1).track(), Some(5));

    let mut stolen = Mixer::default();
    assert!(stolen.add_cgb_voice_for(SECOND, tied_cgb(SHARED_TRACK)));
    assert!(stolen.add_cgb_voice_for(FIRST, tied_cgb(5)));
    assert_eq!(cgb_at(&stolen, CgbChannelNumber::Square1).track(), Some(5));
}

#[test]
fn cgb_equal_priority_displaces_its_own_owner_and_index() {
    let mut mixer = Mixer::default();
    assert!(mixer.add_cgb_voice_for(SECOND, tied_cgb(2)));
    assert!(mixer.add_cgb_voice_for(SECOND, tied_cgb(2)));
}

#[test]
fn a_replacement_keeps_the_new_owner_for_later_track_operations() {
    let mut mixer = Mixer::default();
    assert!(mixer.add_cgb_voice_for(SECOND, tied_cgb(SHARED_TRACK)));
    assert!(mixer.add_cgb_voice_for(FIRST, tied_cgb(SHARED_TRACK)));

    mixer.note_off_track(TrackKey::new(SECOND, SHARED_TRACK), KEY);
    assert!(!cgb_at(&mixer, CgbChannelNumber::Square1).is_stopping());

    mixer.note_off_track(TrackKey::new(FIRST, SHARED_TRACK), KEY);
    assert!(cgb_at(&mixer, CgbChannelNumber::Square1).is_stopping());
}
