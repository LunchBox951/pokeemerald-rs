//! Eruption and Water Spout (`EFFECT_ERUPTION`): `Cmd_scaledamagebyhealthratio`
//! scales the move's power by the attacker's remaining HP
//! (`src/battle_script_commands.c:9379`-`:9389`), then
//! `BattleScript_EffectEruption` joins the ordinary hit
//! (`data/battle_scripts_1.s:2493`-`:2495`), so the draws follow the ordinary
//! order: accuracy, critical, variance, effect chance.

use crate::poison_support::*;
use assets::{AbilityId, MoveId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage};

const ERUPTION: MoveId = MoveId::ERUPTION;
const WATER_SPOUT: MoveId = MoveId::WATER_SPOUT;
const SUPER_FANG: MoveId = MoveId::SUPER_FANG;
const SPLASH: MoveId = MoveId::SPLASH;
const VAPOREON: u16 = 134;

const CONSTRUCTION_TURN_NUMBER: u16 = 0;
const TURN_START: u16 = 0;
const ENEMY_MOVE_SELECTION: u16 = 0;
const ACCURACY_HITS: u16 = 0;
const ACCURACY_FAILS: u16 = 99;
const NO_CRIT: u16 = 1;
/// `Random() % 16` of 7 rolls 93% of the damage.
const VARIANCE_93_PERCENT: u16 = 7;
const DISCARDED_SECONDARY_EFFECT: u16 = 2;

const SETUP: [u16; 3] = [CONSTRUCTION_TURN_NUMBER, TURN_START, ENEMY_MOVE_SELECTION];
const TURN_OVERHEAD: [u16; 2] = [TURN_START, ENEMY_MOVE_SELECTION];
const LANDS: [u16; 4] = [
    ACCURACY_HITS,
    NO_CRIT,
    VARIANCE_93_PERCENT,
    DISCARDED_SECONDARY_EFFECT,
];
/// Super Fang spends accuracy and the discarded effect chance only.
const SUPER_FANG_LANDS: [u16; 2] = [ACCURACY_HITS, DISCARDED_SECONDARY_EFFECT];

/// At level 10 with Hardy nature and maximum IVs, Rattata has 29 HP, Special
/// Attack 13, Special Defense 15 and Speed 22; Zigzagoon has 30 HP, Special
/// Attack 14, Special Defense 16 and Speed 20. Both are Normal, so the moves
/// take no STAB and meet no resistance.
const LEVEL: u8 = 10;
const RATTATA_MAX_HP: u32 = 29;
const ZIGZAGOON_MAX_HP: u32 = 30;

fn mon_at_level(dex: &Dex, species: u16, move_id: MoveId, level: u8) -> BattlePokemon {
    max_iv_mon(dex, species, level, vec![move_id])
}

fn mon(dex: &Dex, species: u16, move_id: MoveId) -> BattlePokemon {
    mon_at_level(dex, species, move_id, LEVEL)
}

fn rattata_at(dex: &Dex, move_id: MoveId, hp: u32) -> BattlePokemon {
    let mut rattata = mon(dex, RATTATA, move_id);
    assert_eq!(rattata.stats().max_hp, RATTATA_MAX_HP);
    rattata.apply_damage(RATTATA_MAX_HP - hp);
    rattata
}

fn player_hit(events: &[BattleEvent], move_id: MoveId) -> (u32, bool) {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                by_player: true,
                move_id: hit_move,
                damage,
                is_critical,
            } if *hit_move == move_id => Some((*damage, *is_critical)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no hit by {move_id:?} in {events:?}"))
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
}

fn use_move(attacker: BattlePokemon, enemy: BattlePokemon, draws: &[u16]) -> Turn {
    let dex = Dex::new();
    let mut rng = SequenceRng::new([SETUP.as_slice(), draws].concat());
    let mut battle = Battle::new(dex, attacker, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(rng.draws(), SETUP.len() + draws.len());
    Turn { battle, events }
}

#[test]
fn eruption_at_full_hp_hits_at_power_150() {
    let dex = Dex::new();
    let attacker = rattata_at(&dex, ERUPTION, RATTATA_MAX_HP);
    let enemy = mon(&dex, ZIGZAGOON, SPLASH);
    assert_eq!(enemy.stats().max_hp, ZIGZAGOON_MAX_HP);

    let turn = use_move(attacker, enemy, &LANDS);

    // Power 150: 6 * 150 * 13 / 16 / 50 + 2 is 16 and the 93% roll leaves 14.
    assert_eq!(player_hit(&turn.events, ERUPTION), (14, false));
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP - 14);
    assert_eq!(turn.battle.player().moves()[0].pp, 4);
}

