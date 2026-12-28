//! Defensive boosts in `AI_SetupFirstTurn` (`data/battle_ai_scripts.s:2638`-`:2647`):
//! Defense Up (`:2651`), Defense Up 2 (`:2670`) and Special Defense Up 2 (`:2666`, `:2673`).

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_viability, MoveScores, ScoreableEffect, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::ensure_move_playable;
use crate::dex::Dex;
use crate::error::BattleError;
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
const CAPPED_PENALTY_AND_BONUS: i8 = 92;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

/// `Random() % 256 < 80` skips the setup bonus.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);

/// Each move, its effect and the stat it raises.
const NAMED_MOVES: [(MoveId, MoveEffect, ChangedStat); 6] = [
    (MoveId::HARDEN, MoveEffect::DEFENSE_UP, ChangedStat::Defense),
    (
        MoveId::WITHDRAW,
        MoveEffect::DEFENSE_UP,
        ChangedStat::Defense,
    ),
    (
        MoveId::BARRIER,
        MoveEffect::DEFENSE_UP_2,
        ChangedStat::Defense,
    ),
    (
        MoveId::ACID_ARMOR,
        MoveEffect::DEFENSE_UP_2,
        ChangedStat::Defense,
    ),
    (
        MoveId::IRON_DEFENSE,
        MoveEffect::DEFENSE_UP_2,
        ChangedStat::Defense,
    ),
    (
        MoveId::AMNESIA,
        MoveEffect::SPECIAL_DEFENSE_UP_2,
        ChangedStat::SpDefense,
    ),
];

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

/// Amnesia's `AI_CV_SpDefUp` is not ported.
fn is_admitted(move_id: MoveId, flags: AiFlags) -> bool {
    move_id != MoveId::AMNESIA || !flags.contains(AiFlags::CHECK_VIABILITY)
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
fn the_named_moves_carry_the_three_defensive_effects() {
    let dex = Dex::new();
    for (move_id, effect, _) in NAMED_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            effect,
            "{move_id:?}"
        );
    }
}

#[test]
fn turn_zero_spends_one_draw_and_adds_two_from_a_low_byte_of_eighty() {
    for (move_id, _, _) in NAMED_MOVES {
        for (roll, expected) in [
            (0, UNCHANGED),
            (BELOW_THRESHOLD, UNCHANGED),
            (AT_THRESHOLD, BONUS),
            (255, BONUS),
            // Only the low byte counts: 0x4F = 79 and 0x50 = 80.
            (0x014f, UNCHANGED),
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
                "{move_id:?} {turn}"
            );
        }
    }
}

#[test]
fn the_bonus_accumulates_on_the_bad_move_penalty_at_a_capped_stage() {
    let dex = Dex::new();
    let target = mon(TREECKO, &[MoveId::POUND]);
    for (move_id, _, stat) in NAMED_MOVES {
        let mut user = mon(MUDKIP, &[move_id]);
        set_stage(&mut user, stat, StatStage::MAX);
        for (turn, rolls, expected) in [
            (FIRST_TURN, &[BELOW_THRESHOLD][..], CAPPED_PENALTY),
            (FIRST_TURN, &[AT_THRESHOLD][..], CAPPED_PENALTY_AND_BONUS),
            (SECOND_TURN, &[][..], CAPPED_PENALTY),
        ] {
            let mut rng =
                SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
            let mut scores = MoveScores::initialize(&user, &mut rng);
            score_bad_move(&dex, &mut scores, 0, move_id, &user, &target).unwrap();
            score_first_turn_setup(&dex, &mut scores, 0, move_id, turn, &mut rng).unwrap();
            assert_eq!(rng.draws(), MAX_MON_MOVES + rolls.len(), "{move_id:?}");
            rng.assert_exhausted();
            assert_eq!(scores.values[0], expected, "{move_id:?} turn {turn}");
        }
    }
}

/// `AI_CV_DefenseUp` at full HP draws its 128 and 200 gates before the setup roll.
#[test]
fn the_setup_roll_follows_the_two_defense_up_viability_draws() {
    let dex = Dex::new();
    let target = mon(TREECKO, &[MoveId::POUND]);
    for (move_id, _, _) in NAMED_MOVES
        .into_iter()
        .filter(|&(_, effect, _)| effect != MoveEffect::SPECIAL_DEFENSE_UP_2)
    {
        let user = mon(MUDKIP, &[move_id]);
        for (bonus_roll, setup_roll, expected) in [
            (127, BELOW_THRESHOLD, 100),
            (127, AT_THRESHOLD, 102),
            (128, BELOW_THRESHOLD, 102),
            (128, AT_THRESHOLD, 104),
        ] {
            let mut rng = SequenceRng::new(
                [0; MAX_MON_MOVES]
                    .into_iter()
                    .chain([bonus_roll, 199, setup_roll]),
            );
            let mut scores = MoveScores::initialize(&user, &mut rng);
            score_viability(
                &dex,
                &mut scores,
                0,
                move_id,
                &user,
                &target,
                MOVE_NONE,
                &mut rng,
            )
            .unwrap();
            assert_eq!(rng.draws(), MAX_MON_MOVES + 2, "{move_id:?}");
            score_first_turn_setup(&dex, &mut scores, 0, move_id, FIRST_TURN, &mut rng).unwrap();
            assert_eq!(rng.draws(), MAX_MON_MOVES + 3, "{move_id:?}");
            rng.assert_exhausted();
            assert_eq!(scores.values[0], expected, "{move_id:?} {bonus_roll}");
        }
    }
}

