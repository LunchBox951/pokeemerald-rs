//! `BattleScript_EffectToxic` (`data/battle_scripts_1.s:686-705`): Toxic,
//! driven through real turns with exact RNG.
//!
//! The resolver's guard precedence is pinned inside `battle::toxic_move`; what
//! is pinned **here** is the wiring only a turn can show: PP spending, the
//! fresh bad poison and its same-turn residual, the move-end Synchronize
//! reflection (ordinary poison, never bad poison) and the landed-move history
//! of each exit.
//!
//! Every fixture pins stats: 80 HP, Speed 20 for the Toxic user and Speed 10
//! for the target (so there is no speed-tie draw), and the user's partner uses
//! Splash, which draws nothing. A turn then draws the battle-start turn
//! number, the turn-start number, the wild enemy's slot selection, and Toxic's
//! single accuracy draw: `[0, 0, 0, accuracy]`.

use assets::{AbilityId, MoveId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Stats, Status1};

use crate::common::{max_iv_mon, SequenceRng};

const TOXIC: MoveId = MoveId::TOXIC;
const SPLASH: MoveId = MoveId::SPLASH;

/// `SPECIES_RATTATA`: an ordinary Normal-type Toxic user.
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
/// One eighth of [`HP`], the ordinary poison residual.
const EIGHTH: u32 = 10;
/// One sixteenth of [`HP`], the first bad-poison residual (counter 1).
const SIXTEENTH: u32 = 5;
const USER_SPEED: u32 = 20;
const TARGET_SPEED: u32 = 10;
const SLOW_USER_SPEED: u32 = 5;

/// Toxic's accuracy is 85: `draw % 100 + 1 <= accuracy`.
const LAST_HIT: u16 = 84;
const FIRST_MISS: u16 = 85;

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

fn user(dex: &Dex, species: u16) -> BattlePokemon {
    fixture(dex, species, vec![TOXIC], USER_SPEED)
}

/// A Toxic user slower than its target, so the target's own Splash move-end
/// runs before Toxic's.
fn slow_user(dex: &Dex, species: u16) -> BattlePokemon {
    fixture(dex, species, vec![TOXIC], SLOW_USER_SPEED)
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
    toxic_user: BattlePokemon,
    toxic_target: BattlePokemon,
    script: &[u16],
) -> Turn {
    let (player, enemy) = if user_is_player {
        (toxic_user, toxic_target)
    } else {
        (toxic_target, toxic_user)
    };
    let mut rng = SequenceRng::new(script.iter().copied());
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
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

fn badly_poisoned(by_player: bool) -> BattleEvent {
    BattleEvent::BadlyPoisoned {
        by_player,
        move_id: TOXIC,
    }
}

/// The events of a turn on which the Toxic user's move produced `move_events`,
/// the target then splashed, and `residual` closed the turn.
fn turn_events(
    user_is_player: bool,
    move_events: Vec<BattleEvent>,
    residual: Vec<BattleEvent>,
) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, TOXIC)];
    events.extend(move_events);
    events.extend(splash_turn(!user_is_player));
    events.extend(residual);
    events
}

#[test]
fn a_landed_toxic_writes_fresh_bad_poison_and_ticks_in_the_same_turn() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let pp = dex.move_data(TOXIC).unwrap().pp;
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            target(&dex, ZIGZAGOON),
            &[0, 0, 0, LAST_HIT],
        );
        let label = format!("user_is_player={user_is_player}");

        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![badly_poisoned(user_is_player)],
                vec![hurt(!user_is_player, SIXTEENTH)],
            ),
            "{label}"
        );
        assert_eq!(
            turn.side(!user_is_player).status1(),
            Status1::BadPoisoned { counter: 0 },
            "{label}: the stored word's counter stays at zero"
        );
        assert_eq!(
            turn.side(!user_is_player).current_hp(),
            HP - SIXTEENTH,
            "{label}"
        );
        assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
        assert_eq!(turn.side(user_is_player).current_hp(), HP);
        assert_eq!(pp_of(turn.side(user_is_player)), pp - 1, "{label}");
        assert_eq!(turn.rng.draws(), 4, "{label}: exactly one accuracy draw");
    }
}

