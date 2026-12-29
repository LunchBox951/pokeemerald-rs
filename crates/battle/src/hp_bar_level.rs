//! The five health-bar levels of `GetHPBarLevel`
//! (`pokeemerald/src/battle_interface.c:2527-2549`), over signed 16-bit HP.

use crate::error::BattleError;

/// `B_HEALTHBAR_PIXELS` (`pokeemerald/src/battle_interface.c:2236`).
const HEALTH_BAR_PIXELS: i32 = 48;

/// A health-bar level, ordered from emptiest to fullest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HpBarLevel {
    /// No filled pixels.
    Empty,
    /// From 1 to 9 pixels.
    Red,
    /// From 10 to 24 pixels.
    Yellow,
    /// More than 24 pixels, with HP unequal to maximum HP.
    Green,
    /// HP equal to maximum HP.
    Full,
}

/// Classifies `hp` against `max_hp`.
///
/// Equal values are [`HpBarLevel::Full`], zero included. Otherwise the level
/// follows the pixels filled on a 48-pixel bar: `hp * 48 / max_hp`, truncated
/// toward zero and narrowed to its low 8 bits, where zero pixels become one
/// for a positive `hp`. HP above `max_hp` or negative inputs can therefore
/// wrap to any level below `Full`.
///
/// # Errors
///
/// [`BattleError::ZeroHpBarMaximum`] when `max_hp` is zero and `hp` is not.
pub fn hp_bar_level(hp: i16, max_hp: i16) -> Result<HpBarLevel, BattleError> {
    if hp == max_hp {
        return Ok(HpBarLevel::Full);
    }
    let quotient = (i32::from(hp) * HEALTH_BAR_PIXELS)
        .checked_div(i32::from(max_hp))
        .ok_or(BattleError::ZeroHpBarMaximum(hp))?;
    let [narrowed, ..] = quotient.to_le_bytes();
    let pixels = if narrowed == 0 && hp > 0 { 1 } else { narrowed };
    Ok(match pixels {
        0 => HpBarLevel::Empty,
        1..=9 => HpBarLevel::Red,
        10..=24 => HpBarLevel::Yellow,
        25.. => HpBarLevel::Green,
    })
}

#[cfg(test)]
mod tests {
    use super::HpBarLevel::{Empty, Full, Green, Red, Yellow};
    use super::{hp_bar_level, HpBarLevel};
    use crate::error::BattleError;

    fn assert_levels(max_hp: i16, cases: &[(i16, HpBarLevel)]) {
        for &(hp, level) in cases {
            assert_eq!(hp_bar_level(hp, max_hp), Ok(level), "{hp}/{max_hp}");
        }
    }

    #[test]
    fn max_48_pins_every_level_boundary() {
        assert_levels(
            48,
            &[
                (0, Empty),
                (1, Red),
                (9, Red),
                (10, Yellow),
                (24, Yellow),
                (25, Green),
                (47, Green),
                (48, Full),
            ],
        );
    }

    #[test]
    fn max_100_uses_pixel_thresholds_not_percentages() {
        assert_levels(100, &[(20, Red), (21, Yellow), (52, Yellow), (53, Green)]);
    }

    #[test]
    fn tiny_positive_hp_keeps_a_red_pixel() {
        assert_levels(i16::MAX, &[(1, Red)]);
    }

    #[test]
    fn equal_values_are_full_before_any_division() {
        for hp in [0, 48, -7, i16::MAX] {
            assert_eq!(hp_bar_level(hp, hp), Ok(Full), "{hp}/{hp}");
        }
    }

    #[test]
    fn hp_above_maximum_narrows_to_eight_bits() {
        let unnarrowed_level = |pixels: i64| match pixels {
            25.. => Green,
            10.. => Yellow,
            1.. => Red,
            _ => Empty,
        };
        for (hp, pixels, level) in [
            (256, 1, Red),
            (265, 9, Red),
            (266, 10, Yellow),
            (280, 24, Yellow),
            (512, 1, Red),
        ] {
            let wide = i64::from(hp) * 48 / 48;
            assert_eq!((wide % 256).max(1), pixels, "{hp}/48");
            assert_eq!(unnarrowed_level(wide), Green, "{hp}/48");
            assert_eq!(hp_bar_level(hp, 48), Ok(level), "{hp}/48");
        }
        assert_levels(48, &[(49, Green), (281, Green)]);
    }

    #[test]
    fn negative_inputs_truncate_toward_zero_and_narrow() {
        // -48 / 48 narrows to 255; -12288 / 48 narrows to 0, with no bump.
        assert_levels(48, &[(-1, Green), (-256, Empty)]);
        assert_levels(100, &[(-1, Empty)]);
        assert_levels(-100, &[(1, Red)]);
        assert_levels(-48, &[(-1, Red)]);
        assert_levels(-1, &[(i16::MIN, Empty)]);
    }

    #[test]
    fn unequal_pair_with_zero_maximum_is_a_checked_error() {
        for hp in [1, -1, i16::MIN, i16::MAX] {
            assert_eq!(
                hp_bar_level(hp, 0),
                Err(BattleError::ZeroHpBarMaximum(hp)),
                "{hp}/0"
            );
        }
        assert_eq!(
            BattleError::ZeroHpBarMaximum(1).to_string(),
            "HP `1` has no bar level at maximum HP 0"
        );
    }

    #[test]
    fn levels_order_from_empty_to_full() {
        let levels = [0, 1, 10, 25, 48].map(|hp| hp_bar_level(hp, 48).unwrap());
        assert!(
            levels.windows(2).all(|pair| pair[0] < pair[1]),
            "{levels:?}"
        );
    }
}
