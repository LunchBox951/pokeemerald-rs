//! `AI_CBM_Tickle` (`data/battle_ai_scripts.s:571-574`), its
//! `AI_CV_DefenseDown` viability route (`:769`, `:1124-1134`) and its entry on
//! the first-turn setup list (`:2700`).
//!
//! Upstream compares raw stages (`0..=12`, neutral `6`); the crate stores the
//! signed offset, so raw `r` is offset `r - 6`.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_try_to_faint, score_viability, MoveScores, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::ensure_move_playable;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, Stats, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const MAX_HP: u32 = 100;
const UNCHANGED: i8 = 100;

/// `Random() % 256 < 50` skips the viability penalty.
const BELOW_THRESHOLD: u16 = 49;
const AT_THRESHOLD: u16 = 50;
/// `Random() % 256 < 80` skips the first-turn setup bonus.
const BELOW_SETUP: u16 = 79;
const AT_SETUP: u16 = 80;
/// Only the low byte counts.
const HIGH_BITS: u16 = 256;

const MUDKIP: SpeciesId = SpeciesId(283);
const PINSIR: SpeciesId = SpeciesId(127);
const REGIROCK: SpeciesId = SpeciesId(401);
const TORKOAL: SpeciesId = SpeciesId(321);
const GASTLY: SpeciesId = SpeciesId(92);

fn mon(species: SpeciesId, moves: Vec<MoveId>) -> BattlePokemon {
    BattlePokemon::new(&Dex::new(), species, LEVEL, Ivs::default(), 0, moves)
        .expect("test Pokemon must be dex-resident")
}

fn with_hp(pokemon: BattlePokemon, max_hp: u32, hp: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp,
        ..pokemon.stats()
    };
    pokemon.with_cached_stats(stats, hp)
}

fn staged(mut pokemon: BattlePokemon, stat: ChangedStat, offset: i8) -> BattlePokemon {
    set_stage(&mut pokemon, stat, StatStage::new(offset).unwrap());
    pokemon
}

fn user_with_hp(hp: u32) -> BattlePokemon {
    with_hp(mon(MUDKIP, vec![MoveId::TICKLE]), MAX_HP, hp)
}

fn target_with(species: SpeciesId, attack: i8, defense: i8, hp: u32) -> BattlePokemon {
    let target = with_hp(mon(species, vec![MoveId::TACKLE]), MAX_HP, hp);
    let target = staged(target, ChangedStat::Attack, attack);
    staged(target, ChangedStat::Defense, defense)
}

fn target_at(defense: i8, hp: u32) -> BattlePokemon {
    target_with(MUDKIP, 0, defense, hp)
}

/// Runs one script over slot 0 and checks the exact script draw count.
fn run_script(
    user: &BattlePokemon,
    rolls: &[u16],
    script: impl FnOnce(&mut MoveScores, &mut SequenceRng),
) -> i8 {
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(user, &mut rng);
    script(&mut scores, &mut rng);
    assert_eq!(
        rng.draws(),
        MAX_MON_MOVES + rolls.len(),
        "must draw exactly {} roll(s)",
        rolls.len()
    );
    rng.assert_exhausted();
    scores.values[0]
}

fn bad_move_score(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    run_script(user, &[], |scores, _| {
        score_bad_move(&Dex::new(), scores, 0, MoveId::TICKLE, user, target).unwrap();
    })
}

fn viability_score(user: &BattlePokemon, target: &BattlePokemon, rolls: &[u16]) -> i8 {
    run_script(user, rolls, |scores, rng| {
        score_viability(
            &Dex::new(),
            scores,
            0,
            MoveId::TICKLE,
            user,
            target,
            crate::pokemon::MOVE_NONE,
            rng,
        )
        .unwrap();
    })
}

fn viability(user_hp: u32, defense: i8, target_hp: u32, rolls: &[u16]) -> i8 {
    viability_score(
        &user_with_hp(user_hp),
        &target_at(defense, target_hp),
        rolls,
    )
}

fn setup_score(turn: u8, rolls: &[u16]) -> i8 {
    let user = user_with_hp(MAX_HP);
    run_script(&user, rolls, |scores, rng| {
        score_first_turn_setup(&Dex::new(), scores, 0, MoveId::TICKLE, turn, rng).unwrap();
    })
}

#[test]
fn a_target_with_both_stages_above_the_floor_is_not_penalized() {
    for (attack, defense) in [(0, 0), (-5, -5), (6, 6), (-5, 0), (0, -5)] {
        let target = target_with(MUDKIP, attack, defense, MAX_HP);
        assert_eq!(
            bad_move_score(&user_with_hp(MAX_HP), &target),
            UNCHANGED,
            "attack {attack}, defense {defense}"
        );
    }
}

