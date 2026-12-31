//! Stateful adapter for Flail and Reversal.

use assets::MoveId;

use crate::damage::BattleRng;
use crate::error::BattleError;
use crate::hit::{resolve_hit_at_power, ScriptedHit};

use super::{Battle, BattleEvent};

impl Battle {
    /// `BattleScript_EffectFlail` (`data/battle_scripts_1.s:1345`-`:1347`);
    /// `Battle::run_action` has already spent PP.
    ///
    /// The power is the one `remaininghptopower` stored when the Flail script
    /// began, from the attacker's HP then ([`Battle::prepare_move_script`]);
    /// the hit is otherwise the ordinary one.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_flail_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let resolution = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            let Some(power) = self.dynamic_base_power else {
                unreachable!("the Flail script's entry stores its power before it executes");
            };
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
