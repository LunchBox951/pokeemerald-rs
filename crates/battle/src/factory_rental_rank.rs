//! Battle Factory past-rental rank.
//!
//! Re-expresses `GetNumPastRentalsRank` (`src/battle_factory.c:868-887`), the
//! rank by which the facility raises rental quality: only the low byte of the
//! saved 16-bit past-rental count is ranked, from 0 to 5.
//!
//! The classifier is pure: it reads no save state and draws no random number.
//! Choosing and reading the saved cell that holds the count is the caller's.

/// Ranks a saved past-rental count from 0 to 5.
///
/// Only the low byte of `past_rentals` counts, so the rank starts over every
/// 256 rentals: 256 ranks 0, like a count of 0.
#[must_use]
pub fn past_rentals_rank(past_rentals: u16) -> u8 {
    let [low_byte, _] = past_rentals.to_le_bytes();
    match low_byte {
        0..=14 => 0,
        15..=21 => 1,
        22..=28 => 2,
        29..=35 => 3,
        36..=42 => 4,
        43..=u8::MAX => 5,
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::*;

    #[test]
    fn each_threshold_is_the_first_count_of_the_next_rank() {
        let cases = [
            (0, 0),
            (14, 0),
            (15, 1),
            (21, 1),
            (22, 2),
            (28, 2),
            (29, 3),
            (35, 3),
            (36, 4),
            (42, 4),
            (43, 5),
            (255, 5),
        ];
        for (past_rentals, rank) in cases {
            assert_eq!(past_rentals_rank(past_rentals), rank, "{past_rentals}");
        }
    }

    #[test]
    fn counts_above_a_byte_rank_on_their_low_byte() {
        for (past_rentals, rank) in [(256, 0), (271, 1), (299, 5), (65535, 5)] {
            assert_eq!(past_rentals_rank(past_rentals), rank, "{past_rentals}");
        }
    }

    #[test]
    fn every_count_ranks_by_the_interval_holding_its_low_byte() {
        let intervals: [(RangeInclusive<u16>, u8); 6] = [
            (0..=14, 0),
            (15..=21, 1),
            (22..=28, 2),
            (29..=35, 3),
            (36..=42, 4),
            (43..=255, 5),
        ];
        for past_rentals in 0..=u16::MAX {
            let low_byte = past_rentals % 256;
            let (_, rank) = intervals
                .iter()
                .find(|(counts, _)| counts.contains(&low_byte))
                .expect("the intervals cover every byte");
            assert_eq!(past_rentals_rank(past_rentals), *rank, "{past_rentals}");
        }
    }
}
