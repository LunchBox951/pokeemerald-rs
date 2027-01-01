//! `EFFECT_SPECIAL_DEFENSE_DOWN_HIT` (Psychic, Crunch, Shadow Ball, Luster
//! Purge) driven through complete turns: the secondary Special Defense drop
//! lands after the hit damage and its chance draw, never on a fainted target, and is silent when
//! an ability or the stage floor stops it (`SetMoveEffect` ->
//! `ChangeStatBuffs` with `flags == 0`,
//! `pokeemerald/src/battle_script_commands.c:2665-2684,6987-7037`).
//!
//! Each move's `secondaryEffectChance` takes `Cmd_seteffectwithchance`'s
//! drawing branch (`:2908-2930`): a landed hit spends accuracy, critical,
//! damage and chance draws, and the roll `Random() % 100 < chance` separates
//! the last landing roll from the first failing one.

use crate::common::{max_iv_mon, max_iv_mon_with_personality, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, ChangedStat, Dex, PlayerAction,
    StatStage, StatStages,
};

const TACKLE: MoveId = MoveId::TACKLE;

/// `SPECIES_RATTATA`, outspeeding every enemy below at its level.
const RATTATA: u16 = 19;
/// Water, neutral to Psychic, Dark and Ghost, with 18 Special Defense at
/// level 10 and 57 at level 40.
const MUDKIP: u16 = SpeciesId::MUDKIP.0;
/// Water, slower than the level-10 Rattata, with enough HP (57) to survive a
/// hit against its Special Defense (17) at the stage floor.
const WAILORD: u16 = SpeciesId::WAILORD.0;
/// Hyper Cutter in its only ability slot.
const PINSIR: u16 = SpeciesId::PINSIR.0;
/// Keen Eye in its only ability slot.
const HITMONCHAN: u16 = SpeciesId::HITMONCHAN.0;
/// Clear Body in its only ability slot.
const BELDUM: u16 = SpeciesId::BELDUM.0;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// White Smoke in its first ability slot.
const TORKOAL: u16 = SpeciesId::TORKOAL.0;
/// Serene Grace in its first ability slot.
const DUNSPARCE: u16 = 206;

/// The constructor, turn-start and enemy-selection draws.
const SETUP: [u16; 3] = [0, 0, 0];
/// A later turn's turn-start and enemy-selection draws.
const NEXT_TURN_SETUP: [u16; 2] = [0, 0];
/// The move's accuracy, no-crit and damage draws.
const LANDING: [u16; 3] = [0, 1, 0];
/// The enemy's attack: accuracy, no-crit, damage and the discarded chance draw.
const ENEMY_ATTACK: [u16; 4] = [0, 1, 0, 0];

/// One `EFFECT_SPECIAL_DEFENSE_DOWN_HIT` move: its `secondaryEffectChance` and
/// the damage a level-10 Rattata deals with it to a level-10 Mudkip at the
/// damage draw of 0 (the full random factor), by
/// `((2 * 10 / 5 + 2) * power * 13 / 18) / 50 + 2` with Special Attack 13
/// against Special Defense 18. Every one of the four types is neutral against
/// Water and none is a Normal STAB. Shadow Ball is Ghost, a physical type in
/// this generation, so it runs Attack 19 against Defense 18 instead; the stat
/// it drops is Special Defense all the same.
struct DefenseDropMove {
    id: MoveId,
    chance: u16,
    damage: u32,
}

const DEFENSE_DROP_MOVES: [DefenseDropMove; 4] = [
    // Power 90: 6 * 90 * 13 / 18 = 390, / 50 = 7, + 2.
    DefenseDropMove {
        id: MoveId::PSYCHIC,
        chance: 10,
        damage: 9,
    },
    // Power 80: 6 * 80 * 13 / 18 = 346, / 50 = 6, + 2.
    DefenseDropMove {
        id: MoveId::CRUNCH,
        chance: 20,
        damage: 8,
    },
    // Power 80, physical: 6 * 80 * 19 / 18 = 506, / 50 = 10, + 2.
    DefenseDropMove {
        id: MoveId::SHADOW_BALL,
        chance: 20,
        damage: 12,
    },
    // Power 70: 6 * 70 * 13 / 18 = 303, / 50 = 6, + 2.
    DefenseDropMove {
        id: MoveId::LUSTER_PURGE,
        chance: 50,
        damage: 8,
    },
];

