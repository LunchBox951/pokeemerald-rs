use super::fixture::*;
use super::*;
use crate::psg::{FrameClocks, FrameSequencer};

#[test]
fn a_trigger_stopped_square_keeps_its_duty_position_running() {
    const FRAME_SAMPLES: usize = 37;
    let mut muted = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(3, 1)),
        TestNote::at_key(120),
    );
    let mut free_running = muted.square_oscillator().expect("a square voice").clone();
    muted.begin_frame(false);
    let mut acc = vec![(0i32, 0i32); FRAME_SAMPLES];
    muted.render(&mut acc, &[]);
    assert!(
        acc.iter().all(|&sample| sample == (30, 30)),
        "the overflow stops the channel on the level its trigger latched",
    );
    for _ in 0..FRAME_SAMPLES {
        free_running.sample();
    }
    assert_eq!(
        muted
            .square_oscillator()
            .expect("a square voice")
            .duty_phase(),
        free_running.duty_phase(),
        "a muted frame must advance the duty position as a sounding one does",
    );
}

#[test]
fn square1_upward_sweep_overflow_is_born_muted_and_revives_on_a_safe_trigger() {
    // Overflow clears only the channel-enable bit (`m4a.c:1055-1058`, `gb/audio.c:180-186`).
    let high_key = 120;
    let safe_key = 48;
    for sweep_period in [0, 3] {
        let sweep = upward_sweep(sweep_period, 1);
        let mut muted = square_voice(
            CgbChannelNumber::Square1,
            Some(sweep),
            TestNote::at_key(high_key),
        );
        assert!(
            muted.is_active(),
            "the overflow mutes the hardware channel; the software voice keeps its slot"
        );
        let mut acc = vec![(0i32, 0i32); 8];
        muted.begin_frame(false);
        muted.render(&mut acc, &[]);
        assert!(
            acc.iter().all(|&sample| sample == (30, 30)),
            "a born-stopped channel holds its trigger's level from frame 0"
        );
        assert!(muted.hardware_muted && muted.sweep_held);

        muted.set_track_pitch(i32::from(safe_key) - i32::from(high_key), 0);
        muted.set_track_volume(FULL_TRACK_VOLUME, FULL_TRACK_VOLUME);
        muted.begin_frame(false);
        let mut revived = vec![(0i32, 0i32); 8];
        muted.render(&mut revived, &[]);
        assert!(
            revived.iter().any(|&(l, r)| l != 0 || r != 0),
            "a later safe trigger must revive the born-muted note"
        );
    }

    let mut normal = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(0, 1)),
        TestNote::at_key(safe_key),
    );
    let mut acc = vec![(0i32, 0i32); 8];
    normal.begin_frame(false);
    normal.render(&mut acc, &[]);
    assert!(
        acc.iter().any(|&(l, r)| l != 0 || r != 0),
        "a normal-frequency sweep note is audible from frame 0"
    );
}

#[test]
#[should_panic(expected = "square voice requires Square1 or Square2")]
fn square_voice_rejects_a_wave_channel() {
    let _ = square_voice(CgbChannelNumber::Wave, None, TestNote::default());
}

#[test]
#[should_panic(expected = "square voice requires Square1 or Square2")]
fn square_voice_rejects_a_noise_channel() {
    let _ = square_voice(CgbChannelNumber::Noise, None, TestNote::default());
}

#[test]
fn a_square2_voice_never_carries_a_sweep() {
    let sweeping = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(1, 1)),
        TestNote::at_key(0),
    );
    assert!(
        sweeping.sweep_frequency().is_some(),
        "sanity: channel 1 does take the sweep byte"
    );

    let square2 = square_voice(
        CgbChannelNumber::Square2,
        Some(upward_sweep(1, 1)),
        TestNote::at_key(0),
    );
    assert_eq!(
        square2.sweep_frequency(),
        None,
        "a Square2 voice must ignore a channel-1 sweep byte"
    );
}

fn low_freq_sweep_voice(sweep_byte: u8) -> CgbVoice {
    square_voice(
        CgbChannelNumber::Square1,
        Some(sweep_byte),
        TestNote::at_key(0),
    )
}

