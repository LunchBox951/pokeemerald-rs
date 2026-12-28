//! Fake Out (`EFFECT_FAKE_OUT`, `BattleScript_EffectFakeOut`,
//! `data/battle_scripts_1.s:2048`-`:2052`) through complete turns on exact
//! RNG scripts. The script gates on `Cmd_jumpifnotfirstturn` (a nonzero
//! `isFirstTurn`, `src/battle_script_commands.c:6786`-`:6794`) after PP is
//! spent, then runs the ordinary hit with a certain flinch: the certain effect
//! skips the chance draw (`Cmd_seteffectwithchance`, `:2917`-`:2930`), while a
//! landed immunity keeps the discarded one.
//!
//! The user is a level-20 Rattata and the target a level-20 species that holds
//! only Splash, which draws nothing. Fake Out's priority of +1 puts the user
//! first whichever side it is on, so the target's action is always pending.

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::stat_stage::StatStage;
use battle::{Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, Status1};

const FAKE_OUT: MoveId = MoveId::FAKE_OUT;
const SPLASH: MoveId = MoveId::SPLASH;
const QUICK_ATTACK: MoveId = MoveId::QUICK_ATTACK;

const RATTATA: u16 = 19;
const SQUIRTLE: u16 = 7;
const ZIGZAGOON: u16 = 288;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Inner Focus in its only ability slot.
const ZUBAT: u16 = 41;
/// Ghost-type: immune to Normal moves.
const GASTLY: u16 = 92;
/// Pressure in its only ability slot.
const ABSOL: u16 = 376;
const LEVEL: u8 = 20;

const CONSTRUCTION_TURN_NUMBER: u16 = 0;
const TURN_START: u16 = 0;
const ENEMY_SELECTION: u16 = 0;
const ACCURACY_HITS: u16 = 0;
const NO_CRIT: u16 = 1;
const DAMAGE_ROLL: u16 = 0;
const DISCARDED_CHANCE: u16 = 99;
/// Accuracy 100 at a -1 stage is a threshold of 75; `75 % 100 + 1` misses.
const MINUS_ONE_STAGE_MISS: u16 = 75;

/// Battle construction, turn start and the enemy's move selection.
const SETUP: [u16; 3] = [CONSTRUCTION_TURN_NUMBER, TURN_START, ENEMY_SELECTION];
/// Every turn after the first: turn start and the enemy's move selection.
const NEXT_TURN: [u16; 2] = [TURN_START, ENEMY_SELECTION];
/// A landed Fake Out: accuracy, critical, variance. No chance draw.
const LANDS: [u16; 3] = [ACCURACY_HITS, NO_CRIT, DAMAGE_ROLL];

fn script(groups: &[&[u16]]) -> Vec<u16> {
    groups.concat()
}

fn fake_out_user(dex: &Dex) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, LEVEL, vec![FAKE_OUT])
}

fn target(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, LEVEL, vec![SPLASH])
}

fn start(
    user_is_player: bool,
    user: BattlePokemon,
    target: BattlePokemon,
    draws: &[u16],
) -> (Battle, SequenceRng) {
    let (player, enemy) = if user_is_player {
        (user, target)
    } else {
        (target, user)
    };
    let mut rng = SequenceRng::new(draws.iter().copied());
    let battle = Battle::new(Dex::new(), player, enemy, false, None, &mut rng).unwrap();
    (battle, rng)
}

fn user_of(battle: &Battle, user_is_player: bool) -> &BattlePokemon {
    if user_is_player {
        battle.player()
    } else {
        battle.enemy()
    }
}

fn target_of(battle: &Battle, user_is_player: bool) -> &BattlePokemon {
    user_of(battle, !user_is_player)
}

fn turn(battle: &mut Battle, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(0), rng).unwrap()
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn hit(by_player: bool, damage: u32, is_critical: bool) -> BattleEvent {
    BattleEvent::Hit {
        by_player,
        move_id: FAKE_OUT,
        damage,
        is_critical,
    }
}

fn failed(by_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player,
        move_id: FAKE_OUT,
    }
}

fn flinched(by_player: bool) -> BattleEvent {
    BattleEvent::Flinched {
        by_player,
        move_id: SPLASH,
    }
}

fn splash_events(by_player: bool) -> [BattleEvent; 2] {
    [
        used(by_player, SPLASH),
        BattleEvent::NothingHappened {
            by_player,
            move_id: SPLASH,
        },
    ]
}

