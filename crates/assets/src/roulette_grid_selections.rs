//! The Roulette betting grid's twenty selection records: the no-selection
//! record and the nineteen things a bet can be placed on (four columns, three
//! rows and twelve squares).
//!
//! Source: `sGridSelections` (`src/roulette.c`), indexed by the selection IDs
//! (`SELECTION_NONE`, `COL_*`, `ROW_*` and `SQU_*`) and read for the sprite
//! offset, base multiplier, grid position, tilemap offset, hit flag, membership
//! flags and flash flags. The struct's `column`, `row` and `var05` fields are
//! never read upstream and are left out.
//!
//! IDs are kept as upstream numbers them: `0` is the no-selection record, `1`
//! to `4` are the columns, and each row (`5`, `10`, `15`) is followed by its
//! four squares. Every lookup refuses an ID of [`GRID_SELECTION_COUNT`] or more
//! instead of clamping it. Betting interaction, the dynamic multiplier
//! calculation, payouts, coin changes, rendering, ball physics, `sRouletteTables`
//! and `sTableMinBets` are not ported here; the wheel slots live in
//! [`crate::roulette_slots`].

use std::error::Error;
use std::fmt;

/// The number of selection records: `NUM_GRID_SELECTIONS` plus the
/// no-selection record.
pub const GRID_SELECTION_COUNT: usize = 20;

/// The base multiplier of a column (`NUM_BOARD_POKES`).
pub const COLUMN_BASE_MULTIPLIER: u8 = 4;
/// The base multiplier of a row (`NUM_BOARD_COLORS`).
pub const ROW_BASE_MULTIPLIER: u8 = 3;
/// The base multiplier of a square (`NUM_ROULETTE_SLOTS`).
pub const SQUARE_BASE_MULTIPLIER: u8 = 12;

/// A failed lookup in the Roulette selection data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouletteGridSelectionError {
    /// The selection ID is not below [`GRID_SELECTION_COUNT`].
    UnknownSelection(u8),
}

impl fmt::Display for RouletteGridSelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSelection(id) => write!(
                f,
                "unknown Roulette grid selection `{id}` (there are {GRID_SELECTION_COUNT})"
            ),
        }
    }
}

impl Error for RouletteGridSelectionError {}

/// A selection ID: `0` for no selection, otherwise a `COL_*`, `ROW_*` or
/// `SQU_*` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GridSelectionId(u8);

impl GridSelectionId {
    /// `SELECTION_NONE`.
    pub const NONE: Self = Self(0);

    /// Validates a raw selection ID.
    ///
    /// # Errors
    ///
    /// Returns [`RouletteGridSelectionError::UnknownSelection`] when `id` is
    /// not below [`GRID_SELECTION_COUNT`].
    pub const fn new(id: u8) -> Result<Self, RouletteGridSelectionError> {
        if (id as usize) < GRID_SELECTION_COUNT {
            Ok(Self(id))
        } else {
            Err(RouletteGridSelectionError::UnknownSelection(id))
        }
    }

    /// Returns the raw upstream selection ID.
    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

/// One selection record (the fields of `struct GridSelection` upstream reads).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GridSelection {
    /// `spriteIdOffset`: the wheel-icon sprite this selection hides; `0xFF`
    /// for no selection.
    pub sprite_id_offset: u8,
    /// `baseMultiplier`: 4 for a column, 3 for a row, 12 for a square, `0`
    /// for no selection.
    pub base_multiplier: u8,
    /// `x`: the grid column of the selection's cursor.
    pub x: u8,
    /// `y`: the grid row of the selection's cursor.
    pub y: u8,
    /// `tilemapOffset`.
    pub tilemap_offset: u8,
    /// `flag`: the selection's `F_*` bit (`1 << id`); `0` for no selection.
    pub flag: u32,
    /// `inSelectionFlags`: every `F_*` bit the selection covers.
    pub in_selection_flags: u32,
    /// `flashFlags`: the `F_FLASH_*` bits the selection lights.
    pub flash_flags: u16,
}

