//! `AI_CV_PainSplit` (`data/battle_ai_scripts.s:715`, `:1768`-`:1783`): a
//! target below 80% HP costs one point before any Speed query; otherwise the
//! user gains one point at or below 40% HP against a target that is not
//! faster, or at or below 60% against a faster one, and loses one in every
//! other case. The percentages are `100 * hp / maxHP`, truncated
//! (`src/battle_ai_script_commands.c:713`-`:740`). The only draw is the speed
//! query's tie-break (`:1268`-`:1273`). `AI_CheckBadMove` does not list the
//! effect (`:105`-`:214`), `AI_SetupFirstTurn` does not roll for it
//! (`:2649`-`:2705`), and `AI_TryToFaint` skips a powerless move.
//! `AI_HPAware` lists it (`:3125`, `:3178`) but that flag is not supported.

use super::{
    choose_trainer_action, current_hp_percent, ensure_scoreable, score_bad_move,
    score_first_turn_setup, score_try_to_faint, score_viability, MoveScores, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const INITIAL: i8 = 100;
const INIT_DRAWS: usize = MAX_MON_MOVES;
const FULL_DAMAGE_DRAW: u16 = 0;

/// Base Speed 70.
const TREECKO: SpeciesId = SpeciesId(277);
/// Base Speed 40.
const MUDKIP: SpeciesId = SpeciesId(283);

/// `if_hp_less_than AI_TARGET, 80`: 79 branches, 80 falls through.
const TARGET_BELOW: u32 = 79;
const TARGET_AT: u32 = 80;
/// `if_hp_more_than AI_USER, 40` against a target that is not faster.
const SLOWER_AT: u32 = 40;
const SLOWER_ABOVE: u32 = 41;
/// `if_hp_more_than AI_USER, 60` against a faster target.
const FASTER_AT: u32 = 60;
const FASTER_ABOVE: u32 = 61;

/// How the target's Speed compares with the user's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pairing {
    /// The target outspeeds the user (`if_target_faster` taken).
    TargetFaster,
    /// The user outspeeds the target.
    TargetSlower,
    /// Equal Speed: one tie-break draw, and the target is not "faster".
    Tied,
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

/// Leaves `pokemon` at the largest HP whose truncated percentage is `percent`.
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

/// A full-HP user and target in the requested Speed relation; the user knows
/// Pain Split and Pound.
fn pair(pairing: Pairing) -> (BattlePokemon, BattlePokemon) {
    let moves = [MoveId::PAIN_SPLIT, MoveId::POUND];
    let (user, target) = match pairing {
        Pairing::TargetFaster => (mon(MUDKIP, &moves), mon(TREECKO, &[MoveId::POUND])),
        Pairing::TargetSlower => (mon(TREECKO, &moves), mon(MUDKIP, &[MoveId::POUND])),
        Pairing::Tied => (mon(TREECKO, &moves), mon(TREECKO, &[MoveId::POUND])),
    };
    let (user_speed, target_speed) = (user.speed_for_turn_order(), target.speed_for_turn_order());
    match pairing {
        Pairing::TargetFaster => assert!(user_speed < target_speed),
        Pairing::TargetSlower => assert!(user_speed > target_speed),
        Pairing::Tied => assert_eq!(user_speed, target_speed),
    }
    (user, target)
}

fn scenario(
    pairing: Pairing,
    user_percent: u32,
    target_percent: u32,
) -> (BattlePokemon, BattlePokemon) {
    let (user, target) = pair(pairing);
    (
        at_hp_percent(user, user_percent),
        at_hp_percent(target, target_percent),
    )
}

/// Scores slot 0 under `AI_CheckViability` after the initialisation draws,
/// feeding `queued` to the branch. Returns the score and the draws the branch
/// itself took; the queue must be fully consumed.
fn viability(user: &BattlePokemon, target: &BattlePokemon, queued: &[u16]) -> (i8, usize) {
    let mut rng = SequenceRng::new(
        [FULL_DAMAGE_DRAW; INIT_DRAWS]
            .into_iter()
            .chain(queued.iter().copied()),
    );
    let mut scores = MoveScores::initialize(user, &mut rng);
    assert_eq!(rng.draws(), INIT_DRAWS);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::PAIN_SPLIT,
        user,
        target,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    (scores.values[0], rng.draws() - INIT_DRAWS)
}

/// A pairing's queue: one tie-break draw when Speed is equal, else nothing.
fn queue(pairing: Pairing) -> &'static [u16] {
    if pairing == Pairing::Tied {
        &[1]
    } else {
        &[]
    }
}

#[test]
fn a_target_below_80_percent_costs_one_point_before_any_speed_query() {
    // Even a tie draws nothing here: the HP test precedes `if_target_faster`.
    for pairing in [Pairing::TargetFaster, Pairing::TargetSlower, Pairing::Tied] {
        for user_percent in [1, 40, 41, 60, 61, 100] {
            let (user, target) = scenario(pairing, user_percent, TARGET_BELOW);
            assert_eq!(
                viability(&user, &target, &[]),
                (INITIAL - 1, 0),
                "{pairing:?} user {user_percent}%"
            );
        }
        for target_percent in [1, 50, 78] {
            let (user, target) = scenario(pairing, 100, target_percent);
            assert_eq!(
                viability(&user, &target, &[]),
                (INITIAL - 1, 0),
                "{pairing:?} target {target_percent}%"
            );
        }
    }
}

