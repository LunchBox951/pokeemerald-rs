//! Connects an eligible overworld landing to a completed wild battle.
//!
//! # RNG stream
//!
//! [`SharedRng`] lends the overworld-owned generator to battle code, keeping
//! encounter selection (including the level coin party slot 0's Hustle, Vital Spirit or
//! Pressure draws), opponent construction, battle initialization, and turns on one
//! stream. [`start_wild_battle`] consumes those construction draws in order, including the
//! held-item draw whose result is not modelled.
//! Only the frame-free draw order matches upstream: `VBlankCB_Battle`
//! (`battle_main.c:2085-2089`) advances the generator once per battle vblank, while this
//! headless driver has no battle-vblank interleaving. The callback remains pending in the
//! ledger.
//!
//! # Headless action policy
//!
//! With no battle menu, a wild battle attempts to run every turn: [`take_run_turn`], which
//! the running game plays through `flow::battle_sequence` with the battle's text and
//! [`advance_wild_battle`] plays with none. Scripted and
//! trainer battles use separate drivers because they require different legal actions. A
//! rolled encounter without a party lead is logged and dropped before construction, so it
//! spends no battle-construction draws.
//!
//! # Wild-battle loss
//!
//! A terminal battle is written back before its same-frame caller reads the outcome:
//! [`advance_wild_battle`] hands back every player-side member, and the caller files each
//! one that entered into its own saved slot. `BattleOutcome::PlayerLost` is the battle's
//! report that the whole party is exhausted (`Cmd_checkteamslost`,
//! `src/battle_script_commands.c:3534-3564`), and only it goes through the overworld
//! white-out (`CB2_EndWildBattle`, `src/battle_setup.c:602-616`), which heals the party
//! before another field frame can observe it.
//!
//! # Lead-health eligibility
//!
//! Wild losses white out in their terminal frame, the scripted first-battle conclusion heals
//! the lead after every outcome, and save loading heals the single-member Route 101 rescue
//! state that can otherwise contain a fainted lead. A fainted lead that survives anyway (an
//! imported save, or an undecodable reserve that keeps the party's HP total nonzero) is
//! refused by the shared lead screen (`lead_screen::ensure_lead_can_battle`), which disables
//! the encounter roll before any draw.

use battle::{
    Battle, BattleError, BattleEvent, BattlePokemon, BattleRng, Dex, Gender, Nature, PlayerAction,
    TurnError,
};
use engine::event_data::{EventData, VAR_REPEL_STEP_COUNT};
use engine::overworld::metatile_behavior::MB_NORMAL;
use engine::overworld::warp::WarpTrigger;
use engine::overworld::wild_encounter::{
    EncounterRateModifiers, RepelGate, WildEncounter, WildEncounterState,
};
use engine::overworld::{MapRuntime, TilePos};
use engine::rng::Rng;
use engine::save::{Pokemon, SaveBlock1};

use super::battle_finalize::{finalize_party_battle_turn, PartyBattleEnd};
use super::lead_screen::ensure_lead_can_battle;
use super::move_learn::settle_move_learn_prompts;
use crate::party::{first_repel_qualifying_level, LoadedLead};

/// Marks `lead` traded when its OT id differs from the save owner's -- the
/// id half of `IsOtherTrainer` (`pokemon.c:6611-6620`); a lead the save
/// boundary already classified traded by OT name stays so.
pub(super) fn classify_traded_lead(lead: BattlePokemon, player_trainer_id: u32) -> BattlePokemon {
    let traded = lead.is_traded_recipient() || lead.original_trainer_id() != player_trainer_id;
    lead.with_traded_recipient(traded)
}

pub(super) struct SharedRng<'a>(&'a mut Rng);

impl<'a> SharedRng<'a> {
    pub(super) fn new(rng: &'a mut Rng) -> Self {
        Self(rng)
    }
}

impl BattleRng for SharedRng<'_> {
    fn next_u16(&mut self) -> u16 {
        self.0.next_u16()
    }

    fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }
}

/// The saved and live state one step's encounter roll reads besides the map.
pub(super) struct StepEncounterInputs<'a> {
    pub(super) rate_modifiers: EncounterRateModifiers,
    /// Source of the saved `VAR_REPEL_STEP_COUNT`.
    pub(super) event_data: &'a EventData,
    /// All six saved party records, whatever the saved party count.
    pub(super) party: &'a [Pokemon],
    /// The owned lead, whose live HP and level override its saved slot.
    pub(super) lead: Option<&'a LoadedLead>,
}

