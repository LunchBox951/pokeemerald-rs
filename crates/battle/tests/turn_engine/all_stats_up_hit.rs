//! `EFFECT_ALL_STATS_UP_HIT` (Ancient Power, Silver Wind) driven through
//! complete turns: a landed hit's 10% secondary raises the *user's* Attack,
//! Defense, Speed, Special Attack and Special Defense one stage each, in that
//! order (`BattleScript_EffectAllStatsUpHit`,
//! `pokeemerald/data/battle_scripts_1.s:1772-1774`; `BattleScript_AllStatsUp`,
//! `:3452-3486`; `SetMoveEffect`, `src/battle_script_commands.c:2814-2817`).
//!
//! `Cmd_seteffectwithchance` takes its drawing branch (`:2908-2930`), so a
//! landed hit spends accuracy, critical, damage and chance draws, and the roll
//! `Random() % 100 < 10` separates 9 from 10. A maxed stat is reported and
//! marks the move missed (`ChangeStatBuffs`, `:7091-7092`), unless all five
//! are maxed, which returns before any command.

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, ChangedStat, Dex, PlayerAction,
    StatStage, StatStages,
};

const ANCIENT_POWER: MoveId = MoveId::ANCIENT_POWER;
const SILVER_WIND: MoveId = MoveId::SILVER_WIND;
const BOTH_MOVES: [MoveId; 2] = [ANCIENT_POWER, SILVER_WIND];

/// `SPECIES_RATTATA`, outspeeding the slower mons below at the levels used.
const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Clear Body in its only ability slot.
const BELDUM: u16 = SpeciesId::BELDUM.0;
/// Slow and bulky enough to survive a user with a maxed Attack stage, and to
/// move after a level-30 Rattata at level 40.
const SNORLAX: u16 = SpeciesId::SNORLAX.0;
/// Serene Grace in its first ability slot.
const DUNSPARCE: u16 = 206;
/// Rough Skin in its only ability slot.
const CARVANHA: u16 = 330;

/// The constructor, turn-start and enemy-selection draws.
const SETUP: [u16; 3] = [0, 0, 0];
/// A move's accuracy, no-crit and damage draws.
const LANDING: [u16; 3] = [0, 1, 0];
/// Tackle's landing draws and its discarded chance draw.
const TACKLE_TURN: [u16; 4] = [0, 1, 0, 0];

/// The five raised stats in the order the script raises them.
const ORDER: [ChangedStat; 5] = [
    ChangedStat::Attack,
    ChangedStat::Defense,
    ChangedStat::Speed,
    ChangedStat::SpAttack,
    ChangedStat::SpDefense,
];

fn stage(value: i8) -> StatStage {
    StatStage::new(value).unwrap()
}

/// Stages for the five raised stats in [`ORDER`], leaving Accuracy and Evasion
/// at `rest`.
fn five(values: [i8; 5], rest: StatStages) -> StatStages {
    StatStages {
        attack: stage(values[0]),
        defense: stage(values[1]),
        speed: stage(values[2]),
        sp_attack: stage(values[3]),
        sp_defense: stage(values[4]),
        ..rest
    }
}

fn set_five(mon: &mut BattlePokemon, values: [i8; 5]) {
    let rest = mon.stages();
    *mon.stages_mut() = five(values, rest);
}

fn stat_rose(by_player: bool, move_id: MoveId, stat: ChangedStat, new_stage: i8) -> BattleEvent {
    BattleEvent::StatRose {
        by_player,
        move_id,
        stat,
        new_stage: stage(new_stage),
        magnitude: 1,
    }
}

fn stat_capped(by_player: bool, move_id: MoveId, stat: ChangedStat) -> BattleEvent {
    BattleEvent::StatWontGoHigher {
        by_player,
        move_id,
        stat,
    }
}

fn self_stat_events(events: &[BattleEvent]) -> Vec<BattleEvent> {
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
        .copied()
        .collect()
}

fn user_with(move_id: MoveId, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), RATTATA, level, vec![move_id])
}

fn plain(species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, level, vec![MoveId::TACKLE])
}

