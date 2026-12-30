//! `EFFECT_ENDEAVOR` under `AI_CheckBadMove`: `AI_CBM_HighRiskForDamage`
//! (`data/battle_ai_scripts.s:203`, `:368`-`:376`). Its `AI_CheckViability` row
//! (`:760`) is not ported, so only a `CHECK_BAD_MOVE`-only trainer carries it.

use super::{choose_trainer_action, ensure_scoreable, score_bad_move, MoveScores};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const MINUS_10: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const GASTLY: SpeciesId = SpeciesId(92);
const SHEDINJA: SpeciesId = SpeciesId(303);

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

/// A Wonder Guard target the chart does not make immune to a Normal move.
fn wonder_guard_water_target() -> BattlePokemon {
    let mut target = mon(SHEDINJA, &[MoveId::POUND]);
    assert_eq!(target.ability(), AbilityId::WONDER_GUARD);
    target.set_temporary_type(Type::Water);
    target
}

/// Scores slot 0 under `AI_CheckBadMove` alone, requiring the simulated-damage
/// initialisation draws to be the only ones the script spends.
fn bad_move_score(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let data = *Dex::new().move_data(MoveId::ENDEAVOR).unwrap();
    assert_eq!((data.effect, data.power), (MoveEffect::ENDEAVOR, 1));
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, MoveId::ENDEAVOR, user, target).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn a_ghost_target_scores_minus_ten_once() {
    let user = mon(TREECKO, &[MoveId::ENDEAVOR]);
    assert_eq!(
        bad_move_score(&user, &mon(GASTLY, &[MoveId::POUND])),
        MINUS_10
    );
}

#[test]
fn a_wonder_guard_target_scores_minus_ten_without_a_chart_immunity() {
    let user = mon(TREECKO, &[MoveId::ENDEAVOR]);
    let target = wonder_guard_water_target();
    assert_eq!(target.types(), [Type::Water, Type::Water]);
    assert_eq!(bad_move_score(&user, &target), MINUS_10);
}

#[test]
fn an_ordinary_target_keeps_the_full_score() {
    let user = mon(TREECKO, &[MoveId::ENDEAVOR]);
    assert_eq!(
        bad_move_score(&user, &mon(MUDKIP, &[MoveId::POUND])),
        UNCHANGED_SCORE
    );
}

#[test]
fn relative_hp_adds_no_penalty_even_where_the_move_would_fail() {
    let target = mon(MUDKIP, &[MoveId::POUND]);

    // Endeavor fails when the user's HP is not below the target's.
    let healthy_user = mon(TREECKO, &[MoveId::ENDEAVOR]);
    let mut wounded_target = mon(MUDKIP, &[MoveId::POUND]);
    wounded_target.apply_damage(wounded_target.current_hp() - 1);
    assert!(healthy_user.current_hp() > wounded_target.current_hp());
    assert_eq!(
        bad_move_score(&healthy_user, &wounded_target),
        UNCHANGED_SCORE
    );

    // And where it would succeed.
    let mut wounded_user = mon(TREECKO, &[MoveId::ENDEAVOR]);
    wounded_user.apply_damage(wounded_user.current_hp() - 1);
    assert!(wounded_user.current_hp() < target.current_hp());
    assert_eq!(bad_move_score(&wounded_user, &target), UNCHANGED_SCORE);
}

#[test]
fn only_a_check_bad_move_only_trainer_admits_endeavor() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    assert_eq!(
        ensure_scoreable(&dex, MoveId::ENDEAVOR, AiFlags::NONE),
        Ok(())
    );
    for mask in 1_u8..16 {
        let flags = scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script));
        let expected = if flags == AiFlags::CHECK_BAD_MOVE {
            Ok(())
        } else {
            Err(BattleError::UnscoreableMoveEffect(MoveId::ENDEAVOR))
        };
        assert_eq!(
            ensure_scoreable(&dex, MoveId::ENDEAVOR, flags),
            expected,
            "mask {mask:#06b}"
        );
    }
}

#[test]
fn the_chooser_drops_endeavor_on_an_immune_target_and_spends_one_tie_break_draw() {
    let enemy = mon(TREECKO, &[MoveId::ENDEAVOR, MoveId::MEGA_DRAIN]);
    let choose = |player: &BattlePokemon, tie_break: u16| {
        let mut rng = SequenceRng::new([0, 0, 0, 0, tie_break]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            player,
            AiFlags::CHECK_BAD_MOVE,
            1,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        );
        rng.assert_exhausted();
        (action, rng.draws())
    };

    // Endeavor is -10 against Ghost and Wonder Guard, so Mega Drain, super effective against the retyped Wonder Guard target, wins whatever the tie-break says.
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    let wonder_guard = wonder_guard_water_target();
    for player in [&gastly, &wonder_guard] {
        for tie_break in [0, 1] {
            assert_eq!(
                choose(player, tie_break),
                (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
            );
        }
    }

    // An ordinary target leaves the two tied, so the tie-break decides.
    let mudkip = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(
        choose(&mudkip, 0),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 1)
    );
    assert_eq!(
        choose(&mudkip, 1),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
    );

    // A viability trainer is refused before the initialisation draws.
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        choose_trainer_action(
            &Dex::new(),
            &enemy,
            &mudkip,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
            1,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::ENDEAVOR)),
    );
    rng.assert_exhausted();
}