#[test]
fn a_target_at_the_attack_floor_costs_ten() {
    for defense in [0, -5] {
        let target = target_with(MUDKIP, -6, defense, MAX_HP);
        assert_eq!(
            bad_move_score(&user_with_hp(MAX_HP), &target),
            UNCHANGED - 10,
            "defense {defense}"
        );
    }
}

#[test]
fn a_target_at_only_the_defense_floor_costs_eight() {
    for attack in [0, -5] {
        let target = target_with(MUDKIP, attack, -6, MAX_HP);
        assert_eq!(
            bad_move_score(&user_with_hp(MAX_HP), &target),
            UNCHANGED - 8,
            "attack {attack}"
        );
    }
}

#[test]
fn a_target_at_both_floors_takes_the_attack_penalty_only() {
    let target = target_with(MUDKIP, -6, -6, MAX_HP);
    assert_eq!(
        bad_move_score(&user_with_hp(MAX_HP), &target),
        UNCHANGED - 10
    );
}

#[test]
fn only_the_targets_stages_are_read_by_the_bad_move_script() {
    let user = staged(
        staged(user_with_hp(MAX_HP), ChangedStat::Attack, -6),
        ChangedStat::Defense,
        -6,
    );
    assert_eq!(bad_move_score(&user, &target_at(0, MAX_HP)), UNCHANGED);
}

#[test]
fn the_bad_move_script_checks_no_ability_for_tickle() {
    for species in [PINSIR, REGIROCK, TORKOAL, GASTLY] {
        let target = target_with(species, 0, 0, MAX_HP);
        assert_eq!(
            bad_move_score(&user_with_hp(MAX_HP), &target),
            UNCHANGED,
            "{species:?}"
        );
    }
    let pinsir = mon(PINSIR, vec![MoveId::TACKLE]);
    assert_eq!(pinsir.ability(), AbilityId::HYPER_CUTTER);
    let guarded_floor = target_with(PINSIR, 0, -6, MAX_HP);
    assert_eq!(
        bad_move_score(&user_with_hp(MAX_HP), &guarded_floor),
        UNCHANGED - 8
    );
}

#[test]
fn a_healthy_user_against_defense_above_raw_3_takes_no_roll() {
    // Raw 4 is offset -2.
    for defense in [-2, 0, 6] {
        assert_eq!(
            viability(70, defense, 71, &[]),
            UNCHANGED,
            "defense {defense}"
        );
        assert_eq!(
            viability(MAX_HP, defense, 71, &[]),
            UNCHANGED,
            "defense {defense}"
        );
    }
}

#[test]
fn a_healthy_user_against_raw_3_or_lower_defense_rolls_from_50() {
    // Raw 3 is offset -3.
    for (user_hp, defense) in [(70, -3), (MAX_HP, -3), (MAX_HP, -6)] {
        assert_eq!(
            viability(user_hp, defense, 71, &[BELOW_THRESHOLD]),
            UNCHANGED
        );
        assert_eq!(
            viability(user_hp, defense, 71, &[AT_THRESHOLD]),
            UNCHANGED - 2
        );
    }
}

#[test]
fn a_user_below_70_percent_hp_rolls_once_whatever_the_defense_stage() {
    for defense in [-6, -3, -2, 0, 6] {
        assert_eq!(
            viability(69, defense, 71, &[BELOW_THRESHOLD]),
            UNCHANGED,
            "defense {defense}"
        );
        assert_eq!(
            viability(69, defense, 71, &[AT_THRESHOLD]),
            UNCHANGED - 2,
            "defense {defense}"
        );
    }
}

#[test]
fn a_target_at_or_below_70_percent_hp_costs_two_without_a_roll() {
    assert_eq!(viability(70, -2, 70, &[]), UNCHANGED - 2);
    assert_eq!(viability(MAX_HP, 0, 69, &[]), UNCHANGED - 2);
    assert_eq!(viability(MAX_HP, 0, 1, &[]), UNCHANGED - 2);
}

#[test]
fn both_penalties_stack_to_four() {
    assert_eq!(viability(69, 0, 70, &[BELOW_THRESHOLD]), UNCHANGED - 2);
    assert_eq!(viability(69, 0, 70, &[AT_THRESHOLD]), UNCHANGED - 4);
    assert_eq!(viability(MAX_HP, -3, 70, &[BELOW_THRESHOLD]), UNCHANGED - 2);
    assert_eq!(viability(MAX_HP, -3, 70, &[AT_THRESHOLD]), UNCHANGED - 4);
}

