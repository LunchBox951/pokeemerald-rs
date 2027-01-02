use super::common::{phase_delta, register_frequency_hz, MAX_FREQUENCY_REGISTER, PHASE_ONE};
use super::sweep::{Sweep, SweepResult};

const FREQUENCY_LOW_BYTE: u16 = 0x00FF;
const FREQUENCY_HIGH_BITS: u16 = 0x0700;
const SQUARE_CLOCK_HZ: f64 = 131_072.0;
const SQUARE_STEPS_PER_CYCLE: f64 = 8.0;

// CGB duty patterns in register order (mgba/src/gb/audio.c:47-52).
const DUTY_TABLE: [[bool; 8]; 4] = [
    [false, false, false, false, false, false, false, true],
    [true, false, false, false, false, false, false, true],
    [true, false, false, false, false, true, true, true],
    [false, true, true, true, true, true, true, false],
];

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
enum SquareDuty {
    OneEighth,
    OneQuarter,
    OneHalf,
    ThreeQuarters,
}

impl SquareDuty {
    const REGISTER_MASK: u8 = 0b11;
    /// The duty field's position in `NRx1` (`mgba/src/gb/audio.c:885-888`).
    const NRX1_SHIFT: u8 = 6;

    fn from_register(value: u8) -> Self {
        match value & Self::REGISTER_MASK {
            0 => Self::OneEighth,
            1 => Self::OneQuarter,
            2 => Self::OneHalf,
            3 => Self::ThreeQuarters,
            _ => unreachable!(),
        }
    }

    fn pattern(self) -> &'static [bool; 8] {
        &DUTY_TABLE[self as usize]
    }
}

/// Re-expresses the phase remainder accumulated at `from_delta` per sample at
/// `to_delta`, advancing the duty index by any whole steps it now covers
/// (`mgba/src/gb/audio.c:493-510`).
fn retime_step_remainder(phase: u32, from_delta: u32, to_delta: u32) -> u32 {
    let index = phase & !(PHASE_ONE - 1);
    let remainder = u64::from(phase & (PHASE_ONE - 1));
    let retimed = (remainder * u64::from(to_delta))
        .checked_div(u64::from(from_delta))
        .unwrap_or(0);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the phase accumulator wraps modulo 2^32, a whole number of duty cycles"
    )]
    let phase = (u64::from(index) + retimed) as u32;
    phase
}

/// The register between a pitch write's `NR13` and `NR14` stores: the new low
/// byte under the old high bits (`pokeemerald/src/m4a.c:1197-1203`,
/// `mgba/src/gb/audio.c:162-171,493-501`).
fn intermediate_frequency(old: u16, new: u16) -> u16 {
    (old & FREQUENCY_HIGH_BITS) | (new & FREQUENCY_LOW_BYTE)
}

fn frequency_step_delta(freq_reg: u16) -> u32 {
    phase_delta(
        register_frequency_hz(freq_reg, SQUARE_CLOCK_HZ),
        SQUARE_STEPS_PER_CYCLE,
    )
}

/// The frequency register and duty clock a slot's hardware holds, kept apart
/// from a replacement's pending pitch until its pitch block commits.
#[derive(Clone, Copy, Debug)]
struct HardwareClock {
    frequency: u16,
    note_high_bits: u16,
    phase: u32,
    step_delta: u32,
    idle_samples: u32,
    idle_step_delta: Option<u32>,
}

/// CGB channel 1 or 2 square-wave generator.
#[derive(Clone, Debug)]
pub struct SquareChannel {
    duty: SquareDuty,
    phase: u32,
    step_delta: u32,
    /// The played 11-bit frequency, which a sweep write-back replaces
    /// (`mgba/src/gb/audio.c:160-171,978-979`).
    frequency: u16,
    /// The `NR14` high bits a pitch write last left; a volume-only trigger
    /// rejoins them to the swept low byte (`pokeemerald/src/m4a.c:1198-1203,1219-1225`).
    note_high_bits: u16,
    sweep: Option<Sweep>,
    disabled_at_trigger: bool,
    /// Idle samples since `phase` was last settled ([`Self::defer_idle_samples`]).
    idle_samples: u32,
    /// The step rate `phase`'s remainder was encoded at when the deferral
    /// began. While set, sweep retunes leave `phase` untouched
    /// (`mgba/src/gb/audio.c:493-503,975-979`) and [`Self::settled_phase`]
    /// retimes it once.
    idle_step_delta: Option<u32>,
    /// The replaced note's hardware, held until the first pass shows whether
    /// the pitch block runs ([`Self::commit_initial_writes`]).
    predecessor: Option<HardwareClock>,
}

impl SquareChannel {
    /// The low two `duty` bits select the pattern; `sweep` is present only for channel 1.
    #[must_use]
    pub fn new(duty: u8, freq_reg: u16, sweep: Option<Sweep>) -> Self {
        let disabled_at_trigger = sweep.as_ref().is_some_and(Sweep::overflows_at_trigger);
        let mut chan = Self {
            duty: SquareDuty::from_register(duty),
            phase: 0,
            step_delta: 0,
            frequency: 0,
            note_high_bits: 0,
            sweep,
            disabled_at_trigger,
            idle_samples: 0,
            idle_step_delta: None,
            predecessor: None,
        };
        chan.set_frequency(freq_reg);
        chan
    }

