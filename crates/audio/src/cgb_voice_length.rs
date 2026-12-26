use super::fixture::*;
use super::*;
use crate::pitch::SAMPLES_PER_FRAME;
use crate::psg::{FrameClocks, FrameSequencer};

/// Drives one voice through the mixer's per-frame sequence on an explicitly
/// seeded frame sequencer.
struct Rig {
    sequencer: FrameSequencer,
    clocks: FrameClocks,
}

impl Rig {
    fn at_step(step: u8) -> Self {
        Self {
            sequencer: FrameSequencer::at_step(step),
            clocks: FrameClocks::with_capacity(4, 8, 2),
        }
    }

    fn frame(&mut self, voice: &mut CgbVoice) -> Vec<StereoAcc> {
        self.sequencer
            .advance_clocks_into(SAMPLES_PER_FRAME, &mut self.clocks);
        voice.set_sequencer_step(self.clocks.start_step);
        voice.begin_frame(false);
        let mut acc = vec![(0, 0); SAMPLES_PER_FRAME];
        voice.render_clocked(
            &mut acc,
            &self.clocks.sweep,
            &self.clocks.length,
            &self.clocks.envelope,
        );
        acc
    }
}

fn run(rig: &mut Rig, voice: &mut CgbVoice, frames: usize) -> Vec<StereoAcc> {
    (0..frames).flat_map(|_| rig.frame(voice)).collect()
}

/// A hardware-written oracle. The reference (the same note with its length
/// disabled) supplies the waveform and its envelope gain at each sample; a
/// stopped channel holds the last sample it emitted while its duty position
/// keeps its place in time for the next register write to catch up
/// (`mgba/src/gb/audio.c:162-171,493-510,781-789`). `playing` lists the
/// half-open sample ranges the channel was run for before each stop. A square
/// stopped by its length clock was run to the expiry sample first
/// (`mgba/src/gb/audio.c:649-657,678-684`), so its range ends one past the
/// expiry; a noise channel is not (`0x7` leaves out channel 4's `0x8`), so its
/// range ends at the expiry.
fn written_oracle(
    reference: &[StereoAcc],
    playing: &[(usize, usize)],
    total: usize,
) -> Vec<StereoAcc> {
    let mut held = (0, 0);
    (0..total)
        .map(|sample| {
            if playing
                .iter()
                .any(|&(from, to)| (from..to).contains(&sample))
            {
                held = reference[sample];
            }
            held
        })
        .collect()
}

fn square(channel: CgbChannelNumber, adsr: CgbAdsr, length: u8) -> CgbVoice {
    let sweep = (channel == CgbChannelNumber::Square1).then_some(0x08);
    square_voice_with_adsr(channel, sweep, adsr, TestNote::default()).with_length(length)
}

fn noise(width_selector: u8, length: u8) -> CgbVoice {
    noise_voice(CgbAdsr::flat(), width_selector, TestNote::default()).with_length(length)
}

const SQUARES: [CgbChannelNumber; 2] = [CgbChannelNumber::Square1, CgbChannelNumber::Square2];
/// Length 48 loads 16; the note's first pitch write enables the counter on an
/// even step (15); the 15th 256 Hz clock from the seeded step-6 epoch lands
/// on global sample 783 (clocks at 52, 104, 156, 209, ... on steps 0, 2, 4, 6).
const CUT_LENGTH: u8 = 48;
const CUT_SAMPLE: usize = 783;
const CUT_FRAMES: usize = 8;
/// Length 60 loads 4, 3 after the enable edge, and the 3rd clock is sample 156.
const TIED_LENGTH: u8 = 60;
const FIRST_EXPIRY: usize = 156;
const SECOND_FRAME_START: usize = SAMPLES_PER_FRAME;
/// The reloaded 63 counts out on the 63rd clock from sample 224.
const RELOADED_EXPIRY: usize = 3501;
const TIED_FRAMES: usize = 17;

fn tied_adsr() -> CgbAdsr {
    CgbAdsr {
        attack: 0,
        decay: 1,
        sustain: 15,
        release: 0,
    }
}

