//! `EFFECT_ALL_STATS_UP_HIT` (Ancient Power, Silver Wind) through
//! [`spend_effect_chance_draw`], [`ensure_admissible`], [`resolve_hit`] and
//! [`crate::hit::ensure_resolvable`]: a user-side chance effect, so the
//! defender's abilities never gate it
//! (`pokeemerald/src/battle_script_commands.c:2240-2267,2814-2817`).

use super::{
    ensure_admissible, is_all_stats_up_hit_effect, is_defense_up_hit_effect,
    spend_effect_chance_draw, trampoline_for_effect, SecondaryApplication,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{ensure_resolvable, resolve_hit, HitOutcome};
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::stat_stage::StatStage;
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

const BOTH_MOVES: [MoveId; 2] = [MoveId::ANCIENT_POWER, MoveId::SILVER_WIND];

fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    BattlePokemon::new(dex, species, 10, MAX_IVS, 0, vec![MoveId::TACKLE]).unwrap()
}

#[test]
fn both_moves_carry_the_documented_chance_effect_and_contact() {
    let dex = Dex::new();
    for (move_id, contact) in [(MoveId::ANCIENT_POWER, true), (MoveId::SILVER_WIND, false)] {
        let data = dex.move_data(move_id).unwrap();
        assert!(is_all_stats_up_hit_effect(data.effect));
        assert!(!is_defense_up_hit_effect(data.effect));
        assert_eq!(data.secondary_effect_chance, 10);
        assert_eq!(data.flags.makes_contact(), contact, "{move_id:?}");
        let trampoline = trampoline_for_effect(data.effect).unwrap();
        assert!(trampoline.affects_user && !trampoline.certain);
        assert_eq!(ensure_resolvable(&dex, move_id), Ok(()));
    }
    assert!(!is_all_stats_up_hit_effect(
        dex.move_data(MoveId::STEEL_WING).unwrap().effect
    ));
}

#[test]
fn the_roll_below_ten_raises_the_user_and_ten_does_not() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for move_id in BOTH_MOVES {
        for (roll, expected) in [
            (0, SecondaryApplication::UserAllStatsUp),
            (9, SecondaryApplication::UserAllStatsUp),
            (10, SecondaryApplication::None),
            (99, SecondaryApplication::None),
            // `Random() % 100` wraps.
            (109, SecondaryApplication::UserAllStatsUp),
            (110, SecondaryApplication::None),
        ] {
            let mut rng = SequenceRng::new([roll]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, AbilityId::NONE, true, &defender, &mut rng),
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
    let mut rng = SequenceRng::new([9]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            MoveId::ANCIENT_POWER,
            AbilityId::NONE,
            false,
            &defender,
            &mut rng
        ),
        Ok(SecondaryApplication::None)
    );
    rng.assert_exhausted();
}

/// Byte 34 is past Shield Dust's `<= 9` guard and Clear Body guards only the
/// decrease branch, so no target ability stops the rise.
#[test]
fn no_target_ability_stops_the_user_rise() {
    let dex = Dex::new();
    for species in [BELDUM, WURMPLE, SpeciesId::TORKOAL.0, ZIGZAGOON] {
        let defender = mon(&dex, SpeciesId(species));
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(
                &dex,
                MoveId::SILVER_WIND,
                AbilityId::NONE,
                true,
                &defender,
                &mut rng
            ),
            Ok(SecondaryApplication::UserAllStatsUp),
            "into {:?}",
            defender.ability()
        );
        rng.assert_exhausted();
    }
    assert_eq!(
        mon(&dex, SpeciesId(WURMPLE)).ability(),
        AbilityId::SHIELD_DUST
    );
    assert_eq!(SecondaryApplication::UserAllStatsUp.dropped_stat(), None);
}

#[test]
fn serene_grace_is_refused_against_every_defender() {
    let dex = Dex::new();
    let attacker = mon(&dex, SpeciesId(DUNSPARCE));
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for move_id in BOTH_MOVES {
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

/// A landed hit spends accuracy, critical, variance and chance draws; a miss
/// spends the accuracy draw alone.
#[test]
fn resolve_hit_orders_its_draws_and_stops_at_a_miss() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for (chance, expected) in [
        (9, SecondaryApplication::UserAllStatsUp),
        (10, SecondaryApplication::None),
    ] {
        let attacker = mon(&dex, SpeciesId(ZIGZAGOON));
        let mut rng = SequenceRng::new([0, 1, 0, chance]);
        let resolution = resolve_hit(
            &dex,
            MoveId::ANCIENT_POWER,
            &attacker,
            &defender,
            false,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        assert!(matches!(resolution.outcome, HitOutcome::Hit { .. }));
        assert_eq!(resolution.secondary_effect, expected, "roll {chance}");
    }

    let mut attacker = mon(&dex, SpeciesId(ZIGZAGOON));
    attacker.stages_mut().accuracy = StatStage::MIN;
    let mut rng = SequenceRng::new([99]);
    let resolution = resolve_hit(
        &dex,
        MoveId::SILVER_WIND,
        &attacker,
        &defender,
        false,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(resolution.outcome, HitOutcome::Miss);
    assert_eq!(resolution.secondary_effect, SecondaryApplication::None);
}
