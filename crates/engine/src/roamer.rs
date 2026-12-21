//! The roaming Pokémon's map-to-map movement and its rejection draws.
//!
//! Four routines of `src/roamer.c` are modelled: clearing the location state
//! (`ClearRoamerLocationData`, `src/roamer.c:70-82`), the three-deep location
//! history (`UpdateLocationHistoryForRoamer`, `:115-125`), a jump to another
//! location set (`RoamerMoveToOtherLocationSet`, `:127-147`) and the ordinary
//! per-step move (`RoamerMove`, `:149-184`).
//!
//! Upstream keeps the history and the roamer's own location as file-static
//! `(group, num)` byte pairs (`:18-19`); [`RoamerLocationState`] is that pair of
//! statics. Whether the roamer exists (`ROAMER->active`) lives in the saved
//! roamer record, which is not modelled here, so the two moving routines take it
//! as an `active` argument. The location sets come from
//! [`assets::roamer_location_sets`]; their symbolic maps are resolved to map
//! numbers through [`assets::MapHeaderTable`] because upstream compares and
//! stores numbers only.
//!
//! Not modelled: creating the Pokémon, the saved roamer record, encounter
//! selection, HP and status updates, and the map-transition callers.

use std::error::Error;
use std::fmt;
use std::sync::OnceLock;

use assets::{
    roamer_location_sets, MapHeaderTable, MapId, ROAMER_CANDIDATES_PER_SET,
    ROAMER_LOCATION_SET_COUNT,
};

use crate::rng::RandomSource;

/// The only map group the roamer is ever placed in (`ROAMER_MAP_GROUP`,
/// `src/roamer.c:7-9`).
pub const ROAMER_MAP_GROUP: u8 = 0;

/// The number of remembered previous maps (`sLocationHistory`'s row count,
/// `src/roamer.c:18`).
pub const ROAMER_LOCATION_HISTORY_LEN: usize = 3;

/// The roamer is moved to a different location set once in this many ordinary
/// advances, on average (`Random() % 16`, `src/roamer.c:153`).
const OTHER_SET_ODDS: u16 = 16;

/// A map as upstream stores it in the roamer state: a group byte and a number
/// byte (`MAP_GRP`, `MAP_NUM`, `src/roamer.c:11-15`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RoamerMap {
    /// The map group.
    pub group: u8,
    /// The map number within its group.
    pub num: u8,
}

impl RoamerMap {
    /// Returns the map at `group` and `num`.
    #[must_use]
    pub const fn new(group: u8, num: u8) -> Self {
        Self { group, num }
    }
}

/// A location set's maps could not be turned into map numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoamerError {
    /// A map named by the roamer location catalog has no map header, or sits
    /// outside [`ROAMER_MAP_GROUP`].
    UnresolvedMap(MapId),
}

impl fmt::Display for RoamerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnresolvedMap(map) => write!(
                f,
                "roamer location map `{}` is not a map in group {ROAMER_MAP_GROUP}",
                map.name()
            ),
        }
    }
}

impl Error for RoamerError {}

/// One location set with its maps as map numbers; `None` is an empty slot
/// (`MAP_UNDEFINED`).
#[derive(Debug, Clone, Copy)]
struct ResolvedSet {
    first: u8,
    candidates: [Option<u8>; ROAMER_CANDIDATES_PER_SET],
}

/// Resolves a catalog map to its number in [`ROAMER_MAP_GROUP`].
fn resolve(map: MapId) -> Result<u8, RoamerError> {
    MapHeaderTable::new()
        .get(map)
        .filter(|header| header.group == ROAMER_MAP_GROUP)
        .map(|header| header.num)
        .ok_or(RoamerError::UnresolvedMap(map))
}

/// The twenty location sets in upstream order, as map numbers.
fn resolved_sets() -> Result<&'static [ResolvedSet; ROAMER_LOCATION_SET_COUNT], RoamerError> {
    static SETS: OnceLock<Result<[ResolvedSet; ROAMER_LOCATION_SET_COUNT], RoamerError>> =
        OnceLock::new();
    SETS.get_or_init(|| {
        let mut sets = [ResolvedSet {
            first: 0,
            candidates: [None; ROAMER_CANDIDATES_PER_SET],
        }; ROAMER_LOCATION_SET_COUNT];
        for (resolved, set) in sets.iter_mut().zip(roamer_location_sets()) {
            resolved.first = resolve(set.map())?;
            for (slot, candidate) in resolved.candidates.iter_mut().zip(set.candidates()) {
                *slot = candidate.map(resolve).transpose()?;
            }
        }
        Ok(sets)
    })
    .as_ref()
    .map_err(|error| *error)
}

