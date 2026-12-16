//! The two field sports share one upstream script
//! (`BattleScript_EffectMudSport` and `BattleScript_EffectWaterSport`, the
//! labels on the same lines, `data/battle_scripts_1.s:2628`-`:2638`) and one
//! command, `Cmd_settypebasedhalvers` (`src/battle_script_commands.c:9758`-
//! `:9785`).
//!
//! The script has no accuracy check, so neither outcome draws from the RNG.
//! The command checks only the **user's** own status bit for the running
//! move's sport (`STATUS3_MUDSPORT` for Mud Sport, `STATUS3_WATERSPORT` for
//! Water Sport): an unflagged user gains it and the move succeeds, a flagged
//! user jumps to `BattleScript_ButItFailed` (PP was already spent by
//! `ppreduce`). The other battler's flag never blocks the move, and the two
//! sports' bits are independent.
//!
//! The power halving these flags drive lives in the damage path
//! ([`crate::volatile::field_sport_halves_power`], consulted by
//! `hit::damage_input`), where upstream's `CalculateBaseDamage` does it. The
//! script's animation and message timing commands are not modelled.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_mud_sport_move`].
pub(super) fn is_mud_sport_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::MUD_SPORT
}

/// Whether `effect` uses [`Battle::execute_water_sport_move`].
pub(super) fn is_water_sport_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::WATER_SPORT
}

/// Validates move lookup, the Mud Sport effect and combat type; consumes no
/// RNG. Returns `Ok(())` for a Mud Sport move and the first [`BattleError`]
/// otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_mud_sport_effect)
}

/// Validates move lookup, the Water Sport effect and combat type; consumes no
/// RNG. Returns `Ok(())` for a Water Sport move and the first [`BattleError`]
/// otherwise.
pub(super) fn ensure_water_sport_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_water_sport_effect)
}

