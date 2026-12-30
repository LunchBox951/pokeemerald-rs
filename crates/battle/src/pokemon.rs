//! A Pokémon's owned battle state, stat calculation, HP, experience, and
//! move slots.
//!
//! [`BattlePokemon`] carries its held item ([`BattlePokemon::held_item`]); a
//! battle admits it only under the screen [`crate::ensure_held_item_playable`]
//! documents. It carries primary status
//! ([`Status1`]) distinct from [`Volatiles`] — see that type's own docs for
//! what is and is not modelled. Shedinja's 1-HP special case *is* modelled —
//! see `calc_max_hp`.
//!
//! [`evs`] owns the whole EV surface: adoption, KO gains, and the one line
//! [`BattlePokemon::stats`] refuses to cross because of them.
//! [`pp_bonuses`] owns packed PP Up state, while [`learn`] owns level-up
//! move decisions.

use assets::items::ItemId;
use assets::{experience_for_level, AbilityId, BaseStats, MoveId, SpeciesId, Type};

use crate::badge_boosts::BadgeBoosts;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::gender::Gender;
use crate::nature::{Nature, Stat};
use crate::stat_stage::StatStage;
use crate::status1::{Status1, TOXIC_COUNTER_MAX};
use crate::volatile::Volatiles;

pub mod evs;
pub mod learn;
pub mod pp_bonuses;

#[cfg(test)]
mod tests;

pub use evs::{Evs, MAX_PER_STAT_EVS, MAX_TOTAL_EVS};
pub use learn::{
    ExperienceAward, ExperienceStep, LearnedMove, MoveLearnDecision, MoveLearnResolution,
    PendingMoveLearn,
};
pub use pp_bonuses::{calculate_pp_with_bonus, PpBonuses, MAX_PP_UPS};

/// Maximum number of moves a Pokémon can know.
pub const MAX_MON_MOVES: usize = 4;

/// Empty move-slot marker, which cannot be used as a known move.
pub const MOVE_NONE: MoveId = MoveId::NONE;

/// Reserved empty-species marker.
pub const SPECIES_NONE: SpeciesId = SpeciesId(0);

/// First reserved old-Unown compatibility species.
///
/// The inclusive range through [`SPECIES_OLD_UNOWN_Z`] contains dummy stat
/// rows rather than obtainable species (`src/data/pokemon/species_info.h:5`).
pub const SPECIES_OLD_UNOWN_B: SpeciesId = SpeciesId(252);

/// Last reserved old-Unown compatibility species.
pub const SPECIES_OLD_UNOWN_Z: SpeciesId = SpeciesId(276);

/// Shedinja's species identifier.
pub const SPECIES_SHEDINJA: SpeciesId = SpeciesId(303);

/// Minimum valid Pokémon level.
pub const MIN_LEVEL: u8 = 1;

/// Maximum valid Pokémon level.
pub const MAX_LEVEL: u8 = 100;

/// Maximum individual value for one stat.
pub const MAX_IV: u8 = 31;

/// Individual values for all six stats, each in `0..=`[`MAX_IV`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Ivs {
    /// HP individual value.
    pub hp: u8,
    /// Attack individual value.
    pub attack: u8,
    /// Defense individual value.
    pub defense: u8,
    /// Speed individual value.
    pub speed: u8,
    /// Special Attack individual value.
    pub sp_attack: u8,
    /// Special Defense individual value.
    pub sp_defense: u8,
}

impl Ivs {
    /// Values in HP, Attack, Defense, Speed, Special Attack, Special Defense
    /// order.
    #[must_use]
    pub const fn as_array(self) -> [u8; 6] {
        [
            self.hp,
            self.attack,
            self.defense,
            self.speed,
            self.sp_attack,
            self.sp_defense,
        ]
    }

    const fn first_invalid(self) -> Option<u8> {
        let values = self.as_array();
        let mut index = 0;
        while index < values.len() {
            if values[index] > MAX_IV {
                return Some(values[index]);
            }
            index += 1;
        }
        None
    }

    /// Whether every value is in `0..=`[`MAX_IV`].
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.first_invalid().is_none()
    }
}

/// Computed battle stats before applying [`StatStages`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stats {
    /// Maximum HP.
    pub max_hp: u32,
    /// Attack.
    pub attack: u32,
    /// Defense.
    pub defense: u32,
    /// Speed.
    pub speed: u32,
    /// Special Attack.
    pub sp_attack: u32,
    /// Special Defense.
    pub sp_defense: u32,
}

/// The five combat, accuracy, and evasion stages for one battler.
///
/// Every stage starts at [`StatStage::NEUTRAL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StatStages {
    /// Attack stage.
    pub attack: StatStage,
    /// Defense stage.
    pub defense: StatStage,
    /// Speed stage.
    pub speed: StatStage,
    /// Special Attack stage.
    pub sp_attack: StatStage,
    /// Special Defense stage.
    pub sp_defense: StatStage,
    /// Accuracy stage.
    pub accuracy: StatStage,
    /// Evasion stage.
    pub evasion: StatStage,
}

impl Default for StatStages {
    fn default() -> Self {
        Self {
            attack: StatStage::NEUTRAL,
            defense: StatStage::NEUTRAL,
            speed: StatStage::NEUTRAL,
            sp_attack: StatStage::NEUTRAL,
            sp_defense: StatStage::NEUTRAL,
            accuracy: StatStage::NEUTRAL,
            evasion: StatStage::NEUTRAL,
        }
    }
}

/// One known move and its remaining PP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MoveSlot {
    /// The known move.
    pub move_id: MoveId,
    /// Remaining PP. A battler built in-process holds at most
    /// [`BattlePokemon::max_pp`]; one adopted from a save may hold more
    /// ([`BattlePokemon::with_saved_pp`]).
    pub pp: u8,
}

const STAT_FORMULA_SCALE: u32 = 100;
const EFFORT_VALUES_PER_STAT_POINT: u32 = 4;
const NON_HP_STAT_OFFSET: u32 = 5;
const HP_STAT_OFFSET: u32 = 10;
const SHEDINJA_MAX_HP: u32 = 1;
const PARALYSIS_SPEED_DIVISOR: u32 = 4;

fn calc_stat(
    base: u8,
    individual_value: u8,
    effort_value: u8,
    level: u8,
    nature: Nature,
    stat: Stat,
) -> u32 {
    let effort_contribution = u32::from(effort_value) / EFFORT_VALUES_PER_STAT_POINT;
    let scaled_stat = (2 * u32::from(base) + u32::from(individual_value) + effort_contribution)
        * u32::from(level)
        / STAT_FORMULA_SCALE;
    nature.modify_stat(stat, scaled_stat + NON_HP_STAT_OFFSET)
}

/// Current HP after a stat recalculation: `CalculateMonStats`' HP rule
/// (`src/pokemon.c:2866-2895`) with `BUGFIX` off, so a non-positive result
/// wraps through the 16-bit HP field rather than clamping to one.
fn hp_after_recalculation(species: SpeciesId, current_hp: u32, old_max: u32, new_max: u32) -> u32 {
    if species == SPECIES_SHEDINJA {
        return if current_hp != 0 || old_max == 0 {
            SHEDINJA_MAX_HP
        } else {
            0
        };
    }
    if current_hp == 0 {
        return if old_max == 0 { new_max } else { 0 };
    }
    let moved = i64::from(current_hp) + i64::from(new_max) - i64::from(old_max);
    u32::try_from(moved.rem_euclid(HP_FIELD_MODULUS)).unwrap_or(0)
}

