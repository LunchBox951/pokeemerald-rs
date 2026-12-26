//! Channel-3 wave-RAM rotation through replacement, retirement, and reload.

use std::sync::Arc;

use super::test_support::*;
use super::*;
use crate::cgb_envelope::CgbAdsr;
use crate::psg::WaveChannel;

const TRACK: usize = 0;
const KEY: u8 = 60;
const IDLE_FRAMES: usize = 3;
/// Whole wave-RAM steps one rendered frame advances at [`KEY`], unfixed.
const ROTATION_PER_FRAME: usize = 6;

/// Ascending then descending nibbles, so every rotation is distinct.
const RAMP_RAM: [u8; 16] = [
    0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x10,
];

fn wave_voice(id: &str, samples: [i8; 32]) -> CgbVoice {
    routed_wave_voice(id, samples, MAX_TRACK_VOLUME, MAX_TRACK_VOLUME)
}

fn routed_wave_voice(id: &str, samples: [i8; 32], vol_mr: u8, vol_ml: u8) -> CgbVoice {
    CgbVoice::wave(
        Arc::from(id),
        samples,
        CgbAdsr::flat(),
        false,
        KEY,
        0,
        vol_mr,
        vol_ml,
        TEST_VELOCITY,
        TIED_GATE_TIME,
        KEY,
        TRACK,
        0,
        0,
        0,
    )
}

fn ramp() -> [i8; 32] {
    WaveChannel::decode_wave_ram(&RAMP_RAM)
}

fn rotated_ramp() -> [i8; 32] {
    let mut samples = ramp();
    samples.rotate_left(ROTATION_PER_FRAME);
    samples
}

fn other_ramp() -> [i8; 32] {
    let mut samples = ramp();
    samples.reverse();
    samples
}

fn frame(mixer: &mut Mixer) -> Vec<f32> {
    let mut out = vec![0.0; SAMPLES_PER_FRAME * 2];
    mixer.mix_frame(&mut out);
    out
}

fn fresh_frame(samples: [i8; 32]) -> Vec<f32> {
    let mut mixer = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(mixer.add_cgb_voice(wave_voice("oracle", samples)));
    frame(&mut mixer)
}

fn sounding_mixer() -> Mixer {
    let mut mixer = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(mixer.add_cgb_voice(wave_voice("ramp-a", ramp())));
    frame(&mut mixer);
    mixer
}

/// A replacement keeps the rotation but holds the nibble the previous clock
/// removed until its first clock (`mgba/src/gb/audio.c:557-568`).
fn assert_continues_rotation(actual: &[f32]) {
    let oracle = fresh_frame(rotated_ramp());
    let first_clock = actual
        .iter()
        .position(|s| s.to_bits() != actual[0].to_bits())
        .expect("the first wave clock lands within one frame");
    assert!(first_clock > 0);
    assert_ne!(
        actual[0].to_bits(),
        oracle[0].to_bits(),
        "the retained latch is the removed nibble"
    );
    let bits = |samples: &[f32]| samples.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&actual[first_clock..]), bits(&oracle[first_clock..]));
}

#[test]
fn an_immediate_same_wave_replacement_keeps_the_rotation() {
    let mut mixer = sounding_mixer();
    assert!(mixer.add_cgb_voice(wave_voice("ramp-a", ramp())));
    let actual = frame(&mut mixer);
    assert_continues_rotation(&actual);
    assert_ne!(actual, fresh_frame(ramp()));
}

/// The output a wave channel holds once it stops clocking: the latch the
/// still-sounding mixer presents at its next sample
/// (`mgba/src/gb/audio.c:246-253,768-774`).
fn held_output() -> Vec<f32> {
    let mut continued = sounding_mixer();
    let held = frame(&mut continued)[..2].to_vec();
    assert!(
        held.iter().any(|&s| s != 0.0),
        "sanity: the held nibble is off-centre"
    );
    held
}

