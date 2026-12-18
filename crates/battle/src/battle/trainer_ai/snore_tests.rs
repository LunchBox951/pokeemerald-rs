//! Snore in the trainer AI: `AI_CBM_DamageDuringSleep`
//! (`data/battle_ai_scripts.s:158`, `:426`-`:428`) subtracts eight unless the
//! user is asleep, and `AI_CV_Snore` (`:716`, `:1785`-`:1787`) adds two
//! unconditionally. The Soundproof prologue (`:95`-`:104`) runs first. No
//! handler rolls, and `AI_SetupFirstTurn` does not list the effect. Sleep Talk
//! shares the bad-move label (`:159`) but stays unadmitted.

use super::{choose_trainer_action, ensure_scoreable, score_bad_move, score_viability, MoveScores};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const INITIAL: i8 = 100;
const AWAKE_SCORE: i8 = 92;
const VIABLE_SCORE: i8 = 102;
const REFUSED_SCORE: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
/// Normal-immune Ghost target.
const GASTLY: SpeciesId = SpeciesId(92);
/// Soundproof is its only ability.
const MR_MIME: SpeciesId = SpeciesId(122);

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
    assert_eq!(pokemon.status1(), status);
    pokemon
}

fn snorer() -> BattlePokemon {
    mon(TREECKO, &[MoveId::SNORE])
}

fn opponent() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::POUND])
}

fn combined_flags() -> AiFlags {
    AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN)
}

/// Scores slot 0 under `AI_CheckBadMove`, which must draw nothing beyond the
/// simulated-damage initialisation, whatever the RNG would have returned.
fn bad_move(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, MoveId::SNORE, user, target).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

/// Scores slot 0 under `AI_CheckViability`, with the same no-draw guarantee.
fn viability(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SNORE,
        user,
        target,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn an_awake_user_scores_minus_eight_once() {
    for status in [
        Status1::Healthy,
        Status1::Poisoned,
        Status1::Burned,
        Status1::Paralysed,
        Status1::Frozen,
    ] {
        assert_eq!(
            bad_move(&with_status(snorer(), status), &opponent()),
            AWAKE_SCORE,
            "{status:?}"
        );
    }
}

#[test]
fn an_asleep_user_keeps_the_score() {
    for turns in 1..=7 {
        assert_eq!(
            bad_move(
                &with_status(snorer(), Status1::Asleep { turns }),
                &opponent()
            ),
            INITIAL,
            "{turns} turns left"
        );
    }
}

#[test]
fn the_handler_reads_the_user_status_not_the_targets() {
    let sleeping_target = with_status(opponent(), Status1::Asleep { turns: 3 });
    assert_eq!(bad_move(&snorer(), &sleeping_target), AWAKE_SCORE);
    let sleeping_user = with_status(snorer(), Status1::Asleep { turns: 3 });
    assert_eq!(bad_move(&sleeping_user, &opponent()), INITIAL);
}

#[test]
fn a_soundproof_target_ends_the_script_at_minus_ten_whatever_the_user_status() {
    let mime = mon(MR_MIME, &[MoveId::POUND]);
    // Awake: -10 only, not also -8.
    assert_eq!(bad_move(&snorer(), &mime), REFUSED_SCORE);
    // Asleep: the prologue still penalises before the sleep guard is reached.
    let sleeping = with_status(snorer(), Status1::Asleep { turns: 3 });
    assert_eq!(bad_move(&sleeping, &mime), REFUSED_SCORE);
}

#[test]
fn a_type_immune_target_ends_the_script_at_minus_ten_before_the_sleep_guard() {
    let ghost = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(bad_move(&snorer(), &ghost), REFUSED_SCORE);
}

#[test]
fn viability_adds_two_unconditionally_with_no_draw() {
    let statuses = [
        Status1::Healthy,
        Status1::Asleep { turns: 2 },
        Status1::Paralysed,
    ];
    for status in statuses {
        for target_status in statuses {
            let mut damaged_target = with_status(opponent(), target_status);
            damaged_target.apply_damage(damaged_target.current_hp() - 1);
            for target in [with_status(opponent(), target_status), damaged_target] {
                assert_eq!(
                    viability(&with_status(snorer(), status), &target),
                    VIABLE_SCORE,
                    "user {status:?}, target {target_status:?}"
                );
            }
        }
    }
    // A Soundproof target does not change this handler; the penalty is the
    // bad-move script's.
    assert_eq!(
        viability(&snorer(), &mon(MR_MIME, &[MoveId::POUND])),
        VIABLE_SCORE
    );
}

#[test]
fn every_scoring_flag_combination_admits_snore() {
    let dex = Dex::new();
    let flags = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    for mask in 0_u8..16 {
        let combination = flags
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |acc, (_, flag)| acc.union(*flag));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::SNORE, combination),
            Ok(()),
            "{combination:?}"
        );
    }
}

