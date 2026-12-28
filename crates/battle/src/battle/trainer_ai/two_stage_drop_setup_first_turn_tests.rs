//! `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638`-`:2647`) scoring the
//! two-stage Attack and Defense drops and Defense Curl, listed at `:2676`,
//! `:2677` and `:2693`: on global battle turn 0 one `if_random_less_than 80`
//! roll adds 2 from a low byte of 80 or more.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup, MoveScores,
    FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::ensure_move_playable;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES, MOVE_NONE};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const UNCHANGED: i8 = 100;
const BONUS: i8 = 102;
const CAPPED_PENALTY: i8 = 90;
const CAPPED_BONUS: i8 = 92;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

/// `Random() % 256 < 80` skips the setup bonus.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);

const SCRIPTS: [AiFlags; 4] = [
    AiFlags::CHECK_BAD_MOVE,
    AiFlags::TRY_TO_FAINT,
    AiFlags::CHECK_VIABILITY,
    AiFlags::SETUP_FIRST_TURN,
];

/// Each move, its effect, and the draws `AI_CheckViability` takes for it from a
/// full-HP, neutral-stage Mudkip against Treecko: only `AI_CV_AttackDown` rolls,
/// for a target with none of its listed types.
const NAMED_MOVES: [(MoveId, MoveEffect, usize); 4] = [
    (MoveId::CHARM, MoveEffect::ATTACK_DOWN_2, 1),
    (MoveId::FEATHER_DANCE, MoveEffect::ATTACK_DOWN_2, 1),
    (MoveId::SCREECH, MoveEffect::DEFENSE_DOWN_2, 0),
    (MoveId::DEFENSE_CURL, MoveEffect::DEFENSE_CURL, 0),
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

fn flags_for(mask: u8) -> AiFlags {
    SCRIPTS
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .fold(AiFlags::NONE, |all, (_, script)| all.union(*script))
}

/// Runs only the setup script after the initialisation draws, asserting it
/// drew exactly `rolls` and no more.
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
    let dex = Dex::new();
    for (move_id, effect, _) in NAMED_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            effect,
            "{move_id:?}"
        );
        for (roll, expected) in [
            (0, UNCHANGED),
            (BELOW_THRESHOLD, UNCHANGED),
            (AT_THRESHOLD, BONUS),
            (255, BONUS),
            // Only the low byte counts.
            (0x014F, UNCHANGED),
            (0x0150, BONUS),
        ] {
            assert_eq!(
                setup_score(move_id, FIRST_TURN, &[roll]),
                expected,
                "{move_id:?} roll {roll}"
            );
        }
    }
}

#[test]
fn later_global_turns_add_nothing_and_draw_nothing() {
    for (move_id, _, _) in NAMED_MOVES {
        for turn in [SECOND_TURN, LATE_TURN] {
            assert_eq!(
                setup_score(move_id, turn, &[]),
                UNCHANGED,
                "{move_id:?} turn {turn}"
            );
        }
    }
}

/// With the lowered or raised stat already at its cap, `AI_CheckBadMove` scores
/// -10 first and the setup bonus still accumulates on top of it.
#[test]
fn the_bonus_accumulates_on_the_bad_move_penalty() {
    let dex = Dex::new();
    for (move_id, effect, _) in NAMED_MOVES {
        let mut user = mon(MUDKIP, &[move_id]);
        let mut target = mon(TREECKO, &[MoveId::POUND]);
        match effect {
            MoveEffect::ATTACK_DOWN_2 => {
                set_stage(&mut target, ChangedStat::Attack, StatStage::MIN);
            }
            MoveEffect::DEFENSE_DOWN_2 => {
                set_stage(&mut target, ChangedStat::Defense, StatStage::MIN);
            }
            _ => set_stage(&mut user, ChangedStat::Defense, StatStage::MAX),
        }
        for (roll, expected) in [
            (BELOW_THRESHOLD, CAPPED_PENALTY),
            (AT_THRESHOLD, CAPPED_BONUS),
        ] {
            let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([roll]));
            let mut scores = MoveScores::initialize(&user, &mut rng);
            score_bad_move(&dex, &mut scores, 0, move_id, &user, &target).unwrap();
            score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
            rng.assert_exhausted();
            assert_eq!(scores.values[0], expected, "{move_id:?} roll {roll}");
        }
    }
}

#[test]
fn every_flag_combination_admits_and_spends_exactly_its_draws() {
    let dex = Dex::new();
    for (move_id, _, viability_draws) in NAMED_MOVES {
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} mask {mask:#06b}"
            );
            assert_eq!(
                ensure_move_playable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} mask {mask:#06b}"
            );
            for (turn, turn_zero_draws) in [(FIRST_TURN, 1), (SECOND_TURN, 0), (LATE_TURN, 0)] {
                let viability = if flags.contains(AiFlags::CHECK_VIABILITY) {
                    viability_draws
                } else {
                    0
                };
                let setup = if flags.contains(AiFlags::SETUP_FIRST_TURN) {
                    turn_zero_draws
                } else {
                    0
                };
                // Initialisation draws, the enabled scripts, then the tie-break.
                let draws = MAX_MON_MOVES + viability + setup + 1;
                let mut rng = SequenceRng::new(vec![0; draws]);
                let action = choose_trainer_action(
                    &dex,
                    &mon(MUDKIP, &[move_id]),
                    &mon(TREECKO, &[MoveId::POUND]),
                    flags,
                    turn,
                    MOVE_NONE,
                    &mut rng,
                );
                let context = format!("{move_id:?} mask {mask:#06b} turn {turn}");
                assert_eq!(action, Ok(EnemyAction::Move(0)), "{context}");
                assert_eq!(rng.draws(), draws, "{context}");
                rng.assert_exhausted();
            }
        }
    }
}

/// Beside Pound, which `AI_SetupFirstTurn` neither lists nor draws for, a 79
/// leaves both at 100 for the tie-break and an 80 lifts the named move to 102.
#[test]
fn two_stage_drops_and_defense_curl_take_the_first_turn_setup_roll() {
    for (move_id, _, _) in NAMED_MOVES {
        for (roll, expected) in [
            (BELOW_THRESHOLD, EnemyAction::Move(0)),
            (AT_THRESHOLD, EnemyAction::Move(1)),
        ] {
            // Four initialisation draws, the setup roll, then the tie-break.
            let mut rng = SequenceRng::new([0, 0, 0, 0, roll, 0]);
            let action = choose_trainer_action(
                &Dex::new(),
                &mon(MUDKIP, &[MoveId::POUND, move_id]),
                &mon(TREECKO, &[MoveId::POUND]),
                AiFlags::SETUP_FIRST_TURN,
                FIRST_TURN,
                MOVE_NONE,
                &mut rng,
            );
            assert_eq!(action, Ok(expected), "{move_id:?} roll {roll}");
            assert_eq!(rng.draws(), MAX_MON_MOVES + 2, "{move_id:?} roll {roll}");
            rng.assert_exhausted();
        }
    }
}
