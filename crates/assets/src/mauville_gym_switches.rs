//! The four Mauville Gym floor-switch positions.
//!
//! Source: `src/field_specials.c` (`sMauvilleGymSwitchCoords`, read by
//! `MauvilleGymPressSwitch`; the offset is `MAP_OFFSET` in
//! `include/fieldmap.h`).
//!
//! Upstream stores each position in map-grid space, which is the gym's
//! map-local tile position plus [`MAP_OFFSET`] on both axes, because the grid
//! carries a border around the map. The values here keep that space: a
//! consumer that holds a map-local position must add [`MAP_OFFSET`] before
//! comparing, and a consumer that wants the local position subtracts it.
//! Switches are numbered `0..SWITCH_COUNT` in upstream order, the index the
//! gym scripts pass in `VAR_0x8004`. A lookup refuses an index outside that
//! range instead of clamping it. Pressing and raising switches, the barrier
//! metatiles, the scripts and the graphics are not ported here.

use std::error::Error;
use std::fmt;

/// The border, in tiles, the map grid adds on each axis around a map
/// (`MAP_OFFSET`); a grid coordinate is the map-local one plus this.
pub const MAP_OFFSET: u8 = 7;

/// The number of floor switches in the gym (the length of
/// `sMauvilleGymSwitchCoords`).
pub const SWITCH_COUNT: usize = 4;

/// A failed lookup in the Mauville Gym switch table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MauvilleGymSwitchError {
    /// The switch index is not below [`SWITCH_COUNT`].
    UnknownSwitch(usize),
}

impl fmt::Display for MauvilleGymSwitchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSwitch(index) => {
                write!(
                    f,
                    "unknown Mauville Gym switch `{index}` (there are {SWITCH_COUNT})"
                )
            }
        }
    }
}

impl Error for MauvilleGymSwitchError {}

/// One switch position in map-grid space: the map-local tile position plus
/// [`MAP_OFFSET`] on both axes, as `sMauvilleGymSwitchCoords` stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SwitchCoords {
    /// The grid column; the map-local column plus [`MAP_OFFSET`], so never
    /// below it.
    x: u8,
    /// The grid row; the map-local row plus [`MAP_OFFSET`], so never below
    /// it.
    y: u8,
}

impl SwitchCoords {
    /// Returns the grid column; the map-local column plus [`MAP_OFFSET`].
    #[must_use]
    pub const fn x(self) -> u8 {
        self.x
    }

    /// Returns the grid row; the map-local row plus [`MAP_OFFSET`].
    #[must_use]
    pub const fn y(self) -> u8 {
        self.y
    }

    /// Returns the map-local column, with [`MAP_OFFSET`] removed.
    #[must_use]
    pub const fn local_x(self) -> u8 {
        self.x - MAP_OFFSET
    }

    /// Returns the map-local row, with [`MAP_OFFSET`] removed.
    #[must_use]
    pub const fn local_y(self) -> u8 {
        self.y - MAP_OFFSET
    }
}

/// `sMauvilleGymSwitchCoords`, written as the map-local pair and then offset.
const fn grid(local_x: u8, local_y: u8) -> SwitchCoords {
    SwitchCoords {
        x: local_x + MAP_OFFSET,
        y: local_y + MAP_OFFSET,
    }
}

/// `sMauvilleGymSwitchCoords`, in upstream order.
const SWITCHES: [SwitchCoords; SWITCH_COUNT] = [grid(0, 15), grid(4, 12), grid(3, 9), grid(8, 9)];

/// Returns every switch position in upstream order, in map-grid space.
#[must_use]
pub const fn switch_coords_table() -> &'static [SwitchCoords; SWITCH_COUNT] {
    &SWITCHES
}

