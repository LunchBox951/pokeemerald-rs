//! `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638`-`:2647`) scoring the
//! Special Defense and evasion drops: Fake Tears and Metal Sound
//! (`EFFECT_SPECIAL_DEFENSE_DOWN_2`, listed at `:2680`) and Sweet Scent
//! (`EFFECT_EVASION_DOWN`, listed at `:2663`). On global battle turn 0 one
//! `if_random_less_than 80` roll (`src/battle_ai_script_commands.c:663`-`:671`)
//! adds 2 from a low byte of 80 or more; on any later turn the script ends
//! before its draw.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_viability, MoveScores, ScoreableEffect, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, Stats, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const MAX_HP: u32 = 100;
const HURT_HP: u32 = 50;
const UNCHANGED: i8 = 100;
const BONUS: i8 = 102;
const CAPPED_PENALTY: i8 = 90;
const CAPPED_BONUS: i8 = 92;
const VIABILITY_PENALTY: i8 = 98;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

/// `Random() % 256 < 80` skips the setup bonus.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;
const MAX_LOW_BYTE: u16 = 255;
/// 0x0150 reads as its low byte 0x50 = 80.
const HIGH_BITS_AT_THRESHOLD: u16 = 0x0150;
/// `AI_CV_SpDefDown2` and `AI_CV_EvasionDown2` discourage from a low byte of 50.
const VIABILITY_BELOW_THRESHOLD: u16 = 49;
const VIABILITY_AT_THRESHOLD: u16 = 50;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const MR_MIME: SpeciesId = SpeciesId(122);

const FAKE_TEARS_AND_SWEET_SCENT: [MoveId; 2] = [MoveId::FAKE_TEARS, MoveId::SWEET_SCENT];
const NAMED_MOVES: [MoveId; 3] = [MoveId::FAKE_TEARS, MoveId::METAL_SOUND, MoveId::SWEET_SCENT];
const NAMED_MOVE_EFFECTS: [(MoveId, MoveEffect); 3] = [
    (MoveId::FAKE_TEARS, MoveEffect::SPECIAL_DEFENSE_DOWN_2),
    (MoveId::METAL_SOUND, MoveEffect::SPECIAL_DEFENSE_DOWN_2),
    (MoveId::SWEET_SCENT, MoveEffect::EVASION_DOWN),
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

/// A Pokemon with a 100 HP maximum, so its HP and HP percent coincide.
fn mon_at_hp(species: SpeciesId, moves: &[MoveId], hp: u32) -> BattlePokemon {
    let pokemon = mon(species, moves);
    let stats = Stats {
        max_hp: MAX_HP,
        ..pokemon.stats()
    };
    pokemon.with_cached_stats(stats, hp)
}

/// The stage each named move's target would be capped at.
fn capped_stat(move_id: MoveId) -> ChangedStat {
    if move_id == MoveId::SWEET_SCENT {
        ChangedStat::Evasion
    } else {
        ChangedStat::SpDefense
    }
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
    for (move_id, effect) in NAMED_MOVE_EFFECTS {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            effect,
            "{move_id:?}"
        );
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
    for move_id in NAMED_MOVES {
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
    for move_id in NAMED_MOVES {
        // The same fixture on turn 0 takes its one draw and scores the bonus.
        assert_eq!(
            setup_score(move_id, FIRST_TURN, &[AT_THRESHOLD]),
            BONUS,
            "{move_id:?} turn 0"
        );
        for turn in [SECOND_TURN, 2, 100, LATE_TURN] {
            assert_eq!(
                setup_score(move_id, turn, &[]),
                UNCHANGED,
                "{move_id:?} turn {turn}"
            );
        }
    }
}

/// With the target's stat already at -6, `AI_CBM_SpDefDown` or
/// `AI_CBM_EvasionDown` (-10) runs first and the setup bonus still
/// accumulates on top of it.
fn capped_score(move_id: MoveId, roll: u16) -> i8 {
    let dex = Dex::new();
    let user = mon(MUDKIP, &[move_id]);
    let mut target = mon(TREECKO, &[MoveId::POUND]);
    set_stage(&mut target, capped_stat(move_id), StatStage::MIN);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([roll]));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&dex, &mut scores, 0, move_id, &user, &target).unwrap();
    score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_bonus_accumulates_on_the_bad_move_penalty() {
    for move_id in NAMED_MOVES {
        assert_eq!(
            capped_score(move_id, BELOW_THRESHOLD),
            CAPPED_PENALTY,
            "{move_id:?}"
        );
        assert_eq!(
            capped_score(move_id, AT_THRESHOLD),
            CAPPED_BONUS,
            "{move_id:?}"
        );
    }
}

/// `AI_CheckBadMove` ends on Soundproof before its stage-floor guard, so Metal
/// Sound takes one -10 whatever the stage; the setup bonus still follows. Fake
/// Tears is not in the AI's Soundproof list.
#[test]
fn metal_sound_keeps_its_soundproof_handling() {
    let dex = Dex::new();
    let mime = mon(MR_MIME, &[MoveId::POUND]);
    assert_eq!(mime.ability(), assets::AbilityId::SOUNDPROOF);
    let mut capped_mime = mime.clone();
    set_stage(&mut capped_mime, ChangedStat::SpDefense, StatStage::MIN);

    for (target, label) in [(&mime, "neutral"), (&capped_mime, "capped")] {
        for (roll, expected) in [
            (BELOW_THRESHOLD, CAPPED_PENALTY),
            (AT_THRESHOLD, CAPPED_BONUS),
        ] {
            let user = mon(MUDKIP, &[MoveId::METAL_SOUND]);
            let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([roll]));
            let mut scores = MoveScores::initialize(&user, &mut rng);
            score_bad_move(&dex, &mut scores, 0, MoveId::METAL_SOUND, &user, target).unwrap();
            score_first_turn_setup(
                &dex,
                &mut scores,
                0,
                MoveId::METAL_SOUND,
                FIRST_TURN,
                &mut rng,
            )
            .unwrap();
            rng.assert_exhausted();
            assert_eq!(scores.values[0], expected, "{label} roll {roll}");
        }
    }

    let user = mon(MUDKIP, &[MoveId::FAKE_TEARS]);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&dex, &mut scores, 0, MoveId::FAKE_TEARS, &user, &mime).unwrap();
    assert_eq!(scores.values[0], UNCHANGED);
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

