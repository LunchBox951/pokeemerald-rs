//! The trainer AI's observed-move history: the recorder, its sampling point in
//! the enemy's selection, its lifecycle and the four move queries.

use assets::trainers::{AiFlags, TrainerId};
use assets::{MoveEffect, MoveId, SpeciesId};

use super::ai_move_history::{
    AiMoveQueries, AiSelector, MoveEffectQueryError, ObservedMoves, MOVE_UNAVAILABLE,
};
use super::trainer::{fixed_ivs, trainer_data, TrainerContext};
use super::{Battle, BattleKind, BattlerSide, EnemyAction, LastLandedMove};
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, MOVE_NONE};

const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);
const TREECKO: SpeciesId = SpeciesId(277);
const TORCHIC: SpeciesId = SpeciesId(280);
const MEOWTH: SpeciesId = SpeciesId(52);
const PICHU: SpeciesId = SpeciesId(172);

const EMPTY: [MoveId; 4] = [MOVE_NONE; 4];

/// Replays `script`, then draws zero, counting every draw.
struct CountingRng {
    draws: usize,
}

impl BattleRng for CountingRng {
    fn next_u16(&mut self) -> u16 {
        self.draws += 1;
        0
    }
}

fn mon(dex: &Dex, species: SpeciesId, moves: &[MoveId]) -> BattlePokemon {
    BattlePokemon::new(dex, species, 50, fixed_ivs(255), 0, moves.to_vec()).expect("dex-resident")
}

fn history_of(moves: [MoveId; 4]) -> ObservedMoves {
    let mut history = ObservedMoves::default();
    for move_id in moves.into_iter().filter(|move_id| *move_id != MOVE_NONE) {
        history.record(move_id);
    }
    history
}

/// A trainer battle whose enemy runs `flags`, against a Meowth player.
fn battle_with_flags(flags: AiFlags) -> Battle {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, &[MoveId::TACKLE, MoveId::FOCUS_ENERGY]);
    let enemy = mon(&dex, TREECKO, &[MoveId::TACKLE, MoveId::GROWL]);
    let mut data = *trainer_data(MAY_ROUTE_103_MUDKIP).expect("known trainer");
    data.ai_flags = flags;
    let mut battle = Battle::new_trainer(
        dex,
        player,
        MAY_ROUTE_103_MUDKIP,
        vec![enemy],
        None,
        &mut CountingRng { draws: 0 },
    )
    .expect("a valid battle");
    battle.kind = BattleKind::Trainer(TrainerContext::new(MAY_ROUTE_103_MUDKIP, &data, Vec::new()));
    battle
}

fn player_history(battle: &Battle) -> [MoveId; 4] {
    battle
        .battler_state(BattlerSide::Player)
        .ai_observed_moves()
        .moves()
}

fn select(battle: &mut Battle) -> EnemyAction {
    battle
        .choose_enemy_action(&mut CountingRng { draws: 0 })
        .expect("an admitted trainer")
}

#[test]
fn the_history_starts_empty_for_every_battler() {
    let battle = battle_with_flags(AiFlags::NONE);

    for side in [BattlerSide::Player, BattlerSide::Enemy] {
        assert_eq!(
            battle.battler_state(side).ai_observed_moves().moves(),
            EMPTY
        );
    }
}

#[test]
fn the_recorder_fills_the_first_empty_entry_and_stops_at_an_equal_one() {
    let mut history = ObservedMoves::default();

    for move_id in [
        MoveId::TACKLE,
        MoveId::TACKLE,
        MoveId::GROWL,
        MoveId::POUND,
        MoveId::SCRATCH,
        MoveId::LEER,
    ] {
        history.record(move_id);
    }

    assert_eq!(
        history.moves(),
        [
            MoveId::TACKLE,
            MoveId::GROWL,
            MoveId::POUND,
            MoveId::SCRATCH
        ],
        "the sixth distinct move evicts nothing"
    );
}

#[test]
fn no_move_leaves_an_empty_history_empty_and_unavailable_takes_the_first_slot() {
    let mut history = ObservedMoves::default();
    history.record(MOVE_NONE);
    assert_eq!(history.moves(), EMPTY);

    history.record(MOVE_UNAVAILABLE);
    assert_eq!(
        history.moves(),
        [MOVE_UNAVAILABLE, MOVE_NONE, MOVE_NONE, MOVE_NONE]
    );

    history.record(MOVE_NONE);
    history.record(MOVE_UNAVAILABLE);
    assert_eq!(
        history.moves(),
        [MOVE_UNAVAILABLE, MOVE_NONE, MOVE_NONE, MOVE_NONE],
        "an empty entry equals no move, and unavailable is deduplicated like any move"
    );
}