    /// The `NRx1` store of `CgbSound`'s first pass: the 8-bit sum of the duty
    /// field and the instrument's raw length byte (`pokeemerald/src/m4a.c:1001`).
    /// The hardware takes the duty from bits 6-7 of that byte, so an encoded
    /// length whose carry reaches them changes the pattern
    /// (`mgba/src/gb/audio.c:885-888`). Returns the stored byte, whose low six
    /// bits load the length counter.
    pub fn write_nrx1(&mut self, length_register: u8) -> u8 {
        let register = ((self.duty as u8) << SquareDuty::NRX1_SHIFT).wrapping_add(length_register);
        self.duty = SquareDuty::from_register(register >> SquareDuty::NRX1_SHIFT);
        register
    }

    /// Reports whether the most recent trigger's sweep check disabled the channel.
    #[must_use]
    pub fn is_disabled(&self) -> bool {
        self.disabled_at_trigger
    }

    #[cfg(test)]
    pub(crate) fn sweep_frequency(&self) -> Option<u16> {
        self.sweep.as_ref().map(|s| s.shadow_frequency)
    }

    #[cfg(test)]
    pub(crate) fn frequency(&self) -> u16 {
        self.frequency
    }

    #[cfg(test)]
    pub(crate) fn duty_phase(&self) -> u32 {
        self.settled_phase()
    }

    /// Phase units in one duty step, for an oracle outside this module.
    #[cfg(test)]
    pub(crate) const STEP_PHASE: u32 = PHASE_ONE;

    /// The phase units per sample at `freq_reg`, for an oracle outside this module.
    #[cfg(test)]
    pub(crate) fn step_delta_at(freq_reg: u16) -> u32 {
        frequency_step_delta(freq_reg)
    }

    /// The bipolar level of duty step `index` in this channel's pattern.
    #[cfg(test)]
    pub(crate) fn level_at_step(&self, index: u32) -> i8 {
        let pattern = self.duty.pattern();
        if pattern[index as usize % pattern.len()] {
            1
        } else {
            -1
        }
    }

    /// The duty position with deferred idle samples rated at the current frequency.
    fn settled_phase(&self) -> u32 {
        self.idle_step_delta
            .map_or(self.phase, |from_delta| {
                retime_step_remainder(self.phase, from_delta, self.step_delta)
            })
            .wrapping_add(self.step_delta.wrapping_mul(self.idle_samples))
    }

    /// Catches the duty position up as a register write does (`mgba/src/gb/audio.c:162-171`).
    fn settle_idle_samples(&mut self) {
        self.phase = self.settled_phase();
        self.idle_samples = 0;
        self.idle_step_delta = None;
    }

    /// Continues the duty index and time since the last step of `previous`,
    /// the note this one replaces on the slot (`mgba/src/gb/audio.c:168-194,493-510`).
    pub(crate) fn continue_duty_from(&mut self, previous: &Self) {
        let intermediate = intermediate_frequency(previous.frequency, self.frequency);
        let intermediate_delta = frequency_step_delta(intermediate);
        let phase = retime_step_remainder(
            previous.settled_phase(),
            previous.step_delta,
            intermediate_delta,
        );
        self.phase = retime_step_remainder(phase, intermediate_delta, self.step_delta);
        self.idle_samples = 0;
        self.idle_step_delta = None;
    }

    /// Inherits the replaced note's duty clock and keeps its register state
    /// aside for a first pass that retires before the pitch write.
    pub(crate) fn inherit_hardware_from(&mut self, previous: &Self) {
        self.continue_duty_from(previous);
        self.predecessor = Some(HardwareClock {
            frequency: previous.frequency,
            note_high_bits: previous.note_high_bits,
            phase: previous.phase,
            step_delta: previous.step_delta,
            idle_samples: previous.idle_samples,
            idle_step_delta: previous.idle_step_delta,
        });
    }

    /// Puts the predecessor's register and duty clock back before the first
    /// pass's pitch write. That pass stores only the final frequency, so the
    /// admitted note's pitch, which [`Self::continue_duty_from`] retimed to,
    /// never reaches hardware (`pokeemerald/src/m4a.c:1197-1203`); retiming
    /// can carry into the duty index, so retiming twice differs from once.
    /// The predecessor stays held for [`Self::commit_initial_writes`].
    pub(crate) fn rewind_to_predecessor_clock(&mut self) {
        if let Some(hardware) = self.predecessor {
            self.restore_hardware_clock(hardware);
        }
    }

    fn restore_hardware_clock(&mut self, hardware: HardwareClock) {
        self.frequency = hardware.frequency;
        self.note_high_bits = hardware.note_high_bits;
        self.phase = hardware.phase;
        self.step_delta = hardware.step_delta;
        self.idle_samples = hardware.idle_samples;
        self.idle_step_delta = hardware.idle_step_delta;
    }

    /// Settles the first pass's writes: a retiring pass jumps past the
    /// `NRx3`/`NRx4` pitch write, so only the duty and sweep writes land on
    /// the predecessor's register (`pokeemerald/src/m4a.c:997-1002,1053-1056,1197-1202`).
    pub(crate) fn commit_initial_writes(&mut self, retires_on_first_pass: bool) {
        let Some(hardware) = self.predecessor.take() else {
            return;
        };
        if retires_on_first_pass {
            self.restore_hardware_clock(hardware);
        }
    }

    /// Records idle `samples` without advancing the duty position: a disabled
    /// channel's catch-up is skipped (`GBAudioRun`'s `dead != 2` gate,
    /// `mgba/src/gb/audio.c:493-510`) until the next register write
    /// (`:162-171`).
    pub(crate) fn defer_idle_samples(&mut self, samples: usize) {
        let samples = u32::try_from(samples).unwrap_or(u32::MAX);
        self.idle_step_delta.get_or_insert(self.step_delta);
        self.idle_samples = self.idle_samples.wrapping_add(samples);
    }

