//! Frequency-register and phase-accumulator arithmetic shared by the channel generators.

use crate::pitch::MIXER_RATE;

pub(super) const PHASE_ONE: u32 = 1 << 16;
pub(super) const FREQUENCY_REGISTER_RANGE: u16 = 1 << 11;
pub(super) const MAX_FREQUENCY_REGISTER: u16 = FREQUENCY_REGISTER_RANGE - 1;

/// A sequencer's exact phase advance per mixer sample, `per_sample /
/// denominator` phase units. Its accumulator keeps the part short of a whole
/// unit as a numerator over `denominator`, so no fraction is ever dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PhaseRate {
    pub(super) per_sample: u64,
    pub(super) denominator: u64,
}

impl PhaseRate {
    /// The rate of a sequencer taking `step_clock_hz / (2048 -
    /// frequency_register)` steps of [`PHASE_ONE`] a second. `per_sample` is
    /// the same at every register.
    pub(super) fn new(frequency_register: u16, step_clock_hz: u32) -> Self {
        let period = FREQUENCY_REGISTER_RANGE - frequency_register.min(MAX_FREQUENCY_REGISTER);
        Self {
            per_sample: u64::from(step_clock_hz) * u64::from(PHASE_ONE),
            denominator: u64::from(period) * u64::from(MIXER_RATE),
        }
    }

    /// Adds `amount / denominator` phase units to `phase + carry /
    /// denominator`. `phase` wraps modulo 2^32, a whole number of duty and
    /// wave cycles.
    pub(super) fn advance(self, phase: &mut u32, carry: &mut u64, amount: u128) {
        let total = u128::from(*carry) + amount;
        let denominator = u128::from(self.denominator);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the phase accumulator wraps, and the carry stays under the u64 denominator"
        )]
        {
            *phase = phase.wrapping_add((total / denominator) as u32);
            *carry = (total % denominator) as u64;
        }
    }

    /// [`Self::advance`] through `samples` mixer samples.
    pub(super) fn advance_samples(self, phase: &mut u32, carry: &mut u64, samples: u64) {
        let amount = u128::from(self.per_sample) * u128::from(samples);
        self.advance(phase, carry, amount);
    }

    /// Phase units per sample, for test oracles.
    #[cfg(test)]
    #[expect(
        clippy::cast_precision_loss,
        reason = "both terms are far below f64's exact integer range"
    )]
    pub(super) fn units_per_sample(self) -> f64 {
        self.per_sample as f64 / self.denominator as f64
    }
}
