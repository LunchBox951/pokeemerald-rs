//! Camouflage (`BattleScript_EffectCamouflage`, `data/battle_scripts_1.s:2798`-
//! `:2807`) with `Cmd_settypetoenvironment`
//! (`src/battle_script_commands.c:9831`-`:9843`).
//!
//! The script has no accuracy check, so neither outcome draws from the RNG.
//! Snatch, which would redirect the move at `Cmd_attackcanceler`, is outside
//! this battle model.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_camouflage_move`].
pub(super) fn is_camouflage_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::CAMOUFLAGE
}

/// Validates move lookup, the Camouflage effect and combat type; consumes no
/// RNG. Returns `Ok(())` for a Camouflage move and the first [`BattleError`]
/// otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_camouflage_effect)
}

impl Battle {
    /// Runs the Camouflage script after the shared canceller and PP steps. The
    /// user takes the battle environment's type in both type slots, or the
    /// move reports [`BattleEvent::ButItFailed`] when either slot already
    /// holds it.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::MissingBattleEnvironment`] for a battle
    /// constructed without one, which admission refuses first.
    pub(super) fn execute_camouflage_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let new_type = self
            .environment
            .ok_or(BattleError::MissingBattleEnvironment(move_id))?
            .camouflage_type();
        if self
            .battlers(attacker_is_player)
            .0
            .types()
            .contains(&new_type)
        {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }
        self.battler_mut(attacker_is_player)
            .set_temporary_type(new_type);
        events.push(BattleEvent::UserTypeChanged {
            by_player: attacker_is_player,
            move_id,
            new_type,
        });
        Ok(())
    }
}
