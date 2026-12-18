//! `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638`-`:2647`) scoring the
//! direct Speed and accuracy drops: `EFFECT_SPEED_DOWN` (`:2659`),
//! `EFFECT_ACCURACY_DOWN` (`:2662`) and `EFFECT_SPEED_DOWN_2` (`:2678`). On
//! global battle turn 0 one `if_random_less_than 80` roll
//! (`src/battle_ai_script_commands.c:663`-`:671`) adds 2 from a low byte of 80
//! or more; on any later turn the script ends before its draw. The script
//! compares no speeds, so it never adds a speed-tie draw.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_viability, MoveScores, ScoreableEffect, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const UNCHANGED: i8 = 100;
const BONUS: i8 = 102;
const SCREENED_PENALTY: i8 = 90;
const SCREENED_BONUS: i8 = 92;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

/// `Random() % 256 < 80` skips the bonus.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;
const MAX_LOW_BYTE: u16 = 255;
/// 0x0150 reads as its low byte 0x50 = 80.
const HIGH_BITS_AT_THRESHOLD: u16 = 0x0150;
/// `AI_CV_SpeedDown`'s bonus roll: a low byte of 70 or more adds 2.
const SPEED_VIABILITY_BONUS_ROLL: u16 = 70;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const NINJASK: SpeciesId = SpeciesId(302);
const SPEAROW: SpeciesId = SpeciesId(21);
const REGIROCK: SpeciesId = SpeciesId(401);

/// String Shot is `EFFECT_SPEED_DOWN`; Scary Face and Cotton Spore are
/// `EFFECT_SPEED_DOWN_2`.
const SPEED_DROPS: [MoveId; 3] = [
    MoveId::STRING_SHOT,
    MoveId::SCARY_FACE,
    MoveId::COTTON_SPORE,
];
/// Every move with `EFFECT_ACCURACY_DOWN`.
const ACCURACY_DROPS: [MoveId; 4] = [
    MoveId::SAND_ATTACK,
    MoveId::SMOKESCREEN,
    MoveId::KINESIS,
    MoveId::FLASH,
];

fn named_moves() -> impl Iterator<Item = MoveId> {
    SPEED_DROPS.into_iter().chain(ACCURACY_DROPS)
}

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
fn the_named_moves_carry_the_effects_the_roll_covers() {
    let dex = Dex::new();
    for (moves, effects) in [
        (
            &SPEED_DROPS[..],
            [MoveEffect::SPEED_DOWN, MoveEffect::SPEED_DOWN_2],
        ),
        (
            &ACCURACY_DROPS[..],
            [MoveEffect::ACCURACY_DOWN, MoveEffect::ACCURACY_DOWN],
        ),
    ] {
        for &move_id in moves {
            let effect = dex.move_data(move_id).unwrap().effect;
            assert!(effects.contains(&effect), "{move_id:?}");
        }
    }
}

#[test]
fn turn_zero_spends_one_draw_and_adds_two_from_a_low_byte_of_eighty() {
    for move_id in named_moves() {
        assert_eq!(setup_score(move_id, FIRST_TURN, &[0]), UNCHANGED);
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[BELOW_THRESHOLD]),
            UNCHANGED
        );
        assert_eq!(setup_score(move_id, FIRST_TURN, &[AT_THRESHOLD]), BONUS);
        assert_eq!(setup_score(move_id, FIRST_TURN, &[MAX_LOW_BYTE]), BONUS);
    }
}

#[test]
fn only_the_low_byte_of_the_draw_counts() {
    for move_id in named_moves() {
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[HIGH_BITS_AT_THRESHOLD]),
            BONUS
        );
        assert_eq!(setup_score(move_id, FIRST_TURN, &[0x0100]), UNCHANGED);
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[0x0100 + BELOW_THRESHOLD]),
            UNCHANGED
        );
    }
}

#[test]
fn later_global_turns_add_nothing_and_draw_nothing() {
    for move_id in named_moves() {
        for turn in [SECOND_TURN, 2, 100, LATE_TURN] {
            assert_eq!(
                setup_score(move_id, turn, &[]),
                UNCHANGED,
                "{move_id:?} turn {turn}"
            );
        }
    }
}

