//! Conversion between battle-ready party members and Emerald save records.
//!
//! [`battle::BattlePokemon`] models the state used in battle, while
//! [`engine::save::Pokemon`] preserves Emerald's complete 100-byte party
//! record. Both encoders write the live species, experience, PP bonuses,
//! moves and PP, IVs, ability slot, level, and current HP. A new record uses
//! save-format defaults for everything else; [`merge_into_save_pokemon`]
//! overlays those fields onto the record that was loaded, retaining its
//! header, friendship, contest condition, egg flag, encounter
//! data, ribbons, and mail. EVs are the battler's: the merge writes
//! them back from [`battle::BattlePokemon::evs`].
//!
//! # Move PP
//!
//! A record's remaining-PP byte is adopted as stored, never normalised:
//! `GetMonData(MON_DATA_PP1 + slot)` returns `substruct1->pp[slot]` with no
//! clamp to the move's maximum (`pokeemerald/src/pokemon.c:3851-3855`), and
//! the battle controller copies it into the battler unchanged
//! (`pokeemerald/src/battle_controller_player.c:1622-1627`). So
//! [`from_save_pokemon`] hands each known slot's byte to
//! [`battle::BattlePokemon::with_saved_pp`], including a value above
//! [`battle::BattlePokemon::max_pp`] (for example after PP Ups were lost),
//! and the merge writes the battler's PP straight back: a save with no battle
//! or heal in between leaves the byte as it was. Spending counts down from
//! the stored value and a heal restores the maximum. This is the choice of
//! adopting the byte over refusing the record, as the decoder does for an
//! unsupported status word or an interior empty move slot: nothing in battle
//! assumes `pp <= max_pp`, so there is no unrepresentable state to refuse.
//!
//! An empty (`MOVE_NONE`) slot's PP byte never reaches the battler. The merge
//! leaves it in the record, and only a heal zeroes it
//! ([`restore_record_pp`]).
//!
//! # Held item
//!
//! [`from_save_pokemon`] reads the growth substructure's held item
//! (`MON_DATA_HELD_ITEM`, `pokeemerald/src/pokemon.c:3833`) onto the battler
//! through [`battle::BattlePokemon::with_held_item`], whatever its id.
//! `battle` models Oran Berry's end-turn heal and no other hold effect, so
//! [`battle::ensure_held_item_playable`] refuses a battle whose player-side
//! item has any other one; each flow's refusal is documented where it is made. The battler
//! owns the item afterwards: [`to_save_pokemon`] and
//! [`merge_into_save_pokemon`] both file [`battle::BattlePokemon::held_item`],
//! so a Berry consumed in battle leaves the save, as `Cmd_removeitem`'s
//! `ITEM_NONE` does upstream (`pokeemerald/src/battle_script_commands.c:5901`
//! -`:5909`, `src/load_save.c:196`-`:206`), and any other change to the held
//! item reaches the save the same way.
//!
//! [`take_held_item`] is the one such change the port makes outside battle:
//! `CursorCb_TakeItem`'s `TryTakeMonItem` (`pokeemerald/src/party_menu.c:1813-1825`,
//! `:3273-3298`). It moves the item into the bag with `AddBagItem` and clears
//! the battler's item, so a lead [`flow::lead_screen`](crate::flow) refuses
//! for holding an item with a battle effect can be made to battle. A full bag
//! refuses the take and the lead keeps the item; the start menu's TAKE entry
//! shows each outcome's message in the field message box. Giving an item to a
//! Pokemon (`GiveItemToMon`, `:1785-1811`) and the party menu's presentation
//! are not modelled.
//!
//! Deliberately not modelled by `battle`, and so retained from the backing
//! record by [`merge_into_save_pokemon`]: friendship, pokérus,
//! met data, poké ball, OT gender, ribbons, markings, nickname, OT name,
//! language, mail, the egg bit, and contest condition (`PokemonSubstruct2`'s
//! trailing six bytes). The OT name is retained from the record too, but
//! `battle` does carry a copy: [`from_save_pokemon`] reads it into
//! [`battle::BattlePokemon::original_trainer_name`] only for the obedience
//! gate's `IsOtherTrainer` comparison. It is never re-encoded from the
//! battler (an all-zero name reads back as unrecorded). The ribbon word's top
//! bit, `modernFatefulEncounter`, is also read into the battler
//! ([`battle::BattlePokemon::is_modern_fateful_encounter`]) for the obedience
//! gate's Mew and Deoxys check; [`merge_into_save_pokemon`] keeps it with the
//! rest of the word, and [`to_save_pokemon`] writes it from the battler. [`to_save_pokemon`], which has no record to retain
//! them from, writes upstream's own `CreateMon` default for whichever of
//! those it can derive from its own two arguments: nickname
//! (the species' display name), language (`GAME_LANGUAGE`), met level
//! ([`battle::BattlePokemon::created_at_level`], not the live level -- a
//! mon that levels up before its first save still files the level it was
//! created at, matching `CreateBoxMon`'s one-time stamp), met game
//! (`VERSION_EMERALD`), and poké ball (`ITEM_POKE_BALL`) -- friendship is
//! derived from the species' base
//! friendship the same way, matching `CreateBoxMon`. OT name, met location,
//! and OT gender instead come from the current save's player identity and
//! map upstream, which `to_save_pokemon` has no way to see; those three stay
//! zero, same as every other field `battle` does not model, until a caller
//! that holds that state is threaded through -- [`starter`]'s level-five grant
//! is the first such caller and stamps all three.
//!
//! Primary status is the battler's, in both directions
//! (`pokeemerald/src/battle_controller_player.c:1636-1640,1983-1987`): both
//! encoders write [`battle::BattlePokemon::status1`] into the record's status
//! word, so an inflicted or cured condition reaches the save, and
//! [`from_save_pokemon`] reads it back. Only healthy, ordinary poison,
//! burn, freeze, paralysis, bad poison with any of its sixteen counters
//! (`0x80 | counter << 8`), and sleep (`1..=7` turns left) are modelled
//! (`pokeemerald/include/constants/battle.h:114-125`); a record whose word is
//! anything else -- a counter without the toxic flag, several conditions, or
//! stray bits -- fails to decode with [`PartyError::UnsupportedStatus`] rather
//! than reading as healthy and losing the condition on the next save.
//! A bad-poison counter is the party's stored one: the battle's own advancing
//! count is discarded with the battle copy, as upstream's residual never
//! writes it back (`pokeemerald/src/battle_util.c:1536-1549`).
//!
//! Effort values are the one battle-authoritative field with its own
//! adoption/gain contract -- see [`battle::pokemon::evs`] for that. Both
//! encoders write the live value into `PokemonSubstruct2`'s first six bytes
//! ([`evs_from_substruct2`], [`evs_to_substruct2`]) unconditionally, whether
//! or not the session's KOs also crossed a level.
//!
//! The saved stat block is a cache, and the battler owns it
//! ([`battle::BattlePokemon::cached_stats`]). Emerald's save/load path copies
//! it without recalculating it (`pokeemerald/src/load_save.c:160-178`), so
//! decode adopts the record's level, current HP, experience and six stats
//! verbatim ([`battle::BattlePokemon::with_cached_stats`]) and both encoders
//! write the battler's block and HP straight back. Only a level-up replaces
//! the block, from the EVs it then holds (`CalculateMonStats`,
//! `pokeemerald/src/pokemon.c:2823-2895`, run by `Cmd_getexp` after the KO's
//! EV award, `pokeemerald/src/battle_script_commands.c:3420-3478`), so no
//! session offset between the saved and the live numbers remains. A block that
//! lags the EVs (a record saved before a later KO's gain) stays lagging until
//! the next level-up, exactly as upstream's does.

