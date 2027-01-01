//! Trainer switch resolution and per-battler history, driven through the
//! private action seam because no AI decision selects a switch yet.

use assets::trainers::TrainerId;
use assets::{AbilityId, MoveId, SpeciesId, Type};

use super::battler_state::MoveLock;
use super::trainer::fixed_ivs;
use super::{
    Battle, BattleEvent, BattlerSide, EnemyAction, LastLandedMove, PerishSongTurns, PlayerAction,
};
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, MOVE_NONE};
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use crate::status1::Status1;

const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);
const TREECKO: SpeciesId = SpeciesId(277);
const TORCHIC: SpeciesId = SpeciesId(280);
const MUDKIP: SpeciesId = SpeciesId(283);
const PICHU: SpeciesId = SpeciesId(172);
const SANDSHREW: SpeciesId = SpeciesId(27);
const GASTLY: SpeciesId = SpeciesId(92);
const MEOWTH: SpeciesId = SpeciesId(52);

/// Replays `script`, then draws zero, counting every draw.
struct ScriptedRng {
    script: Vec<u16>,
    draws: usize,
}

impl ScriptedRng {
    fn new(script: &[u16]) -> Self {
        Self {
            script: script.to_vec(),
            draws: 0,
        }
    }
}

impl BattleRng for ScriptedRng {
    fn next_u16(&mut self) -> u16 {
        let value = self.script.get(self.draws).copied().unwrap_or(0);
        self.draws += 1;
        value
    }
}

fn mon(dex: &Dex, species: SpeciesId, level: u8, moves: &[MoveId]) -> BattlePokemon {
    BattlePokemon::new(dex, species, level, fixed_ivs(255), 0, moves.to_vec())
        .expect("dex-resident")
}

fn fainted(mut mon: BattlePokemon) -> BattlePokemon {
    mon.apply_damage(mon.stats().max_hp);
    mon
}

/// A level-5 player against a level-50 party `[Treecko, Torchic, Mudkip,
/// Pichu]`, so the player's Tackle never knocks anything out.
fn four_mon_battle(rng: &mut ScriptedRng) -> Battle {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE, MoveId::FOCUS_ENERGY]);
    let party = vec![
        mon(&dex, TREECKO, 50, &[MoveId::TACKLE, MoveId::GROWL]),
        mon(&dex, TORCHIC, 50, &[MoveId::TACKLE, MoveId::GROWL]),
        mon(&dex, MUDKIP, 50, &[MoveId::TACKLE, MoveId::GROWL]),
        mon(&dex, PICHU, 50, &[MoveId::TACKLE, MoveId::GROWL]),
    ];
    Battle::new_trainer(dex, player, MAY_ROUTE_103_MUDKIP, party, rng).expect("a valid battle")
}

fn battle_with_party(party: Vec<BattlePokemon>, player: BattlePokemon) -> Battle {
    let dex = Dex::new();
    let mut rng = ScriptedRng::new(&[]);
    Battle::new_trainer(dex, player, MAY_ROUTE_103_MUDKIP, party, &mut rng).expect("a valid battle")
}

/// Runs one turn with the enemy's action fixed by the test.
fn turn_with(
    battle: &mut Battle,
    player_move: usize,
    enemy_action: EnemyAction,
    rng: &mut ScriptedRng,
) -> Result<Vec<BattleEvent>, BattleError> {
    let player_action = battle.validate_player_action(PlayerAction::UseMove(player_move))?;
    battle.start_turn(rng);
    let mut events = Vec::new();
    battle.resolve_selected_actions(player_action, enemy_action, rng, &mut events)?;
    Ok(events)
}

fn candidate_slots(battle: &Battle) -> Vec<(usize, SpeciesId)> {
    battle
        .trainer()
        .expect("a trainer battle")
        .candidates()
        .map(|(slot, mon)| (slot, mon.species()))
        .collect()
}

#[test]
fn switches_keep_every_party_member_in_its_original_slot() {
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = four_mon_battle(&mut rng);
    let species = [TREECKO, TORCHIC, MUDKIP, PICHU];

    for target in [2, 0, 3, 1] {
        turn_with(&mut battle, 1, EnemyAction::Switch(target), &mut rng)
            .expect("a healthy non-active slot");

        let context = battle.trainer().expect("a trainer battle");
        assert_eq!(context.active_slot(), target);
        assert_eq!(battle.enemy().species(), species[target]);
        let expected: Vec<_> = (0..4)
            .filter(|slot| *slot != target)
            .map(|slot| (slot, species[slot]))
            .collect();
        assert_eq!(candidate_slots(&battle), expected);
        assert_eq!(context.bench().len(), 3);
        assert_eq!(context.bench_len(), 3);
    }
}

#[test]
fn a_switch_restores_a_color_change_members_species_typing_out_and_in() {
    const KECLEON: SpeciesId = SpeciesId::KECLEON;
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let party = vec![
        mon(&dex, KECLEON, 50, &[MoveId::TACKLE]),
        mon(&dex, TREECKO, 50, &[MoveId::TACKLE]),
    ];
    let mut battle = battle_with_party(party, player);
    let mut rng = ScriptedRng::new(&[]);
    battle.enemy.set_temporary_type(Type::Water);
    assert_eq!(battle.enemy().types(), [Type::Water, Type::Water]);

    turn_with(&mut battle, 0, EnemyAction::Switch(1), &mut rng).expect("a healthy slot");
    let benched = battle
        .trainer()
        .expect("a trainer battle")
        .candidates()
        .map(|(slot, mon)| (slot, mon.types()))
        .find(|(slot, _)| *slot == 0)
        .expect("the outgoing lead is benched");
    assert_eq!(benched.1, [Type::Normal, Type::Normal]);

    turn_with(&mut battle, 0, EnemyAction::Switch(0), &mut rng).expect("back to the lead");
    assert_eq!(battle.enemy().species(), KECLEON);
    assert_eq!(battle.enemy().types(), [Type::Normal, Type::Normal]);
    assert_eq!(battle.enemy().ability(), AbilityId::COLOR_CHANGE);
}

