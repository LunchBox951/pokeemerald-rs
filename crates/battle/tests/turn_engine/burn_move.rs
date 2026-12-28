//! `BattleScript_EffectWillOWisp` (`data/battle_scripts_1.s:2174-2189`):
//! Will-O-Wisp as a direct primary burn, driven through real turns with exact
//! RNG.
//!
//! The resolver's guard precedence is pinned inside `battle::burn_move`; what
//! is pinned **here** is the wiring only a turn can show: PP spending, the
//! same-turn burn residual, the Flash Fire latch reached through Trace, the
//! move-end Synchronize reflection, and the landed-move history of each exit.
//!
//! Every fixture pins stats: 80 HP, Speed 20 for the burn user and Speed 10
//! for the target (so there is no speed-tie draw), and the user's partner uses
//! Splash, which draws nothing. A turn then draws the battle-start turn number,
//! the turn-start number, the wild enemy's slot selection, and the move's
//! single accuracy draw: `[0, 0, 0, accuracy]`.

use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Stats, Status1};

use crate::common::{max_iv_mon, SequenceRng};

const WILL_O_WISP: MoveId = MoveId::WILL_O_WISP;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
/// `SPECIES_VULPIX`: Fire, Flash Fire.
const VULPIX: u16 = 37;
/// `SPECIES_PORYGON`: Normal, Trace.
const PORYGON: u16 = 137;
/// `SPECIES_WURMPLE`: Shield Dust.
const WURMPLE: u16 = 290;
/// `SPECIES_RALTS`: Synchronize.
const RALTS: u16 = 392;
/// `SPECIES_DUNSPARCE`: Serene Grace in its primary ability slot.
const DUNSPARCE: u16 = 206;

const HP: u32 = 80;
/// One eighth of [`HP`], the ordinary poison and burn residual.
const EIGHTH: u32 = 10;
const USER_SPEED: u32 = 20;
const TARGET_SPEED: u32 = 10;
const SLOW_USER_SPEED: u32 = 5;

/// Accuracy draws on each side of the 75 threshold (`draw % 100 + 1 <= 75`).
const LAST_HIT: u16 = 74;
const FIRST_MISS: u16 = 75;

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
    fixture(dex, species, vec![WILL_O_WISP], USER_SPEED)
}

/// A user slower than its target, so the target's own Splash move-end (which
/// targets the target itself) runs before the burn move's.
fn slow_user(dex: &Dex, species: u16) -> BattlePokemon {
    fixture(dex, species, vec![WILL_O_WISP], SLOW_USER_SPEED)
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
    burn_user: BattlePokemon,
    burn_target: BattlePokemon,
    script: &[u16],
) -> Turn {
    let (player, enemy) = if user_is_player {
        (burn_user, burn_target)
    } else {
        (burn_target, burn_user)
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

fn burn_tick(by_player: bool) -> BattleEvent {
    BattleEvent::HurtByBurn {
        by_player,
        damage: EIGHTH,
    }
}

fn pp_of(mon: &BattlePokemon) -> u8 {
    mon.moves()[0].pp
}

fn pp_full() -> u8 {
    Dex::new().move_data(WILL_O_WISP).unwrap().pp
}

/// The events of a turn on which the user's move produced `move_events`, the
/// target then splashed, and `residual` closed the turn.
fn turn_events(
    user_is_player: bool,
    move_events: Vec<BattleEvent>,
    residual: Vec<BattleEvent>,
) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, WILL_O_WISP)];
    events.extend(move_events);
    events.extend(splash_turn(!user_is_player));
    events.extend(residual);
    events
}

fn burned(by_player: bool) -> BattleEvent {
    BattleEvent::Burned {
        by_player,
        move_id: WILL_O_WISP,
    }
}

#[test]
fn a_landed_will_o_wisp_burns_the_target_and_ticks_in_the_same_turn() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            target(&dex, ZIGZAGOON),
            &[0, 0, 0, LAST_HIT],
        );
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![burned(user_is_player)],
                vec![burn_tick(!user_is_player)],
            ),
            "user_is_player={user_is_player}"
        );
        assert_eq!(turn.side(!user_is_player).status1(), Status1::Burned);
        assert_eq!(turn.side(!user_is_player).current_hp(), HP - EIGHTH);
        assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
        assert_eq!(turn.side(user_is_player).current_hp(), HP);
        assert_eq!(pp_of(turn.side(user_is_player)), pp_full() - 1);
        assert_eq!(turn.rng.draws(), 4, "exactly one accuracy draw");
    }
}

