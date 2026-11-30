//! Refresh (`BattleScript_EffectRefresh`, `data/battle_scripts_1.s:2520`-
//! `:2530`) with `Cmd_cureifburnedparalyzedorpoisoned`
//! (`src/battle_script_commands.c:9119`-`:9133`).
//!
//! The script has no accuracy check, so neither outcome draws from the RNG,
//! whatever the move data's accuracy says. Snatch, which would redirect the
//! move at `Cmd_attackcanceler`, is outside this battle model.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::status1::Status1;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_refresh_move`].
pub(super) fn is_refresh_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::REFRESH
}

/// Validates move lookup, the Refresh effect and combat type; consumes no RNG.
/// Returns `Ok(())` for a Refresh move and the first [`BattleError`] otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_refresh_effect)
}

/// Whether `Cmd_cureifburnedparalyzedorpoisoned` clears `status`
/// (`battle_script_commands.c:9121`-`:9131`).
const fn is_curable(status: Status1) -> bool {
    matches!(
        status,
        Status1::Burned
            | Status1::Paralysed
            | Status1::Poisoned
            | Status1::BadPoisoned { .. }
    )
}

impl Battle {
    /// Runs the Refresh script after the shared canceller and PP steps.
    /// Clears the user's burn, paralysis, poison or bad poison and reports
    /// [`BattleEvent::StatusNormal`]; any other primary status stays and the
    /// move reports [`BattleEvent::ButItFailed`]. Draws nothing from the RNG
    /// and leaves every other battler field alone.
    pub(super) fn execute_refresh_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        if is_curable(self.battlers(attacker_is_player).0.status1()) {
            self.battler_mut(attacker_is_player)
                .set_status1(Status1::Healthy);
            events.push(BattleEvent::StatusNormal {
                by_player: attacker_is_player,
                move_id,
            });
        } else {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveId, SpeciesId};

    use super::super::last_landed_from;
    use super::is_curable;
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent, LastLandedMove};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::pokemon::BattlePokemon;
    use crate::status1::Status1;
    use crate::volatile::Volatiles;

    /// Draws zero, which the constructor's single seed draw needs.
    struct ZeroRng;
    impl BattleRng for ZeroRng {
        fn next_u16(&mut self) -> u16 {
            0
        }
    }

    /// Panics on any draw: the move alone must not touch the RNG.
    struct NoDrawRng;
    impl BattleRng for NoDrawRng {
        fn next_u16(&mut self) -> u16 {
            panic!("Refresh drew from the RNG");
        }
    }

    fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
        BattlePokemon::new(
            dex,
            species,
            level,
            fixed_ivs(255),
            0,
            vec![MoveId::REFRESH],
        )
        .expect("dex-resident")
    }

    fn battle(dex: &Dex) -> Battle {
        Battle::new(
            dex.clone(),
            mon(dex, SpeciesId::RATTATA, 50),
            mon(dex, SpeciesId::ZIGZAGOON, 5),
            false,
            &mut ZeroRng,
        )
        .unwrap()
    }

    #[test]
    fn exactly_burn_paralysis_and_both_poisons_are_curable() {
        for status in [
            Status1::Burned,
            Status1::Paralysed,
            Status1::Poisoned,
            Status1::BadPoisoned { counter: 0 },
            Status1::BadPoisoned { counter: 15 },
        ] {
            assert!(is_curable(status), "{status:?}");
        }
        for status in [
            Status1::Healthy,
            Status1::Frozen,
            Status1::Asleep { turns: 3 },
        ] {
            assert!(!is_curable(status), "{status:?}");
        }
    }

    #[test]
    fn each_curable_status_is_cleared_and_only_the_status_changes() {
        for status in [
            Status1::Burned,
            Status1::Paralysed,
            Status1::Poisoned,
            Status1::BadPoisoned { counter: 0 },
            Status1::BadPoisoned { counter: 5 },
        ] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            battle.player.set_status1(status);
            let mut expected = battle.player.clone();
            expected.set_status1(Status1::Healthy);
            let enemy = battle.enemy.clone();
            let mut events = Vec::new();

            battle.execute_refresh_move(true, MoveId::REFRESH, &mut events);

            assert_eq!(battle.player, expected, "{status:?}");
            assert_eq!(battle.enemy, enemy, "{status:?}");
            assert_eq!(
                events,
                [BattleEvent::StatusNormal {
                    by_player: true,
                    move_id: MoveId::REFRESH
                }],
                "{status:?}"
            );
        }
    }

    #[test]
    fn the_move_keeps_every_volatile_whatever_the_outcome() {
        for status in [
            Status1::Burned,
            Status1::Healthy,
            Status1::Frozen,
            Status1::Asleep { turns: 3 },
        ] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            battle.player.set_status1(status);
            let volatiles = Volatiles {
                confusion_turns: 3,
                focus_energy: true,
                charge_timer: 2,
                defense_curl: true,
                flinched: true,
                yawn_turns: 1,
                ..Volatiles::default()
            };
            *battle.player.volatiles_mut() = volatiles;
            let mut events = Vec::new();

            battle.execute_refresh_move(true, MoveId::REFRESH, &mut events);

            assert_eq!(battle.player.volatiles(), volatiles, "{status:?}");
            assert_eq!(events.len(), 1);
        }
    }

    #[test]
    fn a_healthy_asleep_or_frozen_user_fails_and_keeps_its_status() {
        for status in [
            Status1::Healthy,
            Status1::Frozen,
            Status1::Asleep { turns: 3 },
        ] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            battle.enemy.set_status1(status);
            let before = battle.enemy.clone();
            let player = battle.player.clone();
            let mut events = Vec::new();

            battle.execute_refresh_move(false, MoveId::REFRESH, &mut events);

            assert_eq!(battle.enemy, before, "{status:?}");
            assert_eq!(battle.player, player, "{status:?}");
            assert_eq!(
                events,
                [BattleEvent::ButItFailed {
                    by_player: false,
                    move_id: MoveId::REFRESH
                }],
                "{status:?}"
            );
        }
    }

    #[test]
    fn the_cure_lands_the_move_and_the_failure_does_not() {
        assert_eq!(
            last_landed_from(
                &[BattleEvent::StatusNormal {
                    by_player: true,
                    move_id: MoveId::REFRESH
                }],
                MoveId::REFRESH
            ),
            LastLandedMove::Move(MoveId::REFRESH)
        );
        assert_eq!(
            last_landed_from(
                &[BattleEvent::ButItFailed {
                    by_player: true,
                    move_id: MoveId::REFRESH
                }],
                MoveId::REFRESH
            ),
            LastLandedMove::Unavailable
        );
    }

    #[test]
    fn the_registered_pipeline_executes_without_a_draw() {
        let dex = Dex::new();
        let mut battle = battle(&dex);
        battle.player.set_status1(Status1::Poisoned);
        let mut events = Vec::new();

        battle
            .execute_move(true, MoveId::REFRESH, &mut NoDrawRng, &mut events)
            .unwrap();

        assert_eq!(battle.player.status1(), Status1::Healthy);
    }
}