#[test]
fn a_switch_preserves_the_outgoing_members_hp_pp_and_status() {
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = four_mon_battle(&mut rng);
    battle.enemy.apply_damage(7);
    battle.enemy.set_status1(Status1::Paralysed);
    battle.enemy.deduct_pp_by(0, 3).expect("a spendable slot");
    let hp = battle.enemy().current_hp();
    let pp = battle.enemy().moves()[0].pp;

    turn_with(&mut battle, 1, EnemyAction::Switch(1), &mut rng).expect("a healthy slot");
    turn_with(&mut battle, 1, EnemyAction::Switch(0), &mut rng).expect("back to the lead");

    assert_eq!(battle.enemy().current_hp(), hp);
    assert_eq!(battle.enemy().moves()[0].pp, pp);
    assert_eq!(battle.enemy().status1(), Status1::Paralysed);
}

#[test]
fn a_switch_naming_anything_but_a_healthy_non_active_slot_changes_nothing() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let party = vec![
        mon(&dex, TREECKO, 50, &[MoveId::TACKLE]),
        fainted(mon(&dex, TORCHIC, 50, &[MoveId::TACKLE])),
        mon(&dex, MUDKIP, 50, &[MoveId::TACKLE]),
    ];
    let mut battle = battle_with_party(party, player);

    for slot in [0, 1, 3, 99] {
        let mut rng = ScriptedRng::new(&[]);
        let before_hp = battle.player().current_hp();
        let error = turn_with(&mut battle, 0, EnemyAction::Switch(slot), &mut rng)
            .expect_err("not a healthy non-active slot");

        assert_eq!(error, BattleError::InvalidTrainerSwitch(slot));
        assert_eq!(rng.draws, 1, "only the turn-start seed was drawn");
        assert_eq!(battle.player().current_hp(), before_hp);
        assert_eq!(battle.trainer().unwrap().active_slot(), 0);
        assert_eq!(battle.enemy().species(), TREECKO);
    }
}

#[test]
fn a_wild_battle_refuses_a_switch() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let wild = mon(&dex, TREECKO, 5, &[MoveId::TACKLE]);
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = Battle::new(dex, player, wild, false, &mut rng).expect("a wild battle");

    let error = turn_with(&mut battle, 0, EnemyAction::Switch(1), &mut rng)
        .expect_err("a wild battle has no party");

    assert_eq!(error, BattleError::InvalidTrainerSwitch(1));
}

#[test]
fn bench_counts_only_healthy_members_but_the_party_keeps_its_fainted_ones() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let party = vec![
        mon(&dex, TREECKO, 50, &[MoveId::TACKLE]),
        fainted(mon(&dex, TORCHIC, 50, &[MoveId::TACKLE])),
        mon(&dex, MUDKIP, 50, &[MoveId::TACKLE]),
    ];
    let mut battle = battle_with_party(party, player);
    let context = battle.trainer().unwrap();
    assert_eq!(context.bench().len(), 2);
    assert_eq!(context.bench_len(), 1);

    battle.enemy.apply_damage(battle.enemy.stats().max_hp);
    let mut events = Vec::new();
    battle
        .settle_fainted_enemy(&mut events)
        .expect("a replacement exists");

    assert_eq!(
        events,
        [BattleEvent::TrainerSentOut {
            species: MUDKIP,
            party_slot: 2,
            bench_remaining: 0,
        }]
    );
    let context = battle.trainer().unwrap();
    assert_eq!(context.active_slot(), 2);
    assert_eq!(
        candidate_slots(&battle),
        [(0, TREECKO), (1, TORCHIC)],
        "the fallen lead and the fainted member keep their slots"
    );
    assert!(context.bench().iter().all(BattlePokemon::is_fainted));
}

#[test]
fn a_forced_replacement_after_a_voluntary_switch_can_name_the_original_lead() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let party = vec![
        mon(&dex, TREECKO, 50, &[MoveId::TACKLE]),
        fainted(mon(&dex, TORCHIC, 50, &[MoveId::TACKLE])),
        mon(&dex, MUDKIP, 50, &[MoveId::TACKLE]),
    ];
    let mut battle = battle_with_party(party, player);
    let mut rng = ScriptedRng::new(&[]);
    turn_with(&mut battle, 0, EnemyAction::Switch(2), &mut rng).expect("Mudkip is healthy");
    assert_eq!(battle.trainer().unwrap().bench_len(), 1);

    battle.enemy.apply_damage(battle.enemy.stats().max_hp);
    let mut events = Vec::new();
    battle
        .settle_fainted_enemy(&mut events)
        .expect("a replacement exists");

    assert_eq!(
        events,
        [BattleEvent::TrainerSentOut {
            species: TREECKO,
            party_slot: 0,
            bench_remaining: 0,
        }]
    );
    assert_eq!(battle.trainer().unwrap().active_slot(), 0);
    assert_eq!(battle.enemy().species(), TREECKO);
    assert_eq!(
        candidate_slots(&battle),
        [(1, TORCHIC), (2, MUDKIP)],
        "the active slot is excluded and the fainted Mudkip keeps its own"
    );
}

#[test]
fn a_send_out_names_its_party_slot_where_two_members_share_a_species() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let party = vec![
        mon(&dex, TORCHIC, 50, &[MoveId::TACKLE]),
        mon(&dex, MUDKIP, 50, &[MoveId::TACKLE]),
        mon(&dex, TORCHIC, 50, &[MoveId::TACKLE]),
    ];
    let mut battle = battle_with_party(party, player);
    let mut rng = ScriptedRng::new(&[]);

    let events = turn_with(&mut battle, 0, EnemyAction::Switch(2), &mut rng)
        .expect("a healthy non-active slot");

    assert_eq!(
        events.first(),
        Some(&BattleEvent::TrainerSentOut {
            species: TORCHIC,
            party_slot: 2,
            bench_remaining: 2,
        })
    );
}

