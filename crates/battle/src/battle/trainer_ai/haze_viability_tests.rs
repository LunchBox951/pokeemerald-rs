//! `AI_CV_Haze` (`data/battle_ai_scripts.s:674`, `:1247`-`:1282`): two ordered
//! sections, each rolling `if_random_less_than 50` on the low byte of
//! `Random()` (`src/battle_ai_script_commands.c:663`-`:671`).
//!
//! Upstream compares raw stages (`0..=12`, neutral `6`); the crate stores the
//! signed offset, so raw 9 is offset +3, raw 8 is +2, raw 4 is -2 and raw 3 is -3.
//! `AI_CheckBadMove`'s `AI_CBM_Haze` is not ported, so `CHECK_BAD_MOVE` refuses
//! the move.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_try_to_faint, score_viability, MoveScores,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const INIT_DRAWS: usize = MAX_MON_MOVES;
const UNCHANGED: i8 = 100;

/// Raw 9 and raw 3: the first stages that satisfy "more than 8" and "less than 4".
const RAISED: i8 = 3;
const LOWERED: i8 = -3;
/// Raw 8 and raw 4: the last stages that do not.
const NOT_RAISED: i8 = 2;
const NOT_LOWERED: i8 = -2;

/// Low byte 49 is below the threshold of 50; 50 is not.
const BELOW: u16 = 49;
const AT: u16 = 50;
/// Only the low byte of the draw counts.
const HIGH_BITS: u16 = 256;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
/// Ground/Dragon: Ice damage is quadruple.
const FLYGON: SpeciesId = SpeciesId(334);

const SECTION_ONE_STATS_USER: [ChangedStat; 5] = [
    ChangedStat::Attack,
    ChangedStat::Defense,
    ChangedStat::SpAttack,
    ChangedStat::SpDefense,
    ChangedStat::Evasion,
];
const SECTION_ONE_STATS_TARGET: [ChangedStat; 5] = [
    ChangedStat::Attack,
    ChangedStat::Defense,
    ChangedStat::SpAttack,
    ChangedStat::SpDefense,
    ChangedStat::Accuracy,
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

fn staged(mut pokemon: BattlePokemon, stat: ChangedStat, offset: i8) -> BattlePokemon {
    set_stage(&mut pokemon, stat, StatStage::new(offset).unwrap());
    pokemon
}

fn user() -> BattlePokemon {
    mon(TREECKO, &[MoveId::HAZE])
}

fn target() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::POUND])
}

/// Scores Haze in slot 0 after the initialisation draws, requiring exactly the
/// scripted `rolls` to be drawn and consumed.
fn score(user: &BattlePokemon, target: &BattlePokemon, rolls: &[u16]) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(user, &mut rng);
    assert_eq!(rng.draws(), INIT_DRAWS);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::HAZE,
        user,
        target,
        &mut rng,
    )
    .unwrap();
    assert_eq!(
        rng.draws(),
        INIT_DRAWS + rolls.len(),
        "must draw exactly {} roll(s)",
        rolls.len()
    );
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_move_carries_the_haze_effect() {
    assert_eq!(
        Dex::new().move_data(MoveId::HAZE).unwrap().effect,
        assets::MoveEffect::HAZE
    );
}

#[test]
fn neutral_stages_skip_the_first_section_and_roll_the_second_for_minus_one() {
    assert_eq!(score(&user(), &target(), &[BELOW]), UNCHANGED);
    assert_eq!(score(&user(), &target(), &[AT]), UNCHANGED - 1);
    assert_eq!(score(&user(), &target(), &[u16::MAX]), UNCHANGED - 1);
}

#[test]
fn a_user_stage_above_raw_8_in_the_first_subset_rolls_for_minus_three() {
    for stat in SECTION_ONE_STATS_USER {
        let user = staged(user(), stat, RAISED);
        assert_eq!(
            score(&user, &target(), &[BELOW, BELOW]),
            UNCHANGED,
            "{stat:?}"
        );
        assert_eq!(
            score(&user, &target(), &[AT, BELOW]),
            UNCHANGED - 3,
            "{stat:?}"
        );
        assert_eq!(
            score(&user, &target(), &[BELOW, AT]),
            UNCHANGED - 1,
            "{stat:?}"
        );
        assert_eq!(
            score(&user, &target(), &[AT, AT]),
            UNCHANGED - 4,
            "{stat:?}"
        );
    }
}

#[test]
fn a_target_stage_below_raw_4_in_the_first_subset_rolls_for_minus_three() {
    for stat in SECTION_ONE_STATS_TARGET {
        let target = staged(target(), stat, LOWERED);
        assert_eq!(
            score(&user(), &target, &[BELOW, BELOW]),
            UNCHANGED,
            "{stat:?}"
        );
        assert_eq!(
            score(&user(), &target, &[AT, BELOW]),
            UNCHANGED - 3,
            "{stat:?}"
        );
        assert_eq!(
            score(&user(), &target, &[BELOW, AT]),
            UNCHANGED - 1,
            "{stat:?}"
        );
        assert_eq!(
            score(&user(), &target, &[AT, AT]),
            UNCHANGED - 4,
            "{stat:?}"
        );
    }
}