/// The live counter starts at zero, so the second turn's residual is the
/// second step of the ramp and a re-cast is the already-poisoned exit.
#[test]
fn the_bad_poison_ramp_starts_from_zero_and_a_recast_is_refused() {
    let dex = Dex::new();
    let (player, enemy) = (user(&dex, RATTATA), target(&dex, ZIGZAGOON));
    let mut rng = SequenceRng::new([0, 0, 0, LAST_HIT]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(battle.enemy().current_hp(), HP - SIXTEENTH);

    // The turn-start number and the wild enemy's slot selection only: the
    // refused recast draws no accuracy value.
    let mut rng = SequenceRng::new([0, 0]);
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(
        events,
        turn_events(
            true,
            vec![BattleEvent::AlreadyPoisoned {
                by_player: true,
                move_id: TOXIC,
            }],
            vec![hurt(false, 2 * SIXTEENTH)],
        )
    );
    assert_eq!(
        battle.enemy().status1(),
        Status1::BadPoisoned { counter: 0 },
        "the residual never rewrites the stored word"
    );
    assert_eq!(battle.enemy().current_hp(), HP - 3 * SIXTEENTH);
}

#[test]
fn toxic_misses_at_85_and_still_spends_pp() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let pp = dex.move_data(TOXIC).unwrap().pp;
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            target(&dex, ZIGZAGOON),
            &[0, 0, 0, FIRST_MISS],
        );
        let label = format!("user_is_player={user_is_player}");
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![BattleEvent::Missed {
                    by_player: user_is_player,
                    move_id: TOXIC,
                }],
                vec![],
            ),
            "{label}"
        );
        assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
        assert_eq!(turn.side(!user_is_player).current_hp(), HP);
        assert_eq!(pp_of(turn.side(user_is_player)), pp - 1, "{label}");
        assert_eq!(turn.rng.draws(), 4, "{label}");
    }
}

#[test]
fn a_poison_type_user_still_rolls_accuracy() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let hit = run(
            dex.clone(),
            user_is_player,
            user(&dex, BULBASAUR),
            target(&dex, ZIGZAGOON),
            &[0, 0, 0, LAST_HIT],
        );
        assert_eq!(
            hit.side(!user_is_player).status1(),
            Status1::BadPoisoned { counter: 0 }
        );
        let miss = run(
            dex.clone(),
            user_is_player,
            user(&dex, BULBASAUR),
            target(&dex, ZIGZAGOON),
            &[0, 0, 0, FIRST_MISS],
        );
        assert_eq!(miss.side(!user_is_player).status1(), Status1::Healthy);
        assert_eq!(miss.rng.draws(), 4, "the miss drew once, not zero times");
    }
}

#[test]
fn shield_dust_does_not_block_the_primary_bad_poison() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let defender = target(&dex, WURMPLE);
        assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            defender,
            &[0, 0, 0, 0],
        );
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![badly_poisoned(user_is_player)],
                vec![hurt(!user_is_player, SIXTEENTH)],
            ),
            "user_is_player={user_is_player}"
        );
    }
}

/// An early guard draws no move RNG: the turn consumes only its three setup
/// draws, and the move still spends its PP.
fn assert_guard(
    user_is_player: bool,
    defender: BattlePokemon,
    guard_event: BattleEvent,
    residual: Vec<BattleEvent>,
) {
    let dex = Dex::new();
    let pp = dex.move_data(TOXIC).unwrap().pp;
    let before = defender.status1();
    let turn = run(
        dex.clone(),
        user_is_player,
        user(&dex, RATTATA),
        defender,
        &[0, 0, 0],
    );
    let label = format!("user_is_player={user_is_player} {guard_event:?}");
    assert_eq!(
        turn.events,
        turn_events(user_is_player, vec![guard_event], residual),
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
        let dex = Dex::new();
        let defender = target(&dex, ZANGOOSE);
        assert_eq!(defender.ability(), AbilityId::IMMUNITY);
        assert_guard(
            user_is_player,
            defender,
            BattleEvent::ImmunityProtected {
                by_player: user_is_player,
                move_id: TOXIC,
            },
            vec![],
        );
    }
}

