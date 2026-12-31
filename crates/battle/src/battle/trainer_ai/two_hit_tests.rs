//! Double Kick, Bonemerang (`EFFECT_DOUBLE_HIT`) and Twineedle
//! (`EFFECT_TWINEEDLE`) have no row in any scoring script's `if_effect` chain
//! (`data/battle_ai_scripts.s:105-214` `AI_CheckBadMove`, `:652-776`
//! `AI_CheckViability`, `:2616-2636` `AI_TryToFaint`, `:2638-2705`
//! `AI_SetupFirstTurn`), so no script adds an effect-specific score or draw:
//! each keeps its prologue score and only the generic `AI_TryToFaint`
//! finisher and quadruple-effectiveness rows apply. The AI estimates one
//! strike, never the two executed hits.

use super::{
    choose_trainer_action, ensure_scoreable, estimated_damage, is_quadruple_effective,
    score_bad_move, score_first_turn_setup, score_try_to_faint, score_viability, MoveScores,
    ScoreableEffect, FIRST_TURN, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const INITIAL: i8 = 100;
const CHART_IMMUNE: i8 = 90;
const FINISHER: i8 = 104;
const QUADRUPLE_BONUS: i8 = 102;
/// A zero draw keeps the full simulated damage roll (`PERCENT_SCALE - draw % 16`).
const FULL_DAMAGE_DRAW: u16 = 0;
/// `if_random_less_than 80` falls through at 80 and above.
const BELOW_QUADRUPLE_THRESHOLD: u16 = 79;
const AT_QUADRUPLE_THRESHOLD: u16 = 80;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const GASTLY: SpeciesId = SpeciesId::GASTLY;
const MAGNETON: SpeciesId = SpeciesId::MAGNETON;
const TYRANITAR: SpeciesId = SpeciesId::TYRANITAR;
const CACTURNE: SpeciesId = SpeciesId::CACTURNE;

/// Every two-hit move and a defender it hits for exactly four times.
const MOVES_WITH_QUADRUPLE_TARGET: [(MoveId, SpeciesId); 3] = [
    (MoveId::DOUBLE_KICK, TYRANITAR),
    (MoveId::BONEMERANG, MAGNETON),
    (MoveId::TWINEEDLE, CACTURNE),
];
const TWO_HIT_MOVES: [MoveId; 3] = [MoveId::DOUBLE_KICK, MoveId::BONEMERANG, MoveId::TWINEEDLE];

const ALL_SCORING_FLAGS: [AiFlags; 4] = [
    AiFlags::CHECK_BAD_MOVE,
    AiFlags::TRY_TO_FAINT,
    AiFlags::CHECK_VIABILITY,
    AiFlags::SETUP_FIRST_TURN,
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

fn at_hp(mut target: BattlePokemon, hp: u32) -> BattlePokemon {
    target.apply_damage(target.current_hp() - hp);
    assert_eq!(target.current_hp(), hp);
    target
}

/// Every non-empty combination of the four modelled scoring flags.
fn flag_combinations() -> Vec<AiFlags> {
    (1_u8..16)
        .map(|mask| {
            ALL_SCORING_FLAGS
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .fold(AiFlags::NONE, |flags, (_, flag)| flags.union(*flag))
        })
        .collect()
}

fn init_scores(user: &BattlePokemon, rng: &mut SequenceRng) -> MoveScores {
    MoveScores::initialize(user, rng)
}

fn damage_of(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> u32 {
    estimated_damage(&Dex::new(), move_id, user, target, PERCENT_SCALE).unwrap()
}

/// `AI_CheckBadMove` on slot 0; asserts only the four initialisation draws.
fn bad_move_score(move_id: MoveId, target: &BattlePokemon) -> i8 {
    let user = mon(TREECKO, &[move_id]);
    let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES]);
    let mut scores = init_scores(&user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, &user, target).unwrap();
    rng.assert_exhausted();
    assert_eq!(rng.draws(), MAX_MON_MOVES);
    scores.values[0]
}

/// `AI_TryToFaint` on slot 0 after the initialisation draws, then `tail`.
fn try_to_faint(move_id: MoveId, target: &BattlePokemon, tail: &[u16]) -> (i8, usize) {
    let user = mon(TREECKO, &[move_id]);
    let mut rng = SequenceRng::new(
        [FULL_DAMAGE_DRAW; MAX_MON_MOVES]
            .into_iter()
            .chain(tail.iter().copied()),
    );
    let mut scores = init_scores(&user, &mut rng);
    score_try_to_faint(
        &Dex::new(),
        &mut scores,
        0,
        move_id,
        &user,
        target,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    (scores.values[0], rng.draws() - MAX_MON_MOVES)
}

#[test]
fn the_three_moves_carry_the_two_unchanged_effects() {
    let dex = Dex::new();
    for move_id in [MoveId::DOUBLE_KICK, MoveId::BONEMERANG] {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            MoveEffect::DOUBLE_HIT
        );
    }
    assert_eq!(
        dex.move_data(MoveId::TWINEEDLE).unwrap().effect,
        MoveEffect::TWINEEDLE
    );
    for effect in [MoveEffect::DOUBLE_HIT, MoveEffect::TWINEEDLE] {
        assert_eq!(
            ScoreableEffect::from_raw(effect),
            Some(ScoreableEffect::UnchangedAfterPrologue(effect))
        );
    }
}

#[test]
fn every_supported_flag_combination_admits_each_move() {
    let dex = Dex::new();
    let combinations = flag_combinations();
    assert_eq!(combinations.len(), 15);
    for flags in combinations {
        for move_id in TWO_HIT_MOVES {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} under {flags:?}"
            );
        }
    }
}