#[test]
fn sleep_talk_and_other_unported_effects_stay_refused_under_each_flag() {
    let dex = Dex::new();
    for flags in [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
        combined_flags(),
    ] {
        for move_id in [MoveId::SLEEP_TALK, MoveId::TOXIC] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Err(BattleError::UnscoreableMoveEffect(move_id)),
                "{move_id:?} under {flags:?}"
            );
        }
    }
    // A flagless trainer runs no scoring script, so only dex residency counts.
    assert_eq!(
        ensure_scoreable(&dex, MoveId::SLEEP_TALK, AiFlags::NONE),
        Ok(())
    );
}

/// Draws a final pick of slot 0 or slot 1 among tied slots.
fn choose(
    enemy: &BattlePokemon,
    player: &BattlePokemon,
    flags: AiFlags,
    final_draw: u16,
) -> EnemyAction {
    let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
    let action = choose_trainer_action(&Dex::new(), enemy, player, flags, 0, &mut rng).unwrap();
    // Four simulated-damage draws and the one tie-break draw; no script rolls.
    assert_eq!(rng.draws(), INIT_DRAWS + 1);
    rng.assert_exhausted();
    action
}

#[test]
fn an_awake_snorer_loses_to_scratch_under_the_bad_move_script_for_one_final_draw() {
    let enemy = mon(TREECKO, &[MoveId::SNORE, MoveId::SCRATCH]);
    let player = opponent();
    // 92 against 100: the final draw cannot rescue Snore.
    for final_draw in [0, 1] {
        assert_eq!(
            choose(&enemy, &player, AiFlags::CHECK_BAD_MOVE, final_draw),
            EnemyAction::Move(1)
        );
    }
    // The +2 viability row alone does not lift 92 past 100.
    assert_eq!(
        choose(&enemy, &player, combined_flags(), 0),
        EnemyAction::Move(1)
    );
}

#[test]
fn an_asleep_snorer_beats_scratch_once_viability_adds_two() {
    let enemy = with_status(
        mon(TREECKO, &[MoveId::SNORE, MoveId::SCRATCH]),
        Status1::Asleep { turns: 3 },
    );
    let player = opponent();
    // Bad-move alone ties 100 against 100, so the final draw picks.
    for (final_draw, slot) in [(0, 0), (1, 1)] {
        assert_eq!(
            choose(&enemy, &player, AiFlags::CHECK_BAD_MOVE, final_draw),
            EnemyAction::Move(slot)
        );
    }
    // 102 against 100 with every script enabled: Snore wins whatever the draw.
    for final_draw in [0, 1] {
        assert_eq!(
            choose(&enemy, &player, combined_flags(), final_draw),
            EnemyAction::Move(0)
        );
    }
}

#[test]
fn a_soundproof_target_leaves_snore_behind_scratch_even_for_a_sleeping_user() {
    let enemy = with_status(
        mon(TREECKO, &[MoveId::SNORE, MoveId::SCRATCH]),
        Status1::Asleep { turns: 3 },
    );
    let player = mon(MR_MIME, &[MoveId::POUND]);
    // 90 + 2 against 100.
    for final_draw in [0, 1] {
        assert_eq!(
            choose(&enemy, &player, combined_flags(), final_draw),
            EnemyAction::Move(1)
        );
    }
}
