//! Stateful adapter for Eruption and Water Spout.

use assets::MoveId;

use crate::damage::BattleRng;
use crate::error::BattleError;
use crate::eruption::eruption_power;
use crate::hit::resolve_hit_at_power;

use super::{Battle, BattleEvent};

impl Battle {
    /// `BattleScript_EffectEruption` (`data/battle_scripts_1.s:2493`-`:2495`);
    /// `Battle::run_action` has already spent PP.
    ///
    /// The power comes from the attacker's HP as it stands when the move
    /// executes; the hit is otherwise the ordinary one.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_eruption_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let resolution = {
            let move_power = self.dex.move_data(move_id)?.power;
            let (attacker, defender) = self.battlers(attacker_is_player);
            let power = eruption_power(attacker.current_hp(), attacker.stats().max_hp, move_power);
            resolve_hit_at_power(
                &self.dex,
                move_id,
                power,
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?
        };
        self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events)
    }
}
