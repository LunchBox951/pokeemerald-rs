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
//! # Ability turn-away
//!
//! After the level and the Repel verdict, a Keen Eye or Intimidate party slot 0 may reject a
//! level at least five below its own on one more coin (`IsAbilityAllowingEncounter`,
//! `src/wild_encounter.c:897-913`). Slot 0 is the saved record, even when it is fainted behind
//! another battle lead; only a live lead standing in slot 0 overrides its level, and an unsaved
//! party is its live lead alone. A rejection starts no battle and draws nothing for the
//! wild Pokémon.
//!
//! # Headless action policy
//!
//! With no battle menu, a wild battle attempts to run every turn: [`take_run_turn`], which
//! the running game plays through `flow::battle_sequence` with the battle's text and
//! [`advance_wild_battle`] plays with none. A trap that refuses the Run selection leaves the
//! battle going: the same function takes the lead's first usable move for that turn instead,
//! as upstream re-prompts the player (`pokeemerald/src/battle_main.c:4339-4346`), so holding
//! the party alone withholds no encounter. That fallback must last the whole battle, so a member a
//! rollable trap holds needs every move with PP to be one the engine can execute against that
//! trapper ([`ensure_wild_action_available`]): the lead screen refuses the roll for such a
//! lead before any draw, and a reserve like it refuses the rolled encounter, judged against
//! the opponent that rolled, since a healthy reserve left out of the roster would let the
//! roster's exhaustion end the battle on a loss the party has not suffered. Both apply only
//! where the trapping opponent that holds the member can roll. A wild Trace holder counts as
//! the trapper it copies off the lead ([`rolled_trapper`]). Scripted and trainer battles use
//! separate drivers because they require different legal actions. A rolled encounter without a party lead is logged and dropped before
//! construction, so it spends no battle-construction draws.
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
//! imported or continued save) is refused by the shared lead screen
//! (`lead_screen::ensure_lead_can_battle`), which disables the encounter roll before any draw.

use battle::{
    Battle, BattleError, BattleEvent, BattlePokemon, BattleRng, Dex, Gender, Nature, PlayerAction,
    TurnError,
};
use engine::event_data::{EventData, VAR_REPEL_STEP_COUNT};
use engine::overworld::metatile_behavior::MB_NORMAL;
use engine::overworld::warp::WarpTrigger;
use engine::overworld::wild_encounter::{
    EncounterGates, EncounterRateModifiers, LowLevelAbilityGate, RepelGate, WildEncounter,
    WildEncounterState,
};
use engine::overworld::{MapRuntime, TilePos};
use engine::rng::Rng;
use engine::save::{Pokemon, SaveBlock1};

use super::battle_finalize::{finalize_party_battle_turn, PartyBattleEnd};
use super::first_usable_move::take_first_usable_move_turn;
use super::lead_screen::ensure_lead_can_battle;
use super::move_learn::settle_move_learn_prompts;
use super::NO_BATTLE_ENVIRONMENT;
use crate::party::{first_repel_qualifying_level, slot_zero_level, LoadedLead};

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
    /// Party slot 0's level for the low-level ability gate, if the party has a slot 0.
    slot_zero_level: Option<u8>,
}