/// The party record's HP field is a `u16` (`struct Pokemon::hp`).
const HP_FIELD_MODULUS: i64 = 1 << 16;

fn calc_max_hp(
    species: SpeciesId,
    base: u8,
    individual_value: u8,
    effort_value: u8,
    level: u8,
) -> u32 {
    if species == SPECIES_SHEDINJA {
        // Shedinja bypasses every ordinary HP input (`src/pokemon.c:2845-2848`).
        return SHEDINJA_MAX_HP;
    }
    let effort_contribution = u32::from(effort_value) / EFFORT_VALUES_PER_STAT_POINT;
    let scaled_stat = (2 * u32::from(base) + u32::from(individual_value) + effort_contribution)
        * u32::from(level)
        / STAT_FORMULA_SCALE;
    scaled_stat + u32::from(level) + HP_STAT_OFFSET
}

/// Emerald's Speed Forme base stats, applied to Deoxys outside link battles.
const DEOXYS_SPEED_FORME_ATTACK: u8 = 95;
const DEOXYS_SPEED_FORME_DEFENSE: u8 = 90;
const DEOXYS_SPEED_FORME_SPEED: u8 = 180;
const DEOXYS_SPEED_FORME_SP_ATTACK: u8 = 95;
const DEOXYS_SPEED_FORME_SP_DEFENSE: u8 = 90;

/// Base stats a single-player battle reads for `species`.
///
/// Upstream `GetDeoxysStat` replaces Deoxys's five non-HP base stats with the
/// Speed Forme values outside link battles (`pokemon.c:2698-2712`); the dex row
/// and the save-time `CalculateMonStats` cache stay on the raw Normal Forme data.
fn effective_battle_base_stats(species: SpeciesId, base: &BaseStats) -> BaseStats {
    if species != SpeciesId::DEOXYS {
        return *base;
    }
    BaseStats {
        attack: DEOXYS_SPEED_FORME_ATTACK,
        defense: DEOXYS_SPEED_FORME_DEFENSE,
        speed: DEOXYS_SPEED_FORME_SPEED,
        sp_attack: DEOXYS_SPEED_FORME_SP_ATTACK,
        sp_defense: DEOXYS_SPEED_FORME_SP_DEFENSE,
        ..*base
    }
}

/// Computes battle stats with zero EVs.
#[must_use]
pub fn compute_stats(
    species: SpeciesId,
    base: &BaseStats,
    level: u8,
    nature: Nature,
    ivs: Ivs,
) -> Stats {
    compute_stats_with_evs(species, base, level, nature, ivs, Evs::default())
}

/// Computes battle stats with explicit EVs.
#[must_use]
pub fn compute_stats_with_evs(
    species: SpeciesId,
    base: &BaseStats,
    level: u8,
    nature: Nature,
    ivs: Ivs,
    evs: Evs,
) -> Stats {
    Stats {
        max_hp: calc_max_hp(species, base.hp, ivs.hp, evs.hp, level),
        attack: calc_stat(
            base.attack,
            ivs.attack,
            evs.attack,
            level,
            nature,
            Stat::Attack,
        ),
        defense: calc_stat(
            base.defense,
            ivs.defense,
            evs.defense,
            level,
            nature,
            Stat::Defense,
        ),
        speed: calc_stat(base.speed, ivs.speed, evs.speed, level, nature, Stat::Speed),
        sp_attack: calc_stat(
            base.sp_attack,
            ivs.sp_attack,
            evs.sp_attack,
            level,
            nature,
            Stat::SpAttack,
        ),
        sp_defense: calc_stat(
            base.sp_defense,
            ivs.sp_defense,
            evs.sp_defense,
            level,
            nature,
            Stat::SpDefense,
        ),
    }
}

const fn is_placeholder_species(species: SpeciesId) -> bool {
    species.0 == SPECIES_NONE.0
        || (species.0 >= SPECIES_OLD_UNOWN_B.0 && species.0 <= SPECIES_OLD_UNOWN_Z.0)
}

const ABILITY_SLOT_MASK: u8 = 1;

fn initial_ability_slot(base_stats: &BaseStats, personality: u32) -> u8 {
    let has_secondary_ability = base_stats.abilities[1].0 != 0;
    u8::from(has_secondary_ability && personality & u32::from(ABILITY_SLOT_MASK) != 0)
}

/// The ability [`BattlePokemon::new`] selects for `personality`, without building the Pokémon.
pub(crate) fn initial_ability(base_stats: &BaseStats, personality: u32) -> AbilityId {
    let [first, second] = base_stats.abilities;
    if initial_ability_slot(base_stats, personality) == 0 {
        first
    } else {
        second
    }
}

