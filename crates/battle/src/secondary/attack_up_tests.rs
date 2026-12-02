//! `EFFECT_ATTACK_UP_HIT` (Metal Claw, Meteor Mash) through
//! [`spend_effect_chance_draw`], [`ensure_admissible`] and
//! [`crate::hit::ensure_resolvable`]: a user-side secondary like Steel Wing's,
//! so the defender's abilities never gate it
//! (`pokeemerald/src/battle_script_commands.c:2240-2267`), with the chance read
//! from each move's data.

use super::{
    ensure_admissible, is_attack_down_hit_effect, is_attack_up_hit_effect,
    spend_effect_chance_draw, SecondaryApplication, USER_STAT_HITS,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::ensure_resolvable;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::stat_change::{ChangedStat, StatChangeDirection, StatChangeEffect, StatChangeMagnitude};
use assets::{AbilityId, MoveId, SpeciesId};

const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};
const ZIGZAGOON: u16 = 288;
/// Clear Body in its only ability slot.
const BELDUM: u16 = SpeciesId::BELDUM.0;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Serene Grace in its first ability slot.
const DUNSPARCE: u16 = 206;

const ATTACK_RISE: SecondaryApplication = SecondaryApplication::UserStatChange(StatChangeEffect {
    stat: ChangedStat::Attack,
    magnitude: StatChangeMagnitude::One,
    direction: StatChangeDirection::Raise,
});

/// Each move of the effect with its documented percent chance.
const MOVES: [(MoveId, u16); 2] = [(MoveId::METAL_CLAW, 10), (MoveId::METEOR_MASH, 20)];

fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    BattlePokemon::new(dex, species, 10, MAX_IVS, 0, vec![MoveId::TACKLE]).unwrap()
}

#[test]
fn the_moves_carry_the_documented_chance_and_effect() {
    let dex = Dex::new();
    for (move_id, chance) in MOVES {
        let data = dex.move_data(move_id).unwrap();
        assert!(is_attack_up_hit_effect(data.effect), "{move_id:?}");
        assert_eq!(
            u16::from(data.secondary_effect_chance),
            chance,
            "{move_id:?}"
        );
        assert!(!is_attack_down_hit_effect(data.effect), "{move_id:?}");
    }
    for sibling in [MoveId::STEEL_WING, MoveId::ANCIENT_POWER, MoveId::GROWL] {
        assert!(
            !is_attack_up_hit_effect(dex.move_data(sibling).unwrap().effect),
            "{sibling:?}"
        );
    }
}

#[test]
fn every_user_stat_row_raises_so_the_applier_needs_no_lowering_event() {
    for row in USER_STAT_HITS {
        assert_eq!(row.change.direction, StatChangeDirection::Raise);
    }
}

#[test]
fn the_roll_below_the_chance_raises_the_user_and_the_chance_does_not() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for (move_id, chance) in MOVES {
        for (roll, expected) in [
            (0, ATTACK_RISE),
            (chance - 1, ATTACK_RISE),
            (chance, SecondaryApplication::None),
            (99, SecondaryApplication::None),
            // `Random() % 100` wraps.
            (100 + chance - 1, ATTACK_RISE),
            (100 + chance, SecondaryApplication::None),
        ] {
            let mut rng = SequenceRng::new([roll]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, true, &defender, &mut rng),
                Ok(expected),
                "{move_id:?} roll {roll}"
            );
            rng.assert_exhausted();
        }
    }
}

#[test]
fn an_ineffective_hit_still_spends_one_discarded_draw() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for (move_id, _) in MOVES {
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(&dex, move_id, false, &defender, &mut rng),
            Ok(SecondaryApplication::None),
            "{move_id:?}"
        );
        rng.assert_exhausted();
    }
}

/// Upstream reads the effect battler, which is the user, so no target ability
/// stops the rise.
#[test]
fn no_target_ability_stops_the_user_rise() {
    let dex = Dex::new();
    for (move_id, _) in MOVES {
        for species in [BELDUM, WURMPLE, SpeciesId::TORKOAL.0, ZIGZAGOON] {
            let defender = mon(&dex, SpeciesId(species));
            let mut rng = SequenceRng::new([0]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, true, &defender, &mut rng),
                Ok(ATTACK_RISE),
                "{move_id:?} into {:?}",
                defender.ability()
            );
            rng.assert_exhausted();
        }
    }
    assert_eq!(
        mon(&dex, SpeciesId(WURMPLE)).ability(),
        AbilityId::SHIELD_DUST
    );
}

#[test]
fn the_target_side_drop_helpers_do_not_see_the_user_rise() {
    assert_eq!(ATTACK_RISE.dropped_stat(), None);
}

/// Serene Grace's doubling is unported, and the rise can always land, so the
/// refusal holds against every defender, guarded or not.
#[test]
fn serene_grace_is_refused_against_every_defender() {
    let dex = Dex::new();
    let attacker = mon(&dex, SpeciesId(DUNSPARCE));
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for (move_id, _) in MOVES {
        for species in [ZIGZAGOON, BELDUM, WURMPLE, SpeciesId::TORKOAL.0] {
            let defender = mon(&dex, SpeciesId(species));
            assert_eq!(
                ensure_admissible(&dex, move_id, &attacker, &defender),
                Err(BattleError::UnportedAbilityInteraction(
                    AbilityId::SERENE_GRACE
                )),
                "{move_id:?} into {:?}",
                defender.ability()
            );
        }
        let plain = mon(&dex, SpeciesId(ZIGZAGOON));
        assert_eq!(ensure_admissible(&dex, move_id, &plain, &plain), Ok(()));
    }
}

#[test]
fn the_moves_are_resolvable_damaging_moves() {
    let dex = Dex::new();
    for (move_id, _) in MOVES {
        assert_eq!(ensure_resolvable(&dex, move_id), Ok(()), "{move_id:?}");
    }
}

/// The all-stat-boost hits are the remaining user-side secondary: not ported,
/// so they keep failing closed after their draw.
#[test]
fn the_all_stats_up_hits_stay_refused() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for move_id in [MoveId::ANCIENT_POWER, MoveId::SILVER_WIND] {
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(&dex, move_id, true, &defender, &mut rng),
            Err(BattleError::UnportedSecondaryEffect(move_id)),
            "{move_id:?}"
        );
        rng.assert_exhausted();
        assert_eq!(
            ensure_resolvable(&dex, move_id),
            Err(BattleError::UnsupportedMoveEffect(move_id)),
            "{move_id:?}"
        );
    }
}
