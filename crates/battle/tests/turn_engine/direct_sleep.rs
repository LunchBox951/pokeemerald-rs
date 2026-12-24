//! `BattleScript_EffectSleep` (`data/battle_scripts_1.s:284`-`:298`):
//! Hypnosis, Sing, Sleep Powder, Lovely Kiss, Spore and `GrassWhistle`, driven
//! through real turns with exact RNG.
//!
//! The guard order and the draw order are also pinned inside the move's own
//! module; what is pinned **here** is the wiring only a turn can show: PP
//! spending, the shared Soundproof block, the target's same-turn waking tick
//! and the exact draw count.
//!
//! Every fixture pins stats: 80 HP, Speed 20 for the sleep user and Speed 10
//! for the target (so there is no speed-tie draw), and the target uses Splash,
//! which draws nothing. A turn then draws the battle-start turn number, the
//! turn-start number, the wild enemy's slot selection, and the sleep move's
//! own draws: `[0, 0, 0, ..move draws]`. `run` asserts the stream is spent.

use assets::{AbilityId, MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, Stats, Status1};

use crate::common::{max_iv_mon, SequenceRng};

const SPLASH: MoveId = MoveId::SPLASH;
const HP: u32 = 80;
const USER_SPEED: u32 = 20;
const TARGET_SPEED: u32 = 10;
const SPLASH_PP: u8 = 40;
/// A neutral ordinary target and sleep user.
const ZIGZAGOON: SpeciesId = SpeciesId::ZIGZAGOON;
const RATTATA: SpeciesId = SpeciesId::RATTATA;

/// The construction, turn-start and wild-selection draws.
const OVERHEAD: [u16; 3] = [0, 0, 0];

/// Each move's accuracy, so `accuracy - 1` is the last roll that hits and
/// `accuracy` the first that misses (`roll % 100 + 1 <= accuracy`).
const MOVES: [(MoveId, u16); 6] = [
    (MoveId::HYPNOSIS, 60),
    (MoveId::SING, 55),
    (MoveId::SLEEP_POWDER, 75),
    (MoveId::LOVELY_KISS, 75),
    (MoveId::SPORE, 100),
    (MoveId::GRASS_WHISTLE, 55),
];

fn fixture(dex: &Dex, species: SpeciesId, moves: Vec<MoveId>, speed: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp: HP,
        attack: 100,
        defense: 100,
        speed,
        sp_attack: 100,
        sp_defense: 100,
    };
    max_iv_mon(dex, species.0, 5, moves).with_cached_stats(stats, HP)
}

fn user(dex: &Dex, move_id: MoveId) -> BattlePokemon {
    fixture(dex, RATTATA, vec![move_id], USER_SPEED)
}

fn target(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    fixture(dex, species, vec![SPLASH], TARGET_SPEED)
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
}

impl Turn {
    fn side(&self, is_player: bool) -> &BattlePokemon {
        if is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }
}

fn run(
    dex: &Dex,
    user_is_player: bool,
    sleep_user: BattlePokemon,
    sleep_target: BattlePokemon,
    draws: &[u16],
) -> Turn {
    let (player, enemy) = if user_is_player {
        (sleep_user, sleep_target)
    } else {
        (sleep_target, sleep_user)
    };
    let script: Vec<u16> = OVERHEAD.iter().chain(draws).copied().collect();
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex.clone(), player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Turn { battle, events }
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

fn fast_asleep(by_player: bool) -> BattleEvent {
    BattleEvent::FastAsleep {
        by_player,
        move_id: SPLASH,
    }
}

fn pp_of(mon: &BattlePokemon) -> u8 {
    mon.moves()[0].pp
}

fn move_pp(dex: &Dex, move_id: MoveId) -> u8 {
    dex.move_data(move_id).unwrap().pp
}

/// The events of a turn on which the user announced `move_id`, produced
/// `move_events`, and the target then acted as `target_events`.
fn turn_events(
    user_is_player: bool,
    move_id: MoveId,
    move_events: Vec<BattleEvent>,
    target_events: Vec<BattleEvent>,
) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, move_id)];
    events.extend(move_events);
    events.extend(target_events);
    events
}

fn inflicted(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::SleepInflicted { by_player, move_id }
}

#[test]
fn each_move_sleeps_an_ordinary_target_with_one_accuracy_and_one_duration_draw() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        for (move_id, accuracy) in MOVES {
            let turn = run(
                &dex,
                user_is_player,
                user(&dex, move_id),
                target(&dex, ZIGZAGOON),
                &[accuracy - 1, 3],
            );
            let label = format!("{move_id:?} user_is_player={user_is_player}");

            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![inflicted(user_is_player, move_id)],
                    vec![fast_asleep(!user_is_player)],
                ),
                "{label}"
            );
            // Duration five, minus the target's own action this turn.
            assert_eq!(
                turn.side(!user_is_player).status1(),
                Status1::Asleep { turns: 4 },
                "{label}"
            );
            assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
            assert_eq!(pp_of(turn.side(user_is_player)), move_pp(&dex, move_id) - 1);
            assert_eq!(pp_of(turn.side(!user_is_player)), SPLASH_PP, "{label}");
            for is_player in [true, false] {
                assert_eq!(turn.side(is_player).current_hp(), HP, "{label}");
            }
        }
    }
}

