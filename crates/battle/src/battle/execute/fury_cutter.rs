//! Fury Cutter (`BattleScript_EffectFuryCutter`,
//! `data/battle_scripts_1.s:1631`-`:1643`) and `Cmd_furycuttercalc`
//! (`src/battle_script_commands.c:8580`-`:8600`).
//!
//! The move is an ordinary hit whose base power doubles once per step of a
//! per-occupant counter that stops at five, giving 10, 20, 40, 80 and then 160
//! for every further landed use. The counter is not Rollout's lock: it forces
//! no selection, spends PP on every attempt and ignores Defense Curl. It
//! clears when the move misses or has no effect, through
//! `CancelMultiTurnMoves`, on a failed Run and when the occupant leaves the
//! field; an ordinary move in between leaves it alone.
//!
//! Upstream's `accuracycheck` branches to the very label the script falls
//! through to, so a miss reaches `furycuttercalc` with `MOVE_RESULT_MISSED`
//! set, clears the counter and leaves through `BattleScript_MoveMissedPause`
//! before the critical draw. A landed attempt increments first, then runs
//! `critcalc`, `damagecalc` and `typecalc`; a no-effect result (Wonder Guard
//! for the Bug-typed move) loops back to `furycuttercalc`, which clears the
//! counter and leaves before the variance and effect-chance draws.

use assets::{MoveEffect, MoveId};

use crate::damage::{apply_damage_roll, BattleRng};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{
    accuracy_roll, classify_accuracy_failure, damage_before_roll_with_power, HitOutcome,
    HitResolution,
};
use crate::move_gate::ensure_resolvable_effect;
use crate::secondary::spend_effect_chance_draw;

use super::pipelines::hit_failure_event;
use super::{Battle, BattleEvent, BattlerSide};

/// Whether `effect` uses [`Battle::execute_fury_cutter_move`].
pub(super) fn is_fury_cutter_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::FURY_CUTTER
}

/// Validates move lookup, the Fury Cutter effect, a damaging power and a
/// combat type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_fury_cutter_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

/// The base power at a counter of `counter`: the move's own power doubled once
/// for each step above the first (`battle_script_commands.c:8593`-`:8597`).
fn power_at(base_power: u8, counter: u8) -> u32 {
    u32::from(base_power) << counter.saturating_sub(1)
}

impl Battle {
    /// Runs the Fury Cutter script after the shared canceller, announcement
    /// and PP steps.
    ///
    /// Draws accuracy; a miss stops there. A landed attempt then draws the
    /// critical hit, and an effective hit goes on to the variance and the
    /// discarded effect-chance draws. The counter is written before any
    /// damage or contact ability runs, so a later cancellation (Effect Spore's
    /// sleep, a fainted attacker) is never overwritten.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_fury_cutter_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let side = BattlerSide::from_is_player(attacker_is_player);
        let landed = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            accuracy_roll(&self.dex, move_id, attacker, defender, rng)?
        };
        if !landed {
            self.battler_states[side.index()].reset_fury_cutter();
            let block =
                classify_accuracy_failure(&self.dex, move_id, self.battlers(attacker_is_player).1)?;
            events.push(hit_failure_event(block, attacker_is_player, move_id));
            return Ok(());
        }

        let counter = self.battler_states[side.index()].advance_fury_cutter();
        let power = power_at(self.dex.move_data(move_id)?.power, counter);
        let raw = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            damage_before_roll_with_power(
                &self.dex,
                move_id,
                power,
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?
        };
        if raw.damage == 0 {
            self.battler_states[side.index()].reset_fury_cutter();
            let outcome = if raw.wonder_guard_blocked {
                HitOutcome::WonderGuardBlocked
            } else if raw.levitate_blocked {
                HitOutcome::LevitateBlocked
            } else {
                HitOutcome::NoEffect
            };
            events.push(hit_failure_event(outcome, attacker_is_player, move_id));
            return Ok(());
        }

        let damage = apply_damage_roll(raw.damage, rng);
        let secondary_effect = spend_effect_chance_draw(
            &self.dex,
            move_id,
            true,
            self.battlers(attacker_is_player).1,
            rng,
        )?;
        let resolution = HitResolution {
            outcome: HitOutcome::Hit {
                damage,
                is_critical: raw.is_critical,
            },
            secondary_effect,
        };
        self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events)
    }
}

#[cfg(test)]
mod tests {
    use assets::MoveId;

    use super::{ensure_resolvable, power_at};
    use crate::dex::Dex;
    use crate::error::BattleError;

    #[test]
    fn the_counter_doubles_the_base_power_up_to_the_cap() {
        let powers: Vec<u32> = (1..=5).map(|counter| power_at(10, counter)).collect();
        assert_eq!(powers, [10, 20, 40, 80, 160]);
    }

    #[test]
    fn only_the_fury_cutter_effect_is_resolvable() {
        let dex = Dex::new();

        assert_eq!(ensure_resolvable(&dex, MoveId::FURY_CUTTER), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::TACKLE),
            Err(BattleError::UnsupportedMoveEffect(MoveId::TACKLE))
        );
    }
}
