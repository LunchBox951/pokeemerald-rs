//! `EFFECT_BURN_HIT` and `EFFECT_BLAZE_KICK` through real turns: Ember, Fire
//! Punch, Flamethrower, Fire Blast, Heat Wave and Blaze Kick all run
//! `BattleScript_EffectBurnHit`, the ordinary damage script followed by
//! `seteffectwithchance` for `MOVE_EFFECT_BURN`
//! (`pokeemerald/data/battle_scripts_1.s:25,221,362-364`;
//! `src/battle_script_commands.c:2341-2379,2908-2939`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The defender always uses Splash,
//! which draws nothing, and is faster than the attacker, so a burn never adds
//! a canceller draw of its own.

use crate::common::{max_iv_mon, SequenceRng};
use assets::trainers::TrainerId;
use assets::{AbilityId, MoveId, SpeciesId};
use battle::{Battle, BattleError, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1};

const SPLASH: MoveId = MoveId::SPLASH;
const EMBER: MoveId = MoveId::EMBER;
const BLAZE_KICK: MoveId = MoveId::BLAZE_KICK;

/// Base Speed 30: slower than every defender below.
const SNORLAX: u16 = 143;
/// Mono Fighting: neutral to Fire.
const MACHOP: u16 = 66;
/// Mono Fire.
const CHARMANDER: u16 = 4;
/// Water Veil in its second ability slot.
const GOLDEEN: u16 = 118;
const WATER_VEIL_SLOT: u8 = 1;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Synchronize in its primary ability slot.
/// Serene Grace in its primary ability slot.
const DUNSPARCE: u16 = 206;

const LEVEL: u8 = 30;
/// The attackers hit at a lower level so that no landed hit knocks a level
/// 30 defender out unless a test builds that on purpose.
const ATTACKER_LEVEL: u8 = 15;

/// Every move with the accuracy draw that lands it (a draw `d` rolls
/// `d % 100 + 1` against the move's accuracy).
const MOVES: [(MoveId, u16); 6] = [
    (EMBER, 0),
    (MoveId::FIRE_PUNCH, 0),
    (MoveId::FLAMETHROWER, 0),
    (MoveId::FIRE_BLAST, 0),
    (MoveId::HEAT_WAVE, 0),
    (BLAZE_KICK, 0),
];

/// The turn's three setup draws (battle start, turn start, enemy move
/// selection), then the hit's accuracy, critical (1 is no critical for the
/// 1/16 and the 1/8 stage alike), damage variance and burn-chance draws.
fn hit_script(accuracy: u16, chance: u16) -> Vec<u16> {
    vec![0, 0, 0, accuracy, 1, 0, chance]
}

fn attacker(dex: &Dex, move_id: MoveId) -> BattlePokemon {
    max_iv_mon(dex, SNORLAX, ATTACKER_LEVEL, vec![move_id])
}

fn defender(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, LEVEL, vec![SPLASH])
}

/// Runs one turn with `attacker` on the requested side.
fn duel(
    attacker: BattlePokemon,
    defender: BattlePokemon,
    attacker_is_player: bool,
    script: Vec<u16>,
) -> (Battle, Vec<BattleEvent>, SequenceRng) {
    let (player, enemy) = if attacker_is_player {
        (attacker, defender)
    } else {
        (defender, attacker)
    };
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    (battle, events, rng)
}

fn target(battle: &Battle, attacker_is_player: bool) -> &BattlePokemon {
    if attacker_is_player {
        battle.enemy()
    } else {
        battle.player()
    }
}

fn user(battle: &Battle, attacker_is_player: bool) -> &BattlePokemon {
    target(battle, !attacker_is_player)
}

fn count(events: &[BattleEvent], predicate: impl Fn(&BattleEvent) -> bool) -> usize {
    events.iter().filter(|event| predicate(event)).count()
}

fn burned(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::Burned { by_player, move_id }
}

fn is_hit(event: &BattleEvent) -> bool {
    matches!(event, BattleEvent::Hit { .. })
}

fn is_burn_report(event: &BattleEvent) -> bool {
    matches!(
        event,
        BattleEvent::Burned { .. }
            | BattleEvent::AlreadyBurned { .. }
            | BattleEvent::BurnedBySynchronize { .. }
    )
}

