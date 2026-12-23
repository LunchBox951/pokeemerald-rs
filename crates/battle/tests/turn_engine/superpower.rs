//! `EFFECT_SUPERPOWER` driven through complete turns: ordinary damage, then a
//! certain one-stage Attack drop and a certain one-stage Defense drop on the
//! *user* (`BattleScript_EffectSuperpower`, `pokeemerald/data/battle_scripts_1.s:2388-2390`;
//! `BattleScript_AtkDefDown`, `:3624-3641`).
//!
//! The effect is prepared with `MOVE_EFFECT_CERTAIN`, so `Cmd_seteffectwithchance`
//! takes its draw-free branch (`src/battle_script_commands.c:2917-2922`) and
//! both `statbuffchange` calls pass `MOVE_EFFECT_CERTAIN` to `ChangeStatBuffs`,
//! which skips the Clear Body, White Smoke and Hyper Cutter guards
//! (`:6987-7033`). Each stat floors on its own: the script attempts Defense
//! even when Attack cannot fall, and either floor marks the whole move
//! `MOVE_RESULT_MISSED` (`:7091-7092`).

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId, Type};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{
    Battle, BattleEvent, BattleOutcome, BattlePokemon, ChangedStat, Dex, PlayerAction, StatStage,
    StatStages,
};

const SUPERPOWER: MoveId = MoveId::SUPERPOWER;

const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
const DUNSPARCE: u16 = 206;
const SNORLAX: u16 = SpeciesId::SNORLAX.0;
/// Clear Body in its only ability slot.
const BELDUM: u16 = SpeciesId::BELDUM.0;
/// White Smoke in its only ability slot.
const TORKOAL: u16 = SpeciesId::TORKOAL.0;
/// Hyper Cutter in its first ability slot.
const KRABBY: u16 = SpeciesId::KRABBY.0;
/// Rough Skin in its only ability slot.
const CARVANHA: u16 = 330;
/// Ghost/Poison: immune to Fighting.
const GASTLY: u16 = SpeciesId::GASTLY.0;

/// The constructor, turn-start and enemy-selection draws.
const SETUP: [u16; 3] = [0, 0, 0];
/// A move's accuracy, no-crit and damage draws: all Superpower spends on a hit.
const LANDING: [u16; 3] = [0, 1, 0];
/// Tackle's landing draws and its discarded chance draw.
const TACKLE_TURN: [u16; 4] = [0, 1, 0, 0];

fn stages(attack: i8, defense: i8) -> StatStages {
    StatStages {
        attack: StatStage::new(attack).unwrap(),
        defense: StatStage::new(defense).unwrap(),
        ..StatStages::default()
    }
}

fn user_at(attack: i8, defense: i8) -> BattlePokemon {
    let mut user = max_iv_mon(&Dex::new(), RATTATA, 10, vec![SUPERPOWER]);
    *user.stages_mut() = stages(attack, defense);
    user
}

fn plain(species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, level, vec![MoveId::TACKLE])
}

fn user_and_other(battle: &Battle, by_player: bool) -> (&BattlePokemon, &BattlePokemon) {
    if by_player {
        (battle.player(), battle.enemy())
    } else {
        (battle.enemy(), battle.player())
    }
}

/// The faster Rattata uses Superpower first, then the bulky target Splashes,
/// which spends no draw. `assert_exhausted` proves the certain effect spent no
/// chance draw.
fn turn(user: BattlePokemon, other: BattlePokemon, by_player: bool) -> (Battle, Vec<BattleEvent>) {
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING));
    let (player, enemy) = if by_player {
        (user, other)
    } else {
        (other, user)
    };
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

fn fell(by_player: bool, stat: ChangedStat, new_stage: i8) -> BattleEvent {
    BattleEvent::UserStatFell {
        by_player,
        move_id: SUPERPOWER,
        stat,
        new_stage: StatStage::new(new_stage).unwrap(),
        magnitude: 1,
    }
}

fn user_falls(events: &[BattleEvent]) -> Vec<&BattleEvent> {
    events
        .iter()
        .filter(|event| matches!(event, BattleEvent::UserStatFell { .. }))
        .collect()
}

fn no_other_stat_events(events: &[BattleEvent]) -> bool {
    !events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::StatRose { .. }
                | BattleEvent::StatWontGoHigher { .. }
                | BattleEvent::StatFell { .. }
                | BattleEvent::StatWontGoLower { .. }
                | BattleEvent::StatLossPrevented { .. }
        )
    })
}