    /// Advances the duty position through `samples` of silence; a disabled
    /// channel's index still catches up (`mgba/src/gb/audio.c:140-141,493-501`).
    pub(crate) fn advance_silently(&mut self, samples: usize) {
        self.settle_idle_samples();
        let samples = u32::try_from(samples).unwrap_or(u32::MAX);
        self.phase = self
            .phase
            .wrapping_add(self.step_delta.wrapping_mul(samples));
    }

    /// Applies an idling slot's `NR14`/`NR24` off-write, which clears the
    /// frequency's high bits and retriggers (`pokeemerald/src/m4a.c:857-868`).
    pub(crate) fn apply_hardware_off_write(&mut self) -> bool {
        self.set_frequency(self.frequency & FREQUENCY_LOW_BYTE);
        self.retrigger()
    }

    /// Retunes from an 11-bit frequency register value as a pitch write does
    /// through `NR13` then `NR14` (`pokeemerald/src/m4a.c:1198-1203`), with
    /// the final store's rescale applied at once. A pitch write to a voice
    /// that may be stopped uses [`Self::set_frequency_latching`] instead.
    pub fn set_frequency(&mut self, freq_reg: u16) {
        let freq_reg = self.write_low_byte(freq_reg);
        self.note_high_bits = freq_reg & FREQUENCY_HIGH_BITS;
        self.play_frequency(freq_reg);
    }

    /// The pitch write of a voice that a length expiry or sweep overflow may
    /// have stopped, returning the bipolar level the `NR14` write's catch-up
    /// latches: the duty position run at the old rate (`NR13`) then the
    /// intermediate rate, before the high byte is stored
    /// (`mgba/src/gb/audio.c:162-171,219-224,493-501`). The store itself
    /// consumes no duty step, so the final frequency cannot move this latch.
    pub(crate) fn set_frequency_latching(&mut self, freq_reg: u16) -> i8 {
        let freq_reg = self.write_low_byte(freq_reg);
        let latched = self.held_level();
        self.note_high_bits = freq_reg & FREQUENCY_HIGH_BITS;
        self.store_frequency_without_catch_up(freq_reg);
        latched
    }

    /// Catches up at the old rate, then stores the new low byte under the old
    /// high bits (`NR13`), returning the clamped final register value.
    fn write_low_byte(&mut self, freq_reg: u16) -> u16 {
        self.settle_idle_samples();
        let freq_reg = freq_reg.min(MAX_FREQUENCY_REGISTER);
        self.play_frequency(intermediate_frequency(self.frequency, freq_reg));
        freq_reg
    }

    /// The `NR14` store of the final frequency: it moves no duty index, so the
    /// time since the last step stays at the intermediate rate until a later
    /// catch-up retimes it, at whatever rate a sweep has left by then
    /// (`mgba/src/gb/audio.c:168-171,493-501,657-669,975-979`).
    fn store_frequency_without_catch_up(&mut self, freq_reg: u16) {
        self.idle_step_delta.get_or_insert(self.step_delta);
        self.frequency = freq_reg;
        self.step_delta = frequency_step_delta(freq_reg);
    }

    /// A sweep write-back retune, with no `NR13`/`NR14` intermediate step.
    #[cfg(test)]
    pub(crate) fn retune_atomically(&mut self, freq_reg: u16) {
        self.play_frequency(freq_reg);
    }

    /// A frequency write catches the duty index up at the old rate and keeps
    /// the time since its last step (`mgba/src/gb/audio.c:162-171,493-510,648-668`).
    fn play_frequency(&mut self, freq_reg: u16) {
        self.frequency = freq_reg;
        let hz = register_frequency_hz(freq_reg, SQUARE_CLOCK_HZ);
        let step_delta = phase_delta(hz, SQUARE_STEPS_PER_CYCLE);
        if self.idle_step_delta.is_none() {
            self.phase = retime_step_remainder(self.phase, self.step_delta, step_delta);
        }
        self.step_delta = step_delta;
    }

    /// Applies a volume-only trigger: `NR14` restores the note's high bits over
    /// the swept low byte and the sweep reloads and rechecks overflow
    /// (`mgba/src/gb/audio.c:170-186`). Returns whether the channel still plays.
    #[must_use]
    pub fn retrigger(&mut self) -> bool {
        self.settle_idle_samples();
        self.play_frequency(self.note_high_bits | (self.frequency & FREQUENCY_LOW_BYTE));
        let Some(sweep) = self.sweep.as_mut() else {
            return true;
        };
        sweep.retrigger(self.frequency);
        self.disabled_at_trigger = sweep.overflows_at_trigger();
        !self.disabled_at_trigger
    }

    /// Advances channel 1's sweep, returning `false` when it disables the channel.
    pub fn step_sweep_tick(&mut self) -> bool {
        let Some(sweep) = self.sweep.as_mut() else {
            return true;
        };
        match sweep.tick() {
            SweepResult::Unchanged => true,
            SweepResult::Changed(freq) => {
                self.play_frequency(freq);
                true
            }
            SweepResult::Disable(committed) => {
                if let Some(freq) = committed {
                    self.play_frequency(freq);
                }
                false
            }
        }
    }

    /// The bipolar unit level at the current duty position, without stepping
    /// it: what a register write's catch-up re-latches into a channel that is
    /// not playing (`mgba/src/gb/audio.c:162-171,493-501,916-918`).
    pub fn held_level(&mut self) -> i8 {
        self.settle_idle_samples();
        let pattern = self.duty.pattern();
        let step = (self.phase / PHASE_ONE) as usize % pattern.len();
        if pattern[step] {
            1
        } else {
            -1
        }
    }