/// `CgbSound` stores `(duty << 6) + length` into `NRx1` (`m4a.c:1001`), and
/// that one write sets both the duty and the length (`mgba/src/gb/audio.c:885-888`).
/// An extracted nonzero length carries its `0x80` bit (`0x80 | 0x30 = 0xB0`),
/// so the helper's duty 2 plus 0xB0 stores 0x30 in the 8-bit register: duty 0,
/// 16 counts. Same register as a duty-0 voice with length 0x30.
#[test]
fn an_encoded_square_length_rewrites_the_duty_bits_of_its_nrx1_store() {
    for channel in SQUARES {
        let mut encoded = square(channel, CgbAdsr::flat(), 0xB0);
        let note = TestNote::default();
        let sweep = (channel == CgbChannelNumber::Square1).then_some(0x08);
        let mut register_equivalent = CgbVoice::square(
            channel,
            0,
            sweep,
            CgbAdsr::flat(),
            note.note_key,
            note.fine_pitch,
            note.track_right,
            note.track_left,
            note.velocity,
            note.gate_time,
            note.played_key,
            note.track,
            note.rhythm_pan,
            note.echo_volume,
            note.echo_length,
        )
        .with_length(0x30);
        let a = run(&mut Rig::at_step(6), &mut encoded, 2);
        let b = run(&mut Rig::at_step(6), &mut register_equivalent, 2);
        assert_eq!(
            a, b,
            "{channel:?}: NRx1 = 0x80 + 0xB0 = 0x30 must play duty 0, as the duty-0/length-0x30 voice does"
        );
    }
}

#[test]
fn a_square_note_cut_by_its_length_holds_its_last_output() {
    for channel in SQUARES {
        let reference = run(
            &mut Rig::at_step(6),
            &mut square(channel, CgbAdsr::flat(), 0),
            CUT_FRAMES,
        );
        let mut voice = square(channel, CgbAdsr::flat(), CUT_LENGTH);
        let rendered = run(&mut Rig::at_step(6), &mut voice, CUT_FRAMES);

        assert_eq!(
            rendered,
            written_oracle(
                &reference,
                &[(0, CUT_SAMPLE + 1)],
                CUT_FRAMES * SAMPLES_PER_FRAME
            ),
            "{channel:?}"
        );
        assert!(
            reference[CUT_SAMPLE..]
                .windows(2)
                .any(|pair| pair[0] != pair[1]),
            "sanity: the uncut note keeps oscillating after the cut"
        );
        assert!(voice.is_length_stopped());
        assert!(voice.is_active(), "the counter does not retire the note");
        assert!(voice.is_end_tie_eligible());
    }
}

#[test]
fn a_noise_note_cut_by_its_length_holds_its_latch() {
    for width in [WIDE_NOISE, NARROW_NOISE] {
        let reference = run(&mut Rig::at_step(6), &mut noise(width, 0), CUT_FRAMES);
        let mut voice = noise(width, CUT_LENGTH);
        let rendered = run(&mut Rig::at_step(6), &mut voice, CUT_FRAMES);

        assert_eq!(
            rendered,
            written_oracle(
                &reference,
                &[(0, CUT_SAMPLE)],
                CUT_FRAMES * SAMPLES_PER_FRAME
            ),
            "width selector {width}"
        );
        assert!(voice.is_length_stopped());
        assert!(voice.is_active());
    }
}

#[test]
fn a_note_without_a_length_is_never_cut() {
    // Sixty-four counts would have expired long before 40 frames (209 clocks).
    for channel in SQUARES {
        let mut voice = square(channel, CgbAdsr::flat(), 0);
        run(&mut Rig::at_step(6), &mut voice, 40);
        assert!(!voice.is_length_stopped(), "{channel:?}");
    }
    let mut voice = noise(WIDE_NOISE, 0);
    run(&mut Rig::at_step(6), &mut voice, 40);
    assert!(!voice.is_length_stopped());
}

#[test]
fn a_tied_square_outlives_its_first_count_until_a_volume_write_reloads_it() {
    for channel in SQUARES {
        let reference = run(
            &mut Rig::at_step(6),
            &mut square(channel, tied_adsr(), 0),
            TIED_FRAMES,
        );
        let mut voice = square(channel, tied_adsr(), TIED_LENGTH);
        let rendered = run(&mut Rig::at_step(6), &mut voice, TIED_FRAMES);

        // The decay-to-sustain store at frame 1's pass triggers the zero
        // counter back to 63, which counts out again at sample 3501; the
        // sustain refresh writes nothing, so nothing revives it after.
        let expected = written_oracle(
            &reference,
            &[
                (0, FIRST_EXPIRY + 1),
                (SECOND_FRAME_START, RELOADED_EXPIRY + 1),
            ],
            TIED_FRAMES * SAMPLES_PER_FRAME,
        );
        let mismatch = rendered.iter().zip(&expected).position(|(a, b)| a != b);
        assert_eq!(mismatch, None, "{channel:?}");
        assert!(voice.is_length_stopped());
        assert!(voice.is_end_tie_eligible(), "the tie stays held throughout");
    }
}

