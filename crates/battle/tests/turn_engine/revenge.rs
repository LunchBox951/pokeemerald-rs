//! Revenge (`EFFECT_REVENGE`, `BattleScript_EffectRevenge`,
//! `data/battle_scripts_1.s:2414`-`:2416`) through complete turns.
//!
//! `Cmd_doubledamagedealtifdamaged` (`src/battle_script_commands.c:9339`-
//! `:9350`) doubles `Cmd_damagecalc`'s calculated damage, not the base power,
//! when the user took physical or special move damage from the current target
//! earlier in the turn, and draws nothing. Every script below is exact:
//! [`SequenceRng`] panics on an extra draw and `assert_exhausted` fails on a
//! missing one.
//!
//! Fixture: level 10, Hardy, every cached stat 50 and 500 HP, the Revenge user
//! at Speed 100 and its target at Speed 10. Revenge (power 60) then computes
//! base damage 9, and the target's Fighting weakness and the user's Machop
//! STAB give these receipts at the 85 percent variance roll:
//!
//! * unqualified: 9 -> STAB 13 -> weakness 26 -> 22;
//! * qualified: 9 -> x2 18 -> STAB 27 -> weakness 54 -> 45;
//! * doubled base power would be 16 -> 24 -> 48 -> 40, and doubling the final
//!   damage 44;
//! * qualified critical: 9 -> x2 critical x2 36 -> 54 -> 108 -> 91, against 81
//!   for doubled power and 90 for doubling only the unqualified critical.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{Effectiveness, MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, StatStages, Stats};

const REVENGE: MoveId = MoveId::REVENGE;
const POUND: MoveId = MoveId::POUND;
const WATER_GUN: MoveId = MoveId::WATER_GUN;
const SPLASH: MoveId = MoveId::SPLASH;
const PAIN_SPLIT: MoveId = MoveId::PAIN_SPLIT;

const MACHOP: u16 = SpeciesId::MACHOP.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const GASTLY: u16 = SpeciesId::GASTLY.0;

/// The turn-number seed the constructor spends.
const CONSTRUCT: [u16; 1] = [0];
/// The turn seed and the wild enemy's move-slot draw for slot 0.
const TURN_SLOT_0: [u16; 2] = [0, 0];
/// Slower mon's ordinary hit: accuracy lands, no critical hit, maximum
/// variance, then the ordinary hit's discarded effect-chance draw.
const ORDINARY_HIT: [u16; 4] = [0, 1, 0, 37];
/// Revenge's hit at 85 percent variance, not critical.
const REVENGE_HIT: [u16; 4] = [0, 1, 15, 37];
/// Revenge's hit at 85 percent variance, critical.
const REVENGE_CRIT: [u16; 4] = [0, 0, 15, 37];
/// An accuracy roll that misses at a one-stage accuracy drop.
const MISSES_AT_MINUS_ONE: u16 = 99;

const FIGHTER_HP: u32 = 500;

fn mon(species: u16, moves: Vec<MoveId>, speed: u32) -> BattlePokemon {
    let base = max_iv_mon(&Dex::new(), species, 10, moves);
    base.with_cached_stats(
        Stats {
            max_hp: FIGHTER_HP,
            attack: 50,
            defense: 50,
            speed,
            sp_attack: 50,
            sp_defense: 50,
        },
        FIGHTER_HP,
    )
}

fn revenge_user() -> BattlePokemon {
    mon(MACHOP, vec![REVENGE], 100)
}

fn target(moves: Vec<MoveId>) -> BattlePokemon {
    mon(ZIGZAGOON, moves, 10)
}

struct Played {
    battle: Battle,
    events: Vec<BattleEvent>,
    rng: SequenceRng,
}

/// One complete turn. The Revenge user is the player or the wild enemy; the
/// other side selects slot 0.
fn turn(
    user_is_player: bool,
    user: BattlePokemon,
    other: BattlePokemon,
    draws: &[&[u16]],
) -> Played {
    let (player, enemy) = if user_is_player {
        (user, other)
    } else {
        (other, user)
    };
    let mut rng = SequenceRng::new(script(draws));
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Played {
        battle,
        events,
        rng,
    }
}