/// A single battler's owned state.
///
/// Construction guarantees a valid species, level, IV set, and non-empty
/// moveset of at most [`MAX_MON_MOVES`] real moves. Methods preserve those
/// invariants while changing battle state.
#[derive(Debug, Clone)]
pub struct BattlePokemon {
    species: SpeciesId,
    level: u8,
    /// The construction level, fixed for this instance's lifetime; the save
    /// encoders compare it with [`BattlePokemon::level`] to detect a session
    /// level-up.
    ///
    /// Excluded from [`PartialEq`] (below): provenance, not battle identity.
    created_at_level: u8,
    nature: Nature,
    ivs: Ivs,
    personality: u32,
    ability_slot: u8,
    original_trainer_id: u32,
    /// Raw game-text OT name with its terminator; `None` when the boundary
    /// that built this Pokémon never recorded one.
    ///
    /// Excluded from [`PartialEq`] (below): the save encoder does not write
    /// it back, so a reloaded Pokémon differs only in this provenance.
    original_trainer_name: Option<[u8; 8]>,
    /// Whether the save owner is not this Pokémon's original trainer
    /// (`IsTradedMon`, `pokeemerald/src/pokemon.c:6602-6609`). Decided at the
    /// save boundary, which alone sees the owner's name and id; battle only
    /// reads it, for `Cmd_getexp`'s traded-recipient bonus.
    traded_recipient: bool,
    /// `PokemonSubstruct3::modernFatefulEncounter`
    /// (`pokeemerald/include/pokemon.h:175`): set on every legitimately
    /// obtained Mew or Deoxys (`CreateEventMon`, `src/pokemon.c:2633-2639`).
    /// Only the obedience gate reads it, for those two species
    /// (`IsBattlerModernFatefulEncounter`, `src/battle_util.c:3913-3921`).
    /// `false` until [`BattlePokemon::with_modern_fateful_encounter`], as
    /// `CreateMon` leaves it.
    modern_fateful_encounter: bool,
    /// The held item, [`ItemId::NONE`] when empty. Part of the mon's identity,
    /// so it survives fainting and write-back; which items a battle accepts is
    /// decided by [`crate::battle::held_item`].
    held_item: ItemId,
    /// Species typing, fixed at construction and the only typing a save or
    /// switch-in reload sees (`gBaseStats[species].type1`/`type2`).
    types: [Type; 2],
    /// A battle-only typing laid over [`Self::types`] while the mon is on the
    /// field: Color Change's `SET_BATTLER_TYPE` writes `gBattleMons[].type1`
    /// and `.type2`, never the party record (`src/battle_util.c:2749`-`:2766`).
    /// Cleared with the rest of the battle scratch.
    temporary_types: Option<[Type; 2]>,
    base_stats: BaseStats,
    experience: u32,
    stats: Stats,
    /// The authoritative stat block as upstream stores it in the party
    /// record: the last `CalculateMonStats` result (or the loaded block),
    /// never Deoxys's Speed Forme view. Equal to [`Self::stats`] for every
    /// other species. A save writes this block back and never recomputes it
    /// (`src/load_save.c:160-178`); only a level-up replaces it.
    cached_stats: Stats,
    current_hp: u32,
    /// This mon's effort values -- see the [`evs`] module docs for the full
    /// adoption/gain lifecycle and what carrying them does, and does not,
    /// change.
    evs: Evs,
    moves: Vec<MoveSlot>,
    pp_bonuses: PpBonuses,
    stages: StatStages,
    volatiles: Volatiles,
    status1: Status1,
    /// The battle copy's toxic counter, advanced by
    /// `ENDTURN_BAD_POISON` (`pokeemerald/src/battle_util.c:1542`-`:1544`).
    /// [`BattlePokemon::status1`] keeps the party's stored word; this is the
    /// separate count the battle's `gBattleMons` copy carries. Zero unless
    /// `status1` is [`Status1::BadPoisoned`], which seeds it.
    toxic_turns: u8,
    /// See [`BattlePokemon::stat_badges`]. Excluded from [`PartialEq`]
    /// (below): battle context, not identity.
    stat_badges: BadgeBoosts,
    pending_move_learn: Option<PendingMoveLearn>,
    /// The ability Trace copied for this battler's current time on the field
    /// (`gBattleMons[].ability`, which `Cmd_switchindataupdate` reloads from
    /// the species slot on every send-out). Never part of a save: see
    /// [`BattlePokemon::native_ability`].
    traced_ability: Option<AbilityId>,
    /// `Cmd_getexp` case 6 has zeroed this battler's battle-copy ability and
    /// item (`src/battle_script_commands.c:3519`-`:3526`). Battle scratch
    /// only: the party record's ability slot and [`Self::held_item`] are
    /// untouched, and it ends with the rest of the scratch.
    reward_identity_cleared: bool,
}

// Manual, rather than derived, so `created_at_level` (its own doc comment)
// can stay out of it without a wrapper type.
impl PartialEq for BattlePokemon {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            species,
            level,
            created_at_level: _,
            nature,
            ivs,
            personality,
            ability_slot,
            original_trainer_id,
            original_trainer_name: _,
            traded_recipient,
            modern_fateful_encounter,
            held_item,
            types,
            temporary_types,
            base_stats,
            experience,
            stats,
            cached_stats,
            current_hp,
            evs,
            moves,
            pp_bonuses,
            stages,
            volatiles,
            status1,
            toxic_turns,
            stat_badges: _,
            pending_move_learn,
            traced_ability,
            reward_identity_cleared,
        } = self;
        *species == other.species
            && *level == other.level
            && *nature == other.nature
            && *ivs == other.ivs
            && *personality == other.personality
            && *ability_slot == other.ability_slot
            && *original_trainer_id == other.original_trainer_id
            && *traded_recipient == other.traded_recipient
            && *modern_fateful_encounter == other.modern_fateful_encounter
            && *held_item == other.held_item
            && *types == other.types
            && *temporary_types == other.temporary_types
            && *base_stats == other.base_stats
            && *experience == other.experience
            && *stats == other.stats
            && *cached_stats == other.cached_stats
            && *current_hp == other.current_hp
            && *evs == other.evs
            && *moves == other.moves
            && *pp_bonuses == other.pp_bonuses
            && *stages == other.stages
            && *volatiles == other.volatiles
            && *status1 == other.status1
            && *toxic_turns == other.toxic_turns
            && *pending_move_learn == other.pending_move_learn
            && *traced_ability == other.traced_ability
            && *reward_identity_cleared == other.reward_identity_cleared
    }
}

impl Eq for BattlePokemon {}

impl BattlePokemon {
    /// Validates inputs that do not depend on generated personality or IVs.
    ///
    /// A valid request has a level in [`MIN_LEVEL`]`..=`[`MAX_LEVEL`], one to
    /// [`MAX_MON_MOVES`] known moves with no [`MOVE_NONE`] entries, and a real
    /// species outside the reserved [`SPECIES_NONE`] and old-Unown ranges.
    /// Wild construction calls this before drawing random values so invalid
    /// requests do not advance the shared RNG stream.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::InvalidLevel`],
    /// [`BattleError::InvalidMoveCount`], [`BattleError::PlaceholderMove`],
    /// [`BattleError::PlaceholderSpecies`], [`BattleError::UnknownSpecies`],
    /// or [`BattleError::UnknownMove`] for the corresponding invalid input.
    pub fn validate(
        dex: &Dex,
        species: SpeciesId,
        level: u8,
        moves: &[MoveId],
    ) -> Result<(), BattleError> {
        if !(MIN_LEVEL..=MAX_LEVEL).contains(&level) {
            return Err(BattleError::InvalidLevel(level));
        }
        let invalid_move_count = moves.is_empty() || moves.len() > MAX_MON_MOVES;
        if invalid_move_count {
            return Err(BattleError::InvalidMoveCount(moves.len()));
        }
        if let Some(index) = moves.iter().position(|move_id| *move_id == MOVE_NONE) {
            return Err(BattleError::PlaceholderMove(index));
        }
        if is_placeholder_species(species) {
            return Err(BattleError::PlaceholderSpecies);
        }
        dex.species(species)?;
        for move_id in moves {
            dex.move_data(*move_id)?;
        }
        Ok(())
    }

