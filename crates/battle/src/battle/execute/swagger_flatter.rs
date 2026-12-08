//! Swagger (`BattleScript_EffectSwagger`, `data/battle_scripts_1.s:1608`-
//! `:1629`) and Flatter (`BattleScript_EffectFlatter`, `:2151`-`:2172`): a
//! stat raise on the target followed by confusion.
//!
//! After accuracy, a target that is already confused with the stat at its
//! maximum fails the move (`Cmd_jumpifconfusedandstatmaxed`,
//! `src/battle_script_commands.c:8571`-`:8578`). Otherwise the raise comes
//! first and confusion second, so Own Tempo still leaves the raise in place,
//! and a confused target gets the raise alone.
//!
//! # Random draws
//!
//! One accuracy draw, then one confusion-duration draw only when confusion is
//! installed. There is no secondary-chance, critical-hit or damage roll.
//!
//! # Model boundary
//!
//! Substitute, Safeguard, Protect and Magic Coat are not represented.

use assets::{AbilityId, MoveEffect, MoveId};

use crate::accuracy::accuracy_check;
use crate::confuse::draw_confusion_duration;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::stat_change::{
    resolve_stage_change, set_stage, stage_of, ChangedStat, StatChangeDirection, StatChangeEffect,
    StatChangeMagnitude, StatChangeOutcome,
};
use crate::stat_stage::StatStage;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_swagger_flatter_move`].
pub(super) fn is_swagger_flatter_effect(effect: MoveEffect) -> bool {
    stat_raise_for_effect(effect).is_some()
}

/// Validates move lookup, the Swagger or Flatter effect and combat type;
/// consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_swagger_flatter_effect)
}

fn stat_raise_for_effect(effect: MoveEffect) -> Option<StatChangeEffect> {
    let (stat, magnitude) = match effect {
        MoveEffect::SWAGGER => (ChangedStat::Attack, StatChangeMagnitude::Two),
        MoveEffect::FLATTER => (ChangedStat::SpAttack, StatChangeMagnitude::One),
        _ => return None,
    };
    Some(StatChangeEffect {
        stat,
        magnitude,
        direction: StatChangeDirection::Raise,
    })
}

impl Battle {
    /// Runs the Swagger or Flatter script after the shared canceller and PP
    /// steps.
    pub(super) fn execute_swagger_flatter_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let mv = self.dex.move_data(move_id)?;
        let (accuracy, effect, move_type) = (mv.accuracy, mv.effect, mv.move_type);
        let change =
            stat_raise_for_effect(effect).ok_or(BattleError::UnsupportedMoveEffect(move_id))?;
        let (attacker, defender) = self.battlers(attacker_is_player);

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

        let target_confused = defender.volatiles().confused();
        if target_confused && stage_of(defender, change.stat) == StatStage::MAX {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }

        if let StatChangeOutcome::Applied {
            new_stage,
            capped: false,
            ..
        } = resolve_stage_change(change, defender)
        {
            set_stage(
                self.battler_mut(!attacker_is_player),
                change.stat,
                new_stage,
            );
            events.push(BattleEvent::TargetStatRose {
                by_player: attacker_is_player,
                move_id,
                stat: change.stat,
                new_stage,
                magnitude: change.magnitude.get(),
            });
        }

        let defender = self.battler_mut(!attacker_is_player);
        if defender.ability() == AbilityId::OWN_TEMPO {
            events.push(BattleEvent::OwnTempoProtected {
                by_player: attacker_is_player,
                move_id,
            });
        } else if !target_confused {
            defender
                .volatiles_mut()
                .set_confusion(draw_confusion_duration(rng));
            events.push(BattleEvent::ConfusionInflicted {
                by_player: attacker_is_player,
                move_id,
            });
        }
        Ok(())
    }

    /// Whether the target's stat already sits at its maximum. The script's
    /// silent cap still sets the miss flag that makes the target's
    /// landed-move record unavailable (`battle_script_commands.c:7091`-
    /// `:7092`, `:4419`-`:4433`), so the answer must be taken before the
    /// move runs.
    pub(super) fn swagger_flatter_target_stat_is_maxed(
        &self,
        attacker_is_player: bool,
        move_id: MoveId,
    ) -> Result<bool, BattleError> {
        let effect = self.dex.move_data(move_id)?.effect;
        let target = self.battlers(attacker_is_player).1;
        Ok(stat_raise_for_effect(effect)
            .is_some_and(|change| stage_of(target, change.stat) == StatStage::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::{ensure_resolvable, is_swagger_flatter_effect, stat_raise_for_effect};
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::stat_change::{ChangedStat, StatChangeMagnitude};
    use assets::{MoveEffect, MoveId};

    #[test]
    fn only_swagger_and_flatter_effects_are_accepted() {
        assert!(is_swagger_flatter_effect(MoveEffect::SWAGGER));
        assert!(is_swagger_flatter_effect(MoveEffect::FLATTER));
        assert!(!is_swagger_flatter_effect(MoveEffect::CONFUSE));
        assert!(!is_swagger_flatter_effect(MoveEffect::HIT));
    }

    #[test]
    fn each_effect_raises_its_own_stat_by_its_own_magnitude() {
        let swagger = stat_raise_for_effect(MoveEffect::SWAGGER).unwrap();
        assert_eq!(swagger.stat, ChangedStat::Attack);
        assert_eq!(swagger.magnitude, StatChangeMagnitude::Two);
        let flatter = stat_raise_for_effect(MoveEffect::FLATTER).unwrap();
        assert_eq!(flatter.stat, ChangedStat::SpAttack);
        assert_eq!(flatter.magnitude, StatChangeMagnitude::One);
    }

    #[test]
    fn validation_accepts_both_moves_and_rejects_others() {
        let dex = Dex::new();

        assert_eq!(ensure_resolvable(&dex, MoveId::SWAGGER), Ok(()));
        assert_eq!(ensure_resolvable(&dex, MoveId::FLATTER), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::SUPERSONIC),
            Err(BattleError::UnsupportedMoveEffect(MoveId::SUPERSONIC))
        );
        assert!(matches!(
            ensure_resolvable(&dex, MoveId(0xFFFF)),
            Err(BattleError::UnknownMove(_))
        ));
    }
}
