//! `EFFECT_SPITE` has no row in any enabled AI script
//! (`data/battle_ai_scripts.s:105-214,652-776,2616-2705`; its move data is
//! `src/data/battle_moves.h:2343-2354`), so each script leaves it alone after the
//! shared prologue and damage paths, exactly as for Splash.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_first_turn_setup,
    score_try_to_faint, score_viability, MoveScores, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 5;
const INITIAL: i8 = 100;
const FULL_DAMAGE_DRAW: u16 = 0;
/// A turn past the first, where `AI_SetupFirstTurn` ends at its turn-count test.
const LATER_TURN: u8 = 1;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
/// Ghost/Poison: Normal-immune, so Pound scores -10 against it.
const GASTLY: SpeciesId = SpeciesId(92);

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

fn all_flag_combinations() -> impl Iterator<Item = AiFlags> {
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    (0..1_u32 << scripts.len()).map(move |mask| {
        scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask >> bit & 1 == 1)
            .fold(AiFlags::NONE, |flags, (_, script)| flags.union(*script))
    })
}

fn all_scripts() -> AiFlags {
    AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN)
}

/// Fresh scores after the initialisation draws, plus the generator holding `tail`.
fn scores_for(user: &BattlePokemon, tail: &[u16]) -> (MoveScores, SequenceRng) {
    let script = [FULL_DAMAGE_DRAW; MAX_MON_MOVES]
        .into_iter()
        .chain(tail.iter().copied());
    let mut rng = SequenceRng::new(script);
    let scores = MoveScores::initialize(user, &mut rng);
    (scores, rng)
}

/// Slot 0's `AI_CheckBadMove` score; the script must not draw.
fn bad_move_score(move_id: MoveId, target: &BattlePokemon) -> i8 {
    ensure_scoreable(&Dex::new(), move_id, AiFlags::CHECK_BAD_MOVE).unwrap();
    let user = mon(TREECKO, &[move_id]);
    let (mut scores, rng) = scores_for(&user, &[]);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, &user, target).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

/// Slot `slot`'s `AI_TryToFaint` score; the script must not draw.
fn try_to_faint_score(user: &BattlePokemon, slot: usize, target: &BattlePokemon) -> i8 {
    let move_id = user.moves()[slot].move_id;
    ensure_scoreable(&Dex::new(), move_id, AiFlags::TRY_TO_FAINT).unwrap();
    let (mut scores, mut rng) = scores_for(user, &[]);
    score_try_to_faint(
        &Dex::new(),
        &mut scores,
        slot,
        move_id,
        user,
        target,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    scores.values[slot]
}

#[test]
fn every_scoring_flag_combination_admits_spite() {
    let dex = Dex::new();
    for flags in all_flag_combinations() {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::SPITE, flags),
            Ok(()),
            "Spite under {flags:?}"
        );
        assert_eq!(
            crate::battle::trainer::ensure_move_playable(&dex, MoveId::SPITE, flags),
            Ok(()),
            "Spite under {flags:?}"
        );
    }
}

#[test]
fn admission_stays_refused_where_a_branch_is_unported() {
    // Minimize still lacks its `AI_CheckViability` and `AI_SetupFirstTurn` branches, so
    // admitting Spite did not loosen the per-flag screen.
    let dex = Dex::new();
    for flags in all_flag_combinations() {
        let needs_unported =
            flags.contains(AiFlags::CHECK_VIABILITY) || flags.contains(AiFlags::SETUP_FIRST_TURN);
        let expected = if needs_unported {
            Err(BattleError::UnscoreableMoveEffect(MoveId::MINIMIZE))
        } else {
            Ok(())
        };
        assert_eq!(
            ensure_scoreable(&dex, MoveId::MINIMIZE, flags),
            expected,
            "Minimize under {flags:?}"
        );
    }
}

