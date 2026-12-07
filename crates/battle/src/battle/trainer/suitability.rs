//! `GetMostSuitableMonToSwitchInto`'s typing and most-damage passes: the
//! forced post-faint replacement selector [`TrainerContext::select_replacement`]
//! tries before falling back to party order.

use assets::{AbilityId, Effectiveness, MoveId, Type, TypeChart};

use crate::ability::{
    burn_halves_damage, pinch_boosts_power, plus_minus_special_attack, thick_fat_special_attack,
};
use crate::damage::{
    apply_dual_type_effectiveness, apply_stab, apply_type_effectiveness, base_damage, has_stab,
    DamageInput, MoveCategory, Weather,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::BattlePokemon;

use super::TrainerContext;

/// The neutral type-effectiveness baseline (`TYPE_MUL_NORMAL`).
const NEUTRAL_TYPE_SCORE: u32 = 10;

/// Power value of the OHKO moves, the only one the most-damage pass skips
/// (`pokeemerald/src/battle_ai_switch_items.c:776`).
const OHKO_POWER_SENTINEL: u8 = 1;

impl TrainerContext {
    /// The original slot of the healthy non-active member with the best
    /// typing score against `player` that also knows a super-effective move,
    /// else the next-best typing. Only the super-effective check honours
    /// `player`'s Levitate: the typing score reads no ability
    /// (`pokeemerald/src/battle_ai_switch_items.c:709`-`:733`).
    pub(super) fn most_suitable_by_type(
        &self,
        dex: &Dex,
        player: &BattlePokemon,
    ) -> Result<Option<usize>, BattleError> {
        let mut invalid = vec![false; self.non_active.len() + 1];
        loop {
            let mut best = None;
            let mut best_score = 0;
            for (slot, candidate) in self.candidates() {
                if invalid[slot] || candidate.is_fainted() {
                    continue;
                }
                let score = typing_suitability_score(player, candidate);
                if best_score < score {
                    best_score = score;
                    best = Some((slot, candidate));
                }
            }
            let Some((slot, candidate)) = best else {
                return Ok(None);
            };
            if has_super_effective_move(dex, candidate, player)? {
                return Ok(Some(slot));
            }
            invalid[slot] = true;
        }
    }

    /// The original slot of the healthy non-active member whose move scores
    /// highest against `player`, layered onto `resolving_move`'s stale base
    /// damage from `fainted`. The running best is a `u8`, reproducing
    /// upstream's `bestDmg` wraparound (ledger entry
    /// `GetMostSuitableMonToSwitchInto`).
    pub(super) fn most_suitable_by_damage(
        &self,
        dex: &Dex,
        fainted: &BattlePokemon,
        resolving_move: MoveId,
        player: &BattlePokemon,
    ) -> Result<Option<usize>, BattleError> {
        let Some(base) = stale_base_damage(dex, resolving_move, fainted, player)? else {
            return Ok(None);
        };
        let mut best_slot = None;
        let mut best_damage: u8 = 0;
        for (slot, candidate) in self.candidates() {
            if candidate.is_fainted() {
                continue;
            }
            for known in candidate.moves() {
                let Some(damage) =
                    candidate_move_damage(dex, known.move_id, base, fainted, player)?
                else {
                    continue;
                };
                if u32::from(best_damage) < damage {
                    best_damage = u8::try_from(damage % 256).expect("modulo 256 fits a byte");
                    best_slot = Some(slot);
                }
            }
        }
        Ok(best_slot)
    }
}

/// Scores `candidate`'s typing against `player`'s. Both of `player`'s type
/// slots apply even when equal, squaring the effect for a single-typed
/// `player` (`pokeemerald/src/battle_ai_switch_items.c:709`-`:710`). Unlike
/// [`apply_dual_type_effectiveness`], no minimum-one floor applies (`:605`-`:623`).
fn typing_suitability_score(player: &BattlePokemon, candidate: &BattlePokemon) -> u32 {
    let candidate_types = candidate.species_types();
    let player_types = player.types();
    let score = apply_raw_type_multiplier(NEUTRAL_TYPE_SCORE, player_types[0], candidate_types);
    apply_raw_type_multiplier(score, player_types[1], candidate_types)
}

/// Multiplies `score` by every [`TypeChart`] row of `attacking_type` hitting
/// a distinct defending slot, truncating each step
/// (`pokeemerald/src/battle_ai_switch_items.c:605`-`:627`).
fn apply_raw_type_multiplier(score: u32, attacking_type: Type, defending_types: [Type; 2]) -> u32 {
    let mut score = score;
    let distinct = defending_types[1] != defending_types[0];
    for &(atk, def, effectiveness) in TypeChart::rows() {
        if atk != attacking_type {
            continue;
        }
        if def == defending_types[0] {
            score = raw_multiply(score, effectiveness);
        }
        if distinct && def == defending_types[1] {
            score = raw_multiply(score, effectiveness);
        }
    }
    score
}

fn raw_multiply(score: u32, effectiveness: Effectiveness) -> u32 {
    score * u32::from(effectiveness.multiplier_x10()) / 10
}

/// Whether `defender`'s Levitate refuses `move_type`. Upstream's `TypeCalc`
/// skips the type chart after STAB and leaves the damage untouched, so the
/// most-damage pass keeps the STAB-multiplied base and the super-effective
/// flag is never set (`pokeemerald/src/battle_script_commands.c:1547`-`:1556`).
fn levitate_refuses(defender: &BattlePokemon, move_type: Type) -> bool {
    move_type == Type::Ground && defender.ability() == AbilityId::LEVITATE
}

/// Whether `candidate` knows a damaging move super effective against
/// `player`. An immunity row is terminal here, unlike in
/// [`most_suitable_type_effectiveness`]: a later super-effective row cannot
/// set the flag (`pokeemerald/src/battle_script_commands.c:1525`).
fn has_super_effective_move(
    dex: &Dex,
    candidate: &BattlePokemon,
    player: &BattlePokemon,
) -> Result<bool, BattleError> {
    for slot in candidate.moves() {
        let move_data = dex.move_data(slot.move_id)?;
        if move_data.power == 0 {
            continue;
        }
        let Some(move_type) = move_data.move_type.battle_type() else {
            continue;
        };
        if levitate_refuses(player, move_type) {
            continue;
        }
        let effectiveness =
            apply_dual_type_effectiveness(NEUTRAL_TYPE_SCORE, move_type, player.types());
        if effectiveness > NEUTRAL_TYPE_SCORE {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The most-damage pass's shared base damage from `resolving_move`, with
/// `fainted` attacking `player`, or `None` for a `???`-typed move.
/// `resolving_move`'s own power is never excluded, matching upstream's
/// unconditional `AI_CalcDmg`.
fn stale_base_damage(
    dex: &Dex,
    resolving_move: MoveId,
    fainted: &BattlePokemon,
    player: &BattlePokemon,
) -> Result<Option<u32>, BattleError> {
    let move_data = dex.move_data(resolving_move)?;
    let Some(move_type) = move_data.move_type.battle_type() else {
        return Ok(None);
    };
    let category = MoveCategory::for_type(move_type);
    let (attack_stat, attack_stage) = fainted.damage_attacking_stat(category);
    // Thick Fat halves raw Special Attack before stage scaling
    // (`pokemon.c:3202-3204`), after Huge/Pure Power as in the trainer AI.
    let attack_stat = thick_fat_special_attack(player.ability(), move_type, attack_stat);
    // Plus/Minus apply with the other active mon regardless of HP
    // (`pokemon.c:3207-3210`, `battle_util.c:3128-3137`).
    let attack_stat =
        plus_minus_special_attack(fainted.ability(), player.ability(), category, attack_stat);
    let (defense_stat, defense_stage) = player.damage_defending_stat(category);
    let input = DamageInput {
        attacker_level: fainted.level(),
        power: u32::from(move_data.power),
        move_type,
        attack_stat,
        attack_stage,
        defense_stat,
        defense_stage,
        attacker_burned: burn_halves_damage(fainted.ability(), fainted.status1()),
        reflect: false,
        light_screen: false,
        weather: Weather::None,
        is_solar_beam: false,
        attacker_pinch_boost: pinch_boosts_power(
            fainted.ability(),
            move_type,
            fainted.current_hp(),
            fainted.stats().max_hp,
        ),
    };
    Ok(Some(base_damage(&input)))
}

/// Layers `move_id`'s STAB (from `fainted`'s types, as upstream's `TypeCalc`
/// does) and type effectiveness against `defender` onto the shared `base`
/// from [`stale_base_damage`]; `None` for an OHKO move.
/// Struggle, `???`-typed moves and Levitate-refused moves skip the chart.
fn candidate_move_damage(
    dex: &Dex,
    move_id: MoveId,
    base: u32,
    fainted: &BattlePokemon,
    defender: &BattlePokemon,
) -> Result<Option<u32>, BattleError> {
    let move_data = dex.move_data(move_id)?;
    if move_data.power == OHKO_POWER_SENTINEL {
        return Ok(None);
    }
    // `battle_script_commands.c:1541`: Struggle returns before STAB.
    if move_id == MoveId::STRUGGLE {
        return Ok(Some(base));
    }
    let Some(move_type) = move_data.move_type.battle_type() else {
        return Ok(Some(base));
    };
    let damage = apply_stab(base, has_stab(fainted.types(), move_id, move_type));
    if levitate_refuses(defender, move_type) {
        return Ok(Some(damage));
    }
    Ok(Some(most_suitable_type_effectiveness(
        damage,
        move_type,
        defender.types(),
    )))
}

/// Applies each matching chart row to the running `damage`. Unlike
/// [`apply_dual_type_effectiveness`], an immune row is not terminal: a later
/// effective row floors the zeroed damage back to one
/// (`battle_script_commands.c:1504`-`:1506`, `:1570`-`:1580`).
fn most_suitable_type_effectiveness(
    damage: u32,
    attacking_type: Type,
    defender_types: [Type; 2],
) -> u32 {
    let mut damage = damage;
    let distinct = defender_types[1] != defender_types[0];
    for &(atk, def, effectiveness) in TypeChart::rows() {
        if atk != attacking_type {
            continue;
        }
        if def == defender_types[0] {
            damage = apply_type_effectiveness(damage, effectiveness);
        }
        if distinct && def == defender_types[1] {
            damage = apply_type_effectiveness(damage, effectiveness);
        }
    }
    damage
}

#[cfg(test)]
mod tests;