#[test]
fn poison_and_steel_types_are_unaffected() {
    for user_is_player in [true, false] {
        for species in [BULBASAUR, MAGNEMITE] {
            let dex = Dex::new();
            assert_guard(
                user_is_player,
                target(&dex, species),
                BattleEvent::NoEffect {
                    by_player: user_is_player,
                    move_id: TOXIC,
                },
                vec![],
            );
        }
    }
}

#[test]
fn an_already_poisoned_target_is_named_before_any_draw() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let mut ordinary = target(&dex, ZIGZAGOON);
        ordinary.set_status1(Status1::Poisoned);
        assert_guard(
            user_is_player,
            ordinary,
            BattleEvent::AlreadyPoisoned {
                by_player: user_is_player,
                move_id: TOXIC,
            },
            vec![hurt(!user_is_player, EIGHTH)],
        );

        let mut bad = target(&dex, ZIGZAGOON);
        bad.set_status1(Status1::BadPoisoned { counter: 0 });
        assert_guard(
            user_is_player,
            bad,
            BattleEvent::AlreadyPoisoned {
                by_player: user_is_player,
                move_id: TOXIC,
            },
            vec![hurt(!user_is_player, SIXTEENTH)],
        );
    }
}

#[test]
fn another_primary_status_fails_generically_even_on_a_poison_or_steel_type() {
    for user_is_player in [true, false] {
        for species in [ZIGZAGOON, BULBASAUR, MAGNEMITE] {
            let dex = Dex::new();
            let mut burned = target(&dex, species);
            burned.set_status1(Status1::Burned);
            assert_guard(
                user_is_player,
                burned,
                BattleEvent::ButItFailed {
                    by_player: user_is_player,
                    move_id: TOXIC,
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
fn synchronize_reflects_ordinary_poison_once_without_recursion() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let defender = target(&dex, RALTS);
        assert_eq!(defender.ability(), AbilityId::SYNCHRONIZE);
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            defender,
            &[0, 0, 0, 0],
        );
        let label = format!("user_is_player={user_is_player}");
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![
                    badly_poisoned(user_is_player),
                    BattleEvent::PoisonedBySynchronize {
                        by_player: user_is_player,
                        move_id: TOXIC,
                    },
                ],
                // The faster Toxic user ticks first, at the ordinary rate.
                vec![
                    hurt(user_is_player, EIGHTH),
                    hurt(!user_is_player, SIXTEENTH)
                ],
            ),
            "{label}"
        );
        assert_eq!(
            turn.side(!user_is_player).status1(),
            Status1::BadPoisoned { counter: 0 }
        );
        assert_eq!(
            turn.side(user_is_player).status1(),
            Status1::Poisoned,
            "{label}: reflected as ordinary poison"
        );
        assert_eq!(turn.rng.draws(), 4, "{label}: the reflection draws nothing");
    }
}

#[test]
fn a_synchronize_holder_that_uses_toxic_is_not_reflected_onto_itself() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RALTS),
            target(&dex, ZIGZAGOON),
            &[0, 0, 0, 0],
        );
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![badly_poisoned(user_is_player)],
                vec![hurt(!user_is_player, SIXTEENTH)],
            ),
            "user_is_player={user_is_player}"
        );
        assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
    }
}

