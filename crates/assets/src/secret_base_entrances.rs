//! The Secret Base entrance positions: for each of the 24 secret base
//! interiors, the map it warps into and the tile where the player stands on
//! first entering a newly created base.
//!
//! Source: `sSecretBaseEntrancePositions` in `src/secret_base.c` (`:111-137`),
//! with accessor macros at `:139-142`. `SetSecretBaseWarpDestination` reads the
//! map and warp id (`:415`) and the entry into a freshly created base reads the
//! x and y (`:495-496`). The x and y are the tile in front of the computer.
//!
//! Upstream stores four bytes per group in one flat array and indexes it with
//! `SECRET_BASE_GROUP(n)` (`n * 4`, `include/constants/secret_bases.h:19`).
//! This module is indexed by the group ordinal `n` itself, `0` for Red Cave 1
//! through `23` for Shrub 4 (`NUM_SECRET_BASE_GROUPS`, `:169`); the ordinal runs
//! through the four variants of each kind in turn (Red Cave 1 to 4, then Brown
//! Cave 1 to 4, and so on).
//!
//! Data only: the entrance metatiles, secret base id decoding, warp
//! execution, save state, and decoration placement are not ported here. A
//! group ordinal outside the table is refused rather than clamped.

use std::error::Error;
use std::fmt;

use crate::wild_encounters::MapId;

/// The number of secret base groups (`NUM_SECRET_BASE_GROUPS`).
pub const SECRET_BASE_GROUP_COUNT: usize = 24;

/// A failed lookup in the Secret Base entrance positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretBaseEntranceError {
    /// The group ordinal is not below [`SECRET_BASE_GROUP_COUNT`].
    InvalidGroup(usize),
}

impl fmt::Display for SecretBaseEntranceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGroup(group) => write!(
                f,
                "secret base group `{group}` is out of range (there are \
                 {SECRET_BASE_GROUP_COUNT})"
            ),
        }
    }
}

impl Error for SecretBaseEntranceError {}

/// One group's entrance: its interior map, warp id, and first-entry tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SecretBaseEntrance {
    map: MapId,
    map_num: u8,
    warp_id: u8,
    computer_x: u8,
    computer_y: u8,
}

impl SecretBaseEntrance {
    /// Returns the symbolic `MAP_SECRET_BASE_*` interior map.
    #[must_use]
    pub const fn map(self) -> MapId {
        self.map
    }

    /// Returns the `MAP_NUM` of the interior map, the byte upstream stores.
    #[must_use]
    pub const fn map_num(self) -> u8 {
        self.map_num
    }

    /// Returns the id of the warp the player enters through.
    #[must_use]
    pub const fn warp_id(self) -> u8 {
        self.warp_id
    }

    /// Returns the x coordinate of the tile in front of the computer, where the
    /// player stands on first entering a newly created base.
    #[must_use]
    pub const fn computer_x(self) -> u8 {
        self.computer_x
    }

    /// Returns the y coordinate of the tile in front of the computer.
    #[must_use]
    pub const fn computer_y(self) -> u8 {
        self.computer_y
    }
}

