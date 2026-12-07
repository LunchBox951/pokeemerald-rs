//! Admission and resolution for Minimize.
//!
//! Minimize latches the user's minimized flag, then raises Evasion one stage
//! through the ordinary user-stat-raise tail
//! (`BattleScript_EffectMinimize`, `pokeemerald/data/battle_scripts_1.s:1476`
//! -`:1480`, tail at `:491`-`:505`). The latch is `Cmd_setminimize`
//! (`pokeemerald/src/battle_script_commands.c:9047`-`:9053`), which only runs
//! for an obeying action: the action gate that spends PP and refuses cancelled,
//! disobedient or flinched actions runs before this pipeline does, so a
//! cancelled Minimize latches nothing. Neither the flag nor the raise draws
//! from RNG. The damage bonus against a minimized target is applied by
//! [`crate::hit`], not here.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::BattlePokemon;
use crate::stat_change::{
    stage_of, ChangedStat, StatChangeDirection, StatChangeEffect, StatChangeMagnitude,
};
use crate::stat_stage::StatStage;

/// Minimize's move effect.
pub const EFFECT_MINIMIZE: MoveEffect = MoveEffect::MINIMIZE;

/// Returns whether this module supports `effect`.
#[must_use]
pub fn is_minimize_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_MINIMIZE
}

/// Validates that `move_id` is Minimize.
///
/// # Errors
///
/// - [`BattleError::UnknownMove`] if `move_id` is not in `dex`.
/// - [`BattleError::UnsupportedMoveEffect`] if the move's effect is not
///   [`EFFECT_MINIMIZE`].
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    if is_minimize_effect(dex.move_data(move_id)?.effect) {
        Ok(())
    } else {
        Err(BattleError::UnsupportedMoveEffect(move_id))
    }
}

/// Minimize's capped one-stage Evasion raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MinimizeOutcome {
    /// The one-stage Evasion raise.
    pub change: StatChangeEffect,
    /// The clamped Evasion stage after applying the raise.
    pub new_stage: StatStage,
    /// Whether Evasion was already at its maximum stage and did not move.
    pub capped: bool,
}

/// Resolves Minimize's stat raise without mutating `attacker` or consuming
/// RNG; the caller sets the minimized flag before applying the outcome,
/// capped or not.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] or [`BattleError::UnsupportedMoveEffect`]
/// under the same conditions as [`ensure_resolvable`].
pub fn resolve_minimize_move(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
) -> Result<MinimizeOutcome, BattleError> {
    if !is_minimize_effect(dex.move_data(move_id)?.effect) {
        return Err(BattleError::UnsupportedMoveEffect(move_id));
    }
    let change = StatChangeEffect {
        stat: ChangedStat::Evasion,
        magnitude: StatChangeMagnitude::One,
        direction: StatChangeDirection::Raise,
    };
    let current_stage = stage_of(attacker, change.stat);
    let capped = current_stage == change.cap();
    let new_stage = current_stage.saturating_add(change.delta());
    Ok(MinimizeOutcome {
        change,
        new_stage,
        capped,
    })
}

#[cfg(test)]
#[path = "minimize/tests.rs"]
mod tests;
