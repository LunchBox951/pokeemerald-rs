//! Snore (`BattleScript_EffectSnore`, `data/battle_scripts_1.s:1257`-`:1273`).
//!
//! The script reads the user's sleep after `CANCELER_ASLEEP` has already
//! decremented it, so an action that woke the user fails like an awake one.
//! A user still asleep gets the ordinary hit with a flinch prepared for the
//! shared chance step, which draws exactly as any other chance flinch does.
//! The `MOVE_SLEEP_TALK` skip of the asleep message is Sleep Talk's concern
//! and stays unported.

use assets::{MoveEffect, MoveId};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{resolve_hit_at_power, ScriptedHit};
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_snore_move`].
pub(crate) fn is_snore_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::SNORE
}

/// Validates move lookup, the Snore effect, a combat type and a damaging
/// power; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_snore_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

impl Battle {
    /// Whether the asleep message precedes the announcement: a Snore whose
    /// user is still asleep once the cancellers, the no-PP abort and the
    /// obedience gate have let it through.
    pub(in crate::battle) fn snore_reports_sleep(
        &self,
        attacker_is_player: bool,
        move_id: MoveId,
    ) -> bool {
        move_id == MoveId::SNORE && self.battlers(attacker_is_player).0.status1().is_asleep()
    }

    /// Runs the Snore script after the shared canceller and PP steps.
    ///
    /// A user that is not asleep reports [`BattleEvent::ButItFailed`] and
    /// draws nothing; otherwise the hit draws accuracy, then the critical,
    /// variance and flinch-chance draws of a landed one.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_snore_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let resolution = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            if !attacker.status1().is_asleep() {
                events.push(BattleEvent::ButItFailed {
                    by_player: attacker_is_player,
                    move_id,
                });
                return Ok(());
            }
            let power = self.script_base_power(move_id)?;
            resolve_hit_at_power(
                &self.dex,
                move_id,
                ScriptedHit {
                    power,
                    carry: self.script_carry,
                },
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?
        };
        self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events)
    }
}
