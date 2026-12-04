//! Facade (`EFFECT_FACADE`) through complete turns: a poisoned, badly
//! poisoned, burned or paralysed user doubles the calculated damage
//! (`BattleScript_EffectFacade`, `data/battle_scripts_1.s:2252-2258`, then
//! `Cmd_damagecalc`, `src/battle_script_commands.c:1290-1299`), never the base
//! power. The script joins the ordinary hit, so the draws are an ordinary
//! hit's: accuracy, critical, variance, and the discarded effect chance.

use crate::common::{
    max_iv_mon, max_iv_mon_with_personality, SequenceRng, SECONDARY_ABILITY_PERSONALITY,
};
use assets::{AbilityId, MoveId};
use battle::{
    Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, StatStages, Status1,
};

const FACADE: MoveId = MoveId::FACADE;
const TACKLE: MoveId = MoveId::TACKLE;
const SPLASH: MoveId = MoveId::SPLASH;
const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
const GASTLY: u16 = 92;
const CARVANHA: u16 = 330;

const CONSTRUCTION_TURN_NUMBER: u16 = 0;
const TURN_START: u16 = 0;
const ENEMY_MOVE_SELECTION: u16 = 0;
const SETUP: [u16; 3] = [CONSTRUCTION_TURN_NUMBER, TURN_START, ENEMY_MOVE_SELECTION];

const FULL_PARALYSIS_PASSES: u16 = 1;
const ACCURACY_HITS: u16 = 0;
const ACCURACY_MISSES_AT_MINUS_ONE: u16 = 99;
const CRIT: u16 = 0;
const NO_CRIT: u16 = 1;
const VARIANCE_MAX: u16 = 0;
const DISCARDED_CHANCE: u16 = 37;
const LANDS: [u16; 4] = [ACCURACY_HITS, NO_CRIT, VARIANCE_MAX, DISCARDED_CHANCE];

/// A level-10 Rattata has Attack 19 and Speed 22; a level-20 Zigzagoon has 51
/// HP, Defense 27 and Speed 35, so Zigzagoon's Splash runs first and draws
/// nothing. At power 70 the base damage is 5 + 2 = 7; with the Normal STAB the
/// healthy hit deals 10, a doubled one 21, whereas power 140 would give 19.
const ATTACKER_LEVEL: u8 = 10;
const DEFENDER_LEVEL: u8 = 20;
const ZIGZAGOON_MAX_HP: u32 = 51;

fn rattata(dex: &Dex, status: Status1) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, ATTACKER_LEVEL, vec![FACADE, TACKLE]);
    mon.set_status1(status);
    mon
}

fn defender(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, DEFENDER_LEVEL, vec![SPLASH])
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    draws: usize,
}

fn player_turn(
    player: BattlePokemon,
    enemy: BattlePokemon,
    move_slot: usize,
    draws: &[u16],
) -> Turn {
    let mut rng = SequenceRng::new([SETUP.as_slice(), draws].concat());
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(move_slot), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Turn {
        battle,
        events,
        draws: rng.draws(),
    }
}

fn hit_by(events: &[BattleEvent], by_player: bool, move_id: MoveId) -> (u32, bool) {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                by_player: side,
                move_id: used,
                damage,
                is_critical,
            } if *side == by_player && *used == move_id => Some((*damage, *is_critical)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no hit by player={by_player} with {move_id:?} in {events:?}"))
}

/// The turn's draws for `status`: a paralysed user draws its full-paralysis
/// check before accuracy.
fn landing(status: Status1, rest: &[u16]) -> Vec<u16> {
    let paralysis: &[u16] = if status.is_paralysed() {
        &[FULL_PARALYSIS_PASSES]
    } else {
        &[]
    };
    [paralysis, rest].concat()
}

#[test]
fn the_multiplier_is_two_for_each_qualifying_primary_status_and_one_otherwise() {
    let cases = [
        (Status1::Healthy, 10),
        (Status1::Poisoned, 21),
        (Status1::BadPoisoned { counter: 0 }, 21),
        (Status1::BadPoisoned { counter: 5 }, 21),
        (Status1::Burned, 12),
        (Status1::Paralysed, 21),
    ];
    for (status, damage) in cases {
        let dex = Dex::new();
        let turn = player_turn(
            rattata(&dex, status),
            defender(&dex, ZIGZAGOON),
            0,
            &landing(status, &LANDS),
        );

        assert_eq!(
            hit_by(&turn.events, true, FACADE),
            (damage, false),
            "{status:?}"
        );
        assert_eq!(
            turn.battle.enemy().current_hp(),
            ZIGZAGOON_MAX_HP - damage,
            "{status:?}"
        );
    }
}

#[test]
fn a_facade_turn_draws_exactly_what_an_ordinary_hit_draws() {
    for status in [Status1::Healthy, Status1::Poisoned, Status1::Paralysed] {
        let dex = Dex::new();
        let facade = player_turn(
            rattata(&dex, status),
            defender(&dex, ZIGZAGOON),
            0,
            &landing(status, &LANDS),
        );
        let tackle = player_turn(
            rattata(&dex, status),
            defender(&dex, ZIGZAGOON),
            1,
            &landing(status, &LANDS),
        );

        assert_eq!(facade.draws, tackle.draws, "{status:?}");
        assert_eq!(
            facade.draws,
            SETUP.len() + usize::from(status.is_paralysed()) + LANDS.len(),
            "{status:?}"
        );
    }
}

