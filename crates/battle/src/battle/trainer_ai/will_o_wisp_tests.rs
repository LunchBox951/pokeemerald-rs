//! `AI_CBM_WillOWisp` (`data/battle_ai_scripts.s:194`, `:531`-`:539`): Water
//! Veil, any primary status, and a target that takes no more than half damage
//! from Fire each cost one `-10`. The handler draws nothing, and the effect is
//! on the `AI_SetupFirstTurn` list (`:2696`) without a viability branch.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_viability, will_o_wisp_penalty,
    MoveScores,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::{Status1, TOXIC_COUNTER_MAX};
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const REFUSED_SCORE: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

const TREECKO: SpeciesId = SpeciesId(277);
/// Fire, Blaze only: Fire is resisted, and it shares the user's type.
const TORCHIC: SpeciesId = SpeciesId(280);
/// Water/Dragon, Swift Swim only: Fire is quartered.
const KINGDRA: SpeciesId = SpeciesId(230);
/// Normal, Trace only.
const PORYGON2: SpeciesId = SpeciesId::PORYGON2;
/// Water/Grass with two abilities: the AI cannot read its ability.
const LOTAD: SpeciesId = SpeciesId(295);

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

fn with_status(mut pokemon: BattlePokemon, status: Status1) -> BattlePokemon {
    pokemon.set_status1(status);
    assert_eq!(pokemon.status1(), status);
    pokemon
}

fn wisp_user(species: SpeciesId) -> BattlePokemon {
    mon(species, &[MoveId::WILL_O_WISP])
}

fn target(species: SpeciesId) -> BattlePokemon {
    let target = mon(species, &[MoveId::POUND]);
    assert_eq!(target.ability_slots()[1], AbilityId::NONE);
    target
}

fn bad_move_score(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::WILL_O_WISP,
        user,
        target,
    )
    .unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn a_clean_neutral_target_keeps_the_score() {
    assert_eq!(
        bad_move_score(&wisp_user(TREECKO), &target(PORYGON2)),
        UNCHANGED_SCORE
    );
}

#[test]
fn a_super_effective_target_keeps_the_score() {
    assert_eq!(
        bad_move_score(&wisp_user(TREECKO), &target(TREECKO)),
        UNCHANGED_SCORE
    );
    assert_eq!(
        bad_move_score(&wisp_user(TORCHIC), &target(TREECKO)),
        UNCHANGED_SCORE
    );
}

#[test]
fn a_fire_target_resisting_for_half_costs_one_ten() {
    // With and without the user's same-type bonus, which moves the folded
    // class from 20 to 30.
    for user in [TREECKO, TORCHIC] {
        assert_eq!(
            bad_move_score(&wisp_user(user), &target(TORCHIC)),
            REFUSED_SCORE,
            "user {user:?}"
        );
    }
}

#[test]
fn a_dual_resist_costs_one_ten_not_two() {
    for user in [TREECKO, TORCHIC] {
        assert_eq!(
            bad_move_score(&wisp_user(user), &target(KINGDRA)),
            REFUSED_SCORE,
            "user {user:?}"
        );
    }
}

#[test]
fn every_primary_status_costs_one_ten() {
    for status in [
        Status1::Poisoned,
        Status1::Burned,
        Status1::Paralysed,
        Status1::Frozen,
        Status1::Asleep { turns: 1 },
        Status1::Asleep { turns: 5 },
        Status1::BadPoisoned { counter: 0 },
        Status1::BadPoisoned {
            counter: TOXIC_COUNTER_MAX,
        },
    ] {
        assert_eq!(
            bad_move_score(&wisp_user(TREECKO), &with_status(target(PORYGON2), status)),
            REFUSED_SCORE,
            "{status:?}"
        );
    }
}

#[test]
fn a_water_veil_target_costs_one_ten() {
    let mut veiled = target(PORYGON2);
    veiled.trace_ability(AbilityId::WATER_VEIL);
    assert_eq!(bad_move_score(&wisp_user(TREECKO), &veiled), REFUSED_SCORE);
}

