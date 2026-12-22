//! `AI_CBM_Refresh` (`data/battle_ai_scripts.s:205`, `:563`-`:565`) and
//! `AI_CV_Refresh` (`:764`, `:2514`-`:2520`): the user must carry poison,
//! burn or paralysis, and a target below half HP costs one point. Neither
//! handler rolls, and `AI_SetupFirstTurn` does not list the effect.

use super::{choose_trainer_action, current_hp_percent, ensure_scoreable};
use super::{score_bad_move, score_viability, MoveScores, PERCENT_SCALE};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::{Status1, TOXIC_COUNTER_MAX};
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 99;
const REFUSED_SCORE: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

/// `if_hp_less_than AI_TARGET, 50` branches at 49 and falls through at 50.
const HP_BELOW_THRESHOLD: u32 = 49;
const HP_AT_THRESHOLD: u32 = 50;

/// Base Speed 70.
const TREECKO: SpeciesId = SpeciesId(277);
/// Base Speed 40.
const MUDKIP: SpeciesId = SpeciesId(283);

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

/// Leaves `pokemon` at the largest HP whose truncated percentage is `percent`
/// (`100 * hp / maxHP`, `src/battle_ai_script_commands.c:722`).
fn at_hp_percent(mut pokemon: BattlePokemon, percent: u32) -> BattlePokemon {
    let max = pokemon.stats().max_hp;
    let hp = (1..=max)
        .rev()
        .find(|hp| PERCENT_SCALE * hp / max == percent)
        .expect("some HP truncates to the percentage");
    pokemon.apply_damage(pokemon.current_hp() - hp);
    assert_eq!(current_hp_percent(&pokemon), percent);
    pokemon
}

fn with_status(mut pokemon: BattlePokemon, status: Status1) -> BattlePokemon {
    pokemon.set_status1(status);
    assert_eq!(pokemon.status1(), status);
    pokemon
}

fn refresher() -> BattlePokemon {
    mon(TREECKO, &[MoveId::REFRESH])
}

fn opponent() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::POUND])
}

/// Scores slot 0 under `AI_CheckBadMove`, which must draw nothing beyond the
/// simulated-damage initialisation.
fn bad_move(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::REFRESH,
        user,
        target,
        false,
    )
    .unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

