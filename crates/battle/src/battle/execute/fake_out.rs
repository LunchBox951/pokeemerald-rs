//! Stateful adapter for Fake Out.

use assets::MoveId;

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::resolve_hit_at_power;
use crate::move_gate::ensure_resolvable_effect;
use crate::secondary::is_fake_out_effect;

use super::{Battle, BattleEvent, BattlerSide};

/// Validates move lookup, the Fake Out effect, a damaging power and a combat
/// type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_fake_out_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

impl Battle {
    /// `BattleScript_EffectFakeOut` (`data/battle_scripts_1.s:2048`-`:2052`),
    /// after the shared canceller, announcement and PP steps.
    ///
    /// `Cmd_jumpifnotfirstturn` tests whether the attacker's `isFirstTurn`
    /// counter is nonzero (`battle_script_commands.c:6786`-`:6794`). A late
    /// attempt jumps to the failure exit, which has already spent its PP, and
    /// reaches no accuracy, critical, variance or chance draw. A battler that
    /// may still use it takes the ordinary hit, with the certain flinch
    /// applied by [`Self::apply_hit_resolution`].
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_fake_out_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let state = self.battler_states[BattlerSide::from_is_player(attacker_is_player).index()];
        if !state.is_on_first_turn() {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }
        let resolution = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_hit_at_power(
                &self.dex,
                move_id,
                u32::from(self.dex.move_data(move_id)?.power),
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?
        };
        self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events)
    }
}
