//! `AI_CBM_Haze`, which both `EFFECT_HAZE` and `EFFECT_PSYCH_UP` reach
//! (`data/battle_ai_scripts.s:122,181,314-332`). The row leaves the score alone
//! when any of the user's seven stages is below neutral or any of the target's
//! is above it, and otherwise ends at `-10`. It draws nothing, so the only
//! draws a chooser takes are the four simulated-damage rolls and the final
//! pick (`src/battle_ai_script_commands.c:663-671` is the low-byte read the
//! unported viability rows would use).

use super::{choose_trainer_action, ensure_scoreable, score_bad_move, score_viability, MoveScores};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);

const HAZE_MOVES: [MoveId; 2] = [MoveId::HAZE, MoveId::PSYCH_UP];

/// The seven stats `AI_CBM_Haze` reads (`:315-:328`).
const STATS: [ChangedStat; 7] = [
    ChangedStat::Attack,
    ChangedStat::Defense,
    ChangedStat::Speed,
    ChangedStat::SpAttack,
    ChangedStat::SpDefense,
    ChangedStat::Accuracy,
    ChangedStat::Evasion,
];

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

fn staged(mut pokemon: BattlePokemon, stat: ChangedStat, offset: i8) -> BattlePokemon {
    set_stage(&mut pokemon, stat, StatStage::new(offset).unwrap());
    pokemon
}

fn user_of(move_id: MoveId) -> BattlePokemon {
    mon(TREECKO, &[move_id])
}

fn target() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::POUND])
}

/// Scores slot 0 under `AI_CheckBadMove`, which must draw nothing beyond the
/// simulated-damage initialisation.
fn bad_move(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, user, target).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS, "{move_id:?}");
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn all_neutral_stages_score_minus_ten_once() {
    for move_id in HAZE_MOVES {
        assert_eq!(
            bad_move(move_id, &user_of(move_id), &target()),
            PENALISED_SCORE,
            "{move_id:?}"
        );
    }
}

#[test]
fn a_lowered_user_stage_leaves_the_score_unchanged() {
    for move_id in HAZE_MOVES {
        for stat in STATS {
            for offset in [-1, StatStage::MIN.offset()] {
                let user = staged(user_of(move_id), stat, offset);
                assert_eq!(
                    bad_move(move_id, &user, &target()),
                    UNCHANGED_SCORE,
                    "{move_id:?} {stat:?} {offset}"
                );
            }
        }
    }
}

#[test]
fn a_raised_target_stage_leaves_the_score_unchanged() {
    for move_id in HAZE_MOVES {
        for stat in STATS {
            for offset in [1, StatStage::MAX.offset()] {
                let foe = staged(target(), stat, offset);
                assert_eq!(
                    bad_move(move_id, &user_of(move_id), &foe),
                    UNCHANGED_SCORE,
                    "{move_id:?} {stat:?} {offset}"
                );
            }
        }
    }
}

#[test]
fn a_raised_user_stage_or_a_lowered_target_stage_still_scores_minus_ten() {
    // The row compares the user's stages only against "less than" neutral and
    // the target's only against "more than" neutral.
    for move_id in HAZE_MOVES {
        for stat in STATS {
            let boosted_user = staged(user_of(move_id), stat, StatStage::MAX.offset());
            assert_eq!(
                bad_move(move_id, &boosted_user, &target()),
                PENALISED_SCORE,
                "{move_id:?} user {stat:?} raised"
            );
            let dropped_target = staged(target(), stat, StatStage::MIN.offset());
            assert_eq!(
                bad_move(move_id, &user_of(move_id), &dropped_target),
                PENALISED_SCORE,
                "{move_id:?} target {stat:?} lowered"
            );
        }
    }
}

#[test]
fn a_lowered_user_stage_and_a_raised_target_stage_together_stay_unchanged() {
    for move_id in HAZE_MOVES {
        let user = staged(user_of(move_id), ChangedStat::Speed, -2);
        let foe = staged(target(), ChangedStat::Evasion, 2);
        assert_eq!(bad_move(move_id, &user, &foe), UNCHANGED_SCORE);
    }
}

