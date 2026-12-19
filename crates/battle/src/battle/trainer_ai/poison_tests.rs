//! `AI_CBM_Toxic` (`data/battle_ai_scripts.s:148`, `:341`-`:352`) and
//! `AI_CV_Poison` (`:703`, `:1516`-`:1522`), the handlers `EFFECT_POISON`
//! reaches for Poison Powder and Poison Gas. Neither draws. The effect is also
//! in the first-turn setup list (`:2684`), which is not ported, so
//! `SETUP_FIRST_TURN` refuses it. The bad-move row's final Safeguard check is
//! not modelled: no admitted move sets that side condition.

use super::{
    choose_trainer_action, current_hp_percent, ensure_scoreable, score_bad_move, score_viability,
    MoveScores, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::{Status1, TOXIC_COUNTER_MAX};
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 99;
const REFUSED_SCORE: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;
const POISON_MOVES: [MoveId; 2] = [MoveId::POISON_POWDER, MoveId::POISON_GAS];

/// `if_hp_less_than AI_USER, 50` branches at 49 and falls through at 50;
/// `if_hp_more_than AI_TARGET, 50` falls through at 51 and branches at 50.
const HP_BELOW_THRESHOLD: u32 = 49;
const HP_AT_THRESHOLD: u32 = 50;
const HP_ABOVE_THRESHOLD: u32 = 51;

/// Base Speed 70; no type or ability that blocks poison.
const TREECKO: SpeciesId = SpeciesId::TREECKO;
const MUDKIP: SpeciesId = SpeciesId::MUDKIP;
/// Steel in the first type slot.
const BELDUM: SpeciesId = SpeciesId::BELDUM;
/// Steel in the second type slot.
const MAGNEMITE: SpeciesId = SpeciesId::MAGNEMITE;
/// Poison in the first type slot, with a single ability slot.
const ZUBAT: SpeciesId = SpeciesId::ZUBAT;
/// Poison in the second type slot.
const GASTLY: SpeciesId = SpeciesId::GASTLY;
/// Immunity in its only ability slot.
const ZANGOOSE: SpeciesId = SpeciesId::ZANGOOSE;
/// Pure Ghost, which Scratch cannot hit.
const SHUPPET: SpeciesId = SpeciesId::SHUPPET;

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

/// Leaves `pokemon` at the largest HP whose truncated percentage is `percent`
/// (`100 * hp / maxHP`, `src/battle_ai_script_commands.c:722`).
fn at_hp_percent(mut pokemon: BattlePokemon, percent: u32) -> BattlePokemon {
    let max = pokemon.stats().max_hp;
    let hp = (1..=max)
        .rev()
        .find(|hp| PERCENT_SCALE * hp / max == percent)
        .expect("some HP truncates to the percentage");
    pokemon.apply_damage(pokemon.current_hp() - hp);
    assert_eq!(current_hp_percent(&pokemon), percent);
    pokemon
}

fn with_status(mut pokemon: BattlePokemon, status: Status1) -> BattlePokemon {
    pokemon.set_status1(status);
    assert_eq!(pokemon.status1(), status);
    pokemon
}

fn user(move_id: MoveId) -> BattlePokemon {
    mon(TREECKO, &[move_id])
}

fn target() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::POUND])
}

/// Scores slot 0 under `AI_CheckBadMove`, which must draw nothing beyond the
/// simulated-damage initialisation.
fn bad_move(move_id: MoveId, target: &BattlePokemon) -> i8 {
    bad_move_from(&user(move_id), move_id, target)
}

fn bad_move_from(user: &BattlePokemon, move_id: MoveId, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, user, target).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

