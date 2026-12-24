//! `BattleScript_EffectPoison` (`data/battle_scripts_1.s:986-1005`):
//! `PoisonPowder` and Poison Gas, driven through real turns with exact RNG.
//!
//! The resolver's guard precedence is pinned inside `battle::poison_move`;
//! what is pinned **here** is the wiring only a turn can show: PP spending,
//! the same-turn poison residual, the move-end Synchronize reflection, and
//! the landed-move history of each exit.
//!
//! Every fixture pins stats: 80 HP, Speed 20 for the poison user and Speed 10
//! for the target (so there is no speed-tie draw), and the user's partner
//! uses Splash, which draws nothing. A turn then draws the battle-start turn
//! number, the turn-start number, the wild enemy's slot selection, and the
//! poison move's single accuracy draw: `[0, 0, 0, accuracy]`.

use assets::{AbilityId, MoveId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Stats, Status1};

use crate::common::{max_iv_mon, SequenceRng};

const POISON_POWDER: MoveId = MoveId::POISON_POWDER;
const POISON_GAS: MoveId = MoveId::POISON_GAS;
const SPLASH: MoveId = MoveId::SPLASH;

/// `SPECIES_RATTATA`: an ordinary Normal-type poison user.
const RATTATA: u16 = 19;
/// `SPECIES_ZIGZAGOON`: an ordinary Normal-type target.
const ZIGZAGOON: u16 = 288;
/// `SPECIES_BULBASAUR`: Grass/Poison.
const BULBASAUR: u16 = 1;
/// `SPECIES_MAGNEMITE`: Electric/Steel.
const MAGNEMITE: u16 = 81;
/// `SPECIES_WURMPLE`: Shield Dust.
const WURMPLE: u16 = 290;
/// `SPECIES_RALTS`: Synchronize.
const RALTS: u16 = 392;
/// `SPECIES_ZANGOOSE`: Immunity in its only ability slot.
const ZANGOOSE: u16 = 380;

const HP: u32 = 80;
/// One eighth of [`HP`], the ordinary poison and burn residual.
const EIGHTH: u32 = 10;
const USER_SPEED: u32 = 20;
const TARGET_SPEED: u32 = 10;
const SLOW_USER_SPEED: u32 = 5;

/// Accuracy draws on each side of the 75 and 55 thresholds
/// (`draw % 100 + 1 <= accuracy`).
const POWDER_LAST_HIT: u16 = 74;
const POWDER_FIRST_MISS: u16 = 75;
const GAS_LAST_HIT: u16 = 54;
const GAS_FIRST_MISS: u16 = 55;

const MOVES: [(MoveId, u16, u16); 2] = [
    (POISON_POWDER, POWDER_LAST_HIT, POWDER_FIRST_MISS),
    (POISON_GAS, GAS_LAST_HIT, GAS_FIRST_MISS),
];

fn fixture(dex: &Dex, species: u16, moves: Vec<MoveId>, speed: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp: HP,
        attack: 100,
        defense: 100,
        speed,
        sp_attack: 100,
        sp_defense: 100,
    };
    max_iv_mon(dex, species, 5, moves).with_cached_stats(stats, HP)
}

fn user(dex: &Dex, species: u16, move_id: MoveId) -> BattlePokemon {
    fixture(dex, species, vec![move_id], USER_SPEED)
}

/// A poison user slower than its target, so the target's own Splash move-end
/// (which targets the target itself) runs before the poison move's.
fn slow_user(dex: &Dex, species: u16, move_id: MoveId) -> BattlePokemon {
    fixture(dex, species, vec![move_id], SLOW_USER_SPEED)
}

fn target(dex: &Dex, species: u16) -> BattlePokemon {
    fixture(dex, species, vec![SPLASH], TARGET_SPEED)
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    rng: SequenceRng,
}

impl Turn {
    /// The poison user is the battler on `user_is_player`'s side.
    fn side(&self, is_player: bool) -> &BattlePokemon {
        if is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn landed_on(&self, is_player: bool) -> LastLandedMove {
        let side = if is_player {
            BattlerSide::Player
        } else {
            BattlerSide::Enemy
        };
        self.battle.battler_state(side).last_landed_move()
    }
}

fn run(
    dex: Dex,
    user_is_player: bool,
    poison_user: BattlePokemon,
    poison_target: BattlePokemon,
    script: &[u16],
) -> Turn {
    let (player, enemy) = if user_is_player {
        (poison_user, poison_target)
    } else {
        (poison_target, poison_user)
    };
    let mut rng = SequenceRng::new(script.iter().copied());
    let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Turn {
        battle,
        events,
        rng,
    }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn splash_turn(by_player: bool) -> [BattleEvent; 2] {
    [
        used(by_player, SPLASH),
        BattleEvent::NothingHappened {
            by_player,
            move_id: SPLASH,
        },
    ]
}

fn hurt(by_player: bool, damage: u32) -> BattleEvent {
    BattleEvent::HurtByPoison { by_player, damage }
}

fn pp_of(mon: &BattlePokemon) -> u8 {
    mon.moves()[0].pp
}

/// The events of a turn on which the poison user's move produced
/// `move_events`, the target then splashed, and `residual` closed the turn.
fn turn_events(
    user_is_player: bool,
    move_id: MoveId,
    move_events: Vec<BattleEvent>,
    residual: Vec<BattleEvent>,
) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, move_id)];
    events.extend(move_events);
    events.extend(splash_turn(!user_is_player));
    events.extend(residual);
    events
}

