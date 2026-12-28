//! `EFFECT_RECOIL` recoil (`MOVE_EFFECT_RECOIL_25`,
//! `battle_script_commands.c:2636`-`:2642`) for Take Down and Submission, and
//! the Rock Head gate that Struggle bypasses
//! (`data/battle_scripts_1.s:3938`-`:3949`).
//!
//! Every script holds the battle-start draw, the turn-number refresh, the
//! enemy's move pick, then each hit's own draws. A landed hit on an
//! effective target spends accuracy, critical and variance only: the recoil
//! is a certain effect, so no chance draw follows
//! (`battle_script_commands.c:2917`-`:2920`).

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId};
use battle::{Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, STRUGGLE};

const TAKE_DOWN: MoveId = MoveId::TAKE_DOWN;
const SUBMISSION: MoveId = MoveId::SUBMISSION;
const TACKLE: MoveId = MoveId::TACKLE;

const BULBASAUR: u16 = 1;
const SQUIRTLE: u16 = 7;
/// `SPECIES_RATTATA`: Normal, no recoil-relevant ability.
const RATTATA: u16 = 19;
/// `SPECIES_GASTLY`: Ghost, immune to Normal and Fighting.
const GASTLY: u16 = 92;
/// `SPECIES_GEODUDE`: Rock Head in its primary ability slot, Sturdy in its
/// secondary.
const GEODUDE: u16 = 74;

/// The player's hit then the enemy's Tackle: ten draws in all.
const BOTH_HIT: [u16; 10] = [0, 0, 0, 0, 1, 0, 0, 1, 0, 0];
/// The player's one-shot hit, with the enemy fainting before it acts.
const PLAYER_ACTS_ALONE: [u16; 6] = [0, 0, 0, 0, 1, 0];

const RECOIL_MOVES: [MoveId; 2] = [TAKE_DOWN, SUBMISSION];

fn run_turn(
    player: BattlePokemon,
    enemy: BattlePokemon,
    script: &[u16],
) -> (Battle, Vec<BattleEvent>) {
    let dex = Dex::new();
    let mut rng = SequenceRng::new(script.iter().copied());
    let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(rng.draws(), script.len(), "the script is spent exactly");
    (battle, events)
}

fn with_hp(mut mon: BattlePokemon, hp: u32) -> BattlePokemon {
    mon.apply_damage(mon.current_hp() - hp);
    mon
}

fn recoil_events(events: &[BattleEvent]) -> Vec<&BattleEvent> {
    events
        .iter()
        .filter(|event| matches!(event, BattleEvent::Recoil { .. }))
        .collect()
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn hit(by_player: bool, move_id: MoveId, damage: u32) -> BattleEvent {
    BattleEvent::Hit {
        by_player,
        move_id,
        damage,
        is_critical: false,
    }
}

fn recoil(by_player: bool, move_id: MoveId, damage: u32) -> BattleEvent {
    BattleEvent::Recoil {
        by_player,
        move_id,
        damage,
    }
}

/// An overkill fixture: the level-50 player's hit far exceeds the level-2
/// enemy's 13 HP.
fn overkill_pair(dex: &Dex, player_moves: Vec<MoveId>) -> (BattlePokemon, BattlePokemon) {
    (
        max_iv_mon(dex, RATTATA, 50, player_moves),
        max_iv_mon(dex, RATTATA, 2, vec![TACKLE]),
    )
}

#[test]
fn an_effective_hit_recoils_a_quarter_of_the_damage_with_no_chance_draw() {
    for (move_id, damage, recoil_damage, expected_hp) in
        [(TAKE_DOWN, 12, 3, [11, 8]), (SUBMISSION, 7, 1, [13, 13])]
    {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 5, vec![move_id]);
        let enemy = max_iv_mon(&dex, SQUIRTLE, 5, vec![TACKLE]);
        assert_eq!([player.current_hp(), enemy.current_hp()], [19, 20]);

        let (battle, events) = run_turn(player, enemy, &BOTH_HIT);

        assert_eq!(
            events,
            vec![
                used(true, move_id),
                hit(true, move_id, damage),
                recoil(true, move_id, recoil_damage),
                used(false, TACKLE),
                hit(false, TACKLE, 5),
            ],
            "{move_id:?}"
        );
        assert_eq!(
            [battle.player().current_hp(), battle.enemy().current_hp()],
            expected_hp,
            "{move_id:?}"
        );
        assert!(battle.outcome().is_none());
    }
}

