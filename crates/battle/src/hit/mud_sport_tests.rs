//! Mud Sport's Electric power halving inside the damage path
//! (`CalculateBaseDamage`, `src/pokemon.c:3215`-`:3216`): the integer halving
//! of an odd power, the difference from halving the final damage, and the
//! effective-type filter. The turn-level outcomes are in
//! `tests/turn_engine/mud_sport.rs`.
//!
//! Level 50 attackers and defenders with 100 in every stat give
//! `22 * power / 50 + 2` before variance (`src/pokemon.c:3300`-`:3315`).

use super::{damage_before_roll, damage_before_roll_with_power};
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, Stats};
use crate::script_rng::SequenceRng;
use crate::volatile::field_sport_halves_power;
use assets::{MoveId, SpeciesId, Type};

const SHOCK_WAVE: MoveId = MoveId::SHOCK_WAVE;

fn mon(species: SpeciesId, mud_sport: bool) -> BattlePokemon {
    let mut mon = BattlePokemon::new(
        &Dex::new(),
        species,
        50,
        Ivs::default(),
        0,
        vec![SHOCK_WAVE, MoveId::WATER_GUN],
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
        80,
    );
    mon.volatiles_mut().mud_sport = mud_sport;
    mon
}

fn rattata(mud_sport: bool) -> BattlePokemon {
    mon(SpeciesId::RATTATA, mud_sport)
}

fn zigzagoon(mud_sport: bool) -> BattlePokemon {
    mon(SpeciesId::ZIGZAGOON, mud_sport)
}

/// Damage before variance with the crit draw suppressed, so no RNG is read.
fn before_roll(power: u32, attacker: &BattlePokemon, defender: &BattlePokemon) -> u32 {
    let mut rng = SequenceRng::new([]);
    let damage = damage_before_roll_with_power(
        &Dex::new(),
        SHOCK_WAVE,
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
    assert_eq!(before_roll(95, &rattata(false), &zigzagoon(false)), 43);
    for (attacker, defender) in [(true, false), (false, true), (true, true)] {
        assert_eq!(
            before_roll(95, &rattata(attacker), &zigzagoon(defender)),
            22,
            "flags=({attacker}, {defender})"
        );
    }
}

#[test]
fn a_power_of_one_halves_to_zero_and_still_adds_the_constant() {
    assert_eq!(before_roll(1, &rattata(false), &zigzagoon(false)), 2);
    assert_eq!(before_roll(1, &rattata(true), &zigzagoon(false)), 2);
}

#[test]
fn charge_multiplies_the_already_halved_damage() {
    let mut charged = rattata(false);
    charged.volatiles_mut().set_charge();
    assert_eq!(before_roll(95, &charged, &zigzagoon(false)), 86);
    // 2 * 22, not 2 * 43 / 2 = 43.
    assert_eq!(before_roll(95, &charged, &zigzagoon(true)), 44);
}

#[test]
fn the_halving_reads_the_move_type_not_the_users_or_the_flag_holders_type() {
    let dex = Dex::new();
    // Water Gun is not Electric: 22 * 40 / 50 + 2 = 19 under any flags.
    for (attacker, defender) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut rng = SequenceRng::new([]);
        let raw = damage_before_roll(
            &dex,
            MoveId::WATER_GUN,
            &rattata(attacker),
            &zigzagoon(defender),
            true,
            &mut rng,
        )
        .unwrap();
        assert_eq!(raw.damage, 19, "flags=({attacker}, {defender})");
        rng.assert_exhausted();
    }
    for move_type in [Type::Fire, Type::Water, Type::Normal, Type::Ground] {
        assert!(
            !field_sport_halves_power(
                move_type,
                rattata(true).volatiles(),
                zigzagoon(true).volatiles()
            ),
            "{move_type:?}"
        );
    }
    assert!(!field_sport_halves_power(
        Type::Electric,
        rattata(false).volatiles(),
        zigzagoon(false).volatiles()
    ));
}

#[test]
fn the_real_move_halves_through_the_normal_damage_entry_point_without_a_draw() {
    // Shock Wave's own power (60) through `damage_before_roll`.
    let dex = Dex::new();
    for (attacker, defender, expected) in [
        (false, false, 28),
        (true, false, 15),
        (false, true, 15),
        (true, true, 15),
    ] {
        let mut rng = SequenceRng::new([]);
        let raw = damage_before_roll(
            &dex,
            SHOCK_WAVE,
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
