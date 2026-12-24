//! Participant admission ahead of constructor RNG, and again for an enemy
//! Trace holder's return from the bench (`trace::ensure_trace_reentry_admissible`),
//! and the per-move ability-interaction screen shared by construction and turns.

use super::BattlePokemon;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::secondary;
use crate::status1::Status1;
use assets::{AbilityId, BattleEnvironment, MoveId, SpeciesId};

/// Whether admission refuses `ability` whatever its holder's status or volatiles.
const fn always_refused(ability: AbilityId) -> bool {
    matches!(
        ability,
        AbilityId::INTIMIDATE | AbilityId::DRIZZLE | AbilityId::DROUGHT | AbilityId::SAND_STREAM
    )
}

/// Refuses a participant whose ability interaction the turn engine does not model:
/// the move-end immunity cure (`battle_util.c:2873-2951`, which cures a Water Veil burn, a Magma Armor
/// freeze, an Immunity poisoning, and wakes an Insomnia or Vital Spirit sleeper),
/// Intimidate's entry and switch-in Attack drop (`:2559-2564`, `:3003-3016`, `:3074-3088`),
/// or the switch-in weather setters
/// Drizzle, Sand Stream, and Drought (`:2532-2558`), whose weather lifecycle is unmodelled.
/// A seeded Liquid Ooze holder is refused too: the inverted drain
/// (`data/battle_scripts_1.s:3275`-`:3276`) is unmodelled. So is an
/// infatuated Oblivious holder, whose move-end cure (`battle_util.c:2923`-
/// `:2941`) is unmodelled.
///
/// # Errors
///
/// Returns [`BattleError::UnportedAbilityInteraction`] for any refused combination.
pub fn ensure_participant_admissible(participant: &BattlePokemon) -> Result<(), BattleError> {
    let ability = participant.ability();
    let status = participant.status1();
    let confused = participant.volatiles().confused();
    let seeded = participant.volatiles().seeded();
    let infatuated = participant.volatiles().infatuated();
    let unported_interaction = match ability {
        AbilityId::LIMBER => status == Status1::Paralysed,
        AbilityId::IMMUNITY => status.is_poisoned_any(),
        AbilityId::WATER_VEIL => status == Status1::Burned,
        AbilityId::MAGMA_ARMOR => status == Status1::Frozen,
        AbilityId::OWN_TEMPO => confused,
        AbilityId::OBLIVIOUS => infatuated,
        AbilityId::LIQUID_OOZE => seeded,
        AbilityId::INSOMNIA | AbilityId::VITAL_SPIRIT => status.is_asleep(),
        _ => always_refused(ability),
    };
    if unported_interaction {
        Err(BattleError::UnportedAbilityInteraction(ability))
    } else {
        Ok(())
    }
}

/// Screens each participant that can still enter the battle.
pub(super) fn ensure_participants_admissible<'a>(
    participants: impl IntoIterator<Item = &'a BattlePokemon>,
) -> Result<(), BattleError> {
    participants
        .into_iter()
        .try_for_each(ensure_participant_admissible)
}

/// Screens `attacker` using `move_id` on `defender` for the ability
/// interactions the engine does not model. [`secondary::ensure_admissible`]
/// reads the defender's typing, so it screens both the current one and the one
/// the defender's own Camouflage would give it, before any draw.
///
/// A Forecast Castform's Camouflage is refused: Forecast would change its type
/// back at the next weather check, which is unmodelled.
///
/// # Errors
///
/// Returns [`BattleError::UnportedAbilityInteraction`] for a refused
/// interaction, or the move validation error of `move_id`.
pub(super) fn ensure_move_admissible(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    environment: Option<BattleEnvironment>,
) -> Result<(), BattleError> {
    if move_id == MoveId::CAMOUFLAGE
        && attacker.species() == SpeciesId::CASTFORM
        && attacker.ability() == AbilityId::FORECAST
    {
        return Err(BattleError::UnportedAbilityInteraction(AbilityId::FORECAST));
    }
    secondary::ensure_admissible(dex, move_id, attacker, defender)?;
    match after_camouflage(defender, environment) {
        Some(changed) => secondary::ensure_admissible(dex, move_id, attacker, &changed),
        None => Ok(()),
    }
}

/// `battler` as its own Camouflage would leave it, or `None` when it has no
/// Camouflage that could succeed.
fn after_camouflage(
    battler: &BattlePokemon,
    environment: Option<BattleEnvironment>,
) -> Option<BattlePokemon> {
    let new_type = environment?.camouflage_type();
    let can_use = battler
        .moves()
        .iter()
        .any(|slot| slot.move_id == MoveId::CAMOUFLAGE && slot.pp > 0);
    if !can_use || battler.types().contains(&new_type) {
        return None;
    }
    let mut changed = battler.clone();
    changed.set_temporary_type(new_type);
    Some(changed)
}

/// Refuses the ability `personality` selects for `species` when admission would refuse it
/// whatever its status, before a fixed-personality constructor spends RNG.
///
/// # Errors
///
/// Returns a dex lookup error for an unknown species, or
/// [`BattleError::UnportedAbilityInteraction`] for a selected always-refused ability.
pub(crate) fn ensure_selected_ability_admissible(
    dex: &Dex,
    species: SpeciesId,
    personality: u32,
) -> Result<(), BattleError> {
    let ability = crate::pokemon::initial_ability(dex.species(species)?, personality);
    if always_refused(ability) {
        return Err(BattleError::UnportedAbilityInteraction(ability));
    }
    Ok(())
}

/// Refuses a species with any ability slot admission would refuse whatever its status,
/// before a random-personality constructor spends RNG on a roll that could select it.
///
/// # Errors
///
/// Returns a dex lookup error for an unknown species, or
/// [`BattleError::UnportedAbilityInteraction`] for the first always-refused ability slot.
pub(crate) fn ensure_every_ability_slot_admissible(
    dex: &Dex,
    species: SpeciesId,
) -> Result<(), BattleError> {
    let refused = dex
        .species(species)?
        .abilities
        .into_iter()
        .find(|ability| always_refused(*ability));
    match refused {
        Some(ability) => Err(BattleError::UnportedAbilityInteraction(ability)),
        None => Ok(()),
    }
}
