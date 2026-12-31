//! `AI_CV_EvasionUp` (`data/battle_ai_scripts.s:665`, `:694`, `:1037`-`:1073`)
//! scoring, and Double Team's `AI_SetupFirstTurn` roll (`:2638`-`:2647`,
//! listed at `:2656`).
//!
//! Upstream compares raw stages (`0..=12`, neutral `6`); the crate stores the
//! signed offset, so raw `r` is offset `r - 6`. Rooted and cursed have no
//! crate state, so the two rolls behind them (`:1056`-`:1059`, `:1060`-`:1063`)
//! can never fire and are not tested.

use super::{choose_trainer_action, ensure_scoreable, score_viability, MoveScores, FIRST_TURN};
use super::{current_hp_percent, score_bad_move, score_first_turn_setup, ScoreableEffect};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::BattlerSide;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, Stats, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use crate::status1::Status1;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const MAX_HP: u32 = 100;
const UNCHANGED: i8 = 100;

const RAW_6: i8 = 0;
const RAW_8: i8 = 2;
const RAW_9: i8 = 3;
const RAW_12: i8 = 6;
const RAW_5: i8 = -1;
const RAW_0: i8 = -6;

/// `if_random_less_than 100` skips the +3 below 100.
const BELOW_100: u16 = 99;
const AT_100: u16 = 100;
/// `if_random_less_than 128` skips the -1 below 128.
const BELOW_128: u16 = 127;
const AT_128: u16 = 128;
/// `if_random_less_than 80` jumps past the poison roll below 80.
const BELOW_80: u16 = 79;
const AT_80: u16 = 80;
const BELOW_50: u16 = 49;
const AT_50: u16 = 50;
/// The seeding and tail rolls compare with 70.
const BELOW_70: u16 = 69;
const AT_70: u16 = 70;
/// Only the low byte counts.
const HIGH_BITS: u16 = 256;
const MAX_LOW_BYTE: u16 = 255;
const SETUP_BONUS: i8 = 2;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

const MUDKIP: SpeciesId = SpeciesId(283);

fn mon(moves: Vec<MoveId>) -> BattlePokemon {
    BattlePokemon::new(&Dex::new(), MUDKIP, LEVEL, Ivs::default(), 0, moves)
        .expect("test Pokemon must be dex-resident")
}

fn with_hp(pokemon: BattlePokemon, max_hp: u32, hp: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp,
        ..pokemon.stats()
    };
    pokemon.with_cached_stats(stats, hp)
}

fn staged(mut pokemon: BattlePokemon, offset: i8) -> BattlePokemon {
    set_stage(
        &mut pokemon,
        ChangedStat::Evasion,
        StatStage::new(offset).unwrap(),
    );
    pokemon
}

fn user_at(hp: u32, evasion_offset: i8) -> BattlePokemon {
    staged(
        with_hp(mon(vec![MoveId::DOUBLE_TEAM]), MAX_HP, hp),
        evasion_offset,
    )
}

fn target_at(hp: u32) -> BattlePokemon {
    with_hp(mon(vec![MoveId::TACKLE]), MAX_HP, hp)
}

fn badly_poisoned(mut pokemon: BattlePokemon, counter: u8) -> BattlePokemon {
    pokemon.set_status1(Status1::BadPoisoned { counter });
    pokemon
}

fn seeded(mut pokemon: BattlePokemon) -> BattlePokemon {
    pokemon.volatiles_mut().set_seeded_by(BattlerSide::Player);
    pokemon
}

fn score_move(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon, rolls: &[u16]) -> i8 {
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        move_id,
        user,
        target,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(
        rng.draws(),
        MAX_MON_MOVES + rolls.len(),
        "must draw exactly {} roll(s)",
        rolls.len()
    );
    rng.assert_exhausted();
    scores.values[0]
}

fn score(user: &BattlePokemon, target: &BattlePokemon, rolls: &[u16]) -> i8 {
    score_move(MoveId::DOUBLE_TEAM, user, target, rolls)
}

#[test]
fn a_user_below_90_percent_at_default_evasion_takes_no_roll() {
    for user_hp in [89, 71] {
        assert_eq!(
            score(&user_at(user_hp, RAW_6), &target_at(MAX_HP), &[]),
            UNCHANGED,
            "{user_hp}"
        );
    }
}

