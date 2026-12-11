//! Magnitude (`EFFECT_MAGNITUDE`): `Cmd_magnitudedamagecalculation` draws once,
//! modulo 100, before accuracy (`src/battle_script_commands.c:8670`-`:8721`),
//! then `BattleScript_EffectMagnitude` joins the hit-all script
//! (`data/battle_scripts_1.s:1683`-`:1692`, `:1839`-`:1879`): accuracy,
//! critical, variance, and no effect-chance draw after the hit.

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId, Type};
use battle::{Battle, BattleError, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage};

const MAGNITUDE: MoveId = MoveId::MAGNITUDE;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const PIDGEY: u16 = SpeciesId::PIDGEY.0;
const DIGLETT: u16 = SpeciesId::DIGLETT.0;
const KOFFING: u16 = SpeciesId::KOFFING.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const SHEDINJA: u16 = SpeciesId::SHEDINJA.0;

const LEVEL: u8 = 10;
const MAGNITUDE_PP: u8 = 30;
const SPLASH_PP: u8 = 40;

const CONSTRUCTION_TURN_NUMBER: u16 = 0;
const TURN_START: u16 = 0;
const ENEMY_MOVE_SELECTION: u16 = 0;
const SETUP: [u16; 3] = [CONSTRUCTION_TURN_NUMBER, TURN_START, ENEMY_MOVE_SELECTION];

const ACCURACY_HITS: u16 = 0;
/// `Random() % 16 != 0` is not a critical hit at the base stage.
const NO_CRIT: u16 = 1;
const CRIT: u16 = 0;
/// A variance draw of 7 rolls 93% of the damage.
const VARIANCE_93_PERCENT: u16 = 7;
/// At accuracy stage -1 the 100-accuracy move hits for rolls through 74.
const LAST_HIT_ROLL_AT_MINUS_ONE: u16 = 74;
const FIRST_MISS_ROLL_AT_MINUS_ONE: u16 = 75;

/// A draw at the top edge of the 35 to 64 band: level 7, power 70.
const LEVEL_7_DRAW: u16 = 64;

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    draws: usize,
}

fn magnitude_user(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, LEVEL, vec![MAGNITUDE])
}

fn splash_target(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, LEVEL, vec![SPLASH])
}

