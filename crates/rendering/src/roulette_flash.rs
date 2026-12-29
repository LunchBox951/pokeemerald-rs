//! Roulette's existing-colour palette flash (S-2).
//!
//! Models one update of `RouletteFlash_FadePalette`
//! (`pokeemerald/src/palette_util.c:53-112`), which shifts a span's own
//! colours away from the unfaded palette and back again.
//! [`fade_existing_palette_step`] owns the update contract.
//!
//! Out of scope: delay scheduling, selection masks, palette registration,
//! replacement-colour flashing and pulse blends.

use crate::palette::Bgr555;

/// Which way the colours of a flashing span are moving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RouletteFadePhase {
    /// Moving away from the unfaded colours, limited only by the 5-bit range.
    Away,
    /// Moving back, limited by the unfaded colours.
    Return,
}

/// The cycle state one flashing span carries between updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RouletteFadeState {
    /// The current direction of travel.
    pub phase: RouletteFadePhase,
    /// Updates counted in this phase. Signed 8-bit, as upstream stores it
    /// (`pokeemerald/include/palette_util.h:56`): 127 increments to -128.
    pub cycle_counter: i8,
    /// The signed amount added to each channel.
    pub delta: i8,
}

/// Apply one update to the selected span `faded`, whose unfaded colours are
/// the same span `unfaded`.
///
/// Each channel moves by `state.delta` on its own, or not at all: in
/// [`RouletteFadePhase::Away`] only if the result stays within 0 to 31, and in
/// [`RouletteFadePhase::Return`] only if it does not pass the unfaded channel.
///
/// The counter then advances, even for an empty span. An update that finds it
/// already equal to `cycle_count` instead resets it, negates the delta and
/// switches phase, so a count of 8 switches on the ninth update. A negative
/// count matches only after the counter has wrapped.
///
/// # Panics
///
/// Panics if the two spans differ in length.
pub fn fade_existing_palette_step(
    faded: &mut [Bgr555],
    unfaded: &[Bgr555],
    state: &mut RouletteFadeState,
    cycle_count: i8,
) {
    assert_eq!(
        faded.len(),
        unfaded.len(),
        "faded and unfaded spans must have the same length"
    );
    let RouletteFadeState { phase, delta, .. } = *state;
    for (color, original) in faded.iter_mut().zip(unfaded) {
        *color = Bgr555::from_channels(
            step_channel(color.r5(), original.r5(), phase, delta),
            step_channel(color.g5(), original.g5(), phase, delta),
            step_channel(color.b5(), original.b5(), phase, delta),
        );
    }

    if state.cycle_counter == cycle_count {
        state.cycle_counter = 0;
        state.delta = delta.wrapping_neg();
        state.phase = match phase {
            RouletteFadePhase::Away => RouletteFadePhase::Return,
            RouletteFadePhase::Return => RouletteFadePhase::Away,
        };
    } else {
        state.cycle_counter = state.cycle_counter.wrapping_add(1);
    }
}

fn step_channel(current: u8, original: u8, phase: RouletteFadePhase, delta: i8) -> u8 {
    const CHANNEL_MAX: u8 = 31;
    current
        .checked_add_signed(delta)
        .filter(|&next| match phase {
            RouletteFadePhase::Away => next <= CHANNEL_MAX,
            RouletteFadePhase::Return if delta < 0 => next >= original,
            RouletteFadePhase::Return => next <= original,
        })
        .unwrap_or(current)
}

#[cfg(test)]
mod tests {
    use super::RouletteFadePhase::{Away, Return};
    use super::*;

    type Channels = (u8, u8, u8);

    fn color((r, g, b): Channels) -> Bgr555 {
        Bgr555::from_channels(r, g, b)
    }

    fn state(phase: RouletteFadePhase, cycle_counter: i8, delta: i8) -> RouletteFadeState {
        RouletteFadeState {
            phase,
            cycle_counter,
            delta,
        }
    }

    fn stepped(
        phase: RouletteFadePhase,
        delta: i8,
        current: Channels,
        original: Channels,
    ) -> Bgr555 {
        let mut faded = [color(current)];
        fade_existing_palette_step(
            &mut faded,
            &[color(original)],
            &mut state(phase, 0, delta),
            8,
        );
        faded[0]
    }

    /// Run one update per `expected` row, checking colour and state after each.
    fn assert_trace(
        original: Channels,
        mut current: RouletteFadeState,
        cycle_count: i8,
        expected: &[(Channels, RouletteFadePhase, i8, i8)],
    ) {
        let unfaded = [color(original)];
        let mut faded = unfaded;
        for (update, &(channels, phase, counter, delta)) in (1..).zip(expected) {
            fade_existing_palette_step(&mut faded, &unfaded, &mut current, cycle_count);
            assert_eq!(
                (faded[0], current),
                (color(channels), state(phase, counter, delta)),
                "update {update}"
            );
        }
    }

