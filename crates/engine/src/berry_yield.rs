//! Berry-tree harvest yield.
//!
//! A tree's harvest grows with how many of its four growth stages were
//! watered. [`calculate_berry_yield`] counts the watered stages and turns that
//! count into a berry total with at most one draw from a [`RandomSource`].
//!
//! This module is the arithmetic only. Tree save layout, planting, watering
//! interactions, growth timers and the Enigma Berry override are outside it:
//! callers pass the canonical [`BerryData`] row and the four watering flags
//! they already hold.

use assets::berries::BerryData;

use crate::rng::RandomSource;

/// Number of growth stages that can be watered
/// (`pokeemerald/include/constants/berry.h:33`).
pub const NUM_WATER_STAGES: usize = WATER_STAGES_PER_BERRY as usize;

const WATER_STAGES_PER_BERRY: u8 = 4;

/// Counts how many of the four stage flags are set, each flag once and in any
/// order (`pokeemerald/src/berry.c:1187-1199`).
#[must_use]
pub fn watered_stage_count(watered: [bool; NUM_WATER_STAGES]) -> u8 {
    watered.into_iter().map(u8::from).sum()
}

/// Returns how many berries a tree of `berry` yields when the stages in
/// `watered` were watered (`pokeemerald/src/berry.c:1210-1243`).
///
/// With no stage watered the result is the berry's minimum and `rng` is not
/// touched. Otherwise exactly one draw is taken, even when the berry's minimum
/// and maximum are equal.
#[must_use]
pub fn calculate_berry_yield(
    berry: &BerryData,
    watered: [bool; NUM_WATER_STAGES],
    rng: &mut impl RandomSource,
) -> u8 {
    yield_for_water_count(
        berry.max_yield(),
        berry.min_yield(),
        watered_stage_count(watered),
        rng,
    )
}

