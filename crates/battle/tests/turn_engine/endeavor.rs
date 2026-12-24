//! Endeavor (`EFFECT_ENDEAVOR`, `BattleScript_EffectEndeavor`,
//! `data/battle_scripts_1.s:2479-2491`). The script spends PP, then compares
//! HP before its accuracy check (`Cmd_setdamagetohealthdifference`,
//! `battle_script_commands.c:9366-9377`): a target with no more HP than the
//! user fails without a draw. A passing check sets the damage to the HP
//! difference, runs accuracy, and joins the ordinary-hit tail, so a landed move
//! draws only the discarded effect chance, never a critical or variance roll.

use crate::poison_support::*;
use assets::MoveId;
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, StatStage};

const ENDEAVOR: MoveId = MoveId::ENDEAVOR;
const SPLASH: MoveId = MoveId::SPLASH;
const PIKACHU: u16 = 25;
const CARVANHA: u16 = 330;
const GASTLY: u16 = 92;
const SQUIRTLE: u16 = 7;
const SHEDINJA: u16 = 303;

const CONSTRUCTION_TURN_NUMBER: u16 = 0;
const TURN_START: u16 = 0;
const ENEMY_MOVE_SELECTION: u16 = 0;
const ACCURACY_HITS: u16 = 0;
const NO_CRIT: u16 = 1;
const DAMAGE_ROLL: u16 = 0;
const DISCARDED_EFFECT_CHANCE: u16 = 2;
/// Accuracy 100 at a -1 stage is a threshold of 75; `75 % 100 + 1` misses.
const MINUS_ONE_STAGE_MISS: u16 = 75;
/// Static's `Random() % 3` paralyses on zero.
const STATIC_TRIGGERS: u16 = 0;

/// Battle construction, turn start and the enemy's move selection. The
/// side using Splash draws nothing afterward.
const SETUP: [u16; 3] = [CONSTRUCTION_TURN_NUMBER, TURN_START, ENEMY_MOVE_SELECTION];
/// Endeavor's accuracy draw and the trailing effect-chance draw.
const LANDS: [u16; 2] = [ACCURACY_HITS, DISCARDED_EFFECT_CHANCE];

fn with_hp(mut mon: BattlePokemon, hp: u32) -> BattlePokemon {
    mon.apply_damage(mon.stats().max_hp - hp);
    mon
}

/// A level-20 Rattata holding only Endeavor. Every target below outspeeds it,
/// so the target's Splash finishes before Endeavor and
/// `HandleAction_ActionFinished` (`battle_util.c:671`) cannot clear the
/// landed-move record Endeavor writes on the target.
fn user(dex: &Dex, hp: u32) -> BattlePokemon {
    with_hp(max_iv_mon(dex, RATTATA, 20, vec![ENDEAVOR]), hp)
}

fn squirtle(dex: &Dex, hp: u32) -> BattlePokemon {
    with_hp(max_iv_mon(dex, SQUIRTLE, 50, vec![SPLASH]), hp)
}

fn state_of(user_is_player: bool) -> BattlerSide {
    if user_is_player {
        BattlerSide::Enemy
    } else {
        BattlerSide::Player
    }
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

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    user_pp_before: u8,
}

fn turn(user_is_player: bool, user: BattlePokemon, target: BattlePokemon, draws: &[u16]) -> Turn {
    let user_pp_before = user.moves()[0].pp;
    let (mut battle, mut rng) = start(user_is_player, user, target, draws);
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Turn {
        battle,
        events,
        user_pp_before,
    }
}

