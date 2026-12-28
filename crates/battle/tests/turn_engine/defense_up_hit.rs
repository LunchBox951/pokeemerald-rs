//! `EFFECT_DEFENSE_UP_HIT` (Steel Wing) driven through complete turns: a hit's
//! 10% secondary raises the *user's* Defense, never the target's
//! (`BattleScript_EffectDefenseUpHit`, `pokeemerald/data/battle_scripts_1.s:1764-1766`,
//! through `SetMoveEffect`'s `MOVE_EFFECT_AFFECTS_USER`,
//! `src/battle_script_commands.c:2240-2267,2644-2664`).
//!
//! `Cmd_seteffectwithchance` takes its drawing branch (`:2908-2930`), so a
//! landed hit spends accuracy, critical, damage and chance draws, and the
//! roll `Random() % 100 < 10` separates 9 from 10.

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, ChangedStat, Dex, PlayerAction,
    StatStage, StatStages,
};

const TACKLE: MoveId = MoveId::TACKLE;
const STEEL_WING: MoveId = MoveId::STEEL_WING;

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

/// A level-10 Rattata's Steel Wing against a level-10 Zigzagoon at the damage
/// draw of 0: `((2 * 10 / 5 + 2) * 70 * 19 / 16) / 50 + 2` with Attack 19
/// against Defense 16, neutral and without STAB.
const STEEL_WING_DAMAGE: u32 = 11;

fn defense_stage(stage: i8) -> StatStage {
    StatStage::new(stage).unwrap()
}

fn defense_only(stage: i8) -> StatStages {
    StatStages {
        defense: defense_stage(stage),
        ..StatStages::default()
    }
}

fn stat_rose(by_player: bool, new_stage: i8) -> BattleEvent {
    BattleEvent::StatRose {
        by_player,
        move_id: STEEL_WING,
        stat: ChangedStat::Defense,
        new_stage: defense_stage(new_stage),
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

fn hit_damage(events: &[BattleEvent], by_player: bool) -> u32 {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                by_player: side,
                move_id,
                damage,
                ..
            } if *side == by_player && *move_id == STEEL_WING => Some(*damage),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no Steel Wing hit in {events:?}"))
}

fn rattata_with_steel_wing(level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), RATTATA, level, vec![STEEL_WING])
}

fn plain(species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, level, vec![TACKLE])
}