#[test]
fn idle_duty_retunes_at_each_sweep_tick_then_freezes_on_overflow() {
    const FRAME_SAMPLES: usize = 300;
    const TICK: usize = 100;
    const MAX_FRAMES_TO_OVERFLOW: usize = 400;

    let start = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(1, 1)),
        TestNote::at_key(0),
    );
    let phase = |voice: &CgbVoice| voice.square_oscillator().expect("square").duty_phase();

    let mut idle = start.clone();
    idle.advance_idle_duty(FRAME_SAMPLES, &[TICK]);
    let mut deferred = start.clone();
    assert!(deferred.oscillator.step_sweep_tick());
    deferred.oscillator.advance_silently(FRAME_SAMPLES);
    assert_eq!(phase(&idle), phase(&deferred));
    let mut eager = start.clone();
    eager.oscillator.advance_silently(TICK);
    assert!(eager.oscillator.step_sweep_tick());
    eager.oscillator.advance_silently(FRAME_SAMPLES - TICK);
    assert_ne!(
        phase(&idle),
        phase(&eager),
        "the catch-up must not be rated at each intermediate frequency"
    );
    let mut unswept = start.clone();
    unswept.advance_idle_duty(FRAME_SAMPLES, &[]);
    assert_ne!(
        phase(&idle),
        phase(&unswept),
        "the tick must retune the rate"
    );

    let mut overflowing = start;
    let mut frames = 0;
    while !overflowing.hardware_muted {
        assert!(frames < MAX_FRAMES_TO_OVERFLOW, "the sweep must overflow");
        overflowing.advance_idle_duty(FRAME_SAMPLES, &[TICK]);
        frames += 1;
    }
    let frozen_frequency = overflowing.sweep_frequency();
    let mut free_running = overflowing.clone();
    free_running.oscillator.advance_silently(FRAME_SAMPLES);
    overflowing.advance_idle_duty(FRAME_SAMPLES, &[TICK]);
    assert_eq!(overflowing.sweep_frequency(), frozen_frequency);
    assert_eq!(phase(&overflowing), phase(&free_running));
}

fn sweep_frequency_after(sweep_byte: u8, len: usize, schedule: &[usize]) -> u16 {
    let mut voice = low_freq_sweep_voice(sweep_byte);
    voice.begin_frame(false);
    let ticks: Vec<usize> = schedule.iter().copied().filter(|&t| t < len).collect();
    let mut acc = vec![(0i32, 0i32); len];
    voice.render(&mut acc, &ticks);
    voice
        .sweep_frequency()
        .expect("still a square voice with a sweep configured")
}

fn sweep_steps(sweep_byte: u8, total: usize, schedule: &[usize]) -> Vec<(usize, u16)> {
    let mut steps = Vec::new();
    let mut previous = sweep_frequency_after(sweep_byte, 0, schedule);
    for len in 1..=total {
        let frequency = sweep_frequency_after(sweep_byte, len, schedule);
        if frequency != previous {
            steps.push((len - 1, frequency));
            previous = frequency;
        }
    }
    steps
}

#[test]
fn square1_sweep_period_1_steps_once_per_scheduled_128hz_tick() {
    let mut clock = FrameSequencer::default();
    let schedule = clock.advance(600);
    assert_eq!(schedule, vec![104, 209, 313, 418, 522]);

    assert_eq!(
        sweep_steps(upward_sweep(1, 1), 600, &schedule),
        vec![(104, 66), (209, 99), (313, 148), (418, 222), (522, 333)],
    );
}

#[test]
fn square1_sweep_period_2_steps_once_per_second_scheduled_tick() {
    let mut clock = FrameSequencer::default();
    let schedule = clock.advance(1200);
    assert_eq!(
        schedule,
        vec![104, 209, 313, 418, 522, 627, 731, 836, 940, 1045, 1149]
    );

    assert_eq!(
        sweep_steps(upward_sweep(2, 1), 1200, &schedule),
        vec![(209, 66), (418, 99), (627, 148), (836, 222), (1045, 333)],
    );
}