fn script_with(chance: u16) -> SequenceRng {
    SequenceRng::new(
        SETUP
            .into_iter()
            .chain(LANDING)
            .chain([chance])
            .chain(ENEMY_ATTACK),
    )
}

fn drop_turn(move_id: MoveId, enemy: BattlePokemon, chance: u16) -> (Battle, Vec<BattleEvent>) {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![move_id]);
    let mut rng = script_with(chance);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

fn enemy_of(species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, level, vec![TACKLE])
}

fn sp_defense_loss(stage: i8) -> StatStages {
    StatStages {
        sp_defense: StatStage::new(stage).unwrap(),
        ..StatStages::default()
    }
}

fn stat_events(events: &[BattleEvent]) -> Vec<&BattleEvent> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                BattleEvent::StatFell { .. }
                    | BattleEvent::StatWontGoLower { .. }
                    | BattleEvent::StatLossPrevented { .. }
            )
        })
        .collect()
}

fn hit_damage(events: &[BattleEvent], move_id: MoveId) -> u32 {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                move_id: hit_move,
                damage,
                ..
            } if *hit_move == move_id => Some(*damage),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {move_id:?} hit in {events:?}"))
}

fn sp_defense_fell(move_id: MoveId, new_stage: StatStage) -> BattleEvent {
    BattleEvent::StatFell {
        by_player: true,
        move_id,
        stat: ChangedStat::SpDefense,
        new_stage,
        magnitude: 1,
    }
}

#[test]
fn the_roll_just_below_each_threshold_lowers_special_defense_and_the_roll_at_it_does_not() {
    for DefenseDropMove { id, chance, damage } in DEFENSE_DROP_MOVES {
        let (landed, landed_events) = drop_turn(id, enemy_of(MUDKIP, 10), chance - 1);
        assert_eq!(
            landed_events[1],
            BattleEvent::Hit {
                by_player: true,
                move_id: id,
                damage,
                is_critical: false,
            },
            "{id:?}: {landed_events:?}"
        );
        let after_hit = landed_events[2..]
            .iter()
            .find(|event| !matches!(event, BattleEvent::TypeEffectiveness { .. }));
        assert_eq!(
            after_hit,
            Some(&sp_defense_fell(id, StatStage::new(-1).unwrap())),
            "{id:?}: {landed_events:?}"
        );
        assert_eq!(landed.enemy().stages(), sp_defense_loss(-1), "{id:?}");

        let (missed_roll, missed_events) = drop_turn(id, enemy_of(MUDKIP, 10), chance);
        assert_eq!(hit_damage(&missed_events, id), damage, "{id:?}");
        assert!(
            stat_events(&missed_events).is_empty(),
            "{id:?}: {missed_events:?}"
        );
        assert_eq!(
            missed_roll.enemy().stages(),
            StatStages::default(),
            "{id:?}"
        );
    }
}

/// Two turns of Psychic at a level-40 Rattata against a level-40 Mudkip: the
/// first hit lands the drop, the second runs against the lowered Special
/// Defense and draws a failing roll so the stage stays at -1.
#[test]
fn the_lowered_special_defense_strengthens_the_next_special_hit() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 40, vec![MoveId::PSYCHIC]);
    let mut rng = SequenceRng::new(
        SETUP
            .into_iter()
            .chain(LANDING)
            .chain([9])
            .chain(ENEMY_ATTACK)
            .chain(NEXT_TURN_SETUP)
            .chain(LANDING)
            .chain([10])
            .chain(ENEMY_ATTACK),
    );
    let mut battle = Battle::new(dex, player, enemy_of(MUDKIP, 40), false, &mut rng).unwrap();
    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(battle.enemy().stages(), sp_defense_loss(-1));
    let second = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    // `((2 * 40 / 5 + 2) * 90 * 37 / sp_defense) / 50 + 2` with Special
    // Attack 37 and Special Defense 57, then 38 once one stage lower.
    assert_eq!(hit_damage(&first, MoveId::PSYCHIC), 23);
    assert_eq!(hit_damage(&second, MoveId::PSYCHIC), 33);
    assert_eq!(battle.enemy().stages(), sp_defense_loss(-1));
}

