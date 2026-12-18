//! `AI_CV_AccuracyDown` (`data/battle_ai_scripts.s:672`, `:700`, `:1198`-`:1233`)
//! scoring.
//!
//! Upstream compares raw stages (`0..=12`, neutral `6`); the crate stores the
//! signed offset, so raw `r` is offset `r - 6`. Rooted and cursed have no
//! crate state, so the two rolls behind them (`:1216`-`:1219`, `:1220`-`:1223`)
//! can never fire and are not tested.

use super::{choose_trainer_action, ensure_scoreable, score_viability, MoveScores, FIRST_TURN};
use super::{current_hp_percent, ScoreableEffect};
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

const RAW_4: i8 = -2;
const RAW_5: i8 = -1;
const RAW_6: i8 = 0;
const RAW_0: i8 = -6;
const RAW_12: i8 = 6;

/// `if_random_less_than 100` skips the -1 below 100.
const BELOW_100: u16 = 99;
const AT_100: u16 = 100;
/// `if_random_less_than 80` skips the -2 below 80.
const BELOW_80: u16 = 79;
const AT_80: u16 = 80;
/// Every other roll compares with 70.
const BELOW_70: u16 = 69;
const AT_70: u16 = 70;
/// Only the low byte counts.
const HIGH_BITS: u16 = 256;

const ACCURACY_DROPS: [MoveId; 4] = [
    MoveId::SAND_ATTACK,
    MoveId::SMOKESCREEN,
    MoveId::KINESIS,
    MoveId::FLASH,
];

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
        ChangedStat::Accuracy,
        StatStage::new(offset).unwrap(),
    );
    pokemon
}

fn user_at(hp: u32, accuracy_offset: i8) -> BattlePokemon {
    staged(
        with_hp(mon(vec![MoveId::SAND_ATTACK]), MAX_HP, hp),
        accuracy_offset,
    )
}

fn target_at(hp: u32, accuracy_offset: i8) -> BattlePokemon {
    staged(
        with_hp(mon(vec![MoveId::TACKLE]), MAX_HP, hp),
        accuracy_offset,
    )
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
    score_viability(&Dex::new(), &mut scores, 0, move_id, user, target, &mut rng).unwrap();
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
    score_move(MoveId::SAND_ATTACK, user, target, rolls)
}

#[test]
fn a_healthy_matchup_at_neutral_stages_takes_no_roll() {
    for move_id in ACCURACY_DROPS {
        assert_eq!(
            score_move(
                move_id,
                &user_at(MAX_HP, RAW_6),
                &target_at(MAX_HP, RAW_6),
                &[]
            ),
            UNCHANGED,
            "{move_id:?}"
        );
    }
}

#[test]
fn a_user_below_70_percent_hp_rolls_from_100_whatever_the_target_hp() {
    for target_hp in [MAX_HP, 71, 70, 1] {
        let target = target_at(target_hp, RAW_6);
        let user = user_at(69, RAW_6);
        assert_eq!(
            score(&user, &target, &[BELOW_100]),
            UNCHANGED,
            "{target_hp}"
        );
        assert_eq!(
            score(&user, &target, &[AT_100]),
            UNCHANGED - 1,
            "{target_hp}"
        );
    }
}

#[test]
fn a_target_at_or_below_70_percent_hp_rolls_from_100_whatever_the_user_hp() {
    for target_hp in [70, 69, 1] {
        let target = target_at(target_hp, RAW_6);
        let user = user_at(MAX_HP, RAW_6);
        assert_eq!(
            score(&user, &target, &[BELOW_100]),
            UNCHANGED,
            "{target_hp}"
        );
        assert_eq!(
            score(&user, &target, &[AT_100]),
            UNCHANGED - 1,
            "{target_hp}"
        );
    }
}

