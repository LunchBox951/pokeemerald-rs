//! Bulk Up, Calm Mind and Cosmic Power (`BattleScript_EffectBulkUp`,
//! `data/battle_scripts_1.s:2716`-`:2739`; `_EffectCalmMind`, `:2741`-`:2771`;
//! `_EffectCosmicPower`, `:2687`-`:2710`) over the shared `ChangeStatBuffs`
//! (`src/battle_script_commands.c:6937`-`:7098`).
//!
//! Each script raises two of the user's stats by one stage, in a fixed order:
//! Attack then Defense, Special Attack then Special Defense, and Defense then
//! Special Defense. The move fails only when both stats already sit at +6.
//! A single capped stat is skipped without a message while the other still
//! rises. The scripts have no accuracy check, so the move draws nothing.
//!
//! # Model boundary
//!
//! Snatch, which would redirect the move at `Cmd_attackcanceler`, is outside
//! this battle model, as are the animations and message waits.
//!
//! A skipped capped stat sets `MOVE_RESULT_MISSED` (`:7091`-`:7092`), which
//! would mark the landed-move record unavailable, but the move targets its
//! user and `HandleAction_ActionFinished` clears the attacker's record
//! (`src/battle_util.c:671`) before anything reads it, so the result is not
//! carried.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::stat_change::{
    resolve_stage_change, set_stage, ChangedStat, StatChangeDirection, StatChangeEffect,
    StatChangeMagnitude, StatChangeOutcome,
};

use super::{Battle, BattleEvent};

/// The two stats `effect` raises, in script order, or `None` for any other
/// effect.
fn paired_stats(effect: MoveEffect) -> Option<[ChangedStat; 2]> {
    match effect {
        MoveEffect::BULK_UP => Some([ChangedStat::Attack, ChangedStat::Defense]),
        MoveEffect::CALM_MIND => Some([ChangedStat::SpAttack, ChangedStat::SpDefense]),
        MoveEffect::COSMIC_POWER => Some([ChangedStat::Defense, ChangedStat::SpDefense]),
        _ => None,
    }
}

/// Whether `effect` uses [`Battle::execute_paired_stat_raise_move`].
pub(super) fn is_paired_stat_raise_effect(effect: MoveEffect) -> bool {
    paired_stats(effect).is_some()
}

/// Validates move lookup, the paired-raise effect and combat type; consumes
/// no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_paired_stat_raise_effect)
}

const fn one_stage_raise(stat: ChangedStat) -> StatChangeEffect {
    StatChangeEffect {
        stat,
        magnitude: StatChangeMagnitude::One,
        direction: StatChangeDirection::Raise,
    }
}

impl Battle {
    /// Runs the paired-raise script after the shared canceller and PP steps.
    /// Emits `ButItFailed` when both stats are at +6, otherwise one
    /// `StatRose` per stat that rose, first stat first. A capped stat emits
    /// nothing and never undoes the other. Draws nothing from the RNG and
    /// leaves the opponent alone.
    pub(super) fn execute_paired_stat_raise_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let effect = self.dex.move_data(move_id)?.effect;
        let stats = paired_stats(effect).ok_or(BattleError::UnsupportedMoveEffect(move_id))?;

        if self.paired_raise_capped_stats(attacker_is_player, stats) == stats.len() {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }

        for stat in stats {
            let outcome =
                resolve_stage_change(one_stage_raise(stat), self.battlers(attacker_is_player).0);
            if let StatChangeOutcome::Applied {
                new_stage,
                capped: false,
                ..
            } = outcome
            {
                set_stage(self.battler_mut(attacker_is_player), stat, new_stage);
                events.push(BattleEvent::StatRose {
                    by_player: attacker_is_player,
                    move_id,
                    stat,
                    new_stage,
                    magnitude: 1,
                });
            }
        }
        Ok(())
    }

    fn paired_raise_capped_stats(
        &self,
        attacker_is_player: bool,
        stats: [ChangedStat; 2],
    ) -> usize {
        let user = self.battlers(attacker_is_player).0;
        stats
            .into_iter()
            .filter(|&stat| {
                matches!(
                    resolve_stage_change(one_stage_raise(stat), user),
                    StatChangeOutcome::Applied { capped: true, .. }
                )
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::{ensure_resolvable, is_paired_stat_raise_effect, paired_stats};
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::stat_change::ChangedStat;
    use assets::{MoveEffect, MoveId};

    #[test]
    fn only_the_three_paired_raise_effects_are_accepted() {
        for effect in [
            MoveEffect::BULK_UP,
            MoveEffect::CALM_MIND,
            MoveEffect::COSMIC_POWER,
        ] {
            assert!(is_paired_stat_raise_effect(effect), "{effect:?}");
        }
        for effect in [
            MoveEffect::DRAGON_DANCE,
            MoveEffect::ATTACK_UP,
            MoveEffect::DEFENSE_UP,
            MoveEffect::HIT,
        ] {
            assert!(!is_paired_stat_raise_effect(effect), "{effect:?}");
        }
    }

    #[test]
    fn the_stats_follow_the_script_order() {
        assert_eq!(
            paired_stats(MoveEffect::BULK_UP),
            Some([ChangedStat::Attack, ChangedStat::Defense])
        );
        assert_eq!(
            paired_stats(MoveEffect::CALM_MIND),
            Some([ChangedStat::SpAttack, ChangedStat::SpDefense])
        );
        assert_eq!(
            paired_stats(MoveEffect::COSMIC_POWER),
            Some([ChangedStat::Defense, ChangedStat::SpDefense])
        );
    }

    #[test]
    fn validation_accepts_the_three_moves_and_rejects_other_moves() {
        let dex = Dex::new();
        for move_id in [MoveId::BULK_UP, MoveId::CALM_MIND, MoveId::COSMIC_POWER] {
            assert_eq!(ensure_resolvable(&dex, move_id), Ok(()), "{move_id:?}");
        }
        assert_eq!(
            ensure_resolvable(&dex, MoveId::DRAGON_DANCE),
            Err(BattleError::UnsupportedMoveEffect(MoveId::DRAGON_DANCE))
        );
        assert_eq!(
            ensure_resolvable(&dex, MoveId(60_000)),
            Err(BattleError::UnknownMove(MoveId(60_000)))
        );
    }
}
