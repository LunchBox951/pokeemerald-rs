//! Stockpile through real turns: `BattleScript_EffectStockpile`
//! (`pokeemerald/data/battle_scripts_1.s:2083`-`:2092`) with `Cmd_stockpile`
//! (`src/battle_script_commands.c:6850`-`:6866`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. Neither the count nor the cap
//! draws, so only the turn's own values are spent.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::battle::BattlerSide;
use battle::{
    Battle, BattleError, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1, TurnError,
};

const STOCKPILE: MoveId = MoveId::STOCKPILE;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];

const MAX_HP: u32 = 105;

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

/// A level 50 Rattata that outspeeds the level 5 Zigzagoon.
fn fast(dex: &Dex, moves: Vec<MoveId>) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, 50, moves)
}

fn slow(dex: &Dex, moves: Vec<MoveId>) -> BattlePokemon {
    max_iv_mon(dex, ZIGZAGOON, 5, moves)
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    Battle::new(Dex::new(), player, enemy, false, rng).unwrap()
}

fn used(by_player: bool) -> BattleEvent {
    BattleEvent::UsedMove {
        by_player,
        move_id: STOCKPILE,
    }
}

fn counted(by_player: bool, count: u8) -> BattleEvent {
    BattleEvent::Stockpiled {
        by_player,
        move_id: STOCKPILE,
        count,
    }
}

fn capped(by_player: bool) -> BattleEvent {
    BattleEvent::CantStockpile {
        by_player,
        move_id: STOCKPILE,
    }
}

fn play(battle: &mut Battle, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(0), rng).unwrap()
}

fn count(battle: &Battle, by_player: bool) -> u8 {
    battle
        .battler_state(BattlerSide::from_is_player(by_player))
        .stockpile_count()
}

#[test]
fn four_uses_count_one_two_three_then_cap_for_either_side() {
    for by_player in [true, false] {
        let dex = Dex::new();
        let (player, enemy) = if by_player {
            (fast(&dex, vec![STOCKPILE]), slow(&dex, vec![SPLASH]))
        } else {
            (slow(&dex, vec![SPLASH]), fast(&dex, vec![STOCKPILE]))
        };
        let mut rng = rng_for(&[&C, &W, &W, &W, &W]);
        let mut battle = start(player, enemy, &mut rng);
        let user = |battle: &Battle| {
            if by_player {
                battle.player().clone()
            } else {
                battle.enemy().clone()
            }
        };
        let other = |battle: &Battle| {
            if by_player {
                battle.enemy().clone()
            } else {
                battle.player().clone()
            }
        };
        let pp = user(&battle).moves()[0].pp;
        let other_before = other(&battle);

        for (turn, expected) in [
            counted(by_player, 1),
            counted(by_player, 2),
            counted(by_player, 3),
            capped(by_player),
        ]
        .into_iter()
        .enumerate()
        {
            let events = if by_player {
                play(&mut battle, &mut rng)
            } else {
                battle
                    .take_turn(PlayerAction::UseMove(0), &mut rng)
                    .unwrap()
            };

            let position = events.iter().position(|e| *e == used(by_player)).unwrap();
            assert_eq!(events[position + 1], expected, "{by_player} turn {turn}");
            assert!(
                !events.iter().any(|e| matches!(
                    e,
                    BattleEvent::Missed { .. } | BattleEvent::ButItFailed { .. }
                )),
                "{events:?}"
            );
            let spent = u8::try_from(turn + 1).unwrap();
            assert_eq!(user(&battle).moves()[0].pp, pp - spent);
            assert_eq!(count(&battle, by_player), (spent).min(3));
            assert_eq!(count(&battle, !by_player), 0);
            assert_eq!(user(&battle).current_hp(), MAX_HP);
            assert_eq!(user(&battle).stages(), other_before.stages());
        }

        assert_eq!(other(&battle).current_hp(), other_before.current_hp());
        assert_eq!(other(&battle).stages(), other_before.stages());
        rng.assert_exhausted();
    }
}