/// The entrances, indexed by group ordinal: Red Cave, Brown Cave, Blue Cave,
/// Yellow Cave, Tree, Shrub, each in variants 1 to 4.
const ENTRANCES: [SecretBaseEntrance; SECRET_BASE_GROUP_COUNT] = [
    row("MAP_SECRET_BASE_RED_CAVE1", 0, 0, 1, 3),
    row("MAP_SECRET_BASE_RED_CAVE2", 6, 0, 5, 9),
    row("MAP_SECRET_BASE_RED_CAVE3", 12, 0, 1, 3),
    row("MAP_SECRET_BASE_RED_CAVE4", 18, 0, 7, 13),
    row("MAP_SECRET_BASE_BROWN_CAVE1", 1, 0, 2, 3),
    row("MAP_SECRET_BASE_BROWN_CAVE2", 7, 0, 9, 2),
    row("MAP_SECRET_BASE_BROWN_CAVE3", 13, 0, 13, 4),
    row("MAP_SECRET_BASE_BROWN_CAVE4", 19, 0, 1, 2),
    row("MAP_SECRET_BASE_BLUE_CAVE1", 2, 0, 1, 3),
    row("MAP_SECRET_BASE_BLUE_CAVE2", 8, 0, 1, 2),
    row("MAP_SECRET_BASE_BLUE_CAVE3", 14, 0, 3, 15),
    row("MAP_SECRET_BASE_BLUE_CAVE4", 20, 0, 3, 14),
    row("MAP_SECRET_BASE_YELLOW_CAVE1", 3, 0, 9, 3),
    row("MAP_SECRET_BASE_YELLOW_CAVE2", 9, 0, 8, 7),
    row("MAP_SECRET_BASE_YELLOW_CAVE3", 15, 0, 3, 6),
    row("MAP_SECRET_BASE_YELLOW_CAVE4", 21, 0, 5, 9),
    row("MAP_SECRET_BASE_TREE1", 4, 0, 2, 3),
    row("MAP_SECRET_BASE_TREE2", 10, 0, 5, 6),
    row("MAP_SECRET_BASE_TREE3", 16, 0, 15, 3),
    row("MAP_SECRET_BASE_TREE4", 22, 0, 4, 10),
    row("MAP_SECRET_BASE_SHRUB1", 5, 0, 3, 3),
    row("MAP_SECRET_BASE_SHRUB2", 11, 0, 1, 2),
    row("MAP_SECRET_BASE_SHRUB3", 17, 0, 7, 8),
    row("MAP_SECRET_BASE_SHRUB4", 23, 0, 9, 6),
];

const fn row(
    map: &'static str,
    map_num: u8,
    warp_id: u8,
    computer_x: u8,
    computer_y: u8,
) -> SecretBaseEntrance {
    SecretBaseEntrance {
        map: MapId(map),
        map_num,
        warp_id,
        computer_x,
        computer_y,
    }
}