#[test]
fn the_first_missing_roll_ends_the_move_after_one_draw() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        for (move_id, accuracy) in MOVES.into_iter().filter(|(_, accuracy)| *accuracy < 100) {
            let turn = run(
                &dex,
                user_is_player,
                user(&dex, move_id),
                target(&dex, ZIGZAGOON),
                &[accuracy],
            );
            let label = format!("{move_id:?} user_is_player={user_is_player}");

            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![BattleEvent::Missed {
                        by_player: user_is_player,
                        move_id
                    }],
                    splash_turn(!user_is_player).to_vec(),
                ),
                "{label}"
            );
            assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
            assert_eq!(pp_of(turn.side(user_is_player)), move_pp(&dex, move_id) - 1);
            assert_eq!(pp_of(turn.side(!user_is_player)), SPLASH_PP - 1);
        }
    }
}

#[test]
fn spore_still_draws_accuracy_and_a_lowered_user_stage_can_miss_it() {
    let dex = Dex::new();
    let mut lowered = user(&dex, MoveId::SPORE);
    lowered.stages_mut().accuracy = StatStage::new(-1).unwrap();
    let turn = run(&dex, true, lowered, target(&dex, ZIGZAGOON), &[75]);
    assert_eq!(
        turn.events,
        turn_events(
            true,
            MoveId::SPORE,
            vec![BattleEvent::Missed {
                by_player: true,
                move_id: MoveId::SPORE
            }],
            splash_turn(false).to_vec(),
        )
    );
    assert_eq!(turn.side(false).status1(), Status1::Healthy);

    let mut lowered = user(&dex, MoveId::SPORE);
    lowered.stages_mut().accuracy = StatStage::new(-1).unwrap();
    let turn = run(&dex, true, lowered, target(&dex, ZIGZAGOON), &[74, 0]);
    assert_eq!(turn.side(false).status1(), Status1::Asleep { turns: 1 });
}

#[test]
fn the_duration_is_two_plus_the_low_two_bits_of_the_one_draw() {
    let dex = Dex::new();
    // The target's own action this turn takes one off every duration.
    for (raw, remaining) in [(0u16, 1u8), (1, 2), (2, 3), (3, 4), (4, 1), (65535, 4)] {
        let turn = run(
            &dex,
            true,
            user(&dex, MoveId::HYPNOSIS),
            target(&dex, ZIGZAGOON),
            &[0, raw],
        );
        assert_eq!(
            turn.side(false).status1(),
            Status1::Asleep { turns: remaining },
            "draw {raw}"
        );
    }
}

#[test]
fn early_bird_wakes_after_the_shorter_duration_and_an_ordinary_sleeper_does_not() {
    let dex = Dex::new();
    // Duration two: an ordinary target is on its last sleeping action, an
    // Early Bird holder has already woken and acts.
    let ordinary = run(
        &dex,
        true,
        user(&dex, MoveId::HYPNOSIS),
        target(&dex, ZIGZAGOON),
        &[0, 0],
    );
    assert_eq!(
        ordinary.events,
        turn_events(
            true,
            MoveId::HYPNOSIS,
            vec![inflicted(true, MoveId::HYPNOSIS)],
            vec![fast_asleep(false)],
        )
    );
    assert_eq!(ordinary.side(false).status1(), Status1::Asleep { turns: 1 });
    assert_eq!(pp_of(ordinary.side(false)), SPLASH_PP);

    let early_bird = run(
        &dex,
        true,
        user(&dex, MoveId::HYPNOSIS),
        target(&dex, SpeciesId::KANGASKHAN),
        &[0, 0],
    );
    assert_eq!(early_bird.side(false).ability(), AbilityId::EARLY_BIRD);
    assert_eq!(
        early_bird.events,
        turn_events(
            true,
            MoveId::HYPNOSIS,
            vec![inflicted(true, MoveId::HYPNOSIS)],
            [
                vec![BattleEvent::WokeUp { by_player: false }],
                splash_turn(false).to_vec()
            ]
            .concat(),
        )
    );
    assert_eq!(early_bird.side(false).status1(), Status1::Healthy);
    assert_eq!(pp_of(early_bird.side(false)), SPLASH_PP - 1);

    // Duration five: Early Bird counts down by two.
    let long = run(
        &dex,
        true,
        user(&dex, MoveId::HYPNOSIS),
        target(&dex, SpeciesId::KANGASKHAN),
        &[0, 3],
    );
    assert_eq!(long.side(false).status1(), Status1::Asleep { turns: 3 });
}