impl<'a> StepEncounterInputs<'a> {
    /// The inputs for a step on `save1`'s party, with the owned `lead` over its saved slot.
    pub(super) fn new(
        rate_modifiers: EncounterRateModifiers,
        save1: &'a SaveBlock1,
        lead: Option<&'a LoadedLead>,
    ) -> Self {
        let stored = usize::from(save1.player_party_count).min(save1.player_party.len());
        // As the slot-0 ability is resolved: an unsaved party is its live lead alone.
        let slot_zero_level = if stored == 0 {
            lead.filter(|lead| !lead.is_lent())
                .map(|lead| lead.battler().level())
        } else {
            slot_zero_level(&save1.player_party[..stored], lead)
        };
        Self {
            rate_modifiers,
            event_data: &save1.event_data,
            party: &save1.player_party,
            lead,
            slot_zero_level,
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

impl StepEncounterInputs<'_> {
    /// `IsAbilityAllowingEncounter`'s slot-0 level (`src/wild_encounter.c:897-913`); the
    /// ability it tests is the one passed to [`roll_for_step`].
    fn low_level_ability_gate(&self) -> LowLevelAbilityGate {
        self.slot_zero_level
            .map_or(LowLevelAbilityGate::Inactive, |level| {
                LowLevelAbilityGate::SlotZero { level }
            })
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
    let gates = EncounterGates {
        repel: inputs.repel_gate(),
        low_level_ability: inputs.low_level_ability_gate(),
    };
    state.check_standard_wild_encounter_with_gates(
        metatile_behavior,
        encounter_header,
        slot_zero_ability,
        inputs.rate_modifiers,
        gates,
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

/// What one map's land table asks of the party: whether the turn engine can fight every
/// encounter it can roll, and the trapping opponents that can refuse the driver's Run.
///
/// Upstream's `CreateWildMon` (`wild_encounter.c:379`) cannot reject an unsupported
/// moveset. Rejecting one after this port rolled it would consume unmatched RNG draws, so
/// one unsupported entry disables encounter draws and bookkeeping for the whole map. A trap
/// never disables the map: a trap that refuses the driver's Run is answered by
/// [`take_run_turn`] mid-battle, and the trappers are kept only so a member can be checked
/// against the opponents that can actually hold it ([`ensure_wild_action_available`]). A
/// Trace holder in the table is kept too, since it holds a member only when the lead hands it
/// a trap: [`Self::trappers_against`] settles that for one lead.
#[derive(Debug)]
pub(super) struct WildTableScreen {
    pub(super) map: assets::MapId,
    fightable: bool,
    trappers: Vec<BattlePokemon>,
    tracers: Vec<BattlePokemon>,
}

impl WildTableScreen {
    pub(super) fn of(map: assets::MapId) -> Self {
        let Some(land_encounters) = assets::WildEncounterTable::new()
            .get_by_map(map)
            .and_then(|header| header.land)
        else {
            return Self::with_verdict(map, true);
        };

        let dex = Dex::new();
        let mut trappers: Vec<BattlePokemon> = Vec::new();
        let mut tracers: Vec<BattlePokemon> = Vec::new();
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
            for opponent in opponents_by_ability_slot(&dex, wild_slot.species, wild_slot.min_level)
            {
                let kept = if has_trap_ability(&opponent) {
                    &mut trappers
                } else if opponent.native_ability() == assets::AbilityId::TRACE {
                    &mut tracers
                } else {
                    continue;
                };
                let known = kept.iter().any(|known| {
                    known.species() == opponent.species()
                        && known.native_ability() == opponent.native_ability()
                });
                if !known {
                    kept.push(opponent);
                }
            }
        }
        Self {
            trappers,
            tracers,
            ..Self::with_verdict(map, true)
        }
    }

    pub(super) const fn with_verdict(map: assets::MapId, fightable: bool) -> Self {
        Self {
            map,
            fightable,
            trappers: Vec::new(),
            tracers: Vec::new(),
        }
    }

    pub(super) const fn fightable(&self) -> bool {
        self.fightable
    }

    /// The opponents this table can roll that would trap `lead` when its battle opens: one
    /// per rollable species and trapping ability, and each rollable Trace holder that
    /// copies a trap off `lead` ([`opening_trapper`]).
    pub(super) fn trappers_against(&self, lead: &BattlePokemon) -> Vec<BattlePokemon> {
        self.trappers
            .iter()
            .cloned()
            .chain(
                self.tracers
                    .iter()
                    .filter_map(|tracer| opening_trapper(lead, tracer.clone())),
            )
            .collect()
    }
}

/// One opponent per ability slot of `species`. The ability slot follows the personality's low
/// bit; neither it nor the typing depends on level, so one level stands for the species. A
/// species the dex cannot build yields none: the caller's own screen owns that refusal.
fn opponents_by_ability_slot(
    dex: &Dex,
    species: assets::SpeciesId,
    level: u8,
) -> impl Iterator<Item = BattlePokemon> + '_ {
    const ABILITY_SLOT_PERSONALITIES: [u32; 2] = [0, 1];
    ABILITY_SLOT_PERSONALITIES
        .into_iter()
        .filter_map(move |personality| {
            BattlePokemon::new(
                dex,
                species,
                level,
                battle::Ivs::default(),
                personality,
                battle::initial_moveset(species, level),
            )
            .ok()
        })
}

fn has_trap_ability(opponent: &BattlePokemon) -> bool {
    matches!(
        opponent.ability(),
        assets::AbilityId::SHADOW_TAG
            | assets::AbilityId::ARENA_TRAP
            | assets::AbilityId::MAGNET_PULL
    )
}

/// `opponent` as `lead`'s battle opens against it, when it then holds a trap ability: a
/// native trapper as it is, a native Trace holder after it has copied the lead's ability,
/// which it keeps for the whole battle (`battle_util.c:3018-3069`). Trace's copy is the
/// engine's own, taken by opening a throwaway battle on the pair, so a lead that hands over
/// Arena Trap, Shadow Tag or Magnet Pull makes the opponent trap with it, and one whose
/// ability is no trap leaves the Trace holder harmless. `None` when the opponent does not trap
/// then, and when that battle is refused, which the real start reports itself.
fn opening_trapper(lead: &BattlePokemon, opponent: BattlePokemon) -> Option<BattlePokemon> {
    let opened = if opponent.native_ability() == assets::AbilityId::TRACE && has_trap_ability(lead)
    {
        Battle::new(
            Dex::new(),
            lead.clone(),
            opponent,
            false,
            NO_BATTLE_ENVIRONMENT,
            &mut SharedRng::new(&mut Rng::new(0)),
        )
        .ok()?
        .enemy()
        .clone()
    } else {
        opponent
    };
    has_trap_ability(&opened).then_some(opened)
}

/// The trapping opponent `encounter` is about to build against `lead`, when it will trap: the
/// one [`battle::build_wild_pokemon`] makes from a copy of `rng`, so its personality, and with
/// it the ability slot, is the real battle's, and the shared stream is not advanced. A
/// species with a trap ability in one slot and none in the other (Trapinch's Hyper Cutter)
/// traps only when the roll lands on the trap slot, so a member is judged against this
/// opponent rather than against every ability the species could have; a Trace holder (Ralts)
/// traps when the roll lands on Trace and `lead` carries a trap to copy
/// ([`opening_trapper`]). Empty for any other opponent, and when the build is refused, which
/// the real start reports itself.
///
/// Valid only until the stream is next drawn from, so the caller checks before its start.
pub(super) fn rolled_trapper(
    lead: &BattlePokemon,
    encounter: &WildEncounter,
    synchronize_nature: Option<Nature>,
    cute_charm_gender: Option<Gender>,
    rng: &Rng,
) -> Vec<BattlePokemon> {
    let mut copy = rng.clone();
    battle::build_wild_pokemon(
        &Dex::new(),
        encounter.species,
        encounter.level,
        battle::initial_moveset(encounter.species, encounter.level),
        synchronize_nature,
        cute_charm_gender,
        &mut SharedRng::new(&mut copy),
    )
    .ok()
    .and_then(|opponent| opening_trapper(lead, opponent))
    .into_iter()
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
    let rolled = rolled_trapper(
        &player_lead,
        &encounter,
        synchronize_nature,
        cute_charm_gender,
        rng,
    );
    ensure_wild_action_available(&player_lead, &rolled)?;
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
        NO_BATTLE_ENVIRONMENT,
        &mut SharedRng::new(rng),
    )
}

/// Refuses a member that a trap among `trappers` could hold with no lasting action to fall
/// back on. [`take_run_turn`] answers a refused Run with the first move the engine accepts,
/// move after move as PP runs out, so the fallback lasts only while every move with PP is
/// one the engine can execute against that trapper: with one it cannot, the turn after the
/// executable moves are spent fails and ends the admitted encounter with no outcome. Such a
/// member refuses the encounter, as the other members the engine cannot play yet do.
///
/// Only a trapper whose trap holds `member` ([`battle::escape::ensure_admissible`]) counts,
/// which leaves a Run Away holder, a Flying or Levitate member against Arena Trap, and a
/// non-Steel member against Magnet Pull unscreened. A member whose moves are all spent has
/// Struggle and needs none. Each move is tried on a throwaway battle against that trapper
/// with its own RNG, so the shared stream is untouched, and the opponent is one the map can
/// really roll rather than a neutral stand-in.
///
/// # Errors
///
/// Returns the engine's own refusal of the first such move, e.g.
/// [`BattleError::UnsupportedMoveEffect`] or [`BattleError::UnportedAbilityInteraction`].
pub(super) fn ensure_wild_action_available(
    member: &BattlePokemon,
    trappers: &[BattlePokemon],
) -> Result<(), BattleError> {
    for trapper in trappers {
        if battle::escape::ensure_admissible(member, trapper).is_ok() {
            continue;
        }
        let Ok(probe) = Battle::new(
            Dex::new(),
            member.clone(),
            trapper.clone(),
            false,
            NO_BATTLE_ENVIRONMENT,
            &mut SharedRng::new(&mut Rng::new(0)),
        ) else {
            // Another screen owns a battle the engine refuses outright.
            continue;
        };
        for (slot, known) in member.moves().iter().enumerate() {
            if known.pp == 0 {
                continue;
            }
            let mut rng = Rng::new(0);
            let rng_before = rng.state();
            let attempt = probe
                .clone()
                .take_turn(PlayerAction::UseMove(slot), &mut SharedRng::new(&mut rng));
            // A failure that left the stream untouched is the pre-turn refusal; one that
            // drew is a mid-turn failure, which the move's own admission is not.
            if let Err(error) = attempt {
                if rng.state() == rng_before {
                    return Err(error.error());
                }
            }
        }
    }
    Ok(())
}

/// The wild flow's player action: an attempt to run, as a single turn of `battle`.
///
/// A trap the opponent carries (Shadow Tag, Arena Trap, Magnet Pull) makes the engine refuse
/// the Run selection before the turn begins, with no draw and no state change
/// (`battle::escape::ensure_admissible`). Upstream sends the player back to its action
/// choice and the battle goes on (`pokeemerald/src/battle_main.c:4339-4346`); with no action
/// menu the stand-in for that second choice is the lead's first usable move, or Struggle
/// once none has PP left ([`take_first_usable_move_turn`]). Any other failure is returned
/// as it came, so only a refused selection is retried.
pub(super) fn take_run_turn(
    battle: &mut Battle,
    rng: &mut Rng,
) -> Result<Vec<BattleEvent>, TurnError> {
    let rng_before = rng.state();
    match battle.take_turn(PlayerAction::Run, &mut SharedRng::new(rng)) {
        Err(error) if error.error() == BattleError::RunForbidden && rng.state() == rng_before => {
            take_first_usable_move_turn(battle, rng)
        }
        turn => turn,
    }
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
mod ability_gate_tests;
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
mod run_policy_tests;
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
