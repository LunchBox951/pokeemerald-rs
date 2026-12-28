//! Flail and Reversal (`EFFECT_FLAIL`): `Cmd_remaininghptopower` picks the
//! power from the attacker's remaining HP (`src/battle_script_commands.c:8303`-
//! `:8316`), then `BattleScript_EffectFlail` joins the ordinary hit
//! (`data/battle_scripts_1.s:1345`-`:1347`), so the draws follow the ordinary
//! order: accuracy, critical, variance, effect chance.

use crate::poison_support::*;
use assets::MoveId;
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction};

const FLAIL: MoveId = MoveId::FLAIL;
const REVERSAL: MoveId = MoveId::REVERSAL;
const SPLASH: MoveId = MoveId::SPLASH;
const GASTLY: u16 = 92;

const CONSTRUCTION_TURN_NUMBER: u16 = 0;
const TURN_START: u16 = 0;
const ENEMY_MOVE_SELECTION: u16 = 0;
const ACCURACY_HITS: u16 = 0;
const NO_CRIT: u16 = 1;
/// `Random() % 16` of 7 rolls 93% of the damage.
const VARIANCE_93_PERCENT: u16 = 7;
const DISCARDED_SECONDARY_EFFECT: u16 = 2;

const SETUP: [u16; 3] = [CONSTRUCTION_TURN_NUMBER, TURN_START, ENEMY_MOVE_SELECTION];
const LANDS: [u16; 4] = [
    ACCURACY_HITS,
    NO_CRIT,
    VARIANCE_93_PERCENT,
    DISCARDED_SECONDARY_EFFECT,
];

/// A level-10 Rattata has 29 HP, Attack 19 and Speed 22; the level-10
/// Zigzagoon has 30 HP, Defense 16 and Speed 20, so Rattata moves first and
/// Zigzagoon's Splash draws nothing.
const LEVEL: u8 = 10;
const RATTATA_MAX_HP: u32 = 29;
const ZIGZAGOON_MAX_HP: u32 = 30;

fn rattata_at(dex: &Dex, move_id: MoveId, hp: u32) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, LEVEL, vec![move_id]);
    assert_eq!(mon.stats().max_hp, RATTATA_MAX_HP);
    mon.apply_damage(RATTATA_MAX_HP - hp);
    mon
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
}

fn use_move(attacker: BattlePokemon, enemy_species: u16, draws: &[u16]) -> Turn {
    let dex = Dex::new();
    let enemy = max_iv_mon(&dex, enemy_species, LEVEL, vec![SPLASH]);
    let mut rng = SequenceRng::new([SETUP.as_slice(), draws].concat());
    let mut battle = Battle::new(dex, attacker, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(rng.draws(), SETUP.len() + draws.len());
    Turn { battle, events }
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

#[test]
fn flail_at_six_of_29_hp_hits_at_power_100_with_stab() {
    let dex = Dex::new();
    let attacker = rattata_at(&dex, FLAIL, 6);

    let turn = use_move(attacker, ZIGZAGOON, &LANDS);

    // 6 * 48 / 29 is 9: power 100 gives 16 base damage, 24 with Normal STAB
    // and 22 at the 93% roll.
    assert_eq!(player_hit(&turn.events, FLAIL), (22, false));
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP - 22);
    assert_eq!(turn.battle.player().moves()[0].pp, 14);
}

#[test]
fn flail_at_full_hp_hits_at_power_20() {
    let dex = Dex::new();
    let attacker = rattata_at(&dex, FLAIL, RATTATA_MAX_HP);

    let turn = use_move(attacker, ZIGZAGOON, &LANDS);

    assert_eq!(player_hit(&turn.events, FLAIL), (5, false));
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP - 5);
}

#[test]
fn reversal_shares_the_power_and_is_super_effective_without_stab() {
    let dex = Dex::new();
    let attacker = rattata_at(&dex, REVERSAL, 6);

    let turn = use_move(attacker, ZIGZAGOON, &LANDS);

    // Power 100 gives 16 base damage; Fighting doubles against Normal and
    // the 93% roll leaves 29.
    assert_eq!(player_hit(&turn.events, REVERSAL), (29, false));
    assert_eq!(turn.battle.enemy().current_hp(), ZIGZAGOON_MAX_HP - 29);
}

#[test]
fn a_type_immunity_still_spends_the_ordinary_hit_draws() {
    let dex = Dex::new();
    let attacker = rattata_at(&dex, FLAIL, 6);

    let turn = use_move(attacker, GASTLY, &LANDS);

    assert!(
        turn.events.iter().any(|event| matches!(
            event,
            BattleEvent::NoEffect {
                by_player: true,
                move_id: FLAIL
            }
        )),
        "{:?}",
        turn.events
    );
}
