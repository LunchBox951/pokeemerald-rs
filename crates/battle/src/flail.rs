//! Admission and the HP-scaled power for Flail and Reversal.
//!
//! `EFFECT_FLAIL` runs `BattleScript_EffectFlail`: `Cmd_remaininghptopower`
//! sets the dynamic base power from the attacker's remaining HP, then the
//! script joins the ordinary hit (`data/battle_scripts_1.s:1345`-`:1347`).

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;

/// Move effect of Flail and Reversal.
pub const EFFECT_FLAIL: MoveEffect = MoveEffect::FLAIL;

/// The HP-fraction scale `Cmd_remaininghptopower` passes to
/// `GetScaledHPFraction` (`src/battle_script_commands.c:8306`).
const HP_FRACTION_SCALE: u32 = 48;

/// Rows of `sFlailHpScaleToPowerTable` as (largest fraction, power), in
/// upstream's order (`src/battle_script_commands.c:749`-`:757`).
const POWER_TABLE: [(u32, u8); 6] = [(1, 200), (4, 150), (9, 100), (16, 80), (32, 40), (48, 20)];

/// Returns whether `effect` uses the Flail pipeline.
#[must_use]
pub fn is_flail_effect(effect: MoveEffect) -> bool {
    effect == EFFECT_FLAIL
}

/// Validates move lookup, Flail effect, and combat type before resolution.
/// Validation consumes no RNG.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::UnsupportedMoveEffect`],
/// or [`BattleError::UnsupportedMoveType`] for the corresponding unsupported
/// move property.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_flail_effect)
}

/// Returns Flail's base power for an attacker with `hp` of `max_hp`.
///
/// The lower the HP fraction, the higher the power: the first table row whose
/// bound is at least the fraction supplies it. A zero `max_hp` is treated as a
/// zero fraction and an `hp` above `max_hp` takes the weakest row; upstream
/// defines neither.
#[must_use]
pub fn flail_power(hp: u32, max_hp: u32) -> u8 {
    let fraction = scaled_hp_fraction(hp, max_hp);
    POWER_TABLE
        .iter()
        .find(|&&(bound, _)| fraction <= bound)
        .map_or(POWER_TABLE[POWER_TABLE.len() - 1].1, |&(_, power)| power)
}

/// `GetScaledHPFraction` at [`HP_FRACTION_SCALE`] (`src/battle_interface.c:2517`-
/// `:2525`): the truncated share of `max_hp`, never zero while HP remains.
fn scaled_hp_fraction(hp: u32, max_hp: u32) -> u32 {
    let fraction = (hp.saturating_mul(HP_FRACTION_SCALE))
        .checked_div(max_hp)
        .unwrap_or(0);
    if fraction == 0 && hp > 0 {
        1
    } else {
        fraction
    }
}

#[cfg(test)]
#[path = "flail/tests.rs"]
mod tests;
