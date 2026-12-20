//! `EFFECT_DREAM_EATER` under the trainer AI: `AI_CBM_DreamEater`
//! (`data/battle_ai_scripts.s:107`, `:242`-`:245`) and `AI_CV_DreamEater`
//! (`:657`, `:828`-`:836`). The bad-move prologue skips the move because the
//! effect is in the ignored-powerful list, so the chart immunity is read by the
//! effect row. Neither row draws, and `AI_SetupFirstTurn` does not list the
//! effect.

use super::{choose_trainer_action, ensure_scoreable, score_bad_move, score_viability, MoveScores};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const AWAKE_SCORE: i8 = 92;
const IMMUNE_SCORE: i8 = 90;
const RESISTED_SCORE: i8 = 99;
const INIT_DRAWS: usize = MAX_MON_MOVES;

/// Grass, so Dream Eater earns no same-type bonus.
const TREECKO: SpeciesId = SpeciesId::TREECKO;
/// Psychic, so Dream Eater earns the same-type bonus.
const ABRA: SpeciesId = SpeciesId::ABRA;
/// Water: neutral to Psychic.
const MUDKIP: SpeciesId = SpeciesId::MUDKIP;
/// Dark/Ghost with a single ability: Dark is immune to Psychic.
const SABLEYE: SpeciesId = SpeciesId::SABLEYE;
/// Steel with a single ability: resists Psychic.
const REGISTEEL: SpeciesId = SpeciesId::REGISTEEL;
/// Steel/Psychic with a single ability: resists Psychic twice.
const METANG: SpeciesId = SpeciesId::METANG;
/// Ghost/Poison with a single ability: weak to Psychic.
const GASTLY: SpeciesId = SpeciesId::GASTLY;

fn mon(species: SpeciesId, moves: &[MoveId]) -> BattlePokemon {
    BattlePokemon::new(
        &Dex::new(),
        species,
        LEVEL,
        Ivs::default(),
        0,
        moves.to_vec(),
    )
    .expect("test Pokemon must be dex-resident")
}

fn with_status(mut pokemon: BattlePokemon, status: Status1) -> BattlePokemon {
    pokemon.set_status1(status);
    pokemon
}

fn asleep(species: SpeciesId) -> BattlePokemon {
    with_status(mon(species, &[MoveId::POUND]), Status1::Asleep { turns: 3 })
}

fn awake(species: SpeciesId) -> BattlePokemon {
    mon(species, &[MoveId::POUND])
}

/// Scores slot 0 under `AI_CheckBadMove`, requiring no draw past the
/// simulated-damage initialisation.
fn bad_move(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::DREAM_EATER,
        user,
        target,
    )
    .unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