use std::ops::Range;

use battle::{BattlePokemon, Dex, Ivs, MAX_MON_MOVES};
use engine::save::{
    BoxPokemon, Pokemon, PokemonSubstructures, BOX_NICKNAME_LEN, MAIL_NONE, SUBSTRUCTURE_LEN,
};

const SPECIES_NONE: u16 = 0;

const GROWTH_SPECIES: Range<usize> = 0..2;
const GROWTH_HELD_ITEM: Range<usize> = 2..4;
const GROWTH_EXPERIENCE: Range<usize> = 4..8;
const GROWTH_PP_BONUSES: usize = 8;
const GROWTH_FRIENDSHIP: usize = 9;

const STAT_VALUE_COUNT: usize = 6;

const MISC_IV_WORD: Range<usize> = 4..8;
const IV_FIELD_WIDTH: usize = 5;
const IV_FIELD_MASK: u32 = 0x1F;
const IS_EGG_BIT: u32 = 1 << 30;
/// `PokemonSubstruct3`'s ribbon word (`pokeemerald/include/pokemon.h:150-175`),
/// whose top bit is `modernFatefulEncounter`.
const MISC_RIBBON_WORD: Range<usize> = 8..12;
const MODERN_FATEFUL_ENCOUNTER_BIT: u32 = 1 << 31;

/// `PokemonSubstruct3`'s origins word (`pokeemerald/include/pokemon.h:131-149`):
/// met level in bits 0-6, met game in bits 7-10, poké ball in bits 11-14, OT
/// gender in bit 15.
const MISC_MET_DATA: Range<usize> = 2..4;
const MET_LEVEL_MASK: u16 = 0x7F;
const MET_GAME_SHIFT: u16 = 7;
const POKE_BALL_SHIFT: u16 = 11;
const OT_GENDER_SHIFT: u16 = 15;
/// `PokemonSubstruct3::metLocation`, the misc substructure's second byte.
const MISC_MET_LOCATION: usize = 1;

/// `VERSION_EMERALD` (`pokeemerald/include/constants/global.h:8-16`) --
/// `gGameVersion`'s fixed value for this build, not player state, so
/// [`to_save_pokemon`] can write it unconditionally.
const VERSION_EMERALD: u16 = 3;
/// `ITEM_POKE_BALL` (`pokeemerald/include/constants/items.h:10`) --
/// `CreateBoxMon`'s own unconditional default ball.
const ITEM_POKE_BALL: u16 = 4;
/// `GAME_LANGUAGE` (`pokeemerald/include/constants/global.h:21-30`,
/// `LANGUAGE_ENGLISH`) -- `gGameLanguage`'s fixed value for this build, not
/// player state.
const LANGUAGE_ENGLISH: u8 = 2;
const ABILITY_SLOT_SHIFT: usize = 31;

const MOVE_ID_WIDTH: usize = size_of::<u16>();
const ATTACK_PP_OFFSET: usize = MAX_MON_MOVES * MOVE_ID_WIDTH;

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the party and summary screens' hosts construct the party"
    )
)]
pub(crate) mod records;
pub(crate) mod sound;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "no production caller until the starter chooser (#1663)"
    )
)]
mod starter;
#[cfg(test)]
pub(crate) mod test_records;

/// `AdjustFriendship`'s walking event on a saved record, and the
/// valid-species test shared with the field-poison drain.
mod friendship;
pub(crate) use friendship::{adjust_friendship_walking, has_valid_species};

/// The start menu's TAKE entry for a mail holder: `CursorCb_TakeMail`'s transfers.
mod mail;
pub(crate) use mail::{
    holds_valid_mail, take_mail_from_mon, take_mail_from_mon_and_save, TakeMailError,
};

/// The start menu's TAKE entry: `TryTakeMonItem`'s effect on the lead and the bag.
mod take_item;
pub(crate) use take_item::{take_held_item, TakeHeldItem};

/// Why a saved party member could not be converted into a battler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PartyError {
    /// The encrypted substructures failed checksum validation.
    Substructures(engine::save::PokemonError),
    /// The decoded species, level, or moveset was not battle-ready.
    Battler(battle::BattleError),
    /// The record is an egg or Bad Egg -- never a battler, upstream's own
    /// `SetBattlePartyIds` egg exclusion (`pokeemerald/src/battle_controllers.c:601-602`).
    Egg,
    /// A known move follows an empty (`MOVE_NONE`) slot. Upstream keeps such
    /// a gap as a real, unselectable slot (`MOVE_LIMITATION_ZEROMOVE`,
    /// `pokeemerald/src/battle_util.c:1098`; the move menu skips it,
    /// `pokeemerald/src/battle_controller_player.c:1468`), but the battle
    /// model only holds a contiguous moveset, so decoding it would drop the
    /// later moves and PP on the next save.
    InteriorEmptyMove,
    /// The saved primary-status word is not one the battle model carries --
    /// bad poison (with or without its counter), several
    /// conditions at once, or bits outside `STATUS1_ANY`. Decoding it as
    /// healthy would let the next save erase the condition, so the record
    /// stays undecoded and its bytes untouched.
    UnsupportedStatus(u32),
}

impl std::fmt::Display for PartyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Substructures(err) => write!(f, "saved party member: {err}"),
            Self::Battler(err) => write!(f, "saved party member: {err}"),
            Self::Egg => write!(f, "saved party member: is an egg"),
            Self::InteriorEmptyMove => {
                write!(
                    f,
                    "saved party member: a known move follows an empty move slot"
                )
            }
            Self::UnsupportedStatus(word) => {
                write!(
                    f,
                    "saved party member: primary status word {word:#x} is not modelled"
                )
            }
        }
    }
}

impl std::error::Error for PartyError {}

impl From<engine::save::PokemonError> for PartyError {
    fn from(err: engine::save::PokemonError) -> Self {
        Self::Substructures(err)
    }
}

impl From<battle::BattleError> for PartyError {
    fn from(err: battle::BattleError) -> Self {
        Self::Battler(err)
    }
}

/// `STATUS1_SLEEP`, `STATUS1_POISON`, `STATUS1_BURN`, `STATUS1_FREEZE`,
/// `STATUS1_PARALYSIS` --
/// the primary status word's encodings for the conditions `battle::Status1`
/// carries (`pokeemerald/include/constants/battle.h:114-121`). The sleep bits are a
/// three-bit remaining-turn count, not a flag.
const STATUS1_SLEEP_MASK: u32 = 7;
const STATUS1_POISON: u32 = 1 << 3;
const STATUS1_BURN: u32 = 1 << 4;
const STATUS1_FREEZE: u32 = 1 << 5;
const STATUS1_PARALYSIS: u32 = 1 << 6;
/// `STATUS1_TOXIC_POISON` and `STATUS1_TOXIC_COUNTER`, whose four bits
/// `STATUS1_TOXIC_TURN(n)` shifts left by eight
/// (`pokeemerald/include/constants/battle.h:117`, `:123`-`:125`). The counter is
/// only meaningful beside the toxic flag.
const STATUS1_TOXIC_POISON: u32 = 1 << 7;
const STATUS1_TOXIC_COUNTER_SHIFT: u32 = 8;
const STATUS1_TOXIC_COUNTER_MASK: u32 = 0xF << STATUS1_TOXIC_COUNTER_SHIFT;