#[test]
fn accuracy_is_75_and_a_miss_still_spends_pp() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            target(&dex, ZIGZAGOON),
            &[0, 0, 0, FIRST_MISS],
        );
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![BattleEvent::Missed {
                    by_player: user_is_player,
                    move_id: WILL_O_WISP,
                }],
                vec![],
            ),
            "user_is_player={user_is_player}"
        );
        assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
        assert_eq!(turn.side(!user_is_player).current_hp(), HP);
        assert_eq!(pp_of(turn.side(user_is_player)), pp_full() - 1);
        assert_eq!(turn.rng.draws(), 4);
    }
}

#[test]
fn shield_dust_does_not_block_the_primary_burn() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let defender = target(&dex, WURMPLE);
        assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            defender,
            &[0, 0, 0, LAST_HIT],
        );
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![burned(user_is_player)],
                vec![burn_tick(!user_is_player)],
            )
        );
        assert_eq!(turn.side(!user_is_player).status1(), Status1::Burned);
    }
}

#[test]
fn serene_grace_changes_neither_the_threshold_nor_the_draw_count() {
    for user_is_player in [true, false] {
        for (draw, lands) in [(LAST_HIT, true), (FIRST_MISS, false)] {
            let dex = Dex::new();
            let burn_user = user(&dex, DUNSPARCE);
            assert_eq!(burn_user.ability(), AbilityId::SERENE_GRACE);
            let turn = run(
                dex.clone(),
                user_is_player,
                burn_user,
                target(&dex, ZIGZAGOON),
                &[0, 0, 0, draw],
            );
            let label = format!("user_is_player={user_is_player} draw={draw}");
            if lands {
                assert_eq!(
                    turn.side(!user_is_player).status1(),
                    Status1::Burned,
                    "{label}"
                );
            } else {
                assert_eq!(
                    turn.side(!user_is_player).status1(),
                    Status1::Healthy,
                    "{label}"
                );
            }
            assert_eq!(turn.rng.draws(), 4, "{label}");
        }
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
    assert_eq!(pp_of(turn.side(user_is_player)), pp_full() - 1, "{label}");
}

#[test]
fn an_already_burned_target_is_named_before_any_draw() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let mut defender = target(&dex, ZIGZAGOON);
        defender.set_status1(Status1::Burned);
        assert_guard(
            user_is_player,
            defender,
            BattleEvent::AlreadyBurned {
                by_player: user_is_player,
                move_id: WILL_O_WISP,
            },
            vec![burn_tick(!user_is_player)],
        );
    }
}

#[test]
fn a_fire_target_is_unaffected_and_a_native_flash_fire_holder_does_not_activate() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let defender = target(&dex, VULPIX);
        assert_eq!(defender.ability(), AbilityId::FLASH_FIRE);
        assert_guard(
            user_is_player,
            defender,
            BattleEvent::NoEffect {
                by_player: user_is_player,
                move_id: WILL_O_WISP,
            },
            vec![],
        );
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RATTATA),
            target(&dex, VULPIX),
            &[0, 0, 0],
        );
        assert!(!turn.side(!user_is_player).volatiles().flash_fire);
    }
}

#[test]
fn water_veil_protects_the_target_by_name() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let defender = target(&dex, SpeciesId::GOLDEEN.0).with_ability_slot(1);
        assert_eq!(defender.ability(), AbilityId::WATER_VEIL);
        assert_guard(
            user_is_player,
            defender,
            BattleEvent::WaterVeilProtected {
                by_player: user_is_player,
                move_id: WILL_O_WISP,
            },
            vec![],
        );
    }
}

#[test]
fn another_primary_status_fails_generically() {
    for user_is_player in [true, false] {
        for (status, residual_damage) in [
            (Status1::Poisoned, EIGHTH),
            (Status1::BadPoisoned { counter: 0 }, HP / 16),
        ] {
            let dex = Dex::new();
            let mut defender = target(&dex, ZIGZAGOON);
            defender.set_status1(status);
            let residual = vec![BattleEvent::HurtByPoison {
                by_player: !user_is_player,
                damage: residual_damage,
            }];
            assert_guard(
                user_is_player,
                defender,
                BattleEvent::ButItFailed {
                    by_player: user_is_player,
                    move_id: WILL_O_WISP,
                },
                residual,
            );
        }
    }
}

#[test]
fn synchronize_reflects_the_burn_once_without_recursion() {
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
        assert_eq!(
            turn.events,
            turn_events(
                user_is_player,
                vec![
                    burned(user_is_player),
                    BattleEvent::BurnedBySynchronize {
                        by_player: user_is_player,
                        move_id: WILL_O_WISP,
                    },
                ],
                // The faster burn user ticks first.
                vec![burn_tick(user_is_player), burn_tick(!user_is_player)],
            ),
            "user_is_player={user_is_player}"
        );
        assert_eq!(turn.side(!user_is_player).status1(), Status1::Burned);
        assert_eq!(turn.side(user_is_player).status1(), Status1::Burned);
        assert_eq!(turn.side(user_is_player).current_hp(), HP - EIGHTH);
        assert_eq!(turn.rng.draws(), 4, "the reflection draws nothing");
    }
}

