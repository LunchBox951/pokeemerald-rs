//! The freeze secondary (`MOVE_EFFECT_FREEZE`, `SetMoveEffect`'s
//! `STATUS1_FREEZE` case, `pokeemerald/src/battle_script_commands.c:2380`-
//! `:2394`).

use assets::MoveId;

use crate::status1::Status1;

use super::{Battle, BattleEvent};

impl Battle {
    /// `MOVE_EFFECT_FREEZE` as a secondary effect: freezes a target that
    /// survived the hit and ends its multi-turn move lock
    /// (`CancelMultiTurnMoves`, `battle_script_commands.c:2391`). `SetMoveEffect`
    /// leads with an `hp == 0` guard (`:2261`-`:2264`); the Ice-type, Magma
    /// Armor, Shield Dust and existing-status guards already ran in
    /// [`crate::secondary::spend_effect_chance_draw`]. Applying the status draws
    /// nothing, and `MOVE_EFFECT_FREEZE` is not a Synchronize effect
    /// (`:2501`-`:2510`), so no reflection is armed.
    pub(super) fn apply_secondary_freeze(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let target_is_player = !attacker_is_player;
        let defender = self.battler_mut(target_is_player);
        if defender.is_fainted() {
            return;
        }
        defender.set_status1(Status1::Frozen);
        self.cancel_multi_turn_moves(target_is_player);
        events.push(BattleEvent::Frozen {
            by_player: attacker_is_player,
            move_id,
        });
    }
}
