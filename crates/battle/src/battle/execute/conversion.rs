//! Conversion (`BattleScript_EffectConversion`, `data/battle_scripts_1.s:657`-
//! `:666`) with `Cmd_tryconversiontypechange`
//! (`src/battle_script_commands.c:7389`-`:7448`).
//!
//! After the shared canceller, announcement and user PP steps the script has
//! no accuracy check. The command either fails, with no draw, or draws slot
//! indices until one names an eligible known move ([`crate::conversion`]) and
//! writes that type into both of the user's battle-only type slots. The new
//! typing feeds every later STAB, effectiveness and status read, and the
//! battle scratch cleanup clears it when the user leaves the field.
//!
//! Protect, Magic Coat and Snatch, which `Cmd_attackcanceler` also consults,
//! are outside this battle model.

use assets::MoveId;

use crate::conversion::{is_conversion_effect, sample_new_type};
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Validates move lookup, the Conversion effect and combat type; consumes no
/// RNG. Returns `Ok(())` for a Conversion move and the first [`BattleError`]
/// otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_conversion_effect)
}

impl Battle {
    /// Runs the Conversion script after the shared canceller and PP steps.
    ///
    /// A user with no eligible known move reports [`BattleEvent::ButItFailed`]
    /// without a draw. Otherwise the sampled type replaces both of the user's
    /// types and [`BattleEvent::ConversionTypeChanged`] reports it. The target,
    /// every status and volatile, HP and PP are left alone.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] for a move outside the table.
    pub(super) fn execute_conversion_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let user = self.battlers(attacker_is_player).0;
        let Some(new_type) = sample_new_type(&self.dex, user, rng)? else {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        };
        self.battler_mut(attacker_is_player)
            .set_temporary_type(new_type);
        events.push(BattleEvent::ConversionTypeChanged {
            by_player: attacker_is_player,
            move_id,
            new_type,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveEffect, MoveId};

    use super::{ensure_resolvable, is_conversion_effect};
    use crate::dex::Dex;
    use crate::error::BattleError;

    #[test]
    fn only_the_conversion_effect_is_claimed() {
        assert!(is_conversion_effect(MoveEffect::CONVERSION));
        assert!(!is_conversion_effect(MoveEffect::CONVERSION_2));
        let dex = Dex::new();
        assert_eq!(ensure_resolvable(&dex, MoveId::CONVERSION), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::CONVERSION_2),
            Err(BattleError::UnsupportedMoveEffect(MoveId::CONVERSION_2))
        );
    }
}