#[test]
fn water_spout_at_14_of_29_hp_hits_at_power_72() {
    let dex = Dex::new();
    let attacker = rattata_at(&dex, WATER_SPOUT, 14);
    let enemy = mon(&dex, ZIGZAGOON, SPLASH);

    let turn = use_move(attacker, enemy, &LANDS);

    // 14 * 150 / 29 is 72: 6 * 72 * 13 / 16 / 50 + 2 is 9 and the 93% roll
    // leaves 8.
    assert_eq!(player_hit(&turn.events, WATER_SPOUT), (8, false));
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP - 8);
}

#[test]
fn water_spout_at_hp_above_maximum_hits_at_power_300_not_150() {
    let dex = Dex::new();
    let probe = mon(&dex, RATTATA, WATER_SPOUT);
    let stats = probe.stats();
    assert_eq!(stats.max_hp, RATTATA_MAX_HP);
    // An inconsistent imported record: 58 of 29 HP (`with_cached_stats` adopts
    // the saved current HP unchanged).
    let attacker = probe.with_cached_stats(stats, 2 * RATTATA_MAX_HP);
    assert_eq!(attacker.current_hp(), 2 * RATTATA_MAX_HP);
    let enemy = mon(&dex, ZIGZAGOON, SPLASH);

    let turn = use_move(attacker, enemy, &LANDS);

    // Cmd_scaledamagebyhealthratio does not clamp: 58 * 150 / 29 is 300.
    // 6 * 300 * 13 / 16 / 50 + 2 is 31 and the 93% roll leaves 28; the clamped
    // power of 150 would leave 14.
    assert_eq!(player_hit(&turn.events, WATER_SPOUT), (28, false));
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP - 28);
}

#[test]
fn a_share_that_truncates_to_zero_hits_at_power_one_not_one_damage() {
    let dex = Dex::new();
    let mut attacker = mon_at_level(&dex, RATTATA, WATER_SPOUT, 100);
    attacker.apply_damage(attacker.current_hp() - 1);
    assert!(attacker.stats().max_hp > 150, "fixture: 1 * 150 / max is 0");
    let enemy = mon(&dex, ZIGZAGOON, SPLASH);

    let turn = use_move(attacker, enemy, &LANDS);

    // Power 1 at level 100 with Special Attack 86: 42 * 1 * 86 / 16 / 50 + 2
    // is 6 and the 93% roll leaves 5; a one-damage minimum would leave 1.
    assert_eq!(player_hit(&turn.events, WATER_SPOUT), (5, false));
}

#[test]
fn a_slower_user_cut_to_half_hp_before_it_acts_uses_power_75_then_recomputes() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON, ERUPTION);
    let enemy = mon(&dex, RATTATA, SUPER_FANG);
    assert!(attacker.stats().speed < enemy.stats().speed);
    let mut rng = SequenceRng::new(
        [
            SETUP.as_slice(),
            &SUPER_FANG_LANDS,
            &LANDS,
            &TURN_OVERHEAD,
            &SUPER_FANG_LANDS,
            &LANDS,
        ]
        .concat(),
    );
    let mut battle = Battle::new(dex, attacker, enemy, false, &mut rng).unwrap();

    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    // Super Fang halves 30 to 15, so Eruption runs at 15 * 150 / 30 = 75:
    // 6 * 75 * 14 / 15 / 50 + 2 is 10 and the 93% roll leaves 9.
    assert_eq!(battle.player().current_hp(), ZIGZAGOON_MAX_HP / 2);
    assert_eq!(player_hit(&first, ERUPTION), (9, false));
    assert_eq!(battle.enemy().current_hp(), RATTATA_MAX_HP - 9);

    let second = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    // Super Fang takes 7 of the remaining 15, so Eruption now runs at
    // 8 * 150 / 30 = 40: 6 * 40 * 14 / 15 / 50 + 2 is 6 and the 93% roll
    // leaves 5.
    assert_eq!(battle.player().current_hp(), 8);
    assert_eq!(player_hit(&second, ERUPTION), (5, false));
    assert_eq!(battle.enemy().current_hp(), RATTATA_MAX_HP - 9 - 5);
    rng.assert_exhausted();
}