/// One turn in which the player uses Magnitude (slot 0) on `enemy`. The
/// scripted draws are the three turn-setup draws and then `body`; any extra
/// draw panics and any unused one fails the exhaustion check.
fn player_uses_magnitude(player: BattlePokemon, enemy: BattlePokemon, body: &[u16]) -> Turn {
    let dex = Dex::new();
    let mut rng = SequenceRng::new([SETUP.as_slice(), body].concat());
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Turn {
        battle,
        events,
        draws: rng.draws(),
    }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn selected(by_player: bool, level: u8) -> BattleEvent {
    BattleEvent::MagnitudeSelected {
        by_player,
        move_id: MAGNITUDE,
        level,
    }
}

fn hit(by_player: bool, damage: u32, is_critical: bool) -> BattleEvent {
    BattleEvent::Hit {
        by_player,
        move_id: MAGNITUDE,
        damage,
        is_critical,
    }
}

const NOTHING_FROM_SPLASH: BattleEvent = BattleEvent::NothingHappened {
    by_player: false,
    move_id: SPLASH,
};

/// The level-10 fixtures: Rattata has 29 HP, Attack 19 and Speed 22; the
/// Zigzagoon has 30 HP, Defense 16 and Speed 20, so Rattata moves first and
/// Splash draws nothing. Neither has Ground STAB or a Ground resistance.
fn assert_fixture_stats(dex: &Dex) {
    let rattata = magnitude_user(dex, RATTATA);
    let zigzagoon = splash_target(dex, ZIGZAGOON);
    assert_eq!(rattata.stats().max_hp, 29);
    assert_eq!(rattata.stats().attack, 19);
    assert_eq!(rattata.stats().speed, 22);
    assert_eq!(zigzagoon.stats().max_hp, 30);
    assert_eq!(zigzagoon.stats().defense, 16);
    assert_eq!(zigzagoon.stats().speed, 20);
    assert!(!rattata.types().contains(&Type::Ground));
}

/// Draw, level, power (for the record), and the 93% damage it deals from
/// Rattata to Zigzagoon: base damage at the power, no STAB, neutral type.
const BANDS: [(u16, u8, u32); 14] = [
    (0, 4, 2),
    (4, 4, 2),
    (5, 5, 5),
    (14, 5, 5),
    (15, 6, 8),
    (34, 6, 8),
    (35, 7, 10),
    (64, 7, 10),
    (65, 8, 13),
    (84, 8, 13),
    (85, 9, 15),
    (94, 9, 15),
    (95, 10, 21),
    (99, 10, 21),
];

#[test]
fn both_sides_of_every_threshold_pick_the_band_and_its_damage() {
    let dex = Dex::new();
    assert_fixture_stats(&dex);

    for (draw, level, damage) in BANDS {
        let turn = player_uses_magnitude(
            magnitude_user(&dex, RATTATA),
            splash_target(&dex, ZIGZAGOON),
            &[draw, ACCURACY_HITS, NO_CRIT, VARIANCE_93_PERCENT],
        );

        assert_eq!(
            turn.events,
            [
                used(true, MAGNITUDE),
                selected(true, level),
                hit(true, damage, false),
                used(false, SPLASH),
                NOTHING_FROM_SPLASH,
            ],
            "draw {draw}"
        );
        assert_eq!(turn.battle.enemy().current_hp(), 30 - damage, "draw {draw}");
        assert_eq!(turn.battle.player().current_hp(), 29, "draw {draw}");
        assert_eq!(turn.battle.player().moves()[0].pp, MAGNITUDE_PP - 1);
        assert_eq!(turn.battle.enemy().moves()[0].pp, SPLASH_PP - 1);
        // Three setup draws, then level, accuracy, critical and variance.
        assert_eq!(turn.draws, 7, "draw {draw}");
    }
}

#[test]
fn the_level_draw_is_reduced_modulo_100() {
    let dex = Dex::new();
    for (raw, level, damage) in [(100, 4, 2), (104, 4, 2), (105, 5, 5), (199, 10, 21)] {
        let turn = player_uses_magnitude(
            magnitude_user(&dex, RATTATA),
            splash_target(&dex, ZIGZAGOON),
            &[raw, ACCURACY_HITS, NO_CRIT, VARIANCE_93_PERCENT],
        );

        assert_eq!(turn.events[1], selected(true, level), "raw {raw}");
        assert_eq!(turn.events[2], hit(true, damage, false), "raw {raw}");
    }
}

#[test]
fn an_enemy_user_selects_the_level_and_hits_the_player() {
    let dex = Dex::new();
    // The Zigzagoon is slower, so the Rattata (enemy) acts first and the
    // player's Splash follows.
    let mut rng = SequenceRng::new(
        [
            SETUP.as_slice(),
            &[LEVEL_7_DRAW, ACCURACY_HITS, NO_CRIT, VARIANCE_93_PERCENT],
        ]
        .concat(),
    );
    let mut battle = Battle::new(
        Dex::new(),
        splash_target(&dex, ZIGZAGOON),
        magnitude_user(&dex, RATTATA),
        false,
        &mut rng,
    )
    .unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(
        events,
        [
            used(false, MAGNITUDE),
            selected(false, 7),
            hit(false, 10, false),
            used(true, SPLASH),
            BattleEvent::NothingHappened {
                by_player: true,
                move_id: SPLASH,
            },
        ]
    );
    assert_eq!(battle.player().current_hp(), 20);
    assert_eq!(battle.enemy().moves()[0].pp, MAGNITUDE_PP - 1);
}

#[test]
fn a_critical_hit_follows_the_level_and_accuracy_draws() {
    let dex = Dex::new();
    let turn = player_uses_magnitude(
        magnitude_user(&dex, RATTATA),
        splash_target(&dex, ZIGZAGOON),
        &[LEVEL_7_DRAW, ACCURACY_HITS, CRIT, VARIANCE_93_PERCENT],
    );

    assert_eq!(
        turn.events[..3],
        [
            used(true, MAGNITUDE),
            selected(true, 7),
            hit(true, 20, true)
        ]
    );
    assert_eq!(turn.battle.enemy().current_hp(), 10);
    assert_eq!(turn.draws, 7);
}

fn minus_one_accuracy_user(dex: &Dex) -> BattlePokemon {
    let mut user = magnitude_user(dex, RATTATA);
    user.stages_mut().accuracy = StatStage::new(-1).unwrap();
    user
}

#[test]
fn the_last_accuracy_roll_that_hits_still_draws_critical_and_variance() {
    let dex = Dex::new();
    let turn = player_uses_magnitude(
        minus_one_accuracy_user(&dex),
        splash_target(&dex, ZIGZAGOON),
        &[
            LEVEL_7_DRAW,
            LAST_HIT_ROLL_AT_MINUS_ONE,
            NO_CRIT,
            VARIANCE_93_PERCENT,
        ],
    );

    assert_eq!(
        turn.events[..3],
        [
            used(true, MAGNITUDE),
            selected(true, 7),
            hit(true, 10, false)
        ]
    );
    assert_eq!(turn.draws, 7);
}

#[test]
fn a_missed_magnitude_announces_its_level_first_and_stops_after_accuracy() {
    let dex = Dex::new();
    let turn = player_uses_magnitude(
        minus_one_accuracy_user(&dex),
        splash_target(&dex, ZIGZAGOON),
        &[LEVEL_7_DRAW, FIRST_MISS_ROLL_AT_MINUS_ONE],
    );

    assert_eq!(
        turn.events,
        [
            used(true, MAGNITUDE),
            selected(true, 7),
            BattleEvent::Missed {
                by_player: true,
                move_id: MAGNITUDE,
            },
            used(false, SPLASH),
            NOTHING_FROM_SPLASH,
        ]
    );
    assert_eq!(turn.battle.enemy().current_hp(), 30);
    assert_eq!(turn.battle.player().moves()[0].pp, MAGNITUDE_PP - 1);
    // Three setup draws, the level and the accuracy roll.
    assert_eq!(turn.draws, 5);
}

#[test]
fn ground_stab_scales_the_selected_power_before_the_variance_roll() {
    let dex = Dex::new();
    let diglett = magnitude_user(&dex, DIGLETT);
    assert_eq!(diglett.stats().attack, 19);
    assert_eq!(diglett.stats().max_hp, 25);
    assert_eq!(diglett.stats().speed, 27);
    assert!(diglett.types().contains(&Type::Ground));

    let turn = player_uses_magnitude(
        diglett,
        splash_target(&dex, ZIGZAGOON),
        &[LEVEL_7_DRAW, ACCURACY_HITS, NO_CRIT, VARIANCE_93_PERCENT],
    );

    // Base damage 11 at power 70, 16 with STAB, 14 at the 93% roll.
    assert_eq!(
        turn.events[..3],
        [
            used(true, MAGNITUDE),
            selected(true, 7),
            hit(true, 14, false)
        ]
    );
    assert_eq!(turn.battle.enemy().current_hp(), 16);
    assert_eq!(turn.draws, 7);
}

/// Pidgey (Flying), Koffing (Levitate) and Shedinja (Wonder Guard) each stop
/// the Ground move; the level is announced first, and a roll that passed
/// accuracy still draws critical and variance, one that failed it does not.
fn immune_result(species: u16, ability: AbilityId) -> BattleEvent {
    let dex = Dex::new();
    let target = splash_target(&dex, species);
    assert_eq!(target.ability(), ability, "species {species}");
    assert!(target.stats().speed < 22, "Rattata must move first");
    match ability {
        AbilityId::LEVITATE => BattleEvent::LevitateBlocked {
            by_player: true,
            move_id: MAGNITUDE,
        },
        AbilityId::WONDER_GUARD => BattleEvent::WonderGuardBlocked {
            by_player: true,
            move_id: MAGNITUDE,
        },
        _ => BattleEvent::NoEffect {
            by_player: true,
            move_id: MAGNITUDE,
        },
    }
}

const IMMUNE_TARGETS: [(u16, AbilityId); 3] = [
    (PIDGEY, AbilityId::KEEN_EYE),
    (KOFFING, AbilityId::LEVITATE),
    (SHEDINJA, AbilityId::WONDER_GUARD),
];

#[test]
fn immune_targets_after_a_passed_accuracy_roll_still_draw_critical_and_variance() {
    let dex = Dex::new();
    for (species, ability) in IMMUNE_TARGETS {
        let result = immune_result(species, ability);
        let target = splash_target(&dex, species);
        let hp_before = target.current_hp();
        let turn = player_uses_magnitude(
            magnitude_user(&dex, RATTATA),
            target,
            &[LEVEL_7_DRAW, ACCURACY_HITS, NO_CRIT, VARIANCE_93_PERCENT],
        );

        assert_eq!(
            turn.events[..3],
            [used(true, MAGNITUDE), selected(true, 7), result],
            "species {species}"
        );
        assert!(
            !turn.events.iter().any(|event| matches!(
                event,
                BattleEvent::Hit {
                    by_player: true,
                    ..
                }
            )),
            "species {species}: {:?}",
            turn.events
        );
        assert_eq!(turn.battle.enemy().current_hp(), hp_before);
        assert_eq!(turn.battle.player().moves()[0].pp, MAGNITUDE_PP - 1);
        assert_eq!(turn.draws, 7, "species {species}");
    }
}

#[test]
fn immune_targets_after_a_failed_accuracy_roll_stop_after_that_roll() {
    let dex = Dex::new();
    for (species, ability) in IMMUNE_TARGETS {
        let result = immune_result(species, ability);
        let target = splash_target(&dex, species);
        let hp_before = target.current_hp();
        let turn = player_uses_magnitude(
            minus_one_accuracy_user(&dex),
            target,
            &[LEVEL_7_DRAW, FIRST_MISS_ROLL_AT_MINUS_ONE],
        );

        assert_eq!(
            turn.events[..3],
            [used(true, MAGNITUDE), selected(true, 7), result],
            "species {species}"
        );
        assert_eq!(turn.battle.enemy().current_hp(), hp_before);
        assert_eq!(turn.draws, 5, "species {species}");
    }
}

#[test]
fn landed_magnitude_has_no_secondary_chance_draw() {
    let dex = Dex::new();
    // `SequenceRng` panics on an eighth draw and the helper asserts none of
    // the seven is left over, so a trailing effect-chance draw fails here.
    let turn = player_uses_magnitude(
        magnitude_user(&dex, RATTATA),
        splash_target(&dex, ZIGZAGOON),
        &[LEVEL_7_DRAW, ACCURACY_HITS, NO_CRIT, VARIANCE_93_PERCENT],
    );

    assert_eq!(turn.draws, 7);
}

#[test]
fn dig_and_earthquake_stay_refused_before_any_draw() {
    let dex = Dex::new();

    for refused in [MoveId::DIG, MoveId::EARTHQUAKE] {
        // The underground state is not modelled, so neither is admitted.
        let mut rng = SequenceRng::new([CONSTRUCTION_TURN_NUMBER]);
        let mut battle = Battle::new(
            Dex::new(),
            max_iv_mon(&dex, RATTATA, LEVEL, vec![refused]),
            splash_target(&dex, ZIGZAGOON),
            false,
            &mut rng,
        )
        .unwrap();
        let rejected = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();

        assert_eq!(
            rejected.error(),
            BattleError::UnsupportedMoveEffect(refused)
        );
        assert!(rejected.events().is_empty());
        assert_eq!(rng.draws(), 1, "{refused:?}");
        assert_eq!(
            battle.player().moves()[0].pp,
            dex.move_data(refused).unwrap().pp,
            "{refused:?}"
        );
    }
}
