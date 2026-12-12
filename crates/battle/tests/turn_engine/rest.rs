//! Rest through real turns: `BattleScript_EffectRest`
//! (`pokeemerald/data/battle_scripts_1.s:735`-`:760`) with `Cmd_trysetrest`
//! (`src/battle_script_commands.c:6762`-`:6782`) and the sleep-prevention
//! slice of `Cmd_jumpifcantmakeasleep` (`:6823`-`:6847`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. Rest spends only each turn's own
//! draws: the turn seed and the wild enemy's one-slot move choice.

use crate::common::{max_iv_mon, max_iv_mon_with_personality, script, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1};

const REST: MoveId = MoveId::REST;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;
const HOOTHOOT: u16 = SpeciesId::HOOTHOOT.0;
const VIGOROTH: u16 = SpeciesId::VIGOROTH.0;
const NATU: u16 = SpeciesId::NATU.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];

/// The Natu personality that selects its second ability, Early Bird, while
/// keeping the neutral Hardy nature (`25 % 25 == 0`).
const SECONDARY_SLOT: u32 = 25;

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

/// A level 50 Rattata: maximum HP 105 and faster than every `slow` fixture.
fn rester(dex: &Dex) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, 50, vec![REST, SPLASH])
}

fn slow(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, 5, vec![SPLASH])
}

fn at_hp(mut mon: BattlePokemon, current_hp: u32) -> BattlePokemon {
    mon.apply_damage(mon.current_hp() - current_hp);
    mon
}

fn with_status(mut mon: BattlePokemon, status: Status1) -> BattlePokemon {
    mon.set_status1(status);
    mon
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    assert!(
        player.stats().speed != enemy.stats().speed,
        "equal Speed would add tie draws this script does not budget"
    );
    Battle::new(Dex::new(), player, enemy, false, rng).unwrap()
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn fell_asleep(by_player: bool, replaced_status: bool) -> BattleEvent {
    BattleEvent::FellAsleepFromRest {
        by_player,
        move_id: REST,
        replaced_status,
    }
}

fn regained(by_player: bool, healed: u32) -> BattleEvent {
    BattleEvent::RegainedHealth {
        by_player,
        move_id: REST,
        healed,
    }
}

fn already_full(by_player: bool) -> BattleEvent {
    BattleEvent::HpAlreadyFull {
        by_player,
        move_id: REST,
    }
}

fn fast_asleep() -> BattleEvent {
    BattleEvent::FastAsleep {
        by_player: true,
        move_id: SPLASH,
    }
}

fn turn(battle: &mut Battle, slot: usize, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(slot), rng).unwrap()
}

#[test]
fn the_fixture_has_the_maximum_hp_the_scripts_below_assume() {
    let dex = Dex::new();

    assert_eq!(rester(&dex).stats().max_hp, 105);
}

#[test]
fn an_injured_user_sleeps_for_three_actions_and_fills_to_maximum_hp() {
    for (status, replaced) in [
        (Status1::Healthy, false),
        (Status1::Poisoned, true),
        (Status1::BadPoisoned { counter: 3 }, true),
        (Status1::Burned, true),
    ] {
        let dex = Dex::new();
        let player = with_status(at_hp(rester(&dex), 10), status);
        let pp = player.moves()[0].pp;
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);
        let enemy_before = battle.enemy().current_hp();

        let events = turn(&mut battle, 0, &mut rng);

        assert_eq!(
            events[..3],
            [
                used(true, REST),
                fell_asleep(true, replaced),
                regained(true, 95)
            ],
            "{status:?}"
        );
        assert_eq!(battle.player().current_hp(), 105, "{status:?}");
        assert_eq!(battle.player().status1(), Status1::Asleep { turns: 3 });
        assert_eq!(battle.player().moves()[0].pp, pp - 1);
        assert_eq!(battle.enemy().current_hp(), enemy_before);
        rng.assert_exhausted();
    }
}