impl Turn {
    fn user(&self, user_is_player: bool) -> &BattlePokemon {
        if user_is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn target(&self, user_is_player: bool) -> &BattlePokemon {
        if user_is_player {
            self.battle.enemy()
        } else {
            self.battle.player()
        }
    }

    fn landed(&self, user_is_player: bool) -> LastLandedMove {
        self.battle
            .battler_state(state_of(user_is_player))
            .last_landed_move()
    }

    fn hit(&self, user_is_player: bool) -> Option<(u32, bool)> {
        self.events.iter().find_map(|event| match event {
            BattleEvent::Hit {
                by_player,
                move_id: ENDEAVOR,
                damage,
                is_critical,
            } if *by_player == user_is_player => Some((*damage, *is_critical)),
            _ => None,
        })
    }

    fn has(&self, wanted: &BattleEvent) -> bool {
        self.events.contains(wanted)
    }

    fn fainted(&self) -> bool {
        self.events
            .iter()
            .any(|event| matches!(event, BattleEvent::Fainted { .. }))
    }

    fn assert_pp_spent(&self, user_is_player: bool) {
        assert_eq!(
            self.user(user_is_player).moves()[0].pp,
            self.user_pp_before - 1,
            "{:?}",
            self.events
        );
    }
}

fn failed(user_is_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player: user_is_player,
        move_id: ENDEAVOR,
    }
}

#[test]
fn a_target_above_the_user_takes_the_hp_difference_on_both_sides() {
    for user_is_player in [true, false] {
        for (target_hp, damage) in [(100, 70), (31, 1)] {
            let dex = Dex::new();
            let turn = turn(
                user_is_player,
                user(&dex, 30),
                squirtle(&dex, target_hp),
                &[&SETUP[..], &LANDS[..]].concat(),
            );

            assert_eq!(
                turn.hit(user_is_player),
                Some((damage, false)),
                "{:?}",
                turn.events
            );
            assert_eq!(turn.target(user_is_player).current_hp(), 30);
            assert_eq!(turn.user(user_is_player).current_hp(), 30);
            assert!(!turn.fainted(), "{:?}", turn.events);
            assert!(
                !turn
                    .events
                    .iter()
                    .any(|e| matches!(e, BattleEvent::TypeEffectiveness { .. })),
                "{:?}",
                turn.events
            );
            turn.assert_pp_spent(user_is_player);
            assert_eq!(
                turn.landed(user_is_player),
                LastLandedMove::Move(ENDEAVOR),
                "{:?}",
                turn.events
            );
            assert_eq!(
                turn.battle
                    .battler_state(state_of(user_is_player))
                    .last_hitter(),
                Some(if user_is_player {
                    BattlerSide::Player
                } else {
                    BattlerSide::Enemy
                })
            );
        }
    }
}

#[test]
fn a_target_at_or_below_the_user_fails_with_no_draw_and_still_spends_pp() {
    for user_is_player in [true, false] {
        for target_hp in [30, 20] {
            let dex = Dex::new();
            // Only the three setup draws: an accuracy draw would exhaust the RNG.
            let turn = turn(
                user_is_player,
                user(&dex, 30),
                squirtle(&dex, target_hp),
                &SETUP,
            );

            assert!(turn.has(&failed(user_is_player)), "{:?}", turn.events);
            assert!(turn.hit(user_is_player).is_none());
            assert!(!turn
                .events
                .iter()
                .any(|e| matches!(e, BattleEvent::Missed { .. } | BattleEvent::NoEffect { .. })));
            assert_eq!(turn.target(user_is_player).current_hp(), target_hp);
            assert_eq!(turn.user(user_is_player).current_hp(), 30);
            turn.assert_pp_spent(user_is_player);
            assert_eq!(
                turn.landed(user_is_player),
                LastLandedMove::Unavailable,
                "{:?}",
                turn.events
            );
        }
    }
}

#[test]
fn a_miss_draws_accuracy_only() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let mut attacker = user(&dex, 30);
        attacker.stages_mut().accuracy = StatStage::new(-1).unwrap();
        let turn = turn(
            user_is_player,
            attacker,
            squirtle(&dex, 100),
            &[&SETUP[..], &[MINUS_ONE_STAGE_MISS]].concat(),
        );

        assert!(
            turn.has(&BattleEvent::Missed {
                by_player: user_is_player,
                move_id: ENDEAVOR,
            }),
            "{:?}",
            turn.events
        );
        assert_eq!(turn.target(user_is_player).current_hp(), 100);
        turn.assert_pp_spent(user_is_player);
        assert_eq!(turn.landed(user_is_player), LastLandedMove::Unavailable);
    }
}