/// Decodes the save record's primary status word (`MON_DATA_STATUS`, copied
/// into the battler by `CopyPlayerMonData`,
/// `pokeemerald/src/battle_controller_player.c:1636-1640`) into the battle
/// model's [`battle::Status1`].
///
/// Exactly one modelled condition decodes. Bad poison decodes with its
/// counter, all sixteen values of it; a counter without the toxic flag, any
/// combination, and anything above the counter's four bits
/// (`battle.h:125`) fail closed rather than being masked into a neighbour.
fn status1_from_word(word: u32) -> Result<battle::Status1, PartyError> {
    match word {
        _ if word & STATUS1_TOXIC_POISON != 0
            && word & !(STATUS1_TOXIC_POISON | STATUS1_TOXIC_COUNTER_MASK) == 0 =>
        {
            Ok(battle::Status1::BadPoisoned {
                // Four bits, so at most fifteen.
                counter: u8::try_from(
                    (word & STATUS1_TOXIC_COUNTER_MASK) >> STATUS1_TOXIC_COUNTER_SHIFT,
                )
                .unwrap_or(u8::MAX),
            })
        }
        0 => Ok(battle::Status1::Healthy),
        1..=STATUS1_SLEEP_MASK => Ok(battle::Status1::Asleep {
            // At most seven: the mask above bounds it.
            turns: u8::try_from(word).unwrap_or(u8::MAX),
        }),
        STATUS1_POISON => Ok(battle::Status1::Poisoned),
        STATUS1_BURN => Ok(battle::Status1::Burned),
        STATUS1_FREEZE => Ok(battle::Status1::Frozen),
        STATUS1_PARALYSIS => Ok(battle::Status1::Paralysed),
        unsupported => Err(PartyError::UnsupportedStatus(unsupported)),
    }
}

/// Encodes the battler's primary status as the save record's status word
/// (`SetPlayerMonData`'s `MON_DATA_STATUS` write-back,
/// `pokeemerald/src/battle_controller_player.c:1983-1987`).
///
/// A healthy battler files `STATUS1_NONE`, which is how a cure reaches the
/// save.
///
/// # Panics
///
/// Panics if a sleep count exceeds the three bits the word holds, or a toxic
/// counter the four bits above bit 8; a modelled infliction draws two to five
/// turns and a decoded counter is at most fifteen, so a larger one is a broken
/// invariant that would otherwise corrupt the neighbouring status bits.
fn status1_to_word(status1: battle::Status1) -> u32 {
    match status1.normalised() {
        battle::Status1::Healthy | battle::Status1::Asleep { turns: 0 } => 0,
        battle::Status1::Paralysed => STATUS1_PARALYSIS,
        battle::Status1::Poisoned => STATUS1_POISON,
        battle::Status1::Burned => STATUS1_BURN,
        battle::Status1::Frozen => STATUS1_FREEZE,
        battle::Status1::BadPoisoned { counter } => {
            assert!(
                counter <= battle::status1::TOXIC_COUNTER_MAX,
                "a toxic counter of {counter} does not fit STATUS1_TOXIC_COUNTER's four bits"
            );
            STATUS1_TOXIC_POISON | u32::from(counter) << STATUS1_TOXIC_COUNTER_SHIFT
        }
        battle::Status1::Asleep { turns } => {
            let word = u32::from(turns);
            assert!(
                word <= STATUS1_SLEEP_MASK,
                "a sleep count of {turns} does not fit STATUS1_SLEEP's three bits"
            );
            word
        }
    }
}

/// Packs the six five-bit IVs, leaving the egg and ability flags clear.
fn pack_ivs(ivs: Ivs) -> u32 {
    ivs.as_array()
        .iter()
        .enumerate()
        .fold(0u32, |word, (index, value)| {
            word | (u32::from(*value) & IV_FIELD_MASK) << (index * IV_FIELD_WIDTH)
        })
}

fn unpack_ivs(word: u32) -> Ivs {
    let [hp, attack, defense, speed, sp_attack, sp_defense]: [u8; STAT_VALUE_COUNT] =
        std::array::from_fn(|index| {
            u8::try_from((word >> (index * IV_FIELD_WIDTH)) & IV_FIELD_MASK).unwrap_or(0)
        });
    Ivs {
        hp,
        attack,
        defense,
        speed,
        sp_attack,
        sp_defense,
    }
}

/// `PokemonSubstruct2`'s first six bytes, one whole byte per EV, in the same
/// HP/Attack/Defense/Speed/SpAttack/SpDefense order [`pack_ivs`]/
/// [`unpack_ivs`] use, unlike the IVs' packed five-bit fields. Used by
/// [`from_save_pokemon`] to seed [`battle::BattlePokemon::with_evs`].
/// [`evs_to_substruct2`] is the inverse.
fn evs_from_substruct2(evs_and_condition: &[u8; SUBSTRUCTURE_LEN]) -> battle::Evs {
    let [hp, attack, defense, speed, sp_attack, sp_defense, ..] = *evs_and_condition;
    battle::Evs {
        hp,
        attack,
        defense,
        speed,
        sp_attack,
        sp_defense,
    }
}

/// [`evs_from_substruct2`]'s inverse: packs a [`battle::Evs`]
/// back into `PokemonSubstruct2`'s first six bytes, in the same order. Used
/// by both encoders to file the battler's own (possibly KO-incremented) EVs
/// -- [`to_save_pokemon`] for a mon with no backing record,
/// [`merge_into_save_pokemon`] for one there is.
fn evs_to_substruct2(evs: battle::Evs) -> [u8; 6] {
    evs.as_array()
}

/// Creates a complete save record from a battler and save-format defaults.
pub(crate) fn to_save_pokemon(dex: &Dex, mon: &BattlePokemon) -> Pokemon {
    let mut growth = [0u8; SUBSTRUCTURE_LEN];
    growth[GROWTH_SPECIES].copy_from_slice(&mon.species().0.to_le_bytes());
    growth[GROWTH_HELD_ITEM].copy_from_slice(&mon.held_item().0.to_le_bytes());
    growth[GROWTH_EXPERIENCE].copy_from_slice(&mon.experience().to_le_bytes());
    growth[GROWTH_PP_BONUSES] = mon.pp_bonuses().bits();
    growth[GROWTH_FRIENDSHIP] = dex
        .species(mon.species())
        .map_or(0, |species| species.base_friendship);

    let mut misc = [0u8; SUBSTRUCTURE_LEN];
    let iv_word = pack_ivs(mon.ivs()) | (u32::from(mon.ability_slot()) << ABILITY_SLOT_SHIFT);
    misc[MISC_IV_WORD].copy_from_slice(&iv_word.to_le_bytes());
    // The ribbons stay clear; the bit that shares their word is the battler's
    // own (`from_save_pokemon` reads it back).
    if mon.is_modern_fateful_encounter() {
        misc[MISC_RIBBON_WORD].copy_from_slice(&MODERN_FATEFUL_ENCOUNTER_BIT.to_le_bytes());
    }
    // Met level is the level the record was first built at, not the live
    // level: `CreateBoxMon` stamps it once and later saves copy it unchanged
    // (`pokeemerald/src/pokemon.c:2259`). Met location and OT gender stay
    // clear; see the module docs.
    let origins = (u16::from(mon.created_at_level()) & MET_LEVEL_MASK)
        | (VERSION_EMERALD << MET_GAME_SHIFT)
        | (ITEM_POKE_BALL << POKE_BALL_SHIFT);
    misc[MISC_MET_DATA].copy_from_slice(&origins.to_le_bytes());

    // `PokemonSubstruct2` -- the mon's own EVs (`0` for a mon
    // nothing has ever called `with_evs`/`gain_evs` on, matching `CreateMon`'s
    // own default) in the first six bytes, contest condition zero in the
    // trailing six (module docs).
    let mut evs_and_condition = [0u8; SUBSTRUCTURE_LEN];
    evs_and_condition[0..6].copy_from_slice(&evs_to_substruct2(mon.evs()));

    let mut box_data = BoxPokemon::new(mon.personality(), mon.original_trainer_id());
    box_data.set_substructures(&PokemonSubstructures {
        growth,
        attacks: encode_attacks(mon),
        evs_and_condition,
        misc,
    });
    // Unencrypted header bytes `set_substructures` never touches --
    // `CreateBoxMon` stamps both unconditionally
    // (`pokeemerald/src/pokemon.c:2251-2252`). OT name stays clear: it needs
    // the current save's player identity, which this function does not have
    // (module docs).
    box_data.set_nickname(create_mon_nickname(mon.species()));
    box_data.set_language(LANGUAGE_ENGLISH);
    // `SetBoxMonData(MON_DATA_SPECIES)` raises `hasSpecies` for a nonzero
    // species (`pokeemerald/src/pokemon.c:4220-4227`).
    box_data.set_has_species(mon.species().0 != SPECIES_NONE);

    let mut record = Pokemon {
        box_data,
        mail: MAIL_NONE,
        status: status1_to_word(mon.status1()),
        ..Pokemon::default()
    };
    // The battler's own cache and HP, as `SavePlayerParty` would copy them
    // (`pokeemerald/src/load_save.c:160-168`): never recomputed here. For
    // Deoxys the cache is the stored Normal Forme block, not the live Speed
    // Forme view `CalculateMonStats` never writes.
    overlay_battle_stats(&mut record, mon);
    record
}

