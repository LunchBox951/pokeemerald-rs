//! `EFFECT_ATTACK_UP_HIT` (Metal Claw, Meteor Mash) driven through complete
//! turns: a hit's secondary raises the *user's* Attack, never the target's
//! (`BattleScript_EffectAttackUpHit`, `pokeemerald/data/battle_scripts_1.s:1768-1770`,
//! through `SetMoveEffect`'s `MOVE_EFFECT_AFFECTS_USER`,
//! `src/battle_script_commands.c:2240-2267,2644-2664`).
//!
//! `Cmd_seteffectwithchance` takes its drawing branch (`:2908-2930`), so a
//! landed hit spends accuracy, critical, damage and chance draws, and the
//! roll `Random() % 100 < chance` separates `chance - 1` from `chance`.

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, ChangedStat, Dex, PlayerAction,
    StatStage, StatStages,
};

const TACKLE: MoveId = MoveId::TACKLE;

/// `SPECIES_RATTATA`, outspeeding every other mon below at its level.
const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Clear Body in its only ability slot.
const BELDUM: u16 = SpeciesId::BELDUM.0;
/// Slow enough for a level-10 Wurmple to move first at level 5.
const SNORLAX: u16 = SpeciesId::SNORLAX.0;
/// Serene Grace in its first ability slot.
const DUNSPARCE: u16 = 206;

/// The constructor, turn-start and enemy-selection draws.
const SETUP: [u16; 3] = [0, 0, 0];
/// A move's accuracy, no-crit and damage draws.
const LANDING: [u16; 3] = [0, 1, 0];
/// Tackle's landing draws and its discarded chance draw.
const TACKLE_TURN: [u16; 4] = [0, 1, 0, 0];

/// One move of the effect: its percent chance, and its damage from a level-10
/// Rattata (Attack 19) into a level-10 Zigzagoon (Defense 16) at the damage
/// draw of 0, neutral and without STAB: `((2 * 10 / 5 + 2) * power * 19 / 16) / 50 + 2`.
#[derive(Clone, Copy, Debug)]
struct Case {
    move_id: MoveId,
    chance: u16,
    damage: u32,
}

const CASES: [Case; 2] = [
    Case {
        move_id: MoveId::METAL_CLAW,
        chance: 10,
        damage: 9,
    },
    Case {
        move_id: MoveId::METEOR_MASH,
        chance: 20,
        damage: 16,
    },
];

fn attack_stage(stage: i8) -> StatStage {
    StatStage::new(stage).unwrap()
}

fn attack_only(stage: i8) -> StatStages {
    StatStages {
        attack: attack_stage(stage),
        ..StatStages::default()
    }
}

fn stat_rose(case: Case, by_player: bool, new_stage: i8) -> BattleEvent {
    BattleEvent::StatRose {
        by_player,
        move_id: case.move_id,
        stat: ChangedStat::Attack,
        new_stage: attack_stage(new_stage),
        magnitude: 1,
    }
}

fn self_stat_events(events: &[BattleEvent]) -> Vec<&BattleEvent> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                BattleEvent::StatRose { .. }
                    | BattleEvent::StatWontGoHigher { .. }
                    | BattleEvent::StatFell { .. }
                    | BattleEvent::StatWontGoLower { .. }
                    | BattleEvent::StatLossPrevented { .. }
            )
        })
        .collect()
}

fn hit_damage(case: Case, events: &[BattleEvent], by_player: bool) -> u32 {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                by_player: side,
                move_id,
                damage,
                ..
            } if *side == by_player && *move_id == case.move_id => Some(*damage),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {:?} hit in {events:?}", case.move_id))
}

fn rattata_with(move_id: MoveId, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), RATTATA, level, vec![move_id])
}

fn plain(species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, level, vec![TACKLE])
}

