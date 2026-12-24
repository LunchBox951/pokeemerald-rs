//! Tickle through real turns: `BattleScript_EffectTickle`
//! (`pokeemerald/data/battle_scripts_1.s:2652`-`:2685`) with the shared
//! `ChangeStatBuffs` (`src/battle_script_commands.c:6937`-`:7098`).
//!
//! The Tickle user is always the faster battler, so it acts first and the
//! target's Splash draws nothing. Every RNG script is exact: [`SequenceRng`]
//! panics on an extra draw and `assert_exhausted` fails on a missing one.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{
    Battle, BattleEvent, BattlePokemon, ChangedStat, Dex, PlayerAction, StatStage, CLEAR_BODY,
    HYPER_CUTTER, WHITE_SMOKE,
};

const TICKLE: MoveId = MoveId::TICKLE;
const SPLASH: MoveId = MoveId::SPLASH;
const STRING_SHOT: MoveId = MoveId::STRING_SHOT;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const TENTACOOL: u16 = SpeciesId::TENTACOOL.0;
const TORKOAL: u16 = SpeciesId::TORKOAL.0;
const CORPHISH: u16 = SpeciesId::CORPHISH.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];

/// Accuracy 100 at stage -1 is 75: draw 74 rolls 75 and hits, draw 75 rolls
/// 76 and misses (`battle_script_commands.c:1130`-`:1150`, `:1176`).
const HIT_AT_75: u16 = 74;
const MISS_AT_75: u16 = 75;
/// String Shot's accuracy is 95, so draw 95 rolls 96 and misses.
const STRING_SHOT_MISS: u16 = 95;

const MIN: i8 = -6;

/// Initial Attack and Defense stages, Tickle's events after `UsedMove`, the
/// final stages, and the draws Tickle takes after the turn's seed draws.
type Case = (i8, i8, Vec<BattleEvent>, (i8, i8), &'static [u16]);

fn stage(value: i8) -> StatStage {
    StatStage::new(value).unwrap()
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn fell(user_is_player: bool, stat: ChangedStat, new_stage: i8) -> BattleEvent {
    BattleEvent::StatFell {
        by_player: user_is_player,
        move_id: TICKLE,
        stat,
        new_stage: stage(new_stage),
        magnitude: 1,
    }
}

fn prevented(user_is_player: bool, ability: AbilityId) -> BattleEvent {
    BattleEvent::StatLossPrevented {
        by_player: user_is_player,
        move_id: TICKLE,
        stat: ChangedStat::Attack,
        ability,
    }
}

fn failed(user_is_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player: user_is_player,
        move_id: TICKLE,
    }
}

fn missed(user_is_player: bool) -> BattleEvent {
    BattleEvent::Missed {
        by_player: user_is_player,
        move_id: TICKLE,
    }
}

fn splash(target_is_player: bool) -> Vec<BattleEvent> {
    vec![
        used(target_is_player, SPLASH),
        BattleEvent::NothingHappened {
            by_player: target_is_player,
            move_id: SPLASH,
        },
    ]
}

fn tickler(dex: &Dex, accuracy: i8) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, 50, vec![TICKLE]);
    mon.stages_mut().accuracy = stage(accuracy);
    mon
}

fn target(dex: &Dex, species: u16, attack: i8, defense: i8, move_id: MoveId) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, species, 5, vec![move_id]);
    mon.stages_mut().attack = stage(attack);
    mon.stages_mut().defense = stage(defense);
    mon
}

/// One turn in which the Tickle user (`user_is_player`) faces `target`.
struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    rng: SequenceRng,
}

impl Turn {
    /// `draws` is the script after the constructor and move-choice draws.
    fn run(
        user_is_player: bool,
        user: BattlePokemon,
        target: BattlePokemon,
        draws: &[u16],
    ) -> Self {
        assert!(
            user.stats().speed != target.stats().speed,
            "equal Speed would add tie draws this script does not budget"
        );
        let (player, enemy) = if user_is_player {
            (user, target)
        } else {
            (target, user)
        };
        let mut rng = SequenceRng::new(script(&[&C, &W, draws]));
        let mut battle = Battle::new(Dex::new(), player, enemy, false, None, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        Self {
            battle,
            events,
            rng,
        }
    }

    fn target_stages(&self, user_is_player: bool) -> (StatStage, StatStage) {
        let target = if user_is_player {
            self.battle.enemy()
        } else {
            self.battle.player()
        };
        (target.stages().attack, target.stages().defense)
    }

    fn pp(&self, is_player: bool) -> u8 {
        let mon = if is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        };
        mon.moves()[0].pp
    }