#[test]
fn a_user_at_70_percent_against_a_target_above_70_percent_takes_no_first_roll() {
    assert_eq!(
        score(&user_at(70, RAW_6), &target_at(71, RAW_6), &[]),
        UNCHANGED
    );
    assert_eq!(
        score(&user_at(MAX_HP, RAW_6), &target_at(71, RAW_6), &[]),
        UNCHANGED
    );
}

#[test]
fn a_user_at_raw_accuracy_4_or_lower_rolls_from_80() {
    for offset in [RAW_4, RAW_0] {
        let user = user_at(MAX_HP, offset);
        let target = target_at(MAX_HP, RAW_6);
        assert_eq!(score(&user, &target, &[BELOW_80]), UNCHANGED, "{offset}");
        assert_eq!(score(&user, &target, &[AT_80]), UNCHANGED - 2, "{offset}");
    }
}

#[test]
fn a_user_at_raw_accuracy_5_or_higher_takes_no_accuracy_roll() {
    for offset in [RAW_5, RAW_6, RAW_12] {
        assert_eq!(
            score(&user_at(MAX_HP, offset), &target_at(MAX_HP, RAW_6), &[]),
            UNCHANGED,
            "{offset}"
        );
    }
}

#[test]
fn the_accuracy_roll_reads_the_users_stage_and_the_tail_reads_the_targets() {
    assert_eq!(
        score(&user_at(MAX_HP, RAW_6), &target_at(MAX_HP, RAW_0), &[]),
        UNCHANGED
    );
    assert_eq!(
        score(&user_at(70, RAW_5), &target_at(71, RAW_6), &[]),
        UNCHANGED
    );
}

#[test]
fn a_badly_poisoned_target_rolls_from_70_for_two_points_whatever_its_counter() {
    for counter in [0, 5] {
        let target = badly_poisoned(target_at(MAX_HP, RAW_6), counter);
        let user = user_at(MAX_HP, RAW_6);
        assert_eq!(score(&user, &target, &[BELOW_70]), UNCHANGED, "{counter}");
        assert_eq!(score(&user, &target, &[AT_70]), UNCHANGED + 2, "{counter}");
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
        let mut target = target_at(MAX_HP, RAW_6);
        target.set_status1(status);
        assert_eq!(
            score(&user_at(MAX_HP, RAW_6), &target, &[]),
            UNCHANGED,
            "{status:?}"
        );
    }
}

#[test]
fn a_seeded_target_rolls_from_70_for_two_points() {
    let target = seeded(target_at(MAX_HP, RAW_6));
    let user = user_at(MAX_HP, RAW_6);
    assert_eq!(score(&user, &target, &[BELOW_70]), UNCHANGED);
    assert_eq!(score(&user, &target, &[AT_70]), UNCHANGED + 2);
}

#[test]
fn only_the_targets_poison_and_seeding_are_read() {
    let user = badly_poisoned(seeded(user_at(MAX_HP, RAW_6)), 0);
    assert_eq!(score(&user, &target_at(MAX_HP, RAW_6), &[]), UNCHANGED);
}

#[test]
fn poison_and_seeding_bonuses_stack_in_script_order() {
    let user = user_at(MAX_HP, RAW_6);
    let target = seeded(badly_poisoned(target_at(MAX_HP, RAW_6), 0));
    assert_eq!(score(&user, &target, &[AT_70, AT_70]), 104);
    assert_eq!(score(&user, &target, &[AT_70, BELOW_70]), 102);
    assert_eq!(score(&user, &target, &[BELOW_70, AT_70]), 102);
    assert_eq!(score(&user, &target, &[BELOW_70, BELOW_70]), 100);
}

