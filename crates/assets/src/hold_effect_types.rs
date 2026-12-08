//! The type each type-boosting hold effect empowers.
//!
//! Upstream's damage calculation scans `sHoldEffectToType` for the attacker's
//! hold effect paired with the move's type `(behavioral-fidelity)`. Only the
//! table is modelled here: nothing applies the damage multiplier from it yet.

use crate::items::HoldEffect;
use crate::type_chart::Type;

/// Number of rows in [`HOLD_EFFECT_TYPES`].
pub const HOLD_EFFECT_TYPE_COUNT: usize = 17;

/// Every type-boosting hold effect with its boosted type, in upstream row order.
pub const HOLD_EFFECT_TYPES: [(HoldEffect, Type); HOLD_EFFECT_TYPE_COUNT] = [
    (HoldEffect::BUG_POWER, Type::Bug),
    (HoldEffect::STEEL_POWER, Type::Steel),
    (HoldEffect::GROUND_POWER, Type::Ground),
    (HoldEffect::ROCK_POWER, Type::Rock),
    (HoldEffect::GRASS_POWER, Type::Grass),
    (HoldEffect::DARK_POWER, Type::Dark),
    (HoldEffect::FIGHTING_POWER, Type::Fighting),
    (HoldEffect::ELECTRIC_POWER, Type::Electric),
    (HoldEffect::WATER_POWER, Type::Water),
    (HoldEffect::FLYING_POWER, Type::Flying),
    (HoldEffect::POISON_POWER, Type::Poison),
    (HoldEffect::ICE_POWER, Type::Ice),
    (HoldEffect::GHOST_POWER, Type::Ghost),
    (HoldEffect::PSYCHIC_POWER, Type::Psychic),
    (HoldEffect::FIRE_POWER, Type::Fire),
    (HoldEffect::DRAGON_POWER, Type::Dragon),
    (HoldEffect::NORMAL_POWER, Type::Normal),
];

/// Returns the type `effect` boosts, or `None` when it is not in the table.
#[must_use]
pub fn boosted_type(effect: HoldEffect) -> Option<Type> {
    HOLD_EFFECT_TYPES
        .iter()
        .find(|(row_effect, _)| *row_effect == effect)
        .map(|&(_, ty)| ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_rows_match_upstream_order() {
        let expected = [
            (HoldEffect(31), Type::Bug),
            (HoldEffect(42), Type::Steel),
            (HoldEffect(46), Type::Ground),
            (HoldEffect(47), Type::Rock),
            (HoldEffect(48), Type::Grass),
            (HoldEffect(49), Type::Dark),
            (HoldEffect(50), Type::Fighting),
            (HoldEffect(51), Type::Electric),
            (HoldEffect(52), Type::Water),
            (HoldEffect(53), Type::Flying),
            (HoldEffect(54), Type::Poison),
            (HoldEffect(55), Type::Ice),
            (HoldEffect(56), Type::Ghost),
            (HoldEffect(57), Type::Psychic),
            (HoldEffect(58), Type::Fire),
            (HoldEffect(59), Type::Dragon),
            (HoldEffect(60), Type::Normal),
        ];
        assert_eq!(HOLD_EFFECT_TYPES, expected);
    }

    #[test]
    fn boosted_type_resolves_every_row() {
        for (effect, ty) in HOLD_EFFECT_TYPES {
            assert_eq!(boosted_type(effect), Some(ty));
        }
        assert_eq!(boosted_type(HoldEffect(31)), Some(Type::Bug));
        assert_eq!(boosted_type(HoldEffect(60)), Some(Type::Normal));
    }

    #[test]
    fn boosted_type_is_none_outside_the_table() {
        assert_eq!(boosted_type(HoldEffect::NONE), None);
        assert_eq!(boosted_type(HoldEffect(1)), None);
        assert_eq!(boosted_type(HoldEffect(61)), None);
    }

    #[test]
    fn no_type_or_effect_repeats() {
        for (i, (effect, ty)) in HOLD_EFFECT_TYPES.iter().enumerate() {
            for (other_effect, other_ty) in &HOLD_EFFECT_TYPES[i + 1..] {
                assert_ne!(effect, other_effect);
                assert_ne!(ty, other_ty);
            }
        }
    }
}