#[test]
fn cgb_voice_render_is_chunk_boundary_invariant() {
    let make_voice = || low_freq_sweep_voice(upward_sweep(1, 1));

    let mut whole_voice = make_voice();
    whole_voice.begin_frame(false);
    let mut whole_clock = FrameSequencer::default();
    let whole_ticks = whole_clock.advance(600);
    let mut whole_acc = vec![(0i32, 0i32); 600];
    whole_voice.render(&mut whole_acc, &whole_ticks);

    let mut split_voice = make_voice();
    split_voice.begin_frame(false);
    let mut split_clock = FrameSequencer::default();
    let first_ticks = split_clock.advance(300);
    let mut first_half = vec![(0i32, 0i32); 300];
    split_voice.render(&mut first_half, &first_ticks);
    let second_ticks = split_clock.advance(300);
    let mut second_half = vec![(0i32, 0i32); 300];
    split_voice.render(&mut second_half, &second_ticks);
    let mut split_acc = first_half;
    split_acc.extend(second_half);

    assert_eq!(whole_acc, split_acc);
    assert!(
        whole_acc.iter().any(|&(l, r)| l != 0 || r != 0),
        "sanity: the sweeping voice must actually be audible"
    );
}

#[test]
fn square1_sweep_overflow_holds_the_last_rendered_level_until_the_next_safe_trigger() {
    // mGBA's 128 Hz sweep step only clears `playingCh1` after catching the
    // channel up (`gb/audio.c:667-672`), `GBAudioRun` then skips a channel that
    // is not playing (`:493`), and `GBAudioSamplePSG` keeps mixing the untouched
    // `ch1.sample` (`:745-754`): the voice holds the level it last rendered
    // rather than dropping to silence. A trigger revives it (`:180-186`).
    let safe_key = 48;
    let mut voice = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(1, 1)),
        TestNote::at_key(safe_key),
    );
    assert!(
        voice.is_active(),
        "not born dead: the trigger check alone doesn't overflow"
    );
    voice.begin_frame(false);

    let mut clock = FrameSequencer::default();
    let ticks = clock.advance(300);
    let first_tick = ticks[0];
    let mut acc = vec![(0i32, 0i32); 300];
    voice.render(&mut acc, &ticks);

    assert!(
        acc[..first_tick].iter().any(|&(l, r)| l != 0 || r != 0),
        "samples before the overflowing tick must still be audible"
    );
    let held = acc[first_tick - 1];
    assert!(
        held != (0, 0),
        "sanity: the last rendered level must be audible for the hold to differ from silence"
    );
    assert!(
        acc[first_tick..].iter().all(|&level| level == held),
        "samples from the overflowing tick onward must hold the last rendered \
         level, not just at the buffer end"
    );
    assert!(
        voice.is_active(),
        "the overflow stops the hardware channel; the software voice lives on"
    );
    let mut still_held = vec![(0i32, 0i32); 8];
    voice.begin_frame(false);
    voice.render(&mut still_held, &[]);
    assert!(
        still_held.iter().all(|&level| level == held),
        "the hold persists across frames until a trigger rechecks the sweep"
    );

    voice.set_track_pitch(0, 0);
    voice.set_track_volume(FULL_TRACK_VOLUME, FULL_TRACK_VOLUME);
    voice.begin_frame(false);
    assert!(
        !voice.hardware_muted,
        "a safe trigger must clear the sweep stop, not leave the hold in place"
    );
    let mut revived = vec![(0i32, 0i32); 8];
    voice.render(&mut revived, &[]);
    assert!(
        revived.iter().any(|&(l, r)| l != 0 || r != 0),
        "a later safe trigger must revive the muted voice, not find it retired"
    );
}