    /// Builds a full-HP battler with base PP and neutral battle scratch.
    ///
    /// Nature comes from [`Nature::from_personality`]. Ability slot defaults
    /// to personality parity for species with two abilities and zero for
    /// species with one ability. Every IV must be in `0..=`[`MAX_IV`]; other
    /// input requirements are documented by [`BattlePokemon::validate`].
    ///
    /// # Errors
    ///
    /// Returns the errors documented by [`BattlePokemon::validate`], or
    /// [`BattleError::InvalidIv`] when any IV exceeds [`MAX_IV`].
    pub fn new(
        dex: &Dex,
        species: SpeciesId,
        level: u8,
        ivs: Ivs,
        personality: u32,
        moves: Vec<MoveId>,
    ) -> Result<Self, BattleError> {
        Self::validate(dex, species, level, &moves)?;
        let nature = Nature::from_personality(personality);
        if let Some(invalid_iv) = ivs.first_invalid() {
            return Err(BattleError::InvalidIv(invalid_iv));
        }
        let base = dex.species(species)?;
        let experience = experience_for_level(base.growth_rate, level)
            .map_err(|_| BattleError::InvalidLevel(level))?;
        let stats = compute_stats(
            species,
            &effective_battle_base_stats(species, base),
            level,
            nature,
            ivs,
        );
        let cached_stats = compute_stats(species, base, level, nature, ivs);
        let mut slots = Vec::with_capacity(moves.len());
        for move_id in moves {
            let pp = dex.move_data(move_id)?.pp;
            slots.push(MoveSlot { move_id, pp });
        }
        Ok(Self {
            species,
            level,
            created_at_level: level,
            nature,
            ivs,
            personality,
            ability_slot: initial_ability_slot(base, personality),
            original_trainer_id: 0,
            original_trainer_name: None,
            traded_recipient: false,
            modern_fateful_encounter: false,
            held_item: ItemId::NONE,
            types: base.types,
            temporary_types: None,
            base_stats: *base,
            experience,
            stats,
            cached_stats,
            current_hp: stats.max_hp,
            // `CreateBoxMon` zeroes the box before writing the fields it
            // sets, and the EV bytes are not one of them: a freshly built
            // mon has no effort values. A saved one restores its own bytes
            // through [`BattlePokemon::with_evs`].
            evs: Evs::default(),
            moves: slots,
            pp_bonuses: PpBonuses::NONE,
            stages: StatStages::default(),
            volatiles: Volatiles::default(),
            status1: Status1::default(),
            toxic_turns: 0,
            stat_badges: BadgeBoosts::NONE,
            pending_move_learn: None,
            traced_ability: None,
            reward_identity_cleared: false,
        })
    }

    /// Applies saved PP Ups and refills every known move to its adjusted
    /// maximum.
    ///
    /// # Errors
    ///
    /// Returns the lookup error for any known move missing from `dex`.
    pub fn with_pp_bonuses(mut self, dex: &Dex, bonuses: PpBonuses) -> Result<Self, BattleError> {
        self.pp_bonuses = bonuses;
        for index in 0..self.moves.len() {
            let full = self.max_pp(dex, index)?;
            self.moves[index].pp = full;
        }
        Ok(self)
    }

    /// Adopts a saved record's remaining PP for one move slot exactly as
    /// stored, even above [`BattlePokemon::max_pp`]; upstream provenance is
    /// in the `party` module docs ("Move PP"). Spending
    /// ([`BattlePokemon::deduct_pp`]) counts down from the stored value and
    /// [`BattlePokemon::heal`] restores the maximum.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::InvalidMoveSlot`] when `index` is empty.
    pub fn with_saved_pp(mut self, index: usize, pp: u8) -> Result<Self, BattleError> {
        self.moves
            .get_mut(index)
            .ok_or(BattleError::InvalidMoveSlot(index))?
            .pp = pp;
        Ok(self)
    }

    /// Species identifier.
    #[must_use]
    pub const fn species(&self) -> SpeciesId {
        self.species
    }

    /// Current level in [`MIN_LEVEL`]`..=`[`MAX_LEVEL`].
    #[must_use]
    pub const fn level(&self) -> u8 {
        self.level
    }

    /// The level [`BattlePokemon::new`] built this instance at — see
    /// [`Self::created_at_level`]'s own field doc.
    #[must_use]
    pub const fn created_at_level(&self) -> u8 {
        self.created_at_level
    }

    /// Accumulated experience on this species' growth curve.
    #[must_use]
    pub const fn experience(&self) -> u32 {
        self.experience
    }

    /// Nature derived from the personality value.
    #[must_use]
    pub const fn nature(&self) -> Nature {
        self.nature
    }

    /// Individual values.
    #[must_use]
    pub const fn ivs(&self) -> Ivs {
        self.ivs
    }

    /// Personality value used to derive nature and the initial ability slot.
    #[must_use]
    pub const fn personality(&self) -> u32 {
        self.personality
    }

    /// The ability battle mechanics read: the one Trace copied this turn on
    /// the field, else [`BattlePokemon::native_ability`]; `ABILITY_NONE` once
    /// [`BattlePokemon::clear_reward_identity`] has run.
    #[must_use]
    pub const fn ability(&self) -> AbilityId {
        if self.reward_identity_cleared {
            return AbilityId::NONE;
        }
        match self.traced_ability {
            Some(traced) => traced,
            None => self.native_ability(),
        }
    }

    /// Gender from the species ratio and the personality's low byte.
    #[must_use]
    pub const fn gender(&self) -> Gender {
        Gender::of_personality(self.base_stats.gender_ratio, self.personality)
    }

    /// Ability selected by [`BattlePokemon::ability_slot`], which a copy by
    /// Trace never changes.
    ///
    /// The slot is read verbatim, as upstream's `GetAbilityBySpecies` does
    /// (`pokemon.c:4546-4554`): a saved slot 1 on a single-ability species
    /// yields [`AbilityId`]`(0)` (`ABILITY_NONE`), not the primary. Construction
    /// never picks such a slot ([`initial_ability_slot`]); only a restored save
    /// ([`BattlePokemon::with_ability_slot`]) can.
    #[must_use]
    pub const fn native_ability(&self) -> AbilityId {
        let [first, second] = self.base_stats.abilities;
        if self.ability_slot == 0 {
            first
        } else {
            second
        }
    }

    /// Stored ability slot, either zero or one.
    #[must_use]
    pub const fn ability_slot(&self) -> u8 {
        self.ability_slot
    }

    /// Both of this species' ability slots, regardless of which one this
    /// Pokemon has. `[second]` is [`AbilityId`]`(0)` for a single-ability
    /// species.
    ///
    /// Trainer AI's ability guess for an unrevealed target reads both slots
    /// rather than [`BattlePokemon::ability`] (`src/battle_ai_script_commands.c:
    /// 1350-1391`).
    #[must_use]
    pub(crate) const fn ability_slots(&self) -> [AbilityId; 2] {
        self.base_stats.abilities
    }

    /// Restores a saved ability slot, masking the input to one bit.
    #[must_use]
    pub const fn with_ability_slot(mut self, ability_slot: u8) -> Self {
        self.ability_slot = ability_slot & ABILITY_SLOT_MASK;
        self
    }

    /// The trainer id of the Pokémon's original trainer.
    ///
    /// This identity belongs to the Pokémon rather than its current owner;
    /// traded Pokémon therefore retain it when they move between saves.
    #[must_use]
    pub const fn original_trainer_id(&self) -> u32 {
        self.original_trainer_id
    }

    /// Whether this Pokémon was classified as traded relative to the save
    /// owner (`IsTradedMon`, `pokeemerald/src/pokemon.c:6602-6609`). `false`
    /// until [`Self::with_traded_recipient`] says otherwise.
    #[must_use]
    pub const fn is_traded_recipient(&self) -> bool {
        self.traded_recipient
    }

    /// Record the traded-recipient classification made at the save boundary.
    #[must_use]
    pub const fn with_traded_recipient(mut self, traded_recipient: bool) -> Self {
        self.traded_recipient = traded_recipient;
        self
    }