#[test]
fn a_target_at_80_percent_or_more_falls_through_to_the_user_hp_test() {
    // At 40% a slower target is a +1; the same user against a 79% target is -1.
    for target_percent in [TARGET_AT, 81, 100] {
        let (user, target) = scenario(Pairing::TargetSlower, SLOWER_AT, target_percent);
        assert_eq!(viability(&user, &target, &[]), (INITIAL + 1, 0));
        let (user, target) = scenario(Pairing::TargetFaster, FASTER_AT, target_percent);
        assert_eq!(viability(&user, &target, &[]), (INITIAL + 1, 0));
    }
    let (user, target) = scenario(Pairing::TargetSlower, SLOWER_AT, TARGET_BELOW);
    assert_eq!(viability(&user, &target, &[]), (INITIAL - 1, 0));
}

#[test]
fn a_slower_target_gains_a_point_only_at_or_below_40_percent_user_hp() {
    for (user_percent, expected) in [
        (1, INITIAL + 1),
        (SLOWER_AT - 1, INITIAL + 1),
        (SLOWER_AT, INITIAL + 1),
        (SLOWER_ABOVE, INITIAL - 1),
        (FASTER_AT, INITIAL - 1),
        (100, INITIAL - 1),
    ] {
        let (user, target) = scenario(Pairing::TargetSlower, user_percent, TARGET_AT);
        assert_eq!(
            viability(&user, &target, &[]),
            (expected, 0),
            "user {user_percent}%"
        );
    }
}

#[test]
fn a_faster_target_gains_a_point_only_at_or_below_60_percent_user_hp() {
    for (user_percent, expected) in [
        (1, INITIAL + 1),
        (SLOWER_ABOVE, INITIAL + 1),
        (FASTER_AT - 1, INITIAL + 1),
        (FASTER_AT, INITIAL + 1),
        (FASTER_ABOVE, INITIAL - 1),
        (100, INITIAL - 1),
    ] {
        let (user, target) = scenario(Pairing::TargetFaster, user_percent, TARGET_AT);
        assert_eq!(
            viability(&user, &target, &[]),
            (expected, 0),
            "user {user_percent}%"
        );
    }
}

#[test]
fn the_band_between_41_and_60_percent_depends_on_who_is_faster() {
    for user_percent in [SLOWER_ABOVE, 50, FASTER_AT] {
        let (user, target) = scenario(Pairing::TargetFaster, user_percent, 100);
        assert_eq!(viability(&user, &target, &[]).0, INITIAL + 1);
        let (user, target) = scenario(Pairing::TargetSlower, user_percent, 100);
        assert_eq!(viability(&user, &target, &[]).0, INITIAL - 1);
    }
}

#[test]
fn a_speed_tie_spends_one_draw_whatever_it_returns_and_counts_as_not_faster() {
    // Either draw value leaves the target "not faster": the 40% cutoff applies.
    for draw in [0, 1, 2, 0xFFFE, 0xFFFF] {
        for (user_percent, expected) in [
            (SLOWER_AT, INITIAL + 1),
            (SLOWER_ABOVE, INITIAL - 1),
            (FASTER_AT, INITIAL - 1),
        ] {
            let (user, target) = scenario(Pairing::Tied, user_percent, 100);
            assert_eq!(
                viability(&user, &target, &[draw]),
                (expected, 1),
                "draw {draw} user {user_percent}%"
            );
        }
    }
}

#[test]
fn a_tied_speed_with_an_unpenalised_target_is_the_only_draw() {
    // The target test reads the target, not the user, so equal-HP mons differ
    // only by the target's own percentage.
    let (user, target) = scenario(Pairing::Tied, 100, TARGET_AT);
    assert_eq!(viability(&user, &target, &[0]), (INITIAL - 1, 1));
    let (user, target) = scenario(Pairing::Tied, 100, TARGET_BELOW);
    assert_eq!(viability(&user, &target, &[]), (INITIAL - 1, 0));
}

#[test]
fn check_bad_move_first_turn_setup_and_try_to_faint_leave_the_score_alone() {
    let dex = Dex::new();
    for pairing in [Pairing::TargetFaster, Pairing::TargetSlower, Pairing::Tied] {
        let (user, target) = scenario(pairing, 30, 50);
        let fresh = |rng: &mut SequenceRng| MoveScores::initialize(&user, rng);

        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; INIT_DRAWS]);
        let mut scores = fresh(&mut rng);
        score_bad_move(&dex, &mut scores, 0, MoveId::PAIN_SPLIT, &user, &target).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], INITIAL, "{pairing:?} bad move");

        // A rolling setup effect would draw here; Pain Split must not.
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; INIT_DRAWS]);
        let mut scores = fresh(&mut rng);
        score_first_turn_setup(&dex, &mut scores, 0, MoveId::PAIN_SPLIT, 0, &mut rng).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], INITIAL, "{pairing:?} setup");

        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; INIT_DRAWS]);
        let mut scores = fresh(&mut rng);
        score_try_to_faint(
            &dex,
            &mut scores,
            0,
            MoveId::PAIN_SPLIT,
            &user,
            &target,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], INITIAL, "{pairing:?} try to faint");
    }
}