#[test]
fn the_enemy_rests_through_the_same_pipeline() {
    let dex = Dex::new();
    let enemy = at_hp(max_iv_mon(&dex, RATTATA, 50, vec![REST]), 40);
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(slow(&dex, ZIGZAGOON), enemy, &mut rng);

    let events = turn(&mut battle, 0, &mut rng);

    assert!(
        events.contains(&fell_asleep(false, false)) && events.contains(&regained(false, 65)),
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Asleep { turns: 3 });
    rng.assert_exhausted();
}

#[test]
fn full_hp_fails_even_when_the_user_carries_a_replaceable_status() {
    for status in [
        Status1::Healthy,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 3 },
        Status1::Burned,
    ] {
        let dex = Dex::new();
        let player = with_status(rester(&dex), status);
        let pp = player.moves()[0].pp;
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

        let events = turn(&mut battle, 0, &mut rng);

        assert_eq!(events[..2], [used(true, REST), already_full(true)]);
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, BattleEvent::FellAsleepFromRest { .. })),
            "{events:?}"
        );
        assert_eq!(battle.player().moves()[0].pp, pp - 1, "{status:?}");
        assert!(!battle.player().status1().is_asleep(), "{status:?}");
        assert_eq!(
            std::mem::discriminant(&battle.player().status1()),
            std::mem::discriminant(&status),
            "the failed move left the status family alone"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn insomnia_and_vital_spirit_prevent_rest_ahead_of_the_full_hp_failure() {
    for (species, ability) in [
        (HOOTHOOT, AbilityId::INSOMNIA),
        (VIGOROTH, AbilityId::VITAL_SPIRIT),
    ] {
        for injured in [false, true] {
            let dex = Dex::new();
            let mut player = max_iv_mon_with_personality(&dex, species, 30, vec![REST, SPLASH], 0);
            assert_eq!(player.ability(), ability);
            if injured {
                player = at_hp(player, 5);
            }
            let pp = player.moves()[0].pp;
            let hp = player.current_hp();
            let mut rng = rng_for(&[&C, &W]);
            let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

            let events = turn(&mut battle, 0, &mut rng);

            assert_eq!(
                events[..2],
                [
                    used(true, REST),
                    BattleEvent::RestStayedAwake {
                        by_player: true,
                        move_id: REST,
                        ability
                    }
                ],
                "{ability:?} injured={injured}"
            );
            assert_eq!(battle.player().moves()[0].pp, pp - 1);
            assert_eq!(battle.player().current_hp(), hp);
            assert_eq!(battle.player().status1(), Status1::Healthy);
            rng.assert_exhausted();
        }
    }
}

#[test]
fn an_opposing_sleep_preventing_ability_does_not_block_the_users_rest() {
    let dex = Dex::new();
    let player = at_hp(rester(&dex), 10);
    let enemy = max_iv_mon_with_personality(&dex, HOOTHOOT, 5, vec![SPLASH], 0);
    assert_eq!(enemy.ability(), AbilityId::INSOMNIA);
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, enemy, &mut rng);

    let events = turn(&mut battle, 0, &mut rng);

    assert!(events.contains(&fell_asleep(true, false)), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Asleep { turns: 3 });
    rng.assert_exhausted();
}