fn no_flinch_or_protection(events: &[BattleEvent]) -> bool {
    !events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::Flinched { .. } | BattleEvent::InnerFocusProtected { .. }
        )
    })
}

#[test]
fn an_initial_lead_hits_and_flinches_a_pending_target_on_either_side() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let (mut battle, mut rng) = start(
            user_is_player,
            fake_out_user(&dex),
            target(&dex, SQUIRTLE),
            &script(&[&SETUP, &LANDS]),
        );
        let target_max_hp = target_of(&battle, user_is_player).stats().max_hp;
        let user_max_hp = user_of(&battle, user_is_player).stats().max_hp;
        assert_eq!(target_max_hp, 53);

        let events = turn(&mut battle, &mut rng);

        // The three setup draws and the hit's accuracy, critical and variance
        // draws: a certain effect spends no chance draw, and the flinched
        // target's Splash never draws.
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 6);
        assert_eq!(
            events,
            [
                used(user_is_player, FAKE_OUT),
                hit(user_is_player, 13, false),
                flinched(!user_is_player),
            ]
        );
        let user = user_of(&battle, user_is_player);
        let flinched_target = target_of(&battle, user_is_player);
        assert_eq!(flinched_target.current_hp(), target_max_hp - 13);
        assert_eq!(user.current_hp(), user_max_hp);
        assert_eq!(user.moves()[0].pp, 9);
        assert_eq!(
            flinched_target.moves()[0].pp,
            40,
            "a flinched action spends no PP"
        );
        assert!(
            !flinched_target.volatiles().flinched,
            "end of turn clears the flag"
        );
    }
}

#[test]
fn a_later_attempt_spends_pp_and_fails_before_any_accuracy_or_damage_draw() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let (mut battle, mut rng) = start(
            user_is_player,
            fake_out_user(&dex),
            target(&dex, SQUIRTLE),
            &script(&[&SETUP, &LANDS, &NEXT_TURN]),
        );
        turn(&mut battle, &mut rng);
        let target_hp = target_of(&battle, user_is_player).current_hp();
        assert_eq!(rng.draws(), 6);

        let events = turn(&mut battle, &mut rng);

        // Only the next turn's two setup draws: any accuracy, damage or
        // chance draw would exhaust the script.
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 8);
        assert_eq!(
            events,
            [
                used(user_is_player, FAKE_OUT),
                failed(user_is_player),
                splash_events(!user_is_player)[0],
                splash_events(!user_is_player)[1],
            ]
        );
        assert_eq!(user_of(&battle, user_is_player).moves()[0].pp, 8);
        assert_eq!(target_of(&battle, user_is_player).current_hp(), target_hp);
        assert_eq!(
            target_of(&battle, user_is_player).moves()[0].pp,
            39,
            "the target was not flinched, so Splash spent its PP"
        );
    }
}

#[test]
fn the_late_failure_runs_before_the_target_type_is_consulted() {
    let dex = Dex::new();
    let (mut battle, mut rng) = start(
        true,
        fake_out_user(&dex),
        target(&dex, GASTLY),
        &script(&[
            &SETUP,
            &[ACCURACY_HITS, NO_CRIT, DAMAGE_ROLL, DISCARDED_CHANCE],
            &NEXT_TURN,
        ]),
    );
    turn(&mut battle, &mut rng);
    let events = turn(&mut battle, &mut rng);
    rng.assert_exhausted();
    assert_eq!(events[..2], [used(true, FAKE_OUT), failed(true)]);
    assert_eq!(battle.player().moves()[0].pp, 8);
}

#[test]
fn a_switched_in_replacement_may_use_it_on_its_first_turn_and_not_after() {
    let dex = Dex::new();
    let mut lead = max_iv_mon(&dex, ZIGZAGOON, 30, vec![SPLASH]);
    lead.apply_damage(lead.current_hp() - 1);
    lead.set_status1(Status1::Poisoned);
    let reserve = fake_out_user(&dex);
    let enemy = target(&dex, SQUIRTLE);
    // Turn one: the lead's Splash and its fatal poison tick, so the reserve
    // is sent out behind the end-of-turn cleanup. Turn two: Fake Out hits.
    // Turn three: the counter has run out.
    let mut rng = SequenceRng::new(script(&[&SETUP, &NEXT_TURN, &LANDS, &NEXT_TURN]));
    let mut battle =
        Battle::new_with_player_reserves(dex, lead, vec![reserve], enemy, false, None, &mut rng)
            .unwrap();

    let first = turn(&mut battle, &mut rng);
    assert!(
        first.contains(&BattleEvent::PlayerSentOut {
            species: SpeciesId(RATTATA),
            reserves_remaining: 0,
        }),
        "{first:?}"
    );
    assert_eq!(rng.draws(), 3);
    assert_eq!(battle.player().moves()[0].pp, 10);

    let second = turn(&mut battle, &mut rng);
    assert_eq!(
        second,
        [used(true, FAKE_OUT), hit(true, 13, false), flinched(false)]
    );
    assert_eq!(battle.player().moves()[0].pp, 9);
    assert_eq!(battle.enemy().current_hp(), 40);
    assert_eq!(rng.draws(), 8);

    let third = turn(&mut battle, &mut rng);
    rng.assert_exhausted();
    assert_eq!(third[..2], [used(true, FAKE_OUT), failed(true)]);
    assert_eq!(battle.player().moves()[0].pp, 8);
    assert_eq!(battle.enemy().current_hp(), 40);
}