#[test]
fn a_user_at_90_percent_or_more_rolls_from_100_for_three_points() {
    for user_hp in [90, MAX_HP] {
        let user = user_at(user_hp, RAW_6);
        let target = target_at(MAX_HP);
        assert_eq!(score(&user, &target, &[BELOW_100]), UNCHANGED, "{user_hp}");
        assert_eq!(score(&user, &target, &[AT_100]), UNCHANGED + 3, "{user_hp}");
    }
}

#[test]
fn a_user_at_raw_evasion_9_or_higher_rolls_from_128_for_minus_one() {
    for offset in [RAW_9, RAW_12] {
        let user = user_at(89, offset);
        let target = target_at(MAX_HP);
        assert_eq!(score(&user, &target, &[BELOW_128]), UNCHANGED, "{offset}");
        assert_eq!(score(&user, &target, &[AT_128]), UNCHANGED - 1, "{offset}");
    }
}

#[test]
fn a_user_at_raw_evasion_8_or_lower_takes_no_evasion_roll() {
    for offset in [RAW_8, RAW_6, RAW_5, RAW_0] {
        assert_eq!(
            score(&user_at(89, offset), &target_at(MAX_HP), &[]),
            UNCHANGED,
            "{offset}"
        );
    }
}

#[test]
fn the_evasion_roll_reads_the_users_stage_not_the_targets() {
    let target = staged(target_at(MAX_HP), RAW_12);
    assert_eq!(score(&user_at(89, RAW_6), &target, &[]), UNCHANGED);
}

#[test]
fn a_badly_poisoned_target_against_a_user_above_50_percent_rolls_once_from_50() {
    for counter in [0, 5] {
        let target = badly_poisoned(target_at(MAX_HP), counter);
        let user = user_at(51, RAW_6);
        assert_eq!(score(&user, &target, &[BELOW_50]), UNCHANGED, "{counter}");
        assert_eq!(score(&user, &target, &[AT_50]), UNCHANGED + 3, "{counter}");
    }
}

#[test]
fn a_badly_poisoned_target_against_a_user_at_50_percent_or_less_rolls_from_80_first() {
    let target = badly_poisoned(target_at(MAX_HP), 0);
    for user_hp in [50, 1] {
        let user = user_at(user_hp, RAW_6);
        assert_eq!(score(&user, &target, &[BELOW_80]), UNCHANGED, "{user_hp}");
        assert_eq!(
            score(&user, &target, &[AT_80, BELOW_50]),
            UNCHANGED,
            "{user_hp}"
        );
        assert_eq!(
            score(&user, &target, &[AT_80, AT_50]),
            UNCHANGED + 3,
            "{user_hp}"
        );
    }
}

#[test]
fn ordinary_poison_and_other_statuses_take_no_roll() {
    for status in [
        Status1::Poisoned,
        Status1::Burned,
        Status1::Paralysed,
        Status1::Frozen,
    ] {
        let mut target = target_at(MAX_HP);
        target.set_status1(status);
        assert_eq!(
            score(&user_at(89, RAW_6), &target, &[]),
            UNCHANGED,
            "{status:?}"
        );
    }
}

#[test]
fn a_seeded_target_rolls_from_70_for_three_points() {
    let target = seeded(target_at(MAX_HP));
    let user = user_at(89, RAW_6);
    assert_eq!(score(&user, &target, &[BELOW_70]), UNCHANGED);
    assert_eq!(score(&user, &target, &[AT_70]), UNCHANGED + 3);
}

#[test]
fn only_the_targets_poison_and_seeding_are_read() {
    let user = badly_poisoned(seeded(user_at(89, RAW_6)), 0);
    assert_eq!(score(&user, &target_at(MAX_HP), &[]), UNCHANGED);
}