#[test]
fn a_switch_acts_before_a_faster_players_move() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::QUICK_ATTACK]);
    let party = vec![
        mon(&dex, TREECKO, 50, &[MoveId::TACKLE]),
        mon(&dex, TORCHIC, 50, &[MoveId::TACKLE]),
    ];
    let mut battle = battle_with_party(party, player);
    let lead_hp = battle.enemy().current_hp();
    let mut rng = ScriptedRng::new(&[]);

    let events = turn_with(&mut battle, 0, EnemyAction::Switch(1), &mut rng)
        .expect("a healthy non-active slot");

    assert!(matches!(
        events.as_slice(),
        [
            BattleEvent::TrainerSentOut {
                species: TORCHIC,
                party_slot: 1,
                ..
            },
            BattleEvent::UsedMove {
                by_player: true,
                ..
            },
            BattleEvent::Hit {
                by_player: true,
                ..
            },
            ..
        ]
    ));
    assert!(
        events.iter().all(|event| !matches!(
            event,
            BattleEvent::Hit {
                by_player: false,
                ..
            }
        )),
        "a switching enemy does not attack"
    );
    let context = battle.trainer().unwrap();
    assert_eq!(context.bench()[0].current_hp(), lead_hp);
    assert_eq!(context.bench()[0].moves()[0].pp, 35, "the lead spent no PP");
}

#[test]
fn an_equal_speed_switch_turn_draws_no_action_order_tie() {
    let dex = Dex::new();
    let build = || {
        let player = mon(&dex, MEOWTH, 50, &[MoveId::TACKLE]);
        let party = vec![
            mon(&dex, MEOWTH, 50, &[MoveId::TACKLE]),
            mon(&dex, MEOWTH, 50, &[MoveId::TACKLE]),
        ];
        battle_with_party(party, player)
    };

    let mut with_switch = build();
    let mut switch_rng = ScriptedRng::new(&[]);
    turn_with(&mut with_switch, 0, EnemyAction::Switch(1), &mut switch_rng).expect("switches");

    let mut baseline = build();
    let mut baseline_rng = ScriptedRng::new(&[]);
    let mut events = Vec::new();
    baseline
        .act(
            true,
            MoveId::TACKLE,
            Some(0),
            &mut baseline_rng,
            &mut events,
        )
        .expect("the move resolves");

    assert_eq!(
        switch_rng.draws,
        2 + baseline_rng.draws,
        "the turn seed, the player's move, and only the end-of-turn tie draw"
    );
}

#[test]
fn a_switch_resets_the_outgoing_battlers_scratch_and_history_only() {
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = four_mon_battle(&mut rng);
    set_stage(&mut battle.enemy, ChangedStat::Attack, StatStage::MAX);
    battle.enemy.volatiles_mut().set_focus_energy();
    battle.enemy.volatiles_mut().set_charge();
    battle.enemy.volatiles_mut().set_defense_curl();
    battle.enemy.volatiles_mut().set_confusion(3);
    battle.enemy.volatiles_mut().activate_flash_fire();
    battle.enemy.volatiles_mut().set_yawn();
    battle.enemy.volatiles_mut().activate_mud_sport();
    battle.player.volatiles_mut().activate_mud_sport();
    battle.last_move_used = MoveId::TACKLE;
    let enemy = BattlerSide::Enemy.index();
    let player = BattlerSide::Player.index();
    battle.battler_states[enemy].record_move_end(
        BattlerSide::Player,
        true,
        LastLandedMove::Move(MoveId::TACKLE),
    );
    battle.battler_states[enemy].set_perish_song(Some(PerishSongTurns(0)));
    battle.battler_states[enemy].set_move_lock(Some(MoveLock {
        move_id: MoveId::ROLLOUT,
        attempts_left: 3,
    }));
    battle.battler_states[player].record_move_end(
        BattlerSide::Enemy,
        true,
        LastLandedMove::Unavailable,
    );

    let mut events = Vec::new();
    battle
        .switch_enemy_to(1, &mut events)
        .expect("a healthy non-active slot");

    assert_eq!(
        battle.enemy().stages(),
        crate::pokemon::StatStages::default()
    );
    assert_eq!(
        battle.enemy().volatiles(),
        crate::volatile::Volatiles::default()
    );
    assert_eq!(battle.battler_states[enemy], super::BattlerState::default());
    assert!(
        battle.player().volatiles().mud_sport,
        "the other battler keeps its Mud Sport flag"
    );
    assert_eq!(battle.last_move_used, MOVE_NONE);
    assert_eq!(
        battle.battler_state(BattlerSide::Player).last_landed_move(),
        LastLandedMove::Unavailable,
        "the other battler keeps its history"
    );
    let lead = &battle.trainer().unwrap().bench()[0];
    assert_eq!(lead.stages(), crate::pokemon::StatStages::default());
    assert_eq!(lead.volatiles(), crate::volatile::Volatiles::default());
}

