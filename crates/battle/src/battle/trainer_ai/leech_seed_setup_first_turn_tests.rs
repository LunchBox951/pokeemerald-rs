//! Leech Seed in `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638-2647,2687`).

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup, MoveScores,
    FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::ensure_move_playable;
use crate::battle::BattlerSide;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES, MOVE_NONE};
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
/// Only the low byte is compared, whatever the high byte holds.
const RAW_DRAW_WITH_LOW_BYTE_BELOW_THRESHOLD: u16 = 0x014F;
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

/// Four initialisation draws, then `rolls`.
fn script(rolls: &[u16]) -> SequenceRng {
    SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()))
}

/// Scores Leech Seed under `AI_SetupFirstTurn`, requiring `rolls` to be
/// consumed exactly.
fn setup_score(turn_counter: u8, rolls: &[u16]) -> i8 {
    let user = mon(MUDKIP, &[MoveId::LEECH_SEED]);
    let mut rng = script(rolls);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_first_turn_setup(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::LEECH_SEED,
        turn_counter,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_first_turn_bonus_applies_from_a_low_byte_of_eighty() {
    for (roll, expected) in [
        (LOW_BYTE_ZERO, UNCHANGED_SCORE),
        (LOW_BYTE_BELOW_THRESHOLD, UNCHANGED_SCORE),
        (LOW_BYTE_AT_THRESHOLD, ENCOURAGED_SCORE),
        (LOW_BYTE_MAX, ENCOURAGED_SCORE),
        (RAW_DRAW_WITH_LOW_BYTE_BELOW_THRESHOLD, UNCHANGED_SCORE),
        (RAW_DRAW_WITH_LOW_BYTE_AT_THRESHOLD, ENCOURAGED_SCORE),
    ] {
        assert_eq!(
            setup_score(FIRST_TURN, &[roll]),
            expected,
            "roll {roll:#06x}"
        );
    }
}

#[test]
fn later_turns_neither_score_nor_draw() {
    for turn_counter in [SECOND_TURN, LAST_TURN_COUNTER] {
        assert_eq!(
            setup_score(turn_counter, &[]),
            UNCHANGED_SCORE,
            "turn {turn_counter}"
        );
    }
}

#[test]
fn the_bonus_accumulates_on_the_bad_move_penalty() {
    let user = mon(MUDKIP, &[MoveId::LEECH_SEED]);
    let grass_target = mon(TREECKO, &[MoveId::POUND]);
    let mut seeded_target = mon(MUDKIP, &[MoveId::POUND]);
    seeded_target
        .volatiles_mut()
        .set_seeded_by(BattlerSide::Enemy);
    let dex = Dex::new();

    for target in [&grass_target, &seeded_target] {
        for (roll, expected) in [
            (LOW_BYTE_BELOW_THRESHOLD, PENALISED_SCORE),
            (LOW_BYTE_AT_THRESHOLD, PENALISED_THEN_ENCOURAGED_SCORE),
        ] {
            let mut rng = script(&[roll]);
            let mut scores = MoveScores::initialize(&user, &mut rng);
            score_bad_move(&dex, &mut scores, 0, MoveId::LEECH_SEED, &user, target).unwrap();
            score_first_turn_setup(
                &dex,
                &mut scores,
                0,
                MoveId::LEECH_SEED,
                FIRST_TURN,
                &mut rng,
            )
            .unwrap();
            assert_eq!(scores.values[0], expected, "roll {roll}");
            rng.assert_exhausted();
        }
    }
}

#[test]
fn the_roll_decides_the_chosen_move_on_the_first_turn_only() {
    let enemy = mon(MUDKIP, &[MoveId::LEECH_SEED, MoveId::POUND]);
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let choose = |turn_counter: u8, rolls: &[u16]| {
        let mut rng = script(rolls);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
            turn_counter,
            MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        action
    };

    // The setup roll, then the tie-break.
    for (roll, tie_break, expected) in [
        (LOW_BYTE_BELOW_THRESHOLD, 0, EnemyAction::Move(0)),
        (LOW_BYTE_BELOW_THRESHOLD, 1, EnemyAction::Move(1)),
        (LOW_BYTE_AT_THRESHOLD, 1, EnemyAction::Move(0)),
        (
            RAW_DRAW_WITH_LOW_BYTE_BELOW_THRESHOLD,
            1,
            EnemyAction::Move(1),
        ),
        (RAW_DRAW_WITH_LOW_BYTE_AT_THRESHOLD, 1, EnemyAction::Move(0)),
    ] {
        assert_eq!(
            choose(FIRST_TURN, &[roll, tie_break]),
            expected,
            "roll {roll:#06x}, tie-break {tie_break}"
        );
    }
    for turn_counter in [SECOND_TURN, LAST_TURN_COUNTER] {
        assert_eq!(
            choose(turn_counter, &[1]),
            EnemyAction::Move(1),
            "turn {turn_counter}"
        );
    }
}

#[test]
fn leech_seed_is_admitted_under_every_flag_combination() {
    let dex = Dex::new();
    for mask in 0..1u8 << SCRIPT_FLAGS.len() {
        let flags = flags_from_mask(mask);
        assert_eq!(
            ensure_scoreable(&dex, MoveId::LEECH_SEED, flags),
            Ok(()),
            "{flags:?}"
        );
        assert_eq!(
            ensure_move_playable(&dex, MoveId::LEECH_SEED, flags, None),
            Ok(()),
            "{flags:?}"
        );
    }
}

/// A sole Leech Seed user has no attacking or defensive move for `AI_CV_Toxic`
/// to roll on, so only the setup script draws between initialisation and the
/// tie-break.
#[test]
fn the_setup_script_adds_exactly_one_draw_under_every_flag_combination() {
    let enemy = mon(MUDKIP, &[MoveId::LEECH_SEED]);
    let target = mon(MUDKIP, &[MoveId::POUND]);
    for mask in 0..1u8 << SCRIPT_FLAGS.len() {
        let flags = flags_from_mask(mask);
        for (turn_counter, first_turn_draws) in
            [(FIRST_TURN, 1), (SECOND_TURN, 0), (LAST_TURN_COUNTER, 0)]
        {
            let setup_draws = if flags.contains(AiFlags::SETUP_FIRST_TURN) {
                first_turn_draws
            } else {
                0
            };
            let mut rng = script(&vec![0; setup_draws + 1]);
            assert_eq!(
                choose_trainer_action(
                    &Dex::new(),
                    &enemy,
                    &target,
                    flags,
                    turn_counter,
                    MOVE_NONE,
                    &mut rng,
                ),
                Ok(EnemyAction::Move(0)),
                "{flags:?} turn {turn_counter}"
            );
            rng.assert_exhausted();
        }
    }
}
