//! Recover and Slack Off through real turns: `BattleScript_EffectRestoreHp`
//! (`pokeemerald/data/battle_scripts_1.s:672`-`:684`) with its
//! `Cmd_tryhealhalfhealth` branch (`src/battle_script_commands.c:6615`-
//! `:6631`) and `BattleScript_AlreadyAtFullHp` (`:2042`-`:2046`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The heal and the full-HP
//! failure both spend only the turn's own draws.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, Status1};

const RECOVER: MoveId = MoveId::RECOVER;
const SLACK_OFF: MoveId = MoveId::SLACK_OFF;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const SHEDINJA: u16 = SpeciesId::SHEDINJA.0;
const WURMPLE: u16 = SpeciesId::WURMPLE.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

/// A level 50 Rattata: maximum HP 105, odd, and faster than every `slow`
/// fixture, so neither the action order nor the end-turn order draws a tie.
fn healer(dex: &Dex, moves: Vec<MoveId>) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, 50, moves)
}

fn slow(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, 5, vec![SPLASH])
}

fn at_hp(mut mon: BattlePokemon, current_hp: u32) -> BattlePokemon {
    mon.apply_damage(mon.current_hp() - current_hp);
    mon
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    assert!(
        player.stats().speed != enemy.stats().speed,
        "equal Speed would add tie draws this script does not budget"
    );
    Battle::new(Dex::new(), player, enemy, false, rng).unwrap()
}

fn regained(by_player: bool, move_id: MoveId, healed: u32) -> BattleEvent {
    BattleEvent::RegainedHealth {
        by_player,
        move_id,
        healed,
    }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

#[test]
fn the_fixture_has_the_odd_maximum_hp_the_odd_case_needs() {
    let dex = Dex::new();

    assert_eq!(healer(&dex, vec![RECOVER]).stats().max_hp, 105);
}

#[test]
fn recover_heals_half_of_an_odd_maximum_rounded_down() {
    for move_id in [RECOVER, SLACK_OFF] {
        let dex = Dex::new();
        let player = at_hp(healer(&dex, vec![move_id]), 10);
        let pp = player.moves()[0].pp;
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert_eq!(battle.player().current_hp(), 62, "{move_id:?}: 10 + 52");
        assert_eq!(battle.player().moves()[0].pp, pp - 1);
        assert_eq!(events[0], used(true, move_id));
        assert_eq!(events[1], regained(true, move_id, 52), "{move_id:?}");
        assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
        rng.assert_exhausted();
    }
}

#[test]
fn the_heal_caps_at_maximum_hp_and_reports_the_hp_actually_gained() {
    for (start_hp, gained) in [(104, 1), (100, 5), (53, 52), (52, 52), (1, 52)] {
        let dex = Dex::new();
        let player = at_hp(healer(&dex, vec![RECOVER]), start_hp);
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert!(
            events.contains(&regained(true, RECOVER, gained)),
            "from {start_hp}: {events:?}"
        );
        assert_eq!(
            battle.player().current_hp(),
            (start_hp + gained).min(105),
            "from {start_hp}"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn a_small_even_maximum_heals_exactly_half_and_caps_the_rest() {
    for (start_hp, gained) in [(1, 10), (10, 10), (11, 9), (19, 1)] {
        let dex = Dex::new();
        let player = at_hp(max_iv_mon(&dex, ZIGZAGOON, 5, vec![RECOVER]), start_hp);
        assert_eq!(player.stats().max_hp, 20);
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex, WURMPLE), &mut rng);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert!(
            events.contains(&regained(true, RECOVER, gained)),
            "from {start_hp}: {events:?}"
        );
        assert_eq!(battle.player().current_hp(), start_hp + gained);
        rng.assert_exhausted();
    }
}

#[test]
fn the_enemy_recovers_with_the_same_rule_and_the_event_names_its_side() {
    let dex = Dex::new();
    let enemy = at_hp(healer(&dex, vec![SLACK_OFF]), 90);
    let pp = enemy.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(slow(&dex, ZIGZAGOON), enemy, &mut rng);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert!(
        events.contains(&regained(false, SLACK_OFF, 15)),
        "{events:?}"
    );
    assert_eq!(battle.enemy().current_hp(), 105);
    assert_eq!(battle.enemy().moves()[0].pp, pp - 1);
    assert_eq!(battle.player().current_hp(), battle.player().stats().max_hp);
    rng.assert_exhausted();
}

#[test]
fn a_one_hp_maximum_is_always_full_so_the_minimum_of_one_never_heals() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, SHEDINJA, 50, vec![RECOVER]);
    assert_eq!(player.stats().max_hp, 1);
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(
        events[1],
        BattleEvent::HpAlreadyFull {
            by_player: true,
            move_id: RECOVER
        }
    );
    assert_eq!(battle.player().current_hp(), 1);
    rng.assert_exhausted();
}

