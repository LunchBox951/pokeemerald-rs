//! Adapter for `BattleScript_EffectPoison` (`data/battle_scripts_1.s:986-1005`):
//! applies the outcome [`crate::poison_move`] resolves.

use assets::{AbilityId, MoveId};

use crate::damage::BattleRng;
use crate::error::BattleError;
use crate::poison_move::{resolve_poison_move, PoisonMoveOutcome};
use crate::status1::Status1;

use super::{Battle, BattleEvent};

impl Battle {
    /// Executes one direct poison move. Guards and a miss leave the target
    /// untouched; PP was already spent by the action machinery, as for every
    /// other move that fails inside its own script.
    pub(super) fn execute_poison_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_poison_move(&self.dex, move_id, attacker, defender, rng)?
        };
        let by_player = attacker_is_player;

        match outcome {
            PoisonMoveOutcome::ImmunityProtected => {
                events.push(BattleEvent::ImmunityProtected { by_player, move_id });
            }
            PoisonMoveOutcome::AlreadyPoisoned => {
                events.push(BattleEvent::AlreadyPoisoned { by_player, move_id });
            }
            PoisonMoveOutcome::TypeProtected => {
                events.push(BattleEvent::NoEffect { by_player, move_id });
            }
            PoisonMoveOutcome::AlreadyStatused => {
                events.push(BattleEvent::ButItFailed { by_player, move_id });
            }
            PoisonMoveOutcome::Miss => {
                events.push(BattleEvent::Missed { by_player, move_id });
            }
            PoisonMoveOutcome::Applied => {
                let defender = self.battler_mut(!attacker_is_player);
                defender.set_status1(Status1::Poisoned);
                let defender_ability = defender.ability();
                events.push(BattleEvent::Poisoned { by_player, move_id });
                // `MOVEEND_SYNCHRONIZE_TARGET` re-enters the status write for
                // the attacker once; the reflection draws nothing and never
                // reflects again (`src/battle_util.c:2971-2986`).
                if defender_ability == AbilityId::SYNCHRONIZE {
                    self.reflect_synchronize_poison(attacker_is_player, move_id, events);
                }
            }
        }
        Ok(())
    }
}