#[test]
fn a_same_value_live_volume_write_reloads_the_stopped_counter_from_zero() {
    for channel in SQUARES {
        let flat_reference = run(
            &mut Rig::at_step(6),
            &mut square(channel, CgbAdsr::flat(), 0),
            TIED_FRAMES,
        );
        let mut voice = square(channel, CgbAdsr::flat(), TIED_LENGTH);
        let mut rig = Rig::at_step(6);
        let mut rendered = rig.frame(&mut voice);
        assert!(voice.is_length_stopped(), "expired inside frame 0");
        // A pitch-only write stores NRx4 without a trigger.
        voice.set_track_pitch(0, 0);
        rendered.extend(rig.frame(&mut voice));
        assert!(voice.is_length_stopped(), "a pitch write does not revive");
        // The live write at frame 2's start (step 7, odd) reloads the full 64.
        voice.set_track_volume(FULL_TRACK_VOLUME, FULL_TRACK_VOLUME);
        rendered.extend(run(&mut rig, &mut voice, TIED_FRAMES - 2));

        assert_eq!(
            rendered,
            written_oracle(
                &flat_reference,
                // The pitch write at frame 1's start re-latches the held sample
                // at that moment's duty position (one refresh sample).
                &[
                    (0, FIRST_EXPIRY + 1),
                    (SECOND_FRAME_START, SECOND_FRAME_START + 1),
                    (2 * SAMPLES_PER_FRAME, 3762 + 1),
                ],
                TIED_FRAMES * SAMPLES_PER_FRAME,
            ),
            "{channel:?}"
        );
    }
}

fn wave(adsr: CgbAdsr, length: u8) -> CgbVoice {
    wave_voice_with_adsr(adsr, false, TestNote::unmodulated()).with_length(length)
}

/// Raw wave length 240 loads `256 - 240 = 16` into `NR31` (`mgba/src/gb/audio.c:255-258`);
/// the first pass's enable edge leaves 15 on an even step, so the 15th 256 Hz
/// clock from the seeded epoch (sample 783, like [`CUT_LENGTH`]) stops it.
const WAVE_CUT_LENGTH: u8 = 240;
/// Raw wave length 252 loads 4, 3 after the enable edge: sample 156 again.
const WAVE_TIED_LENGTH: u8 = 252;

/// The wave oracle: a stopped channel presents the latch its last clock left,
/// which is the sample the reference emits at the stop
/// (`mgba/src/gb/audio.c:246-253,768-774`).
fn wave_held_oracle(reference: &[StereoAcc], stop: usize, total: usize) -> Vec<StereoAcc> {
    (0..total)
        .map(|sample| reference[sample.min(stop)])
        .collect()
}

#[test]
fn a_wave_note_cut_by_its_length_holds_its_latch() {
    let reference = run(
        &mut Rig::at_step(6),
        &mut wave(CgbAdsr::flat(), 0),
        CUT_FRAMES,
    );
    let mut voice = wave(CgbAdsr::flat(), WAVE_CUT_LENGTH);
    let rendered = run(&mut Rig::at_step(6), &mut voice, CUT_FRAMES);

    assert_eq!(
        rendered,
        wave_held_oracle(&reference, CUT_SAMPLE, CUT_FRAMES * SAMPLES_PER_FRAME)
    );
    assert!(
        reference[CUT_SAMPLE..]
            .windows(2)
            .any(|pair| pair[0] != pair[1]),
        "sanity: the uncut note keeps oscillating after the cut"
    );
    assert_eq!(voice.length_counter().remaining(), 0);
    assert!(voice.is_length_stopped());
    assert!(voice.is_active(), "the counter does not retire the note");
    assert!(voice.is_end_tie_eligible());
}

#[test]
fn a_wave_note_without_a_length_is_never_cut() {
    // Without the enable bit the loaded 256 steps never count.
    let mut voice = wave(CgbAdsr::flat(), 0);
    run(&mut Rig::at_step(6), &mut voice, 100);
    assert_eq!(voice.length_counter().remaining(), 256);
    assert!(!voice.length_counter().is_enabled());
    assert!(!voice.is_length_stopped());
}

#[test]
fn a_wave_counter_runs_the_full_256_steps() {
    // Raw length 1 loads 255 and the enable edge takes it to 254; a frame
    // holds about 4.3 length clocks, so a 64-step counter would stop within
    // 15 frames and this one runs on until about frame 60.
    let mut voice = wave(CgbAdsr::flat(), 1);
    let mut rig = Rig::at_step(6);
    run(&mut rig, &mut voice, 50);
    assert!(!voice.is_length_stopped(), "254 counts outlast 50 frames");
    assert!(voice.length_counter().remaining() > 30);
    run(&mut rig, &mut voice, 20);
    assert!(voice.is_length_stopped(), "and run out by frame 70");
}

