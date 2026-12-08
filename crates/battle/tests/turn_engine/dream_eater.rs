//! Dream Eater (`BattleScript_EffectDreamEater`,
//! `pokeemerald/data/battle_scripts_1.s:425-462`) through real turns: an
//! execution-time sleep guard before accuracy, then the drain pipeline's
//! accuracy, critical and variance draws with no Liquid Ooze branch.
//!
//! Every script opens with three draws that belong to the battle, not the
//! move: the battle-start draw, the turn-number refresh and the AI's move
//! selection. "Zero move draws" therefore means a script of exactly those
//! three. Splash, the opposing action, draws nothing.

use crate::common::{max_iv_mon, max_iv_mon_with_personality, SequenceRng};
use assets::MoveId;
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1};

const DREAM_EATER: MoveId = MoveId::DREAM_EATER;
const SPLASH: MoveId = MoveId::SPLASH;

const BULBASAUR: u16 = 1;
const RATTATA: u16 = 19;
const TENTACOOL: u16 = 72;
const POOCHYENA: u16 = 286;
/// An odd personality fields Tentacool's slot-1 Liquid Ooze.
const LIQUID_OOZE_PERSONALITY: u32 = 1;

const OPENING_DRAWS: [u16; 3] = [0, 0, 0];
/// Accuracy passes, no critical, best variance roll.
const LANDED_DRAWS: [u16; 3] = [0, 1, 0];
const MISS_DRAW: u16 = 40;

const ATTACKER_LEVEL: u8 = 50;
const TARGET_LEVEL: u8 = 2;
const STARTING_PP: u8 = 15;

fn script(move_draws: &[u16]) -> Vec<u16> {
    [&OPENING_DRAWS[..], move_draws].concat()
}

fn attacker_mon(dex: &Dex, level: u8, missing_hp: u32) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, BULBASAUR, level, vec![DREAM_EATER]);
    mon.apply_damage(missing_hp);
    mon
}

fn target_mon(dex: &Dex, status: Status1, hp: Option<u32>) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, TARGET_LEVEL, vec![SPLASH]);
    if let Some(hp) = hp {
        mon.apply_damage(mon.stats().max_hp - hp);
    }
    mon.set_status1(status);
    mon
}

/// Plays one turn with `attacker` on the requested side and returns the
/// battle, its events and the spent RNG.
fn play(
    dex: Dex,
    attacker_is_player: bool,
    attacker: BattlePokemon,
    target: BattlePokemon,
    rng_script: &[u16],
) -> (Battle, Vec<BattleEvent>, SequenceRng) {
    let (player, enemy) = if attacker_is_player {
        (attacker, target)
    } else {
        (target, attacker)
    };
    let mut rng = SequenceRng::new(rng_script.iter().copied());
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    (battle, events, rng)
}

fn attacker_of(battle: &Battle, attacker_is_player: bool) -> &BattlePokemon {
    if attacker_is_player {
        battle.player()
    } else {
        battle.enemy()
    }
}

fn target_of(battle: &Battle, attacker_is_player: bool) -> &BattlePokemon {
    attacker_of(battle, !attacker_is_player)
}

fn is_transfer_or_hit(event: &BattleEvent) -> bool {
    matches!(
        event,
        BattleEvent::Hit { move_id, .. }
            | BattleEvent::Drained { move_id, .. }
            | BattleEvent::LiquidOoze { move_id, .. }
            | BattleEvent::Missed { move_id, .. }
            if *move_id == DREAM_EATER
    )
}

#[test]
fn a_target_that_is_not_asleep_wasnt_affected_for_pp_and_no_move_draws() {
    for attacker_is_player in [true, false] {
        for status in [
            Status1::Healthy,
            Status1::Burned,
            Status1::Asleep { turns: 0 },
        ] {
            let dex = Dex::new();
            let attacker = attacker_mon(&dex, ATTACKER_LEVEL, 10);
            let attacker_hp = attacker.current_hp();
            let target = target_mon(&dex, status, None);
            let (battle, events, rng) =
                play(dex, attacker_is_player, attacker, target, &script(&[]));
            let label = format!("{status:?} attacker_is_player={attacker_is_player}");

            assert!(
                events.contains(&BattleEvent::UsedMove {
                    by_player: attacker_is_player,
                    move_id: DREAM_EATER,
                }),
                "{label}: {events:?}"
            );
            assert!(
                events.contains(&BattleEvent::WasntAffected {
                    by_player: attacker_is_player,
                    move_id: DREAM_EATER,
                }),
                "{label}: {events:?}"
            );
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, BattleEvent::NoEffect { .. })),
                "the sleep guard is not a typing immunity: {label}: {events:?}"
            );
            assert!(
                !events.iter().any(is_transfer_or_hit),
                "{label}: {events:?}"
            );
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, BattleEvent::WokeUp { .. })),
                "{label}: a zero-turn sleep is simply awake: {events:?}"
            );
            let attacker = attacker_of(&battle, attacker_is_player);
            assert_eq!(attacker.moves()[0].pp, STARTING_PP - 1, "{label}");
            assert_eq!(attacker.current_hp(), attacker_hp, "{label}");
            assert_eq!(rng.draws(), 3, "{label}: only the battle's own draws");
            rng.assert_exhausted();
        }
    }
}