#[test]
fn a_miss_draws_accuracy_only_and_flinches_nobody() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let mut user = fake_out_user(&dex);
        user.stages_mut().accuracy = StatStage::new(-1).unwrap();
        let (mut battle, mut rng) = start(
            user_is_player,
            user,
            target(&dex, SQUIRTLE),
            &script(&[&SETUP, &[MINUS_ONE_STAGE_MISS]]),
        );

        let events = turn(&mut battle, &mut rng);

        rng.assert_exhausted();
        assert_eq!(
            events,
            [
                used(user_is_player, FAKE_OUT),
                BattleEvent::Missed {
                    by_player: user_is_player,
                    move_id: FAKE_OUT,
                },
                splash_events(!user_is_player)[0],
                splash_events(!user_is_player)[1],
            ]
        );
        assert_eq!(target_of(&battle, user_is_player).current_hp(), 53);
        assert_eq!(user_of(&battle, user_is_player).moves()[0].pp, 9);
        assert_eq!(target_of(&battle, user_is_player).moves()[0].pp, 39);
    }
}

#[test]
fn a_landed_immunity_keeps_its_discarded_chance_draw_and_flinches_nobody() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let (mut battle, mut rng) = start(
            user_is_player,
            fake_out_user(&dex),
            target(&dex, GASTLY),
            &script(&[
                &SETUP,
                &[ACCURACY_HITS, NO_CRIT, DAMAGE_ROLL, DISCARDED_CHANCE],
            ]),
        );
        let target_hp = target_of(&battle, user_is_player).current_hp();

        let events = turn(&mut battle, &mut rng);

        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7);
        assert_eq!(
            events,
            [
                used(user_is_player, FAKE_OUT),
                BattleEvent::NoEffect {
                    by_player: user_is_player,
                    move_id: FAKE_OUT,
                },
                splash_events(!user_is_player)[0],
                splash_events(!user_is_player)[1],
            ]
        );
        assert_eq!(target_of(&battle, user_is_player).current_hp(), target_hp);
        assert_eq!(user_of(&battle, user_is_player).moves()[0].pp, 9);
        assert_eq!(target_of(&battle, user_is_player).moves()[0].pp, 39);
    }
}

#[test]
fn a_missed_ghost_target_is_a_no_effect_verdict_after_one_accuracy_draw() {
    let dex = Dex::new();
    let mut user = fake_out_user(&dex);
    user.stages_mut().accuracy = StatStage::new(-1).unwrap();
    let (mut battle, mut rng) = start(
        true,
        user,
        target(&dex, GASTLY),
        &script(&[&SETUP, &[MINUS_ONE_STAGE_MISS]]),
    );

    let events = turn(&mut battle, &mut rng);

    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::NoEffect {
            by_player: true,
            move_id: FAKE_OUT,
        }),
        "{events:?}"
    );
    assert!(no_flinch_or_protection(&events), "{events:?}");
}

#[test]
fn shield_dust_blocks_the_flinch_silently_and_still_skips_the_chance_draw() {
    let dex = Dex::new();
    let wurmple = target(&dex, WURMPLE);
    assert_eq!(wurmple.ability(), AbilityId::SHIELD_DUST);
    let max_hp = wurmple.stats().max_hp;
    let (mut battle, mut rng) = start(
        true,
        fake_out_user(&dex),
        wurmple,
        &script(&[&SETUP, &LANDS]),
    );

    let events = turn(&mut battle, &mut rng);

    rng.assert_exhausted();
    let [first, BattleEvent::Hit { damage, .. }, rest @ ..] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(first, &used(true, FAKE_OUT));
    assert!(*damage > 0);
    assert_eq!(rest, splash_events(false), "{events:?}");
    assert_eq!(battle.enemy().current_hp(), max_hp - damage);
    assert_eq!(battle.enemy().moves()[0].pp, 39);
    assert_eq!(battle.player().moves()[0].pp, 9);
}