    /// Produces the next bipolar unit sample.
    pub fn sample(&mut self) -> i8 {
        self.settle_idle_samples();
        let pattern = self.duty.pattern();
        let step = (self.phase / PHASE_ONE) as usize % pattern.len();
        self.phase = self.phase.wrapping_add(self.step_delta);
        if pattern[step] {
            1
        } else {
            -1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::common::{FREQUENCY_REGISTER_RANGE, MAX_FREQUENCY_REGISTER};
    use super::super::sweep::{test_support::*, SweepDirection};
    use super::*;

    const HALF_DUTY_REGISTER: u8 = 2;

    #[test]
    fn duty_pattern_matches_the_hardware_table() {
        let mut square = SquareChannel::new(HALF_DUTY_REGISTER, 0, None);
        square.step_delta = PHASE_ONE;
        let steps: Vec<bool> = (0..DUTY_TABLE[0].len())
            .map(|_| square.sample() > 0)
            .collect();
        assert_eq!(
            steps,
            vec![true, false, false, false, false, true, true, true]
        );
    }

    #[test]
    fn higher_frequency_register_raises_pitch() {
        let low = SquareChannel::new(HALF_DUTY_REGISTER, 0, None);
        let high = SquareChannel::new(HALF_DUTY_REGISTER, 1900, None);
        assert!(high.step_delta > low.step_delta);
    }

    #[test]
    fn lookahead_overflow_plays_the_committed_intermediate_before_disabling() {
        let sweep = sweep(1, SweepDirection::Increase, 1, LOOKAHEAD_OVERFLOW_FREQUENCY);
        assert!(!sweep.overflows_at_trigger());
        let mut square = SquareChannel::new(
            HALF_DUTY_REGISTER,
            LOOKAHEAD_OVERFLOW_FREQUENCY,
            Some(sweep),
        );
        assert!(!square.is_disabled());
        assert!(!square.step_sweep_tick());
        assert_eq!(
            square.frequency, LOOKAHEAD_OVERFLOW_INTERMEDIATE,
            "the disabling tick still leaves the intermediate frequency in NR13/NR14"
        );
        assert_eq!(
            square.sweep_frequency(),
            Some(LOOKAHEAD_OVERFLOW_INTERMEDIATE),
            "the shadow tracks the same write"
        );
    }

    #[test]
    fn a_volume_only_trigger_rejoins_the_note_high_bits_to_the_swept_low_byte() {
        // A volume write rewrites NR14 alone, so the note's high bits return
        // over the sweep's low byte rather than reloading the full swept
        // frequency (`pokeemerald/src/m4a.c:1198-1203,1219-1225`;
        // `mgba/src/gb/audio.c:170-171,182`).
        let sweep = sweep(1, SweepDirection::Increase, 1, LOOKAHEAD_OVERFLOW_FREQUENCY);
        let mut square = SquareChannel::new(
            HALF_DUTY_REGISTER,
            LOOKAHEAD_OVERFLOW_FREQUENCY,
            Some(sweep),
        );
        assert!(!square.step_sweep_tick());

        let rebuilt = (LOOKAHEAD_OVERFLOW_FREQUENCY & FREQUENCY_HIGH_BITS)
            | (LOOKAHEAD_OVERFLOW_INTERMEDIATE & FREQUENCY_LOW_BYTE);
        assert_eq!(rebuilt, 1057);
        assert!(
            square.retrigger(),
            "1057 + (1057 >> 1) stays under 2048, so this channel plays again"
        );
        assert_eq!(square.frequency, rebuilt);
        assert_eq!(square.sweep_frequency(), Some(rebuilt));
        assert!(!square.is_disabled());
    }

    #[test]
    fn a_volume_only_trigger_revives_a_note_that_a_full_reload_would_leave_muted() {
        const NOTE: u16 = 1700;
        const SWEPT: u16 = 1912;
        let mut square = SquareChannel::new(
            HALF_DUTY_REGISTER,
            NOTE,
            Some(sweep(1, SweepDirection::Increase, 3, NOTE)),
        );
        assert!(!square.step_sweep_tick());
        assert_eq!(
            square.frequency, SWEPT,
            "1700 + (1700 >> 3) is written back"
        );
        const {
            assert!(
                SWEPT + (SWEPT >> 3) >= FREQUENCY_REGISTER_RANGE,
                "sanity: the look-ahead from 1912 is what disabled the channel"
            );
        }

        assert!(square.retrigger());
        assert_eq!(
            square.frequency,
            (NOTE & FREQUENCY_HIGH_BITS) | (SWEPT & FREQUENCY_LOW_BYTE)
        );
        assert_eq!(square.frequency, 1656);
        assert_eq!(square.sweep_frequency(), Some(1656));
    }

    #[test]
    fn a_volume_only_trigger_leaves_an_overflowing_channel_muted() {
        let mut square = SquareChannel::new(
            HALF_DUTY_REGISTER,
            HIGH_FREQUENCY_REGISTER,
            Some(sweep(
                1,
                SweepDirection::Increase,
                1,
                HIGH_FREQUENCY_REGISTER,
            )),
        );
        assert!(!square.step_sweep_tick());
        assert!(
            !square.retrigger(),
            "no sweep write reached NR13, so the trigger rebuilds the same \
             overflowing frequency"
        );
        assert!(square.is_disabled());
    }

    #[test]
    fn a_pitch_write_replaces_both_register_halves() {
        let mut square = SquareChannel::new(HALF_DUTY_REGISTER, 0x555, None);
        square.set_frequency(0x0AA);
        assert!(square.retrigger());
        assert_eq!(
            square.frequency, 0x0AA,
            "the later pitch write owns the high bits a trigger restores"
        );
    }

    #[test]
    fn upward_sweep_overflow_disables_the_channel_at_trigger() {
        let period_zero = sweep(0, SweepDirection::Increase, 1, HIGH_FREQUENCY_REGISTER);
        assert!(period_zero.overflows_at_trigger());
        assert!(SquareChannel::new(
            HALF_DUTY_REGISTER,
            HIGH_FREQUENCY_REGISTER,
            Some(period_zero)
        )
        .is_disabled());

        let with_period = sweep(3, SweepDirection::Increase, 1, HIGH_FREQUENCY_REGISTER);
        assert!(with_period.overflows_at_trigger());
    }

    #[test]
    fn trigger_overflow_spares_normal_and_downward_sweeps() {
        let normal_frequency = 0x100;
        let normal = sweep(0, SweepDirection::Increase, 1, normal_frequency);
        assert!(!normal.overflows_at_trigger());
        assert!(
            !SquareChannel::new(HALF_DUTY_REGISTER, normal_frequency, Some(normal)).is_disabled()
        );

        let downward = sweep(0, SweepDirection::Decrease, 1, HIGH_FREQUENCY_REGISTER);
        assert!(!downward.overflows_at_trigger());

        let no_shift = sweep(0, SweepDirection::Increase, 0, MAX_FREQUENCY_REGISTER);
        assert!(!no_shift.overflows_at_trigger());
    }

    fn samples_until_next_duty_step(mut chan: SquareChannel) -> u32 {
        let index = chan.phase / PHASE_ONE;
        (1..=PHASE_ONE)
            .find(|_| {
                chan.sample();
                chan.phase / PHASE_ONE != index
            })
            .expect("a square channel always reaches its next duty step")
    }

    /// A replacement note's first step lands one new period after the outgoing
    /// note's last step.
    #[test]
    fn a_replacement_at_another_pitch_steps_one_new_period_after_the_last_step() {
        const OUTGOING_FREQUENCY: u16 = 0x700;
        const REPLACEMENT_FREQUENCY: u16 = 0x000;
        const ELAPSED_SAMPLES: u32 = 2;

        let mut outgoing = SquareChannel::new(HALF_DUTY_REGISTER, OUTGOING_FREQUENCY, None);
        while outgoing.phase / PHASE_ONE == 0 {
            outgoing.sample();
        }
        let last_step_index = outgoing.phase / PHASE_ONE;
        for _ in 0..ELAPSED_SAMPLES {
            outgoing.sample();
        }
        assert_eq!(outgoing.phase / PHASE_ONE, last_step_index);

        let mut replacement = SquareChannel::new(HALF_DUTY_REGISTER, REPLACEMENT_FREQUENCY, None);
        let replacement_period = samples_until_next_duty_step(replacement.clone());
        replacement.continue_duty_from(&outgoing);

        assert_eq!(
            replacement.phase / PHASE_ONE,
            last_step_index,
            "the duty index must carry over",
        );
        let first_step = samples_until_next_duty_step(replacement);
        let expected = replacement_period - ELAPSED_SAMPLES;
        assert!(
            first_step.abs_diff(expected) <= 1,
            "first step after {first_step} samples, expected about {expected}",
        );
    }

    /// A replacement with a shorter period advances the index by every whole
    /// new period elapsed.
    #[test]
    fn a_higher_replacement_advances_the_index_by_the_new_periods_already_elapsed() {
        const OUTGOING_FREQUENCY: u16 = 0x000;
        const REPLACEMENT_FREQUENCY: u16 = 0x700;
        const ELAPSED_SAMPLES: u32 = 13;

        let mut outgoing = SquareChannel::new(HALF_DUTY_REGISTER, OUTGOING_FREQUENCY, None);
        while outgoing.phase / PHASE_ONE == 0 {
            outgoing.sample();
        }
        let last_step_index = outgoing.phase / PHASE_ONE;
        let overshoot = outgoing.phase % PHASE_ONE;
        for _ in 0..ELAPSED_SAMPLES {
            outgoing.sample();
        }
        assert_eq!(outgoing.phase / PHASE_ONE, last_step_index);

        let mut replacement = SquareChannel::new(HALF_DUTY_REGISTER, REPLACEMENT_FREQUENCY, None);
        let replacement_period = f64::from(PHASE_ONE) / f64::from(replacement.step_delta);
        let elapsed =
            f64::from(ELAPSED_SAMPLES) + f64::from(overshoot) / f64::from(outgoing.step_delta);
        assert!(
            elapsed > 2.0 * replacement_period,
            "the case must cover whole replacement periods",
        );
        replacement.continue_duty_from(&outgoing);

        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a handful of whole periods"
        )]
        let covered_steps = (elapsed / replacement_period).floor() as u32;
        assert_eq!(
            replacement.phase / PHASE_ONE,
            last_step_index + covered_steps,
            "the index advances by each whole new period already elapsed",
        );
        let first_step = f64::from(samples_until_next_duty_step(replacement));
        let expected = replacement_period - elapsed % replacement_period;
        assert!(
            (first_step - expected).abs() <= 1.0,
            "next step after {first_step} samples, expected about {expected}",
        );
    }