#[test]
fn a_tied_wave_is_not_retriggered_by_later_writes_after_its_count() {
    // `CgbSound` triggers a wave only on the note's first pass and clears
    // `n4` bit 7 after it (`m4a.c:1213-1216`), so the decay-to-sustain store,
    // a live volume write, and a pitch write never revive the counter the way
    // they revive a square's.
    let write = |voice: &mut CgbVoice, rig: &mut Rig| -> Vec<StereoAcc> {
        let mut rendered = run(rig, voice, 2);
        voice.set_track_volume(MAX_TRACK_VOLUME, MAX_TRACK_VOLUME);
        voice.set_track_pitch(0, 0);
        rendered.extend(run(rig, voice, TIED_FRAMES - 2));
        rendered
    };
    let reference = write(&mut wave(tied_adsr(), 0), &mut Rig::at_step(6));
    let mut voice = wave(tied_adsr(), WAVE_TIED_LENGTH);
    let rendered = write(&mut voice, &mut Rig::at_step(6));

    let expected = wave_held_oracle(&reference, FIRST_EXPIRY, TIED_FRAMES * SAMPLES_PER_FRAME);
    let mismatch = rendered.iter().zip(&expected).position(|(a, b)| a != b);
    assert_eq!(mismatch, None);
    assert_eq!(voice.length_counter().remaining(), 0);
    assert!(voice.is_length_stopped());
    assert!(voice.is_end_tie_eligible(), "the tie stays held throughout");
}

#[test]
fn a_wave_first_pass_loads_the_256_step_length_and_clocks_the_enable_edge() {
    // Raw 255 loads 1; the enable edge empties it on an even step and the same
    // pass's trigger reloads 256, less the owed extra clock
    // (`m4a.c:1013-1018,1201-1216`; `mgba/src/gb/audio.c:300-313`).
    for (step, remaining) in [(6, 255), (5, 1)] {
        let mut voice = wave(CgbAdsr::flat(), 255);
        first_pass(&mut voice, step);
        assert_eq!(voice.length_counter().remaining(), remaining, "step {step}");
        assert!(voice.length_counter().is_enabled());
        assert!(!voice.is_length_stopped());
    }
}

#[test]
fn the_idle_off_write_leaves_a_wave_counter_alone() {
    // `CgbOscOff(3)` writes only `NR30` (`m4a.c:869-871`).
    let mut voice = wave(CgbAdsr::flat(), WAVE_TIED_LENGTH);
    run(&mut Rig::at_step(6), &mut voice, 1);
    assert!(voice.is_length_stopped());
    voice.apply_hardware_off_write();
    assert_eq!(voice.length_counter().remaining(), 0);
    assert!(voice.length_counter().is_enabled());
    assert!(voice.is_length_stopped());
}

#[test]
fn a_wave_replacement_inherits_the_enable_bit_so_its_load_is_not_clocked_again() {
    let mut predecessor = wave(CgbAdsr::flat(), WAVE_TIED_LENGTH);
    run(&mut Rig::at_step(6), &mut predecessor, 1);
    let mut replacement = wave(CgbAdsr::flat(), WAVE_TIED_LENGTH);
    replacement.carry_hardware_state_from(&predecessor);
    first_pass(&mut replacement, 6);
    assert_eq!(replacement.length_counter().remaining(), 4);
}

fn first_pass(voice: &mut CgbVoice, step: u8) {
    voice.set_sequencer_step(step);
    voice.begin_frame(false);
}

#[test]
fn a_first_pass_loads_the_length_and_the_enable_edge_clocks_it_on_an_even_step() {
    for (step, remaining) in [(6, 3), (5, 4)] {
        let mut voice = square(CgbChannelNumber::Square2, CgbAdsr::flat(), TIED_LENGTH);
        first_pass(&mut voice, step);
        assert_eq!(voice.length_counter().remaining(), remaining, "step {step}");
        assert!(voice.length_counter().is_enabled());
    }
}

#[test]
fn the_pitch_write_can_stop_a_length_one_note_before_its_trigger_reloads_it() {
    // NRx1 loads 1; the pitch block's NRx4 enable edge clocks it to zero on an
    // even step; the following trigger reloads 63 (`m4a.c:1001,1197-1226`).
    let mut even = square(CgbChannelNumber::Square2, CgbAdsr::flat(), 63);
    first_pass(&mut even, 6);
    assert_eq!(even.length_counter().remaining(), 63);
    assert!(!even.is_length_stopped(), "the trigger plays it again");

    let mut odd = square(CgbChannelNumber::Square2, CgbAdsr::flat(), 63);
    first_pass(&mut odd, 5);
    assert_eq!(odd.length_counter().remaining(), 1);
}

#[test]
fn a_replacement_inherits_the_enable_bit_so_its_load_is_not_clocked_again() {
    let mut predecessor = square(CgbChannelNumber::Square2, CgbAdsr::flat(), TIED_LENGTH);
    let mut rig = Rig::at_step(6);
    run(&mut rig, &mut predecessor, 1);
    assert!(predecessor.length_counter().is_enabled());

    let mut replacement = square(CgbChannelNumber::Square2, CgbAdsr::flat(), TIED_LENGTH);
    replacement.carry_hardware_state_from(&predecessor);
    assert_eq!(
        replacement.length_counter(),
        predecessor.length_counter(),
        "the hardware count survives until the new NRx1 store"
    );
    first_pass(&mut replacement, 6);
    assert_eq!(replacement.length_counter().remaining(), 4);

    let mut fresh = square(CgbChannelNumber::Square2, CgbAdsr::flat(), TIED_LENGTH);
    first_pass(&mut fresh, 6);
    assert_eq!(fresh.length_counter().remaining(), 3);
}