fn assert_frame_holds(actual: &[f32], held: &[f32]) {
    for (index, pair) in actual.chunks_exact(2).enumerate() {
        assert_eq!(pair, held, "sample {index} is the held latch");
    }
}

#[test]
fn a_retired_wave_slot_keeps_the_rotation_through_idle_frames() {
    let held = held_output();
    let mut mixer = sounding_mixer();
    mixer.note_off_track(TRACK, KEY);
    assert_frame_holds(&frame(&mut mixer), &held);
    for _ in 0..IDLE_FRAMES {
        assert_frame_holds(&frame(&mut mixer), &held);
    }
    assert!(mixer.add_cgb_voice(wave_voice("ramp-a", ramp())));
    let actual = frame(&mut mixer);
    assert_continues_rotation(&actual);
    assert_ne!(actual, fresh_frame(ramp()));
}

#[test]
fn a_stopped_wave_slot_keeps_the_rotation_through_idle_frames() {
    let held = held_output();
    let mut mixer = sounding_mixer();
    mixer.stop_track(TRACK);
    for _ in 0..IDLE_FRAMES {
        assert_frame_holds(&frame(&mut mixer), &held);
    }
    assert!(mixer.add_cgb_voice(wave_voice("ramp-a", ramp())));
    assert_continues_rotation(&frame(&mut mixer));
}

/// mGBA keeps mixing channel 3's held sample through NR51 after `NR30 = 0`
/// (`mgba/src/gb/audio.c:246-253,768-774`; `pokeemerald/src/m4a.c:869-871`),
/// so stopping a wave track must not step its output to zero.
#[test]
fn a_stopped_wave_slot_keeps_emitting_its_held_sample() {
    let held = held_output();
    let mut stopped = sounding_mixer();
    stopped.stop_track(TRACK);
    let idle = frame(&mut stopped);
    assert_eq!(
        idle[..2],
        held[..],
        "the first idle sample is the held latch"
    );
}

/// The off-write leaves NR51 alone, so the held sample reaches only the sides
/// the voice last committed.
#[test]
fn a_retired_wave_slot_holds_its_sample_on_the_committed_route_only() {
    let mut continued = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(continued.add_cgb_voice(routed_wave_voice("ramp-a", ramp(), MAX_TRACK_VOLUME, 0)));
    frame(&mut continued);
    let held = frame(&mut continued)[..2].to_vec();
    assert_eq!(held[0].to_bits(), 0, "sanity: the left side is not routed");
    assert_ne!(
        held[1].to_bits(),
        0,
        "sanity: the right side carries the nibble"
    );

    let mut stopped = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(stopped.add_cgb_voice(routed_wave_voice("ramp-a", ramp(), MAX_TRACK_VOLUME, 0)));
    frame(&mut stopped);
    stopped.stop_track(TRACK);
    assert_frame_holds(&frame(&mut stopped), &held);
}

/// A held level does not rotate the table: the next voice sees the head it
/// left when the wave stopped clocking.
#[test]
fn a_held_wave_slot_does_not_advance_its_rotation() {
    let mut mixer = sounding_mixer();
    mixer.stop_track(TRACK);
    for _ in 0..IDLE_FRAMES * 4 {
        frame(&mut mixer);
    }
    assert!(mixer.add_cgb_voice(wave_voice("ramp-a", ramp())));
    assert_continues_rotation(&frame(&mut mixer));
}

/// A changed asset reloads the unrotated table but keeps the held output
/// nibble until the first clock (`mgba/src/gb/audio.c:300-337`).
fn assert_reloads_after_first_clock(actual: &[f32], oracle: &[f32]) {
    let first_clock = actual
        .iter()
        .position(|s| s.to_bits() != actual[0].to_bits())
        .expect("the first wave clock lands within one frame");
    assert!(first_clock > 0);
    assert_ne!(
        actual[0].to_bits(),
        oracle[0].to_bits(),
        "the retained latch is the previous slot's nibble"
    );
    let bits = |samples: &[f32]| samples.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&actual[first_clock..]), bits(&oracle[first_clock..]));
}

