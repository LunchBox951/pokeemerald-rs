//! Belly Drum through real turns: `BattleScript_EffectBellyDrum`
//! (`pokeemerald/data/battle_scripts_1.s:1776`-`:1788`) with
//! `Cmd_maxattackhalvehp` (`src/battle_script_commands.c:8785`-`:8806`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The script has no accuracy
//! check, so the only values spent are the turn's own.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, Stats, Status1};

const BELLY_DRUM: MoveId = MoveId::BELLY_DRUM;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];

const MAX_HP: u32 = 105;

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

fn stage(offset: i8) -> StatStage {
    StatStage::new(offset).unwrap()
}

/// A level 50 Rattata whose maximum HP is 105 and whose Speed beats the
/// level 5 fixture, so no turn-order draw is budgeted.
fn drummer(dex: &Dex) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, 50, vec![BELLY_DRUM])
}

fn with_hp(mon: BattlePokemon, max_hp: u32, current_hp: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp,
        ..mon.stats()
    };
    mon.with_cached_stats(stats, current_hp)
}

fn slow(dex: &Dex) -> BattlePokemon {
    max_iv_mon(dex, ZIGZAGOON, 5, vec![SPLASH])
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    Battle::new(Dex::new(), player, enemy, false, rng).unwrap()
}

fn battle_with(drummer: BattlePokemon, by_player: bool, rng: &mut SequenceRng) -> Battle {
    let slow = slow(&Dex::new());
    if by_player {
        start(drummer, slow, rng)
    } else {
        start(slow, drummer, rng)
    }
}

fn user_of(battle: &Battle, by_player: bool) -> &BattlePokemon {
    if by_player {
        battle.player()
    } else {
        battle.enemy()
    }
}

fn used(by_player: bool) -> BattleEvent {
    BattleEvent::UsedMove {
        by_player,
        move_id: BELLY_DRUM,
    }
}

fn paid(by_player: bool, hp_lost: u32) -> BattleEvent {
    BattleEvent::CutHpMaxedAttack {
        by_player,
        move_id: BELLY_DRUM,
        hp_lost,
    }
}

fn failed(by_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player,
        move_id: BELLY_DRUM,
    }
}

fn play(battle: &mut Battle, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(0), rng).unwrap()
}

#[test]
fn the_fixture_has_the_odd_maximum_hp_and_the_speed_lead_the_scripts_assume() {
    let dex = Dex::new();

    assert_eq!(drummer(&dex).stats().max_hp, MAX_HP);
    assert!(drummer(&dex).stats().speed > slow(&dex).stats().speed);
}

#[test]
fn hp_one_above_the_cost_pays_it_and_hp_at_the_cost_fails_for_even_and_odd_maxima() {
    for by_player in [true, false] {
        for (max_hp, cost) in [(100_u32, 50_u32), (101, 50), (MAX_HP, 52), (3, 1), (2, 1)] {
            let dex = Dex::new();
            let pp = drummer(&dex).moves()[0].pp;

            let mut rng = rng_for(&[&C, &W]);
            let above = with_hp(drummer(&dex), max_hp, cost + 1);
            let mut battle = battle_with(above, by_player, &mut rng);
            let events = play(&mut battle, &mut rng);
            let user = user_of(&battle, by_player);
            assert!(
                events.contains(&paid(by_player, cost)),
                "max {max_hp}: {events:?}"
            );
            assert!(!events.contains(&failed(by_player)), "{events:?}");
            assert_eq!(user.current_hp(), 1, "max {max_hp}");
            assert_eq!(user.stages().attack, StatStage::MAX, "max {max_hp}");
            assert_eq!(user.moves()[0].pp, pp - 1, "max {max_hp}");
            rng.assert_exhausted();

            let mut rng = rng_for(&[&C, &W]);
            let at_cost = with_hp(drummer(&dex), max_hp, cost);
            let mut battle = battle_with(at_cost, by_player, &mut rng);
            let events = play(&mut battle, &mut rng);
            let user = user_of(&battle, by_player);
            assert!(
                events.contains(&failed(by_player)),
                "max {max_hp}: {events:?}"
            );
            assert!(!events.contains(&paid(by_player, cost)), "{events:?}");
            assert_eq!(user.current_hp(), cost, "max {max_hp}");
            assert_eq!(user.stages().attack, StatStage::NEUTRAL, "max {max_hp}");
            assert_eq!(user.moves()[0].pp, pp - 1, "max {max_hp}");
            rng.assert_exhausted();
        }
    }
}