#[test]
fn a_move_the_ai_has_not_observed_is_absent_until_its_selection_samples_it() {
    let mut battle = battle_with_flags(AiFlags::NONE);
    battle.battler_states[BattlerSide::Player.index()].record_chosen_move(Some(MoveId::TACKLE));
    let queries_say_present = |battle: &Battle| {
        AiMoveQueries::new(
            &battle.dex,
            &battle.enemy,
            battle
                .battler_state(BattlerSide::Player)
                .ai_observed_moves(),
        )
        .has_move(AiSelector::Target, MoveId::TACKLE)
    };
    assert!(!queries_say_present(&battle));

    select(&mut battle);

    assert!(queries_say_present(&battle));
    assert_eq!(
        player_history(&battle),
        [MoveId::TACKLE, MOVE_NONE, MOVE_NONE, MOVE_NONE]
    );
}

#[test]
fn selection_samples_without_a_scoring_flag_and_adds_no_draw() {
    let mut battle = battle_with_flags(AiFlags::NONE);
    battle.battler_states[BattlerSide::Player.index()].record_chosen_move(Some(MoveId::TACKLE));
    let mut rng = CountingRng { draws: 0 };

    battle.choose_enemy_action(&mut rng).expect("admitted");

    assert_eq!(player_history(&battle)[0], MoveId::TACKLE);
    assert_eq!(
        rng.draws, 5,
        "four simulated-damage draws and the tie-break"
    );
}

#[test]
fn several_enabled_scoring_scripts_sample_once_per_selection() {
    let flags = AiFlags(
        AiFlags::CHECK_BAD_MOVE.0
            | AiFlags::TRY_TO_FAINT.0
            | AiFlags::CHECK_VIABILITY.0
            | AiFlags::SETUP_FIRST_TURN.0,
    );
    let mut battle = battle_with_flags(flags);
    let player = BattlerSide::Player.index();

    battle.battler_states[player].record_chosen_move(Some(MoveId::TACKLE));
    select(&mut battle);
    assert_eq!(
        player_history(&battle),
        [MoveId::TACKLE, MOVE_NONE, MOVE_NONE, MOVE_NONE]
    );

    battle.battler_states[player].record_chosen_move(Some(MoveId::FOCUS_ENERGY));
    select(&mut battle);
    assert_eq!(
        player_history(&battle),
        [MoveId::TACKLE, MoveId::FOCUS_ENERGY, MOVE_NONE, MOVE_NONE]
    );
}

#[test]
fn selection_records_a_stopped_action_as_unavailable_but_not_a_fresh_battler() {
    let mut battle = battle_with_flags(AiFlags::NONE);
    select(&mut battle);
    assert_eq!(
        player_history(&battle),
        EMPTY,
        "no move leaves the history empty"
    );

    let player = BattlerSide::Player.index();
    battle.battler_states[player].record_chosen_move(None);
    select(&mut battle);

    assert_eq!(player_history(&battle)[0], MOVE_UNAVAILABLE);
    assert_eq!(
        battle.battler_state(BattlerSide::Player).last_chosen_move(),
        None,
        "the public projection still reads no chosen move"
    );
}

#[test]
fn an_enemy_with_every_move_spent_samples_nothing() {
    let mut battle = battle_with_flags(AiFlags::NONE);
    battle.battler_states[BattlerSide::Player.index()].record_chosen_move(Some(MoveId::TACKLE));
    for slot in 0..battle.enemy.moves().len() {
        while battle.enemy.moves()[slot].pp > 0 {
            battle.enemy.deduct_pp(slot).expect("a known slot");
        }
    }

    assert_eq!(select(&mut battle), EnemyAction::Struggle);

    assert_eq!(player_history(&battle), EMPTY);
}

fn seed_both_histories(battle: &mut Battle) {
    for (side, move_id) in [
        (BattlerSide::Player, MoveId::GROWL),
        (BattlerSide::Enemy, MoveId::TACKLE),
    ] {
        let state = &mut battle.battler_states[side.index()];
        state.record_chosen_move(Some(move_id));
        state.observe_last_move_for_ai();
    }
}

fn history_of_side(battle: &Battle, side: BattlerSide) -> [MoveId; 4] {
    battle.battler_state(side).ai_observed_moves().moves()
}