#[test]
fn check_bad_move_leaves_the_prologue_score_and_spends_no_draw() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    for move_id in TWO_HIT_MOVES {
        assert_eq!(bad_move_score(move_id, &target), INITIAL, "{move_id:?}");
    }
}

#[test]
fn check_bad_move_keeps_the_prologue_chart_penalty() {
    // Fighting and Ground are never very effective against Gastly's Levitate
    // or Ghost typing; Bug into Ghost is merely resisted.
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(bad_move_score(MoveId::DOUBLE_KICK, &gastly), CHART_IMMUNE);
    assert_eq!(bad_move_score(MoveId::BONEMERANG, &gastly), CHART_IMMUNE);
    assert_eq!(bad_move_score(MoveId::TWINEEDLE, &gastly), INITIAL);
}

#[test]
fn check_viability_and_setup_first_turn_leave_the_score_and_spend_no_draw() {
    let user_and_target = |move_id| (mon(TREECKO, &[move_id]), mon(MUDKIP, &[MoveId::POUND]));
    for move_id in TWO_HIT_MOVES {
        let (user, target) = user_and_target(move_id);
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES]);
        let mut scores = init_scores(&user, &mut rng);
        score_viability(
            &Dex::new(),
            &mut scores,
            0,
            move_id,
            &user,
            &target,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        assert_eq!(scores.values[0], INITIAL, "{move_id:?}");
        rng.assert_exhausted();
        for turn_counter in [FIRST_TURN, FIRST_TURN + 1] {
            score_first_turn_setup(&Dex::new(), &mut scores, 0, move_id, turn_counter, &mut rng)
                .unwrap();
            assert_eq!(scores.values[0], INITIAL, "{move_id:?} turn {turn_counter}");
            rng.assert_exhausted();
        }
        assert_eq!(rng.draws(), MAX_MON_MOVES);
    }
}

#[test]
fn try_to_faint_ordinary_and_finisher_scores_spend_no_draw() {
    let healthy = mon(MUDKIP, &[MoveId::POUND]);
    for move_id in TWO_HIT_MOVES {
        assert_eq!(try_to_faint(move_id, &healthy, &[]), (INITIAL, 0));
    }
}

/// Upstream's `Cmd_if_can_faint` reads one `AI_CalcDmg` strike
/// (`src/battle_ai_script_commands.c:1743`), so a target holding exactly that
/// damage is finished and one more HP is not; a two-strike estimate would
/// finish both.
#[test]
fn try_to_faint_estimates_one_strike() {
    let user = |move_id| mon(TREECKO, &[move_id]);
    for move_id in TWO_HIT_MOVES {
        let damage = damage_of(move_id, &user(move_id), &mon(MUDKIP, &[MoveId::POUND]));
        assert!(damage > 0, "{move_id:?}");
        let finishable = at_hp(mon(MUDKIP, &[MoveId::POUND]), damage);
        assert_eq!(try_to_faint(move_id, &finishable, &[]), (FINISHER, 0));
        let survivor = at_hp(mon(MUDKIP, &[MoveId::POUND]), damage + 1);
        assert_eq!(try_to_faint(move_id, &survivor, &[]), (INITIAL, 0));
    }
}

#[test]
fn try_to_faint_rolls_once_for_a_quadruple_effective_hit() {
    for (move_id, species) in MOVES_WITH_QUADRUPLE_TARGET {
        let target = mon(species, &[MoveId::POUND]);
        assert!(
            is_quadruple_effective(&Dex::new(), move_id, &mon(TREECKO, &[move_id]), &target)
                .unwrap(),
            "{move_id:?} fixture"
        );
        assert_eq!(
            try_to_faint(move_id, &target, &[BELOW_QUADRUPLE_THRESHOLD]),
            (INITIAL, 1),
            "{move_id:?}"
        );
        assert_eq!(
            try_to_faint(move_id, &target, &[AT_QUADRUPLE_THRESHOLD]),
            (QUADRUPLE_BONUS, 1),
            "{move_id:?}"
        );
    }
}

#[test]
fn the_chooser_spends_only_the_initialisation_and_tie_break_draws_under_every_combination() {
    let player = mon(MUDKIP, &[MoveId::POUND]);
    for flags in flag_combinations() {
        for move_id in TWO_HIT_MOVES {
            let enemy = mon(TREECKO, &[move_id]);
            let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES + 1]);
            let action = choose_trainer_action(
                &Dex::new(),
                &enemy,
                &player,
                flags,
                FIRST_TURN,
                crate::pokemon::MOVE_NONE,
                &mut rng,
            );
            assert_eq!(action, Ok(EnemyAction::Move(0)), "{move_id:?} {flags:?}");
            assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "{move_id:?} {flags:?}");
            rng.assert_exhausted();
        }
    }
}
