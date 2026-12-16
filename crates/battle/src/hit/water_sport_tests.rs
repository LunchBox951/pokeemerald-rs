//! Water Sport's Fire power halving inside the damage path
//! (`CalculateBaseDamage`, `src/pokemon.c:3217`-`:3218`): the integer halving
//! of an odd power, the difference from halving the final damage, the
//! effective-type filter, and the order against Blaze's low-HP boost
//! (`:3223`-`:3224`) and Flash Fire's later damage boost (`:3366`-`:3371`).
//! The turn-level outcomes are in `tests/turn_engine/water_sport.rs`.
//!
//! Level 50 attackers and defenders with 100 in every stat give
//! `22 * power / 50 + 2` before variance (`src/pokemon.c:3300`-`:3315`).

use super::damage_before_roll_with_power;
use crate::ability::pinch_boosts_power;
use crate::damage::{base_damage, base_damage_with_flash_fire, DamageInput, Weather};
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, Stats};
use crate::script_rng::SequenceRng;
use crate::stat_stage::StatStage;
use crate::volatile::field_sport_halves_power;
use assets::species::AbilityId;
use assets::{MoveId, SpeciesId, Type};

const FLAME_WHEEL: MoveId = MoveId::FLAME_WHEEL;

fn mon(species: SpeciesId, water_sport: bool, hp: u32) -> BattlePokemon {
    let mut mon = BattlePokemon::new(
        &Dex::new(),
        species,
        50,
        Ivs::default(),
        0,
        vec![FLAME_WHEEL, MoveId::SHOCK_WAVE, MoveId::WATER_GUN],
    )
    .unwrap()
    .with_cached_stats(
        Stats {
            max_hp: 80,
            attack: 100,
            defense: 100,
            speed: 10,
            sp_attack: 100,
            sp_defense: 100,
        },
        hp,
    );
    mon.volatiles_mut().water_sport = water_sport;
    mon
}

fn rattata(water_sport: bool) -> BattlePokemon {
    mon(SpeciesId::RATTATA, water_sport, 80)
}

fn zigzagoon(water_sport: bool) -> BattlePokemon {
    mon(SpeciesId::ZIGZAGOON, water_sport, 80)
}

/// Damage before variance with the crit draw suppressed, so no RNG is read.
fn before_roll(
    move_id: MoveId,
    power: u32,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
) -> u32 {
    let mut rng = SequenceRng::new([]);
    let damage = damage_before_roll_with_power(
        &Dex::new(),
        move_id,
        power,
        attacker,
        defender,
        true,
        &mut rng,
    )
    .unwrap()
    .damage;
    rng.assert_exhausted();
    damage
}

#[test]
fn an_odd_power_is_halved_with_integer_division_before_the_arithmetic() {
    // 95 / 2 = 47: 22 * 47 / 50 + 2 = 22. Rounding the power up to 48 would
    // give 23, and halving the unreduced 43 afterwards would give 21.
    assert_eq!(
        before_roll(FLAME_WHEEL, 95, &rattata(false), &zigzagoon(false)),
        43
    );
    for (attacker, defender) in [(true, false), (false, true), (true, true)] {
        assert_eq!(
            before_roll(FLAME_WHEEL, 95, &rattata(attacker), &zigzagoon(defender)),
            22,
            "flags=({attacker}, {defender})"
        );
    }
}

#[test]
fn a_power_of_one_halves_to_zero_and_still_adds_the_constant() {
    assert_eq!(
        before_roll(FLAME_WHEEL, 1, &rattata(false), &zigzagoon(false)),
        2
    );
    assert_eq!(
        before_roll(FLAME_WHEEL, 1, &rattata(true), &zigzagoon(false)),
        2
    );
}

#[test]
fn the_real_move_halves_through_the_normal_damage_entry_point_without_a_draw() {
    // Flame Wheel's own power (60), neutral against a Normal target.
    let dex = Dex::new();
    for (attacker, defender, expected) in [
        (false, false, 28),
        (true, false, 15),
        (false, true, 15),
        (true, true, 15),
    ] {
        let mut rng = SequenceRng::new([]);
        let raw = super::damage_before_roll(
            &dex,
            FLAME_WHEEL,
            &rattata(attacker),
            &zigzagoon(defender),
            true,
            &mut rng,
        )
        .unwrap();
        assert_eq!(raw.damage, expected, "flags=({attacker}, {defender})");
        rng.assert_exhausted();
    }
}