    #[test]
    fn away_moves_each_channel_only_while_it_stays_in_range() {
        for (delta, current, expected) in [
            (1, (0, 31, 15), (1, 31, 16)),
            (-1, (0, 31, 15), (0, 30, 14)),
            (2, (30, 31, 0), (30, 31, 2)),
            (-2, (1, 0, 31), (1, 0, 29)),
            (31, (0, 1, 31), (31, 1, 31)),
        ] {
            assert_eq!(
                stepped(Away, delta, current, (7, 7, 7)),
                color(expected),
                "delta {delta} from {current:?}"
            );
        }
    }

    #[test]
    fn return_stops_each_channel_at_its_unfaded_value() {
        const ORIGINAL: Channels = (4, 10, 29);
        for (delta, current, expected) in [
            (-1, (5, 11, 31), (4, 10, 30)),
            (-1, ORIGINAL, ORIGINAL),
            (1, (3, 9, 27), (4, 10, 28)),
            (1, ORIGINAL, ORIGINAL),
            // A step that would overshoot is skipped, not clamped.
            (-2, (5, 11, 30), (5, 11, 30)),
            (2, (3, 9, 28), (3, 9, 28)),
            // So is a step from the far side of the unfaded value.
            (-1, (3, 9, 28), (3, 9, 28)),
            (1, (5, 11, 30), (5, 11, 30)),
        ] {
            assert_eq!(
                stepped(Return, delta, current, ORIGINAL),
                color(expected),
                "delta {delta} from {current:?}"
            );
        }
    }

    #[test]
    fn cycle_count_zero_switches_after_every_update() {
        let original = (0, 15, 31);
        assert_trace(
            original,
            state(Away, 0, 1),
            0,
            &[
                ((1, 16, 31), Return, 0, -1),
                (original, Away, 0, 1),
                ((1, 16, 31), Return, 0, -1),
                (original, Away, 0, 1),
            ],
        );
        assert_trace(
            original,
            state(Away, 0, -1),
            0,
            &[
                ((0, 14, 30), Return, 0, 1),
                (original, Away, 0, -1),
                ((0, 14, 30), Return, 0, 1),
                (original, Away, 0, -1),
            ],
        );
    }

    #[test]
    fn cycle_count_eight_updates_colors_then_switches_on_the_ninth() {
        assert_trace(
            (10, 20, 30),
            state(Away, 0, 1),
            8,
            &[
                ((11, 21, 31), Away, 1, 1),
                ((12, 22, 31), Away, 2, 1),
                ((13, 23, 31), Away, 3, 1),
                ((14, 24, 31), Away, 4, 1),
                ((15, 25, 31), Away, 5, 1),
                ((16, 26, 31), Away, 6, 1),
                ((17, 27, 31), Away, 7, 1),
                ((18, 28, 31), Away, 8, 1),
                ((19, 29, 31), Return, 0, -1),
                ((18, 28, 30), Return, 1, -1),
                ((17, 27, 30), Return, 2, -1),
                ((16, 26, 30), Return, 3, -1),
                ((15, 25, 30), Return, 4, -1),
                ((14, 24, 30), Return, 5, -1),
                ((13, 23, 30), Return, 6, -1),
                ((12, 22, 30), Return, 7, -1),
                ((11, 21, 30), Return, 8, -1),
                ((10, 20, 30), Away, 0, 1),
            ],
        );
    }

    #[test]
    fn empty_span_still_cycles() {
        let mut current = state(Away, 0, 1);
        for counter in 1..=8 {
            fade_existing_palette_step(&mut [], &[], &mut current, 8);
            assert_eq!(current, state(Away, counter, 1));
        }
        fade_existing_palette_step(&mut [], &[], &mut current, 8);
        assert_eq!(current, state(Return, 0, -1));
    }

    #[test]
    fn counter_wraps_as_signed_eight_bit_before_matching_a_negative_count() {
        let mut current = state(Away, 0, 1);
        for counter in (1..=i8::MAX).chain(i8::MIN..=-1) {
            fade_existing_palette_step(&mut [], &[], &mut current, -1);
            assert_eq!(current, state(Away, counter, 1));
        }
        fade_existing_palette_step(&mut [], &[], &mut current, -1);
        assert_eq!(current, state(Return, 0, -1));
    }

    #[test]
    fn only_the_selected_span_changes() {
        let unfaded = [color((10, 10, 10)); 4];
        let mut faded = unfaded;
        fade_existing_palette_step(&mut faded[1..3], &unfaded[1..3], &mut state(Away, 0, 1), 8);
        let (kept, moved) = (color((10, 10, 10)), color((11, 11, 11)));
        assert_eq!(faded, [kept, moved, moved, kept]);
    }

    #[test]
    #[should_panic(expected = "same length")]
    fn spans_of_different_lengths_are_rejected() {
        fade_existing_palette_step(
            &mut [Bgr555::default(); 2],
            &[Bgr555::default()],
            &mut state(Away, 0, 1),
            8,
        );
    }
}
