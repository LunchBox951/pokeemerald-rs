//! Refresh through real turns: `BattleScript_EffectRefresh`
//! (`pokeemerald/data/battle_scripts_1.s:2520`-`:2530`) with
//! `Cmd_cureifburnedparalyzedorpoisoned` (`src/battle_script_commands.c:9119`-
//! `:9133`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The cure and its failure draw
//! nothing, so the only values spent are the turn's own and the shared
//! cancellers'.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1};

const REFRESH: MoveId = MoveId::REFRESH;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];
/// A `Random() % 4` or `% 2` value that lets the canceller through.
const PASS: u16 = 1;
/// A value that makes paralysis, confusion's coin or the freeze thaw fire.
const FIRE: u16 = 0;

const MAX_HP: u32 = 105;

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

/// A level 50 Rattata whose maximum HP is 105 and whose Speed beats the
/// level 5 enemy even while paralysed, so no turn-order draw is budgeted.
fn user(dex: &Dex, status: Status1) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, 50, vec![REFRESH]);
    mon.set_status1(status);
    mon
}

fn slow(dex: &Dex) -> BattlePokemon {
    max_iv_mon(dex, ZIGZAGOON, 5, vec![SPLASH])
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    Battle::new(Dex::new(), player, enemy, false, None, rng).unwrap()
}

fn used() -> BattleEvent {
    BattleEvent::UsedMove {
        by_player: true,
        move_id: REFRESH,
    }
}

fn cured(by_player: bool) -> BattleEvent {
    BattleEvent::StatusNormal {
        by_player,
        move_id: REFRESH,
    }
}

fn failed(by_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player,
        move_id: REFRESH,
    }
}

fn play(battle: &mut Battle, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(0), rng).unwrap()
}

#[test]
fn the_fixture_outspeeds_the_enemy_even_when_paralysed() {
    let dex = Dex::new();
    let mut rng = rng_for(&[&C]);
    let battle = start(user(&dex, Status1::Paralysed), slow(&dex), &mut rng);

    assert_eq!(battle.player().stats().max_hp, MAX_HP);
    assert!(battle.player().stats().speed / 4 > battle.enemy().stats().speed);
}

#[test]
fn each_curable_status_is_cleared_and_the_cure_spends_pp_and_no_draw() {
    for status in [
        Status1::Burned,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 0 },
        Status1::BadPoisoned { counter: 5 },
        Status1::BadPoisoned { counter: 15 },
    ] {
        let dex = Dex::new();
        let player = user(&dex, status);
        let pp = player.moves()[0].pp;
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex), &mut rng);

        let events = play(&mut battle, &mut rng);

        assert_eq!(events[..2], [used(), cured(true)], "{status:?}");
        assert_eq!(battle.player().status1(), Status1::Healthy, "{status:?}");
        assert_eq!(battle.player().moves()[0].pp, pp - 1, "{status:?}");
        assert_eq!(
            battle.player().current_hp(),
            MAX_HP,
            "{status:?}: no residual"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn a_paralysed_user_that_gets_past_the_canceller_is_cured() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Paralysed);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W, &[PASS]]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[..2], [used(), cured(true)]);
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn a_fully_paralysed_user_is_not_rescued_by_the_move_it_chose() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Paralysed);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W, &[FIRE]]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::FullyParalyzed {
            by_player: true,
            move_id: REFRESH
        }
    );
    assert!(!events.contains(&used()), "{events:?}");
    assert!(!events.contains(&cured(true)), "{events:?}");
    assert!(!events.contains(&failed(true)), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Paralysed);
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}

#[test]
fn a_healthy_user_fails_after_spending_pp_and_stays_healthy() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Healthy);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[..2], [used(), failed(true)]);
    assert!(!events.contains(&cured(true)), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn a_sleeper_loses_the_action_to_the_canceller_and_keeps_sleeping() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Asleep { turns: 3 });
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::FastAsleep {
            by_player: true,
            move_id: REFRESH
        }
    );
    assert!(!events.contains(&used()), "{events:?}");
    assert!(!events.contains(&cured(true)), "{events:?}");
    assert!(!events.contains(&failed(true)), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Asleep { turns: 2 });
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}

