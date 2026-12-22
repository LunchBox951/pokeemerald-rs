//! `EFFECT_SUPERPOWER` under the trainer AI: `AI_CBM_HighRiskForDamage`
//! (`data/battle_ai_scripts.s:200`, `:368`-`:376`) and `AI_CV_Superpower`
//! (`:754`, `:2392`-`:2405`).

use super::{
    ai_type_effectiveness, choose_trainer_action, current_hp_percent, ensure_scoreable,
    score_bad_move, score_first_turn_setup, score_viability, MoveScores, AI_EFFECTIVENESS_HALF,
    AI_EFFECTIVENESS_HALF_WITH_STAB, AI_EFFECTIVENESS_QUARTER, AI_EFFECTIVENESS_QUARTER_WITH_STAB,
    PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 99;
const MINUS_10: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

/// `if_hp_less_than AI_USER, 60` spares 59% and below against a faster target.
const FASTER_SPARED_HP: u32 = 59;
const FASTER_PENALISED_HP: u32 = 60;
/// `if_hp_more_than AI_USER, 40` penalises 41% and above otherwise.
const NOT_FASTER_SPARED_HP: u32 = 40;
const NOT_FASTER_PENALISED_HP: u32 = 41;

/// `AI_CV_Superpower` compares the raw stage with 6; the offset is 0.
const ATTACK_STAGE_5: i8 = -1;
const ATTACK_STAGE_6: i8 = 0;
const ATTACK_STAGE_7: i8 = 1;

const EVEN_DRAW: u16 = 0;
const ODD_DRAW: u16 = 1;
const LOW_BYTE_MAX: u16 = 255;

/// Base Speed 70, Grass.
const TREECKO: SpeciesId = SpeciesId(277);
/// Base Speed 40, Water.
const MUDKIP: SpeciesId = SpeciesId(283);
/// Base Speed 25, Fighting: Superpower gets STAB.
const MAKUHITA: SpeciesId = SpeciesId::MAKUHITA;
const GASTLY: SpeciesId = SpeciesId(92);
const SHEDINJA: SpeciesId = SpeciesId(303);
/// Poison/Flying: Fighting is quartered.
const GOLBAT: SpeciesId = SpeciesId::GOLBAT;
/// Water/Flying: Fighting is halved.
const WINGULL: SpeciesId = SpeciesId::WINGULL;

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
/// (`100 * hp / maxHP`, `src/battle_ai_script_commands.c:737`).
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

fn with_attack_stage(mut pokemon: BattlePokemon, offset: i8) -> BattlePokemon {
    pokemon.stages_mut().attack = StatStage::new(offset).unwrap();
    pokemon
}

fn target_faster() -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (
        mon(MUDKIP, &[MoveId::SUPERPOWER]),
        mon(TREECKO, &[MoveId::POUND]),
    );
    assert!(user.speed_for_turn_order() < target.speed_for_turn_order());
    (user, target)
}

fn target_slower() -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (
        mon(TREECKO, &[MoveId::SUPERPOWER]),
        mon(MUDKIP, &[MoveId::POUND]),
    );
    assert!(user.speed_for_turn_order() > target.speed_for_turn_order());
    (user, target)
}

fn speed_tied() -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (
        mon(TREECKO, &[MoveId::SUPERPOWER]),
        mon(TREECKO, &[MoveId::POUND]),
    );
    assert_eq!(user.speed_for_turn_order(), target.speed_for_turn_order());
    (user, target)
}

/// Scores slot 0 under `AI_CheckViability` after the simulated-damage
/// initialisation draws, feeding `tail` to the branch and requiring it to be
/// consumed exactly. Returns the score and the draws the branch alone spent.
fn viability(user: &BattlePokemon, target: &BattlePokemon, tail: &[u16]) -> (i8, usize) {
    let mut script = vec![0; INIT_DRAWS];
    script.extend_from_slice(tail);
    let mut rng = SequenceRng::new(script);
    let mut scores = MoveScores::initialize(user, &mut rng);
    assert_eq!(rng.draws(), INIT_DRAWS);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SUPERPOWER,
        user,
        target,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    (scores.values[0], rng.draws() - INIT_DRAWS)
}

