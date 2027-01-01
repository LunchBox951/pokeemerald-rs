//! Validation and resolution for moves that inflict paralysis.
//!
//! Limber, type immunity, and existing paralysis are checked before accuracy,
//! so those outcomes consume no RNG. A successful accuracy check applies
//! [`crate::status1::Status1::Paralysed`] without another draw.
//!
//! [`ParalyzeOutcome::Immune`] maps to [`crate::battle::BattleEvent::NoEffect`]
//! while Limber has a distinct event that names the ability. This ordering and
//! split follow `BattleScript_EffectParalyze`
//! (`pokeemerald/data/battle_scripts_1.s:1007-1038`).
//!
//! A target already carrying a primary status other than paralysis takes the
//! generic failure exit, not [`ParalyzeOutcome::AlreadyParalysed`].
//!
//! Paralysing a Synchronize holder reflects onto the attacker through
//! [`resolve_synchronize_reflection`] (`ABILITYEFFECT_SYNCHRONIZE`,
//! `pokeemerald/src/battle_util.c:2971-2984`).
//!
//! Substitute and Safeguard are outside this battle model.
//!
//! Guts and Marvel Scale are modelled as raw-stat modifiers in
//! [`crate::pokemon::BattlePokemon::attacking_stat`] and
//! [`crate::pokemon::BattlePokemon::defending_stat`], and Shed Skin's
//! end-turn cure draw lives in `Battle::residual_effects` instead of here —
//! this module performs no ability-based refusal for a paralysing move.

use assets::{AbilityId, MoveEffect, MoveId, Type};

use crate::accuracy::accuracy_check;
use crate::damage::{apply_dual_type_effectiveness_for, BattleRng};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::defender_evasion_stage;
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::BattlePokemon;

/// Move effect shared by Thunder Wave, Stun Spore, and Glare.
pub const EFFECT_PARALYZE: MoveEffect = MoveEffect::PARALYZE;

const TYPE_EFFECTIVENESS_PROBE_DAMAGE: u32 = 1;

/// Returns whether `effect` uses [`resolve_paralyze_move`].
#[must_use]
pub fn is_paralyze_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_PARALYZE
}

/// Validates move lookup, paralysis effect, and combat type before resolution.
/// Validation consumes no RNG.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::UnsupportedMoveEffect`],
/// or [`BattleError::UnsupportedMoveType`] for the corresponding unsupported
/// move property.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_paralyze_effect)
}

fn defender_is_immune(move_type: Type, defender: &BattlePokemon) -> bool {
    apply_dual_type_effectiveness_for(
        TYPE_EFFECTIVENESS_PROBE_DAMAGE,
        move_type,
        defender.types(),
        defender.volatiles().foresight,
    ) == 0
}

/// The result of resolving an [`EFFECT_PARALYZE`] move, before any mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParalyzeOutcome {
    /// Limber protected the defender.
    LimberProtected,
    /// The defender's type is immune to the move.
    Immune,
    /// The defender is already [`crate::status1::Status1::Paralysed`].
    AlreadyParalysed,
    /// The defender already carries a primary status other than paralysis.
    AlreadyStatused,
    /// The accuracy check missed.
    Miss,
    /// The move connected; the caller must inflict
    /// [`crate::status1::Status1::Paralysed`].
    Applied,
}

/// Resolves one [`EFFECT_PARALYZE`] move against `defender` without mutating
/// either battler.
///
/// Limber, type immunity, and an existing primary status are resolved before
/// accuracy. Only the accuracy check can consume RNG.
///
/// # Errors
///
/// Returns the errors from [`ensure_resolvable`].
pub fn resolve_paralyze_move(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<ParalyzeOutcome, BattleError> {
    ensure_resolvable(dex, move_id)?;

    // Upstream checks Limber before type calculation, so preserve that order
    // even though the outcome does not need the move's type.
    if defender.ability() == AbilityId::LIMBER {
        return Ok(ParalyzeOutcome::LimberProtected);
    }

    let move_data = dex.move_data(move_id)?;
    let move_type = move_data
        .move_type
        .battle_type()
        .ok_or(BattleError::UnsupportedMoveType(move_id))?;

    if defender_is_immune(move_type, defender) {
        return Ok(ParalyzeOutcome::Immune);
    }
    if defender.status1().is_paralysed() {
        return Ok(ParalyzeOutcome::AlreadyParalysed);
    }
    if !defender.status1().is_healthy() {
        return Ok(ParalyzeOutcome::AlreadyStatused);
    }

    if !accuracy_check(
        move_data.accuracy,
        move_data.effect,
        move_data.move_type,
        attacker.ability(),
        attacker.stages().accuracy,
        defender_evasion_stage(defender),
        rng,
    ) {
        return Ok(ParalyzeOutcome::Miss);
    }

    Ok(ParalyzeOutcome::Applied)
}

/// The result of reflecting a Synchronize holder's paralysis back onto the
/// original attacker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SynchronizeReflectionOutcome {
    /// The original attacker's Limber protected it.
    LimberProtected,
    /// The original attacker already carries a primary status, so the
    /// reflection writes nothing.
    AlreadyStatused,
    /// The original attacker must be paralysed.
    Applied,
}

/// Resolves a Synchronize reflection against `attacker`, the battler whose
/// move just paralysed a Synchronize holder: `SetMoveEffect`'s
/// `MOVE_EFFECT_AFFECTS_USER` re-entry (`battle_script_commands.c:2240-2245`,
/// `:2395-2425`), which runs neither `typecalc` nor `accuracycheck`.
#[must_use]
pub fn resolve_synchronize_reflection(attacker: &BattlePokemon) -> SynchronizeReflectionOutcome {
    if attacker.ability() == AbilityId::LIMBER {
        return SynchronizeReflectionOutcome::LimberProtected;
    }
    if !attacker.status1().is_healthy() {
        return SynchronizeReflectionOutcome::AlreadyStatused;
    }
    SynchronizeReflectionOutcome::Applied
}

#[cfg(test)]
#[path = "paralyze/tests.rs"]
mod tests;