/// Maps a watered-stage count to a yield (`pokeemerald/src/berry.c:1210-1233`),
/// rounding the extra quarter-berries half up. `min <= max` holds for every
/// canonical berry row.
fn yield_for_water_count(max: u8, min: u8, water: u8, rng: &mut impl RandomSource) -> u8 {
    if water == 0 {
        return min;
    }
    let stages = u32::from(WATER_STAGES_PER_BERRY);
    let spread = u32::from(max - min);
    let window_start = spread * u32::from(water - 1);
    let point = window_start + u32::from(rng.next_u16()) % (spread + 1);
    let mut extra = point / stages;
    if point % stages >= stages / 2 {
        extra += 1;
    }
    u8::try_from(extra + u32::from(min)).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use assets::berries::BerryTable;
    use assets::items::ItemId;

    use super::{calculate_berry_yield, watered_stage_count, yield_for_water_count};
    use crate::rng::RandomSource;

    struct ScriptedRng {
        values: Vec<u16>,
        index: usize,
    }

    impl ScriptedRng {
        fn new(values: &[u16]) -> Self {
            Self {
                values: values.to_vec(),
                index: 0,
            }
        }
    }

    impl RandomSource for ScriptedRng {
        fn next_u16(&mut self) -> u16 {
            let value = *self
                .values
                .get(self.index)
                .unwrap_or_else(|| panic!("ScriptedRng exhausted after {} draws", self.index));
            self.index += 1;
            value
        }
    }

    fn flags(mask: u8) -> [bool; 4] {
        [0, 1, 2, 3].map(|bit| mask & (1 << bit) != 0)
    }

    #[test]
    fn each_watering_flag_counts_once_in_any_order() {
        assert_eq!(watered_stage_count([false; 4]), 0);
        for bit in 0..4 {
            assert_eq!(watered_stage_count(flags(1 << bit)), 1, "flag {bit}");
        }
        for mask in 0u8..16 {
            assert_eq!(
                watered_stage_count(flags(mask)),
                u8::try_from(mask.count_ones()).unwrap(),
                "mask {mask:04b}"
            );
        }
        assert_eq!(watered_stage_count([true; 4]), 4);
    }

    #[test]
    fn cheri_bounds_are_two_and_three() {
        let table = BerryTable::new();
        let cheri = table.get(ItemId::CHERI_BERRY).unwrap();
        assert_eq!((cheri.min_yield(), cheri.max_yield()), (2, 3));
    }

    #[test]
    fn zero_watered_stages_return_the_minimum_without_a_draw() {
        let table = BerryTable::new();
        let cheri = table.get(ItemId::CHERI_BERRY).unwrap();
        let mut rng = ScriptedRng::new(&[]);
        assert_eq!(calculate_berry_yield(cheri, [false; 4], &mut rng), 2);
        assert_eq!(rng.index, 0);
    }

    #[test]
    fn cheri_yield_follows_the_watering_count_for_draws_zero_and_one() {
        let table = BerryTable::new();
        let cheri = table.get(ItemId::CHERI_BERRY).unwrap();
        let expected = [(1, [2, 2]), (2, [2, 3]), (3, [3, 3]), (4, [3, 3])];
        for (count, [for_zero, for_one]) in expected {
            for (draw, want) in [(0, for_zero), (1, for_one)] {
                let mut rng = ScriptedRng::new(&[draw]);
                let watered = flags((1u8 << count) - 1);
                assert_eq!(
                    calculate_berry_yield(cheri, watered, &mut rng),
                    want,
                    "count {count} draw {draw}"
                );
                assert_eq!(rng.index, 1, "count {count} draw {draw} takes one draw");
            }
        }
    }

    #[test]
    fn every_flag_subset_of_a_count_yields_the_same_result() {
        let table = BerryTable::new();
        let cheri = table.get(ItemId::CHERI_BERRY).unwrap();
        for mask in 1u8..16 {
            let mut rng = ScriptedRng::new(&[1]);
            let got = calculate_berry_yield(cheri, flags(mask), &mut rng);
            let want = if watered_stage_count(flags(mask)) == 1 {
                2
            } else {
                3
            };
            assert_eq!(got, want, "mask {mask:04b}");
            assert_eq!(rng.index, 1);
        }
    }

    #[test]
    fn draw_selects_a_point_by_inclusive_modulo() {
        // Spread 4, one watered stage: the window is 0..=4, so the modulus is 5.
        let want = [(0, 2), (1, 2), (2, 3), (3, 3), (4, 3)];
        for (draw, expected) in want {
            let mut rng = ScriptedRng::new(&[draw]);
            assert_eq!(yield_for_water_count(6, 2, 1, &mut rng), expected, "{draw}");
        }
        // Draws past the modulus wrap; 5 wraps to point 0 and 65534 to point 4.
        for (draw, expected) in [(5, 2), (7, 3), (65534, 3)] {
            let mut rng = ScriptedRng::new(&[draw]);
            assert_eq!(yield_for_water_count(6, 2, 1, &mut rng), expected, "{draw}");
        }
        // Three watered stages: the window is 8..=12 and both ends are reachable.
        let mut rng = ScriptedRng::new(&[4]);
        assert_eq!(yield_for_water_count(6, 2, 3, &mut rng), 5);
        let mut rng = ScriptedRng::new(&[0]);
        assert_eq!(yield_for_water_count(6, 2, 3, &mut rng), 4);
    }

    #[test]
    fn extra_yield_rounds_half_up() {
        // Spread 4, two watered stages: the window is 4..=8.
        let want = [(0, 3), (1, 3), (2, 4), (3, 4), (4, 4)];
        for (draw, expected) in want {
            let mut rng = ScriptedRng::new(&[draw]);
            assert_eq!(yield_for_water_count(6, 2, 2, &mut rng), expected, "{draw}");
        }
        // Spread 3, four watered stages: the window is 9..=12.
        let want = [(0, 5), (1, 6), (2, 6), (3, 6)];
        for (draw, expected) in want {
            let mut rng = ScriptedRng::new(&[draw]);
            assert_eq!(yield_for_water_count(6, 3, 4, &mut rng), expected, "{draw}");
        }
    }

    #[test]
    fn equal_bounds_still_draw_once_for_a_watered_tree() {
        let mut rng = ScriptedRng::new(&[0xFFFF]);
        assert_eq!(yield_for_water_count(3, 3, 4, &mut rng), 3);
        assert_eq!(rng.index, 1);

        let mut rng = ScriptedRng::new(&[]);
        assert_eq!(yield_for_water_count(3, 3, 0, &mut rng), 3);
        assert_eq!(rng.index, 0);
    }
}