impl<'a> StepEncounterInputs<'a> {
    /// The inputs for a step on `save1`'s party, with the owned `lead` over its saved slot.
    pub(super) fn new(
        rate_modifiers: EncounterRateModifiers,
        save1: &'a SaveBlock1,
        lead: Option<&'a LoadedLead>,
    ) -> Self {
        Self {
            rate_modifiers,
            event_data: &save1.event_data,
            party: &save1.player_party,
            lead,
        }
    }
}

impl StepEncounterInputs<'_> {
    /// `IsWildLevelAllowedByRepel`'s input (`src/wild_encounter.c:874-895`): a zero saved
    /// counter reads no party, otherwise the first usable member's level is looked up.
    fn repel_gate(&self) -> RepelGate {
        let steps = self
            .event_data
            .var_get(VAR_REPEL_STEP_COUNT)
            .expect("VAR_REPEL_STEP_COUNT is an ordinary variable id");
        if steps == 0 {
            return RepelGate::Inactive;
        }
        RepelGate::Active {
            first_qualifying_level: first_repel_qualifying_level(self.party, self.lead),
        }
    }
}

pub(super) fn roll_for_step(
    state: &mut WildEncounterState,
    rng: &mut Rng,
    map: assets::MapId,
    runtime: &MapRuntime<'_>,
    eligible_landing: Option<TilePos>,
    slot_zero_ability: Option<assets::AbilityId>,
    inputs: &StepEncounterInputs<'_>,
) -> Option<WildEncounter> {
    let (x, y) = eligible_landing?;
    let metatile_behavior = runtime.metatile_behavior(x, y).unwrap_or(MB_NORMAL);
    let encounter_header = assets::WildEncounterTable::new().get_by_map(map);
    state.check_standard_wild_encounter_with_repel(
        metatile_behavior,
        encounter_header,
        slot_zero_ability,
        inputs.rate_modifiers,
        inputs.repel_gate(),
        rng,
    )
}

/// The completed step `CheckStandardWildEncounter` (`:162`) is allowed to
/// roll on: one the door-shaped warp above it (`TryStartStepBasedScript`,
/// `:155-161`) has not already claimed by returning TRUE.
///
/// `TryArrowWarp` is deliberately not an input here. It sits at `:164-168`,
/// *below* the roll, so an arrow poll that is still open on a landing frame
/// can never suppress the roll -- it is the roll that suppresses the poll
/// (`arrow_poll_open`).
pub(super) fn roll_eligible_landing(
    landed: Option<TilePos>,
    door_warp: Option<WarpTrigger>,
) -> Option<TilePos> {
    landed.filter(|_| door_warp.is_none())
}

/// Whether `ProcessPlayerFieldInput` reaches `TryArrowWarp` (`:164-168`)
/// this frame: the player must be between steps -- upstream sets
/// `input->heldDirection` only at `T_TILE_CENTER`/`T_NOT_MOVING`
/// (`:95-112`) -- and nothing above `:164` may have claimed the frame
/// already.
pub(super) const fn arrow_poll_open(in_transit: bool, landing_claimed: bool) -> bool {
    !in_transit && !landing_claimed
}

/// Whether an earlier `ProcessPlayerFieldInput` step already claimed this frame; any
/// present warp counts, even `Unsupported` (`field_control_avatar.c:688-749`, `:817-820`, `:172`).
pub(super) const fn field_input_consumed(
    field_event_fired: bool,
    warp_trigger: Option<WarpTrigger>,
) -> bool {
    field_event_fired || warp_trigger.is_some()
}

/// What one map's land table asks of the lead: whether the turn engine can fight every
/// encounter it can roll, and the trapping opponents that can refuse the driver's Run.
///
/// Upstream's `CreateWildMon` (`wild_encounter.c:379`) cannot reject an unsupported
/// moveset. Rejecting one after this port rolled it would consume unmatched RNG draws, so
/// one unsupported entry disables encounter draws and bookkeeping for the whole map. A trap
/// is judged against the party instead ([`Self::trapper_holding`]): the driver always selects
/// Run, and the engine refuses that selection per runner, so a party the trap cannot hold
/// escapes and the map keeps rolling.
#[derive(Debug)]
pub(super) struct WildTableScreen {
    pub(super) map: assets::MapId,
    fightable: bool,
    trappers: Vec<BattlePokemon>,
    /// The holder last logged, so the diagnostic prints once per trapper rather than once
    /// per step.
    pub(super) reported_holder: Option<assets::SpeciesId>,
}