#[test]
fn a_forced_replacement_enters_with_clean_history() {
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = four_mon_battle(&mut rng);
    let enemy = BattlerSide::Enemy.index();
    battle.battler_states[enemy].record_move_end(
        BattlerSide::Player,
        true,
        LastLandedMove::Move(MoveId::TACKLE),
    );
    battle.battler_states[enemy].set_perish_song(Some(PerishSongTurns(2)));
    battle.enemy.apply_damage(battle.enemy.stats().max_hp);
    battle.clear_fainted_battler_state(false);
    assert_eq!(
        battle.battler_states[enemy],
        super::BattlerState::default(),
        "fainting clears the history"
    );

    battle.battler_states[enemy].record_move_end(
        BattlerSide::Player,
        true,
        LastLandedMove::Move(MoveId::TACKLE),
    );
    battle.battler_states[enemy].set_perish_song(Some(PerishSongTurns(2)));
    let mut events = Vec::new();
    battle.settle_fainted_enemy(&mut events).expect("replaced");

    assert_eq!(battle.battler_states[enemy], super::BattlerState::default());
}

#[test]
fn a_player_reserve_enters_with_clean_history() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let reserve = mon(&dex, PICHU, 5, &[MoveId::TACKLE]);
    let party = vec![mon(&dex, TREECKO, 50, &[MoveId::TACKLE])];
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = Battle::new_trainer_with_player_reserves(
        dex,
        player,
        vec![reserve],
        MAY_ROUTE_103_MUDKIP,
        party,
        &mut rng,
    )
    .expect("a valid battle");
    let player_side = BattlerSide::Player.index();
    battle.battler_states[player_side].set_perish_song(Some(PerishSongTurns(1)));
    battle.player.apply_damage(battle.player.stats().max_hp);

    battle.last_move_used = MoveId::TACKLE;
    assert!(battle.send_out_next_player_reserve(&mut Vec::new()));

    assert_eq!(
        battle.battler_states[player_side],
        super::BattlerState::default()
    );
    assert_eq!(
        battle.last_move_used, MOVE_NONE,
        "a double faint's trainer replacement scores against MOVE_NONE"
    );
}

/// Gives a level-5 player and a level-50 Sandshrew target, so the move is
/// the only variable.
fn history_battle(player_moves: &[MoveId]) -> Battle {
    history_battle_against(SANDSHREW, player_moves)
}

fn history_battle_against(target: SpeciesId, player_moves: &[MoveId]) -> Battle {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, player_moves);
    let party = vec![mon(&dex, target, 50, &[MoveId::TACKLE])];
    battle_with_party(party, player)
}

fn enemy_state(battle: &Battle) -> (LastLandedMove, Option<BattlerSide>) {
    let state = battle.battler_state(BattlerSide::Enemy);
    (state.last_landed_move(), state.last_hitter())
}

#[test]
fn history_starts_empty() {
    let battle = history_battle(&[MoveId::TACKLE]);

    assert_eq!(enemy_state(&battle), (LastLandedMove::None, None));
    assert_eq!(battle.battler_state(BattlerSide::Enemy).perish_song(), None);
}

#[test]
fn the_landed_move_differs_from_the_attempted_move_when_a_move_misses() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    let mut events = Vec::new();

    battle
        .run_action(
            true,
            MoveId::TACKLE,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut events,
        )
        .expect("resolves");
    assert_eq!(
        enemy_state(&battle),
        (
            LastLandedMove::Move(MoveId::TACKLE),
            Some(BattlerSide::Player)
        )
    );

    // Cut has 95 accuracy; a draw of 99 misses.
    let mut missing = ScriptedRng::new(&[99]);
    battle
        .run_action(true, MoveId::CUT, None, &mut missing, &mut events)
        .expect("resolves");

    assert!(events.contains(&BattleEvent::Missed {
        by_player: true,
        move_id: MoveId::CUT,
    }));
    assert_eq!(battle.last_move_used, MoveId::CUT, "the attempted move");
    assert_eq!(
        enemy_state(&battle),
        (LastLandedMove::Unavailable, Some(BattlerSide::Player)),
        "the miss overwrites the landed move and the hitter survives"
    );
}

#[test]
fn a_type_immune_target_records_no_landed_move() {
    let mut battle = history_battle_against(GASTLY, &[MoveId::TACKLE]);

    battle
        .run_action(
            true,
            MoveId::TACKLE,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut Vec::new(),
        )
        .expect("resolves");

    assert_eq!(
        enemy_state(&battle),
        (LastLandedMove::Unavailable, Some(BattlerSide::Player))
    );
}

#[test]
fn a_status_move_that_takes_effect_is_the_landed_move() {
    let mut battle = history_battle(&[MoveId::GROWL]);

    battle
        .run_action(
            true,
            MoveId::GROWL,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut Vec::new(),
        )
        .expect("resolves");

    assert_eq!(
        enemy_state(&battle),
        (
            LastLandedMove::Move(MoveId::GROWL),
            Some(BattlerSide::Player)
        )
    );
}

#[test]
fn a_cancelled_action_records_an_unavailable_landed_move_but_the_attempted_move() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    battle.player.set_status1(Status1::Paralysed);
    let mut events = Vec::new();

    // A zero draw is full paralysis.
    battle
        .run_action(
            true,
            MoveId::TACKLE,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut events,
        )
        .expect("resolves");

    assert!(events.contains(&BattleEvent::FullyParalyzed {
        by_player: true,
        move_id: MoveId::TACKLE,
    }));
    assert_eq!(battle.last_move_used, MoveId::TACKLE);
    assert_eq!(
        enemy_state(&battle),
        (LastLandedMove::Unavailable, Some(BattlerSide::Player))
    );
}

#[test]
fn a_self_targeting_move_records_on_its_user() {
    let mut battle = history_battle(&[MoveId::FOCUS_ENERGY]);
    let mut events = Vec::new();

    battle
        .run_action(
            true,
            MoveId::FOCUS_ENERGY,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut events,
        )
        .expect("resolves");
    let player = battle.battler_state(BattlerSide::Player);
    assert_eq!(
        (player.last_landed_move(), player.last_hitter()),
        (
            LastLandedMove::Move(MoveId::FOCUS_ENERGY),
            Some(BattlerSide::Player)
        )
    );
    assert_eq!(enemy_state(&battle), (LastLandedMove::None, None));

    battle
        .run_action(
            true,
            MoveId::FOCUS_ENERGY,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut events,
        )
        .expect("resolves");
    assert_eq!(
        battle.battler_state(BattlerSide::Player).last_landed_move(),
        LastLandedMove::Unavailable,
        "a repeated Focus Energy fails"
    );
}