impl Battle {
    /// Runs the Mud Sport script after the shared canceller and PP steps.
    /// An unflagged user gains the flag and reports
    /// [`BattleEvent::ElectricityWeakened`]; a flagged user reports
    /// [`BattleEvent::ButItFailed`]. Draws nothing from the RNG and leaves
    /// every other battler field, including the opponent's flag, alone.
    pub(super) fn execute_mud_sport_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let first = self
            .battler_mut(attacker_is_player)
            .volatiles_mut()
            .activate_mud_sport();
        events.push(if first {
            BattleEvent::ElectricityWeakened {
                by_player: attacker_is_player,
                move_id,
            }
        } else {
            BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            }
        });
    }

    /// Runs the Water Sport script after the shared canceller and PP steps.
    /// An unflagged user gains `STATUS3_WATERSPORT` and reports
    /// [`BattleEvent::FireWeakened`]; a flagged user reports
    /// [`BattleEvent::ButItFailed`]. Draws nothing from the RNG and leaves
    /// every other battler field, including the opponent's flag and the
    /// user's own Mud Sport flag, alone.
    pub(super) fn execute_water_sport_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let first = self
            .battler_mut(attacker_is_player)
            .volatiles_mut()
            .activate_water_sport();
        events.push(if first {
            BattleEvent::FireWeakened {
                by_player: attacker_is_player,
                move_id,
            }
        } else {
            BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveId, SpeciesId};

    use super::super::last_landed_from;
    use super::{
        ensure_resolvable, ensure_water_sport_resolvable, is_mud_sport_effect,
        is_water_sport_effect,
    };
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent, LastLandedMove};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::BattlePokemon;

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
            panic!("Mud Sport drew from the RNG");
        }
    }

    fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
        BattlePokemon::new(dex, species, 50, fixed_ivs(255), 0, vec![MoveId::MUD_SPORT])
            .expect("dex-resident")
    }

    fn battle(dex: &Dex) -> Battle {
        Battle::new(
            dex.clone(),
            mon(dex, SpeciesId::RATTATA),
            mon(dex, SpeciesId::ZIGZAGOON),
            false,
            &mut ZeroRng,
        )
        .unwrap()
    }

    #[test]
    fn only_effect_201_is_a_mud_sport_effect() {
        let dex = Dex::new();
        assert!(is_mud_sport_effect(
            dex.move_data(MoveId::MUD_SPORT).unwrap().effect
        ));
        assert!(ensure_resolvable(&dex, MoveId::MUD_SPORT).is_ok());
        assert!(!is_mud_sport_effect(
            dex.move_data(MoveId::WATER_SPORT).unwrap().effect
        ));
        assert!(matches!(
            ensure_resolvable(&dex, MoveId::WATER_SPORT),
            Err(BattleError::UnsupportedMoveEffect(MoveId::WATER_SPORT))
        ));
    }

    #[test]
    fn only_effect_210_is_a_water_sport_effect() {
        let dex = Dex::new();
        assert!(is_water_sport_effect(
            dex.move_data(MoveId::WATER_SPORT).unwrap().effect
        ));
        assert!(ensure_water_sport_resolvable(&dex, MoveId::WATER_SPORT).is_ok());
        assert!(!is_water_sport_effect(
            dex.move_data(MoveId::MUD_SPORT).unwrap().effect
        ));
        assert!(matches!(
            ensure_water_sport_resolvable(&dex, MoveId::MUD_SPORT),
            Err(BattleError::UnsupportedMoveEffect(MoveId::MUD_SPORT))
        ));
    }

    fn water_battle(dex: &Dex) -> Battle {
        let water_mon = |species| {
            BattlePokemon::new(
                dex,
                species,
                50,
                fixed_ivs(255),
                0,
                vec![MoveId::WATER_SPORT],
            )
            .expect("dex-resident")
        };
        Battle::new(
            dex.clone(),
            water_mon(SpeciesId::RATTATA),
            water_mon(SpeciesId::ZIGZAGOON),
            false,
            &mut ZeroRng,
        )
        .unwrap()
    }

    #[test]
    fn water_sports_first_use_flags_only_the_user_and_a_repeat_fails() {
        for user_is_player in [true, false] {
            let dex = Dex::new();
            let mut battle = water_battle(&dex);
            let mut events = Vec::new();

            for _ in 0..2 {
                battle
                    .execute_move(
                        user_is_player,
                        MoveId::WATER_SPORT,
                        &mut NoDrawRng,
                        &mut events,
                    )
                    .unwrap();
            }

            assert_eq!(
                events,
                [
                    BattleEvent::FireWeakened {
                        by_player: user_is_player,
                        move_id: MoveId::WATER_SPORT
                    },
                    BattleEvent::ButItFailed {
                        by_player: user_is_player,
                        move_id: MoveId::WATER_SPORT
                    },
                ]
            );
            assert!(battle.battlers(user_is_player).0.volatiles().water_sport);
            assert!(!battle.battlers(user_is_player).0.volatiles().mud_sport);
            assert!(!battle.battlers(user_is_player).1.volatiles().water_sport);
        }
    }

    #[test]
    fn a_faint_clears_water_sport_and_leaves_the_opponents_flag() {
        for fainted_is_player in [true, false] {
            let dex = Dex::new();
            let mut battle = water_battle(&dex);
            battle.player.volatiles_mut().activate_water_sport();
            battle.enemy.volatiles_mut().activate_water_sport();
            let fainted = if fainted_is_player {
                &mut battle.player
            } else {
                &mut battle.enemy
            };
            fainted.apply_damage(u32::MAX);
            let mut events = Vec::new();

            battle.settle_faint(fainted_is_player, &mut events);

            assert!(!battle.battlers(fainted_is_player).0.volatiles().water_sport);
            assert!(battle.battlers(fainted_is_player).1.volatiles().water_sport);
        }
    }

    #[test]
    fn the_first_use_flags_only_the_user_and_a_repeat_fails() {
        for user_is_player in [true, false] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            let mut events = Vec::new();

            battle
                .execute_move(
                    user_is_player,
                    MoveId::MUD_SPORT,
                    &mut NoDrawRng,
                    &mut events,
                )
                .unwrap();
            battle
                .execute_move(
                    user_is_player,
                    MoveId::MUD_SPORT,
                    &mut NoDrawRng,
                    &mut events,
                )
                .unwrap();

            assert_eq!(
                events,
                [
                    BattleEvent::ElectricityWeakened {
                        by_player: user_is_player,
                        move_id: MoveId::MUD_SPORT
                    },
                    BattleEvent::ButItFailed {
                        by_player: user_is_player,
                        move_id: MoveId::MUD_SPORT
                    },
                ]
            );
            assert!(battle.battlers(user_is_player).0.volatiles().mud_sport);
            assert!(!battle.battlers(user_is_player).1.volatiles().mud_sport);
        }
    }

    #[test]
    fn a_faint_clears_the_flag_and_leaves_the_opponents() {
        for fainted_is_player in [true, false] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            battle.player.volatiles_mut().activate_mud_sport();
            battle.enemy.volatiles_mut().activate_mud_sport();
            let fainted = if fainted_is_player {
                &mut battle.player
            } else {
                &mut battle.enemy
            };
            fainted.apply_damage(u32::MAX);
            let mut events = Vec::new();

            battle.settle_faint(fainted_is_player, &mut events);

            assert!(!battle.battlers(fainted_is_player).0.volatiles().mud_sport);
            assert!(battle.battlers(fainted_is_player).1.volatiles().mud_sport);
        }
    }

    #[test]
    fn the_success_lands_the_move_and_the_failure_does_not() {
        let success = [BattleEvent::ElectricityWeakened {
            by_player: true,
            move_id: MoveId::MUD_SPORT,
        }];
        let failure = [BattleEvent::ButItFailed {
            by_player: true,
            move_id: MoveId::MUD_SPORT,
        }];
        assert_eq!(
            last_landed_from(&success, MoveId::MUD_SPORT),
            LastLandedMove::Move(MoveId::MUD_SPORT)
        );
        assert_eq!(
            last_landed_from(&failure, MoveId::MUD_SPORT),
            LastLandedMove::Unavailable
        );
    }
}
