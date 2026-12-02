//! The elevator window-light metatiles (`gTileset_BattleFrontier`) and the
//! number of light-stage advances a trip makes.
//!
//! Source: `sElevatorWindowTiles_Ascending` and `sElevatorWindowTiles_Descending`
//! (`src/field_specials.c:1709-1745`), each three window rows by three light
//! stages of `METATILE_BattleFrontier_Elevator_*` ids
//! (`include/constants/metatile_labels.h:17-25`), and `sElevatorLightCycles`
//! (`src/field_specials.c:1915-1926`). The only consumer is
//! `Task_MoveElevatorWindowLights` (`src/field_specials.c:1929-1962`).
//!
//! A stage index is a position in the upstream table, not the order the
//! stages are shown in: the task increments its move counter before it picks
//! `counter % 3`, so the first stage drawn is index `1`, and index `0` is
//! drawn on every third advance. The descending table swaps stages `1` and
//! `2` of the ascending one and nothing else. Rows are indexed from `0`, the
//! top of the window first, and every lookup refuses an index outside the
//! tables instead of clamping it.
//!
//! This is data only. The elevator tasks, their timing, sound, movement, the
//! metatile writes and the floor selection (including the clamp of the floor
//! delta to `0..=8` that `MoveElevator` applies before this lookup) are not
//! ported here.

use std::error::Error;
use std::fmt;

/// The number of window rows in the elevator (`ELEVATOR_WINDOW_HEIGHT`).
pub const WINDOW_ROW_COUNT: usize = 3;

/// The number of light stages in each window row (`ELEVATOR_LIGHT_STAGES`).
pub const LIGHT_STAGE_COUNT: usize = 3;

/// The number of floor deltas `sElevatorLightCycles` has an entry for
/// (`MAX_ELEVATOR_TRIP`).
pub const FLOOR_DELTA_COUNT: usize = 9;

/// A failed lookup in the elevator window-light data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElevatorWindowLightError {
    /// The row index is not below [`WINDOW_ROW_COUNT`].
    UnknownRow(usize),
    /// The stage index is not below [`LIGHT_STAGE_COUNT`].
    UnknownStage(usize),
    /// The floor delta is not below [`FLOOR_DELTA_COUNT`].
    UnknownFloorDelta(usize),
}

impl fmt::Display for ElevatorWindowLightError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownRow(row) => write!(
                f,
                "unknown elevator window row `{row}` (there are {WINDOW_ROW_COUNT})"
            ),
            Self::UnknownStage(stage) => write!(
                f,
                "unknown elevator light stage `{stage}` (there are {LIGHT_STAGE_COUNT})"
            ),
            Self::UnknownFloorDelta(delta) => write!(
                f,
                "unknown elevator floor delta `{delta}` (there are {FLOOR_DELTA_COUNT})"
            ),
        }
    }
}

impl Error for ElevatorWindowLightError {}

/// Which way the elevator travels, and so which light table it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElevatorDirection {
    /// `sElevatorWindowTiles_Ascending`.
    Ascending,
    /// `sElevatorWindowTiles_Descending`.
    Descending,
}

/// One window row: its metatile id at each light stage, in upstream table order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowLightRow {
    stages: [u16; LIGHT_STAGE_COUNT],
}

impl WindowLightRow {
    /// Returns the raw metatile ids of this row, stage `0` first, each in
    /// `0x329..=0x33B`.
    #[must_use]
    pub const fn stages(self) -> [u16; LIGHT_STAGE_COUNT] {
        self.stages
    }

    /// Returns the raw metatile id this row shows at `stage`.
    ///
    /// # Errors
    ///
    /// Returns [`ElevatorWindowLightError::UnknownStage`] when `stage` is not
    /// below [`LIGHT_STAGE_COUNT`].
    pub fn metatile(self, stage: usize) -> Result<u16, ElevatorWindowLightError> {
        self.stages
            .get(stage)
            .copied()
            .ok_or(ElevatorWindowLightError::UnknownStage(stage))
    }
}

const ASCENDING: [WindowLightRow; WINDOW_ROW_COUNT] = [
    WindowLightRow {
        stages: [0x329, 0x32A, 0x32B],
    },
    WindowLightRow {
        stages: [0x331, 0x332, 0x333],
    },
    WindowLightRow {
        stages: [0x339, 0x33A, 0x33B],
    },
];

const DESCENDING: [WindowLightRow; WINDOW_ROW_COUNT] = [
    WindowLightRow {
        stages: [0x329, 0x32B, 0x32A],
    },
    WindowLightRow {
        stages: [0x331, 0x333, 0x332],
    },
    WindowLightRow {
        stages: [0x339, 0x33B, 0x33A],
    },
];

/// Total light-stage advances per floor delta, indexed by the delta.
const LIGHT_CYCLES: [u8; FLOOR_DELTA_COUNT] = [3, 6, 9, 12, 15, 18, 21, 24, 27];