#[test]
fn at_full_hp_the_move_fails_spends_pp_and_leaves_hp_and_status_alone() {
    for move_id in [RECOVER, SLACK_OFF] {
        let dex = Dex::new();
        let mut player = healer(&dex, vec![move_id]);
        player.set_status1(Status1::Burned);
        let pp = player.moves()[0].pp;
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert_eq!(events[0], used(true, move_id));
        assert_eq!(
            events[1],
            BattleEvent::HpAlreadyFull {
                by_player: true,
                move_id
            },
            "{move_id:?}"
        );
        assert!(events.iter().all(|event| !matches!(
            event,
            BattleEvent::RegainedHealth { .. } | BattleEvent::ButItFailed { .. }
        )));
        assert_eq!(battle.player().moves()[0].pp, pp - 1);
        assert_eq!(battle.player().status1(), Status1::Burned);
        // Only the end-of-turn burn costs HP; the move healed nothing.
        assert_eq!(battle.player().current_hp(), 105 - 105 / 8);
        rng.assert_exhausted();
    }
}

#[test]
fn the_enemy_at_full_hp_fails_the_same_way_and_keeps_its_status() {
    let dex = Dex::new();
    let mut enemy = healer(&dex, vec![RECOVER]);
    enemy.set_status1(Status1::Poisoned);
    let pp = enemy.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(slow(&dex, ZIGZAGOON), enemy, &mut rng);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert!(
        events.contains(&BattleEvent::HpAlreadyFull {
            by_player: false,
            move_id: RECOVER
        }),
        "{events:?}"
    );
    assert_eq!(battle.enemy().moves()[0].pp, pp - 1);
    assert_eq!(battle.enemy().status1(), Status1::Poisoned);
    rng.assert_exhausted();
}

#[test]
fn a_pressure_holder_does_not_double_the_self_targeted_pp_cost() {
    let dex = Dex::new();
    let player = at_hp(healer(&dex, vec![RECOVER]), 10);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, max_iv_mon(&dex, ZAPDOS, 5, vec![SPLASH]), &mut rng);

    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

const SOFT_BOILED: MoveId = MoveId::SOFT_BOILED;
const MILK_DRINK: MoveId = MoveId::MILK_DRINK;

/// `BattleScript_EffectSoftboiled` (`data/battle_scripts_1.s:2027`-`:2040`)
/// runs the same half-heal as Recover for both of its moves, which carry
/// different accuracy fields (100 and none) and still draw nothing.
#[test]
fn soft_boiled_and_milk_drink_heal_either_side_by_half_and_draw_nothing() {
    for move_id in [SOFT_BOILED, MILK_DRINK] {
        for (start_hp, gained) in [(5, 52), (104, 1)] {
            for by_player in [true, false] {
                let dex = Dex::new();
                let mut healer = at_hp(healer(&dex, vec![move_id]), start_hp);
                healer.set_status1(Status1::Poisoned);
                let pp = healer.moves()[0].pp;
                assert_eq!(pp, 10, "{move_id:?}");
                let mut rng = rng_for(&[&C, &W]);
                let (player, enemy) = if by_player {
                    (healer, slow(&dex, ZIGZAGOON))
                } else {
                    (slow(&dex, ZIGZAGOON), healer)
                };
                let mut battle = start(player, enemy, &mut rng);
                let (other_hp, other_status) = if by_player {
                    (battle.enemy().current_hp(), battle.enemy().status1())
                } else {
                    (battle.player().current_hp(), battle.player().status1())
                };

                let events = battle
                    .take_turn(PlayerAction::UseMove(0), &mut rng)
                    .unwrap();

                let (user, other) = if by_player {
                    (battle.player(), battle.enemy())
                } else {
                    (battle.enemy(), battle.player())
                };
                let ctx = format!("{move_id:?} from {start_hp}, player {by_player}");
                assert!(
                    events.contains(&used(by_player, move_id)),
                    "{ctx}: {events:?}"
                );
                assert!(
                    events.contains(&regained(by_player, move_id, gained)),
                    "{ctx}: {events:?}"
                );
                // The end-of-turn poison tick is the only other HP change.
                assert_eq!(user.current_hp(), start_hp + gained - 105 / 8, "{ctx}");
                assert_eq!(user.status1(), Status1::Poisoned, "{ctx}");
                assert_eq!(user.moves()[0].pp, pp - 1, "{ctx}");
                assert_eq!(other.current_hp(), other_hp, "{ctx}");
                assert_eq!(other.status1(), other_status, "{ctx}");
                rng.assert_exhausted();
            }
        }
    }
}

