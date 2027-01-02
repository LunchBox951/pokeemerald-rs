//! Admission and resolution for ordinary single-target damaging moves.
//!
//! Resolution consumes accuracy, critical-hit, damage-variance, and trailing
//! effect-chance draws in that order. Accuracy bypasses and critical-hit
//! suppression omit their respective draws. A failed accuracy roll stops
//! immediately, classified by [`classify_accuracy_failure`], while a type
//! immunity on a landed roll still consumes the damage and effect-chance
//! draws. Struggle skips the trailing effect-chance draw, and so does a
//! Take Down, Submission or Double-Edge hit that lands: its recoil is a
//! certain effect.

use assets::{AbilityId, Effectiveness, MoveData, MoveEffect, MoveId, Type};

use crate::ability::{
    burn_halves_damage, pinch_boosts_power, plus_minus_special_attack, suppresses_critical_hits,
    thick_fat_special_attack,
};
use crate::accuracy::accuracy_check;
use crate::critical::{crit_adjusted_stages, crit_roll, crit_stage};
use crate::damage::{
    aggregate_type_effectiveness_for, apply_damage_roll, apply_dual_type_effectiveness_for,
    apply_stab, base_damage_with_flash_fire, has_stab, BattleRng, DamageInput, MoveCategory,
    Weather, STRUGGLE,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::BattlePokemon;
use crate::secondary::{
    is_accuracy_down_hit_effect, is_all_stats_up_hit_effect, is_attack_down_hit_effect,
    is_confuse_hit_effect, is_defense_down_hit_effect, is_defense_up_hit_effect,
    is_flinch_hit_effect, is_overheat_effect, is_paralyze_hit_effect, is_poison_hit_effect,
    is_recoil_effect, is_special_attack_down_hit_effect, is_special_defense_down_hit_effect,
    is_speed_down_hit_effect, is_superpower_effect, is_thaw_hit_effect, spend_effect_chance_draw,
    trampoline_for_effect, SecondaryApplication,
};
use crate::stat_stage::StatStage;
use crate::volatile::field_sport_halves_power;

const ORDINARY_HIT_EFFECTS: [MoveEffect; 22] = [
    MoveEffect::HIT,
    MoveEffect::SPEED_UP,
    MoveEffect::SPECIAL_DEFENSE_UP,
    MoveEffect::ACCURACY_UP,
    MoveEffect::ALWAYS_HIT,
    MoveEffect::SPECIAL_ATTACK_DOWN,
    MoveEffect::SPECIAL_DEFENSE_DOWN,
    MoveEffect::HIGH_CRITICAL,
    MoveEffect::ACCURACY_UP_2,
    MoveEffect::EVASION_UP_2,
    MoveEffect::SPECIAL_ATTACK_DOWN_2,
    MoveEffect::ACCURACY_DOWN_2,
    MoveEffect::EVASION_DOWN_2,
    MoveEffect::EVASION_DOWN_HIT,
    MoveEffect::VITAL_THROW,
    MoveEffect::UNUSED_60,
    MoveEffect::QUICK_ATTACK,
    MoveEffect::UNUSED_6E,
    MoveEffect::UNUSED_83,
    MoveEffect::UNUSED_8D,
    MoveEffect::UNUSED_A3,
    // Shares `BattleScript_EffectHit`; its survival clamp is applied by
    // `resolve_hit` (`Cmd_adjustnormaldamage`, `battle_script_commands.c:1682`).
    MoveEffect::FALSE_SWIPE,
];

const CRITICAL_DAMAGE_MULTIPLIER: u32 = 2;
const CHARGE_DAMAGE_MULTIPLIER: u32 = 2;

/// The result of resolving one move against one target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HitOutcome {
    /// The accuracy check failed.
    Miss,
    /// The move connected, but the target was immune.
    NoEffect,
    /// A Ground move was blocked by the target's Levitate
    /// (`battle_script_commands.c:1375-1383`).
    LevitateBlocked,
    /// A powered move other than Struggle that was not strictly super
    /// effective was blocked by the target's Wonder Guard
    /// (`battle_script_commands.c:1409-1418`; Struggle bypasses `typecalc`).
    WonderGuardBlocked,
    /// The target's Volt Absorb or Water Absorb took the move
    /// (`ABILITYEFFECT_ABSORBING`, `battle_util.c:2681-2701`, `:2730-2744`).
    Absorbed {
        /// HP the target heals: a quarter of max HP floored to one, before the
        /// HP cap. Zero when the target is already at full HP, where upstream
        /// reports the move useless instead (`BattleScript_MonMadeMoveUseless`).
        healing: u32,
    },
    /// The target's Flash Fire took a Fire move (`battle_util.c:2703-2726`).
    ///
    /// Upstream also lets a frozen holder be hit, so a frozen Flash Fire
    /// holder never produces this outcome.
    FlashFireBlocked {
        /// Whether this activation latches the boost for the first time.
        first_activation: bool,
    },
    /// The move connected and dealt damage.
    Hit {
        /// HP of damage dealt. Zero when False Swipe connects with a target
        /// that already has one HP.
        damage: u32,
        /// Whether the hit was critical.
        is_critical: bool,
    },
}

