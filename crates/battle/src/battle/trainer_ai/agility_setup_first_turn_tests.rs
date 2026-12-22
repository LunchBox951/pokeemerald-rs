//! `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638`-`:2647`) scoring Agility
//! (`EFFECT_SPEED_UP_2`, listed at `:2671`): on global battle turn 0 one
//! `if_random_less_than 80` roll (`src/battle_ai_script_commands.c:663`-`:671`)
//! adds 2 from a low byte of 80 or more; on any later turn the script ends
//! before its draw.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup, MoveScores,
    FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 5;
const UNCHANGED: i8 = 100;
const BONUS: i8 = 102;
const SPEED_CAPPED_PENALTY: i8 = 90;
const SPEED_CAPPED_BONUS: i8 = 92;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

/// `Random() % 256 < 80` skips the bonus.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;
const MAX_LOW_BYTE: u16 = 255;
/// 0x0150 reads as its low byte 0x50 = 80.
const HIGH_BITS_AT_THRESHOLD: u16 = 0x0150;

const TREECKO: SpeciesId = SpeciesId(277);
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

/// Runs only the setup script on Agility after the initialisation draws,
/// asserting it drew exactly `rolls` and no more.
fn setup_score(turn_counter: u8, rolls: &[u16]) -> i8 {
    let user = mon(MUDKIP, &[MoveId::AGILITY]);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_first_turn_setup(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::AGILITY,
        turn_counter,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + rolls.len());
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn turn_zero_spends_one_draw_and_adds_two_from_a_low_byte_of_eighty() {
    assert_eq!(setup_score(FIRST_TURN, &[0]), UNCHANGED);
    assert_eq!(setup_score(FIRST_TURN, &[BELOW_THRESHOLD]), UNCHANGED);
    assert_eq!(setup_score(FIRST_TURN, &[AT_THRESHOLD]), BONUS);
    assert_eq!(setup_score(FIRST_TURN, &[MAX_LOW_BYTE]), BONUS);
}

#[test]
fn only_the_low_byte_of_the_draw_counts() {
    assert_eq!(setup_score(FIRST_TURN, &[HIGH_BITS_AT_THRESHOLD]), BONUS);
    assert_eq!(setup_score(FIRST_TURN, &[0x0100]), UNCHANGED);
    assert_eq!(
        setup_score(FIRST_TURN, &[0x0100 + BELOW_THRESHOLD]),
        UNCHANGED
    );
}

#[test]
fn later_global_turns_add_nothing_and_draw_nothing() {
    for turn in [SECOND_TURN, 2, 100, LATE_TURN] {
        assert_eq!(setup_score(turn, &[]), UNCHANGED, "turn {turn}");
    }
}

/// With the user's Speed already at +6, `AI_CBM_SpeedUp` (-10) runs first and
/// the setup bonus still accumulates on top of it.
fn capped_speed_score(roll: u16) -> i8 {
    let dex = Dex::new();
    let mut user = mon(MUDKIP, &[MoveId::AGILITY]);
    set_stage(&mut user, ChangedStat::Speed, StatStage::MAX);
    let target = mon(TREECKO, &[MoveId::POUND]);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([roll]));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&dex, &mut scores, 0, MoveId::AGILITY, &user, &target, false).unwrap();
    score_first_turn_setup(&dex, &mut scores, 0, MoveId::AGILITY, FIRST_TURN, &mut rng).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_bonus_accumulates_on_the_bad_move_penalty() {
    assert_eq!(capped_speed_score(BELOW_THRESHOLD), SPEED_CAPPED_PENALTY);
    assert_eq!(capped_speed_score(AT_THRESHOLD), SPEED_CAPPED_BONUS);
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
fn agility_is_admitted_under_all_sixteen_flag_combinations() {
    let dex = Dex::new();
    for mask in 0_u8..16 {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::AGILITY, flags_for(mask)),
            Ok(()),
            "mask {mask:#06b}"
        );
    }
}

/// A slower sole-Agility user against Treecko: `AI_CV_SpeedUp` rolls once for
/// the faster target, the setup script once on turn 0, and the final
/// tie-break once. Rolls run in flag order after the four initialisation draws.
#[test]
fn the_chooser_spends_exactly_the_draws_each_enabled_script_takes() {
    for mask in 0_u8..16 {
        let flags = flags_for(mask);
        for (turn, setup_draws) in [(FIRST_TURN, 1), (SECOND_TURN, 0), (LATE_TURN, 0)] {
            let viability_draws = usize::from(flags.contains(AiFlags::CHECK_VIABILITY));
            let setup_draws = if flags.contains(AiFlags::SETUP_FIRST_TURN) {
                setup_draws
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
                &mon(MUDKIP, &[MoveId::AGILITY]),
                &mon(TREECKO, &[MoveId::POUND]),
                flags,
                turn,
                crate::pokemon::MOVE_NONE,
                false,
                &mut rng,
            )
            .unwrap();
            assert_eq!(action, EnemyAction::Move(0), "mask {mask:#06b} turn {turn}");
            assert_eq!(rng.draws(), expected_draws, "mask {mask:#06b} turn {turn}");
            rng.assert_exhausted();
        }
    }
}

/// Agility beside Pound, which `AI_SetupFirstTurn` neither lists nor draws
/// for: a 79 leaves both at 100 for the tie-break, an 80 lifts Agility to 102.
fn choose_with_pound(turn: u8, script: &[u16]) -> EnemyAction {
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(script.iter().copied()));
    let action = choose_trainer_action(
        &Dex::new(),
        &mon(MUDKIP, &[MoveId::POUND, MoveId::AGILITY]),
        &mon(TREECKO, &[MoveId::POUND]),
        AiFlags::SETUP_FIRST_TURN,
        turn,
        crate::pokemon::MOVE_NONE,
        false,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + script.len());
    rng.assert_exhausted();
    action
}

#[test]
fn the_setup_bonus_decides_the_chosen_move_on_turn_zero_only() {
    // Roll, then the tie-break draw (1 picks the second tied slot).
    assert_eq!(
        choose_with_pound(FIRST_TURN, &[BELOW_THRESHOLD, 0]),
        EnemyAction::Move(0)
    );
    assert_eq!(
        choose_with_pound(FIRST_TURN, &[BELOW_THRESHOLD, 1]),
        EnemyAction::Move(1)
    );
    // At 102 Agility is the sole highest score, whatever the tie-break says.
    assert_eq!(
        choose_with_pound(FIRST_TURN, &[AT_THRESHOLD, 0]),
        EnemyAction::Move(1)
    );
    // Later turns draw no setup roll: only the tie-break remains.
    assert_eq!(choose_with_pound(SECOND_TURN, &[0]), EnemyAction::Move(0));
    assert_eq!(choose_with_pound(SECOND_TURN, &[1]), EnemyAction::Move(1));
}