    /// Whether the record carries the modern fateful-encounter bit
    /// (`MON_DATA_MODERN_FATEFUL_ENCOUNTER`). `false` until
    /// [`Self::with_modern_fateful_encounter`] says otherwise.
    #[must_use]
    pub const fn is_modern_fateful_encounter(&self) -> bool {
        self.modern_fateful_encounter
    }

    /// Record the fateful-encounter bit at the boundary that restores this
    /// Pokémon from a save record.
    #[must_use]
    pub const fn with_modern_fateful_encounter(mut self, modern_fateful_encounter: bool) -> Self {
        self.modern_fateful_encounter = modern_fateful_encounter;
        self
    }

    /// Assign the original-trainer identity at the boundary that creates or
    /// restores this Pokémon.
    #[must_use]
    pub const fn with_original_trainer_id(mut self, original_trainer_id: u32) -> Self {
        self.original_trainer_id = original_trainer_id;
        self
    }

    /// The original trainer's raw game-text name, terminator appended
    /// (`GetBoxMonData(MON_DATA_OT_NAME)`), when recorded.
    #[must_use]
    pub const fn original_trainer_name(&self) -> Option<&[u8; 8]> {
        self.original_trainer_name.as_ref()
    }

    /// Records the original trainer's seven saved name bytes; the eighth
    /// buffer byte is the terminator `GetBoxMonData` appends.
    #[must_use]
    pub const fn with_original_trainer_name(mut self, saved_name: [u8; 7]) -> Self {
        let mut name = [crate::obedience::TEXT_EOS; 8];
        let mut index = 0;
        while index < 7 {
            name[index] = saved_name[index];
            index += 1;
        }
        self.original_trainer_name = Some(name);
        self
    }

    /// The item this Pokémon holds, [`ItemId::NONE`] when empty.
    #[must_use]
    pub const fn held_item(&self) -> ItemId {
        self.held_item
    }

    /// The item battle effects read: [`BattlePokemon::held_item`], or
    /// [`ItemId::NONE`] once [`BattlePokemon::clear_reward_identity`] has run.
    #[must_use]
    pub(crate) const fn battle_held_item(&self) -> ItemId {
        if self.reward_identity_cleared {
            ItemId::NONE
        } else {
            self.held_item
        }
    }

    /// Give this Pokémon `held_item` at the boundary that creates or restores
    /// it, mirroring `MON_DATA_HELD_ITEM` written after `CreateMon`
    /// (`battle_main.c:2035-2065`).
    #[must_use]
    pub const fn with_held_item(mut self, held_item: ItemId) -> Self {
        self.held_item = held_item;
        self
    }

    /// Empties the hand after the item is consumed in battle, mirroring
    /// `Cmd_removeitem` (`src/battle_script_commands.c:5901`-`:5909`).
    pub(crate) const fn consume_held_item(&mut self) {
        self.held_item = ItemId::NONE;
    }

    /// The typing this Pokémon fights with: a battle-only change such as
    /// Color Change's if it holds one, otherwise [`BattlePokemon::species_types`].
    /// Every damage, STAB and type-immunity read goes through here
    /// (`IS_BATTLER_OF_TYPE` reads `gBattleMons[].type1`/`.type2`).
    #[must_use]
    pub const fn types(&self) -> [Type; 2] {
        match self.temporary_types {
            Some(types) => types,
            None => self.types,
        }
    }

    /// Species types captured at construction: what a save holds and what
    /// every switch-in reloads, whatever the battle has changed since.
    #[must_use]
    pub const fn species_types(&self) -> [Type; 2] {
        self.types
    }

    /// `SET_BATTLER_TYPE`: both of this battler's type slots become
    /// `new_type` until it leaves the field (`src/battle_util.c:2757`).
    pub(crate) const fn set_temporary_type(&mut self, new_type: Type) {
        self.temporary_types = Some([new_type, new_type]);
    }

    /// Computed battle stats.
    #[must_use]
    pub const fn stats(&self) -> Stats {
        self.stats
    }

    /// The authoritative stat block a save writes back: the loaded or last
    /// recalculated cache, never Deoxys's Speed Forme view
    /// ([`BattlePokemon::stats`]), which is the only place the two differ.
    #[must_use]
    pub const fn cached_stats(&self) -> Stats {
        self.cached_stats
    }

    /// Current HP (`0` means fainted).
    #[must_use]
    pub const fn current_hp(&self) -> u32 {
        self.current_hp
    }

    /// Known moves and their remaining PP in slot order.
    ///
    /// The slice is non-empty, contains no [`MOVE_NONE`], and has at most
    /// [`MAX_MON_MOVES`] entries.
    #[must_use]
    pub fn moves(&self) -> &[MoveSlot] {
        &self.moves
    }

    /// Move in `index`, or `None` when that slot is empty.
    #[must_use]
    pub fn move_at(&self, index: usize) -> Option<MoveId> {
        self.moves.get(index).map(|slot| slot.move_id)
    }

    /// Packed PP Up state, including bits for currently empty move slots.
    #[must_use]
    pub const fn pp_bonuses(&self) -> PpBonuses {
        self.pp_bonuses
    }

    /// Maximum PP for `index`, including PP Ups assigned to that slot.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::InvalidMoveSlot`] when `index` is empty, or the
    /// lookup error for a known move missing from `dex`.
    pub fn max_pp(&self, dex: &Dex, index: usize) -> Result<u8, BattleError> {
        let slot = self
            .moves
            .get(index)
            .ok_or(BattleError::InvalidMoveSlot(index))?;
        let base_pp = dex.move_data(slot.move_id)?.pp;
        Ok(calculate_pp_with_bonus(base_pp, self.pp_bonuses, index))
    }

    /// In-battle stat stages.
    #[must_use]
    pub const fn stages(&self) -> StatStages {
        self.stages
    }

    /// Mutable access to the independently constrained stat stages.
    pub fn stages_mut(&mut self) -> &mut StatStages {
        &mut self.stages
    }

    /// Whether current HP is zero.
    #[must_use]
    pub const fn is_fainted(&self) -> bool {
        self.current_hp == 0
    }

    /// Subtracts HP, saturating at zero.
    pub fn apply_damage(&mut self, amount: u32) {
        self.current_hp = self.current_hp.saturating_sub(amount);
    }

    /// Adds HP, saturating on overflow and clamping at maximum HP.
    ///
    /// This can revive a fainted battler because upstream's HP-gain branch has
    /// no fainted guard (`src/battle_script_commands.c:1896-1900`).
    pub fn heal_hp(&mut self, amount: u32) {
        self.current_hp = self
            .current_hp
            .saturating_add(amount)
            .min(self.stats.max_hp);
    }

    /// Current volatile conditions.
    #[must_use]
    pub const fn volatiles(&self) -> Volatiles {
        self.volatiles
    }

    /// Mutable access to independently valid volatile conditions.
    pub const fn volatiles_mut(&mut self) -> &mut Volatiles {
        &mut self.volatiles
    }

    /// Current primary status, as the party stores it.
    ///
    /// For [`Status1::BadPoisoned`] the counter is the stored word's, which a
    /// save writes back untouched; the count the battle advances each end of
    /// turn is separate (`ENDTURN_BAD_POISON` emits no status write-back,
    /// `pokeemerald/src/battle_util.c:1536`-`:1549`), so a residual never
    /// changes this value.
    #[must_use]
    pub const fn status1(&self) -> Status1 {
        self.status1
    }