impl WildTableScreen {
    pub(super) fn of(map: assets::MapId) -> Self {
        let Some(land_encounters) = assets::WildEncounterTable::new()
            .get_by_map(map)
            .and_then(|header| header.land)
        else {
            return Self::fightable_with(map, Vec::new());
        };

        let dex = Dex::new();
        let mut trappers = Vec::new();
        for wild_slot in &land_encounters.mons {
            for level in wild_slot.min_level..=wild_slot.max_level {
                if let Err(error) = battle::ensure_wild_startable(&dex, wild_slot.species, level) {
                    eprintln!(
                        "wild encounter: {}'s land table can roll species {:?} at level {level}, \
                         which the battle engine can't fight yet ({error:?}) -- \
                         no encounters will roll on this map",
                        map.name(),
                        wild_slot.species,
                    );
                    return Self::with_verdict(map, false);
                }
            }
            trappers.extend(trapping_opponents(&dex, *wild_slot));
        }
        Self::fightable_with(map, trappers)
    }

    fn fightable_with(map: assets::MapId, trappers: Vec<BattlePokemon>) -> Self {
        Self {
            trappers,
            ..Self::with_verdict(map, true)
        }
    }

    pub(super) const fn with_verdict(map: assets::MapId, fightable: bool) -> Self {
        Self {
            map,
            fightable,
            trappers: Vec::new(),
            reported_holder: None,
        }
    }

    pub(super) const fn fightable(&self) -> bool {
        self.fightable
    }

    pub(super) const fn can_trap(&self) -> bool {
        !self.trappers.is_empty()
    }

    /// The species of the first opponent this table can roll whose trap refuses `lead`'s Run
    /// (`battle::escape::ensure_admissible`).
    pub(super) fn trapper_holding(&self, lead: &BattlePokemon) -> Option<assets::SpeciesId> {
        self.trappers
            .iter()
            .find(|trapper| battle::escape::ensure_admissible(lead, trapper).is_err())
            .map(BattlePokemon::species)
    }

    #[cfg(test)]
    pub(super) fn trappers(&self) -> &[BattlePokemon] {
        &self.trappers
    }
}

/// One opponent per ability slot of `wild_slot`'s species that carries a trap ability.
/// The ability slot follows the personality's low bit, and neither it nor the typing
/// depends on level; the caller has already screened every level of the slot.
fn trapping_opponents(dex: &Dex, wild_slot: assets::WildPokemon) -> Vec<BattlePokemon> {
    const ABILITY_SLOT_PERSONALITIES: [u32; 2] = [0, 1];
    ABILITY_SLOT_PERSONALITIES
        .into_iter()
        .map(|personality| {
            BattlePokemon::new(
                dex,
                wild_slot.species,
                wild_slot.min_level,
                battle::Ivs::default(),
                personality,
                battle::initial_moveset(wild_slot.species, wild_slot.min_level),
            )
            .expect("a table that passed `ensure_wild_startable` builds an opponent")
        })
        .filter(|opponent| {
            matches!(
                opponent.ability(),
                assets::AbilityId::SHADOW_TAG
                    | assets::AbilityId::ARENA_TRAP
                    | assets::AbilityId::MAGNET_PULL
            )
        })
        .collect()
}

fn consume_unmodelled_wild_held_item_draw(rng: &mut Rng) {
    // Upstream selects the wild mon's held item between opponent construction and battle
    // initialization (`SetWildMonHeldItem`, `pokemon.c:6678`). Held items are not modelled,
    // but consuming its draw preserves the frame-free shared RNG sequence.
    let _ = rng.next_u16();
}

#[cfg(test)]
/// [`start_wild_battle_with_lead_effects`] for a party that is only `player_lead`, whose
/// slot is 0.
pub(super) fn start_wild_battle(
    player_lead: BattlePokemon,
    encounter: WildEncounter,
    player_trainer_id: u32,
    rng: &mut Rng,
) -> Result<Battle, BattleError> {
    let synchronize_nature =
        (player_lead.ability() == assets::AbilityId::SYNCHRONIZE).then(|| player_lead.nature());
    let cute_charm_gender =
        crate::party::live_lead_cute_charm_wild_gender(&Dex::new(), &player_lead);
    start_wild_battle_with_lead_effects(
        player_lead,
        Vec::new(),
        synchronize_nature,
        cute_charm_gender,
        encounter,
        player_trainer_id,
        rng,
    )
}

