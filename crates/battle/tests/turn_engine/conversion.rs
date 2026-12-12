//! Conversion (`EFFECT_CONVERSION`, `BattleScript_EffectConversion`,
//! `pokeemerald/data/battle_scripts_1.s:657`-`:666`) with
//! `Cmd_tryconversiontypechange` (`src/battle_script_commands.c:7389`-`:7448`).
//!
//! The script has no accuracy roll, so a turn's draws are its setup, the
//! shared canceller's and the command's own slot draws. [`SequenceRng`]
//! panics on an extra draw and `assert_exhausted` fails on a missing one.
//! The slot draws are raw `Random()` values the command reduces modulo four.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId, Type};
use battle::{
    Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, Stats, Status1,
};

const CONVERSION: MoveId = MoveId::CONVERSION;
const SPLASH: MoveId = MoveId::SPLASH;
const WATER_GUN: MoveId = MoveId::WATER_GUN;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const GASTLY: u16 = SpeciesId::GASTLY.0;
const CHARMANDER: u16 = SpeciesId::CHARMANDER.0;
const BULBASAUR: u16 = SpeciesId::BULBASAUR.0;
const PIDGEY: u16 = SpeciesId::PIDGEY.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;

/// Battle construction, turn start and the wild enemy's one-slot selection.
const SETUP: [u16; 3] = [0, 0, 0];
/// A value that lets the paralysis canceller through, and one that fires it.
const PASS: u16 = 1;
const FIRE: u16 = 0;

/// A level 50 user that outspeeds the level 5 target, even paralysed.
fn user(species: u16, moves: &[MoveId]) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, 50, moves.to_vec())
}

fn target(species: u16) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, 5, vec![SPLASH])
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    rng: SequenceRng,
}

fn turn_with(
    user_is_player: bool,
    user: BattlePokemon,
    target: BattlePokemon,
    draws: &[&[u16]],
) -> Turn {
    let (player, enemy) = if user_is_player {
        (user, target)
    } else {
        (target, user)
    };
    let mut rng = SequenceRng::new(script(draws));
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    Turn {
        battle,
        events,
        rng,
    }
}

/// A turn whose only draws past the setup are `sample`, all consumed.
fn turn(user_is_player: bool, user: BattlePokemon, target: BattlePokemon, sample: &[u16]) -> Turn {
    let turn = turn_with(user_is_player, user, target, &[&SETUP, sample]);
    turn.rng.assert_exhausted();
    turn
}

impl Turn {
    fn user(&self, user_is_player: bool) -> &BattlePokemon {
        if user_is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn target(&self, user_is_player: bool) -> &BattlePokemon {
        self.user(!user_is_player)
    }
}

fn used(by_player: bool) -> BattleEvent {
    BattleEvent::UsedMove {
        by_player,
        move_id: CONVERSION,
    }
}

fn changed(by_player: bool, new_type: Type) -> BattleEvent {
    BattleEvent::ConversionTypeChanged {
        by_player,
        move_id: CONVERSION,
        new_type,
    }
}

fn failed(by_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player,
        move_id: CONVERSION,
    }
}

#[test]
fn a_changed_type_reports_between_the_announcement_and_the_slower_reply() {
    // Slots 3 and 2 are empty, slot 0 is the user's own Normal, slot 1 is
    // Water: four draws in all.
    let result = turn(
        true,
        user(RATTATA, &[CONVERSION, WATER_GUN]),
        target(ZIGZAGOON),
        &[7, 6, 4, 5],
    );

    assert_eq!(
        result.events,
        [
            used(true),
            changed(true, Type::Water),
            BattleEvent::UsedMove {
                by_player: false,
                move_id: SPLASH
            },
            BattleEvent::NothingHappened {
                by_player: false,
                move_id: SPLASH
            },
        ]
    );
    assert_eq!(result.user(true).types(), [Type::Water, Type::Water]);
    assert_eq!(result.user(true).species_types(), [Type::Normal; 2]);
    assert_eq!(result.target(true).types(), [Type::Normal; 2]);
}

#[test]
fn the_enemy_side_changes_its_own_typing() {
    // A Fire user's only known type is Conversion's own Normal.
    let result = turn(
        false,
        user(CHARMANDER, &[CONVERSION]),
        target(ZIGZAGOON),
        &[4],
    );

    assert_eq!(
        result.events[..2],
        [used(false), changed(false, Type::Normal)]
    );
    assert_eq!(result.user(false).types(), [Type::Normal; 2]);
    assert_eq!(result.user(false).species_types(), [Type::Fire; 2]);
    assert_eq!(result.target(false).types(), [Type::Normal; 2]);
}