#[test]
fn both_sides_count_on_their_own_and_other_actions_keep_the_count() {
    let dex = Dex::new();
    let mut rng = rng_for(&[&C, &W, &W, &W, &W]);
    let mut battle = start(
        fast(&dex, vec![STOCKPILE, SPLASH]),
        slow(&dex, vec![STOCKPILE]),
        &mut rng,
    );
    let player_pp = battle.player().moves()[0].pp;
    let enemy_pp = battle.enemy().moves()[0].pp;

    let events = play(&mut battle, &mut rng);
    assert!(events.contains(&counted(true, 1)), "{events:?}");
    assert!(events.contains(&counted(false, 1)), "{events:?}");

    let events = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();
    assert!(events.contains(&counted(false, 2)), "{events:?}");
    assert_eq!(count(&battle, true), 1, "an unrelated move keeps the count");

    play(&mut battle, &mut rng);
    play(&mut battle, &mut rng);

    assert_eq!(count(&battle, true), 3);
    assert_eq!(count(&battle, false), 3);
    assert_eq!(battle.player().moves()[0].pp, player_pp - 3);
    assert_eq!(battle.enemy().moves()[0].pp, enemy_pp - 4);
    rng.assert_exhausted();
}

#[test]
fn a_user_that_loses_the_action_neither_counts_nor_spends_pp() {
    let dex = Dex::new();
    let mut player = fast(&dex, vec![STOCKPILE]);
    player.set_status1(Status1::Asleep { turns: 3 });
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex, vec![SPLASH]), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert!(!events.contains(&used(true)), "{events:?}");
    assert_eq!(count(&battle, true), 0);
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}

#[test]
fn a_pressure_holder_does_not_double_the_self_targeted_pp_cost() {
    let dex = Dex::new();
    let player = fast(&dex, vec![STOCKPILE]);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(
        player,
        max_iv_mon(&dex, SpeciesId::ZAPDOS.0, 5, vec![SPLASH]),
        &mut rng,
    );

    play(&mut battle, &mut rng);

    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

fn nearly_fainted_poisoned(dex: &Dex) -> BattlePokemon {
    let mut mon = fast(dex, vec![STOCKPILE]);
    mon.set_status1(Status1::Poisoned);
    mon.apply_damage(mon.stats().max_hp - 1);
    mon
}

#[test]
fn a_fainted_enemy_loses_its_count_and_the_player_keeps_its_own() {
    let dex = Dex::new();
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(
        slow(&dex, vec![STOCKPILE]),
        nearly_fainted_poisoned(&dex),
        &mut rng,
    );

    let events = play(&mut battle, &mut rng);

    assert!(events.contains(&counted(true, 1)), "{events:?}");
    assert!(events.contains(&counted(false, 1)), "{events:?}");
    assert!(
        events.contains(&BattleEvent::Fainted { by_player: false }),
        "{events:?}"
    );
    assert_eq!(count(&battle, false), 0);
    assert_eq!(count(&battle, true), 1);
}

#[test]
fn a_fainted_player_is_replaced_by_a_reserve_with_no_count() {
    let dex = Dex::new();
    let reserve = max_iv_mon(&dex, ZIGZAGOON, 5, vec![STOCKPILE]);
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = Battle::new_with_player_reserves(
        dex.clone(),
        nearly_fainted_poisoned(&dex),
        vec![reserve],
        slow(&dex, vec![STOCKPILE]),
        false,
        &mut rng,
    )
    .unwrap();

    let events = play(&mut battle, &mut rng);

    assert!(events.contains(&counted(true, 1)), "{events:?}");
    assert!(events.contains(&counted(false, 1)), "{events:?}");
    assert!(
        events.contains(&BattleEvent::Fainted { by_player: true }),
        "{events:?}"
    );
    assert_eq!(battle.player().species(), SpeciesId::ZIGZAGOON);
    assert_eq!(count(&battle, true), 0);
    assert_eq!(count(&battle, false), 1);
}

#[test]
fn the_consuming_moves_stay_refused_before_any_draw_or_change() {
    for (refused, refusal) in [
        (
            MoveId::SPIT_UP,
            BattleError::UnsupportedMoveEffect(MoveId::SPIT_UP),
        ),
        (
            MoveId::SWALLOW,
            BattleError::NonDamagingMove(MoveId::SWALLOW),
        ),
    ] {
        let dex = Dex::new();
        let mut rng = rng_for(&[&C]);
        let mut battle = start(
            fast(&dex, vec![refused]),
            slow(&dex, vec![SPLASH]),
            &mut rng,
        );
        let player = battle.player().clone();

        let error: TurnError = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();

        assert!(error.events().is_empty());
        assert_eq!(error.error(), refusal);
        assert_eq!(*battle.player(), player);
        assert_eq!(count(&battle, true), 0);
        rng.assert_exhausted();
    }
}
