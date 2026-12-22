//! `AI_CBM_OneHitKO` (`data/battle_ai_scripts.s:358`-`:363`) scoring the four
//! `EFFECT_OHKO` moves: a chart immunity, then a Sturdy target, then a user
//! below the target's level (`src/battle_ai_script_commands.c:2227`-`:2248`)
//! costs 10 once. `AI_CV_OneHitKO` (`:1427`-`:1428`) is empty and the effect is
//! off the first-turn setup list (`:2649`-`:2705`). Scoring only: the engine
//! does not execute these moves, so admission still refuses them.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_try_to_faint, score_viability, MoveScores, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::{
    ensure_move_playable, ensure_trainer_party_startable, TrainerPartyMon,
};
use crate::battle::Battle;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES, MOVE_NONE};
use crate::script_rng::SequenceRng;
use assets::items::ItemId;
use assets::trainers::{AiFlags, TrainerId};
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

const LEVEL: u8 = 50;
const LOWER_LEVEL: u8 = 49;
const HIGHER_LEVEL: u8 = 51;
const UNCHANGED: i8 = 100;
const PENALIZED: i8 = 90;
const BONUS: i8 = 102;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;
const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

const OHKO_MOVES: [MoveId; 4] = [
    MoveId::GUILLOTINE,
    MoveId::HORN_DRILL,
    MoveId::FISSURE,
    MoveId::SHEER_COLD,
];

const SCRIPTS: [AiFlags; 4] = [
    AiFlags::CHECK_BAD_MOVE,
    AiFlags::TRY_TO_FAINT,
    AiFlags::CHECK_VIABILITY,
    AiFlags::SETUP_FIRST_TURN,
];

fn every_flag_union() -> impl Iterator<Item = AiFlags> {
    (0_u8..16).map(|mask| {
        SCRIPTS
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script))
    })
}

fn mon(species: SpeciesId, level: u8, moves: &[MoveId]) -> BattlePokemon {
    BattlePokemon::new(
        &Dex::new(),
        species,
        level,
        Ivs::default(),
        0,
        moves.to_vec(),
    )
    .expect("test Pokemon must be dex-resident")
}

fn user(move_id: MoveId, level: u8) -> BattlePokemon {
    mon(SpeciesId::TREECKO, level, &[move_id])
}

fn target(species: SpeciesId) -> BattlePokemon {
    mon(species, LEVEL, &[MoveId::POUND])
}

/// Forretress: Sturdy is its only ability, and Bug/Steel is immune to none of
/// the four moves.
fn sturdy_target() -> BattlePokemon {
    let forretress = target(SpeciesId::FORRETRESS);
    assert_eq!(
        forretress.ability_slots(),
        [AbilityId::STURDY, AbilityId::NONE]
    );
    assert_eq!(forretress.types(), [Type::Bug, Type::Steel]);
    forretress
}

fn spend_move(pokemon: &mut BattlePokemon, slot: usize) {
    while pokemon.moves()[slot].pp > 0 {
        pokemon.deduct_pp(slot).unwrap();
    }
}

/// Runs only the bad-move row, asserting it draws nothing past initialisation.
fn bad_move_score(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    let move_id = user.moves()[0].move_id;
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, user, target).unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES);
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn all_four_moves_share_the_effect_and_are_scoreable_under_every_flag_union() {
    let dex = Dex::new();
    for move_id in OHKO_MOVES {
        let data = dex.move_data(move_id).unwrap();
        assert_eq!((data.effect, data.power), (MoveEffect::OHKO, 1));
        for flags in every_flag_union() {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} {flags:?}"
            );
        }
    }
}

#[test]
fn a_chart_immunity_alone_costs_ten() {
    // Guillotine skips the prologue's chart check, so this is the row's own.
    let ghost = target(SpeciesId::GASTLY);
    assert_eq!(
        bad_move_score(&user(MoveId::GUILLOTINE, LEVEL), &ghost),
        PENALIZED
    );

    let mut flying = target(SpeciesId::MUDKIP);
    flying.set_temporary_type(Type::Flying);
    assert_eq!(
        bad_move_score(&user(MoveId::FISSURE, LEVEL), &flying),
        PENALIZED
    );
}

#[test]
fn a_sturdy_target_alone_costs_ten() {
    let forretress = sturdy_target();
    for move_id in OHKO_MOVES {
        assert_eq!(
            bad_move_score(&user(move_id, LEVEL), &forretress),
            PENALIZED,
            "{move_id:?}"
        );
    }
}