/// The faster Rattata uses Steel Wing first, then the other side Tackles.
fn turn(player: BattlePokemon, enemy: BattlePokemon, chance: u16) -> (Battle, Vec<BattleEvent>) {
    let mut rng = SequenceRng::new(
        SETUP
            .into_iter()
            .chain(LANDING)
            .chain([chance])
            .chain(TACKLE_TURN),
    );
    let mut battle = Battle::new(Dex::new(), player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

#[test]
fn the_player_roll_nine_raises_defense_and_roll_ten_does_not() {
    let (landed, events) = turn(rattata_with_steel_wing(10), plain(ZIGZAGOON, 10), 9);
    assert_eq!(
        events[1],
        BattleEvent::Hit {
            by_player: true,
            move_id: STEEL_WING,
            damage: STEEL_WING_DAMAGE,
            is_critical: false,
        }
    );
    assert_eq!(self_stat_events(&events), vec![&stat_rose(true, 1)]);
    assert_eq!(landed.player().stages(), defense_only(1));
    assert_eq!(landed.enemy().stages(), StatStages::default());

    let (missed_roll, events) = turn(rattata_with_steel_wing(10), plain(ZIGZAGOON, 10), 10);
    assert_eq!(hit_damage(&events, true), STEEL_WING_DAMAGE);
    assert!(self_stat_events(&events).is_empty(), "{events:?}");
    assert_eq!(missed_roll.player().stages(), StatStages::default());
    assert_eq!(missed_roll.enemy().stages(), StatStages::default());
}

#[test]
fn the_enemy_roll_nine_raises_its_own_defense_and_roll_ten_does_not() {
    let (landed, events) = turn(plain(ZIGZAGOON, 10), rattata_with_steel_wing(10), 9);
    assert_eq!(hit_damage(&events, false), STEEL_WING_DAMAGE);
    assert_eq!(self_stat_events(&events), vec![&stat_rose(false, 1)]);
    assert_eq!(landed.enemy().stages(), defense_only(1));
    assert_eq!(landed.player().stages(), StatStages::default());

    let (missed_roll, events) = turn(plain(ZIGZAGOON, 10), rattata_with_steel_wing(10), 10);
    assert_eq!(hit_damage(&events, false), STEEL_WING_DAMAGE);
    assert!(self_stat_events(&events).is_empty(), "{events:?}");
    assert_eq!(missed_roll.enemy().stages(), StatStages::default());
    assert_eq!(missed_roll.player().stages(), StatStages::default());
}

#[test]
fn plus_five_rises_to_plus_six_and_plus_six_stays_without_an_event() {
    for by_player in [true, false] {
        let (mut user, mut other) = (rattata_with_steel_wing(10), plain(ZIGZAGOON, 10));
        user.stages_mut().defense = defense_stage(5);
        let run = |user, other| {
            if by_player {
                turn(user, other, 9)
            } else {
                turn(other, user, 9)
            }
        };
        let (battle, events) = run(user, other);
        let user_after = if by_player {
            battle.player()
        } else {
            battle.enemy()
        };
        assert_eq!(
            user_after.stages(),
            defense_only(6),
            "player user: {by_player}"
        );
        assert_eq!(self_stat_events(&events), vec![&stat_rose(by_player, 6)]);

        (user, other) = (rattata_with_steel_wing(10), plain(ZIGZAGOON, 10));
        user.stages_mut().defense = StatStage::MAX;
        let (battle, events) = run(user, other);
        let (user_after, other_after) = if by_player {
            (battle.player(), battle.enemy())
        } else {
            (battle.enemy(), battle.player())
        };
        assert_eq!(
            user_after.stages(),
            defense_only(6),
            "player user: {by_player}"
        );
        assert_eq!(other_after.stages(), StatStages::default());
        assert!(
            self_stat_events(&events).is_empty(),
            "player user {by_player}: a capped secondary is silent: {events:?}"
        );
    }
}

/// The user survives, so the rise lands even though the target faints in the
/// same hit: the effect battler is the user, and `SetMoveEffect`'s `hp == 0`
/// guard reads the user (`battle_script_commands.c:2240-2264`).
#[test]
fn a_surviving_user_still_gains_defense_when_the_hit_knocks_the_target_out() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 50, vec![STEEL_WING]);
    let mut enemy = plain(ZIGZAGOON, 5);
    enemy.apply_damage(enemy.stats().max_hp - 1);
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain([9]));
    let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    let rose = events.iter().position(|e| *e == stat_rose(true, 1));
    let fainted = events
        .iter()
        .position(|e| *e == BattleEvent::Fainted { by_player: false });
    assert!(rose.is_some() && fainted.is_some(), "{events:?}");
    assert!(
        rose < fainted,
        "the rise precedes the target's faint: {events:?}"
    );
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
    assert_eq!(battle.player().stages(), defense_only(1));
    assert_eq!(battle.enemy().stages(), StatStages::default());
}

/// Shield Dust and Clear Body guard the target's own effects and stat drops;
/// neither reaches a rise applied to the user.
#[test]
fn a_shield_dust_or_clear_body_target_neither_blocks_the_rise_nor_changes() {
    for (species, ability) in [
        (WURMPLE, AbilityId::SHIELD_DUST),
        (BELDUM, AbilityId::CLEAR_BODY),
    ] {
        let enemy = plain(species, 10);
        assert_eq!(enemy.ability(), ability);
        let (battle, events) = turn(rattata_with_steel_wing(10), enemy, 9);
        assert!(!battle.enemy().is_fainted(), "{ability:?}: {events:?}");
        assert_eq!(self_stat_events(&events), vec![&stat_rose(true, 1)]);
        assert_eq!(battle.player().stages(), defense_only(1), "{ability:?}");
        assert_eq!(
            battle.enemy().stages(),
            StatStages::default(),
            "{ability:?}"
        );
    }
}

