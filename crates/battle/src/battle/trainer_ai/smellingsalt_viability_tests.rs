//! `AI_CV_SmellingSalt` (`data/battle_ai_scripts.s:751`, `:2313`-`:2319`): one
//! point for a paralysed target, nothing otherwise, with no draw and no HP or
//! Speed test. Nothing else in `AI_CheckBadMove`, `AI_TryToFaint` or the
//! first-turn list names the effect, and the AI's damage estimate never
//! doubles it: the live doubling is the move script's `dmgMultiplier`, which
//! the AI resets to 1 before simulating
//! (`src/battle_ai_script_commands.c:1753`, `:1782`).

use super::{
    choose_trainer_action, ensure_scoreable, estimated_damage, score_bad_move, score_try_to_faint,
    score_viability, MoveScores, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const INITIAL: i8 = 100;
const INIT_DRAWS: usize = MAX_MON_MOVES;
const FULL_DAMAGE_DRAW: u16 = 0;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
/// Normal-immune Ghost target.
const GASTLY: SpeciesId = SpeciesId(92);

/// The estimate at each `100 - draw % 16` percentage for draws 0..=15.
const ESTIMATE_BY_DRAW: [u32; 16] = [
    26, 25, 25, 25, 24, 24, 24, 24, 23, 23, 23, 23, 22, 22, 22, 22,
];
/// Level 50 Treecko's 60-power Normal hit on a Mudkip with 110 HP at the full
/// roll, the same whether or not the target is paralysed.
const ESTIMATE_AT_FULL: u32 = 26;
/// Strength, 80 power, at the full roll against the same Mudkip.
const STRENGTH_AT_FULL: u32 = 34;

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

fn at_hp(mut pokemon: BattlePokemon, hp: u32) -> BattlePokemon {
    pokemon.apply_damage(pokemon.current_hp() - hp);
    assert_eq!(pokemon.current_hp(), hp);
    pokemon
}

fn paralysed(mut pokemon: BattlePokemon) -> BattlePokemon {
    pokemon.set_status1(Status1::Paralysed);
    pokemon
}

fn salt_user() -> BattlePokemon {
    mon(TREECKO, &[MoveId::SMELLING_SALT, MoveId::POUND])
}

fn target() -> BattlePokemon {
    mon(MUDKIP, &[MoveId::POUND])
}

fn estimate(user: &BattlePokemon, target: &BattlePokemon, percent: u32) -> u32 {
    estimated_damage(&Dex::new(), MoveId::SMELLING_SALT, user, target, percent).unwrap()
}

/// Scores slot 0 under `AI_CheckViability` after the initialisation draws,
/// feeding nothing to the branch and requiring it to draw nothing.
fn viability(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    assert_eq!(rng.draws(), INIT_DRAWS);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SMELLING_SALT,
        user,
        target,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(rng.draws(), INIT_DRAWS, "the branch draws nothing");
    scores.values[0]
}

/// Runs `AI_TryToFaint` on slot 0 after the initialisation draws.
fn try_to_faint(user: &BattlePokemon, target: &BattlePokemon) -> (i8, usize) {
    let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_try_to_faint(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SMELLING_SALT,
        user,
        target,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    (scores.values[0], rng.draws())
}

#[test]
fn only_a_paralysed_target_earns_the_point_and_nothing_is_drawn() {
    let user = salt_user();
    assert_eq!(viability(&user, &paralysed(target())), INITIAL + 1);
    assert_eq!(viability(&user, &target()), INITIAL);
    for status in [
        Status1::Poisoned,
        Status1::Burned,
        Status1::Frozen,
        Status1::Asleep { turns: 2 },
        Status1::BadPoisoned { counter: 0 },
        Status1::BadPoisoned { counter: 15 },
    ] {
        let mut other = target();
        other.set_status1(status);
        assert_eq!(viability(&user, &other), INITIAL, "{status:?}");
    }
    // The user's own paralysis is not the test.
    assert_eq!(viability(&paralysed(salt_user()), &target()), INITIAL);
    assert_eq!(
        viability(&paralysed(salt_user()), &paralysed(target())),
        INITIAL + 1
    );
}

#[test]
fn the_point_ignores_hp_speed_ties_and_type_immunity() {
    let max = target().stats().max_hp;
    // No HP boundary: the bonus is the same from 1 HP to full on either side,
    // including the 70% and 30% cutoffs other handlers test.
    for percent in [1, 29, 30, 31, 69, 70, 71, 100] {
        let hp = (max * percent / 100).max(1);
        let user = at_hp(salt_user(), hp.min(salt_user().stats().max_hp));
        let foe = at_hp(paralysed(target()), hp);
        assert_eq!(viability(&user, &foe), INITIAL + 1, "{percent}%");
    }
    // Equal effective Speed (both paralysed) draws no tie-break.
    let (tied_user, tied_foe) = (
        paralysed(salt_user()),
        paralysed(mon(TREECKO, &[MoveId::POUND])),
    );
    assert_eq!(
        tied_user.speed_for_turn_order(),
        tied_foe.speed_for_turn_order()
    );
    assert_eq!(viability(&tied_user, &tied_foe), INITIAL + 1, "speed tie");
    // The handler does not look at the chart: a paralysed Ghost still earns it.
    let ghost = paralysed(mon(GASTLY, &[MoveId::POUND]));
    assert_eq!(viability(&salt_user(), &ghost), INITIAL + 1);
}

#[test]
fn check_bad_move_adds_nothing_beyond_its_prologue() {
    let dex = Dex::new();
    let score_of = |user: &BattlePokemon, target: &BattlePokemon| {
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(user, &mut rng);
        score_bad_move(
            &dex,
            &mut scores,
            0,
            MoveId::SMELLING_SALT,
            user,
            target,
            false,
        )
        .unwrap();
        rng.assert_exhausted();
        scores.values[0]
    };
    assert_eq!(score_of(&salt_user(), &target()), INITIAL);
    assert_eq!(score_of(&salt_user(), &paralysed(target())), INITIAL);
    // The prologue still applies the chart's immunity penalty.
    let ghost = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(score_of(&salt_user(), &ghost), INITIAL - 10);
}

#[test]
fn the_estimate_never_doubles_for_a_paralysed_target() {
    let user = salt_user();
    for (draw, expected) in ESTIMATE_BY_DRAW.iter().enumerate() {
        let percent = PERCENT_SCALE - u32::try_from(draw).unwrap();
        assert_eq!(
            estimate(&user, &target(), percent),
            *expected,
            "draw {draw}"
        );
        assert_eq!(
            estimate(&user, &paralysed(target()), percent),
            *expected,
            "paralysed, draw {draw}"
        );
    }
    // The rolled percentage a real draw yields: a raw value wraps mod 16.
    let mut rng = SequenceRng::new([16, 17, 31, 32]);
    let scores = MoveScores::initialize(&user, &mut rng);
    assert_eq!(
        scores.simulated_damage_percent,
        [
            PERCENT_SCALE,
            PERCENT_SCALE - 1,
            PERCENT_SCALE - 15,
            PERCENT_SCALE
        ]
    );
}

#[test]
fn try_to_faint_finishes_at_the_undoubled_estimate_only() {
    let user = salt_user();
    let damage = ESTIMATE_AT_FULL;
    for status in [false, true] {
        let build = |hp| {
            let foe = at_hp(target(), hp);
            if status {
                paralysed(foe)
            } else {
                foe
            }
        };
        // At the estimate and one below it the move finishes (+4, no draw).
        assert_eq!(
            try_to_faint(&user, &build(damage)),
            (INITIAL + 4, INIT_DRAWS)
        );
        assert_eq!(
            try_to_faint(&user, &build(damage - 1)),
            (INITIAL + 4, INIT_DRAWS)
        );
        // One HP above it the AI sees no finisher: live doubling is invisible.
        assert_eq!(
            try_to_faint(&user, &build(damage + 1)),
            (INITIAL, INIT_DRAWS)
        );
        assert_eq!(
            try_to_faint(&user, &build(2 * damage)),
            (INITIAL, INIT_DRAWS)
        );
    }
}

#[test]
fn a_stronger_rival_demotes_smelling_salt_even_against_paralysis() {
    let user = mon(TREECKO, &[MoveId::SMELLING_SALT, MoveId::STRENGTH]);
    let foe = paralysed(target());
    let salt = estimate(&user, &foe, PERCENT_SCALE);
    let strength =
        estimated_damage(&Dex::new(), MoveId::STRENGTH, &user, &foe, PERCENT_SCALE).unwrap();
    assert_eq!((salt, strength), (ESTIMATE_AT_FULL, STRENGTH_AT_FULL));
    // A doubled Smelling Salt (52) would out-damage Strength; the AI's is 26.
    assert_eq!(try_to_faint(&user, &foe), (INITIAL - 1, INIT_DRAWS));
}

#[test]
fn admission_covers_every_supported_flag() {
    let dex = Dex::new();
    let combined = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    for flags in [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
        combined,
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::SMELLING_SALT, flags),
            Ok(()),
            "{flags:?}"
        );
        assert_eq!(
            crate::battle::trainer::ensure_move_playable(&dex, MoveId::SMELLING_SALT, flags),
            Ok(()),
            "{flags:?}"
        );
    }
    // Neighbouring unported effects stay refused.
    assert_eq!(
        ensure_scoreable(&dex, MoveId::TOXIC, AiFlags::CHECK_VIABILITY),
        Err(BattleError::UnscoreableMoveEffect(MoveId::TOXIC))
    );
}

#[test]
fn a_viability_trainer_prefers_smelling_salt_only_against_paralysis() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    // Pound ties at 100 with a healthy target, so the last draw (1) picks
    // slot 1; against paralysis Smelling Salt leads at 101 and the same draw
    // still picks it.
    for (foe, expected) in [
        (target(), EnemyAction::Move(1)),
        (paralysed(target()), EnemyAction::Move(0)),
    ] {
        for turn in [0, 1, 255] {
            let mut rng = SequenceRng::new([0, 0, 0, 0, 1]);
            assert_eq!(
                choose_trainer_action(
                    &dex,
                    &salt_user(),
                    &foe,
                    flags,
                    turn,
                    crate::pokemon::MOVE_NONE,
                    false,
                    &mut rng
                ),
                Ok(expected),
                "turn {turn}"
            );
            assert_eq!(rng.draws(), INIT_DRAWS + 1);
            rng.assert_exhausted();
        }
    }
}