#[test]
fn inner_focus_reports_the_prevention_after_the_hit_and_acts_normally() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let zubat = target(&dex, ZUBAT);
        assert_eq!(zubat.ability(), AbilityId::INNER_FOCUS);
        let max_hp = zubat.stats().max_hp;
        let (mut battle, mut rng) = start(
            user_is_player,
            fake_out_user(&dex),
            zubat,
            &script(&[&SETUP, &LANDS]),
        );

        let events = turn(&mut battle, &mut rng);

        rng.assert_exhausted();
        let [first, BattleEvent::Hit { damage, .. }, protected, rest @ ..] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(first, &used(user_is_player, FAKE_OUT));
        assert_eq!(
            protected,
            &BattleEvent::InnerFocusProtected {
                by_player: user_is_player,
                move_id: FAKE_OUT,
            }
        );
        assert_eq!(rest, splash_events(!user_is_player), "{events:?}");
        assert_eq!(
            target_of(&battle, user_is_player).current_hp(),
            max_hp - damage
        );
        assert_eq!(
            target_of(&battle, user_is_player).moves()[0].pp,
            39,
            "the unflinched target acted"
        );
    }
}

#[test]
fn a_lethal_hit_flinches_nobody_and_inner_focus_reports_nothing() {
    for species in [SQUIRTLE, ZUBAT] {
        let dex = Dex::new();
        let mut doomed = target(&dex, species);
        doomed.apply_damage(doomed.current_hp() - 1);
        let (mut battle, mut rng) = start(
            true,
            fake_out_user(&dex),
            doomed,
            &script(&[&SETUP, &LANDS]),
        );

        let events = turn(&mut battle, &mut rng);

        rng.assert_exhausted();
        assert_eq!(events[..2], [used(true, FAKE_OUT), hit(true, 1, false)]);
        assert!(
            events.iter().any(|event| matches!(
                event,
                BattleEvent::Fainted {
                    by_player: false,
                    ..
                }
            )),
            "{events:?}"
        );
        assert!(no_flinch_or_protection(&events), "{events:?}");
        assert_eq!(battle.enemy().current_hp(), 0);
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
    }
}

#[test]
fn a_target_that_already_acted_is_not_flinched() {
    let dex = Dex::new();
    // Quick Attack shares Fake Out's priority and the faster Rattata moves
    // first, so Squirtle's Fake Out finds its target's action already spent.
    let user = max_iv_mon(&dex, SQUIRTLE, LEVEL, vec![FAKE_OUT]);
    let fast = max_iv_mon(&dex, RATTATA, LEVEL, vec![QUICK_ATTACK]);
    let (mut battle, mut rng) = start(
        true,
        user,
        fast,
        &script(&[
            &SETUP,
            &[ACCURACY_HITS, NO_CRIT, DAMAGE_ROLL, DISCARDED_CHANCE],
            &LANDS,
        ]),
    );

    let events = turn(&mut battle, &mut rng);

    rng.assert_exhausted();
    assert_eq!(rng.draws(), 10);
    let [first, quick, ..] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(first, &used(false, QUICK_ATTACK), "{events:?}");
    assert!(matches!(
        quick,
        BattleEvent::Hit {
            by_player: false,
            ..
        }
    ));
    assert!(events.contains(&used(true, FAKE_OUT)));
    assert!(
        events.iter().any(|event| matches!(
            event,
            BattleEvent::Hit {
                by_player: true,
                move_id: FAKE_OUT,
                ..
            }
        )),
        "{events:?}"
    );
    assert!(no_flinch_or_protection(&events), "{events:?}");
    assert_eq!(battle.enemy().moves()[0].pp, 29);
    assert_eq!(battle.player().moves()[0].pp, 9);
}