#[test]
fn every_head_roll_precedes_the_poison_and_seeding_rolls() {
    let user = user_at(69, RAW_4);
    let target = seeded(badly_poisoned(target_at(MAX_HP, RAW_6), 0));
    assert_eq!(score(&user, &target, &[AT_100, AT_80, AT_70, AT_70]), 101);
    assert_eq!(
        score(&user, &target, &[AT_100, BELOW_80, BELOW_70, BELOW_70]),
        99
    );
    assert_eq!(
        score(&user, &target, &[BELOW_100, AT_80, BELOW_70, BELOW_70]),
        98
    );
    assert_eq!(
        score(&user, &target, &[BELOW_100, BELOW_80, AT_70, BELOW_70]),
        102
    );
    assert_eq!(
        score(&user, &target, &[BELOW_100, BELOW_80, BELOW_70, AT_70]),
        102
    );
    assert_eq!(
        score(&user, &target, &[BELOW_100, BELOW_80, BELOW_70, BELOW_70]),
        100
    );
}

#[test]
fn the_tail_rolls_from_70_for_minus_two_when_the_target_accuracy_is_off_default() {
    for offset in [RAW_0, RAW_5, 1, RAW_12] {
        let target = target_at(MAX_HP, offset);
        let user = user_at(70, RAW_6);
        assert_eq!(score(&user, &target, &[BELOW_70]), UNCHANGED, "{offset}");
        assert_eq!(score(&user, &target, &[AT_70]), UNCHANGED - 2, "{offset}");
    }
}

#[test]
fn the_tail_is_skipped_for_a_user_above_70_percent_or_a_default_target_stage() {
    assert_eq!(
        score(&user_at(71, RAW_6), &target_at(MAX_HP, RAW_0), &[]),
        UNCHANGED
    );
    assert_eq!(
        score(&user_at(MAX_HP, RAW_6), &target_at(MAX_HP, RAW_12), &[]),
        UNCHANGED
    );
    assert_eq!(
        score(&user_at(70, RAW_6), &target_at(MAX_HP, RAW_6), &[]),
        UNCHANGED
    );
}

#[test]
fn the_tail_scores_minus_two_outright_below_40_percent_hp_on_either_side() {
    let off_default = target_at(MAX_HP, RAW_5);
    assert_eq!(
        score(&user_at(39, RAW_6), &off_default, &[BELOW_100]),
        UNCHANGED - 2
    );
    assert_eq!(
        score(&user_at(39, RAW_6), &off_default, &[AT_100]),
        UNCHANGED - 3
    );
    assert_eq!(
        score(&user_at(40, RAW_6), &off_default, &[BELOW_100, BELOW_70]),
        UNCHANGED
    );
    assert_eq!(
        score(&user_at(40, RAW_6), &off_default, &[BELOW_100, AT_70]),
        UNCHANGED - 2
    );
    let user = user_at(70, RAW_6);
    assert_eq!(
        score(&user, &target_at(39, RAW_5), &[BELOW_100]),
        UNCHANGED - 2
    );
    assert_eq!(
        score(&user, &target_at(40, RAW_5), &[BELOW_100, BELOW_70]),
        UNCHANGED
    );
    assert_eq!(
        score(&user, &target_at(40, RAW_5), &[BELOW_100, AT_70]),
        UNCHANGED - 2
    );
}

#[test]
fn every_roll_and_the_tail_stack_to_a_literal_score() {
    let user = user_at(39, RAW_4);
    let target = seeded(badly_poisoned(target_at(39, RAW_5), 0));
    assert_eq!(score(&user, &target, &[AT_100, AT_80, AT_70, AT_70]), 99);
    assert_eq!(
        score(&user, &target, &[BELOW_100, BELOW_80, BELOW_70, BELOW_70]),
        98
    );
    let user = user_at(40, RAW_4);
    let target = seeded(badly_poisoned(target_at(40, RAW_5), 0));
    assert_eq!(
        score(&user, &target, &[AT_100, AT_80, AT_70, AT_70, AT_70]),
        99
    );
    assert_eq!(
        score(
            &user,
            &target,
            &[BELOW_100, BELOW_80, BELOW_70, BELOW_70, BELOW_70]
        ),
        100
    );
}