#[test]
fn the_halving_reads_the_move_type_and_each_sport_halves_only_its_own_type() {
    let dex = Dex::new();
    // Shock Wave (Electric) and Water Gun are not Fire: 28 and 19 under any
    // Water Sport flags.
    for (attacker, defender) in [(false, false), (true, false), (false, true), (true, true)] {
        for (move_id, expected) in [(MoveId::SHOCK_WAVE, 28), (MoveId::WATER_GUN, 19)] {
            let mut rng = SequenceRng::new([]);
            let raw = super::damage_before_roll(
                &dex,
                move_id,
                &rattata(attacker),
                &zigzagoon(defender),
                true,
                &mut rng,
            )
            .unwrap();
            assert_eq!(
                raw.damage, expected,
                "{move_id:?} flags=({attacker}, {defender})"
            );
            rng.assert_exhausted();
        }
    }
    let water = rattata(true).volatiles();
    let mud = {
        let mut mon = rattata(false);
        mon.volatiles_mut().mud_sport = true;
        mon.volatiles()
    };
    let neither = rattata(false).volatiles();
    for move_type in [Type::Water, Type::Normal, Type::Ground, Type::Electric] {
        assert!(
            !field_sport_halves_power(move_type, water, water),
            "Water Sport halves {move_type:?}"
        );
    }
    assert!(!field_sport_halves_power(Type::Fire, neither, neither));
    assert!(
        !field_sport_halves_power(Type::Fire, mud, mud),
        "Mud Sport must not halve Fire"
    );
    assert!(field_sport_halves_power(Type::Fire, water, neither));
    assert!(field_sport_halves_power(Type::Fire, neither, water));
    assert!(field_sport_halves_power(Type::Fire, water, water));
    // Both sports present: each still halves only its own type, once.
    assert!(field_sport_halves_power(Type::Fire, water, mud));
    assert!(field_sport_halves_power(Type::Electric, water, mud));
}

fn input(power: u32, pinch: bool, halved: bool) -> DamageInput {
    DamageInput {
        attacker_level: 50,
        power,
        move_type: Type::Fire,
        attack_stat: 300,
        attack_stage: StatStage::NEUTRAL,
        defense_stat: 100,
        defense_stage: StatStage::NEUTRAL,
        attacker_burned: false,
        reflect: false,
        light_screen: false,
        weather: Weather::None,
        is_solar_beam: false,
        attacker_pinch_boost: pinch,
        type_power_halved: halved,
    }
}

#[test]
fn the_halving_precedes_blazes_boost_and_flash_fires_boost_comes_after_both() {
    // Level multiplier 22, attack 300, defense 100, power 95.
    // Neither modifier: 300 * 95 * 22 / 100 / 50 = 125, +2.
    assert_eq!(base_damage(&input(95, false, false)), 127);
    // Blaze only: power 142, 187, +2.
    assert_eq!(base_damage(&input(95, true, false)), 189);
    // Water Sport only: power 47, 62, +2.
    assert_eq!(base_damage(&input(95, false, true)), 64);
    // Both, halving first: power 47 -> 70, 92, +2. Boosting first would give
    // power 142 -> 71 and 93 + 2 = 95; halving the final damage would give
    // 187 / 2 = 93.
    assert_eq!(base_damage(&input(95, true, true)), 94);
    // Flash Fire multiplies the damage after the weather step and before the
    // constant: 92 * 15 / 10 = 138. A single 0.75 power multiplier (71)
    // would give 93 * 15 / 10 = 139.
    assert_eq!(
        base_damage_with_flash_fire(&input(95, true, true), true),
        140
    );
    assert_eq!(
        base_damage_with_flash_fire(&input(95, true, false), true),
        282
    );
    assert_eq!(
        base_damage_with_flash_fire(&input(95, false, true), true),
        95
    );
}

#[test]
fn the_hit_path_orders_the_halving_blaze_and_flash_fire_for_a_real_attacker() {
    // Charmander (Fire, Blaze) at 26 of 80 HP: 26 <= 80 / 3.
    let charmander = |water_sport: bool, flash_fire: bool| {
        let mut mon = mon(SpeciesId::CHARMANDER, water_sport, 26);
        if flash_fire {
            mon.volatiles_mut().activate_flash_fire();
        }
        mon
    };
    let attacker = charmander(false, false);
    assert_eq!(attacker.ability(), AbilityId::BLAZE);
    assert!(pinch_boosts_power(
        attacker.ability(),
        Type::Fire,
        attacker.current_hp(),
        attacker.stats().max_hp
    ));
    let defender = zigzagoon(false);
    // Special attack 100 against defense 100, then the 1.5x same-type bonus.
    // No sport: power 142 -> 62 + 2 = 64 -> 96. Halved first: power 70 ->
    // 30 + 2 = 32 -> 48 (boosting first would be 33 -> 49).
    assert_eq!(before_roll(FLAME_WHEEL, 95, &attacker, &defender), 96);
    assert_eq!(
        before_roll(FLAME_WHEEL, 95, &charmander(true, false), &defender),
        48
    );
    assert_eq!(
        before_roll(FLAME_WHEEL, 95, &attacker, &zigzagoon(true)),
        48,
        "the defender's flag halves too"
    );
    // Flash Fire's latch multiplies afterwards: 30 * 15 / 10 = 45, +2 = 47,
    // then the same-type bonus (70). Unhalved: 62 -> 93, +2 = 95 -> 142.
    assert_eq!(
        before_roll(FLAME_WHEEL, 95, &charmander(true, true), &defender),
        70
    );
    assert_eq!(
        before_roll(FLAME_WHEEL, 95, &charmander(false, true), &defender),
        142
    );
}