#[test]
fn a_user_with_no_eligible_type_fails_without_a_draw_and_spends_pp() {
    // A one-slot enemy keeps its move choice to the setup's single draw.
    for (species, moves, sides) in [
        (RATTATA, vec![CONVERSION], vec![true, false]),
        (PIDGEY, vec![CONVERSION, MoveId::PECK], vec![true]),
    ] {
        for user_is_player in sides {
            let user = user(species, &moves);
            let types_before = user.types();
            let pp_before = user.moves()[0].pp;
            let result = turn(user_is_player, user, target(ZIGZAGOON), &[]);

            assert_eq!(
                result.events[..2],
                [used(user_is_player), failed(user_is_player)]
            );
            assert_eq!(result.user(user_is_player).types(), types_before);
            assert_eq!(result.user(user_is_player).moves()[0].pp, pp_before - 1);
            assert_eq!(result.rng.draws(), SETUP.len());
        }
    }
}

#[test]
fn types_the_user_already_has_are_rejected_slot_by_slot() {
    // Grass/Poison: Vine Whip and Poison Sting are rejected, then Water Gun.
    let result = turn(
        true,
        user(
            BULBASAUR,
            &[
                CONVERSION,
                MoveId::VINE_WHIP,
                MoveId::POISON_STING,
                WATER_GUN,
            ],
        ),
        target(ZIGZAGOON),
        &[5, 6, 7],
    );

    assert_eq!(result.events[..2], [used(true), changed(true, Type::Water)]);
    assert_eq!(result.user(true).types(), [Type::Water; 2]);
}

#[test]
fn a_type_known_through_several_slots_is_sampled_per_slot() {
    // Slots 1 and 2 are both Water, slot 3 Fire: each draw names one slot, so
    // the duplicate is not collapsed into one entry.
    for (draw, expected) in [(5, Type::Water), (6, Type::Water), (7, Type::Fire)] {
        let result = turn(
            true,
            user(
                RATTATA,
                &[CONVERSION, WATER_GUN, MoveId::BUBBLE, MoveId::EMBER],
            ),
            target(ZIGZAGOON),
            &[draw],
        );

        assert_eq!(
            result.events[..2],
            [used(true), changed(true, expected)],
            "draw {draw}"
        );
    }
}

#[test]
fn a_zero_pp_slot_still_supplies_its_type() {
    let user = user(RATTATA, &[CONVERSION, WATER_GUN])
        .with_saved_pp(1, 0)
        .unwrap();
    let conversion_pp = user.moves()[0].pp;
    let result = turn(true, user, target(ZIGZAGOON), &[5]);

    assert_eq!(result.events[..2], [used(true), changed(true, Type::Water)]);
    assert_eq!(result.user(true).moves()[0].pp, conversion_pp - 1);
    assert_eq!(result.user(true).moves()[1].pp, 0);
}

#[test]
fn the_running_move_spends_its_last_pp_before_it_is_sampled() {
    let user = user(CHARMANDER, &[CONVERSION]).with_saved_pp(0, 1).unwrap();
    let result = turn(true, user, target(ZIGZAGOON), &[4]);

    assert_eq!(
        result.events[..2],
        [used(true), changed(true, Type::Normal)]
    );
    assert_eq!(result.user(true).moves()[0].pp, 0);
}

#[test]
fn the_typeless_move_is_ghost_for_a_ghost_user_and_normal_otherwise() {
    // Ghost/Poison: Curse maps to Ghost and is rejected, so the first draw
    // is spent and the second reaches Conversion's own Normal.
    let ghost = turn(
        true,
        user(GASTLY, &[CONVERSION, MoveId::CURSE]),
        target(ZIGZAGOON),
        &[5, 4],
    );
    assert_eq!(ghost.events[..2], [used(true), changed(true, Type::Normal)]);

    // Fire: Curse maps to Normal, which is eligible at once.
    let fire = turn(
        true,
        user(CHARMANDER, &[CONVERSION, MoveId::CURSE]),
        target(ZIGZAGOON),
        &[5],
    );
    assert_eq!(fire.events[..2], [used(true), changed(true, Type::Normal)]);

    // Normal: both slots map to the type it has.
    let normal = turn(
        true,
        user(RATTATA, &[CONVERSION, MoveId::CURSE]),
        target(ZIGZAGOON),
        &[],
    );
    assert_eq!(normal.events[..2], [used(true), failed(true)]);
}

#[test]
fn a_pressure_target_does_not_double_the_self_targeted_pp_cost() {
    let user = user(RATTATA, &[CONVERSION, WATER_GUN]);
    let pp_before = user.moves()[0].pp;
    let pressure = target(ZAPDOS);
    assert_eq!(pressure.ability(), AbilityId::PRESSURE);
    let result = turn(true, user, pressure, &[5]);

    assert_eq!(result.user(true).moves()[0].pp, pp_before - 1);
}

#[test]
fn a_fully_paralysed_user_neither_samples_nor_spends_pp() {
    let mut paralysed = user(RATTATA, &[CONVERSION, WATER_GUN]);
    paralysed.set_status1(Status1::Paralysed);
    let pp_before = paralysed.moves()[0].pp;
    let result = turn_with(true, paralysed, target(ZIGZAGOON), &[&SETUP, &[FIRE]]);

    result.rng.assert_exhausted();
    assert_eq!(
        result.events[0],
        BattleEvent::FullyParalyzed {
            by_player: true,
            move_id: CONVERSION
        }
    );
    assert_eq!(result.user(true).types(), [Type::Normal; 2]);
    assert_eq!(result.user(true).moves()[0].pp, pp_before);
}

