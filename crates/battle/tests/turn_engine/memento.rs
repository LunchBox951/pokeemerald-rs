//! Memento through real turns: `BattleScript_EffectMemento`
//! (`pokeemerald/data/battle_scripts_1.s:2204`-`:2250`) with `Cmd_trymemento`
//! (`src/battle_script_commands.c:9072`-`:9090`) and the shared
//! `ChangeStatBuffs` (`:6937`-`:7098`).
//!
//! The Memento user is always the faster battler, so it acts first. Every RNG
//! script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The path itself draws nothing,
//! so the whole script is the constructor's seed, the turn's seed and the wild
//! enemy's one-slot move choice.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{
    Battle, BattleEvent, BattleOutcome, BattlePokemon, ChangedStat, Dex, PlayerAction, StatStage,
    CLEAR_BODY, HYPER_CUTTER, WHITE_SMOKE,
};

const MEMENTO: MoveId = MoveId::MEMENTO;
const SPLASH: MoveId = MoveId::SPLASH;
const STRING_SHOT: MoveId = MoveId::STRING_SHOT;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const TENTACOOL: u16 = SpeciesId::TENTACOOL.0;
const TORKOAL: u16 = SpeciesId::TORKOAL.0;
const CORPHISH: u16 = SpeciesId::CORPHISH.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;
const PIDGEY: u16 = SpeciesId::PIDGEY.0;
const CATERPIE: u16 = SpeciesId::CATERPIE.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];
/// String Shot's accuracy is 95, so draw 95 rolls 96 and misses.
const STRING_SHOT_MISS: u16 = 95;

const MIN: i8 = -6;
const USER_HP: u32 = 37;
const TARGET_HP: u32 = 83;

fn stage(value: i8) -> StatStage {
    StatStage::new(value).unwrap()
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn hp_zero(user_is_player: bool) -> BattleEvent {
    BattleEvent::UserHpSetToZero {
        by_player: user_is_player,
        move_id: MEMENTO,
        hp_before: USER_HP,
    }
}

fn fell(user_is_player: bool, stat: ChangedStat, new_stage: i8) -> BattleEvent {
    BattleEvent::StatFell {
        by_player: user_is_player,
        move_id: MEMENTO,
        stat,
        new_stage: stage(new_stage),
        magnitude: 2,
    }
}

fn prevented(user_is_player: bool, ability: AbilityId) -> BattleEvent {
    BattleEvent::StatLossPrevented {
        by_player: user_is_player,
        move_id: MEMENTO,
        stat: ChangedStat::Attack,
        ability,
    }
}

fn failed(user_is_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player: user_is_player,
        move_id: MEMENTO,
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

/// A level 100 mon with its HP and Speed set exactly, so Speed ties and
/// experience rewards never add draws or events.
fn mon(
    species: u16,
    move_id: MoveId,
    hp: u32,
    speed: u32,
    attack: i8,
    sp_attack: i8,
) -> BattlePokemon {
    let mut mon = max_iv_mon(&Dex::new(), species, 100, vec![move_id]);
    let mut stats = mon.stats();
    stats.max_hp = 100;
    stats.speed = speed;
    mon = mon.with_cached_stats(stats, hp);
    mon.stages_mut().attack = stage(attack);
    mon.stages_mut().sp_attack = stage(sp_attack);
    mon
}

fn user_mon(species: u16) -> BattlePokemon {
    mon(species, MEMENTO, USER_HP, 300, 0, 0)
}

fn target_mon(species: u16, move_id: MoveId, attack: i8, sp_attack: i8) -> BattlePokemon {
    mon(species, move_id, TARGET_HP, 100, attack, sp_attack)
}

fn target(species: u16, attack: i8, sp_attack: i8) -> BattlePokemon {
    target_mon(species, SPLASH, attack, sp_attack)
}

/// One turn in which the Memento user (`user_is_player`) faces `target`.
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
        let (player, enemy) = if user_is_player {
            (user, target)
        } else {
            (target, user)
        };
        let mut rng = SequenceRng::new(script(&[&C, &W, draws]));
        let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        Self {
            battle,
            events,
            rng,
        }
    }

    fn mon(&self, is_player: bool) -> &BattlePokemon {
        if is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn target_stages(&self, user_is_player: bool) -> (StatStage, StatStage) {
        let target = self.mon(!user_is_player);
        (target.stages().attack, target.stages().sp_attack)
    }

    fn pp(&self, is_player: bool) -> u8 {
        self.mon(is_player).moves()[0].pp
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

/// The events of a Memento that sacrificed its user: the HP assignment, the
/// given stat events, the faint and the battle's conclusion.
fn sacrifice(user_is_player: bool, stat_events: Vec<BattleEvent>) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, MEMENTO), hp_zero(user_is_player)];
    events.extend(stat_events);
    events.push(BattleEvent::Fainted {
        by_player: user_is_player,
    });
    events.push(BattleEvent::Ended(if user_is_player {
        BattleOutcome::PlayerLost
    } else {
        BattleOutcome::PlayerWon
    }));
    events
}