#[test]
fn a_changed_wave_reloads_the_unrotated_table() {
    let mut mixer = sounding_mixer();
    assert!(mixer.add_cgb_voice(wave_voice("ramp-b", other_ramp())));
    assert_reloads_after_first_clock(&frame(&mut mixer), &fresh_frame(other_ramp()));
}

#[test]
fn a_changed_wave_id_reloads_even_with_identical_bytes() {
    let mut mixer = sounding_mixer();
    assert!(mixer.add_cgb_voice(wave_voice("ramp-copy", ramp())));
    let actual = frame(&mut mixer);
    assert_reloads_after_first_clock(&actual, &fresh_frame(ramp()));
    assert_ne!(actual, fresh_frame(rotated_ramp()));
}

/// A stopped wave slot keeps mixing its held sample (`mgba/src/gb/audio.c:246-253,768-774`)
/// that no later frame ever settles, so the literal output query reports it
/// while the finite-tail query `is_idle` does not (`Mixer::is_idle`'s doc).
#[test]
fn a_stopped_wave_slot_holding_a_nonzero_sample_is_not_silent() {
    let mut mixer = sounding_mixer();
    mixer.stop_track(TRACK);
    let idle = frame(&mut mixer);
    assert!(
        idle.iter().any(|&s| s != 0.0),
        "sanity: the held sample is still mixed"
    );
    assert!(mixer.has_held_wave_output());
    assert!(!mixer.is_silent(), "a nonzero held sample is output");
    assert!(
        mixer.is_idle(),
        "the held level is permanent, not a finite tail"
    );
    for _ in 0..IDLE_FRAMES * 4 {
        assert!(frame(&mut mixer).iter().any(|&s| s != 0.0));
        assert!(!mixer.is_silent(), "no idle frame settles the held level");
    }
}

/// Nibble 8 centres to zero, but the mixer outputs it with its midpoint
/// restored, as mGBA's unipolar channel does (`mgba/src/gb/audio.c:543-574`),
/// so a slot holding it still emits a nonzero level.
#[test]
fn a_stopped_wave_slot_holding_the_midpoint_nibble_is_not_silent() {
    let mut mixer = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(mixer.add_cgb_voice(wave_voice(
        "midpoint",
        WaveChannel::decode_wave_ram(&[0x88; 16])
    )));
    frame(&mut mixer);
    mixer.stop_track(TRACK);
    let idle = frame(&mut mixer);
    assert!(
        idle.iter().any(|&s| s != 0.0),
        "sanity: the held midpoint is still mixed"
    );
    assert!(mixer.has_held_wave_output());
    assert!(!mixer.is_silent(), "the held midpoint is output");
}

#[test]
fn a_retired_wave_slot_holding_a_nonzero_sample_is_not_silent() {
    let mut mixer = sounding_mixer();
    mixer.note_off_track(TRACK, KEY);
    for _ in 0..IDLE_FRAMES {
        frame(&mut mixer);
    }
    assert!(mixer.cgb_voices()[CgbChannelNumber::Wave.slot()].is_none());
    assert!(mixer.has_held_wave_output());
    assert!(!mixer.is_silent());
}

/// A retrigger re-latches the channel, so the vacated slot's stale level ends
/// when the new voice commits its initial trigger.
#[test]
fn a_new_wave_voice_takes_over_the_held_level() {
    let mut mixer = sounding_mixer();
    mixer.stop_track(TRACK);
    frame(&mut mixer);
    assert!(mixer.has_held_wave_output());
    assert!(mixer.add_cgb_voice(wave_voice("ramp-a", ramp())));
    frame(&mut mixer);
    assert!(
        !mixer.has_held_wave_output(),
        "the live voice owns the slot"
    );
    assert!(!mixer.is_idle());
    mixer.stop_track(TRACK);
    assert!(
        mixer.has_held_wave_output(),
        "its own off-write holds again"
    );
}