#[test]
fn a_burned_user_halves_before_the_multiply_unless_it_has_guts() {
    let dex = Dex::new();
    let burned = player_turn(
        rattata(&dex, Status1::Burned),
        defender(&dex, ZIGZAGOON),
        0,
        &LANDS,
    );
    assert_eq!(hit_by(&burned.events, true, FACADE), (12, false));

    let mut guts = max_iv_mon_with_personality(
        &dex,
        RATTATA,
        ATTACKER_LEVEL,
        vec![FACADE],
        SECONDARY_ABILITY_PERSONALITY,
    );
    assert_eq!(guts.ability(), AbilityId::GUTS);
    guts.set_status1(Status1::Burned);
    let guts_turn = player_turn(guts, defender(&dex, ZIGZAGOON), 0, &LANDS);

    // Attack 19 becomes 28 and the burn no longer halves: 8 + 2 = 10, doubled
    // to 20, STAB 30.
    assert_eq!(hit_by(&guts_turn.events, true, FACADE), (30, false));
    assert_eq!(guts_turn.draws, SETUP.len() + LANDS.len());
}

#[test]
fn a_critical_facade_doubles_the_already_critical_damage() {
    let dex = Dex::new();
    let turn = player_turn(
        rattata(&dex, Status1::Poisoned),
        defender(&dex, ZIGZAGOON),
        0,
        &[ACCURACY_HITS, CRIT, VARIANCE_MAX, DISCARDED_CHANCE],
    );

    // 7 * 2 (critical) * 2 (Facade) = 28, STAB 42.
    assert_eq!(hit_by(&turn.events, true, FACADE), (42, true));
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP - 42);
    assert_eq!(turn.draws, SETUP.len() + LANDS.len());
}

#[test]
fn the_enemy_uses_facade_with_its_own_status() {
    let dex = Dex::new();
    let mut enemy = max_iv_mon(&dex, RATTATA, ATTACKER_LEVEL, vec![FACADE]);
    enemy.set_status1(Status1::Burned);
    let player = max_iv_mon(&dex, ZIGZAGOON, DEFENDER_LEVEL, vec![SPLASH]);
    let mut rng = SequenceRng::new([SETUP.as_slice(), LANDS.as_slice()].concat());
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(hit_by(&events, false, FACADE), (12, false));
    assert_eq!(battle.player().current_hp(), ZIGZAGOON_MAX_HP - 12);
    assert_eq!(battle.enemy().status1(), Status1::Burned);
}

#[test]
fn a_miss_spends_only_the_accuracy_draw() {
    let dex = Dex::new();
    let mut player = rattata(&dex, Status1::Poisoned);
    *player.stages_mut() = StatStages {
        accuracy: StatStage::new(-1).unwrap(),
        ..StatStages::default()
    };

    let turn = player_turn(
        player,
        defender(&dex, ZIGZAGOON),
        0,
        &[ACCURACY_MISSES_AT_MINUS_ONE],
    );

    assert!(
        turn.events.contains(&BattleEvent::Missed {
            by_player: true,
            move_id: FACADE,
        }),
        "{:?}",
        turn.events
    );
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP);
    assert_eq!(turn.draws, SETUP.len() + 1);
}

#[test]
fn an_immune_target_spends_the_ordinary_four_draws() {
    let dex = Dex::new();
    let turn = player_turn(
        rattata(&dex, Status1::Poisoned),
        defender(&dex, GASTLY),
        0,
        &LANDS,
    );

    assert!(
        turn.events.contains(&BattleEvent::NoEffect {
            by_player: true,
            move_id: FACADE,
        }),
        "{:?}",
        turn.events
    );
    assert_eq!(
        turn.battle.enemy().current_hp(),
        turn.battle.enemy().stats().max_hp
    );
    assert_eq!(turn.draws, SETUP.len() + LANDS.len());
}

#[test]
fn a_contact_hit_still_reaches_rough_skin_without_a_draw() {
    let dex = Dex::new();
    let carvanha = max_iv_mon(&dex, CARVANHA, DEFENDER_LEVEL, vec![SPLASH]);
    assert_eq!(carvanha.ability(), AbilityId::ROUGH_SKIN);
    let max_hp = carvanha.stats().max_hp;
    let player = rattata(&dex, Status1::Poisoned);
    let recoil = player.stats().max_hp / 16;

    let turn = player_turn(player, carvanha, 0, &LANDS);

    // Defense 19: 7980 / 19 / 50 + 2 = 10, doubled to 20, STAB 30.
    assert_eq!(hit_by(&turn.events, true, FACADE), (30, false));
    assert_eq!(turn.battle.enemy().current_hp(), max_hp - 30);
    assert!(
        turn.events.contains(&BattleEvent::RoughSkinDamage {
            by_player: true,
            move_id: FACADE,
            damage: recoil,
        }),
        "{:?}",
        turn.events
    );
    assert_eq!(turn.draws, SETUP.len() + LANDS.len());
}