/// Scores `AI_CheckBadMove` then the setup roll against `target`, with the
/// user at neutral stages.
fn bad_move_then_setup(move_id: MoveId, target: &BattlePokemon, roll: u16) -> i8 {
    let dex = Dex::new();
    let user = mon(MUDKIP, &[move_id]);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([roll]));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&dex, &mut scores, 0, move_id, &user, target).unwrap();
    score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

fn target_with_stage(stat: ChangedStat, offset: i8) -> BattlePokemon {
    let mut target = mon(TREECKO, &[MoveId::POUND]);
    set_stage(&mut target, stat, StatStage::new(offset).unwrap());
    target
}

/// With the target's stat already at -6, `AI_CBM_SpeedDown` / `AI_CBM_AccDown`
/// (-10) runs first and the setup bonus accumulates on top of it.
#[test]
fn the_bonus_accumulates_on_the_bad_move_penalty_at_the_floor() {
    for (moves, stat) in [
        (&SPEED_DROPS[..], ChangedStat::Speed),
        (&ACCURACY_DROPS[..], ChangedStat::Accuracy),
    ] {
        let target = target_with_stage(stat, StatStage::MIN.offset());
        for &move_id in moves {
            assert_eq!(
                bad_move_then_setup(move_id, &target, BELOW_THRESHOLD),
                SCREENED_PENALTY,
                "{move_id:?}"
            );
            assert_eq!(
                bad_move_then_setup(move_id, &target, AT_THRESHOLD),
                SCREENED_BONUS,
                "{move_id:?}"
            );
        }
    }
}

/// Speed Boost, Keen Eye and Clear Body keep their `AI_CheckBadMove` screens,
/// and the setup bonus still lands on top; a target without the ability is the
/// control.
#[test]
fn the_ability_screens_still_apply_and_the_bonus_stacks_on_them() {
    let cases = [
        (SPEED_DROPS.to_vec(), NINJASK, AbilityId::SPEED_BOOST),
        (ACCURACY_DROPS.to_vec(), SPEAROW, AbilityId::KEEN_EYE),
        (SPEED_DROPS.to_vec(), REGIROCK, AbilityId::CLEAR_BODY),
        (ACCURACY_DROPS.to_vec(), REGIROCK, AbilityId::CLEAR_BODY),
    ];
    for (moves, species, ability) in cases {
        let screened = mon(species, &[MoveId::POUND]);
        assert_eq!(screened.ability(), ability);
        for move_id in moves {
            assert_eq!(
                bad_move_then_setup(move_id, &screened, BELOW_THRESHOLD),
                SCREENED_PENALTY,
                "{move_id:?} vs {ability:?}"
            );
            assert_eq!(
                bad_move_then_setup(move_id, &screened, AT_THRESHOLD),
                SCREENED_BONUS,
                "{move_id:?} vs {ability:?}"
            );
            let control = mon(TREECKO, &[MoveId::POUND]);
            assert_eq!(
                bad_move_then_setup(move_id, &control, BELOW_THRESHOLD),
                UNCHANGED,
                "{move_id:?} control"
            );
            assert_eq!(
                bad_move_then_setup(move_id, &control, AT_THRESHOLD),
                BONUS,
                "{move_id:?} control"
            );
        }
    }
}

/// The viability roll and the setup roll are two draws in flag order, each
/// with its own threshold: String Shot against a faster Treecko takes the
/// viability bonus from a low byte of 70 and the setup bonus from 80.
#[test]
fn the_viability_draw_stays_separate_from_the_setup_draw() {
    let dex = Dex::new();
    let user = mon(MUDKIP, &[MoveId::STRING_SHOT]);
    let target = mon(TREECKO, &[MoveId::POUND]);
    assert!(user.speed_for_turn_order() < target.speed_for_turn_order());
    for (viability_roll, setup_roll, expected) in [
        (SPEED_VIABILITY_BONUS_ROLL - 1, BELOW_THRESHOLD, UNCHANGED),
        (SPEED_VIABILITY_BONUS_ROLL, BELOW_THRESHOLD, UNCHANGED + 2),
        (SPEED_VIABILITY_BONUS_ROLL - 1, AT_THRESHOLD, UNCHANGED + 2),
        (SPEED_VIABILITY_BONUS_ROLL, AT_THRESHOLD, UNCHANGED + 4),
    ] {
        let mut rng = SequenceRng::new(
            [0; MAX_MON_MOVES]
                .into_iter()
                .chain([viability_roll, setup_roll]),
        );
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_viability(
            &dex,
            &mut scores,
            0,
            MoveId::STRING_SHOT,
            &user,
            &target,
            &mut rng,
        )
        .unwrap();
        score_first_turn_setup(
            &dex,
            &mut scores,
            0,
            MoveId::STRING_SHOT,
            FIRST_TURN,
            &mut rng,
        )
        .unwrap();
        assert_eq!(
            scores.values[0], expected,
            "viability {viability_roll} setup {setup_roll}"
        );
        rng.assert_exhausted();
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
    for move_id in named_moves() {
        for mask in 0_u8..16 {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags_for(mask)),
                Ok(()),
                "{move_id:?} mask {mask:#06b}"
            );
        }
    }
}