#[test]
fn a_wave_slot_that_never_sounded_holds_nothing() {
    let mut mixer = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(mixer.add_cgb_voice(wave_voice("ramp-a", ramp())));
    mixer.stop_track(TRACK);
    frame(&mut mixer);
    assert!(
        !mixer.has_held_wave_output(),
        "no committed trigger, no latch"
    );
    assert!(mixer.is_silent());
}

#[test]
fn a_held_wave_level_routed_to_no_side_is_silent() {
    let mut mixer = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(mixer.add_cgb_voice(routed_wave_voice("ramp-a", ramp(), 0, 0)));
    frame(&mut mixer);
    mixer.stop_track(TRACK);
    let idle = frame(&mut mixer);
    assert!(idle.iter().all(|&s| s == 0.0), "sanity: nothing is routed");
    assert!(!mixer.has_held_wave_output());
    assert!(mixer.is_silent());
}

/// A replacement that retires on its first pass jumps through `oscillator_off`
/// past the `CGB_CHANNEL_MO_VOL` NR51 write (`m4a.c:1053-1056,1205-1208`), so
/// the predecessor's held sample stays on the predecessor's route.
#[test]
fn a_first_pass_retiring_wave_replacement_keeps_the_predecessor_route() {
    let mut continued = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(continued.add_cgb_voice(routed_wave_voice("ramp-a", ramp(), 0, MAX_TRACK_VOLUME)));
    frame(&mut continued);
    let held = frame(&mut continued)[..2].to_vec();
    assert_ne!(
        held[0].to_bits(),
        0,
        "sanity: the left side carries the nibble"
    );
    assert_eq!(held[1].to_bits(), 0, "sanity: the right side is not routed");

    let mut replaced = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(replaced.add_cgb_voice(routed_wave_voice("ramp-a", ramp(), 0, MAX_TRACK_VOLUME)));
    frame(&mut replaced);
    let retiring = CgbVoice::wave(
        Arc::from("ramp-a"),
        ramp(),
        CgbAdsr {
            attack: 0,
            decay: 0,
            sustain: 0,
            release: 0,
        },
        false,
        KEY,
        0,
        0,
        0,
        TEST_VELOCITY,
        TIED_GATE_TIME,
        KEY,
        TRACK,
        0,
        0,
        0,
    );
    assert!(replaced.add_cgb_voice(retiring));
    let out = frame(&mut replaced);
    assert_eq!(
        replaced.voice_count(),
        0,
        "sanity: the replacement retired on its first pass"
    );
    assert_frame_holds(&out, &held);
}

/// A replacement that survives its first pass reaches the `CGB_CHANNEL_MO_VOL`
/// NR51 write (`m4a.c:1081-1082,1205-1208`), so its own route replaces the
/// predecessor's.
#[test]
fn a_surviving_wave_replacement_commits_its_own_route() {
    let mut mixer = Mixer::new(MAX_MASTER_VOLUME, 1);
    assert!(mixer.add_cgb_voice(routed_wave_voice("ramp-a", ramp(), 0, MAX_TRACK_VOLUME)));
    frame(&mut mixer);
    assert!(mixer.add_cgb_voice(routed_wave_voice("ramp-a", ramp(), MAX_TRACK_VOLUME, 0)));
    let out = frame(&mut mixer);
    assert_eq!(mixer.voice_count(), 1, "sanity: the replacement survived");
    assert!(
        out.chunks_exact(2).all(|pair| pair[0].to_bits() == 0),
        "the predecessor's left route is replaced"
    );
    assert!(
        out.chunks_exact(2).any(|pair| pair[1] != 0.0),
        "the replacement sounds on its own right route"
    );
}