#[test]
fn the_head_rolls_precede_the_poison_and_seeding_rolls_in_script_order() {
    let user = user_at(MAX_HP, RAW_9);
    let target = seeded(badly_poisoned(target_at(MAX_HP), 0));
    assert_eq!(
        score(&user, &target, &[AT_100, AT_128, AT_50, AT_70]),
        UNCHANGED + 3 - 1 + 3 + 3
    );
    assert_eq!(
        score(&user, &target, &[BELOW_100, AT_128, AT_50, AT_70]),
        UNCHANGED - 1 + 3 + 3
    );
    assert_eq!(
        score(&user, &target, &[AT_100, BELOW_128, AT_50, AT_70]),
        UNCHANGED + 3 + 3 + 3
    );
    assert_eq!(
        score(&user, &target, &[AT_100, AT_128, BELOW_50, AT_70]),
        UNCHANGED + 3 - 1 + 3
    );
    assert_eq!(
        score(&user, &target, &[AT_100, AT_128, AT_50, BELOW_70]),
        UNCHANGED + 3 - 1 + 3
    );
    assert_eq!(
        score(&user, &target, &[BELOW_100, BELOW_128, BELOW_50, BELOW_70]),
        UNCHANGED
    );
}

#[test]
fn the_tail_rolls_from_70_for_minus_two_when_the_users_evasion_is_off_default() {
    for offset in [RAW_0, RAW_5, 1, RAW_8] {
        let user = user_at(70, offset);
        let target = target_at(MAX_HP);
        assert_eq!(score(&user, &target, &[BELOW_70]), UNCHANGED, "{offset}");
        assert_eq!(score(&user, &target, &[AT_70]), UNCHANGED - 2, "{offset}");
    }
}

#[test]
fn the_tail_follows_the_evasion_roll_at_raw_stage_9_or_higher() {
    let user = user_at(70, RAW_9);
    let target = target_at(MAX_HP);
    assert_eq!(score(&user, &target, &[BELOW_128, BELOW_70]), UNCHANGED);
    assert_eq!(score(&user, &target, &[BELOW_128, AT_70]), UNCHANGED - 2);
    assert_eq!(score(&user, &target, &[AT_128, BELOW_70]), UNCHANGED - 1);
    assert_eq!(score(&user, &target, &[AT_128, AT_70]), UNCHANGED - 3);
}

#[test]
fn the_tail_is_skipped_for_a_user_above_70_percent_or_a_default_evasion_stage() {
    assert_eq!(
        score(&user_at(71, RAW_5), &target_at(MAX_HP), &[]),
        UNCHANGED
    );
    assert_eq!(
        score(&user_at(70, RAW_6), &target_at(MAX_HP), &[]),
        UNCHANGED
    );
}

#[test]
fn the_tail_reads_the_users_evasion_not_the_targets() {
    let target = staged(target_at(MAX_HP), RAW_5);
    assert_eq!(score(&user_at(70, RAW_6), &target, &[]), UNCHANGED);
}

#[test]
fn the_tail_scores_minus_two_outright_below_40_percent_hp_on_either_side() {
    assert_eq!(
        score(&user_at(39, RAW_5), &target_at(MAX_HP), &[]),
        UNCHANGED - 2
    );
    assert_eq!(
        score(&user_at(40, RAW_5), &target_at(MAX_HP), &[BELOW_70]),
        UNCHANGED
    );
    assert_eq!(
        score(&user_at(40, RAW_5), &target_at(MAX_HP), &[AT_70]),
        UNCHANGED - 2
    );
    let user = user_at(70, RAW_5);
    assert_eq!(score(&user, &target_at(39), &[]), UNCHANGED - 2);
    assert_eq!(score(&user, &target_at(40), &[BELOW_70]), UNCHANGED);
    assert_eq!(score(&user, &target_at(40), &[AT_70]), UNCHANGED - 2);
}

#[test]
fn every_roll_and_the_tail_stack_to_a_literal_score() {
    let user = user_at(39, RAW_9);
    let target = seeded(badly_poisoned(target_at(39), 0));
    assert_eq!(
        score(&user, &target, &[AT_128, AT_80, AT_50, AT_70]),
        UNCHANGED - 1 + 3 + 3 - 2
    );
    assert_eq!(
        score(&user, &target, &[BELOW_128, BELOW_80, BELOW_70]),
        UNCHANGED - 2
    );
    let user = user_at(40, RAW_9);
    let target = seeded(badly_poisoned(target_at(40), 0));
    assert_eq!(
        score(&user, &target, &[AT_128, AT_80, AT_50, AT_70, AT_70]),
        UNCHANGED - 1 + 3 + 3 - 2
    );
    assert_eq!(
        score(&user, &target, &[BELOW_128, BELOW_80, BELOW_70, BELOW_70]),
        UNCHANGED
    );
}