/// The faster Rattata uses the move first, then the other side Tackles.
fn turn(player: BattlePokemon, enemy: BattlePokemon, chance: u16) -> (Battle, Vec<BattleEvent>) {
    let mut rng = SequenceRng::new(
        SETUP
            .into_iter()
            .chain(LANDING)
            .chain([chance])
            .chain(TACKLE_TURN),
    );
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

#[test]
fn the_player_roll_below_the_chance_raises_attack_and_the_chance_does_not() {
    for case in CASES {
        let (landed, events) = turn(
            rattata_with(case.move_id, 10),
            plain(ZIGZAGOON, 10),
            case.chance - 1,
        );
        assert_eq!(
            events[1],
            BattleEvent::Hit {
                by_player: true,
                move_id: case.move_id,
                damage: case.damage,
                is_critical: false,
            },
            "{case:?}"
        );
        assert_eq!(
            self_stat_events(&events),
            vec![&stat_rose(case, true, 1)],
            "{case:?}"
        );
        assert_eq!(landed.player().stages(), attack_only(1), "{case:?}");
        assert_eq!(landed.enemy().stages(), StatStages::default(), "{case:?}");

        let (missed_roll, events) = turn(
            rattata_with(case.move_id, 10),
            plain(ZIGZAGOON, 10),
            case.chance,
        );
        assert_eq!(hit_damage(case, &events, true), case.damage, "{case:?}");
        assert!(self_stat_events(&events).is_empty(), "{case:?}: {events:?}");
        assert_eq!(
            missed_roll.player().stages(),
            StatStages::default(),
            "{case:?}"
        );
        assert_eq!(
            missed_roll.enemy().stages(),
            StatStages::default(),
            "{case:?}"
        );
    }
}

#[test]
fn the_enemy_roll_below_the_chance_raises_its_own_attack_and_the_chance_does_not() {
    for case in CASES {
        let (landed, events) = turn(
            plain(ZIGZAGOON, 10),
            rattata_with(case.move_id, 10),
            case.chance - 1,
        );
        assert_eq!(hit_damage(case, &events, false), case.damage, "{case:?}");
        assert_eq!(
            self_stat_events(&events),
            vec![&stat_rose(case, false, 1)],
            "{case:?}"
        );
        assert_eq!(landed.enemy().stages(), attack_only(1), "{case:?}");
        assert_eq!(landed.player().stages(), StatStages::default(), "{case:?}");

        let (missed_roll, events) = turn(
            plain(ZIGZAGOON, 10),
            rattata_with(case.move_id, 10),
            case.chance,
        );
        assert_eq!(hit_damage(case, &events, false), case.damage, "{case:?}");
        assert!(self_stat_events(&events).is_empty(), "{case:?}: {events:?}");
        assert_eq!(
            missed_roll.enemy().stages(),
            StatStages::default(),
            "{case:?}"
        );
        assert_eq!(
            missed_roll.player().stages(),
            StatStages::default(),
            "{case:?}"
        );
    }
}

#[test]
fn plus_zero_rises_to_plus_one_plus_five_to_plus_six_and_plus_six_stays_silent() {
    for case in CASES {
        for by_player in [true, false] {
            for (start, expected_events) in [(0, 1), (5, 6), (6, 0)] {
                let mut user = rattata_with(case.move_id, 20);
                user.stages_mut().attack = attack_stage(start);
                // Sturdy enough to survive a +6 Meteor Mash and still Tackle
                // back, yet slower than the level-20 Rattata.
                let other = plain(SNORLAX, 20);
                let (battle, events) = if by_player {
                    turn(user, other, case.chance - 1)
                } else {
                    turn(other, user, case.chance - 1)
                };
                let (user_after, other_after) = if by_player {
                    (battle.player(), battle.enemy())
                } else {
                    (battle.enemy(), battle.player())
                };
                let label = format!("{case:?} player user {by_player} from {start}");
                if start == 6 {
                    assert!(
                        self_stat_events(&events).is_empty(),
                        "{label}: a capped secondary is silent: {events:?}"
                    );
                    assert_eq!(user_after.stages(), attack_only(6), "{label}");
                } else {
                    assert_eq!(
                        self_stat_events(&events),
                        vec![&stat_rose(case, by_player, expected_events)],
                        "{label}"
                    );
                    assert_eq!(user_after.stages(), attack_only(start + 1), "{label}");
                }
                assert_eq!(other_after.stages(), StatStages::default(), "{label}");
            }
        }
    }
}

/// The user survives, so the rise lands even though the target faints in the
/// same hit: the effect battler is the user, and `SetMoveEffect`'s `hp == 0`
/// guard reads the user (`battle_script_commands.c:2240-2264`).
#[test]
fn a_surviving_user_still_gains_attack_when_the_hit_knocks_the_target_out() {
    for case in CASES {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 50, vec![case.move_id]);
        let mut enemy = plain(ZIGZAGOON, 5);
        enemy.apply_damage(enemy.stats().max_hp - 1);
        let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain([case.chance - 1]));
        let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        rng.assert_exhausted();
        let rose = events.iter().position(|e| *e == stat_rose(case, true, 1));
        let fainted = events
            .iter()
            .position(|e| *e == BattleEvent::Fainted { by_player: false });
        assert!(rose.is_some() && fainted.is_some(), "{case:?}: {events:?}");
        assert!(
            rose < fainted,
            "{case:?}: the rise precedes the target's faint: {events:?}"
        );
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
        assert_eq!(battle.player().stages(), attack_only(1), "{case:?}");
        assert_eq!(battle.enemy().stages(), StatStages::default(), "{case:?}");
    }
}

