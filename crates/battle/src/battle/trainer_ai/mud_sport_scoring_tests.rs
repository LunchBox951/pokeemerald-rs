//! `AI_CBM_MudSport` (`data/battle_ai_scripts.s:207`, `:567`-`:569`) and
//! `AI_CV_MudSport` (`:767`, `:2555`-`:2570`): the move is refused once the
//! user already carries the flag, and viability reads the user's HP and both
//! target type slots. Neither handler rolls, and `AI_SetupFirstTurn` does not
//! list the effect.

use super::{choose_trainer_action, current_hp_percent, ensure_scoreable};
use super::{score_bad_move, score_viability, MoveScores, PERCENT_SCALE};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId, Type};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const BONUS_SCORE: i8 = 101;
const PENALISED_SCORE: i8 = 99;
const REFUSED_SCORE: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

/// `if_hp_less_than AI_USER, 50` branches at 49 and falls through at 50.
const HP_BELOW_THRESHOLD: u32 = 49;
const HP_AT_THRESHOLD: u32 = 50;

const MUDKIP: SpeciesId = SpeciesId(283);
/// Electric in the first slot, Steel in the second.
const MAGNEMITE: SpeciesId = SpeciesId(81);
/// Electric in both slots.
const PIKACHU: SpeciesId = SpeciesId(25);
/// Water in the first slot, Electric in the second.
const LANTURN: SpeciesId = SpeciesId(171);
/// Grass in both slots.
const TREECKO: SpeciesId = SpeciesId(277);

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

fn user() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::MUD_SPORT])
}

fn flagged_user() -> BattlePokemon {
    let mut user = user();
    user.volatiles_mut().mud_sport = true;
    user
}

fn target(species: SpeciesId, types: [Type; 2]) -> BattlePokemon {
    let target = mon(species, &[MoveId::POUND]);
    assert_eq!(target.types(), types);
    target
}

fn electric_first() -> BattlePokemon {
    target(MAGNEMITE, [Type::Electric, Type::Steel])
}

fn electric_both() -> BattlePokemon {
    target(PIKACHU, [Type::Electric, Type::Electric])
}

fn electric_second() -> BattlePokemon {
    target(LANTURN, [Type::Water, Type::Electric])
}

fn non_electric() -> BattlePokemon {
    target(TREECKO, [Type::Grass, Type::Grass])
}

/// Asserts the handler draws nothing beyond the simulated-damage initialisation.
fn bad_move(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, MoveId::MUD_SPORT, user, target).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

/// Asserts the handler draws nothing beyond the simulated-damage initialisation.
fn viability(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::MUD_SPORT,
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
fn a_user_already_carrying_the_flag_scores_minus_ten_once() {
    for target in [electric_first(), non_electric()] {
        assert_eq!(bad_move(&flagged_user(), &target), REFUSED_SCORE);
        assert_eq!(bad_move(&user(), &target), UNCHANGED_SCORE);
    }
}

#[test]
fn the_bad_move_row_reads_the_users_flag_not_the_targets() {
    let mut flagged_target = non_electric();
    flagged_target.volatiles_mut().mud_sport = true;
    assert_eq!(bad_move(&user(), &flagged_target), UNCHANGED_SCORE);
    assert_eq!(bad_move(&flagged_user(), &flagged_target), REFUSED_SCORE);
}

#[test]
fn the_bad_move_row_ignores_the_users_hp() {
    for percent in [1, HP_BELOW_THRESHOLD, HP_AT_THRESHOLD, PERCENT_SCALE] {
        assert_eq!(
            bad_move(&at_hp_percent(user(), percent), &non_electric()),
            UNCHANGED_SCORE,
            "user at {percent}%"
        );
    }
}

#[test]
fn a_user_below_half_hp_loses_one_point_whatever_the_target() {
    for target in [electric_first(), electric_second(), non_electric()] {
        for percent in [1, HP_BELOW_THRESHOLD] {
            assert_eq!(
                viability(&at_hp_percent(user(), percent), &target),
                PENALISED_SCORE,
                "user at {percent}%"
            );
        }
    }
}

#[test]
fn a_user_at_or_above_half_hp_gains_a_point_against_an_electric_slot() {
    for percent in [HP_AT_THRESHOLD, HP_AT_THRESHOLD + 1, PERCENT_SCALE] {
        let user = at_hp_percent(user(), percent);
        assert_eq!(
            viability(&user, &electric_first()),
            BONUS_SCORE,
            "{percent}%"
        );
        assert_eq!(
            viability(&user, &electric_second()),
            BONUS_SCORE,
            "{percent}%"
        );
    }
}

#[test]
fn a_user_at_or_above_half_hp_loses_a_point_against_a_non_electric_target() {
    for percent in [HP_AT_THRESHOLD, HP_AT_THRESHOLD + 1, PERCENT_SCALE] {
        assert_eq!(
            viability(&at_hp_percent(user(), percent), &non_electric()),
            PENALISED_SCORE,
            "{percent}%"
        );
    }
}

#[test]
fn a_dual_electric_target_scores_once() {
    assert_eq!(viability(&user(), &electric_both()), BONUS_SCORE);
}

#[test]
fn the_viability_row_ignores_the_flags_and_the_targets_hp() {
    for target in [electric_first(), non_electric()] {
        let expected = viability(&user(), &target);
        assert_eq!(viability(&flagged_user(), &target), expected);
        assert_eq!(
            viability(&user(), &at_hp_percent(target, HP_BELOW_THRESHOLD)),
            expected
        );
    }
}

#[test]
fn all_sixteen_flag_combinations_admit_mud_sport() {
    let dex = Dex::new();
    let singles = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    for mask in 0..1_u32 << singles.len() {
        let flags = singles
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask >> bit & 1 == 1)
            .fold(AiFlags::NONE, |acc, (_, flag)| acc.union(*flag));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::MUD_SPORT, flags),
            Ok(()),
            "{flags:?}"
        );
    }
    // Neighbouring unported effects stay refused.
    assert_eq!(
        ensure_scoreable(&dex, MoveId::TOXIC, singles[2]),
        Err(BattleError::UnscoreableMoveEffect(MoveId::TOXIC))
    );
}

#[test]
fn a_combined_script_trainer_scores_mud_sport_for_one_final_draw_only() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    let player = electric_both();

    // Mud Sport reaches 101 against an Electric target, ahead of Scratch's
    // untouched 100; once the user carries the flag its 90 falls behind.
    // Neither final draw changes either choice, and no other draw is spent.
    for (flagged, slot) in [(false, 0), (true, 1)] {
        let mut enemy = mon(MUDKIP, &[MoveId::MUD_SPORT, MoveId::SCRATCH]);
        enemy.volatiles_mut().mud_sport = flagged;
        for final_draw in [0, 1] {
            let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
            assert_eq!(
                choose_trainer_action(
                    &dex,
                    &enemy,
                    &player,
                    flags,
                    0,
                    crate::pokemon::MOVE_NONE,
                    &mut rng
                ),
                Ok(EnemyAction::Move(slot)),
                "flagged={flagged}"
            );
            assert_eq!(rng.draws(), INIT_DRAWS + 1);
            rng.assert_exhausted();
        }
    }
}