fn bad_move(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SUPERPOWER,
        user,
        target,
    )
    .unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_move_carries_the_superpower_effect() {
    assert_eq!(
        Dex::new().move_data(MoveId::SUPERPOWER).unwrap().effect,
        MoveEffect::SUPERPOWER
    );
}

#[test]
fn a_chart_immune_target_scores_once_at_minus_ten_with_no_draw() {
    let user = mon(TREECKO, &[MoveId::SUPERPOWER]);
    for species in [GASTLY, SHEDINJA] {
        assert_eq!(bad_move(&user, &mon(species, &[MoveId::POUND])), MINUS_10);
    }
    assert_eq!(
        bad_move(&user, &mon(MUDKIP, &[MoveId::POUND])),
        UNCHANGED_SCORE
    );
}

#[test]
fn a_resisted_target_is_not_a_bad_move() {
    let user = mon(TREECKO, &[MoveId::SUPERPOWER]);
    for species in [GOLBAT, WINGULL] {
        assert_eq!(
            bad_move(&user, &mon(species, &[MoveId::POUND])),
            UNCHANGED_SCORE
        );
    }
}

#[test]
fn the_resisted_classes_cost_one_point_with_no_draw_on_every_speed_order() {
    let dex = Dex::new();
    let cases = [
        (TREECKO, GOLBAT, AI_EFFECTIVENESS_QUARTER),
        (TREECKO, WINGULL, AI_EFFECTIVENESS_HALF),
        (MAKUHITA, GOLBAT, AI_EFFECTIVENESS_QUARTER_WITH_STAB),
        (MAKUHITA, WINGULL, AI_EFFECTIVENESS_HALF_WITH_STAB),
    ];
    for (user_species, target_species, class) in cases {
        let user = mon(user_species, &[MoveId::SUPERPOWER]);
        let target = mon(target_species, &[MoveId::POUND]);
        assert_eq!(
            ai_type_effectiveness(&dex, MoveId::SUPERPOWER, &user, &target).unwrap(),
            Some(class)
        );
        for percent in [PERCENT_SCALE, FASTER_PENALISED_HP, 1] {
            assert_eq!(
                viability(&at_hp_percent(user.clone(), percent), &target, &[]),
                (PENALISED_SCORE, 0),
                "{user_species:?} into {target_species:?} at {percent}%"
            );
        }
    }
}

#[test]
fn an_attack_stage_below_six_costs_one_point_on_every_speed_order_and_hp() {
    for (user, target) in [target_faster(), target_slower()] {
        for percent in [PERCENT_SCALE, FASTER_PENALISED_HP, FASTER_SPARED_HP, 1] {
            let wounded = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(&with_attack_stage(wounded, ATTACK_STAGE_5), &target, &[]),
                (PENALISED_SCORE, 0),
                "stage 5 at {percent}%"
            );
        }
    }
    let (user, target) = speed_tied();
    assert_eq!(
        viability(&with_attack_stage(user, ATTACK_STAGE_5), &target, &[]),
        (PENALISED_SCORE, 0),
        "the stage test ends the script before the speed tie's draw"
    );
}

#[test]
fn attack_stage_six_and_above_falls_through_to_the_hp_rows() {
    let (user, target) = target_slower();
    for offset in [ATTACK_STAGE_6, ATTACK_STAGE_7] {
        let healthy = with_attack_stage(at_hp_percent(user.clone(), NOT_FASTER_SPARED_HP), offset);
        assert_eq!(
            viability(&healthy, &target, &[]),
            (UNCHANGED_SCORE, 0),
            "offset {offset}"
        );
        let hurt = with_attack_stage(at_hp_percent(user.clone(), NOT_FASTER_PENALISED_HP), offset);
        assert_eq!(
            viability(&hurt, &target, &[]),
            (PENALISED_SCORE, 0),
            "offset {offset}"
        );
    }
}

