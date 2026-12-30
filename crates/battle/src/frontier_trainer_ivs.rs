//! Battle Frontier trainer fixed-IV tiers.
//!
//! Re-expresses `GetFrontierTrainerFixedIvs` (`src/battle_tower.c:3288-3310`):
//! a Frontier trainer's Pokémon take one IV for every stat, set by the
//! trainer's index. The tier bounds are `FRONTIER_TRAINER_*` values in
//! `include/constants/battle_frontier_trainers.h`.
//!
//! This is not the ordinary trainer rule, [`crate::battle::trainer::fixed_ivs`],
//! which scales a `gTrainers` party entry's IV byte.

use assets::FrontierTrainerId;

use crate::pokemon::MAX_IV;

/// The IV every stat of a Frontier trainer's Pokémon takes.
///
/// Every index is accepted: 220 and up, including those past the last trainer
/// (299), give [`MAX_IV`]. Pure; no RNG is drawn and no state is read.
#[must_use]
pub const fn frontier_trainer_fixed_iv(trainer_id: FrontierTrainerId) -> u8 {
    match trainer_id.index() {
        ..=99 => 3,
        100..=119 => 6,
        120..=139 => 9,
        140..=159 => 12,
        160..=179 => 15,
        180..=199 => 18,
        200..=219 => 21,
        220.. => MAX_IV,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iv(index: u16) -> u8 {
        frontier_trainer_fixed_iv(FrontierTrainerId(index))
    }

    #[test]
    fn each_tier_boundary_steps_to_the_next_iv() {
        for (last, below, above) in [
            (99, 3, 6),
            (119, 6, 9),
            (139, 9, 12),
            (159, 12, 15),
            (179, 15, 18),
            (199, 18, 21),
            (219, 21, 31),
        ] {
            assert_eq!(iv(last), below, "index {last}");
            assert_eq!(iv(last + 1), above, "index {}", last + 1);
        }
    }

    #[test]
    fn the_extremes_and_past_the_last_trainer_are_accepted() {
        assert_eq!(iv(0), 3);
        assert_eq!(iv(299), 31);
        assert_eq!(iv(300), 31);
        assert_eq!(iv(u16::MAX), 31);
    }

    #[test]
    fn every_index_matches_the_range_table() {
        let tiers = [
            (0..=99, 3),
            (100..=119, 6),
            (120..=139, 9),
            (140..=159, 12),
            (160..=179, 15),
            (180..=199, 18),
            (200..=219, 21),
            (220..=u16::MAX, 31),
        ];
        let mut walked = 0_u32;
        for (range, expected) in tiers {
            for index in range {
                assert_eq!(u32::from(index), walked, "the table skips or repeats");
                assert_eq!(iv(index), expected, "index {index}");
                walked += 1;
            }
        }
        assert_eq!(walked, 0x1_0000);
    }
}