#[test]
fn hp_percents_are_floored_before_the_comparison() {
    let target = with_hp(mon(MUDKIP, vec![MoveId::TACKLE]), 200, 141);
    let user = |hp| with_hp(mon(MUDKIP, vec![MoveId::TICKLE]), 200, hp);
    // 141/200 is 70.5 percent: healthy, and the target is at 70.
    assert_eq!(viability_score(&user(141), &target, &[]), UNCHANGED - 2);
    // 139/200 is 69.5 percent: below 70, so it rolls.
    assert_eq!(
        viability_score(&user(139), &target, &[BELOW_THRESHOLD]),
        UNCHANGED - 2
    );
    assert_eq!(
        viability_score(&user(139), &target, &[AT_THRESHOLD]),
        UNCHANGED - 4
    );
    // 142/200 is 71 percent, so the target takes no penalty.
    let healthy_target = with_hp(mon(MUDKIP, vec![MoveId::TACKLE]), 200, 142);
    assert_eq!(viability_score(&user(140), &healthy_target, &[]), UNCHANGED);
}

#[test]
fn the_viability_roll_reads_only_the_low_byte() {
    assert_eq!(
        viability(69, 0, 71, &[HIGH_BITS + BELOW_THRESHOLD]),
        UNCHANGED
    );
    assert_eq!(
        viability(69, 0, 71, &[HIGH_BITS + AT_THRESHOLD]),
        UNCHANGED - 2
    );
}

#[test]
fn only_the_targets_defense_stage_is_read_by_viability() {
    let user = user_with_hp(70);
    let target = target_with(MUDKIP, -6, 0, 71);
    assert_eq!(viability_score(&user, &target, &[]), UNCHANGED);
    let weak_user = staged(user_with_hp(70), ChangedStat::Defense, -6);
    assert_eq!(
        viability_score(&weak_user, &target_at(0, 71), &[]),
        UNCHANGED
    );
}

#[test]
fn the_first_turn_setup_roll_gives_two_from_80_upward() {
    assert_eq!(setup_score(FIRST_TURN, &[BELOW_SETUP]), UNCHANGED);
    assert_eq!(setup_score(FIRST_TURN, &[AT_SETUP]), UNCHANGED + 2);
    assert_eq!(
        setup_score(FIRST_TURN, &[HIGH_BITS + BELOW_SETUP]),
        UNCHANGED
    );
    assert_eq!(
        setup_score(FIRST_TURN, &[HIGH_BITS + AT_SETUP]),
        UNCHANGED + 2
    );
}

#[test]
fn the_first_turn_setup_script_does_nothing_after_the_first_turn() {
    assert_eq!(setup_score(FIRST_TURN + 1, &[]), UNCHANGED);
}

#[test]
fn try_to_faint_leaves_tickle_alone() {
    let user = user_with_hp(MAX_HP);
    let target = target_at(0, MAX_HP);
    let score = run_script(&user, &[], |scores, rng| {
        score_try_to_faint(&Dex::new(), scores, 0, MoveId::TICKLE, &user, &target, rng).unwrap();
    });
    assert_eq!(score, UNCHANGED);
}

#[test]
fn tickle_is_admitted_under_every_supported_flag_combination() {
    let dex = Dex::new();
    for bits in 0..16_u8 {
        let flags = AiFlags(u32::from(bits));
        assert_eq!(ensure_scoreable(&dex, MoveId::TICKLE, flags), Ok(()));
        assert_eq!(
            ensure_move_playable(&dex, MoveId::TICKLE, flags, None),
            Ok(()),
            "{flags:?}"
        );
    }
}

#[test]
fn the_chooser_spends_the_viability_roll_before_the_tie_break() {
    let enemy = with_hp(
        mon(MUDKIP, vec![MoveId::TICKLE, MoveId::TACKLE]),
        MAX_HP,
        69,
    );
    let target = target_at(0, MAX_HP);
    let choose = |roll: u16, tie_break: u16| {
        let mut rng = SequenceRng::new([0, 0, 0, 0, roll, tie_break]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            AiFlags::CHECK_VIABILITY,
            FIRST_TURN,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        action
    };
    assert_eq!(choose(AT_THRESHOLD, 0), EnemyAction::Move(1));
    assert_eq!(choose(AT_THRESHOLD, 1), EnemyAction::Move(1));
    assert_eq!(choose(BELOW_THRESHOLD, 0), EnemyAction::Move(0));
    assert_eq!(choose(BELOW_THRESHOLD, 1), EnemyAction::Move(1));
}

#[test]
fn a_healthy_user_against_a_neutral_target_takes_no_viability_draw() {
    let enemy = with_hp(
        mon(MUDKIP, vec![MoveId::TICKLE, MoveId::TACKLE]),
        MAX_HP,
        100,
    );
    let target = target_at(-2, MAX_HP);
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0]);
    let action = choose_trainer_action(
        &Dex::new(),
        &enemy,
        &target,
        AiFlags::CHECK_VIABILITY,
        FIRST_TURN,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(action, EnemyAction::Move(0));
}

