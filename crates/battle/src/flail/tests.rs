use assets::MoveId;

use super::{ensure_resolvable, flail_power, is_flail_effect, EFFECT_FLAIL};
use crate::dex::Dex;
use crate::error::BattleError;

#[test]
fn power_at_a_maximum_of_100_follows_the_scaled_fraction_bands() {
    let cases = [
        (100, 20),
        (69, 20),
        (68, 40),
        (36, 40),
        (35, 80),
        (34, 80),
        (11, 100),
        (10, 150),
        (5, 150),
        (4, 200),
        (3, 200),
        (2, 200),
        (1, 200),
    ];
    for (hp, power) in cases {
        assert_eq!(flail_power(hp, 100), power, "{hp} of 100 HP");
    }
}

#[test]
fn a_fraction_that_truncates_to_zero_with_hp_left_gives_the_top_power() {
    assert_eq!(flail_power(1, 300), 200);
}

#[test]
fn every_band_edge_at_a_maximum_of_48_is_its_own_table_bound() {
    let cases = [
        (1, 200),
        (2, 150),
        (4, 150),
        (5, 100),
        (9, 100),
        (10, 80),
        (16, 80),
        (17, 40),
        (32, 40),
        (33, 20),
        (48, 20),
    ];
    for (hp, power) in cases {
        assert_eq!(flail_power(hp, 48), power, "{hp} of 48 HP");
    }
}

#[test]
fn malformed_hp_values_fall_back_without_panicking() {
    assert_eq!(flail_power(5, 0), 200);
    assert_eq!(flail_power(0, 0), 200);
    assert_eq!(flail_power(101, 100), 20);
}

#[test]
fn full_hp_above_the_32_bit_product_boundary_keeps_the_lowest_power() {
    assert_eq!(flail_power(u32::MAX, u32::MAX), 20);
    assert_eq!(flail_power(100_000_000, 100_000_000), 20);
}

#[test]
fn partial_hp_above_the_32_bit_product_boundary_follows_the_scaled_fraction_bands() {
    // Every hp here times 48 exceeds `u32::MAX`, so a capped product would
    // shrink each fraction toward the top power.
    let max_hp = u32::MAX;
    let cases = [
        (max_hp / 2, 40),
        (max_hp / 4 * 3, 20),
        (max_hp / 3, 80),
        (max_hp / 5, 100),
        (max_hp / 10, 150),
        (max_hp / 48 - 1, 200),
    ];
    for (hp, power) in cases {
        assert_eq!(flail_power(hp, max_hp), power, "{hp} of {max_hp} HP");
    }
}

#[test]
fn an_hp_above_a_maximum_above_the_boundary_still_takes_the_weakest_row() {
    assert_eq!(flail_power(u32::MAX, u32::MAX - 1), 20);
}

#[test]
fn flail_and_reversal_are_admitted_and_other_moves_are_not() {
    let dex = Dex::new();
    assert_eq!(ensure_resolvable(&dex, MoveId::FLAIL), Ok(()));
    assert_eq!(ensure_resolvable(&dex, MoveId::REVERSAL), Ok(()));
    assert_eq!(
        ensure_resolvable(&dex, MoveId::TACKLE),
        Err(BattleError::UnsupportedMoveEffect(MoveId::TACKLE))
    );
    assert!(is_flail_effect(EFFECT_FLAIL));
}