    /// A later replacement measures the time spent at both rates.
    #[test]
    fn a_replacement_after_a_retune_measures_the_time_spent_at_both_rates() {
        const FIRST_FREQUENCY: u16 = 0x400;
        const RETUNED_FREQUENCY: u16 = 0x200;
        const REPLACEMENT_FREQUENCY: u16 = 0x000;
        const SAMPLES_BEFORE_RETUNE: u32 = 10;
        const SAMPLES_AFTER_RETUNE: u32 = 5;

        let mut outgoing = SquareChannel::new(HALF_DUTY_REGISTER, FIRST_FREQUENCY, None);
        while outgoing.phase / PHASE_ONE == 0 {
            outgoing.sample();
        }
        let last_step_index = outgoing.phase / PHASE_ONE;
        let overshoot = f64::from(outgoing.phase % PHASE_ONE) / f64::from(outgoing.step_delta);
        for _ in 0..SAMPLES_BEFORE_RETUNE {
            outgoing.sample();
        }
        outgoing.set_frequency(RETUNED_FREQUENCY);
        for _ in 0..SAMPLES_AFTER_RETUNE {
            outgoing.sample();
        }
        assert_eq!(outgoing.phase / PHASE_ONE, last_step_index);
        let elapsed =
            overshoot + f64::from(SAMPLES_BEFORE_RETUNE) + f64::from(SAMPLES_AFTER_RETUNE);

        let retuned_period = f64::from(PHASE_ONE) / f64::from(outgoing.step_delta);
        let outgoing_next = f64::from(samples_until_next_duty_step(outgoing.clone()));
        assert!(
            (outgoing_next - (retuned_period - elapsed)).abs() <= 1.0,
            "the retuned note steps after {outgoing_next} samples, expected about {}",
            retuned_period - elapsed,
        );

        let mut replacement = SquareChannel::new(HALF_DUTY_REGISTER, REPLACEMENT_FREQUENCY, None);
        let replacement_period = f64::from(PHASE_ONE) / f64::from(replacement.step_delta);
        replacement.continue_duty_from(&outgoing);
        assert_eq!(replacement.phase / PHASE_ONE, last_step_index);
        let first_step = f64::from(samples_until_next_duty_step(replacement));
        assert!(
            (first_step - (replacement_period - elapsed)).abs() <= 1.0,
            "the replacement steps after {first_step} samples, expected about {}",
            replacement_period - elapsed,
        );
    }