/// [`to_save_pokemon`]'s nickname: `species`'s display name, game-text
/// encoded and copied into the fixed-width header field exactly as
/// `SetBoxMonData(MON_DATA_NICKNAME, speciesName)` does
/// (`pokeemerald/src/pokemon.c:2249-2250`, `GetSpeciesName`). A species id or
/// name this port cannot resolve or encode falls back to an all-clear
/// nickname -- the record's own already-zeroed bytes -- rather than panic.
fn create_mon_nickname(species: assets::SpeciesId) -> [u8; BOX_NICKNAME_LEN] {
    let mut nickname = [0u8; BOX_NICKNAME_LEN];
    if let Ok(name) = assets::SpeciesNames::new().name(species) {
        if let Ok(encoded) = engine::text::encode_str(name) {
            let copy_len = encoded.len().min(nickname.len());
            nickname[..copy_len].copy_from_slice(&encoded[..copy_len]);
        }
    }
    nickname
}

fn encode_attacks(mon: &BattlePokemon) -> [u8; SUBSTRUCTURE_LEN] {
    let mut attacks = [0u8; SUBSTRUCTURE_LEN];
    let (move_ids, remaining_pp) = attacks.split_at_mut(ATTACK_PP_OFFSET);
    for ((move_id, pp), slot) in move_ids
        .chunks_exact_mut(MOVE_ID_WIDTH)
        .zip(remaining_pp)
        .zip(mon.moves())
    {
        move_id.copy_from_slice(&slot.move_id.0.to_le_bytes());
        *pp = slot.pp;
    }
    attacks
}

/// [`encode_attacks`] over a loaded record's attacks: a slot empty both there
/// and on `mon` keeps the saved PP byte, which no battler carries.
fn merge_attacks(mon: &BattlePokemon, saved: &[u8; SUBSTRUCTURE_LEN]) -> [u8; SUBSTRUCTURE_LEN] {
    let mut attacks = encode_attacks(mon);
    for slot in mon.moves().len()..MAX_MON_MOVES {
        if saved_move_id(saved, slot) == battle::MOVE_NONE {
            attacks[ATTACK_PP_OFFSET + slot] = saved[ATTACK_PP_OFFSET + slot];
        }
    }
    attacks
}

fn saved_move_id(attacks: &[u8; SUBSTRUCTURE_LEN], slot: usize) -> assets::MoveId {
    let start = slot * MOVE_ID_WIDTH;
    assets::MoveId(read_u16(attacks, start..start + MOVE_ID_WIDTH))
}

/// `HealPlayerParty`'s PP restore on a saved record: every slot gets
/// `CalculatePPWithBonus` of the move it names, so zero for `MOVE_NONE`
/// (`pokeemerald/src/script_pokemon_util.c:46-50`). It builds no battler, so
/// it also reaches a member [`from_save_pokemon`] refuses.
///
/// # Errors
///
/// Returns [`PartyError::Substructures`] for a record failing its checksum,
/// which is left untouched: `SetBoxMonData` skips the requested field then,
/// but also raises the Bad Egg bits, which this does not
/// (`pokeemerald/src/pokemon.c:4167-4173`). Returns [`PartyError::Battler`]
/// for a move `dex` lacks, whose slot keeps its PP while the others are
/// restored.
pub(crate) fn restore_record_pp(dex: &Dex, record: &mut Pokemon) -> Result<(), PartyError> {
    let mut substructures = record.box_data.substructures()?;
    let bonuses = battle::PpBonuses::from_bits(substructures.growth[GROWTH_PP_BONUSES]);
    let mut restored = Ok(());
    for slot in 0..MAX_MON_MOVES {
        match dex.move_data(saved_move_id(&substructures.attacks, slot)) {
            Ok(data) => {
                substructures.attacks[ATTACK_PP_OFFSET + slot] =
                    battle::calculate_pp_with_bonus(data.pp, bonuses, slot);
            }
            Err(error) => restored = Err(error.into()),
        }
    }
    record.box_data.set_substructures(&substructures);
    restored
}

/// The party record's unencrypted tail -- level, current HP, and the six-stat
/// block -- from the battler's own authoritative cache
/// ([`BattlePokemon::cached_stats`]) and live HP, both written as they stand.
fn overlay_battle_stats(record: &mut Pokemon, mon: &BattlePokemon) {
    let stats = mon.cached_stats();
    record.level = mon.level();
    record.hp = clamp_u16(mon.current_hp());
    record.max_hp = clamp_u16(stats.max_hp);
    record.attack = clamp_u16(stats.attack);
    record.defense = clamp_u16(stats.defense);
    record.speed = clamp_u16(stats.speed);
    record.special_attack = clamp_u16(stats.sp_attack);
    record.special_defense = clamp_u16(stats.sp_defense);
}

