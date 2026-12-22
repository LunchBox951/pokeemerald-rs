//! `EFFECT_RECOIL` (Take Down, Submission) has no row in any enabled AI script
//! (`data/battle_ai_scripts.s:104-214,652-776,2616-2636,2649-2693`), so each
//! script scores it as an ordinary damaging move.

use super::{
    choose_trainer_action, ensure_scoreable, estimated_damage, score_bad_move, score_try_to_faint,
    score_viability, MoveScores, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 5;
const TARGET_LEVEL: u8 = 50;
const INITIAL: i8 = 100;
const FULL_DAMAGE_DRAW: u16 = 0;
const FIRST_TURN: u8 = 0;
/// `if_random_less_than 80` falls through at 80 and above.
const BELOW_QUADRUPLE_THRESHOLD: u16 = 79;
const AT_QUADRUPLE_THRESHOLD: u16 = 80;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const GASTLY: SpeciesId = SpeciesId(92);
/// Steel/Rock: Fighting is quadruple-effective.
const ARON: SpeciesId = SpeciesId::ARON;

const RECOIL_MOVES: [MoveId; 2] = [MoveId::TAKE_DOWN, MoveId::SUBMISSION];

fn mon_at(species: SpeciesId, level: u8, moves: &[MoveId]) -> BattlePokemon {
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

fn mon(species: SpeciesId, moves: &[MoveId]) -> BattlePokemon {
    mon_at(species, LEVEL, moves)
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

fn scores_for(user: &BattlePokemon, tail: &[u16]) -> (MoveScores, SequenceRng) {
    let script = [FULL_DAMAGE_DRAW; MAX_MON_MOVES]
        .into_iter()
        .chain(tail.iter().copied());
    let mut rng = SequenceRng::new(script);
    let scores = MoveScores::initialize(user, &mut rng);
    (scores, rng)
}

/// The move's `AI_CheckBadMove` score once admitted; the script must not draw.
fn bad_move_score(move_id: MoveId, target: &BattlePokemon) -> i8 {
    ensure_scoreable(&Dex::new(), move_id, AiFlags::CHECK_BAD_MOVE).unwrap();
    let user = mon(TREECKO, &[move_id]);
    let (mut scores, rng) = scores_for(&user, &[]);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, &user, target, false).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

/// Slot `slot`'s `AI_TryToFaint` score once admitted, and the draws it alone spent. A draw
/// past `tail` panics.
fn try_to_faint(
    user: &BattlePokemon,
    slot: usize,
    target: &BattlePokemon,
    tail: &[u16],
) -> (i8, usize) {
    let move_id = user.moves()[slot].move_id;
    ensure_scoreable(&Dex::new(), move_id, AiFlags::TRY_TO_FAINT).unwrap();
    let (mut scores, mut rng) = scores_for(user, tail);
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
    (scores.values[slot], rng.draws() - MAX_MON_MOVES)
}

fn damage_of(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> u32 {
    estimated_damage(&Dex::new(), move_id, user, target, PERCENT_SCALE).unwrap()
}

fn at_hp(mut target: BattlePokemon, hp: u32) -> BattlePokemon {
    target.apply_damage(target.current_hp() - hp);
    assert_eq!(target.current_hp(), hp);
    target
}

#[test]
fn every_scoring_flag_combination_admits_take_down_and_submission() {
    let dex = Dex::new();
    for flags in all_flag_combinations() {
        for move_id in RECOIL_MOVES {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} under {flags:?}"
            );
            assert_eq!(
                crate::battle::trainer::ensure_move_playable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} under {flags:?}"
            );
        }
    }
    // Minimize's `AI_CheckViability` handler is still unported, so admission stays selective.
    assert_eq!(
        ensure_scoreable(&dex, MoveId::MINIMIZE, AiFlags::CHECK_VIABILITY),
        Err(BattleError::UnscoreableMoveEffect(MoveId::MINIMIZE))
    );
}

#[test]
fn check_bad_move_scores_recoil_only_through_the_prologue() {
    let neutral = mon(MUDKIP, &[MoveId::POUND]);
    let ghost = mon(GASTLY, &[MoveId::POUND]);
    for move_id in RECOIL_MOVES {
        assert_eq!(bad_move_score(move_id, &neutral), INITIAL, "{move_id:?}");
        assert_eq!(bad_move_score(move_id, &ghost), INITIAL - 10, "{move_id:?}");
    }
}

#[test]
fn check_viability_leaves_recoil_unchanged_without_a_draw() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    for move_id in RECOIL_MOVES {
        ensure_scoreable(&Dex::new(), move_id, AiFlags::CHECK_VIABILITY).unwrap();
        let user = mon(TREECKO, &[move_id]);
        let (mut scores, mut rng) = scores_for(&user, &[]);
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
        rng.assert_exhausted();
        assert_eq!(scores.values[0], INITIAL, "{move_id:?}");
    }
}