#[test]
fn a_missed_ghost_target_keeps_the_fixed_damage_no_effect_verdict() {
    let dex = Dex::new();
    let mut attacker = user(&dex, 30);
    attacker.stages_mut().accuracy = StatStage::new(-1).unwrap();
    let ghost = with_hp(max_iv_mon(&dex, GASTLY, 50, vec![SPLASH]), 100);
    let turn = turn(
        true,
        attacker,
        ghost,
        &[&SETUP[..], &[MINUS_ONE_STAGE_MISS]].concat(),
    );

    assert!(
        turn.has(&BattleEvent::NoEffect {
            by_player: true,
            move_id: ENDEAVOR,
        }),
        "{:?}",
        turn.events
    );
    assert_eq!(turn.target(true).current_hp(), 100);
}

#[test]
fn a_ghost_target_is_immune_after_accuracy_and_the_effect_chance_draw() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let ghost = with_hp(max_iv_mon(&dex, GASTLY, 50, vec![SPLASH]), 100);
        let turn = turn(
            user_is_player,
            user(&dex, 30),
            ghost,
            &[&SETUP[..], &LANDS[..]].concat(),
        );

        assert!(
            turn.has(&BattleEvent::NoEffect {
                by_player: user_is_player,
                move_id: ENDEAVOR,
            }),
            "{:?}",
            turn.events
        );
        assert!(turn.hit(user_is_player).is_none());
        assert_eq!(turn.target(user_is_player).current_hp(), 100);
        turn.assert_pp_spent(user_is_player);
        assert_eq!(turn.landed(user_is_player), LastLandedMove::Unavailable);
    }
}

#[test]
fn the_hp_check_outranks_ghost_immunity() {
    let dex = Dex::new();
    let ghost = with_hp(max_iv_mon(&dex, GASTLY, 50, vec![SPLASH]), 20);
    let turn = turn(true, user(&dex, 30), ghost, &SETUP);

    assert!(turn.has(&failed(true)), "{:?}", turn.events);
    assert!(!turn
        .events
        .iter()
        .any(|e| matches!(e, BattleEvent::NoEffect { .. })));
    assert_eq!(turn.target(true).current_hp(), 20);
}

#[test]
fn a_one_hp_wonder_guard_holder_fails_the_hp_check_first() {
    // A living Shedinja holds exactly 1 HP, never more than any living user.
    let dex = Dex::new();
    let shedinja = max_iv_mon(&dex, SHEDINJA, 50, vec![SPLASH]);
    assert_eq!(shedinja.current_hp(), 1);
    let turn = turn(true, user(&dex, 1), shedinja, &SETUP);

    assert!(turn.has(&failed(true)), "{:?}", turn.events);
    assert!(!turn
        .events
        .iter()
        .any(|e| matches!(e, BattleEvent::WonderGuardBlocked { .. })));
    assert_eq!(turn.target(true).current_hp(), 1);
    assert_eq!(turn.landed(true), LastLandedMove::Unavailable);
}