/// A Memento that failed at the gate, then the target's own Splash.
fn refusal(user_is_player: bool) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, MEMENTO), failed(user_is_player)];
    events.extend(splash(!user_is_player));
    events
}

/// Runs one Memento against `target` with an exact three-draw script and
/// checks the draws, the user's HP, the target's HP and the target's PP for a
/// sacrifice.
fn assert_sacrifice(
    user_is_player: bool,
    target: BattlePokemon,
    stat_events: Vec<BattleEvent>,
    final_stages: (i8, i8),
    label: &str,
) {
    let turn = Turn::run(user_is_player, user_mon(RATTATA), target, &[]);

    assert_eq!(
        turn.events,
        sacrifice(user_is_player, stat_events),
        "{label}"
    );
    assert_eq!(
        turn.target_stages(user_is_player),
        (stage(final_stages.0), stage(final_stages.1)),
        "{label}"
    );
    assert_eq!(turn.mon(user_is_player).current_hp(), 0, "{label}");
    assert_eq!(turn.mon(!user_is_player).current_hp(), TARGET_HP, "{label}");
    assert_eq!(turn.pp(user_is_player), 9, "{label}");
    assert_eq!(
        turn.pp(!user_is_player),
        40,
        "{label}: the target never acts"
    );
    assert_eq!(turn.rng.draws(), 3, "{label}");
    turn.rng.assert_exhausted();
}

#[test]
fn the_fixtures_are_ordered_and_carry_the_abilities_the_cases_name() {
    for species in [
        ZIGZAGOON, TENTACOOL, TORKOAL, CORPHISH, ZAPDOS, PIDGEY, CATERPIE,
    ] {
        assert!(user_mon(RATTATA).stats().speed > target(species, 0, 0).stats().speed);
    }
    let ability = |species| target(species, 0, 0).ability();
    assert_eq!(ability(TENTACOOL), CLEAR_BODY);
    assert_eq!(ability(TORKOAL), WHITE_SMOKE);
    assert_eq!(ability(CORPHISH), HYPER_CUTTER);
    assert_eq!(ability(PIDGEY), AbilityId::KEEN_EYE);
    assert_eq!(ability(CATERPIE), AbilityId::SHIELD_DUST);
    assert_eq!(ability(ZAPDOS), AbilityId::PRESSURE);
    assert_eq!(ability(ZIGZAGOON), AbilityId::PICKUP);
}

#[test]
fn both_offensive_floors_fail_before_the_sacrifice_and_still_spend_pp() {
    for u in [true, false] {
        for species in [ZIGZAGOON, TENTACOOL, TORKOAL, CORPHISH] {
            let turn = Turn::run(u, user_mon(RATTATA), target(species, MIN, MIN), &[]);

            assert_eq!(turn.events, refusal(u), "player={u} species {species}");
            assert_eq!(turn.mon(u).current_hp(), USER_HP);
            assert_eq!(turn.mon(!u).current_hp(), TARGET_HP);
            assert_eq!(turn.pp(u), 9);
            assert_eq!(turn.pp(!u), 39, "the target acted after the failure");
            assert_eq!(turn.battle.outcome(), None);
            assert_eq!(turn.target_stages(u), (stage(MIN), stage(MIN)));
            assert_eq!(turn.rng.draws(), 3);
            turn.rng.assert_exhausted();
        }
    }
}

#[test]
fn one_floor_is_silent_and_the_other_stat_still_falls_before_the_user_faints() {
    for u in [true, false] {
        assert_sacrifice(
            u,
            target(ZIGZAGOON, MIN, 0),
            vec![fell(u, ChangedStat::SpAttack, -2)],
            (MIN, -2),
            "Attack at the floor",
        );
        assert_sacrifice(
            u,
            target(ZIGZAGOON, 0, MIN),
            vec![fell(u, ChangedStat::Attack, -2)],
            (-2, MIN),
            "Sp. Atk at the floor",
        );
        assert_sacrifice(
            u,
            target(ZIGZAGOON, 0, 0),
            vec![
                fell(u, ChangedStat::Attack, -2),
                fell(u, ChangedStat::SpAttack, -2),
            ],
            (-2, -2),
            "neither at the floor",
        );
    }
}

#[test]
fn two_stage_drops_clamp_without_changing_the_reported_magnitude() {
    for u in [true, false] {
        for (from, to) in [
            ((-5, -5), (MIN, MIN)),
            ((-4, -5), (MIN, MIN)),
            ((6, 1), (4, -1)),
        ] {
            assert_sacrifice(
                u,
                target(ZIGZAGOON, from.0, from.1),
                vec![
                    fell(u, ChangedStat::Attack, to.0),
                    fell(u, ChangedStat::SpAttack, to.1),
                ],
                to,
                &format!("player={u} from {from:?}"),
            );
        }
    }
}