    /// A pitch write measures the time since the last duty step at
    /// `intermediate_frequency` first.
    #[test]
    fn a_retune_settles_duty_through_the_low_byte_step() {
        const OLD_FREQUENCY: u16 = 0x600;
        const NEW_FREQUENCY: u16 = 0x1FF;
        const SAMPLES_BEFORE_RETUNE: u32 = 12;

        let mut channel = SquareChannel::new(HALF_DUTY_REGISTER, OLD_FREQUENCY, None);
        while channel.phase / PHASE_ONE == 0 {
            channel.sample();
        }
        for _ in 0..SAMPLES_BEFORE_RETUNE {
            channel.sample();
        }
        let before = channel.clone();

        let mut direct = before.clone();
        direct.play_frequency(NEW_FREQUENCY);
        direct.note_high_bits = NEW_FREQUENCY & FREQUENCY_HIGH_BITS;

        channel.set_frequency(NEW_FREQUENCY);

        let mut two_step = before;
        two_step.play_frequency(
            OLD_FREQUENCY & FREQUENCY_HIGH_BITS | (NEW_FREQUENCY & FREQUENCY_LOW_BYTE),
        );
        two_step.play_frequency(NEW_FREQUENCY);
        assert_eq!(channel.phase, two_step.phase);
        assert_ne!(
            channel.phase / PHASE_ONE,
            direct.phase / PHASE_ONE,
            "the intermediate period must advance duty past the direct retune",
        );
    }

    #[test]
    fn a_replacement_settles_duty_through_the_low_byte_step() {
        const OLD_FREQUENCY: u16 = 0x600;
        const NEW_FREQUENCY: u16 = 0x1FF;

        let mut outgoing = SquareChannel::new(HALF_DUTY_REGISTER, OLD_FREQUENCY, None);
        while outgoing.phase / PHASE_ONE == 0 {
            outgoing.sample();
        }
        for _ in 0..12 {
            outgoing.sample();
        }
        let mut replacement = SquareChannel::new(HALF_DUTY_REGISTER, NEW_FREQUENCY, None);
        replacement.continue_duty_from(&outgoing);
        let mut retuned = outgoing;
        retuned.set_frequency(NEW_FREQUENCY);
        assert_eq!(replacement.phase, retuned.phase);
    }

    #[test]
    fn a_replacement_matches_an_independent_low_byte_oracle() {
        const OLD_FREQUENCY: u16 = 0x600;
        const NEW_FREQUENCY: u16 = 0x1FF;

        let mut outgoing = SquareChannel::new(HALF_DUTY_REGISTER, OLD_FREQUENCY, None);
        while outgoing.phase / PHASE_ONE == 0 {
            outgoing.sample();
        }
        for _ in 0..12 {
            outgoing.sample();
        }
        let mut replacement = SquareChannel::new(HALF_DUTY_REGISTER, NEW_FREQUENCY, None);
        replacement.continue_duty_from(&outgoing);

        let mut direct = outgoing.clone();
        direct.play_frequency(NEW_FREQUENCY);
        let mut two_step = outgoing;
        two_step.play_frequency(
            OLD_FREQUENCY & FREQUENCY_HIGH_BITS | (NEW_FREQUENCY & FREQUENCY_LOW_BYTE),
        );
        two_step.play_frequency(NEW_FREQUENCY);
        assert_eq!(replacement.phase, two_step.phase);
        assert_ne!(replacement.phase / PHASE_ONE, direct.phase / PHASE_ONE);
    }

