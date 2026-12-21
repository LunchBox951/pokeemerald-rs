//! Admission and the remaining-HP power for Eruption and Water Spout.
//!
//! `EFFECT_ERUPTION` runs `BattleScript_EffectEruption`:
//! `Cmd_scaledamagebyhealthratio` sets the dynamic base power from the
//! attacker's remaining HP, then the script joins the ordinary hit
//! (`data/battle_scripts_1.s:2493`-`:2495`).

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;

/// Move effect of Eruption and Water Spout.
pub const EFFECT_ERUPTION: MoveEffect = MoveEffect::ERUPTION;

/// Returns whether `effect` uses the Eruption pipeline.
#[must_use]
pub fn is_eruption_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_ERUPTION
}

/// Validates move lookup, Eruption effect, and combat type before resolution.
/// Validation consumes no RNG.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::UnsupportedMoveEffect`],
/// or [`BattleError::UnsupportedMoveType`] for the corresponding unsupported
/// move property.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_eruption_effect)
}

/// Returns the base power of a move of `move_power` used at `hp` of `max_hp`
/// (`src/battle_script_commands.c:9379`-`:9389`).
///
/// The power falls linearly with the HP share, truncated, and never below one
/// while the move has power to scale. A zero `max_hp` has no share to take and
/// gives the minimum. An `hp` above `max_hp`, which upstream does not define
/// and only a malformed save can produce, counts as `max_hp`, so the power
/// never exceeds the move's own.
#[must_use]
pub fn eruption_power(hp: u32, max_hp: u32, move_power: u8) -> u32 {
    let scaled = (u64::from(hp.min(max_hp)) * u64::from(move_power))
        .checked_div(u64::from(max_hp))
        .unwrap_or(0);
    u32::try_from(scaled).map_or(u32::MAX, |power| power.max(1))
}

#[cfg(test)]
#[path = "eruption/tests.rs"]
mod tests;