#[test]
fn a_chooser_with_viability_takes_exactly_the_documented_draws() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    // (pairing, user %, target %, final draw, expected slot, branch draws).
    // Pound stays at 100, so Pain Split leads at 101 and wins outright, or
    // trails at 99 and loses outright; the final draw is then irrelevant.
    for (pairing, user_percent, target_percent, expected, branch_draws) in [
        (Pairing::TargetSlower, 40, 80, EnemyAction::Move(0), 0),
        (Pairing::TargetSlower, 41, 80, EnemyAction::Move(1), 0),
        (Pairing::TargetFaster, 60, 100, EnemyAction::Move(0), 0),
        (Pairing::TargetFaster, 61, 100, EnemyAction::Move(1), 0),
        (Pairing::Tied, 40, 100, EnemyAction::Move(0), 1),
        (Pairing::Tied, 41, 100, EnemyAction::Move(1), 1),
        (Pairing::TargetFaster, 1, 79, EnemyAction::Move(1), 0),
        (Pairing::Tied, 1, 79, EnemyAction::Move(1), 0),
    ] {
        let (user, target) = scenario(pairing, user_percent, target_percent);
        let mut draws = vec![FULL_DAMAGE_DRAW; INIT_DRAWS];
        draws.extend(std::iter::repeat(1).take(branch_draws));
        draws.push(1);
        let mut rng = SequenceRng::new(draws);
        assert_eq!(
            choose_trainer_action(&dex, &user, &target, flags, 1, &mut rng),
            Ok(expected),
            "{pairing:?} user {user_percent}% target {target_percent}%"
        );
        assert_eq!(rng.draws(), INIT_DRAWS + branch_draws + 1);
        rng.assert_exhausted();
    }
}

#[test]
fn a_tied_chooser_breaks_a_score_tie_with_the_last_draw() {
    let dex = Dex::new();
    // Two Pain Split slots score the same, so the final draw picks between them.
    let moves = [MoveId::PAIN_SPLIT, MoveId::PAIN_SPLIT];
    let (user, target) = (
        at_hp_percent(mon(TREECKO, &moves), 40),
        at_hp_percent(mon(TREECKO, &[MoveId::POUND]), 100),
    );
    for (final_draw, slot) in [(0, 0), (1, 1)] {
        // Two slots each spend a tie draw, then the chooser draws once more.
        let mut rng = SequenceRng::new([0, 0, 0, 0, 1, 1, final_draw]);
        assert_eq!(
            choose_trainer_action(&dex, &user, &target, AiFlags::CHECK_VIABILITY, 1, &mut rng),
            Ok(EnemyAction::Move(slot))
        );
        assert_eq!(rng.draws(), INIT_DRAWS + 2 + 1);
        rng.assert_exhausted();
    }
}

#[test]
fn admission_covers_every_combination_of_the_supported_flags() {
    let dex = Dex::new();
    let singles = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    for mask in 0_u32..(1 << singles.len()) {
        let flags = singles
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |acc, (_, flag)| acc.union(*flag));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::PAIN_SPLIT, flags),
            Ok(()),
            "{flags:?}"
        );
        assert_eq!(
            crate::battle::trainer::ensure_move_playable(&dex, MoveId::PAIN_SPLIT, flags),
            Ok(()),
            "{flags:?}"
        );
    }
}

#[test]
fn neighbouring_unported_effects_stay_refused_per_flag() {
    let dex = Dex::new();
    // Leech Seed's `AI_CV_LeechSeed` and Toxic's viability branch are still
    // unported, so each flag that would reach them keeps refusing.
    for flags in [
        AiFlags::CHECK_VIABILITY,
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
        AiFlags::SETUP_FIRST_TURN.union(AiFlags::CHECK_VIABILITY),
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::LEECH_SEED, flags),
            Err(BattleError::UnscoreableMoveEffect(MoveId::LEECH_SEED)),
            "{flags:?}"
        );
    }
}

#[test]
fn the_hp_aware_flag_stays_unsupported_so_pain_split_is_not_admitted_under_it() {
    let dex = Dex::new();
    let (user, target) = scenario(Pairing::TargetSlower, 40, 100);
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        choose_trainer_action(
            &dex,
            &user,
            &target,
            AiFlags::CHECK_VIABILITY.union(AiFlags::HP_AWARE),
            1,
            &mut rng
        ),
        Err(BattleError::UnsupportedAiFlags(AiFlags::HP_AWARE))
    );
    assert_eq!(rng.draws(), 0);
}