#[test]
fn two_synchronize_holders_reflect_exactly_once() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let turn = run(
            dex.clone(),
            user_is_player,
            user(&dex, RALTS),
            target(&dex, RALTS),
            &[0, 0, 0, 0],
        );
        let reflections = turn
            .events
            .iter()
            .filter(|event| matches!(event, BattleEvent::BurnedBySynchronize { .. }))
            .count();
        assert_eq!(reflections, 1, "user_is_player={user_is_player}");
        assert_eq!(turn.rng.draws(), 4);
    }
}

#[test]
fn a_synchronize_user_is_not_reflected_by_its_own_burn() {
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
                vec![burned(user_is_player)],
                vec![burn_tick(!user_is_player)],
            )
        );
        assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
    }
}

#[test]
fn a_protected_or_statused_original_attacker_blocks_only_the_reflection() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
        let water_veil_user = user(&dex, SpeciesId::GOLDEEN.0).with_ability_slot(1);
        assert_eq!(water_veil_user.ability(), AbilityId::WATER_VEIL);
        let mut poisoned_user = user(&dex, RATTATA);
        poisoned_user.set_status1(Status1::Poisoned);
        let cases = [
            (
                water_veil_user,
                Some(BattleEvent::SynchronizeWaterVeilProtected {
                    by_player: user_is_player,
                    move_id: WILL_O_WISP,
                }),
                Status1::Healthy,
            ),
            (
                user(&dex, VULPIX),
                Some(BattleEvent::SynchronizeFireTypeProtected {
                    by_player: user_is_player,
                    move_id: WILL_O_WISP,
                }),
                Status1::Healthy,
            ),
            (poisoned_user, None, Status1::Poisoned),
        ];
        for (burn_user, reflection, user_status) in cases {
            let label = format!("user_is_player={user_is_player} {:?}", burn_user.species());
            let mut move_events = vec![burned(user_is_player)];
            move_events.extend(reflection);
            let mut residual = Vec::new();
            if user_status == Status1::Poisoned {
                residual.push(BattleEvent::HurtByPoison {
                    by_player: user_is_player,
                    damage: EIGHTH,
                });
            }
            residual.push(burn_tick(!user_is_player));
            let turn = run(
                dex.clone(),
                user_is_player,
                burn_user,
                target(&dex, RALTS),
                &[0, 0, 0, 0],
            );
            assert_eq!(
                turn.events,
                turn_events(user_is_player, move_events, residual),
                "{label}"
            );
            assert_eq!(turn.side(!user_is_player).status1(), Status1::Burned);
            assert_eq!(turn.side(user_is_player).status1(), user_status, "{label}");
            assert_eq!(turn.rng.draws(), 4, "{label}");
        }
    }
}

#[test]
fn an_asleep_user_is_cancelled_before_pp_or_accuracy() {
    for user_is_player in [true, false] {
        let dex = Dex::new();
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
            "{:?}",
            turn.events
        );
        assert!(!turn.events.iter().any(
            |event| matches!(event, BattleEvent::UsedMove { move_id, .. } if *move_id == WILL_O_WISP)
        ));
        assert_eq!(pp_of(turn.side(user_is_player)), pp_full());
        assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
    }
}