#[test]
fn a_cancelled_replacement_never_stores_its_length() {
    let mut predecessor = square(CgbChannelNumber::Square2, CgbAdsr::flat(), TIED_LENGTH);
    run(&mut Rig::at_step(6), &mut predecessor, 1);
    let mut replacement = square(CgbChannelNumber::Square2, CgbAdsr::flat(), 1);
    replacement.carry_hardware_state_from(&predecessor);
    replacement.note_off();
    first_pass(&mut replacement, 6);
    assert_eq!(replacement.length_counter(), predecessor.length_counter());
}

#[test]
fn the_idle_off_write_disables_the_counter_and_reloads_only_a_zero_count() {
    let mut running = square(CgbChannelNumber::Square2, CgbAdsr::flat(), TIED_LENGTH);
    first_pass(&mut running, 6);
    running.apply_hardware_off_write();
    assert!(!running.length_counter().is_enabled());
    assert_eq!(running.length_counter().remaining(), 3);

    let mut expired = square(CgbChannelNumber::Square2, CgbAdsr::flat(), TIED_LENGTH);
    run(&mut Rig::at_step(6), &mut expired, 1);
    assert!(expired.is_length_stopped());
    expired.apply_hardware_off_write();
    assert_eq!(expired.length_counter().remaining(), 64);
    assert!(!expired.is_length_stopped());
}

#[test]
fn a_tied_noise_note_restarts_at_the_reloading_write_and_holds_between_counts() {
    // A trigger restarts the LFSR, so the revived stream is not a continuation
    // of the pre-stop one; the held latch is what the stopped gaps show.
    let mut voice =
        noise_voice(tied_adsr(), WIDE_NOISE, TestNote::default()).with_length(TIED_LENGTH);
    let rendered = run(&mut Rig::at_step(6), &mut voice, TIED_FRAMES);
    let constant = |range: std::ops::Range<usize>| rendered[range].windows(2).all(|p| p[0] == p[1]);

    assert!(!constant(0..FIRST_EXPIRY), "plays until the first expiry");
    assert!(
        constant(FIRST_EXPIRY..SECOND_FRAME_START),
        "holds between counts"
    );
    assert!(
        !constant(SECOND_FRAME_START..RELOADED_EXPIRY),
        "the reload plays again"
    );
    assert!(
        constant(RELOADED_EXPIRY..TIED_FRAMES * SAMPLES_PER_FRAME),
        "holds after the second expiry"
    );
    assert!(voice.is_active());
}

#[test]
fn a_pitch_write_to_a_stopped_square_refreshes_its_held_sample() {
    // A register write runs the stopped channel's duty index up to date and
    // re-latches `duty[index] * volume` (`mgba/src/gb/audio.c:162-171,493-501,916-918`).
    for channel in SQUARES {
        let reference = run(
            &mut Rig::at_step(6),
            &mut square(channel, CgbAdsr::flat(), 0),
            2,
        );
        assert_ne!(
            reference[FIRST_EXPIRY - 1],
            reference[SECOND_FRAME_START],
            "sanity: the duty position moved while the channel was stopped"
        );
        let mut voice = square(channel, CgbAdsr::flat(), TIED_LENGTH);
        let mut rig = Rig::at_step(6);
        rig.frame(&mut voice);
        assert!(voice.is_length_stopped());
        voice.set_track_pitch(0, 0);
        let second = rig.frame(&mut voice);
        assert_eq!(second[0], reference[SECOND_FRAME_START], "{channel:?}");
    }
}

