//! Stateful adapters for drain, fixed-damage, multi-hit, flag, and Defense
//! Curl move resolution.

use assets::{Effectiveness, MoveId};

use crate::damage::{aggregate_type_effectiveness_for, apply_damage_roll, BattleRng, STRUGGLE};
use crate::defense_curl::{resolve_defense_curl_move, DefenseCurlOutcome};
use crate::drain::{resolve_drain, resolve_drain_move_at_power};
use crate::error::BattleError;
use crate::fixed_damage::{
    resolve_endeavor_move_carrying, resolve_fixed_damage_move_carrying, EndeavorOutcome,
};
use crate::flag_move::{resolve_flag_move, FlagMoveOutcome};
use crate::hit::{damage_before_roll_with_power, HitOutcome, ScriptedDamage};
use crate::multi_hit::{resolve_multi_hit, spend_multi_hit_effect_chance_draw, MultiHitAdmission};
use crate::stat_change::set_stage;

use super::{Battle, BattleEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MultiHitConclusion {
    HitLimitReached,
    AttackerFaintedSkipHitCount,
    TargetFaintedReportHitCount,
    AttackerAsleepReportHitCount,
    TargetImmune,
    TargetLevitateBlocked,
    TargetWonderGuardBlocked,
}

impl MultiHitConclusion {
    const fn reports_hit_count(self) -> bool {
        matches!(
            self,
            Self::HitLimitReached
                | Self::TargetFaintedReportHitCount
                | Self::AttackerAsleepReportHitCount
        )
    }

    const fn permits_secondary_effect(self) -> bool {
        !matches!(
            self,
            Self::TargetImmune | Self::TargetLevitateBlocked | Self::TargetWonderGuardBlocked
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MultiHitResult {
    hits_landed: u8,
    conclusion: MultiHitConclusion,
}

impl Battle {
    /// Applies damage, transfers the HP lost, then settles drain-specific faints.
    pub(in crate::battle) fn execute_drain_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let power = self.script_base_power(move_id)?;
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_drain_move_at_power(
                &self.dex,
                move_id,
                ScriptedDamage {
                    power,
                    multiplier: self.script_carry.multiplier,
                },
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?
        };

        let HitOutcome::Hit {
            damage,
            is_critical,
        } = outcome
        else {
            events.push(hit_failure_event(outcome, attacker_is_player, move_id));
            return Ok(());
        };

        let target_hp_lost = self.apply_damage_to_target(attacker_is_player, damage);
        events.push(BattleEvent::Hit {
            by_player: attacker_is_player,
            move_id,
            damage: target_hp_lost,
            is_critical,
        });
        self.push_type_effectiveness(attacker_is_player, move_id, events);

        let target_ability = self.battlers(attacker_is_player).1.ability();
        if let Some(drain) = resolve_drain(target_hp_lost, target_ability) {
            self.apply_drain_to_attacker(attacker_is_player, move_id, drain, events);
        }

        self.settle_drain_faints(attacker_is_player, events);
        Ok(())
    }

    fn apply_drain_to_attacker(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        drain: crate::drain::DrainOutcome,
        events: &mut Vec<BattleEvent>,
    ) {
        let attacker = if attacker_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if drain.inverted {
            let hp_lost = drain.amount.min(attacker.current_hp());
            attacker.apply_damage(hp_lost);
            events.push(BattleEvent::LiquidOoze {
                by_player: attacker_is_player,
                move_id,
                damage: hp_lost,
            });
        } else {
            let hp_before_drain = attacker.current_hp();
            attacker.heal_hp(drain.amount);
            let hp_gained = attacker.current_hp().saturating_sub(hp_before_drain);
            events.push(BattleEvent::Drained {
                by_player: attacker_is_player,
                move_id,
                healed: hp_gained,
            });
        }
    }

    fn settle_drain_faints(&mut self, attacker_is_player: bool, events: &mut Vec<BattleEvent>) {
        let (attacker_fainted, target_fainted) = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            (attacker.is_fainted(), defender.is_fainted())
        };

        // The drain script reports attacker then target
        // (`data/battle_scripts_1.s:358`-`:359`); neither report decides
        // `gBattleOutcome` or awards experience, which upstream defers to
        // `HandleFaintedMonActions` (`src/battle_script_commands.c:3950`-
        // `:3958`, and [`Battle::pass_turn`]).
        let faints_in_script_order = [
            (attacker_fainted, attacker_is_player),
            (target_fainted, !attacker_is_player),
        ];
        for (fainted, is_player) in faints_in_script_order {
            if fainted {
                events.push(BattleEvent::Fainted {
                    by_player: is_player,
                });
            }
        }
        for (fainted, is_player) in faints_in_script_order {
            if fainted {
                self.clear_fainted_battler_state(is_player);
            }
        }
    }

    /// Applies a fixed-damage outcome and settles the target's faint.
    pub(in crate::battle) fn execute_fixed_damage_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_fixed_damage_move_carrying(
                &self.dex,
                move_id,
                self.script_carry.has_certain_effect(),
                attacker,
                defender,
                rng,
            )?
        };

        self.apply_fixed_damage_outcome(attacker_is_player, move_id, outcome, events);
        Ok(())
    }

    /// Applies an Endeavor attempt. A failed HP check reports
    /// [`BattleEvent::ButItFailed`] (`BattleScript_ButItFailed`,
    /// `data/battle_scripts_1.s:2058`, reached from the jump at `:2483`); anything else shares the fixed-damage
    /// application.
    pub(in crate::battle) fn execute_endeavor_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_endeavor_move_carrying(
                &self.dex,
                move_id,
                self.script_carry.has_certain_effect(),
                attacker,
                defender,
                rng,
            )?
        };
        match outcome {
            EndeavorOutcome::FailedHpCheck => events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            }),
            EndeavorOutcome::Resolved(outcome) => {
                self.apply_fixed_damage_outcome(attacker_is_player, move_id, outcome, events);
            }
        }
        Ok(())
    }

    fn apply_fixed_damage_outcome(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        outcome: HitOutcome,
        events: &mut Vec<BattleEvent>,
    ) {
        let HitOutcome::Hit {
            damage,
            is_critical,
        } = outcome
        else {
            events.push(hit_failure_event(outcome, attacker_is_player, move_id));
            return;
        };

        let hp_lost = self.apply_damage_to_target(attacker_is_player, damage);
        events.push(BattleEvent::Hit {
            by_player: attacker_is_player,
            move_id,
            damage: hp_lost,
            is_critical,
        });
        // Upstream clears both effectiveness flags after `typecalc` for
        // fixed-damage moves (`data/battle_scripts_1.s:825`, `:1201`, `:1726`),
        // so no matchup line follows this hit.
        // The certain cure a replaced SmellingSalt left behind applies from
        // the same `seteffectwithchance` step, ahead of `tryfaintmon`.
        if self.script_carry.certain_paralysis_cure {
            self.cure_surviving_target(attacker_is_player, move_id, events);
        }
        // A replaced recoil script's certain recoil fires from that step too.
        if let Some(fraction) = self.script_carry.certain_recoil {
            self.apply_recoil(attacker_is_player, move_id, fraction, hp_lost, events);
        }
        self.settle_faint(!attacker_is_player, events);
    }

    /// Reports a super effective or not very effective matchup after a hit
    /// (`resultmessage`); neutral matchups and Struggle print nothing.
    pub(in crate::battle) fn push_type_effectiveness(
        &self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        if move_id == STRUGGLE {
            return;
        }
        let Some(move_type) = self
            .dex
            .move_data(move_id)
            .ok()
            .and_then(|data| data.move_type.battle_type())
        else {
            return;
        };
        let defender = self.battlers(attacker_is_player).1;
        let effectiveness = aggregate_type_effectiveness_for(
            move_type,
            defender.types(),
            defender.volatiles().foresight,
        );
        if matches!(
            effectiveness,
            Effectiveness::SuperEffective | Effectiveness::NotVeryEffective
        ) {
            events.push(BattleEvent::TypeEffectiveness {
                by_player: attacker_is_player,
                effectiveness,
            });
        }
    }

    /// Applies live HP between multi-hit attempts and settles the target's faint.
    pub(in crate::battle) fn execute_multi_hit_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let admission = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_multi_hit(&self.dex, move_id, attacker, defender, rng)?
        };
        let rolled = match admission {
            MultiHitAdmission::Failed(outcome) => {
                events.push(hit_failure_event(outcome, attacker_is_player, move_id));
                return Ok(());
            }
            MultiHitAdmission::Admitted { hit_limit } => hit_limit,
        };

        let result =
            self.apply_multi_hit_attempts(attacker_is_player, move_id, rolled, rng, events)?;
        if result.conclusion == MultiHitConclusion::TargetImmune {
            events.push(BattleEvent::NoEffect {
                by_player: attacker_is_player,
                move_id,
            });
        } else if result.conclusion == MultiHitConclusion::TargetLevitateBlocked {
            events.push(BattleEvent::LevitateBlocked {
                by_player: attacker_is_player,
                move_id,
            });
        } else if result.conclusion == MultiHitConclusion::TargetWonderGuardBlocked {
            events.push(BattleEvent::WonderGuardBlocked {
                by_player: attacker_is_player,
                move_id,
            });
        } else if result.conclusion.reports_hit_count() && result.hits_landed > 0 {
            self.push_type_effectiveness(attacker_is_player, move_id, events);
            events.push(BattleEvent::MultiHit {
                by_player: attacker_is_player,
                move_id,
                hits: result.hits_landed,
            });
        }

        let (attacker, defender) = self.battlers(attacker_is_player);
        // `script_carry`'s certain effect is not read here: each strike's
        // `movevaluescleanup` clears the byte before the move's own
        // `sMULTIHIT_EFFECT` is copied in (`data/battle_scripts_1.s:618`-`:619`).
        let secondary_effect = spend_multi_hit_effect_chance_draw(
            &self.dex,
            move_id,
            attacker.ability(),
            result.conclusion.permits_secondary_effect(),
            defender,
            rng,
        )?;
        // `seteffectwithchance` runs after the hit-count string and before
        // `tryfaintmon` (`data/battle_scripts_1.s:643`-`:655`);
        // `SetMoveEffect` refuses a target already at zero HP.
        let synchronize_reflection = self.apply_hit_secondary_effect(
            attacker_is_player,
            move_id,
            secondary_effect,
            rng,
            events,
        );
        self.settle_faint(!attacker_is_player, events);
        self.settle_synchronize_reflection(
            synchronize_reflection,
            attacker_is_player,
            move_id,
            events,
        );
        Ok(())
    }

    fn apply_multi_hit_attempts(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        hit_limit: u8,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<MultiHitResult, BattleError> {
        // Every strike's `damagecalc` reads the same `gDynamicBasePower`.
        let power = self.script_base_power(move_id)?;
        let mut hits_landed = 0;
        for _ in 0..hit_limit {
            let (attacker, defender) = self.battlers(attacker_is_player);
            if attacker.is_fainted() {
                return Ok(MultiHitResult {
                    hits_landed,
                    conclusion: MultiHitConclusion::AttackerFaintedSkipHitCount,
                });
            }
            if defender.is_fainted() {
                return Ok(MultiHitResult {
                    hits_landed,
                    conclusion: MultiHitConclusion::TargetFaintedReportHitCount,
                });
            }
            // A strike's contact ability can put the attacker to sleep; the
            // loop then stops without waking or printing the sleep message
            // (`data/battle_scripts_1.s:612`-`:616`).
            if attacker.status1().is_asleep() {
                return Ok(MultiHitResult {
                    hits_landed,
                    conclusion: MultiHitConclusion::AttackerAsleepReportHitCount,
                });
            }
            let raw_damage = damage_before_roll_with_power(
                &self.dex,
                move_id,
                power,
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?;
            let target_is_immune = raw_damage.damage == 0;
            if target_is_immune {
                let conclusion = if raw_damage.wonder_guard_blocked {
                    MultiHitConclusion::TargetWonderGuardBlocked
                } else if raw_damage.levitate_blocked {
                    MultiHitConclusion::TargetLevitateBlocked
                } else {
                    MultiHitConclusion::TargetImmune
                };
                return Ok(MultiHitResult {
                    hits_landed,
                    conclusion,
                });
            }
            let damage = apply_damage_roll(raw_damage.damage, rng);
            let hp_lost = self.apply_damage_to_target(attacker_is_player, damage);
            events.push(BattleEvent::Hit {
                by_player: attacker_is_player,
                move_id,
                damage: hp_lost,
                is_critical: raw_damage.is_critical,
            });
            hits_landed += 1;
            self.apply_contact_abilities(attacker_is_player, move_id, rng, events)?;
        }
        Ok(MultiHitResult {
            hits_landed,
            conclusion: MultiHitConclusion::HitLimitReached,
        })
    }

    /// Applies a flag move to its user and records the result.
    pub(in crate::battle) fn execute_flag_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let attacker = self.battlers(attacker_is_player).0;
            resolve_flag_move(&self.dex, move_id, attacker)?
        };
        let attacker = if attacker_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        let by_player = attacker_is_player;
        events.push(match outcome {
            FlagMoveOutcome::NothingHappened => BattleEvent::NothingHappened { by_player, move_id },
            FlagMoveOutcome::Failed => BattleEvent::ButItFailed { by_player, move_id },
            FlagMoveOutcome::GettingPumped => {
                attacker.volatiles_mut().set_focus_energy();
                BattleEvent::GettingPumped { by_player, move_id }
            }
            FlagMoveOutcome::ChargingPower => {
                attacker.volatiles_mut().set_charge();
                BattleEvent::ChargingPower { by_player, move_id }
            }
        });
        Ok(())
    }

    /// Sets the Defense Curl flag before applying its Defense-stage outcome.
    pub(in crate::battle) fn execute_defense_curl_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let attacker = self.battlers(attacker_is_player).0;
            resolve_defense_curl_move(&self.dex, move_id, attacker)?
        };
        let attacker = if attacker_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        attacker.volatiles_mut().set_defense_curl();

        let DefenseCurlOutcome {
            change,
            new_stage,
            capped,
        } = outcome;
        let by_player = attacker_is_player;
        events.push(if capped {
            BattleEvent::StatWontGoHigher {
                by_player,
                move_id,
                stat: change.stat,
            }
        } else {
            set_stage(attacker, change.stat, new_stage);
            BattleEvent::StatRose {
                by_player,
                move_id,
                stat: change.stat,
                new_stage,
                magnitude: change.magnitude.get(),
            }
        });
        Ok(())
    }
}

pub(super) fn hit_failure_event(
    outcome: HitOutcome,
    by_player: bool,
    move_id: MoveId,
) -> BattleEvent {
    match outcome {
        HitOutcome::Miss => BattleEvent::Missed { by_player, move_id },
        HitOutcome::NoEffect => BattleEvent::NoEffect { by_player, move_id },
        HitOutcome::LevitateBlocked => BattleEvent::LevitateBlocked { by_player, move_id },
        HitOutcome::WonderGuardBlocked => BattleEvent::WonderGuardBlocked { by_player, move_id },
        HitOutcome::Hit { .. } => {
            unreachable!("a landed hit cannot produce a failure event")
        }
        HitOutcome::Absorbed { .. } | HitOutcome::FlashFireBlocked { .. } => {
            unreachable!(
                "no admitted multi-hit or drain move is Electric, Water, or Fire, so these \
                 pipelines never meet an absorbing ability"
            )
        }
    }
}