#[test]
fn stacked_guards_still_cost_a_single_ten() {
    let mut veiled = with_status(target(TORCHIC), Status1::Burned);
    veiled.trace_ability(AbilityId::WATER_VEIL);
    assert_eq!(bad_move_score(&wisp_user(TREECKO), &veiled), REFUSED_SCORE);
}

#[test]
fn the_user_status_and_the_target_hp_do_not_matter() {
    let mut weak = target(PORYGON2);
    weak.apply_damage(weak.current_hp() - 1);
    for user in [
        wisp_user(TREECKO),
        with_status(wisp_user(TREECKO), Status1::Burned),
    ] {
        assert_eq!(bad_move_score(&user, &weak), UNCHANGED_SCORE);
    }
}

#[test]
fn the_ability_read_precedes_every_other_guard() {
    // The target is already burned and resists Fire, so any later guard would
    // otherwise answer first.
    let ambiguous = with_status(mon(LOTAD, &[MoveId::POUND]), Status1::Burned);
    assert_ne!(ambiguous.ability_slots()[1], AbilityId::NONE);
    assert_eq!(
        will_o_wisp_penalty(
            &Dex::new(),
            MoveId::WILL_O_WISP,
            &wisp_user(TREECKO),
            &ambiguous
        ),
        Err(BattleError::AmbiguousPlayerAbility(LOTAD))
    );
}

#[test]
fn an_ambiguous_target_refuses_the_whole_decision_with_no_draw() {
    let enemy = wisp_user(TREECKO);
    let player = mon(LOTAD, &[MoveId::POUND]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    assert_eq!(
        choose_trainer_action(
            &Dex::new(),
            &enemy,
            &player,
            AiFlags::CHECK_BAD_MOVE,
            0,
            crate::pokemon::MOVE_NONE,
            &mut rng
        ),
        Err(BattleError::AmbiguousPlayerAbility(LOTAD))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn viability_leaves_the_score_alone_and_draws_nothing() {
    let user = wisp_user(TREECKO);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::WILL_O_WISP,
        &user,
        &target(PORYGON2),
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(scores.values[0], UNCHANGED_SCORE);
    assert_eq!(rng.draws(), INIT_DRAWS);
    rng.assert_exhausted();
}

#[test]
fn only_the_first_turn_setup_flag_refuses_will_o_wisp() {
    let dex = Dex::new();
    let combined = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY);
    for flags in [
        AiFlags::NONE,
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        combined,
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::WILL_O_WISP, flags),
            Ok(()),
            "{flags:?}"
        );
    }
    for flags in [
        AiFlags::SETUP_FIRST_TURN,
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::SETUP_FIRST_TURN),
        combined.union(AiFlags::SETUP_FIRST_TURN),
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::WILL_O_WISP, flags),
            Err(BattleError::UnscoreableMoveEffect(MoveId::WILL_O_WISP)),
            "{flags:?}"
        );
    }
}

#[test]
fn a_combined_script_trainer_scores_will_o_wisp_for_one_final_draw_only() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY);
    let enemy = mon(TREECKO, &[MoveId::WILL_O_WISP, MoveId::SCRATCH]);

    // A clean neutral target leaves Will-O-Wisp tied with Scratch, so the
    // final draw alone picks the slot.
    for final_draw in [0, 1] {
        let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
        assert_eq!(
            choose_trainer_action(
                &dex,
                &enemy,
                &target(PORYGON2),
                flags,
                0,
                crate::pokemon::MOVE_NONE,
                &mut rng
            ),
            Ok(EnemyAction::Move(usize::from(final_draw)))
        );
        assert_eq!(rng.draws(), INIT_DRAWS + 1);
        rng.assert_exhausted();
    }

    // A Fire target drops it to 90, behind Scratch whatever the final draw is.
    for final_draw in [0, 1] {
        let mut rng = SequenceRng::new([0, 0, 0, 0, final_draw]);
        assert_eq!(
            choose_trainer_action(
                &dex,
                &enemy,
                &target(TORCHIC),
                flags,
                0,
                crate::pokemon::MOVE_NONE,
                &mut rng
            ),
            Ok(EnemyAction::Move(1))
        );
        assert_eq!(rng.draws(), INIT_DRAWS + 1);
        rng.assert_exhausted();
    }
}