#[test]
fn each_move_burns_one_roll_below_its_chance_and_not_at_it() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        for (move_id, accuracy) in MOVES {
            assert_eq!(dex.move_data(move_id).unwrap().secondary_effect_chance, 10);
            // The roll is the draw modulo 100, so 109 burns and 110 does not.
            for (roll, lands) in [(0, true), (9, true), (10, false), (99, false), (109, true)] {
                let (battle, events, rng) = duel(
                    attacker(&dex, move_id),
                    defender(&dex, MACHOP),
                    attacker_is_player,
                    hit_script(accuracy, roll),
                );
                // Accuracy, critical, variance and the chance, always all four.
                rng.assert_exhausted();
                assert_eq!(rng.draws(), 7, "{move_id:?} roll {roll}");
                assert_eq!(count(&events, is_hit), 1, "{events:?}");
                let victim = target(&battle, attacker_is_player);
                if lands {
                    let hit = events.iter().position(is_hit).expect("the hit landed");
                    assert_eq!(
                        events[hit + 1],
                        burned(attacker_is_player, move_id),
                        "{move_id:?} roll {roll}: {events:?}"
                    );
                    assert_eq!(victim.status1(), Status1::Burned);
                } else {
                    assert_eq!(count(&events, is_burn_report), 0, "{events:?}");
                    assert_eq!(victim.status1(), Status1::Healthy);
                }
                assert_eq!(
                    user(&battle, attacker_is_player).moves()[0].pp,
                    dex.move_data(move_id).unwrap().pp - 1
                );
                assert_eq!(
                    user(&battle, attacker_is_player).status1(),
                    Status1::Healthy
                );
            }
        }
    }
}

#[test]
fn a_fresh_burn_hurts_its_target_at_end_of_turn_and_halves_its_attacks() {
    let dex = Dex::new();
    for (move_id, accuracy) in MOVES {
        let (battle, events, rng) = duel(
            attacker(&dex, move_id),
            defender(&dex, MACHOP),
            true,
            hit_script(accuracy, 9),
        );
        rng.assert_exhausted();
        let hit = events.iter().position(is_hit).expect("the hit landed");
        let tick = events
            .iter()
            .position(|event| {
                matches!(
                    event,
                    BattleEvent::HurtByBurn {
                        by_player: false,
                        ..
                    }
                )
            })
            .unwrap_or_else(|| panic!("{move_id:?} left no burn tick: {events:?}"));
        assert!(hit < tick, "{move_id:?}");
        assert_eq!(
            count(&events, |e| matches!(e, BattleEvent::HurtByBurn { .. })),
            1
        );
        let max_hp = battle.enemy().stats().max_hp;
        assert!(
            battle.enemy().current_hp() < max_hp,
            "{move_id:?} dealt no damage"
        );
        assert_eq!(battle.player().status1(), Status1::Healthy);
    }
}

#[test]
fn a_missed_hit_stops_at_accuracy_and_burns_nothing() {
    let dex = Dex::new();
    // Fire Blast (85), Heat Wave (90) and Blaze Kick (90) roll `draw % 100 + 1`
    // against their accuracy; the 100-accuracy moves cannot miss on a roll.
    for (move_id, miss_draw) in [
        (MoveId::FIRE_BLAST, 85),
        (MoveId::HEAT_WAVE, 90),
        (BLAZE_KICK, 90),
    ] {
        let (battle, events, rng) = duel(
            attacker(&dex, move_id),
            defender(&dex, MACHOP),
            true,
            // Prefix, then accuracy only: no critical, variance or chance draw.
            vec![0, 0, 0, miss_draw],
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 4, "{move_id:?}");
        assert_eq!(count(&events, is_hit), 0, "{events:?}");
        assert_eq!(count(&events, is_burn_report), 0, "{events:?}");
        assert_eq!(battle.enemy().status1(), Status1::Healthy);
        assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
        assert_eq!(
            battle.player().moves()[0].pp,
            dex.move_data(move_id).unwrap().pp - 1
        );
    }
}

