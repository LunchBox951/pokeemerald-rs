//! Adapter for `BattleScript_EffectWillOWisp` (`data/battle_scripts_1.s:2174-2189`):
//! applies the outcome [`crate::burn_move`] resolves.

use assets::{AbilityId, MoveId};

use crate::burn_move::{resolve_burn_move, BurnMoveOutcome};
use crate::damage::BattleRng;
use crate::error::BattleError;
use crate::hit::HitOutcome;
use crate::status1::Status1;

use super::{Battle, BattleEvent};

impl Battle {
    /// Executes one direct burn move. Guards, a miss and an absorption leave
    /// the target unburned; PP was already spent by the action machinery, as
    /// for every other move that fails inside its own script.
    pub(super) fn execute_burn_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_burn_move(&self.dex, move_id, attacker, defender, rng)?
        };
        let by_player = attacker_is_player;

        match outcome {
            BurnMoveOutcome::AlreadyBurned => {
                events.push(BattleEvent::AlreadyBurned { by_player, move_id });
            }
            BurnMoveOutcome::TypeProtected => {
                events.push(BattleEvent::NoEffect { by_player, move_id });
            }
            BurnMoveOutcome::WaterVeilProtected => {
                events.push(BattleEvent::WaterVeilProtected { by_player, move_id });
            }
            BurnMoveOutcome::AlreadyStatused => {
                events.push(BattleEvent::ButItFailed { by_player, move_id });
            }
            BurnMoveOutcome::Miss => {
                events.push(BattleEvent::Missed { by_player, move_id });
            }
            BurnMoveOutcome::FlashFireBlocked { first_activation } => {
                self.apply_absorbing_ability(
                    attacker_is_player,
                    move_id,
                    HitOutcome::FlashFireBlocked { first_activation },
                    events,
                );
            }
            BurnMoveOutcome::Applied => {
                let defender = self.battler_mut(!attacker_is_player);
                defender.set_status1(Status1::Burned);
                let defender_ability = defender.ability();
                events.push(BattleEvent::Burned { by_player, move_id });
                // `MOVEEND_SYNCHRONIZE_TARGET` re-enters the status write for
                // the attacker once; the reflection draws nothing and never
                // reflects again (`src/battle_util.c:2971-2986`).
                if defender_ability == AbilityId::SYNCHRONIZE {
                    self.reflect_synchronize_burn(attacker_is_player, move_id, events);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use assets::{AbilityId, SpeciesId};

    use super::*;
    use crate::battle::trainer::fixed_ivs;
    use crate::dex::Dex;
    use crate::pokemon::BattlePokemon;
    use crate::script_rng::SequenceRng;

    fn battle(enemy: impl FnOnce(&mut BattlePokemon)) -> Battle {
        let dex = Dex::new();
        let build = |species| {
            BattlePokemon::new(
                &dex,
                species,
                50,
                fixed_ivs(31),
                0,
                vec![MoveId::WILL_O_WISP],
            )
            .unwrap()
        };
        let mut battle = Battle::new(
            Dex::new(),
            build(SpeciesId::RATTATA),
            build(SpeciesId::PORYGON),
            false,
            None,
            &mut SequenceRng::new([0, 0, 0]),
        )
        .unwrap();
        // `Battle::new` clears a Trace copy on entry, so the foe is shaped
        // after construction.
        enemy(&mut battle.enemy);
        battle
    }

    fn run(battle: &mut Battle, script: &[u16]) -> (Vec<BattleEvent>, usize) {
        let mut events = Vec::new();
        let mut rng = SequenceRng::new(script.iter().copied());
        battle
            .execute_burn_move(true, MoveId::WILL_O_WISP, &mut rng, &mut events)
            .unwrap();
        (events, rng.draws())
    }

    /// A guard exit neither sets nor clears the Flash Fire latch: a holder
    /// that already activated stays activated and reports nothing.
    #[test]
    fn a_guard_exit_leaves_an_existing_flash_fire_latch_alone() {
        for status in [Status1::Burned, Status1::Poisoned] {
            let mut battle = battle(|foe| {
                foe.trace_ability(AbilityId::FLASH_FIRE);
                foe.volatiles_mut().activate_flash_fire();
                foe.set_status1(status);
            });
            let (events, draws) = run(&mut battle, &[]);
            assert_eq!(events.len(), 1, "{status:?}: {events:?}");
            assert!(!matches!(events[0], BattleEvent::FlashFireAbsorbed { .. }));
            assert_eq!(draws, 0);
            assert!(battle.enemy().volatiles().flash_fire, "{status:?}");
            assert_eq!(battle.enemy().status1(), status);
        }
    }

    /// An absorbed attempt changes nothing but the latch.
    #[test]
    fn an_absorbed_attempt_burns_nobody_and_reflects_nothing() {
        let mut battle = battle(|foe| foe.trace_ability(AbilityId::FLASH_FIRE));
        let before_hp = battle.enemy().current_hp();
        let (events, draws) = run(&mut battle, &[0]);
        assert_eq!(
            events,
            vec![BattleEvent::FlashFireAbsorbed {
                by_player: true,
                move_id: MoveId::WILL_O_WISP,
                boosted: true,
            }]
        );
        assert_eq!(draws, 1);
        assert_eq!(battle.enemy().status1(), Status1::Healthy);
        assert_eq!(battle.enemy().current_hp(), before_hp);
        assert_eq!(battle.player().status1(), Status1::Healthy);
        assert!(battle.enemy().volatiles().flash_fire);
    }
}
