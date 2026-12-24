//! The Berry Blender's arrow layout: where each of the four arrows sits, which
//! player each arrow slot belongs to for a given participant count, and the
//! angle the arrow rests at when the blend begins.
//!
//! Source: `src/berry_blender.c` (`sPlayerArrowQuadrant`, `sPlayerArrowPos`,
//! `sPlayerIdMap`, `sArrowStartPos`, `sArrowStartPosIds`,
//! `sArrowHitRangeStart`, and `NO_PLAYER`).
//!
//! An arrow *slot* is a position on the blender, not a player id. The layout
//! rows are indexed by arrow slot (0 to 3), and [`slot_players`] says which
//! player, if any, occupies each slot: with two participants player 0 sits in
//! slot 1, so slots 0 and 3 are empty. An empty slot is [`None`] here, where
//! upstream stores `NO_PLAYER` (`0xFF`). A lone player reaches these tables
//! with one, two or three NPC opponents, giving two, three or four
//! participants. Every lookup refuses an arrow slot or participant count out
//! of range instead of clamping it. NPC recipes, proximity scoring, NPC
//! behaviour, arrow speed and rotation, graphics and link play are not ported
//! here.

use std::error::Error;
use std::fmt;

/// The number of arrow slots (`BLENDER_MAX_PLAYERS`).
pub const ARROW_SLOT_COUNT: usize = 4;

/// The fewest participants a blend has: the player and one NPC opponent.
pub const MIN_PARTICIPANTS: usize = 2;

/// The most participants a blend has: every arrow slot occupied.
pub const MAX_PARTICIPANTS: usize = ARROW_SLOT_COUNT;

/// One full turn of an arrow (`MAX_ARROW_POS`); angles are `u16`, so a turn
/// wraps at this value.
pub const ARROW_TURN: u32 = 0x1_0000;

/// A failed lookup in the Berry Blender layout tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlenderLayoutError {
    /// The arrow slot is not below [`ARROW_SLOT_COUNT`].
    UnknownArrow(usize),
    /// The participant count is not in
    /// [`MIN_PARTICIPANTS`]`..=`[`MAX_PARTICIPANTS`].
    InvalidParticipantCount(usize),
}

impl fmt::Display for BlenderLayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArrow(arrow) => write!(
                f,
                "unknown Berry Blender arrow slot `{arrow}` (there are {ARROW_SLOT_COUNT})"
            ),
            Self::InvalidParticipantCount(count) => write!(
                f,
                "Berry Blender participant count `{count}` is out of range (a blend has \
                 {MIN_PARTICIPANTS} to {MAX_PARTICIPANTS})"
            ),
        }
    }
}

impl Error for BlenderLayoutError {}

/// The layout of one arrow slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArrowLayout {
    /// The screen quadrant's sign on each axis, as `(x, y)`, each `-1` or `1`
    /// (`sPlayerArrowQuadrant`).
    pub quadrant: (i8, i8),
    /// The arrow's x position (`sPlayerArrowPos` column 0).
    pub x: u8,
    /// The arrow's y position (`sPlayerArrowPos` column 1).
    pub y: u8,
    /// The first value of the arrow's hit range (`sArrowHitRangeStart`).
    pub hit_start: u8,
}

/// `sPlayerArrowQuadrant`, `sPlayerArrowPos` and `sArrowHitRangeStart`,
/// indexed by arrow slot.
const ARROW_LAYOUTS: [ArrowLayout; ARROW_SLOT_COUNT] = [
    ArrowLayout {
        quadrant: (-1, -1),
        x: 72,
        y: 32,
        hit_start: 32,
    },
    ArrowLayout {
        quadrant: (1, -1),
        x: 168,
        y: 32,
        hit_start: 224,
    },
    ArrowLayout {
        quadrant: (-1, 1),
        x: 72,
        y: 128,
        hit_start: 96,
    },
    ArrowLayout {
        quadrant: (1, 1),
        x: 168,
        y: 128,
        hit_start: 160,
    },
];

/// `sPlayerIdMap`, indexed by participant count minus [`MIN_PARTICIPANTS`],
/// then arrow slot. `NO_PLAYER` is [`None`].
const SLOT_PLAYERS: [[Option<u8>; ARROW_SLOT_COUNT]; MAX_PARTICIPANTS - MIN_PARTICIPANTS + 1] = [
    [None, Some(0), Some(1), None],
    [None, Some(0), Some(1), Some(2)],
    [Some(0), Some(1), Some(2), Some(3)],
];

