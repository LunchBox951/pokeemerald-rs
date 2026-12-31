//! Pan helpers for battle animation sound sweeps.
//!
//! The animation sound tasks keep a pan inside a fixed range and sweep it from
//! a source toward a target at a per-step increment
//! (`src/battle_anim.c:1322-1346`; consumers `src/battle_anim_sound_tasks.c:78-103`
//! and `:368-389`). Both helpers are pure: they allocate nothing and draw no
//! random number. The script operands are `i8`, so callers pass those fields
//! directly and the crate needs no dependency on the asset types.

use std::cmp::Ordering;

/// The lowest animation pan, the attacker side (`SOUND_PAN_ATTACKER`,
/// `include/constants/battle_anim.h:324`).
pub const PAN_MIN: i16 = -64;

/// The highest animation pan, the target side (`SOUND_PAN_TARGET`,
/// `include/constants/battle_anim.h:325`). The range is asymmetric.
pub const PAN_MAX: i16 = 63;

/// Clamps `pan` into [`PAN_MIN`]..=[`PAN_MAX`] (`KeepPanInRange`).
///
/// Upstream's second argument, the previous pan, has no effect and is not
/// modelled.
#[must_use]
pub fn clamp_pan(pan: i16) -> i16 {
    pan.clamp(PAN_MIN, PAN_MAX)
}

/// Gives a sweep `increment` the sign that moves `source` toward `target`
/// (`CalculatePanIncrement`).
///
/// Only the magnitude of `increment` is used: a source below the target gives
/// a positive step, a source above it a negative step, and equal endpoints
/// give zero. Callers holding `i8` script operands widen them with
/// `i16::from`, so `-128` yields `128`.
///
/// Upstream takes and returns `s16`, and its magnitude is computed in `int`
/// before the result narrows back to `s16`. The one magnitude that does not
/// fit is `-32768`'s `32768`, which narrows to `-32768` in either direction;
/// this helper wraps the same way rather than inventing a different value.
/// No upstream caller reaches it: they all pass `s8` operands.
#[must_use]
pub fn pan_increment(source: i16, target: i16, increment: i16) -> i16 {
    let magnitude = increment.wrapping_abs();
    match target.cmp(&source) {
        Ordering::Greater => magnitude,
        Ordering::Equal => 0,
        Ordering::Less => magnitude.wrapping_neg(),
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_pan, pan_increment, PAN_MAX, PAN_MIN};

    #[test]
    fn pan_limits_are_the_asymmetric_upstream_range() {
        assert_eq!((PAN_MIN, PAN_MAX), (-64, 63));
    }

    #[test]
    fn clamp_holds_the_range_edges() {
        let cases = [
            (i16::MIN, -64),
            (-65, -64),
            (-64, -64),
            (0, 0),
            (63, 63),
            (64, 63),
            (i16::MAX, 63),
        ];
        for (pan, expected) in cases {
            assert_eq!(clamp_pan(pan), expected, "pan {pan}");
        }
    }

    #[test]
    fn clamp_leaves_in_range_pans_alone_and_is_idempotent() {
        for pan in i16::MIN..=i16::MAX {
            let clamped = clamp_pan(pan);
            assert!((PAN_MIN..=PAN_MAX).contains(&clamped), "pan {pan}");
            if (PAN_MIN..=PAN_MAX).contains(&pan) {
                assert_eq!(clamped, pan);
            }
            assert_eq!(clamp_pan(clamped), clamped);
        }
    }

    #[test]
    fn increment_matches_the_documented_cases() {
        let cases = [
            ((-64, 63, 2), 2),
            ((-64, 63, -2), 2),
            ((63, -64, 2), -2),
            ((63, -64, -2), -2),
            ((12, 12, -7), 0),
            ((-64, 63, 0), 0),
            ((-64, 63, -128), 128),
        ];
        for ((source, target, increment), expected) in cases {
            assert_eq!(
                pan_increment(source, target, increment),
                expected,
                "({source}, {target}, {increment})"
            );
        }
    }

    #[test]
    fn increment_sign_follows_direction_for_every_i8_increment() {
        for increment in i8::MIN..=i8::MAX {
            let increment = i16::from(increment);
            let magnitude = increment.abs();
            assert_eq!(pan_increment(-64, 63, increment), magnitude);
            assert_eq!(pan_increment(63, -64, increment), -magnitude);
            assert_eq!(pan_increment(12, 12, increment), 0);
        }
    }

    #[test]
    fn increment_depends_only_on_endpoint_order() {
        for source in i16::from(i8::MIN)..=i16::from(i8::MAX) {
            for target in [i16::MIN, -1, 0, 1, i16::MAX] {
                let step = pan_increment(source, target, -128);
                assert_eq!(step.signum(), target.cmp(&source) as i16);
            }
        }
    }

    // The expectation narrows `int` to `s16` on purpose, as upstream does.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "upstream narrows the int magnitude to s16"
    )]
    #[test]
    fn increment_covers_the_full_s16_domain() {
        for increment in i16::MIN..=i16::MAX {
            // Upstream computes the magnitude in `int`, then narrows to `s16`.
            let magnitude = i32::from(increment).abs();
            assert_eq!(pan_increment(-64, 63, increment), magnitude as i16);
            assert_eq!(pan_increment(63, -64, increment), (-magnitude) as i16);
            assert_eq!(pan_increment(12, 12, increment), 0);
        }
    }

    #[test]
    fn increment_wraps_the_unrepresentable_s16_magnitude_like_upstream() {
        assert_eq!(pan_increment(-64, 63, i16::MIN), i16::MIN);
        assert_eq!(pan_increment(63, -64, i16::MIN), i16::MIN);
        assert_eq!(pan_increment(-64, 63, i16::MAX), i16::MAX);
        assert_eq!(pan_increment(63, -64, i16::MAX), -i16::MAX);
        assert_eq!(pan_increment(i16::MIN, i16::MAX, -1), 1);
    }
}