/// Scores slot 0 under `AI_CheckViability`, which must draw nothing beyond the
/// simulated-damage initialisation, whatever the RNG would have returned.
fn viability(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(&Dex::new(), &mut scores, 0, move_id, user, target, &mut rng).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn a_healthy_target_with_no_blocking_type_or_ability_keeps_the_score() {
    for move_id in POISON_MOVES {
        assert_eq!(bad_move(move_id, &target()), UNCHANGED_SCORE, "{move_id:?}");
    }
}

#[test]
fn a_steel_target_in_either_type_slot_scores_minus_ten() {
    for move_id in POISON_MOVES {
        for species in [BELDUM, MAGNEMITE] {
            assert_eq!(
                bad_move(move_id, &mon(species, &[MoveId::POUND])),
                REFUSED_SCORE,
                "{move_id:?} into {species:?}"
            );
        }
    }
}

#[test]
fn a_poison_target_in_either_type_slot_scores_minus_ten() {
    for move_id in POISON_MOVES {
        for species in [ZUBAT, GASTLY] {
            assert_eq!(
                bad_move(move_id, &mon(species, &[MoveId::POUND])),
                REFUSED_SCORE,
                "{move_id:?} into {species:?}"
            );
        }
    }
}

#[test]
fn an_immunity_target_scores_minus_ten() {
    for move_id in POISON_MOVES {
        assert_eq!(
            bad_move(move_id, &mon(ZANGOOSE, &[MoveId::POUND])),
            REFUSED_SCORE,
            "{move_id:?}"
        );
    }
}

#[test]
fn a_target_with_any_primary_status_scores_minus_ten() {
    for status in [
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 0 },
        Status1::BadPoisoned {
            counter: TOXIC_COUNTER_MAX,
        },
        Status1::Burned,
        Status1::Paralysed,
        Status1::Frozen,
        Status1::Asleep { turns: 1 },
        Status1::Asleep { turns: 5 },
    ] {
        for move_id in POISON_MOVES {
            assert_eq!(
                bad_move(move_id, &with_status(target(), status)),
                REFUSED_SCORE,
                "{move_id:?} into {status:?}"
            );
        }
    }
}

#[test]
fn several_blocking_reasons_take_the_penalty_once() {
    for move_id in POISON_MOVES {
        // Steel and Poison together, then each with Immunity and a status.
        for species in [BELDUM, ZUBAT, ZANGOOSE] {
            let afflicted = with_status(mon(species, &[MoveId::POUND]), Status1::Poisoned);
            assert_eq!(
                bad_move(move_id, &afflicted),
                REFUSED_SCORE,
                "{move_id:?} into {species:?}"
            );
        }
    }
}

#[test]
fn the_handler_reads_the_target_not_the_user() {
    for move_id in POISON_MOVES {
        for user in [
            mon(BELDUM, &[move_id]),
            mon(ZUBAT, &[move_id]),
            with_status(mon(TREECKO, &[move_id]), Status1::Burned),
        ] {
            assert_eq!(
                bad_move_from(&user, move_id, &target()),
                UNCHANGED_SCORE,
                "{move_id:?}"
            );
        }
    }
}

#[test]
fn viability_penalises_a_target_at_or_below_half_hp_with_no_draw() {
    for move_id in POISON_MOVES {
        for (percent, score) in [
            (PERCENT_SCALE, UNCHANGED_SCORE),
            (HP_ABOVE_THRESHOLD, UNCHANGED_SCORE),
            (HP_AT_THRESHOLD, PENALISED_SCORE),
            (HP_BELOW_THRESHOLD, PENALISED_SCORE),
            (1, PENALISED_SCORE),
        ] {
            assert_eq!(
                viability(move_id, &user(move_id), &at_hp_percent(target(), percent)),
                score,
                "{move_id:?} into a target at {percent}%"
            );
        }
        // A fainted target is 0%, below the threshold.
        let mut fainted = target();
        fainted.apply_damage(fainted.current_hp());
        assert_eq!(current_hp_percent(&fainted), 0);
        assert_eq!(
            viability(move_id, &user(move_id), &fainted),
            PENALISED_SCORE
        );
    }
}

#[test]
fn viability_penalises_a_user_below_half_hp_with_no_draw() {
    for move_id in POISON_MOVES {
        for (percent, score) in [
            (PERCENT_SCALE, UNCHANGED_SCORE),
            (HP_ABOVE_THRESHOLD, UNCHANGED_SCORE),
            (HP_AT_THRESHOLD, UNCHANGED_SCORE),
            (HP_BELOW_THRESHOLD, PENALISED_SCORE),
            (1, PENALISED_SCORE),
        ] {
            assert_eq!(
                viability(move_id, &at_hp_percent(user(move_id), percent), &target()),
                score,
                "{move_id:?} from a user at {percent}%"
            );
        }
    }
}