/// Serene Grace doubles the chance, which is unported where the drop can land,
/// so both screens refuse it rather than silently ignoring the doubling: the
/// enemy's moveset at construction and the player's selection before any draw.
#[test]
fn a_serene_grace_special_defense_drop_move_is_refused_before_any_draw() {
    let dex = Dex::new();
    let refusal = Some(BattleError::UnportedAbilityInteraction(
        AbilityId::SERENE_GRACE,
    ));
    for DefenseDropMove { id, .. } in DEFENSE_DROP_MOVES {
        let serene_grace_enemy = max_iv_mon(&dex, DUNSPARCE, 20, vec![id]);
        assert_eq!(serene_grace_enemy.ability(), AbilityId::SERENE_GRACE);
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            Battle::new(
                Dex::new(),
                enemy_of(MUDKIP, 5),
                serene_grace_enemy,
                false,
                &mut rng
            )
            .err(),
            refusal,
            "{id:?}"
        );
        rng.assert_exhausted();

        let player = max_iv_mon(&dex, DUNSPARCE, 20, vec![id]);
        // Only the constructor's turn-number seed draw; the refused selection spends none.
        let mut rng = SequenceRng::new([0]);
        let mut battle =
            Battle::new(Dex::new(), player, enemy_of(MUDKIP, 5), false, &mut rng).unwrap();
        let turn_error = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();
        assert_eq!(Some(turn_error.error()), refusal, "{id:?}");
        rng.assert_exhausted();
    }
}