fn sides(battle: &Battle, by_player: bool) -> (&BattlePokemon, &BattlePokemon) {
    if by_player {
        (battle.player(), battle.enemy())
    } else {
        (battle.enemy(), battle.player())
    }
}

/// The faster user uses its move first, then the other side Tackles.
fn turn(
    user: BattlePokemon,
    other: BattlePokemon,
    by_player: bool,
    chance: u16,
) -> (Battle, Vec<BattleEvent>) {
    let (player, enemy) = if by_player {
        (user, other)
    } else {
        (other, user)
    };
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

fn all_rose(by_player: bool, move_id: MoveId, from: [i8; 5]) -> Vec<BattleEvent> {
    ORDER
        .into_iter()
        .zip(from)
        .map(|(stat, before)| stat_rose(by_player, move_id, stat, before + 1))
        .collect()
}

#[test]
fn roll_nine_raises_the_five_stats_in_order_and_roll_ten_does_not() {
    for move_id in BOTH_MOVES {
        for by_player in [true, false] {
            let mut user = user_with(move_id, 30);
            // Accuracy and Evasion must be left exactly as they were.
            user.stages_mut().accuracy = stage(1);
            user.stages_mut().evasion = stage(2);
            let rest = user.stages();
            let (landed, events) = turn(user.clone(), plain(SNORLAX, 40), by_player, 9);
            let (user_after, other_after) = sides(&landed, by_player);
            assert_eq!(
                self_stat_events(&events),
                all_rose(by_player, move_id, [0; 5]),
                "{move_id:?} player user {by_player}"
            );
            assert_eq!(user_after.stages(), five([1; 5], rest));
            assert_eq!(other_after.stages(), StatStages::default());

            let (missed_roll, events) = turn(user, plain(SNORLAX, 40), by_player, 10);
            assert!(self_stat_events(&events).is_empty(), "{events:?}");
            assert!(events
                .iter()
                .any(|event| matches!(event, BattleEvent::Hit { .. })));
            let (user_after, other_after) = sides(&missed_roll, by_player);
            assert_eq!(user_after.stages(), rest);
            assert_eq!(other_after.stages(), StatStages::default());
        }
    }
}

/// The clamp raises a +5 stat to +6 and still reports it, rather than taking
/// the all-capped return.
#[test]
fn plus_five_stats_rise_to_plus_six_with_five_events() {
    for move_id in BOTH_MOVES {
        let mut user = user_with(move_id, 30);
        set_five(&mut user, [5; 5]);
        let (battle, events) = turn(user, plain(SNORLAX, 40), true, 9);
        assert_eq!(self_stat_events(&events), all_rose(true, move_id, [5; 5]));
        assert_eq!(
            battle.player().stages(),
            five([6; 5], StatStages::default())
        );
    }
}

/// With all five stats maxed the script returns before any command: no report
/// and no missed result.
#[test]
fn all_five_maxed_is_silent_and_leaves_the_stages_alone() {
    for move_id in BOTH_MOVES {
        for by_player in [true, false] {
            let mut user = user_with(move_id, 30);
            set_five(&mut user, [6; 5]);
            let (battle, events) = turn(user, plain(SNORLAX, 40), by_player, 9);
            assert!(self_stat_events(&events).is_empty(), "{events:?}");
            let (user_after, other_after) = sides(&battle, by_player);
            assert_eq!(user_after.stages(), five([6; 5], StatStages::default()));
            assert_eq!(other_after.stages(), StatStages::default());
        }
    }
}

/// A maxed stat reports `StatWontGoHigher` in its own position, and every other
/// stat still rises: the script neither stops nor skips later commands.
#[test]
fn one_maxed_stat_is_reported_in_place_and_the_rest_rise() {
    for move_id in BOTH_MOVES {
        for (maxed, stat) in ORDER.into_iter().enumerate() {
            let mut before = [0; 5];
            before[maxed] = 6;
            let mut user = user_with(move_id, 30);
            set_five(&mut user, before);
            let (battle, events) = turn(user, plain(SNORLAX, 40), true, 9);

            let expected: Vec<BattleEvent> = ORDER
                .into_iter()
                .enumerate()
                .map(|(index, each)| {
                    if index == maxed {
                        stat_capped(true, move_id, stat)
                    } else {
                        stat_rose(true, move_id, each, 1)
                    }
                })
                .collect();
            assert_eq!(self_stat_events(&events), expected, "{move_id:?} {stat:?}");
            let mut after = [1; 5];
            after[maxed] = 6;
            assert_eq!(
                battle.player().stages(),
                five(after, StatStages::default()),
                "{move_id:?} {stat:?}"
            );
            assert_eq!(battle.enemy().stages(), StatStages::default());
        }
    }
}

#[test]
fn only_special_defense_below_the_cap_still_rises_after_four_capped_reports() {
    let mut user = user_with(SILVER_WIND, 30);
    set_five(&mut user, [6, 6, 6, 6, 5]);
    let (battle, events) = turn(user, plain(SNORLAX, 40), true, 9);
    let mut expected: Vec<BattleEvent> = ORDER[..4]
        .iter()
        .map(|&stat| stat_capped(true, SILVER_WIND, stat))
        .collect();
    expected.push(stat_rose(true, SILVER_WIND, ChangedStat::SpDefense, 6));
    assert_eq!(self_stat_events(&events), expected);
    assert_eq!(
        battle.player().stages(),
        five([6; 5], StatStages::default())
    );
}

/// The user moves after a Speed-boosted Carvanha, so its move is
/// the last action and the target's landed-move record is what it left. The
/// Carvanha's Rough Skin runs on contact only if the move was not marked missed.
fn contact_turn(user: BattlePokemon, chance: u16) -> (Battle, Vec<BattleEvent>) {
    let mut rng = SequenceRng::new(
        SETUP
            .into_iter()
            .chain(TACKLE_TURN)
            .chain(LANDING)
            .chain([chance]),
    );
    let mut target = plain(CARVANHA, 60);
    assert_eq!(target.ability(), AbilityId::ROUGH_SKIN);
    // Moves before even a user whose Speed is maxed.
    target.stages_mut().speed = StatStage::MAX;
    // Survives a user whose Attack is maxed.
    target.stages_mut().defense = StatStage::MAX;
    let mut battle = Battle::new(Dex::new(), user, target, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert!(!battle.enemy().is_fainted());
    (battle, events)
}

fn rough_skin_hurt_the_user(events: &[BattleEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::RoughSkinDamage {
                by_player: true,
                ..
            }
        )
    })
}