#[test]
fn a_pitch_changing_write_to_a_stopped_square_latches_its_pre_high_byte_sample() {
    // `NR13`'s catch-up runs the stopped channel at the old rate, `NR14`'s at
    // the intermediate (new low byte, old high bits) rate, and the latch
    // happens before the high byte is stored; nothing runs the stopped
    // channel afterwards (`mgba/src/gb/audio.c:162-171,219-224,493-501`).
    fn held_square(voice: &CgbVoice) -> SquareChannel {
        match &voice.oscillator {
            Oscillator::Square(square) => square.clone(),
            _ => unreachable!("a square voice"),
        }
    }
    let mut post_store_cases = Vec::new();
    for channel in SQUARES {
        for key_m in -24..=24 {
            for idle_frames in 1..=40 {
                let mut voice = square(channel, CgbAdsr::flat(), TIED_LENGTH);
                let mut rig = Rig::at_step(6);
                run(&mut rig, &mut voice, idle_frames);
                assert!(voice.is_length_stopped());
                let mut oracle = held_square(&voice);
                let old = oracle.frequency();
                voice.set_track_pitch(key_m, 0);
                rig.frame(&mut voice);
                assert!(voice.is_length_stopped());
                let new = held_square(&voice).frequency();
                // Settle at the old rate, retime to the intermediate, latch.
                oracle.held_level();
                oracle.retune_atomically((old & 0x700) | (new & 0xFF));
                let pre_store = oracle.held_level();
                let expected = (voice.frame_gain * i32::from(pre_store) * BIPOLAR_SAMPLE_SCALE)
                    >> SAMPLE_GAIN_BITS;
                if voice.last_contribution.signal != expected {
                    post_store_cases.push((channel, key_m, idle_frames, old, new));
                }
            }
        }
    }
    assert!(
        post_store_cases.is_empty(),
        "{} cases latched the post-store sample, first {:?}",
        post_store_cases.len(),
        post_store_cases.first()
    );
}

#[test]
fn replacing_a_length_expired_noise_voice_keeps_its_held_latch() {
    // A stopped channel 4 is not run before the replacement's `NR43` writes
    // (`mgba/src/gb/audio.c:602-644`), and its trigger keeps the latch (`:371-383`).
    for width in [WIDE_NOISE, NARROW_NOISE] {
        for key in [24, 36, 48, 60, 72] {
            for frames in 1..=CUT_FRAMES {
                let note = TestNote::at_key(key);
                let mut predecessor =
                    noise_voice(CgbAdsr::flat(), width, note).with_length(TIED_LENGTH);
                let mut rig = Rig::at_step(6);
                run(&mut rig, &mut predecessor, frames);
                assert!(predecessor.is_length_stopped());
                let held = predecessor.noise_output_latch();

                let mut replacement = noise_voice(CgbAdsr::flat(), width, note);
                replacement.carry_hardware_state_from(&predecessor);
                rig.sequencer
                    .advance_clocks_into(SAMPLES_PER_FRAME, &mut rig.clocks);
                replacement.set_sequencer_step(rig.clocks.start_step);
                replacement.begin_frame(false);
                assert_eq!(
                    replacement.noise_output_latch(),
                    held,
                    "width {width} key {key} after {frames} frames"
                );
            }
        }
    }
}

#[test]
fn a_square_length_expiry_holds_the_latch_refreshed_at_its_expiry_sample() {
    // `GBAudioUpdateFrame` runs channels 0x7 up to the step's timestamp
    // before the length clock stops them (`mgba/src/gb/audio.c:649-657,493-501`),
    // so the held latch is the duty level at the expiry sample, not the one before.
    let voice_at = |channel, key, length| {
        let sweep = (channel == CgbChannelNumber::Square1).then_some(0x08);
        square_voice_with_adsr(channel, sweep, CgbAdsr::flat(), TestNote::at_key(key))
            .with_length(length)
    };
    for channel in SQUARES {
        let (key, reference) = (40..=100)
            .map(|key| {
                (
                    key,
                    run(&mut Rig::at_step(6), &mut voice_at(channel, key, 0), 1),
                )
            })
            .find(|(_, r)| r[FIRST_EXPIRY - 1] != r[FIRST_EXPIRY])
            .expect("some key steps its duty level at the expiry sample");
        let mut voice = voice_at(channel, key, TIED_LENGTH);
        let rendered = run(&mut Rig::at_step(6), &mut voice, 1);
        assert!(voice.is_length_stopped());
        assert_eq!(
            rendered[..FIRST_EXPIRY],
            reference[..FIRST_EXPIRY],
            "{channel:?}"
        );
        assert_eq!(
            rendered[FIRST_EXPIRY],
            reference[FIRST_EXPIRY],
            "{channel:?} key {key}: ref[155]={:?}",
            reference[FIRST_EXPIRY - 1]
        );
    }
}

#[test]
fn a_noise_length_expiry_holds_the_latch_of_the_sample_before_it() {
    // Unlike the squares and the wave, channel 4 is not run to the expiry
    // timestamp: `GBAudioUpdateFrame` passes `0x7` (`mgba/src/gb/audio.c:657`)
    // and channel 4's run is gated on `0x8` (`:585`), so the length clock
    // stops it holding the latch of its last run, the sample before.
    for width in [WIDE_NOISE, NARROW_NOISE] {
        let voice_at = |key, length| {
            noise_voice(CgbAdsr::flat(), width, TestNote::at_key(key)).with_length(length)
        };
        let (key, reference) = (0..=127)
            .map(|key| (key, run(&mut Rig::at_step(6), &mut voice_at(key, 0), 1)))
            .find(|(_, r)| r[FIRST_EXPIRY - 1] != r[FIRST_EXPIRY])
            .expect("some key steps its noise level at the expiry sample");
        let mut voice = voice_at(key, TIED_LENGTH);
        let rendered = run(&mut Rig::at_step(6), &mut voice, 1);
        assert!(voice.is_length_stopped());
        assert_eq!(
            rendered[..FIRST_EXPIRY],
            reference[..FIRST_EXPIRY],
            "width {width} key {key}"
        );
        assert!(
            rendered[FIRST_EXPIRY..]
                .iter()
                .all(|&sample| sample == reference[FIRST_EXPIRY - 1]),
            "width {width} key {key}"
        );
    }
}