    /// Overwrites the primary status: a whole-status write, which upstream
    /// emits to the party and applies to the battle copy alike (infliction,
    /// cure, faint). `Asleep { turns: 0 }` is stored as [`Status1::Healthy`]:
    /// upstream's cleared sleep bits are a healthy battler. A
    /// [`Status1::BadPoisoned`] counter seeds the battle's own count; every
    /// other status zeroes it.
    ///
    /// The toxic residual must not call this: it advances only the battle
    /// copy's count ([`BattlePokemon::advance_toxic_turns`]).
    ///
    /// # Panics
    ///
    /// Panics if a bad-poison counter exceeds [`TOXIC_COUNTER_MAX`], which no
    /// four-bit status word can hold.
    pub fn set_status1(&mut self, status1: Status1) {
        self.status1 = status1.normalised();
        self.toxic_turns = self.stored_toxic_counter();
    }

    /// The counter in the stored status word, zero for any other status.
    fn stored_toxic_counter(&self) -> u8 {
        match self.status1 {
            Status1::BadPoisoned { counter } => {
                assert!(
                    counter <= TOXIC_COUNTER_MAX,
                    "a toxic counter of {counter} does not fit STATUS1_TOXIC_COUNTER's four bits"
                );
                counter
            }
            _ => 0,
        }
    }

    /// `ENDTURN_BAD_POISON`'s counter step: raises the battle copy's toxic
    /// count by one unless it already sits at [`TOXIC_COUNTER_MAX`], and
    /// returns the count to multiply by
    /// (`pokeemerald/src/battle_util.c:1542`-`:1544`). Returns `None`, changing
    /// nothing, for a battler that is not badly poisoned.
    pub(crate) fn advance_toxic_turns(&mut self) -> Option<u8> {
        if !self.status1.is_bad_poisoned() {
            return None;
        }
        if self.toxic_turns < TOXIC_COUNTER_MAX {
            self.toxic_turns += 1;
        }
        Some(self.toxic_turns)
    }

    /// Resets stat stages and volatile conditions before returning this
    /// battler to persistent party state.
    ///
    /// [`BattlePokemon::status1`] is deliberately left untouched here,
    /// unlike stages and volatiles: `crates/pokeemerald-rs`'s
    /// `finalize_battle_turn` calls this on the surviving lead mon after
    /// *every* battle outcome, including an ordinary win, and upstream
    /// paralysis or poison outlives a win precisely because nothing but a
    /// faint, a heal, or a cure clears either — only
    /// `Cmd_cleareffectsonfaint`'s `hp == 0`
    /// branch zeroes `status1` (`battle_script_commands.c:3063`-`:3077`), a
    /// narrower precondition than "this battler is leaving battle" that this
    /// one shared method cannot express for both of its callers at once.
    /// [`BattlePokemon::heal`] is the faithful cure path for a survivor; a
    /// corpse's own `hp == 0` clear is its faint-settlement caller's own
    /// explicit [`BattlePokemon::set_status1`] call, right alongside this
    /// method (`crate::battle::execute::Battle::settle_faint`, the
    /// double-faint arm of `crate::battle::execute::pipelines`).
    ///
    /// The toxic counter the battle advanced is battle scratch too: it is
    /// reseeded from the stored status word, which is what a switch-in
    /// reloads (`Cmd_switchindataupdate` copies the party record whole and
    /// `SwitchInClearSetData` never writes `status1`,
    /// `pokeemerald/src/battle_script_commands.c:4606`-`:4657`,
    /// `pokeemerald/src/battle_main.c:3152`-`:3262`). A stored `0x80` therefore
    /// re-enters at zero and an imported `0x580` at five; the stored word
    /// itself is never touched.
    pub fn clear_battle_scratch(&mut self) {
        self.clear_fainted_scratch();
        self.clear_traced_ability();
        self.reward_identity_cleared = false;
    }

    /// `Cmd_getexp` case 6: zeroes the fainted battler's battle-copy item and
    /// ability once the reward and move-learning sequence is done, award or
    /// not (`src/battle_script_commands.c:3519`-`:3526`). The party record's
    /// ability slot and held item stay as they were.
    pub(crate) const fn clear_reward_identity(&mut self) {
        self.reward_identity_cleared = true;
    }

    /// Reloads the battle-copy ability and item from the party record, as a
    /// battle entry does (`Cmd_switchindataupdate`,
    /// `src/battle_script_commands.c:4630`-`:4639`).
    pub(crate) fn reload_battle_identity(&mut self) {
        self.clear_traced_ability();
        self.reward_identity_cleared = false;
    }

    /// Drops a Trace copy so [`BattlePokemon::ability`] reads the native
    /// ability again: a copy lasts only until its holder leaves the field.
    pub(crate) const fn clear_traced_ability(&mut self) {
        self.traced_ability = None;
    }

    /// [`BattlePokemon::clear_battle_scratch`] for a battler that just fainted
    /// but is still on the field: `FaintClearSetData` clears stages and
    /// volatiles, not `gBattleMons[].ability` (`battle_main.c:3269`-`:3289`),
    /// so the corpse's contact abilities still read it. `Cmd_getexp` zeroes it
    /// later ([`BattlePokemon::clear_reward_identity`]), ahead of replacement
    /// scoring.
    pub(crate) fn clear_fainted_scratch(&mut self) {
        self.reset_temporary_types();
        self.stages = StatStages::default();
        self.volatiles = Volatiles::default();
        self.toxic_turns = self.stored_toxic_counter();
    }

    /// Restores the species typing: `FaintClearSetData` rewrites both type
    /// slots from the species table (`src/battle_main.c:3350`-`:3351`),
    /// `SwitchInClearSetData` does on entry (`:3414`-`:3420`) and
    /// `Cmd_switchindataupdate` on a switch-in
    /// (`src/battle_script_commands.c:4630`-`:4639`).
    pub(crate) const fn reset_temporary_types(&mut self) {
        self.temporary_types = None;
    }

    /// `AbilityBattleEffects`' Trace copy: this battler's ability becomes
    /// `copied` until it leaves the field (`src/battle_util.c:3053`-`:3058`).
    pub(crate) fn trace_ability(&mut self, copied: AbilityId) {
        self.traced_ability = Some(copied);
    }

