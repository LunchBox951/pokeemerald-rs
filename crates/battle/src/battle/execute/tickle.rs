//! Tickle (`BattleScript_EffectTickle`, `data/battle_scripts_1.s:2652`-`:2685`)
//! over the shared `ChangeStatBuffs` (`src/battle_script_commands.c:6937`-
//! `:7098`).
//!
//! Both target stats at the minimum fail the move before accuracy. Otherwise
//! one accuracy draw is followed by an Attack drop and a Defense drop, each
//! resolved on its own: a stat that cannot fall is silent and never undoes
//! the other. Clear Body and White Smoke announce their prevention once for
//! the whole move; Hyper Cutter protects Attack only.
//!
//! # Random draws
//!
//! Exactly one accuracy draw, unless both stats already sit at the minimum,
//! which draws nothing. There is no critical-hit, damage or secondary roll.
//!
//! # Model boundary
//!
//! Substitute, Mist, Protect and Magic Coat are not represented. The script
//! has no Substitute check of its own.

use assets::{MoveEffect, MoveId};

use crate::accuracy::accuracy_check;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::stat_change::{
    resolve_stage_change, set_stage, stage_of, ChangedStat, StatChangeDirection, StatChangeEffect,
    StatChangeMagnitude, StatChangeOutcome, StatChangeTarget, CLEAR_BODY, WHITE_SMOKE,
};
use crate::stat_stage::StatStage;

use super::{Battle, BattleEvent};

const TICKLE_STATS: [ChangedStat; 2] = [ChangedStat::Attack, ChangedStat::Defense];

/// Whether `effect` uses [`Battle::execute_tickle_move`].
pub(super) fn is_tickle_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::TICKLE
}

/// Validates move lookup, the Tickle effect and combat type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_tickle_effect)
}

fn one_stage_drop(stat: ChangedStat) -> StatChangeEffect {
    StatChangeEffect {
        stat,
        magnitude: StatChangeMagnitude::One,
        direction: StatChangeDirection::Lower,
        target: StatChangeTarget::Defender,
    }
}

impl Battle {
    /// Runs the Tickle script after the shared canceller and PP steps. Emits
    /// `ButItFailed` for two minimum stats, `Missed` for a failed accuracy
    /// check, otherwise one `StatFell` per stat that fell and at most one
    /// `StatLossPrevented`.
    pub(super) fn execute_tickle_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let mv = self.dex.move_data(move_id)?;
        let (accuracy, effect, move_type) = (mv.accuracy, mv.effect, mv.move_type);
        let (attacker, defender) = self.battlers(attacker_is_player);

        if TICKLE_STATS
            .iter()
            .all(|&stat| stage_of(defender, stat) == StatStage::MIN)
        {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }

        if !accuracy_check(
            accuracy,
            effect,
            move_type,
            attacker.ability(),
            attacker.stages().accuracy,
            defender.stages().evasion,
            rng,
        ) {
            events.push(BattleEvent::Missed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }

        let mut whole_body_guard_announced = false;
        for stat in TICKLE_STATS {
            let outcome =
                resolve_stage_change(one_stage_drop(stat), self.battlers(attacker_is_player).1);
            match outcome {
                StatChangeOutcome::Applied {
                    new_stage,
                    capped: false,
                    ..
                } => {
                    set_stage(self.battler_mut(!attacker_is_player), stat, new_stage);
                    events.push(BattleEvent::StatFell {
                        by_player: attacker_is_player,
                        move_id,
                        stat,
                        new_stage,
                        magnitude: 1,
                    });
                }
                StatChangeOutcome::AbilityProtected { ability, .. } => {
                    let whole_body = ability == CLEAR_BODY || ability == WHITE_SMOKE;
                    if !(whole_body && whole_body_guard_announced) {
                        events.push(BattleEvent::StatLossPrevented {
                            by_player: attacker_is_player,
                            move_id,
                            stat,
                            ability,
                        });
                    }
                    whole_body_guard_announced |= whole_body;
                }
                StatChangeOutcome::Applied { capped: true, .. }
                | StatChangeOutcome::Miss
                | StatChangeOutcome::SoundproofProtected => {}
            }
        }
        Ok(())
    }

    /// Whether an unprotected Tickle stat already sits at the minimum on the
    /// target. The script's silent floor still sets the miss flag that makes
    /// the target's landed-move record unavailable
    /// (`battle_script_commands.c:7091`-`:7092`, `:4419`-`:4433`), so the
    /// answer must be taken before the move runs.
    pub(super) fn tickle_has_unprotected_floor(&self, attacker_is_player: bool) -> bool {
        let target = self.battlers(attacker_is_player).1;
        TICKLE_STATS.iter().any(|&stat| {
            matches!(
                resolve_stage_change(one_stage_drop(stat), target),
                StatChangeOutcome::Applied { capped: true, .. }
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ensure_resolvable, is_tickle_effect};
    use crate::dex::Dex;
    use crate::error::BattleError;
    use assets::{MoveEffect, MoveId};

    #[test]
    fn only_the_tickle_effect_is_accepted() {
        assert!(is_tickle_effect(MoveEffect::TICKLE));
        assert!(!is_tickle_effect(MoveEffect::ATTACK_DOWN));
        assert!(!is_tickle_effect(MoveEffect::HIT));
    }

    #[test]
    fn validation_accepts_tickle_and_rejects_other_moves() {
        let dex = Dex::new();

        assert_eq!(ensure_resolvable(&dex, MoveId::TICKLE), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::GROWL),
            Err(BattleError::UnsupportedMoveEffect(MoveId::GROWL))
        );
        assert!(matches!(
            ensure_resolvable(&dex, MoveId(0xFFFF)),
            Err(BattleError::UnknownMove(_))
        ));
    }
}