/// Returns whether `effect` uses the ordinary-hit script.
///
/// False Swipe is included: upstream's `Cmd_adjustnormaldamage` caps its HP
/// loss at `hp - 1` (`battle_script_commands.c:1682-1686`), which
/// [`resolve_hit`] applies after the variance roll. Pursuit shares the script
/// but stays excluded because upstream redirects it outside it
/// (`battle_script_commands.c:8745`, `:9854`).
#[must_use]
pub fn is_ordinary_hit_effect(effect: MoveEffect) -> bool {
    ORDINARY_HIT_EFFECTS.contains(&effect)
}

fn ensure_damaging_hit(dex: &Dex, move_id: MoveId) -> Result<&MoveData, BattleError> {
    let move_data = dex.move_data(move_id)?;
    if move_data.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    if move_data.move_type.battle_type().is_none() {
        return Err(BattleError::UnsupportedMoveType(move_id));
    }
    Ok(move_data)
}

/// Validates that `move_id` can use [`resolve_hit`].
///
/// Validation completes before any state or RNG is touched.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::NonDamagingMove`],
/// [`BattleError::UnsupportedMoveType`], or
/// [`BattleError::UnsupportedMoveEffect`] for the corresponding unsupported
/// move property.
pub fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    let move_data = ensure_damaging_hit(dex, move_id)?;
    // `EFFECT_POISON_HIT`, `EFFECT_POISON_TAIL`, `EFFECT_PARALYZE_HIT`, `EFFECT_CONFUSE_HIT`, `EFFECT_SPEED_DOWN_HIT`,
    // `EFFECT_ACCURACY_DOWN_HIT`, `EFFECT_ATTACK_DOWN_HIT`,
    // `EFFECT_SPECIAL_ATTACK_DOWN_HIT`, `EFFECT_DEFENSE_DOWN_HIT`,
    // `EFFECT_SPECIAL_DEFENSE_DOWN_HIT`, `EFFECT_DEFENSE_UP_HIT`, `EFFECT_ALL_STATS_UP_HIT`,
    // `EFFECT_THAW_HIT`, `EFFECT_RECOIL`, `EFFECT_DOUBLE_EDGE`, `EFFECT_OVERHEAT`,
    // `EFFECT_SUPERPOWER` and the two flinch wrappers resolve through this same damage script
    // while keeping their own trampoline dispatch in `spend_effect_chance_draw`.
    if !is_ordinary_hit_effect(move_data.effect)
        && !is_poison_hit_effect(move_data.effect)
        && !is_paralyze_hit_effect(move_data.effect)
        && !is_confuse_hit_effect(move_data.effect)
        && !is_speed_down_hit_effect(move_data.effect)
        && !is_accuracy_down_hit_effect(move_data.effect)
        && !is_attack_down_hit_effect(move_data.effect)
        && !is_special_attack_down_hit_effect(move_data.effect)
        && !is_defense_down_hit_effect(move_data.effect)
        && !is_special_defense_down_hit_effect(move_data.effect)
        && !is_defense_up_hit_effect(move_data.effect)
        && !is_all_stats_up_hit_effect(move_data.effect)
        && !is_thaw_hit_effect(move_data.effect)
        && !is_flinch_hit_effect(move_data.effect)
        && !is_recoil_effect(move_data.effect)
        && !is_overheat_effect(move_data.effect)
        && !is_superpower_effect(move_data.effect)
        && move_id != STRUGGLE
    {
        return Err(BattleError::UnsupportedMoveEffect(move_id));
    }
    Ok(())
}