    /// The off-write rates the channel by its low frequency byte alone without
    /// moving the duty index.
    #[test]
    fn the_hardware_off_write_truncates_the_frequency_to_its_low_byte() {
        let mut square = SquareChannel::new(HALF_DUTY_REGISTER, HIGH_FREQUENCY_REGISTER, None);
        while square.phase / PHASE_ONE == 0 {
            square.sample();
        }
        let index_before = square.phase / PHASE_ONE;

        square.apply_hardware_off_write();

        assert_eq!(
            square.phase / PHASE_ONE,
            index_before,
            "the off-write must not itself move the duty index",
        );
        let truncated = SquareChannel::new(
            HALF_DUTY_REGISTER,
            HIGH_FREQUENCY_REGISTER & FREQUENCY_LOW_BYTE,
            None,
        );
        assert_eq!(
            square.step_delta, truncated.step_delta,
            "the off-write must rate the channel as if only its low frequency byte survived",
        );
    }

    #[test]
    fn stopped_pitch_write_latches_before_the_final_high_byte_retune() {
        // mGBA: NR13's catch-up runs at the old rate, NR14's at the
        // intermediate rate; the final frequency only takes effect after the
        // NR14 store, so it cannot move the index latched by this write.
        let old = 0x02C;
        let new = 0x705;
        let mut square = SquareChannel::new(HALF_DUTY_REGISTER, old, None);
        let old_delta = square.step_delta;
        let mid_delta = frequency_step_delta(intermediate_frequency(old, new));
        let final_delta = frequency_step_delta(new);
        let samples = PHASE_ONE.div_ceil(final_delta) + 1;
        assert!(old_delta * samples < PHASE_ONE);
        assert!(mid_delta * samples < PHASE_ONE);
        assert!(final_delta * samples >= PHASE_ONE);
        square.defer_idle_samples(samples as usize);
        let latched = square.set_frequency_latching(new);
        assert_eq!(latched, 1, "phase index {}", square.phase / PHASE_ONE);
    }
}

#[cfg(test)]
mod deferred_idle_settlement_tests {
    use super::*;

    const DEFERRED: usize = 37;

    fn pair() -> (SquareChannel, SquareChannel) {
        let mut deferred = SquareChannel::new(2, 0x400, None);
        let mut eager = deferred.clone();
        deferred.defer_idle_samples(DEFERRED);
        eager.advance_silently(DEFERRED);
        (deferred, eager)
    }

    #[test]
    fn a_pitch_write_settles_deferred_silence_at_the_old_frequency() {
        let (mut deferred, mut eager) = pair();
        deferred.set_frequency(0x700);
        eager.set_frequency(0x700);
        assert_eq!(deferred.idle_samples, 0);
        assert_eq!(deferred.phase, eager.phase);
    }

    #[test]
    fn a_trigger_settles_deferred_silence_at_the_old_frequency() {
        let (mut deferred, mut eager) = pair();
        let _ = deferred.retrigger();
        let _ = eager.retrigger();
        assert_eq!(deferred.idle_samples, 0);
        assert_eq!(deferred.phase, eager.phase);
    }

    #[test]
    fn the_first_audible_sample_settles_deferred_silence() {
        let (mut deferred, mut eager) = pair();
        let a: Vec<i8> = (0..64).map(|_| deferred.sample()).collect();
        let b: Vec<i8> = (0..64).map(|_| eager.sample()).collect();
        assert_eq!(a, b);
        assert_eq!(deferred.idle_samples, 0);
        assert_eq!(deferred.phase, eager.phase);
    }

    #[test]
    fn silent_sweep_ticks_rate_the_inherited_remainder_at_the_final_frequency() {
        const FIRST_FREQUENCY: u16 = 0x400;
        const FINAL_FREQUENCY: u16 = 0x640;
        const FIRST_SPAN: usize = 8;
        const SECOND_SPAN: usize = 9;
        const TOTAL_SAMPLES: u32 = 17;

        let sweep = Sweep::from_byte((1 << 4) | 2, FIRST_FREQUENCY);
        let mut square = SquareChannel::new(2, FIRST_FREQUENCY, Some(sweep));
        square.phase = PHASE_ONE - 1;
        let inherited_phase = square.phase;
        let inherited_delta = square.step_delta;

        square.defer_idle_samples(FIRST_SPAN);
        assert!(square.step_sweep_tick());
        assert_eq!(square.frequency, 0x500);
        square.defer_idle_samples(SECOND_SPAN);
        assert!(square.step_sweep_tick());
        assert_eq!(square.frequency, FINAL_FREQUENCY);

        let expected = retime_step_remainder(inherited_phase, inherited_delta, square.step_delta)
            .wrapping_add(square.step_delta.wrapping_mul(TOTAL_SAMPLES));
        assert_eq!(expected / PHASE_ONE, 5);
        assert_eq!(square.duty_phase() / PHASE_ONE, expected / PHASE_ONE);
        assert_eq!(square.duty_phase(), expected);

        square.settle_idle_samples();
        assert_eq!(square.idle_samples, 0);
        assert_eq!(square.phase, expected);
        let _ = square.sample();
        assert_eq!(square.phase, expected.wrapping_add(square.step_delta));
    }
}

#[cfg(test)]
mod retiring_first_pass_tests {
    use super::*;