    fn target_landed(&self, user_is_player: bool) -> LastLandedMove {
        let side = if user_is_player {
            BattlerSide::Enemy
        } else {
            BattlerSide::Player
        };
        self.battle.battler_state(side).last_landed_move()
    }
}

/// Tickle's events, then the target's Splash.
fn expected(user_is_player: bool, tickle: Vec<BattleEvent>) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, TICKLE)];
    events.extend(tickle);
    events.extend(splash(!user_is_player));
    events
}

#[test]
fn the_fixtures_are_ordered_and_carry_the_abilities_the_cases_name() {
    let dex = Dex::new();

    let user = tickler(&dex, 0);
    for species in [ZIGZAGOON, TENTACOOL, TORKOAL, CORPHISH, ZAPDOS] {
        assert!(user.stats().speed > target(&dex, species, 0, 0, SPLASH).stats().speed);
    }
    assert_eq!(target(&dex, TENTACOOL, 0, 0, SPLASH).ability(), CLEAR_BODY);
    assert_eq!(target(&dex, TORKOAL, 0, 0, SPLASH).ability(), WHITE_SMOKE);
    assert_eq!(target(&dex, CORPHISH, 0, 0, SPLASH).ability(), HYPER_CUTTER);
    assert_eq!(
        target(&dex, ZIGZAGOON, 0, 0, SPLASH).ability(),
        AbilityId::PICKUP
    );
}

#[test]
fn the_four_minimum_cases_resolve_each_stat_on_its_own_with_either_side_attacking() {
    for user_is_player in [true, false] {
        let u = user_is_player;
        // (initial attack, initial defense, events, final, tickle draws)
        let cases: [Case; 4] = [
            (MIN, MIN, vec![failed(u)], (MIN, MIN), &[]),
            (
                MIN,
                0,
                vec![fell(u, ChangedStat::Defense, -1)],
                (MIN, -1),
                &[0],
            ),
            (
                0,
                MIN,
                vec![fell(u, ChangedStat::Attack, -1)],
                (-1, MIN),
                &[0],
            ),
            (
                0,
                0,
                vec![
                    fell(u, ChangedStat::Attack, -1),
                    fell(u, ChangedStat::Defense, -1),
                ],
                (-1, -1),
                &[0],
            ),
        ];

        for (attack, defense, tickle, final_stages, draws) in cases {
            let dex = Dex::new();
            let label = format!("player={u} initial ({attack}, {defense})");
            let user = tickler(&dex, 0);
            let user_pp = user.moves()[0].pp;
            let turn = Turn::run(
                u,
                user,
                target(&dex, ZIGZAGOON, attack, defense, SPLASH),
                draws,
            );

            assert_eq!(turn.events, expected(u, tickle), "{label}");
            assert_eq!(
                turn.target_stages(u),
                (stage(final_stages.0), stage(final_stages.1)),
                "{label}"
            );
            assert_eq!(turn.pp(u), user_pp - 1, "{label}: Tickle PP");
            assert_eq!(turn.pp(!u), 39, "{label}: Splash PP");
            assert_eq!(turn.rng.draws(), 3 + draws.len(), "{label}");
            turn.rng.assert_exhausted();
        }
    }
}

#[test]
fn a_stat_one_stage_above_the_floor_falls_to_it_instead_of_failing() {
    for u in [true, false] {
        let dex = Dex::new();
        let turn = Turn::run(
            u,
            tickler(&dex, 0),
            target(&dex, ZIGZAGOON, -5, -5, SPLASH),
            &[0],
        );

        assert_eq!(
            turn.events,
            expected(
                u,
                vec![
                    fell(u, ChangedStat::Attack, MIN),
                    fell(u, ChangedStat::Defense, MIN)
                ]
            ),
            "player={u}"
        );
        assert_eq!(turn.target_stages(u), (stage(MIN), stage(MIN)));
        turn.rng.assert_exhausted();
    }
}