#[test]
fn a_protected_or_statused_original_attacker_blocks_only_the_reflection() {
    for user_is_player in [true, false] {
        let cases: [(u16, Option<Status1>, Option<BattleEvent>); 4] = [
            (
                ZANGOOSE,
                None,
                Some(BattleEvent::SynchronizeImmunityProtected {
                    by_player: user_is_player,
                    move_id: TOXIC,
                }),
            ),
            (
                BULBASAUR,
                None,
                Some(BattleEvent::SynchronizePoisonOrSteelTypeProtected {
                    by_player: user_is_player,
                    move_id: TOXIC,
                }),
            ),
            (
                MAGNEMITE,
                None,
                Some(BattleEvent::SynchronizePoisonOrSteelTypeProtected {
                    by_player: user_is_player,
                    move_id: TOXIC,
                }),
            ),
            (RATTATA, Some(Status1::Burned), None),
        ];
        for (species, status, reflection) in cases {
            let dex = Dex::new();
            let mut toxic_user = user(&dex, species);
            if let Some(status) = status {
                toxic_user.set_status1(status);
            }
            let turn = run(
                dex.clone(),
                user_is_player,
                toxic_user,
                target(&dex, RALTS),
                &[0, 0, 0, 0],
            );
            let label = format!("user_is_player={user_is_player} {species}");

            let mut move_events = vec![badly_poisoned(user_is_player)];
            move_events.extend(reflection);
            // A pre-burned attacker still ticks on its own.
            let mut residual = Vec::new();
            if status.is_some() {
                residual.push(BattleEvent::HurtByBurn {
                    by_player: user_is_player,
                    damage: EIGHTH,
                });
            }
            residual.push(hurt(!user_is_player, SIXTEENTH));
            assert_eq!(
                turn.events,
                turn_events(user_is_player, move_events, residual),
                "{label}"
            );
            assert_eq!(
                turn.side(!user_is_player).status1(),
                Status1::BadPoisoned { counter: 0 }
            );
            assert_eq!(
                turn.side(user_is_player).status1(),
                status.unwrap_or(Status1::Healthy),
                "{label}"
            );
        }
    }
}

#[test]
fn an_asleep_user_is_cancelled_before_pp_or_accuracy() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let pp = dex.move_data(TOXIC).unwrap().pp;
        let mut sleeper = user(&dex, RATTATA);
        sleeper.set_status1(Status1::Asleep { turns: 2 });
        let turn = run(
            dex.clone(),
            user_is_player,
            sleeper,
            target(&dex, ZIGZAGOON),
            &[0, 0, 0],
        );
        assert!(
            matches!(turn.events[0], BattleEvent::FastAsleep { .. }),
            "user_is_player={user_is_player}: {:?}",
            turn.events
        );
        assert_eq!(pp_of(turn.side(user_is_player)), pp);
        assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
    }
}

/// `MOVEEND_UPDATE_LAST_MOVES` records on the target whether the move landed:
/// the Immunity and already-poisoned exits set no result flag, while a miss, a
/// type no-effect and the generic failure mark the move unavailable.
#[test]
fn the_landed_move_history_follows_each_exit() {
    for user_is_player in [true, false] {
        let landed = LastLandedMove::Move(TOXIC);
        let unavailable = LastLandedMove::Unavailable;
        let mut poisoned = target(&Dex::new(), ZIGZAGOON);
        poisoned.set_status1(Status1::Poisoned);
        let mut burned = target(&Dex::new(), ZIGZAGOON);
        burned.set_status1(Status1::Burned);
        let cases = [
            (target(&Dex::new(), ZIGZAGOON), Some(LAST_HIT), landed),
            (
                target(&Dex::new(), ZIGZAGOON),
                Some(FIRST_MISS),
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
                "user_is_player={user_is_player} {:?} {:?}",
                defender.species(),
                defender.status1()
            );
            let script: Vec<u16> = [0, 0, 0].into_iter().chain(accuracy_draw).collect();
            let turn = run(
                dex.clone(),
                user_is_player,
                slow_user(&dex, RATTATA),
                defender,
                &script,
            );
            assert_eq!(turn.landed_on(!user_is_player), expected, "{label}");
        }
    }
}