    const PREDECESSOR_FREQUENCY: u16 = 0x60B;
    const INCOMING_FREQUENCY: u16 = 0x705;
    const INCOMING_DUTY: u8 = 3;

    fn predecessor() -> SquareChannel {
        let mut previous = SquareChannel::new(0, PREDECESSOR_FREQUENCY, None);
        for _ in 0..7 {
            previous.sample();
        }
        previous.defer_idle_samples(5);
        previous
    }

    fn replacement(previous: &SquareChannel, sweep_byte: Option<u8>) -> SquareChannel {
        let sweep = sweep_byte.map(|byte| Sweep::from_byte(byte, INCOMING_FREQUENCY));
        let mut replacement = SquareChannel::new(INCOMING_DUTY, INCOMING_FREQUENCY, sweep);
        replacement.inherit_hardware_from(previous);
        replacement
    }

    #[test]
    fn a_retiring_first_pass_keeps_the_predecessors_clock_and_the_incoming_duty() {
        let previous = predecessor();
        let mut retiring = replacement(&previous, None);
        retiring.commit_initial_writes(true);

        assert_eq!(retiring.frequency, PREDECESSOR_FREQUENCY);
        assert_eq!(retiring.step_delta, previous.step_delta);
        assert_eq!(retiring.settled_phase(), previous.settled_phase());
        assert_eq!(retiring.duty as usize, usize::from(INCOMING_DUTY));

        assert!(retiring.apply_hardware_off_write());
        assert_eq!(
            retiring.frequency,
            PREDECESSOR_FREQUENCY & FREQUENCY_LOW_BYTE
        );
    }

    #[test]
    fn an_active_first_pass_keeps_the_replacements_pitch() {
        let previous = predecessor();
        let mut active = replacement(&previous, None);
        let mut oracle = SquareChannel::new(INCOMING_DUTY, INCOMING_FREQUENCY, None);
        oracle.continue_duty_from(&previous);
        active.commit_initial_writes(false);

        assert_eq!(active.frequency, INCOMING_FREQUENCY);
        assert_eq!(active.settled_phase(), oracle.settled_phase());
        assert!(active.predecessor.is_none());
    }

    #[test]
    fn a_retiring_square1_sweeps_from_the_retained_low_byte_under_the_incoming_control() {
        const PERIOD_1_DOWN_SHIFT_1: u8 = 0x19;
        let previous = predecessor();
        let mut retiring = replacement(&previous, Some(PERIOD_1_DOWN_SHIFT_1));
        retiring.commit_initial_writes(true);
        assert!(retiring.apply_hardware_off_write());

        assert_eq!(retiring.sweep_frequency(), Some(0x0B));
        assert!(retiring.step_sweep_tick());
        assert_eq!(retiring.sweep_frequency(), Some(6));
        assert!(retiring.step_sweep_tick());
        assert_eq!(retiring.sweep_frequency(), Some(3));
    }

    #[test]
    fn a_retiring_square1_trigger_checks_overflow_at_the_retained_frequency() {
        const PERIOD_0_UP_SHIFT_1: u8 = 0x01;
        let previous = predecessor();
        let mut retiring = replacement(&previous, Some(PERIOD_0_UP_SHIFT_1));
        assert!(retiring.is_disabled());
        retiring.commit_initial_writes(true);

        assert!(retiring.apply_hardware_off_write());
        assert!(!retiring.is_disabled());
        assert_eq!(retiring.sweep_frequency(), Some(0x0B));
    }
}

#[cfg(test)]
mod stopped_final_store_tests {
    use super::super::sweep::{test_support::sweep, SweepDirection};
    use super::*;

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the oracle's step counts are small and non-negative"
    )]
    #[test]
    fn stopped_final_store_keeps_elapsed_time_for_a_later_sweep_retune() {
        // Upstream model: whole steps only at catch-ups (register writes),
        // elapsed time since the last step kept in samples
        // (`mgba/src/gb/audio.c:168-171,493-501`); a stopped channel's sweep
        // changes only the frequency (`:657-669,965-979`).
        let one = f64::from(PHASE_ONE);
        let delta = |frequency: u16| f64::from(frequency_step_delta(frequency));
        let catch_up = |index: &mut u32, elapsed: &mut f64, delta: f64| {
            let steps = (*elapsed * delta / one).floor();
            *index += steps as u32;
            *elapsed -= steps * one / delta;
        };
        let (mut index, mut elapsed) = (0u32, 5.0f64);
        catch_up(&mut index, &mut elapsed, delta(0x02C)); // NR13 at the old rate
        catch_up(&mut index, &mut elapsed, delta(0x005)); // NR14 at the intermediate rate
        elapsed += 2.0; // stopped: no catch-up across the sweep retune
        catch_up(&mut index, &mut elapsed, delta(0x016)); // the next write's catch-up
        let upstream_index = index % 8;

        let sweep = sweep(1, SweepDirection::Decrease, 1, 0x02C);
        let mut square = SquareChannel::new(2, 0x02C, Some(sweep));
        square.defer_idle_samples(5);
        square.set_frequency_latching(0x705);
        square.defer_idle_samples(1);
        assert!(square.step_sweep_tick());
        assert_eq!(square.frequency(), 0x016);
        square.defer_idle_samples(1);
        let rust_index = (square.duty_phase() / PHASE_ONE) % 8;
        let expected_level = if DUTY_TABLE[2][upstream_index as usize] {
            1
        } else {
            -1
        };
        assert_eq!(
            (rust_index, square.held_level()),
            (upstream_index, expected_level),
            "duty index after the next write's catch-up at the swept rate"
        );
    }
}