/// Requested healing is half the HP the target actually lost, floored at one:
/// 1, 3 and 9 lost heal 1, 1 and 4. The formula damage at level 50 against a
/// level-2 target far exceeds all three, so each is the HP-clamped overkill
/// (`Cmd_datahpupdate`'s `gHpDealt`, `battle_script_commands.c:1928-1932`).
#[test]
fn healing_is_half_the_hp_actually_lost_with_a_floor_of_one() {
    for attacker_is_player in [true, false] {
        for (hp_lost, healed) in [(1_u32, 1_u32), (3, 1), (9, 4)] {
            let dex = Dex::new();
            let attacker = attacker_mon(&dex, ATTACKER_LEVEL, 10);
            let attacker_hp = attacker.current_hp();
            let target = target_mon(&dex, Status1::Asleep { turns: 3 }, Some(hp_lost));
            let (battle, events, rng) = play(
                dex,
                attacker_is_player,
                attacker,
                target,
                &script(&LANDED_DRAWS),
            );
            let label = format!("lost {hp_lost} attacker_is_player={attacker_is_player}");

            assert!(
                events.contains(&BattleEvent::Hit {
                    by_player: attacker_is_player,
                    move_id: DREAM_EATER,
                    damage: hp_lost,
                    is_critical: false,
                }),
                "{label}: {events:?}"
            );
            assert!(
                events.contains(&BattleEvent::Drained {
                    by_player: attacker_is_player,
                    move_id: DREAM_EATER,
                    healed,
                }),
                "{label}: {events:?}"
            );
            let attacker = attacker_of(&battle, attacker_is_player);
            assert_eq!(attacker.current_hp(), attacker_hp + healed, "{label}");
            assert_eq!(attacker.moves()[0].pp, STARTING_PP - 1, "{label}");
            assert!(
                target_of(&battle, attacker_is_player).is_fainted(),
                "{label}"
            );
            assert_eq!(rng.draws(), 6, "{label}: no secondary-chance draw");
            rng.assert_exhausted();
        }
    }
}

#[test]
fn healing_is_capped_by_the_users_missing_hp() {
    for (missing, expected_heal) in [(2_u32, 2_u32), (0, 0)] {
        let dex = Dex::new();
        let attacker = attacker_mon(&dex, ATTACKER_LEVEL, missing);
        let max_hp = attacker.stats().max_hp;
        let target = target_mon(&dex, Status1::Asleep { turns: 3 }, Some(9));
        let (battle, events, rng) = play(dex, true, attacker, target, &script(&LANDED_DRAWS));

        assert!(
            events.contains(&BattleEvent::Drained {
                by_player: true,
                move_id: DREAM_EATER,
                healed: expected_heal,
            }),
            "missing {missing}: {events:?}"
        );
        assert_eq!(battle.player().current_hp(), max_hp);
        rng.assert_exhausted();
    }
}

#[test]
fn a_miss_against_a_sleeping_target_heals_nothing() {
    for attacker_is_player in [true, false] {
        let dex = Dex::new();
        let mut attacker = attacker_mon(&dex, ATTACKER_LEVEL, 10);
        attacker.stages_mut().accuracy = battle::StatStage::MIN;
        let attacker_hp = attacker.current_hp();
        let target = target_mon(&dex, Status1::Asleep { turns: 3 }, None);
        let target_hp = target.current_hp();
        let (battle, events, rng) = play(
            dex,
            attacker_is_player,
            attacker,
            target,
            &script(&[MISS_DRAW]),
        );

        assert!(
            events.contains(&BattleEvent::Missed {
                by_player: attacker_is_player,
                move_id: DREAM_EATER,
            }),
            "{events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, BattleEvent::Hit { .. } | BattleEvent::Drained { .. })),
            "{events:?}"
        );
        let attacker = attacker_of(&battle, attacker_is_player);
        assert_eq!(attacker.current_hp(), attacker_hp);
        assert_eq!(attacker.moves()[0].pp, STARTING_PP - 1);
        assert_eq!(
            target_of(&battle, attacker_is_player).current_hp(),
            target_hp
        );
        rng.assert_exhausted();
    }
}

