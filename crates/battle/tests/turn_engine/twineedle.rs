//! `EFFECT_TWINEEDLE` through a real turn: one accuracy draw, no hit-count
//! draw, a critical and a damage draw per strike, then one poison-chance draw
//! after the loop (`BattleScript_EffectTwineedle`, `data/battle_scripts_1.s:1075`-
//! `:1083`, joining `BattleScript_MultiHitLoop`, `:612`-`:652`).
//!
//! The literal counter is set without a draw (`Cmd_setmultihitcounter`,
//! `src/battle_script_commands.c:7139`-`:7143`). The trailing
//! `seteffectwithchance` spends `Random() % 100 < 20` once, before any guard
//! (`:2908`-`:2939`); `SetMoveEffect` then refuses a fainted target
//! (`:2261`-`:2264`) and applies the ordinary poison guards (`:2299`-`:2340`).
//!
//! Every script is exact: `SequenceRng` panics on a missing draw and each test
//! calls `assert_exhausted`, so a stray hit-count draw, a per-strike chance
//! draw, or a draw for a strike that must not run fails here.
//!
//! The Bug-type move has no type-chart immunity target (`type_chart.rs`), so
//! the no-effect case uses Wonder Guard's `Cmd_typecalc` branch
//! (`src/battle_script_commands.c:1409`-`:1418`).

use crate::common::{
    max_iv_mon, max_iv_mon_with_personality, script, SequenceRng, SECONDARY_ABILITY_PERSONALITY,
};
use assets::{AbilityId, Effectiveness, MoveId, SpeciesId};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, StatStage,
    Status1,
};

const TWINEEDLE: MoveId = MoveId::TWINEEDLE;
const SPLASH: MoveId = MoveId::SPLASH;
const TRIPLE_KICK: MoveId = MoveId::TRIPLE_KICK;

const RATTATA: u16 = 19;
const SQUIRTLE: u16 = 7;
const EKANS: u16 = 23;
const MAGNEMITE: u16 = 81;
const ZANGOOSE: u16 = 380;
const WURMPLE: u16 = 290;
const SHEDINJA: u16 = SpeciesId::SHEDINJA.0;
const UMBREON: u16 = SpeciesId::UMBREON.0;
const DUNSPARCE: u16 = 206;
const ZIGZAGOON: u16 = 288;
const MILOTIC: u16 = SpeciesId::MILOTIC.0;

/// The battle-start draw, the turn-number refresh and the enemy's move choice.
const TURN_SETUP: [u16; 3] = [0, 0, 0];
const ACCURACY_HITS: u16 = 0;
/// With the attacker's accuracy at -1 (a 75% ratio), the first missing draw.
const MISSES_AT_MINUS_ONE: u16 = 75;
/// Not critical, full damage roll.
const STRIKE_FULL: [u16; 2] = [1, 0];
/// Not critical, lowest damage roll (`100 - 15`).
const STRIKE_LOW: [u16; 2] = [1, 15];
/// Critical, lowest damage roll.
const STRIKE_CRIT_LOW: [u16; 2] = [0, 15];
/// `Random() % 100 < 20` passes on 19 and fails on 20; 119 and 120 pin the
/// modulo.
const POISON_PASSES: u16 = 19;
const POISON_FAILS: u16 = 20;

fn twineedle_user(dex: &Dex) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, 60, vec![TWINEEDLE])
}

fn target(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, 40, vec![SPLASH])
}

