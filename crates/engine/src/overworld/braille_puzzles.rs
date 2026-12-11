//! The Sealed Chamber and tomb-puzzle eligibility checks (`ShouldDoBrailleDigEffect`,
//! `CheckRelicanthWailord`, `ShouldDoBrailleRegirockEffect` and
//! `ShouldDoBrailleRegisteelEffect`, `src/braille_puzzles.c:61-76`, `:92-104`, `:167-191`,
//! `:219-230`).
//!
//! Each check is a pure predicate over the player's map and tile, a completion flag the caller
//! has read, and (for the party check) species-or-egg values the caller has decoded. None draws
//! RNG. Regirock and Registeel record which tomb they selected in a [`TombKind`] the caller
//! owns, standing in for upstream's file-static `sIsRegisteelPuzzle`.
//!
//! Not ported: the callers (`src/fldeff_dig.c:44,54`, `src/fldeff_rocksmash.c:125`,
//! `src/fldeff_flash.c:76`, `data/maps/SealedChamber_InnerRoom/scripts.inc:8`), HM and menu
//! dispatch, the field-effect tasks, camera and sound, the entrance metatile changes and the
//! script binding. Passing a check therefore does not make the caves playable.

use assets::{MapId, SpeciesId};

use super::player::TilePos;
use crate::save::block::PARTY_SIZE;

const SEALED_CHAMBER_OUTER_ROOM: MapId = MapId("MAP_SEALED_CHAMBER_OUTER_ROOM");
const DESERT_RUINS: MapId = MapId("MAP_DESERT_RUINS");
const ANCIENT_TOMB: MapId = MapId("MAP_ANCIENT_TOMB");

const DIG_TILES: [TilePos; 3] = [(9, 3), (10, 3), (11, 3)];
const REGIROCK_TILES: [TilePos; 3] = [(5, 23), (6, 23), (7, 23)];
const REGISTEEL_TILE: TilePos = (8, 25);

/// The first party slot's species-or-egg value the party check requires.
const WAILORD: SpeciesId = SpeciesId::WAILORD;
/// The last party slot's species-or-egg value the party check requires.
const RELICANTH: SpeciesId = SpeciesId::RELICANTH;

/// Which tomb puzzle the last passing check selected (upstream's `sIsRegisteelPuzzle`, false at
/// start-up).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TombKind {
    /// The Desert Ruins puzzle (`sIsRegisteelPuzzle` false).
    #[default]
    Regirock,
    /// The Ancient Tomb puzzle (`sIsRegisteelPuzzle` true).
    Registeel,
}

/// Returns whether the player on `pos` of `map` may trigger the Sealed Chamber Dig effect.
///
/// `dig_done` is `FLAG_SYS_BRAILLE_DIG`. True only while that flag is clear, on
/// `MAP_SEALED_CHAMBER_OUTER_ROOM`, at y=3 and x=9, 10 or 11.
#[must_use]
pub fn should_do_braille_dig_effect(map: MapId, pos: TilePos, dig_done: bool) -> bool {
    !dig_done && map == SEALED_CHAMBER_OUTER_ROOM && DIG_TILES.contains(&pos)
}

/// Returns whether the party has Wailord first and Relicanth last.
///
/// `party` holds each slot's species-or-egg value (`MON_DATA_SPECIES_OR_EGG`, so an Egg reads as
/// the Egg id, never its species), with an empty slot as `SPECIES_NONE`. The party ends at the
/// first empty slot, as `CalculatePlayerPartyCount` counts it. An empty party fails, and a lone
/// Pokemon cannot be both first and last.
///
/// Upstream stores that count in `gPlayerPartyCount` whenever slot 0 is Wailord, pass or fail; this
/// predicate keeps it local and the caller owns any party-count state.
#[must_use]
pub fn check_relicanth_wailord(party: &[SpeciesId; PARTY_SIZE]) -> bool {
    let count = party
        .iter()
        .take_while(|&&species| species != SpeciesId::NONE)
        .count();
    count > 0 && party[0] == WAILORD && party[count - 1] == RELICANTH
}

/// Returns whether the player on `pos` of `map` may trigger the Regirock tomb effect, selecting
/// [`TombKind::Regirock`] in `tomb` only when it does.
///
/// `completed` is `FLAG_SYS_REGIROCK_PUZZLE_COMPLETED`. True only while that flag is clear, on
/// `MAP_DESERT_RUINS`, at y=23 and x=5, 6 or 7.
pub fn should_do_braille_regirock_effect(
    map: MapId,
    pos: TilePos,
    completed: bool,
    tomb: &mut TombKind,
) -> bool {
    let eligible = !completed && map == DESERT_RUINS && REGIROCK_TILES.contains(&pos);
    if eligible {
        *tomb = TombKind::Regirock;
    }
    eligible
}

/// Returns whether the player on `pos` of `map` may trigger the Registeel tomb effect, selecting
/// [`TombKind::Registeel`] in `tomb` only when it does.
///
/// `completed` is `FLAG_SYS_REGISTEEL_PUZZLE_COMPLETED`. True only while that flag is clear, on
/// `MAP_ANCIENT_TOMB`, at (8, 25).
pub fn should_do_braille_registeel_effect(
    map: MapId,
    pos: TilePos,
    completed: bool,
    tomb: &mut TombKind,
) -> bool {
    let eligible = !completed && map == ANCIENT_TOMB && pos == REGISTEEL_TILE;
    if eligible {
        *tomb = TombKind::Registeel;
    }
    eligible
}

#[cfg(test)]
mod tests;
