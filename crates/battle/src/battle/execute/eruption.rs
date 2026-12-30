//! Stateful adapter for Eruption and Water Spout.

use assets::MoveId;

use crate::damage::BattleRng;
use crate::error::BattleError;
use crate::hit::{resolve_hit_at_power, ScriptedHit};

use super::{Battle, BattleEvent};

impl Battle {
    /// `BattleScript_EffectEruption` (`data/battle_scripts_1.s:2493`-`:2495`);
    /// `Battle::run_action` has already spent PP.
    ///
    /// The power is the one `scaledamagebyhealthratio` left when the script
    /// began ([`Battle::prepare_move_script`]): the attacker's HP then, or a
    /// disobedient battler's selected Flail power, which the command keeps.
    /// The hit is otherwise the ordinary one.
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
            let (attacker, defender) = self.battlers(attacker_is_player);
            let Some(power) = self.dynamic_base_power else {
                unreachable!("the Eruption script's entry stores its power before it executes");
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