#[test]
fn a_wave_length_expiry_holds_the_latch_of_its_expiry_sample() {
    // The wave latch the expiry sample presents is held
    // (`mgba/src/gb/audio.c:649-657,768-774`); see `wave_held_oracle`.
    let voice_at = |key, length| {
        // An unmodulated track volume keeps the wave envelope inside `gCgb3Vol`;
        // the default full volume centres past it and mutes the channel.
        let note = TestNote {
            note_key: key,
            played_key: key,
            ..TestNote::unmodulated()
        };
        wave_voice_with_adsr(CgbAdsr::flat(), false, note).with_length(length)
    };
    let (key, reference) = (0..=127)
        .map(|key| (key, run(&mut Rig::at_step(6), &mut voice_at(key, 0), 1)))
        .find(|(_, r)| r[FIRST_EXPIRY - 1] != r[FIRST_EXPIRY])
        .expect("some key steps its wave level at the expiry sample");
    let mut voice = voice_at(key, WAVE_TIED_LENGTH);
    let rendered = run(&mut Rig::at_step(6), &mut voice, 1);
    assert!(voice.is_length_stopped());
    assert_eq!(
        rendered,
        wave_held_oracle(&reference, FIRST_EXPIRY, SAMPLES_PER_FRAME),
        "key {key}"
    );
}