fn take_turn(
    player: BattlePokemon,
    enemy: BattlePokemon,
    dex: Dex,
    draws: &[u16],
) -> (Battle, Vec<BattleEvent>) {
    let mut rng = SequenceRng::new(draws.iter().copied());
    let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

const fn used() -> BattleEvent {
    BattleEvent::UsedMove {
        by_player: true,
        move_id: TWINEEDLE,
    }
}

const fn hit(damage: u32, is_critical: bool) -> BattleEvent {
    BattleEvent::Hit {
        by_player: true,
        move_id: TWINEEDLE,
        damage,
        is_critical,
    }
}

const fn multi_hit(hits: u8) -> BattleEvent {
    BattleEvent::MultiHit {
        by_player: true,
        move_id: TWINEEDLE,
        hits,
    }
}

const POISONED: BattleEvent = BattleEvent::Poisoned {
    by_player: true,
    move_id: TWINEEDLE,
};

const ENEMY_USED_SPLASH: BattleEvent = BattleEvent::UsedMove {
    by_player: false,
    move_id: SPLASH,
};

const ENEMY_SPLASH: BattleEvent = BattleEvent::NothingHappened {
    by_player: false,
    move_id: SPLASH,
};

const fn hurt_by_poison(damage: u32) -> BattleEvent {
    BattleEvent::HurtByPoison {
        by_player: false,
        damage,
    }
}

fn two_strike_script(chance_draw: u16) -> Vec<u16> {
    script(&[
        &TURN_SETUP,
        &[ACCURACY_HITS],
        &STRIKE_FULL,
        &STRIKE_LOW,
        &[chance_draw],
    ])
}

fn assert_attacker_untouched(battle: &Battle, expected_enemy_pp: u8) {
    assert_eq!(battle.player().current_hp(), battle.player().stats().max_hp);
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[0].pp, 19, "one PP for two strikes");
    assert_eq!(battle.enemy().moves()[0].pp, expected_enemy_pp);
    assert_eq!(battle.outcome(), None);
}

#[test]
fn two_strikes_on_one_accuracy_draw_and_a_failed_chance_leave_the_target_healthy() {
    let dex = Dex::new();
    assert_eq!(
        dex.move_data(TWINEEDLE).unwrap().secondary_effect_chance,
        20
    );
    let (battle, events) = take_turn(
        twineedle_user(&dex),
        target(&dex, SQUIRTLE),
        dex,
        &two_strike_script(POISON_FAILS),
    );

    assert_eq!(
        events,
        [
            used(),
            hit(18, false),
            hit(15, false),
            multi_hit(2),
            ENEMY_USED_SPLASH,
            ENEMY_SPLASH
        ]
    );
    assert_eq!(battle.enemy().current_hp(), 97 - 18 - 15);
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_attacker_untouched(&battle, 39);
}

#[test]
fn one_poison_chance_after_both_strikes_poisons_the_survivor() {
    let dex = Dex::new();
    let (battle, events) = take_turn(
        twineedle_user(&dex),
        target(&dex, SQUIRTLE),
        dex,
        &two_strike_script(POISON_PASSES),
    );

    assert_eq!(
        events,
        [
            used(),
            hit(18, false),
            hit(15, false),
            multi_hit(2),
            POISONED,
            ENEMY_USED_SPLASH,
            ENEMY_SPLASH,
            hurt_by_poison(12),
        ]
    );
    assert_eq!(battle.enemy().current_hp(), 97 - 18 - 15 - 12);
    assert_eq!(battle.enemy().status1(), Status1::Poisoned);
    assert_attacker_untouched(&battle, 39);
}

#[test]
fn the_chance_is_read_modulo_one_hundred() {
    for (draw, poisons) in [(119, true), (120, false)] {
        let dex = Dex::new();
        let (battle, events) = take_turn(
            twineedle_user(&dex),
            target(&dex, SQUIRTLE),
            dex,
            &two_strike_script(draw),
        );
        assert_eq!(events.contains(&POISONED), poisons, "{draw}: {events:?}");
        assert_eq!(
            battle.enemy().status1() == Status1::Poisoned,
            poisons,
            "{draw}"
        );
    }
}

