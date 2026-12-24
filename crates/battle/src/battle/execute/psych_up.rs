//! Psych Up (`BattleScript_EffectPsychUp`, `data/battle_scripts_1.s:1790`-
//! `:1799`) with `Cmd_copyfoestats` (`src/battle_script_commands.c:8809`-
//! `:8819`).
//!
//! The script has no accuracy check and the command no failure path: it copies
//! all seven stat stages from the target onto the user, whatever they hold, so
//! equal stages and two neutral battlers still succeed. The failure pointer
//! the script hands the command is never read, so the move reports no failure
//! and draws nothing from the RNG, whatever the move data's accuracy says.
//!
//! The shared canceller (sleep, freeze, flinch, confusion, paralysis,
//! disobedience) and PP steps run before this pipeline. Upstream's
//! `Cmd_attackcanceler` also flags a Protect-ed target as missed without
//! stopping this script, bounces only Magic Coat-affected moves (Psych Up
//! carries only the Snatch flag) and redirects to Snatch; Protect, Magic Coat
//! and Snatch are outside this battle model. The command never reads type
//! effectiveness, abilities, status or HP, so none of them can block it.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_psych_up_move`].
pub(super) fn is_psych_up_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::PSYCH_UP
}

/// Validates move lookup, the Psych Up effect and combat type; consumes no
/// RNG. Returns `Ok(())` for a Psych Up move and the first [`BattleError`]
/// otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_psych_up_effect)
}

impl Battle {
    /// Runs the Psych Up script after the shared canceller and PP steps.
    /// Overwrites the user's seven stat stages with the target's and reports
    /// one [`BattleEvent::CopiedStatChanges`]. The target, both battlers'
    /// status, volatiles and HP, and the RNG are left alone.
    pub(super) fn execute_psych_up_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let target_stages = self.battlers(attacker_is_player).1.stages();
        *self.battler_mut(attacker_is_player).stages_mut() = target_stages;
        events.push(BattleEvent::CopiedStatChanges {
            by_player: attacker_is_player,
            move_id,
        });
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveEffect, MoveId, SpeciesId};

    use super::{ensure_resolvable, is_psych_up_effect};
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

    fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
        BattlePokemon::new(
            dex,
            species,
            level,
            fixed_ivs(255),
            0,
            vec![MoveId::PSYCH_UP],
        )
        .expect("dex-resident")
    }

    fn battle(dex: &Dex) -> Battle {
        Battle::new(
            dex.clone(),
            mon(dex, SpeciesId::RATTATA, 50),
            mon(dex, SpeciesId::ZIGZAGOON, 5),
            false,
            None,
            &mut ZeroRng,
        )
        .unwrap()
    }

    fn stage(offset: i8) -> StatStage {
        StatStage::new(offset).unwrap()
    }

    #[test]
    fn only_the_psych_up_effect_is_claimed() {
        assert!(is_psych_up_effect(MoveEffect::PSYCH_UP));
        assert!(!is_psych_up_effect(MoveEffect::REFRESH));
        let dex = Dex::new();
        assert_eq!(ensure_resolvable(&dex, MoveId::PSYCH_UP), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::REFRESH),
            Err(BattleError::UnsupportedMoveEffect(MoveId::REFRESH))
        );
    }

    #[test]
    fn the_copy_runs_both_ways_and_emits_one_event_naming_the_user() {
        for by_player in [true, false] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            let target_stages = StatStages {
                attack: stage(-6),
                defense: stage(6),
                speed: stage(1),
                sp_attack: stage(0),
                sp_defense: stage(-3),
                accuracy: stage(2),
                evasion: stage(-4),
            };
            let (user, target) = if by_player {
                (&mut battle.player, &mut battle.enemy)
            } else {
                (&mut battle.enemy, &mut battle.player)
            };
            *user.stages_mut() = StatStages {
                attack: stage(5),
                ..StatStages::default()
            };
            *target.stages_mut() = target_stages;
            let mut events = Vec::new();

            battle.execute_psych_up_move(by_player, MoveId::PSYCH_UP, &mut events);

            assert_eq!(
                events,
                [BattleEvent::CopiedStatChanges {
                    by_player,
                    move_id: MoveId::PSYCH_UP
                }]
            );
            assert_eq!(battle.battlers(by_player).0.stages(), target_stages);
            assert_eq!(battle.battlers(by_player).1.stages(), target_stages);
        }
    }
}
