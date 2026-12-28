//! Constructs NPC trainer parties and drives their headless battles.
//!
//! # Personality construction
//!
//! Upstream's `CreateNPCTrainerParty` carries one wrapping name-byte sum across the whole
//! party (`battle_main.c:1960-2073`). Each member adds the trainer name again and then its
//! species name before the sum becomes part of its personality. The names use the Gen III
//! character encoding, not ASCII.
//!
//! # RNG stream
//!
//! [`start_npc_trainer_battle`] uses the overworld's shared generator. Fixed personalities
//! and IVs consume no draws. Each constructed party member draws a non-shiny OT ID before
//! [`battle::Battle::new_trainer`] draws its initial turn state. Trainer battles consume no
//! wild held-item draw because upstream's `SetWildMonHeldItem` excludes them
//! (`pokemon.c:6678-6682`).
//!
//! # Nothing is built before the whole party is screened
//!
//! Every rejection a caller can predict occurs before the first RNG draw, the Trace copies
//! `Battle::new_trainer` projects included ([`battle::ensure_trainer_party_startable`] screens
//! them on the fixed personalities, one player member at a time). This keeps repeated
//! sight-cone checks from changing the shared stream while a trainer party remains
//! unsupported. [`preflight_npc_trainer_battle`] and [`ensure_reserve_can_enter`] run that
//! screen without building anything, so a caller can admit a fight now and build it later.
//! The battle crate also screens the whole player side together once the party is built; a
//! refusal from that step restores the stream, so no error from
//! [`start_npc_trainer_battle_with_reserves`] leaves a draw behind.
//!
//! # Player reserves
//!
//! [`start_npc_trainer_battle_with_reserves`] starts a fight whose player side has saved
//! reserves behind the lead. Every healthy reserve gets the lead's pre-flight against the
//! trainer's whole party before the first draw, because the battle crate only refuses a
//! reserve after the party's OT-id draws. [`ensure_reserve_can_enter`] is that screen for
//! one member; the flow runs it per saved slot and refuses the fight, naming the slot
//! ([`NpcTrainerBattleError::UnplayablePartyMember`]).
//!
//! # Held-item parties
//!
//! Both held-item party shapes carry their items onto the built [`battle::BattlePokemon`],
//! as `CreateNPCTrainerParty` writes `MON_DATA_HELD_ITEM` after `CreateMon`
//! (`battle_main.c:2035-2065`). The battle crate then refuses an item whose effect it does
//! not model ([`battle::ensure_held_item_playable`]) with the rest of the pre-flight, before
//! the first draw.
//!
//! The player's lead gets the same screen ([`super::lead_screen::ensure_lead_can_battle`]): a
//! saved held item with a battle effect refuses the fight, logged by the caller, and the lead
//! returns to the party still holding it.

use assets::items::ItemId;
use assets::trainers::{TrainerData, TrainerId, TrainerParty};
use assets::{MoveId, SpeciesNames};
#[cfg(test)]
use battle::BattleOutcome;
use battle::{Battle, BattleError, BattleEvent, BattlePokemon, Dex};
use engine::rng::Rng;

#[cfg(test)]
use super::battle_finalize::finalize_battle_turn;
use super::battle_finalize::{finalize_party_battle_turn, PartyBattleEnd};
use super::first_usable_move::take_first_usable_move_turn;
use super::lead_screen::ensure_lead_can_battle;
use super::move_learn::settle_move_learn_prompts;
use super::wild_encounter::SharedRng;
use super::NO_BATTLE_ENVIRONMENT;

/// Maximum wallet balance.
pub const MAX_MONEY: u32 = 999_999;

/// `AddMoney` (`pokeemerald/src/money.c:90-108`): the wallet stops at [`MAX_MONEY`].
pub(super) fn credit_money(money: &mut u32, amount: u32) {
    *money = money.saturating_add(amount).min(MAX_MONEY);
}

/// Why an NPC trainer battle could not be constructed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NpcTrainerBattleError {
    /// The party or battle violates a battle-engine requirement.
    Battle(BattleError),
    /// A trainer or species name has no Gen III encoding for its character.
    UnnamedCharacter { name: &'static str, character: char },
    /// A saved party member with HP cannot join the fight, described by the text. The
    /// battle's roster would not be the whole party, so its loss would not be the party's.
    UnplayablePartyMember(String),
}

impl core::fmt::Display for NpcTrainerBattleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Battle(error) => write!(f, "{error}"),
            Self::UnnamedCharacter { name, character } => write!(
                f,
                "name `{name}` contains `{character}`, which has no Gen-3 charmap byte"
            ),
            Self::UnplayablePartyMember(reason) => {
                write!(f, "a healthy saved party member can't take part: {reason}")
            }
        }
    }
}

impl std::error::Error for NpcTrainerBattleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Battle(error) => Some(error),
            Self::UnnamedCharacter { .. } | Self::UnplayablePartyMember(_) => None,
        }
    }
}

impl From<BattleError> for NpcTrainerBattleError {
    fn from(error: BattleError) -> Self {
        Self::Battle(error)
    }
}

