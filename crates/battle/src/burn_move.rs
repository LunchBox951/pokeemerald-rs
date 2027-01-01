//! Validation and resolution for the move that directly inflicts a primary
//! burn (Will-O-Wisp, `EFFECT_WILL_O_WISP`).
//!
//! The guards run in the order of `BattleScript_EffectWillOWisp`
//! (`pokeemerald/data/battle_scripts_1.s:2174-2189`): an existing burn, Fire
//! typing, Water Veil, any other primary status, then accuracy. Only the
//! accuracy check can draw RNG. After a passing check the move-table
//! absorption step of `Cmd_accuracycheck` (`pokeemerald/src/battle_script_commands.c:1009-1024`)
//! lets a non-Fire Flash Fire holder absorb the attempt; otherwise the move
//! applies [`crate::status1::Status1::Burned`] without another draw.
//!
//! This script has no `typecalc`, so a type chart never speaks before the
//! already-burned guard. Shield Dust does not block the application because it
//! is a primary effect (`pokeemerald/src/battle_script_commands.c:2253-2255`),
//! and Serene Grace only scales chance rolls this script never makes.
//!
//! Burning a Synchronize holder reflects onto the attacker through
//! [`crate::secondary::resolve_synchronize_burn_reflection`]
//! (`pokeemerald/src/battle_util.c:2971-2986`). Substitute and Safeguard are
//! outside this battle model.

use assets::{AbilityId, MoveEffect, MoveId, Type};

use crate::accuracy::accuracy_check;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{absorbing_outcome, HitOutcome};
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::BattlePokemon;

/// Move effect of Will-O-Wisp.
pub const EFFECT_WILL_O_WISP: MoveEffect = MoveEffect::WILL_O_WISP;

/// Returns whether `effect` uses [`resolve_burn_move`].
#[must_use]
pub fn is_burn_move_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_WILL_O_WISP
}

/// Validates move lookup, burn effect, and combat type before resolution.
/// Validation consumes no RNG.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::UnsupportedMoveEffect`],
/// or [`BattleError::UnsupportedMoveType`] for the corresponding unsupported
/// move property.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_burn_move_effect)
}

/// The result of resolving an [`EFFECT_WILL_O_WISP`] move, before any
/// mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BurnMoveOutcome {
    /// The defender is already [`crate::status1::Status1::Burned`].
    AlreadyBurned,
    /// The defender is a Fire type.
    TypeProtected,
    /// The defender's Water Veil protected it.
    WaterVeilProtected,
    /// The defender already carries a primary status other than a burn.
    AlreadyStatused,
    /// The accuracy check missed.
    Miss,
    /// The move connected but the defender's Flash Fire absorbed it; the
    /// caller latches the boost without burning.
    FlashFireBlocked {
        /// Whether this absorption is the holder's first activation.
        first_activation: bool,
    },
    /// The move connected; the caller must inflict
    /// [`crate::status1::Status1::Burned`].
    Applied,
}

/// Resolves one [`EFFECT_WILL_O_WISP`] move against `defender` without
/// mutating either battler.
///
/// The guards precede accuracy, so only the accuracy check can consume RNG.
///
/// # Errors
///
/// Returns the errors from [`ensure_resolvable`].
pub fn resolve_burn_move(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<BurnMoveOutcome, BattleError> {
    ensure_resolvable(dex, move_id)?;

    // `Cmd_jumpifstatus`, `Cmd_jumpiftype`, `Cmd_jumpifability` and the
    // `STATUS1_ANY` check (`battle_scripts_1.s:2179-2182`).
    if defender.status1().is_burned() {
        return Ok(BurnMoveOutcome::AlreadyBurned);
    }
    if defender.types().contains(&Type::Fire) {
        return Ok(BurnMoveOutcome::TypeProtected);
    }
    if defender.ability() == AbilityId::WATER_VEIL {
        return Ok(BurnMoveOutcome::WaterVeilProtected);
    }
    if !defender.status1().is_healthy() {
        return Ok(BurnMoveOutcome::AlreadyStatused);
    }

    let move_data = dex.move_data(move_id)?;
    if !accuracy_check(
        move_data.accuracy,
        move_data.effect,
        move_data.move_type,
        attacker.ability(),
        attacker.stages().accuracy,
        crate::hit::defender_evasion_stage(defender),
        rng,
    ) {
        return Ok(BurnMoveOutcome::Miss);
    }

    // `Cmd_accuracycheck` runs `ABILITYEFFECT_ABSORBING` after a passing
    // check and before returning to the script. For this Fire move only Flash
    // Fire can absorb, and it needs no power.
    match absorbing_outcome(dex, move_id, defender)? {
        Some(HitOutcome::FlashFireBlocked { first_activation }) => {
            Ok(BurnMoveOutcome::FlashFireBlocked { first_activation })
        }
        _ => Ok(BurnMoveOutcome::Applied),
    }
}

#[cfg(test)]
#[path = "burn_move/tests.rs"]
mod tests;
