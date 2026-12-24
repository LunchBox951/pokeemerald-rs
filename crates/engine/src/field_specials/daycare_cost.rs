//! The Day Care withdrawal fee.

/// The fee for taking back a deposited Pokemon that gained `levels_gained`
/// levels, as upstream's `PrepareDaycareCostStringForSelectedMon`
/// (`src/daycare.c:313-322`) computes it: 100 plus 100 per level gained.
///
/// `levels_gained` is the `u8` that upstream's `GetNumLevelsGainedFromSteps`
/// returns, here [`super::DaycareLevels::levels_gained`]. Returns the fee as a
/// plain number, 100 for no gain and at most 25600 for 255 levels; it cannot
/// overflow and draws no random number. There is no error case.
///
/// Not modelled: the nickname, the padded cost string, taking the money and
/// the script that calls it.
#[must_use]
pub const fn daycare_fee(levels_gained: u8) -> u32 {
    100 + 100 * levels_gained as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_gains_map_to_their_fees() {
        let cases = [
            (0, 100),
            (1, 200),
            (2, 300),
            (98, 9900),
            (99, 10000),
            (255, 25600),
        ];
        for (gain, fee) in cases {
            assert_eq!(daycare_fee(gain), fee, "gain {gain}");
        }
    }

    #[test]
    fn every_gain_costs_one_hundred_per_level_above_the_base() {
        for gain in 0..=u8::MAX {
            let expected = 100 * (u64::from(gain) + 1);
            assert_eq!(u64::from(daycare_fee(gain)), expected, "gain {gain}");
        }
    }

    #[test]
    fn the_fee_rises_by_exactly_one_hundred_per_level() {
        for gain in 0..u8::MAX {
            assert_eq!(
                daycare_fee(gain + 1) - daycare_fee(gain),
                100,
                "gain {gain}"
            );
        }
    }
}