#[test]
fn admission_and_playability_follow_the_enabled_scripts() {
    let dex = Dex::new();
    for (move_id, _, _) in NAMED_MOVES {
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            let expected = if is_admitted(move_id, flags) {
                Ok(())
            } else {
                Err(BattleError::UnscoreableMoveEffect(move_id))
            };
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                expected,
                "{move_id:?} mask {mask:#06b}"
            );
            assert_eq!(
                ensure_move_playable(&dex, move_id, flags),
                expected,
                "{move_id:?} mask {mask:#06b}"
            );
        }
    }
}

/// Minimize, the two-stage evasion raise, one-stage Special
/// Defense and the paired boosts are listed upstream but their setup rolls are
/// not ported.
#[test]
fn neighbouring_boosts_stay_refused_under_setup_first_turn() {
    let dex = Dex::new();
    for flags in [
        AiFlags::SETUP_FIRST_TURN,
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::DEFENSE_CURL, flags),
            Ok(()),
            "{flags:?}"
        );
        for move_id in [
            MoveId::MINIMIZE,
            MoveId::COSMIC_POWER,
            MoveId::BULK_UP,
            MoveId::CALM_MIND,
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Err(BattleError::UnscoreableMoveEffect(move_id)),
                "{move_id:?} {flags:?}"
            );
        }
        // No shipped move carries these.
        for effect in [MoveEffect::SPECIAL_DEFENSE_UP, MoveEffect::EVASION_UP_2] {
            assert!(
                ScoreableEffect::from_raw(effect).is_none_or(|row| !row.supported_by(flags)),
                "{effect:?} {flags:?}"
            );
        }
    }
}

/// Chooses for a full-HP, neutral-stage Mudkip against Treecko, asserting the
/// draws are exactly `script`.
fn choose(moves: &[MoveId], flags: AiFlags, turn: u8, script: &[u16]) -> EnemyAction {
    let mut rng = SequenceRng::new(script.iter().copied());
    let action = choose_trainer_action(
        &Dex::new(),
        &mon(MUDKIP, moves),
        &mon(TREECKO, &[MoveId::POUND]),
        flags,
        turn,
        MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), script.len(), "{moves:?} {flags:?} turn {turn}");
    rng.assert_exhausted();
    action
}

#[test]
fn every_flag_combination_spends_exactly_its_draws_or_refuses_without_drawing() {
    for (move_id, _, _) in NAMED_MOVES {
        for mask in 0_u8..16 {
            let flags = flags_for(mask);
            for turn in [FIRST_TURN, SECOND_TURN] {
                if !is_admitted(move_id, flags) {
                    let mut rng = SequenceRng::new([]);
                    assert_eq!(
                        choose_trainer_action(
                            &Dex::new(),
                            &mon(MUDKIP, &[move_id]),
                            &mon(TREECKO, &[MoveId::POUND]),
                            flags,
                            turn,
                            MOVE_NONE,
                            &mut rng,
                        ),
                        Err(BattleError::UnscoreableMoveEffect(move_id)),
                        "{move_id:?} mask {mask:#06b} turn {turn}"
                    );
                    assert_eq!(rng.draws(), 0);
                    continue;
                }
                // Simulated damage, viability gates, setup roll, tie-break.
                let mut script = vec![0; MAX_MON_MOVES];
                if flags.contains(AiFlags::CHECK_VIABILITY) {
                    script.extend([127, 199]);
                }
                if flags.contains(AiFlags::SETUP_FIRST_TURN) && turn == FIRST_TURN {
                    script.push(AT_THRESHOLD);
                }
                script.push(0);
                assert_eq!(
                    choose(&[move_id], flags, turn, &script),
                    EnemyAction::Move(0),
                    "{move_id:?} mask {mask:#06b} turn {turn}"
                );
            }
        }
    }
}

#[test]
fn the_setup_bonus_decides_the_chosen_move_on_turn_zero_only() {
    for (move_id, _, _) in NAMED_MOVES {
        for flags in [
            AiFlags::SETUP_FIRST_TURN,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
        ] {
            // The setup roll, if any, then the tie-break (1 picks the second tied slot).
            for (turn, rolls, slot) in [
                (FIRST_TURN, &[BELOW_THRESHOLD, 0][..], 0),
                (FIRST_TURN, &[BELOW_THRESHOLD, 1][..], 1),
                (FIRST_TURN, &[AT_THRESHOLD, 0][..], 1),
                (FIRST_TURN, &[AT_THRESHOLD, 1][..], 1),
                (SECOND_TURN, &[0][..], 0),
                (SECOND_TURN, &[1][..], 1),
            ] {
                let script = [&[0; MAX_MON_MOVES][..], rolls].concat();
                assert_eq!(
                    choose(&[MoveId::POUND, move_id], flags, turn, &script),
                    EnemyAction::Move(slot),
                    "{move_id:?} {flags:?} turn {turn} {rolls:?}"
                );
            }
        }
    }
}

#[test]
fn each_usable_slot_rolls_separately() {
    let script = [0, 0, 0, 0, BELOW_THRESHOLD, AT_THRESHOLD, 0];
    assert_eq!(
        choose(
            &[MoveId::HARDEN, MoveId::WITHDRAW],
            AiFlags::SETUP_FIRST_TURN,
            FIRST_TURN,
            &script
        ),
        EnemyAction::Move(1)
    );
}