    /// Applies earned experience one level threshold at a time, capping both
    /// level and total experience at [`MAX_LEVEL`]. Each crossed level
    /// recalculates stats, preserves damage taken, and teaches that level's
    /// complete learnset without filtering unsupported moves — a move this
    /// crate cannot execute yet is still learned, exactly like upstream. A full moveset pauses the
    /// award and returns a [`PendingMoveLearn`]; the caller must pass its
    /// decision to [`BattlePokemon::resolve_move_learn`] before applying more
    /// experience. A level-up that leaves the mon at 0 HP ends the award after
    /// that level's own learnset, dropping the remainder as `Cmd_getexp` does
    /// (`src/battle_script_commands.c:3431`, `:3499-3501`).
    /// [`BattlePokemon::evs`] is not changed here —
    /// [`BattlePokemon::gain_evs`] already folds a KO's award in before this
    /// runs; friendship is still not part of this battle model
    /// and does not change.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::MoveLearnPending`] without mutation when a move
    /// decision is already pending — a second walk would overwrite the open
    /// question and drop its unconsumed remainder.
    #[must_use = "a full moveset pauses the level-up walk for a player \
                  decision the mon now carries \
                  (`BattlePokemon::pending_move_learn`); ignoring the \
                  report means never asking the player"]
    pub fn apply_experience(
        &mut self,
        dex: &Dex,
        amount: u32,
    ) -> Result<Option<PendingMoveLearn>, BattleError> {
        Ok(self.apply_experience_reporting(dex, amount)?.pending)
    }

    /// Applies an award exactly like [`BattlePokemon::apply_experience`] and
    /// also reports the levels reached and the moves a free slot took without
    /// asking, in order, so the caller can announce each one before any prompt.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::MoveLearnPending`] without mutation when a move
    /// decision is already pending.
    #[must_use = "the report carries the open move prompt, the levels reached \
                  and the moves learned without asking"]
    pub fn apply_experience_reporting(
        &mut self,
        dex: &Dex,
        amount: u32,
    ) -> Result<ExperienceAward, BattleError> {
        if let Some(pending) = self.pending_move_learn {
            return Err(BattleError::MoveLearnPending(pending.move_id()));
        }
        let mut steps = Vec::new();
        self.pending_move_learn = self.advance_experience(dex, amount, &mut steps);
        Ok(ExperienceAward {
            pending: self.pending_move_learn,
            steps,
        })
    }

    /// Adopts a loaded experience total verbatim, without moving the level or
    /// any stat, and without capping it.
    ///
    /// A party record stores level, experience and the stat cache
    /// independently and load copies all three
    /// (`src/load_save.c:160-178`), so a total above the level-100 threshold
    /// survives a re-save unchanged. The cap upstream applies lives in
    /// `Cmd_getexp`, which [`BattlePokemon::apply_experience`] reproduces, and
    /// the next award reconciles the level through it.
    #[must_use]
    pub const fn with_saved_experience(mut self, total: u32) -> Self {
        self.experience = total;
        self
    }

    /// Raises experience and level without teaching crossed-level moves.
    ///
    /// Experience is clamped between the current value and the level-100
    /// threshold. The level can rise to match it but never decreases.
    ///
    /// Test support only (`test-support` feature): no production path calls
    /// it. Load adopts a saved total verbatim through
    /// [`BattlePokemon::with_saved_experience`], and an award levels the mon
    /// through [`BattlePokemon::apply_experience`]; tests use this to level a
    /// mon without a battle fixture.
    #[cfg(any(test, feature = "test-support"))]
    pub fn reconcile_saved_experience(&mut self, total: u32) {
        let max_experience =
            experience_for_level(self.base_stats.growth_rate, MAX_LEVEL).unwrap_or(u32::MAX);
        self.experience = self.experience.max(total.min(max_experience));
        self.raise_level_to_experience();
    }

    /// Raises the level to match the current experience total, replaces the
    /// stat cache from the current EVs, and moves HP by the max-HP delta,
    /// returning `Some((old_level, new_level))` when at least one threshold
    /// was crossed. Shared by the in-battle award
    /// ([`BattlePokemon::apply_experience`], which then teaches the crossed
    /// learnset moves) and the test-only `reconcile_saved_experience`, which
    /// must not.
    ///
    /// This is `CalculateMonStats` as `Cmd_getexp` runs it after the KO's EV
    /// award (`src/pokemon.c:2823-2895`,
    /// `src/battle_script_commands.c:3420,3465-3478`): the whole cache is
    /// [`compute_stats_with_evs`] at the *current* EVs, and
    /// [`hp_after_recalculation`] applies the HP rule against the cache's
    /// previous maximum. Deoxys's live Speed Forme view is then refreshed
    /// from the same EVs by [`BattlePokemon::apply_speed_forme_evs`]; the
    /// stored block stays Normal Forme.
    fn raise_level_to_experience(&mut self) -> Option<(u8, u8)> {
        let mut new_level = self.level;
        while new_level < MAX_LEVEL {
            let next_level = new_level + 1;
            let threshold =
                experience_for_level(self.base_stats.growth_rate, next_level).unwrap_or(u32::MAX);
            if self.experience < threshold {
                break;
            }
            new_level = next_level;
        }
        if new_level == self.level {
            return None;
        }

        let old_level = self.level;
        let old_max_hp = self.cached_stats.max_hp;
        self.level = new_level;
        self.cached_stats = compute_stats_with_evs(
            self.species,
            &self.base_stats,
            self.level,
            self.nature,
            self.ivs,
            self.evs,
        );
        self.stats = self.cached_stats;
        self.apply_speed_forme_evs();
        self.current_hp = hp_after_recalculation(
            self.species,
            self.current_hp,
            old_max_hp,
            self.cached_stats.max_hp,
        );
        Some((old_level, new_level))
    }

    /// Feeds Deoxys's current EVs into its five Speed Forme stats.
    ///
    /// Upstream `GetDeoxysStat` reads each stat's EV byte alongside its IV
    /// (`pokemon.c:2707-2711`), so the substitution is EV-aware, while
    /// every other species' live block is the stored cache. Max HP is
    /// untouched: `GetDeoxysStat` never reads it. Only the live view changes;
    /// [`BattlePokemon::cached_stats`] stays the stored Normal Forme block.
    ///
    /// Adopting EVs or a stat cache and levelling up call this.
    /// [`BattlePokemon::gain_evs`] does not, so EVs earned in a battle leave
    /// that battle's stats alone; each battle constructor calls it on the
    /// player's side to pick them up, where upstream's battle-start copy
    /// re-reads the party member through `GetMonData`
    /// (`CopyPlayerMonData`, `battle_controller_player.c:1641`-`:1645`).
    pub(crate) fn apply_speed_forme_evs(&mut self) {
        if self.species != SpeciesId::DEOXYS {
            return;
        }
        let ev_aware = compute_stats_with_evs(
            self.species,
            &effective_battle_base_stats(self.species, &self.base_stats),
            self.level,
            self.nature,
            self.ivs,
            self.evs,
        );
        self.stats = Stats {
            max_hp: self.stats.max_hp,
            ..ev_aware
        };
    }

    /// Attacking stat and stage for the move category.
    ///
    /// A Hustle holder's, then a statused Guts holder's, raw physical Attack
    /// is each raised 150% before the stage is applied, matching upstream's
    /// `CalculateBaseDamage` (`pokeemerald/src/pokemon.c:3205-3206, :3211-3212`);
    /// special Attack is returned raw: Thick Fat and Plus/Minus depend on the
    /// other battler, so callers apply them before the stage.
    ///
    /// Badge-free; damage reads [`BattlePokemon::damage_attacking_stat`].
    #[must_use]
    pub fn attacking_stat(&self, category: crate::damage::MoveCategory) -> (u32, StatStage) {
        self.attacking_stat_with(category, false, BadgeBoosts::NONE)
    }

