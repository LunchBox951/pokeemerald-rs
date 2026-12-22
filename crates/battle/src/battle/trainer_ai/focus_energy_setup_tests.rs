//! Focus Energy in `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638-2647,2667`).

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup, MoveScores,
    FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 5;
const UNCHANGED_SCORE: i8 = 100;
const ENCOURAGED_SCORE: i8 = 102;
const PENALISED_SCORE: i8 = 90;
const PENALISED_THEN_ENCOURAGED_SCORE: i8 = 92;
const SECOND_TURN: u8 = 1;
const LAST_TURN_COUNTER: u8 = 255;

/// `if_random_less_than 80` ends the script below 80; 80 is the first +2.
const LOW_BYTE_ZERO: u16 = 0;
const LOW_BYTE_BELOW_THRESHOLD: u16 = 79;
const LOW_BYTE_AT_THRESHOLD: u16 = 80;
const LOW_BYTE_MAX: u16 = 255;
/// Low byte 80 behind a nonzero high byte: only the low byte is compared.
const RAW_DRAW_WITH_LOW_BYTE_AT_THRESHOLD: u16 = 0x0150;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);

const SCRIPT_FLAGS: [AiFlags; 4] = [
    AiFlags::CHECK_BAD_MOVE,
    AiFlags::TRY_TO_FAINT,
    AiFlags::CHECK_VIABILITY,
    AiFlags::SETUP_FIRST_TURN,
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

/// The flag combination selected by the low four bits of `mask`.
fn flags_from_mask(mask: u8) -> AiFlags {
    SCRIPT_FLAGS
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .fold(AiFlags::NONE, |flags, (_, flag)| flags.union(*flag))
}

fn first_turn_score(user: &BattlePokemon, turn_counter: u8, roll: u16) -> (i8, usize) {
    let mut rng = SequenceRng::new([0, 0, 0, 0, roll]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_first_turn_setup(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::FOCUS_ENERGY,
        turn_counter,
        &mut rng,
    )
    .unwrap();
    (scores.values[0], rng.draws() - MAX_MON_MOVES)
}

#[test]
fn the_first_turn_bonus_applies_from_a_low_byte_of_eighty() {
    let user = mon(TREECKO, &[MoveId::FOCUS_ENERGY]);
    for (roll, expected) in [
        (LOW_BYTE_ZERO, UNCHANGED_SCORE),
        (LOW_BYTE_BELOW_THRESHOLD, UNCHANGED_SCORE),
        (LOW_BYTE_AT_THRESHOLD, ENCOURAGED_SCORE),
        (LOW_BYTE_MAX, ENCOURAGED_SCORE),
        (RAW_DRAW_WITH_LOW_BYTE_AT_THRESHOLD, ENCOURAGED_SCORE),
    ] {
        assert_eq!(
            first_turn_score(&user, FIRST_TURN, roll),
            (expected, 1),
            "roll {roll:#06x}"
        );
    }
}

#[test]
fn later_turns_neither_score_nor_draw() {
    let user = mon(TREECKO, &[MoveId::FOCUS_ENERGY]);
    for turn_counter in [SECOND_TURN, LAST_TURN_COUNTER] {
        for roll in [LOW_BYTE_ZERO, LOW_BYTE_MAX] {
            assert_eq!(
                first_turn_score(&user, turn_counter, roll),
                (UNCHANGED_SCORE, 0),
                "turn {turn_counter}, roll {roll}"
            );
        }
    }
}

#[test]
fn an_active_focus_energy_keeps_its_penalty_beneath_the_bonus() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let mut user = mon(TREECKO, &[MoveId::FOCUS_ENERGY]);
    user.volatiles_mut().set_focus_energy();
    for (roll, expected) in [
        (LOW_BYTE_BELOW_THRESHOLD, PENALISED_SCORE),
        (LOW_BYTE_AT_THRESHOLD, PENALISED_THEN_ENCOURAGED_SCORE),
    ] {
        let mut rng = SequenceRng::new([0, 0, 0, 0, roll]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        let dex = Dex::new();
        score_bad_move(
            &dex,
            &mut scores,
            0,
            MoveId::FOCUS_ENERGY,
            &user,
            &target,
            false,
        )
        .unwrap();
        score_first_turn_setup(
            &dex,
            &mut scores,
            0,
            MoveId::FOCUS_ENERGY,
            FIRST_TURN,
            &mut rng,
        )
        .unwrap();
        assert_eq!(scores.values[0], expected, "roll {roll}");
        rng.assert_exhausted();
    }
}

#[test]
fn the_roll_decides_the_chosen_move_on_the_first_turn_only() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN);
    let enemy = mon(TREECKO, &[MoveId::FOCUS_ENERGY, MoveId::POUND]);
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let choose = |turn_counter: u8, draws: [u16; 2]| {
        let mut rng = SequenceRng::new([0, 0, 0, 0].into_iter().chain(draws));
        let action = choose_trainer_action(
            &dex,
            &enemy,
            &target,
            flags,
            turn_counter,
            crate::pokemon::MOVE_NONE,
            false,
            &mut rng,
        )
        .unwrap();
        (action, rng.draws())
    };

    for (roll, tie_break, expected) in [
        (LOW_BYTE_AT_THRESHOLD, 1, EnemyAction::Move(0)),
        (LOW_BYTE_BELOW_THRESHOLD, 0, EnemyAction::Move(0)),
        (LOW_BYTE_BELOW_THRESHOLD, 1, EnemyAction::Move(1)),
    ] {
        assert_eq!(
            choose(FIRST_TURN, [roll, tie_break]),
            (expected, MAX_MON_MOVES + 2),
            "roll {roll}, tie-break {tie_break}"
        );
    }
    // No setup draw on a later turn, so the second value is never consumed.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 1]);
    assert_eq!(
        choose_trainer_action(
            &dex,
            &enemy,
            &target,
            flags,
            SECOND_TURN,
            crate::pokemon::MOVE_NONE,
            false,
            &mut rng
        ),
        Ok(EnemyAction::Move(1))
    );
    rng.assert_exhausted();
}

