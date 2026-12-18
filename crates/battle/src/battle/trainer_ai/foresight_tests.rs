//! `AI_CBM_Foresight` (`data/battle_ai_scripts.s:166`, `:443`-`:445`) and
//! `AI_CV_Foresight` (`:727`, `:1938`-`:1963`), shared by Foresight and Odor
//! Sleuth; `AI_SetupFirstTurn` (`:2638`-`:2705`) has no row for the effect.
//!
//! Retail builds without `BUGFIX`, so the viability checks read the user's
//! types and raw Evasion stage where the upstream comment says the target
//! should be read. Upstream compares raw stages (`0..=12`, neutral `6`); the
//! crate stores the signed offset, so raw `r` is offset `r - 6`.

use super::{choose_trainer_action, score_bad_move, score_viability, MoveScores};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId, Type};

const LEVEL: u8 = 50;
const INIT_DRAWS: usize = MAX_MON_MOVES;
const UNCHANGED: i8 = 100;
const MINUS_TWO: i8 = 98;
const PLUS_TWO: i8 = 102;
const MINUS_TEN: i8 = 90;

/// Raw 8 is offset +2 (not above 8); raw 9 is offset +3.
const RAW_8_OFFSET: i8 = 2;
const RAW_9_OFFSET: i8 = 3;
const RAW_12_OFFSET: i8 = 6;

/// `if_random_less_than 80` falls through at 80 and above.
const BELOW_THRESHOLD: u16 = 79;
const AT_THRESHOLD: u16 = 80;
/// Only the low byte counts: 0x0150 is 80.
const HIGH_BITS_AT_THRESHOLD: u16 = 0x0150;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
/// Ghost / Poison.
const GASTLY: SpeciesId = SpeciesId(92);
/// Bug / Ghost: Ghost in the second slot only.
const SHEDINJA: SpeciesId = SpeciesId(303);

const IDENTIFYING_MOVES: [MoveId; 2] = [MoveId::FORESIGHT, MoveId::ODOR_SLEUTH];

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

fn with_evasion(mut pokemon: BattlePokemon, offset: i8) -> BattlePokemon {
    set_stage(
        &mut pokemon,
        ChangedStat::Evasion,
        StatStage::new(offset).unwrap(),
    );
    pokemon
}

fn identified(mut pokemon: BattlePokemon) -> BattlePokemon {
    pokemon.volatiles_mut().set_foresight();
    assert!(pokemon.volatiles().foresight);
    pokemon
}

fn user(species: SpeciesId, move_id: MoveId) -> BattlePokemon {
    mon(species, &[move_id])
}

fn target() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::POUND])
}

/// Scores slot 0 under `AI_CheckBadMove`, which draws nothing beyond the
/// simulated-damage initialisation, whatever the RNG would have returned.
fn bad_move(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, user, target).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

/// Scores slot 0 under `AI_CheckViability` with exactly `rolls` draws.
fn viability(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon, rolls: &[u16]) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(&Dex::new(), &mut scores, 0, move_id, user, target, &mut rng).unwrap();
    assert_eq!(
        rng.draws(),
        INIT_DRAWS + rolls.len(),
        "{move_id:?} must draw exactly {} roll(s)",
        rolls.len()
    );
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_fixtures_have_the_types_the_tests_rely_on() {
    assert_eq!(mon(GASTLY, &[MoveId::POUND]).types()[0], Type::Ghost);
    assert_eq!(mon(SHEDINJA, &[MoveId::POUND]).types()[1], Type::Ghost);
    assert_ne!(mon(SHEDINJA, &[MoveId::POUND]).types()[0], Type::Ghost);
    for species in [TREECKO, MUDKIP] {
        assert!(!mon(species, &[MoveId::POUND])
            .types()
            .contains(&Type::Ghost));
    }
}

#[test]
fn an_identified_target_scores_minus_ten_with_no_row_draw() {
    for move_id in IDENTIFYING_MOVES {
        assert_eq!(
            bad_move(move_id, &user(TREECKO, move_id), &identified(target())),
            MINUS_TEN,
            "{move_id:?}"
        );
    }
}