#[test]
fn recoil_follows_the_hp_the_target_actually_lost_on_an_overkill() {
    for move_id in RECOIL_MOVES {
        let dex = Dex::new();
        let (player, enemy) = overkill_pair(&dex, vec![move_id]);
        assert_eq!(enemy.current_hp(), 13);
        let player_hp = player.current_hp();
        assert_eq!(player_hp, 105);

        let (battle, events) = run_turn(player, enemy, &PLAYER_ACTS_ALONE);

        let recoils = recoil_events(&events);
        assert_eq!(recoils, vec![&recoil(true, move_id, 3)], "{move_id:?}");
        assert!(events.contains(&hit(true, move_id, 13)), "{events:?}");
        assert_eq!(battle.player().current_hp(), 102);
        assert!(battle.enemy().is_fainted());
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
    }
}

#[test]
fn a_tiny_hit_still_recoils_one_hp() {
    for target_hp in [1, 2, 3] {
        for move_id in RECOIL_MOVES {
            let dex = Dex::new();
            let (player, enemy) = overkill_pair(&dex, vec![move_id]);
            let enemy = with_hp(enemy, target_hp);

            let (battle, events) = run_turn(player, enemy, &PLAYER_ACTS_ALONE);

            assert!(
                events.contains(&hit(true, move_id, target_hp)),
                "{move_id:?} {events:?}"
            );
            assert_eq!(
                recoil_events(&events),
                vec![&recoil(true, move_id, 1)],
                "{move_id:?} {target_hp}"
            );
            assert_eq!(battle.player().current_hp(), 104);
            assert!(battle.enemy().is_fainted());
        }
    }
}

#[test]
fn rock_head_prevents_take_down_and_submission_recoil_but_not_struggles() {
    for (move_id, expected_recoil) in [
        (TAKE_DOWN, None),
        (SUBMISSION, None),
        (STRUGGLE, Some(recoil(true, STRUGGLE, 3))),
    ] {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, GEODUDE, 50, vec![move_id]);
        assert_eq!(player.ability(), AbilityId::ROCK_HEAD);
        let enemy = max_iv_mon(&dex, RATTATA, 2, vec![TACKLE]);
        let player_hp = player.current_hp();

        let (battle, events) = run_turn(player, enemy, &PLAYER_ACTS_ALONE);

        assert!(events.contains(&hit(true, move_id, 13)), "{events:?}");
        assert_eq!(
            recoil_events(&events),
            expected_recoil.iter().collect::<Vec<_>>(),
            "{move_id:?}"
        );
        let lost = if expected_recoil.is_some() { 3 } else { 0 };
        assert_eq!(battle.player().current_hp(), player_hp - lost);
    }
}

#[test]
fn without_rock_head_the_same_pokemon_takes_the_recoil() {
    for move_id in RECOIL_MOVES {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, GEODUDE, 50, vec![move_id]).with_ability_slot(1);
        assert_eq!(player.ability(), AbilityId::STURDY);
        let enemy = max_iv_mon(&dex, RATTATA, 2, vec![TACKLE]);
        let player_hp = player.current_hp();

        let (battle, events) = run_turn(player, enemy, &PLAYER_ACTS_ALONE);

        assert_eq!(recoil_events(&events), vec![&recoil(true, move_id, 3)]);
        assert_eq!(battle.player().current_hp(), player_hp - 3);
    }
}

