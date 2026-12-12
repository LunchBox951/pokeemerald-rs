//! Adapter for `BattleScript_EffectToxic` (`data/battle_scripts_1.s:686-705`):
//! applies the outcome [`crate::toxic_move`] resolves.

use assets::{AbilityId, MoveId};

use crate::damage::BattleRng;
use crate::error::BattleError;
use crate::status1::Status1;
use crate::toxic_move::{resolve_toxic_move, ToxicMoveOutcome};

use super::{Battle, BattleEvent};

impl Battle {
    /// Executes one direct bad-poison move. Guards and a miss leave the target
    /// untouched; PP was already spent by the action machinery, as for every
    /// other move that fails inside its own script.
    pub(super) fn execute_toxic_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_toxic_move(&self.dex, move_id, attacker, defender, rng)?
        };
        let by_player = attacker_is_player;

        match outcome {
            ToxicMoveOutcome::ImmunityProtected => {
                events.push(BattleEvent::ImmunityProtected { by_player, move_id });
            }
            ToxicMoveOutcome::AlreadyPoisoned => {
                events.push(BattleEvent::AlreadyPoisoned { by_player, move_id });
            }
            ToxicMoveOutcome::AlreadyStatused => {
                events.push(BattleEvent::ButItFailed { by_player, move_id });
            }
            ToxicMoveOutcome::TypeProtected => {
                events.push(BattleEvent::NoEffect { by_player, move_id });
            }
            ToxicMoveOutcome::Miss => {
                events.push(BattleEvent::Missed { by_player, move_id });
            }
            ToxicMoveOutcome::Applied => {
                let defender = self.battler_mut(!attacker_is_player);
                defender.set_status1(Status1::BadPoisoned { counter: 0 });
                let defender_ability = defender.ability();
                events.push(BattleEvent::BadlyPoisoned { by_player, move_id });
                // `MOVEEND_SYNCHRONIZE_TARGET` re-enters the status write for
                // the attacker once, rewriting `MOVE_EFFECT_TOXIC` as ordinary
                // poison; the reflection draws nothing and never reflects
                // again (`src/battle_util.c:2971-2986`).
                if defender_ability == AbilityId::SYNCHRONIZE {
                    self.reflect_synchronize_poison(attacker_is_player, move_id, events);
                }
            }
        }
        Ok(())
    }
}