#[test]
fn each_strike_rolls_its_own_critical_and_damage() {
    let dex = Dex::new();
    let draws = script(&[
        &TURN_SETUP,
        &[ACCURACY_HITS],
        &STRIKE_FULL,
        &STRIKE_CRIT_LOW,
        &[POISON_PASSES],
    ]);
    let (battle, events) = take_turn(twineedle_user(&dex), target(&dex, SQUIRTLE), dex, &draws);

    assert_eq!(
        events,
        [
            used(),
            hit(18, false),
            hit(30, true),
            multi_hit(2),
            POISONED,
            ENEMY_USED_SPLASH,
            ENEMY_SPLASH,
            hurt_by_poison(12),
        ]
    );
    assert_eq!(battle.enemy().current_hp(), 97 - 18 - 30 - 12);
}

#[test]
fn a_miss_spends_one_draw_one_pp_and_no_chance_draw() {
    let dex = Dex::new();
    let mut player = twineedle_user(&dex);
    player.stages_mut().accuracy = StatStage::new(-1).unwrap();
    let draws = script(&[&TURN_SETUP, &[MISSES_AT_MINUS_ONE]]);
    let (battle, events) = take_turn(player, target(&dex, SQUIRTLE), dex, &draws);

    assert_eq!(
        events,
        [
            used(),
            BattleEvent::Missed {
                by_player: true,
                move_id: TWINEEDLE
            },
            ENEMY_USED_SPLASH,
            ENEMY_SPLASH,
        ]
    );
    assert_eq!(battle.enemy().current_hp(), 97);
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_attacker_untouched(&battle, 39);
}

/// Wonder Guard blocks the not-super-effective Bug move at the first strike's
/// `typecalc`: its critical draw is spent, its damage roll and a second
/// strike are not, and the epilogue still spends the chance draw.
#[test]
fn a_wonder_guard_target_ends_the_series_before_any_damage_roll() {
    let dex = Dex::new();
    let enemy = target(&dex, SHEDINJA);
    assert_eq!(enemy.ability(), AbilityId::WONDER_GUARD);
    let draws = script(&[&TURN_SETUP, &[ACCURACY_HITS], &[1], &[POISON_PASSES]]);
    let (battle, events) = take_turn(twineedle_user(&dex), enemy, dex, &draws);

    assert_eq!(
        events,
        [
            used(),
            BattleEvent::WonderGuardBlocked {
                by_player: true,
                move_id: TWINEEDLE
            },
            ENEMY_USED_SPLASH,
            ENEMY_SPLASH,
        ]
    );
    assert_eq!(battle.enemy().current_hp(), 1);
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_attacker_untouched(&battle, 39);
}

/// A first strike that knocks the target out ends the series without a second
/// critical or damage draw. The chance draw is still spent and passes, but
/// `SetMoveEffect` refuses the fainted target.
#[test]
fn a_first_strike_knockout_skips_the_second_strike_but_not_the_chance_draw() {
    let dex = Dex::new();
    let mut enemy = target(&dex, SQUIRTLE);
    enemy.apply_damage(enemy.stats().max_hp - 1);
    let draws = script(&[
        &TURN_SETUP,
        &[ACCURACY_HITS],
        &STRIKE_FULL,
        &[POISON_PASSES],
    ]);
    let (battle, events) = take_turn(twineedle_user(&dex), enemy, dex, &draws);

    assert_eq!(
        events,
        [
            used(),
            hit(1, false),
            multi_hit(1),
            BattleEvent::Fainted { by_player: false },
            BattleEvent::ExpGained {
                amount: 377,
                boosted: false
            },
            BattleEvent::Ended(BattleOutcome::PlayerWon),
        ]
    );
    assert_eq!(battle.enemy().current_hp(), 0);
    assert_eq!(battle.enemy().moves()[0].pp, 40, "the faint ended the turn");
    assert_eq!(battle.player().moves()[0].pp, 19);
}