#[test]
fn the_row_ignores_what_psych_up_would_copy() {
    // A target boosted only where the user is already at that stage still
    // counts as a raised target stage; a neutral target with a raised user
    // gives Psych Up something to copy yet still scores -10.
    let user = staged(user_of(MoveId::PSYCH_UP), ChangedStat::Attack, 3);
    assert_eq!(
        bad_move(MoveId::PSYCH_UP, &user, &target()),
        PENALISED_SCORE
    );
    let foe = staged(target(), ChangedStat::Attack, 3);
    assert_eq!(bad_move(MoveId::PSYCH_UP, &user, &foe), UNCHANGED_SCORE);
}

#[test]
fn admission_follows_each_enabled_scoring_flag() {
    let dex = Dex::new();
    for move_id in HAZE_MOVES {
        for flags in [
            AiFlags::NONE,
            AiFlags::CHECK_BAD_MOVE,
            AiFlags::TRY_TO_FAINT,
            AiFlags::SETUP_FIRST_TURN,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::TRY_TO_FAINT),
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
            AiFlags::TRY_TO_FAINT.union(AiFlags::SETUP_FIRST_TURN),
        ] {
            assert_eq!(ensure_scoreable(&dex, move_id, flags), Ok(()), "{flags:?}");
        }
    }
}

#[test]
fn the_unported_viability_row_keeps_check_viability_refusing_both_moves() {
    let dex = Dex::new();
    let combined = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::SETUP_FIRST_TURN);
    for move_id in HAZE_MOVES {
        for flags in [
            AiFlags::CHECK_VIABILITY,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
            AiFlags::TRY_TO_FAINT.union(AiFlags::CHECK_VIABILITY),
            AiFlags::SETUP_FIRST_TURN.union(AiFlags::CHECK_VIABILITY),
            combined.union(AiFlags::CHECK_VIABILITY),
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Err(BattleError::UnscoreableMoveEffect(move_id)),
                "{flags:?}"
            );
        }

        // The viability scorer itself still refuses the effect.
        let user = user_of(move_id);
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        assert_eq!(
            score_viability(&dex, &mut scores, 0, move_id, &user, &target(), &mut rng),
            Err(BattleError::UnscoreableMoveEffect(move_id))
        );
    }
}

#[test]
fn a_check_viability_trainer_is_refused_before_any_draw() {
    let enemy = mon(TREECKO, &[MoveId::HAZE, MoveId::SCRATCH]);
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target(),
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
            0,
            &mut rng,
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::HAZE))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn a_neutral_board_leaves_the_move_behind_scratch_with_one_final_draw() {
    for move_id in HAZE_MOVES {
        let enemy = mon(TREECKO, &[move_id, MoveId::SCRATCH]);
        // Whatever the final draw is, Scratch (100) beats -10 (90).
        for final_draw in [0, 1, 255] {
            let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
            assert_eq!(
                choose_trainer_action(
                    &Dex::new(),
                    &enemy,
                    &target(),
                    AiFlags::CHECK_BAD_MOVE,
                    0,
                    &mut rng
                ),
                Ok(EnemyAction::Move(1)),
                "{move_id:?} {final_draw}"
            );
            assert_eq!(rng.draws(), INIT_DRAWS + 1);
            rng.assert_exhausted();
        }
    }
}

#[test]
fn a_useful_reset_ties_with_scratch_and_the_final_draw_picks_between_them() {
    for move_id in HAZE_MOVES {
        let enemy = staged(
            mon(TREECKO, &[move_id, MoveId::SCRATCH]),
            ChangedStat::Defense,
            -1,
        );
        for (final_draw, slot) in [(0, 0), (1, 1)] {
            let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
            assert_eq!(
                choose_trainer_action(
                    &Dex::new(),
                    &enemy,
                    &target(),
                    AiFlags::CHECK_BAD_MOVE,
                    0,
                    &mut rng
                ),
                Ok(EnemyAction::Move(slot)),
                "{move_id:?} {final_draw}"
            );
            assert_eq!(rng.draws(), INIT_DRAWS + 1);
            rng.assert_exhausted();
        }
    }
}