#[test]
fn a_landed_poison_move_poisons_the_target_and_ticks_in_the_same_turn() {
    for user_is_player in [true, false] {
        for (move_id, last_hit, _) in MOVES {
            let dex = Dex::new();
            let pp = dex.move_data(move_id).unwrap().pp;
            let turn = run(
                dex.clone(),
                user_is_player,
                user(&dex, RATTATA, move_id),
                target(&dex, ZIGZAGOON),
                &[0, 0, 0, last_hit],
            );
            let label = format!("{move_id:?} user_is_player={user_is_player}");

            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![BattleEvent::Poisoned {
                        by_player: user_is_player,
                        move_id,
                    }],
                    vec![hurt(!user_is_player, EIGHTH)],
                ),
                "{label}"
            );
            assert_eq!(
                turn.side(!user_is_player).status1(),
                Status1::Poisoned,
                "{label}"
            );
            assert_eq!(
                turn.side(!user_is_player).current_hp(),
                HP - EIGHTH,
                "{label}"
            );
            assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
            assert_eq!(turn.side(user_is_player).current_hp(), HP);
            assert_eq!(pp_of(turn.side(user_is_player)), pp - 1, "{label}");
            assert_eq!(turn.rng.draws(), 4, "{label}: exactly one accuracy draw");
        }
    }
}

#[test]
fn accuracy_is_75_for_poison_powder_and_55_for_poison_gas() {
    for user_is_player in [true, false] {
        for (move_id, _, first_miss) in MOVES {
            let dex = Dex::new();
            let pp = dex.move_data(move_id).unwrap().pp;
            let turn = run(
                dex.clone(),
                user_is_player,
                user(&dex, RATTATA, move_id),
                target(&dex, ZIGZAGOON),
                &[0, 0, 0, first_miss],
            );
            let label = format!("{move_id:?} user_is_player={user_is_player}");

            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![BattleEvent::Missed {
                        by_player: user_is_player,
                        move_id,
                    }],
                    vec![],
                ),
                "{label}"
            );
            assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
            assert_eq!(turn.side(!user_is_player).current_hp(), HP);
            assert_eq!(
                pp_of(turn.side(user_is_player)),
                pp - 1,
                "{label}: a miss still spends PP"
            );
            assert_eq!(turn.rng.draws(), 4, "{label}");
        }
    }
}

#[test]
fn shield_dust_does_not_block_the_primary_poison() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let dex = Dex::new();
            let defender = target(&dex, WURMPLE);
            assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
            let turn = run(
                dex.clone(),
                user_is_player,
                user(&dex, RATTATA, move_id),
                defender,
                &[0, 0, 0, 0],
            );
            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![BattleEvent::Poisoned {
                        by_player: user_is_player,
                        move_id,
                    }],
                    vec![hurt(!user_is_player, EIGHTH)],
                ),
                "{move_id:?} user_is_player={user_is_player}"
            );
            assert_eq!(turn.side(!user_is_player).status1(), Status1::Poisoned);
        }
    }
}

/// An early guard draws no move RNG: the turn consumes only its three setup
/// draws, and the move still spends its PP.
fn assert_guard(
    user_is_player: bool,
    move_id: MoveId,
    defender: BattlePokemon,
    guard_event: BattleEvent,
    residual: Vec<BattleEvent>,
) {
    let dex = Dex::new();
    let pp = dex.move_data(move_id).unwrap().pp;
    let before = defender.status1();
    let turn = run(
        dex.clone(),
        user_is_player,
        user(&dex, RATTATA, move_id),
        defender,
        &[0, 0, 0],
    );
    let label = format!("{move_id:?} user_is_player={user_is_player} {guard_event:?}");
    assert_eq!(
        turn.events,
        turn_events(user_is_player, move_id, vec![guard_event], residual),
        "{label}"
    );
    assert_eq!(turn.rng.draws(), 3, "{label}: the guard draws nothing");
    assert_eq!(turn.side(!user_is_player).status1(), before, "{label}");
    assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
    assert_eq!(pp_of(turn.side(user_is_player)), pp - 1, "{label}");
}