impl Played {
    fn user(&self, user_is_player: bool) -> &BattlePokemon {
        if user_is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn other(&self, user_is_player: bool) -> &BattlePokemon {
        self.user(!user_is_player)
    }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn hit(by_player: bool, move_id: MoveId, damage: u32, is_critical: bool) -> BattleEvent {
    BattleEvent::Hit {
        by_player,
        move_id,
        damage,
        is_critical,
    }
}

fn nothing(by_player: bool) -> BattleEvent {
    BattleEvent::NothingHappened {
        by_player,
        move_id: SPLASH,
    }
}

fn super_effective(by_player: bool) -> BattleEvent {
    BattleEvent::TypeEffectiveness {
        by_player,
        effectiveness: Effectiveness::SuperEffective,
    }
}

fn pp(mon: &BattlePokemon, slot: usize) -> u8 {
    mon.moves()[slot].pp
}

/// The incoming move precedes Revenge, which keeps its priority of -4.
#[test]
fn revenge_keeps_its_negative_priority() {
    let dex = Dex::new();
    assert_eq!(dex.move_data(REVENGE).unwrap().priority, -4);
    assert!(revenge_user().stats().speed > target(vec![POUND]).stats().speed);
}

#[test]
fn prior_physical_damage_doubles_calculated_damage_for_either_owner() {
    for user_is_player in [true, false] {
        let played = turn(
            user_is_player,
            revenge_user(),
            target(vec![POUND]),
            &[&CONSTRUCT, &TURN_SLOT_0, &ORDINARY_HIT, &REVENGE_HIT],
        );
        assert_eq!(played.rng.draws(), 11);
        assert_eq!(
            played.events,
            vec![
                used(!user_is_player, POUND),
                hit(!user_is_player, POUND, 9, false),
                used(user_is_player, REVENGE),
                hit(user_is_player, REVENGE, 45, false),
                super_effective(user_is_player),
            ],
            "user_is_player={user_is_player}"
        );
        assert_eq!(played.user(user_is_player).current_hp(), 491);
        assert_eq!(played.other(user_is_player).current_hp(), 455);
        assert_eq!(pp(played.user(user_is_player), 0), 9);
        assert_eq!(pp(played.other(user_is_player), 0), 34);
    }
}

#[test]
fn prior_special_damage_doubles_calculated_damage_for_either_owner() {
    for user_is_player in [true, false] {
        let played = turn(
            user_is_player,
            revenge_user(),
            target(vec![WATER_GUN]),
            &[&CONSTRUCT, &TURN_SLOT_0, &ORDINARY_HIT, &REVENGE_HIT],
        );
        assert_eq!(played.rng.draws(), 11);
        assert_eq!(
            played.events,
            vec![
                used(!user_is_player, WATER_GUN),
                hit(!user_is_player, WATER_GUN, 6, false),
                used(user_is_player, REVENGE),
                hit(user_is_player, REVENGE, 45, false),
                super_effective(user_is_player),
            ],
            "user_is_player={user_is_player}"
        );
        assert_eq!(played.user(user_is_player).current_hp(), 494);
        assert_eq!(played.other(user_is_player).current_hp(), 455);
        assert_eq!(pp(played.user(user_is_player), 0), 9);
        assert_eq!(pp(played.other(user_is_player), 0), 24);
    }
}

#[test]
fn an_undamaged_user_deals_the_unqualified_hit() {
    let played = turn(
        true,
        revenge_user(),
        target(vec![SPLASH]),
        &[&CONSTRUCT, &TURN_SLOT_0, &REVENGE_HIT],
    );
    assert_eq!(played.rng.draws(), 7);
    assert_eq!(
        played.events,
        vec![
            used(false, SPLASH),
            nothing(false),
            used(true, REVENGE),
            hit(true, REVENGE, 22, false),
            super_effective(true),
        ]
    );
    assert_eq!(played.battle.player().current_hp(), FIGHTER_HP);
    assert_eq!(played.battle.enemy().current_hp(), 478);
}

#[test]
fn the_multiplier_precedes_the_critical_rounding_not_the_power() {
    let doubled = turn(
        true,
        revenge_user(),
        target(vec![POUND]),
        &[&CONSTRUCT, &TURN_SLOT_0, &ORDINARY_HIT, &REVENGE_CRIT],
    );
    assert_eq!(doubled.rng.draws(), 11);
    assert_eq!(
        doubled.events[3],
        hit(true, REVENGE, 91, true),
        "qualified critical: not 81 (doubled power) and not 90 (late doubling)"
    );
    assert_eq!(doubled.battle.enemy().current_hp(), 409);

    let plain = turn(
        true,
        revenge_user(),
        target(vec![SPLASH]),
        &[&CONSTRUCT, &TURN_SLOT_0, &REVENGE_CRIT],
    );
    assert_eq!(plain.rng.draws(), 7);
    assert!(plain.events.contains(&hit(true, REVENGE, 45, true)));
    assert_eq!(plain.battle.enemy().current_hp(), 455);
}

#[test]
fn a_missed_incoming_move_is_not_a_receipt() {
    let mut enemy = target(vec![POUND]);
    *enemy.stages_mut() = StatStages {
        accuracy: StatStage::new(-1).unwrap(),
        ..StatStages::default()
    };
    let played = turn(
        true,
        revenge_user(),
        enemy,
        &[
            &CONSTRUCT,
            &TURN_SLOT_0,
            &[MISSES_AT_MINUS_ONE],
            &REVENGE_HIT,
        ],
    );
    assert_eq!(played.rng.draws(), 8);
    assert_eq!(
        played.events,
        vec![
            used(false, POUND),
            BattleEvent::Missed {
                by_player: false,
                move_id: POUND,
            },
            used(true, REVENGE),
            hit(true, REVENGE, 22, false),
            super_effective(true),
        ]
    );
    assert_eq!(played.battle.player().current_hp(), FIGHTER_HP);
    assert_eq!(played.battle.enemy().current_hp(), 478);
}

#[test]
fn an_immune_incoming_move_is_not_a_receipt() {
    // A Ghost user takes nothing from Pound; its Fighting Revenge has no STAB.
    let user = mon(GASTLY, vec![REVENGE], 100);
    let played = turn(
        true,
        user,
        target(vec![POUND]),
        &[&CONSTRUCT, &TURN_SLOT_0, &ORDINARY_HIT, &REVENGE_HIT],
    );
    assert_eq!(played.rng.draws(), 11);
    assert_eq!(
        played.events,
        vec![
            used(false, POUND),
            BattleEvent::NoEffect {
                by_player: false,
                move_id: POUND,
            },
            used(true, REVENGE),
            hit(true, REVENGE, 15, false),
            super_effective(true),
        ],
        "an unqualified STAB-less hit is 15, a qualified one would be 30"
    );
    assert_eq!(played.battle.player().current_hp(), FIGHTER_HP);
    assert_eq!(played.battle.enemy().current_hp(), 485);
}

#[test]
fn a_missed_revenge_deals_nothing_and_spends_pp() {
    let mut user = revenge_user();
    *user.stages_mut() = StatStages {
        accuracy: StatStage::new(-1).unwrap(),
        ..StatStages::default()
    };
    let played = turn(
        true,
        user,
        target(vec![POUND]),
        &[
            &CONSTRUCT,
            &TURN_SLOT_0,
            &ORDINARY_HIT,
            &[MISSES_AT_MINUS_ONE],
        ],
    );
    assert_eq!(played.rng.draws(), 8);
    assert_eq!(
        played.events,
        vec![
            used(false, POUND),
            hit(false, POUND, 9, false),
            used(true, REVENGE),
            BattleEvent::Missed {
                by_player: true,
                move_id: REVENGE,
            },
        ]
    );
    assert_eq!(played.battle.enemy().current_hp(), FIGHTER_HP);
    assert_eq!(pp(played.battle.player(), 0), 9);
}

#[test]
fn an_immune_revenge_target_still_draws_the_ordinary_hit_script() {
    let ghost = mon(GASTLY, vec![WATER_GUN], 10);
    let played = turn(
        true,
        revenge_user(),
        ghost,
        &[&CONSTRUCT, &TURN_SLOT_0, &ORDINARY_HIT, &REVENGE_HIT],
    );
    assert_eq!(played.rng.draws(), 11);
    assert_eq!(
        played.events,
        vec![
            used(false, WATER_GUN),
            hit(false, WATER_GUN, 6, false),
            used(true, REVENGE),
            BattleEvent::NoEffect {
                by_player: true,
                move_id: REVENGE,
            },
        ]
    );
    assert_eq!(played.battle.enemy().current_hp(), FIGHTER_HP);
}

#[test]
fn damage_from_a_prior_turn_does_not_qualify() {
    let user = mon(MACHOP, vec![REVENGE, SPLASH], 100);
    let enemy = target(vec![POUND, SPLASH]);
    let mut rng = SequenceRng::new(script(&[
        &CONSTRUCT,
        &TURN_SLOT_0,
        &ORDINARY_HIT,
        &[0, 1],
        &REVENGE_HIT,
    ]));
    let mut battle = Battle::new(Dex::new(), user, enemy, false, &mut rng).unwrap();
    // Turn one: the enemy's Pound lands on the user after its Splash.
    let first = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();
    assert_eq!(
        first,
        vec![
            used(true, SPLASH),
            nothing(true),
            used(false, POUND),
            hit(false, POUND, 9, false),
        ]
    );
    assert_eq!(battle.player().current_hp(), 491);
    // Turn two: the enemy splashes, so the earlier damage must not count.
    let second = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 13);
    assert_eq!(
        second,
        vec![
            used(false, SPLASH),
            nothing(false),
            used(true, REVENGE),
            hit(true, REVENGE, 22, false),
            super_effective(true),
        ]
    );
    assert_eq!(battle.enemy().current_hp(), 478);
}

#[test]
fn pain_split_hp_loss_and_healing_are_not_receipts() {
    for (user_hp, enemy_hp) in [(500, 100), (100, 500)] {
        let user = revenge_user();
        let user_stats = user.stats();
        let user = user.with_cached_stats(user_stats, user_hp);
        let enemy = target(vec![PAIN_SPLIT]);
        let enemy_stats = enemy.stats();
        let enemy = enemy.with_cached_stats(enemy_stats, enemy_hp);
        let played = turn(true, user, enemy, &[&CONSTRUCT, &TURN_SLOT_0, &REVENGE_HIT]);
        assert_eq!(played.rng.draws(), 7);
        assert!(
            played.events.contains(&hit(true, REVENGE, 22, false)),
            "user_hp={user_hp}: {:?}",
            played.events
        );
        assert_eq!(played.battle.player().current_hp(), 300);
        assert_eq!(played.battle.enemy().current_hp(), 278);
    }
}

/// Counter and Mirror Coat read the same receipts but stay out of this slice,
/// so choosing them is refused before any draw or PP change.
#[test]
fn counter_and_mirror_coat_stay_refused_at_admission() {
    for refused in [MoveId::COUNTER, MoveId::MIRROR_COAT] {
        let mut rng = SequenceRng::new(script(&[&CONSTRUCT]));
        let mut battle = Battle::new(
            Dex::new(),
            mon(MACHOP, vec![REVENGE, refused], 100),
            target(vec![POUND]),
            false,
            &mut rng,
        )
        .unwrap();
        let pp_before = pp(battle.player(), 1);
        let rejected = battle
            .take_turn(PlayerAction::UseMove(1), &mut rng)
            .unwrap_err();
        assert_eq!(
            rejected.error(),
            battle::BattleError::UnsupportedMoveEffect(refused)
        );
        assert_eq!(rng.draws(), 1);
        assert_eq!(pp(battle.player(), 1), pp_before);

        let mut rng = SequenceRng::new(script(&[]));
        let error = Battle::new(
            Dex::new(),
            revenge_user(),
            mon(ZIGZAGOON, vec![POUND, refused], 10),
            false,
            &mut rng,
        )
        .err();
        assert_eq!(
            error,
            Some(battle::BattleError::UnsupportedMoveEffect(refused))
        );
    }
}
