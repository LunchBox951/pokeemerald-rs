//! `EFFECT_SUPERPOWER` through [`spend_effect_chance_draw`],
//! [`ensure_admissible`] and [`crate::hit::ensure_resolvable`]: a certain,
//! user-side Attack then Defense drop that spends no chance draw on a hit
//! (`pokeemerald/src/battle_script_commands.c:2908-2939`;
//! `data/battle_scripts_1.s:3624-3641`).

use super::{
    ensure_admissible, is_overheat_effect, is_superpower_effect, spend_effect_chance_draw,
    trampoline_for_effect, SecondaryApplication,
};
use crate::dex::Dex;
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
/// Serene Grace in its first ability slot.
const DUNSPARCE: u16 = 206;

const fn one_stage_drop(stat: ChangedStat) -> StatChangeEffect {
    StatChangeEffect {
        stat,
        magnitude: StatChangeMagnitude::One,
        direction: StatChangeDirection::Lower,
    }
}

const ORDERED_DROPS: SecondaryApplication = SecondaryApplication::UserStatChanges([
    one_stage_drop(ChangedStat::Attack),
    one_stage_drop(ChangedStat::Defense),
]);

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

/// Superpower's certainty comes from its script flag, not a 100% chance.
#[test]
fn superpower_is_a_certain_user_side_trampoline_with_a_zero_chance() {
    let dex = Dex::new();
    let data = dex.move_data(MoveId::SUPERPOWER).unwrap();
    assert!(is_superpower_effect(data.effect));
    assert_eq!(data.secondary_effect_chance, 0);
    let trampoline = trampoline_for_effect(MoveEffect::SUPERPOWER).unwrap();
    assert_eq!(trampoline.move_effect, "MOVE_EFFECT_ATK_DEF_DOWN");
    assert!(trampoline.certain && trampoline.affects_user);
    assert!(!is_overheat_effect(MoveEffect::SUPERPOWER));
    assert!(!is_superpower_effect(MoveEffect::OVERHEAT));
}

/// A landed hit returns Attack then Defense before any draw, whatever the
/// defender's ability: the effect battler is the user.
#[test]
fn a_landed_hit_returns_the_ordered_drops_without_a_draw_against_any_defender() {
    let dex = Dex::new();
    for species in [288, SpeciesId::BELDUM.0, SpeciesId::TORKOAL.0, 290] {
        let defender = mon(&dex, species);
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            spend_effect_chance_draw(
                &dex,
                MoveId::SUPERPOWER,
                AbilityId::NONE,
                true,
                &defender,
                &mut rng
            ),
            Ok(ORDERED_DROPS),
            "{species}"
        );
        rng.assert_exhausted();
    }
    assert_eq!(ORDERED_DROPS.dropped_stat(), None);
}

/// A hit with no effect skips the certain branch and spends the one
/// discarded chance draw (`:2917-2930`).
#[test]
fn a_no_effect_hit_spends_one_discarded_draw_and_applies_nothing() {
    let dex = Dex::new();
    let defender = mon(&dex, 288);
    for roll in [0, 99] {
        let mut rng = SequenceRng::new([roll]);
        assert_eq!(
            spend_effect_chance_draw(
                &dex,
                MoveId::SUPERPOWER,
                AbilityId::NONE,
                false,
                &defender,
                &mut rng
            ),
            Ok(SecondaryApplication::None)
        );
        rng.assert_exhausted();
    }
}

#[test]
fn superpower_is_a_resolvable_damaging_move() {
    assert_eq!(ensure_resolvable(&Dex::new(), MoveId::SUPERPOWER), Ok(()));
}

/// The effect never reaches the chance branch Serene Grace doubles, and no
/// defender ability can stop it, so nothing needs refusing.
#[test]
fn a_serene_grace_attacker_is_admitted_against_any_defender() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for species in [288, SpeciesId::BELDUM.0, SpeciesId::TORKOAL.0, 290] {
        let defender = mon(&dex, species);
        assert_eq!(
            ensure_admissible(&dex, MoveId::SUPERPOWER, &attacker, &defender),
            Ok(()),
            "{species}"
        );
    }
}