/// Returns the [`WINDOW_ROW_COUNT`] rows of `direction`'s table, top row first.
#[must_use]
pub const fn window_light_rows(
    direction: ElevatorDirection,
) -> &'static [WindowLightRow; WINDOW_ROW_COUNT] {
    match direction {
        ElevatorDirection::Ascending => &ASCENDING,
        ElevatorDirection::Descending => &DESCENDING,
    }
}

/// Returns the row at `row` of `direction`'s table, where `0` is the top row.
///
/// # Errors
///
/// Returns [`ElevatorWindowLightError::UnknownRow`] when `row` is not below
/// [`WINDOW_ROW_COUNT`].
pub fn window_light_row(
    direction: ElevatorDirection,
    row: usize,
) -> Result<WindowLightRow, ElevatorWindowLightError> {
    window_light_rows(direction)
        .get(row)
        .copied()
        .ok_or(ElevatorWindowLightError::UnknownRow(row))
}

/// Returns the raw metatile id at `row` and `stage` of `direction`'s table.
///
/// # Errors
///
/// Returns [`ElevatorWindowLightError::UnknownRow`] when `row` is not below
/// [`WINDOW_ROW_COUNT`], else [`ElevatorWindowLightError::UnknownStage`] when
/// `stage` is not below [`LIGHT_STAGE_COUNT`].
pub fn window_light_metatile(
    direction: ElevatorDirection,
    row: usize,
    stage: usize,
) -> Result<u16, ElevatorWindowLightError> {
    window_light_row(direction, row)?.metatile(stage)
}