#[test]
fn clear_body_white_smoke_and_hyper_cutter_guard_each_stat_as_the_script_orders_them() {
    // (initial attack, initial defense) for each protection, then the events
    // after `UsedMove` and the final stages.
    type Row = ((i8, i8), Vec<BattleEvent>, (i8, i8), usize);
    for u in [true, false] {
        for (species, ability) in [
            (TENTACOOL, CLEAR_BODY),
            (TORKOAL, WHITE_SMOKE),
            (CORPHISH, HYPER_CUTTER),
        ] {
            let whole_body = ability != HYPER_CUTTER;
            let rows: [Row; 4] = [
                ((MIN, MIN), vec![failed(u)], (MIN, MIN), 0),
                (
                    (MIN, 0),
                    if whole_body {
                        vec![prevented(u, ability)]
                    } else {
                        vec![prevented(u, ability), fell(u, ChangedStat::Defense, -1)]
                    },
                    if whole_body { (MIN, 0) } else { (MIN, -1) },
                    1,
                ),
                ((0, MIN), vec![prevented(u, ability)], (0, MIN), 1),
                (
                    (0, 0),
                    if whole_body {
                        vec![prevented(u, ability)]
                    } else {
                        vec![prevented(u, ability), fell(u, ChangedStat::Defense, -1)]
                    },
                    if whole_body { (0, 0) } else { (0, -1) },
                    1,
                ),
            ];

            for ((attack, defense), tickle, final_stages, tickle_draws) in rows {
                let dex = Dex::new();
                let label = format!("player={u} {ability:?} initial ({attack}, {defense})");
                let user = tickler(&dex, 0);
                let user_pp = user.moves()[0].pp;
                let turn = Turn::run(
                    u,
                    user,
                    target(&dex, species, attack, defense, SPLASH),
                    &vec![0; tickle_draws],
                );

                assert_eq!(turn.events, expected(u, tickle), "{label}");
                assert_eq!(
                    turn.target_stages(u),
                    (stage(final_stages.0), stage(final_stages.1)),
                    "{label}"
                );
                assert_eq!(turn.pp(u), user_pp - 1, "{label}");
                turn.rng.assert_exhausted();
            }
        }
    }
}

#[test]
fn the_accuracy_draw_falls_after_the_both_minimum_check_and_before_every_stat() {
    for u in [true, false] {
        let dex = Dex::new();
        let hit = Turn::run(
            u,
            tickler(&dex, -1),
            target(&dex, ZIGZAGOON, 0, 0, SPLASH),
            &[HIT_AT_75],
        );
        assert_eq!(
            hit.events,
            expected(
                u,
                vec![
                    fell(u, ChangedStat::Attack, -1),
                    fell(u, ChangedStat::Defense, -1)
                ]
            ),
            "player={u}: draw 74 rolls 75 and hits"
        );
        hit.rng.assert_exhausted();

        let miss_cases = [
            (ZIGZAGOON, 0, 0),
            (ZIGZAGOON, MIN, 0),
            (ZIGZAGOON, 0, MIN),
            (TENTACOOL, 0, 0),
            (TORKOAL, 0, 0),
            (CORPHISH, 0, MIN),
        ];
        for (species, attack, defense) in miss_cases {
            let dex = Dex::new();
            let label = format!("player={u} species {species} ({attack}, {defense})");
            let miss = Turn::run(
                u,
                tickler(&dex, -1),
                target(&dex, species, attack, defense, SPLASH),
                &[MISS_AT_75],
            );

            assert_eq!(miss.events, expected(u, vec![missed(u)]), "{label}");
            assert_eq!(
                miss.target_stages(u),
                (stage(attack), stage(defense)),
                "{label}: a miss changes nothing and raises no protection"
            );
            assert_eq!(miss.pp(u), 19, "{label}");
            miss.rng.assert_exhausted();
        }

        let both_min = Turn::run(
            u,
            tickler(&dex, -1),
            target(&dex, ZIGZAGOON, MIN, MIN, SPLASH),
            &[],
        );
        assert_eq!(
            both_min.events,
            expected(u, vec![failed(u)]),
            "player={u}: the early exit never reaches the accuracy draw"
        );
        both_min.rng.assert_exhausted();
    }
}