/// Returns the grid-space position of switch `index`, counted from `0` in
/// upstream order.
///
/// # Errors
///
/// Returns [`MauvilleGymSwitchError::UnknownSwitch`] when `index` is not below
/// [`SWITCH_COUNT`].
pub fn switch_coords(index: usize) -> Result<SwitchCoords, MauvilleGymSwitchError> {
    SWITCHES
        .get(index)
        .copied()
        .ok_or(MauvilleGymSwitchError::UnknownSwitch(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grid-space pairs with the offset already added, from
    /// `sMauvilleGymSwitchCoords` and `MAP_OFFSET` (7): `{0, 15}`, `{4, 12}`,
    /// `{3, 9}` and `{8, 9}` each plus 7.
    const EXPECTED_GRID: [(u8, u8); SWITCH_COUNT] = [(7, 22), (11, 19), (10, 16), (15, 16)];

    #[test]
    fn the_offset_is_the_upstream_border() {
        assert_eq!(MAP_OFFSET, 7);
    }

    #[test]
    fn all_four_pairs_are_pinned_in_grid_space_and_upstream_order() {
        assert_eq!(switch_coords_table().len(), 4);
        for (index, &(x, y)) in EXPECTED_GRID.iter().enumerate() {
            assert_eq!(
                switch_coords(index),
                Ok(SwitchCoords { x, y }),
                "switch {index}"
            );
            assert_eq!(switch_coords_table()[index], SwitchCoords { x, y });
        }
    }

    #[test]
    fn the_local_position_is_the_grid_position_less_the_offset() {
        let local: Vec<(u8, u8)> = switch_coords_table()
            .iter()
            .map(|switch| (switch.local_x(), switch.local_y()))
            .collect();
        assert_eq!(local, [(0, 15), (4, 12), (3, 9), (8, 9)]);
    }

    #[test]
    fn the_grid_accessors_read_the_stored_pair() {
        let grid: Vec<(u8, u8)> = switch_coords_table()
            .iter()
            .map(|switch| (switch.x(), switch.y()))
            .collect();
        assert_eq!(grid, EXPECTED_GRID);
    }

    #[test]
    fn an_out_of_range_switch_is_refused() {
        assert_eq!(
            switch_coords(SWITCH_COUNT),
            Err(MauvilleGymSwitchError::UnknownSwitch(SWITCH_COUNT))
        );
        assert_eq!(
            switch_coords(usize::MAX),
            Err(MauvilleGymSwitchError::UnknownSwitch(usize::MAX))
        );
        assert!(switch_coords(SWITCH_COUNT - 1).is_ok());
    }

    #[test]
    fn the_error_names_the_offending_index() {
        assert!(MauvilleGymSwitchError::UnknownSwitch(9)
            .to_string()
            .contains('9'));
    }

    /// Reads a file of the pinned upstream checkout.
    fn upstream_file(relative: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("crate sits two levels below the workspace root")
            .join("pokeemerald");
        std::fs::read_to_string(root.join(relative)).unwrap_or_else(|error| {
            panic!("cannot read pokeemerald/{relative}: {error}; run ./init.sh")
        })
    }

    /// The text between `start` and the next `end` after it.
    fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source
            .find(start)
            .unwrap_or_else(|| panic!("`{start}` not found"))
            + start.len();
        let length = source[from..]
            .find(end)
            .unwrap_or_else(|| panic!("`{end}` not found after `{start}`"));
        &source[from..from + length]
    }

    /// Parses `N + MAP_OFFSET` into `N`.
    fn local_term(term: &str) -> u8 {
        term.trim()
            .strip_suffix("+ MAP_OFFSET")
            .unwrap_or_else(|| panic!("`{term}` is not `N + MAP_OFFSET`"))
            .trim()
            .parse()
            .unwrap()
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_table() {
        let fieldmap = upstream_file("include/fieldmap.h");
        let offset: u8 = between(&fieldmap, "#define MAP_OFFSET ", "\n")
            .trim()
            .parse()
            .unwrap();
        assert_eq!(offset, MAP_OFFSET);

        let source = upstream_file("src/field_specials.c");
        let table = between(
            &source,
            "static const struct UCoords8 sMauvilleGymSwitchCoords[] =\n{",
            "\n};",
        );
        let parsed: Vec<(u8, u8)> = table
            .lines()
            .filter_map(|line| {
                let pair = line.split('{').nth(1)?.split('}').next()?;
                let (x, y) = pair.split_once(',')?;
                Some((local_term(x), local_term(y)))
            })
            .collect();
        assert_eq!(parsed.len(), SWITCH_COUNT);
        for (index, &(x, y)) in parsed.iter().enumerate() {
            let switch = switch_coords(index).unwrap();
            assert_eq!((switch.local_x(), switch.local_y()), (x, y), "{index}");
        }
    }
}