#[test]
fn a_recoil_finisher_scores_four_and_one_hp_more_does_not() {
    for move_id in RECOIL_MOVES {
        let user = mon(TREECKO, &[move_id]);
        let damage = damage_of(move_id, &user, &mon(MUDKIP, &[MoveId::POUND]));
        let finishable = at_hp(mon(MUDKIP, &[MoveId::POUND]), damage);
        assert_eq!(
            try_to_faint(&user, 0, &finishable, &[]),
            (INITIAL + 4, 0),
            "{move_id:?}"
        );
        let healthy = at_hp(mon(MUDKIP, &[MoveId::POUND]), damage + 1);
        assert_eq!(
            try_to_faint(&user, 0, &healthy, &[]),
            (INITIAL, 0),
            "{move_id:?}"
        );
    }
}

#[test]
fn a_weaker_recoil_move_loses_one_to_a_stronger_rival_slot() {
    let user = mon(MUDKIP, &[MoveId::SUBMISSION, MoveId::TAKE_DOWN]);
    let target = mon(TREECKO, &[MoveId::POUND]);
    assert!(
        damage_of(MoveId::TAKE_DOWN, &user, &target)
            > damage_of(MoveId::SUBMISSION, &user, &target)
    );
    assert_eq!(try_to_faint(&user, 0, &target, &[]), (INITIAL - 1, 0));
    assert_eq!(try_to_faint(&user, 1, &target, &[]), (INITIAL, 0));
}

#[test]
fn a_quadruple_effective_submission_draws_once_and_gains_two_from_80() {
    let user = mon(TREECKO, &[MoveId::SUBMISSION]);
    let target = mon_at(ARON, TARGET_LEVEL, &[MoveId::POUND]);
    assert!(damage_of(MoveId::SUBMISSION, &user, &target) < target.current_hp());
    for roll in [
        0,
        BELOW_QUADRUPLE_THRESHOLD,
        256 | BELOW_QUADRUPLE_THRESHOLD,
    ] {
        assert_eq!(
            try_to_faint(&user, 0, &target, &[roll]),
            (INITIAL, 1),
            "roll {roll:#x}"
        );
    }
    for roll in [AT_QUADRUPLE_THRESHOLD, 255, 256 | AT_QUADRUPLE_THRESHOLD] {
        assert_eq!(
            try_to_faint(&user, 0, &target, &[roll]),
            (INITIAL + 2, 1),
            "roll {roll:#x}"
        );
    }
    // Take Down is Normal, never quadruple-effective, so it draws nothing.
    let user = mon(TREECKO, &[MoveId::TAKE_DOWN]);
    assert_eq!(try_to_faint(&user, 0, &target, &[]), (INITIAL, 0));
}

#[test]
fn the_full_pipeline_spends_only_initialisation_and_selection_draws() {
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    let target = mon(MUDKIP, &[MoveId::POUND]);
    for move_id in RECOIL_MOVES {
        let enemy = mon(TREECKO, &[move_id]);
        // Initialisation draws, then the tie-break selection.
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES + 1]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target,
            flags,
            FIRST_TURN,
            crate::pokemon::MOVE_NONE,
            false,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(0), "{move_id:?}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "{move_id:?}");
        rng.assert_exhausted();
    }
}

#[test]
fn an_exhausted_recoil_party_still_forces_struggle_without_drawing() {
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::TRY_TO_FAINT);
    let mut enemy = mon(TREECKO, &RECOIL_MOVES);
    for slot in 0..RECOIL_MOVES.len() {
        while enemy.moves()[slot].pp > 0 {
            enemy.deduct_pp(slot).unwrap();
        }
    }
    let mut rng = SequenceRng::new([]);
    let action = choose_trainer_action(
        &Dex::new(),
        &enemy,
        &mon(MUDKIP, &[MoveId::POUND]),
        flags,
        FIRST_TURN,
        crate::pokemon::MOVE_NONE,
        false,
        &mut rng,
    )
    .unwrap();
    assert_eq!(action, EnemyAction::Struggle);
    assert_eq!(rng.draws(), 0);
}
