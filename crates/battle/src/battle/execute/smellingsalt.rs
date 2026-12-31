//! `SmellingSalt` (`BattleScript_EffectSmellingsalt`,
//! `data/battle_scripts_1.s:2268`-`:2275`) with the
//! `MOVE_EFFECT_REMOVE_PARALYSIS` arm of `SetMoveEffect`
//! (`src/battle_script_commands.c:2822`-`:2838`).
//!
//! The script reads the target's paralysis before the hit and hands
//! `Cmd_damagecalc` a damage multiplier of two, never a changed base power.
//! The certain cure then runs through `Cmd_seteffectwithchance`
//! (`:2908`-`:2930`), which spends no draw on an effective hit, whether the
//! target is paralysed, healthy or killed by the damage. A landed immunity or
//! ability block carries `MOVE_RESULT_NO_EFFECT`, so that command falls to its
//! chance branch and spends one discarded draw; an accuracy miss never reaches
//! it. Substitute, which the script routes to the plain hit, is outside this
//! battle model.
//!
//! The script's two values are written at its entry, before `attackcanceler`
//! (`Battle::prepare_move_script`), and `jumptocalledmove` clears neither
//! (`battle_script_commands.c:5743`-`:5751`), so a disobedient battler's
//! replacement move inherits the multiplier and the cure through
//! `Battle::script_carry`; see [`crate::hit::spend_effect_chance_draw_carrying`]
//! for which replacements keep the cure.

use assets::{MoveEffect, MoveId};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{
    accuracy_roll, classify_accuracy_failure, damage_core_with_multiplier, HitOutcome,
    ScriptedDamage,
};
use crate::move_gate::ensure_resolvable_effect;
use crate::secondary::spend_effect_chance_draw;

use super::pipelines::hit_failure_event;
use super::{Battle, BattleEvent};

/// `sDMG_MULTIPLIER` for a paralysed target (`data/battle_scripts_1.s:2274`).
const PARALYSED_DAMAGE_MULTIPLIER: u32 = 2;

/// Whether `effect` uses [`Battle::execute_smellingsalt_move`].
pub(super) fn is_smellingsalt_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::SMELLINGSALT
}

/// Validates move lookup, the `SmellingSalt` effect, a damaging power and a
/// combat type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_smellingsalt_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