#[test]
fn check_bad_move_scores_spite_like_splash_through_the_prologue() {
    // Spite has no power, so the chart gate is skipped: neither a Water target nor a
    // Ghost/Poison one moves the initial score.
    for species in [MUDKIP, GASTLY] {
        let target = mon(species, &[MoveId::POUND]);
        assert_eq!(bad_move_score(MoveId::SPITE, &target), INITIAL);
        assert_eq!(
            bad_move_score(MoveId::SPITE, &target),
            bad_move_score(MoveId::SPLASH, &target)
        );
    }
}

#[test]
fn check_viability_leaves_spite_unchanged_without_a_draw() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    ensure_scoreable(&Dex::new(), MoveId::SPITE, AiFlags::CHECK_VIABILITY).unwrap();
    let user = mon(TREECKO, &[MoveId::SPITE]);
    let (mut scores, mut rng) = scores_for(&user, &[]);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SPITE,
        &user,
        &target,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(scores.values[0], INITIAL);
}

#[test]
fn try_to_faint_leaves_spite_unchanged_even_beside_a_stronger_slot_or_a_weak_target() {
    let healthy = mon(MUDKIP, &[MoveId::POUND]);
    let user = mon(TREECKO, &[MoveId::SPITE]);
    assert_eq!(try_to_faint_score(&user, 0, &healthy), INITIAL);

    // A powerless move cannot faint the target and is never in the power comparison, so a
    // damaging rival slot costs it nothing.
    let user = mon(TREECKO, &[MoveId::SPITE, MoveId::SLASH]);
    assert_eq!(try_to_faint_score(&user, 0, &healthy), INITIAL);

    let mut nearly_fainted = mon(MUDKIP, &[MoveId::POUND]);
    nearly_fainted.apply_damage(nearly_fainted.current_hp() - 1);
    assert_eq!(nearly_fainted.current_hp(), 1);
    assert_eq!(try_to_faint_score(&user, 0, &nearly_fainted), INITIAL);
}

#[test]
fn first_turn_setup_leaves_spite_unchanged_without_a_draw() {
    let user = mon(TREECKO, &[MoveId::SPITE]);
    for turn in [FIRST_TURN, LATER_TURN] {
        ensure_scoreable(&Dex::new(), MoveId::SPITE, AiFlags::SETUP_FIRST_TURN).unwrap();
        let (mut scores, mut rng) = scores_for(&user, &[]);
        score_first_turn_setup(&Dex::new(), &mut scores, 0, MoveId::SPITE, turn, &mut rng).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], INITIAL, "turn {turn}");
    }
}

#[test]
fn the_chooser_selects_a_lone_spite_and_exhausts_its_rng_under_every_flag_combination() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let enemy = mon(TREECKO, &[MoveId::SPITE]);
    for flags in all_flag_combinations() {
        // Initialisation draws, then the one tie-break selection draw.
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES + 1]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            flags,
            FIRST_TURN,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(0), "{flags:?}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "{flags:?}");
        rng.assert_exhausted();
    }
}

#[test]
fn the_chooser_picks_spite_over_a_move_the_chart_makes_immune() {
    // Pound is Normal against a Ghost: -10 under `AI_CheckBadMove`, while Spite stays at 100.
    let target = mon(GASTLY, &[MoveId::POUND]);
    let enemy = mon(TREECKO, &[MoveId::POUND, MoveId::SPITE]);
    for flags in [AiFlags::CHECK_BAD_MOVE, all_scripts()] {
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES + 1]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            flags,
            FIRST_TURN,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(1), "{flags:?}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "{flags:?}");
        rng.assert_exhausted();
    }
}

#[test]
fn spite_ties_with_splash_and_the_selection_draw_picks_between_them() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let enemy = mon(TREECKO, &[MoveId::SPLASH, MoveId::SPITE]);
    for (draw, expected_slot) in [(0, 0), (1, 1), (2, 0), (3, 1)] {
        let script = [FULL_DAMAGE_DRAW; MAX_MON_MOVES].into_iter().chain([draw]);
        let mut rng = SequenceRng::new(script);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            all_scripts(),
            FIRST_TURN,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(expected_slot), "draw {draw}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "draw {draw}");
        rng.assert_exhausted();
    }
}