#[test]
fn a_knocked_out_target_keeps_no_hitter_but_records_the_landed_move() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    battle.enemy.apply_damage(battle.enemy.stats().max_hp - 1);

    battle
        .run_action(
            true,
            MoveId::TACKLE,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut Vec::new(),
        )
        .expect("resolves");

    assert!(battle.enemy().is_fainted());
    assert_eq!(
        enemy_state(&battle),
        (LastLandedMove::Move(MoveId::TACKLE), None)
    );
}

#[test]
fn perish_song_state_is_an_input_that_none_zero_and_a_count_all_distinguish() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    let enemy = BattlerSide::Enemy.index();

    for turns in [None, Some(PerishSongTurns(0)), Some(PerishSongTurns(3))] {
        battle.battler_states[enemy].set_perish_song(turns);
        assert_eq!(
            battle.battler_state(BattlerSide::Enemy).perish_song(),
            turns
        );
    }
}

#[test]
fn a_finished_action_clears_its_own_landed_move_but_not_its_hitter() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 50, &[MoveId::TACKLE]);
    let party = vec![mon(&dex, TREECKO, 50, &[MoveId::TACKLE, MoveId::GROWL])];
    let mut battle = battle_with_party(party, player);
    let mut rng = ScriptedRng::new(&[]);

    // The faster player lands Tackle, then the enemy lands Growl.
    turn_with(&mut battle, 0, EnemyAction::Move(1), &mut rng).expect("the turn resolves");

    assert_eq!(
        enemy_state(&battle),
        (LastLandedMove::None, Some(BattlerSide::Player)),
        "the enemy's own action closed after Tackle landed on it"
    );
    assert_eq!(
        battle.battler_state(BattlerSide::Player).last_landed_move(),
        LastLandedMove::Move(MoveId::GROWL),
        "Growl landed on the player after the player's action closed"
    );
}

#[test]
fn natural_cure_clears_the_outgoing_members_status_on_switch_out() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE, MoveId::FOCUS_ENERGY]);
    let party = vec![
        mon(&dex, SpeciesId(363), 50, &[MoveId::TACKLE, MoveId::GROWL]),
        mon(&dex, TORCHIC, 50, &[MoveId::TACKLE, MoveId::GROWL]),
    ];
    let mut battle = battle_with_party(party, player);
    assert_eq!(battle.enemy().ability(), assets::AbilityId::NATURAL_CURE);
    battle.enemy.set_status1(Status1::Paralysed);
    let mut rng = ScriptedRng::new(&[]);

    turn_with(&mut battle, 1, EnemyAction::Switch(1), &mut rng).expect("a healthy slot");
    turn_with(&mut battle, 1, EnemyAction::Switch(0), &mut rng).expect("back to the lead");

    assert_eq!(battle.enemy().species(), SpeciesId(363));
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

#[test]
fn a_member_without_natural_cure_keeps_its_status_through_a_switch() {
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = four_mon_battle(&mut rng);
    assert_ne!(battle.enemy().ability(), assets::AbilityId::NATURAL_CURE);
    battle.enemy.set_status1(Status1::Paralysed);

    turn_with(&mut battle, 1, EnemyAction::Switch(1), &mut rng).expect("a healthy slot");
    turn_with(&mut battle, 1, EnemyAction::Switch(0), &mut rng).expect("back to the lead");

    assert_eq!(battle.enemy().status1(), Status1::Paralysed);
}

#[test]
fn an_invalid_switch_does_not_cure_a_natural_cure_member() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let party = vec![mon(&dex, SpeciesId(363), 50, &[MoveId::TACKLE])];
    let mut battle = battle_with_party(party, player);
    battle.enemy.set_status1(Status1::Paralysed);

    turn_with(
        &mut battle,
        0,
        EnemyAction::Switch(0),
        &mut ScriptedRng::new(&[]),
    )
    .expect_err("the active slot");

    assert_eq!(battle.enemy().status1(), Status1::Paralysed);
}

/// A badly poisoned member that has already ticked `ticks` times in battle:
/// its stored word is `stored` and its battle copy is further along.
fn toxic_after(mut mon: BattlePokemon, stored: u8, ticks: u8) -> BattlePokemon {
    mon.set_status1(Status1::BadPoisoned { counter: stored });
    for _ in 0..ticks {
        mon.advance_toxic_turns().expect("badly poisoned");
    }
    mon
}

/// A switch-out discards the battle copy, and the switch-in reloads the
/// party's stored word, so the next tick follows the stored counter:
/// `SwitchInClearSetData` never writes `status1`
/// (`pokeemerald/src/battle_main.c:3152`-`:3262`).
#[test]
fn a_trainer_bench_member_re_enters_with_its_stored_toxic_counter() {
    for (stored, expected_next) in [(0, 1), (5, 6)] {
        let mut rng = ScriptedRng::new(&[]);
        let mut battle = four_mon_battle(&mut rng);
        battle.enemy = toxic_after(battle.enemy.clone(), stored, 3);

        let mut events = Vec::new();
        battle.switch_enemy_to(1, &mut events).expect("voluntary");
        battle.switch_enemy_to(0, &mut events).expect("back in");

        assert_eq!(
            battle.enemy().status1(),
            Status1::BadPoisoned { counter: stored },
            "the status stays and its stored counter is untouched"
        );
        assert_eq!(
            battle.enemy.advance_toxic_turns(),
            Some(expected_next),
            "stored {stored}"
        );
    }
}