/// Returns the entrance of a secret base group, indexed by group ordinal
/// (`0` for Red Cave 1 through `23` for Shrub 4).
///
/// # Errors
///
/// Returns [`SecretBaseEntranceError::InvalidGroup`] when `group` is not below
/// [`SECRET_BASE_GROUP_COUNT`].
pub fn secret_base_entrance(group: usize) -> Result<SecretBaseEntrance, SecretBaseEntranceError> {
    ENTRANCES
        .get(group)
        .copied()
        .ok_or(SecretBaseEntranceError::InvalidGroup(group))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_headers::MapHeaderTable;

    /// Every upstream row as `(map name, map number, warp id, x, y)`, in
    /// group-ordinal order.
    const ROWS: [(&str, u8, u8, u8, u8); 24] = [
        ("MAP_SECRET_BASE_RED_CAVE1", 0, 0, 1, 3),
        ("MAP_SECRET_BASE_RED_CAVE2", 6, 0, 5, 9),
        ("MAP_SECRET_BASE_RED_CAVE3", 12, 0, 1, 3),
        ("MAP_SECRET_BASE_RED_CAVE4", 18, 0, 7, 13),
        ("MAP_SECRET_BASE_BROWN_CAVE1", 1, 0, 2, 3),
        ("MAP_SECRET_BASE_BROWN_CAVE2", 7, 0, 9, 2),
        ("MAP_SECRET_BASE_BROWN_CAVE3", 13, 0, 13, 4),
        ("MAP_SECRET_BASE_BROWN_CAVE4", 19, 0, 1, 2),
        ("MAP_SECRET_BASE_BLUE_CAVE1", 2, 0, 1, 3),
        ("MAP_SECRET_BASE_BLUE_CAVE2", 8, 0, 1, 2),
        ("MAP_SECRET_BASE_BLUE_CAVE3", 14, 0, 3, 15),
        ("MAP_SECRET_BASE_BLUE_CAVE4", 20, 0, 3, 14),
        ("MAP_SECRET_BASE_YELLOW_CAVE1", 3, 0, 9, 3),
        ("MAP_SECRET_BASE_YELLOW_CAVE2", 9, 0, 8, 7),
        ("MAP_SECRET_BASE_YELLOW_CAVE3", 15, 0, 3, 6),
        ("MAP_SECRET_BASE_YELLOW_CAVE4", 21, 0, 5, 9),
        ("MAP_SECRET_BASE_TREE1", 4, 0, 2, 3),
        ("MAP_SECRET_BASE_TREE2", 10, 0, 5, 6),
        ("MAP_SECRET_BASE_TREE3", 16, 0, 15, 3),
        ("MAP_SECRET_BASE_TREE4", 22, 0, 4, 10),
        ("MAP_SECRET_BASE_SHRUB1", 5, 0, 3, 3),
        ("MAP_SECRET_BASE_SHRUB2", 11, 0, 1, 2),
        ("MAP_SECRET_BASE_SHRUB3", 17, 0, 7, 8),
        ("MAP_SECRET_BASE_SHRUB4", 23, 0, 9, 6),
    ];

    #[test]
    fn every_group_row_is_pinned_field_by_field() {
        assert_eq!(SECRET_BASE_GROUP_COUNT, 24);
        for (group, (map, map_num, warp_id, x, y)) in ROWS.into_iter().enumerate() {
            let entrance = secret_base_entrance(group).expect("group is in range");
            assert_eq!(entrance.map(), MapId(map), "map {group}");
            assert_eq!(entrance.map_num(), map_num, "map number {group}");
            assert_eq!(entrance.warp_id(), warp_id, "warp {group}");
            assert_eq!(entrance.computer_x(), x, "x {group}");
            assert_eq!(entrance.computer_y(), y, "y {group}");
        }
    }

    #[test]
    fn the_rows_the_issue_names_hold_their_positions() {
        let at = |group: usize| {
            let entrance = secret_base_entrance(group).expect("group is in range");
            (
                entrance.warp_id(),
                entrance.computer_x(),
                entrance.computer_y(),
            )
        };
        // Red Cave 1, Red Cave 4, Blue Cave 3, Tree 3, Shrub 4.
        assert_eq!(at(0), (0, 1, 3));
        assert_eq!(at(3), (0, 7, 13));
        assert_eq!(at(10), (0, 3, 15));
        assert_eq!(at(18), (0, 15, 3));
        assert_eq!(at(23), (0, 9, 6));
    }

    #[test]
    fn every_entrance_enters_through_warp_zero() {
        for group in 0..SECRET_BASE_GROUP_COUNT {
            let entrance = secret_base_entrance(group).expect("group is in range");
            assert_eq!(entrance.warp_id(), 0, "warp {group}");
        }
    }

    #[test]
    fn every_map_number_names_that_group_s_secret_base_map() {
        let headers = MapHeaderTable::new();
        let red_cave_1 = headers
            .get(MapId("MAP_SECRET_BASE_RED_CAVE1"))
            .expect("Red Cave 1 has a header");
        for group in 0..SECRET_BASE_GROUP_COUNT {
            let entrance = secret_base_entrance(group).expect("group is in range");
            let header = headers
                .get_by_position(red_cave_1.group, entrance.map_num())
                .expect("the map number is in the secret base map group");
            assert_eq!(header.id, entrance.map(), "map {group}");
        }
    }

    #[test]
    fn a_group_outside_the_table_is_refused() {
        for group in [24, 25, 255, usize::MAX] {
            assert_eq!(
                secret_base_entrance(group),
                Err(SecretBaseEntranceError::InvalidGroup(group))
            );
        }
    }

    #[test]
    fn the_error_names_the_offending_group() {
        assert_eq!(
            SecretBaseEntranceError::InvalidGroup(30).to_string(),
            "secret base group `30` is out of range (there are 24)"
        );
    }
}