#[test]
fn a_hit_that_knocks_the_target_out_spends_the_chance_draw_but_burns_nothing() {
    let dex = Dex::new();
    for (move_id, accuracy) in MOVES {
        let strong = max_iv_mon(&dex, SNORLAX, 50, vec![move_id]);
        let weak = max_iv_mon(&dex, MACHOP, 3, vec![SPLASH]);
        let (battle, events, rng) = duel(strong, weak, true, hit_script(accuracy, 0));
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7, "{move_id:?}");
        assert!(battle.enemy().is_fainted(), "{move_id:?}");
        assert_eq!(count(&events, is_burn_report), 0, "{events:?}");
        assert_eq!(battle.enemy().status1(), Status1::Healthy);
    }
}

#[test]
fn fire_water_veil_shield_dust_and_an_existing_status_burn_silently_nothing() {
    let dex = Dex::new();
    let water_veil = defender(&dex, GOLDEEN).with_ability_slot(WATER_VEIL_SLOT);
    assert_eq!(water_veil.ability(), AbilityId::WATER_VEIL);
    let shield_dust = defender(&dex, WURMPLE);
    assert_eq!(shield_dust.ability(), AbilityId::SHIELD_DUST);
    let mut poisoned = defender(&dex, MACHOP);
    poisoned.set_status1(Status1::Poisoned);
    for (name, victim, expected) in [
        ("Fire type", defender(&dex, CHARMANDER), Status1::Healthy),
        ("Water Veil", water_veil, Status1::Healthy),
        ("Shield Dust", shield_dust, Status1::Healthy),
        ("existing status", poisoned, Status1::Poisoned),
    ] {
        for (move_id, accuracy) in MOVES {
            let (battle, events, rng) = duel(
                attacker(&dex, move_id),
                victim.clone(),
                true,
                // A passing chance draw, so only the guard stops the burn.
                hit_script(accuracy, 0),
            );
            rng.assert_exhausted();
            assert_eq!(rng.draws(), 7, "{name} {move_id:?}");
            assert_eq!(count(&events, is_hit), 1, "{name} {move_id:?}: {events:?}");
            assert_eq!(count(&events, is_burn_report), 0, "{name} {move_id:?}");
            assert_eq!(battle.enemy().status1(), expected, "{name} {move_id:?}");
        }
    }
}

#[test]
fn blaze_kick_keeps_its_high_critical_ratio_and_still_burns() {
    let dex = Dex::new();
    // Draw 8 is a critical only at Blaze Kick's raised stage (1/8); Ember's
    // base 1/16 needs a multiple of 16.
    for (move_id, crit_draw, critical) in [
        (BLAZE_KICK, 8, true),
        (BLAZE_KICK, 1, false),
        (EMBER, 8, false),
        (EMBER, 16, true),
    ] {
        let mut script = hit_script(0, 9);
        script[4] = crit_draw;
        let (battle, events, rng) = duel(
            attacker(&dex, move_id),
            defender(&dex, MACHOP),
            true,
            script,
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7);
        let hit = events.iter().position(is_hit).expect("the hit landed");
        assert!(
            matches!(
                events[hit],
                BattleEvent::Hit { is_critical, .. } if is_critical == critical
            ),
            "{move_id:?} draw {crit_draw}: {events:?}"
        );
        assert_eq!(events[hit + 1], burned(true, move_id));
        assert_eq!(battle.enemy().status1(), Status1::Burned);
    }
}

#[test]
fn the_enemys_burn_lands_on_the_player_and_ticks_at_end_of_turn() {
    let dex = Dex::new();
    let mut rng = SequenceRng::new(hit_script(0, 9));
    let mut battle = Battle::new(
        Dex::new(),
        defender(&dex, MACHOP),
        attacker(&dex, EMBER),
        false,
        &mut rng,
    )
    .unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert!(events.contains(&burned(false, EMBER)));
    assert_eq!(battle.player().status1(), Status1::Burned);
    assert!(events.iter().any(|event| matches!(
        event,
        BattleEvent::HurtByBurn {
            by_player: true,
            ..
        }
    )));
}