#[test]
fn a_one_hp_maximum_pays_one_and_fails_at_one_hp() {
    for by_player in [true, false] {
        let dex = Dex::new();
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = battle_with(with_hp(drummer(&dex), 1, 1), by_player, &mut rng);

        let events = play(&mut battle, &mut rng);

        assert!(events.contains(&failed(by_player)), "{events:?}");
        assert_eq!(user_of(&battle, by_player).current_hp(), 1);
        rng.assert_exhausted();
    }
}

#[test]
fn an_attempt_announces_the_move_and_emits_exactly_one_outcome() {
    for by_player in [true, false] {
        let dex = Dex::new();
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = battle_with(drummer(&dex), by_player, &mut rng);

        let events = play(&mut battle, &mut rng);

        let outcomes = events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    BattleEvent::CutHpMaxedAttack { .. } | BattleEvent::ButItFailed { .. }
                )
            })
            .count();
        assert!(events.contains(&used(by_player)), "{events:?}");
        assert!(events.contains(&paid(by_player, 52)), "{events:?}");
        assert_eq!(outcomes, 1, "{events:?}");
        assert_eq!(user_of(&battle, by_player).current_hp(), MAX_HP - 52);
    }
}

#[test]
fn maximum_attack_fails_and_costs_no_hp_but_still_spends_pp() {
    for by_player in [true, false] {
        let dex = Dex::new();
        let mut mon = drummer(&dex);
        mon.stages_mut().attack = StatStage::MAX;
        let pp = mon.moves()[0].pp;
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = battle_with(mon, by_player, &mut rng);

        let events = play(&mut battle, &mut rng);

        assert!(events.contains(&used(by_player)), "{events:?}");
        assert!(events.contains(&failed(by_player)), "{events:?}");
        let user = user_of(&battle, by_player);
        assert_eq!(user.current_hp(), MAX_HP);
        assert_eq!(user.stages().attack, StatStage::MAX);
        assert_eq!(user.moves()[0].pp, pp - 1);
        rng.assert_exhausted();
    }
}

#[test]
fn success_sets_attack_to_the_maximum_and_keeps_everything_else() {
    for start_stage in [-6, -2, 0, 5] {
        for by_player in [true, false] {
            let dex = Dex::new();
            let mut mon = drummer(&dex);
            mon.stages_mut().attack = stage(start_stage);
            mon.stages_mut().defense = stage(-3);
            mon.stages_mut().evasion = stage(2);
            mon.set_status1(Status1::Burned);
            let mut expected = mon.stages();
            expected.attack = StatStage::MAX;
            let mut rng = rng_for(&[&C, &W]);
            let mut battle = battle_with(mon, by_player, &mut rng);
            let other = if by_player {
                battle.enemy().clone()
            } else {
                battle.player().clone()
            };

            play(&mut battle, &mut rng);

            let user = user_of(&battle, by_player);
            assert_eq!(user.stages(), expected, "from {start_stage}");
            assert_eq!(user.status1(), Status1::Burned);
            let target = user_of(&battle, !by_player);
            assert_eq!(target.stages(), other.stages());
            assert_eq!(target.current_hp(), other.current_hp());
            assert_eq!(target.moves()[0].pp, other.moves()[0].pp - 1, "Splash");
            rng.assert_exhausted();
        }
    }
}

#[test]
fn a_pressure_holder_does_not_double_the_self_targeted_pp_cost() {
    let dex = Dex::new();
    let player = drummer(&dex);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, max_iv_mon(&dex, ZAPDOS, 5, vec![SPLASH]), &mut rng);

    play(&mut battle, &mut rng);

    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}