#[test]
fn a_lower_level_user_alone_costs_ten() {
    let mudkip = target(SpeciesId::MUDKIP);
    for move_id in OHKO_MOVES {
        assert_eq!(
            bad_move_score(&user(move_id, LOWER_LEVEL), &mudkip),
            PENALIZED,
            "{move_id:?}"
        );
    }
}

#[test]
fn equal_and_higher_level_users_are_not_penalized() {
    let mudkip = target(SpeciesId::MUDKIP);
    for move_id in OHKO_MOVES {
        for level in [LEVEL, HIGHER_LEVEL] {
            assert_eq!(
                bad_move_score(&user(move_id, level), &mudkip),
                UNCHANGED,
                "{move_id:?} level {level}"
            );
        }
    }
}

#[test]
fn several_failing_checks_cost_ten_once() {
    let forretress = sturdy_target();
    for move_id in OHKO_MOVES {
        assert_eq!(
            bad_move_score(&user(move_id, LOWER_LEVEL), &forretress),
            PENALIZED,
            "{move_id:?}"
        );
    }

    // Immune, Sturdy and outleveling at once. The retyping is a row fixture.
    let mut ghost_sturdy = sturdy_target();
    ghost_sturdy.set_temporary_type(Type::Ghost);
    assert_eq!(
        bad_move_score(&user(MoveId::GUILLOTINE, LOWER_LEVEL), &ghost_sturdy),
        PENALIZED
    );
}

/// Only Fissure and Horn Drill run the prologue's negation checks, so Wonder
/// Guard stops those two and the row itself does not read it.
#[test]
fn the_prologue_exceptions_stay_limited_to_fissure_and_horn_drill() {
    let mut shedinja = target(SpeciesId::SHEDINJA);
    shedinja.set_temporary_type(Type::Normal);
    for (move_id, expected) in [
        (MoveId::HORN_DRILL, PENALIZED),
        (MoveId::FISSURE, PENALIZED),
        (MoveId::GUILLOTINE, UNCHANGED),
        (MoveId::SHEER_COLD, UNCHANGED),
    ] {
        assert_eq!(
            bad_move_score(&user(move_id, LEVEL), &shedinja),
            expected,
            "{move_id:?}"
        );
    }
}

#[test]
fn viability_and_first_turn_setup_leave_the_score_and_the_rng_alone() {
    let dex = Dex::new();
    // A target every bad-move check would fail against, so a rerun would show.
    let forretress = sturdy_target();
    for move_id in OHKO_MOVES {
        let user = user(move_id, LOWER_LEVEL);
        for start in [UNCHANGED, PENALIZED] {
            let mut rng = SequenceRng::new([0; MAX_MON_MOVES]);
            let mut scores = MoveScores::initialize(&user, &mut rng);
            scores.values[0] = start;
            score_viability(
                &dex,
                &mut scores,
                0,
                move_id,
                &user,
                &forretress,
                MOVE_NONE,
                &mut rng,
            )
            .unwrap();
            for turn in [FIRST_TURN, SECOND_TURN, LATE_TURN] {
                score_first_turn_setup(&dex, &mut scores, 0, move_id, turn, &mut rng).unwrap();
            }
            assert_eq!(scores.values[0], start, "{move_id:?}");
            assert_eq!(rng.draws(), MAX_MON_MOVES);
            rng.assert_exhausted();
        }
    }
}

/// The generic `AI_TryToFaint` bonus still applies: Magcargo takes Fissure
/// quadruply (`data/battle_ai_scripts.s:2616`-`:2627`).
#[test]
fn try_to_faint_still_rolls_for_a_quadruple_effective_fissure() {
    let user = user(MoveId::FISSURE, LEVEL);
    let magcargo = target(SpeciesId::MAGCARGO);
    for (roll, expected) in [(79, UNCHANGED), (80, BONUS)] {
        let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([roll]));
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_try_to_faint(
            &Dex::new(),
            &mut scores,
            0,
            MoveId::FISSURE,
            &user,
            &magcargo,
            &mut rng,
        )
        .unwrap();
        assert_eq!(scores.values[0], expected);
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
        rng.assert_exhausted();
    }
}