/// Scores slot 0 under `AI_CheckViability`, requiring no draw past the
/// simulated-damage initialisation.
fn viability(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::DREAM_EATER,
        user,
        target,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

fn user() -> BattlePokemon {
    mon(TREECKO, &[MoveId::DREAM_EATER])
}

fn psychic_user() -> BattlePokemon {
    mon(ABRA, &[MoveId::DREAM_EATER])
}

#[test]
fn the_move_carries_the_dream_eater_effect() {
    assert_eq!(
        Dex::new().move_data(MoveId::DREAM_EATER).unwrap().effect,
        MoveEffect::DREAM_EATER
    );
}

#[test]
fn an_awake_target_scores_minus_eight_once_whatever_its_typing() {
    for species in [MUDKIP, REGISTEEL, METANG, GASTLY, SABLEYE] {
        for status in [
            Status1::Healthy,
            Status1::Poisoned,
            Status1::Burned,
            Status1::Paralysed,
            Status1::Frozen,
            Status1::Asleep { turns: 0 },
        ] {
            let target = with_status(awake(species), status);
            assert_eq!(bad_move(&user(), &target), AWAKE_SCORE, "{species:?}");
        }
    }
}

#[test]
fn an_awake_dark_target_scores_minus_eight_not_minus_eighteen() {
    assert_eq!(bad_move(&user(), &awake(SABLEYE)), AWAKE_SCORE);
    assert_eq!(bad_move(&psychic_user(), &awake(SABLEYE)), AWAKE_SCORE);
}

#[test]
fn a_sleeping_immune_target_scores_minus_ten() {
    for turns in [1, 3, 5] {
        let target = with_status(awake(SABLEYE), Status1::Asleep { turns });
        assert_eq!(bad_move(&user(), &target), IMMUNE_SCORE, "{turns} turns");
        assert_eq!(bad_move(&psychic_user(), &target), IMMUNE_SCORE);
    }
}

#[test]
fn a_sleeping_target_that_is_not_immune_takes_no_penalty() {
    for species in [MUDKIP, GASTLY, REGISTEEL, METANG] {
        assert_eq!(bad_move(&user(), &asleep(species)), UNCHANGED_SCORE);
        assert_eq!(bad_move(&psychic_user(), &asleep(species)), UNCHANGED_SCORE);
    }
}

#[test]
fn viability_penalises_a_half_or_quarter_result_whether_or_not_the_target_sleeps() {
    // Registeel halves Psychic and Metang quarters it; the same-type user
    // folds to 30 and 15, which the script reads as the same two classes.
    for target in [REGISTEEL, METANG] {
        for user in [user(), psychic_user()] {
            assert_eq!(viability(&user, &awake(target)), RESISTED_SCORE);
            assert_eq!(viability(&user, &asleep(target)), RESISTED_SCORE);
        }
    }
}

#[test]
fn viability_leaves_neutral_super_effective_and_immune_targets_alone() {
    for target in [MUDKIP, GASTLY, SABLEYE] {
        for user in [user(), psychic_user()] {
            assert_eq!(viability(&user, &awake(target)), UNCHANGED_SCORE);
            assert_eq!(viability(&user, &asleep(target)), UNCHANGED_SCORE);
        }
    }
}

#[test]
fn every_script_combination_admits_dream_eater() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    for mask in 0..(1u32 << scripts.len()) {
        let flags = scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |flags, (_, flag)| flags.union(*flag));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::DREAM_EATER, flags),
            Ok(()),
            "{flags:?}"
        );
    }
    // A neighbouring unported sleep effect stays refused.
    assert_eq!(
        ensure_scoreable(&dex, MoveId::NIGHTMARE, AiFlags::CHECK_BAD_MOVE),
        Err(BattleError::UnscoreableMoveEffect(MoveId::NIGHTMARE))
    );
}

fn all_scripts() -> AiFlags {
    AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN)
}

/// Runs the chooser over `[Dream Eater, Water Gun]` with one tie-break draw
/// after the four initialisation draws, and returns the pick.
fn choose(target: &BattlePokemon, final_draw: u16) -> EnemyAction {
    let enemy = mon(TREECKO, &[MoveId::DREAM_EATER, MoveId::WATER_GUN]);
    let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
    let action = choose_trainer_action(&Dex::new(), &enemy, target, all_scripts(), 0, &mut rng)
        .expect("Dream Eater is admitted under every supported script");
    assert_eq!(rng.draws(), INIT_DRAWS + 1);
    rng.assert_exhausted();
    action
}

#[test]
fn the_chooser_spends_only_the_initial_and_final_draws() {
    // An awake target leaves Dream Eater at 92 and Water Gun at 100, so the
    // pick is Water Gun for either final draw.
    for target in [awake(MUDKIP), awake(SABLEYE), awake(REGISTEEL)] {
        for final_draw in [0, 1] {
            assert_eq!(choose(&target, final_draw), EnemyAction::Move(1));
        }
    }
    // A sleeping neutral target ties the two at 100, so the final draw picks.
    assert_eq!(choose(&asleep(MUDKIP), 0), EnemyAction::Move(0));
    assert_eq!(choose(&asleep(MUDKIP), 1), EnemyAction::Move(1));
    // A sleeping resisting target leaves Dream Eater one point behind, and a
    // sleeping Dark one ten behind.
    for target in [asleep(REGISTEEL), asleep(METANG), asleep(SABLEYE)] {
        for final_draw in [0, 1] {
            assert_eq!(choose(&target, final_draw), EnemyAction::Move(1));
        }
    }
}