// The `F_*` hit flags, each `1 << id` of its selection.
const F_WYNAUT_COL: u32 = 1 << 1;
const F_AZURILL_COL: u32 = 1 << 2;
const F_SKITTY_COL: u32 = 1 << 3;
const F_MAKUHITA_COL: u32 = 1 << 4;
const F_ORANGE_ROW: u32 = 1 << 5;
const F_ORANGE_WYNAUT: u32 = 1 << 6;
const F_ORANGE_AZURILL: u32 = 1 << 7;
const F_ORANGE_SKITTY: u32 = 1 << 8;
const F_ORANGE_MAKUHITA: u32 = 1 << 9;
const F_GREEN_ROW: u32 = 1 << 10;
const F_GREEN_WYNAUT: u32 = 1 << 11;
const F_GREEN_AZURILL: u32 = 1 << 12;
const F_GREEN_SKITTY: u32 = 1 << 13;
const F_GREEN_MAKUHITA: u32 = 1 << 14;
const F_PURPLE_ROW: u32 = 1 << 15;
const F_PURPLE_WYNAUT: u32 = 1 << 16;
const F_PURPLE_AZURILL: u32 = 1 << 17;
const F_PURPLE_SKITTY: u32 = 1 << 18;
const F_PURPLE_MAKUHITA: u32 = 1 << 19;

// The `F_FLASH_*` wheel-flash bits, in wheel-slot order.
const F_FLASH_COLOR_O_WYNAUT: u16 = 1 << 0;
const F_FLASH_COLOR_G_AZURILL: u16 = 1 << 1;
const F_FLASH_COLOR_P_SKITTY: u16 = 1 << 2;
const F_FLASH_COLOR_O_MAKUHITA: u16 = 1 << 3;
const F_FLASH_COLOR_G_WYNAUT: u16 = 1 << 4;
const F_FLASH_COLOR_P_AZURILL: u16 = 1 << 5;
const F_FLASH_COLOR_O_SKITTY: u16 = 1 << 6;
const F_FLASH_COLOR_G_MAKUHITA: u16 = 1 << 7;
const F_FLASH_COLOR_P_WYNAUT: u16 = 1 << 8;
const F_FLASH_COLOR_O_AZURILL: u16 = 1 << 9;
const F_FLASH_COLOR_G_SKITTY: u16 = 1 << 10;
const F_FLASH_COLOR_P_MAKUHITA: u16 = 1 << 11;
// `FLASH_ICON` is `NUM_ROULETTE_SLOTS + 1`, so bit 13; a column also lights
// the next two icon bits.
const F_FLASH_ICON: u16 = 1 << 13;
const F_FLASH_COLUMN: u16 = 1 << 13 | 1 << 14 | 1 << 15;

const fn record(
    sprite_id_offset: u8,
    base_multiplier: u8,
    x: u8,
    y: u8,
    tilemap_offset: u8,
    flag: u32,
    in_selection_flags: u32,
    flash_flags: u16,
) -> GridSelection {
    GridSelection {
        sprite_id_offset,
        base_multiplier,
        x,
        y,
        tilemap_offset,
        flag,
        in_selection_flags,
        flash_flags,
    }
}

