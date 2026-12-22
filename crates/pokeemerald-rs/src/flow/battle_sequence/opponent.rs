//! The opposing side as the text needs it: a turn resolves whole, so the live
//! battle no longer shows the opponent as it was at each of the turn's events.

use battle::{Battle, BattleEvent, BattlePokemon};

use crate::battle_narration::{AssetNames, Battler, NarrationError, NarrationNames};

/// The opposing member in original trainer-party `slot`, on the field or not.
/// A wild battle has only the one on the field.
pub(super) fn party_member(battle: &Battle, slot: usize) -> &BattlePokemon {
    battle
        .trainer()
        .and_then(|context| context.candidates().find(|&(benched, _)| benched == slot))
        .map_or_else(|| battle.enemy(), |(_, member)| member)
}

/// A trainer's `member` as its send-out names it: `CreateMon` leaves a trainer's
/// mon its species name as nickname.
///
/// # Errors
///
/// Returns [`NarrationError::UnknownName`] for a species with no name.
pub(super) fn battler(member: &BattlePokemon) -> Result<Battler, NarrationError> {
    Ok(Battler {
        name: AssetNames
            .species_name(member.species())
            .ok_or(NarrationError::UnknownName("species"))?,
        ability: Some(member.native_ability()),
    })
}

/// What `event` did to the opponent's hit points: negative for HP lost, positive
/// for HP regained, by the amounts the engine actually applied.
fn opponent_hp_change(event: &BattleEvent) -> i64 {
    match *event {
        // A hit lands on, and an absorbing ability heals, the side that did not
        // use the move.
        BattleEvent::Hit {
            by_player: true,
            damage,
            ..
        }
        // These name the battler that lost the HP.
        | BattleEvent::ConfusionSelfHit {
            by_player: false,
            damage,
        }
        | BattleEvent::Recoil {
            by_player: false,
            damage,
            ..
        }
        | BattleEvent::LiquidOoze {
            by_player: false,
            damage,
            ..
        }
        | BattleEvent::RoughSkinDamage {
            by_player: false,
            damage,
            ..
        }
        | BattleEvent::HurtByPoison {
            by_player: false,
            damage,
        }
        | BattleEvent::HurtByBurn {
            by_player: false,
            damage,
        }
        | BattleEvent::SappedByLeechSeed {
            by_player: false,
            damage,
        } => -i64::from(damage),
        BattleEvent::AbilityHealed {
            by_player: true,
            healed,
            ..
        }
        // These name the battler that regained the HP.
        | BattleEvent::Drained {
            by_player: false,
            healed,
            ..
        }
        | BattleEvent::LeechSeedHealed {
            by_player: false,
            healed,
        }
        | BattleEvent::ItemRestoredHealth {
            by_player: false,
            healed,
            ..
        } => i64::from(healed),
        // Both records name the battler whose HP they report; the user's own
        // record can describe the opponent when the opponent used the move.
        BattleEvent::PainSplitHpChanged {
            battler_is_player: false,
            hp_before,
            hp_after,
            ..
        } => i64::from(hp_after) - i64::from(hp_before),
        _ => 0,
    }
}

/// The hit points of `enemy` when the events before `later` had happened,
/// recovered from its hit points once `later` has too. A turn resolves whole,
/// so a replacement's send-out is narrated after the end-of-turn effects that
/// follow it, yet upstream reads the opponent's health at the switch-in. A
/// trainer's next send-out ends the records that are `enemy`'s.
pub(super) fn opponent_health_at(enemy: &BattlePokemon, later: &[BattleEvent]) -> u32 {
    let changed: i64 = later
        .iter()
        .take_while(|event| !matches!(event, BattleEvent::TrainerSentOut { .. }))
        .map(opponent_hp_change)
        .sum();
    let before =
        (i64::from(enemy.current_hp()) - changed).clamp(0, i64::from(enemy.stats().max_hp));
    u32::try_from(before).unwrap_or(0)
}
