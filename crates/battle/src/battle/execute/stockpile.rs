//! Stockpile (`BattleScript_EffectStockpile`, `data/battle_scripts_1.s:2083`-
//! `:2092`) with `Cmd_stockpile` (`src/battle_script_commands.c:6850`-
//! `:6866`).
//!
//! The script has no accuracy check and this generation's command raises no
//! stat stage, so neither outcome draws from the RNG. Snatch, which would
//! redirect the move at `Cmd_attackcanceler`, is outside this battle model.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent, BattlerSide};

/// Whether `effect` uses [`Battle::execute_stockpile_move`].
pub(super) fn is_stockpile_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::STOCKPILE
}

/// Validates move lookup, the Stockpile effect and combat type; consumes no
/// RNG. Returns `Ok(())` for a Stockpile move and the first [`BattleError`]
/// otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_stockpile_effect)
}

impl Battle {
    /// Runs the Stockpile script after the shared canceller and PP steps.
    /// Draws nothing from the RNG and leaves every other battler field alone.
    pub(super) fn execute_stockpile_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let state =
            &mut self.battler_states[BattlerSide::from_is_player(attacker_is_player).index()];
        events.push(match state.try_stockpile() {
            Some(count) => BattleEvent::Stockpiled {
                by_player: attacker_is_player,
                move_id,
                count,
            },
            None => BattleEvent::CantStockpile {
                by_player: attacker_is_player,
                move_id,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveId, SpeciesId};

    use super::super::last_landed_from;
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent, BattlerSide, BattlerState, LastLandedMove};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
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
            panic!("Stockpile drew from the RNG");
        }
    }

    fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
        BattlePokemon::new(
            dex,
            species,
            level,
            fixed_ivs(255),
            0,
            vec![MoveId::STOCKPILE],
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

    fn counted(by_player: bool, count: u8) -> BattleEvent {
        BattleEvent::Stockpiled {
            by_player,
            move_id: MoveId::STOCKPILE,
            count,
        }
    }

    fn capped(by_player: bool) -> BattleEvent {
        BattleEvent::CantStockpile {
            by_player,
            move_id: MoveId::STOCKPILE,
        }
    }

    #[test]
    fn a_fresh_occupant_and_a_battle_start_hold_no_stockpile() {
        assert_eq!(BattlerState::default().stockpile_count(), 0);
        assert_eq!(BattlerState::initial_lead().stockpile_count(), 0);
        assert_eq!(
            BattlerState::at_battle_start(assets::AbilityId::TRACE).stockpile_count(),
            0
        );
        assert_eq!(
            BattlerState::after_switch_in(assets::AbilityId::TRUANT).stockpile_count(),
            0
        );
    }

    #[test]
    fn four_uses_count_to_three_and_cap_for_either_side() {
        for by_player in [true, false] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            let side = BattlerSide::from_is_player(by_player);
            let other = BattlerSide::from_is_player(!by_player);
            let player = battle.player.clone();
            let enemy = battle.enemy.clone();

            for expected in [
                counted(by_player, 1),
                counted(by_player, 2),
                counted(by_player, 3),
                capped(by_player),
                capped(by_player),
            ] {
                let mut events = Vec::new();
                battle.execute_stockpile_move(by_player, MoveId::STOCKPILE, &mut events);
                assert_eq!(events, [expected], "{by_player}");
            }

            assert_eq!(battle.battler_state(side).stockpile_count(), 3);
            assert_eq!(battle.battler_state(other).stockpile_count(), 0);
            assert_eq!(battle.player, player);
            assert_eq!(battle.enemy, enemy);
        }
    }

    #[test]
    fn only_the_cap_marks_the_move_unsuccessful() {
        for (event, landed) in [
            (counted(true, 1), LastLandedMove::Move(MoveId::STOCKPILE)),
            (counted(true, 3), LastLandedMove::Move(MoveId::STOCKPILE)),
            (capped(true), LastLandedMove::Unavailable),
        ] {
            assert_eq!(last_landed_from(&[event], MoveId::STOCKPILE), landed);
        }
    }

    #[test]
    fn the_registered_pipeline_executes_without_a_draw_and_records_history() {
        for by_player in [true, false] {
            let dex = Dex::new();
            let mut battle = battle(&dex);
            let side = BattlerSide::from_is_player(by_player);

            for (use_number, landed) in [
                (1, LastLandedMove::Move(MoveId::STOCKPILE)),
                (2, LastLandedMove::Move(MoveId::STOCKPILE)),
                (3, LastLandedMove::Move(MoveId::STOCKPILE)),
                (4, LastLandedMove::Unavailable),
            ] {
                let mut events = Vec::new();
                battle
                    .execute_move(by_player, MoveId::STOCKPILE, &mut NoDrawRng, &mut events)
                    .unwrap();

                assert_eq!(
                    battle.battler_state(side).last_landed_move(),
                    landed,
                    "{by_player} use {use_number}"
                );
                assert_eq!(battle.battler_state(side).last_hitter(), Some(side));
            }
            assert_eq!(battle.battler_state(side).stockpile_count(), 3);
        }
    }
}