#[test]
fn hp_percents_are_floored_before_the_comparison() {
    let target = with_hp(mon(vec![MoveId::TACKLE]), 200, 200);
    let user = with_hp(mon(vec![MoveId::DOUBLE_TEAM]), 200, 179);
    assert_eq!(current_hp_percent(&user), 89);
    assert_eq!(score(&user, &target, &[]), UNCHANGED);

    let healthy = with_hp(mon(vec![MoveId::DOUBLE_TEAM]), 200, 180);
    assert_eq!(current_hp_percent(&healthy), 90);
    assert_eq!(score(&healthy, &target, &[AT_100]), UNCHANGED + 3);
}

#[test]
fn every_roll_reads_only_the_low_byte() {
    let user = user_at(MAX_HP, RAW_9);
    let target = seeded(badly_poisoned(target_at(MAX_HP), 0));
    assert_eq!(
        score(
            &user,
            &target,
            &[
                HIGH_BITS + BELOW_100,
                HIGH_BITS + BELOW_128,
                HIGH_BITS + BELOW_50,
                HIGH_BITS + BELOW_70
            ]
        ),
        UNCHANGED
    );
    assert_eq!(
        score(
            &user,
            &target,
            &[
                HIGH_BITS + AT_100,
                HIGH_BITS + AT_128,
                HIGH_BITS + AT_50,
                HIGH_BITS + AT_70
            ]
        ),
        UNCHANGED + 3 - 1 + 3 + 3
    );
}

#[test]
fn check_viability_and_first_turn_setup_admit_double_team_but_not_minimize() {
    let dex = Dex::new();
    let viability = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    for flags in [viability, AiFlags::CHECK_VIABILITY] {
        assert_eq!(ensure_scoreable(&dex, MoveId::DOUBLE_TEAM, flags), Ok(()));
    }
    for setup in [
        AiFlags::SETUP_FIRST_TURN,
        AiFlags::CHECK_VIABILITY.union(AiFlags::SETUP_FIRST_TURN),
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::DOUBLE_TEAM, setup),
            Ok(()),
            "{setup:?}"
        );
    }
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    for mask in 0_u8..16 {
        let flags = scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::DOUBLE_TEAM, flags),
            Ok(()),
            "mask {mask:#06b}"
        );
    }
    let move_id = MoveId::MINIMIZE;
    assert_eq!(
        ensure_scoreable(&dex, move_id, viability),
        Err(BattleError::UnscoreableMoveEffect(move_id)),
        "{move_id:?}"
    );
}

/// No shipped move carries the two-stage raise, so its setup roll stays
/// unported.
#[test]
fn the_two_stage_evasion_raise_row_shares_the_viability_admission_only() {
    let flags = AiFlags::CHECK_VIABILITY;
    for (effect, admits_setup) in [
        (MoveEffect::EVASION_UP, true),
        (MoveEffect::EVASION_UP_2, false),
    ] {
        let scoreable = ScoreableEffect::from_raw(effect).unwrap();
        assert!(scoreable.supported_by(flags), "{effect:?}");
        assert_eq!(
            scoreable.supported_by(flags.union(AiFlags::SETUP_FIRST_TURN)),
            admits_setup,
            "{effect:?}"
        );
    }
    assert!(!ScoreableEffect::from_raw(MoveEffect::MINIMIZE)
        .unwrap()
        .supported_by(flags));
}

#[test]
fn the_chooser_spends_the_roll_before_the_tie_break() {
    let enemy = with_hp(
        mon(vec![MoveId::DOUBLE_TEAM, MoveId::TACKLE]),
        MAX_HP,
        MAX_HP,
    );
    let target = target_at(MAX_HP);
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
    // The bonus makes Double Team the unique best move, whatever the tie-break.
    assert_eq!(choose(AT_100, 0), EnemyAction::Move(0));
    assert_eq!(choose(AT_100, 1), EnemyAction::Move(0));
    // Without it the two moves tie and the tie-break picks.
    assert_eq!(choose(BELOW_100, 0), EnemyAction::Move(0));
    assert_eq!(choose(BELOW_100, 1), EnemyAction::Move(1));
}