/// `sGridSelections`, indexed by selection ID.
const GRID_SELECTIONS: [GridSelection; GRID_SELECTION_COUNT] = [
    // SELECTION_NONE
    record(0xFF, 0, 7, 7, 0, 0, 0, 0),
    // COL_WYNAUT
    record(
        12,
        COLUMN_BASE_MULTIPLIER,
        17,
        7,
        0,
        F_WYNAUT_COL,
        F_WYNAUT_COL | F_ORANGE_WYNAUT | F_GREEN_WYNAUT | F_PURPLE_WYNAUT,
        F_FLASH_COLUMN,
    ),
    // COL_AZURILL
    record(
        13,
        COLUMN_BASE_MULTIPLIER,
        20,
        7,
        0,
        F_AZURILL_COL,
        F_AZURILL_COL | F_ORANGE_AZURILL | F_GREEN_AZURILL | F_PURPLE_AZURILL,
        F_FLASH_COLUMN,
    ),
    // COL_SKITTY
    record(
        14,
        COLUMN_BASE_MULTIPLIER,
        23,
        7,
        0,
        F_SKITTY_COL,
        F_SKITTY_COL | F_ORANGE_SKITTY | F_GREEN_SKITTY | F_PURPLE_SKITTY,
        F_FLASH_COLUMN,
    ),
    // COL_MAKUHITA
    record(
        15,
        COLUMN_BASE_MULTIPLIER,
        26,
        7,
        0,
        F_MAKUHITA_COL,
        F_MAKUHITA_COL | F_ORANGE_MAKUHITA | F_GREEN_MAKUHITA | F_PURPLE_MAKUHITA,
        F_FLASH_COLUMN,
    ),
    // ROW_ORANGE
    record(
        16,
        ROW_BASE_MULTIPLIER,
        14,
        10,
        12,
        F_ORANGE_ROW,
        F_ORANGE_ROW | F_ORANGE_WYNAUT | F_ORANGE_AZURILL | F_ORANGE_SKITTY | F_ORANGE_MAKUHITA,
        F_FLASH_COLOR_O_WYNAUT
            | F_FLASH_COLOR_O_AZURILL
            | F_FLASH_COLOR_O_SKITTY
            | F_FLASH_COLOR_O_MAKUHITA,
    ),
    // SQU_ORANGE_WYNAUT
    record(
        0,
        SQUARE_BASE_MULTIPLIER,
        17,
        10,
        3,
        F_ORANGE_WYNAUT,
        F_ORANGE_WYNAUT,
        F_FLASH_ICON | F_FLASH_COLOR_O_WYNAUT,
    ),
    // SQU_ORANGE_AZURILL
    record(
        9,
        SQUARE_BASE_MULTIPLIER,
        20,
        10,
        3,
        F_ORANGE_AZURILL,
        F_ORANGE_AZURILL,
        F_FLASH_ICON | F_FLASH_COLOR_O_AZURILL,
    ),
    // SQU_ORANGE_SKITTY
    record(
        6,
        SQUARE_BASE_MULTIPLIER,
        23,
        10,
        3,
        F_ORANGE_SKITTY,
        F_ORANGE_SKITTY,
        F_FLASH_ICON | F_FLASH_COLOR_O_SKITTY,
    ),
    // SQU_ORANGE_MAKUHITA
    record(
        3,
        SQUARE_BASE_MULTIPLIER,
        26,
        10,
        3,
        F_ORANGE_MAKUHITA,
        F_ORANGE_MAKUHITA,
        F_FLASH_ICON | F_FLASH_COLOR_O_MAKUHITA,
    ),
    // ROW_GREEN
    record(
        17,
        ROW_BASE_MULTIPLIER,
        14,
        13,
        15,
        F_GREEN_ROW,
        F_GREEN_ROW | F_GREEN_WYNAUT | F_GREEN_AZURILL | F_GREEN_SKITTY | F_GREEN_MAKUHITA,
        F_FLASH_COLOR_G_WYNAUT
            | F_FLASH_COLOR_G_AZURILL
            | F_FLASH_COLOR_G_SKITTY
            | F_FLASH_COLOR_G_MAKUHITA,
    ),
    // SQU_GREEN_WYNAUT
    record(
        4,
        SQUARE_BASE_MULTIPLIER,
        17,
        13,
        6,
        F_GREEN_WYNAUT,
        F_GREEN_WYNAUT,
        F_FLASH_ICON | F_FLASH_COLOR_G_WYNAUT,
    ),
    // SQU_GREEN_AZURILL
    record(
        1,
        SQUARE_BASE_MULTIPLIER,
        20,
        13,
        6,
        F_GREEN_AZURILL,
        F_GREEN_AZURILL,
        F_FLASH_ICON | F_FLASH_COLOR_G_AZURILL,
    ),
    // SQU_GREEN_SKITTY
    record(
        10,
        SQUARE_BASE_MULTIPLIER,
        23,
        13,
        6,
        F_GREEN_SKITTY,
        F_GREEN_SKITTY,
        F_FLASH_ICON | F_FLASH_COLOR_G_SKITTY,
    ),
    // SQU_GREEN_MAKUHITA
    record(
        7,
        SQUARE_BASE_MULTIPLIER,
        26,
        13,
        6,
        F_GREEN_MAKUHITA,
        F_GREEN_MAKUHITA,
        F_FLASH_ICON | F_FLASH_COLOR_G_MAKUHITA,
    ),
    // ROW_PURPLE
    record(
        18,
        ROW_BASE_MULTIPLIER,
        14,
        16,
        18,
        F_PURPLE_ROW,
        F_PURPLE_ROW | F_PURPLE_WYNAUT | F_PURPLE_AZURILL | F_PURPLE_SKITTY | F_PURPLE_MAKUHITA,
        F_FLASH_COLOR_P_WYNAUT
            | F_FLASH_COLOR_P_AZURILL
            | F_FLASH_COLOR_P_SKITTY
            | F_FLASH_COLOR_P_MAKUHITA,
    ),
    // SQU_PURPLE_WYNAUT
    record(
        8,
        SQUARE_BASE_MULTIPLIER,
        17,
        16,
        9,
        F_PURPLE_WYNAUT,
        F_PURPLE_WYNAUT,
        F_FLASH_ICON | F_FLASH_COLOR_P_WYNAUT,
    ),
    // SQU_PURPLE_AZURILL
    record(
        5,
        SQUARE_BASE_MULTIPLIER,
        20,
        16,
        9,
        F_PURPLE_AZURILL,
        F_PURPLE_AZURILL,
        F_FLASH_ICON | F_FLASH_COLOR_P_AZURILL,
    ),
    // SQU_PURPLE_SKITTY
    record(
        2,
        SQUARE_BASE_MULTIPLIER,
        23,
        16,
        9,
        F_PURPLE_SKITTY,
        F_PURPLE_SKITTY,
        F_FLASH_ICON | F_FLASH_COLOR_P_SKITTY,
    ),
    // SQU_PURPLE_MAKUHITA
    record(
        11,
        SQUARE_BASE_MULTIPLIER,
        26,
        16,
        9,
        F_PURPLE_MAKUHITA,
        F_PURPLE_MAKUHITA,
        F_FLASH_ICON | F_FLASH_COLOR_P_MAKUHITA,
    ),
];

