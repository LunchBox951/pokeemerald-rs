//! `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638`-`:2647`) scoring the
//! Attack and Special Attack raises it lists (`EFFECT_ATTACK_UP` `:2650`,
//! `EFFECT_SPECIAL_ATTACK_UP` `:2653`, `EFFECT_ATTACK_UP_2` `:2669`,
//! `EFFECT_SPECIAL_ATTACK_UP_2` `:2672`): on global battle turn 0 one
//! `if_random_less_than 80` roll (`src/battle_ai_script_commands.c:663`-`:671`)
//! adds 2 from a low byte of 80 or more; on any later turn the script ends
//! before its draw (`Cmd_get_turn_count`, `:1109`-`:1113`).

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_viability, MoveScores, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const UNCHANGED: i8 = 100;
const BONUS: i8 = 102;
const BOTH_BONUSES: i8 = 104;
const CAPPED_PENALTY: i8 = 90;
const CAPPED_BONUS: i8 = 92;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

/// `Random() % 256 < 80` skips the bonus.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;
const MAX_LOW_BYTE: u16 = 255;
/// 0x0150 reads as its low byte 0x50 = 80.
const HIGH_BITS_AT_THRESHOLD: u16 = 0x0150;
/// `AI_CV_AttackUp` and `AI_CV_SpAtkUp` take their full-HP bonus from a low
/// byte of 128 (`score_attack_up_viability`).
const AT_VIABILITY_BONUS: u16 = 128;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);

/// Every named move with the stat its effect raises: one- and two-stage
/// effects for both stats.
const BOOST_MOVES: [(MoveId, MoveEffect, ChangedStat); 6] = [
    (MoveId::MEDITATE, MoveEffect::ATTACK_UP, ChangedStat::Attack),
    (MoveId::SHARPEN, MoveEffect::ATTACK_UP, ChangedStat::Attack),
    (MoveId::HOWL, MoveEffect::ATTACK_UP, ChangedStat::Attack),
    (
        MoveId::SWORDS_DANCE,
        MoveEffect::ATTACK_UP_2,
        ChangedStat::Attack,
    ),
    (
        MoveId::GROWTH,
        MoveEffect::SPECIAL_ATTACK_UP,
        ChangedStat::SpAttack,
    ),
    (
        MoveId::TAIL_GLOW,
        MoveEffect::SPECIAL_ATTACK_UP_2,
        ChangedStat::SpAttack,
    ),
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

#[test]
fn the_table_names_every_effect_once_per_stage_size() {
    let dex = Dex::new();
    for (move_id, effect, _) in BOOST_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            effect,
            "{move_id:?}"
        );
    }
    for effect in [
        MoveEffect::ATTACK_UP,
        MoveEffect::ATTACK_UP_2,
        MoveEffect::SPECIAL_ATTACK_UP,
        MoveEffect::SPECIAL_ATTACK_UP_2,
    ] {
        assert!(
            BOOST_MOVES.iter().any(|(_, e, _)| *e == effect),
            "{effect:?}"
        );
    }
}

/// Runs only the setup script on `move_id` after the initialisation draws,
/// asserting it drew exactly `rolls` and no more.
fn setup_score(move_id: MoveId, turn_counter: u8, rolls: &[u16]) -> i8 {
    let user = mon(MUDKIP, &[move_id]);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_first_turn_setup(&Dex::new(), &mut scores, 0, move_id, turn_counter, &mut rng).unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + rolls.len(), "{move_id:?}");
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn turn_zero_spends_one_draw_and_adds_two_from_a_low_byte_of_eighty() {
    for (move_id, _, _) in BOOST_MOVES {
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[0]),
            UNCHANGED,
            "{move_id:?}"
        );
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[BELOW_THRESHOLD]),
            UNCHANGED,
            "{move_id:?}"
        );
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[AT_THRESHOLD]),
            BONUS,
            "{move_id:?}"
        );
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[MAX_LOW_BYTE]),
            BONUS,
            "{move_id:?}"
        );
    }
}

#[test]
fn only_the_low_byte_of_the_draw_counts() {
    for (move_id, _, _) in BOOST_MOVES {
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[HIGH_BITS_AT_THRESHOLD]),
            BONUS,
            "{move_id:?}"
        );
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[0x0100]),
            UNCHANGED,
            "{move_id:?}"
        );
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[0x0100 + BELOW_THRESHOLD]),
            UNCHANGED,
            "{move_id:?}"
        );
    }
}

#[test]
fn later_global_turns_add_nothing_and_draw_nothing() {
    for (move_id, _, _) in BOOST_MOVES {
        for turn in [SECOND_TURN, 2, 100, LATE_TURN] {
            assert_eq!(
                setup_score(move_id, turn, &[]),
                UNCHANGED,
                "{move_id:?} turn {turn}"
            );
        }
    }
}

/// With the user's boosted stat already at +6, `AI_CBM` (-10) runs first and
/// the setup bonus still accumulates on top of it.
fn capped_score(move_id: MoveId, stat: ChangedStat, roll: u16) -> i8 {
    let dex = Dex::new();
    let mut user = mon(MUDKIP, &[move_id]);
    set_stage(&mut user, stat, StatStage::MAX);
    let target = mon(TREECKO, &[MoveId::POUND]);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([roll]));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&dex, &mut scores, 0, move_id, &user, &target).unwrap();
    score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_bonus_accumulates_on_the_bad_move_penalty() {
    for (move_id, _, stat) in BOOST_MOVES {
        assert_eq!(
            capped_score(move_id, stat, BELOW_THRESHOLD),
            CAPPED_PENALTY,
            "{move_id:?}"
        );
        assert_eq!(
            capped_score(move_id, stat, AT_THRESHOLD),
            CAPPED_BONUS,
            "{move_id:?}"
        );
    }
}