/// `MOVEEND_UPDATE_LAST_MOVES` records on the target whether the move landed:
/// the already-burned exit sets no result flag, while a miss, a type no-effect
/// and the generic failure mark the move unavailable.
#[test]
fn the_landed_move_history_follows_each_exit() {
    for user_is_player in [true, false] {
        let landed = LastLandedMove::Move(WILL_O_WISP);
        let unavailable = LastLandedMove::Unavailable;
        let dex = Dex::new();
        let mut already_burned = target(&dex, ZIGZAGOON);
        already_burned.set_status1(Status1::Burned);
        let mut poisoned = target(&dex, ZIGZAGOON);
        poisoned.set_status1(Status1::Poisoned);
        let water_veil = target(&dex, SpeciesId::GOLDEEN.0).with_ability_slot(1);
        let cases = [
            (target(&dex, ZIGZAGOON), Some(LAST_HIT), landed),
            (target(&dex, ZIGZAGOON), Some(FIRST_MISS), unavailable),
            (already_burned, None, landed),
            (water_veil, None, landed),
            (target(&dex, VULPIX), None, unavailable),
            (poisoned, None, unavailable),
        ];
        for (defender, accuracy_draw, expected) in cases {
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

mod flash_fire {
    use super::*;

    /// A Trace holder that copies Flash Fire from the Vulpix user.
    fn tracer(dex: &Dex, status: Status1) -> BattlePokemon {
        let mut holder = fixture(dex, PORYGON, vec![SPLASH], TARGET_SPEED);
        assert_eq!(holder.native_ability(), AbilityId::TRACE);
        holder.set_status1(status);
        holder
    }

    fn setup(
        dex: &Dex,
        user_is_player: bool,
        status: Status1,
        script: &[u16],
    ) -> (Battle, SequenceRng) {
        let burn_user = user(dex, VULPIX);
        let (player, enemy) = if user_is_player {
            (burn_user, tracer(dex, status))
        } else {
            (tracer(dex, status), burn_user)
        };
        let mut rng = SequenceRng::new(script.iter().copied());
        let battle = Battle::new(dex.clone(), player, enemy, false, None, &mut rng).unwrap();
        (battle, rng)
    }

    fn side(battle: &Battle, is_player: bool) -> &BattlePokemon {
        if is_player {
            battle.player()
        } else {
            battle.enemy()
        }
    }

    #[test]
    fn a_traced_flash_fire_holder_absorbs_a_landed_attempt_without_burning() {
        for user_is_player in [true, false] {
            let dex = Dex::new();
            let (mut battle, mut rng) = setup(
                &dex,
                user_is_player,
                Status1::Healthy,
                &[0, 0, 0, LAST_HIT, 0, 0, LAST_HIT],
            );
            let holder = !user_is_player;
            assert_eq!(side(&battle, holder).ability(), AbilityId::FLASH_FIRE);

            let first = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();
            let mut expected = vec![BattleEvent::TracedAbility {
                by_player: holder,
                ability: AbilityId::FLASH_FIRE,
            }];
            expected.extend(turn_events(
                user_is_player,
                vec![BattleEvent::FlashFireAbsorbed {
                    by_player: user_is_player,
                    move_id: WILL_O_WISP,
                    boosted: true,
                }],
                vec![],
            ));
            assert_eq!(first, expected, "user_is_player={user_is_player}");
            assert_eq!(side(&battle, holder).status1(), Status1::Healthy);
            assert_eq!(side(&battle, holder).current_hp(), HP);
            assert!(side(&battle, holder).volatiles().flash_fire);
            assert_eq!(pp_of(side(&battle, user_is_player)), pp_full() - 1);
            assert_eq!(rng.draws(), 4);

            let second = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();
            assert_eq!(
                second,
                turn_events(
                    user_is_player,
                    vec![BattleEvent::FlashFireAbsorbed {
                        by_player: user_is_player,
                        move_id: WILL_O_WISP,
                        boosted: false,
                    }],
                    vec![],
                )
            );
            assert!(side(&battle, holder).volatiles().flash_fire);
            assert_eq!(pp_of(side(&battle, user_is_player)), pp_full() - 2);
            rng.assert_exhausted();
            assert_eq!(rng.draws(), 7);
        }
    }

    #[test]
    fn a_missed_attempt_does_not_set_the_latch() {
        for user_is_player in [true, false] {
            let dex = Dex::new();
            let (mut battle, mut rng) = setup(
                &dex,
                user_is_player,
                Status1::Healthy,
                &[0, 0, 0, FIRST_MISS],
            );
            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();
            assert!(events
                .iter()
                .any(|event| matches!(event, BattleEvent::Missed { .. })));
            assert!(!side(&battle, !user_is_player).volatiles().flash_fire);
            rng.assert_exhausted();
            assert_eq!(rng.draws(), 4);
        }
    }

    #[test]
    fn an_earlier_guard_exit_does_not_set_the_latch() {
        for user_is_player in [true, false] {
            for status in [Status1::Burned, Status1::Poisoned] {
                let dex = Dex::new();
                let (mut battle, mut rng) = setup(&dex, user_is_player, status, &[0, 0, 0]);
                let events = battle
                    .take_turn(PlayerAction::UseMove(0), &mut rng)
                    .unwrap();
                assert!(
                    !events
                        .iter()
                        .any(|event| matches!(event, BattleEvent::FlashFireAbsorbed { .. })),
                    "{status:?}: {events:?}"
                );
                assert!(!side(&battle, !user_is_player).volatiles().flash_fire);
                rng.assert_exhausted();
                assert_eq!(rng.draws(), 3, "{status:?}: no move-stage draw");
            }
        }
    }
}
