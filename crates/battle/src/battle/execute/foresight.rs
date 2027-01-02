//! Foresight and Odor Sleuth (`EFFECT_FORESIGHT`,
//! `BattleScript_EffectForesight`, `data/battle_scripts_1.s:1555`-`:1565`).
//!
//! The script checks accuracy once and then sets the target's identification
//! flag unconditionally (`Cmd_setforesight`,
//! `src/battle_script_commands.c:8502`-`:8505`): no type, status, or
//! already-identified guard, no duration, and no other draw. A miss leaves the
//! flag as it was.

use assets::{MoveEffect, MoveId};

use crate::accuracy::accuracy_check;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::defender_evasion_stage;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_foresight_move`].
pub(super) fn is_foresight_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::FORESIGHT
}

/// Validates move lookup, the Foresight effect and combat type; consumes no
/// RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_foresight_effect)
}

impl Battle {
    /// Runs the Foresight script after the shared canceller and PP steps.
    pub(super) fn execute_foresight_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        ensure_resolvable(&self.dex, move_id)?;
        let move_data = self.dex.move_data(move_id)?;
        let hit = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            accuracy_check(
                move_data.accuracy,
                move_data.effect,
                move_data.move_type,
                attacker.ability(),
                attacker.stages().accuracy,
                defender_evasion_stage(defender),
                rng,
            )
        };
        let by_player = attacker_is_player;
        if hit {
            self.battler_mut(!attacker_is_player)
                .volatiles_mut()
                .set_foresight();
            events.push(BattleEvent::Identified { by_player, move_id });
        } else {
            events.push(BattleEvent::Missed { by_player, move_id });
        }
        Ok(())
    }
}