#[test]
fn adjudicator_sweep_overflow_holds_the_level_at_the_overflow_tick() {
    // mGBA catches ch1 up to the frame-sequencer step before the sweep clears
    // `playingCh1` (`mgba/src/gb/audio.c:657,667-672`), so the held `ch1.sample`
    // is the duty level at the overflow tick, not the last rendered sample: a
    // duty transition landing on that boundary moves it.
    const SAMPLES: usize = 2500;
    let mut overflows = 0;
    let mut moved_off_previous_sample = 0;
    for shift in 1..=7 {
        for key in 0..=127 {
            let mut voice = square_voice(
                CgbChannelNumber::Square1,
                Some(upward_sweep(1, shift)),
                TestNote::at_key(key),
            );
            voice.begin_frame(false);
            if voice.hardware_muted {
                continue;
            }
            let ticks = FrameSequencer::default().advance(SAMPLES);

            // Oracle: replay a copy up to each sweep tick without the tick, read
            // the duty level it would render at that tick, then apply the tick.
            let mut probe = voice.clone();
            let mut rendered = 0;
            let mut overflow_tick = None;
            for &tick in &ticks {
                probe.render(&mut vec![(0i32, 0i32); tick - rendered], &[]);
                let level = probe
                    .square_oscillator()
                    .expect("a square voice")
                    .clone()
                    .sample();
                let previous = probe.last_contribution.signal;
                probe.render(&mut [(0i32, 0i32)], &[0]);
                rendered = tick + 1;
                if probe.sweep_held {
                    let expected = (probe.frame_gain * i32::from(level) * BIPOLAR_SAMPLE_SCALE)
                        >> SAMPLE_GAIN_BITS;
                    overflow_tick = Some((tick, expected, previous));
                    break;
                }
            }
            let Some((tick, expected, previous)) = overflow_tick else {
                continue;
            };
            overflows += 1;
            moved_off_previous_sample += usize::from(expected != previous);

            let mut acc = vec![(0i32, 0i32); SAMPLES];
            voice.render(&mut acc, &ticks);
            let mut expected_output = (0i32, 0i32);
            voice.routing.accumulate(expected, &mut expected_output);
            assert!(voice.sweep_held, "shift {shift} key {key}");
            assert_eq!(
                voice.last_contribution.signal, expected,
                "shift {shift} key {key}: the held level is the duty level at tick {tick}"
            );
            assert_eq!(
                (acc[tick], acc[SAMPLES - 1]),
                (expected_output, expected_output),
                "shift {shift} key {key}"
            );
        }
    }
    assert!(overflows > 0, "sanity: some sweep must overflow mid-buffer");
    assert!(
        moved_off_previous_sample > 0,
        "sanity: some overflow tick must land on a duty transition"
    );
}

#[test]
fn a_pitch_write_to_a_sweep_stopped_square_latches_its_pre_high_byte_sample() {
    // `NR13`'s catch-up runs the stopped channel at the old rate, `NR14`'s at
    // the intermediate (new low byte, old high bits) rate, and the latch lands
    // before the high byte is stored; a `playingCh1` the sweep cleared does
    // not stop that forced catch-up (`mgba/src/gb/audio.c:162-169,219-224,
    // 493-501,916-918`). The write is not a trigger, so the channel stays
    // stopped.
    const HELD_FRAME_SAMPLES: usize = 37;
    let mut relatched_cases = 0;
    for key_shift in -24..=24 {
        for held_frames in 0..20 {
            let mut voice = square_voice(
                CgbChannelNumber::Square1,
                Some(upward_sweep(1, 1)),
                TestNote::at_key(48),
            );
            voice.begin_frame(false);
            let mut clock = FrameSequencer::default();
            let ticks = clock.advance(300);
            voice.render(&mut vec![(0i32, 0i32); 300], &ticks);
            assert!(
                voice.hardware_muted,
                "sanity: the sweep must have overflowed"
            );
            for _ in 0..held_frames {
                voice.begin_frame(false);
                voice.render(&mut vec![(0i32, 0i32); HELD_FRAME_SAMPLES], &[]);
            }
            let held = voice.last_contribution.signal;
            let mut oracle = voice.square_oscillator().expect("a square voice").clone();
            let old = oracle.frequency();

            voice.set_track_pitch(key_shift, 0);
            voice.begin_frame(false);
            let new = voice
                .square_oscillator()
                .expect("a square voice")
                .frequency();
            oracle.retune_atomically((old & 0x700) | (new & 0xFF));
            let expected =
                (voice.frame_gain * i32::from(oracle.held_level()) * BIPOLAR_SAMPLE_SCALE)
                    >> SAMPLE_GAIN_BITS;

            assert_eq!(
                voice.last_contribution.signal, expected,
                "key shift {key_shift}, {held_frames} held frames"
            );
            assert!(voice.hardware_muted, "a pitch write is not a trigger");
            relatched_cases += usize::from(expected != held);
        }
    }
    assert!(
        relatched_cases > 0,
        "sanity: some pitch write must move the held level off the pre-write sample"
    );
}