#[test]
fn clear_body_and_white_smoke_announce_once_and_still_end_in_the_sacrifice() {
    for u in [true, false] {
        for species in [TENTACOOL, TORKOAL] {
            let ability = target(species, 0, 0).ability();
            for (attack, sp_attack) in [(0, 0), (MIN, 0), (0, MIN)] {
                assert_sacrifice(
                    u,
                    target(species, attack, sp_attack),
                    vec![prevented(u, ability)],
                    (attack, sp_attack),
                    &format!("player={u} species {species} ({attack}, {sp_attack})"),
                );
            }
        }
    }
}

#[test]
fn hyper_cutter_only_blocks_attack_and_never_skips_special_attack() {
    for u in [true, false] {
        assert_sacrifice(
            u,
            target(CORPHISH, 0, 0),
            vec![
                prevented(u, HYPER_CUTTER),
                fell(u, ChangedStat::SpAttack, -2),
            ],
            (0, -2),
            "both unfloored",
        );
        assert_sacrifice(
            u,
            target(CORPHISH, MIN, 0),
            vec![
                prevented(u, HYPER_CUTTER),
                fell(u, ChangedStat::SpAttack, -2),
            ],
            (MIN, -2),
            "Attack at the floor is still announced",
        );
        assert_sacrifice(
            u,
            target(CORPHISH, 0, MIN),
            vec![prevented(u, HYPER_CUTTER)],
            (0, MIN),
            "Sp. Atk at the floor",
        );
    }
}

#[test]
fn keen_eye_and_shield_dust_do_not_guard_the_offensive_drops() {
    for u in [true, false] {
        for species in [PIDGEY, CATERPIE] {
            assert_sacrifice(
                u,
                target(species, 0, 0),
                vec![
                    fell(u, ChangedStat::Attack, -2),
                    fell(u, ChangedStat::SpAttack, -2),
                ],
                (-2, -2),
                &format!("player={u} species {species}"),
            );
        }
    }
}

#[test]
fn accuracy_and_evasion_stages_do_not_matter_because_nothing_is_rolled() {
    for u in [true, false] {
        let mut user = user_mon(RATTATA);
        user.stages_mut().accuracy = stage(MIN);
        let mut evasive = target(ZIGZAGOON, 0, 0);
        evasive.stages_mut().evasion = stage(6);
        let turn = Turn::run(u, user, evasive, &[]);

        assert_eq!(
            turn.events,
            sacrifice(
                u,
                vec![
                    fell(u, ChangedStat::Attack, -2),
                    fell(u, ChangedStat::SpAttack, -2),
                ]
            ),
            "player={u}"
        );
        assert_eq!(turn.rng.draws(), 3);
        turn.rng.assert_exhausted();
    }
}

#[test]
fn pressure_spends_two_pp_even_when_both_stats_are_floored() {
    for u in [true, false] {
        for (attack, sp_attack) in [(0, 0), (MIN, MIN)] {
            let turn = Turn::run(u, user_mon(RATTATA), target(ZAPDOS, attack, sp_attack), &[]);

            assert_eq!(turn.pp(u), 8, "player={u} ({attack}, {sp_attack})");
            turn.rng.assert_exhausted();
        }
    }
}

#[test]
fn the_draw_after_a_failed_memento_belongs_to_the_targets_move() {
    for u in [true, false] {
        let turn = Turn::run(
            u,
            user_mon(RATTATA),
            target_mon(ZIGZAGOON, STRING_SHOT, MIN, MIN),
            &[STRING_SHOT_MISS],
        );

        assert_eq!(
            turn.events,
            vec![
                used(u, MEMENTO),
                failed(u),
                used(!u, STRING_SHOT),
                BattleEvent::Missed {
                    by_player: !u,
                    move_id: STRING_SHOT,
                },
            ],
            "player={u}"
        );
        assert_eq!(turn.mon(u).current_hp(), USER_HP);
        assert_eq!(turn.pp(!u), 39);
        assert_eq!(turn.rng.draws(), 4);
        turn.rng.assert_exhausted();
    }
}

#[test]
fn a_silent_unprotected_floor_leaves_the_targets_landed_move_unavailable() {
    // (species, Attack, Sp. Atk, landed move recorded). Both stats at the
    // floor is absent: the move fails and the target's own Splash then
    // overwrites the record this test reads.
    let rows = [
        (ZIGZAGOON, MIN, 0, false),
        (ZIGZAGOON, 0, MIN, false),
        (ZIGZAGOON, 0, 0, true),
        (ZIGZAGOON, -5, -5, true),
        (TENTACOOL, MIN, 0, true),
        (CORPHISH, MIN, 0, true),
        (CORPHISH, 0, MIN, false),
    ];

    for u in [true, false] {
        for (species, attack, sp_attack, landed) in rows {
            let turn = Turn::run(
                u,
                user_mon(RATTATA),
                target(species, attack, sp_attack),
                &[],
            );
            let want = if landed {
                LastLandedMove::Move(MEMENTO)
            } else {
                LastLandedMove::Unavailable
            };
            assert_eq!(
                turn.target_landed(u),
                want,
                "player={u} species {species} ({attack}, {sp_attack})"
            );
            turn.rng.assert_exhausted();
        }
    }
}