#[test]
fn a_target_stage_above_raw_8_in_the_second_subset_rolls_for_plus_three() {
    for stat in SECTION_ONE_STATS_USER {
        let target = staged(target(), stat, RAISED);
        assert_eq!(score(&user(), &target, &[BELOW]), UNCHANGED, "{stat:?}");
        assert_eq!(score(&user(), &target, &[AT]), UNCHANGED + 3, "{stat:?}");
    }
}

#[test]
fn a_user_stage_below_raw_4_in_the_second_subset_rolls_for_plus_three() {
    for stat in SECTION_ONE_STATS_TARGET {
        let user = staged(user(), stat, LOWERED);
        assert_eq!(score(&user, &target(), &[BELOW]), UNCHANGED, "{stat:?}");
        assert_eq!(score(&user, &target(), &[AT]), UNCHANGED + 3, "{stat:?}");
    }
}

#[test]
fn speed_is_in_neither_section() {
    for offset in [-6, RAISED, LOWERED, 6] {
        let user = staged(user(), ChangedStat::Speed, offset);
        let target = staged(target(), ChangedStat::Speed, offset);
        assert_eq!(
            score(&user, &target, &[AT]),
            UNCHANGED - 1,
            "offset {offset}"
        );
    }
}

#[test]
fn each_section_ignores_the_stat_its_sibling_tests_instead() {
    // Section one reads the user's Evasion and the target's Accuracy; section two
    // reads the target's Evasion and the user's Accuracy.
    let first_section_misses = [
        // The user's Accuracy raised and the target's Evasion lowered.
        (
            staged(user(), ChangedStat::Accuracy, RAISED),
            staged(target(), ChangedStat::Evasion, LOWERED),
        ),
        // The user's Evasion lowered and the target's Accuracy raised.
        (
            staged(user(), ChangedStat::Evasion, LOWERED),
            staged(target(), ChangedStat::Accuracy, RAISED),
        ),
    ];
    for (user, target) in first_section_misses {
        assert_eq!(score(&user, &target, &[AT]), UNCHANGED - 1);
    }
}

#[test]
fn stages_at_raw_8_and_raw_4_do_not_satisfy_either_section() {
    for stat in SECTION_ONE_STATS_USER {
        let target = staged(target(), stat, NOT_RAISED);
        assert_eq!(score(&user(), &target, &[AT]), UNCHANGED - 1, "{stat:?}");
        let user = staged(self::user(), stat, NOT_RAISED);
        assert_eq!(
            score(&user, &self::target(), &[AT]),
            UNCHANGED - 1,
            "{stat:?}"
        );
    }
    for stat in SECTION_ONE_STATS_TARGET {
        let target = staged(target(), stat, NOT_LOWERED);
        assert_eq!(score(&user(), &target, &[AT]), UNCHANGED - 1, "{stat:?}");
        let user = staged(self::user(), stat, NOT_LOWERED);
        assert_eq!(
            score(&user, &self::target(), &[AT]),
            UNCHANGED - 1,
            "{stat:?}"
        );
    }
}

#[test]
fn both_sections_act_when_the_user_is_raised_and_lowered() {
    let user = staged(
        staged(user(), ChangedStat::Attack, RAISED),
        ChangedStat::Accuracy,
        LOWERED,
    );
    assert_eq!(score(&user, &target(), &[BELOW, BELOW]), UNCHANGED);
    assert_eq!(score(&user, &target(), &[AT, BELOW]), UNCHANGED - 3);
    assert_eq!(score(&user, &target(), &[BELOW, AT]), UNCHANGED + 3);
    assert_eq!(score(&user, &target(), &[AT, AT]), UNCHANGED);
}

#[test]
fn both_sections_act_when_the_target_is_lowered_and_raised() {
    let target = staged(
        staged(target(), ChangedStat::Defense, LOWERED),
        ChangedStat::Evasion,
        RAISED,
    );
    assert_eq!(score(&user(), &target, &[AT, AT]), UNCHANGED);
    assert_eq!(score(&user(), &target, &[AT, BELOW]), UNCHANGED - 3);
    assert_eq!(score(&user(), &target, &[BELOW, AT]), UNCHANGED + 3);
}

#[test]
fn only_the_low_byte_of_each_roll_counts() {
    let user = staged(user(), ChangedStat::Attack, RAISED);
    assert_eq!(
        score(&user, &target(), &[HIGH_BITS + BELOW, HIGH_BITS + BELOW]),
        UNCHANGED
    );
    assert_eq!(
        score(&user, &target(), &[HIGH_BITS + AT, HIGH_BITS + AT]),
        UNCHANGED - 4
    );
    assert_eq!(score(&user, &target(), &[HIGH_BITS, HIGH_BITS]), UNCHANGED);
}