#[test]
fn a_sweep_held_square_does_not_step_its_hardware_envelope() {
    // `mgba/src/gb/audio.c:711-717`: the envelope step runs only while
    // `playingCh1`; the sweep overflow cleared it.
    let mut voice = square_voice_with_adsr(
        CgbChannelNumber::Square1,
        Some(upward_sweep(1, 1)),
        CgbAdsr {
            attack: 0,
            decay: 1,
            sustain: 0,
            release: 0,
        },
        TestNote::at_key(48),
    );
    voice.begin_frame(false);
    let mut clock = FrameSequencer::default();
    let ticks = clock.advance(300);
    let mut acc = vec![(0i32, 0i32); 300];
    voice.render(&mut acc, &ticks);
    assert!(voice.sweep_held, "sanity: the sweep must have overflowed");
    let held = *acc.last().expect("a rendered frame");
    assert_ne!(held, (0, 0), "sanity: an audible hold");
    let held_hardware_volume = voice.hardware_envelope_volume.volume();
    for frame in 0..40 {
        voice.begin_frame(false);
        if !voice.sweep_held {
            break;
        }
        assert_eq!(
            voice.hardware_envelope_volume.volume(),
            held_hardware_volume,
            "frame {frame}: a stopped channel's envelope must not step"
        );
        let mut out = vec![(0i32, 0i32); 37];
        voice.render(&mut out, &[]);
        assert!(
            out.iter().all(|&level| level == held),
            "frame {frame}: the held level must persist, got {:?}",
            out[0]
        );
    }
}

#[test]
fn a_length_expiry_after_a_sweep_overflow_leaves_the_held_level_untouched() {
    // Neither the length step nor its expiry writes `ch1.sample`
    // (`mgba/src/gb/audio.c:674-683`), so a counter running out on a channel
    // the sweep already stopped keeps the held level audible.
    const FRAME_SAMPLES: usize = 300;
    const FIRST_EXPIRY_CLOCKS: u8 = 60;
    let mut voice = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(1, 1)),
        TestNote::at_key(48),
    )
    .with_length(FIRST_EXPIRY_CLOCKS);
    voice.begin_frame(false);

    let mut sequencer = FrameSequencer::default();
    let mut clocks = FrameClocks::with_capacity(4, 8, 2);
    sequencer.advance_clocks_into(FRAME_SAMPLES, &mut clocks);
    let overflow = clocks.sweep[0];
    assert!(
        clocks
            .length
            .iter()
            .filter(|&&clock| clock > overflow)
            .count()
            >= 3,
        "sanity: the counter loads 3 and must run out after the overflow"
    );
    let mut acc = vec![(0i32, 0i32); FRAME_SAMPLES];
    voice.render_clocked(&mut acc, &clocks.sweep, &clocks.length, &clocks.envelope);

    let held = acc[overflow - 1];
    assert!(
        held != (0, 0),
        "sanity: the overflow follows an audible sample"
    );
    assert!(
        acc[overflow..].iter().all(|&level| level == held),
        "the expiry must not replace the level the sweep overflow held"
    );
}