/// `sArrowStartPos`: the angles the arrow can rest at when the blend begins.
/// The order is the upstream one, not increasing: `0`, `0xC000`, `0x4000`,
/// `0x8000`.
///
/// These are settled angles, not the first angle drawn. Upstream drops the
/// arrow in spinning: the fall-in begins `0x5800` (`ARROW_FALL_ROTATION`,
/// `src/berry_blender.c:87`) before the table value (`:1412`), advances while
/// the blender centre grows, and only then is set to the table value
/// (`:1440`). The fall-in is not modelled here; a caller that animates it
/// subtracts the fall rotation itself, wrapping at [`ARROW_TURN`].
pub const ARROW_START_ANGLES: [u16; 4] = [0, 0xC000, 0x4000, 0x8000];

/// `sArrowStartPosIds`, indexed by participant count minus
/// [`MIN_PARTICIPANTS`]: an index into [`ARROW_START_ANGLES`].
const START_ANGLE_INDICES: [usize; MAX_PARTICIPANTS - MIN_PARTICIPANTS + 1] = [1, 1, 0];

/// Validates a participant count and returns its row in the per-count tables.
const fn count_row(participants: usize) -> Result<usize, BlenderLayoutError> {
    if participants >= MIN_PARTICIPANTS && participants <= MAX_PARTICIPANTS {
        Ok(participants - MIN_PARTICIPANTS)
    } else {
        Err(BlenderLayoutError::InvalidParticipantCount(participants))
    }
}

/// Returns the layout row of `arrow`, an arrow slot from `0` to `3`.
///
/// # Errors
///
/// Returns [`BlenderLayoutError::UnknownArrow`] when `arrow` is not below
/// [`ARROW_SLOT_COUNT`].
pub const fn arrow_layout(arrow: usize) -> Result<ArrowLayout, BlenderLayoutError> {
    if arrow < ARROW_SLOT_COUNT {
        Ok(ARROW_LAYOUTS[arrow])
    } else {
        Err(BlenderLayoutError::UnknownArrow(arrow))
    }
}

/// Returns every arrow slot's layout row, in slot order.
#[must_use]
pub const fn arrow_layouts() -> &'static [ArrowLayout; ARROW_SLOT_COUNT] {
    &ARROW_LAYOUTS
}

/// Returns the player in each arrow slot for a blend of `participants`, in
/// slot order; an empty slot is [`None`].
///
/// # Errors
///
/// Returns [`BlenderLayoutError::InvalidParticipantCount`] when `participants`
/// is not in [`MIN_PARTICIPANTS`]`..=`[`MAX_PARTICIPANTS`].
pub const fn slot_players(
    participants: usize,
) -> Result<[Option<u8>; ARROW_SLOT_COUNT], BlenderLayoutError> {
    match count_row(participants) {
        Ok(row) => Ok(SLOT_PLAYERS[row]),
        Err(error) => Err(error),
    }
}

/// Returns the index into [`ARROW_START_ANGLES`] of the angle the arrow rests
/// at when a blend of `participants` begins.
///
/// # Errors
///
/// Returns [`BlenderLayoutError::InvalidParticipantCount`] when `participants`
/// is not in [`MIN_PARTICIPANTS`]`..=`[`MAX_PARTICIPANTS`].
pub const fn initial_arrow_angle_index(participants: usize) -> Result<usize, BlenderLayoutError> {
    match count_row(participants) {
        Ok(row) => Ok(START_ANGLE_INDICES[row]),
        Err(error) => Err(error),
    }
}