/// A forced accuracy miss ends the script before the chance draw, leaving the
/// accuracy draw as the move's only one.
#[test]
fn a_missed_special_defense_drop_move_spends_exactly_one_draw_and_lowers_nothing() {
    for DefenseDropMove { id, .. } in DEFENSE_DROP_MOVES {
        let dex = Dex::new();
        let mut player = max_iv_mon(&dex, RATTATA, 10, vec![id]);
        player.stages_mut().accuracy = StatStage::MIN;
        let mut rng = SequenceRng::new(SETUP.into_iter().chain([99]).chain(ENEMY_ATTACK));
        let mut battle = Battle::new(dex, player, enemy_of(MUDKIP, 10), false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        rng.assert_exhausted();
        assert!(
            events.contains(&BattleEvent::Missed {
                by_player: true,
                move_id: id
            }),
            "{id:?}: fixture sanity -- the accuracy check must fail: {events:?}"
        );
        assert!(stat_events(&events).is_empty(), "{id:?}: {events:?}");
        assert_eq!(battle.enemy().stages(), StatStages::default(), "{id:?}");
    }
}

#[test]
fn clear_body_white_smoke_and_shield_dust_keep_the_draw_and_stay_silent() {
    for (species, ability) in [
        (BELDUM, AbilityId::CLEAR_BODY),
        (WURMPLE, AbilityId::SHIELD_DUST),
        (TORKOAL, AbilityId::WHITE_SMOKE),
    ] {
        for DefenseDropMove { id, .. } in DEFENSE_DROP_MOVES {
            let enemy = enemy_of(species, 10);
            assert_eq!(enemy.ability(), ability);
            let (battle, events) = drop_turn(id, enemy, 0);

            assert!(
                events.iter().any(
                    |event| matches!(event, BattleEvent::Hit { move_id, .. } if *move_id == id)
                ),
                "{id:?} into species {species}: the hit must land for the guard to be reached: {events:?}"
            );
            assert!(
                !battle.enemy().is_fainted(),
                "{id:?} into species {species}"
            );
            assert!(
                stat_events(&events).is_empty(),
                "{id:?} into species {species}: a secondary is silent where a stat-lowering move would announce: {events:?}"
            );
            assert_eq!(battle.enemy().stages(), StatStages::default());
        }
    }
}

/// Hyper Cutter guards Attack and Keen Eye Accuracy, so each leaves the
/// Special Defense drop to land.
#[test]
fn hyper_cutter_and_keen_eye_do_not_stop_the_special_defense_drop() {
    for (species, level, ability) in [
        (PINSIR, 10, AbilityId::HYPER_CUTTER),
        (HITMONCHAN, 8, AbilityId::KEEN_EYE),
    ] {
        for DefenseDropMove { id, .. } in DEFENSE_DROP_MOVES {
            let enemy = enemy_of(species, level);
            assert_eq!(enemy.ability(), ability);
            let (battle, events) = drop_turn(id, enemy, 0);
            assert_eq!(
                stat_events(&events).len(),
                1,
                "{id:?} into {ability:?}: {events:?}"
            );
            assert_eq!(battle.enemy().stages(), sp_defense_loss(-1), "{id:?}");
        }
    }
}

#[test]
fn the_guarding_species_carry_the_abilities_the_matrix_names() {
    let dex = Dex::new();
    for (species, ability) in [
        (BELDUM, AbilityId::CLEAR_BODY),
        (WURMPLE, AbilityId::SHIELD_DUST),
        (TORKOAL, AbilityId::WHITE_SMOKE),
        (PINSIR, AbilityId::HYPER_CUTTER),
        (HITMONCHAN, AbilityId::KEEN_EYE),
    ] {
        assert_eq!(
            max_iv_mon_with_personality(&dex, species, 5, vec![TACKLE], 0).ability(),
            ability,
            "species {species}"
        );
    }
}

#[test]
fn a_target_already_at_minus_six_is_left_alone_without_a_message() {
    for DefenseDropMove { id, .. } in DEFENSE_DROP_MOVES {
        let mut enemy = enemy_of(WAILORD, 10);
        enemy.stages_mut().sp_defense = StatStage::MIN;
        let (battle, events) = drop_turn(id, enemy, 0);

        assert!(stat_events(&events).is_empty(), "{id:?}: {events:?}");
        assert_eq!(battle.enemy().stages().sp_defense, StatStage::MIN, "{id:?}");
    }
}

#[test]
fn a_target_at_minus_five_is_lowered_to_the_floor() {
    for DefenseDropMove { id, .. } in DEFENSE_DROP_MOVES {
        let mut enemy = enemy_of(WAILORD, 10);
        enemy.stages_mut().sp_defense = StatStage::new(-5).unwrap();
        let (battle, events) = drop_turn(id, enemy, 0);

        assert!(
            events.contains(&sp_defense_fell(id, StatStage::MIN)),
            "{id:?}: {events:?}"
        );
        assert_eq!(battle.enemy().stages().sp_defense, StatStage::MIN, "{id:?}");
    }
}

/// The chance draw precedes the faint guard, so a lethal landed roll still
/// spends it but applies nothing (`battle_script_commands.c:2261-2264`,
/// `:2908-2930`).
#[test]
fn a_lethal_special_defense_drop_move_spends_four_draws_but_never_lowers_a_fainted_target() {
    for DefenseDropMove { id, .. } in DEFENSE_DROP_MOVES {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 50, vec![id]);
        let mut enemy = enemy_of(MUDKIP, 5);
        enemy.apply_damage(enemy.stats().max_hp - 1);
        let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain([0]));
        let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert!(
            events.contains(&BattleEvent::Fainted { by_player: false }),
            "{id:?}: fixture sanity -- the hit must be lethal: {events:?}"
        );
        assert!(stat_events(&events).is_empty(), "{id:?}: {events:?}");
        rng.assert_exhausted();
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon), "{id:?}");
        assert_eq!(battle.enemy().stages(), StatStages::default(), "{id:?}");
    }
}