/// Scores slot 0 under `AI_CheckViability`, which must draw nothing beyond the
/// simulated-damage initialisation, whatever the RNG would have returned.
fn viability(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::REFRESH,
        user,
        target,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn a_user_with_poison_burn_or_paralysis_keeps_the_score() {
    for status in [
        Status1::Poisoned,
        Status1::Burned,
        Status1::Paralysed,
        Status1::BadPoisoned { counter: 0 },
        Status1::BadPoisoned { counter: 1 },
        Status1::BadPoisoned {
            counter: TOXIC_COUNTER_MAX,
        },
    ] {
        assert_eq!(
            bad_move(&with_status(refresher(), status), &opponent()),
            UNCHANGED_SCORE,
            "{status:?}"
        );
    }
}

#[test]
fn a_user_without_a_curable_status_scores_minus_ten_once() {
    // Sleep and freeze are outside the `POISON | BURN | PARALYSIS | TOXIC`
    // mask, so they are refused like a healthy user.
    for status in [
        Status1::Healthy,
        Status1::Frozen,
        Status1::Asleep { turns: 1 },
        Status1::Asleep { turns: 5 },
    ] {
        assert_eq!(
            bad_move(&with_status(refresher(), status), &opponent()),
            REFUSED_SCORE,
            "{status:?}"
        );
    }
}

#[test]
fn the_handler_reads_the_user_status_not_the_targets() {
    let afflicted = with_status(opponent(), Status1::Burned);
    assert_eq!(bad_move(&refresher(), &afflicted), REFUSED_SCORE);
    let user = with_status(refresher(), Status1::Burned);
    assert_eq!(bad_move(&user, &opponent()), UNCHANGED_SCORE);
}

#[test]
fn a_target_below_half_hp_costs_one_point_with_no_draw() {
    for (percent, score) in [
        (PERCENT_SCALE, UNCHANGED_SCORE),
        (HP_AT_THRESHOLD + 1, UNCHANGED_SCORE),
        (HP_AT_THRESHOLD, UNCHANGED_SCORE),
        (HP_BELOW_THRESHOLD, PENALISED_SCORE),
        (1, PENALISED_SCORE),
    ] {
        assert_eq!(
            viability(&refresher(), &at_hp_percent(opponent(), percent)),
            score,
            "target at {percent}%"
        );
    }
    // A fainted target is 0%, below the threshold.
    let mut fainted = opponent();
    fainted.apply_damage(fainted.current_hp());
    assert_eq!(current_hp_percent(&fainted), 0);
    assert_eq!(viability(&refresher(), &fainted), PENALISED_SCORE);
}

#[test]
fn the_user_hp_status_and_speed_do_not_change_the_viability_score() {
    for user_percent in [PERCENT_SCALE, HP_AT_THRESHOLD, 1] {
        for status in [Status1::Healthy, Status1::Poisoned, Status1::Paralysed] {
            let user = at_hp_percent(with_status(refresher(), status), user_percent);
            // Slower and faster than the target, and speed-tied (which would
            // spend a draw if the handler asked who strikes first).
            for target in [
                mon(TREECKO, &[MoveId::POUND]),
                mon(MUDKIP, &[MoveId::POUND]),
            ] {
                assert_eq!(
                    viability(&user, &at_hp_percent(target.clone(), HP_AT_THRESHOLD)),
                    UNCHANGED_SCORE
                );
                assert_eq!(
                    viability(&user, &at_hp_percent(target, HP_BELOW_THRESHOLD)),
                    PENALISED_SCORE
                );
            }
        }
    }
}

#[test]
fn every_scoring_flag_admits_refresh() {
    let dex = Dex::new();
    let combined = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY);
    for flags in [
        AiFlags::NONE,
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
        combined,
        combined.union(AiFlags::SETUP_FIRST_TURN),
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::REFRESH, flags),
            Ok(()),
            "{flags:?}"
        );
    }
    // Neighbouring unported effects stay refused.
    assert_eq!(
        ensure_scoreable(&dex, MoveId::TOXIC, combined),
        Err(BattleError::UnscoreableMoveEffect(MoveId::TOXIC))
    );
}

#[test]
fn a_combined_script_trainer_scores_refresh_for_one_final_draw_only() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    let player = mon(MUDKIP, &[MoveId::POUND]);

    // A paralysed user keeps Refresh at 100, tied with a non-lethal Scratch.
    // The four simulated-damage draws and the final pick are the only draws:
    // the final one chooses between the tied slots.
    let enemy = with_status(
        mon(TREECKO, &[MoveId::REFRESH, MoveId::SCRATCH]),
        Status1::Paralysed,
    );
    for (final_draw, slot) in [(0, 0), (1, 1)] {
        let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
        assert_eq!(
            choose_trainer_action(
                &dex,
                &enemy,
                &player,
                flags,
                0,
                crate::pokemon::MOVE_NONE,
                false,
                &mut rng
            ),
            Ok(EnemyAction::Move(slot))
        );
        assert_eq!(rng.draws(), INIT_DRAWS + 1);
        rng.assert_exhausted();
    }

    // A healthy user: -10 leaves Refresh behind Scratch whatever the final
    // draw is, with the same draw count.
    let enemy = mon(TREECKO, &[MoveId::REFRESH, MoveId::SCRATCH]);
    let mut rng = SequenceRng::new([0, 0, 0, 0, 1]);
    assert_eq!(
        choose_trainer_action(
            &dex,
            &enemy,
            &player,
            flags,
            0,
            crate::pokemon::MOVE_NONE,
            false,
            &mut rng
        ),
        Ok(EnemyAction::Move(1))
    );
    assert_eq!(rng.draws(), INIT_DRAWS + 1);
    rng.assert_exhausted();
}