/// Shield Dust and Clear Body guard the target's own effects and stat drops;
/// neither reaches a rise applied to the user.
#[test]
fn a_shield_dust_or_clear_body_target_neither_blocks_the_rise_nor_changes() {
    for case in CASES {
        for (species, ability) in [
            (WURMPLE, AbilityId::SHIELD_DUST),
            (BELDUM, AbilityId::CLEAR_BODY),
        ] {
            let enemy = plain(species, 10);
            assert_eq!(enemy.ability(), ability);
            let (battle, events) = turn(rattata_with(case.move_id, 10), enemy, case.chance - 1);
            assert!(!battle.enemy().is_fainted(), "{ability:?}: {events:?}");
            assert_eq!(
                self_stat_events(&events),
                vec![&stat_rose(case, true, 1)],
                "{case:?} {ability:?}"
            );
            assert_eq!(
                battle.player().stages(),
                attack_only(1),
                "{case:?} {ability:?}"
            );
            assert_eq!(
                battle.enemy().stages(),
                StatStages::default(),
                "{case:?} {ability:?}"
            );
        }
    }
}

#[test]
fn a_user_with_shield_dust_still_gains_attack() {
    for case in CASES {
        let player = max_iv_mon(&Dex::new(), WURMPLE, 10, vec![case.move_id]);
        assert_eq!(player.ability(), AbilityId::SHIELD_DUST);
        // Slower than the Wurmple, so it still moves first.
        let (battle, events) = turn(player, plain(SNORLAX, 5), case.chance - 1);
        assert_eq!(
            self_stat_events(&events),
            vec![&stat_rose(case, true, 1)],
            "{case:?}"
        );
        assert_eq!(battle.player().stages(), attack_only(1), "{case:?}");
    }
}

/// A forced accuracy miss ends the script before the chance draw, leaving the
/// accuracy draw as the move's only one, and nothing is raised.
#[test]
fn a_missed_hit_spends_exactly_one_draw_and_raises_nothing() {
    for case in CASES {
        for by_player in [true, false] {
            let mut user = rattata_with(case.move_id, 10);
            user.stages_mut().accuracy = StatStage::MIN;
            let other = plain(ZIGZAGOON, 10);
            let (player, enemy) = if by_player {
                (user, other)
            } else {
                (other, user)
            };
            let mut rng = SequenceRng::new(SETUP.into_iter().chain([99]).chain(TACKLE_TURN));
            let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();

            rng.assert_exhausted();
            assert!(
                events.contains(&BattleEvent::Missed {
                    by_player,
                    move_id: case.move_id
                }),
                "{case:?} player user {by_player}: fixture sanity: {events:?}"
            );
            assert!(self_stat_events(&events).is_empty(), "{events:?}");
            let (user_after, other_after) = if by_player {
                (battle.player(), battle.enemy())
            } else {
                (battle.enemy(), battle.player())
            };
            assert_eq!(user_after.stages().attack, StatStage::default());
            assert_eq!(other_after.stages(), StatStages::default());
        }
    }
}

/// Serene Grace's doubling is unported, so both screens refuse it before any
/// draw -- even into a target whose abilities would block a target-side effect.
#[test]
fn a_serene_grace_user_is_refused_before_any_draw() {
    let refusal = Some(BattleError::UnportedAbilityInteraction(
        AbilityId::SERENE_GRACE,
    ));
    for case in CASES {
        for target in [ZIGZAGOON, WURMPLE, BELDUM] {
            let serene_grace_enemy = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![case.move_id]);
            assert_eq!(serene_grace_enemy.ability(), AbilityId::SERENE_GRACE);
            let mut rng = SequenceRng::new([]);
            assert_eq!(
                Battle::new(
                    Dex::new(),
                    plain(target, 5),
                    serene_grace_enemy,
                    false,
                    &mut rng
                )
                .err(),
                refusal,
                "{case:?} target {target}"
            );
            rng.assert_exhausted();

            let player = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![case.move_id]);
            // Only the constructor's turn-number seed draw; the refused selection spends none.
            let mut rng = SequenceRng::new([0]);
            let mut battle =
                Battle::new(Dex::new(), player, plain(target, 5), false, &mut rng).unwrap();
            let turn_error = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap_err();
            assert_eq!(
                Some(turn_error.error()),
                refusal,
                "{case:?} target {target}"
            );
            rng.assert_exhausted();
        }
    }
}

/// The all-stat-boost hits share the self-boost shape but are a different
/// effect, still refused at selection.
#[test]
fn an_unported_self_boost_sibling_stays_refused() {
    for move_id in [MoveId::ANCIENT_POWER, MoveId::SILVER_WIND] {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 10, vec![move_id]);
        let mut rng = SequenceRng::new([0]);
        let mut battle = Battle::new(dex, player, plain(ZIGZAGOON, 10), false, &mut rng).unwrap();
        let turn_error = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();
        assert_eq!(
            turn_error.error(),
            BattleError::UnsupportedMoveEffect(move_id)
        );
    }
}