#[test]
fn an_enemy_switch_out_and_re_entry_clears_its_history_and_keeps_the_players() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, &[MoveId::TACKLE]);
    let party = vec![
        mon(&dex, TREECKO, &[MoveId::TACKLE]),
        mon(&dex, TORCHIC, &[MoveId::TACKLE]),
    ];
    let mut battle = Battle::new_trainer(
        dex,
        player,
        MAY_ROUTE_103_MUDKIP,
        party,
        None,
        &mut CountingRng { draws: 0 },
    )
    .expect("a valid battle");
    seed_both_histories(&mut battle);

    battle
        .switch_enemy_to(1, &mut Vec::new())
        .expect("switch out");
    assert_eq!(history_of_side(&battle, BattlerSide::Enemy), EMPTY);
    assert_eq!(
        history_of_side(&battle, BattlerSide::Player)[0],
        MoveId::GROWL
    );

    battle.battler_states[BattlerSide::Enemy.index()].record_chosen_move(Some(MoveId::TACKLE));
    battle.battler_states[BattlerSide::Enemy.index()].observe_last_move_for_ai();
    battle
        .switch_enemy_to(0, &mut Vec::new())
        .expect("re-entry");
    assert_eq!(history_of_side(&battle, BattlerSide::Enemy), EMPTY);
    assert_eq!(
        history_of_side(&battle, BattlerSide::Player)[0],
        MoveId::GROWL
    );
}

#[test]
fn a_faint_and_replacement_clears_only_the_fainted_battlers_history() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, &[MoveId::TACKLE]);
    let reserve = mon(&dex, PICHU, &[MoveId::TACKLE]);
    let party = vec![
        mon(&dex, TREECKO, &[MoveId::TACKLE]),
        mon(&dex, TORCHIC, &[MoveId::TACKLE]),
    ];
    let mut battle = Battle::new_trainer_with_player_reserves(
        dex,
        player,
        vec![reserve],
        MAY_ROUTE_103_MUDKIP,
        party,
        None,
        &mut CountingRng { draws: 0 },
    )
    .expect("a valid battle");

    seed_both_histories(&mut battle);
    battle.enemy.apply_damage(battle.enemy.stats().max_hp);
    battle
        .settle_fainted_enemy(&mut Vec::new())
        .expect("replaced");
    assert_eq!(history_of_side(&battle, BattlerSide::Enemy), EMPTY);
    assert_eq!(
        history_of_side(&battle, BattlerSide::Player)[0],
        MoveId::GROWL
    );

    seed_both_histories(&mut battle);
    battle.player.apply_damage(battle.player.stats().max_hp);
    assert!(battle.send_out_next_player_reserve(&mut Vec::new()));
    assert_eq!(history_of_side(&battle, BattlerSide::Player), EMPTY);
    assert_eq!(
        history_of_side(&battle, BattlerSide::Enemy)[0],
        MoveId::TACKLE
    );
}

fn queries<'a>(
    dex: &'a Dex,
    user: &'a BattlePokemon,
    history: &'a ObservedMoves,
) -> AiMoveQueries<'a> {
    AiMoveQueries::new(dex, user, history)
}

#[test]
fn the_move_queries_compare_raw_entries_of_the_selected_list() {
    let dex = Dex::new();
    let user = mon(&dex, TREECKO, &[MoveId::TACKLE, MoveId::GROWL]);
    let history = history_of([MoveId::POUND, MoveId::LEER, MOVE_NONE, MOVE_NONE]);
    let q = queries(&dex, &user, &history);

    assert!(q.has_move(AiSelector::User, MoveId::GROWL));
    assert!(q.doesnt_have_move(AiSelector::User, MoveId::POUND));
    assert!(q.has_move(AiSelector::Target, MoveId::POUND));
    assert!(q.doesnt_have_move(AiSelector::Target, MoveId::TACKLE));
    assert!(
        q.has_move(AiSelector::Target, MOVE_NONE),
        "an unfilled entry equals no move"
    );
    assert!(
        q.has_move(AiSelector::User, MOVE_NONE),
        "so does a user slot past its known moves"
    );
}