/// Psychic cannot affect a Dark type. The sleeping target still passes the
/// guard and accuracy, so the critical and variance draws are spent.
#[test]
fn dark_immunity_heals_nothing() {
    for attacker_is_player in [true, false] {
        let dex = Dex::new();
        let attacker = attacker_mon(&dex, ATTACKER_LEVEL, 10);
        let attacker_hp = attacker.current_hp();
        let mut target = max_iv_mon(&dex, POOCHYENA, 5, vec![SPLASH]);
        target.set_status1(Status1::Asleep { turns: 3 });
        let target_hp = target.current_hp();
        let (battle, events, rng) = play(
            dex,
            attacker_is_player,
            attacker,
            target,
            &script(&LANDED_DRAWS),
        );

        assert!(
            events.contains(&BattleEvent::NoEffect {
                by_player: attacker_is_player,
                move_id: DREAM_EATER,
            }),
            "{events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, BattleEvent::WasntAffected { .. })),
            "Dark immunity is a typing failure, not the sleep guard: {events:?}"
        );
        assert!(!events.iter().any(is_transfer_or_hit), "{events:?}");
        let attacker = attacker_of(&battle, attacker_is_player);
        assert_eq!(attacker.current_hp(), attacker_hp);
        assert_eq!(attacker.moves()[0].pp, STARTING_PP - 1);
        assert_eq!(
            target_of(&battle, attacker_is_player).current_hp(),
            target_hp
        );
        rng.assert_exhausted();
    }
}

/// The script has no Liquid Ooze branch (`battle_scripts_1.s:448-459`): the
/// user heals from a sleeping Liquid Ooze holder. Absorb, covered by
/// `pipelines.rs`, still takes damage instead.
#[test]
fn a_sleeping_liquid_ooze_target_still_heals_the_user() {
    for attacker_is_player in [true, false] {
        let dex = Dex::new();
        let attacker = attacker_mon(&dex, ATTACKER_LEVEL, 30);
        let attacker_hp = attacker.current_hp();
        let mut target =
            max_iv_mon_with_personality(&dex, TENTACOOL, 5, vec![SPLASH], LIQUID_OOZE_PERSONALITY);
        target.set_status1(Status1::Asleep { turns: 3 });
        assert_eq!(target.ability(), battle::LIQUID_OOZE);
        assert_eq!(target.current_hp(), 20, "Tentacool's level-5 maximum HP");
        let (battle, events, rng) = play(
            dex,
            attacker_is_player,
            attacker,
            target,
            &script(&LANDED_DRAWS),
        );

        assert!(
            events.contains(&BattleEvent::Hit {
                by_player: attacker_is_player,
                move_id: DREAM_EATER,
                damage: 20,
                is_critical: false,
            }),
            "{events:?}"
        );
        assert!(
            events.contains(&BattleEvent::Drained {
                by_player: attacker_is_player,
                move_id: DREAM_EATER,
                healed: 10,
            }),
            "{events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, BattleEvent::LiquidOoze { .. })),
            "{events:?}"
        );
        assert_eq!(
            attacker_of(&battle, attacker_is_player).current_hp(),
            attacker_hp + 10
        );
        rng.assert_exhausted();
    }
}

/// A faster sleeper acts first. With one sleep action left it wakes on that
/// attempt, so Dream Eater finds an awake target and fails with no move draw.
/// With two left it only decrements and stays asleep, so Dream Eater lands.
#[test]
fn a_target_that_wakes_on_its_earlier_action_is_no_longer_a_legal_target() {
    for attacker_is_player in [true, false] {
        for (sleep_turns, wakes) in [(1_u8, true), (2, false)] {
            let dex = Dex::new();
            // The sleeper is level 50 and the Dream Eater user level 5, so
            // the sleeper's Speed is higher and it moves first.
            let attacker = max_iv_mon(&dex, BULBASAUR, 5, vec![DREAM_EATER]);
            let mut target = max_iv_mon(&dex, RATTATA, 50, vec![SPLASH]);
            target.set_status1(Status1::Asleep { turns: sleep_turns });
            assert!(target.stats().speed > attacker.stats().speed);
            let attacker_hp = attacker.current_hp();
            let moves: &[u16] = if wakes { &[] } else { &LANDED_DRAWS };
            let (battle, events, rng) =
                play(dex, attacker_is_player, attacker, target, &script(moves));
            let label = format!("sleep {sleep_turns} attacker_is_player={attacker_is_player}");

            let woke = events.contains(&BattleEvent::WokeUp {
                by_player: !attacker_is_player,
            });
            assert_eq!(woke, wakes, "{label}: {events:?}");
            let attacker = attacker_of(&battle, attacker_is_player);
            assert_eq!(attacker.moves()[0].pp, STARTING_PP - 1);
            if wakes {
                assert!(
                    events.contains(&BattleEvent::WasntAffected {
                        by_player: attacker_is_player,
                        move_id: DREAM_EATER,
                    }),
                    "{label}: {events:?}"
                );
                assert!(!events.iter().any(is_transfer_or_hit), "{label}");
                assert_eq!(attacker.current_hp(), attacker_hp, "{label}");
            } else {
                assert!(
                    events.iter().any(
                        |e| matches!(e, BattleEvent::Hit { move_id, .. } if *move_id == DREAM_EATER)
                    ),
                    "{label}: {events:?}"
                );
            }
            rng.assert_exhausted();
        }
    }
}