#[test]
fn hp_percents_are_floored_before_the_comparison() {
    let target = with_hp(mon(vec![MoveId::TACKLE]), 200, 141);
    let user = with_hp(mon(vec![MoveId::SAND_ATTACK]), 200, 141);
    assert_eq!(current_hp_percent(&user), 70);
    assert_eq!(score(&user, &target, &[BELOW_100]), UNCHANGED);

    let weak = with_hp(mon(vec![MoveId::SAND_ATTACK]), 200, 139);
    assert_eq!(current_hp_percent(&weak), 69);
    assert_eq!(score(&weak, &target, &[AT_100]), UNCHANGED - 1);
}

#[test]
fn every_roll_reads_only_the_low_byte() {
    let user = user_at(69, RAW_4);
    let target = seeded(target_at(MAX_HP, RAW_6));
    assert_eq!(
        score(
            &user,
            &target,
            &[
                HIGH_BITS + BELOW_100,
                HIGH_BITS + BELOW_80,
                HIGH_BITS + BELOW_70
            ]
        ),
        UNCHANGED
    );
    assert_eq!(
        score(
            &user,
            &target,
            &[HIGH_BITS + AT_100, HIGH_BITS + AT_80, HIGH_BITS + AT_70]
        ),
        UNCHANGED - 1
    );
}

#[test]
fn check_viability_admits_the_accuracy_drops_and_first_turn_setup_but_not_other_labels() {
    let dex = Dex::new();
    let viability = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    for move_id in ACCURACY_DROPS {
        for flags in [viability, AiFlags::CHECK_VIABILITY] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?}"
            );
        }
        for setup in [
            AiFlags::SETUP_FIRST_TURN,
            AiFlags::CHECK_VIABILITY.union(AiFlags::SETUP_FIRST_TURN),
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, setup),
                Ok(()),
                "{move_id:?} {setup:?}"
            );
        }
    }
    for move_id in [
        MoveId::DOUBLE_TEAM,
        MoveId::MINIMIZE,
        MoveId::HARDEN,
        MoveId::CHARM,
    ] {
        assert_eq!(
            ensure_scoreable(&dex, move_id, viability),
            Err(BattleError::UnscoreableMoveEffect(move_id)),
            "{move_id:?}"
        );
    }
}

#[test]
fn the_two_stage_accuracy_drop_row_shares_the_branch_admission() {
    let flags = AiFlags::CHECK_VIABILITY;
    // Only the one-stage row has its `AI_SetupFirstTurn` roll ported; the
    // unused two-stage row stays refused under that flag.
    for (effect, setup_ported) in [
        (MoveEffect::ACCURACY_DOWN, true),
        (MoveEffect::ACCURACY_DOWN_2, false),
    ] {
        let scoreable = ScoreableEffect::from_raw(effect).unwrap();
        assert!(scoreable.supported_by(flags), "{effect:?}");
        assert_eq!(
            scoreable.supported_by(flags.union(AiFlags::SETUP_FIRST_TURN)),
            setup_ported,
            "{effect:?}"
        );
    }
    assert!(!ScoreableEffect::from_raw(MoveEffect::ACCURACY_UP)
        .unwrap()
        .supported_by(flags));
}

#[test]
fn the_chooser_spends_the_roll_before_the_tie_break() {
    let enemy = with_hp(mon(vec![MoveId::SAND_ATTACK, MoveId::TACKLE]), MAX_HP, 69);
    let target = target_at(MAX_HP, RAW_6);
    let choose = |roll: u16, tie_break: u16| {
        let mut rng = SequenceRng::new([0, 0, 0, 0, roll, tie_break]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            AiFlags::CHECK_VIABILITY,
            FIRST_TURN,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        action
    };
    // The penalty makes Tackle the unique best move, whatever the tie-break.
    assert_eq!(choose(AT_100, 0), EnemyAction::Move(1));
    assert_eq!(choose(AT_100, 1), EnemyAction::Move(1));
    // Without it the two moves tie and the tie-break picks.
    assert_eq!(choose(BELOW_100, 0), EnemyAction::Move(0));
    assert_eq!(choose(BELOW_100, 1), EnemyAction::Move(1));
}