#[test]
fn both_hp_conditions_take_the_penalty_once() {
    for move_id in POISON_MOVES {
        let weak_user = at_hp_percent(user(move_id), HP_BELOW_THRESHOLD);
        let weak_target = at_hp_percent(target(), HP_BELOW_THRESHOLD);
        assert_eq!(
            viability(move_id, &weak_user, &weak_target),
            PENALISED_SCORE,
            "{move_id:?}"
        );
    }
}

#[test]
fn viability_ignores_the_target_type_ability_and_status() {
    for species in [BELDUM, ZUBAT, ZANGOOSE] {
        assert_eq!(
            viability(
                MoveId::POISON_POWDER,
                &user(MoveId::POISON_POWDER),
                &with_status(mon(species, &[MoveId::POUND]), Status1::Poisoned)
            ),
            UNCHANGED_SCORE,
            "{species:?}"
        );
    }
}

#[test]
fn every_enabled_script_combination_admits_poison_except_the_first_turn_setup() {
    let dex = Dex::new();
    let combined = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY);
    for move_id in POISON_MOVES {
        for flags in [
            AiFlags::NONE,
            AiFlags::CHECK_BAD_MOVE,
            AiFlags::TRY_TO_FAINT,
            AiFlags::CHECK_VIABILITY,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::TRY_TO_FAINT),
            AiFlags::TRY_TO_FAINT.union(AiFlags::CHECK_VIABILITY),
            combined,
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} under {flags:?}"
            );
        }
        for flags in [
            AiFlags::SETUP_FIRST_TURN,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
            AiFlags::CHECK_VIABILITY.union(AiFlags::SETUP_FIRST_TURN),
            combined.union(AiFlags::SETUP_FIRST_TURN),
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Err(BattleError::UnscoreableMoveEffect(move_id)),
                "{move_id:?} under {flags:?}"
            );
        }
    }
    // Toxic is a different effect and stays unported.
    assert_eq!(
        ensure_scoreable(&dex, MoveId::TOXIC, combined),
        Err(BattleError::UnscoreableMoveEffect(MoveId::TOXIC))
    );
}

#[test]
fn a_combined_script_trainer_draws_only_the_final_pick() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY);
    for move_id in POISON_MOVES {
        let enemy = mon(TREECKO, &[move_id, MoveId::SCRATCH]);
        let choose = |player: &BattlePokemon, enemy: &BattlePokemon, final_draw: u16| {
            let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
            let action = choose_trainer_action(&dex, enemy, player, flags, 0, &mut rng);
            assert_eq!(rng.draws(), INIT_DRAWS + 1, "{move_id:?}");
            rng.assert_exhausted();
            action
        };

        // Both moves stay at 100 against a healthy Mudkip, so the final draw
        // picks between the tied slots.
        for (final_draw, slot) in [(0, 0), (1, 1)] {
            assert_eq!(
                choose(&target(), &enemy, final_draw),
                Ok(EnemyAction::Move(slot)),
                "{move_id:?}"
            );
        }

        // A target at half HP costs the poison move one point, so Scratch is
        // the only best move whatever the final draw is.
        for final_draw in [0, 1] {
            assert_eq!(
                choose(
                    &at_hp_percent(target(), HP_AT_THRESHOLD),
                    &enemy,
                    final_draw
                ),
                Ok(EnemyAction::Move(1)),
                "{move_id:?}"
            );
        }

        // A user below half HP is penalised the same way.
        let weak_enemy = at_hp_percent(enemy.clone(), HP_BELOW_THRESHOLD);
        for final_draw in [0, 1] {
            assert_eq!(
                choose(&target(), &weak_enemy, final_draw),
                Ok(EnemyAction::Move(1)),
                "{move_id:?}"
            );
        }

        // Scratch cannot hit a Ghost (-10) while the poison move stays at 100,
        // so slot 0 is the only best move whatever the final draw is.
        for final_draw in [0, 1] {
            assert_eq!(
                choose(&mon(SHUPPET, &[MoveId::POUND]), &enemy, final_draw),
                Ok(EnemyAction::Move(0)),
                "{move_id:?}"
            );
        }

        // A Steel target is -10 for the poison move.
        for final_draw in [0, 1] {
            assert_eq!(
                choose(&mon(BELDUM, &[MoveId::POUND]), &enemy, final_draw),
                Ok(EnemyAction::Move(1)),
                "{move_id:?}"
            );
        }
    }
}
