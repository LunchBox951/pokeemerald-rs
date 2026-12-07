use super::{
    ensure_resolvable, is_minimize_effect, resolve_minimize_move, MinimizeOutcome, EFFECT_MINIMIZE,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::stat_change::{ChangedStat, StatChangeDirection, StatChangeEffect, StatChangeMagnitude};
use crate::stat_stage::StatStage;
use assets::{MoveId, SpeciesId};

const MINIMIZE: MoveId = MoveId::MINIMIZE;
const TACKLE: MoveId = MoveId::TACKLE;
const TEST_SPECIES: SpeciesId = SpeciesId(1);
const TEST_LEVEL: u8 = 5;
const TEST_PERSONALITY: u32 = 0;

const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};

fn mon(dex: &Dex, moves: Vec<MoveId>) -> BattlePokemon {
    BattlePokemon::new(
        dex,
        TEST_SPECIES,
        TEST_LEVEL,
        MAX_IVS,
        TEST_PERSONALITY,
        moves,
    )
    .unwrap()
}

#[test]
fn minimize_is_resolvable_and_nothing_else_is() {
    let dex = Dex::new();
    assert_eq!(dex.move_data(MINIMIZE).unwrap().effect, EFFECT_MINIMIZE);
    assert!(is_minimize_effect(EFFECT_MINIMIZE));
    assert_eq!(ensure_resolvable(&dex, MINIMIZE), Ok(()));

    assert!(!is_minimize_effect(dex.move_data(TACKLE).unwrap().effect));
    assert_eq!(
        ensure_resolvable(&dex, TACKLE),
        Err(BattleError::UnsupportedMoveEffect(TACKLE))
    );
}

#[test]
fn an_unknown_move_is_reported_as_such() {
    let dex = Dex::new();
    let attacker = mon(&dex, vec![MINIMIZE]);
    let unknown = MoveId(60_000);
    assert_eq!(
        resolve_minimize_move(&dex, unknown, &attacker),
        Err(BattleError::UnknownMove(unknown))
    );
    assert_eq!(
        ensure_resolvable(&dex, unknown),
        Err(BattleError::UnknownMove(unknown))
    );
}

#[test]
fn an_unraised_evasion_climbs_by_one_stage_and_is_not_capped() {
    let dex = Dex::new();
    let attacker = mon(&dex, vec![MINIMIZE]);
    assert_eq!(attacker.stages().evasion, StatStage::NEUTRAL);

    let outcome = resolve_minimize_move(&dex, MINIMIZE, &attacker).unwrap();
    assert_eq!(
        outcome,
        MinimizeOutcome {
            change: StatChangeEffect {
                stat: ChangedStat::Evasion,
                magnitude: StatChangeMagnitude::One,
                direction: StatChangeDirection::Raise,
            },
            new_stage: StatStage::new(1).unwrap(),
            capped: false,
        }
    );
}

#[test]
fn an_evasion_already_at_the_maximum_stage_reports_capped_and_unchanged() {
    let dex = Dex::new();
    let mut attacker = mon(&dex, vec![MINIMIZE]);
    attacker.stages_mut().evasion = StatStage::MAX;

    let outcome = resolve_minimize_move(&dex, MINIMIZE, &attacker).unwrap();
    assert!(outcome.capped);
    assert_eq!(outcome.new_stage, StatStage::MAX);
}

#[test]
fn resolving_minimize_does_not_set_its_own_volatile() {
    // The caller, not the resolver, sets the volatile.
    let dex = Dex::new();
    let attacker = mon(&dex, vec![MINIMIZE]);
    let _ = resolve_minimize_move(&dex, MINIMIZE, &attacker).unwrap();
    assert!(!attacker.volatiles().minimized);
}

#[test]
fn an_evasion_one_stage_below_the_maximum_reaches_it_without_capping() {
    let dex = Dex::new();
    let mut attacker = mon(&dex, vec![MINIMIZE]);
    attacker.stages_mut().evasion = StatStage::new(5).unwrap();

    let outcome = resolve_minimize_move(&dex, MINIMIZE, &attacker).unwrap();
    assert!(!outcome.capped);
    assert_eq!(outcome.new_stage, StatStage::MAX);
}