#[test]
fn a_player_reserve_enters_with_its_stored_toxic_counter() {
    for (stored, expected_next) in [(0, 1), (5, 6)] {
        let dex = Dex::new();
        let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
        let reserve = toxic_after(mon(&dex, PICHU, 5, &[MoveId::TACKLE]), stored, 3);
        let party = vec![mon(&dex, TREECKO, 50, &[MoveId::TACKLE])];
        let mut rng = ScriptedRng::new(&[]);
        let mut battle = Battle::new_trainer_with_player_reserves(
            dex,
            player,
            vec![reserve],
            MAY_ROUTE_103_MUDKIP,
            party,
            &mut rng,
        )
        .expect("a valid battle");
        battle.player.apply_damage(battle.player.stats().max_hp);

        assert!(battle.send_out_next_player_reserve(&mut Vec::new()));

        assert_eq!(
            battle.player().status1(),
            Status1::BadPoisoned { counter: stored }
        );
        assert_eq!(
            battle.player.advance_toxic_turns(),
            Some(expected_next),
            "stored {stored}"
        );
    }
}

const NINJASK: SpeciesId = SpeciesId(302);

/// A level-5 Meowth against a trainer party `[Treecko, Ninjask]`, both
/// knowing only Splash.
fn ninjask_bench_battle() -> Battle {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::SPLASH]);
    let party = vec![
        mon(&dex, TREECKO, 50, &[MoveId::SPLASH]),
        mon(&dex, NINJASK, 50, &[MoveId::SPLASH]),
    ];
    battle_with_party(party, player)
}

fn speed_boosts(events: &[BattleEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, BattleEvent::SpeedBoostActivated { .. }))
        .count()
}

#[test]
fn a_voluntary_switch_in_skips_that_turns_speed_boost_and_boosts_the_next() {
    let mut battle = ninjask_bench_battle();
    let mut rng = ScriptedRng::new(&[]);

    let switch_turn = turn_with(&mut battle, 0, EnemyAction::Switch(1), &mut rng).unwrap();
    assert_eq!(battle.enemy().species(), NINJASK);
    assert_eq!(speed_boosts(&switch_turn), 0, "{switch_turn:?}");
    assert_eq!(
        battle.enemy().stages(),
        crate::pokemon::StatStages::default()
    );

    let next = turn_with(&mut battle, 0, EnemyAction::Move(0), &mut rng).unwrap();
    assert!(
        next.contains(&BattleEvent::SpeedBoostActivated {
            by_player: false,
            new_stage: StatStage::new(1).unwrap(),
        }),
        "{next:?}"
    );
}

#[test]
fn switching_a_boosted_holder_back_in_restores_the_first_turn_suppression() {
    let mut battle = ninjask_bench_battle();
    let mut rng = ScriptedRng::new(&[]);
    turn_with(&mut battle, 0, EnemyAction::Switch(1), &mut rng).unwrap();
    let enemy = BattlerSide::Enemy.index();
    let player = BattlerSide::Player.index();
    battle.battler_states[enemy].tick_first_turn();
    assert!(!battle.battler_states[enemy].suppresses_speed_boost());
    let player_state = battle.battler_states[player];

    let mut events = Vec::new();
    battle.switch_enemy_to(0, &mut events).unwrap();
    battle.switch_enemy_to(1, &mut events).unwrap();

    assert!(
        battle.battler_states[enemy].suppresses_speed_boost(),
        "a switch resets the occupancy counter to 2"
    );
    assert_eq!(
        battle.battler_states[player], player_state,
        "the other battler's occupancy state is untouched"
    );
}

#[test]
fn the_first_turn_test_is_the_nonzero_counter_not_the_speed_boost_test() {
    let mut battle = ninjask_bench_battle();
    let enemy = BattlerSide::Enemy.index();
    let player = BattlerSide::Player.index();
    // An initial lead starts at 1: Speed Boost already acts, Fake Out still may.
    for side in [player, enemy] {
        assert_eq!(battle.battler_states[side].first_turn(), 1);
        assert!(!battle.battler_states[side].suppresses_speed_boost());
        assert!(battle.battler_states[side].is_on_first_turn());
    }
    // A replacement starts at 2: both tests hold.
    let mut events = Vec::new();
    battle.switch_enemy_to(1, &mut events).unwrap();
    assert_eq!(battle.battler_states[enemy].first_turn(), 2);
    assert!(battle.battler_states[enemy].suppresses_speed_boost());
    assert!(battle.battler_states[enemy].is_on_first_turn());
    // Each cleanup ticks it down; only the last tick closes the window.
    battle.battler_states[enemy].tick_first_turn();
    assert!(battle.battler_states[enemy].is_on_first_turn());
    battle.battler_states[enemy].tick_first_turn();
    assert!(!battle.battler_states[enemy].is_on_first_turn());
    battle.battler_states[enemy].tick_first_turn();
    assert!(!battle.battler_states[enemy].is_on_first_turn());
    assert!(battle.battler_states[player].is_on_first_turn());
}

#[test]
fn a_fainted_holder_neither_boosts_nor_announces() {
    for is_player in [true, false] {
        let dex = Dex::new();
        let player = mon(&dex, NINJASK, 5, &[MoveId::SPLASH]);
        let party = vec![mon(&dex, NINJASK, 5, &[MoveId::SPLASH])];
        let mut battle = battle_with_party(party, player);
        for state in &mut battle.battler_states {
            state.tick_first_turn();
            assert!(!state.suppresses_speed_boost());
        }
        let holder = if is_player {
            &mut battle.player
        } else {
            &mut battle.enemy
        };
        holder.apply_damage(holder.stats().max_hp);

        let mut events = Vec::new();
        battle.apply_speed_boost_residual(is_player, &mut events);

        assert!(events.is_empty(), "{events:?}");
        let holder = if is_player {
            &battle.player
        } else {
            &battle.enemy
        };
        assert_eq!(holder.stages().speed, StatStage::NEUTRAL);
    }
}