/// The scorer alone: initialisation and the tie-break are the only draws, and
/// a penalized sole move is still chosen.
#[test]
fn the_chooser_spends_no_script_draw_on_a_one_hit_ko_move() {
    let mudkip = target(SpeciesId::MUDKIP);
    for move_id in OHKO_MOVES {
        for level in [LOWER_LEVEL, LEVEL] {
            for flags in every_flag_union() {
                for turn in [FIRST_TURN, SECOND_TURN, LATE_TURN] {
                    let mut rng = SequenceRng::new([0; MAX_MON_MOVES + 1]);
                    let action = choose_trainer_action(
                        &Dex::new(),
                        &user(move_id, level),
                        &mudkip,
                        flags,
                        turn,
                        MOVE_NONE,
                        &mut rng,
                    )
                    .unwrap();
                    assert_eq!(action, EnemyAction::Move(0));
                    assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "{move_id:?} {flags:?}");
                    rng.assert_exhausted();
                }
            }
        }
    }
}

fn choose_beside_pound(move_id: MoveId, target: &BattlePokemon, tie_break: u16) -> EnemyAction {
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain([tie_break]));
    let action = choose_trainer_action(
        &Dex::new(),
        &mon(SpeciesId::TREECKO, LEVEL, &[move_id, MoveId::POUND]),
        target,
        AiFlags::CHECK_BAD_MOVE,
        FIRST_TURN,
        MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
    rng.assert_exhausted();
    action
}

#[test]
fn the_penalty_hands_the_choice_to_the_other_move() {
    let mudkip = target(SpeciesId::MUDKIP);
    let forretress = sturdy_target();
    for move_id in OHKO_MOVES {
        for (tie_break, tied_slot) in [(0, 0), (1, 1)] {
            assert_eq!(
                choose_beside_pound(move_id, &mudkip, tie_break),
                EnemyAction::Move(tied_slot),
                "{move_id:?}"
            );
            assert_eq!(
                choose_beside_pound(move_id, &forretress, tie_break),
                EnemyAction::Move(1),
                "{move_id:?}"
            );
        }
    }
}

/// Being scoreable must not let a trainer battle pick a move the executor
/// refuses: every admission path still rejects it before drawing.
#[test]
fn battle_admission_still_refuses_every_one_hit_ko_move() {
    let dex = Dex::new();
    let player = mon(SpeciesId::MUDKIP, LEVEL, &[MoveId::POUND]);
    for move_id in OHKO_MOVES {
        let refused = BattleError::UnsupportedMoveEffect(move_id);
        for flags in every_flag_union() {
            assert_eq!(
                ensure_move_playable(&dex, move_id, flags),
                Err(refused),
                "{move_id:?} {flags:?}"
            );
        }

        let ohko = [move_id];
        let pound = [MoveId::POUND];
        for moves in [[&ohko, &pound], [&pound, &ohko]] {
            let party = moves.map(|moves| TrainerPartyMon {
                species: SpeciesId::TREECKO,
                level: LEVEL,
                moves,
                personality: 0,
                held_item: ItemId::NONE,
            });
            assert_eq!(
                ensure_trainer_party_startable(&dex, &player, MAY_ROUTE_103_MUDKIP, &party),
                Err(refused)
            );

            let mut rng = SequenceRng::new([]);
            let battle = Battle::new_trainer(
                Dex::new(),
                player.clone(),
                MAY_ROUTE_103_MUDKIP,
                moves
                    .map(|moves| mon(SpeciesId::TREECKO, LEVEL, moves))
                    .to_vec(),
                &mut rng,
            );
            assert_eq!(battle.err(), Some(refused));
            assert_eq!(rng.draws(), 0);
        }

        let mut rng = SequenceRng::new([]);
        let wild = Battle::new(
            Dex::new(),
            player.clone(),
            user(move_id, LEVEL),
            false,
            &mut rng,
        );
        assert_eq!(wild.err(), Some(refused));
        assert_eq!(rng.draws(), 0);
    }
}

/// A depleted slot is admitted unchecked, and the chooser never scores it.
#[test]
fn a_spent_one_hit_ko_slot_is_neither_scored_nor_chosen() {
    for move_id in OHKO_MOVES {
        let mut enemy = mon(SpeciesId::TREECKO, LEVEL, &[move_id, MoveId::POUND]);
        spend_move(&mut enemy, 0);
        let player = mon(SpeciesId::MUDKIP, LEVEL, &[MoveId::POUND]);
        Battle::new_trainer(
            Dex::new(),
            player.clone(),
            MAY_ROUTE_103_MUDKIP,
            vec![enemy.clone()],
            &mut SequenceRng::new([0; 16]),
        )
        .expect("a spent slot needs no executor");

        let mut rng = SequenceRng::new([0; MAX_MON_MOVES + 1]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &player,
            AiFlags::CHECK_BAD_MOVE,
            FIRST_TURN,
            MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(1), "{move_id:?}");
        rng.assert_exhausted();
    }
}