/// Returns the total light-stage advances for a trip of `floor_delta` floors
/// (`sElevatorLightCycles[floor_delta]`): `3 * (floor_delta + 1)`, so a delta
/// of `0` is still `3`.
///
/// # Errors
///
/// Returns [`ElevatorWindowLightError::UnknownFloorDelta`] when `floor_delta`
/// is not below [`FLOOR_DELTA_COUNT`].
pub fn light_cycle_count(floor_delta: usize) -> Result<u8, ElevatorWindowLightError> {
    LIGHT_CYCLES
        .get(floor_delta)
        .copied()
        .ok_or(ElevatorWindowLightError::UnknownFloorDelta(floor_delta))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRECTIONS: [ElevatorDirection; 2] =
        [ElevatorDirection::Ascending, ElevatorDirection::Descending];

    /// Read independently of the tables from `src/field_specials.c:1709-1745`
    /// and `include/constants/metatile_labels.h:17-25`.
    const EXPECTED_ASCENDING: [[u16; LIGHT_STAGE_COUNT]; WINDOW_ROW_COUNT] = [
        [0x329, 0x32A, 0x32B],
        [0x331, 0x332, 0x333],
        [0x339, 0x33A, 0x33B],
    ];
    const EXPECTED_DESCENDING: [[u16; LIGHT_STAGE_COUNT]; WINDOW_ROW_COUNT] = [
        [0x329, 0x32B, 0x32A],
        [0x331, 0x333, 0x332],
        [0x339, 0x33B, 0x33A],
    ];
    /// Read independently of `LIGHT_CYCLES` from `src/field_specials.c:1915`.
    const EXPECTED_CYCLES: [u8; FLOOR_DELTA_COUNT] = [3, 6, 9, 12, 15, 18, 21, 24, 27];

    fn expected(direction: ElevatorDirection) -> [[u16; LIGHT_STAGE_COUNT]; WINDOW_ROW_COUNT] {
        match direction {
            ElevatorDirection::Ascending => EXPECTED_ASCENDING,
            ElevatorDirection::Descending => EXPECTED_DESCENDING,
        }
    }

    #[test]
    fn every_row_and_stage_is_pinned() {
        for direction in DIRECTIONS {
            for (row, stages) in expected(direction).into_iter().enumerate() {
                assert_eq!(
                    window_light_row(direction, row).unwrap().stages(),
                    stages,
                    "{direction:?} row {row}"
                );
                for (stage, metatile) in stages.into_iter().enumerate() {
                    assert_eq!(
                        window_light_metatile(direction, row, stage),
                        Ok(metatile),
                        "{direction:?} row {row} stage {stage}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_row_list_matches_the_lookup() {
        for direction in DIRECTIONS {
            assert_eq!(window_light_rows(direction).len(), WINDOW_ROW_COUNT);
            for (row, light_row) in window_light_rows(direction).iter().enumerate() {
                assert_eq!(window_light_row(direction, row), Ok(*light_row));
            }
        }
    }

    #[test]
    fn descending_swaps_only_stages_one_and_two() {
        for row in 0..WINDOW_ROW_COUNT {
            let up = window_light_row(ElevatorDirection::Ascending, row)
                .unwrap()
                .stages();
            let down = window_light_row(ElevatorDirection::Descending, row)
                .unwrap()
                .stages();
            assert_eq!([down[0], down[1], down[2]], [up[0], up[2], up[1]]);
        }
    }

    #[test]
    fn every_floor_delta_is_pinned() {
        for (delta, cycles) in EXPECTED_CYCLES.into_iter().enumerate() {
            assert_eq!(light_cycle_count(delta), Ok(cycles), "floor delta {delta}");
        }
    }

    #[test]
    fn a_floor_delta_of_zero_still_advances_three_times() {
        assert_eq!(light_cycle_count(0), Ok(3));
    }

    #[test]
    fn an_invalid_floor_delta_is_refused() {
        for delta in [FLOOR_DELTA_COUNT, usize::MAX] {
            assert_eq!(
                light_cycle_count(delta),
                Err(ElevatorWindowLightError::UnknownFloorDelta(delta))
            );
        }
    }

    #[test]
    fn an_invalid_row_is_refused() {
        for direction in DIRECTIONS {
            for row in [WINDOW_ROW_COUNT, usize::MAX] {
                let error = ElevatorWindowLightError::UnknownRow(row);
                assert_eq!(window_light_row(direction, row), Err(error));
                assert_eq!(window_light_metatile(direction, row, 0), Err(error));
            }
        }
    }

    #[test]
    fn an_invalid_stage_is_refused() {
        for direction in DIRECTIONS {
            for stage in [LIGHT_STAGE_COUNT, usize::MAX] {
                assert_eq!(
                    window_light_metatile(direction, 0, stage),
                    Err(ElevatorWindowLightError::UnknownStage(stage))
                );
                assert_eq!(
                    window_light_row(direction, 0).unwrap().metatile(stage),
                    Err(ElevatorWindowLightError::UnknownStage(stage))
                );
            }
        }
    }

    #[test]
    fn a_bad_row_is_reported_before_a_bad_stage() {
        assert_eq!(
            window_light_metatile(ElevatorDirection::Ascending, WINDOW_ROW_COUNT, usize::MAX),
            Err(ElevatorWindowLightError::UnknownRow(WINDOW_ROW_COUNT))
        );
    }

    #[test]
    fn the_error_names_the_offending_index() {
        assert!(ElevatorWindowLightError::UnknownRow(7)
            .to_string()
            .contains('7'));
        assert!(ElevatorWindowLightError::UnknownStage(8)
            .to_string()
            .contains('8'));
        assert!(ElevatorWindowLightError::UnknownFloorDelta(9)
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

    /// The comma-separated entries of an initializer, braces ignored.
    fn entries(initializer: &str) -> Vec<&str> {
        initializer
            .split([',', '{', '}'])
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .collect()
    }

    fn define_value(source: &str, name: &str) -> usize {
        source
            .lines()
            .find(|line| line.split_whitespace().take(2).eq(["#define", name]))
            .and_then(|line| line.split_whitespace().nth(2))
            .unwrap_or_else(|| panic!("`#define {name}` not found"))
            .parse()
            .unwrap()
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_tables() {
        let source = upstream_file("src/field_specials.c");
        let labels = upstream_file("include/constants/metatile_labels.h");

        assert_eq!(
            define_value(&source, "ELEVATOR_WINDOW_HEIGHT"),
            WINDOW_ROW_COUNT
        );
        assert_eq!(
            define_value(&source, "ELEVATOR_LIGHT_STAGES"),
            LIGHT_STAGE_COUNT
        );
        assert_eq!(
            define_value(&source, "MAX_ELEVATOR_TRIP"),
            FLOOR_DELTA_COUNT
        );

        let label_value = |name: &str| -> u16 {
            let line = labels
                .lines()
                .find(|line| line.split_whitespace().nth(1) == Some(name))
                .unwrap_or_else(|| panic!("`{name}` not found in metatile_labels.h"));
            let value = line.split_whitespace().nth(2).unwrap();
            u16::from_str_radix(value.trim_start_matches("0x"), 16).unwrap()
        };

        for (direction, table) in [
            (
                ElevatorDirection::Ascending,
                "static const u16 sElevatorWindowTiles_Ascending[ELEVATOR_WINDOW_HEIGHT][ELEVATOR_LIGHT_STAGES] =",
            ),
            (
                ElevatorDirection::Descending,
                "static const u16 sElevatorWindowTiles_Descending[ELEVATOR_WINDOW_HEIGHT][ELEVATOR_LIGHT_STAGES] =",
            ),
        ] {
            let metatiles: Vec<u16> = entries(between(&source, table, "};"))
                .into_iter()
                .map(label_value)
                .collect();
            assert_eq!(metatiles.len(), WINDOW_ROW_COUNT * LIGHT_STAGE_COUNT);
            for (row, light_row) in window_light_rows(direction).iter().enumerate() {
                let start = row * LIGHT_STAGE_COUNT;
                assert_eq!(
                    light_row.stages().as_slice(),
                    &metatiles[start..start + LIGHT_STAGE_COUNT],
                    "{direction:?} row {row}"
                );
            }
        }

        let cycles: Vec<u8> = entries(between(
            &source,
            "static const u8 sElevatorLightCycles[MAX_ELEVATOR_TRIP] =",
            "};",
        ))
        .into_iter()
        .map(|value| value.parse().unwrap())
        .collect();
        assert_eq!(cycles, EXPECTED_CYCLES);
        for (delta, count) in cycles.into_iter().enumerate() {
            assert_eq!(light_cycle_count(delta), Ok(count), "floor delta {delta}");
        }
    }
}
