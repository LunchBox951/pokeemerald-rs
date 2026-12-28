//! Trainer scoring of Yawn (`EFFECT_YAWN`): `AI_SetupFirstTurn` lists it
//! (`data/battle_ai_scripts.s:2692`), while `AI_CheckBadMove` (`:105`-`:214`)
//! and `AI_CheckViability` (`:652`-`:776`) have no row for it.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_try_to_faint, score_viability, scoreable_effect, MoveScores, ScoreableEffect, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::ensure_move_playable;
use crate::battle::{Battle, BattleEvent, PlayerAction};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES, MOVE_NONE};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::trainers::{AiFlags, TrainerId};
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const UNCHANGED: i8 = 100;
const BONUS: i8 = 102;
const SECOND_TURN: u8 = 1;
const LATE_TURN: u8 = 255;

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

/// Four initialisation draws, then `rolls`.
fn script(rolls: &[u16]) -> SequenceRng {
    SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()))
}

fn setup_score(turn_counter: u8, rolls: &[u16]) -> i8 {
    let user = mon(MUDKIP, &[MoveId::YAWN]);
    let mut rng = script(rolls);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_first_turn_setup(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::YAWN,
        turn_counter,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + rolls.len());
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn yawn_is_a_powerless_unchanged_after_prologue_move() {
    let dex = Dex::new();
    let data = dex.move_data(MoveId::YAWN).unwrap();
    assert_eq!(data.effect, MoveEffect::YAWN);
    assert_eq!(data.power, 0);
    assert_eq!(
        scoreable_effect(&dex, MoveId::YAWN),
        Ok(ScoreableEffect::UnchangedAfterPrologue(MoveEffect::YAWN))
    );
}

#[test]
fn turn_zero_spends_one_draw_and_adds_two_from_a_low_byte_of_eighty() {
    assert_eq!(setup_score(FIRST_TURN, &[0]), UNCHANGED);
    assert_eq!(setup_score(FIRST_TURN, &[79]), UNCHANGED);
    assert_eq!(setup_score(FIRST_TURN, &[80]), BONUS);
    assert_eq!(setup_score(FIRST_TURN, &[255]), BONUS);
}

#[test]
fn only_the_low_byte_of_the_setup_draw_counts() {
    assert_eq!(setup_score(FIRST_TURN, &[0x014F]), UNCHANGED);
    assert_eq!(setup_score(FIRST_TURN, &[0x0150]), BONUS);
    assert_eq!(setup_score(FIRST_TURN, &[0x0100]), UNCHANGED);
}

#[test]
fn later_global_turns_add_nothing_and_draw_nothing() {
    for turn in [SECOND_TURN, LATE_TURN] {
        assert_eq!(setup_score(turn, &[]), UNCHANGED, "turn {turn}");
    }
}

/// Runs bad-move, viability and try-to-faint on Yawn, checking each leaves the
/// score alone and none of them draws.
fn assert_non_setup_scripts_leave_yawn_alone(user: &BattlePokemon, target: &BattlePokemon) {
    let dex = Dex::new();
    let mut rng = script(&[]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    let label = target.species();

    score_bad_move(&dex, &mut scores, 0, MoveId::YAWN, user, target).unwrap();
    assert_eq!(scores.values[0], UNCHANGED, "bad move, {label:?}");
    score_try_to_faint(&dex, &mut scores, 0, MoveId::YAWN, user, target, &mut rng).unwrap();
    assert_eq!(scores.values[0], UNCHANGED, "try to faint, {label:?}");
    score_viability(
        &dex,
        &mut scores,
        0,
        MoveId::YAWN,
        user,
        target,
        MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(scores.values[0], UNCHANGED, "viability, {label:?}");
    assert_eq!(rng.draws(), MAX_MON_MOVES, "{label:?}");
    rng.assert_exhausted();
}

/// Yawn's zero power skips the chart, Wonder Guard and Levitate checks, and the
/// Soundproof move list does not name it.
#[test]
fn no_immunity_or_soundproof_check_penalises_yawn() {
    let user = mon(MUDKIP, &[MoveId::YAWN]);
    for species in [
        TREECKO,
        SpeciesId::GASTLY,
        SpeciesId::SHEDINJA,
        SpeciesId::MR_MIME,
    ] {
        assert_non_setup_scripts_leave_yawn_alone(&user, &mon(species, &[MoveId::SPLASH]));
    }
}

#[test]
fn yawn_takes_none_of_the_direct_sleep_scoring() {
    let user = mon(MUDKIP, &[MoveId::YAWN]);
    let mut statused = mon(TREECKO, &[MoveId::SPLASH]);
    statused.set_status1(Status1::Poisoned);
    let mut drowsy = mon(TREECKO, &[MoveId::SPLASH]);
    drowsy.volatiles_mut().set_yawn();
    for target in [
        mon(SpeciesId::DROWZEE, &[MoveId::SPLASH]),
        mon(SpeciesId::MANKEY, &[MoveId::SPLASH]),
        statused,
        drowsy,
        mon(TREECKO, &[MoveId::DREAM_EATER]),
        mon(TREECKO, &[MoveId::NIGHTMARE]),
    ] {
        assert_non_setup_scripts_leave_yawn_alone(&user, &target);
    }
}

#[test]
fn try_to_faint_gives_yawn_nothing_against_a_one_hp_target() {
    let user = mon(MUDKIP, &[MoveId::YAWN, MoveId::POUND]);
    let mut target = mon(TREECKO, &[MoveId::SPLASH]);
    target.apply_damage(target.current_hp() - 1);
    assert_non_setup_scripts_leave_yawn_alone(&user, &target);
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
fn yawn_is_admitted_under_all_sixteen_flag_combinations() {
    let dex = Dex::new();
    for mask in 0_u8..16 {
        let flags = flags_for(mask);
        assert_eq!(
            ensure_scoreable(&dex, MoveId::YAWN, flags),
            Ok(()),
            "mask {mask:#06b}"
        );
        assert_eq!(
            ensure_move_playable(&dex, MoveId::YAWN, flags, None),
            Ok(()),
            "mask {mask:#06b}"
        );
    }
}

#[test]
fn an_unported_setup_effect_beside_yawn_is_still_refused_before_any_draw() {
    let dex = Dex::new();
    let refusal = Err(BattleError::UnscoreableMoveEffect(MoveId::DEFENSE_CURL));
    for mask in 0_u8..16 {
        let flags = flags_for(mask);
        let expected = if flags.contains(AiFlags::SETUP_FIRST_TURN) {
            refusal
        } else {
            Ok(())
        };
        assert_eq!(
            ensure_scoreable(&dex, MoveId::DEFENSE_CURL, flags),
            expected,
            "mask {mask:#06b}"
        );
    }

    let mut rng = SequenceRng::new(Vec::new());
    let action = choose_trainer_action(
        &dex,
        &mon(MUDKIP, &[MoveId::YAWN, MoveId::DEFENSE_CURL]),
        &mon(TREECKO, &[MoveId::SPLASH]),
        flags_for(0b1111),
        FIRST_TURN,
        MOVE_NONE,
        &mut rng,
    );
    assert_eq!(
        action,
        Err(BattleError::UnscoreableMoveEffect(MoveId::DEFENSE_CURL))
    );
    assert_eq!(rng.draws(), 0);
    rng.assert_exhausted();
}

/// Chooses for a Mudkip against Treecko, asserting the script is spent exactly.
fn choose(moves: &[MoveId], flags: AiFlags, turn: u8, rolls: &[u16]) -> EnemyAction {
    let mut rng = script(rolls);
    let action = choose_trainer_action(
        &Dex::new(),
        &mon(MUDKIP, moves),
        &mon(TREECKO, &[MoveId::SPLASH]),
        flags,
        turn,
        MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + rolls.len(), "{flags:?} {turn}");
    rng.assert_exhausted();
    action
}

/// Splash and Yawn are both powerless, so only the setup roll can separate them.
/// Each script ends with the tie-break draw.
#[test]
fn the_chooser_spends_a_setup_draw_only_on_turn_zero_with_the_flag() {
    let moves = [MoveId::SPLASH, MoveId::YAWN];
    for mask in 0_u8..16 {
        let flags = flags_for(mask);
        for turn in [FIRST_TURN, SECOND_TURN] {
            if flags.contains(AiFlags::SETUP_FIRST_TURN) && turn == FIRST_TURN {
                for (rolls, slot) in [([79, 0], 0), ([79, 1], 1), ([80, 0], 1)] {
                    assert_eq!(
                        choose(&moves, flags, turn, &rolls),
                        EnemyAction::Move(slot),
                        "mask {mask:#06b} rolls {rolls:?}"
                    );
                }
            } else {
                for (tie_break, slot) in [(0, 0), (1, 1)] {
                    assert_eq!(
                        choose(&moves, flags, turn, &[tie_break]),
                        EnemyAction::Move(slot),
                        "mask {mask:#06b} turn {turn}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_sole_yawn_still_spends_the_tie_break_draw() {
    assert_eq!(
        choose(&[MoveId::YAWN], flags_for(0b1111), FIRST_TURN, &[79, 0]),
        EnemyAction::Move(0)
    );
}

#[test]
fn a_spent_yawn_takes_no_setup_draw() {
    let mut user = mon(MUDKIP, &[MoveId::SPLASH, MoveId::YAWN]);
    while user.moves()[1].pp > 0 {
        user.deduct_pp(1).unwrap();
    }
    let mut rng = script(&[0]);
    let action = choose_trainer_action(
        &Dex::new(),
        &user,
        &mon(TREECKO, &[MoveId::SPLASH]),
        AiFlags::SETUP_FIRST_TURN,
        FIRST_TURN,
        MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    assert_eq!(action, EnemyAction::Move(0));
    assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
    rng.assert_exhausted();
}

/// A supplied party, not the trainer's canonical one; only the AI flags are its.
#[test]
fn a_scoring_trainer_yawns_the_player_on_the_first_turn() {
    // Constructor seed, turn seed, four initialisation draws, setup, tie-break.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0, 0, 80, 0]);
    let mut battle = Battle::new_trainer(
        Dex::new(),
        mon(TREECKO, &[MoveId::SPLASH]),
        TrainerId::BRENDAN_ROUTE_103_TREECKO,
        vec![mon(MUDKIP, &[MoveId::YAWN])],
        None,
        &mut rng,
    )
    .expect("a scoring trainer that knows Yawn starts");
    let yawn_pp = battle.enemy().moves()[0].pp;

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert!(events.contains(&BattleEvent::MadeDrowsy {
        by_player: false,
        move_id: MoveId::YAWN
    }));
    assert_eq!(battle.enemy().moves()[0].pp, yawn_pp - 1);
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().volatiles().yawn_turns, 1);
    assert_eq!(rng.draws(), 8);
    rng.assert_exhausted();
}
