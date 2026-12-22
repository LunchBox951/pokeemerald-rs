//! `EFFECT_SUPER_FANG` under the trainer AI: `AI_CBM_HighRiskForDamage`
//! (`data/battle_ai_scripts.s:129`, `:368`-`:376`) and `AI_CV_SuperFang`
//! (`:684`, `:1430`-`:1433`). Its power of 1 keeps it out of the
//! simulated-damage reads of `AI_TryToFaint`, and it is absent from the
//! `AI_SetupFirstTurn` list.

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
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 99;
const MINUS_10: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

/// `if_hp_more_than AI_TARGET, 50` spares 51% and above.
const SPARED_TARGET_HP: u32 = 51;
const PENALISED_TARGET_HP: u32 = 50;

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

/// Leaves `pokemon` at the largest HP whose truncated percentage is `percent`
/// (`100 * hp / maxHP`, `src/battle_ai_script_commands.c:737`).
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

/// Scores slot 0 under `AI_CheckViability` after the simulated-damage
/// initialisation draws, requiring the branch to spend nothing further.
fn viability(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    assert_eq!(rng.draws(), INIT_DRAWS);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SUPER_FANG,
        user,
        target,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_move_carries_the_super_fang_effect_with_power_one() {
    let data = *Dex::new().move_data(MoveId::SUPER_FANG).unwrap();
    assert_eq!(data.effect, MoveEffect::SUPER_FANG);
    assert_eq!(data.power, 1);
}

#[test]
fn a_target_above_half_hp_is_spared_with_no_draw() {
    let user = mon(TREECKO, &[MoveId::SUPER_FANG]);
    let full = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(viability(&user, &full), UNCHANGED_SCORE);
    let spared = at_hp_percent(mon(MUDKIP, &[MoveId::POUND]), SPARED_TARGET_HP);
    assert_eq!(viability(&user, &spared), UNCHANGED_SCORE);
}

#[test]
fn a_target_at_or_below_half_hp_costs_one_point_with_no_draw() {
    let user = mon(TREECKO, &[MoveId::SUPER_FANG]);
    let half = at_hp_percent(mon(MUDKIP, &[MoveId::POUND]), PENALISED_TARGET_HP);
    assert_eq!(viability(&user, &half), PENALISED_SCORE);
    let mut one_hp = mon(MUDKIP, &[MoveId::POUND]);
    one_hp.apply_damage(one_hp.current_hp() - 1);
    assert_eq!(viability(&user, &one_hp), PENALISED_SCORE);
}

#[test]
fn the_users_own_hp_does_not_change_the_score() {
    let user = at_hp_percent(mon(TREECKO, &[MoveId::SUPER_FANG]), 1);
    let target = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(viability(&user, &target), UNCHANGED_SCORE);
}

#[test]
fn check_bad_move_scores_a_chart_immune_target_once_at_minus_ten() {
    let dex = Dex::new();
    let score = |target: &BattlePokemon| {
        let user = mon(TREECKO, &[MoveId::SUPER_FANG]);
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_bad_move(
            &dex,
            &mut scores,
            0,
            MoveId::SUPER_FANG,
            &user,
            target,
            false,
        )
        .unwrap();
        rng.assert_exhausted();
        scores.values[0]
    };
    assert_eq!(score(&mon(GASTLY, &[MoveId::POUND])), MINUS_10);
    assert_eq!(score(&mon(SHEDINJA, &[MoveId::POUND])), MINUS_10);
    assert_eq!(score(&mon(MUDKIP, &[MoveId::POUND])), UNCHANGED_SCORE);
}

#[test]
fn try_to_faint_never_simulates_super_fang_damage() {
    // `Cmd_if_can_faint` returns at once for a move of power below 2
    // (`src/battle_ai_script_commands.c:1745`-`:1749`), so a target at 1 HP
    // earns no finisher bonus.
    let mut target = mon(MUDKIP, &[MoveId::POUND]);
    target.apply_damage(target.current_hp() - 1);
    let user = mon(TREECKO, &[MoveId::SUPER_FANG]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_try_to_faint(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::SUPER_FANG,
        &user,
        &target,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(scores.values[0], UNCHANGED_SCORE);
}

#[test]
fn super_fang_is_never_the_weaker_move_and_adds_no_power_for_the_others() {
    // `get_how_powerful_move_is` answers `MOVE_POWER_OTHER` for a power-1
    // move (`:1185`-`:1186`) and treats its slot as 0 damage in another
    // move's comparison (`:1196`-`:1217`).
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let user = mon(TREECKO, &[MoveId::SUPER_FANG, MoveId::POUND]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    for (slot, move_id) in [(0, MoveId::SUPER_FANG), (1, MoveId::POUND)] {
        score_try_to_faint(
            &Dex::new(),
            &mut scores,
            slot,
            move_id,
            &user,
            &target,
            &mut rng,
        )
        .unwrap();
    }
    assert_eq!(scores.values[..2], [UNCHANGED_SCORE, UNCHANGED_SCORE]);
    rng.assert_exhausted();
}

#[test]
fn setup_first_turn_leaves_super_fang_alone_without_a_draw() {
    let user = mon(TREECKO, &[MoveId::SUPER_FANG]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_first_turn_setup(&Dex::new(), &mut scores, 0, MoveId::SUPER_FANG, 0, &mut rng).unwrap();
    rng.assert_exhausted();
    assert_eq!(scores.values[0], UNCHANGED_SCORE);
}

#[test]
fn every_scoring_flag_combination_admits_super_fang() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    assert_eq!(
        ensure_scoreable(&dex, MoveId::SUPER_FANG, AiFlags::NONE),
        Ok(())
    );
    for mask in 1_u8..16 {
        let flags = scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::SUPER_FANG, flags),
            Ok(()),
            "mask {mask:#06b}"
        );
    }
}

#[test]
fn admitting_super_fang_leaves_sonic_boom_check_bad_move_only() {
    assert_eq!(
        ensure_scoreable(
            &Dex::new(),
            MoveId::SONIC_BOOM,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY)
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::SONIC_BOOM)),
    );
}

#[test]
fn the_chooser_spends_one_tie_break_draw_after_initialisation() {
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    let enemy = mon(TREECKO, &[MoveId::SUPER_FANG, MoveId::POUND]);
    let choose = |player: &BattlePokemon, tie_break: u16| {
        let mut rng = SequenceRng::new([0, 0, 0, 0, tie_break]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            player,
            flags,
            1,
            crate::pokemon::MOVE_NONE,
            false,
            &mut rng,
        );
        rng.assert_exhausted();
        (action, rng.draws())
    };

    // A healthy target leaves Super Fang tied with Pound, so the tie-break decides.
    let healthy = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(
        choose(&healthy, 0),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 1)
    );
    assert_eq!(
        choose(&healthy, 1),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
    );

    // At half HP Super Fang loses one without a draw, so Pound wins whatever the tie-break says.
    let wounded = at_hp_percent(mon(MUDKIP, &[MoveId::POUND]), PENALISED_TARGET_HP);
    for tie_break in [0, 1] {
        assert_eq!(
            choose(&wounded, tie_break),
            (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
        );
    }
}