/// `player_trainer_id` is the save owner's id, not the party lead's --
/// upstream's `CreateWildMon` -> `CreateMonWithNature` ->
/// `CreateMon(..., OT_ID_PLAYER_ID, 0)` (`pokemon.c:2305`) stores
/// `gSaveBlock2Ptr->playerTrainerId`. An inadmissible lead is refused before any draw.
///
/// `synchronize_nature` is party slot 0's nature when it is a non-egg Synchronize
/// holder (`PickWildMonNature` reads `gPlayerParty[0]`, `wild_encounter.c:367-376`), and
/// `cute_charm_gender` is the gender slot 0 hands the wild mon when it is a non-egg
/// Cute Charm holder (`CreateWildMon`, `wild_encounter.c:395-412`). Slot 0 need not be
/// the battle lead `player_lead` when it is fainted.
///
/// `player_reserves` are the other saved party members that may be sent out, in slot
/// order ([`Battle::new_with_player_reserves`]).
pub(super) fn start_wild_battle_with_lead_effects(
    player_lead: BattlePokemon,
    player_reserves: Vec<BattlePokemon>,
    synchronize_nature: Option<Nature>,
    cute_charm_gender: Option<Gender>,
    encounter: WildEncounter,
    player_trainer_id: u32,
    rng: &mut Rng,
) -> Result<Battle, BattleError> {
    ensure_lead_can_battle(&player_lead)?;
    let player_lead = classify_traded_lead(player_lead, player_trainer_id);
    let dex = Dex::new();
    let wild_moves = battle::initial_moveset(encounter.species, encounter.level);
    let wild_opponent = battle::build_wild_pokemon(
        &dex,
        encounter.species,
        encounter.level,
        wild_moves,
        synchronize_nature,
        cute_charm_gender,
        &mut SharedRng::new(rng),
    )?
    .with_original_trainer_id(player_trainer_id);
    consume_unmodelled_wild_held_item_draw(rng);

    let is_scripted_first_battle = false;
    Battle::new_with_player_reserves(
        dex,
        player_lead,
        player_reserves,
        wild_opponent,
        is_scripted_first_battle,
        &mut SharedRng::new(rng),
    )
}

/// The wild flow's one player action, an attempt to run, as a single turn of `battle`.
pub(super) fn take_run_turn(
    battle: &mut Battle,
    rng: &mut Rng,
) -> Result<Vec<BattleEvent>, TurnError> {
    battle.take_turn(PlayerAction::Run, &mut SharedRng::new(rng))
}

/// Plays one turn of `battle_slot`. A battle that ends, or whose turn fails, leaves the slot
/// empty and is returned with its whole player-side party; an ongoing one, or an empty
/// slot, returns `None`.
pub(super) fn advance_wild_battle(
    battle_slot: &mut Option<Battle>,
    rng: &mut Rng,
) -> Option<PartyBattleEnd> {
    let battle = battle_slot.as_mut()?;
    let turn_failed = match take_run_turn(battle, rng) {
        Ok(_) => false,
        Err(error) => {
            eprintln!("wild battle: turn failed ({error:?}) -- ending the encounter");
            true
        }
    };
    let _ = settle_move_learn_prompts(battle, rng);
    finalize_party_battle_turn(battle_slot, turn_failed)
}

#[cfg(test)]
mod battle_write_back_tests;
#[cfg(test)]
mod completed_turn_tests;
#[cfg(test)]
mod cute_charm_gender_tests;
#[cfg(test)]
mod encounter_rate_modifier_tests;
#[cfg(test)]
mod encounter_roll_tests;
#[cfg(test)]
mod first_battle_recovery_tests;
#[cfg(test)]
mod full_party_tests;
#[cfg(test)]
mod repel_tests;
#[cfg(test)]
mod slot_zero_level_bias_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod traded_lead_tests;
#[cfg(test)]
mod warp_precedence_tests;
#[cfg(test)]
mod white_out_tests;