#[test]
fn the_positive_effect_query_gates_on_the_users_own_slot_and_the_negative_on_the_entry() {
    let dex = Dex::new();
    // Growl sits in history slot 1.
    let history = history_of([MoveId::TACKLE, MoveId::GROWL, MOVE_NONE, MOVE_NONE]);

    // The user knows one move, so its slot 1 is empty: the positive query
    // cannot see Growl, while the negative query reads the entry itself.
    let one_move = mon(&dex, TREECKO, &[MoveId::TACKLE]);
    let q = queries(&dex, &one_move, &history);
    assert_eq!(
        q.has_move_with_effect(AiSelector::Target, MoveEffect::ATTACK_DOWN),
        Ok(false)
    );
    assert_eq!(
        q.doesnt_have_move_with_effect(AiSelector::Target, MoveEffect::ATTACK_DOWN),
        Ok(false)
    );

    // With the user's slot 1 occupied the positive query finds it too.
    let two_moves = mon(&dex, TREECKO, &[MoveId::TACKLE, MoveId::LEER]);
    assert_eq!(
        queries(&dex, &two_moves, &history)
            .has_move_with_effect(AiSelector::Target, MoveEffect::ATTACK_DOWN),
        Ok(true)
    );
}

#[test]
fn an_empty_history_entry_has_the_effect_of_move_zero_only_for_the_positive_query() {
    let dex = Dex::new();
    let user = mon(&dex, TREECKO, &[MoveId::TACKLE]);
    let empty = ObservedMoves::default();
    let q = queries(&dex, &user, &empty);

    assert_eq!(
        q.has_move_with_effect(AiSelector::Target, MoveEffect::HIT),
        Ok(true),
        "history slot 0 is empty, its user slot is occupied, and move zero's effect is HIT"
    );
    assert_eq!(
        q.doesnt_have_move_with_effect(AiSelector::Target, MoveEffect::HIT),
        Ok(true),
        "the negative query skips empty entries, so both hold at once"
    );
}

#[test]
fn the_user_effect_queries_read_its_real_moves() {
    let dex = Dex::new();
    let user = mon(&dex, TREECKO, &[MoveId::TACKLE, MoveId::GROWL]);
    let empty = ObservedMoves::default();
    let q = queries(&dex, &user, &empty);

    assert_eq!(
        q.has_move_with_effect(AiSelector::User, MoveEffect::ATTACK_DOWN),
        Ok(true)
    );
    assert_eq!(
        q.doesnt_have_move_with_effect(AiSelector::User, MoveEffect::ATTACK_DOWN),
        Ok(false)
    );
    assert_eq!(
        q.has_move_with_effect(AiSelector::User, MoveEffect::SLEEP),
        Ok(false)
    );
}

#[test]
fn an_unavailable_entry_reached_by_an_effect_query_is_unresolved_not_indexed() {
    let dex = Dex::new();
    let user = mon(&dex, TREECKO, &[MoveId::TACKLE, MoveId::GROWL]);
    let history = history_of([MoveId::TACKLE, MOVE_UNAVAILABLE, MOVE_NONE, MOVE_NONE]);
    let q = queries(&dex, &user, &history);

    assert_eq!(
        q.has_move_with_effect(AiSelector::Target, MoveEffect::SLEEP),
        Err(MoveEffectQueryError::UnavailableMove)
    );
    assert_eq!(
        q.doesnt_have_move_with_effect(AiSelector::Target, MoveEffect::SLEEP),
        Err(MoveEffectQueryError::UnavailableMove)
    );
    assert_eq!(
        q.has_move_with_effect(AiSelector::Target, MoveEffect::HIT),
        Ok(true),
        "a match before the unavailable entry answers first"
    );

    let one_move_user = mon(&dex, TREECKO, &[MoveId::TACKLE]);
    assert_eq!(
        queries(&dex, &one_move_user, &history)
            .has_move_with_effect(AiSelector::Target, MoveEffect::SLEEP),
        Ok(false),
        "an unavailable entry behind an empty user slot is never read"
    );
}

#[test]
fn a_move_end_records_obeyed_stopped_and_fainted_actions_distinctly() {
    let mut battle = battle_with_flags(AiFlags::NONE);
    let sampled = |battle: &Battle| battle.battler_state(BattlerSide::Player).last_move_for_ai();
    assert_eq!(sampled(&battle), MOVE_NONE);

    for (obeyed, expected) in [(true, MoveId::TACKLE), (false, MOVE_UNAVAILABLE)] {
        battle
            .record_move_end(true, MoveId::TACKLE, obeyed, LastLandedMove::Unavailable)
            .expect("a table move");
        assert_eq!(sampled(&battle), expected);
    }

    battle.player.apply_damage(battle.player.stats().max_hp);
    battle
        .record_move_end(true, MoveId::TACKLE, false, LastLandedMove::Unavailable)
        .expect("a table move");
    assert_eq!(
        sampled(&battle),
        MOVE_NONE,
        "a fainted attacker keeps no entry"
    );
}