#[test]
fn synchronize_neither_reflects_nor_blocks_rest() {
    let dex = Dex::new();
    for user_holds_it in [true, false] {
        let natu = |hp| {
            let mut natu = max_iv_mon_with_personality(&dex, NATU, 5, vec![REST, SPLASH], 0);
            assert_eq!(natu.ability(), AbilityId::SYNCHRONIZE);
            natu = with_status(natu, Status1::Poisoned);
            at_hp(natu, hp)
        };
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = if user_holds_it {
            start(natu(5), slow(&dex, ZIGZAGOON), &mut rng)
        } else {
            let enemy = max_iv_mon_with_personality(&dex, NATU, 5, vec![SPLASH], 0);
            start(at_hp(rester(&dex), 10), enemy, &mut rng)
        };

        let events = turn(&mut battle, 0, &mut rng);

        assert!(
            events.iter().any(|event| matches!(
                event,
                BattleEvent::FellAsleepFromRest {
                    by_player: true,
                    ..
                }
            )),
            "{events:?}"
        );
        assert_eq!(battle.player().status1(), Status1::Asleep { turns: 3 });
        assert!(battle.enemy().status1().is_healthy(), "{events:?}");
        assert!(
            !events.iter().any(|event| matches!(
                event,
                BattleEvent::ParalyzedBySynchronize { .. }
                    | BattleEvent::PoisonedBySynchronize { .. }
            )),
            "{events:?}"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn a_sleeping_user_selecting_rest_is_stopped_by_the_canceller_before_pp() {
    let dex = Dex::new();
    let player = with_status(at_hp(rester(&dex), 10), Status1::Asleep { turns: 2 });
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);

    let events = turn(&mut battle, 0, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::FastAsleep {
            by_player: true,
            move_id: REST
        }
    );
    assert_eq!(battle.player().status1(), Status1::Asleep { turns: 1 });
    assert_eq!(battle.player().current_hp(), 10);
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}

#[test]
fn an_ordinary_sleeper_wakes_on_the_third_action_after_rest() {
    let dex = Dex::new();
    let player = at_hp(rester(&dex), 10);
    let splash_pp = player.moves()[1].pp;
    let mut rng = rng_for(&[&C, &W, &W, &W, &W]);
    let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);
    turn(&mut battle, 0, &mut rng);
    assert_eq!(battle.player().status1(), Status1::Asleep { turns: 3 });

    for left in [2, 1] {
        let events = turn(&mut battle, 1, &mut rng);
        assert_eq!(events[0], fast_asleep());
        assert_eq!(battle.player().status1(), Status1::Asleep { turns: left });
        assert_eq!(battle.player().moves()[1].pp, splash_pp);
    }
    let events = turn(&mut battle, 1, &mut rng);

    assert_eq!(
        events[..2],
        [BattleEvent::WokeUp { by_player: true }, used(true, SPLASH)]
    );
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[1].pp, splash_pp - 1);
    rng.assert_exhausted();
}

#[test]
fn an_early_bird_sleeper_wakes_on_the_second_action_after_rest() {
    let dex = Dex::new();
    let player = at_hp(
        max_iv_mon_with_personality(&dex, NATU, 50, vec![REST, SPLASH], SECONDARY_SLOT),
        1,
    );
    assert_eq!(player.ability(), AbilityId::EARLY_BIRD);
    let splash_pp = player.moves()[1].pp;
    let mut rng = rng_for(&[&C, &W, &W, &W]);
    let mut battle = start(player, slow(&dex, ZIGZAGOON), &mut rng);
    turn(&mut battle, 0, &mut rng);
    assert_eq!(battle.player().status1(), Status1::Asleep { turns: 3 });

    let events = turn(&mut battle, 1, &mut rng);
    assert_eq!(events[0], fast_asleep());
    assert_eq!(battle.player().status1(), Status1::Asleep { turns: 1 });
    let events = turn(&mut battle, 1, &mut rng);

    assert_eq!(
        events[..2],
        [BattleEvent::WokeUp { by_player: true }, used(true, SPLASH)]
    );
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[1].pp, splash_pp - 1);
    rng.assert_exhausted();
}

#[test]
fn an_opposing_pressure_holder_does_not_raise_the_cost_of_success_or_failure() {
    for hp in [10, 105] {
        let dex = Dex::new();
        let player = at_hp(rester(&dex), hp);
        let pp = player.moves()[0].pp;
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, slow(&dex, ZAPDOS), &mut rng);

        turn(&mut battle, 0, &mut rng);

        assert_eq!(battle.player().moves()[0].pp, pp - 1, "from {hp} HP");
        rng.assert_exhausted();
    }
}