impl Battle {
    /// Runs the `SmellingSalt` script after the shared canceller and PP steps.
    ///
    /// Draws accuracy, then the critical-hit and variance draws of a landed
    /// hit; a landed immunity adds one discarded chance draw, and the cure
    /// itself draws nothing. Emits [`BattleEvent::TargetParalysisCured`] only
    /// for a target that was paralysed, took an effective hit and survived it.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_smellingsalt_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let power = self.script_base_power(move_id)?;
        let (attacker, defender) = self.battlers(attacker_is_player);
        let multiplier = if defender.status1().is_paralysed() {
            PARALYSED_DAMAGE_MULTIPLIER
        } else {
            1
        };
        if !accuracy_roll(&self.dex, move_id, attacker, defender, rng)? {
            let block = classify_accuracy_failure(&self.dex, move_id, defender)?;
            events.push(hit_failure_event(block, attacker_is_player, move_id));
            return Ok(());
        }
        let outcome = damage_core_with_multiplier(
            &self.dex,
            move_id,
            ScriptedDamage { power, multiplier },
            attacker,
            defender,
            self.is_first_battle(),
            rng,
        )?;
        match outcome {
            HitOutcome::Hit {
                damage,
                is_critical,
            } => {
                let hp_lost = self.apply_damage_to_target(attacker_is_player, damage);
                events.push(BattleEvent::Hit {
                    by_player: attacker_is_player,
                    move_id,
                    damage: hp_lost,
                    is_critical,
                });
                self.push_type_effectiveness(attacker_is_player, move_id, events);
                self.cure_surviving_target(attacker_is_player, move_id, events);
                self.settle_faint(!attacker_is_player, events);
            }
            HitOutcome::Absorbed { .. } | HitOutcome::FlashFireBlocked { .. } => {
                unreachable!("SmellingSalt is Normal-typed, which no absorbing ability matches")
            }
            HitOutcome::Miss
            | HitOutcome::NoEffect
            | HitOutcome::LevitateBlocked
            | HitOutcome::WonderGuardBlocked => {
                spend_effect_chance_draw(
                    &self.dex,
                    move_id,
                    self.battlers(attacker_is_player).0.ability(),
                    false,
                    self.battlers(attacker_is_player).1,
                    rng,
                )?;
                events.push(hit_failure_event(outcome, attacker_is_player, move_id));
            }
        }
        Ok(())
    }

    /// `MOVE_EFFECT_REMOVE_PARALYSIS`; `SetMoveEffect` rejects a target with
    /// no HP before reaching the arm (`battle_script_commands.c:2261`-`:2264`).
    pub(in crate::battle) fn cure_surviving_target(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let target = self.battler_mut(!attacker_is_player);
        if target.is_fainted() || !target.status1().is_paralysed() {
            return;
        }
        target.set_status1(crate::status1::Status1::Healthy);
        events.push(BattleEvent::TargetParalysisCured {
            by_player: attacker_is_player,
            move_id,
        });
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveId, SpeciesId};

    use super::ensure_resolvable;
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::hit::ScriptCarry;
    use crate::pokemon::BattlePokemon;
    use crate::status1::Status1;

    /// Replays a fixed script and counts the draws taken.
    struct ScriptedRng {
        values: Vec<u16>,
        drawn: usize,
    }

    impl ScriptedRng {
        fn new(values: &[u16]) -> Self {
            Self {
                values: values.to_vec(),
                drawn: 0,
            }
        }

        fn assert_exhausted(&self) {
            assert_eq!(self.drawn, self.values.len(), "draws taken");
        }
    }

    impl BattleRng for ScriptedRng {
        fn next_u16(&mut self) -> u16 {
            let value = self.values[self.drawn];
            self.drawn += 1;
            value
        }
    }

    fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
        BattlePokemon::new(
            dex,
            species,
            level,
            fixed_ivs(255),
            0,
            vec![MoveId::SMELLING_SALT],
        )
        .expect("dex-resident")
    }

    fn battle(first_battle: bool, player: Status1, enemy: Status1) -> Battle {
        let dex = Dex::new();
        let mut player_mon = mon(&dex, SpeciesId::RATTATA, 30);
        let mut enemy_mon = mon(&dex, SpeciesId::ZIGZAGOON, 20);
        player_mon.set_status1(player);
        enemy_mon.set_status1(enemy);
        Battle::new(
            dex,
            player_mon,
            enemy_mon,
            first_battle,
            &mut ScriptedRng::new(&[0, 0]),
        )
        .unwrap()
    }

    fn cure(by_player: bool) -> BattleEvent {
        BattleEvent::TargetParalysisCured {
            by_player,
            move_id: MoveId::SMELLING_SALT,
        }
    }

    #[test]
    fn the_enemy_as_user_cures_only_the_player() {
        let mut battle = battle(false, Status1::Paralysed, Status1::Paralysed);
        let mut rng = ScriptedRng::new(&[0, 1, 0]);
        let mut events = Vec::new();

        battle
            .execute_smellingsalt_move(false, MoveId::SMELLING_SALT, &mut rng, &mut events)
            .unwrap();

        assert_eq!(battle.player.status1(), Status1::Healthy);
        assert_eq!(battle.enemy.status1(), Status1::Paralysed);
        assert!(events.contains(&cure(false)), "{events:?}");
        assert!(!events.contains(&cure(true)), "{events:?}");
        rng.assert_exhausted();
    }

    #[test]
    fn a_first_battle_skips_the_critical_draw_on_every_path() {
        for (script, enemy_species) in [
            (&[0, 0][..], SpeciesId::ZIGZAGOON),
            (&[0, 0, 37][..], SpeciesId::GASTLY),
            (&[99][..], SpeciesId::ZIGZAGOON),
        ] {
            let mut battle = battle(true, Status1::Healthy, Status1::Paralysed);
            battle.enemy = mon(&battle.dex.clone(), enemy_species, 20);
            battle.enemy.set_status1(Status1::Paralysed);
            battle.player.stages_mut().accuracy = crate::stat_stage::StatStage::new(-1).unwrap();
            let mut rng = ScriptedRng::new(script);

            battle
                .execute_smellingsalt_move(true, MoveId::SMELLING_SALT, &mut rng, &mut Vec::new())
                .unwrap();

            rng.assert_exhausted();
        }
    }

    #[test]
    fn a_target_with_no_hp_is_not_cured() {
        let mut battle = battle(false, Status1::Healthy, Status1::Paralysed);
        battle.enemy.apply_damage(battle.enemy.current_hp());
        let mut events = Vec::new();

        battle.cure_surviving_target(true, MoveId::SMELLING_SALT, &mut events);

        assert_eq!(battle.enemy.status1(), Status1::Paralysed);
        assert!(events.is_empty());
    }

    #[test]
    fn a_target_with_another_primary_status_is_not_cured() {
        for status in [Status1::Poisoned, Status1::Burned, Status1::Healthy] {
            let mut battle = battle(false, Status1::Healthy, status);
            let mut events = Vec::new();

            battle.cure_surviving_target(true, MoveId::SMELLING_SALT, &mut events);

            assert_eq!(battle.enemy.status1(), status);
            assert!(events.is_empty());
        }
    }

    #[test]
    fn the_script_entry_carries_its_multiplier_and_cure_until_the_action_ends() {
        let mut battle = battle(false, Status1::Healthy, Status1::Paralysed);
        let mut rng = ScriptedRng::new(&[0; 8]);

        battle
            .prepare_move_script(true, MoveId::SMELLING_SALT)
            .unwrap();
        assert_eq!(
            battle.script_carry,
            ScriptCarry {
                multiplier: 2,
                certain_paralysis_cure: true,
                certain_recoil: None,
            }
        );

        battle
            .act(
                true,
                MoveId::SMELLING_SALT,
                Some(0),
                &mut rng,
                &mut Vec::new(),
            )
            .unwrap();
        assert_eq!(battle.script_carry, ScriptCarry::default());

        battle.enemy.set_status1(Status1::Healthy);
        battle
            .prepare_move_script(true, MoveId::SMELLING_SALT)
            .unwrap();
        assert_eq!(
            battle.script_carry,
            ScriptCarry {
                multiplier: 1,
                certain_paralysis_cure: true,
                certain_recoil: None,
            },
            "a target that is not paralysed gets the cure byte but no multiplier"
        );
    }

    #[test]
    fn only_the_smellingsalt_effect_is_resolvable() {
        let dex = Dex::new();

        assert_eq!(ensure_resolvable(&dex, MoveId::SMELLING_SALT), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::TACKLE),
            Err(BattleError::UnsupportedMoveEffect(MoveId::TACKLE))
        );
    }
}