/// Upstream's `sLocationHistory` and `sRoamerLocation` (`src/roamer.c:18-19`).
///
/// A default value equals the cleared state: three `(0, 0)` history entries
/// and location `(0, 0)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RoamerLocationState {
    history: [RoamerMap; ROAMER_LOCATION_HISTORY_LEN],
    location: RoamerMap,
}

impl RoamerLocationState {
    /// Returns the cleared state (`ClearRoamerLocationData`,
    /// `src/roamer.c:70-82`).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets the history and the location to `(0, 0)` (`ClearRoamerLocationData`,
    /// `src/roamer.c:70-82`).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The remembered maps, entry 0 the most recent.
    #[must_use]
    pub const fn history(&self) -> &[RoamerMap; ROAMER_LOCATION_HISTORY_LEN] {
        &self.history
    }

    /// The roamer's current map.
    #[must_use]
    pub const fn location(&self) -> RoamerMap {
        self.location
    }

    /// Places the roamer on `location`, as roamer creation does
    /// (`src/roamer.c:103-104`, which is not modelled).
    pub fn set_location(&mut self, location: RoamerMap) {
        self.location = location;
    }

    /// Shifts history entry 1 to 2 and 0 to 1, then records `current_map`, the
    /// player's current map, at entry 0 (`UpdateLocationHistoryForRoamer`,
    /// `src/roamer.c:115-125`).
    pub fn update_history(&mut self, current_map: RoamerMap) {
        self.history[2] = self.history[1];
        self.history[1] = self.history[0];
        self.history[0] = current_map;
    }

    /// Moves the roamer to the start map of a different location set
    /// (`RoamerMoveToOtherLocationSet`, `src/roamer.c:127-147`).
    ///
    /// An inactive roamer returns at once and draws nothing. Otherwise the
    /// group becomes [`ROAMER_MAP_GROUP`] and the routine draws until
    /// `draw % 20` picks a set whose first map differs from the current map
    /// number, one draw per attempt.
    ///
    /// # Errors
    ///
    /// Returns [`RoamerError`] before drawing when the location catalog cannot
    /// be resolved to map numbers.
    pub fn move_to_other_location_set(
        &mut self,
        active: bool,
        rng: &mut (impl RandomSource + ?Sized),
    ) -> Result<(), RoamerError> {
        if !active {
            return Ok(());
        }
        let sets = resolved_sets()?;
        self.location.group = ROAMER_MAP_GROUP;
        loop {
            let index = usize::from(rng.next_u16()) % ROAMER_LOCATION_SET_COUNT;
            let first = sets[index].first;
            if self.location.num != first {
                self.location.num = first;
                return Ok(());
            }
        }
    }

    /// Advances the roamer one step (`RoamerMove`, `src/roamer.c:149-184`).
    ///
    /// The first draw is always consumed, active or not. A residue of 0 modulo
    /// 16 takes [`Self::move_to_other_location_set`]; any other residue moves
    /// within the set that starts at the current map. That local move returns
    /// without a draw when the roamer is inactive or no set starts at the
    /// current map number. Otherwise it draws `draw % 5 + 1` as a row entry
    /// (without compacting empty slots) until the entry is not `MAP_UNDEFINED`
    /// and is not history entry 2, the latter only when that entry's group is
    /// [`ROAMER_MAP_GROUP`]. The local move leaves the group untouched.
    ///
    /// # Errors
    ///
    /// Returns [`RoamerError`] when the location catalog cannot be resolved to
    /// map numbers.
    pub fn roamer_move(
        &mut self,
        active: bool,
        rng: &mut (impl RandomSource + ?Sized),
    ) -> Result<(), RoamerError> {
        let sets = resolved_sets()?;
        if rng.next_u16().is_multiple_of(OTHER_SET_ODDS) {
            return self.move_to_other_location_set(active, rng);
        }
        if !active {
            return Ok(());
        }
        let Some(set) = sets.iter().find(|set| set.first == self.location.num) else {
            return Ok(());
        };
        let blocked = self.history[2];
        loop {
            let slot = usize::from(rng.next_u16()) % ROAMER_CANDIDATES_PER_SET;
            let Some(num) = set.candidates[slot] else {
                continue;
            };
            if blocked.group == ROAMER_MAP_GROUP && blocked.num == num {
                continue;
            }
            self.location.num = num;
            return Ok(());
        }
    }
}

#[cfg(test)]
#[path = "roamer_tests.rs"]
mod tests;
