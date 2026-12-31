//! Validation and resolution for moves that directly inflict ordinary poison
//! (`PoisonPowder` and Poison Gas, `EFFECT_POISON`).
//!
//! The guards run in the order of `BattleScript_EffectPoison`
//! (`pokeemerald/data/battle_scripts_1.s:986-1005`): Immunity, an existing
//! ordinary or bad poison, Poison or Steel typing, any other primary status,
//! then accuracy. Only the accuracy check can draw RNG, and a successful check
//! applies [`crate::status1::Status1::Poisoned`] without another draw.
//!
//! Unlike [`crate::paralyze`], this script has no `typecalc`: the type guard is
//! the explicit Poison/Steel check, so a Steel target's type-chart immunity
//! cannot jump ahead of the already-poisoned guard. Shield Dust does not block
//! the application because it is a primary effect
//! (`pokeemerald/src/battle_script_commands.c:2253-2255`).
//!
//! Poisoning a Synchronize holder reflects onto the attacker through
//! [`crate::secondary::resolve_synchronize_poison_reflection`]
//! (`pokeemerald/src/battle_util.c:2971-2986`). Substitute and Safeguard are
//! outside this battle model.

use assets::{AbilityId, MoveEffect, MoveId, Type};

use crate::accuracy::accuracy_check;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::defender_evasion_stage;
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::BattlePokemon;

/// Move effect shared by `PoisonPowder` and Poison Gas.
pub const EFFECT_POISON: MoveEffect = MoveEffect::POISON;

/// Returns whether `effect` uses [`resolve_poison_move`].
#[must_use]
pub fn is_poison_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_POISON
}

/// Validates move lookup, poison effect, and combat type before resolution.
/// Validation consumes no RNG.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::UnsupportedMoveEffect`],
/// or [`BattleError::UnsupportedMoveType`] for the corresponding unsupported
/// move property.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_poison_effect)
}

/// The result of resolving an [`EFFECT_POISON`] move, before any mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PoisonMoveOutcome {
    /// The defender's Immunity protected it.
    ImmunityProtected,
    /// The defender is already [`crate::status1::Status1::Poisoned`] or
    /// [`crate::status1::Status1::BadPoisoned`].
    AlreadyPoisoned,
    /// The defender is a Poison or Steel type.
    TypeProtected,
    /// The defender already carries a primary status other than poison.
    AlreadyStatused,
    /// The accuracy check missed.
    Miss,
    /// The move connected; the caller must inflict
    /// [`crate::status1::Status1::Poisoned`].
    Applied,
}

/// Resolves one [`EFFECT_POISON`] move against `defender` without mutating
/// either battler.
///
/// The guards precede accuracy, so only the accuracy check can consume RNG.
///
/// # Errors
///
/// Returns the errors from [`ensure_resolvable`].
pub fn resolve_poison_move(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<PoisonMoveOutcome, BattleError> {
    ensure_resolvable(dex, move_id)?;

    if defender.ability() == AbilityId::IMMUNITY {
        return Ok(PoisonMoveOutcome::ImmunityProtected);
    }
    if defender.status1().is_poisoned_any() {
        return Ok(PoisonMoveOutcome::AlreadyPoisoned);
    }
    let types = defender.types();
    if types.contains(&Type::Poison) || types.contains(&Type::Steel) {
        return Ok(PoisonMoveOutcome::TypeProtected);
    }
    if !defender.status1().is_healthy() {
        return Ok(PoisonMoveOutcome::AlreadyStatused);
    }

    let move_data = dex.move_data(move_id)?;
    if !accuracy_check(
        move_data.accuracy,
        move_data.effect,
        move_data.move_type,
        attacker.ability(),
        attacker.stages().accuracy,
        defender_evasion_stage(defender),
        rng,
    ) {
        return Ok(PoisonMoveOutcome::Miss);
    }

    Ok(PoisonMoveOutcome::Applied)
}

#[cfg(test)]
#[path = "poison_move/tests.rs"]
mod tests;