fn enemy_landed(battle: &Battle) -> LastLandedMove {
    battle.battler_state(BattlerSide::Enemy).last_landed_move()
}

#[test]
fn a_maxed_stat_marks_ancient_powers_contact_move_missed() {
    let cases: [([i8; 5], u16, bool, bool); 4] = [
        // (stages, chance roll, Rough Skin runs, move counts as landed)
        ([0; 5], 9, true, true),
        ([6, 0, 0, 0, 0], 9, false, false),
        ([6; 5], 9, true, true),
        ([6, 0, 0, 0, 0], 10, true, true),
    ];
    for (before, chance, rough_skin, landed) in cases {
        let mut user = user_with(ANCIENT_POWER, 50);
        set_five(&mut user, before);
        let (battle, events) = contact_turn(user, chance);
        assert_eq!(
            rough_skin_hurt_the_user(&events),
            rough_skin,
            "{before:?} roll {chance}: {events:?}"
        );
        assert!(
            events.iter().any(|event| matches!(
                event,
                BattleEvent::Hit {
                    by_player: true,
                    ..
                }
            )),
            "the damage still lands: {events:?}"
        );
        let expected = if landed {
            LastLandedMove::Move(ANCIENT_POWER)
        } else {
            LastLandedMove::Unavailable
        };
        assert_eq!(enemy_landed(&battle), expected, "{before:?} roll {chance}");
        // A surviving target still records its attacker.
        assert_eq!(
            battle.battler_state(BattlerSide::Enemy).last_hitter(),
            Some(BattlerSide::Player)
        );
    }
}