#[test]
fn a_faster_target_spares_the_user_below_sixty_percent() {
    let (user, target) = target_faster();
    for percent in [
        FASTER_SPARED_HP,
        NOT_FASTER_PENALISED_HP,
        NOT_FASTER_SPARED_HP,
    ] {
        assert_eq!(
            viability(&at_hp_percent(user.clone(), percent), &target, &[]),
            (UNCHANGED_SCORE, 0),
            "{percent}%"
        );
    }
    for percent in [FASTER_PENALISED_HP, 61, PERCENT_SCALE] {
        assert_eq!(
            viability(&at_hp_percent(user.clone(), percent), &target, &[]),
            (PENALISED_SCORE, 0),
            "{percent}%"
        );
    }
}

#[test]
fn a_target_that_is_not_faster_penalises_the_user_above_forty_percent() {
    let (user, target) = target_slower();
    for percent in [NOT_FASTER_SPARED_HP, 1] {
        assert_eq!(
            viability(&at_hp_percent(user.clone(), percent), &target, &[]),
            (UNCHANGED_SCORE, 0),
            "{percent}%"
        );
    }
    for percent in [
        NOT_FASTER_PENALISED_HP,
        FASTER_SPARED_HP,
        FASTER_PENALISED_HP,
        PERCENT_SCALE,
    ] {
        assert_eq!(
            viability(&at_hp_percent(user.clone(), percent), &target, &[]),
            (PENALISED_SCORE, 0),
            "{percent}%"
        );
    }
}

#[test]
fn a_speed_tie_draws_once_and_takes_the_not_faster_rows() {
    let (user, target) = speed_tied();
    for tie_break in [EVEN_DRAW, ODD_DRAW, LOW_BYTE_MAX] {
        // 50% is spared against a faster target but penalised otherwise.
        for (percent, score) in [
            (NOT_FASTER_SPARED_HP, UNCHANGED_SCORE),
            (FASTER_SPARED_HP, PENALISED_SCORE),
            (PERCENT_SCALE, PENALISED_SCORE),
        ] {
            assert_eq!(
                viability(&at_hp_percent(user.clone(), percent), &target, &[tie_break]),
                (score, 1),
                "{percent}%, tie draw {tie_break}"
            );
        }
    }
}

#[test]
#[should_panic(expected = "SequenceRng exhausted after 4 draws")]
fn a_speed_tie_runs_out_of_draws_for_its_tie_break() {
    let (user, target) = speed_tied();
    viability(&user, &target, &[]);
}

#[test]
fn setup_first_turn_leaves_superpower_alone_without_a_draw() {
    let user = mon(TREECKO, &[MoveId::SUPERPOWER]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_first_turn_setup(&Dex::new(), &mut scores, 0, MoveId::SUPERPOWER, 0, &mut rng).unwrap();
    rng.assert_exhausted();
    assert_eq!(scores.values[0], UNCHANGED_SCORE);
}

#[test]
fn every_scoring_flag_combination_admits_superpower() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    assert_eq!(
        ensure_scoreable(&dex, MoveId::SUPERPOWER, AiFlags::NONE),
        Ok(())
    );
    for mask in 1_u8..16 {
        let flags = scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::SUPERPOWER, flags),
            Ok(()),
            "mask {mask:#06b}"
        );
    }
}

#[test]
fn admitting_superpower_leaves_sonic_boom_check_bad_move_only() {
    let dex = Dex::new();
    assert_eq!(
        ensure_scoreable(
            &dex,
            MoveId::SONIC_BOOM,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY)
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::SONIC_BOOM)),
    );
    assert_eq!(
        ensure_scoreable(&dex, MoveId::SONIC_BOOM, AiFlags::CHECK_BAD_MOVE),
        Ok(())
    );
}

#[test]
fn the_chooser_picks_a_plain_hit_over_a_penalised_superpower() {
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    let player = mon(MUDKIP, &[MoveId::POUND]);
    let enemy = mon(TREECKO, &[MoveId::SUPERPOWER, MoveId::POUND]);
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0]);
    let action = choose_trainer_action(
        &Dex::new(),
        &enemy,
        &player,
        flags,
        1,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    );
    rng.assert_exhausted();
    assert_eq!(action, Ok(EnemyAction::Move(1)));
    assert_eq!(rng.draws(), INIT_DRAWS + 1);
}