/// Overlays a battler onto the save record from which it was loaded.
///
/// Writes only the fields the battler owns; every retained field stays as
/// the save wrote it, except EVs, which the merge writes back from
/// [`battle::BattlePokemon::evs`], and the held item, which it writes back
/// from [`battle::BattlePokemon::held_item`] so a Berry consumed in battle and
/// a [`take_held_item`] both persist.
///
/// The attacks substructure takes the battler's moves and PP. A slot it holds
/// no move for is written empty, keeping the saved PP byte if the slot was
/// already empty.
///
/// The battler's cache, level and HP are filed as they stand
/// ([`overlay_battle_stats`]); nothing is recomputed or translated. A record
/// that cannot safely retain bytes falls back to [`to_save_pokemon`]
/// ([`backing_substructures`]).
pub(crate) fn merge_into_save_pokemon(dex: &Dex, mon: &BattlePokemon, base: &Pokemon) -> Pokemon {
    let mut substructures = match backing_substructures(mon, base) {
        Ok(substructures) => substructures,
        Err(reason) => {
            eprintln!(
                "save: party slot 0 {reason} -- writing a record built from the battler \
                 alone: nickname, language, met level/game/ball, and friendship take \
                 CreateMon's own default, but OT name, met location, and OT gender stay \
                 clear -- this path has no save identity or map to draw them from"
            );
            return to_save_pokemon(dex, mon);
        }
    };

    substructures.growth[GROWTH_SPECIES].copy_from_slice(&mon.species().0.to_le_bytes());
    substructures.growth[GROWTH_HELD_ITEM].copy_from_slice(&mon.held_item().0.to_le_bytes());
    substructures.growth[GROWTH_EXPERIENCE].copy_from_slice(&mon.experience().to_le_bytes());
    substructures.growth[GROWTH_PP_BONUSES] = mon.pp_bonuses().bits();
    substructures.attacks = merge_attacks(mon, &substructures.attacks);

    let retained_egg_flag = read_u32(&substructures.misc, MISC_IV_WORD) & IS_EGG_BIT;
    let merged_iv_word = pack_ivs(mon.ivs())
        | retained_egg_flag
        | (u32::from(mon.ability_slot()) << ABILITY_SLOT_SHIFT);
    substructures.misc[MISC_IV_WORD].copy_from_slice(&merged_iv_word.to_le_bytes());

    // `PokemonSubstruct2`'s first six bytes -- the battler's own live EVs,
    // written unconditionally, independent of the stat cache filed below.
    // Contest condition, the substructure's other half, has no home in
    // `battle::BattlePokemon` and stays exactly as `base` held it.
    substructures.evs_and_condition[0..6].copy_from_slice(&evs_to_substruct2(mon.evs()));

    let mut merged = *base;
    merged.status = status1_to_word(mon.status1());
    merged.box_data.set_substructures(&substructures);
    // Re-derives `hasSpecies` alongside the growth species this branch
    // re-files every save (`pokeemerald/src/pokemon.c:4220-4227`).
    merged
        .box_data
        .set_has_species(mon.species().0 != SPECIES_NONE);

    overlay_battle_stats(&mut merged, mon);
    merged
}

fn backing_substructures(
    mon: &BattlePokemon,
    base: &Pokemon,
) -> Result<PokemonSubstructures, NotTheBattlersRecord> {
    if base.box_data.personality() != mon.personality()
        || base.box_data.ot_id() != mon.original_trainer_id()
    {
        return Err(NotTheBattlersRecord::DifferentPokemon);
    }
    let substructures = base
        .box_data
        .substructures()
        .map_err(|_| NotTheBattlersRecord::ChecksumFailed)?;
    if read_u16(&substructures.growth, GROWTH_SPECIES) == SPECIES_NONE {
        return Err(NotTheBattlersRecord::Empty);
    }
    Ok(substructures)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotTheBattlersRecord {
    DifferentPokemon,
    ChecksumFailed,
    Empty,
}

impl core::fmt::Display for NotTheBattlersRecord {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::DifferentPokemon => "holds a different Pokémon (personality or OT id)",
            Self::ChecksumFailed => "failed its own checksum",
            Self::Empty => "is empty",
        })
    }
}

/// `BoxPokemon::otName`'s seven saved bytes (`pokemon.h:207`).
fn saved_ot_name(boxed: &BoxPokemon) -> Option<[u8; 7]> {
    let bytes = boxed.to_bytes();
    let mut name = [0u8; 7];
    name.copy_from_slice(&bytes[BOX_OT_NAME_OFFSET..BOX_OT_NAME_OFFSET + 7]);
    // `to_save_pokemon` leaves the name zeroed: unrecorded, not a name.
    (name != [0u8; 7]).then_some(name)
}

/// Converts a validated save record into a battle-ready party member --
/// `LoadPlayerParty`'s per-mon half (`src/load_save.c:170-178`).
///
/// The record's level, current HP and six-stat block are adopted verbatim
/// through [`battle::BattlePokemon::with_cached_stats`] -- upstream copies a
/// party record into battle without recalculating it -- as is its
/// accumulated experience ([`battle::BattlePokemon::with_saved_experience`]),
/// so a record whose level byte and experience disagree stays as saved until
/// the next award reconciles them. The record's own EVs
/// ([`evs_from_substruct2`]) are adopted last, through
/// [`battle::BattlePokemon::with_evs`], which touches only Deoxys's live
/// Speed Forme stats (`GetDeoxysStat`); the stored block stays as loaded.
/// Each known move slot's PP is then adopted exactly as stored through
/// [`battle::BattlePokemon::with_saved_pp`], even above the move's maximum.
///
/// # Errors
///
/// Returns [`PartyError`] when the secure checksum or battler fields are
/// invalid, or a known move follows an empty move slot.
pub(crate) fn from_save_pokemon(dex: &Dex, saved: &Pokemon) -> Result<BattlePokemon, PartyError> {
    let substructures = saved.box_data.substructures()?;
    let status1 = status1_from_word(saved.status)?;
    let species = assets::SpeciesId(read_u16(&substructures.growth, GROWTH_SPECIES));
    let iv_word = read_u32(&substructures.misc, MISC_IV_WORD);
    let ability_slot = u8::from(iv_word >> ABILITY_SLOT_SHIFT != 0);

    let (move_ids, remaining_pp) = substructures.attacks.split_at(ATTACK_PP_OFFSET);
    let slot_moves: Vec<assets::MoveId> = move_ids
        .chunks_exact(MOVE_ID_WIDTH)
        .map(|bytes| assets::MoveId(u16::from_le_bytes([bytes[0], bytes[1]])))
        .collect();
    let known_moves = slot_moves
        .iter()
        .take_while(|move_id| **move_id != battle::MOVE_NONE)
        .count();
    if slot_moves[known_moves..]
        .iter()
        .any(|move_id| *move_id != battle::MOVE_NONE)
    {
        return Err(PartyError::InteriorEmptyMove);
    }
    let move_ids = slot_moves[..known_moves].to_vec();

    // `with_pp_bonuses` sets each slot's maximum from these PP Up counts; the
    // stored PP byte is then adopted unchanged by `with_saved_pp` below. Every
    // byte is legal (two-bit fields cannot overflow), so there is nothing to
    // screen -- `battle::PpBonuses`' own docs.
    let pp_bonuses = battle::PpBonuses::from_bits(substructures.growth[GROWTH_PP_BONUSES]);

    // `PokemonSubstruct2`'s first six bytes -- this record's own EVs, adopted
    // through `with_evs` below, after the cache they must not recompute.
    let evs = evs_from_substruct2(&substructures.evs_and_condition);

    // Carried as stored, even an id outside the item table: the battle crate
    // decides whether a battle can play it (`ensure_held_item_playable`), so a
    // loaded party never drops an item here.
    let held_item = assets::items::ItemId(read_u16(&substructures.growth, GROWTH_HELD_ITEM));

    let saved_stats = battle::Stats {
        max_hp: u32::from(saved.max_hp),
        attack: u32::from(saved.attack),
        defense: u32::from(saved.defense),
        speed: u32::from(saved.speed),
        sp_attack: u32::from(saved.special_attack),
        sp_defense: u32::from(saved.special_defense),
    };

    let mut mon = BattlePokemon::new(
        dex,
        species,
        saved.level,
        unpack_ivs(iv_word),
        saved.box_data.personality(),
        move_ids,
    )?
    .with_original_trainer_id(saved.box_data.ot_id())
    .with_ability_slot(ability_slot)
    .with_modern_fateful_encounter(
        read_u32(&substructures.misc, MISC_RIBBON_WORD) & MODERN_FATEFUL_ENCOUNTER_BIT != 0,
    )
    .with_pp_bonuses(dex, pp_bonuses)?
    .with_cached_stats(saved_stats, u32::from(saved.hp))
    .with_evs(evs)
    .with_held_item(held_item)
    .with_saved_experience(read_u32(&substructures.growth, GROWTH_EXPERIENCE));

    if let Some(name) = saved_ot_name(&saved.box_data) {
        mon = mon.with_original_trainer_name(name);
    }

    // The saved primary status (`status1_from_word` already screened it), so
    // a loaded poisoned or paralysed member keeps its condition.
    mon.set_status1(status1);

    // Each known slot's stored byte, whatever it is -- including one above the
    // move's current maximum (module docs, "Move PP").
    for (index, saved_pp) in remaining_pp.iter().copied().take(known_moves).enumerate() {
        mon = mon.with_saved_pp(index, saved_pp)?;
    }

    Ok(mon)
}