/// Runs only the setup script after the initialisation draws, asserting it
/// drew exactly `rolls` and no more.
fn setup_score(turn_counter: u8, rolls: &[u16]) -> i8 {
    let user = mon(vec![MoveId::DOUBLE_TEAM]);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_first_turn_setup(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::DOUBLE_TEAM,
        turn_counter,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + rolls.len());
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn turn_zero_spends_one_setup_draw_and_adds_two_from_a_low_byte_of_80() {
    for roll in [0, BELOW_80, HIGH_BITS, HIGH_BITS + BELOW_80] {
        assert_eq!(setup_score(FIRST_TURN, &[roll]), UNCHANGED, "{roll}");
    }
    for roll in [AT_80, MAX_LOW_BYTE, HIGH_BITS + AT_80] {
        assert_eq!(
            setup_score(FIRST_TURN, &[roll]),
            UNCHANGED + SETUP_BONUS,
            "{roll}"
        );
    }
}

#[test]
fn later_turns_take_no_setup_draw() {
    for turn in [SECOND_TURN, 2, 100, LATE_TURN] {
        assert_eq!(setup_score(turn, &[]), UNCHANGED, "{turn}");
    }
}

/// `AI_CBM_EvasionUp` takes 10 from a user already at the highest evasion
/// stage; the setup roll still accumulates on top of it.
#[test]
fn the_setup_bonus_accumulates_on_the_bad_move_score() {
    let dex = Dex::new();
    let target = target_at(MAX_HP);
    for (offset, roll, expected) in [
        (RAW_6, BELOW_80, UNCHANGED),
        (RAW_6, AT_80, UNCHANGED + SETUP_BONUS),
        (RAW_12, BELOW_80, UNCHANGED - 10),
        (RAW_12, AT_80, UNCHANGED - 10 + SETUP_BONUS),
    ] {
        let user = user_at(MAX_HP, offset);
        let mut rng = SequenceRng::new([0, 0, 0, 0, roll]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_bad_move(&dex, &mut scores, 0, MoveId::DOUBLE_TEAM, &user, &target).unwrap();
        score_first_turn_setup(
            &dex,
            &mut scores,
            0,
            MoveId::DOUBLE_TEAM,
            FIRST_TURN,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], expected, "{offset} {roll}");
    }
}

/// Chooses between Double Team and Tackle for a full-HP user, asserting the
/// draws are exactly the four initialisation draws followed by `script`.
fn choose_with_tackle(flags: AiFlags, turn: u8, script: &[u16]) -> EnemyAction {
    let enemy = with_hp(
        mon(vec![MoveId::DOUBLE_TEAM, MoveId::TACKLE]),
        MAX_HP,
        MAX_HP,
    );
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(script.iter().copied()));
    let action = choose_trainer_action(
        &Dex::new(),
        &enemy,
        &target_at(MAX_HP),
        flags,
        turn,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + script.len());
    rng.assert_exhausted();
    action
}

#[test]
fn the_setup_bonus_decides_the_chosen_move_on_turn_zero_only() {
    let flags = AiFlags::SETUP_FIRST_TURN;
    // Setup roll, then the tie-break draw.
    assert_eq!(
        choose_with_tackle(flags, FIRST_TURN, &[BELOW_80, 0]),
        EnemyAction::Move(0)
    );
    assert_eq!(
        choose_with_tackle(flags, FIRST_TURN, &[BELOW_80, 1]),
        EnemyAction::Move(1)
    );
    // At 102 Double Team is the sole highest score.
    assert_eq!(
        choose_with_tackle(flags, FIRST_TURN, &[AT_80, 1]),
        EnemyAction::Move(0)
    );
    // Later turns leave only the tie-break.
    assert_eq!(
        choose_with_tackle(flags, SECOND_TURN, &[0]),
        EnemyAction::Move(0)
    );
    assert_eq!(
        choose_with_tackle(flags, SECOND_TURN, &[1]),
        EnemyAction::Move(1)
    );
}

#[test]
fn the_viability_roll_precedes_the_setup_roll() {
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    // Viability declines and setup accepts: 102 against 100.
    assert_eq!(
        choose_with_tackle(flags, FIRST_TURN, &[BELOW_100, AT_80, 1]),
        EnemyAction::Move(0)
    );
    // Both decline: the moves tie.
    assert_eq!(
        choose_with_tackle(flags, FIRST_TURN, &[BELOW_100, BELOW_80, 1]),
        EnemyAction::Move(1)
    );
}