/// Runs the accuracy stage of a move against a battler.
///
/// Always-hit effects consume no RNG value. Other effects consume one. A
/// defender carrying Foresight contributes a neutral Evasion stage, so its
/// raised or lowered Evasion is ignored while the attacker's Accuracy stage
/// and ability modifier still apply (`Cmd_accuracycheck`,
/// `src/battle_script_commands.c:1128`-`:1142`).
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] before drawing when `move_id` is not
/// in `dex`.
pub fn accuracy_roll(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<bool, BattleError> {
    let move_data = dex.move_data(move_id)?;
    Ok(accuracy_check(
        move_data.accuracy,
        move_data.effect,
        move_data.move_type,
        attacker.ability(),
        attacker.stages().accuracy,
        defender_evasion_stage(defender),
        rng,
    ))
}

/// The Evasion stage an accuracy check reads from `defender`.
#[must_use]
pub(crate) fn defender_evasion_stage(defender: &BattlePokemon) -> StatStage {
    if defender.volatiles().foresight {
        StatStage::NEUTRAL
    } else {
        defender.stages().evasion
    }
}

/// Whether `defender`'s typing gives `move_type` no effect at all.
///
/// This is the `TYPE_MUL_NO_EFFECT` scan shared by `Cmd_typecalc` and
/// `CheckWonderGuardAndLevitate` (`battle_script_commands.c:1454-1469`), which
/// flags `MOVE_RESULT_DOESNT_AFFECT_FOE` when either defender type carries an
/// immunity row.
#[must_use]
pub(crate) fn defender_is_immune(move_type: Type, defender: &BattlePokemon) -> bool {
    aggregate_type_effectiveness_for(move_type, defender.types(), defender.volatiles().foresight)
        == Effectiveness::NoEffect
}

/// Whether a Ground `move_type` is blocked by Levitate on `ability` -- the
/// defender's true ability at execution, or trainer AI's guessed ability for
/// an unrevealed target.
///
/// Levitate outranks the type scan in both `Cmd_typecalc`
/// (`battle_script_commands.c:1375-1383`) and `CheckWonderGuardAndLevitate`
/// (`:1435-1443`), each of which returns as soon as it matches. Callers apply
/// the Struggle exemption themselves.
#[must_use]
pub(crate) fn defender_levitate_blocked(move_type: Type, ability: AbilityId) -> bool {
    move_type == Type::Ground && ability == AbilityId::LEVITATE
}

/// Whether `defender`'s Wonder Guard blocks a not-strictly-super-effective
/// `move_type`.
///
/// Both `Cmd_typecalc` (`battle_script_commands.c:1409-1418`) and
/// `CheckWonderGuardAndLevitate` (`:1490-1497`) read
/// `ModulateDmgByType`'s effectiveness flags rather than floored running
/// damage, so [`aggregate_type_effectiveness`] is the right input. Callers
/// apply the Struggle and zero-power exemptions themselves.
#[must_use]
pub(crate) fn defender_wonder_guard_blocked(move_type: Type, defender: &BattlePokemon) -> bool {
    defender.ability() == AbilityId::WONDER_GUARD
        && aggregate_type_effectiveness_for(
            move_type,
            defender.types(),
            defender.volatiles().foresight,
        ) != Effectiveness::SuperEffective
}

/// Classifies a failed accuracy roll without consuming an RNG draw.
///
/// `Cmd_accuracycheck` does not end a failed roll as a generic miss: after
/// setting `MOVE_RESULT_MISSED` it calls `CheckWonderGuardAndLevitate`
/// (`battle_script_commands.c:1175-1186`). That helper returns early for
/// Struggle and zero-power moves (`:1432-1433`), reports Levitate against a
/// Ground move (`:1435-1443`), flags `MOVE_RESULT_DOESNT_AFFECT_FOE` for a
/// typing immunity (`:1454-1469`), and lets Wonder Guard overwrite
/// `MISS_TYPE` with `B_MSG_AVOIDED_DMG` (`:1490-1497`). `Cmd_resultmessage`
/// then prefers Wonder Guard's message over the typing-immunity one
/// (`:2055-2059`, with `gMissStringIds` in `battle_message.c:890-897`), so the
/// observable order is Levitate, then Wonder Guard, then typing immunity, then
/// the generic miss.
///
/// The helper reads only move data and the defender, so classification adds no
/// draw to the single accuracy draw that failed.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] when `move_id` is not in `dex`, or
/// [`BattleError::UnsupportedMoveType`] when its type cannot participate in
/// battle calculations.
pub fn classify_accuracy_failure(
    dex: &Dex,
    move_id: MoveId,
    defender: &BattlePokemon,
) -> Result<HitOutcome, BattleError> {
    let move_data = dex.move_data(move_id)?;
    if move_id == STRUGGLE || move_data.power == 0 {
        return Ok(HitOutcome::Miss);
    }
    let move_type = move_data
        .move_type
        .battle_type()
        .ok_or(BattleError::UnsupportedMoveType(move_id))?;

    if defender_levitate_blocked(move_type, defender.ability()) {
        Ok(HitOutcome::LevitateBlocked)
    } else if defender_wonder_guard_blocked(move_type, defender) {
        Ok(HitOutcome::WonderGuardBlocked)
    } else if defender_is_immune(move_type, defender) {
        Ok(HitOutcome::NoEffect)
    } else {
        Ok(HitOutcome::Miss)
    }
}

/// Damage after critical-hit, STAB, and type rules but before damage variance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RawDamage {
    /// Damage before variance, or zero when the target is immune.
    pub damage: u32,
    /// Whether the hit was critical.
    pub is_critical: bool,
    /// Whether `damage` is zero because a Ground move met a Levitate holder,
    /// rather than an ordinary type immunity.
    pub levitate_blocked: bool,
    /// Whether `damage` is zero because Wonder Guard blocked a hit that was
    /// not strictly super effective, rather than an ordinary type immunity.
    pub wonder_guard_blocked: bool,
}