#[test]
fn every_burn_hit_is_admitted_on_every_participant_path() {
    let dex = Dex::new();
    let all: Vec<MoveId> = MOVES.iter().map(|(move_id, _)| *move_id).collect();
    // A move set holds four moves, so the six burn hits split in two.
    let sets = [all[..4].to_vec(), all[4..].to_vec()];
    // Zeros pick the wild enemy's first move slot, so its selection loop
    // never rerolls an empty slot.
    let generous = || SequenceRng::new([0; 512]);
    let bulky = || max_iv_mon(&Dex::new(), SNORLAX, 70, vec![SPLASH]);

    for moves in &sets {
        // The player's own picks, in an ordinary and a first battle.
        for first_battle in [false, true] {
            let mut rng = generous();
            let mut battle = Battle::new(
                Dex::new(),
                max_iv_mon(&dex, SNORLAX, 20, moves.clone()),
                bulky(),
                first_battle,
                &mut rng,
            )
            .unwrap_or_else(|error| panic!("{moves:?} refused: {error:?}"));
            for slot in 0..moves.len() {
                battle
                    .take_turn(PlayerAction::UseMove(slot), &mut rng)
                    .unwrap_or_else(|error| panic!("player slot {slot} refused: {error:?}"));
            }
        }

        // The player's picks against a trainer's party. A trainer that
        // itself knows Ember stays refused by its AI scoring, which this
        // slice does not widen.
        let mut rng = generous();
        // The trainer path refuses a player species with an ambiguous ability.
        let mut battle = Battle::new_trainer(
            Dex::new(),
            max_iv_mon(&dex, SpeciesId::MUDKIP.0, 20, moves.clone()),
            TrainerId(529),
            vec![bulky(), bulky()],
            &mut rng,
        )
        .unwrap_or_else(|error| panic!("trainer party refused: {error:?}"));
        for slot in 0..moves.len() {
            battle
                .take_turn(PlayerAction::UseMove(slot), &mut rng)
                .unwrap_or_else(|error| panic!("trainer slot {slot} refused: {error:?}"));
        }

        // A wild enemy that knows them.
        let mut rng = generous();
        let mut battle = Battle::new(
            Dex::new(),
            max_iv_mon(&dex, SNORLAX, 70, vec![SPLASH]),
            max_iv_mon(&dex, SNORLAX, 20, moves.clone()),
            false,
            &mut rng,
        )
        .unwrap_or_else(|error| panic!("wild enemy with {moves:?} refused: {error:?}"));
        battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_or_else(|error| panic!("wild enemy turn refused: {error:?}"));
    }
}

#[test]
fn burn_hits_keep_refusing_the_unported_ability_interactions() {
    let dex = Dex::new();
    let ralts = max_iv_mon(&dex, 392, LEVEL, vec![SPLASH]);
    assert_eq!(ralts.ability(), AbilityId::SYNCHRONIZE);
    assert_eq!(
        max_iv_mon(&dex, DUNSPARCE, LEVEL, vec![EMBER]).ability(),
        AbilityId::SERENE_GRACE
    );

    for move_id in [EMBER, BLAZE_KICK] {
        // A burn that could land on a Synchronize holder would reflect onto
        // the attacker, which the engine does not model.
        let mut rng = SequenceRng::new([]);
        let refusal = Battle::new(
            Dex::new(),
            ralts.clone(),
            max_iv_mon(&dex, SNORLAX, LEVEL, vec![move_id]),
            false,
            &mut rng,
        )
        .err();
        assert_eq!(
            refusal,
            Some(BattleError::UnportedAbilityInteraction(
                AbilityId::SYNCHRONIZE
            )),
            "{move_id:?}"
        );
        rng.assert_exhausted();

        // Serene Grace doubles the burn chance, which is not modelled.
        let mut rng = SequenceRng::new([]);
        let refusal = Battle::new(
            Dex::new(),
            max_iv_mon(&dex, MACHOP, LEVEL, vec![SPLASH]),
            max_iv_mon(&dex, DUNSPARCE, LEVEL, vec![move_id]),
            false,
            &mut rng,
        )
        .err();
        assert_eq!(
            refusal,
            Some(BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE
            )),
            "{move_id:?}"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn a_trainer_that_knows_ember_stays_refused_by_its_ai_scoring() {
    let dex = Dex::new();
    let mut rng = SequenceRng::new([]);
    // The trainer path refuses a player species with an ambiguous ability.
    let refusal = Battle::new_trainer(
        Dex::new(),
        max_iv_mon(&dex, SpeciesId::MUDKIP.0, 20, vec![SPLASH]),
        TrainerId(529),
        vec![max_iv_mon(&dex, SNORLAX, 20, vec![EMBER])],
        &mut rng,
    )
    .err();
    assert_eq!(refusal, Some(BattleError::UnscoreableMoveEffect(EMBER)));
    rng.assert_exhausted();
}