/// A natural Endeavor leaves its target holding the user's HP, so the target
/// survives at one HP against a one-HP user and a follow-up Tackle finishes it.
#[test]
fn a_target_survives_endeavor_at_the_users_hp_and_faints_to_the_next_move() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let attacker = with_hp(max_iv_mon(&dex, RATTATA, 20, vec![ENDEAVOR, TACKLE]), 1);
        let target = squirtle(&dex, 100);
        let (mut battle, mut rng) = start(
            user_is_player,
            attacker,
            target,
            &[&SETUP[..], &LANDS[..]].concat(),
        );
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        rng.assert_exhausted();
        let target_hp = if user_is_player {
            battle.enemy().current_hp()
        } else {
            battle.player().current_hp()
        };
        assert_eq!(target_hp, 1, "{events:?}");
        assert!(!events
            .iter()
            .any(|e| matches!(e, BattleEvent::Fainted { .. })));
        assert_eq!(battle.outcome(), None);

        // Turn two: turn start, the enemy's move selection (slot 1 is Tackle
        // when the enemy holds Endeavor; the Splash enemy only has slot 0),
        // then Tackle's accuracy, critical, variance and effect-chance draws.
        let (action, selection) = if user_is_player {
            (PlayerAction::UseMove(1), ENEMY_MOVE_SELECTION)
        } else {
            (PlayerAction::UseMove(0), 1)
        };
        let mut second = SequenceRng::new([
            TURN_START,
            selection,
            ACCURACY_HITS,
            NO_CRIT,
            DAMAGE_ROLL,
            DISCARDED_EFFECT_CHANCE,
        ]);
        let events = battle.take_turn(action, &mut second).unwrap();
        second.assert_exhausted();
        assert!(
            events.iter().any(|e| matches!(
                e,
                BattleEvent::Fainted { by_player } if *by_player != user_is_player
            )),
            "{events:?}"
        );
        let expected = if user_is_player {
            BattleOutcome::PlayerWon
        } else {
            BattleOutcome::PlayerLost
        };
        assert_eq!(battle.outcome(), Some(expected));
    }
}

#[test]
fn static_reacts_to_the_hp_lost_but_not_to_a_failed_check() {
    let dex = Dex::new();
    let pikachu = |hp| {
        let mon = with_hp(max_iv_mon(&dex, PIKACHU, 10, vec![SPLASH]), hp);
        assert_eq!(mon.ability(), assets::AbilityId::STATIC);
        mon
    };
    for user_is_player in [true, false] {
        let landed = turn(
            user_is_player,
            user(&dex, 10),
            pikachu(20),
            &[&SETUP[..], &LANDS[..], &[STATIC_TRIGGERS]].concat(),
        );
        assert_eq!(landed.hit(user_is_player), Some((10, false)));
        assert_eq!(
            landed.user(user_is_player).status1(),
            battle::Status1::Paralysed,
            "{:?}",
            landed.events
        );

        let refused = turn(user_is_player, user(&dex, 20), pikachu(20), &SETUP);
        assert!(refused.has(&failed(user_is_player)));
        assert_eq!(
            refused.user(user_is_player).status1(),
            battle::Status1::Healthy
        );
    }
}

#[test]
fn rough_skin_costs_the_user_and_can_faint_it_after_the_hit() {
    let dex = Dex::new();
    let carvanha = |hp| {
        let mon = with_hp(max_iv_mon(&dex, CARVANHA, 10, vec![SPLASH]), hp);
        assert_eq!(mon.ability(), assets::AbilityId::ROUGH_SKIN);
        mon
    };
    for user_is_player in [true, false] {
        let healthy = turn(
            user_is_player,
            user(&dex, 10),
            carvanha(20),
            &[&SETUP[..], &LANDS[..]].concat(),
        );
        let recoil = (healthy.user(user_is_player).stats().max_hp / 16).max(1);
        assert_eq!(healthy.hit(user_is_player), Some((10, false)));
        assert!(healthy.has(&BattleEvent::RoughSkinDamage {
            by_player: user_is_player,
            move_id: ENDEAVOR,
            damage: recoil,
        }));
        assert_eq!(healthy.user(user_is_player).current_hp(), 10 - recoil);

        let fatal = turn(
            user_is_player,
            user(&dex, 1),
            carvanha(20),
            &[&SETUP[..], &LANDS[..]].concat(),
        );
        assert_eq!(fatal.hit(user_is_player), Some((19, false)));
        assert_eq!(fatal.target(user_is_player).current_hp(), 1);
        assert_eq!(fatal.user(user_is_player).current_hp(), 0);
        assert!(fatal.fainted(), "{:?}", fatal.events);

        let refused = turn(user_is_player, user(&dex, 20), carvanha(20), &SETUP);
        assert!(!refused
            .events
            .iter()
            .any(|e| matches!(e, BattleEvent::RoughSkinDamage { .. })));
    }
}