fn roll_critical_hit(
    move_effect: MoveEffect,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> bool {
    let defender_suppresses_critical_hits = suppresses_critical_hits(defender.ability());
    if critical_hits_suppressed || defender_suppresses_critical_hits {
        return false;
    }

    let critical_hit_stage = crit_stage(move_effect, attacker.volatiles().focus_energy);
    crit_roll(critical_hit_stage, rng)
}

fn damage_input(
    move_power: u32,
    move_type: Type,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    is_critical: bool,
) -> DamageInput {
    let move_category = MoveCategory::for_type(move_type);
    let (raw_attack, attack_stage) = attacker.damage_attacking_stat(move_category);
    let ability_adjusted_attack =
        thick_fat_special_attack(defender.ability(), move_type, raw_attack);
    let ability_adjusted_attack = plus_minus_special_attack(
        attacker.ability(),
        defender.ability(),
        move_category,
        ability_adjusted_attack,
    );
    let (defense, defense_stage) = defender.damage_defending_stat(move_category);
    let (attack_stage, defense_stage) =
        crit_adjusted_stages(attack_stage, defense_stage, is_critical);

    DamageInput {
        attacker_level: attacker.level(),
        power: move_power,
        move_type,
        attack_stat: ability_adjusted_attack,
        attack_stage,
        defense_stat: defense,
        defense_stage,
        attacker_burned: burn_halves_damage(attacker.ability(), attacker.status1()),
        reflect: false,
        light_screen: false,
        weather: Weather::None,
        is_solar_beam: false,
        attacker_pinch_boost: pinch_boosts_power(
            attacker.ability(),
            move_type,
            attacker.current_hp(),
            attacker.stats().max_hp,
        ),
        type_power_halved: field_sport_halves_power(
            move_type,
            attacker.volatiles(),
            defender.volatiles(),
        ),
    }
}

/// Calculates damage through type effectiveness, stopping before damage
/// variance.
///
/// The critical-hit draw is skipped when either the caller or defender's
/// ability suppresses critical hits. A Ground move against a Levitate holder
/// is zeroed before the type chart is consulted, matching
/// `Cmd_typecalc`'s dedicated Levitate branch upstream.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] or
/// [`BattleError::UnsupportedMoveType`] before drawing.
pub fn damage_before_roll(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<RawDamage, BattleError> {
    let power = u32::from(dex.move_data(move_id)?.power);
    damage_before_roll_with_power(
        dex,
        move_id,
        power,
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

/// [`damage_before_roll`] with the base power given by the caller, upstream's
/// `gDynamicBasePower` override (`battle_script_commands.c:1290`-`:1299`).
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] or
/// [`BattleError::UnsupportedMoveType`] before drawing.
pub(crate) fn damage_before_roll_with_power(
    dex: &Dex,
    move_id: MoveId,
    power: u32,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<RawDamage, BattleError> {
    damage_before_roll_scaled(
        dex,
        move_id,
        ScriptedDamage {
            power,
            multiplier: 1,
        },
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

/// The base power and calculated-damage multiplier a move script hands to
/// `Cmd_damagecalc` (`battle_script_commands.c:1290`-`:1303`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScriptedDamage {
    pub(crate) power: u32,
    pub(crate) multiplier: u32,
}

/// What `BattleScript_EffectSmellingsalt` leaves in `sDMG_MULTIPLIER` and the
/// effect byte before `attackcanceler` (`data/battle_scripts_1.s:2268`-`:2275`).
/// `jumptocalledmove` clears neither, so a disobedient battler's replacement
/// move inherits both unless its own script overwrites them
/// (`battle_script_commands.c:5743`-`:5751`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScriptCarry {
    /// `gBattleScripting.dmgMultiplier`, applied by `Cmd_damagecalc`.
    pub(crate) multiplier: u32,
    /// The certain `MOVE_EFFECT_REMOVE_PARALYSIS` byte, applied without a
    /// chance draw by `Cmd_seteffectwithchance` (`:2917`-`:2921`).
    pub(crate) certain_paralysis_cure: bool,
    /// The certain `MOVE_EFFECT_RECOIL_25` or `MOVE_EFFECT_RECOIL_33` byte a
    /// recoil script sets ahead of `attackcanceler`
    /// (`data/battle_scripts_1.s:897`-`:899`, `:2567`-`:2569`), applied to
    /// the user without a chance draw by the same branch.
    pub(crate) certain_recoil: Option<crate::secondary::RecoilFraction>,
}

impl ScriptCarry {
    /// Whether the effect byte holds a certain effect, which
    /// `Cmd_seteffectwithchance` applies on an effective hit in place of the
    /// chance draw (`battle_script_commands.c:2917`-`:2921`).
    pub(crate) fn has_certain_effect(self) -> bool {
        self.certain_paralysis_cure || self.certain_recoil.is_some()
    }
}

/// A move's base power with the [`ScriptCarry`] its script entered with: what
/// a hit resolution needs from the script that ran ahead of it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScriptedHit {
    pub(crate) power: u32,
    pub(crate) carry: ScriptCarry,
}

impl Default for ScriptCarry {
    fn default() -> Self {
        Self {
            multiplier: 1,
            certain_paralysis_cure: false,
            certain_recoil: None,
        }
    }
}

/// `SmellingSalt`'s script entry against `target`: the certain cure always,
/// the doubled multiplier only against a paralysed target. The target's
/// Substitute branch, which sets neither, is outside this battle model.
pub(crate) fn smellingsalt_carry(target: &BattlePokemon) -> ScriptCarry {
    ScriptCarry {
        multiplier: if target.status1().is_paralysed() {
            2
        } else {
            1
        },
        certain_paralysis_cure: true,
        certain_recoil: None,
    }
}

/// A recoil script's entry: the effect byte holds the certain recoil, which
/// replaces any byte an earlier script left, while `sDMG_MULTIPLIER` is not
/// written and keeps what it held.
pub(crate) fn recoil_carry(
    previous: ScriptCarry,
    fraction: crate::secondary::RecoilFraction,
) -> ScriptCarry {
    ScriptCarry {
        multiplier: previous.multiplier,
        certain_paralysis_cure: false,
        certain_recoil: Some(fraction),
    }
}

/// [`spend_effect_chance_draw`] for a move run with `carry` in the effect
/// byte. A move whose own script prepares an effect overwrites the byte, so
/// it resolves as usual; any other move on an effective hit applies the
/// carried certain cure or recoil without a draw, and a hit with no effect spends the
/// ordinary discarded chance draw (`battle_script_commands.c:2917`-`:2930`).
///
/// # Errors
///
/// Returns the errors of [`spend_effect_chance_draw`].
pub(crate) fn spend_effect_chance_draw_carrying(
    dex: &Dex,
    move_id: MoveId,
    attacker_ability: AbilityId,
    hit_had_effect: bool,
    defender: &BattlePokemon,
    carry: ScriptCarry,
    rng: &mut impl BattleRng,
) -> Result<SecondaryApplication, BattleError> {
    if hit_had_effect && !prepares_own_effect(dex, move_id)? {
        if carry.certain_paralysis_cure {
            return Ok(SecondaryApplication::RemoveParalysis);
        }
        if let Some(fraction) = carry.certain_recoil {
            return Ok(SecondaryApplication::Recoil { fraction });
        }
    }
    spend_effect_chance_draw(
        dex,
        move_id,
        attacker_ability,
        hit_had_effect,
        defender,
        rng,
    )
}

/// Whether the move's own script sets the effect byte, overwriting a carried
/// one: Struggle's recoil, Twineedle's poison, or a modeled secondary.
fn prepares_own_effect(dex: &Dex, move_id: MoveId) -> Result<bool, BattleError> {
    let effect = dex.move_data(move_id)?.effect;
    Ok(move_id == STRUGGLE
        || effect == MoveEffect::TWINEEDLE
        || trampoline_for_effect(effect).is_some())
}

/// [`damage_before_roll_with_power`] with the script's calculated-damage
/// multiplier applied after the critical multiplier, before Charge, STAB and
/// type effectiveness (`battle_script_commands.c:1296`).
fn damage_before_roll_scaled(
    dex: &Dex,
    move_id: MoveId,
    scripted: ScriptedDamage,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<RawDamage, BattleError> {
    let ScriptedDamage { power, multiplier } = scripted;
    let move_data = dex.move_data(move_id)?;
    let move_type = move_data
        .move_type
        .battle_type()
        .ok_or(BattleError::UnsupportedMoveType(move_id))?;

    let is_critical = roll_critical_hit(
        move_data.effect,
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    );
    let input = damage_input(power, move_type, attacker, defender, is_critical);

    let base_damage = base_damage_with_flash_fire(&input, attacker.volatiles().flash_fire);
    // `base_damage` saturates at `u32::MAX`, so these products saturate too: a
    // power past a move's table value (an Eruption from an imported record
    // whose HP exceeds its maximum) must not overflow them.
    let damage_after_critical = if is_critical {
        base_damage.saturating_mul(CRITICAL_DAMAGE_MULTIPLIER)
    } else {
        base_damage
    }
    .saturating_mul(multiplier);
    let damage_after_charge = if attacker.volatiles().charged_up() && move_type == Type::Electric {
        damage_after_critical.saturating_mul(CHARGE_DAMAGE_MULTIPLIER)
    } else {
        damage_after_critical
    };
    let levitate_blocked =
        move_id != STRUGGLE && defender_levitate_blocked(move_type, defender.ability());
    let wonder_guard_blocked =
        move_id != STRUGGLE && defender_wonder_guard_blocked(move_type, defender);
    let damage = if move_id == STRUGGLE {
        damage_after_charge
    } else if levitate_blocked || wonder_guard_blocked {
        0
    } else {
        let damage_after_stab = apply_stab(
            damage_after_charge,
            has_stab(attacker.types(), move_id, move_type),
        );
        apply_dual_type_effectiveness_for(
            damage_after_stab,
            move_type,
            defender.types(),
            defender.volatiles().foresight,
        )
    };

    Ok(RawDamage {
        damage,
        is_critical,
        levitate_blocked,
        wonder_guard_blocked,
    })
}

/// `ABILITYEFFECT_ABSORBING` for the defender's Volt Absorb, Water Absorb, or
/// Flash Fire (`battle_util.c:2676-2744`).
///
/// It runs after accuracy and before the critical-hit draw, so an absorbed
/// move consumes no further draws. The caller applies the heal or latch.
pub(crate) fn absorbing_outcome(
    dex: &Dex,
    move_id: MoveId,
    defender: &BattlePokemon,
) -> Result<Option<HitOutcome>, BattleError> {
    let move_data = dex.move_data(move_id)?;
    let move_type = move_data
        .move_type
        .battle_type()
        .ok_or(BattleError::UnsupportedMoveType(move_id))?;
    let absorbs_hp = match defender.ability() {
        AbilityId::VOLT_ABSORB => move_type == Type::Electric,
        AbilityId::WATER_ABSORB => move_type == Type::Water,
        AbilityId::FLASH_FIRE => {
            // `!(status1 & STATUS1_FREEZE)` (`battle_util.c:2704`): a frozen
            // holder takes the Fire move like any other target.
            return Ok(
                (move_type == Type::Fire && !defender.status1().is_frozen()).then_some(
                    HitOutcome::FlashFireBlocked {
                        first_activation: !defender.volatiles().flash_fire,
                    },
                ),
            );
        }
        _ => return Ok(None),
    };
    if !absorbs_hp || move_data.power == 0 {
        return Ok(None);
    }
    let max_hp = defender.stats().max_hp;
    let healing = if defender.current_hp() == max_hp {
        0
    } else {
        (max_hp / 4).max(1)
    };
    Ok(Some(HitOutcome::Absorbed { healing }))
}

/// Calculates a landed move's outcome through damage variance.
///
/// An absorbing ability ends the move first, before any draw.
/// Otherwise this always consumes a damage-variance draw, including for an immune
/// target. It consumes a preceding critical-hit draw unless critical hits are
/// suppressed.
///
/// # Errors
///
/// Returns the errors from [`damage_before_roll`] before the damage-variance
/// draw.
pub fn damage_core(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitOutcome, BattleError> {
    let power = u32::from(dex.move_data(move_id)?.power);
    damage_core_with_power(
        dex,
        move_id,
        power,
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

/// [`damage_core`] with the base power given by the caller; see
/// [`damage_before_roll_with_power`].
///
/// # Errors
///
/// Returns the errors from [`damage_before_roll_with_power`] before the
/// damage-variance draw.
pub(crate) fn damage_core_with_power(
    dex: &Dex,
    move_id: MoveId,
    power: u32,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitOutcome, BattleError> {
    damage_core_scaled(
        dex,
        move_id,
        ScriptedDamage {
            power,
            multiplier: 1,
        },
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

/// [`damage_core_with_power`] with the move script's calculated-damage
/// multiplier (`gBattleScripting.dmgMultiplier`) applied to the damage, not
/// to the base power; see [`damage_before_roll_scaled`] for where it lands.
///
/// # Errors
///
/// Returns the errors from [`damage_before_roll`] before the damage-variance
/// draw.
pub(crate) fn damage_core_with_multiplier(
    dex: &Dex,
    move_id: MoveId,
    scripted: ScriptedDamage,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitOutcome, BattleError> {
    damage_core_scaled(
        dex,
        move_id,
        scripted,
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

fn damage_core_scaled(
    dex: &Dex,
    move_id: MoveId,
    scripted: ScriptedDamage,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitOutcome, BattleError> {
    if let Some(absorbed) = absorbing_outcome(dex, move_id, defender)? {
        return Ok(absorbed);
    }
    let raw_damage = damage_before_roll_scaled(
        dex,
        move_id,
        scripted,
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )?;
    let damage = apply_damage_roll(raw_damage.damage, rng);

    if damage == 0 {
        if raw_damage.wonder_guard_blocked {
            Ok(HitOutcome::WonderGuardBlocked)
        } else if raw_damage.levitate_blocked {
            Ok(HitOutcome::LevitateBlocked)
        } else {
            Ok(HitOutcome::NoEffect)
        }
    } else {
        Ok(HitOutcome::Hit {
            damage,
            is_critical: raw_damage.is_critical,
        })
    }
}

/// [`resolve_hit`]'s full result: the damage verdict, plus what the trailing
/// effect-chance draw wants the caller to apply: to `defender`, or to the
/// attacker for [`SecondaryApplication::UserStatChange`] or
/// [`SecondaryApplication::UserStatChanges`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HitResolution {
    /// The damage verdict.
    pub outcome: HitOutcome,
    /// What the caller should apply, to `defender` subject to the caller's
    /// own post-damage faint check, or to the attacker for
    /// [`SecondaryApplication::Recoil`] and
    /// [`SecondaryApplication::UserStatChange`] and
    /// [`SecondaryApplication::UserAllStatsUp`] and
    /// [`SecondaryApplication::UserStatChanges`]
    /// ([`spend_effect_chance_draw`]).
    pub secondary_effect: SecondaryApplication,
}

/// `Cmd_adjustnormaldamage`'s `EFFECT_FALSE_SWIPE` clamp
/// (`battle_script_commands.c:1682-1686`): a hit that would reach the
/// target's remaining HP removes one HP fewer, so a target at one HP loses
/// none. It runs after the variance roll and spends no draw, and only a
/// connected [`HitOutcome::Hit`] is adjusted, so an immunity stays an
/// immunity. Substitute, Endure and Focus Band share this check upstream but
/// are not modelled.
fn survive_with_one_hp(
    dex: &Dex,
    move_id: MoveId,
    defender: &BattlePokemon,
    outcome: HitOutcome,
) -> Result<HitOutcome, BattleError> {
    if dex.move_data(move_id)?.effect != MoveEffect::FALSE_SWIPE {
        return Ok(outcome);
    }
    Ok(match outcome {
        HitOutcome::Hit {
            damage,
            is_critical,
        } => HitOutcome::Hit {
            damage: damage.min(defender.current_hp().saturating_sub(1)),
            is_critical,
        },
        other => other,
    })
}

/// Resolves an ordinary hit against one target.
///
/// A landed ordinary move consumes accuracy, critical-hit, damage-variance,
/// and effect-chance draws in order, subject to the documented bypasses.
/// Struggle omits the effect-chance stage because its recoil effect is outside
/// this function's damage-only contract; Take Down, Submission and Double-Edge
/// take it, and a landed hit signals [`SecondaryApplication::Recoil`] without
/// a draw.
///
/// # Errors
///
/// Returns the errors from [`ensure_resolvable`], [`accuracy_roll`],
/// [`classify_accuracy_failure`], [`damage_core`], or
/// [`spend_effect_chance_draw`]. Admission completes before any draw.
pub fn resolve_hit(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitResolution, BattleError> {
    ensure_resolvable(dex, move_id)?;
    let power = u32::from(dex.move_data(move_id)?.power);
    resolve_hit_with_power(
        dex,
        move_id,
        ScriptedHit {
            power,
            carry: ScriptCarry::default(),
        },
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

/// [`resolve_hit`] for an ordinary-hit move run at the base power a script
/// carried in `gDynamicBasePower` rather than its table power
/// (`battle_script_commands.c:1290`-`:1296`): a disobedient Flail's
/// replacement keeps the power Flail's script already computed.
///
/// # Errors
///
/// Returns the errors of [`resolve_hit`]; admission completes before any
/// draw.
pub(crate) fn resolve_hit_with_power(
    dex: &Dex,
    move_id: MoveId,
    script: ScriptedHit,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitResolution, BattleError> {
    ensure_resolvable(dex, move_id)?;
    resolve_admitted_hit(
        dex,
        move_id,
        script,
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

/// [`resolve_hit`] for a move whose script reaches the ordinary hit with a
/// base power of its own (`gDynamicBasePower`), whatever its effect.
///
/// The caller has already admitted the move's effect. Only the checks every
/// damaging hit shares run here, before any draw.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`], [`BattleError::NonDamagingMove`],
/// or [`BattleError::UnsupportedMoveType`] before drawing, and otherwise the
/// errors of [`resolve_hit`].
pub(crate) fn resolve_hit_at_power(
    dex: &Dex,
    move_id: MoveId,
    script: ScriptedHit,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitResolution, BattleError> {
    ensure_damaging_hit(dex, move_id)?;
    resolve_admitted_hit(
        dex,
        move_id,
        script,
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )
}

fn resolve_admitted_hit(
    dex: &Dex,
    move_id: MoveId,
    script: ScriptedHit,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    critical_hits_suppressed: bool,
    rng: &mut impl BattleRng,
) -> Result<HitResolution, BattleError> {
    let ScriptedHit { power, carry } = script;
    if !accuracy_roll(dex, move_id, attacker, defender, rng)? {
        return Ok(HitResolution {
            outcome: classify_accuracy_failure(dex, move_id, defender)?,
            secondary_effect: SecondaryApplication::None,
        });
    }

    let outcome = damage_core_with_multiplier(
        dex,
        move_id,
        ScriptedDamage {
            power,
            multiplier: carry.multiplier,
        },
        attacker,
        defender,
        critical_hits_suppressed,
        rng,
    )?;
    let outcome = survive_with_one_hp(dex, move_id, defender, outcome)?;

    let secondary_effect = if move_id == STRUGGLE
        || matches!(
            outcome,
            HitOutcome::Absorbed { .. } | HitOutcome::FlashFireBlocked { .. }
        ) {
        SecondaryApplication::None
    } else {
        // Wonder Guard's block carries `MOVE_RESULT_MISSED`, part of
        // upstream's `MOVE_RESULT_NO_EFFECT` bitmask
        // (`include/constants/battle.h:220-228`), so it suppresses a
        // secondary effect exactly like an ordinary `NoEffect` immunity.
        // Levitate's block sets the same flags (`battle_script_commands.c:1375-1378`);
        // the effect-chance draw is still spent (`:2923-2930`).
        let hit_had_effect = !matches!(
            outcome,
            HitOutcome::NoEffect | HitOutcome::WonderGuardBlocked | HitOutcome::LevitateBlocked
        );
        spend_effect_chance_draw_carrying(
            dex,
            move_id,
            attacker.ability(),
            hit_had_effect,
            defender,
            carry,
            rng,
        )?
    };

    Ok(HitResolution {
        outcome,
        secondary_effect,
    })
}

#[cfg(test)]
#[path = "hit/mud_sport_tests.rs"]
mod mud_sport_tests;
#[cfg(test)]
#[path = "hit/tests.rs"]
mod tests;
