//! `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638`-`:2647`) scoring the
//! direct paralysis moves (`EFFECT_PARALYZE`, listed at `:2685`) and the direct
//! confusion moves (`EFFECT_CONFUSE`, listed at `:2668`). On global battle turn
//! 0 one `if_random_less_than 80` roll
//! (`src/battle_ai_script_commands.c:663`-`:671`) adds 2 from a low byte of 80
//! or more; on any later turn the script ends before its draw.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_viability, MoveScores, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, Stats, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const MAX_HP: u32 = 100;
/// `AI_CV_Confuse` draws from 70% target HP down and `AI_CV_Paralyze`
/// discourages a user at or below it.
const HP_AT_THRESHOLD: u32 = 70;
const HP_ABOVE_THRESHOLD: u32 = 71;
const UNCHANGED: i8 = 100;
const BONUS: i8 = 102;
/// `AI_CBM_Paralyze` and the ability screens take 10.
const PENALTY: i8 = 90;
const PENALTY_AND_BONUS: i8 = 92;
/// An already-confused target takes only 5.
const CONFUSED_PENALTY: i8 = 95;
const CONFUSED_PENALTY_AND_BONUS: i8 = 97;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

/// `Random() % 256 < 80` skips the setup bonus.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;
const MAX_LOW_BYTE: u16 = 255;
/// 0x0150 reads as its low byte 0x50 = 80.
const HIGH_BITS_AT_THRESHOLD: u16 = 0x0150;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
/// Ground, Sand Veil only: Electric is chart-immune.
const SANDSHREW: SpeciesId = SpeciesId(27);
const GASTLY: SpeciesId = SpeciesId(92);
const MR_MIME: SpeciesId = SpeciesId(122);
/// Normal, Limber only.
const DITTO: SpeciesId = SpeciesId(132);
/// Normal, Own Tempo only.
const SPINDA: SpeciesId = SpeciesId(308);

const PARALYSIS_MOVES: [MoveId; 3] = [MoveId::THUNDER_WAVE, MoveId::STUN_SPORE, MoveId::GLARE];
const CONFUSION_MOVES: [MoveId; 3] = [MoveId::SUPERSONIC, MoveId::CONFUSE_RAY, MoveId::SWEET_KISS];

fn named_moves() -> impl Iterator<Item = MoveId> {
    PARALYSIS_MOVES.into_iter().chain(CONFUSION_MOVES)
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

/// A Pokemon with a 100 HP maximum, so its HP and HP percent coincide.
fn mon_at_hp(species: SpeciesId, moves: &[MoveId], hp: u32) -> BattlePokemon {
    let pokemon = mon(species, moves);
    let stats = Stats {
        max_hp: MAX_HP,
        ..pokemon.stats()
    };
    pokemon.with_cached_stats(stats, hp)
}

fn paralysed(species: SpeciesId) -> BattlePokemon {
    let mut target = mon(species, &[MoveId::POUND]);
    target.set_status1(Status1::Paralysed);
    target
}

fn confused(species: SpeciesId) -> BattlePokemon {
    let mut target = mon(species, &[MoveId::POUND]);
    target.volatiles_mut().set_confusion(3);
    target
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
fn the_named_moves_carry_the_two_direct_effects() {
    let dex = Dex::new();
    for move_id in PARALYSIS_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            MoveEffect::PARALYZE,
            "{move_id:?}"
        );
    }
    for move_id in CONFUSION_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            MoveEffect::CONFUSE,
            "{move_id:?}"
        );
    }
}