#[test]
fn a_residual_faint_that_decides_the_battle_still_runs_the_end_turn_cleanup() {
    let dex = Dex::new();
    let mut player = mon(&dex, MEOWTH, 5, &[MoveId::SPLASH]);
    player.set_status1(Status1::Poisoned);
    player.apply_damage(player.stats().max_hp - 1);
    let mut battle = battle_with_party(vec![mon(&dex, TREECKO, 50, &[MoveId::SPLASH])], player);
    let mut rng = ScriptedRng::new(&[]);
    for side in [BattlerSide::Player, BattlerSide::Enemy] {
        assert_eq!(battle.battler_state(side).first_turn(), 1);
    }

    let events = turn_with(&mut battle, 0, EnemyAction::Move(0), &mut rng).unwrap();

    assert_eq!(
        battle.outcome(),
        Some(super::BattleOutcome::PlayerLost),
        "{events:?}"
    );
    // The fainted player was reset to 2 by `FaintClearSetData` and then aged
    // once; the surviving enemy lead went from 1 to 0.
    assert_eq!(battle.battler_state(BattlerSide::Player).first_turn(), 1);
    assert_eq!(
        battle.battler_state(BattlerSide::Enemy).first_turn(),
        0,
        "BattleTurnPassed's TurnValuesCleanUp(FALSE) runs behind a decided outcome"
    );
}

fn chosen_move(battle: &Battle, side: BattlerSide) -> Option<MoveId> {
    battle.battler_state(side).last_chosen_move()
}

#[test]
fn an_obeyed_move_records_its_chosen_move_on_its_user_even_when_it_missed() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    let mut events = Vec::new();

    // A draw of 99 rolls 100, above Tackle's 95 accuracy.
    battle
        .run_action(
            true,
            MoveId::TACKLE,
            Some(0),
            &mut ScriptedRng::new(&[99]),
            &mut events,
        )
        .expect("resolves");

    assert!(events.contains(&BattleEvent::Missed {
        by_player: true,
        move_id: MoveId::TACKLE,
    }));
    assert_eq!(
        chosen_move(&battle, BattlerSide::Player),
        Some(MoveId::TACKLE)
    );
    assert_eq!(
        enemy_state(&battle).0,
        LastLandedMove::Unavailable,
        "the landed record is a separate history"
    );
    assert_eq!(chosen_move(&battle, BattlerSide::Enemy), None);
}

#[test]
fn a_cancelled_action_replaces_the_chosen_move_with_none() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    battle.battler_states[BattlerSide::Player.index()].record_chosen_move(Some(MoveId::GROWL));
    battle.player.set_status1(Status1::Paralysed);

    battle
        .run_action(
            true,
            MoveId::TACKLE,
            Some(0),
            &mut ScriptedRng::new(&[]),
            &mut Vec::new(),
        )
        .expect("resolves");

    assert_eq!(chosen_move(&battle, BattlerSide::Player), None);
}

#[test]
fn a_confusion_self_hit_replaces_the_chosen_move_with_none() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    battle.battler_states[BattlerSide::Player.index()].record_chosen_move(Some(MoveId::GROWL));

    battle.record_self_hit(true, MoveId::TACKLE, false);

    assert_eq!(chosen_move(&battle, BattlerSide::Player), None);
}

#[test]
fn a_disobedient_self_hit_records_the_chosen_move_of_a_survivor_only() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    battle.battler_states[BattlerSide::Player.index()].record_chosen_move(Some(MoveId::GROWL));

    battle.record_self_hit(true, MoveId::TACKLE, true);

    assert_eq!(
        chosen_move(&battle, BattlerSide::Player),
        Some(MoveId::TACKLE)
    );

    battle.player.apply_damage(battle.player.stats().max_hp);
    battle.record_self_hit(true, MoveId::TACKLE, true);

    assert_eq!(chosen_move(&battle, BattlerSide::Player), None);
}

#[test]
fn a_fainted_attacker_keeps_no_chosen_move() {
    let mut battle = history_battle(&[MoveId::TACKLE]);
    battle.player.apply_damage(battle.player.stats().max_hp);

    battle
        .record_move_end(true, MoveId::TACKLE, true, LastLandedMove::Unavailable)
        .expect("a table move");

    assert_eq!(chosen_move(&battle, BattlerSide::Player), None);
}

#[test]
fn a_switch_and_a_faint_leave_no_chosen_move_from_the_previous_occupant() {
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = four_mon_battle(&mut rng);
    let enemy = BattlerSide::Enemy.index();
    let player = BattlerSide::Player.index();
    battle.battler_states[player].record_chosen_move(Some(MoveId::GROWL));
    battle.battler_states[enemy].record_chosen_move(Some(MoveId::TACKLE));

    battle
        .switch_enemy_to(1, &mut Vec::new())
        .expect("a healthy non-active slot");

    assert_eq!(chosen_move(&battle, BattlerSide::Enemy), None);
    assert_eq!(
        chosen_move(&battle, BattlerSide::Player),
        Some(MoveId::GROWL),
        "the other battler keeps its history"
    );

    battle.battler_states[enemy].record_chosen_move(Some(MoveId::TACKLE));
    battle.enemy.apply_damage(battle.enemy.stats().max_hp);
    battle.clear_fainted_battler_state(false);
    assert_eq!(chosen_move(&battle, BattlerSide::Enemy), None);

    battle.battler_states[enemy].record_chosen_move(Some(MoveId::TACKLE));
    battle
        .settle_fainted_enemy(&mut Vec::new())
        .expect("replaced");
    assert_eq!(chosen_move(&battle, BattlerSide::Enemy), None);
}