#[test]
fn a_miss_spends_only_the_accuracy_draw() {
    let dex = Dex::new();
    let mut attacker = rattata_at(&dex, ERUPTION, RATTATA_MAX_HP);
    attacker.stages_mut().accuracy = StatStage::MIN;
    let enemy = mon(&dex, ZIGZAGOON, SPLASH);

    let turn = use_move(attacker, enemy, &[ACCURACY_FAILS]);

    assert!(
        turn.events.contains(&BattleEvent::Missed {
            by_player: true,
            move_id: ERUPTION
        }),
        "{:?}",
        turn.events
    );
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP);
    assert_eq!(turn.battle.player().moves()[0].pp, 4);
}

#[test]
fn a_water_absorbing_target_ends_water_spout_after_the_accuracy_draw() {
    let dex = Dex::new();
    let attacker = rattata_at(&dex, WATER_SPOUT, RATTATA_MAX_HP);
    let mut enemy = mon(&dex, VAPOREON, SPLASH);
    assert_eq!(enemy.ability(), AbilityId::WATER_ABSORB);
    enemy.apply_damage(20);
    let hp_before = enemy.current_hp();
    let quarter = enemy.stats().max_hp / 4;

    let turn = use_move(attacker, enemy, &[ACCURACY_HITS]);

    assert!(
        turn.events.contains(&BattleEvent::AbilityHealed {
            by_player: true,
            move_id: WATER_SPOUT,
            healed: quarter,
            ability: AbilityId::WATER_ABSORB,
        }),
        "{:?}",
        turn.events
    );
    assert_eq!(turn.battle.enemy().current_hp(), hp_before + quarter);
    assert_eq!(turn.battle.player().moves()[0].pp, 4);
}

/// A critical Water Spout from `hp` of 1 HP with 65,535 Special Attack into 1
/// Special Defense, every value within the `u16` fields of an imported record.
fn critical_water_spout_from_an_imported_record(hp: u32) -> (u32, bool) {
    let dex = Dex::new();
    let probe = mon_at_level(&dex, RATTATA, WATER_SPOUT, 100);
    let mut stats = probe.stats();
    stats.max_hp = 1;
    stats.sp_attack = u32::from(u16::MAX);
    let attacker = probe.with_cached_stats(stats, hp);
    let probe = mon_at_level(&dex, ZIGZAGOON, SPLASH, LEVEL);
    let mut stats = probe.stats();
    stats.sp_defense = 1;
    let enemy = probe.with_cached_stats(stats, ZIGZAGOON_MAX_HP);
    let draws = [
        SETUP.as_slice(),
        &[ACCURACY_HITS, 0, 0, DISCARDED_SECONDARY_EFFECT],
    ]
    .concat();
    let mut rng = SequenceRng::new(draws);
    let mut battle = Battle::new(dex, attacker, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    player_hit(&events, WATER_SPOUT)
}

#[test]
fn a_critical_hit_at_an_oversized_power_saturates_instead_of_overflowing() {
    // Control: power 150 gives 65_535 * 150 * 42 / 1 / 50 + 2 = 8_257_412,
    // doubled by the critical. The event reports it capped at the target's HP.
    assert_eq!(
        critical_water_spout_from_an_imported_record(1),
        (ZIGZAGOON_MAX_HP, true)
    );
    // Power 436 * 150 / 1 = 65_400: base damage 3_600_230_762 fits `u32`, and
    // its critical double does not. The product saturates; it used to panic
    // in a debug build and wrap in a release one.
    assert_eq!(
        critical_water_spout_from_an_imported_record(436),
        (ZIGZAGOON_MAX_HP, true)
    );
}
