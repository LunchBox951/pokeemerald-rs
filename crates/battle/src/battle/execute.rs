//! Dispatch and stateful execution for moves admitted by [`crate::battle`].

use assets::{AbilityId, MoveEffect, MoveId, MoveTarget, Type};

use crate::ability::burn_halves_damage;
use crate::attract::is_attract_effect;
use crate::confuse::{
    draw_confusion_duration, is_confuse_effect, resolve_confuse_move, ConfuseOutcome,
};
use crate::damage::{
    apply_damage_roll, base_damage, BattleRng, DamageInput, MoveCategory, Weather, STRUGGLE,
};
use crate::defense_curl::is_defense_curl_effect;
use crate::dex::Dex;
use crate::drain::is_drain_effect;
use crate::error::BattleError;
use crate::eruption::is_eruption_effect;
use crate::fixed_damage::is_fixed_damage_effect;
use crate::flag_move::is_flag_move_effect;
use crate::flail::is_flail_effect;
use crate::hit::{resolve_hit_with_power, HitOutcome, HitResolution, ScriptedHit};
use crate::leech_seed::{is_leech_seed_effect, resolve_leech_seed_move, LeechSeedOutcome};
use crate::multi_hit::is_multi_hit_effect;
use crate::paralyze::{
    is_paralyze_effect, resolve_paralyze_move, resolve_synchronize_reflection, ParalyzeOutcome,
    SynchronizeReflectionOutcome,
};
use crate::rollout::is_rollout_effect;
use crate::secondary::{
    is_all_stats_up_hit_effect, is_overheat_effect, is_superpower_effect, poison_point_can_land,
    resolve_synchronize_poison_reflection, SecondaryApplication,
    SynchronizePoisonReflectionOutcome, ALL_STATS_UP_ORDER, OVERHEAT_DROP, SUPERPOWER_DROPS,
};
use crate::stat_change::{
    is_stat_change_effect, resolve_stat_change_move, set_stage, stage_of, ChangedStat,
    StatChangeDirection, StatChangeEffect, StatChangeMagnitude, StatChangeOutcome,
};
use crate::stat_stage::StatStage;
use crate::status1::Status1;

use super::{Battle, BattleEvent, BattlerSide, BattlerState, LastLandedMove};

mod attract;
mod burn;
mod burn_move;
mod color_change;
mod cute_charm;
mod effect_spore;
mod eruption;
mod fake_out;
mod flail;
mod foresight;
mod haze;
#[cfg(test)]
mod move_result_tests;
mod pain_split;
mod pipelines;
mod poison_move;
mod psych_up;
mod refresh;
mod restore_hp;
mod rollout;
mod sleep;
mod smellingsalt;
mod snore;
mod spite;
mod sport;
mod tickle;
mod yawn;
use pipelines::hit_failure_event;

/// The status a hit's secondary gave a Synchronize holder, which the holder
/// reflects onto the attacker once the target's own faint check has run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SynchronizeReflection {
    Poison,
    Paralysis,
}

/// Confusion's fixed self-hit power (`MOVE_POUND`'s override at
/// `src/battle_util.c:2159`).
const CONFUSION_SELF_HIT_POWER: u8 = 40;

/// What an executed move's `gMoveResultFlags` mean to its move end: the
/// target's landed-move record (`battle_script_commands.c:4419`-`:4433`) and
/// the gate on its contact and on-damage abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoveResult {
    /// The target records the move, even one that changed nothing.
    Landed,
    /// No effect: the target records `MOVE_UNAVAILABLE`, but contact abilities
    /// still answer any HP it lost.
    NoEffect,
    /// No effect set by a secondary effect after the damage landed
    /// (`battle_script_commands.c:7091`-`:7092`), which also skips contact
    /// abilities.
    MissedAfterHit,
}

impl MoveResult {
    const fn last_landed_move(self, move_id: MoveId) -> LastLandedMove {
        match self {
            Self::Landed => LastLandedMove::Move(move_id),
            Self::NoEffect | Self::MissedAfterHit => LastLandedMove::Unavailable,
        }
    }
}

/// Whether the events one move produced mark `MOVE_RESULT_NO_EFFECT`, the
/// flag that turns the target's landed-move record into `MOVE_UNAVAILABLE`
/// (`battle_script_commands.c:4419`-`:4433`). A miss, a type immunity,
/// Levitate, Wonder Guard, a move an absorbing ability healed through or made
/// useless, an explicit failure, a capped primary stat change and a capped
/// stat in Ancient Power's or Silver Wind's secondary set it
/// (`data/battle_scripts_1.s:4088`, `:4098`; `battle_script_commands.c:7091`-`:7092`); a blocked status that
/// leaves `gMoveResultFlags` alone (Limber, Own Tempo, an already-applied
/// status, Flash Fire) does not.
fn last_landed_from(events: &[BattleEvent], move_id: MoveId) -> LastLandedMove {
    let no_effect = events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::Missed { .. }
                | BattleEvent::LeechSeedEvaded { .. }
                | BattleEvent::NoEffect { .. }
                | BattleEvent::LevitateBlocked { .. }
                | BattleEvent::WonderGuardBlocked { .. }
                | BattleEvent::AbilityHealed { .. }
                | BattleEvent::AbsorbMadeMoveUseless { .. }
                | BattleEvent::ButItFailed { .. }
                | BattleEvent::StatWontGoHigher { .. }
                | BattleEvent::StatWontGoLower { .. }
        )
    });
    if no_effect {
        LastLandedMove::Unavailable
    } else {
        LastLandedMove::Move(move_id)
    }
}

/// Validates a move for one pipeline, returning that pipeline's own error.
type MoveValidator = fn(&Dex, MoveId) -> Result<(), BattleError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MovePipeline {
    StatChange,
    Tickle,
    Drain,
    FixedDamage,
    Endeavor,
    MultiHit,
    Flag,
    DefenseCurl,
    Paralyze,
    Poison,
    Burn,
    Confuse,
    LeechSeed,
    Rollout,
    Flail,
    Eruption,
    FakeOut,
    Attract,
    Yawn,
    Haze,
    RestoreHp,
    Refresh,
    PsychUp,
    PainSplit,
    Smellingsalt,
    Snore,
    Spite,
    Sleep,
    Foresight,
    MudSport,
    OrdinaryHit,
}

impl MovePipeline {
    /// Classifies `move_id` into the one pipeline that can execute it.
    ///
    /// Admission ([`super::ensure_executable`]) and dispatch
    /// ([`Battle::execute_move`]) both use this, so a move is admitted exactly
    /// when dispatch has a pipeline for it.
    ///
    /// # Errors
    ///
    /// Returns the ordinary-hit validation error when the selected pipeline
    /// rejects the move, matching the error admission has always reported.
    pub(super) fn for_move(dex: &Dex, move_id: MoveId) -> Result<Self, BattleError> {
        let effect = dex.move_data(move_id)?.effect;
        let (pipeline, validate) = Self::candidate_for_effect(effect);
        validate(dex, move_id).map(|()| pipeline).map_err(|error| {
            crate::hit::ensure_resolvable(dex, move_id)
                .err()
                .unwrap_or(error)
        })
    }

    /// Pairs an effect with its candidate pipeline and that pipeline's
    /// validator. The fallback is only a candidate; `for_move` validates it.
    fn candidate_for_effect(effect: MoveEffect) -> (Self, MoveValidator) {
        if is_stat_change_effect(effect) {
            (Self::StatChange, crate::stat_change::ensure_resolvable)
        } else if tickle::is_tickle_effect(effect) {
            (Self::Tickle, tickle::ensure_resolvable)
        } else if is_drain_effect(effect) {
            (Self::Drain, crate::drain::ensure_resolvable)
        } else if is_fixed_damage_effect(effect) {
            (Self::FixedDamage, crate::fixed_damage::ensure_resolvable)
        } else if crate::fixed_damage::is_endeavor_effect(effect) {
            (
                Self::Endeavor,
                crate::fixed_damage::ensure_endeavor_resolvable,
            )
        } else if is_multi_hit_effect(effect) {
            (Self::MultiHit, crate::multi_hit::ensure_resolvable)
        } else if is_flag_move_effect(effect) {
            (Self::Flag, crate::flag_move::ensure_resolvable)
        } else if is_defense_curl_effect(effect) {
            (Self::DefenseCurl, crate::defense_curl::ensure_resolvable)
        } else if is_paralyze_effect(effect) {
            (Self::Paralyze, crate::paralyze::ensure_resolvable)
        } else if crate::poison_move::is_poison_effect(effect) {
            (Self::Poison, crate::poison_move::ensure_resolvable)
        } else if crate::burn_move::is_burn_move_effect(effect) {
            (Self::Burn, crate::burn_move::ensure_resolvable)
        } else if is_confuse_effect(effect) {
            (Self::Confuse, crate::confuse::ensure_resolvable)
        } else if is_leech_seed_effect(effect) {
            (Self::LeechSeed, crate::leech_seed::ensure_resolvable)
        } else if is_rollout_effect(effect) {
            (Self::Rollout, crate::rollout::ensure_resolvable)
        } else if is_flail_effect(effect) {
            (Self::Flail, crate::flail::ensure_resolvable)
        } else if is_eruption_effect(effect) {
            (Self::Eruption, crate::eruption::ensure_resolvable)
        } else if crate::secondary::is_fake_out_effect(effect) {
            (Self::FakeOut, fake_out::ensure_resolvable)
        } else if is_attract_effect(effect) {
            (Self::Attract, crate::attract::ensure_resolvable)
        } else if yawn::is_yawn_effect(effect) {
            (Self::Yawn, yawn::ensure_resolvable)
        } else if haze::is_haze_effect(effect) {
            (Self::Haze, haze::ensure_resolvable)
        } else if restore_hp::is_restore_hp_effect(effect) {
            (Self::RestoreHp, restore_hp::ensure_resolvable)
        } else if refresh::is_refresh_effect(effect) {
            (Self::Refresh, refresh::ensure_resolvable)
        } else if psych_up::is_psych_up_effect(effect) {
            (Self::PsychUp, psych_up::ensure_resolvable)
        } else if pain_split::is_pain_split_effect(effect) {
            (Self::PainSplit, pain_split::ensure_resolvable)
        } else if smellingsalt::is_smellingsalt_effect(effect) {
            (Self::Smellingsalt, smellingsalt::ensure_resolvable)
        } else if snore::is_snore_effect(effect) {
            (Self::Snore, snore::ensure_resolvable)
        } else if spite::is_spite_effect(effect) {
            (Self::Spite, spite::ensure_resolvable)
        } else if sleep::is_sleep_effect(effect) {
            (Self::Sleep, sleep::ensure_resolvable)
        } else if foresight::is_foresight_effect(effect) {
            (Self::Foresight, foresight::ensure_resolvable)
        } else if sport::is_mud_sport_effect(effect) {
            (Self::MudSport, sport::ensure_resolvable)
        } else {
            (Self::OrdinaryHit, crate::hit::ensure_resolvable)
        }
    }
}