#[test]
fn a_square_length_expiry_latches_before_a_coincident_sweep_retune() {
    // `GBAudioUpdateFrame` runs the channels to the frame event (`mgba/src/gb/audio.c:657`)
    // before it steps the sweep and then the length clock (`:663-691`), so a
    // sweep that retunes channel 1 at the expiry sample does not move the
    // latch: it is the duty level at the pre-sweep frequency. Length 61 on a
    // step-6 epoch expires at sample 104, where the first sweep clock lands.
    //
    // No sounding sweep and key here both steps the pre-sweep duty level at
    // the expiry sample and has the retune move it there, so two fixtures pin
    // the two ways to get the latch wrong: one where the expiry sample's level
    // differs from the sample before it (holding that earlier sample fails),
    // and one where the retune moves the expiry sample's level (latching
    // after the retune fails). Each requires the sweep to act first at the
    // expiry sample and to leave the channel sounding.
    const COINCIDENT_EXPIRY: usize = 104;
    let voice_at = |key, sweep, length| {
        square_voice_with_adsr(
            CgbChannelNumber::Square1,
            Some(sweep),
            CgbAdsr::flat(),
            TestNote::at_key(key),
        )
        .with_length(length)
    };
    let fixtures = || {
        (0x11..=0x17)
            .flat_map(|sweep| (40..=110).map(move |key| (key, sweep)))
            .map(|(key, sweep)| {
                (
                    key,
                    sweep,
                    run(&mut Rig::at_step(6), &mut voice_at(key, sweep, 0), 1),
                    run(&mut Rig::at_step(6), &mut voice_at(key, 0x08, 0), 1),
                )
            })
            .filter(|(_, _, swept, unswept)| {
                swept[..COINCIDENT_EXPIRY] == unswept[..COINCIDENT_EXPIRY]
                    && swept[COINCIDENT_EXPIRY] != (0, 0)
            })
    };
    let duty_step = fixtures()
        .find(|(_, _, _, unswept)| unswept[COINCIDENT_EXPIRY] != unswept[COINCIDENT_EXPIRY - 1])
        .expect("some sweep and key step the duty level at the coincident expiry");
    let retune_step = fixtures()
        .find(|(_, _, swept, unswept)| swept[COINCIDENT_EXPIRY] != unswept[COINCIDENT_EXPIRY])
        .expect("some sweep and key have the retune move the level at the coincident expiry");

    for (key, sweep, swept, unswept) in [duty_step, retune_step] {
        let mut voice = voice_at(key, sweep, 61);
        let rendered = run(&mut Rig::at_step(6), &mut voice, 1);
        assert!(voice.is_length_stopped(), "key {key} sweep {sweep:#04x}");
        assert_eq!(
            rendered[..COINCIDENT_EXPIRY],
            swept[..COINCIDENT_EXPIRY],
            "key {key} sweep {sweep:#04x}"
        );
        assert!(
            rendered[COINCIDENT_EXPIRY..]
                .iter()
                .all(|&sample| sample == unswept[COINCIDENT_EXPIRY]),
            "key {key} sweep {sweep:#04x}: held {:?}, pre-sweep latch {:?}",
            rendered[COINCIDENT_EXPIRY],
            unswept[COINCIDENT_EXPIRY]
        );
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "the oracle's sample counts and step indices are small and non-negative"
)]
#[test]
fn a_stopped_squares_final_pitch_store_leaves_its_elapsed_time_for_a_later_sweep_retune() {
    // Whole duty steps move only at a register write's catch-up, which keeps
    // the time since the last step in samples (`mgba/src/gb/audio.c:162-171,493-501`).
    // The write's `NR14` stores the final frequency without stepping, and a
    // stopped channel's sweep then only rewrites the frequency
    // (`:657-669,965-979`), so the next write divides the unconsumed time by
    // the swept period. A length-stopped channel 1 keeps its sweep clocking.
    fn held_square(voice: &CgbVoice) -> &SquareChannel {
        voice.square_oscillator().expect("a square voice")
    }
    let one = f64::from(SquareChannel::STEP_PHASE);
    let rate = |frequency: u16| f64::from(SquareChannel::step_delta_at(frequency));
    let catch_up = |index: &mut u32, elapsed: &mut f64, frequency: u16| {
        let steps = (*elapsed * rate(frequency) / one).floor();
        *index += steps as u32;
        *elapsed -= steps * one / rate(frequency);
    };
    let written_frequency = |voice: &CgbVoice, key_m: i32| {
        let key =
            u8::try_from((i32::from(voice.identity.pitch_key) + key_m).max(0) % MIDI_KEY_COUNT)
                .expect("a MIDI key");
        voice.dac_correction.apply(midi_key_to_cgb_freq_reg(key, 0))
    };
    let (mut compared, mut eager_differs) = (0, 0);
    for sweep in [0x19, 0x1A, 0x29, 0x2A] {
        for (first_key, second_key) in [(30, -30), (-12, 24), (24, -6), (-30, 12)] {
            for idle_frames in 1..=3 {
                for sweep_frames in 1..=3 {
                    let mut voice = square_voice_with_adsr(
                        CgbChannelNumber::Square1,
                        Some(sweep),
                        CgbAdsr::flat(),
                        TestNote::default(),
                    )
                    .with_length(TIED_LENGTH);
                    let mut rig = Rig::at_step(6);
                    run(&mut rig, &mut voice, idle_frames);
                    assert!(voice.is_length_stopped(), "sweep {sweep:#04x}");

                    // The stopped channel's state as an upstream catch-up leaves it.
                    let stopped = held_square(&voice);
                    let rated = stopped.frequency();
                    let phase = f64::from(stopped.duty_phase());
                    let (mut index, mut elapsed) =
                        ((phase / one).floor() as u32, (phase % one) / rate(rated));
                    let first = written_frequency(&voice, first_key);
                    let intermediate = (rated & 0x700) | (first & 0xFF);
                    catch_up(&mut index, &mut elapsed, rated);
                    catch_up(&mut index, &mut elapsed, intermediate);
                    let mut eager = (index, elapsed);
                    catch_up(&mut eager.0, &mut eager.1, first);

                    voice.set_track_pitch(first_key, 0);
                    run(&mut rig, &mut voice, sweep_frames);
                    let elapsed_samples = (sweep_frames * SAMPLES_PER_FRAME) as f64;
                    elapsed += elapsed_samples;
                    eager.1 += elapsed_samples;

                    let swept = held_square(&voice).frequency();
                    let second = written_frequency(&voice, second_key);
                    let second_intermediate = (swept & 0x700) | (second & 0xFF);
                    for (index, elapsed) in
                        [(&mut index, &mut elapsed), (&mut eager.0, &mut eager.1)]
                    {
                        catch_up(index, elapsed, swept);
                        catch_up(index, elapsed, second_intermediate);
                    }
                    voice.set_track_pitch(second_key, 0);
                    rig.frame(&mut voice);
                    let latch = |index: u32| {
                        let level = held_square(&voice).level_at_step(index);
                        (voice.frame_gain * i32::from(level) * BIPOLAR_SAMPLE_SCALE)
                            >> SAMPLE_GAIN_BITS
                    };
                    assert!(voice.is_length_stopped());
                    assert_eq!(
                        voice.last_contribution.signal,
                        latch(index),
                        "sweep {sweep:#04x} keys {first_key}/{second_key} idle {idle_frames} swept {sweep_frames}"
                    );
                    compared += 1;
                    eager_differs += i32::from(latch(index) != latch(eager.0));
                }
            }
        }
    }
    assert!(compared > 0);
    assert!(
        eager_differs > 0,
        "no case separates a final store that consumes steps from one that defers them"
    );
}