#[test]
fn soft_boiled_and_milk_drink_report_the_full_hp_failure_and_spend_pp() {
    for move_id in [SOFT_BOILED, MILK_DRINK] {
        for by_player in [true, false] {
            let dex = Dex::new();
            let healer = healer(&dex, vec![move_id]);
            let pp = healer.moves()[0].pp;
            let mut rng = rng_for(&[&C, &W]);
            let (player, enemy) = if by_player {
                (healer, slow(&dex, ZIGZAGOON))
            } else {
                (slow(&dex, ZIGZAGOON), healer)
            };
            let mut battle = start(player, enemy, &mut rng);

            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();

            let user = if by_player {
                battle.player()
            } else {
                battle.enemy()
            };
            let ctx = format!("{move_id:?}, player {by_player}");
            assert!(events.contains(&used(by_player, move_id)), "{ctx}");
            assert!(
                events.contains(&BattleEvent::HpAlreadyFull { by_player, move_id }),
                "{ctx}: {events:?}"
            );
            assert_eq!(user.current_hp(), 105, "{ctx}");
            assert_eq!(user.moves()[0].pp, pp - 1, "{ctx}");
            rng.assert_exhausted();
        }
    }
}

/// A loaded record with `hp` above its maximum: the full-HP test is equality,
/// so the move still heals.
fn over_maximum(mon: BattlePokemon, hp: u32) -> BattlePokemon {
    let stats = mon.stats();
    mon.with_cached_stats(stats, hp)
}

/// `Cmd_datahpupdate` adds into a `u16` HP field before the maximum clamp
/// (`src/battle_script_commands.c:1896-1901`): 65535 + 52 stores 51.
#[test]
fn a_restore_past_the_sixteen_bit_hp_field_wraps_before_the_maximum_clamp() {
    for move_id in [RECOVER, SLACK_OFF, SOFT_BOILED, MILK_DRINK] {
        for by_player in [true, false] {
            let dex = Dex::new();
            let healer = over_maximum(healer(&dex, vec![move_id]), u32::from(u16::MAX));
            let pp = healer.moves()[0].pp;
            let mut rng = rng_for(&[&C, &W]);
            let (player, enemy) = if by_player {
                (healer, slow(&dex, ZIGZAGOON))
            } else {
                (slow(&dex, ZIGZAGOON), healer)
            };
            let mut battle = start(player, enemy, &mut rng);

            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();

            let user = if by_player {
                battle.player()
            } else {
                battle.enemy()
            };
            let ctx = format!("{move_id:?}, player {by_player}");
            assert!(
                events.contains(&regained(by_player, move_id, 0)),
                "{ctx}: {events:?}"
            );
            assert_eq!(user.current_hp(), 51, "{ctx}");
            assert_eq!(user.moves()[0].pp, pp - 1, "{ctx}");
            rng.assert_exhausted();
        }
    }
}

/// `BattleScript_EffectRestoreHp` has no `tryfaintmon`, so a user wrapped to
/// no HP is settled by the deferred faint handling.
#[test]
fn a_restore_that_wraps_the_user_to_zero_loses_the_battle() {
    let dex = Dex::new();
    let player = over_maximum(healer(&dex, vec![RECOVER]), 65_536 - 52);
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert!(events.contains(&regained(true, RECOVER, 0)), "{events:?}");
    assert_eq!(battle.player().current_hp(), 0);
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerLost));
    rng.assert_exhausted();
}