fn position(events: &[BattleEvent], wanted: impl Fn(&BattleEvent) -> bool) -> usize {
    events.iter().position(wanted).unwrap()
}

/// Starting stages, final stages and the ordered `UserStatFell` events.
type FloorCase = ((i8, i8), (i8, i8), &'static [(ChangedStat, i8)]);

/// `(before, after, events)`: Attack's event always precedes Defense's, and a
/// stat at the floor reports nothing while its sibling still falls.
#[test]
fn the_ordered_drops_land_independently_for_every_floor_case() {
    let cases: [FloorCase; 9] = [
        (
            (0, 0),
            (-1, -1),
            &[(ChangedStat::Attack, -1), (ChangedStat::Defense, -1)],
        ),
        ((-6, 0), (-6, -1), &[(ChangedStat::Defense, -1)]),
        ((0, -6), (-1, -6), &[(ChangedStat::Attack, -1)]),
        ((-6, -6), (-6, -6), &[]),
        (
            (-5, -5),
            (-6, -6),
            &[(ChangedStat::Attack, -6), (ChangedStat::Defense, -6)],
        ),
        (
            (-5, 0),
            (-6, -1),
            &[(ChangedStat::Attack, -6), (ChangedStat::Defense, -1)],
        ),
        (
            (0, -5),
            (-1, -6),
            &[(ChangedStat::Attack, -1), (ChangedStat::Defense, -6)],
        ),
        (
            (3, 6),
            (2, 5),
            &[(ChangedStat::Attack, 2), (ChangedStat::Defense, 5)],
        ),
        ((6, -6), (5, -6), &[(ChangedStat::Attack, 5)]),
    ];
    for by_player in [true, false] {
        for ((attack, defense), (after_attack, after_defense), expected) in cases {
            let (battle, events) = turn(
                user_at(attack, defense),
                max_iv_mon(&Dex::new(), SNORLAX, 15, vec![MoveId::SPLASH]),
                by_player,
            );
            let (user, other) = user_and_other(&battle, by_player);
            assert_eq!(
                user.stages(),
                stages(after_attack, after_defense),
                "{attack},{defense} player user {by_player}: {events:?}"
            );
            assert_eq!(other.stages(), StatStages::default());
            let want: Vec<BattleEvent> = expected
                .iter()
                .map(|&(stat, stage)| fell(by_player, stat, stage))
                .collect();
            assert_eq!(
                user_falls(&events),
                want.iter().collect::<Vec<_>>(),
                "{attack},{defense} player user {by_player}"
            );
            assert!(no_other_stat_events(&events), "{events:?}");
            let hit = position(&events, |e| matches!(e, BattleEvent::Hit { .. }));
            let first_fall = events
                .iter()
                .position(|e| matches!(e, BattleEvent::UserStatFell { .. }));
            if let Some(first_fall) = first_fall {
                assert!(hit < first_fall, "{events:?}");
            }
        }
    }
}

/// The user survives, so both drops land even though the target faints in the
/// same hit, ahead of its `Fainted` event; Clear Body, White Smoke and Hyper
/// Cutter never stop a certain self-inflicted drop (`:6987-7033`).
#[test]
fn a_surviving_user_drops_when_the_hit_knocks_the_target_out_whatever_its_ability() {
    for (species, ability) in [
        (RATTATA, None),
        (BELDUM, Some(AbilityId::CLEAR_BODY)),
        (TORKOAL, Some(AbilityId::WHITE_SMOKE)),
        (KRABBY, Some(AbilityId::HYPER_CUTTER)),
    ] {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, species, 50, vec![SUPERPOWER]);
        if let Some(ability) = ability {
            assert_eq!(player.ability(), ability, "{species}");
        }
        let mut enemy = plain(ZIGZAGOON, 5);
        enemy.apply_damage(enemy.stats().max_hp - 1);
        let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING));
        let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        rng.assert_exhausted();
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
        assert_eq!(battle.player().stages(), stages(-1, -1), "{species}");
        assert_eq!(battle.enemy().stages(), StatStages::default());
        assert_eq!(
            user_falls(&events),
            vec![
                &fell(true, ChangedStat::Attack, -1),
                &fell(true, ChangedStat::Defense, -1)
            ],
            "{species}: {events:?}"
        );
        let defense_fall = position(&events, |e| {
            matches!(
                e,
                BattleEvent::UserStatFell {
                    stat: ChangedStat::Defense,
                    ..
                }
            )
        });
        let fainted = position(&events, |e| {
            matches!(e, BattleEvent::Fainted { by_player: false })
        });
        assert!(defense_fall < fainted, "{events:?}");
    }
}