#[test]
fn soundproof_blocks_sing_and_grass_whistle_after_spending_pp_and_before_any_draw() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        for move_id in [MoveId::SING, MoveId::GRASS_WHISTLE] {
            let soundproof = target(&dex, SpeciesId::VOLTORB);
            assert_eq!(soundproof.ability(), AbilityId::SOUNDPROOF);
            let turn = run(&dex, user_is_player, user(&dex, move_id), soundproof, &[]);
            let label = format!("{move_id:?} user_is_player={user_is_player}");

            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![BattleEvent::SoundproofProtected {
                        by_player: user_is_player,
                        move_id
                    }],
                    splash_turn(!user_is_player).to_vec(),
                ),
                "{label}"
            );
            assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
            assert_eq!(pp_of(turn.side(user_is_player)), move_pp(&dex, move_id) - 1);
        }
    }
}

#[test]
fn soundproof_does_not_stop_the_moves_that_make_no_sound() {
    let dex = Dex::new();
    for move_id in [
        MoveId::HYPNOSIS,
        MoveId::SLEEP_POWDER,
        MoveId::LOVELY_KISS,
        MoveId::SPORE,
    ] {
        let turn = run(
            &dex,
            true,
            user(&dex, move_id),
            target(&dex, SpeciesId::VOLTORB),
            &[0, 3],
        );
        assert_eq!(
            turn.side(false).status1(),
            Status1::Asleep { turns: 4 },
            "{move_id:?}"
        );
    }
}

#[test]
fn soundproof_wins_over_an_existing_sleep_for_a_sound_move() {
    let dex = Dex::new();
    for move_id in [MoveId::SING, MoveId::GRASS_WHISTLE] {
        let mut sleeping = target(&dex, SpeciesId::VOLTORB);
        sleeping.set_status1(Status1::Asleep { turns: 3 });
        let turn = run(&dex, true, user(&dex, move_id), sleeping, &[]);
        assert_eq!(
            turn.events,
            turn_events(
                true,
                move_id,
                vec![BattleEvent::SoundproofProtected {
                    by_player: true,
                    move_id
                }],
                vec![fast_asleep(false)],
            ),
            "{move_id:?}"
        );
        assert_eq!(turn.side(false).status1(), Status1::Asleep { turns: 2 });
    }
}

#[test]
fn an_already_sleeping_target_is_not_redrawn_or_refreshed() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        for (move_id, _) in MOVES {
            let mut sleeping = target(&dex, ZIGZAGOON);
            sleeping.set_status1(Status1::Asleep { turns: 3 });
            let turn = run(&dex, user_is_player, user(&dex, move_id), sleeping, &[]);
            let label = format!("{move_id:?} user_is_player={user_is_player}");

            // A sound move against a non-Soundproof sleeper reaches the script.
            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![BattleEvent::AlreadyAsleep {
                        by_player: user_is_player,
                        move_id
                    }],
                    vec![fast_asleep(!user_is_player)],
                ),
                "{label}"
            );
            assert_eq!(
                turn.side(!user_is_player).status1(),
                Status1::Asleep { turns: 2 },
                "{label}"
            );
            assert_eq!(pp_of(turn.side(user_is_player)), move_pp(&dex, move_id) - 1);
            assert_eq!(pp_of(turn.side(!user_is_player)), SPLASH_PP, "{label}");
        }
    }
}

#[test]
fn insomnia_and_vital_spirit_stop_every_move_before_any_draw() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        for (species, ability) in [
            (SpeciesId::HOOTHOOT, AbilityId::INSOMNIA),
            (SpeciesId::MANKEY, AbilityId::VITAL_SPIRIT),
        ] {
            for (move_id, _) in MOVES {
                let guarded = target(&dex, species);
                assert_eq!(guarded.ability(), ability);
                let turn = run(&dex, user_is_player, user(&dex, move_id), guarded, &[]);
                let label = format!("{move_id:?} {ability:?} user_is_player={user_is_player}");

                assert_eq!(
                    turn.events,
                    turn_events(
                        user_is_player,
                        move_id,
                        vec![BattleEvent::SleepAbilityProtected {
                            by_player: user_is_player,
                            move_id,
                            ability
                        }],
                        splash_turn(!user_is_player).to_vec(),
                    ),
                    "{label}"
                );
                assert_eq!(turn.side(!user_is_player).status1(), Status1::Healthy);
                assert_eq!(pp_of(turn.side(user_is_player)), move_pp(&dex, move_id) - 1);
            }
        }
    }
}

