//! `EFFECT_FAKE_OUT`: `AI_CBM_FakeOut` (`data/battle_ai_scripts.s:187`,
//! `:506`-`:509`) subtracts 10 unless `is_first_turn_for AI_USER` is nonzero
//! (`src/battle_ai_script_commands.c:2102`-`:2114`), and `AI_CV_FakeOut`
//! (`:743`, `:2249`-`:2251`) adds 2 with no draw. Fake Out is a power-40 hit, so
//! the bad-move prologue, the power comparison and the faint check still see it.

use super::{
    choose_trainer_action, ensure_scoreable, score_bad_move, score_try_to_faint, score_viability,
    MoveScores, FIRST_TURN,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::{fixed_ivs, trainer_data, TrainerContext};
use crate::battle::{Battle, BattleKind, BattlerSide, BattlerState};
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES, MOVE_NONE};
use crate::script_rng::SequenceRng;
use assets::trainers::{AiFlags, TrainerId};
use assets::{MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED: i8 = 100;
const VIABILITY_BONUS: i8 = 102;
const NOT_FIRST_TURN: i8 = 90;
const NOT_FIRST_TURN_WITH_BONUS: i8 = 92;
const FINISHER_BONUS: i8 = 104;
const WEAKER_MOVE: i8 = 99;

const FIRST_TURN_STATE: bool = true;
const LATER_TURN_STATE: bool = false;

const MUDKIP: SpeciesId = SpeciesId(283);
const TREECKO: SpeciesId = SpeciesId(277);
const MEOWTH: SpeciesId = SpeciesId(52);
const SHEDINJA: SpeciesId = SpeciesId(303);
const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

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

fn at_one_hp(pokemon: BattlePokemon) -> BattlePokemon {
    let stats = pokemon.stats();
    pokemon.with_cached_stats(stats, 1)
}

fn init_draws() -> impl Iterator<Item = u16> {
    [0; MAX_MON_MOVES].into_iter()
}

fn bad_move_score(target: &BattlePokemon, first_turn: bool) -> i8 {
    let user = mon(MUDKIP, &[MoveId::FAKE_OUT]);
    let mut rng = SequenceRng::new(init_draws());
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::FAKE_OUT,
        &user,
        target,
        first_turn,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES);
    rng.assert_exhausted();
    scores.values[0]
}

fn viability_score(user: &BattlePokemon, target_last_move: MoveId) -> i8 {
    let mut rng = SequenceRng::new(init_draws());
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::FAKE_OUT,
        user,
        &mon(MEOWTH, &[MoveId::TACKLE]),
        target_last_move,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES);
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn fake_out_is_admitted_under_all_sixteen_flag_combinations() {
    let dex = Dex::new();
    for mask in 0_u8..16 {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::FAKE_OUT, flags_for(mask)),
            Ok(()),
            "mask {mask:#06b}"
        );
    }
}

#[test]
fn the_bad_move_row_leaves_a_first_turn_user_alone_and_penalises_a_later_one_by_ten() {
    let target = mon(MEOWTH, &[MoveId::TACKLE]);
    assert_eq!(bad_move_score(&target, FIRST_TURN_STATE), UNCHANGED);
    assert_eq!(bad_move_score(&target, LATER_TURN_STATE), NOT_FIRST_TURN);
}

#[test]
fn a_chart_immune_target_ends_the_prologue_before_the_first_turn_row() {
    let ghost = mon(SHEDINJA, &[MoveId::TACKLE]);
    assert_eq!(bad_move_score(&ghost, FIRST_TURN_STATE), NOT_FIRST_TURN);
    assert_eq!(bad_move_score(&ghost, LATER_TURN_STATE), NOT_FIRST_TURN);
}

#[test]
fn viability_adds_two_without_a_draw_whatever_the_state() {
    let healthy = mon(MUDKIP, &[MoveId::FAKE_OUT]);
    let wounded = at_one_hp(mon(MUDKIP, &[MoveId::FAKE_OUT]));
    for last_move in [MOVE_NONE, MoveId::TACKLE, MoveId::EMBER] {
        assert_eq!(viability_score(&healthy, last_move), VIABILITY_BONUS);
        assert_eq!(viability_score(&wounded, last_move), VIABILITY_BONUS);
    }
}