#[test]
fn an_unidentified_target_keeps_the_score_with_no_row_draw() {
    for move_id in IDENTIFYING_MOVES {
        assert_eq!(
            bad_move(move_id, &user(TREECKO, move_id), &target()),
            UNCHANGED,
            "{move_id:?}"
        );
    }
}

#[test]
fn the_bad_move_row_reads_the_target_not_the_user() {
    for move_id in IDENTIFYING_MOVES {
        let identified_user = identified(user(TREECKO, move_id));
        assert_eq!(bad_move(move_id, &identified_user, &target()), UNCHANGED);
    }
}

#[test]
fn a_non_ghost_user_up_to_raw_evasion_8_loses_two_with_no_draw() {
    for move_id in IDENTIFYING_MOVES {
        for offset in [-RAW_12_OFFSET, -1, 0, 1, RAW_8_OFFSET] {
            let user = with_evasion(self::user(TREECKO, move_id), offset);
            assert_eq!(
                viability(move_id, &user, &target(), &[]),
                MINUS_TWO,
                "{move_id:?} at offset {offset}"
            );
        }
    }
}

#[test]
fn the_target_cannot_enable_the_bonus() {
    for move_id in IDENTIFYING_MOVES {
        let user = with_evasion(self::user(TREECKO, move_id), RAW_8_OFFSET);
        for target in [
            mon(GASTLY, &[MoveId::POUND]),
            mon(SHEDINJA, &[MoveId::POUND]),
            with_evasion(target(), RAW_12_OFFSET),
            with_evasion(mon(GASTLY, &[MoveId::POUND]), RAW_12_OFFSET),
        ] {
            assert_eq!(viability(move_id, &user, &target, &[]), MINUS_TWO);
        }
    }
}

#[test]
fn a_non_ghost_user_above_raw_evasion_8_takes_one_roll() {
    for move_id in IDENTIFYING_MOVES {
        for offset in [RAW_9_OFFSET, RAW_12_OFFSET] {
            let user = with_evasion(self::user(TREECKO, move_id), offset);
            for (roll, score) in [
                (BELOW_THRESHOLD, UNCHANGED),
                (AT_THRESHOLD, PLUS_TWO),
                (HIGH_BITS_AT_THRESHOLD, PLUS_TWO),
                (u16::MAX, PLUS_TWO),
                (0, UNCHANGED),
            ] {
                assert_eq!(
                    viability(move_id, &user, &target(), &[roll]),
                    score,
                    "{move_id:?} offset {offset} roll {roll:#x}"
                );
            }
        }
    }
}

#[test]
fn a_ghost_user_needs_two_successive_rolls_of_80_or_more() {
    // Gastly is Ghost in the first slot, Shedinja in the second.
    for species in [GASTLY, SHEDINJA] {
        for move_id in IDENTIFYING_MOVES {
            let user = user(species, move_id);
            for (rolls, score) in [
                (&[BELOW_THRESHOLD][..], UNCHANGED),
                (&[AT_THRESHOLD, BELOW_THRESHOLD], UNCHANGED),
                (&[AT_THRESHOLD, AT_THRESHOLD], PLUS_TWO),
                (&[HIGH_BITS_AT_THRESHOLD, HIGH_BITS_AT_THRESHOLD], PLUS_TWO),
                (&[AT_THRESHOLD, HIGH_BITS_AT_THRESHOLD], PLUS_TWO),
            ] {
                assert_eq!(
                    viability(move_id, &user, &target(), rolls),
                    score,
                    "{species:?} {move_id:?} {rolls:?}"
                );
            }
        }
    }
}

#[test]
fn ghost_typing_takes_precedence_over_high_user_evasion() {
    for species in [GASTLY, SHEDINJA] {
        for offset in [0, RAW_9_OFFSET, RAW_12_OFFSET] {
            let user = with_evasion(user(species, MoveId::FORESIGHT), offset);
            // A first roll below 80 still ends the row after one draw.
            assert_eq!(
                viability(MoveId::FORESIGHT, &user, &target(), &[BELOW_THRESHOLD]),
                UNCHANGED
            );
            assert_eq!(
                viability(
                    MoveId::FORESIGHT,
                    &user,
                    &target(),
                    &[AT_THRESHOLD, AT_THRESHOLD]
                ),
                PLUS_TWO
            );
        }
    }
}