#[test]
fn a_user_that_passes_paralysis_samples_after_the_one_canceller_draw() {
    let mut paralysed = user(RATTATA, &[CONVERSION, WATER_GUN]);
    paralysed.set_status1(Status1::Paralysed);
    let result = turn_with(true, paralysed, target(ZIGZAGOON), &[&SETUP, &[PASS], &[5]]);

    result.rng.assert_exhausted();
    assert_eq!(result.events[..2], [used(true), changed(true, Type::Water)]);
}

#[test]
fn a_flinch_cancels_before_the_type_changes_or_pp_is_spent() {
    let mut flinched = user(RATTATA, &[CONVERSION, WATER_GUN]);
    flinched.volatiles_mut().flinched = true;
    let pp_before = flinched.moves()[0].pp;
    let result = turn(true, flinched, target(ZIGZAGOON), &[]);

    assert_eq!(result.user(true).types(), [Type::Normal; 2]);
    assert_eq!(result.user(true).moves()[0].pp, pp_before);
    assert!(!result
        .events
        .iter()
        .any(|event| matches!(event, BattleEvent::ConversionTypeChanged { .. })));
}

const HP: u32 = 1000;
/// A turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];
/// A powered hit: passing accuracy, no critical, top damage roll, discarded
/// effect chance.
const H: [u16; 4] = [0, 1, 0, 0];

/// A level-50 Rattata with 100-point combat stats, so a 40-power hit deals 19
/// at the top roll, 28 with STAB and 9 when resisted.
fn planted(moves: &[MoveId], speed: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp: HP,
        attack: 100,
        defense: 100,
        speed,
        sp_attack: 100,
        sp_defense: 100,
    };
    user(RATTATA, moves).with_cached_stats(stats, HP)
}

#[test]
fn the_new_typing_feeds_later_stab_and_effectiveness_reads() {
    // Turn one: Conversion samples Water Gun's slot, and the slower Water Gun
    // answers into the new Water typing (resisted: 9). Turn two: the user's
    // own Water Gun gains STAB (28) and resists the reply again.
    let script = [[0].as_slice(), &W, &[1], &H, &W, &H, &H].concat();
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(
        Dex::new(),
        planted(&[CONVERSION, WATER_GUN], 200),
        planted(&[WATER_GUN], 100),
        false,
        &mut rng,
    )
    .unwrap();

    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(first[1], changed(true, Type::Water), "{first:?}");
    assert_eq!(damage_by(&first, false), vec![9], "{first:?}");

    let second = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();
    assert_eq!(damage_by(&second, true), vec![28], "{second:?}");
    assert_eq!(damage_by(&second, false), vec![9], "{second:?}");
    rng.assert_exhausted();
}

fn damage_by(events: &[BattleEvent], by_player: bool) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::Hit {
                by_player: who,
                damage,
                ..
            } if *who == by_player => Some(*damage),
            _ => None,
        })
        .collect()
}

#[test]
fn a_second_conversion_reads_the_live_typing_when_it_samples() {
    // After becoming Water the user's Water Gun slot is rejected, and the
    // only eligible slot left is Conversion's own Normal.
    let script = [[0].as_slice(), &W, &[1], &H, &W, &[1, 0], &H].concat();
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(
        Dex::new(),
        planted(&[CONVERSION, WATER_GUN], 200),
        planted(&[WATER_GUN], 100),
        false,
        &mut rng,
    )
    .unwrap();

    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(battle.player().types(), [Type::Water; 2]);
    let second = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(second[1], changed(true, Type::Normal), "{second:?}");
    assert_eq!(battle.player().types(), [Type::Normal; 2]);
    rng.assert_exhausted();
}

#[test]
fn the_typing_never_reaches_the_species_record_and_clears_with_the_scratch() {
    let result = turn(
        true,
        user(RATTATA, &[CONVERSION, WATER_GUN]),
        target(ZIGZAGOON),
        &[5],
    );
    let mut converted = result.battle.player().clone();
    assert_eq!(converted.types(), [Type::Water; 2]);
    assert_eq!(converted.species_types(), [Type::Normal; 2]);

    converted.clear_battle_scratch();

    assert_eq!(converted.types(), [Type::Normal; 2]);
    assert_eq!(converted.species(), SpeciesId::RATTATA);
}

#[test]
fn the_override_is_still_live_when_a_battle_ends_and_clears_at_finalization() {
    let mut rng = SequenceRng::new([0, 0, 0, 5, 0, 0]);
    let mut battle = Battle::new(
        Dex::new(),
        user(RATTATA, &[CONVERSION, WATER_GUN]),
        target(ZIGZAGOON),
        false,
        &mut rng,
    )
    .unwrap();
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    battle.take_turn(PlayerAction::Run, &mut rng).unwrap();

    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerRan));
    assert_eq!(battle.player().types(), [Type::Water; 2]);
    let mut after = battle.player().clone();
    after.clear_battle_scratch();
    assert_eq!(after.types(), after.species_types());
}