/// Whether `record` reads as a real species the way `MON_DATA_SPECIES` does: a secure
/// region that passes its checksum and names something other than `SPECIES_NONE`. The
/// header's `hasSpecies` bit is a separate, possibly stale flag and proves neither.
pub(crate) fn record_has_validated_species(record: &Pokemon) -> bool {
    record
        .box_data
        .substructures()
        .is_ok_and(|substructures| read_u16(&substructures.growth, GROWTH_SPECIES) != SPECIES_NONE)
}

/// Byte offset of a party record's OT name in its unencrypted header
/// (`struct BoxPokemon.otName`, `pokeemerald/include/pokemon.h:198`).
const BOX_OT_NAME_OFFSET: usize = 20;
/// The text terminator (`EOS`) that ends an OT or player name.
const NAME_TERMINATOR: u8 = 0xFF;

/// Whether `record` was traded relative to the save owner: `IsTradedMon`
/// (`pokeemerald/src/pokemon.c:6602-6609`) through `IsOtherTrainer`
/// (`:6611-:6626`). A differing OT id is traded outright; an equal id is
/// traded only if the record's OT name differs from the owner's up to the
/// record's own terminator (`:6618-:6621`), so a longer owner name with an
/// equal prefix is not.
///
/// Decided here, at the save boundary, because only the save owner's id and
/// name are visible; battle receives the result through
/// [`BattlePokemon::with_traded_recipient`].
pub(crate) fn is_traded_record(record: &Pokemon, owner_id: u32, owner_name: &[u8]) -> bool {
    if record.box_data.ot_id() != owner_id {
        return true;
    }
    let bytes = record.to_bytes();
    let ot_name = &bytes[BOX_OT_NAME_OFFSET..BOX_OT_NAME_OFFSET + engine::save::BOX_OT_NAME_LEN];
    ot_name
        .iter()
        .take_while(|byte| **byte != NAME_TERMINATOR)
        .enumerate()
        .any(|(index, byte)| owner_name.get(index) != Some(byte))
}

/// Whether `record` carries the save owner's OT id but no OT name at all.
/// [`merge_into_save_pokemon`] builds such a record from the battler alone
/// ("this path has no save identity"), e.g. a healed new-game starter, so it
/// is the owner's own Pokémon rather than a traded one even though
/// [`is_traded_record`] sees a name mismatch.
pub(crate) fn has_unstamped_owner_name(record: &Pokemon, owner_id: u32) -> bool {
    let bytes = record.to_bytes();
    let name = &bytes[BOX_OT_NAME_OFFSET..BOX_OT_NAME_OFFSET + engine::save::BOX_OT_NAME_LEN];
    record.box_data.ot_id() == owner_id && name.iter().all(|byte| *byte == 0)
}

#[cfg(test)]
mod repel_tests;
#[cfg(test)]
mod traded_tests;

/// Whether `record` is an egg or Bad Egg: the unencrypted header's
/// `isBadEgg` bit, or the secure-region IV word's egg flag. Checked ahead
/// of decode since [`from_save_pokemon`] itself does not reject either, and
/// the header bit survives a valid secure checksum.
fn record_is_egg_or_bad_egg(record: &Pokemon) -> bool {
    record.box_data.is_bad_egg()
        || record.box_data.substructures().is_ok_and(|substructures| {
            read_u32(&substructures.misc, MISC_IV_WORD) & IS_EGG_BIT != 0
        })
}

/// How many of `party`'s records `GetMonsStateToDoubles_2` counts as usable: a validated
/// species that is neither an egg nor a Bad Egg, with HP left
/// (`pokeemerald/src/pokemon.c:4527-4544`, which walks all six slots).
pub(crate) fn usable_member_count(party: &[Pokemon]) -> usize {
    party
        .iter()
        .filter(|record| {
            record.hp != 0
                && record_has_validated_species(record)
                && !record_is_egg_or_bad_egg(record)
        })
        .count()
}

/// Species, personality and ability of party slot 0 when it is not an egg:
/// `CreateWildMon`, `PickWildMonNature` and `ChooseWildMonLevel` check
/// `gPlayerParty[0]` -- not an egg by the unencrypted header's `isEgg` bit
/// (`MON_DATA_SANITY_IS_EGG`, `pokeemerald/src/pokemon.c:3805-3806`), then its ability
/// (`pokeemerald/src/wild_encounter.c:289-297,367-372,395-398`) -- whether or not that
/// slot is fainted or is the battle lead. The ability is the stored slot's entry in
/// the species table, as `GetAbilityBySpecies` reads it (`abilities[abilityNum]`,
/// `pokeemerald/src/pokemon.c:4546-4553`), so a slot-1 record of a single-ability
/// species has [`assets::AbilityId::NONE`] rather than falling back to the primary.
/// `None` for an empty party, an egg or Bad Egg, or an undecodable record.
fn slot_zero_non_egg(
    dex: &Dex,
    party: &[Pokemon],
) -> Option<(assets::SpeciesId, u32, assets::AbilityId)> {
    let slot_zero = party.first()?;
    if slot_zero.box_data.is_egg_header_flag() || slot_zero.box_data.is_bad_egg() {
        return None;
    }
    // Only egg status, ability and personality matter upstream, so read just those
    // fields: a full battler decode would also reject a malformed moveset, silently
    // dropping a lead whose moves `from_save_pokemon` refuses.
    let substructures = slot_zero.box_data.substructures().ok()?;
    let species = assets::SpeciesId(read_u16(&substructures.growth, GROWTH_SPECIES));
    let iv_word = read_u32(&substructures.misc, MISC_IV_WORD);
    let ability_slot = usize::from(iv_word >> ABILITY_SLOT_SHIFT != 0);
    let ability = dex.species(species).ok()?.abilities[ability_slot];
    Some((species, slot_zero.box_data.personality(), ability))
}

/// The item party slot 0 holds, whatever its HP, egg flag or place in the battle
/// (`GetMonData(&gPlayerParty[0], MON_DATA_HELD_ITEM)`, `src/wild_encounter.c:965`).
/// [`assets::items::ItemId::NONE`] for an empty party.
///
/// The bytes are read without the checksum, as upstream's accessor keeps reading
/// the decrypted fields after it flags a mismatch (`src/pokemon.c:3742-3747`,
/// `:3833-3835`).
pub(crate) fn slot_zero_held_item(party: &[Pokemon]) -> assets::items::ItemId {
    party
        .first()
        .map_or(assets::items::ItemId::NONE, |slot_zero| {
            let substructures = slot_zero.box_data.substructures_unchecked();
            assets::items::ItemId(read_u16(&substructures.growth, GROWTH_HELD_ITEM))
        })
}