#[test]
fn a_ghost_user_is_never_penalised_without_a_draw() {
    // Even at raw Evasion 6 a Ghost user takes the roll route, not -2.
    let user = user(GASTLY, MoveId::FORESIGHT);
    assert_eq!(
        viability(MoveId::FORESIGHT, &user, &target(), &[0]),
        UNCHANGED
    );
}

fn every_flag() -> AiFlags {
    AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN)
}

/// Runs the chooser on turn 0 and returns the action, asserting the exact
/// total draw count (four simulated-damage draws, `extra_rolls`, and the final
/// tie-break) and RNG exhaustion.
fn choose(
    enemy: &BattlePokemon,
    player: &BattlePokemon,
    flags: AiFlags,
    extra_rolls: &[u16],
    final_draw: u16,
) -> EnemyAction {
    let mut draws = [0; INIT_DRAWS].to_vec();
    draws.extend_from_slice(extra_rolls);
    draws.push(final_draw);
    let mut rng = SequenceRng::new(draws);
    let action = choose_trainer_action(&Dex::new(), enemy, player, flags, 0, &mut rng).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS + extra_rolls.len() + 1);
    rng.assert_exhausted();
    action
}

#[test]
fn a_non_ghost_trainer_with_every_script_spends_no_row_draw() {
    // Foresight ends at 98 (no draw) behind Scratch's 100; the four
    // simulated-damage draws and the final pick are the only draws.
    let enemy = mon(TREECKO, &[MoveId::FORESIGHT, MoveId::SCRATCH]);
    for final_draw in [0, 1] {
        assert_eq!(
            choose(&enemy, &target(), every_flag(), &[], final_draw),
            EnemyAction::Move(1)
        );
    }
}

#[test]
fn a_ghost_trainer_with_every_script_spends_the_row_draws() {
    let enemy = mon(GASTLY, &[MoveId::ODOR_SLEUTH, MoveId::SCRATCH]);
    // Two passing rolls lift Odor Sleuth to 102, ahead of Scratch.
    for final_draw in [0, 1] {
        assert_eq!(
            choose(
                &enemy,
                &target(),
                every_flag(),
                &[AT_THRESHOLD, AT_THRESHOLD],
                final_draw
            ),
            EnemyAction::Move(0)
        );
    }
    // A failed second roll, or a failed first roll, leaves it tied at 100
    // with Scratch, so the final draw picks between them.
    for rolls in [&[AT_THRESHOLD, BELOW_THRESHOLD][..], &[BELOW_THRESHOLD]] {
        for (final_draw, slot) in [(0, 0), (1, 1)] {
            assert_eq!(
                choose(&enemy, &target(), every_flag(), rolls, final_draw),
                EnemyAction::Move(slot),
                "{rolls:?}"
            );
        }
    }
}

#[test]
fn an_identified_target_pushes_the_move_behind_a_plain_attack() {
    let enemy = mon(GASTLY, &[MoveId::FORESIGHT, MoveId::SCRATCH]);
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    // Foresight: -10, then two passing rolls for +2 (92), behind Scratch (100).
    assert_eq!(
        choose(
            &enemy,
            &identified(target()),
            flags,
            &[AT_THRESHOLD, AT_THRESHOLD],
            0
        ),
        EnemyAction::Move(1)
    );
}

#[test]
fn the_effect_has_no_try_to_faint_or_first_turn_row() {
    // With no row, Foresight keeps 100 and ties with a non-lethal Scratch, so
    // only the final draw decides, and no other draw is spent.
    let enemy = mon(TREECKO, &[MoveId::FORESIGHT, MoveId::SCRATCH]);
    for flags in [AiFlags::TRY_TO_FAINT, AiFlags::SETUP_FIRST_TURN] {
        for (final_draw, slot) in [(0, 0), (1, 1)] {
            assert_eq!(
                choose(&enemy, &target(), flags, &[], final_draw),
                EnemyAction::Move(slot),
                "{flags:?}"
            );
        }
    }
}

#[test]
fn an_unported_neighbouring_effect_stays_refused() {
    let enemy = mon(TREECKO, &[MoveId::SPIKES]);
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0]);
    assert_eq!(
        choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target(),
            AiFlags::CHECK_VIABILITY,
            0,
            &mut rng
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::SPIKES))
    );
}