/// A forced accuracy miss ends the script before any effect.
#[test]
fn a_missed_hit_spends_one_draw_and_drops_nothing() {
    for by_player in [true, false] {
        let mut user = user_at(0, 0);
        user.stages_mut().accuracy = StatStage::MIN;
        let (player, enemy) = if by_player {
            (user, plain(ZIGZAGOON, 10))
        } else {
            (plain(ZIGZAGOON, 10), user)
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
                move_id: SUPERPOWER
            }),
            "fixture sanity: {events:?}"
        );
        assert!(user_falls(&events).is_empty(), "{events:?}");
        let (user_after, _) = user_and_other(&battle, by_player);
        assert_eq!(user_after.stages().attack, StatStage::NEUTRAL);
        assert_eq!(user_after.stages().defense, StatStage::NEUTRAL);
    }
}

/// A Ghost-type target is immune to Fighting: the hit has no effect, the
/// certain branch is skipped, and its one discarded `Random() % 100` is spent
/// (`:2917-2930`).
#[test]
fn a_no_effect_hit_spends_the_discarded_chance_draw_and_drops_nothing() {
    let dex = Dex::new();
    let enemy = max_iv_mon(&dex, GASTLY, 20, vec![MoveId::SPLASH]);
    assert!(enemy.types().contains(&Type::Ghost));
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain([77]));
    let mut battle = Battle::new(dex, user_at(0, 0), enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::NoEffect {
            by_player: true,
            move_id: SUPERPOWER
        }),
        "fixture sanity: {events:?}"
    );
    assert!(user_falls(&events).is_empty(), "{events:?}");
    assert_eq!(battle.player().stages(), StatStages::default());
}

/// A certain effect never reaches the chance branch Serene Grace doubles, so
/// no refusal is needed and no chance draw is spent. The knockout leaves the
/// target no turn.
#[test]
fn a_serene_grace_user_is_admitted_and_still_drops_both() {
    let user = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![SUPERPOWER]);
    assert_eq!(user.ability(), AbilityId::SERENE_GRACE);
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING));
    let mut battle = Battle::new(Dex::new(), user, plain(ZIGZAGOON, 5), false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
    assert_eq!(battle.player().stages(), stages(-1, -1), "{events:?}");
}

/// Rough Skin target that moves first with Splash: Superpower is the last
/// action, so the target's landed-move record is what Superpower left.
fn against_rough_skin(attack: i8, defense: i8) -> (Battle, Vec<BattleEvent>) {
    let dex = Dex::new();
    let user = {
        let mut user = max_iv_mon(&dex, RATTATA, 10, vec![SUPERPOWER]);
        *user.stages_mut() = stages(attack, defense);
        user
    };
    let target = max_iv_mon(&dex, CARVANHA, 50, vec![MoveId::SPLASH]);
    assert_eq!(target.ability(), AbilityId::ROUGH_SKIN);
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING));
    let mut battle = Battle::new(dex, user, target, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert!(
        events.iter().any(|e| matches!(
            e,
            BattleEvent::Hit {
                by_player: true,
                ..
            }
        )),
        "fixture sanity: {events:?}"
    );
    assert!(!battle.enemy().is_fainted(), "fixture sanity");
    (battle, events)
}

/// Either stat starting at the floor marks the whole move missed, which
/// suppresses the target's contact ability and makes its landed-move record
/// unavailable (`battle_util.c:2753`; `battle_script_commands.c:4419-4433`),
/// even when the other stat still falls. Reaching the floor does not.
#[test]
fn any_starting_floor_suppresses_the_contact_ability_and_the_landed_record() {
    for ((attack, defense), floored) in [
        ((0, 0), false),
        ((-5, -5), false),
        ((-6, 0), true),
        ((0, -6), true),
        ((-6, -6), true),
    ] {
        let (battle, events) = against_rough_skin(attack, defense);
        let rough_skin = events
            .iter()
            .any(|e| matches!(e, BattleEvent::RoughSkinDamage { .. }));
        assert_eq!(rough_skin, !floored, "{attack},{defense}: {events:?}");
        let expected = if floored {
            LastLandedMove::Unavailable
        } else {
            LastLandedMove::Move(SUPERPOWER)
        };
        assert_eq!(
            battle.battler_state(BattlerSide::Enemy).last_landed_move(),
            expected,
            "{attack},{defense}"
        );
    }
}
