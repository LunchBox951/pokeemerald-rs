//! Every `HoldEffect` constant must be reachable outside `assets` and carry its
//! upstream `HOLD_EFFECT_*` id from `include/constants/hold_effects.h`.

use assets::items::{HoldEffect, ItemId, ItemTable};

/// Constant names, with the numeric ids from the header as oracle. Upstream's
/// abbreviated names (`CURE_PAR`, `SP_ATTACK_UP`, `PREVENT_EVOLVE`, ...) are
/// spelled out here.
const EXPECTED: [(&str, HoldEffect, u8); 67] = [
    ("NONE", HoldEffect::NONE, 0),
    ("RESTORE_HP", HoldEffect::RESTORE_HP, 1),
    ("CURE_PARALYSIS", HoldEffect::CURE_PARALYSIS, 2),
    ("CURE_SLEEP", HoldEffect::CURE_SLEEP, 3),
    ("CURE_POISON", HoldEffect::CURE_POISON, 4),
    ("CURE_BURN", HoldEffect::CURE_BURN, 5),
    ("CURE_FREEZE", HoldEffect::CURE_FREEZE, 6),
    ("RESTORE_PP", HoldEffect::RESTORE_PP, 7),
    ("CURE_CONFUSION", HoldEffect::CURE_CONFUSION, 8),
    ("CURE_STATUS", HoldEffect::CURE_STATUS, 9),
    ("CONFUSE_SPICY", HoldEffect::CONFUSE_SPICY, 10),
    ("CONFUSE_DRY", HoldEffect::CONFUSE_DRY, 11),
    ("CONFUSE_SWEET", HoldEffect::CONFUSE_SWEET, 12),
    ("CONFUSE_BITTER", HoldEffect::CONFUSE_BITTER, 13),
    ("CONFUSE_SOUR", HoldEffect::CONFUSE_SOUR, 14),
    ("ATTACK_UP", HoldEffect::ATTACK_UP, 15),
    ("DEFENSE_UP", HoldEffect::DEFENSE_UP, 16),
    ("SPEED_UP", HoldEffect::SPEED_UP, 17),
    ("SPECIAL_ATTACK_UP", HoldEffect::SPECIAL_ATTACK_UP, 18),
    ("SPECIAL_DEFENSE_UP", HoldEffect::SPECIAL_DEFENSE_UP, 19),
    ("CRITICAL_UP", HoldEffect::CRITICAL_UP, 20),
    ("RANDOM_STAT_UP", HoldEffect::RANDOM_STAT_UP, 21),
    ("EVASION_UP", HoldEffect::EVASION_UP, 22),
    ("RESTORE_STATS", HoldEffect::RESTORE_STATS, 23),
    ("MACHO_BRACE", HoldEffect::MACHO_BRACE, 24),
    ("EXP_SHARE", HoldEffect::EXP_SHARE, 25),
    ("QUICK_CLAW", HoldEffect::QUICK_CLAW, 26),
    ("FRIENDSHIP_UP", HoldEffect::FRIENDSHIP_UP, 27),
    ("CURE_ATTRACT", HoldEffect::CURE_ATTRACT, 28),
    ("CHOICE_BAND", HoldEffect::CHOICE_BAND, 29),
    ("FLINCH", HoldEffect::FLINCH, 30),
    ("BUG_POWER", HoldEffect::BUG_POWER, 31),
    ("DOUBLE_PRIZE", HoldEffect::DOUBLE_PRIZE, 32),
    ("REPEL", HoldEffect::REPEL, 33),
    ("SOUL_DEW", HoldEffect::SOUL_DEW, 34),
    ("DEEP_SEA_TOOTH", HoldEffect::DEEP_SEA_TOOTH, 35),
    ("DEEP_SEA_SCALE", HoldEffect::DEEP_SEA_SCALE, 36),
    ("CAN_ALWAYS_RUN", HoldEffect::CAN_ALWAYS_RUN, 37),
    ("PREVENT_EVOLUTION", HoldEffect::PREVENT_EVOLUTION, 38),
    ("FOCUS_BAND", HoldEffect::FOCUS_BAND, 39),
    ("LUCKY_EGG", HoldEffect::LUCKY_EGG, 40),
    ("SCOPE_LENS", HoldEffect::SCOPE_LENS, 41),
    ("STEEL_POWER", HoldEffect::STEEL_POWER, 42),
    ("LEFTOVERS", HoldEffect::LEFTOVERS, 43),
    ("DRAGON_SCALE", HoldEffect::DRAGON_SCALE, 44),
    ("LIGHT_BALL", HoldEffect::LIGHT_BALL, 45),
    ("GROUND_POWER", HoldEffect::GROUND_POWER, 46),
    ("ROCK_POWER", HoldEffect::ROCK_POWER, 47),
    ("GRASS_POWER", HoldEffect::GRASS_POWER, 48),
    ("DARK_POWER", HoldEffect::DARK_POWER, 49),
    ("FIGHTING_POWER", HoldEffect::FIGHTING_POWER, 50),
    ("ELECTRIC_POWER", HoldEffect::ELECTRIC_POWER, 51),
    ("WATER_POWER", HoldEffect::WATER_POWER, 52),
    ("FLYING_POWER", HoldEffect::FLYING_POWER, 53),
    ("POISON_POWER", HoldEffect::POISON_POWER, 54),
    ("ICE_POWER", HoldEffect::ICE_POWER, 55),
    ("GHOST_POWER", HoldEffect::GHOST_POWER, 56),
    ("PSYCHIC_POWER", HoldEffect::PSYCHIC_POWER, 57),
    ("FIRE_POWER", HoldEffect::FIRE_POWER, 58),
    ("DRAGON_POWER", HoldEffect::DRAGON_POWER, 59),
    ("NORMAL_POWER", HoldEffect::NORMAL_POWER, 60),
    ("UP_GRADE", HoldEffect::UP_GRADE, 61),
    ("SHELL_BELL", HoldEffect::SHELL_BELL, 62),
    ("LUCKY_PUNCH", HoldEffect::LUCKY_PUNCH, 63),
    ("METAL_POWDER", HoldEffect::METAL_POWDER, 64),
    ("THICK_CLUB", HoldEffect::THICK_CLUB, 65),
    ("STICK", HoldEffect::STICK, 66),
];

#[test]
fn every_hold_effect_constant_matches_its_upstream_id() {
    for (name, effect, id) in EXPECTED {
        assert_eq!(effect.id(), id, "{name}");
    }
}

#[test]
fn named_hold_effects_are_public_and_match_the_item_table() {
    let items = ItemTable::new();
    let effect = |item| items.get(item).unwrap().hold_effect;
    assert_eq!(effect(ItemId::ORAN_BERRY), HoldEffect::RESTORE_HP);
    assert_eq!(effect(ItemId::CLEANSE_TAG), HoldEffect::REPEL);
    assert_eq!(effect(ItemId::LEFTOVERS), HoldEffect::LEFTOVERS);
}
