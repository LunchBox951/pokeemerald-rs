//! Triple Kick (`BattleScript_EffectTripleKick` and
//! `BattleScript_TripleKickLoop`, `data/battle_scripts_1.s:1384`-`:1438`).
//!
//! The script makes up to three strikes. Each strike checks accuracy itself
//! and, once it passes, raises the base power by ten before its critical and
//! variance draws, so a full series strikes at 10, 20 and 30. No hit count is
//! drawn. The series ends early when the user or target has no HP, when the
//! user is asleep, on a later accuracy miss, or on a target that takes no
//! damage. A miss after a counted strike clears only the missed result, so the
//! earlier strikes still report their count; a first miss reports the miss.
//! One effect-chance draw closes every path that reaches the script's end,
//! including a first miss.
//!
//! The `MOVE_SLEEP_TALK` exemption from the sleep check and Endure's
//! interruption are other moves' concerns and stay unported.

use assets::{Effectiveness, MoveEffect, MoveId};

use crate::damage::{aggregate_type_effectiveness, apply_damage_roll, BattleRng};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{
    accuracy_roll, classify_accuracy_failure, damage_before_roll_with_power, defender_is_immune,
    HitOutcome,
};
use crate::move_gate::ensure_resolvable_effect;
use crate::secondary::spend_effect_chance_draw;

use super::{hit_failure_event, Battle, BattleEvent};

/// The most strikes one use of Triple Kick attempts (`setmultihit 3`,
/// `data/battle_scripts_1.s:1390`).
const STRIKE_LIMIT: u8 = 3;

/// The base power each passed accuracy check adds to the next strike
/// (`data/battle_scripts_1.s:1399`).
const POWER_PER_STRIKE: u32 = 10;

/// Whether `effect` uses [`Battle::execute_triple_kick_move`].
pub(crate) fn is_triple_kick_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::TRIPLE_KICK
}

/// Validates move lookup, the Triple Kick effect, a combat type and a damaging
/// power; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_triple_kick_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

/// How the strike loop ended, which decides the script's closing messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SeriesEnd {
    /// The user had no HP at a loop entry; the script skips the result and
    /// count messages (`data/battle_scripts_1.s:1392`).
    AttackerFainted,
    /// The first accuracy check failed, so the miss itself is reported.
    MissedFirst(HitOutcome),
    /// A passed accuracy check met a typing immunity, which suppresses the
    /// count message (`data/battle_scripts_1.s:1406`, `:1430`).
    TargetImmune,
    /// The result message and the count of passed checks follow.
    Reported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Series {
    /// Accuracy checks passed, the script's printed strike count. A passed
    /// check that Wonder Guard blocks still counts, though it deals no damage.
    counted: u8,
    /// The latest strike's type matchup, which survives a later miss.
    effectiveness: Effectiveness,
    end: SeriesEnd,
}

impl Battle {
    /// Runs the Triple Kick script after the shared canceller and PP steps.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_triple_kick_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let series = self.run_triple_kick_strikes(attacker_is_player, move_id, rng, events)?;
        match series.end {
            SeriesEnd::AttackerFainted => {}
            SeriesEnd::MissedFirst(outcome) => {
                events.push(hit_failure_event(outcome, attacker_is_player, move_id));
            }
            SeriesEnd::TargetImmune => events.push(BattleEvent::NoEffect {
                by_player: attacker_is_player,
                move_id,
            }),
            SeriesEnd::Reported => {
                if series.counted > 0 {
                    if matches!(
                        series.effectiveness,
                        Effectiveness::SuperEffective | Effectiveness::NotVeryEffective
                    ) {
                        events.push(BattleEvent::TypeEffectiveness {
                            by_player: attacker_is_player,
                            effectiveness: series.effectiveness,
                        });
                    }
                    events.push(BattleEvent::MultiHit {
                        by_player: attacker_is_player,
                        move_id,
                        hits: series.counted,
                    });
                }
            }
        }

        // `seteffectwithchance` runs on every path that reaches the script's
        // end; a first miss and an immunity leave the move without an effect.
        let move_had_effect =
            matches!(series.end, SeriesEnd::AttackerFainted | SeriesEnd::Reported);
        let defender = self.battlers(attacker_is_player).1;
        spend_effect_chance_draw(&self.dex, move_id, move_had_effect, defender, rng)?;
        self.settle_faint(!attacker_is_player, events);
        Ok(())
    }

    /// The script's strike loop: live HP and sleep guards, then an accuracy
    /// check, the power step, critical and variance draws, and the strike's
    /// contact abilities, once per strike.
    fn run_triple_kick_strikes(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<Series, BattleError> {
        let move_type = self
            .dex
            .move_data(move_id)?
            .move_type
            .battle_type()
            .ok_or(BattleError::UnsupportedMoveType(move_id))?;
        let mut power = 0;
        let mut series = Series {
            counted: 0,
            effectiveness: Effectiveness::Normal,
            end: SeriesEnd::Reported,
        };
        for _ in 0..STRIKE_LIMIT {
            let (attacker, defender) = self.battlers(attacker_is_player);
            if attacker.is_fainted() {
                series.end = SeriesEnd::AttackerFainted;
                break;
            }
            // A strike's contact ability can put the user to sleep, which
            // stops the series without a wake-up or sleep message.
            if defender.is_fainted() || attacker.status1().is_asleep() {
                break;
            }
            if !accuracy_roll(&self.dex, move_id, attacker, defender, rng)? {
                // After a counted strike the miss itself goes unreported.
                if series.counted == 0 {
                    let outcome = classify_accuracy_failure(&self.dex, move_id, defender)?;
                    series.end = SeriesEnd::MissedFirst(outcome);
                }
                break;
            }
            power += POWER_PER_STRIKE;
            series.counted += 1;
            let raw_damage = damage_before_roll_with_power(
                &self.dex,
                move_id,
                power,
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?;
            // Read before the strike's contact abilities can change the
            // target's typing.
            series.effectiveness = aggregate_type_effectiveness(move_type, defender.types());
            let target_is_immune = defender_is_immune(move_type, defender);
            // Unlike the other multi-hit loop, the variance draw precedes the
            // no-effect exit (`adjustnormaldamage` before `jumpifmovehadnoeffect`).
            let damage = apply_damage_roll(raw_damage.damage, rng);
            if damage == 0 {
                if target_is_immune {
                    series.end = SeriesEnd::TargetImmune;
                }
                break;
            }
            let hp_lost = self.apply_damage_to_target(attacker_is_player, damage);
            events.push(BattleEvent::Hit {
                by_player: attacker_is_player,
                move_id,
                damage: hp_lost,
                is_critical: raw_damage.is_critical,
            });
            self.apply_contact_abilities(attacker_is_player, move_id, rng, events)?;
        }
        Ok(series)
    }
}