#[test]
fn the_sleep_ability_wins_over_another_primary_status() {
    let dex = Dex::new();
    let mut burned = target(&dex, SpeciesId::HOOTHOOT);
    burned.set_status1(Status1::Burned);
    let turn = run(&dex, true, user(&dex, MoveId::HYPNOSIS), burned, &[]);
    assert_eq!(
        turn.events,
        turn_events(
            true,
            MoveId::HYPNOSIS,
            vec![BattleEvent::SleepAbilityProtected {
                by_player: true,
                move_id: MoveId::HYPNOSIS,
                ability: AbilityId::INSOMNIA
            }],
            [
                splash_turn(false).to_vec(),
                vec![BattleEvent::HurtByBurn {
                    by_player: false,
                    damage: 10
                }]
            ]
            .concat(),
        )
    );
    assert_eq!(turn.side(false).status1(), Status1::Burned);
}

#[test]
fn another_primary_status_fails_the_move_before_accuracy() {
    let dex = Dex::new();
    let residual = |status: Status1| match status {
        Status1::Burned => vec![BattleEvent::HurtByBurn {
            by_player: false,
            damage: 10,
        }],
        Status1::Poisoned => vec![BattleEvent::HurtByPoison {
            by_player: false,
            damage: 10,
        }],
        _ => unreachable!("only residual statuses are driven here"),
    };
    for status in [Status1::Burned, Status1::Poisoned] {
        for (move_id, _) in MOVES {
            let mut ill = target(&dex, ZIGZAGOON);
            ill.set_status1(status);
            let turn = run(&dex, true, user(&dex, move_id), ill, &[]);

            assert_eq!(
                turn.events,
                turn_events(
                    true,
                    move_id,
                    vec![BattleEvent::ButItFailed {
                        by_player: true,
                        move_id
                    }],
                    [splash_turn(false).to_vec(), residual(status)].concat(),
                ),
                "{move_id:?} {status:?}"
            );
            assert_eq!(turn.side(false).status1(), status);
            assert_eq!(turn.side(false).current_hp(), HP - 10);
            assert_eq!(pp_of(turn.side(true)), move_pp(&dex, move_id) - 1);
        }
    }
}

#[test]
fn shield_dust_synchronize_and_type_do_not_stop_primary_sleep() {
    let dex = Dex::new();
    let cases = [
        (MoveId::HYPNOSIS, SpeciesId::WURMPLE, AbilityId::SHIELD_DUST),
        (MoveId::SPORE, SpeciesId::RALTS, AbilityId::SYNCHRONIZE),
        (
            MoveId::SLEEP_POWDER,
            SpeciesId::BULBASAUR,
            AbilityId::OVERGROW,
        ),
        (MoveId::SPORE, SpeciesId::BULBASAUR, AbilityId::OVERGROW),
        (MoveId::HYPNOSIS, SpeciesId::POOCHYENA, AbilityId::RUN_AWAY),
        (MoveId::SING, SpeciesId::GASTLY, AbilityId::LEVITATE),
    ];
    for user_is_player in [true, false] {
        for (move_id, species, ability) in cases {
            let guarded = target(&dex, species);
            assert_eq!(guarded.ability(), ability, "{species:?}");
            let turn = run(&dex, user_is_player, user(&dex, move_id), guarded, &[0, 3]);
            let label = format!("{move_id:?} {species:?} user_is_player={user_is_player}");

            assert_eq!(
                turn.events,
                turn_events(
                    user_is_player,
                    move_id,
                    vec![inflicted(user_is_player, move_id)],
                    vec![fast_asleep(!user_is_player)],
                ),
                "{label}"
            );
            assert_eq!(
                turn.side(!user_is_player).status1(),
                Status1::Asleep { turns: 4 },
                "{label}"
            );
            // No Synchronize reflection: the user stays healthy.
            assert_eq!(turn.side(user_is_player).status1(), Status1::Healthy);
        }
    }
}

/// The #2916 move: a faster wild Skitty's Sing sleeps the slower player, whose
/// Splash is cancelled, with Sing's own 55 accuracy and PP.
#[test]
fn sing_runs_through_the_move_pipeline_and_cancels_the_slower_targets_action() {
    let dex = Dex::new();
    let singer = fixture(&dex, SpeciesId::SKITTY, vec![MoveId::SING], USER_SPEED);
    let turn = run(&dex, false, singer, target(&dex, ZIGZAGOON), &[54, 3]);

    assert_eq!(
        turn.events,
        turn_events(
            false,
            MoveId::SING,
            vec![inflicted(false, MoveId::SING)],
            vec![fast_asleep(true)],
        )
    );
    assert_eq!(turn.side(true).status1(), Status1::Asleep { turns: 4 });
    assert_eq!(pp_of(turn.side(false)), move_pp(&dex, MoveId::SING) - 1);
    assert_eq!(pp_of(turn.side(true)), SPLASH_PP);
}