#[test]
fn a_player_reserve_enters_with_no_chosen_move() {
    let dex = Dex::new();
    let player = mon(&dex, MEOWTH, 5, &[MoveId::TACKLE]);
    let reserve = mon(&dex, PICHU, 5, &[MoveId::TACKLE]);
    let party = vec![mon(&dex, TREECKO, 50, &[MoveId::TACKLE])];
    let mut rng = ScriptedRng::new(&[]);
    let mut battle = Battle::new_trainer_with_player_reserves(
        dex,
        player,
        vec![reserve],
        MAY_ROUTE_103_MUDKIP,
        party,
        &mut rng,
    )
    .expect("a valid battle");
    battle.battler_states[BattlerSide::Player.index()].record_chosen_move(Some(MoveId::TACKLE));
    battle.player.apply_damage(battle.player.stats().max_hp);

    assert!(battle.send_out_next_player_reserve(&mut Vec::new()));

    assert_eq!(chosen_move(&battle, BattlerSide::Player), None);
}

/// `Cmd_getexp` case 6 zeroes the corpse's ability before the replacement is
/// scored, award or not (`src/battle_script_commands.c:3519`-`:3526`).
#[test]
fn a_fainted_enemys_pure_power_does_not_steer_the_replacement() {
    let pick = |ability_slot: u8| {
        let dex = Dex::new();
        let player = mon(&dex, SpeciesId::WHISMUR, 100, &[MoveId::HYPER_BEAM]);
        let party = vec![
            mon(&dex, SpeciesId::MEDICHAM, 100, &[MoveId::TACKLE]).with_ability_slot(ability_slot),
            mon(&dex, TREECKO, 50, &[MoveId::TACKLE]),
            mon(&dex, TORCHIC, 50, &[MoveId::ROCK_THROW]),
        ];
        let mut battle = battle_with_party(party, player);
        battle.enemy.apply_damage(battle.enemy.stats().max_hp);
        battle.last_move_used = MoveId::HYPER_BEAM;
        let mut events = Vec::new();
        battle
            .send_out_replacements(&mut events)
            .expect("a replacement exists");
        battle.trainer().expect("a trainer battle").active_slot()
    };

    let cleared = pick(1);
    assert_eq!(
        cleared, 1,
        "the neutral Tackle outscores the resisted Rock Throw"
    );
    assert_eq!(
        pick(0),
        cleared,
        "the corpse's Pure Power is cleared before selection"
    );
}

/// The corpse keeps its ability and item through the move-learning question
/// that sits inside `BattleScript_GiveExp`; `Cmd_getexp` case 6 clears the
/// battle copy only once the answer ends the script, and the party record
/// keeps both (`src/battle_script_commands.c:3451`-`:3463`, `:3519`-`:3526`).
#[test]
fn a_prompted_reward_clears_the_corpse_only_after_the_answer() {
    use crate::pokemon::MoveLearnDecision;
    use assets::items::ItemId;
    let dex = Dex::new();
    let growth = dex.species(SpeciesId::PORYGON2).unwrap().growth_rate;
    let level_20 = assets::experience_for_level(growth, 20).unwrap();
    let mut player = mon(
        &dex,
        SpeciesId::PORYGON2,
        19,
        &[
            MoveId::TACKLE,
            MoveId::SPLASH,
            MoveId::AGILITY,
            MoveId::PSYBEAM,
        ],
    );
    assert!(player
        .apply_experience(&dex, level_20 - 1 - player.experience())
        .unwrap()
        .is_none());
    let lead = mon(&dex, TREECKO, 2, &[MoveId::TACKLE]).with_held_item(ItemId::NUGGET);
    let native = lead.native_ability();
    assert_ne!(native, AbilityId::NONE);
    let mut battle = battle_with_party(vec![lead], player);
    battle.enemy.apply_damage(battle.enemy.stats().max_hp);

    battle
        .send_out_replacements(&mut Vec::new())
        .expect("the reward settles");
    assert!(battle.pending_move_learn().is_some());
    assert_eq!(battle.enemy().ability(), native);

    let mut rng = ScriptedRng::new(&[]);
    battle
        .resolve_move_learn(MoveLearnDecision::Decline, &mut rng)
        .expect("the answer settles the faint");
    assert_eq!(battle.pending_move_learn(), None);
    assert_eq!(battle.outcome(), Some(super::BattleOutcome::PlayerWon));
    assert_eq!(battle.enemy().ability(), AbilityId::NONE);
    assert_eq!(battle.enemy().battle_held_item(), ItemId::NONE);
    assert_eq!(battle.enemy().native_ability(), native);
    assert_eq!(battle.enemy().held_item(), ItemId::NUGGET);
}

/// A replacement comes in with its own ability and item: the clear belongs
/// to the fainted battler's copy only.
#[test]
fn the_incoming_replacement_keeps_its_ability_and_item() {
    use assets::items::ItemId;
    let dex = Dex::new();
    let player = mon(&dex, SpeciesId::WHISMUR, 100, &[MoveId::HYPER_BEAM]);
    let party = vec![
        mon(&dex, SpeciesId::MEDICHAM, 100, &[MoveId::TACKLE]),
        mon(&dex, TREECKO, 50, &[MoveId::TACKLE]).with_held_item(ItemId::NUGGET),
    ];
    let mut battle = battle_with_party(party, player);
    battle.enemy.apply_damage(battle.enemy.stats().max_hp);
    battle
        .send_out_replacements(&mut Vec::new())
        .expect("a replacement exists");

    assert_eq!(battle.enemy().species(), TREECKO);
    assert_eq!(battle.enemy().ability(), battle.enemy().native_ability());
    assert_eq!(battle.enemy().battle_held_item(), ItemId::NUGGET);
}