    /// Defending stat and stage for the move category.
    ///
    /// A statused Marvel Scale holder's raw physical Defense is raised 150%
    /// before the stage is applied, matching upstream's
    /// `CalculateBaseDamage` (`pokeemerald/src/pokemon.c:3213-3214`); special
    /// Defense never changes.
    ///
    /// Badge-free; damage reads [`BattlePokemon::damage_defending_stat`].
    #[must_use]
    pub fn defending_stat(&self, category: crate::damage::MoveCategory) -> (u32, StatStage) {
        self.defending_stat_with(category, BadgeBoosts::NONE)
    }

    /// [`BattlePokemon::attacking_stat`] in `CalculateBaseDamage`'s order:
    /// Huge Power, then the badge, then Hustle and Guts
    /// (`pokeemerald/src/pokemon.c:3158`-`:3168`, `:3205`-`:3212`). Thick Fat
    /// and Plus/Minus read the other battler, so the caller applies them.
    #[must_use]
    pub fn damage_attacking_stat(&self, category: crate::damage::MoveCategory) -> (u32, StatStage) {
        self.attacking_stat_with(category, true, self.stat_badges)
    }

    /// [`BattlePokemon::defending_stat`] with the badge applied before Marvel
    /// Scale (`pokeemerald/src/pokemon.c:3163`-`:3168`, `:3213`-`:3214`).
    #[must_use]
    pub fn damage_defending_stat(&self, category: crate::damage::MoveCategory) -> (u32, StatStage) {
        self.defending_stat_with(category, self.stat_badges)
    }

    fn attacking_stat_with(
        &self,
        category: crate::damage::MoveCategory,
        huge_power: bool,
        badges: BadgeBoosts,
    ) -> (u32, StatStage) {
        match category {
            crate::damage::MoveCategory::Physical => {
                let raw_attack = if huge_power {
                    crate::ability::huge_power_attack(self.ability(), category, self.stats.attack)
                } else {
                    self.stats.attack
                };
                let raw_attack = badges.boost_attack(raw_attack);
                let raw_attack = crate::ability::hustle_attack(self.ability(), raw_attack);
                let raw_attack =
                    crate::ability::guts_attack(self.ability(), self.status1, raw_attack);
                (raw_attack, self.stages.attack)
            }
            crate::damage::MoveCategory::Special => (
                badges.boost_special(self.stats.sp_attack),
                self.stages.sp_attack,
            ),
        }
    }

    fn defending_stat_with(
        &self,
        category: crate::damage::MoveCategory,
        badges: BadgeBoosts,
    ) -> (u32, StatStage) {
        match category {
            crate::damage::MoveCategory::Physical => {
                let raw_defense = badges.boost_defense(self.stats.defense);
                let raw_defense =
                    crate::ability::marvel_scale_defense(self.ability(), self.status1, raw_defense);
                (raw_defense, self.stages.defense)
            }
            crate::damage::MoveCategory::Special => (
                badges.boost_special(self.stats.sp_defense),
                self.stages.sp_defense,
            ),
        }
    }

    /// The stat badges of the side this battler fights on: battle context that
    /// never changes [`BattlePokemon::stats`] or [`BattlePokemon::cached_stats`]
    /// (`pokeemerald/src/pokemon.c:3407`-`:3420`). [`crate::Battle`] clears it on
    /// enemies and shares the lead's with the reserves.
    #[must_use]
    pub const fn stat_badges(&self) -> BadgeBoosts {
        self.stat_badges
    }

    /// Sets [`BattlePokemon::stat_badges`]; call it on the lead before
    /// building a [`crate::Battle`] so the opening Speed comparison sees it.
    #[must_use]
    pub const fn with_stat_badges(mut self, badges: BadgeBoosts) -> Self {
        self.stat_badges = badges;
        self
    }

    pub(crate) const fn set_stat_badges(&mut self, badges: BadgeBoosts) {
        self.stat_badges = badges;
    }

    /// Speed after applying its stat stage.
    ///
    /// Weather, ability, and item modifiers are not applied here; paralysis'
    /// quarter modifier is [`BattlePokemon::speed_for_turn_order`]'s alone,
    /// since only turn ordering reads it (`battle_main.c:4650`-`:4651`).
    #[must_use]
    pub const fn effective_speed(&self) -> u32 {
        self.stages.speed.apply(self.stats.speed)
    }

    /// [`BattlePokemon::effective_speed`] with this battler's Speed badge
    /// ([`BattlePokemon::stat_badges`]) and then paralysis' quarter modifier
    /// applied after stage scaling, each truncating independently
    /// (`speedBattler /= 4`, `battle_main.c:4650`-`:4651`,
    /// `:4684`-`:4685`). Turn order is the only reader of this modifier —
    /// see [`BattlePokemon::effective_speed`]'s own doc.
    #[must_use]
    pub const fn speed_for_turn_order(&self) -> u32 {
        let speed = self.stat_badges.boost_speed(self.effective_speed());
        if self.status1.is_paralysed() {
            speed / PARALYSIS_SPEED_DIVISOR
        } else {
            speed
        }
    }

    /// Deducts one PP from a move slot.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::InvalidMoveSlot`] when `index` is empty, or
    /// [`BattleError::NoPpRemaining`] when the slot is exhausted.
    pub fn deduct_pp(&mut self, index: usize) -> Result<(), BattleError> {
        self.deduct_pp_by(index, 1)
    }

    /// Deducts `amount` PP from a move slot, saturating at zero rather than
    /// underflowing (`battle_script_commands.c:1234`-`:1237`).
    ///
    /// The caller computes `amount`, incrementing it when the move's target
    /// has Pressure (`battle_script_commands.c:1205`-`:1228`); this method
    /// only applies the reduction.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::InvalidMoveSlot`] when `index` is empty, or
    /// [`BattleError::NoPpRemaining`] when the slot is already exhausted.
    pub(crate) fn deduct_pp_by(&mut self, index: usize, amount: u8) -> Result<(), BattleError> {
        let slot = self
            .moves
            .get_mut(index)
            .ok_or(BattleError::InvalidMoveSlot(index))?;
        if slot.pp == 0 {
            return Err(BattleError::NoPpRemaining(index));
        }
        slot.pp = slot.pp.saturating_sub(amount);
        Ok(())
    }

    /// Restores maximum HP, each move's PP Up-adjusted maximum, and cures
    /// primary status.
    ///
    /// `HealPlayerParty` zeroes `MON_DATA_STATUS` in the same per-mon pass
    /// that restores HP and PP (`script_pokemon_util.c:30`-`:58`), so
    /// [`BattlePokemon::status1`] is cleared here too rather than left to
    /// survive the free heal a caller uses this for.
    ///
    /// # Errors
    ///
    /// Returns the lookup error for any known move missing from `dex`.
    pub fn heal(&mut self, dex: &Dex) -> Result<(), BattleError> {
        self.current_hp = self.stats.max_hp;
        for index in 0..self.moves.len() {
            let full = self.max_pp(dex, index)?;
            self.moves[index].pp = full;
        }
        self.set_status1(Status1::default());
        Ok(())
    }
}
