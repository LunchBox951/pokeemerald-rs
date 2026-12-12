//! Fury Cutter (S-6): the capped per-occupant power counter, the reset sites
//! that clear it, and the exact draw order. Upstream:
//! `BattleScript_EffectFuryCutter` (`data/battle_scripts_1.s:1631`-`:1643`),
//! `Cmd_furycuttercalc` (`src/battle_script_commands.c:8580`-`:8600`),
//! `CancelMultiTurnMoves` (`src/battle_util.c:877`-`:887`) and
//! `ClearFuryCutterDestinyBondGrudge` (`src/battle_util.c:3815`-`:3819`).

mod cancellation;
mod contact;
mod lifecycle;
mod series;

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::MoveId;
use battle::battle::BattlerSide;
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction};

pub(super) const FURY_CUTTER: MoveId = MoveId::FURY_CUTTER;
pub(super) const SPLASH: MoveId = MoveId::SPLASH;

pub(super) const RATTATA: u16 = 19;
pub(super) const SHROOMISH: u16 = 306;
pub(super) const SHARPEDO: u16 = 331;
pub(super) const WAILORD: u16 = 314;
pub(super) const DUSCLOPS: u16 = 362;

pub(super) const ATTACKER_LEVEL: u8 = 50;
pub(super) const TARGET_LEVEL: u8 = 100;

/// Fury Cutter's PP (`src/data/battle_moves.h`, `MOVE_FURY_CUTTER`).
pub(super) const FURY_CUTTER_PP: u8 = 20;

/// Construction's turn-number draw.
pub(super) const CONSTRUCTION: [u16; 1] = [0];
/// The turn-start draw and a wild opponent's move-slot pick.
pub(super) const WILD_TURN_OVERHEAD: [u16; 2] = [0, 0];
/// `Random() % 100 + 1 > 95` misses Fury Cutter's 95 accuracy.
pub(super) const ACCURACY_HITS: u16 = 94;
pub(super) const ACCURACY_MISSES: u16 = 95;
pub(super) const NO_CRIT: u16 = 1;
pub(super) const CRIT: u16 = 0;
pub(super) const FULL_VARIANCE: u16 = 0;
pub(super) const DISCARDED_EFFECT_CHANCE: u16 = 73;

/// A landed attempt: accuracy, critical-hit, variance and effect-chance draws.
pub(super) const LANDED: [u16; 4] = [
    ACCURACY_HITS,
    NO_CRIT,
    FULL_VARIANCE,
    DISCARDED_EFFECT_CHANCE,
];
/// A missed attempt stops after the accuracy draw.
pub(super) const MISSED: [u16; 1] = [ACCURACY_MISSES];

pub(super) fn attacker(moves: &[MoveId]) -> BattlePokemon {
    max_iv_mon(&Dex::new(), RATTATA, ATTACKER_LEVEL, moves.to_vec())
}

pub(super) fn target(species: u16, moves: &[MoveId]) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, TARGET_LEVEL, moves.to_vec())
}

pub(super) fn wild_battle(
    player: BattlePokemon,
    enemy: BattlePokemon,
    rng: &mut SequenceRng,
) -> Battle {
    Battle::new(Dex::new(), player, enemy, false, rng).unwrap()
}

pub(super) fn take(
    battle: &mut Battle,
    action: PlayerAction,
    rng: &mut SequenceRng,
) -> Vec<BattleEvent> {
    battle.take_turn(action, rng).unwrap()
}

pub(super) fn turn_script(groups: &[&[u16]]) -> Vec<u16> {
    script(groups)
}

/// The player's Fury Cutter counter.
pub(super) fn player_counter(battle: &Battle) -> u8 {
    battle
        .battler_state(BattlerSide::Player)
        .fury_cutter_counter()
}

/// The opponent's Fury Cutter counter.
pub(super) fn enemy_counter(battle: &Battle) -> u8 {
    battle
        .battler_state(BattlerSide::Enemy)
        .fury_cutter_counter()
}

/// The player's selection lock, which Fury Cutter never installs.
pub(super) fn player_lock(battle: &Battle) -> (Option<MoveId>, Option<u8>) {
    let state = battle.battler_state(BattlerSide::Player);
    (state.locked_move(), state.lock_attempts_left())
}

/// The damage `CalculateBaseDamage` yields for a neutral, non-STAB,
/// non-critical hit at full variance (`src/pokemon.c:3181`-`:3330`).
pub(super) fn neutral_damage(level: u8, power: u32, attack: u32, defense: u32) -> u32 {
    (2 * u32::from(level) / 5 + 2) * power * attack / defense / 50 + 2
}

/// The damage `neutral_damage` predicts for the player's Rattata against the
/// enemy's current stats.
pub(super) fn expected_damage(battle: &Battle, power: u32) -> u32 {
    neutral_damage(
        battle.player().level(),
        power,
        battle.player().stats().attack,
        battle.enemy().stats().defense,
    )
}

/// The damage the player's hit event reports.
pub(super) fn player_hit_damage(events: &[BattleEvent]) -> u32 {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                by_player: true,
                damage,
                ..
            } => Some(*damage),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no player hit in {events:?}"))
}

pub(super) fn has_hit(events: &[BattleEvent], by_player: bool) -> bool {
    events.iter().any(
        |event| matches!(event, BattleEvent::Hit { by_player: side, .. } if *side == by_player),
    )
}

pub(super) fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}