/// The named moves are admitted under every flag combination, while unported
/// list members, the two-stage evasion drop and the unused one-stage Special
/// Defense drop stay refused under `SETUP_FIRST_TURN`.
#[test]
fn admission_covers_exactly_the_named_effects_under_setup_first_turn() {
    let dex = Dex::new();
    for move_id in NAMED_MOVES {
        for mask in 0_u8..16 {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags_for(mask)),
                Ok(()),
                "{move_id:?} mask {mask:#06b}"
            );
        }
    }
    for flags in [
        AiFlags::SETUP_FIRST_TURN,
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
        AiFlags::CHECK_VIABILITY.union(AiFlags::SETUP_FIRST_TURN),
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::DEFENSE_CURL, flags),
            Ok(()),
            "{flags:?}"
        );
        for move_id in [MoveId::SWORDS_DANCE, MoveId::SAND_ATTACK, MoveId::MINIMIZE] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Err(BattleError::UnscoreableMoveEffect(move_id)),
                "{move_id:?} {flags:?}"
            );
        }
        for effect in [
            MoveEffect::EVASION_DOWN_2,
            MoveEffect::SPECIAL_DEFENSE_DOWN,
            MoveEffect::ACCURACY_DOWN_2,
        ] {
            assert!(
                ScoreableEffect::from_raw(effect).is_none_or(|row| !row.supported_by(flags)),
                "{effect:?} {flags:?}"
            );
        }
    }
}

/// A hurt, slower sole user against Treecko: `AI_CV_SpDefDown` and
/// `AI_CV_EvasionDown` take one draw (the user is under 70% HP), the setup
/// script one draw on turn 0, and the final tie-break one. Draws run in flag
/// order after the four initialisation draws.
#[test]
fn the_chooser_spends_exactly_the_draws_each_enabled_script_takes() {
    for move_id in NAMED_MOVES {
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            for (turn, turn_zero_draws) in [(FIRST_TURN, 1), (SECOND_TURN, 0), (LATE_TURN, 0)] {
                let viability_draws = usize::from(flags.contains(AiFlags::CHECK_VIABILITY));
                let setup_draws = if flags.contains(AiFlags::SETUP_FIRST_TURN) {
                    turn_zero_draws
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
                    &mon_at_hp(MUDKIP, &[move_id], HURT_HP),
                    &mon(TREECKO, &[MoveId::POUND]),
                    flags,
                    turn,
                    crate::pokemon::MOVE_NONE,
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

/// The viability draw (a hurt user takes `if_random_less_than 50`) and the
/// setup draw are separate: the first scores the discouragement, the second
/// the bonus.
#[test]
fn the_viability_draw_stays_separate_from_the_setup_draw() {
    let dex = Dex::new();
    for move_id in FAKE_TEARS_AND_SWEET_SCENT {
        for (viability_roll, setup_roll, expected) in [
            (VIABILITY_BELOW_THRESHOLD, BELOW_THRESHOLD, UNCHANGED),
            (VIABILITY_BELOW_THRESHOLD, AT_THRESHOLD, BONUS),
            (VIABILITY_AT_THRESHOLD, BELOW_THRESHOLD, VIABILITY_PENALTY),
            (VIABILITY_AT_THRESHOLD, AT_THRESHOLD, UNCHANGED),
        ] {
            let user = mon_at_hp(MUDKIP, &[move_id], HURT_HP);
            let target = mon_at_hp(TREECKO, &[MoveId::POUND], MAX_HP);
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
                move_id,
                &user,
                &target,
                crate::pokemon::MOVE_NONE,
                &mut rng,
            )
            .unwrap();
            assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "{move_id:?} viability");
            score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
            rng.assert_exhausted();
            assert_eq!(
                scores.values[0], expected,
                "{move_id:?} viability {viability_roll} setup {setup_roll}"
            );
        }
    }
}

/// A named move beside Pound, which `AI_SetupFirstTurn` neither lists nor
/// draws for: a 79 leaves both at 100 for the tie-break, an 80 lifts the named
/// move to 102.
fn choose_with_pound(move_id: MoveId, turn: u8, script: &[u16]) -> EnemyAction {
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(script.iter().copied()));
    let action = choose_trainer_action(
        &Dex::new(),
        &mon(MUDKIP, &[MoveId::POUND, move_id]),
        &mon(TREECKO, &[MoveId::POUND]),
        AiFlags::SETUP_FIRST_TURN,
        turn,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + script.len(), "{move_id:?}");
    rng.assert_exhausted();
    action
}

#[test]
fn the_setup_bonus_decides_the_chosen_move_on_turn_zero_only() {
    for move_id in NAMED_MOVES {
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
        // At 102 the named move is the sole highest score, whatever the
        // tie-break says.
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
