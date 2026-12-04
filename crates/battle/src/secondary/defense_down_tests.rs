//! `EFFECT_DEFENSE_DOWN_HIT` (Acid, Iron Tail, Rock Smash, Crush Claw) through
//! [`spend_effect_chance_draw`], [`ensure_admissible`] and
//! [`crate::hit::ensure_resolvable`].

use super::{
    ensure_admissible, is_accuracy_down_hit_effect, is_attack_down_hit_effect,
    is_defense_down_hit_effect, is_special_attack_down_hit_effect, is_speed_down_hit_effect,
    spend_effect_chance_draw, stat_drop_can_land, SecondaryApplication,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::ensure_resolvable;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::stat_change::ChangedStat;
use assets::{AbilityId, MoveId, SpeciesId};

/// The four `EFFECT_DEFENSE_DOWN_HIT` moves with their `secondaryEffectChance`
/// (`src/data/battle_moves.h`).
const DEFENSE_DROP_MOVES: [(MoveId, u16); 4] = [
    (MoveId::ACID, 10),
    (MoveId::IRON_TAIL, 30),
    (MoveId::ROCK_SMASH, 50),
    (MoveId::CRUSH_CLAW, 50),
];
const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};
const ZIGZAGOON: u16 = 288;
/// Hyper Cutter in its only ability slot.
const PINSIR: u16 = SpeciesId::PINSIR.0;
/// Keen Eye in its only ability slot.
const HITMONCHAN: u16 = SpeciesId::HITMONCHAN.0;
/// Clear Body in its only ability slot.
const BELDUM: u16 = SpeciesId::BELDUM.0;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
const DUNSPARCE: u16 = 206;

fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    BattlePokemon::new(dex, species, 10, MAX_IVS, 0, vec![MoveId::TACKLE]).unwrap()
}

/// Every defender whose ability silently refuses a secondary Defense drop.
/// Hyper Cutter and Keen Eye are not among them: they guard one other stat.
fn defense_drop_guards(dex: &Dex) -> [BattlePokemon; 3] {
    let torkoal = mon(dex, SpeciesId::TORKOAL);
    let beldum = mon(dex, SpeciesId(BELDUM));
    assert_eq!(torkoal.ability(), AbilityId::WHITE_SMOKE);
    assert_eq!(beldum.ability(), AbilityId::CLEAR_BODY);
    [beldum, mon(dex, SpeciesId(WURMPLE)), torkoal]
}

fn own_stat_guard_holders(dex: &Dex) -> [BattlePokemon; 2] {
    let pinsir = mon(dex, SpeciesId(PINSIR));
    let hitmonchan = mon(dex, SpeciesId(HITMONCHAN));
    assert_eq!(pinsir.ability(), AbilityId::HYPER_CUTTER);
    assert_eq!(hitmonchan.ability(), AbilityId::KEEN_EYE);
    [pinsir, hitmonchan]
}

#[test]
fn the_four_defense_drop_moves_carry_the_documented_chances() {
    let dex = Dex::new();
    for (move_id, chance) in DEFENSE_DROP_MOVES {
        let data = dex.move_data(move_id).unwrap();
        assert!(is_defense_down_hit_effect(data.effect), "{move_id:?}");
        assert_eq!(
            u16::from(data.secondary_effect_chance),
            chance,
            "{move_id:?}"
        );
    }
}

#[test]
fn only_effect_defense_down_hit_is_the_modelled_defense_trampoline() {
    let dex = Dex::new();
    let effect = dex.move_data(MoveId::ACID).unwrap().effect;
    assert!(!is_attack_down_hit_effect(effect));
    assert!(!is_special_attack_down_hit_effect(effect));
    assert!(!is_speed_down_hit_effect(effect));
    assert!(!is_accuracy_down_hit_effect(effect));
    for sibling in [
        MoveId::AURORA_BEAM,
        MoveId::MIST_BALL,
        MoveId::CONSTRICT,
        MoveId::MUD_SLAP,
        MoveId::PSYCHIC,
    ] {
        assert!(
            !is_defense_down_hit_effect(dex.move_data(sibling).unwrap().effect),
            "{sibling:?}"
        );
    }
}

