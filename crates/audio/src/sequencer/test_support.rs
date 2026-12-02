//! Shared song and track fixtures for the sequencer test modules.

use std::sync::Arc;

use super::*;
use crate::envelope::Adsr;
use crate::sample::WaveData;
use crate::song::ToneData;

fn unity_freq() -> u32 {
    (1 << pitch::FRAC_BITS) / pitch::DIV_FREQ
}

/// Reference key this test module builds voices around.
const TEST_REFERENCE_KEY: u8 = 60;

/// Shift used to both probe and invert [`pitch::midi_key_to_freq`]'s
/// fixed-point ratio in [`test_song`], trading ratio precision for
/// staying within its public interface.
const FREQUENCY_PROBE_SHIFT: u32 = 20;

#[expect(
    clippy::cast_possible_truncation,
    reason = "the reciprocal wave frequency is well within u32 for these inputs"
)]
fn unity_wave_freq() -> u32 {
    let ratio60 = pitch::midi_key_to_freq(1 << FREQUENCY_PROBE_SHIFT, TEST_REFERENCE_KEY, 0);
    ((u64::from(unity_freq()) << FREQUENCY_PROBE_SHIFT) / u64::from(ratio60)) as u32
}

/// A voicegroup with one loud, long, flat-envelope instrument at unity
/// pitch for [`TEST_REFERENCE_KEY`].
pub(super) fn test_song(tracks: Vec<Vec<Event>>, tempo: u16) -> Song {
    let wave = Arc::new(WaveData::one_shot(
        unity_wave_freq(),
        vec![100; SAMPLES_PER_FRAME * 4],
    ));
    let voices = vec![Instrument::DirectSound(ToneData::new(wave, Adsr::flat()))];
    Song::new(voices, tracks, tempo)
}

/// [`test_song`] with a looping sample, so only a gate or release can retire
/// the voice and the sample's end never can.
pub(super) fn looping_test_song(tracks: Vec<Vec<Event>>, tempo: u16) -> Song {
    let wave = Arc::new(WaveData::looping(
        unity_wave_freq(),
        0,
        vec![100; SAMPLES_PER_FRAME],
    ));
    let voices = vec![Instrument::DirectSound(ToneData::new(wave, Adsr::flat()))];
    Song::new(voices, tracks, tempo)
}

pub(super) fn apply_test_event(seq: &mut Sequencer, track_id: usize, event: &Event) {
    let Sequencer {
        song,
        tracks,
        mixer,
        tempo,
        mem_acc,
        ..
    } = seq;
    Sequencer::handle_event(
        song,
        &mut tracks[track_id],
        mixer,
        track_id,
        tempo,
        mem_acc,
        event,
    );
}

pub(super) fn tied_note(key: u8) -> Event {
    Event::Note {
        key,
        velocity: 127,
        gate: 0,
    }
}

pub(super) fn render_frames(seq: &mut Sequencer, frames: usize) {
    let mut output = vec![0.0; Sequencer::FRAME_SAMPLES];
    for _ in 0..frames {
        seq.render_frame(&mut output);
    }
}

pub(super) fn direct_sound(sample: i8) -> Instrument {
    Instrument::DirectSound(ToneData::new(
        Arc::new(WaveData::one_shot(
            1 << 20,
            vec![sample; SAMPLES_PER_FRAME * 4],
        )),
        Adsr::flat(),
    ))
}