/// Silver Wind makes no contact, so Rough Skin never answers it; its mixed-cap
/// result still makes the landed record unavailable.
#[test]
fn silver_wind_never_triggers_rough_skin_but_still_records_the_cap() {
    for (before, expected) in [
        ([0; 5], LastLandedMove::Move(SILVER_WIND)),
        ([0, 0, 0, 6, 0], LastLandedMove::Unavailable),
        ([6; 5], LastLandedMove::Move(SILVER_WIND)),
    ] {
        let mut user = user_with(SILVER_WIND, 50);
        set_five(&mut user, before);
        let (battle, events) = contact_turn(user, 9);
        assert!(!rough_skin_hurt_the_user(&events), "{events:?}");
        assert_eq!(enemy_landed(&battle), expected, "{before:?}");
    }
}

/// The user survives, so the rise lands even though the target faints in the
/// same hit: the effect battler is the user, and `SetMoveEffect`'s `hp == 0`
/// guard reads the user (`battle_script_commands.c:2240-2264`).
#[test]
fn a_surviving_user_still_rises_when_the_hit_knocks_the_target_out() {
    for move_id in BOTH_MOVES {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 50, vec![move_id]);
        let mut enemy = plain(ZIGZAGOON, 5);
        enemy.apply_damage(enemy.stats().max_hp - 1);
        let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain([9]));
        let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        rng.assert_exhausted();
        assert_eq!(self_stat_events(&events), all_rose(true, move_id, [0; 5]));
        let rose = events
            .iter()
            .position(|event| matches!(event, BattleEvent::StatRose { .. }))
            .unwrap();
        let fainted = events
            .iter()
            .position(|event| *event == BattleEvent::Fainted { by_player: false })
            .unwrap();
        assert!(rose < fainted, "{events:?}");
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
        assert_eq!(
            battle.player().stages(),
            five([1; 5], StatStages::default())
        );
        assert_eq!(battle.enemy().stages(), StatStages::default());
    }
}

/// Shield Dust and Clear Body guard the target's own effects and stat drops;
/// neither reaches a rise applied to the user.
#[test]
fn a_shield_dust_or_clear_body_target_does_not_block_the_rise() {
    for (species, ability) in [
        (WURMPLE, AbilityId::SHIELD_DUST),
        (BELDUM, AbilityId::CLEAR_BODY),
    ] {
        for move_id in BOTH_MOVES {
            let enemy = plain(species, 10);
            assert_eq!(enemy.ability(), ability);
            let (battle, events) = turn(user_with(move_id, 10), enemy, true, 9);
            assert_eq!(
                self_stat_events(&events),
                all_rose(true, move_id, [0; 5]),
                "{ability:?}"
            );
            assert_eq!(
                battle.player().stages(),
                five([1; 5], StatStages::default())
            );
            assert_eq!(battle.enemy().stages(), StatStages::default());
        }
    }
}

#[test]
fn a_user_with_shield_dust_still_rises() {
    let player = max_iv_mon(&Dex::new(), WURMPLE, 10, vec![ANCIENT_POWER]);
    assert_eq!(player.ability(), AbilityId::SHIELD_DUST);
    // Slower than the Wurmple, so it still moves first.
    let (battle, events) = turn(player, plain(SNORLAX, 5), true, 9);
    assert_eq!(
        self_stat_events(&events),
        all_rose(true, ANCIENT_POWER, [0; 5])
    );
    assert_eq!(
        battle.player().stages(),
        five([1; 5], StatStages::default())
    );
}

/// A forced accuracy miss ends the script before the chance draw, leaving the
/// accuracy draw as the move's only one.
#[test]
fn a_miss_spends_exactly_the_accuracy_draw_and_raises_nothing() {
    for move_id in BOTH_MOVES {
        for by_player in [true, false] {
            let mut user = user_with(move_id, 10);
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
                events.contains(&BattleEvent::Missed { by_player, move_id }),
                "fixture sanity: {events:?}"
            );
            assert!(self_stat_events(&events).is_empty(), "{events:?}");
            let (user_after, other_after) = sides(&battle, by_player);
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
    for move_id in BOTH_MOVES {
        for target in [ZIGZAGOON, WURMPLE, BELDUM] {
            let serene_grace_enemy = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![move_id]);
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

            let player = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![move_id]);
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
}
