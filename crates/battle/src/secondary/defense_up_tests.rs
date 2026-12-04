//! `EFFECT_DEFENSE_UP_HIT` (Steel Wing) through [`spend_effect_chance_draw`],
//! [`ensure_admissible`] and [`crate::hit::ensure_resolvable`]: the first
//! secondary whose effect battler is the user, so the defender's abilities
//! never gate it (`pokeemerald/src/battle_script_commands.c:2240-2267`).

use super::{
    ensure_admissible, is_defense_down_hit_effect, is_defense_up_hit_effect,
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

const DEFENSE_RISE: SecondaryApplication = SecondaryApplication::UserStatChange(StatChangeEffect {
    stat: ChangedStat::Defense,
    magnitude: StatChangeMagnitude::One,
    direction: StatChangeDirection::Raise,
});

fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    BattlePokemon::new(dex, species, 10, MAX_IVS, 0, vec![MoveId::TACKLE]).unwrap()
}

#[test]
fn steel_wing_carries_the_documented_chance_and_effect() {
    let dex = Dex::new();
    let data = dex.move_data(MoveId::STEEL_WING).unwrap();
    assert!(is_defense_up_hit_effect(data.effect));
    assert_eq!(data.secondary_effect_chance, 10);
    assert!(!is_defense_down_hit_effect(data.effect));
    for sibling in [MoveId::METAL_CLAW, MoveId::ACID, MoveId::OVERHEAT] {
        assert!(
            !is_defense_up_hit_effect(dex.move_data(sibling).unwrap().effect),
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
fn the_roll_below_ten_raises_the_user_and_ten_does_not() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for (roll, expected) in [
        (0, DEFENSE_RISE),
        (9, DEFENSE_RISE),
        (10, SecondaryApplication::None),
        (99, SecondaryApplication::None),
        // `Random() % 100` wraps.
        (109, DEFENSE_RISE),
        (110, SecondaryApplication::None),
    ] {
        let mut rng = SequenceRng::new([roll]);
        assert_eq!(
            spend_effect_chance_draw(
                &dex,
                MoveId::STEEL_WING,
                true,
                AbilityId::NONE,
                &defender,
                &mut rng
            ),
            Ok(expected),
            "roll {roll}"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn an_ineffective_hit_still_spends_one_discarded_draw() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            MoveId::STEEL_WING,
            false,
            AbilityId::NONE,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    rng.assert_exhausted();
}

/// Upstream reads the effect battler, which is the user, and byte 16 is past
/// Shield Dust's `<= 9` guard, so no target ability stops the rise.
#[test]
fn no_target_ability_stops_the_user_rise() {
    let dex = Dex::new();
    for species in [BELDUM, WURMPLE, SpeciesId::TORKOAL.0, ZIGZAGOON] {
        let defender = mon(&dex, SpeciesId(species));
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(
                &dex,
                MoveId::STEEL_WING,
                true,
                AbilityId::NONE,
                &defender,
                &mut rng
            ),
            Ok(DEFENSE_RISE),
            "into {:?}",
            defender.ability()
        );
        rng.assert_exhausted();
    }
    assert_eq!(
        mon(&dex, SpeciesId(WURMPLE)).ability(),
        AbilityId::SHIELD_DUST
    );
}

#[test]
fn the_target_side_drop_helpers_do_not_see_the_user_rise() {
    assert_eq!(DEFENSE_RISE.dropped_stat(), None);
}

/// Serene Grace's doubling is unported, and the rise can always land, so the
/// refusal holds against every defender, guarded or not.
#[test]
fn serene_grace_is_refused_against_every_defender() {
    let dex = Dex::new();
    let attacker = mon(&dex, SpeciesId(DUNSPARCE));
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for species in [ZIGZAGOON, BELDUM, WURMPLE, SpeciesId::TORKOAL.0] {
        let defender = mon(&dex, SpeciesId(species));
        assert_eq!(
            ensure_admissible(&dex, MoveId::STEEL_WING, &attacker, &defender),
            Err(BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE
            )),
            "into {:?}",
            defender.ability()
        );
    }
    let plain = mon(&dex, SpeciesId(ZIGZAGOON));
    assert_eq!(
        ensure_admissible(&dex, MoveId::STEEL_WING, &plain, &plain),
        Ok(())
    );
}

#[test]
fn steel_wing_is_a_resolvable_damaging_move() {
    assert_eq!(ensure_resolvable(&Dex::new(), MoveId::STEEL_WING), Ok(()));
}

/// The sibling self-boost effects (Attack +1) are not ported and keep failing
/// closed after their draw. Overheat and Superpower are certain effects that
/// refuse before drawing, and stay unresolvable.
#[test]
fn the_certain_self_drop_moves_stay_unresolvable() {
    let dex = Dex::new();
    for move_id in [MoveId::OVERHEAT, MoveId::SUPERPOWER] {
        assert_eq!(
            ensure_resolvable(&dex, move_id),
            Err(BattleError::UnsupportedMoveEffect(move_id)),
            "{move_id:?}"
        );
    }
}

#[test]
fn the_other_user_side_effects_stay_refused() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for move_id in [MoveId::METAL_CLAW, MoveId::METEOR_MASH] {
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(&dex, move_id, true, AbilityId::NONE, &defender, &mut rng),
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