/// Returns the angle the arrow rests at when a blend of `participants`
/// begins: the settled angle, after the fall-in that [`ARROW_START_ANGLES`]
/// describes, not the angle the fall-in starts from.
///
/// # Errors
///
/// Returns [`BlenderLayoutError::InvalidParticipantCount`] when `participants`
/// is not in [`MIN_PARTICIPANTS`]`..=`[`MAX_PARTICIPANTS`].
pub const fn initial_arrow_angle(participants: usize) -> Result<u16, BlenderLayoutError> {
    match count_row(participants) {
        Ok(row) => Ok(ARROW_START_ANGLES[START_ANGLE_INDICES[row]]),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows as `(quadrant, x, y, hit_start)`, in arrow-slot order.
    const EXPECTED_ROWS: [((i8, i8), u8, u8, u8); ARROW_SLOT_COUNT] = [
        ((-1, -1), 72, 32, 32),
        ((1, -1), 168, 32, 224),
        ((-1, 1), 72, 128, 96),
        ((1, 1), 168, 128, 160),
    ];

    #[test]
    fn every_arrow_row_is_pinned() {
        for (arrow, &(quadrant, x, y, hit_start)) in EXPECTED_ROWS.iter().enumerate() {
            let expected = ArrowLayout {
                quadrant,
                x,
                y,
                hit_start,
            };
            assert_eq!(arrow_layout(arrow), Ok(expected), "arrow {arrow}");
            assert_eq!(arrow_layouts()[arrow], expected, "arrow {arrow}");
        }
    }

    #[test]
    fn slot_players_for_each_participant_count_are_pinned() {
        assert_eq!(slot_players(2), Ok([None, Some(0), Some(1), None]));
        assert_eq!(slot_players(3), Ok([None, Some(0), Some(1), Some(2)]));
        assert_eq!(slot_players(4), Ok([Some(0), Some(1), Some(2), Some(3)]));
    }

    #[test]
    fn an_arrow_slot_is_not_a_player_id() {
        // With two participants, player zero sits in arrow slot one.
        assert_eq!(slot_players(2).unwrap()[0], None);
        assert_eq!(slot_players(2).unwrap()[1], Some(0));
    }

    #[test]
    fn every_participant_has_exactly_one_slot() {
        for participants in MIN_PARTICIPANTS..=MAX_PARTICIPANTS {
            let map = slot_players(participants).unwrap();
            for player in 0..participants {
                let player = u8::try_from(player).unwrap();
                assert_eq!(
                    map.iter().filter(|slot| **slot == Some(player)).count(),
                    1,
                    "{participants} participants, player {player}"
                );
            }
            assert_eq!(
                map.iter().flatten().count(),
                participants,
                "{participants} participants"
            );
        }
    }

    #[test]
    fn start_angles_keep_the_upstream_order() {
        assert_eq!(ARROW_START_ANGLES, [0, 0xC000, 0x4000, 0x8000]);
        assert_eq!(u32::from(ARROW_START_ANGLES[1]), ARROW_TURN / 4 * 3);
        assert_eq!(u32::from(ARROW_START_ANGLES[2]), ARROW_TURN / 4);
        assert_eq!(u32::from(ARROW_START_ANGLES[3]), ARROW_TURN / 4 * 2);
    }

    #[test]
    fn initial_angles_are_pinned() {
        let indices = [2, 3, 4].map(initial_arrow_angle_index);
        assert_eq!(indices, [Ok(1), Ok(1), Ok(0)]);
        let angles = [2, 3, 4].map(initial_arrow_angle);
        assert_eq!(angles, [Ok(0xC000), Ok(0xC000), Ok(0)]);
    }

    #[test]
    fn an_invalid_arrow_is_refused() {
        assert_eq!(arrow_layout(4), Err(BlenderLayoutError::UnknownArrow(4)));
        assert_eq!(
            arrow_layout(usize::MAX),
            Err(BlenderLayoutError::UnknownArrow(usize::MAX))
        );
        assert!(arrow_layout(ARROW_SLOT_COUNT - 1).is_ok());
    }

    #[test]
    fn an_invalid_participant_count_is_refused() {
        for count in [0, 1, 5, usize::MAX] {
            let error = BlenderLayoutError::InvalidParticipantCount(count);
            assert_eq!(slot_players(count), Err(error), "{count}");
            assert_eq!(initial_arrow_angle_index(count), Err(error), "{count}");
            assert_eq!(initial_arrow_angle(count), Err(error), "{count}");
        }
    }

    #[test]
    fn errors_name_the_offending_value() {
        assert!(BlenderLayoutError::UnknownArrow(7)
            .to_string()
            .contains('7'));
        assert!(BlenderLayoutError::InvalidParticipantCount(9)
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

    /// Parses the rows of a two-dimensional initializer: each `{ ... }` line
    /// becomes its comma-separated cells, with `NO_PLAYER` read as `None`.
    fn parse_rows(body: &str) -> Vec<Vec<Option<i32>>> {
        body.lines()
            .filter_map(|line| {
                let line = line.split("//").next().unwrap();
                let row = line.split('{').nth(1)?.split('}').next()?;
                Some(
                    row.split(',')
                        .map(str::trim)
                        .filter(|cell| !cell.is_empty())
                        .map(|cell| (cell != "NO_PLAYER").then(|| cell.parse().unwrap()))
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_tables() {
        let source = upstream_file("src/berry_blender.c");

        assert!(source.contains("#define BLENDER_MAX_PLAYERS MAX_LINK_PLAYERS"));
        assert!(source.contains("#define NO_PLAYER 0xFF"));
        assert!(source.contains("#define MAX_ARROW_POS 0x10000"));

        let quadrants = parse_rows(between(
            &source,
            "static const s8 sPlayerArrowQuadrant[BLENDER_MAX_PLAYERS][2] =\n{",
            "};",
        ));
        let positions = parse_rows(between(
            &source,
            "static const u8 sPlayerArrowPos[BLENDER_MAX_PLAYERS][2] =\n{",
            "};",
        ));
        let hit_starts = between(
            &source,
            "static const u8 sArrowHitRangeStart[BLENDER_MAX_PLAYERS] = {",
            "};",
        );
        let hit_starts: Vec<i32> = hit_starts
            .split(',')
            .map(str::trim)
            .map(|cell| cell.parse().unwrap())
            .collect();
        assert_eq!(quadrants.len(), ARROW_SLOT_COUNT);
        assert_eq!(positions.len(), ARROW_SLOT_COUNT);
        assert_eq!(hit_starts.len(), ARROW_SLOT_COUNT);
        for arrow in 0..ARROW_SLOT_COUNT {
            let layout = arrow_layout(arrow).unwrap();
            let cell = |rows: &Vec<Vec<Option<i32>>>, column: usize| rows[arrow][column].unwrap();
            assert_eq!(i32::from(layout.quadrant.0), cell(&quadrants, 0), "{arrow}");
            assert_eq!(i32::from(layout.quadrant.1), cell(&quadrants, 1), "{arrow}");
            assert_eq!(i32::from(layout.x), cell(&positions, 0), "{arrow}");
            assert_eq!(i32::from(layout.y), cell(&positions, 1), "{arrow}");
            assert_eq!(i32::from(layout.hit_start), hit_starts[arrow], "{arrow}");
        }

        let map = parse_rows(between(
            &source,
            "static const u8 sPlayerIdMap[BLENDER_MAX_PLAYERS - 1][BLENDER_MAX_PLAYERS] =\n{",
            "};",
        ));
        assert_eq!(map.len(), MAX_PARTICIPANTS - MIN_PARTICIPANTS + 1);
        for participants in MIN_PARTICIPANTS..=MAX_PARTICIPANTS {
            let expected: Vec<Option<i32>> = slot_players(participants)
                .unwrap()
                .iter()
                .map(|player| player.map(i32::from))
                .collect();
            assert_eq!(map[participants - MIN_PARTICIPANTS], expected);
        }

        let angles = between(&source, "static const u16 sArrowStartPos[] = {", "};");
        let angles: Vec<u32> = angles
            .lines()
            .filter_map(|line| {
                let expression = line.split("//").next()?.trim().trim_end_matches(',');
                match expression {
                    "" => None,
                    "0" => Some(0),
                    "MAX_ARROW_POS / 4 * 3" => Some(ARROW_TURN / 4 * 3),
                    "MAX_ARROW_POS / 4" => Some(ARROW_TURN / 4),
                    "MAX_ARROW_POS / 4 * 2" => Some(ARROW_TURN / 4 * 2),
                    other => panic!("unrecognised arrow start `{other}`"),
                }
            })
            .collect();
        assert_eq!(angles, ARROW_START_ANGLES.map(u32::from), "sArrowStartPos");

        let ids = between(
            &source,
            "static const u8 sArrowStartPosIds[BLENDER_MAX_PLAYERS - 1] = {",
            "};",
        );
        let ids: Vec<usize> = ids
            .split(',')
            .map(|cell| cell.trim().parse().unwrap())
            .collect();
        assert_eq!(ids.len(), MAX_PARTICIPANTS - MIN_PARTICIPANTS + 1);
        for participants in MIN_PARTICIPANTS..=MAX_PARTICIPANTS {
            assert_eq!(
                initial_arrow_angle_index(participants),
                Ok(ids[participants - MIN_PARTICIPANTS]),
                "{participants} participants"
            );
        }
    }
}