impl Battle {
    /// Executes one admitted move, then its move-end contact abilities, and
    /// records its battle events.
    pub(super) fn execute_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let pipeline = MovePipeline::for_move(&self.dex, move_id)?;
        let target_hp_before = self.battlers(attacker_is_player).1.current_hp();
        let result =
            self.execute_move_pipeline(pipeline, attacker_is_player, move_id, rng, events)?;
        // Multi-hit moves run their contact abilities after each hit instead
        // (`data/battle_scripts_1.s:637`), inside their own loop.
        let target_was_damaged =
            self.battlers(attacker_is_player).1.current_hp() < target_hp_before;
        // Pain Split's loss is excluded from the damage trackers that
        // `TARGET_TURN_DAMAGED` reads (`battle_script_commands.c:1938`).
        let hp_loss_is_move_damage =
            !matches!(pipeline, MovePipeline::MultiHit | MovePipeline::PainSplit);
        if hp_loss_is_move_damage && target_was_damaged && result != MoveResult::MissedAfterHit {
            self.apply_contact_abilities(attacker_is_player, move_id, rng, events)?;
        }
        let landed = result.last_landed_move(move_id);
        self.record_move_end(attacker_is_player, move_id, true, landed)
    }

    /// `MOVEEND_UPDATE_LAST_MOVES` (`battle_script_commands.c:4389`-`:4433`):
    /// the attacker records the move it chose when the action was obeyed, and
    /// nothing when a canceller stopped it (`obeyed` is `HITMARKER_OBEYS`);
    /// an obeyed move that missed or failed is still its chosen move. A
    /// fainted attacker keeps no history. The target records the attacker as
    /// its last hitter while it survives, and the landed move. A
    /// self-targeting move is its own target.
    pub(super) fn record_move_end(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        obeyed: bool,
        landed: LastLandedMove,
    ) -> Result<(), BattleError> {
        let attacker_side = BattlerSide::from_is_player(attacker_is_player);
        let attacker_survived = !self.battlers(attacker_is_player).0.is_fainted();
        if attacker_survived {
            self.battler_states[attacker_side.index()]
                .record_chosen_move(obeyed.then_some(move_id));
        } else {
            self.battler_states[attacker_side.index()].clear_chosen_move();
        }
        let targets_user = self.dex.move_data(move_id)?.target == MoveTarget::USER;
        let target_is_player = attacker_is_player == targets_user;
        let target_survived = !self.battlers(target_is_player).0.is_fainted();
        self.battler_states[BattlerSide::from_is_player(target_is_player).index()].record_move_end(
            BattlerSide::from_is_player(attacker_is_player),
            target_survived,
            landed,
        );
        Ok(())
    }

    /// The move-end write for an action a canceller stopped before
    /// `HITMARKER_OBEYS` was set: its target records `MOVE_UNAVAILABLE`, and
    /// the attacker's chosen move is cleared.
    pub(super) fn record_cancelled_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
    ) -> Result<(), BattleError> {
        self.record_blocked_move(attacker_is_player, move_id, false)
    }

    /// The move-end write for an action `Cmd_attackcanceler` ended after its
    /// Soundproof block or no-PP abort. `obeys` is `HITMARKER_OBEYS`, already
    /// set when a disobedient battler's alternate move re-entered the
    /// canceller, so the alternate stays the attacker's chosen move; otherwise
    /// the block precedes the flag and the chosen move is cleared.
    pub(super) fn record_blocked_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        obeys: bool,
    ) -> Result<(), BattleError> {
        self.record_move_end(
            attacker_is_player,
            move_id,
            obeys,
            LastLandedMove::Unavailable,
        )
    }

    /// `CancelMultiTurnMoves` for one battler (`src/battle_util.c:877`-
    /// `:887`): the single place every cancellation releases the battler's
    /// multi-turn lock through.
    pub(super) fn cancel_multi_turn_moves(&mut self, battler_is_player: bool) {
        self.battler_states[BattlerSide::from_is_player(battler_is_player).index()]
            .cancel_multi_turn_moves();
    }

    /// A self-hit ends the action with the attacker as its own target
    /// (`battle_util.c:2169`-`:2177`, `:4021`-`:4027`). Confusion's runs in
    /// `CANCELER_CONFUSED`, before `HITMARKER_OBEYS`, so the chosen move is
    /// cleared; a disobedient battler's hurts itself after the obedience gate
    /// returned `DISOBEDIENCE_OTHER`, which sets the flag, so a surviving
    /// battler keeps the move it chose. `obeyed` is that flag.
    pub(super) fn record_self_hit(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        obeyed: bool,
    ) {
        let survived = !self.battlers(attacker_is_player).0.is_fainted();
        let side = BattlerSide::from_is_player(attacker_is_player);
        if survived {
            self.battler_states[side.index()].record_chosen_move(obeyed.then_some(move_id));
        } else {
            self.battler_states[side.index()].clear_chosen_move();
        }
        self.battler_states[side.index()].record_move_end(
            side,
            survived,
            LastLandedMove::Unavailable,
        );
    }

    /// `MOVEEND_ON_DAMAGE_ABILITIES` for the on-damage abilities the engine
    /// models, Color Change and the contact abilities
    /// (`battle_script_commands.c:4280`-`:4284`); a holder carries
    /// at most one, so at most one of them acts. Callers reach it only after
    /// the hit cost the target HP.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] for a move outside the table.
    pub(super) fn apply_contact_abilities(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        self.apply_color_change(attacker_is_player, move_id, events)?;
        self.apply_static_contact(attacker_is_player, move_id, rng, events)?;
        self.apply_poison_point_contact(attacker_is_player, move_id, rng, events)?;
        self.apply_flame_body_contact(attacker_is_player, move_id, rng, events)?;
        self.apply_effect_spore_contact(attacker_is_player, move_id, rng, events)?;
        self.apply_cute_charm_contact(attacker_is_player, move_id, rng, events)?;
        self.apply_rough_skin_contact(attacker_is_player, move_id, events)
    }

    /// `MOVEEND_ON_DAMAGE_ABILITIES` for `ABILITY_ROUGH_SKIN`
    /// (`battle_util.c:2767`-`:2780`; `data/battle_scripts_1.s:4184`-`:4191`).
    ///
    /// A living attacker's damaging contact hit costs it a sixteenth of its
    /// maximum HP, floored to one (`battle_util.c:2775`-`:2777`) and capped at
    /// its current HP, with no `Random()` call. A holder that fainted to the
    /// hit still retaliates; the attacker's own faint settles right after
    /// the damage (`tryfaintmon BS_ATTACKER`).
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] for a move outside the table.
    fn apply_rough_skin_contact(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let makes_contact = self.dex.move_data(move_id)?.flags.makes_contact();
        let (attacker, defender) = self.battlers(attacker_is_player);
        if defender.ability() != AbilityId::ROUGH_SKIN || attacker.is_fainted() || !makes_contact {
            return Ok(());
        }
        let recoil = (attacker.stats().max_hp / 16).max(1);
        let damage = self.apply_damage_to_target(!attacker_is_player, recoil);
        events.push(BattleEvent::RoughSkinDamage {
            by_player: attacker_is_player,
            move_id,
            damage,
        });
        self.settle_faint(attacker_is_player, events);
        Ok(())
    }

    /// `MOVEEND_ON_DAMAGE_ABILITIES` for `ABILITY_STATIC`
    /// (`battle_script_commands.c:4280`-`:4284`, `battle_util.c:2821`-`:2835`).
    ///
    /// The `Random() % 3` roll needs only a living attacker and a damaging
    /// contact hit, so a target that fainted to the hit still rolls. A zero
    /// roll re-enters `SetMoveEffect` on the attacker, where Limber and an
    /// existing primary status both leave it unchanged
    /// (`battle_script_commands.c:2395`-`:2424`). A paralysis that lands arms
    /// the attacker's Synchronize, which reflects it onto a surviving holder
    /// at `MOVEEND_SYNCHRONIZE_ATTACKER` (`battle_util.c:2987`-`:3001`).
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] for a move outside the table.
    pub(super) fn apply_static_contact(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let makes_contact = self.dex.move_data(move_id)?.flags.makes_contact();
        let (attacker, defender) = self.battlers(attacker_is_player);
        if defender.ability() != AbilityId::STATIC || attacker.is_fainted() || !makes_contact {
            return Ok(());
        }
        if !rng.next_u16().is_multiple_of(3)
            || resolve_synchronize_reflection(attacker) != SynchronizeReflectionOutcome::Applied
        {
            return Ok(());
        }
        let attacker_synchronizes = attacker.ability() == AbilityId::SYNCHRONIZE;
        self.battler_mut(attacker_is_player)
            .set_status1(Status1::Paralysed);
        events.push(BattleEvent::ParalyzedByStatic {
            by_player: attacker_is_player,
            move_id,
        });
        if attacker_synchronizes {
            self.reflect_contact_paralysis(attacker_is_player, move_id, events);
        }
        Ok(())
    }

    /// `MOVEEND_SYNCHRONIZE_ATTACKER` for a paralysis a contact ability just
    /// put on the attacker (`battle_util.c:2987`-`:3001`): a surviving holder
    /// that Limber and an existing primary status leave open is paralysed
    /// without a draw.
    fn reflect_contact_paralysis(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let holder = self.battler_mut(!attacker_is_player);
        if holder.is_fainted()
            || resolve_synchronize_reflection(holder) != SynchronizeReflectionOutcome::Applied
        {
            return;
        }
        holder.set_status1(Status1::Paralysed);
        events.push(BattleEvent::ParalyzedByAttackerSynchronize {
            by_player: attacker_is_player,
            move_id,
        });
    }

    /// `MOVEEND_ON_DAMAGE_ABILITIES` for `ABILITY_POISON_POINT`
    /// (`battle_util.c:2806`-`:2818`).
    ///
    /// The `Random() % 3` roll needs only a living attacker and a damaging
    /// contact hit, so a target that fainted to the hit still rolls. A zero
    /// roll re-enters `SetMoveEffect` on the attacker, where a Poison or Steel
    /// type, an existing primary status and Immunity all leave it unchanged
    /// (see [`poison_point_can_land`]). A poison that lands arms the
    /// attacker's Synchronize, which reflects it onto a surviving holder at
    /// `MOVEEND_SYNCHRONIZE_ATTACKER` (`battle_util.c:2987`-`:3001`); that
    /// reflection is `primary`, so a Poison- or Steel-typed holder earns its
    /// own prevention event (`battle_script_commands.c:2320`-`:2329`).
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] for a move outside the table.
    fn apply_poison_point_contact(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let makes_contact = self.dex.move_data(move_id)?.flags.makes_contact();
        let (attacker, defender) = self.battlers(attacker_is_player);
        if defender.ability() != AbilityId::POISON_POINT || attacker.is_fainted() || !makes_contact
        {
            return Ok(());
        }
        if !rng.next_u16().is_multiple_of(3) || !poison_point_can_land(attacker) {
            return Ok(());
        }
        let attacker_synchronizes = attacker.ability() == AbilityId::SYNCHRONIZE;
        self.battler_mut(attacker_is_player)
            .set_status1(Status1::Poisoned);
        events.push(BattleEvent::PoisonedByPoisonPoint {
            by_player: attacker_is_player,
            move_id,
        });
        if attacker_synchronizes {
            self.reflect_contact_poison(attacker_is_player, move_id, events);
        }
        Ok(())
    }

    /// `MOVEEND_SYNCHRONIZE_ATTACKER` for a poison a contact ability just put
    /// on the attacker (`battle_util.c:2987`-`:3001`): a surviving holder is
    /// poisoned without a draw, and the reflection is `primary`, so a Poison-
    /// or Steel-typed holder earns its own prevention event
    /// (`battle_script_commands.c:2320`-`:2329`).
    fn reflect_contact_poison(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let holder = self.battler_mut(!attacker_is_player);
        if holder.is_fainted() {
            return;
        }
        match resolve_synchronize_poison_reflection(holder) {
            SynchronizePoisonReflectionOutcome::Applied => {
                holder.set_status1(Status1::Poisoned);
                events.push(BattleEvent::PoisonedByAttackerSynchronize {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            SynchronizePoisonReflectionOutcome::TypeProtected => {
                events.push(BattleEvent::AttackerSynchronizePoisonOrSteelTypeProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            SynchronizePoisonReflectionOutcome::AlreadyStatused => {}
            SynchronizePoisonReflectionOutcome::ImmunityProtected => {
                unreachable!("a contact-ability holder does not carry Immunity")
            }
        }
    }

    /// Has no default arm, so a new [`MovePipeline`] cannot count as migrated
    /// until a route names it.
    fn execute_move_pipeline(
        &mut self,
        pipeline: MovePipeline,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<MoveResult, BattleError> {
        match pipeline {
            MovePipeline::MudSport => {
                Ok(self.execute_mud_sport_move(attacker_is_player, move_id, events))
            }
            MovePipeline::StatChange
            | MovePipeline::Tickle
            | MovePipeline::Drain
            | MovePipeline::FixedDamage
            | MovePipeline::Endeavor
            | MovePipeline::MultiHit
            | MovePipeline::Flag
            | MovePipeline::DefenseCurl
            | MovePipeline::Paralyze
            | MovePipeline::Poison
            | MovePipeline::Burn
            | MovePipeline::Confuse
            | MovePipeline::LeechSeed
            | MovePipeline::Rollout
            | MovePipeline::Flail
            | MovePipeline::Eruption
            | MovePipeline::FakeOut
            | MovePipeline::Attract
            | MovePipeline::Yawn
            | MovePipeline::Haze
            | MovePipeline::RestoreHp
            | MovePipeline::Refresh
            | MovePipeline::PsychUp
            | MovePipeline::PainSplit
            | MovePipeline::Smellingsalt
            | MovePipeline::Snore
            | MovePipeline::Spite
            | MovePipeline::Sleep
            | MovePipeline::Foresight
            | MovePipeline::OrdinaryHit => self.execute_legacy_move_pipeline(
                pipeline,
                attacker_is_player,
                move_id,
                rng,
                events,
            ),
        }
    }

    /// Temporary: rebuilds the [`MoveResult`] of an executor that does not
    /// return one, from state read before it runs and the events it emits.
    /// Remove it, with [`last_landed_from`], once no pipeline routes here
    /// (#4632).
    fn execute_legacy_move_pipeline(
        &mut self,
        pipeline: MovePipeline,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<MoveResult, BattleError> {
        let events_before = events.len();
        // Tickle's silent stat floors never reach the event stream, so the
        // no-effect result they set must be read before the stages move.
        let silent_floor = pipeline == MovePipeline::Tickle
            && self.tickle_has_unprotected_floor(attacker_is_player);
        let user_drop_floored = self.user_drop_is_floored(attacker_is_player, move_id)?;
        self.run_legacy_executor(pipeline, attacker_is_player, move_id, rng, events)?;
        // The drop script runs only after a landed hit; a miss, an immunity or
        // an absorbing ability exits earlier and sets its own result.
        let drop_marked_move_missed = user_drop_floored
            && events[events_before..].iter().any(|event| {
                matches!(
                    event,
                    BattleEvent::Hit { by_player, move_id: hit, .. }
                        if *by_player == attacker_is_player && *hit == move_id
                )
            });
        // A capped stat reported by the five-stat secondary marks the move
        // missed after its damage landed; an all-capped proc reports nothing.
        let all_stats_up_marked_move_missed =
            self.all_stats_up_reported_cap(attacker_is_player, move_id, &events[events_before..])?;
        Ok(
            if drop_marked_move_missed || all_stats_up_marked_move_missed {
                MoveResult::MissedAfterHit
            } else if silent_floor
                || last_landed_from(&events[events_before..], move_id)
                    == LastLandedMove::Unavailable
            {
                MoveResult::NoEffect
            } else {
                MoveResult::Landed
            },
        )
    }

    fn run_legacy_executor(
        &mut self,
        pipeline: MovePipeline,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        match pipeline {
            MovePipeline::StatChange => {
                self.execute_stat_change_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Tickle => {
                self.execute_tickle_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Drain => {
                self.execute_drain_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::FixedDamage => {
                self.execute_fixed_damage_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Endeavor => {
                self.execute_endeavor_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::MultiHit => {
                self.execute_multi_hit_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Flag => self.execute_flag_move(attacker_is_player, move_id, events),
            MovePipeline::DefenseCurl => {
                self.execute_defense_curl_move(attacker_is_player, move_id, events)
            }
            MovePipeline::Paralyze => {
                self.execute_paralyze_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Poison => {
                self.execute_poison_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Burn => self.execute_burn_move(attacker_is_player, move_id, rng, events),
            MovePipeline::Confuse => {
                self.execute_confuse_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::LeechSeed => {
                self.execute_leech_seed_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Rollout => {
                self.execute_rollout_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Flail => {
                self.execute_flail_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Eruption => {
                self.execute_eruption_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::FakeOut => {
                self.execute_fake_out_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Attract => {
                self.execute_attract_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Yawn => {
                self.execute_yawn_move(attacker_is_player, move_id, events);
                Ok(())
            }
            MovePipeline::Haze => {
                self.execute_haze_move(attacker_is_player, move_id, events);
                Ok(())
            }
            MovePipeline::RestoreHp => {
                self.execute_restore_hp_move(attacker_is_player, move_id, events);
                Ok(())
            }
            MovePipeline::Refresh => {
                self.execute_refresh_move(attacker_is_player, move_id, events);
                Ok(())
            }
            MovePipeline::PsychUp => {
                self.execute_psych_up_move(attacker_is_player, move_id, events);
                Ok(())
            }
            MovePipeline::PainSplit => {
                self.execute_pain_split_move(attacker_is_player, move_id, events);
                Ok(())
            }
            MovePipeline::Smellingsalt => {
                self.execute_smellingsalt_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Snore => {
                self.execute_snore_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Spite => {
                self.execute_spite_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Sleep => {
                self.execute_sleep_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::Foresight => {
                self.execute_foresight_move(attacker_is_player, move_id, rng, events)
            }
            MovePipeline::MudSport => {
                // Reached only by the test that compares the two routes on one
                // executor, so its own result is dropped.
                self.execute_mud_sport_move(attacker_is_player, move_id, events);
                Ok(())
            }
            MovePipeline::OrdinaryHit => {
                self.execute_hit_move(attacker_is_player, move_id, rng, events)
            }
        }
    }

    /// Applies the defender-side result of `ABILITYEFFECT_ABSORBING`
    /// (`battle_util.c:2676`-`:2744`): Volt Absorb and Water Absorb heal,
    /// Flash Fire latches. Neither deals damage or applies a secondary effect.
    fn apply_absorbing_ability(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        outcome: HitOutcome,
        events: &mut Vec<BattleEvent>,
    ) {
        let defender = if attacker_is_player {
            &mut self.enemy
        } else {
            &mut self.player
        };
        match outcome {
            HitOutcome::Absorbed { healing } => {
                let before = defender.current_hp();
                defender.heal_hp(healing);
                events.push(BattleEvent::AbilityHealed {
                    by_player: attacker_is_player,
                    move_id,
                    healed: defender.current_hp().saturating_sub(before),
                    ability: defender.ability(),
                });
            }
            HitOutcome::FlashFireBlocked { first_activation } => {
                defender.volatiles_mut().activate_flash_fire();
                events.push(BattleEvent::FlashFireAbsorbed {
                    by_player: attacker_is_player,
                    move_id,
                    boosted: first_activation,
                });
            }
            _ => unreachable!("only absorbing outcomes are applied here"),
        }
    }

    fn execute_hit_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let power = self.script_base_power(move_id)?;
        let resolution = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_hit_with_power(
                &self.dex,
                move_id,
                ScriptedHit {
                    power,
                    carry: self.script_carry,
                },
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?
        };
        self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events)
    }

    fn apply_hit_resolution(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        resolution: HitResolution,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        match resolution.outcome {
            HitOutcome::Miss
            | HitOutcome::NoEffect
            | HitOutcome::LevitateBlocked
            | HitOutcome::WonderGuardBlocked => {
                events.push(hit_failure_event(
                    resolution.outcome,
                    attacker_is_player,
                    move_id,
                ));
            }
            HitOutcome::Absorbed { healing: 0 } => {
                events.push(BattleEvent::AbsorbMadeMoveUseless {
                    by_player: attacker_is_player,
                    move_id,
                    ability: self.battlers(attacker_is_player).1.ability(),
                });
            }
            HitOutcome::Absorbed { .. } | HitOutcome::FlashFireBlocked { .. } => {
                self.apply_absorbing_ability(
                    attacker_is_player,
                    move_id,
                    resolution.outcome,
                    events,
                );
            }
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
                // `seteffectwithchance` precedes `tryfaintmon`
                // (`data/battle_scripts_1.s:265`-`:266`), but `SetMoveEffect`
                // leads with an `hp == 0` guard on the effect's battler
                // (`battle_script_commands.c:2261`-`:2264`): the target for
                // every target-side arm applied below. The user-side arms
                // (`UserStatChange` and `UserStatChanges` here, recoil after
                // it) act on the attacker.
                let user_drop_floored = self.user_drop_is_floored(attacker_is_player, move_id)?;
                let synchronize_reflection = self.apply_hit_secondary_effect(
                    attacker_is_player,
                    move_id,
                    resolution.secondary_effect,
                    rng,
                    events,
                );
                // The certain `MOVE_EFFECT_RECOIL_25` fires from the same
                // `seteffectwithchance` step, still ahead of the target's own
                // `tryfaintmon` (`data/battle_scripts_1.s:265`-`:266`), so the
                // attacker's faint is settled first. It acts on the attacker,
                // so a target the hit just knocked out does not suppress it.
                if move_id == STRUGGLE
                    || resolution.secondary_effect == SecondaryApplication::Recoil
                {
                    self.apply_recoil(attacker_is_player, move_id, hp_lost, events);
                }
                self.settle_faint(!attacker_is_player, events);
                if !user_drop_floored {
                    self.defrost_target_of_fire_move(attacker_is_player, move_id, hp_lost, events)?;
                }
                // See `BattleEvent::PoisonedBySynchronize`'s docs for why the
                // reflection runs here, after the target's own faint check.
                self.settle_synchronize_reflection(
                    synchronize_reflection,
                    attacker_is_player,
                    move_id,
                    events,
                );
            }
        }
        Ok(())
    }

    /// The secondary effect of a landed hit, applied to a target that survived
    /// it, or to the surviving attacker for a user-side stat change.
    /// `SetMoveEffect` leads with an `hp == 0` guard on the effect's battler
    /// (`battle_script_commands.c:2261`-`:2264`): the target for every
    /// target-side arm. Recoil is user-side too, but `execute_hit_move`
    /// applies it, so it is a no-op here. Returns the status a Synchronize
    /// holder just received, which [`Self::settle_synchronize_reflection`]
    /// reflects after the target's own faint check.
    fn apply_hit_secondary_effect(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        secondary_effect: SecondaryApplication,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Option<SynchronizeReflection> {
        let mut synchronize_reflection = None;
        match secondary_effect {
            // Recoil acts on the attacker, so `execute_hit_move` applies it.
            SecondaryApplication::None | SecondaryApplication::Recoil => {}
            SecondaryApplication::UserAllStatsUp => {
                self.apply_secondary_user_all_stats_up(attacker_is_player, move_id, events);
            }
            SecondaryApplication::Poison => {
                let defender = if attacker_is_player {
                    &mut self.enemy
                } else {
                    &mut self.player
                };
                if !defender.is_fainted() {
                    defender.set_status1(Status1::Poisoned);
                    if defender.ability() == AbilityId::SYNCHRONIZE {
                        synchronize_reflection = Some(SynchronizeReflection::Poison);
                    }
                    events.push(BattleEvent::Poisoned {
                        by_player: attacker_is_player,
                        move_id,
                    });
                }
            }
            SecondaryApplication::Paralyze => {
                synchronize_reflection =
                    self.apply_secondary_paralysis(attacker_is_player, move_id, events);
            }
            SecondaryApplication::RemoveParalysis => {
                self.cure_surviving_target(attacker_is_player, move_id, events);
            }
            SecondaryApplication::ParalysisPrevented => {
                self.report_secondary_paralysis_prevented(attacker_is_player, move_id, events);
            }
            SecondaryApplication::Confuse => {
                let target_fainted = if attacker_is_player {
                    self.enemy.is_fainted()
                } else {
                    self.player.is_fainted()
                };
                if !target_fainted {
                    // The duration draw is inside `SetMoveEffect`'s
                    // own `hp == 0` guard, not before it, so it only
                    // happens once the target is known to have
                    // survived this same hit.
                    let turns = draw_confusion_duration(rng);
                    let defender = if attacker_is_player {
                        &mut self.enemy
                    } else {
                        &mut self.player
                    };
                    defender.volatiles_mut().set_confusion(turns);
                    events.push(BattleEvent::ConfusionInflicted {
                        by_player: attacker_is_player,
                        move_id,
                    });
                }
            }
            SecondaryApplication::AttackDown
            | SecondaryApplication::SpecialAttackDown
            | SecondaryApplication::DefenseDown
            | SecondaryApplication::SpeedDown
            | SecondaryApplication::AccuracyDown => {
                if let Some(stat) = secondary_effect.dropped_stat() {
                    self.apply_secondary_stat_drop(attacker_is_player, move_id, stat, events);
                }
            }
            SecondaryApplication::UserStatChange(change) => {
                self.apply_secondary_user_stat_change(attacker_is_player, move_id, change, events);
            }
            SecondaryApplication::UserStatChanges(changes) => {
                // Each change is its own `statbuffchange`: a capped first
                // stat is silent and the script still attempts the second
                // (`data/battle_scripts_1.s:3624-3641`).
                for change in changes {
                    self.apply_secondary_user_stat_change(
                        attacker_is_player,
                        move_id,
                        change,
                        events,
                    );
                }
            }
            SecondaryApplication::Burn => {
                self.apply_secondary_burn(attacker_is_player, move_id, events);
            }
            SecondaryApplication::Flinch => {
                self.apply_secondary_flinch(attacker_is_player, move_id, false, events);
            }
            SecondaryApplication::CertainFlinch => {
                self.apply_secondary_flinch(attacker_is_player, move_id, true, events);
            }
        }
        synchronize_reflection
    }

    /// `MOVE_EFFECT_PARALYSIS` as a secondary effect: paralyses a target that
    /// survived the hit (`battle_script_commands.c:2261`-`:2264`, `:2395`-`:2426`).
    /// The Shield Dust, Limber and existing-status guards already ran in
    /// [`crate::secondary::spend_effect_chance_draw`]. A Synchronize holder it
    /// paralyses is returned for [`Self::settle_synchronize_reflection`].
    fn apply_secondary_paralysis(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Option<SynchronizeReflection> {
        let defender = self.battler_mut(!attacker_is_player);
        if defender.is_fainted() {
            return None;
        }
        defender.set_status1(Status1::Paralysed);
        let reflection = (defender.ability() == AbilityId::SYNCHRONIZE)
            .then_some(SynchronizeReflection::Paralysis);
        events.push(BattleEvent::Paralyzed {
            by_player: attacker_is_player,
            move_id,
        });
        reflection
    }

    /// The certain-effect Limber prevention of a paralysis secondary
    /// (`battle_script_commands.c:2395`-`:2412`). The hit already dealt its
    /// damage, so the report is the prevention message alone, and a target
    /// the hit knocked out gets none (`:2261`-`:2264`).
    fn report_secondary_paralysis_prevented(
        &self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        if !self.battlers(attacker_is_player).1.is_fainted() {
            events.push(BattleEvent::LimberProtected {
                by_player: attacker_is_player,
                move_id,
            });
        }
    }

    /// `MOVEEND_SYNCHRONIZE_TARGET` for the status an ordinary hit's secondary
    /// just gave a Synchronize holder (`battle_util.c:2971`-`:2986`).
    fn settle_synchronize_reflection(
        &mut self,
        reflection: Option<SynchronizeReflection>,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        match reflection {
            None => {}
            Some(SynchronizeReflection::Poison) => {
                self.reflect_synchronize_poison(attacker_is_player, move_id, events);
            }
            Some(SynchronizeReflection::Paralysis) => {
                self.reflect_synchronize_paralysis(attacker_is_player, move_id, events);
            }
        }
    }

    /// `MOVE_EFFECT_ATK_MINUS_1`, `MOVE_EFFECT_DEF_MINUS_1`,
    /// `MOVE_EFFECT_SP_ATK_MINUS_1`, `MOVE_EFFECT_SPD_MINUS_1` and
    /// `MOVE_EFFECT_ACC_MINUS_1` as secondary effects: one `stat` stage off a
    /// target that survived the hit.
    /// `SetMoveEffect` leads with an `hp == 0` guard
    /// (`battle_script_commands.c:2261`-`:2264`), and a target already at the
    /// minimum stage is left alone with no message because `ChangeStatBuffs`
    /// runs with `flags == 0` (`:7056`-`:7059`, `:7094`-`:7095`). Clear Body,
    /// White Smoke and Shield Dust, Keen Eye for Accuracy and Hyper Cutter for
    /// Attack only, never reach this point ([`crate::secondary::spend_effect_chance_draw`]).
    fn apply_secondary_stat_drop(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        stat: ChangedStat,
        events: &mut Vec<BattleEvent>,
    ) {
        let defender = if attacker_is_player {
            &mut self.enemy
        } else {
            &mut self.player
        };
        let current_stage = stage_of(defender, stat);
        if defender.is_fainted() || current_stage == StatStage::MIN {
            return;
        }
        let new_stage = current_stage.saturating_add(-1);
        set_stage(defender, stat, new_stage);
        events.push(BattleEvent::StatFell {
            by_player: attacker_is_player,
            move_id,
            stat,
            new_stage,
            magnitude: 1,
        });
    }

    /// `MOVE_EFFECT_*_PLUS_1 | MOVE_EFFECT_AFFECTS_USER` and
    /// `MOVE_EFFECT_SP_ATK_TWO_DOWN | MOVE_EFFECT_AFFECTS_USER`: `SetMoveEffect`'s
    /// effect battler is the attacker (`battle_script_commands.c:2240-2251`),
    /// so its `hp == 0` guard (`:2261-2264`) reads the user and a knockout
    /// still changes it. A capped stage is silent (`:7062-7095`; for the
    /// drop, `data/battle_scripts_1.s:3703`).
    fn apply_secondary_user_stat_change(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        change: StatChangeEffect,
        events: &mut Vec<BattleEvent>,
    ) {
        let user = if attacker_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        let current_stage = stage_of(user, change.stat);
        if user.is_fainted() || current_stage == change.cap() {
            return;
        }
        let new_stage = current_stage.saturating_add(change.delta());
        set_stage(user, change.stat, new_stage);
        let (by_player, stat, magnitude) =
            (attacker_is_player, change.stat, change.magnitude.get());
        events.push(match change.direction {
            StatChangeDirection::Raise => BattleEvent::StatRose {
                by_player,
                move_id,
                stat,
                new_stage,
                magnitude,
            },
            StatChangeDirection::Lower => BattleEvent::UserStatFell {
                by_player,
                move_id,
                stat,
                new_stage,
                magnitude,
            },
        });
    }

    /// `MOVE_EFFECT_ALL_STATS_UP | MOVE_EFFECT_AFFECTS_USER`
    /// (`BattleScript_AllStatsUp`, `data/battle_scripts_1.s:3452`-`:3486`): a
    /// surviving user with all five stats maxed gets no report. Otherwise each
    /// stat in [`ALL_STATS_UP_ORDER`] is reported, a maxed one as
    /// [`BattleEvent::StatWontGoHigher`] and the rest as a one-stage rise.
    /// Like [`Self::apply_secondary_user_stat_change`], a knocked-out target
    /// does not suppress it.
    fn apply_secondary_user_all_stats_up(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let user = self.battlers(attacker_is_player).0;
        if user.is_fainted()
            || ALL_STATS_UP_ORDER
                .iter()
                .all(|&stat| stage_of(user, stat) == StatStage::MAX)
        {
            return;
        }
        for stat in ALL_STATS_UP_ORDER {
            if stage_of(self.battlers(attacker_is_player).0, stat) == StatStage::MAX {
                events.push(BattleEvent::StatWontGoHigher {
                    by_player: attacker_is_player,
                    move_id,
                    stat,
                });
            } else {
                let rise = StatChangeEffect {
                    stat,
                    magnitude: StatChangeMagnitude::One,
                    direction: StatChangeDirection::Raise,
                };
                self.apply_secondary_user_stat_change(attacker_is_player, move_id, rise, events);
            }
        }
    }

    /// Whether `move_events` hold a maxed stat reported by the five-stat
    /// secondary of `move_id`, which sets `MOVE_RESULT_MISSED`
    /// (`battle_script_commands.c:7091`-`:7092`) after the hit's damage.
    fn all_stats_up_reported_cap(
        &self,
        attacker_is_player: bool,
        move_id: MoveId,
        move_events: &[BattleEvent],
    ) -> Result<bool, BattleError> {
        if !is_all_stats_up_hit_effect(self.dex.move_data(move_id)?.effect) {
            return Ok(false);
        }
        Ok(move_events.iter().any(|event| {
            matches!(
                event,
                BattleEvent::StatWontGoHigher { by_player, move_id: capped, .. }
                    if *by_player == attacker_is_player && *capped == move_id
            )
        }))
    }

    /// Whether a landed Overheat, Psycho Boost or Superpower finds a stat it
    /// is about to lower already at the minimum stage, which upstream marks
    /// as a miss (`battle_script_commands.c:7091`-`:7092`). Superpower's
    /// two calls share the move's result flags and the second never clears
    /// what the first set, so either stat at the floor is enough
    /// (`data/battle_scripts_1.s:3624`-`:3641`). Read it before the stages
    /// move: reaching the minimum is not starting there.
    fn user_drop_is_floored(
        &self,
        attacker_is_player: bool,
        move_id: MoveId,
    ) -> Result<bool, BattleError> {
        let effect = self.dex.move_data(move_id)?.effect;
        let drops: &[StatChangeEffect] = if is_overheat_effect(effect) {
            &[OVERHEAT_DROP]
        } else if is_superpower_effect(effect) {
            &SUPERPOWER_DROPS
        } else {
            return Ok(false);
        };
        let user = if attacker_is_player {
            &self.player
        } else {
            &self.enemy
        };
        Ok(drops
            .iter()
            .any(|drop| stage_of(user, drop.stat) == drop.cap()))
    }

    /// `MOVE_EFFECT_FLINCH` sets the flag silently; [`BattleEvent::Flinched`] reports
    /// it at the cancelled action (`battle_script_commands.c:2261`-`:2264`,
    /// `:2561`-`:2565`).
    ///
    /// Upstream tests Inner Focus before the action order, so a holder that
    /// already acted still reports a certain flinch (`:2547`-`:2565`).
    fn apply_secondary_flinch(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        certain: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let target_acted = self.acted_this_turn[usize::from(attacker_is_player)];
        let defender = if attacker_is_player {
            &mut self.enemy
        } else {
            &mut self.player
        };
        if defender.is_fainted() {
            return;
        }
        if defender.ability() == AbilityId::INNER_FOCUS {
            if certain {
                events.push(BattleEvent::InnerFocusProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            return;
        }
        if target_acted {
            return;
        }
        defender.volatiles_mut().set_flinched();
    }

    /// Applies damage up to the target's remaining HP and returns the HP lost.
    pub(super) fn apply_damage_to_target(&mut self, attacker_is_player: bool, damage: u32) -> u32 {
        let target = if attacker_is_player {
            &mut self.enemy
        } else {
            &mut self.player
        };
        let hp_lost = damage.min(target.current_hp());
        target.apply_damage(hp_lost);
        hp_lost
    }

    /// `MOVE_EFFECT_RECOIL_25`: a quarter of the HP just dealt, floored to
    /// one, applied to the user and capped at its remaining HP
    /// (`battle_script_commands.c:2636`-`:2642`). The user's current Rock Head
    /// prevents it unless the move is Struggle
    /// (`data/battle_scripts_1.s:3938`-`:3940`).
    fn apply_recoil(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        target_hp_lost: u32,
        events: &mut Vec<BattleEvent>,
    ) {
        let attacker = if attacker_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if move_id != STRUGGLE && attacker.ability() == AbilityId::ROCK_HEAD {
            return;
        }
        let recoil_damage = (target_hp_lost / 4).max(1);
        let hp_lost = recoil_damage.min(attacker.current_hp());
        attacker.apply_damage(hp_lost);
        events.push(BattleEvent::Recoil {
            by_player: attacker_is_player,
            move_id,
            damage: hp_lost,
        });
        self.settle_faint(attacker_is_player, events);
    }

    /// Upstream's self-target `MOVE_POUND` damage call
    /// (`src/battle_util.c:2157`-`:2166`): 40 power, one variance draw, no
    /// accuracy, critical, STAB, or type stage, and no PP spent.
    ///
    /// `selected_move` is the move the battler attempted, upstream's
    /// `gCurrentMove`. The call passes `MOVE_POUND` as an argument, but
    /// `CalculateBaseDamage` tests `gBattleMoves[gCurrentMove].effect` for
    /// `EFFECT_EXPLOSION` and halves the raw Defense before the stage scales
    /// it (`pokeemerald/src/pokemon.c:3228`-`:3230`, `:3248`-`:3260`), so a
    /// confused or disobedient Selfdestruct or Explosion user takes the larger
    /// self-hit (`AtkCanceler_UnableToUseMove` runs ahead of the no-PP abort,
    /// so a depleted slot reaches it too). The same call halves a burned
    /// battler's damage unless it has Guts (`:3262`-`:3264`). `disobedient`
    /// selects the [`BattleEvent::DisobedientSelfHit`] report over the confusion
    /// one (`IsMonDisobedient`, `src/battle_util.c:4023`-`:4030`).
    pub(super) fn apply_self_hit(
        &mut self,
        battler_is_player: bool,
        disobedient: bool,
        selected_move: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let halves_defense = self.dex.move_data(selected_move)?.effect == MoveEffect::EXPLOSION;
        let battler = if battler_is_player {
            &self.player
        } else {
            &self.enemy
        };
        let (attack_stat, attack_stage) = battler.damage_attacking_stat(MoveCategory::Physical);
        let (raw_defense, defense_stage) = battler.damage_defending_stat(MoveCategory::Physical);
        let defense_stat = if halves_defense {
            raw_defense / 2
        } else {
            raw_defense
        };
        let input = DamageInput {
            attacker_level: battler.level(),
            power: u32::from(CONFUSION_SELF_HIT_POWER),
            move_type: Type::Normal,
            attack_stat,
            attack_stage,
            defense_stat,
            defense_stage,
            // `CalculateBaseDamage` halves a burned non-Guts attacker's
            // damage after the division by 50 (`pokeemerald/src/pokemon.c:3262`
            // -`:3264`); the self-hitting battler is the attacker here.
            attacker_burned: burn_halves_damage(battler.ability(), battler.status1()),
            reflect: false,
            light_screen: false,
            weather: Weather::None,
            is_solar_beam: false,
            // Normal typing never matches a pinch ability's Fire/Water/Grass/Bug
            // gate, so the self-hit can never trigger Overgrow/Blaze/Torrent/Swarm.
            attacker_pinch_boost: false,
            type_power_halved: false,
        };
        let damage = apply_damage_roll(base_damage(&input), rng);

        let battler = if battler_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        let hp_lost = damage.min(battler.current_hp());
        battler.apply_damage(hp_lost);
        events.push(if disobedient {
            BattleEvent::DisobedientSelfHit {
                by_player: battler_is_player,
                damage: hp_lost,
            }
        } else {
            BattleEvent::ConfusionSelfHit {
                by_player: battler_is_player,
                damage: hp_lost,
            }
        });
        self.settle_faint(battler_is_player, events);
        Ok(())
    }

    /// `tryfaintmon` for one side: reports the faint and clears the corpse's
    /// battle-only state.
    ///
    /// The reward and the battle outcome wait for `HandleFaintedMonActions`,
    /// which `Cmd_end` schedules only once the whole move script is done
    /// (`battle_script_commands.c:3950`-`:3958`) — see [`Battle::pass_turn`].
    /// A no-op when the battler is still standing, so a caller can run it
    /// unconditionally at each `tryfaintmon` in a script.
    pub(super) fn settle_faint(&mut self, fainted_is_player: bool, events: &mut Vec<BattleEvent>) {
        let battler_is_fainted = if fainted_is_player {
            self.player.is_fainted()
        } else {
            self.enemy.is_fainted()
        };
        if !battler_is_fainted {
            return;
        }
        events.push(BattleEvent::Fainted {
            by_player: fainted_is_player,
        });
        self.clear_fainted_battler_state(fainted_is_player);
    }

    pub(super) fn clear_fainted_battler_state(&mut self, fainted_is_player: bool) {
        let fainted_battler = if fainted_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        fainted_battler.clear_fainted_scratch();
        fainted_battler.set_status1(Status1::Healthy);
        self.clear_infatuation_from(BattlerSide::from_is_player(fainted_is_player));
        // `FaintClearSetData` resets the battler's history, Perish Song
        // countdown and Truant counter (`battle_main.c:3288`-`:3289`, `:3314`-`:3319`).
        self.battler_states[BattlerSide::from_is_player(fainted_is_player).index()] =
            BattlerState::default();
    }

    fn execute_stat_change_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_stat_change_move(&self.dex, move_id, attacker, defender, rng)?
        };

        match outcome {
            StatChangeOutcome::Miss => {
                events.push(BattleEvent::Missed {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            StatChangeOutcome::AbilityProtected { change, ability } => {
                events.push(BattleEvent::StatLossPrevented {
                    by_player: attacker_is_player,
                    move_id,
                    stat: change.stat,
                    ability,
                });
            }
            StatChangeOutcome::SoundproofProtected => {
                events.push(BattleEvent::SoundproofProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            StatChangeOutcome::Applied {
                change,
                new_stage,
                capped,
            } => {
                let subject_is_player = if change.affects_user() {
                    attacker_is_player
                } else {
                    !attacker_is_player
                };
                let subject = if subject_is_player {
                    &mut self.player
                } else {
                    &mut self.enemy
                };
                set_stage(subject, change.stat, new_stage);

                let stat = change.stat;
                events.push(match (change.direction, capped) {
                    (StatChangeDirection::Lower, false) => BattleEvent::StatFell {
                        by_player: attacker_is_player,
                        move_id,
                        stat,
                        new_stage,
                        magnitude: change.magnitude.get(),
                    },
                    (StatChangeDirection::Lower, true) => BattleEvent::StatWontGoLower {
                        by_player: attacker_is_player,
                        move_id,
                        stat,
                    },
                    (StatChangeDirection::Raise, false) => BattleEvent::StatRose {
                        by_player: attacker_is_player,
                        move_id,
                        stat,
                        new_stage,
                        magnitude: change.magnitude.get(),
                    },
                    (StatChangeDirection::Raise, true) => BattleEvent::StatWontGoHigher {
                        by_player: attacker_is_player,
                        move_id,
                        stat,
                    },
                });
            }
        }
        Ok(())
    }

    fn execute_paralyze_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_paralyze_move(&self.dex, move_id, attacker, defender, rng)?
        };

        match outcome {
            ParalyzeOutcome::LimberProtected => {
                events.push(BattleEvent::LimberProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ParalyzeOutcome::Immune => {
                events.push(BattleEvent::NoEffect {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ParalyzeOutcome::AlreadyParalysed => {
                events.push(BattleEvent::AlreadyParalyzed {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ParalyzeOutcome::AlreadyStatused => {
                events.push(BattleEvent::ButItFailed {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ParalyzeOutcome::Miss => {
                events.push(BattleEvent::Missed {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ParalyzeOutcome::Applied => {
                let defender_ability = {
                    let defender = if attacker_is_player {
                        &mut self.enemy
                    } else {
                        &mut self.player
                    };
                    defender.set_status1(Status1::Paralysed);
                    defender.ability()
                };
                events.push(BattleEvent::Paralyzed {
                    by_player: attacker_is_player,
                    move_id,
                });
                // `MOVEEND_SYNCHRONIZE_TARGET` (`include/constants/battle_script_commands.h:392-410`)
                // runs the reflection right after the initial status message,
                // before the rest of move-end processing.
                if defender_ability == AbilityId::SYNCHRONIZE {
                    self.reflect_synchronize_paralysis(attacker_is_player, move_id, events);
                }
            }
        }
        Ok(())
    }

    /// A failed accuracy roll reports the same generic [`BattleEvent::Missed`]
    /// every other pipeline uses ([`Battle::execute_paralyze_move`],
    /// [`Battle::execute_stat_change_move`], [`Battle::execute_hit_move`]),
    /// even though upstream's own miss branch for this script
    /// (`BattleScript_ButItFailed`, `data/battle_scripts_1.s:910,1017`) differs
    /// textually from theirs: this crate already collapses every accuracy-roll
    /// failure other than [`crate::hit::classify_accuracy_failure`]'s type-aware
    /// cases onto one event, so confusion keeps that established convention
    /// rather than adding a one-off exception.
    fn execute_confuse_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_confuse_move(&self.dex, move_id, attacker, defender, rng)?
        };

        match outcome {
            ConfuseOutcome::OwnTempoProtected => {
                events.push(BattleEvent::OwnTempoProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ConfuseOutcome::AlreadyConfused => {
                events.push(BattleEvent::AlreadyConfused {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ConfuseOutcome::Miss => {
                events.push(BattleEvent::Missed {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            ConfuseOutcome::Applied { turns } => {
                let defender = if attacker_is_player {
                    &mut self.enemy
                } else {
                    &mut self.player
                };
                defender.volatiles_mut().set_confusion(turns);
                events.push(BattleEvent::ConfusionInflicted {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
        }
        Ok(())
    }

    /// `BattleScript_EffectLeechSeed`'s `setseeded` (`Cmd_setseeded`,
    /// `src/battle_script_commands.c:6718`-`:6738`). An accuracy miss and an
    /// already-seeded target both report [`BattleEvent::LeechSeedEvaded`]
    /// (their shared `B_MSG_LEECH_SEED_MISS`, which names the target rather
    /// than the attacker's generic miss), and a Grass-type target reports
    /// [`BattleEvent::NoEffect`] (`B_MSG_LEECH_SEED_FAIL`).
    fn execute_leech_seed_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_leech_seed_move(&self.dex, move_id, attacker, defender, rng)?
        };
        match outcome {
            LeechSeedOutcome::Miss | LeechSeedOutcome::AlreadySeeded => {
                events.push(BattleEvent::LeechSeedEvaded {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            LeechSeedOutcome::GrassImmune => {
                events.push(BattleEvent::NoEffect {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            LeechSeedOutcome::Applied => {
                let defender = if attacker_is_player {
                    &mut self.enemy
                } else {
                    &mut self.player
                };
                defender
                    .volatiles_mut()
                    .set_seeded_by(BattlerSide::from_is_player(attacker_is_player));
                events.push(BattleEvent::Seeded {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
        }
        Ok(())
    }

    /// Reflects a Synchronize holder's freshly-applied paralysis back onto
    /// the original attacker, re-entering `SetMoveEffect` for
    /// `MOVE_EFFECT_AFFECTS_USER` (`src/battle_util.c:2971`-`:2984`).
    fn reflect_synchronize_paralysis(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let original_attacker = if attacker_is_player {
            &self.player
        } else {
            &self.enemy
        };
        match resolve_synchronize_reflection(original_attacker) {
            SynchronizeReflectionOutcome::LimberProtected => {
                events.push(BattleEvent::SynchronizeLimberProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            SynchronizeReflectionOutcome::AlreadyStatused => {}
            SynchronizeReflectionOutcome::Applied => {
                let original_attacker = if attacker_is_player {
                    &mut self.player
                } else {
                    &mut self.enemy
                };
                original_attacker.set_status1(Status1::Paralysed);
                events.push(BattleEvent::ParalyzedBySynchronize {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
        }
    }

    /// Reflects a Synchronize holder's freshly-applied poison back onto the
    /// original attacker, re-entering `SetMoveEffect` for
    /// `MOVE_EFFECT_AFFECTS_USER` (`src/battle_util.c:2971`-`:2986`); see
    /// [`resolve_synchronize_poison_reflection`] for the guard order.
    fn reflect_synchronize_poison(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let original_attacker = if attacker_is_player {
            &self.player
        } else {
            &self.enemy
        };
        match resolve_synchronize_poison_reflection(original_attacker) {
            SynchronizePoisonReflectionOutcome::ImmunityProtected => {
                events.push(BattleEvent::SynchronizeImmunityProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            SynchronizePoisonReflectionOutcome::TypeProtected => {
                events.push(BattleEvent::SynchronizePoisonOrSteelTypeProtected {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
            SynchronizePoisonReflectionOutcome::AlreadyStatused => {}
            SynchronizePoisonReflectionOutcome::Applied => {
                let original_attacker = if attacker_is_player {
                    &mut self.player
                } else {
                    &mut self.enemy
                };
                original_attacker.set_status1(Status1::Poisoned);
                events.push(BattleEvent::PoisonedBySynchronize {
                    by_player: attacker_is_player,
                    move_id,
                });
            }
        }
    }

    const fn battler_mut(&mut self, is_player: bool) -> &mut crate::pokemon::BattlePokemon {
        if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        }
    }

    const fn battlers(
        &self,
        attacker_is_player: bool,
    ) -> (
        &crate::pokemon::BattlePokemon,
        &crate::pokemon::BattlePokemon,
    ) {
        if attacker_is_player {
            (&self.player, &self.enemy)
        } else {
            (&self.enemy, &self.player)
        }
    }
}

#[cfg(test)]
mod pipeline_agreement_tests {
    use assets::{MoveId, MOVES_COUNT};

    use super::*;
    use crate::damage::STRUGGLE;

    /// Independent expectation: every supported effect and its pipeline.
    /// Effects absent here are unsupported. Raw IDs on purpose: this numeric
    /// table-mapping contract shares no constants with the classifier.
    const EXPECTED: &[(&[u8], MovePipeline)] = &[
        (
            &[
                10, 11, 13, 16, 18, 19, 20, 23, 24, 50, 51, 52, 53, 54, 58, 59, 60, 62,
            ],
            MovePipeline::StatChange,
        ),
        (&[205], MovePipeline::Tickle),
        (&[3], MovePipeline::Drain),
        (&[40, 41, 87, 88, 130], MovePipeline::FixedDamage),
        (&[189], MovePipeline::Endeavor),
        (&[29, 44, 77], MovePipeline::MultiHit),
        (&[47, 85, 174], MovePipeline::Flag),
        (&[156], MovePipeline::DefenseCurl),
        (&[67], MovePipeline::Paralyze),
        (&[66], MovePipeline::Poison),
        (&[167], MovePipeline::Burn),
        (&[49], MovePipeline::Confuse),
        (&[84], MovePipeline::LeechSeed),
        (&[117], MovePipeline::Rollout),
        (&[99], MovePipeline::Flail),
        (&[190], MovePipeline::Eruption),
        (&[158], MovePipeline::FakeOut),
        (&[120], MovePipeline::Attract),
        (&[187], MovePipeline::Yawn),
        (&[25], MovePipeline::Haze),
        (&[32, 157], MovePipeline::RestoreHp),
        (&[193], MovePipeline::Refresh),
        (&[143], MovePipeline::PsychUp),
        (&[91], MovePipeline::PainSplit),
        (&[171], MovePipeline::Smellingsalt),
        (&[92], MovePipeline::Snore),
        (&[100], MovePipeline::Spite),
        (&[1], MovePipeline::Sleep),
        (&[113], MovePipeline::Foresight),
        (&[201], MovePipeline::MudSport),
        (
            &[
                0, 2, 6, 12, 14, 15, 17, 21, 22, 31, 43, 48, 55, 56, 61, 63, 64, 68, 69, 70, 71,
                73, 74, 76, 78, 96, 101, 103, 110, 125, 131, 138, 140, 141, 150, 163, 182, 204,
                209,
            ],
            MovePipeline::OrdinaryHit,
        ),
    ];

    fn expected_pipeline(effect: MoveEffect) -> Option<MovePipeline> {
        let mut found = EXPECTED
            .iter()
            .filter(|(effects, _)| effects.contains(&effect.0))
            .map(|(_, pipeline)| *pipeline);
        let first = found.next();
        assert!(found.next().is_none(), "effect {effect:?} listed twice");
        first
    }

    /// Independent admission oracle: accepts a move when the ordinary-hit gate or any
    /// specialized pipeline gate accepts it, and otherwise reports the ordinary-hit
    /// error. It shares no code with the classifier, so a change to either side fails
    /// the agreement test.
    fn oracle_ensure_executable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
        match crate::hit::ensure_resolvable(dex, move_id) {
            Ok(()) => Ok(()),
            Err(hit_error) => {
                let accepted = crate::stat_change::ensure_resolvable(dex, move_id).is_ok()
                    || crate::drain::ensure_resolvable(dex, move_id).is_ok()
                    || crate::fixed_damage::ensure_resolvable(dex, move_id).is_ok()
                    || crate::fixed_damage::ensure_endeavor_resolvable(dex, move_id).is_ok()
                    || crate::multi_hit::ensure_resolvable(dex, move_id).is_ok()
                    || crate::flag_move::ensure_resolvable(dex, move_id).is_ok()
                    || crate::defense_curl::ensure_resolvable(dex, move_id).is_ok()
                    || crate::paralyze::ensure_resolvable(dex, move_id).is_ok()
                    || crate::poison_move::ensure_resolvable(dex, move_id).is_ok()
                    || crate::burn_move::ensure_resolvable(dex, move_id).is_ok()
                    || crate::confuse::ensure_resolvable(dex, move_id).is_ok()
                    || crate::leech_seed::ensure_resolvable(dex, move_id).is_ok()
                    || crate::rollout::ensure_resolvable(dex, move_id).is_ok()
                    || crate::flail::ensure_resolvable(dex, move_id).is_ok()
                    || crate::eruption::ensure_resolvable(dex, move_id).is_ok()
                    || move_id == MoveId::FAKE_OUT
                    || crate::attract::ensure_resolvable(dex, move_id).is_ok()
                    || move_id == MoveId::TICKLE
                    || move_id == MoveId::YAWN
                    || move_id == MoveId::HAZE
                    || matches!(
                        move_id,
                        MoveId::RECOVER
                            | MoveId::SLACK_OFF
                            | MoveId::SOFT_BOILED
                            | MoveId::MILK_DRINK
                            | MoveId::REFRESH
                    )
                    || move_id == MoveId::PSYCH_UP
                    || move_id == MoveId::PAIN_SPLIT
                    || move_id == MoveId::SMELLING_SALT
                    || move_id == MoveId::SNORE
                    || move_id == MoveId::SPITE
                    || matches!(move_id, MoveId::FORESIGHT | MoveId::ODOR_SLEUTH)
                    || move_id == MoveId::MUD_SPORT
                    || matches!(
                        move_id,
                        MoveId::HYPNOSIS
                            | MoveId::SING
                            | MoveId::SLEEP_POWDER
                            | MoveId::LOVELY_KISS
                            | MoveId::SPORE
                            | MoveId::GRASS_WHISTLE
                    );
                if accepted {
                    Ok(())
                } else {
                    Err(hit_error)
                }
            }
        }
    }

    #[test]
    fn every_effect_maps_to_the_expected_pipeline() {
        // Raw sweep of every effect byte against the raw `EXPECTED` table.
        for raw in u8::MIN..=u8::MAX {
            let effect = MoveEffect(raw);
            let candidate = MovePipeline::candidate_for_effect(effect).0;
            // Unsupported effects fall back to the ordinary-hit candidate,
            // which then rejects them in `for_move`.
            assert_eq!(
                candidate,
                expected_pipeline(effect).unwrap_or(MovePipeline::OrdinaryHit),
                "effect {effect:?}"
            );
        }
    }

    #[test]
    fn admission_and_dispatch_agree_for_every_move() {
        let dex = Dex::new();
        let mut admitted = 0_usize;
        for raw in 0..MOVES_COUNT {
            let move_id = MoveId(u16::try_from(raw).expect("move id fits u16"));
            let effect = dex.move_data(move_id).expect("known move").effect;
            let classified = MovePipeline::for_move(&dex, move_id);
            assert_eq!(
                crate::battle::ensure_executable(&dex, move_id),
                oracle_ensure_executable(&dex, move_id),
                "{move_id:?}"
            );
            assert_eq!(
                classified.map(|_| ()),
                oracle_ensure_executable(&dex, move_id),
                "{move_id:?}"
            );
            if let Ok(pipeline) = classified {
                admitted += 1;
                let expected = if move_id == STRUGGLE {
                    MovePipeline::OrdinaryHit
                } else {
                    expected_pipeline(effect).expect("admitted effect is listed")
                };
                assert_eq!(pipeline, expected, "{move_id:?}");
            } else if move_id != STRUGGLE {
                assert!(
                    expected_pipeline(effect).is_none()
                        || dex.move_data(move_id).expect("known move").power == 0
                        || dex
                            .move_data(move_id)
                            .expect("known move")
                            .move_type
                            .battle_type()
                            .is_none(),
                    "{move_id:?} has a supported effect but is refused"
                );
            }
        }
        assert!(admitted > 0);
    }

    #[test]
    fn unknown_move_is_refused() {
        let dex = Dex::new();
        assert!(matches!(
            MovePipeline::for_move(&dex, MoveId(60_000)),
            Err(BattleError::UnknownMove(_))
        ));
    }
}

#[cfg(test)]
mod absorbing_ability_tests {
    use assets::{MoveId, SpeciesId};

    use super::*;
    use crate::pokemon::{BattlePokemon, Ivs};
    use crate::script_rng::SequenceRng;

    const MAX_IVS: Ivs = Ivs {
        hp: 31,
        attack: 31,
        defense: 31,
        speed: 31,
        sp_attack: 31,
        sp_defense: 31,
    };

    /// Drives the executor's Flash Fire arm directly with the outcome
    /// `damage_core` reports for Ember; `tests/turn_engine/thaw_hit.rs` covers
    /// the same arm through Flame Wheel on a real `Battle`.
    #[test]
    fn a_flash_fire_outcome_latches_the_defender_and_reports_the_boost_once() {
        let dex = Dex::new();
        let mon = |species: u16| {
            BattlePokemon::new(
                &dex,
                SpeciesId(species),
                5,
                MAX_IVS,
                0,
                vec![MoveId::SCRATCH],
            )
            .unwrap()
        };
        let mut rng = SequenceRng::new([0, 0, 0]);
        let mut battle = Battle::new(Dex::new(), mon(19), mon(136), false, &mut rng).unwrap();
        let mut events = Vec::new();

        for first_activation in [true, false] {
            battle.apply_absorbing_ability(
                true,
                MoveId::EMBER,
                HitOutcome::FlashFireBlocked { first_activation },
                &mut events,
            );
        }

        assert!(battle.enemy.volatiles().flash_fire);
        assert!(!battle.player.volatiles().flash_fire);
        let boosted: Vec<bool> = events
            .iter()
            .map(|event| match event {
                BattleEvent::FlashFireAbsorbed { boosted, .. } => *boosted,
                other => panic!("unexpected event {other:?}"),
            })
            .collect();
        assert_eq!(boosted, [true, false]);
    }
}

#[cfg(test)]
mod flinch_adapter_tests {
    use assets::{MoveId, SpeciesId};

    use super::*;
    use crate::pokemon::{BattlePokemon, Ivs};
    use crate::script_rng::SequenceRng;

    const MAX_IVS: Ivs = Ivs {
        hp: 31,
        attack: 31,
        defense: 31,
        speed: 31,
        sp_attack: 31,
        sp_defense: 31,
    };

    fn battle() -> Battle {
        let mon = |species: u16| {
            BattlePokemon::new(
                &Dex::new(),
                SpeciesId(species),
                5,
                MAX_IVS,
                0,
                vec![MoveId::TACKLE],
            )
            .unwrap()
        };
        let mut rng = SequenceRng::new([0, 0]);
        Battle::new(Dex::new(), mon(19), mon(288), false, &mut rng).unwrap()
    }

    #[test]
    fn a_landed_flinch_flags_a_target_whose_slot_is_still_ahead() {
        let mut battle = battle();
        battle.acted_this_turn = [true, false];
        battle.apply_secondary_flinch(true, MoveId::HEADBUTT, false, &mut Vec::new());
        assert!(battle.enemy.volatiles().flinched);
        assert!(!battle.player.volatiles().flinched);

        battle.acted_this_turn = [false, true];
        battle.apply_secondary_flinch(false, MoveId::HEADBUTT, false, &mut Vec::new());
        assert!(battle.player.volatiles().flinched);
    }

    #[test]
    fn a_target_that_already_acted_is_never_flagged() {
        let mut battle = battle();
        battle.acted_this_turn = [true, true];
        battle.apply_secondary_flinch(true, MoveId::HEADBUTT, false, &mut Vec::new());
        battle.apply_secondary_flinch(false, MoveId::HEADBUTT, false, &mut Vec::new());
        assert!(!battle.enemy.volatiles().flinched);
        assert!(!battle.player.volatiles().flinched);
    }

    #[test]
    fn a_fainted_target_is_never_flagged() {
        let mut battle = battle();
        battle.acted_this_turn = [true, false];
        let max_hp = battle.enemy.stats().max_hp;
        battle.enemy.apply_damage(max_hp);
        assert!(battle.enemy.is_fainted());
        battle.apply_secondary_flinch(true, MoveId::HEADBUTT, false, &mut Vec::new());
        assert!(!battle.enemy.volatiles().flinched);
    }

    #[test]
    fn a_flinch_application_draws_nothing_and_emits_no_event() {
        let mut battle = battle();
        let mut events = Vec::new();
        let mut rng = SequenceRng::new([]);
        let reflection = battle.apply_hit_secondary_effect(
            true,
            MoveId::HEADBUTT,
            SecondaryApplication::Flinch,
            &mut rng,
            &mut events,
        );
        assert!(reflection.is_none());
        assert!(events.is_empty());
        assert!(battle.enemy.volatiles().flinched);
        rng.assert_exhausted();
    }

    fn inner_focus_battle() -> Battle {
        let mon = |species: u16| {
            BattlePokemon::new(
                &Dex::new(),
                SpeciesId(species),
                5,
                MAX_IVS,
                0,
                vec![MoveId::TACKLE],
            )
            .unwrap()
        };
        let mut rng = SequenceRng::new([0, 0]);
        let battle = Battle::new(Dex::new(), mon(19), mon(41), false, &mut rng).unwrap();
        assert_eq!(battle.enemy.ability(), AbilityId::INNER_FOCUS);
        battle
    }

    #[test]
    fn a_certain_flinch_flags_a_pending_target_silently() {
        let mut battle = battle();
        battle.acted_this_turn = [true, false];
        let mut events = Vec::new();
        battle.apply_secondary_flinch(true, MoveId::FAKE_OUT, true, &mut events);
        assert!(battle.enemy.volatiles().flinched);
        assert!(events.is_empty());
    }

    #[test]
    fn inner_focus_reports_a_certain_flinch_and_stays_unflagged() {
        let mut battle = inner_focus_battle();
        battle.acted_this_turn = [true, false];
        let mut events = Vec::new();
        battle.apply_secondary_flinch(true, MoveId::FAKE_OUT, true, &mut events);
        assert!(!battle.enemy.volatiles().flinched);
        assert_eq!(
            events,
            [BattleEvent::InnerFocusProtected {
                by_player: true,
                move_id: MoveId::FAKE_OUT,
            }]
        );
    }

    #[test]
    fn inner_focus_prevention_precedes_the_already_acted_test() {
        let mut battle = inner_focus_battle();
        battle.acted_this_turn = [true, true];
        let mut events = Vec::new();
        battle.apply_secondary_flinch(true, MoveId::FAKE_OUT, true, &mut events);
        assert_eq!(events.len(), 1);
        assert!(!battle.enemy.volatiles().flinched);
    }

    #[test]
    fn inner_focus_skips_a_chance_flinch_silently() {
        let mut battle = inner_focus_battle();
        battle.acted_this_turn = [true, false];
        let mut events = Vec::new();
        battle.apply_secondary_flinch(true, MoveId::HEADBUTT, false, &mut events);
        assert!(events.is_empty());
        assert!(!battle.enemy.volatiles().flinched);
    }

    #[test]
    fn a_fainted_inner_focus_target_reports_nothing() {
        let mut battle = inner_focus_battle();
        battle.acted_this_turn = [true, false];
        let max_hp = battle.enemy.stats().max_hp;
        battle.enemy.apply_damage(max_hp);
        let mut events = Vec::new();
        battle.apply_secondary_flinch(true, MoveId::FAKE_OUT, true, &mut events);
        assert!(events.is_empty());
        assert!(!battle.enemy.volatiles().flinched);
    }
}