#[test]
fn attack_to_decay_volume_write_retriggers_channel1_sweep_from_the_current_frequency() {
    // `m4a.c:1150-1158,1219-1226`; `mgba/src/gb/audio.c:180-186`.
    let safe_key: u8 = 48;
    let overflow_prone_key: u8 = 120;
    let mut voice = CgbVoice::square(
        CgbChannelNumber::Square1,
        HALF_DUTY,
        Some(upward_sweep(0, 1)),
        CgbAdsr {
            attack: 0,
            decay: 1,
            sustain: MAX_ADSR_LEVEL,
            release: 0,
        },
        safe_key,
        0,
        FULL_TRACK_VOLUME,
        FULL_TRACK_VOLUME,
        FULL_VELOCITY,
        0,
        safe_key,
        0,
        0,
        0,
        0,
    );
    assert!(
        voice.is_active(),
        "constructed at a safe frequency, the sweep must not be born dead"
    );

    voice.set_track_pitch(i32::from(overflow_prone_key) - i32::from(safe_key), 0);
    assert!(
        voice.is_active(),
        "a pitch bend alone must not retrigger the sweep"
    );

    voice.begin_frame(false);

    assert!(
        voice.is_active(),
        "an overflowing trigger mutes the hardware channel, not the software voice"
    );
    let mut acc = vec![(0i32, 0i32); 8];
    voice.render(&mut acc, &[]);
    assert!(
        acc.iter().all(|&sample| sample == (30, 30)),
        "the attack-to-decay volume write must retrigger channel 1, reloading the sweep \
         shadow from the bent frequency and finding it overflows; the channel holds the \
         duty level at the reset initial volume"
    );
}

#[test]
fn live_track_volume_update_retriggers_channel1_sweep_from_the_current_frequency() {
    // `m4a_1.s:1391-1400`, applied at `m4a.c:1219-1226`.
    let safe_key: u8 = 48;
    let overflow_prone_key: u8 = 120;
    let mut voice = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(0, 1)),
        TestNote::at_key(safe_key),
    );
    voice.begin_frame(false);
    assert!(
        voice.is_active(),
        "the settling frame must not itself overflow"
    );

    voice.set_track_pitch(i32::from(overflow_prone_key) - i32::from(safe_key), 0);
    assert!(
        voice.is_active(),
        "a pitch bend alone must not retrigger the sweep"
    );

    voice.set_track_volume(FULL_TRACK_VOLUME, FULL_TRACK_VOLUME);
    assert!(
        voice.is_active(),
        "sanity: set_track_volume must not retrigger before the next begin_frame"
    );

    voice.begin_frame(false);

    assert!(
        voice.is_active(),
        "an overflowing trigger mutes the hardware channel, not the software voice"
    );
    let mut acc = vec![(0i32, 0i32); 8];
    voice.render(&mut acc, &[]);
    assert!(
        acc.iter().all(|&sample| sample == (30, 30)),
        "a live volume update must retrigger channel 1, reloading the sweep shadow from \
         the bent frequency and finding it overflows; the channel holds the re-latched level"
    );
}

#[test]
fn a_trigger_time_sweep_overflow_only_stops_the_channel_until_the_next_safe_trigger() {
    let safe_key = 48;
    let overflowing_key = 120;
    let mut voice = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(0, 1)),
        TestNote::at_key(safe_key),
    );
    assert!(voice.is_active(), "sanity: the note is born playing");

    // `mgba/src/gb/audio.c:180-196`.
    voice.set_track_pitch(i32::from(overflowing_key - safe_key), 0);
    voice.set_track_volume(FULL_TRACK_VOLUME, FULL_TRACK_VOLUME);
    voice.begin_frame(false);
    let mut muted = vec![(0i32, 0i32); 8];
    voice.render(&mut muted, &[]);
    assert!(
        muted.iter().all(|&sample| sample == (30, 30)),
        "the overflowing trigger must stop the channel on the level it re-latched"
    );

    // `m4a.c:1053-1056`.
    voice.set_track_pitch(0, 0);
    voice.set_track_volume(FULL_TRACK_VOLUME, FULL_TRACK_VOLUME);
    voice.begin_frame(false);
    let mut revived = vec![(0i32, 0i32); 8];
    voice.render(&mut revived, &[]);
    assert!(
        revived.iter().any(|&(l, r)| l != 0 || r != 0),
        "a later safe trigger must revive the muted voice, not find it retired"
    );
}