#[test]
fn a_miss_causes_no_recoil() {
    for (move_id, missing_roll) in [(TAKE_DOWN, 85), (SUBMISSION, 80)] {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 10, vec![move_id]);
        let enemy = max_iv_mon(&dex, BULBASAUR, 5, vec![TACKLE]);
        let player_hp = player.current_hp();
        let enemy_hp = enemy.current_hp();
        let script = [0, 0, 0, missing_roll, 0, 1, 0, 0];

        let (battle, events) = run_turn(player, enemy, &script);

        assert_eq!(
            events,
            vec![
                used(true, move_id),
                BattleEvent::Missed {
                    by_player: true,
                    move_id,
                },
                used(false, TACKLE),
                hit(false, TACKLE, 4),
            ],
            "{move_id:?}"
        );
        assert_eq!(battle.enemy().current_hp(), enemy_hp, "{move_id:?}");
        assert_eq!(battle.player().current_hp(), player_hp - 4);
    }
}

#[test]
fn an_immunity_causes_no_recoil_and_spends_one_discarded_chance_draw() {
    for move_id in RECOIL_MOVES {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 10, vec![move_id]);
        let enemy = max_iv_mon(&dex, GASTLY, 5, vec![TACKLE]);
        let player_hp = player.current_hp();
        let enemy_hp = enemy.current_hp();
        let script = [0, 0, 0, 0, 1, 0, 99, 0, 1, 0, 0];

        let (battle, events) = run_turn(player, enemy, &script);

        assert_eq!(
            events,
            vec![
                used(true, move_id),
                BattleEvent::NoEffect {
                    by_player: true,
                    move_id,
                },
                used(false, TACKLE),
                hit(false, TACKLE, 3),
            ],
            "{move_id:?}"
        );
        assert_eq!(battle.enemy().current_hp(), enemy_hp, "{move_id:?}");
        assert_eq!(battle.player().current_hp(), player_hp - 3);
    }
}

#[test]
fn a_double_faint_settles_the_recoiling_attacker_first() {
    for move_id in RECOIL_MOVES {
        let dex = Dex::new();
        let (player, enemy) = overkill_pair(&dex, vec![move_id]);
        let player = with_hp(player, 1);

        let (battle, events) = run_turn(player, enemy, &PLAYER_ACTS_ALONE);

        assert_eq!(
            events
                .iter()
                .filter(|event| !matches!(event, BattleEvent::TypeEffectiveness { .. }))
                .copied()
                .collect::<Vec<_>>(),
            vec![
                used(true, move_id),
                hit(true, move_id, 13),
                recoil(true, move_id, 1),
                BattleEvent::Fainted { by_player: true },
                BattleEvent::Fainted { by_player: false },
                BattleEvent::Ended(BattleOutcome::PlayerLost),
            ],
            "{move_id:?}"
        );
        assert!(battle.player().is_fainted() && battle.enemy().is_fainted());
    }
}

#[test]
fn an_enemy_recoil_faint_settles_before_the_player_it_knocked_out() {
    for move_id in RECOIL_MOVES {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 2, vec![TACKLE]);
        let enemy = with_hp(max_iv_mon(&dex, RATTATA, 50, vec![move_id]), 1);
        let script = [0, 0, 0, 0, 1, 0];
        let mut rng = SequenceRng::new(script);
        let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert_eq!(rng.draws(), script.len());
        assert_eq!(
            events
                .iter()
                .filter(|event| !matches!(event, BattleEvent::TypeEffectiveness { .. }))
                .copied()
                .collect::<Vec<_>>(),
            vec![
                used(false, move_id),
                hit(false, move_id, 13),
                recoil(false, move_id, 1),
                BattleEvent::Fainted { by_player: false },
                BattleEvent::Fainted { by_player: true },
                BattleEvent::Ended(BattleOutcome::PlayerLost),
            ],
            "{move_id:?}"
        );
    }
}