#[test]
fn a_user_that_wakes_this_action_has_nothing_left_to_cure() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Asleep { turns: 1 });
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[..3],
        [
            BattleEvent::WokeUp { by_player: true },
            used(),
            failed(true)
        ]
    );
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn a_frozen_user_that_stays_frozen_loses_the_action_and_stays_frozen() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Frozen);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W, &[PASS]]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::FrozenSolid {
            by_player: true,
            move_id: REFRESH
        }
    );
    assert!(!events.contains(&used()), "{events:?}");
    assert!(!events.contains(&cured(true)), "{events:?}");
    assert!(!events.contains(&failed(true)), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Frozen);
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}

#[test]
fn a_frozen_user_that_thaws_this_action_has_nothing_left_to_cure() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Frozen);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W, &[FIRE]]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[..3],
        [
            BattleEvent::Thawed { by_player: true },
            used(),
            failed(true)
        ]
    );
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn a_flinch_cancels_the_move_before_it_spends_pp_or_cures() {
    let dex = Dex::new();
    let mut player = user(&dex, Status1::Burned);
    player.volatiles_mut().flinched = true;
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::Flinched {
            by_player: true,
            move_id: REFRESH
        }
    );
    assert!(!events.contains(&cured(true)), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Burned);
    assert_eq!(battle.player().moves()[0].pp, pp);
    assert_eq!(battle.player().current_hp(), MAX_HP - MAX_HP / 8);
    rng.assert_exhausted();
}

#[test]
fn confusion_ticks_before_the_cure_and_is_left_confused() {
    let dex = Dex::new();
    let mut player = user(&dex, Status1::Poisoned);
    player.volatiles_mut().confusion_turns = 3;
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W, &[PASS]]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[..3],
        [
            BattleEvent::Confused { by_player: true },
            used(),
            cured(true)
        ]
    );
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().volatiles().confusion_turns, 2);
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn a_confusion_self_hit_ends_the_action_before_the_paralysis_draw_and_the_cure() {
    let dex = Dex::new();
    let mut player = user(&dex, Status1::Paralysed);
    player.volatiles_mut().confusion_turns = 3;
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W, &[FIRE], &[FIRE]]);
    let mut battle = start(player, slow(&dex), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[0], BattleEvent::Confused { by_player: true });
    assert!(
        matches!(events[1], BattleEvent::ConfusionSelfHit { .. }),
        "{events:?}"
    );
    assert!(!events.contains(&used()), "{events:?}");
    assert!(!events.contains(&cured(true)), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Paralysed);
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}

#[test]
fn the_enemy_cures_its_own_bad_poison_and_the_event_names_its_side() {
    let dex = Dex::new();
    let enemy = user(&dex, Status1::BadPoisoned { counter: 7 });
    let pp = enemy.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(slow(&dex), enemy, &mut rng);

    let events = play(&mut battle, &mut rng);

    assert!(events.contains(&cured(false)), "{events:?}");
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_eq!(battle.enemy().moves()[0].pp, pp - 1);
    assert_eq!(battle.enemy().current_hp(), MAX_HP);
    rng.assert_exhausted();
}

#[test]
fn the_healthy_enemy_fails_the_same_way() {
    let dex = Dex::new();
    let enemy = user(&dex, Status1::Healthy);
    let pp = enemy.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(slow(&dex), enemy, &mut rng);

    let events = play(&mut battle, &mut rng);

    assert!(events.contains(&failed(false)), "{events:?}");
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_eq!(battle.enemy().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn a_pressure_holder_does_not_double_the_self_targeted_pp_cost() {
    let dex = Dex::new();
    let player = user(&dex, Status1::Burned);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, max_iv_mon(&dex, ZAPDOS, 5, vec![SPLASH]), &mut rng);

    play(&mut battle, &mut rng);

    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}
