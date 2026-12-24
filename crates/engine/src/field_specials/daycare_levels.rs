//! The levels a deposited Pokemon gains from the steps walked.

use assets::{experience_for_level, GrowthRate, MAX_LEVEL};

/// What a deposit would come to if it were taken back now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DaycareLevels {
    /// The level reached by the deposited experience plus the steps.
    pub projected_level: u8,
    /// [`Self::projected_level`] minus the deposited level, wrapped to a `u8`.
    pub levels_gained: u8,
}

/// Projects a deposit's level as upstream's `GetNumLevelsGainedFromSteps`
/// does (`src/daycare.c:286-303`), one experience point per step.
///
/// As upstream, the experience sum wraps at 32 bits and the level difference
/// wraps at 8 bits, so a sum that wraps to a lower level reports a large gain.
/// Draws no random number and has no error case. The caller picks an occupied
/// deposit and resolves its species' growth rate.
#[must_use]
pub fn daycare_levels_gained(
    growth_rate: GrowthRate,
    deposited_experience: u32,
    steps: u32,
) -> DaycareLevels {
    let deposited_level = level_from_experience(growth_rate, deposited_experience);
    let projected_level =
        level_from_experience(growth_rate, deposited_experience.wrapping_add(steps));
    DaycareLevels {
        projected_level,
        levels_gained: projected_level.wrapping_sub(deposited_level),
    }
}

/// The level `experience` reaches, as upstream's `GetLevelFromBoxMonExp`
/// (`src/pokemon.c:2922-2931`) finds it. Zero experience is level 0, below the
/// level-1 threshold of one point.
fn level_from_experience(growth_rate: GrowthRate, experience: u32) -> u8 {
    (1..=MAX_LEVEL)
        .take_while(|&level| {
            experience_for_level(growth_rate, level).is_ok_and(|threshold| threshold <= experience)
        })
        .last()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use crate::field_specials::{daycare_fee, daycare_levels_gained, DaycareLevels};
    use assets::GrowthRate;

    /// `(curve, level-10 total, level-11 total, level-100 total)`, evaluated
    /// from the formulas in upstream's `experience_tables.h`.
    const CURVES: [(GrowthRate, u32, u32, u32); 6] = [
        (GrowthRate::MediumFast, 1_000, 1_331, 1_000_000),
        (GrowthRate::Erratic, 1_800, 2_369, 600_000),
        (GrowthRate::Fluctuating, 540, 745, 1_640_000),
        (GrowthRate::MediumSlow, 560, 742, 1_059_860),
        (GrowthRate::Fast, 800, 1_064, 800_000),
        (GrowthRate::Slow, 1_250, 1_663, 1_250_000),
    ];

    fn levels(projected_level: u8, levels_gained: u8) -> DaycareLevels {
        DaycareLevels {
            projected_level,
            levels_gained,
        }
    }

    #[test]
    fn zero_steps_gain_nothing_on_every_curve() {
        for (curve, level_10, _, _) in CURVES {
            assert_eq!(
                daycare_levels_gained(curve, level_10, 0),
                levels(10, 0),
                "{curve:?}"
            );
        }
    }

    #[test]
    fn the_next_level_needs_its_exact_threshold_on_every_curve() {
        for (curve, level_10, level_11, _) in CURVES {
            let needed = level_11 - level_10;
            assert_eq!(
                daycare_levels_gained(curve, level_10, needed - 1),
                levels(10, 0),
                "{curve:?} one below"
            );
            assert_eq!(
                daycare_levels_gained(curve, level_10, needed),
                levels(11, 1),
                "{curve:?} exact"
            );
        }
    }

    #[test]
    fn a_long_walk_gains_several_levels() {
        assert_eq!(
            daycare_levels_gained(GrowthRate::MediumFast, 125, 875),
            levels(10, 5)
        );
    }

    #[test]
    fn level_100_is_the_highest_projection() {
        let curve = GrowthRate::MediumFast;
        assert_eq!(daycare_levels_gained(curve, 970_299, 29_700), levels(99, 0));
        assert_eq!(
            daycare_levels_gained(curve, 970_299, 29_701),
            levels(100, 1)
        );
        assert_eq!(
            daycare_levels_gained(curve, 1_000_000, 123_456),
            levels(100, 0)
        );
        for (curve, _, _, level_100) in CURVES {
            for steps in [0, 1] {
                assert_eq!(
                    daycare_levels_gained(curve, level_100, steps),
                    levels(100, 0),
                    "{curve:?} steps {steps}"
                );
            }
        }
    }

    #[test]
    fn zero_stored_experience_is_level_zero_on_every_curve() {
        for (curve, _, _, _) in CURVES {
            assert_eq!(
                daycare_levels_gained(curve, 0, 0),
                levels(0, 0),
                "{curve:?}"
            );
            assert_eq!(
                daycare_levels_gained(curve, 0, 1),
                levels(1, 1),
                "{curve:?}"
            );
        }
        assert_eq!(
            daycare_levels_gained(GrowthRate::MediumFast, 0, 8),
            levels(2, 2)
        );
    }

    #[test]
    fn experience_and_steps_use_all_32_bits() {
        let curve = GrowthRate::MediumFast;
        assert_eq!(daycare_levels_gained(curve, 0x0100_0000, 0), levels(100, 0));
        assert_eq!(
            daycare_levels_gained(curve, 0, 0x0100_0000),
            levels(100, 100)
        );
        assert_eq!(daycare_levels_gained(curve, u32::MAX, 0), levels(100, 0));
    }

    #[test]
    fn a_wrapped_sum_wraps_the_level_difference() {
        let curve = GrowthRate::MediumFast;
        // The sum wraps to 0: level 0 minus level 100.
        assert_eq!(daycare_levels_gained(curve, u32::MAX, 1), levels(0, 156));
        // The sum wraps to 1: level 1 minus level 100.
        assert_eq!(daycare_levels_gained(curve, u32::MAX, 2), levels(1, 157));
        // The sum wraps to 124: level 4 minus level 5.
        assert_eq!(daycare_levels_gained(curve, 125, u32::MAX), levels(4, 255));
    }

    #[test]
    fn the_gain_sets_the_withdrawal_fee() {
        // (steps from 125 experience, gain, fee)
        for (steps, gain, fee) in [(0, 0, 100), (875, 5, 600), (u32::MAX, 255, 25_600)] {
            let projected = daycare_levels_gained(GrowthRate::MediumFast, 125, steps);
            assert_eq!(projected.levels_gained, gain, "steps {steps}");
            assert_eq!(daycare_fee(projected.levels_gained), fee, "steps {steps}");
        }
    }
}