#[test]
fn the_chooser_runs_bad_move_viability_and_setup_in_order() {
    // Target at both floors and 70 percent HP, user below 70 percent:
    // 100 - 10 (bad move), - 2 (roll 50), - 2 (target HP), + 2 (setup roll 80).
    let enemy = with_hp(mon(MUDKIP, vec![MoveId::TICKLE]), MAX_HP, 69);
    let target = target_with(MUDKIP, -6, -6, 70);
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    let mut rng = SequenceRng::new([0, 0, 0, 0, AT_THRESHOLD, AT_SETUP, 0]);
    let action = choose_trainer_action(
        &Dex::new(),
        &enemy,
        &target,
        flags,
        FIRST_TURN,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(action, EnemyAction::Move(0));
}

/// First-turn chooser under all four scripts; `rolls` follow the four
/// simulated-damage draws, script by script and slot by slot, tie-break last.
fn choose_with_all_scripts(
    enemy: &BattlePokemon,
    target: &BattlePokemon,
    rolls: &[u16],
) -> EnemyAction {
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let action = choose_trainer_action(
        &Dex::new(),
        enemy,
        target,
        flags,
        FIRST_TURN,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    action
}

#[test]
fn the_chooser_runs_viability_before_first_turn_setup() {
    let enemy = with_hp(
        mon(MUDKIP, vec![MoveId::TICKLE, MoveId::TACKLE]),
        MAX_HP,
        69,
    );
    let target = target_at(0, MAX_HP);
    // Tickle 100 - 2 + 2 ties Tackle at 100. With setup first, the rolls swap
    // roles, Tickle drops to 98 and Tackle wins.
    assert_eq!(
        choose_with_all_scripts(&enemy, &target, &[AT_THRESHOLD, AT_SETUP, 0]),
        EnemyAction::Move(0)
    );
}

#[test]
fn the_chooser_scores_a_capped_tickle_to_88() {
    // Leer shares Tickle's viability route and setup entry.
    let enemy = with_hp(mon(MUDKIP, vec![MoveId::TICKLE, MoveId::LEER]), MAX_HP, 69);
    // Both floors: each is 100 - 10 - 2 (target HP), and only Tickle takes the
    // viability roll of 50 (-2) and the setup roll of 80 (+2); Leer rolls 0 for
    // both. Each tie-break draw reaching its own slot proves an 88/88 tie.
    let both_floors = target_with(MUDKIP, -6, -6, 70);
    for tie_break in [0, 1] {
        assert_eq!(
            choose_with_all_scripts(
                &enemy,
                &both_floors,
                &[AT_THRESHOLD, 0, AT_SETUP, 0, tie_break]
            ),
            EnemyAction::Move(usize::from(tie_break))
        );
    }
    // Attack floor only: Leer is not penalized and, on a viability roll of 50,
    // scores 96. Without Tickle's bad-move penalty Tickle would score 98.
    let attack_floor = target_with(MUDKIP, -6, 0, 70);
    assert_eq!(
        choose_with_all_scripts(
            &enemy,
            &attack_floor,
            &[AT_THRESHOLD, AT_THRESHOLD, AT_SETUP, 0, 0]
        ),
        EnemyAction::Move(1)
    );
}

#[test]
fn hp_aware_scripts_stay_unsupported_for_tickle() {
    let enemy = mon(MUDKIP, vec![MoveId::TICKLE]);
    let target = target_at(0, MAX_HP);
    let mut rng = SequenceRng::new([0; 8]);
    assert_eq!(
        choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            AiFlags::HP_AWARE,
            FIRST_TURN,
            crate::pokemon::MOVE_NONE,
            &mut rng
        ),
        Err(BattleError::UnsupportedAiFlags(AiFlags::HP_AWARE))
    );
    assert_eq!(rng.draws(), 0);
}