#[test]
fn each_move_lands_only_below_its_own_threshold() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for (move_id, chance) in DEFENSE_DROP_MOVES {
        for (roll, expected) in [
            (0, SecondaryApplication::DefenseDown),
            (chance - 1, SecondaryApplication::DefenseDown),
            (chance, SecondaryApplication::None),
            (99, SecondaryApplication::None),
            // `Random() % 100` wraps: 100 + chance - 1 is chance - 1.
            (100 + chance - 1, SecondaryApplication::DefenseDown),
            (100 + chance, SecondaryApplication::None),
        ] {
            let mut rng = SequenceRng::new([roll]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, true, AbilityId::NONE, &defender, &mut rng),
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
    for (move_id, _) in DEFENSE_DROP_MOVES {
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_effect_chance_draw(&dex, move_id, false, AbilityId::NONE, &defender, &mut rng),
            Ok(SecondaryApplication::None),
            "{move_id:?}"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn clear_body_white_smoke_and_shield_dust_stop_the_drop_but_still_draw() {
    let dex = Dex::new();
    for (move_id, _) in DEFENSE_DROP_MOVES {
        for defender in defense_drop_guards(&dex) {
            let mut rng = SequenceRng::new([0]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, true, AbilityId::NONE, &defender, &mut rng),
                Ok(SecondaryApplication::None),
                "{move_id:?} into {:?}",
                defender.ability()
            );
            rng.assert_exhausted();
        }
    }
}

/// Hyper Cutter guards `STAT_ATK` and Keen Eye `STAT_ACC` only
/// (`battle_script_commands.c:7009-7033`), so both holders still take the
/// Defense drop.
#[test]
fn hyper_cutter_and_keen_eye_do_not_protect_defense() {
    let dex = Dex::new();
    for holder in own_stat_guard_holders(&dex) {
        assert!(stat_drop_can_land(ChangedStat::Defense, &holder));
        for (move_id, _) in DEFENSE_DROP_MOVES {
            let mut rng = SequenceRng::new([0]);
            assert_eq!(
                spend_effect_chance_draw(&dex, move_id, true, AbilityId::NONE, &holder, &mut rng),
                Ok(SecondaryApplication::DefenseDown),
                "{move_id:?} into {:?}",
                holder.ability()
            );
            rng.assert_exhausted();
        }
    }
}

#[test]
fn the_application_names_defense_as_the_dropped_stat() {
    assert_eq!(
        SecondaryApplication::DefenseDown.dropped_stat(),
        Some(ChangedStat::Defense)
    );
    assert_eq!(
        SecondaryApplication::SpecialAttackDown.dropped_stat(),
        Some(ChangedStat::SpAttack)
    );
}

#[test]
fn serene_grace_is_refused_only_where_the_drop_could_land() {
    let dex = Dex::new();
    let attacker = mon(&dex, SpeciesId(DUNSPARCE));
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    let plain_attacker = mon(&dex, SpeciesId(ZIGZAGOON));
    for (move_id, _) in DEFENSE_DROP_MOVES {
        let open_defenders = [
            mon(&dex, SpeciesId(ZIGZAGOON)),
            mon(&dex, SpeciesId(PINSIR)),
            mon(&dex, SpeciesId(HITMONCHAN)),
        ];
        for open in open_defenders {
            assert_eq!(
                ensure_admissible(&dex, move_id, &attacker, &open),
                Err(BattleError::UnportedAbilityInteraction(
                    AbilityId::SERENE_GRACE
                )),
                "{move_id:?} into {:?}",
                open.ability()
            );
        }
        for guard in defense_drop_guards(&dex) {
            assert_eq!(
                ensure_admissible(&dex, move_id, &attacker, &guard),
                Ok(()),
                "{move_id:?} into {:?}: the drop can never land, so the doubling is unobservable",
                guard.ability()
            );
        }
        assert_eq!(
            ensure_admissible(
                &dex,
                move_id,
                &plain_attacker,
                &mon(&dex, SpeciesId(ZIGZAGOON))
            ),
            Ok(()),
            "{move_id:?}"
        );
    }
}

#[test]
fn the_four_moves_are_resolvable_damaging_moves() {
    let dex = Dex::new();
    for (move_id, _) in DEFENSE_DROP_MOVES {
        assert_eq!(ensure_resolvable(&dex, move_id), Ok(()), "{move_id:?}");
    }
}

/// The Special Defense siblings are not ported and keep failing closed after
/// their draw.
#[test]
fn the_special_defense_siblings_stay_refused() {
    let dex = Dex::new();
    let defender = mon(&dex, SpeciesId(ZIGZAGOON));
    for move_id in [MoveId::PSYCHIC, MoveId::CRUNCH, MoveId::LUSTER_PURGE] {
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
