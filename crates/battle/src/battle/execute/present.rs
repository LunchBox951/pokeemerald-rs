//! Present (`BattleScript_EffectPresent`, `data/battle_scripts_1.s:1664`-
//! `:1670`) with `Cmd_presentdamagecalculation`
//! (`src/battle_script_commands.c:8613`-`:8649`) and the heal script
//! `BattleScript_PresentHealTarget` (`data/battle_scripts_1.s:2032`-`:2040`).
//!
//! After the accuracy check, one `Random() & 0xFF` picks the branch: a
//! damaging power of 40, 80 or 120, which joins the ordinary hit at its
//! critical-hit step, or a heal of a quarter of the target's maximum HP. A
//! miss never reaches the branch draw. The heal draws nothing further and
//! none of the hit's reactions run, since no damage is dealt.

use assets::{MoveEffect, MoveId};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{
    accuracy_failure_resolution, accuracy_roll, defender_is_immune, defender_wonder_guard_blocked,
    resolve_landed_hit,
};
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_present_move`].
pub(crate) fn is_present_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::PRESENT
}

/// Validates move lookup, the Present effect, a combat type and a damaging
/// power; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_present_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

/// What `Cmd_presentdamagecalculation` selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PresentBranch {
    /// The ordinary hit at this `gDynamicBasePower`.
    Damage(u32),
    /// The heal script for the target.
    Heal,
}

/// The branch `Random() & 0xFF` selects (`battle_script_commands.c:8615`-
/// `:8635`): the thresholds are strict, 102, 178 and 204.
const fn present_branch(roll: u16) -> PresentBranch {
    match roll & 0xFF {
        0..=101 => PresentBranch::Damage(40),
        102..=177 => PresentBranch::Damage(80),
        178..=203 => PresentBranch::Damage(120),
        _ => PresentBranch::Heal,
    }
}

/// A quarter of `max_hp` rounded down, raised to one when that is zero
/// (`battle_script_commands.c:8631`-`:8633`).
const fn quarter_max_hp(max_hp: u32) -> u32 {
    let quarter = max_hp / 4;
    if quarter == 0 {
        1
    } else {
        quarter
    }
}

impl Battle {
    /// Runs the Present script after the shared canceller and PP steps: the
    /// accuracy draw, then one branch draw on a hit.
    ///
    /// A damaging branch continues with the ordinary hit's critical,
    /// variance and effect-chance draws. The heal branch draws nothing more.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_present_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let accuracy_failure = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            if accuracy_roll(&self.dex, move_id, attacker, defender, rng)? {
                None
            } else {
                Some(accuracy_failure_resolution(&self.dex, move_id, defender)?)
            }
        };
        if let Some(resolution) = accuracy_failure {
            return self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events);
        }

        match present_branch(rng.next_u16()) {
            PresentBranch::Damage(power) => {
                let resolution = {
                    let (attacker, defender) = self.battlers(attacker_is_player);
                    resolve_landed_hit(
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
            PresentBranch::Heal => self.heal_present_target(attacker_is_player, move_id, events),
        }
    }

    /// `BattleScript_PresentHealTarget`, or `BattleScript_AlreadyAtFullHp`
    /// when the target's HP equals its maximum (`battle_script_commands.c:
    /// 8641`-`:8649`). The heal is not damage: no hit, effectiveness or
    /// contact event follows it.
    ///
    /// A Wonder Guard target keeps the `MOVE_RESULT_MISSED` flag `Cmd_typecalc`
    /// set, and `Cmd_datahpupdate` applies no HP change under
    /// `MOVE_RESULT_NO_EFFECT` (`:1862`), so the heal message prints with no
    /// HP gained.
    fn heal_present_target(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let move_type = self
            .dex
            .move_data(move_id)?
            .move_type
            .battle_type()
            .ok_or(BattleError::UnsupportedMoveType(move_id))?;
        let target = self.battler_mut(!attacker_is_player);
        let max_hp = target.stats().max_hp;
        if target.current_hp() == max_hp {
            events.push(BattleEvent::TargetHpAlreadyFull {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }
        let before = target.current_hp();
        if !defender_wonder_guard_blocked(move_type, target) {
            target.heal_hp(quarter_max_hp(max_hp));
        }
        events.push(BattleEvent::TargetRegainedHealth {
            by_player: attacker_is_player,
            move_id,
            healed: target.current_hp().saturating_sub(before),
        });
        Ok(())
    }

    /// Whether the type check that runs before the branch left
    /// `MOVE_RESULT_NO_EFFECT` set through a heal result, which turns the
    /// target's landed-move record into `MOVE_UNAVAILABLE`.
    ///
    /// `Cmd_typecalc` flags a Wonder Guard block as `MOVE_RESULT_MISSED`
    /// (`battle_script_commands.c:1409`-`:1418`) and a typing immunity as
    /// `MOVE_RESULT_DOESNT_AFFECT_FOE` (`ModulateDmgByType`, `:1329`-`:1333`).
    /// The heal script clears only the immunity flag (`:8647`), so a Wonder Guard
    /// target keeps the result through either heal outcome while an immune
    /// target keeps it only when the full-HP script ran. A damage branch or a
    /// miss reports its own failure event instead.
    pub(in crate::battle) fn present_heal_marks_no_effect(
        &self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &[BattleEvent],
    ) -> Result<bool, BattleError> {
        let move_type = self
            .dex
            .move_data(move_id)?
            .move_type
            .battle_type()
            .ok_or(BattleError::UnsupportedMoveType(move_id))?;
        let defender = self.battlers(attacker_is_player).1;
        let reached_full_hp_script = events
            .iter()
            .any(|event| matches!(event, BattleEvent::TargetHpAlreadyFull { .. }));
        let reached_heal_script = events
            .iter()
            .any(|event| matches!(event, BattleEvent::TargetRegainedHealth { .. }));
        Ok((reached_full_hp_script || reached_heal_script)
            && (defender_wonder_guard_blocked(move_type, defender)
                || (reached_full_hp_script && defender_is_immune(move_type, defender))))
    }
}

#[cfg(test)]
mod tests {
    use assets::{AbilityId, MoveId, SpeciesId};

    use super::{present_branch, quarter_max_hp, PresentBranch};
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent, LastLandedMove};
    use crate::dex::Dex;
    use crate::pokemon::BattlePokemon;
    use crate::script_rng::SequenceRng;

    fn mon(dex: &Dex, species: SpeciesId, moves: Vec<MoveId>) -> BattlePokemon {
        BattlePokemon::new(dex, species, 50, fixed_ivs(255), 0, moves).expect("dex-resident")
    }

    /// A traced Wonder Guard holder below full HP is the only way a partial-HP
    /// target keeps the typecalc `MOVE_RESULT_MISSED` flag: the heal message
    /// prints and `Cmd_datahpupdate` changes no HP.
    #[test]
    fn a_wonder_guard_target_below_full_hp_prints_the_heal_without_gaining_hp() {
        let dex = Dex::new();
        let mut battle = Battle::new(
            dex.clone(),
            mon(&dex, SpeciesId::RATTATA, vec![MoveId::PRESENT]),
            mon(&dex, SpeciesId::ZIGZAGOON, vec![MoveId::SPLASH]),
            false,
            &mut SequenceRng::new([0]),
        )
        .unwrap();
        battle.enemy.apply_damage(60);
        battle.enemy.trace_ability(AbilityId::WONDER_GUARD);
        let hp = battle.enemy.current_hp();
        let mut events = Vec::new();

        let mut rng = SequenceRng::new([89, 204]);
        battle
            .execute_move(true, MoveId::PRESENT, &mut rng, &mut events)
            .unwrap();

        rng.assert_exhausted();
        assert_eq!(
            events,
            [BattleEvent::TargetRegainedHealth {
                by_player: true,
                move_id: MoveId::PRESENT,
                healed: 0
            }]
        );
        assert_eq!(battle.enemy.current_hp(), hp);
        assert_eq!(
            battle
                .battler_state(crate::battle::BattlerSide::Enemy)
                .last_landed_move(),
            LastLandedMove::Unavailable
        );
    }

    #[test]
    fn each_side_of_each_threshold_selects_its_branch() {
        for (roll, branch) in [
            (0, PresentBranch::Damage(40)),
            (101, PresentBranch::Damage(40)),
            (102, PresentBranch::Damage(80)),
            (177, PresentBranch::Damage(80)),
            (178, PresentBranch::Damage(120)),
            (203, PresentBranch::Damage(120)),
            (204, PresentBranch::Heal),
            (255, PresentBranch::Heal),
        ] {
            assert_eq!(present_branch(roll), branch, "roll {roll}");
        }
    }

    #[test]
    fn only_the_low_byte_of_the_roll_counts() {
        assert_eq!(present_branch(0x0100), PresentBranch::Damage(40));
        assert_eq!(present_branch(0xFF65), PresentBranch::Damage(40));
        assert_eq!(present_branch(0x01CC), PresentBranch::Heal);
        assert_eq!(present_branch(u16::MAX), PresentBranch::Heal);
    }

    #[test]
    fn the_quarter_rounds_down_and_never_falls_below_one() {
        for (max_hp, quarter) in [
            (1, 1),
            (3, 1),
            (4, 1),
            (7, 1),
            (8, 2),
            (113, 28),
            (999, 249),
        ] {
            assert_eq!(quarter_max_hp(max_hp), quarter, "max HP {max_hp}");
        }
    }
}