#[test]
fn turn_zero_spends_one_draw_and_adds_two_from_a_low_byte_of_eighty() {
    for move_id in named_moves() {
        for (roll, expected) in [
            (0, UNCHANGED),
            (BELOW_THRESHOLD, UNCHANGED),
            (AT_THRESHOLD, BONUS),
            (MAX_LOW_BYTE, BONUS),
            (HIGH_BITS_AT_THRESHOLD, BONUS),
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
    for move_id in named_moves() {
        for turn in [SECOND_TURN, LATE_TURN] {
            assert_eq!(
                setup_score(move_id, turn, &[]),
                UNCHANGED,
                "{move_id:?} turn {turn}"
            );
        }
    }
}

/// `AI_CheckBadMove` then `AI_SetupFirstTurn` on turn 0.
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

fn assert_scores_across_the_threshold(
    move_id: MoveId,
    target: &BattlePokemon,
    (below, at): (i8, i8),
) {
    assert_eq!(
        bad_move_then_setup(move_id, target, BELOW_THRESHOLD),
        below,
        "{move_id:?} against {target:?}"
    );
    assert_eq!(
        bad_move_then_setup(move_id, target, AT_THRESHOLD),
        at,
        "{move_id:?} against {target:?}"
    );
}

#[test]
fn the_bonus_accumulates_on_the_existing_status_penalty() {
    for move_id in PARALYSIS_MOVES {
        assert_scores_across_the_threshold(
            move_id,
            &paralysed(MUDKIP),
            (PENALTY, PENALTY_AND_BONUS),
        );
    }
    for move_id in CONFUSION_MOVES {
        assert_scores_across_the_threshold(
            move_id,
            &confused(MUDKIP),
            (CONFUSED_PENALTY, CONFUSED_PENALTY_AND_BONUS),
        );
    }
}

#[test]
fn the_immunity_and_ability_screens_still_precede_the_bonus() {
    let ditto = mon(DITTO, &[MoveId::POUND]);
    assert_eq!(ditto.ability(), AbilityId::LIMBER);
    for move_id in PARALYSIS_MOVES {
        assert_scores_across_the_threshold(move_id, &ditto, (PENALTY, PENALTY_AND_BONUS));
    }
    for (move_id, immune) in [(MoveId::THUNDER_WAVE, SANDSHREW), (MoveId::GLARE, GASTLY)] {
        assert_scores_across_the_threshold(
            move_id,
            &mon(immune, &[MoveId::POUND]),
            (PENALTY, PENALTY_AND_BONUS),
        );
    }

    let spinda = mon(SPINDA, &[MoveId::POUND]);
    assert_eq!(spinda.ability(), AbilityId::OWN_TEMPO);
    for move_id in CONFUSION_MOVES {
        assert_scores_across_the_threshold(move_id, &spinda, (PENALTY, PENALTY_AND_BONUS));
        assert_scores_across_the_threshold(
            move_id,
            &confused(SPINDA),
            (CONFUSED_PENALTY, CONFUSED_PENALTY_AND_BONUS),
        );
    }

    let mime = confused(MR_MIME);
    assert_eq!(mime.ability(), AbilityId::SOUNDPROOF);
    assert_scores_across_the_threshold(MoveId::SUPERSONIC, &mime, (PENALTY, PENALTY_AND_BONUS));
    assert_scores_across_the_threshold(
        MoveId::CONFUSE_RAY,
        &mime,
        (CONFUSED_PENALTY, CONFUSED_PENALTY_AND_BONUS),
    );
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
fn every_named_move_is_admitted_under_every_flag_combination() {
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

/// Swagger, Flatter, Teeter Dance, the paralysis-hit moves and Thunder gain no
/// admission, and Leech Seed's own setup roll stays unported.
#[test]
fn the_neighbouring_effects_stay_refused_under_setup_first_turn() {
    let dex = Dex::new();
    for move_id in [
        MoveId::SWAGGER,
        MoveId::FLATTER,
        MoveId::TEETER_DANCE,
        MoveId::BODY_SLAM,
        MoveId::THUNDER,
        MoveId::LEECH_SEED,
    ] {
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            if flags.contains(AiFlags::SETUP_FIRST_TURN) {
                assert_eq!(
                    ensure_scoreable(&dex, move_id, flags),
                    Err(BattleError::UnscoreableMoveEffect(move_id)),
                    "{move_id:?} mask {mask:#06b}"
                );
            }
        }
    }
}

/// A full-HP, slower sole user against a Treecko at 70% HP: with viability
/// enabled both `AI_CV_Paralyze` (faster target) and `AI_CV_Confuse` (70% HP)
/// take one draw, the setup script one on turn 0, and the final tie-break one.
#[test]
fn the_chooser_spends_exactly_the_draws_each_enabled_script_takes() {
    let target = mon_at_hp(TREECKO, &[MoveId::POUND], HP_AT_THRESHOLD);
    for move_id in named_moves() {
        let user = mon_at_hp(MUDKIP, &[move_id], MAX_HP);
        assert!(user.speed_for_turn_order() < target.speed_for_turn_order());
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            for (turn, turn_zero_draws) in [(FIRST_TURN, 1), (SECOND_TURN, 0), (LATE_TURN, 0)] {
                let viability_draws = usize::from(flags.contains(AiFlags::CHECK_VIABILITY));
                let setup_draws = if flags.contains(AiFlags::SETUP_FIRST_TURN) {
                    turn_zero_draws
                } else {
                    0
                };
                let expected_draws = MAX_MON_MOVES + viability_draws + setup_draws + 1;
                let mut rng = SequenceRng::new(vec![0; expected_draws]);
                let action = choose_trainer_action(
                    &Dex::new(),
                    &user,
                    &target,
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

/// Runs `AI_CheckViability` then `AI_SetupFirstTurn` on turn 0, asserting each
/// spends exactly its own rolls.
fn viability_then_setup(
    move_id: MoveId,
    user: &BattlePokemon,
    target: &BattlePokemon,
    viability_rolls: &[u16],
    setup_roll: u16,
) -> i8 {
    let dex = Dex::new();
    let mut rng = SequenceRng::new(
        [0; MAX_MON_MOVES]
            .into_iter()
            .chain(viability_rolls.iter().copied())
            .chain([setup_roll]),
    );
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(
        &dex,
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
        MAX_MON_MOVES + viability_rolls.len(),
        "{move_id:?} viability"
    );
    score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

/// `AI_CV_Paralyze` rolls 20 for +3 against a faster target and `AI_CV_Confuse`
/// rolls 128 for -1; the setup roll after it is a separate draw.
#[test]
fn the_viability_draw_stays_separate_from_the_setup_draw() {
    for move_id in PARALYSIS_MOVES {
        let user = mon_at_hp(MUDKIP, &[move_id], MAX_HP);
        let target = mon_at_hp(TREECKO, &[MoveId::POUND], MAX_HP);
        for (viability_roll, setup_roll, expected) in [
            (19, BELOW_THRESHOLD, 100),
            (19, AT_THRESHOLD, 102),
            (20, BELOW_THRESHOLD, 103),
            (20, AT_THRESHOLD, 105),
        ] {
            assert_eq!(
                viability_then_setup(move_id, &user, &target, &[viability_roll], setup_roll),
                expected,
                "{move_id:?} viability {viability_roll} setup {setup_roll}"
            );
        }
    }
    for move_id in CONFUSION_MOVES {
        let user = mon_at_hp(MUDKIP, &[move_id], MAX_HP);
        let target = mon_at_hp(TREECKO, &[MoveId::POUND], HP_AT_THRESHOLD);
        for (viability_roll, setup_roll, expected) in [
            (127, BELOW_THRESHOLD, 100),
            (127, AT_THRESHOLD, 102),
            (128, BELOW_THRESHOLD, 99),
            (128, AT_THRESHOLD, 101),
        ] {
            assert_eq!(
                viability_then_setup(move_id, &user, &target, &[viability_roll], setup_roll),
                expected,
                "{move_id:?} viability {viability_roll} setup {setup_roll}"
            );
        }
    }
}

/// Where the viability branch takes no roll (a slower target, or a target above
/// 70% HP) the setup script still takes its own.
#[test]
fn the_setup_draw_does_not_depend_on_a_viability_draw() {
    for move_id in PARALYSIS_MOVES {
        let user = mon_at_hp(TREECKO, &[move_id], MAX_HP);
        let target = mon_at_hp(MUDKIP, &[MoveId::POUND], MAX_HP);
        assert_eq!(
            viability_then_setup(move_id, &user, &target, &[], AT_THRESHOLD),
            BONUS,
            "{move_id:?}"
        );
    }
    for move_id in CONFUSION_MOVES {
        let user = mon_at_hp(MUDKIP, &[move_id], MAX_HP);
        let target = mon_at_hp(TREECKO, &[MoveId::POUND], HP_ABOVE_THRESHOLD);
        assert_eq!(
            viability_then_setup(move_id, &user, &target, &[], AT_THRESHOLD),
            BONUS,
            "{move_id:?}"
        );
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
    for move_id in named_moves() {
        // Setup roll, then the tie-break draw (1 picks the second tied slot).
        for (turn, script, slot) in [
            (FIRST_TURN, &[BELOW_THRESHOLD, 0][..], 0),
            (FIRST_TURN, &[BELOW_THRESHOLD, 1], 1),
            (FIRST_TURN, &[AT_THRESHOLD, 0], 1),
            (SECOND_TURN, &[0], 0),
            (SECOND_TURN, &[1], 1),
        ] {
            assert_eq!(
                choose_with_pound(move_id, turn, script),
                EnemyAction::Move(slot),
                "{move_id:?} turn {turn} {script:?}"
            );
        }
    }
}
