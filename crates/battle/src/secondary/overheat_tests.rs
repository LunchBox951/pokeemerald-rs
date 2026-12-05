//! `EFFECT_OVERHEAT` (Overheat, Psycho Boost) through
//! [`spend_effect_chance_draw`], [`ensure_admissible`] and
//! [`crate::hit::ensure_resolvable`]: a certain, user-side two-stage Special
//! Attack drop that spends no chance draw on a hit
//! (`pokeemerald/src/battle_script_commands.c:2908-2939`).

use super::{
    ensure_admissible, is_overheat_effect, spend_effect_chance_draw, SecondaryApplication,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::ensure_resolvable;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::stat_change::{ChangedStat, StatChangeDirection, StatChangeEffect, StatChangeMagnitude};
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId};

const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};
const BOTH_MOVES: [MoveId; 2] = [MoveId::OVERHEAT, MoveId::PSYCHO_BOOST];
/// Serene Grace in its first ability slot.
const DUNSPARCE: u16 = 206;

const SPECIAL_ATTACK_DROP: SecondaryApplication =
    SecondaryApplication::UserStatChange(StatChangeEffect {
        stat: ChangedStat::SpAttack,
        magnitude: StatChangeMagnitude::Two,
        direction: StatChangeDirection::Lower,
    });

fn mon(dex: &Dex, species: u16) -> BattlePokemon {
    BattlePokemon::new(
        dex,
        SpeciesId(species),
        10,
        MAX_IVS,
        0,
        vec![MoveId::TACKLE],
    )
    .unwrap()
}

#[test]
fn both_moves_carry_the_overheat_effect_with_a_certain_hundred_percent_chance() {
    let dex = Dex::new();
    for move_id in BOTH_MOVES {
        let data = dex.move_data(move_id).unwrap();
        assert!(is_overheat_effect(data.effect), "{move_id:?}");
        assert_eq!(data.secondary_effect_chance, 100, "{move_id:?}");
    }
    assert!(!is_overheat_effect(MoveEffect::SUPERPOWER));
}

/// The effect is certain, so a landed hit returns the drop before any draw,
/// and no defender ability can stop an effect applied to the user.
#[test]
fn a_landed_hit_returns_the_two_stage_drop_without_drawing() {
    let dex = Dex::new();
    for move_id in BOTH_MOVES {
        for species in [288, SpeciesId::BELDUM.0, SpeciesId::TORKOAL.0, 290] {
            let defender = mon(&dex, species);
            let mut rng = SequenceRng::new([]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, true, &defender, &mut rng),
                Ok(SPECIAL_ATTACK_DROP),
                "{move_id:?} into {:?}",
                defender.ability()
            );
            rng.assert_exhausted();
        }
    }
}

#[test]
fn an_ineffective_hit_spends_one_discarded_draw_and_applies_nothing() {
    let dex = Dex::new();
    let defender = mon(&dex, 288);
    for move_id in BOTH_MOVES {
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(&dex, move_id, false, &defender, &mut rng),
            Ok(SecondaryApplication::None),
            "{move_id:?}"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn the_target_side_drop_helpers_do_not_see_the_user_drop() {
    assert_eq!(SPECIAL_ATTACK_DROP.dropped_stat(), None);
}

#[test]
fn both_moves_are_resolvable_damaging_moves() {
    let dex = Dex::new();
    for move_id in BOTH_MOVES {
        assert_eq!(ensure_resolvable(&dex, move_id), Ok(()), "{move_id:?}");
    }
}

/// A certain effect never reaches the chance Serene Grace doubles, so the
/// attacker's ability needs no refusal against any defender.
#[test]
fn a_serene_grace_attacker_is_admitted() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for species in [288, SpeciesId::BELDUM.0, 290] {
        let defender = mon(&dex, species);
        for move_id in BOTH_MOVES {
            assert_eq!(
                ensure_admissible(&dex, move_id, &attacker, &defender),
                Ok(()),
                "{move_id:?} into {:?}",
                defender.ability()
            );
        }
    }
}

/// Superpower's certain self-drop (Attack and Defense) is a different effect:
/// it still refuses before any draw and stays unresolvable.
#[test]
fn superpower_stays_refused() {
    let dex = Dex::new();
    let defender = mon(&dex, 288);
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        spend_effect_chance_draw(&dex, MoveId::SUPERPOWER, true, &defender, &mut rng),
        Err(BattleError::UnportedSecondaryEffect(MoveId::SUPERPOWER))
    );
    rng.assert_exhausted();
    assert_eq!(
        ensure_resolvable(&dex, MoveId::SUPERPOWER),
        Err(BattleError::UnsupportedMoveEffect(MoveId::SUPERPOWER))
    );
}