#[test]
fn immunity_protects_the_target_by_name() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let dex = Dex::new();
            let defender = target(&dex, ZANGOOSE);
            assert_eq!(defender.ability(), AbilityId::IMMUNITY);
            assert_guard(
                user_is_player,
                move_id,
                defender,
                BattleEvent::ImmunityProtected {
                    by_player: user_is_player,
                    move_id,
                },
                vec![],
            );
        }
    }
}

#[test]
fn poison_and_steel_types_are_unaffected() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            for species in [BULBASAUR, MAGNEMITE] {
                let dex = Dex::new();
                assert_guard(
                    user_is_player,
                    move_id,
                    target(&dex, species),
                    BattleEvent::NoEffect {
                        by_player: user_is_player,
                        move_id,
                    },
                    vec![],
                );
            }
        }
    }
}

#[test]
fn an_already_poisoned_target_is_named_before_any_draw() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let dex = Dex::new();
            let mut ordinary = target(&dex, ZIGZAGOON);
            ordinary.set_status1(Status1::Poisoned);
            assert_guard(
                user_is_player,
                move_id,
                ordinary,
                BattleEvent::AlreadyPoisoned {
                    by_player: user_is_player,
                    move_id,
                },
                vec![hurt(!user_is_player, EIGHTH)],
            );

            let mut bad = target(&dex, ZIGZAGOON);
            bad.set_status1(Status1::BadPoisoned { counter: 0 });
            assert_guard(
                user_is_player,
                move_id,
                bad,
                BattleEvent::AlreadyPoisoned {
                    by_player: user_is_player,
                    move_id,
                },
                vec![hurt(!user_is_player, HP / 16)],
            );
        }
    }
}

#[test]
fn another_primary_status_fails_generically() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let dex = Dex::new();
            let mut burned = target(&dex, ZIGZAGOON);
            burned.set_status1(Status1::Burned);
            assert_guard(
                user_is_player,
                move_id,
                burned,
                BattleEvent::ButItFailed {
                    by_player: user_is_player,
                    move_id,
                },
                vec![BattleEvent::HurtByBurn {
                    by_player: !user_is_player,
                    damage: EIGHTH,
                }],
            );
        }
    }
}

#[test]
fn synchronize_reflects_the_poison_once_without_recursion() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let dex = Dex::new();
            let defender = target(&dex, RALTS);
            assert_eq!(defender.ability(), AbilityId::SYNCHRONIZE);
            let turn = run(
                dex.clone(),
                user_is_player,
                user(&dex, RATTATA, move_id),
                defender,
                &[0, 0, 0, 0],
            );
            let label = format!("{move_id:?} user_is_player={user_is_player}");
            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![
                        BattleEvent::Poisoned {
                            by_player: user_is_player,
                            move_id,
                        },
                        BattleEvent::PoisonedBySynchronize {
                            by_player: user_is_player,
                            move_id,
                        },
                    ],
                    // The faster poison user ticks first.
                    vec![hurt(user_is_player, EIGHTH), hurt(!user_is_player, EIGHTH)],
                ),
                "{label}"
            );
            assert_eq!(turn.side(!user_is_player).status1(), Status1::Poisoned);
            assert_eq!(turn.side(user_is_player).status1(), Status1::Poisoned);
            assert_eq!(turn.side(user_is_player).current_hp(), HP - EIGHTH);
            assert_eq!(turn.rng.draws(), 4, "{label}: the reflection draws nothing");
        }
    }
}

#[test]
fn a_synchronize_holder_that_poisons_its_target_is_reflected_onto_itself_only_once() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let dex = Dex::new();
            let poison_user = user(&dex, RALTS, move_id);
            let turn = run(
                dex.clone(),
                user_is_player,
                poison_user,
                target(&dex, ZIGZAGOON),
                &[0, 0, 0, 0],
            );
            let label = format!("{move_id:?} user_is_player={user_is_player}");
            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![BattleEvent::Poisoned {
                        by_player: user_is_player,
                        move_id,
                    }],
                    vec![hurt(!user_is_player, EIGHTH)],
                ),
                "a Synchronize attacker's own ability never fires for a status \
                 it inflicted: {label}"
            );
            assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
        }
    }
}