#[test]
fn a_user_with_shield_dust_still_gains_defense() {
    let player = max_iv_mon(&Dex::new(), WURMPLE, 10, vec![STEEL_WING]);
    assert_eq!(player.ability(), AbilityId::SHIELD_DUST);
    // Slower than the Wurmple, so it still moves first.
    let (battle, events) = turn(player, plain(SNORLAX, 5), 9);
    assert_eq!(self_stat_events(&events), vec![&stat_rose(true, 1)]);
    assert_eq!(battle.player().stages(), defense_only(1));
}

/// A forced accuracy miss ends the script before the chance draw, leaving the
/// accuracy draw as the move's only one, and nothing is raised.
#[test]
fn a_missed_steel_wing_spends_exactly_one_draw_and_raises_nothing() {
    for by_player in [true, false] {
        let mut user = rattata_with_steel_wing(10);
        user.stages_mut().accuracy = StatStage::MIN;
        let other = plain(ZIGZAGOON, 10);
        let (player, enemy) = if by_player {
            (user, other)
        } else {
            (other, user)
        };
        let mut rng = SequenceRng::new(SETUP.into_iter().chain([99]).chain(TACKLE_TURN));
        let mut battle = Battle::new(Dex::new(), player, enemy, false, None, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        rng.assert_exhausted();
        assert!(
            events.contains(&BattleEvent::Missed {
                by_player,
                move_id: STEEL_WING
            }),
            "player user {by_player}: fixture sanity: {events:?}"
        );
        assert!(self_stat_events(&events).is_empty(), "{events:?}");
        let (user_after, other_after) = if by_player {
            (battle.player(), battle.enemy())
        } else {
            (battle.enemy(), battle.player())
        };
        assert_eq!(user_after.stages().defense, StatStage::default());
        assert_eq!(other_after.stages(), StatStages::default());
    }
}

/// Serene Grace's doubling is unported, so both screens refuse it before any
/// draw -- even into a target whose abilities would block a target-side effect.
#[test]
fn a_serene_grace_steel_wing_user_is_refused_before_any_draw() {
    let refusal = Some(BattleError::UnportedAbilityInteraction(
        AbilityId::SERENE_GRACE,
    ));
    for target in [ZIGZAGOON, WURMPLE, BELDUM] {
        let serene_grace_enemy = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![STEEL_WING]);
        assert_eq!(serene_grace_enemy.ability(), AbilityId::SERENE_GRACE);
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            Battle::new(
                Dex::new(),
                plain(target, 5),
                serene_grace_enemy,
                false,
                None,
                &mut rng
            )
            .err(),
            refusal,
            "target {target}"
        );
        rng.assert_exhausted();

        let player = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![STEEL_WING]);
        // Only the constructor's turn-number seed draw; the refused selection spends none.
        let mut rng = SequenceRng::new([0]);
        let mut battle =
            Battle::new(Dex::new(), player, plain(target, 5), false, None, &mut rng).unwrap();
        let turn_error = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();
        assert_eq!(Some(turn_error.error()), refusal, "target {target}");
        rng.assert_exhausted();
    }
}

/// Metal Claw shares the self-boost shape but is a different effect, still
/// refused at selection.
#[test]
fn an_unported_self_boost_sibling_stays_refused() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![MoveId::METAL_CLAW]);
    let mut rng = SequenceRng::new([0]);
    let mut battle = Battle::new(dex, player, plain(ZIGZAGOON, 10), false, None, &mut rng).unwrap();
    let turn_error = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap_err();
    assert_eq!(
        turn_error.error(),
        BattleError::UnsupportedMoveEffect(MoveId::METAL_CLAW)
    );
}