#[test]
fn focus_energy_is_admitted_under_every_flag_combination() {
    let dex = Dex::new();
    for mask in 0..1u8 << SCRIPT_FLAGS.len() {
        let flags = flags_from_mask(mask);
        assert_eq!(
            ensure_scoreable(&dex, MoveId::FOCUS_ENERGY, flags),
            Ok(()),
            "{flags:?}"
        );
    }
}

#[test]
fn the_other_status_handlers_stay_refused_under_the_setup_script() {
    let dex = Dex::new();
    let viability_is_ported = |move_id| {
        matches!(
            move_id,
            MoveId::THUNDER_WAVE | MoveId::CONFUSE_RAY | MoveId::LEECH_SEED
        )
    };
    for move_id in [
        MoveId::THUNDER_WAVE,
        MoveId::CONFUSE_RAY,
        MoveId::LEECH_SEED,
    ] {
        for mask in 0..1u8 << SCRIPT_FLAGS.len() {
            let flags = flags_from_mask(mask);
            let refused = flags.contains(AiFlags::SETUP_FIRST_TURN)
                || (flags.contains(AiFlags::CHECK_VIABILITY) && !viability_is_ported(move_id));
            let expected = if refused && flags != AiFlags::NONE {
                Err(BattleError::UnscoreableMoveEffect(move_id))
            } else {
                Ok(())
            };
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                expected,
                "{move_id:?} {flags:?}"
            );
        }
    }
}

#[test]
fn unlisted_setup_effects_are_still_refused() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN);
    for move_id in [MoveId::TOXIC, MoveId::SWAGGER, MoveId::SUBSTITUTE] {
        assert_eq!(
            ensure_scoreable(&dex, move_id, flags),
            Err(BattleError::UnscoreableMoveEffect(move_id)),
            "{move_id:?}"
        );
    }
}