/// Species and personality of party slot 0 when it is a non-egg holder of
/// `ability`; see [`slot_zero_non_egg`] for which slot-0 records count.
fn slot_zero_ability_holder(
    dex: &Dex,
    party: &[Pokemon],
    ability: assets::AbilityId,
) -> Option<(assets::SpeciesId, u32)> {
    slot_zero_non_egg(dex, party)
        .filter(|&(_, _, slot_zero_ability)| slot_zero_ability == ability)
        .map(|(species, personality, _)| (species, personality))
}

/// The ability party slot 0 brings to wild level selection (`ChooseWildMonLevel`);
/// see [`slot_zero_non_egg`] for which slot-0 records count.
pub(crate) fn slot_zero_wild_level_ability(
    dex: &Dex,
    party: &[Pokemon],
) -> Option<assets::AbilityId> {
    slot_zero_non_egg(dex, party).map(|(_, _, ability)| ability)
}

/// The nature party slot 0 hands a wild Pokémon through Synchronize
/// (`PickWildMonNature`); see [`slot_zero_ability_holder`] for which slot-0
/// records count.
pub(crate) fn slot_zero_synchronize_nature(dex: &Dex, party: &[Pokemon]) -> Option<battle::Nature> {
    let (species, personality) =
        slot_zero_ability_holder(dex, party, assets::AbilityId::SYNCHRONIZE)?;
    // The probe's level, IVs and move do not affect its nature.
    BattlePokemon::new(
        dex,
        species,
        1,
        Ivs::default(),
        personality,
        vec![assets::MoveId::POUND],
    )
    .ok()
    .map(|probe| probe.nature())
}

/// The gender party slot 0 hands a wild Pokémon through Cute Charm
/// (`CreateWildMon`): the opposite of its own, which its species' ratio and
/// personality fix; see [`slot_zero_ability_holder`] for which slot-0 records
/// count.
pub(crate) fn slot_zero_cute_charm_wild_gender(
    dex: &Dex,
    party: &[Pokemon],
) -> Option<battle::Gender> {
    let (species, personality) =
        slot_zero_ability_holder(dex, party, assets::AbilityId::CUTE_CHARM)?;
    let ratio = dex.species(species).ok()?.gender_ratio;
    Some(battle::Gender::of_personality(ratio, personality).cute_charm_wild_gender())
}

/// [`slot_zero_cute_charm_wild_gender`] for an unsaved party whose whole
/// membership is the live battler `lead`.
pub(crate) fn live_lead_cute_charm_wild_gender(
    dex: &Dex,
    lead: &BattlePokemon,
) -> Option<battle::Gender> {
    if lead.ability() != assets::AbilityId::CUTE_CHARM {
        return None;
    }
    let ratio = dex.species(lead.species()).ok()?.gender_ratio;
    Some(battle::Gender::of_personality(ratio, lead.personality()).cute_charm_wild_gender())
}

/// The level `IsWildLevelAllowedByRepel` compares a wild level with
/// (`pokeemerald/src/wild_encounter.c:874-895`): that of the first slot of `party`, in
/// order, with nonzero HP and `MON_DATA_IS_EGG` clear. `None` when no slot qualifies.
///
/// Every slot of `party` is scanned whatever the saved party count says, as upstream's
/// loop runs over `PARTY_SIZE`. The egg test is the secure region's IV-word bit that
/// `MON_DATA_IS_EGG` reads (`pokemon.c:3929-3931`), not the unencrypted header flag, and
/// a record that fails its checksum counts as an egg (`pokemon.c:3733-3747`). HP and level
/// are the record's unencrypted tail; nothing else is decoded, so a record whose moves
/// the battle engine could not load still qualifies.
///
/// `lead` overlays the live lead's HP and level on its own slot: the lead is owned
/// outside the saved party and may have changed since its record was last merged.
pub(crate) fn first_repel_qualifying_level(
    party: &[Pokemon],
    lead: Option<&LoadedLead>,
) -> Option<u8> {
    for (slot, saved) in party.iter().enumerate() {
        let overlaid;
        let record = match lead.filter(|lead| lead.slot() == slot && !lead.is_lent()) {
            Some(lead) => {
                overlaid = {
                    let mut record = *lead.record();
                    overlay_battle_stats(&mut record, lead.battler());
                    record
                };
                &overlaid
            }
            None => saved,
        };
        if record.hp == 0 {
            continue;
        }
        let Ok(substructures) = record.box_data.substructures() else {
            continue;
        };
        if read_u32(&substructures.misc, MISC_IV_WORD) & IS_EGG_BIT == 0 {
            return Some(record.level);
        }
    }
    None
}

/// The level party slot 0 brings to `IsAbilityAllowingEncounter`
/// (`pokeemerald/src/wild_encounter.c:897-913`): `GetMonData(&gPlayerParty[0], MON_DATA_LEVEL)`
/// of the saved first record, whatever its HP, egg flag or place in the battle. `None` for an
/// empty `party`.
///
/// `lead` overlays the live lead's level when it occupies slot 0, as
/// [`first_repel_qualifying_level`] does for its own slot: the owned lead may have changed
/// since its record was last merged. A lead standing in another slot never supplies it.
pub(crate) fn slot_zero_level(party: &[Pokemon], lead: Option<&LoadedLead>) -> Option<u8> {
    let saved = party.first()?;
    Some(
        lead.filter(|lead| lead.slot() == 0 && !lead.is_lent())
            .map_or(saved.level, |lead| lead.battler().level()),
    )
}

/// Selects which saved slot is the active battler on continue: the first
/// non-egg, non-Bad-Egg, non-fainted slot in `party` -- `SetBattlePartyIds`'s
/// player-side scan (`pokeemerald/src/battle_controllers.c:585-606`,
/// called by `InitBattleControllers` at `:97`). Falls back to slot 0's own
/// decode when nothing qualifies, fainted or not -- but never to an egg
/// (`PartyError::Egg`): an egg is not a battler upstream either, so an
/// egg-only party fails closed the same way an all-fainted one does.
///
/// # Errors
///
/// Returns slot 0's [`PartyError`] when nothing qualifies and slot 0 is
/// itself unusable, whether that is a decode failure or an egg.
///
/// # Panics
///
/// Panics if `party` is empty; callers only pass a nonzero-count slice.
pub(crate) fn select_active_battler(
    dex: &Dex,
    party: &[Pokemon],
) -> Result<(usize, BattlePokemon), PartyError> {
    for (slot, record) in party.iter().enumerate() {
        if record_is_egg_or_bad_egg(record) {
            continue;
        }
        match from_save_pokemon(dex, record) {
            Ok(mon) if !mon.is_fainted() => return Ok((slot, mon)),
            Ok(_) => {}
            // Logged, not just discarded: a later slot winning the scan
            // must not hide that an earlier one's bytes would not decode.
            Err(err) => eprintln!("continue: slot {slot}'s record {err} -- skipped"),
        }
    }
    if record_is_egg_or_bad_egg(&party[0]) {
        return Err(PartyError::Egg);
    }
    from_save_pokemon(dex, &party[0]).map(|mon| (0, mon))
}