#[test]
fn the_draw_after_tickle_belongs_to_the_targets_next_move() {
    for u in [true, false] {
        let dex = Dex::new();
        let string_shot_missed = vec![
            used(!u, STRING_SHOT),
            BattleEvent::Missed {
                by_player: !u,
                move_id: STRING_SHOT,
            },
        ];
        // (user accuracy stage, target stages, tickle events, tickle draws)
        let cases = [
            (0, (MIN, MIN), vec![failed(u)], vec![]),
            (
                -1,
                (0, 0),
                vec![
                    fell(u, ChangedStat::Attack, -1),
                    fell(u, ChangedStat::Defense, -1),
                ],
                vec![HIT_AT_75],
            ),
            (-1, (0, 0), vec![missed(u)], vec![MISS_AT_75]),
        ];

        for (accuracy, (attack, defense), tickle, tickle_draws) in cases {
            let mut draws = tickle_draws.clone();
            draws.push(STRING_SHOT_MISS);
            let turn = Turn::run(
                u,
                tickler(&dex, accuracy),
                target(&dex, ZIGZAGOON, attack, defense, STRING_SHOT),
                &draws,
            );

            let mut want = vec![used(u, TICKLE)];
            want.extend(tickle);
            want.extend(string_shot_missed.clone());
            assert_eq!(turn.events, want, "player={u} accuracy {accuracy}");
            assert_eq!(turn.rng.draws(), 3 + draws.len());
            turn.rng.assert_exhausted();
        }
    }
}

#[test]
fn a_silent_capped_stat_leaves_the_targets_landed_move_unavailable() {
    // The Tickle user is slow here so the target's own move clears first and
    // its landed-move record still shows Tickle's result afterwards.
    let rows = [
        (ZIGZAGOON, (MIN, MIN), false),
        (ZIGZAGOON, (MIN, 0), false),
        (ZIGZAGOON, (0, MIN), false),
        (ZIGZAGOON, (0, 0), true),
        (ZIGZAGOON, (-5, -5), true),
        (TENTACOOL, (0, 0), true),
        (TENTACOOL, (MIN, 0), true),
        (TORKOAL, (0, MIN), true),
        (CORPHISH, (MIN, 0), true),
        (CORPHISH, (0, MIN), false),
    ];

    for u in [true, false] {
        for (species, (attack, defense), landed) in rows {
            let dex = Dex::new();
            let label = format!("player={u} species {species} ({attack}, {defense})");
            let user = max_iv_mon(&dex, RATTATA, 5, vec![TICKLE]);
            let mut target = max_iv_mon(&dex, species, 50, vec![STRING_SHOT]);
            target.stages_mut().attack = stage(attack);
            target.stages_mut().defense = stage(defense);
            let both_min = attack == MIN && defense == MIN;
            // The faster target's String Shot misses first; Tickle then draws
            // its accuracy unless both stats already sit at the minimum.
            let draws: &[u16] = if both_min {
                &[STRING_SHOT_MISS]
            } else {
                &[STRING_SHOT_MISS, 0]
            };

            let turn = Turn::run(u, user, target, draws);

            let want = if landed {
                LastLandedMove::Move(TICKLE)
            } else {
                LastLandedMove::Unavailable
            };
            assert_eq!(turn.target_landed(u), want, "{label}");
            turn.rng.assert_exhausted();
        }
    }
}

#[test]
fn pressure_doubles_the_pp_cost_including_the_early_failure() {
    for u in [true, false] {
        for (attack, defense, draws) in [(0, 0, &[0][..]), (MIN, MIN, &[][..])] {
            let dex = Dex::new();
            let user = tickler(&dex, 0);
            assert_eq!(user.moves()[0].pp, 20);
            let turn = Turn::run(
                u,
                user,
                target(&dex, ZAPDOS, attack, defense, SPLASH),
                draws,
            );

            assert_eq!(turn.pp(u), 18, "player={u} ({attack}, {defense})");
            turn.rng.assert_exhausted();
        }
    }
}