/// A zero-volume square holds hardware's `dead == 2` envelope, so its duty
/// catch-up is deferred like an idle slot's and rated at the frequency the
/// sweep finally reaches (`mgba/src/gb/audio.c:493-501,946-950`).
#[test]
fn a_zero_volume_square_defers_its_duty_catch_up_across_sweep_ticks() {
    const FRAME_SAMPLES: usize = 300;
    const TICK: usize = 100;
    let mut silent = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(1, 1)),
        TestNote {
            track_right: 0,
            track_left: 0,
            ..TestNote::at_key(0)
        },
    );
    let start = silent.clone();
    silent.begin_frame(false);
    assert!(silent.is_active(), "nonzero sustain keeps the voice active");
    assert_eq!(silent.envelope.volume(), 0, "the zero goal holds volume 0");
    let mut acc = vec![(0i32, 0i32); FRAME_SAMPLES];
    silent.render(&mut acc, &[TICK]);
    assert!(acc.iter().all(|&(l, r)| l == 0 && r == 0));

    let phase = |voice: &CgbVoice| voice.square_oscillator().expect("square").duty_phase();
    let mut deferred = start;
    assert!(deferred.oscillator.step_sweep_tick());
    deferred.oscillator.advance_silently(FRAME_SAMPLES);
    assert_eq!(
        phase(&silent),
        phase(&deferred),
        "a dead == 2 channel's silence must be rated at the swept frequency, not each intermediate one"
    );
}

/// The deferral survives frame boundaries: a later sweep tick retunes the
/// still-unsettled silence, which is rated once at the final frequency.
#[test]
fn a_zero_volume_square_keeps_deferring_across_frames() {
    const FRAME_SAMPLES: usize = 300;
    let mut silent = square_voice(
        CgbChannelNumber::Square1,
        Some(upward_sweep(1, 1)),
        TestNote {
            track_right: 0,
            track_left: 0,
            ..TestNote::at_key(0)
        },
    );
    let mut deferred = silent.clone();
    for _ in 0..2 {
        silent.begin_frame(false);
        let mut acc = vec![(0i32, 0i32); FRAME_SAMPLES];
        silent.render(&mut acc, &[100]);
        assert!(deferred.oscillator.step_sweep_tick());
    }
    deferred.oscillator.advance_silently(2 * FRAME_SAMPLES);
    let phase = |voice: &CgbVoice| voice.square_oscillator().expect("square").duty_phase();
    assert_eq!(phase(&silent), phase(&deferred));
}

/// A dead square inherits a nonzero duty remainder; silent sweep ticks leave
/// it unrated and settlement retimes it once at the final frequency
/// (`mgba/src/gb/audio.c:493-503,975-979`).
#[test]
fn a_dead_square_preserves_its_inherited_remainder_across_silent_sweep_ticks() {
    const FIRST_FREQUENCY: u16 = 0x400;
    const FINAL_FREQUENCY: u16 = 0x640;
    const SWEEP_BYTE: u8 = 0x12;
    const FRAME_SAMPLES: usize = 17;

    let mut silent = square_voice(
        CgbChannelNumber::Square1,
        Some(SWEEP_BYTE),
        TestNote {
            track_right: 0,
            track_left: 0,
            ..TestNote::at_key(0)
        },
    );
    silent.begin_frame(false);
    assert!(silent.is_dead_at_zero());

    let sweep = crate::psg::Sweep::from_byte(SWEEP_BYTE, FIRST_FREQUENCY);
    let mut inherited = SquareChannel::new(HALF_DUTY, FIRST_FREQUENCY, Some(sweep));
    for _ in 0..13 {
        let _ = inherited.sample();
    }
    silent.oscillator = Oscillator::Square(inherited.clone());

    let mut expected = inherited;
    expected.retune_atomically(FINAL_FREQUENCY);
    expected.advance_silently(FRAME_SAMPLES);

    let mut acc = vec![(0i32, 0i32); FRAME_SAMPLES];
    silent.render(&mut acc, &[4, 12]);
    assert!(acc.iter().all(|&(left, right)| left == 0 && right == 0));
    assert_eq!(silent.sweep_frequency(), Some(FINAL_FREQUENCY));
    assert_eq!(
        silent.square_oscillator().expect("square").duty_phase(),
        expected.duty_phase(),
    );
}