const DOUBLE_BATTLE_PERSONALITY_BASE: u32 = 0x80;
const FEMALE_TRAINER_PERSONALITY_BASE: u32 = 0x78;
const MALE_TRAINER_PERSONALITY_BASE: u32 = 0x88;
const NAME_HASH_PERSONALITY_SHIFT: u32 = 8;

#[must_use]
fn personality_base(trainer: &TrainerData) -> u32 {
    if trainer.double_battle {
        DOUBLE_BATTLE_PERSONALITY_BASE
    } else if trainer.encounter_music.is_female {
        FEMALE_TRAINER_PERSONALITY_BASE
    } else {
        MALE_TRAINER_PERSONALITY_BASE
    }
}

fn add_encoded_name_to_hash(
    hash: &mut u32,
    name: &'static str,
) -> Result<(), NpcTrainerBattleError> {
    for character in name.chars() {
        let byte = engine::text::char_to_byte(character)
            .ok_or(NpcTrainerBattleError::UnnamedCharacter { name, character })?;
        *hash = hash.wrapping_add(u32::from(byte));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PartyEntry {
    species: assets::SpeciesId,
    level: u8,
    unscaled_iv: u8,
    custom_moves: Option<Vec<MoveId>>,
    held_item: ItemId,
}

fn real_moves(moves: [MoveId; 4]) -> Vec<MoveId> {
    moves
        .iter()
        .copied()
        .filter(|move_id| *move_id != battle::MOVE_NONE)
        .collect()
}

fn party_entries(party: TrainerParty) -> Vec<PartyEntry> {
    match party {
        TrainerParty::NoItemDefaultMoves(party) => party
            .iter()
            .map(|mon| PartyEntry {
                species: mon.species,
                level: mon.lvl,
                unscaled_iv: mon.iv,
                custom_moves: None,
                held_item: ItemId::NONE,
            })
            .collect(),
        TrainerParty::NoItemCustomMoves(party) => party
            .iter()
            .map(|mon| PartyEntry {
                species: mon.species,
                level: mon.lvl,
                unscaled_iv: mon.iv,
                custom_moves: Some(real_moves(mon.moves)),
                held_item: ItemId::NONE,
            })
            .collect(),
        TrainerParty::ItemDefaultMoves(party) => party
            .iter()
            .map(|mon| PartyEntry {
                species: mon.species,
                level: mon.lvl,
                unscaled_iv: mon.iv,
                custom_moves: None,
                held_item: mon.held_item,
            })
            .collect(),
        TrainerParty::ItemCustomMoves(party) => party
            .iter()
            .map(|mon| PartyEntry {
                species: mon.species,
                level: mon.lvl,
                unscaled_iv: mon.iv,
                custom_moves: Some(real_moves(mon.moves)),
                held_item: mon.held_item,
            })
            .collect(),
    }
}

fn party_personalities(
    trainer: &TrainerData,
    entries: &[PartyEntry],
) -> Result<Vec<u32>, NpcTrainerBattleError> {
    let names = SpeciesNames::new();
    let base = personality_base(trainer);

    let mut name_hash: u32 = 0;
    let mut personalities = Vec::with_capacity(entries.len());
    for entry in entries {
        add_encoded_name_to_hash(&mut name_hash, trainer.name)?;
        let species_name = names.name(entry.species).map_err(|_| {
            NpcTrainerBattleError::Battle(BattleError::UnknownSpecies(entry.species))
        })?;
        add_encoded_name_to_hash(&mut name_hash, species_name)?;
        personalities.push(base.wrapping_add(name_hash.wrapping_shl(NAME_HASH_PERSONALITY_SHIFT)));
    }
    Ok(personalities)
}

/// Computes each party member's fixed personality without consuming RNG.
///
/// The wrapping Gen III name-byte hash carries across party members as described in the
/// module contract.
///
/// # Errors
///
/// Returns [`NpcTrainerBattleError::UnnamedCharacter`] when a name cannot be encoded, or a
/// battle data error.
#[cfg(test)]
pub fn trainer_party_personalities(id: TrainerId) -> Result<Vec<u32>, NpcTrainerBattleError> {
    let trainer = battle::trainer_data(id)?;
    party_personalities(trainer, &party_entries(trainer.party))
}

/// A trainer's party as the flow builds it: everything [`start_npc_trainer_battle`] knows
/// about it before the first RNG draw.
struct TrainerPlan {
    entries: Vec<PartyEntry>,
    personalities: Vec<u32>,
    movesets: Vec<Vec<MoveId>>,
}

impl TrainerPlan {
    fn new(trainer: TrainerId) -> Result<Self, NpcTrainerBattleError> {
        let data = battle::trainer_data(trainer)?;
        let entries = party_entries(data.party);
        let personalities = party_personalities(data, &entries)?;
        let movesets = entries
            .iter()
            .map(|entry| {
                entry
                    .custom_moves
                    .clone()
                    .unwrap_or_else(|| battle::initial_moveset(entry.species, entry.level))
            })
            .collect();
        Ok(Self {
            entries,
            personalities,
            movesets,
        })
    }

    /// The pre-flight screen of the whole party against `target`, which draws nothing.
    fn ensure_startable_against(
        &self,
        dex: &Dex,
        trainer: TrainerId,
        target: &BattlePokemon,
    ) -> Result<(), NpcTrainerBattleError> {
        let specs: Vec<battle::TrainerPartyMon<'_>> = self
            .entries
            .iter()
            .zip(&self.movesets)
            .zip(&self.personalities)
            .map(|((entry, moves), &personality)| battle::TrainerPartyMon {
                species: entry.species,
                level: entry.level,
                moves,
                personality,
                held_item: entry.held_item,
            })
            .collect();
        battle::ensure_trainer_party_startable(dex, target, trainer, &specs)?;
        ensure_lead_can_battle(target)?;
        Ok(())
    }
}

/// Screens a battle against `lead` alone, without drawing: the refusals
/// [`start_npc_trainer_battle`] raises before its first draw. A caller that retries every
/// frame runs this first, so a refused trainer costs it nothing else.
///
/// # Errors
///
/// As [`start_npc_trainer_battle`] returns before its first draw.
pub(super) fn preflight_npc_trainer_battle(
    lead: &BattlePokemon,
    trainer: TrainerId,
) -> Result<(), NpcTrainerBattleError> {
    if lead.is_fainted() {
        return Err(BattleError::FaintedBattler(true).into());
    }
    TrainerPlan::new(trainer)?.ensure_startable_against(&Dex::new(), trainer, lead)
}

/// Whether a saved party member can sit on the bench of a fight with `trainer`: the
/// pre-flight [`start_npc_trainer_battle_with_reserves`] applies to each healthy reserve,
/// which the battle crate otherwise applies only after the party's OT-id draws.
///
/// # Errors
///
/// The first refusal the pre-flight raises against `reserve`.
pub(super) fn ensure_reserve_can_enter(
    trainer: TrainerId,
    reserve: &BattlePokemon,
) -> Result<(), NpcTrainerBattleError> {
    TrainerPlan::new(trainer)?.ensure_startable_against(&Dex::new(), trainer, reserve)
}

/// A fight with no player reserves: the lead alone against `trainer`'s party. The flow
/// starts every fight through [`start_npc_trainer_battle_with_reserves`]; this lead-only
/// form is the fixtures' shorthand for it.
///
/// # Errors
///
/// As [`start_npc_trainer_battle_with_reserves`] with no reserves.
#[cfg(test)]
pub fn start_npc_trainer_battle(
    player_lead: BattlePokemon,
    trainer: TrainerId,
    rng: &mut Rng,
) -> Result<Battle, NpcTrainerBattleError> {
    start_npc_trainer_battle_with_reserves(player_lead, Vec::new(), trainer, rng)
}

/// Builds a trainer's party and starts its battle on the shared RNG stream, for a player
/// whose saved party has `player_reserves` behind the lead, in the order the battle
/// replaces fainted members ([`battle::Battle::new_trainer_with_player_reserves`]).
///
/// All validation finishes before party construction, so every error leaves `rng`
/// unchanged (a refusal that only the built party can raise restores it). The lead and every healthy reserve get the same pre-flight, so a reserve the
/// battle would refuse leaves `rng` untouched like a refused lead does. That pre-flight
/// includes `Battle::new_trainer`'s Trace-copy screen, run for each member on its own
/// against the trainer's party. Successful construction draws each party member's OT ID
/// before battle initialization.
///
/// # Errors
///
/// Returns [`NpcTrainerBattleError`] when the lead, a healthy reserve, trainer data, or
/// party cannot start a supported battle.
pub fn start_npc_trainer_battle_with_reserves(
    player_lead: BattlePokemon,
    player_reserves: Vec<BattlePokemon>,
    trainer: TrainerId,
    rng: &mut Rng,
) -> Result<Battle, NpcTrainerBattleError> {
    if player_lead.is_fainted() {
        return Err(BattleError::FaintedBattler(true).into());
    }
    let dex = Dex::new();
    let plan = TrainerPlan::new(trainer)?;
    plan.ensure_startable_against(&dex, trainer, &player_lead)?;
    for reserve in player_reserves
        .iter()
        .filter(|reserve| !reserve.is_fainted())
    {
        plan.ensure_startable_against(&dex, trainer, reserve)?;
    }
    // The screen above is per player member. The battle crate also screens the whole player
    // side together (Trace copies relayed between members), which runs after the party's
    // draws, so a refusal from there still hands back the stream it was given.
    let before = rng.state();
    let built = build_party_battle(dex, plan, player_lead, player_reserves, trainer, rng);
    if built.is_err() {
        *rng = Rng::new(before);
    }
    built
}

fn build_party_battle(
    dex: Dex,
    plan: TrainerPlan,
    player_lead: BattlePokemon,
    player_reserves: Vec<BattlePokemon>,
    trainer: TrainerId,
    rng: &mut Rng,
) -> Result<Battle, NpcTrainerBattleError> {
    let TrainerPlan {
        entries,
        personalities,
        movesets,
    } = plan;
    let mut party = Vec::with_capacity(entries.len());
    for ((entry, personality), moves) in entries.iter().zip(personalities).zip(movesets) {
        party.push(
            battle::build_trainer_pokemon(
                &dex,
                entry.species,
                entry.level,
                battle::fixed_ivs(entry.unscaled_iv),
                personality,
                moves,
                &mut SharedRng::new(rng),
            )?
            .with_held_item(entry.held_item),
        );
    }

    Ok(Battle::new_trainer_with_player_reserves(
        dex,
        player_lead,
        player_reserves,
        trainer,
        party,
        NO_BATTLE_ENVIRONMENT,
        &mut SharedRng::new(rng),
    )?)
}

fn credit_reward_events(money: &mut u32, events: impl IntoIterator<Item = BattleEvent>) {
    for event in events {
        if let BattleEvent::MoneyGained(amount) = event {
            credit_money(money, amount);
        }
    }
}

/// Plays one headless turn and its move-learn prompts, crediting every reward event, and
/// reports whether the turn failed.
fn play_trainer_turn(battle: &mut Battle, money: &mut u32, rng: &mut Rng) -> bool {
    let turn_failed = match take_first_usable_move_turn(battle, rng) {
        Ok(events) => {
            credit_reward_events(money, events);
            false
        }
        Err(error) => {
            eprintln!("npc trainer battle: turn failed ({error:?}) -- ending the battle");
            true
        }
    };
    credit_reward_events(money, settle_move_learn_prompts(battle, rng));
    turn_failed
}

/// Advances a headless trainer battle by one turn and settles its resulting state.
///
/// With no battle menu, the driver selects the first usable move slot (see
/// [`take_first_usable_move_turn`]). It answers pending move replacement prompts, credits
/// any reward events, and writes back the player's lead when the battle ends. `None` can
/// mean no active battle, an ongoing battle, or a failed turn; callers inspect
/// `battle_slot` to distinguish an active battle.
#[cfg(test)]
pub fn advance_npc_trainer_battle(
    battle_slot: &mut Option<Battle>,
    player_lead: &mut Option<BattlePokemon>,
    money: &mut u32,
    rng: &mut Rng,
) -> Option<BattleOutcome> {
    let battle = battle_slot.as_mut()?;
    let turn_failed = play_trainer_turn(battle, money, rng);
    finalize_battle_turn(battle_slot, turn_failed, player_lead)
}

/// [`advance_npc_trainer_battle`] for a battle that may carry the player's reserves: on an
/// ending, including an aborted one with no outcome, returns every player-side member for
/// the flow to file, since the member active at the end need not be the one that started.
pub(super) fn advance_npc_trainer_party_battle(
    battle_slot: &mut Option<Battle>,
    money: &mut u32,
    rng: &mut Rng,
) -> Option<PartyBattleEnd> {
    let battle = battle_slot.as_mut()?;
    let turn_failed = play_trainer_turn(battle, money, rng);
    finalize_party_battle_turn(battle_slot, turn_failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::SpeciesId;

    const TREECKO: SpeciesId = SpeciesId(277);
    const SLASH: MoveId = MoveId::SLASH;
    const TEST_LEVEL: u8 = 50;
    const TEST_PARTY_IV: u8 = 31;
    const TEST_PERSONALITY: u32 = 0;
    const UNKNOWN_TRAINER: TrainerId = TrainerId(u16::MAX);

    #[test]
    fn fainted_player_lead_is_rejected_before_trainer_lookup_or_rng_draw() {
        let mut lead = BattlePokemon::new(
            &Dex::new(),
            TREECKO,
            TEST_LEVEL,
            battle::fixed_ivs(TEST_PARTY_IV),
            TEST_PERSONALITY,
            vec![SLASH],
        )
        .expect("Treecko/Slash is a valid pairing");
        lead.apply_damage(u32::MAX);
        assert!(lead.is_fainted(), "setup: the lead really is fainted");

        let mut rng = Rng::new(1);
        let before = rng.state();
        let result = start_npc_trainer_battle(lead, UNKNOWN_TRAINER, &mut rng);
        assert_eq!(
            result.err(),
            Some(NpcTrainerBattleError::Battle(BattleError::FaintedBattler(
                true
            ))),
            "the lead must be rejected before the unknown trainer is looked up"
        );
        assert_eq!(
            rng.state(),
            before,
            "a refused construction must draw nothing at all"
        );
    }

    #[test]
    fn statused_limber_lead_is_refused_before_any_ot_id_draw() {
        let mut lead = BattlePokemon::new(
            &Dex::new(),
            SpeciesId(53),
            TEST_LEVEL,
            battle::fixed_ivs(TEST_PARTY_IV),
            TEST_PERSONALITY,
            vec![MoveId::TACKLE],
        )
        .expect("Persian/Tackle is a valid pairing");
        assert_eq!(lead.ability(), assets::AbilityId::LIMBER, "setup: Limber");
        lead.set_status1(battle::Status1::Paralysed);

        let mut rng = Rng::new(1);
        let before = rng.state();
        let result = start_npc_trainer_battle(lead, TrainerId::MAY_ROUTE_103_MUDKIP, &mut rng);
        assert_eq!(
            result.err(),
            Some(NpcTrainerBattleError::Battle(
                BattleError::UnportedAbilityInteraction(assets::AbilityId::LIMBER)
            )),
        );
        assert_eq!(
            rng.state(),
            before,
            "the statused-entrant refusal must precede every OT-ID draw"
        );
    }

    fn lead_of(species: SpeciesId) -> BattlePokemon {
        BattlePokemon::new(
            &Dex::new(),
            species,
            TEST_LEVEL,
            battle::fixed_ivs(TEST_PARTY_IV),
            TEST_PERSONALITY,
            vec![MoveId::TACKLE],
        )
        .expect("a valid lead")
    }

    #[test]
    fn two_ability_lead_is_refused_before_any_ot_id_draw() {
        const VOLTORB: SpeciesId = SpeciesId(100);
        for slot in [0, 1] {
            let lead = lead_of(VOLTORB).with_ability_slot(slot);
            let mut rng = Rng::new(1);
            let before = rng.state();
            for _ in 0..2 {
                let result = start_npc_trainer_battle(
                    lead.clone(),
                    TrainerId::MAY_ROUTE_103_MUDKIP,
                    &mut rng,
                );
                assert_eq!(
                    result.err(),
                    Some(NpcTrainerBattleError::Battle(
                        BattleError::AmbiguousPlayerAbility(VOLTORB)
                    )),
                );
                assert_eq!(rng.state(), before, "the refusal must precede every draw");
            }
        }
    }

    /// DALE's Wailmer takes Water Veil from its fixed personality, so a burned
    /// Porygon2 lead could copy it: `Battle::new_trainer` refuses that Trace
    /// projection, and the refusal must come before the OT-ID draws.
    #[test]
    fn burned_trace_lead_is_refused_before_any_ot_id_draw() {
        const PORYGON2: SpeciesId = SpeciesId(233);
        let mut lead = lead_of(PORYGON2);
        assert_eq!(lead.ability(), assets::AbilityId::TRACE, "setup: Trace");
        lead.set_status1(battle::Status1::Burned);

        let mut rng = Rng::new(1);
        let before = rng.state();
        let result = start_npc_trainer_battle(lead, TrainerId::DALE, &mut rng);
        assert_eq!(
            result.err(),
            Some(NpcTrainerBattleError::Battle(
                BattleError::UnportedAbilityInteraction(assets::AbilityId::WATER_VEIL)
            )),
        );
        assert_eq!(
            rng.state(),
            before,
            "the Trace-copy refusal must precede every OT-ID draw"
        );
    }

    /// An admissible Trace lead starts DALE's battle drawing one OT ID per
    /// party member and then the constructor's turn state, which leaves the
    /// shared generator at an exact value.
    #[test]
    fn an_admissible_trace_lead_starts_with_the_pinned_draws() {
        const PORYGON2: SpeciesId = SpeciesId(233);
        const RNG_STATE_AFTER_START: u32 = 204_300_520;
        let lead = lead_of(PORYGON2);
        assert_eq!(lead.ability(), assets::AbilityId::TRACE, "setup: Trace");

        let mut rng = Rng::new(1);
        let battle = start_npc_trainer_battle(lead, TrainerId::DALE, &mut rng)
            .unwrap_or_else(|error| panic!("{error:?}"));
        assert_eq!(battle.enemy().species(), SpeciesId::TENTACOOL);
        assert_eq!(rng.state(), RNG_STATE_AFTER_START);
    }

    fn preflight(lead: &BattlePokemon, id: TrainerId) -> Result<(), BattleError> {
        let dex = Dex::new();
        let data = battle::trainer_data(id)?;
        let entries = party_entries(data.party);
        let personalities =
            party_personalities(data, &entries).expect("every trainer name has a charmap byte");
        let movesets: Vec<Vec<MoveId>> = entries
            .iter()
            .map(|entry| {
                entry
                    .custom_moves
                    .clone()
                    .unwrap_or_else(|| battle::initial_moveset(entry.species, entry.level))
            })
            .collect();
        let specs: Vec<battle::TrainerPartyMon<'_>> = entries
            .iter()
            .zip(&movesets)
            .zip(&personalities)
            .map(|((entry, moves), &personality)| battle::TrainerPartyMon {
                species: entry.species,
                level: entry.level,
                moves,
                personality,
                held_item: entry.held_item,
            })
            .collect();
        battle::ensure_trainer_party_startable(&dex, lead, id, &specs)
    }

    /// `start_npc_trainer_battle`'s construction without its pre-flight: the
    /// verdict `Battle::new_trainer` itself gives, and the RNG it leaves.
    fn construct_without_preflight(
        lead: &BattlePokemon,
        id: TrainerId,
        rng: &mut Rng,
    ) -> Result<(), BattleError> {
        let dex = Dex::new();
        let data = battle::trainer_data(id)?;
        let entries = party_entries(data.party);
        let personalities =
            party_personalities(data, &entries).expect("every trainer name has a charmap byte");
        let mut party = Vec::new();
        for (entry, personality) in entries.iter().zip(personalities) {
            let moves = entry
                .custom_moves
                .clone()
                .unwrap_or_else(|| battle::initial_moveset(entry.species, entry.level));
            party.push(
                battle::build_trainer_pokemon(
                    &dex,
                    entry.species,
                    entry.level,
                    battle::fixed_ivs(entry.unscaled_iv),
                    personality,
                    moves,
                    &mut SharedRng::new(rng),
                )?
                .with_held_item(entry.held_item),
            );
        }
        Battle::new_trainer(dex, lead.clone(), id, party, None, &mut SharedRng::new(rng))
            .map(|_| ())
    }

    /// For every trainer the port can start and a Trace lead under each
    /// primary status, the pre-flight's verdict is `Battle::new_trainer`'s,
    /// error value included; a refusal draws nothing, and an acceptance
    /// draws exactly what constructing the same party draws.
    #[test]
    fn trace_lead_preflight_agrees_with_new_trainer_for_every_startable_trainer() {
        const PORYGON2: SpeciesId = SpeciesId(233);
        let statuses = [
            battle::Status1::Healthy,
            battle::Status1::Paralysed,
            battle::Status1::Poisoned,
            battle::Status1::Burned,
            battle::Status1::BadPoisoned { counter: 0 },
            battle::Status1::Frozen,
            battle::Status1::Asleep { turns: 3 },
        ];
        let (mut swept, mut accepted, mut refused) = (0_usize, 0_usize, 0_usize);
        for index in 0..assets::trainers::TrainerTable::LEN_U16 {
            let id = TrainerId(index);
            // A trainer whose party the port cannot start for any lead has
            // no Trace verdict to compare.
            if preflight(&treecko_lead(), id).is_err() {
                continue;
            }
            swept += 1;
            for status in statuses {
                let mut lead = lead_of(PORYGON2);
                assert_eq!(lead.ability(), assets::AbilityId::TRACE, "setup: Trace");
                lead.set_status1(status);

                let verdict = preflight(&lead, id);
                let mut constructed_rng = Rng::new(1);
                let constructed = construct_without_preflight(&lead, id, &mut constructed_rng);
                assert_eq!(verdict, constructed, "{id:?} with a {status:?} Trace lead");

                let mut rng = Rng::new(1);
                let before = rng.state();
                let started = start_npc_trainer_battle(lead, id, &mut rng);
                match verdict {
                    Ok(()) => {
                        accepted += 1;
                        assert!(started.is_ok(), "{id:?} {status:?}: {:?}", started.err());
                        assert_eq!(rng.state(), constructed_rng.state(), "{id:?} {status:?}");
                    }
                    Err(error) => {
                        refused += 1;
                        assert_eq!(
                            started.err(),
                            Some(NpcTrainerBattleError::Battle(error)),
                            "{id:?} {status:?}"
                        );
                        assert_eq!(rng.state(), before, "{id:?} {status:?}: refusal drew");
                    }
                }
            }
        }
        eprintln!("swept {swept} trainers: {accepted} accepted, {refused} refused");
        assert!(swept > 0 && accepted > 0 && refused > 0);
    }

    #[test]
    fn a_reserve_the_battle_would_refuse_is_refused_before_any_ot_id_draw() {
        const VOLTORB: SpeciesId = SpeciesId(100);
        for slot in [0, 1] {
            let reserve = lead_of(VOLTORB).with_ability_slot(slot);
            let mut rng = Rng::new(1);
            let before = rng.state();
            for _ in 0..2 {
                let result = start_npc_trainer_battle_with_reserves(
                    lead_of(TREECKO),
                    vec![reserve.clone()],
                    TrainerId::MAY_ROUTE_103_MUDKIP,
                    &mut rng,
                );
                assert_eq!(
                    result.err(),
                    Some(NpcTrainerBattleError::Battle(
                        BattleError::AmbiguousPlayerAbility(VOLTORB)
                    )),
                );
                assert_eq!(rng.state(), before, "the refusal must precede every draw");
            }
            assert_eq!(
                ensure_reserve_can_enter(TrainerId::MAY_ROUTE_103_MUDKIP, &reserve).err(),
                Some(NpcTrainerBattleError::Battle(
                    BattleError::AmbiguousPlayerAbility(VOLTORB)
                )),
            );
        }
    }

    #[test]
    fn a_fainted_reserve_is_not_screened_and_rides_the_bench() {
        const VOLTORB: SpeciesId = SpeciesId(100);
        let mut fainted = lead_of(VOLTORB);
        fainted.apply_damage(fainted.stats().max_hp);
        let mut rng = Rng::new(1);
        let battle = start_npc_trainer_battle_with_reserves(
            lead_of(TREECKO),
            vec![fainted],
            TrainerId::MAY_ROUTE_103_MUDKIP,
            &mut rng,
        )
        .expect("a fainted reserve can never enter");
        assert_eq!(battle.player_members().count(), 2);
    }

    #[test]
    fn a_healthy_reserve_joins_the_roster_in_order() {
        let mut rng = Rng::new(1);
        let battle = start_npc_trainer_battle_with_reserves(
            lead_of(TREECKO),
            vec![lead_of(TREECKO)],
            TrainerId::MAY_ROUTE_103_MUDKIP,
            &mut rng,
        )
        .expect("a single-ability reserve is fightable");
        assert_eq!(battle.player_members().count(), 2);
        assert_eq!(battle.player_position(), 0);
    }

    #[test]
    fn single_ability_lead_starts_the_battle() {
        let mut rng = Rng::new(1);
        let result =
            start_npc_trainer_battle(lead_of(TREECKO), TrainerId::MAY_ROUTE_103_MUDKIP, &mut rng);
        assert!(result.is_ok(), "{:?}", result.err());
    }

    /// Route 104's Haley: a level-6 Lotad leading a level-6 Shroomish, scored
    /// with `AI_SCRIPT_CHECK_BAD_MOVE` alone (`trainer_parties.h:8007-8017`,
    /// `trainers.h:7252-7261`). Lotad's level-1 Astonish used to refuse the
    /// whole party.
    #[test]
    fn haleys_real_party_passes_move_admission_and_leads_with_astonish() {
        let data = battle::trainer_data(TrainerId::HALEY_1).unwrap();
        assert_eq!(data.ai_flags, assets::trainers::AiFlags::CHECK_BAD_MOVE);

        let mut rng = Rng::new(1);
        let battle = start_npc_trainer_battle(treecko_lead(), TrainerId::HALEY_1, &mut rng)
            .unwrap_or_else(|error| panic!("{error:?}"));

        let lotad = battle.enemy();
        assert_eq!(lotad.species(), SpeciesId::LOTAD);
        assert_eq!(lotad.level(), 6);
        assert!(
            lotad
                .moves()
                .iter()
                .any(|slot| slot.move_id == MoveId::ASTONISH),
            "{:?}",
            lotad.moves()
        );
        assert_eq!(
            battle.trainer().map(battle::TrainerContext::bench_len),
            Some(1),
            "the level-6 Shroomish waits in reserve"
        );
    }

    /// A Lady holding a Nugget, with a Full Restore in her bag.
    const CINDY_WITH_FULL_RESTORE: TrainerId = TrainerId(114);
    const NUGGET_THEN_EMPTY_PARTY: TrainerId = TrainerId(694);
    const ORAN_BERRY_PARTY: TrainerId = TrainerId(292);

    fn treecko_lead() -> BattlePokemon {
        lead_of(TREECKO)
    }

    #[test]
    fn every_party_shape_maps_its_item_and_moves() {
        const NO_ITEM_DEFAULT: [assets::TrainerMonNoItemDefaultMoves; 1] =
            [assets::TrainerMonNoItemDefaultMoves {
                iv: 1,
                lvl: 5,
                species: TREECKO,
            }];
        const NO_ITEM_CUSTOM: [assets::TrainerMonNoItemCustomMoves; 1] =
            [assets::TrainerMonNoItemCustomMoves {
                iv: 2,
                lvl: 6,
                species: TREECKO,
                moves: [
                    SLASH,
                    battle::MOVE_NONE,
                    battle::MOVE_NONE,
                    battle::MOVE_NONE,
                ],
            }];
        const ITEM_DEFAULT: [assets::TrainerMonItemDefaultMoves; 1] =
            [assets::TrainerMonItemDefaultMoves {
                iv: 3,
                lvl: 7,
                species: TREECKO,
                held_item: ItemId::NUGGET,
            }];
        const ITEM_CUSTOM: [assets::TrainerMonItemCustomMoves; 1] =
            [assets::TrainerMonItemCustomMoves {
                iv: 4,
                lvl: 8,
                species: TREECKO,
                held_item: ItemId::ORAN_BERRY,
                moves: [SLASH, MoveId::TACKLE, battle::MOVE_NONE, battle::MOVE_NONE],
            }];
        let entry = |unscaled_iv, level, custom_moves, held_item| PartyEntry {
            species: TREECKO,
            level,
            unscaled_iv,
            custom_moves,
            held_item,
        };

        assert_eq!(
            party_entries(TrainerParty::NoItemDefaultMoves(&NO_ITEM_DEFAULT)),
            [entry(1, 5, None, ItemId::NONE)]
        );
        assert_eq!(
            party_entries(TrainerParty::NoItemCustomMoves(&NO_ITEM_CUSTOM)),
            [entry(2, 6, Some(vec![SLASH]), ItemId::NONE)]
        );
        assert_eq!(
            party_entries(TrainerParty::ItemDefaultMoves(&ITEM_DEFAULT)),
            [entry(3, 7, None, ItemId::NUGGET)]
        );
        assert_eq!(
            party_entries(TrainerParty::ItemCustomMoves(&ITEM_CUSTOM)),
            [entry(
                4,
                8,
                Some(vec![SLASH, MoveId::TACKLE]),
                ItemId::ORAN_BERRY
            )]
        );
    }

    #[test]
    fn a_held_item_party_still_has_its_personalities() {
        for id in [
            CINDY_WITH_FULL_RESTORE,
            NUGGET_THEN_EMPTY_PARTY,
            ORAN_BERRY_PARTY,
        ] {
            let personalities =
                trainer_party_personalities(id).expect("personalities are item-blind");
            assert_eq!(
                personalities.len(),
                party_entries(battle::trainer_data(id).unwrap().party).len()
            );
        }
    }

    #[test]
    fn an_effect_free_held_item_is_carried_onto_the_built_party() {
        let mut rng = Rng::new(1);
        let battle = start_npc_trainer_battle(treecko_lead(), NUGGET_THEN_EMPTY_PARTY, &mut rng)
            .expect("a Nugget holder with a bare reserve constructs");
        let bench = battle.trainer().expect("a trainer battle").bench();
        assert_eq!(battle.enemy().held_item(), ItemId::NUGGET);
        assert_eq!(
            bench
                .iter()
                .map(BattlePokemon::held_item)
                .collect::<Vec<_>>(),
            [ItemId::NONE]
        );
    }

    #[test]
    fn a_berry_holding_lead_is_refused_before_any_ot_id_draw() {
        let mut rng = Rng::new(1);
        let before = rng.state();
        let lead = treecko_lead().with_held_item(ItemId::SITRUS_BERRY);
        let result = start_npc_trainer_battle(lead, NUGGET_THEN_EMPTY_PARTY, &mut rng);
        assert_eq!(
            result.err(),
            Some(NpcTrainerBattleError::Battle(
                BattleError::UnsupportedHeldItem(ItemId::SITRUS_BERRY)
            ))
        );
        assert_eq!(
            rng.state(),
            before,
            "the lead's item is screened before every draw"
        );
    }

    #[test]
    fn a_trainer_with_a_bag_item_is_refused_before_any_ot_id_draw() {
        let mut rng = Rng::new(1);
        let before = rng.state();
        let result = start_npc_trainer_battle(treecko_lead(), CINDY_WITH_FULL_RESTORE, &mut rng);
        assert_eq!(
            result.err(),
            Some(NpcTrainerBattleError::Battle(
                BattleError::UnsupportedTrainerBagItem(ItemId::FULL_RESTORE)
            )),
            "her party is playable; only her bag is not"
        );
        assert_eq!(rng.state(), before, "the bag screen precedes every draw");
    }

    #[test]
    fn a_party_with_an_unported_move_is_refused_before_any_ot_id_draw() {
        // `TRAINER_THOMAS`: his level-45 Zangoose knows Pursuit.
        let mut rng = Rng::new(1);
        let before = rng.state();
        let result = start_npc_trainer_battle(treecko_lead(), TrainerId(256), &mut rng);
        assert_eq!(
            result.err(),
            Some(NpcTrainerBattleError::Battle(
                BattleError::UnsupportedMoveEffect(MoveId::PURSUIT)
            ))
        );
        assert_eq!(rng.state(), before, "the party screen precedes every draw");
    }

    #[test]
    fn the_oran_berry_party_constructs_now_that_headbutt_flinches() {
        // Neither the Berries nor the party's Headbutt stops it now.
        let mut rng = Rng::new(1);
        let battle = start_npc_trainer_battle(treecko_lead(), ORAN_BERRY_PARTY, &mut rng)
            .unwrap_or_else(|error| panic!("{error:?}"));
        let bench = battle.trainer().expect("a trainer battle").bench();
        assert_eq!(battle.enemy().held_item(), ItemId::ORAN_BERRY);
        assert!(
            std::iter::once(battle.enemy())
                .chain(bench)
                .flat_map(BattlePokemon::moves)
                .any(|slot| slot.move_id == MoveId::HEADBUTT),
            "the move that used to refuse the party is on it"
        );
    }

    #[test]
    fn a_name_without_a_gen_3_byte_is_refused_by_the_screen_that_precedes_every_draw() {
        // The name hash is part of `TrainerPlan::new`, which both the pre-flight and the
        // constructor run before any draw, so an unencodable name is refused up front.
        let mut hash = 0;
        assert_eq!(
            add_encoded_name_to_hash(&mut hash, "AB\u{2603}"),
            Err(NpcTrainerBattleError::UnnamedCharacter {
                name: "AB\u{2603}",
                character: '\u{2603}',
            })
        );
        let mut hash = 0;
        add_encoded_name_to_hash(&mut hash, "AB").expect("plain letters encode");
        assert_eq!(
            hash,
            u32::from(engine::text::char_to_byte('A').unwrap())
                + u32::from(engine::text::char_to_byte('B').unwrap())
        );
    }
}
