//! Validation and resolution for the move that directly inflicts bad poison
//! (Toxic, `EFFECT_TOXIC`).
//!
//! The guards run in the order of `BattleScript_EffectToxic`
//! (`pokeemerald/data/battle_scripts_1.s:686-705`): Immunity, an existing
//! ordinary or bad poison, any other primary status, Poison or Steel typing,
//! then accuracy. That differs from `BattleScript_EffectPoison`, which checks
//! the type before the other primary statuses, so a statused Poison- or
//! Steel-type target exits here as an ordinary failure rather than as "no
//! effect". Only the accuracy check can draw RNG, and a successful check
//! applies fresh [`crate::status1::Status1::BadPoisoned`] with a stored counter
//! of zero without another draw
//! (`pokeemerald/src/battle_script_commands.c:2457`-`:2489`).
//!
//! The script has no `typecalc`, so a type chart never speaks, and a Poison-type
//! user gets no automatic hit: the generation-3 accuracy check reads only the
//! move table's accuracy and the stage, ability and item modifiers. Shield
//! Dust does not block the application because it is a primary effect
//! (`pokeemerald/src/battle_script_commands.c:2253`-`:2255`).
//!
//! Poisoning a Synchronize holder reflects ordinary poison, not bad poison,
//! onto the attacker (`pokeemerald/src/battle_util.c:2971`-`:2986`) through
//! [`crate::secondary::resolve_synchronize_poison_reflection`]. Substitute and
//! Safeguard are outside this battle model.

use assets::{AbilityId, MoveEffect, MoveId, Type};

use crate::accuracy::accuracy_check;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::BattlePokemon;

/// Move effect of Toxic.
pub const EFFECT_TOXIC: MoveEffect = MoveEffect::TOXIC;

/// Returns whether `effect` uses [`resolve_toxic_move`].
#[must_use]
pub fn is_toxic_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_TOXIC
}

/// Validates move lookup, toxic effect, and combat type before resolution.
/// Validation consumes no RNG.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::UnsupportedMoveEffect`],
/// or [`BattleError::UnsupportedMoveType`] for the corresponding unsupported
/// move property.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_toxic_effect)
}

/// The result of resolving an [`EFFECT_TOXIC`] move, before any mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToxicMoveOutcome {
    /// The defender's Immunity protected it.
    ImmunityProtected,
    /// The defender is already [`crate::status1::Status1::Poisoned`] or
    /// [`crate::status1::Status1::BadPoisoned`].
    AlreadyPoisoned,
    /// The defender already carries a primary status other than poison.
    AlreadyStatused,
    /// The defender is a Poison or Steel type.
    TypeProtected,
    /// The accuracy check missed.
    Miss,
    /// The move connected; the caller must inflict
    /// [`crate::status1::Status1::BadPoisoned`] with a counter of zero.
    Applied,
}

/// Resolves one [`EFFECT_TOXIC`] move against `defender` without mutating
/// either battler.
///
/// The guards precede accuracy, so only the accuracy check can consume RNG.
///
/// # Errors
///
/// Returns the errors from [`ensure_resolvable`].
pub fn resolve_toxic_move(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<ToxicMoveOutcome, BattleError> {
    ensure_resolvable(dex, move_id)?;

    if defender.ability() == AbilityId::IMMUNITY {
        return Ok(ToxicMoveOutcome::ImmunityProtected);
    }
    if defender.status1().is_poisoned_any() {
        return Ok(ToxicMoveOutcome::AlreadyPoisoned);
    }
    if !defender.status1().is_healthy() {
        return Ok(ToxicMoveOutcome::AlreadyStatused);
    }
    let types = defender.types();
    if types.contains(&Type::Poison) || types.contains(&Type::Steel) {
        return Ok(ToxicMoveOutcome::TypeProtected);
    }

    let move_data = dex.move_data(move_id)?;
    if !accuracy_check(
        move_data.accuracy,
        move_data.effect,
        move_data.move_type,
        attacker.ability(),
        attacker.stages().accuracy,
        defender.stages().evasion,
        rng,
    ) {
        return Ok(ToxicMoveOutcome::Miss);
    }

    Ok(ToxicMoveOutcome::Applied)
}

#[cfg(test)]
#[path = "toxic_move/tests.rs"]
mod tests;