/// Viability and setup each take their own draw, in flag order: a viability
/// roll of 128 and a setup roll of 80 each add 2 independently.
fn viability_then_setup(move_id: MoveId, viability_roll: u16, setup_roll: u16) -> i8 {
    let dex = Dex::new();
    let user = mon(MUDKIP, &[move_id]);
    let target = mon(TREECKO, &[MoveId::POUND]);
    let mut rng = SequenceRng::new(
        [0; MAX_MON_MOVES]
            .into_iter()
            .chain([viability_roll, setup_roll]),
    );
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_viability(&dex, &mut scores, 0, move_id, &user, &target, &mut rng).unwrap();
    score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + 2, "{move_id:?}");
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_viability_draw_stays_separate_from_the_setup_draw() {
    for (move_id, _, _) in BOOST_MOVES {
        assert_eq!(
            viability_then_setup(move_id, 0, 0),
            UNCHANGED,
            "{move_id:?}"
        );
        assert_eq!(
            viability_then_setup(move_id, AT_VIABILITY_BONUS, 0),
            BONUS,
            "{move_id:?}"
        );
        assert_eq!(
            viability_then_setup(move_id, 0, AT_THRESHOLD),
            BONUS,
            "{move_id:?}"
        );
        assert_eq!(
            viability_then_setup(move_id, AT_VIABILITY_BONUS, AT_THRESHOLD),
            BOTH_BONUSES,
            "{move_id:?}"
        );
    }
}

const SCRIPTS: [AiFlags; 4] = [
    AiFlags::CHECK_BAD_MOVE,
    AiFlags::TRY_TO_FAINT,
    AiFlags::CHECK_VIABILITY,
    AiFlags::SETUP_FIRST_TURN,
];

fn flags_for(mask: u8) -> AiFlags {
    SCRIPTS
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .fold(AiFlags::NONE, |all, (_, script)| all.union(*script))
}

#[test]
fn every_named_move_is_admitted_under_all_sixteen_flag_combinations() {
    let dex = Dex::new();
    for (move_id, _, _) in BOOST_MOVES {
        for mask in 0_u8..16 {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags_for(mask)),
                Ok(()),
                "{move_id:?} mask {mask:#06b}"
            );
        }
    }
}

/// A sole full-HP boost user against Treecko: the viability script rolls once
/// for the full-HP bonus, the setup script once on turn 0, and the final
/// tie-break once. Rolls run in flag order after the four initialisation draws.
#[test]
fn the_chooser_spends_exactly_the_draws_each_enabled_script_takes() {
    for (move_id, _, _) in BOOST_MOVES {
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            for (turn, turn_setup_draws) in [(FIRST_TURN, 1), (SECOND_TURN, 0), (LATE_TURN, 0)] {
                let viability_draws = usize::from(flags.contains(AiFlags::CHECK_VIABILITY));
                let setup_draws = if flags.contains(AiFlags::SETUP_FIRST_TURN) {
                    turn_setup_draws
                } else {
                    0
                };
                let script: Vec<u16> = [0; MAX_MON_MOVES]
                    .into_iter()
                    .chain(std::iter::repeat_n(0, viability_draws + setup_draws + 1))
                    .collect();
                let expected_draws = script.len();
                let mut rng = SequenceRng::new(script);
                let action = choose_trainer_action(
                    &Dex::new(),
                    &mon(MUDKIP, &[move_id]),
                    &mon(TREECKO, &[MoveId::POUND]),
                    flags,
                    turn,
                    &mut rng,
                )
                .unwrap();
                let label = format!("{move_id:?} mask {mask:#06b} turn {turn}");
                assert_eq!(action, EnemyAction::Move(0), "{label}");
                assert_eq!(rng.draws(), expected_draws, "{label}");
                rng.assert_exhausted();
            }
        }
    }
}

/// A boost beside Pound, which `AI_SetupFirstTurn` neither lists nor draws
/// for: a 79 leaves both at 100 for the tie-break, an 80 lifts the boost to 102.
fn choose_with_pound(move_id: MoveId, turn: u8, script: &[u16]) -> EnemyAction {
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(script.iter().copied()));
    let action = choose_trainer_action(
        &Dex::new(),
        &mon(MUDKIP, &[MoveId::POUND, move_id]),
        &mon(TREECKO, &[MoveId::POUND]),
        AiFlags::SETUP_FIRST_TURN,
        turn,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + script.len());
    rng.assert_exhausted();
    action
}

#[test]
fn the_setup_bonus_decides_the_chosen_move_on_turn_zero_only() {
    for (move_id, _, _) in BOOST_MOVES {
        // Roll, then the tie-break draw (1 picks the second tied slot).
        assert_eq!(
            choose_with_pound(move_id, FIRST_TURN, &[BELOW_THRESHOLD, 0]),
            EnemyAction::Move(0),
            "{move_id:?}"
        );
        assert_eq!(
            choose_with_pound(move_id, FIRST_TURN, &[BELOW_THRESHOLD, 1]),
            EnemyAction::Move(1),
            "{move_id:?}"
        );
        // At 102 the boost is the sole highest score, whatever the tie-break says.
        assert_eq!(
            choose_with_pound(move_id, FIRST_TURN, &[AT_THRESHOLD, 0]),
            EnemyAction::Move(1),
            "{move_id:?}"
        );
        // Later turns draw no setup roll: only the tie-break remains.
        assert_eq!(
            choose_with_pound(move_id, SECOND_TURN, &[0]),
            EnemyAction::Move(0),
            "{move_id:?}"
        );
        assert_eq!(
            choose_with_pound(move_id, SECOND_TURN, &[1]),
            EnemyAction::Move(1),
            "{move_id:?}"
        );
    }
}