/// Returns the record of `id`.
#[must_use]
pub const fn grid_selection(id: GridSelectionId) -> GridSelection {
    GRID_SELECTIONS[id.value() as usize]
}

/// Returns every selection record, indexed by selection ID.
#[must_use]
pub const fn grid_selections() -> &'static [GridSelection; GRID_SELECTION_COUNT] {
    &GRID_SELECTIONS
}

/// Returns the record of the selection with raw ID `id`.
///
/// # Errors
///
/// Returns [`RouletteGridSelectionError::UnknownSelection`] when `id` is not
/// below [`GRID_SELECTION_COUNT`].
pub fn grid_selection_at(id: u8) -> Result<GridSelection, RouletteGridSelectionError> {
    GridSelectionId::new(id).map(grid_selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the fixture, written out by hand from `src/roulette.c` and
    /// not derived from the table under test.
    type Row = (u8, u8, u8, u8, u8, u32, u32, u16);

    // (sprite offset, base multiplier, x, y, tilemap offset, flag,
    // in-selection flags, flash flags), indexed by selection ID. A flag is
    // `1 << id`; a column covers its bit plus the same column in each color
    // row, and a row covers its bit plus its four squares.
    const EXPECTED: [Row; GRID_SELECTION_COUNT] = [
        (0xFF, 0, 7, 7, 0, 0, 0, 0),                     // none
        (12, 4, 17, 7, 0, 0x2, 0x1_0842, 0xE000),        // col Wynaut
        (13, 4, 20, 7, 0, 0x4, 0x2_1084, 0xE000),        // col Azurill
        (14, 4, 23, 7, 0, 0x8, 0x4_2108, 0xE000),        // col Skitty
        (15, 4, 26, 7, 0, 0x10, 0x8_4210, 0xE000),       // col Makuhita
        (16, 3, 14, 10, 12, 0x20, 0x3E0, 0x0249),        // row orange
        (0, 12, 17, 10, 3, 0x40, 0x40, 0x2001),          // orange Wynaut
        (9, 12, 20, 10, 3, 0x80, 0x80, 0x2200),          // orange Azurill
        (6, 12, 23, 10, 3, 0x100, 0x100, 0x2040),        // orange Skitty
        (3, 12, 26, 10, 3, 0x200, 0x200, 0x2008),        // orange Makuhita
        (17, 3, 14, 13, 15, 0x400, 0x7C00, 0x0492),      // row green
        (4, 12, 17, 13, 6, 0x800, 0x800, 0x2010),        // green Wynaut
        (1, 12, 20, 13, 6, 0x1000, 0x1000, 0x2002),      // green Azurill
        (10, 12, 23, 13, 6, 0x2000, 0x2000, 0x2400),     // green Skitty
        (7, 12, 26, 13, 6, 0x4000, 0x4000, 0x2080),      // green Makuhita
        (18, 3, 14, 16, 18, 0x8000, 0xF_8000, 0x0924),   // row purple
        (8, 12, 17, 16, 9, 0x1_0000, 0x1_0000, 0x2100),  // purple Wynaut
        (5, 12, 20, 16, 9, 0x2_0000, 0x2_0000, 0x2020),  // purple Azurill
        (2, 12, 23, 16, 9, 0x4_0000, 0x4_0000, 0x2004),  // purple Skitty
        (11, 12, 26, 16, 9, 0x8_0000, 0x8_0000, 0x2800), // purple Makuhita
    ];

    fn raw(record: &GridSelection) -> Row {
        (
            record.sprite_id_offset,
            record.base_multiplier,
            record.x,
            record.y,
            record.tilemap_offset,
            record.flag,
            record.in_selection_flags,
            record.flash_flags,
        )
    }

    fn raws(rows: &[GridSelection; GRID_SELECTION_COUNT]) -> [Row; GRID_SELECTION_COUNT] {
        rows.each_ref().map(raw)
    }

    #[test]
    fn every_record_is_pinned_by_id() {
        assert_eq!(raws(grid_selections()), EXPECTED);
        for (id, expected) in EXPECTED.iter().enumerate() {
            let id = u8::try_from(id).unwrap();
            let row = grid_selection_at(id).unwrap();
            assert_eq!(raw(&row), *expected, "id {id}");
            assert_eq!(
                grid_selection(GridSelectionId::new(id).unwrap()),
                row,
                "id {id}"
            );
        }
    }

    #[test]
    fn each_field_is_pinned_independently() {
        let none = grid_selection_at(0).unwrap();
        assert_eq!(none.sprite_id_offset, 0xFF);
        assert_eq!(none.base_multiplier, 0);
        assert_eq!((none.x, none.y), (7, 7));
        assert_eq!(none.tilemap_offset, 0);
        assert_eq!(none.flag, 0);
        assert_eq!(none.in_selection_flags, 0);
        assert_eq!(none.flash_flags, 0);

        let wynaut = grid_selection_at(1).unwrap();
        assert_eq!(wynaut.sprite_id_offset, 12);
        assert_eq!(wynaut.tilemap_offset, 0);
        assert_eq!((wynaut.x, wynaut.y), (17, 7));

        // The only sprite offset of 0 and the largest of the squares.
        assert_eq!(grid_selection_at(6).unwrap().sprite_id_offset, 0);
        assert_eq!(grid_selection_at(15).unwrap().tilemap_offset, 18);
        assert_eq!(grid_selection_at(19).unwrap().sprite_id_offset, 11);
        assert_eq!(grid_selection_at(19).unwrap().y, 16);
    }

    #[test]
    fn selection_ids_are_the_upstream_numbering() {
        // COL_* 1 to 4; ROW_ORANGE 5, ROW_GREEN 10, ROW_PURPLE 15; a square is
        // its row plus its column.
        for column in 1_u8..=4 {
            assert_eq!(grid_selection_at(column).unwrap().base_multiplier, 4);
        }
        for row in [5_u8, 10, 15] {
            assert_eq!(grid_selection_at(row).unwrap().base_multiplier, 3);
            for column in 1_u8..=4 {
                assert_eq!(grid_selection_at(row + column).unwrap().base_multiplier, 12);
            }
        }
    }

    #[test]
    fn column_row_and_square_multipliers_differ() {
        assert_eq!(COLUMN_BASE_MULTIPLIER, 4);
        assert_eq!(ROW_BASE_MULTIPLIER, 3);
        assert_eq!(SQUARE_BASE_MULTIPLIER, 12);
        let multipliers: Vec<u8> = grid_selections()
            .iter()
            .map(|r| r.base_multiplier)
            .collect();
        assert_eq!(multipliers.iter().filter(|&&m| m == 4).count(), 4);
        assert_eq!(multipliers.iter().filter(|&&m| m == 3).count(), 3);
        assert_eq!(multipliers.iter().filter(|&&m| m == 12).count(), 12);
        assert_eq!(multipliers.iter().filter(|&&m| m == 0).count(), 1);
    }

    #[test]
    fn hit_flag_is_the_bit_of_the_id() {
        assert_eq!(grid_selections()[0].flag, 0);
        for (id, row) in grid_selections().iter().enumerate().skip(1) {
            assert_eq!(row.flag, 1 << id, "id {id}");
            assert_ne!(row.in_selection_flags & row.flag, 0, "id {id}");
        }
    }

    #[test]
    fn membership_masks_cover_the_right_squares() {
        let rows = grid_selections();
        // A square covers only itself.
        for id in (6..=9).chain(11..=14).chain(16..=19) {
            assert_eq!(rows[id].in_selection_flags, 1 << id, "id {id}");
        }
        // A row covers itself and its four squares.
        for row in [5_usize, 10, 15] {
            let mask = (0..=4).fold(0_u32, |mask, offset| mask | 1 << (row + offset));
            assert_eq!(rows[row].in_selection_flags, mask, "row {row}");
        }
        // A column covers itself and the same column of each color row.
        for column in 1_usize..=4 {
            let mask = [0_usize, 5, 10, 15]
                .iter()
                .fold(0_u32, |mask, row| mask | 1 << (row + column));
            assert_eq!(rows[column].in_selection_flags, mask, "column {column}");
        }
        // Every square is in exactly one row and one column.
        for square in (6_usize..=9).chain(11..=14).chain(16..=19) {
            let hits = rows
                .iter()
                .filter(|row| row.in_selection_flags & (1 << square) != 0)
                .count();
            assert_eq!(hits, 3, "square {square}");
        }
    }

    #[test]
    fn flash_masks_are_pinned() {
        let rows = grid_selections();
        // A column lights the three icon bits and no wheel-slot bit.
        for column in 1..=4 {
            assert_eq!(rows[column].flash_flags, 0xE000);
        }
        // A square lights the icon bit and its own wheel slot.
        for square in (6..=9).chain(11..=14).chain(16..=19) {
            assert_eq!(rows[square].flash_flags & 0x2000, 0x2000);
            assert_eq!((rows[square].flash_flags & 0x0FFF).count_ones(), 1);
            assert_eq!(rows[square].flash_flags & 0xD000, 0);
        }
        // A row lights its four wheel slots and no icon bit.
        for row in [5, 10, 15] {
            assert_eq!(rows[row].flash_flags & 0xF000, 0);
            assert_eq!(rows[row].flash_flags.count_ones(), 4);
        }
        // The three row masks partition the twelve wheel-slot bits.
        assert_eq!(
            rows[5].flash_flags | rows[10].flash_flags | rows[15].flash_flags,
            0x0FFF
        );
        assert_eq!(rows[5].flash_flags & rows[10].flash_flags, 0);
        assert_eq!(rows[10].flash_flags & rows[15].flash_flags, 0);
        assert_eq!(rows[5].flash_flags & rows[15].flash_flags, 0);
        // The no-selection record lights nothing.
        assert_eq!(rows[0].flash_flags, 0);
    }

    #[test]
    fn flash_wheel_slots_agree_with_the_wheel_order() {
        // A square's wheel-slot flash bit is its wheel slot's index.
        for (slot_index, slot) in crate::roulette_slots::wheel_slots().iter().enumerate() {
            let id = usize::from(slot.grid_square.value());
            assert_eq!(
                grid_selections()[id].flash_flags & 0x0FFF,
                1 << slot_index,
                "slot {slot_index}"
            );
            assert_eq!(grid_selections()[id].flag, slot.flag, "slot {slot_index}");
        }
    }

    #[test]
    fn mutating_the_real_table_is_caught_by_the_fixture() {
        let real = *grid_selections();
        assert_eq!(raws(&real), EXPECTED);

        let mut swapped = real;
        swapped.swap(6, 7);
        assert_ne!(raws(&swapped), EXPECTED);

        let mut multiplier = real;
        multiplier[1].base_multiplier = 3;
        assert_ne!(raws(&multiplier), EXPECTED);

        let mut flash = real;
        flash[19].flash_flags ^= 1;
        assert_ne!(raws(&flash), EXPECTED);

        let mut membership = real;
        membership[5].in_selection_flags ^= 1 << 9;
        assert_ne!(raws(&membership), EXPECTED);
    }

    #[test]
    fn ids_at_or_past_the_count_are_refused() {
        assert_eq!(GridSelectionId::new(19).map(GridSelectionId::value), Ok(19));
        for id in [20, 21, 0x7F, 0xFF, u8::MAX] {
            assert_eq!(
                GridSelectionId::new(id),
                Err(RouletteGridSelectionError::UnknownSelection(id))
            );
            assert_eq!(
                grid_selection_at(id),
                Err(RouletteGridSelectionError::UnknownSelection(id))
            );
        }
        assert_eq!(GridSelectionId::NONE.value(), 0);
        assert_eq!(grid_selection(GridSelectionId::NONE), grid_selections()[0]);
    }

    #[test]
    fn errors_name_the_offending_value() {
        assert!(RouletteGridSelectionError::UnknownSelection(77)
            .to_string()
            .contains("77"));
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

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_numeric_fields() {
        let source = upstream_file("src/roulette.c");
        let start = source
            .find("static const struct GridSelection sGridSelections[")
            .expect("sGridSelections not found");
        let body = &source[start..];
        let body = &body[..body.find("\n};").expect("end of sGridSelections")];

        let numbers = |name: &str| -> Vec<u8> {
            body.lines()
                .filter_map(|line| {
                    let rest = line.trim().strip_prefix(name)?;
                    let value = rest.trim_start_matches([' ', '=']).trim_end_matches(',');
                    Some(match value.strip_prefix("0x") {
                        Some(hex) => u8::from_str_radix(hex, 16).unwrap(),
                        None => value.parse().unwrap(),
                    })
                })
                .collect()
        };
        let sprites = numbers(".spriteIdOffset");
        let xs = numbers(".x");
        let ys = numbers(".y");
        let tilemaps = numbers(".tilemapOffset");
        for values in [&sprites, &xs, &ys, &tilemaps] {
            assert_eq!(values.len(), GRID_SELECTION_COUNT);
        }
        for (id, row) in grid_selections().iter().enumerate() {
            assert_eq!(row.sprite_id_offset, sprites[id], "sprite {id}");
            assert_eq!(row.x, xs[id], "x {id}");
            assert_eq!(row.y, ys[id], "y {id}");
            assert_eq!(row.tilemap_offset, tilemaps[id], "tilemap {id}");
        }
    }
}