/// Each guard still lets both strikes land and spends the passing chance draw.
fn guarded_poison(
    enemy: BattlePokemon,
    dex: Dex,
    expected_hits: [u32; 2],
    expected_hp: u32,
    effectiveness: Option<Effectiveness>,
) -> (Battle, Vec<BattleEvent>) {
    let (battle, events) = take_turn(
        twineedle_user(&dex),
        enemy,
        dex,
        &two_strike_script(POISON_PASSES),
    );
    let mut expected = vec![
        used(),
        hit(expected_hits[0], false),
        hit(expected_hits[1], false),
    ];
    if let Some(effectiveness) = effectiveness {
        expected.push(BattleEvent::TypeEffectiveness {
            by_player: true,
            effectiveness,
        });
    }
    expected.push(multi_hit(2));
    assert_eq!(&events[..expected.len()], expected.as_slice(), "{events:?}");
    assert!(!events.contains(&POISONED), "{events:?}");
    assert_eq!(battle.enemy().current_hp(), expected_hp);
    (battle, events)
}

#[test]
fn a_poison_type_target_is_not_poisoned() {
    let dex = Dex::new();
    let enemy =
        max_iv_mon_with_personality(&dex, EKANS, 40, vec![SPLASH], SECONDARY_ABILITY_PERSONALITY);
    assert_eq!(enemy.ability(), AbilityId::SHED_SKIN);
    let (battle, _) = guarded_poison(
        enemy,
        dex,
        [12, 10],
        68,
        Some(Effectiveness::NotVeryEffective),
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

#[test]
fn a_steel_type_target_is_not_poisoned() {
    let dex = Dex::new();
    let enemy = target(&dex, MAGNEMITE);
    let (battle, _) = guarded_poison(
        enemy,
        dex,
        [9, 7],
        66,
        Some(Effectiveness::NotVeryEffective),
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

#[test]
fn an_immunity_target_is_not_poisoned() {
    let dex = Dex::new();
    let enemy = target(&dex, ZANGOOSE);
    assert_eq!(enemy.ability(), AbilityId::IMMUNITY);
    let (battle, events) = guarded_poison(enemy, dex, [20, 17], 83, None);
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::ImmunityProtected { .. } | BattleEvent::AlreadyPoisoned { .. }
        )),
        "{events:?}"
    );
}

#[test]
fn a_shield_dust_target_is_not_poisoned() {
    let dex = Dex::new();
    let enemy = target(&dex, WURMPLE);
    assert_eq!(enemy.ability(), AbilityId::SHIELD_DUST);
    let (battle, _) = guarded_poison(enemy, dex, [28, 23], 47, None);
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

#[test]
fn a_target_with_a_primary_status_keeps_it_and_gains_no_poison() {
    for (status, residual) in [(Status1::Poisoned, 12), (Status1::Burned, 12)] {
        let dex = Dex::new();
        let mut enemy = target(&dex, SQUIRTLE);
        enemy.set_status1(status);
        let draws = two_strike_script(POISON_PASSES);
        let (battle, events) = take_turn(twineedle_user(&dex), enemy, dex, &draws);

        assert_eq!(
            events[..4],
            [used(), hit(18, false), hit(15, false), multi_hit(2)],
            "{status:?}"
        );
        assert!(!events.contains(&POISONED), "{status:?}: {events:?}");
        assert_eq!(battle.enemy().status1(), status);
        assert_eq!(battle.enemy().current_hp(), 97 - 18 - 15 - residual);
    }
}

/// Marvel Scale reads the target's status per strike; the chance resolves
/// only after the loop, so both strikes see an unstatused Milotic.
#[test]
fn a_poison_that_lands_does_not_alter_either_strike() {
    let dex = Dex::new();
    let enemy = target(&dex, MILOTIC);
    assert_eq!(enemy.ability(), AbilityId::MARVEL_SCALE);
    let (healthy_battle, healthy_events) = take_turn(
        twineedle_user(&dex),
        enemy.clone(),
        dex,
        &two_strike_script(POISON_FAILS),
    );
    let dex = Dex::new();
    let (poisoned_battle, poisoned_events) = take_turn(
        twineedle_user(&dex),
        enemy,
        dex,
        &two_strike_script(POISON_PASSES),
    );

    assert_eq!(healthy_events[..4], poisoned_events[..4]);
    assert_eq!(poisoned_events[4], POISONED);
    assert_eq!(healthy_battle.enemy().status1(), Status1::Healthy);
    assert_eq!(poisoned_battle.enemy().status1(), Status1::Poisoned);
}

#[test]
fn a_synchronize_target_poisoned_by_twineedle_reflects_it_without_a_draw() {
    let dex = Dex::new();
    let enemy = max_iv_mon(&dex, UMBREON, 40, vec![SPLASH]);
    assert_eq!(enemy.ability(), AbilityId::SYNCHRONIZE);
    let (battle, events) = take_turn(
        twineedle_user(&dex),
        enemy,
        dex,
        &two_strike_script(POISON_PASSES),
    );

    let hit_count = events.iter().position(|e| *e == multi_hit(2)).unwrap();
    assert_eq!(events[hit_count + 1], POISONED, "{events:?}");
    assert_eq!(
        events[hit_count + 2],
        BattleEvent::PoisonedBySynchronize {
            by_player: true,
            move_id: TWINEEDLE,
        },
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Poisoned);
    assert_eq!(battle.player().status1(), Status1::Poisoned);
}

#[test]
fn a_serene_grace_twineedle_user_is_refused_before_any_draw() {
    let dex = Dex::new();
    let player = target(&dex, ZIGZAGOON);
    let enemy = max_iv_mon(&dex, DUNSPARCE, 10, vec![TWINEEDLE]);
    assert_eq!(enemy.ability(), AbilityId::SERENE_GRACE);

    let mut rng = SequenceRng::new([]);
    let refused = Battle::new(dex, player, enemy, false, None, &mut rng).err();

    assert_eq!(
        refused,
        Some(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn a_selected_serene_grace_twineedle_is_refused_without_state_or_rng_change() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, DUNSPARCE, 10, vec![TWINEEDLE]);
    let enemy = target(&dex, ZIGZAGOON);
    let mut rng = SequenceRng::new([0]);
    let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
    let draws = rng.draws();

    let refused = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect_err("the doubled chance is unmodelled");

    assert_eq!(
        refused.error(),
        BattleError::UnportedAbilityInteraction(AbilityId::SERENE_GRACE)
    );
    assert!(refused.events().is_empty());
    assert_eq!(rng.draws(), draws);
    assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_eq!(battle.player().moves()[0].pp, 20);
}

#[test]
fn a_serene_grace_twineedle_user_is_admitted_against_a_permanently_guarded_target() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, DUNSPARCE, 40, vec![TWINEEDLE]);
    let enemy = target(&dex, ZANGOOSE);
    assert_eq!(enemy.ability(), AbilityId::IMMUNITY);
    let (battle, events) = take_turn(player, enemy, dex, &two_strike_script(POISON_PASSES));

    assert!(events.contains(&multi_hit(2)), "{events:?}");
    assert!(!events.contains(&POISONED), "{events:?}");
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

/// Triple Kick is a different script (`EFFECT_TRIPLE_KICK`) and stays refused.
#[test]
fn triple_kick_remains_unadmitted() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 60, vec![TRIPLE_KICK]);
    let enemy = target(&dex, SQUIRTLE);
    let mut rng = SequenceRng::new([0]);
    let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
    let draws = rng.draws();

    let refused = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect_err("Triple Kick is not executable");

    assert_eq!(
        refused.error(),
        BattleError::UnsupportedMoveEffect(TRIPLE_KICK)
    );
    assert!(refused.events().is_empty());
    assert_eq!(rng.draws(), draws);
}