/// The loaded lead: the one owner of the selected party slot, its live
/// [`BattlePokemon`], and the backing save record.
///
/// The three cannot drift apart: [`Self::load`] picks the record through
/// [`select_active_battler`], and [`Self::merge_and_save`] replaces the owned
/// record from the battler in one step -- the single reconciliation boundary
/// `Cmd_getexp` keeps (`pokeemerald/src/battle_script_commands.c:3465-3478`).
/// The battler adopts the record's cache verbatim, so no offset between the
/// two is carried.
#[derive(Debug)]
pub(crate) struct LoadedLead {
    slot: usize,
    /// `None` only while [`Self::take_battler`] has lent it to a battle.
    battler: Option<BattlePokemon>,
    record: Pokemon,
}

impl LoadedLead {
    /// Selects the active member of `party`.
    ///
    /// # Errors
    ///
    /// Returns [`select_active_battler`]'s [`PartyError`].
    ///
    /// # Panics
    ///
    /// Panics if `party` is empty, as [`select_active_battler`] does.
    pub(crate) fn load(dex: &Dex, party: &[Pokemon]) -> Result<Self, PartyError> {
        let (slot, battler) = select_active_battler(dex, party)?;
        Ok(Self {
            slot,
            battler: Some(battler),
            record: party[slot],
        })
    }

    /// Adopts the member saved in `slot` as a battle reserve: its battler and
    /// its record, ready for a later merge into that same slot. Unlike [`Self::load`] this inspects only `record`, never
    /// falling back to another slot, and logs nothing.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::Egg`] for an egg or Bad Egg, and the decode
    /// error for a record that is empty or does not decode.
    pub(crate) fn load_slot(dex: &Dex, slot: usize, record: &Pokemon) -> Result<Self, PartyError> {
        if record_is_egg_or_bad_egg(record) {
            return Err(PartyError::Egg);
        }
        let battler = from_save_pokemon(dex, record)?;
        Ok(Self {
            slot,
            battler: Some(battler),
            record: *record,
        })
    }

    /// Adopts a member just created into slot 0: its battler and the record
    /// encoded from it.
    pub(crate) fn created(battler: BattlePokemon, record: Pokemon) -> Self {
        Self {
            slot: 0,
            battler: Some(battler),
            record,
        }
    }

    /// Adopts `battler` as the member whose saved record is `record` in `slot`.
    #[cfg(test)]
    pub(crate) fn backed_for_test(slot: usize, battler: BattlePokemon, record: Pokemon) -> Self {
        Self {
            slot,
            battler: Some(battler),
            record,
        }
    }

    /// The selected party slot.
    pub(crate) fn slot(&self) -> usize {
        self.slot
    }

    /// The backing save record as last merged.
    pub(crate) fn record(&self) -> &Pokemon {
        &self.record
    }

    /// Installs the result of a mail transfer ([`take_mail_from_mon`],
    /// [`take_mail_from_mon_and_save`]): the battler with its mail item gone and
    /// the record's `mail` byte. The merge keeps the record's `mail` byte, so
    /// this is the only way it changes after load; the caller files the lead
    /// into the save afterwards.
    ///
    /// # Panics
    ///
    /// Panics if the battler is lent out through [`Self::take_battler`].
    pub(crate) fn install_mail_take(&mut self, battler: BattlePokemon, mail: u8) {
        assert!(self.battler.is_some(), "{LENT_OUT}");
        self.battler = Some(battler);
        self.record.mail = mail;
    }

    /// Whether [`Self::take_battler`] has lent the battler out and it has not
    /// come back through [`Self::restore_battler`].
    pub(crate) fn is_lent(&self) -> bool {
        self.battler.is_none()
    }

    /// # Panics
    ///
    /// Panics if the battler is lent out through [`Self::take_battler`].
    pub(crate) fn battler(&self) -> &BattlePokemon {
        self.battler.as_ref().expect(LENT_OUT)
    }

    /// # Panics
    ///
    /// Panics if the battler is lent out through [`Self::take_battler`].
    pub(crate) fn battler_mut(&mut self) -> &mut BattlePokemon {
        self.battler.as_mut().expect(LENT_OUT)
    }

    /// Lends the battler to a battle; hand it back with
    /// [`Self::restore_battler`].
    ///
    /// # Panics
    ///
    /// Panics if the battler is already lent out.
    pub(crate) fn take_battler(&mut self) -> BattlePokemon {
        self.battler.take().expect(LENT_OUT)
    }

    /// Returns the lent battler.
    ///
    /// # Panics
    ///
    /// Panics if the battler was not lent out, or is not the same mon as the
    /// owned record (personality and original trainer id).
    pub(crate) fn restore_battler(&mut self, battler: BattlePokemon) {
        assert!(
            self.battler.is_none(),
            "the loaded lead's battler was never lent out"
        );
        assert!(
            battler.personality() == self.record.box_data.personality()
                && battler.original_trainer_id() == self.record.box_data.ot_id(),
            "a different party member cannot take the loaded lead's place"
        );
        self.battler = Some(battler);
    }

    /// Merges the battler onto the owned record ([`merge_into_save_pokemon`]),
    /// keeps the result as the owned record, and returns a copy for filing
    /// into the save.
    ///
    /// # Panics
    ///
    /// Panics if the battler is lent out through [`Self::take_battler`].
    pub(crate) fn merge_and_save(&mut self, dex: &Dex) -> Pokemon {
        let battler = self.battler.as_ref().expect(LENT_OUT);
        self.record = merge_into_save_pokemon(dex, battler, &self.record);
        self.record
    }

    /// Heals the whole lead (`HealPlayerParty`): clears status and restores
    /// HP and PP, and merges. When the PP heal fails the record keeps its cleared status
    /// and full HP but is not merged, and the error is returned.
    ///
    /// `player_party_count` is the save's stored count. A lead at or beyond a
    /// nonzero count is not an occupied slot, which `HealPlayerParty` skips
    /// (`pokeemerald/src/script_pokemon_util.c:30-58`): it is not healed, only
    /// merged so the re-scan keeps its session state. A zero
    /// count still heals, so an unsaved new game keeps slot 0 (#800).
    ///
    /// # Errors
    ///
    /// Returns the battler's PP-restore error.
    ///
    /// # Panics
    ///
    /// Panics if the battler is lent out through [`Self::take_battler`].
    pub(crate) fn heal_whole_lead(
        &mut self,
        dex: &Dex,
        player_party_count: u8,
    ) -> Result<(), battle::BattleError> {
        let stored_count = usize::from(player_party_count);
        if stored_count != 0 && self.slot >= stored_count {
            self.merge_and_save(dex);
            return Ok(());
        }
        self.record.status = 0;
        self.record.hp = self.record.max_hp;
        let battler = self.battler.as_mut().expect(LENT_OUT);
        battler.heal(dex)?;
        // For the empty slots; the merge takes the rest from the battler and
        // itself reports a record it cannot keep.
        let _ = restore_record_pp(dex, &mut self.record);
        self.merge_and_save(dex);
        Ok(())
    }
}

const LENT_OUT: &str = "the loaded lead's battler is lent out to a battle";

fn read_u16(bytes: &[u8], range: Range<usize>) -> u16 {
    let field = bytes[range]
        .try_into()
        .expect("a u16 save field has exactly two bytes");
    u16::from_le_bytes(field)
}

fn read_u32(bytes: &[u8], range: Range<usize>) -> u32 {
    let field = bytes[range]
        .try_into()
        .expect("a u32 save field has exactly four bytes");
    u32::from_le_bytes(field)
}

fn clamp_u16(value: u32) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests;