#[test]
fn fake_out_still_counts_as_the_strongest_power_40_move_in_the_comparison() {
    let user = mon(MUDKIP, &[MoveId::FAKE_OUT, MoveId::TACKLE]);
    let target = mon(MEOWTH, &[MoveId::TACKLE]);
    let mut rng = SequenceRng::new(init_draws());
    let mut scores = MoveScores::initialize(&user, &mut rng);
    for (slot, move_id) in [(0, MoveId::FAKE_OUT), (1, MoveId::TACKLE)] {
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
    assert_eq!(rng.draws(), MAX_MON_MOVES);
    assert_eq!(scores.values[..2], [UNCHANGED, WEAKER_MOVE]);
}

#[test]
fn a_fake_out_that_can_faint_the_target_takes_the_finisher_bonus() {
    let user = mon(MUDKIP, &[MoveId::GROWL, MoveId::FAKE_OUT]);
    let mut rng = SequenceRng::new(init_draws());
    let mut scores = MoveScores::initialize(&user, &mut rng);
    for (slot, move_id) in [(0, MoveId::GROWL), (1, MoveId::FAKE_OUT)] {
        score_try_to_faint(
            &Dex::new(),
            &mut scores,
            slot,
            move_id,
            &user,
            &at_one_hp(mon(MEOWTH, &[MoveId::TACKLE])),
            &mut rng,
        )
        .unwrap();
    }
    assert_eq!(rng.draws(), MAX_MON_MOVES);
    assert_eq!(scores.values[..2], [UNCHANGED, FINISHER_BONUS]);
}

fn chosen_slot(first_turn: bool) -> EnemyAction {
    let mut rng = SequenceRng::new(init_draws().chain([0]));
    let action = choose_trainer_action(
        &Dex::new(),
        &mon(MUDKIP, &[MoveId::FAKE_OUT, MoveId::TACKLE]),
        &mon(MEOWTH, &[MoveId::TACKLE]),
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
        FIRST_TURN,
        MOVE_NONE,
        first_turn,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
    rng.assert_exhausted();
    action
}

#[test]
fn the_chooser_sums_the_row_scores_into_the_selection_without_extra_draws() {
    assert_eq!(chosen_slot(FIRST_TURN_STATE), EnemyAction::Move(0));
    assert_eq!(chosen_slot(LATER_TURN_STATE), EnemyAction::Move(1));
}

#[test]
fn every_flag_combination_chooses_without_a_fake_out_specific_draw() {
    for mask in 0_u8..16 {
        let flags = flags_for(mask);
        let mut rng = SequenceRng::new(init_draws().chain([0]));
        let action = choose_trainer_action(
            &Dex::new(),
            &mon(MUDKIP, &[MoveId::FAKE_OUT]),
            &mon(MEOWTH, &[MoveId::TACKLE]),
            flags,
            FIRST_TURN,
            MOVE_NONE,
            FIRST_TURN_STATE,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(0), "mask {mask:#06b}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1, "mask {mask:#06b}");
        rng.assert_exhausted();
    }
}

struct ZeroRng;

impl BattleRng for ZeroRng {
    fn next_u16(&mut self) -> u16 {
        0
    }
}

fn battle_with_fake_out() -> Battle {
    let dex = Dex::new();
    let player = BattlePokemon::new(&dex, MEOWTH, 50, fixed_ivs(255), 0, vec![MoveId::TACKLE])
        .expect("dex-resident");
    let opener = BattlePokemon::new(&dex, TREECKO, 50, fixed_ivs(255), 0, vec![MoveId::TACKLE])
        .expect("dex-resident");
    let mut data = *trainer_data(MAY_ROUTE_103_MUDKIP).expect("known trainer");
    data.ai_flags = AiFlags::CHECK_BAD_MOVE;
    let mut battle = Battle::new_trainer(
        dex,
        player,
        MAY_ROUTE_103_MUDKIP,
        vec![opener],
        &mut ZeroRng,
    )
    .expect("a valid battle");
    battle.kind = BattleKind::Trainer(TrainerContext::new(MAY_ROUTE_103_MUDKIP, &data, Vec::new()));
    battle.enemy = mon(TREECKO, &[MoveId::TACKLE, MoveId::FAKE_OUT]);
    battle
}

fn pick_in_battle(battle: &mut Battle) -> EnemyAction {
    let mut rng = SequenceRng::new(init_draws().chain([1]));
    let action = battle.choose_enemy_action(&mut rng).unwrap();
    rng.assert_exhausted();
    action
}

#[test]
fn the_chooser_call_site_passes_the_enemys_live_first_turn_state() {
    let enemy = BattlerSide::Enemy.index();
    let player = BattlerSide::Player.index();

    let mut battle = battle_with_fake_out();
    assert_eq!(pick_in_battle(&mut battle), EnemyAction::Move(1));

    battle.battler_states[player].tick_first_turn();
    assert_eq!(pick_in_battle(&mut battle), EnemyAction::Move(1));

    battle.battler_states[enemy].tick_first_turn();
    assert_eq!(pick_in_battle(&mut battle), EnemyAction::Move(0));

    let native_ability = battle.enemy.native_ability();
    battle.battler_states[enemy] = BattlerState::after_switch_in(native_ability);
    assert_eq!(pick_in_battle(&mut battle), EnemyAction::Move(1));
    battle.battler_states[enemy].tick_first_turn();
    assert_eq!(pick_in_battle(&mut battle), EnemyAction::Move(1));
    battle.battler_states[enemy].tick_first_turn();
    assert_eq!(pick_in_battle(&mut battle), EnemyAction::Move(0));
}

#[test]
fn a_later_turn_fake_out_user_scores_ninety_two_with_viability_on_top() {
    let user = mon(MUDKIP, &[MoveId::FAKE_OUT]);
    let target = mon(MEOWTH, &[MoveId::TACKLE]);
    let mut rng = SequenceRng::new(init_draws());
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::FAKE_OUT,
        &user,
        &target,
        LATER_TURN_STATE,
    )
    .unwrap();
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::FAKE_OUT,
        &user,
        &target,
        MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(scores.values[0], NOT_FIRST_TURN_WITH_BONUS);
}
