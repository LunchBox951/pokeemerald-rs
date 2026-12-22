use assets::MoveId;

use super::{ensure_resolvable, eruption_power, is_eruption_effect, EFFECT_ERUPTION};
use crate::dex::Dex;
use crate::error::BattleError;

const MOVE_POWER: u8 = 150;

#[test]
fn power_at_a_maximum_of_100_is_linear_in_remaining_hp() {
    let cases = [
        (100, 150),
        (99, 148),
        (67, 100),
        (66, 99),
        (50, 75),
        (2, 3),
        (1, 1),
    ];
    for (hp, power) in cases {
        assert_eq!(eruption_power(hp, 100, MOVE_POWER), power, "{hp} of 100 HP");
    }
}

#[test]
fn the_minimum_is_one_power_when_the_share_truncates_to_zero() {
    assert_eq!(eruption_power(1, 300, MOVE_POWER), 1);
    assert_eq!(eruption_power(1, 151, MOVE_POWER), 1);
}

#[test]
fn the_product_is_taken_before_the_division() {
    // Dividing first would truncate 149 / 300 to 0 and give the minimum.
    assert_eq!(eruption_power(149, 300, MOVE_POWER), 74);
}

#[test]
fn the_largest_hp_values_do_not_overflow() {
    assert_eq!(eruption_power(65_535, 65_535, MOVE_POWER), 150);
    assert_eq!(eruption_power(65_534, 65_535, MOVE_POWER), 149);
    assert_eq!(eruption_power(u32::MAX, u32::MAX, MOVE_POWER), 150);
}

#[test]
fn malformed_hp_values_do_not_panic() {
    assert_eq!(eruption_power(5, 0, MOVE_POWER), 1);
    assert_eq!(eruption_power(0, 0, MOVE_POWER), 1);
    assert_eq!(eruption_power(0, 100, MOVE_POWER), 1);
    assert_eq!(eruption_power(200, 100, MOVE_POWER), 150);
    assert_eq!(eruption_power(u32::MAX, 1, MOVE_POWER), 150);
}

#[test]
fn eruption_and_water_spout_are_admitted_and_other_moves_are_not() {
    let dex = Dex::new();
    assert_eq!(ensure_resolvable(&dex, MoveId::ERUPTION), Ok(()));
    assert_eq!(ensure_resolvable(&dex, MoveId::WATER_SPOUT), Ok(()));
    assert_eq!(
        ensure_resolvable(&dex, MoveId::TACKLE),
        Err(BattleError::UnsupportedMoveEffect(MoveId::TACKLE))
    );
    assert!(is_eruption_effect(EFFECT_ERUPTION));
}