#[test]
fn a_protected_or_statused_original_attacker_blocks_only_the_reflection() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let cases: [(u16, Option<Status1>, Option<BattleEvent>); 4] = [
                (
                    ZANGOOSE,
                    None,
                    Some(BattleEvent::SynchronizeImmunityProtected {
                        by_player: user_is_player,
                        move_id,
                    }),
                ),
                (
                    BULBASAUR,
                    None,
                    Some(BattleEvent::SynchronizePoisonOrSteelTypeProtected {
                        by_player: user_is_player,
                        move_id,
                    }),
                ),
                (
                    MAGNEMITE,
                    None,
                    Some(BattleEvent::SynchronizePoisonOrSteelTypeProtected {
                        by_player: user_is_player,
                        move_id,
                    }),
                ),
                (RATTATA, Some(Status1::Poisoned), None),
            ];
            for (species, status, reflection) in cases {
                let dex = Dex::new();
                let mut poison_user = user(&dex, species, move_id);
                if let Some(status) = status {
                    poison_user.set_status1(status);
                }
                let turn = run(
                    dex.clone(),
                    user_is_player,
                    poison_user,
                    target(&dex, RALTS),
                    &[0, 0, 0, 0],
                );
                let label = format!("{move_id:?} user_is_player={user_is_player} {species}");

                let mut move_events = vec![BattleEvent::Poisoned {
                    by_player: user_is_player,
                    move_id,
                }];
                move_events.extend(reflection);
                // A pre-poisoned attacker still ticks on its own.
                let mut residual = Vec::new();
                if status.is_some() {
                    residual.push(hurt(user_is_player, EIGHTH));
                }
                residual.push(hurt(!user_is_player, EIGHTH));
                assert_eq!(
                    turn.events,
                    turn_events(user_is_player, move_id, move_events, residual),
                    "{label}"
                );
                assert_eq!(turn.side(!user_is_player).status1(), Status1::Poisoned);
                assert_eq!(
                    turn.side(user_is_player).status1(),
                    status.unwrap_or(Status1::Healthy),
                    "{label}"
                );
            }
        }
    }
}

#[test]
fn an_asleep_user_is_cancelled_before_pp_or_accuracy() {
    for user_is_player in [true, false] {
        for (move_id, _, _) in MOVES {
            let dex = Dex::new();
            let pp = dex.move_data(move_id).unwrap().pp;
            let mut sleeper = user(&dex, RATTATA, move_id);
            sleeper.set_status1(Status1::Asleep { turns: 2 });
            let turn = run(
                dex.clone(),
                user_is_player,
                sleeper,
                target(&dex, ZIGZAGOON),
                &[0, 0, 0],
            );
            let label = format!("{move_id:?} user_is_player={user_is_player}");
            assert!(
                matches!(turn.events[0], BattleEvent::FastAsleep { .. }),
                "{label}: {:?}",
                turn.events
            );
            assert!(
                !turn
                    .events
                    .iter()
                    .any(|event| matches!(event, BattleEvent::UsedMove { move_id: m, .. } if *m == move_id)),
                "{label}"
            );
            assert_eq!(pp_of(turn.side(user_is_player)), pp, "{label}");
            assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
        }
    }
}

/// `MOVEEND_UPDATE_LAST_MOVES` records on the target whether the move landed:
/// the Immunity and already-poisoned exits set no result flag, while a miss,
/// a type no-effect and the generic failure mark the move unavailable.
#[test]
fn the_landed_move_history_follows_each_exit() {
    for user_is_player in [true, false] {
        for (move_id, last_hit, first_miss) in MOVES {
            let landed = LastLandedMove::Move(move_id);
            let unavailable = LastLandedMove::Unavailable;
            let mut poisoned = target(&Dex::new(), ZIGZAGOON);
            poisoned.set_status1(Status1::Poisoned);
            let mut burned = target(&Dex::new(), ZIGZAGOON);
            burned.set_status1(Status1::Burned);
            let cases = [
                (target(&Dex::new(), ZIGZAGOON), Some(last_hit), landed),
                (
                    target(&Dex::new(), ZIGZAGOON),
                    Some(first_miss),
                    unavailable,
                ),
                (target(&Dex::new(), ZANGOOSE), None, landed),
                (target(&Dex::new(), BULBASAUR), None, unavailable),
                (poisoned, None, landed),
                (burned, None, unavailable),
            ];
            for (defender, accuracy_draw, expected) in cases {
                let dex = Dex::new();
                let label = format!(
                    "{move_id:?} user_is_player={user_is_player} {:?} {:?}",
                    defender.species(),
                    defender.status1()
                );
                let script: Vec<u16> = [0, 0, 0].into_iter().chain(accuracy_draw).collect();
                let turn = run(
                    dex.clone(),
                    user_is_player,
                    slow_user(&dex, RATTATA, move_id),
                    defender,
                    &script,
                );
                assert_eq!(turn.landed_on(!user_is_player), expected, "{label}");
            }
        }
    }
}