#[test]
fn the_unused_two_stage_accuracy_drop_stays_refused_under_setup() {
    let scoreable = ScoreableEffect::from_raw(MoveEffect::ACCURACY_DOWN_2).unwrap();
    assert!(!scoreable.rolls_first_turn_setup());
    for flags in [
        AiFlags::SETUP_FIRST_TURN,
        AiFlags::CHECK_VIABILITY.union(AiFlags::SETUP_FIRST_TURN),
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
    ] {
        assert!(!scoreable.supported_by(flags), "{flags:?}");
    }
    for move_id in named_moves() {
        let scoreable = ScoreableEffect::from_raw(Dex::new().move_data(move_id).unwrap().effect)
            .expect("a named move is scoreable");
        assert!(scoreable.rolls_first_turn_setup(), "{move_id:?}");
    }
    // A damaging move with a Speed secondary is absent from the roll list
    // (`EFFECT_SPEED_DOWN_HIT` is not among `:2649`-`:2693`): it draws nothing.
    assert_eq!(setup_score(MoveId::ICY_WIND, FIRST_TURN, &[]), UNCHANGED);
}

/// A slower sole user against Treecko. Rolls run in flag order after the four
/// initialisation draws: `AI_CV_SpeedDown` rolls once for a faster target (the
/// accuracy drop rolls nothing at full health and neutral stages), the setup
/// script once on turn 0, and the final tie-break once.
#[test]
fn the_chooser_spends_exactly_the_draws_each_enabled_script_takes() {
    for move_id in named_moves() {
        let viability_per_script = usize::from(SPEED_DROPS.contains(&move_id));
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            for (turn, turn_setup_draws) in [(FIRST_TURN, 1), (SECOND_TURN, 0), (LATE_TURN, 0)] {
                let viability_draws = if flags.contains(AiFlags::CHECK_VIABILITY) {
                    viability_per_script
                } else {
                    0
                };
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
                let context = format!("{move_id:?} mask {mask:#06b} turn {turn}");
                assert_eq!(action, EnemyAction::Move(0), "{context}");
                assert_eq!(rng.draws(), expected_draws, "{context}");
                rng.assert_exhausted();
            }
        }
    }
}

/// The setup script compares no speeds, so a speed tie adds no draw: Treecko
/// against Treecko under `SETUP_FIRST_TURN` alone spends the setup roll and the
/// tie-break only.
#[test]
fn a_speed_tie_adds_no_setup_draw() {
    for move_id in [MoveId::STRING_SHOT, MoveId::SAND_ATTACK] {
        let user = mon(TREECKO, &[move_id]);
        let target = mon(TREECKO, &[MoveId::POUND]);
        assert_eq!(user.speed_for_turn_order(), target.speed_for_turn_order());
        let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([AT_THRESHOLD, 0]));
        let action = choose_trainer_action(
            &Dex::new(),
            &user,
            &target,
            AiFlags::SETUP_FIRST_TURN,
            FIRST_TURN,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(0), "{move_id:?}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 2, "{move_id:?}");
        rng.assert_exhausted();
    }
}

/// `move_id` beside Pound, which `AI_SetupFirstTurn` neither lists nor draws
/// for: a 79 leaves both at 100 for the tie-break, an 80 lifts the drop to 102.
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
    assert_eq!(rng.draws(), MAX_MON_MOVES + script.len(), "{move_id:?}");
    rng.assert_exhausted();
    action
}

#[test]
fn the_setup_bonus_decides_the_chosen_move_on_turn_zero_only() {
    for move_id in named_moves() {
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
        assert_eq!(
            choose_with_pound(move_id, FIRST_TURN, &[AT_THRESHOLD, 0]),
            EnemyAction::Move(1),
            "{move_id:?}"
        );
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