#[test]
fn a_cancelled_first_turn_spends_no_pp_but_still_closes_the_window() {
    let dex = Dex::new();
    let mut user = fake_out_user(&dex);
    user.set_status1(Status1::Asleep { turns: 2 });
    let (mut battle, mut rng) = start(
        true,
        user,
        target(&dex, SQUIRTLE),
        &script(&[&SETUP, &NEXT_TURN, &NEXT_TURN]),
    );

    let first = turn(&mut battle, &mut rng);
    assert_eq!(
        first[0],
        BattleEvent::FastAsleep {
            by_player: true,
            move_id: FAKE_OUT,
        }
    );
    assert_eq!(battle.player().moves()[0].pp, 10);

    // The first turn is over, so waking now meets the closed window: PP is
    // spent and the move fails.
    let second = turn(&mut battle, &mut rng);
    assert_eq!(
        second[..3],
        [
            BattleEvent::WokeUp { by_player: true },
            used(true, FAKE_OUT),
            failed(true)
        ]
    );
    assert_eq!(battle.player().moves()[0].pp, 9);

    let third = turn(&mut battle, &mut rng);
    rng.assert_exhausted();
    assert_eq!(third[..2], [used(true, FAKE_OUT), failed(true)]);
    assert_eq!(battle.player().moves()[0].pp, 8);
    assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
}

#[test]
fn pressure_doubles_the_cost_of_a_landing_first_turn_hit() {
    let dex = Dex::new();
    let absol = target(&dex, ABSOL);
    assert_eq!(absol.ability(), AbilityId::PRESSURE);
    let (mut battle, mut rng) = start(true, fake_out_user(&dex), absol, &script(&[&SETUP, &LANDS]));

    let events = turn(&mut battle, &mut rng);

    rng.assert_exhausted();
    assert!(
        matches!(
            events[1],
            BattleEvent::Hit {
                move_id: FAKE_OUT,
                ..
            }
        ),
        "{events:?}"
    );
    assert_eq!(battle.player().moves()[0].pp, 8);
}

#[test]
fn pressure_doubles_the_cost_of_a_late_failed_attempt() {
    let dex = Dex::new();
    let absol = target(&dex, ABSOL);
    let user = max_iv_mon(&dex, RATTATA, LEVEL, vec![SPLASH, FAKE_OUT]);
    let (mut battle, mut rng) = start(true, user, absol, &script(&[&SETUP, &NEXT_TURN]));

    // Turn one is spent on a self-targeting Splash, which Pressure does not
    // tax; turn two's Fake Out comes after the window and is taxed.
    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert!(first.ends_with(&splash_events(true)), "{first:?}");
    assert_eq!(battle.player().moves()[0].pp, 39);

    let second = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(second[..2], [used(true, FAKE_OUT), failed(true)]);
    assert_eq!(battle.player().moves()[1].pp, 8);
}

#[test]
fn a_critical_hit_and_a_variance_roll_come_from_the_ordinary_damage_path() {
    let dex = Dex::new();
    let critical_roll = 0;
    let variance_roll = 9;
    let (mut battle, mut rng) = start(
        true,
        fake_out_user(&dex),
        target(&dex, SQUIRTLE),
        &script(&[&SETUP, &[ACCURACY_HITS, critical_roll, variance_roll]]),
    );

    let events = turn(&mut battle, &mut rng);

    rng.assert_exhausted();
    assert_eq!(
        events,
        [used(true, FAKE_OUT), hit(true, 24, true), flinched(false)]
    );
    assert_eq!(battle.enemy().current_hp(), 53 - 24);

    let (mut battle, mut rng) = start(
        true,
        fake_out_user(&dex),
        target(&dex, SQUIRTLE),
        &script(&[&SETUP, &[ACCURACY_HITS, NO_CRIT, 5]]),
    );
    let events = turn(&mut battle, &mut rng);
    rng.assert_exhausted();
    assert_eq!(
        events,
        [used(true, FAKE_OUT), hit(true, 12, false), flinched(false)]
    );
}

#[test]
fn the_first_battle_suppresses_the_critical_draw_but_not_the_flinch() {
    let dex = Dex::new();
    let user = fake_out_user(&dex);
    // Construction, turn start and the scripted opponent's selection draw
    // seven values here; the hit then draws accuracy and variance only.
    let mut rng = SequenceRng::new(script(&[&[0; 7], &[ACCURACY_HITS, 5]]));
    let mut battle = Battle::new(
        dex,
        user,
        target(&Dex::new(), SQUIRTLE),
        true,
        None,
        &mut rng,
    )
    .unwrap();

    let events = turn(&mut battle, &mut rng);

    rng.assert_exhausted();
    assert_eq!(rng.draws(), 9);
    assert_eq!(
        events,
        [used(true, FAKE_OUT), hit(true, 12, false), flinched(false)]
    );
}
