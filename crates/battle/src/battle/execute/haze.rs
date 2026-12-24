//! Haze (`BattleScript_EffectHaze`, `data/battle_scripts_1.s:562`-`:571`)
//! with `Cmd_normalisebuffs` (`src/battle_script_commands.c:7108`-`:7119`).
//!
//! The script has no accuracy check and no failure branch, so the move draws
//! nothing from the RNG and succeeds on already-default stages. Mist,
//! Focus Energy and every other volatile are outside the command.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::StatStages;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_haze_move`].
pub(super) fn is_haze_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::HAZE
}

/// Validates move lookup, the Haze effect and combat type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_haze_effect)
}

impl Battle {
    /// Runs the Haze script after the shared canceller and PP steps: both
    /// battlers' stages return to the default. Draws nothing from the RNG.
    pub(super) fn execute_haze_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        *self.player.stages_mut() = StatStages::default();
        *self.enemy.stages_mut() = StatStages::default();
        events.push(BattleEvent::StatChangesEliminated {
            by_player: attacker_is_player,
            move_id,
        });
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveEffect, MoveId, SpeciesId};

    use super::{ensure_resolvable, is_haze_effect};
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::{BattlePokemon, StatStages};
    use crate::stat_stage::StatStage;

    /// Draws zero, which the constructor's single seed draw needs.
    struct ZeroRng;
    impl BattleRng for ZeroRng {
        fn next_u16(&mut self) -> u16 {
            0
        }
    }

    fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
        BattlePokemon::new(dex, species, 50, fixed_ivs(255), 0, vec![MoveId::HAZE])
            .expect("dex-resident")
    }

    #[test]
    fn only_the_haze_effect_is_claimed_and_validation_accepts_haze() {
        let dex = Dex::new();
        assert!(is_haze_effect(MoveEffect::HAZE));
        assert!(!is_haze_effect(MoveEffect::MIST));
        assert!(!is_haze_effect(MoveEffect::PSYCH_UP));
        assert_eq!(ensure_resolvable(&dex, MoveId::HAZE), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::MIST),
            Err(BattleError::UnsupportedMoveEffect(MoveId::MIST))
        );
    }

    #[test]
    fn the_move_resets_both_sides_and_reports_one_event() {
        let dex = Dex::new();
        let mut battle = Battle::new(
            dex.clone(),
            mon(&dex, SpeciesId::RATTATA),
            mon(&dex, SpeciesId::ZIGZAGOON),
            false,
            None,
            &mut ZeroRng,
        )
        .unwrap();
        battle.player.stages_mut().attack = StatStage::MAX;
        battle.enemy.stages_mut().evasion = StatStage::MIN;
        let mut events = Vec::new();

        battle.execute_haze_move(false, MoveId::HAZE, &mut events);

        assert_eq!(battle.player().stages(), StatStages::default());
        assert_eq!(battle.enemy().stages(), StatStages::default());
        assert_eq!(
            events,
            [BattleEvent::StatChangesEliminated {
                by_player: false,
                move_id: MoveId::HAZE
            }]
        );
    }
}