#[test]
fn against_a_neutral_target_try_to_faint_and_first_turn_setup_leave_haze_alone_without_a_draw() {
    let user = user();
    let target = target();
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_try_to_faint(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::HAZE,
        &user,
        &target,
        &mut rng,
    )
    .unwrap();
    score_first_turn_setup(&Dex::new(), &mut scores, 0, MoveId::HAZE, 0, &mut rng).unwrap();
    rng.assert_exhausted();
    assert_eq!(scores.values[0], UNCHANGED);
}

#[test]
fn try_to_faint_rolls_for_haze_only_against_a_quadruple_ice_target() {
    let user = user();
    let target = mon(FLYGON, &[MoveId::POUND]);
    let score = |roll: u16| {
        let mut rng = SequenceRng::new([0; INIT_DRAWS].into_iter().chain([roll]));
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_try_to_faint(
            &Dex::new(),
            &mut scores,
            0,
            MoveId::HAZE,
            &user,
            &target,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        scores.values[0]
    };
    assert_eq!(score(79), UNCHANGED);
    assert_eq!(score(80), UNCHANGED + 2);
}

#[test]
fn check_bad_move_refuses_haze_because_its_handler_is_not_ported() {
    let user = user();
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    assert_eq!(
        score_bad_move(&Dex::new(), &mut scores, 0, MoveId::HAZE, &user, &target()),
        Err(BattleError::UnscoreableMoveEffect(MoveId::HAZE))
    );
}

#[test]
fn admission_follows_every_scoring_flag_combination() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    assert_eq!(ensure_scoreable(&dex, MoveId::HAZE, AiFlags::NONE), Ok(()));
    for mask in 1_u8..16 {
        let flags = scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script));
        let expected = if flags.contains(AiFlags::CHECK_BAD_MOVE) {
            Err(BattleError::UnscoreableMoveEffect(MoveId::HAZE))
        } else {
            Ok(())
        };
        assert_eq!(
            ensure_scoreable(&dex, MoveId::HAZE, flags),
            expected,
            "mask {mask:#06b}"
        );
    }
}

#[test]
fn psych_up_stays_refused_under_check_viability() {
    assert_eq!(
        ensure_scoreable(&Dex::new(), MoveId::PSYCH_UP, AiFlags::CHECK_VIABILITY),
        Err(BattleError::UnscoreableMoveEffect(MoveId::PSYCH_UP))
    );
}

#[test]
fn the_chooser_spends_the_roll_and_the_tie_break_after_initialisation() {
    let enemy = mon(TREECKO, &[MoveId::HAZE, MoveId::POUND]);
    let player = target();
    let choose = |rolls: &[u16]| {
        let mut rng = SequenceRng::new([0; INIT_DRAWS].into_iter().chain(rolls.iter().copied()));
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &player,
            AiFlags::CHECK_VIABILITY,
            1,
            &mut rng,
        );
        rng.assert_exhausted();
        (action, rng.draws())
    };

    // A low roll keeps Haze tied with Pound, so the tie-break picks either slot.
    assert_eq!(
        choose(&[BELOW, 0]),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 2)
    );
    assert_eq!(
        choose(&[BELOW, 1]),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 2)
    );
    // A high roll costs Haze a point, so Pound wins whatever the tie-break says.
    for tie_break in [0, 1] {
        assert_eq!(
            choose(&[AT, tie_break]),
            (Ok(EnemyAction::Move(1)), INIT_DRAWS + 2)
        );
    }
}

#[test]
fn the_chooser_adds_the_first_sections_draw_when_it_applies() {
    let enemy = staged(
        mon(TREECKO, &[MoveId::HAZE, MoveId::POUND]),
        ChangedStat::Attack,
        RAISED,
    );
    let player = target();
    let choose = |rolls: &[u16]| {
        let mut rng = SequenceRng::new([0; INIT_DRAWS].into_iter().chain(rolls.iter().copied()));
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &player,
            AiFlags::CHECK_VIABILITY,
            1,
            &mut rng,
        );
        rng.assert_exhausted();
        (action, rng.draws())
    };

    // Two low rolls leave the tie; a high first roll costs three and Pound wins.
    assert_eq!(
        choose(&[BELOW, BELOW, 0]),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 3)
    );
    assert_eq!(
        choose(&[AT, BELOW, 0]),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 3)
    );
}

#[test]
fn a_flag_set_with_check_bad_move_refuses_haze_before_any_draw() {
    let enemy = mon(TREECKO, &[MoveId::HAZE, MoveId::POUND]);
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target(),
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
            1,
            &mut rng,
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::HAZE))
    );
    assert_eq!(rng.draws(), 0);
}
