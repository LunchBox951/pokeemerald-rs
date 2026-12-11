//! Memento (`BattleScript_EffectMemento`, `data/battle_scripts_1.s:2204`-
//! `:2250`) with `Cmd_trymemento` (`src/battle_script_commands.c:9072`-
//! `:9090`) and the shared `ChangeStatBuffs` (`:6937`-`:7098`).
//!
//! Both offensive target stats at the minimum fail the move before the user
//! loses anything. Otherwise the user's HP becomes zero, the target's Attack
//! and then Sp. Atk each fall two stages on their own, and only afterwards
//! does the user faint. A stat that cannot fall is silent and never undoes
//! the other. Clear Body and White Smoke announce their prevention once for
//! the whole move; Hyper Cutter protects Attack only.
//!
//! # Random draws
//!
//! None. The script has no accuracy check, critical hit, damage roll or
//! secondary roll.
//!
//! # Model boundary
//!
//! Protect, Substitute and Mist are not represented, so their branches of the
//! script stay out of this path.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::stat_change::{
    resolve_stage_change, set_stage, stage_of, ChangedStat, StatChangeDirection, StatChangeEffect,
    StatChangeMagnitude, StatChangeOutcome, CLEAR_BODY, WHITE_SMOKE,
};
use crate::stat_stage::StatStage;

use super::{Battle, BattleEvent};

const MEMENTO_STATS: [ChangedStat; 2] = [ChangedStat::Attack, ChangedStat::SpAttack];

/// Whether `effect` uses [`Battle::execute_memento_move`].
pub(super) fn is_memento_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::MEMENTO
}

/// Validates move lookup, the Memento effect and combat type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_memento_effect)
}

fn two_stage_drop(stat: ChangedStat) -> StatChangeEffect {
    StatChangeEffect {
        stat,
        magnitude: StatChangeMagnitude::Two,
        direction: StatChangeDirection::Lower,
    }
}

impl Battle {
    /// Runs the Memento script after the shared canceller and PP steps. Emits
    /// `ButItFailed` for two minimum stats. Otherwise it emits
    /// `UserHpSetToZero`, one `StatFell` per stat that fell and at most one
    /// `StatLossPrevented`, then the user's `Fainted`.
    pub(super) fn execute_memento_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let defender = self.battlers(attacker_is_player).1;
        if MEMENTO_STATS
            .iter()
            .all(|&stat| stage_of(defender, stat) == StatStage::MIN)
        {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return;
        }

        let user = self.battler_mut(attacker_is_player);
        let hp_before = user.current_hp();
        user.apply_damage(hp_before);
        events.push(BattleEvent::UserHpSetToZero {
            by_player: attacker_is_player,
            move_id,
            hp_before,
        });

        let mut whole_body_guard_announced = false;
        for stat in MEMENTO_STATS {
            let outcome =
                resolve_stage_change(two_stage_drop(stat), self.battlers(attacker_is_player).1);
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
                        magnitude: 2,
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

        self.settle_faint(attacker_is_player, events);
    }

    /// Whether an unprotected Memento stat already sits at the minimum on the
    /// target. The script's silent floor still sets the miss flag that makes
    /// the target's landed-move record unavailable
    /// (`battle_script_commands.c:7091`-`:7092`, `:4419`-`:4433`), so the
    /// answer must be taken before the move runs.
    pub(super) fn memento_has_unprotected_floor(&self, attacker_is_player: bool) -> bool {
        let target = self.battlers(attacker_is_player).1;
        MEMENTO_STATS.iter().any(|&stat| {
            matches!(
                resolve_stage_change(two_stage_drop(stat), target),
                StatChangeOutcome::Applied { capped: true, .. }
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveEffect, MoveId, SpeciesId};

    use super::{ensure_resolvable, is_memento_effect};
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::BattlePokemon;
    use crate::stat_change::ChangedStat;
    use crate::stat_stage::StatStage;
    use crate::status1::Status1;

    /// Draws zero for the constructor's seed, then fails on any other draw.
    struct SeedOnlyRng(bool);
    impl BattleRng for SeedOnlyRng {
        fn next_u16(&mut self) -> u16 {
            assert!(!self.0, "Memento drew a random number");
            self.0 = true;
            0
        }
    }

    fn mon(species: SpeciesId, move_id: MoveId) -> BattlePokemon {
        BattlePokemon::new(&Dex::new(), species, 50, fixed_ivs(255), 0, vec![move_id])
            .expect("dex-resident")
    }

    fn battle(user: BattlePokemon, target: BattlePokemon) -> Battle {
        Battle::new(Dex::new(), user, target, false, &mut SeedOnlyRng(false)).unwrap()
    }

    #[test]
    fn only_the_memento_effect_is_claimed() {
        assert!(is_memento_effect(MoveEffect::MEMENTO));
        assert!(!is_memento_effect(MoveEffect::TICKLE));
        assert!(!is_memento_effect(MoveEffect::HIT));
        let dex = Dex::new();
        assert_eq!(ensure_resolvable(&dex, MoveId::MEMENTO), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::TICKLE),
            Err(BattleError::UnsupportedMoveEffect(MoveId::TICKLE))
        );
        assert!(matches!(
            ensure_resolvable(&dex, MoveId(0xFFFF)),
            Err(BattleError::UnknownMove(_))
        ));
    }

    #[test]
    fn the_registered_pipeline_draws_nothing_and_clears_the_user_after_the_drops() {
        let mut user = mon(SpeciesId::RATTATA, MoveId::MEMENTO);
        user.stages_mut().speed = StatStage::new(3).unwrap();
        user.set_status1(Status1::Burned);
        let hp_before = user.current_hp();
        let mut battle = battle(user, mon(SpeciesId::ZIGZAGOON, MoveId::SPLASH));
        let mut events = Vec::new();

        battle
            .execute_move(true, MoveId::MEMENTO, &mut SeedOnlyRng(true), &mut events)
            .unwrap();

        let fell = |stat, new_stage| BattleEvent::StatFell {
            by_player: true,
            move_id: MoveId::MEMENTO,
            stat,
            new_stage: StatStage::new(new_stage).unwrap(),
            magnitude: 2,
        };
        assert_eq!(
            events,
            [
                BattleEvent::UserHpSetToZero {
                    by_player: true,
                    move_id: MoveId::MEMENTO,
                    hp_before,
                },
                fell(ChangedStat::Attack, -2),
                fell(ChangedStat::SpAttack, -2),
                BattleEvent::Fainted { by_player: true },
            ]
        );
        assert_eq!(battle.player().stages().speed, StatStage::default());
        assert_eq!(battle.player().status1(), Status1::Healthy);
    }
}
