//! The Contest excitement matrix: how much a move changes the crowd's
//! excitement, given the category the contest is held in and the category of
//! the move.
//!
//! Source: `src/contest.c` (`sContestExcitementTable`, read by
//! `Contest_GetMoveExcitement`).
//!
//! The matrix is 5x5 and signed. Rows are the contest's category and columns
//! are the move's category, both in `CONTEST_CATEGORY_*` order: Cool, Beauty,
//! Cute, Smart, Tough. A move in the contest's own category raises
//! excitement by one; every other pair lowers it by one or leaves it alone.
//! Both axes use the contest category identity from [`crate::lilycove_lady`],
//! and a raw category value outside `CONTEST_CATEGORY_*` is refused instead of
//! wrapped or clamped. Which category a move belongs to, the Contest's
//! execution and AI, applause accumulation, animations and text are not
//! ported here.

use std::error::Error;
use std::fmt;

pub use crate::lilycove_lady::{ContestCategory, CONTEST_CATEGORY_COUNT};

/// A failed lookup in the Contest excitement matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContestExcitementError {
    /// The contest's category is not a `CONTEST_CATEGORY_*` value.
    UnknownContestCategory(u8),
    /// The move's category is not a `CONTEST_CATEGORY_*` value.
    UnknownMoveCategory(u8),
}

impl fmt::Display for ContestExcitementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownContestCategory(value) => write!(
                f,
                "unknown contest category `{value}` (there are {CONTEST_CATEGORY_COUNT})"
            ),
            Self::UnknownMoveCategory(value) => write!(
                f,
                "unknown move contest category `{value}` (there are {CONTEST_CATEGORY_COUNT})"
            ),
        }
    }
}

impl Error for ContestExcitementError {}

/// `sContestExcitementTable`, indexed by the contest's category and then the
/// move's category.
#[rustfmt::skip]
const EXCITEMENT: [[i8; CONTEST_CATEGORY_COUNT]; CONTEST_CATEGORY_COUNT] = [
    [ 1,  0, -1, -1,  0],
    [ 0,  1,  0, -1, -1],
    [-1,  0,  1,  0, -1],
    [-1, -1,  0,  1,  0],
    [ 0, -1, -1,  0,  1],
];

/// Returns the whole matrix: the row is the contest's category and the column
/// is the move's category, both in `CONTEST_CATEGORY_*` order.
#[must_use]
pub const fn excitement_matrix() -> &'static [[i8; CONTEST_CATEGORY_COUNT]; CONTEST_CATEGORY_COUNT]
{
    &EXCITEMENT
}

/// Returns the excitement change for a move of `move_category` in a contest of
/// `contest` (`Contest_GetMoveExcitement`'s table read).
#[must_use]
pub const fn move_excitement(contest: ContestCategory, move_category: ContestCategory) -> i8 {
    EXCITEMENT[contest.id() as usize][move_category.id() as usize]
}

/// Returns the excitement change for raw `CONTEST_CATEGORY_*` values.
///
/// # Errors
///
/// Returns [`ContestExcitementError::UnknownContestCategory`] when `contest`
/// is not below [`CONTEST_CATEGORY_COUNT`], and
/// [`ContestExcitementError::UnknownMoveCategory`] when `move_category` is
/// not. The contest's category is checked first.
pub const fn move_excitement_from_raw(
    contest: u8,
    move_category: u8,
) -> Result<i8, ContestExcitementError> {
    let Ok(contest) = ContestCategory::from_id(contest) else {
        return Err(ContestExcitementError::UnknownContestCategory(contest));
    };
    let Ok(move_category) = ContestCategory::from_id(move_category) else {
        return Err(ContestExcitementError::UnknownMoveCategory(move_category));
    };
    Ok(move_excitement(contest, move_category))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every category, in `CONTEST_CATEGORY_*` order.
    const CATEGORIES: [ContestCategory; CONTEST_CATEGORY_COUNT] = [
        ContestCategory::Cool,
        ContestCategory::Beauty,
        ContestCategory::Cute,
        ContestCategory::Smart,
        ContestCategory::Tough,
    ];

    /// The matrix as the issue states it, read independently of `EXCITEMENT`:
    /// rows are the contest's category and columns the move's, each in Cool,
    /// Beauty, Cute, Smart, Tough order.
    const EXPECTED: [[i8; 5]; 5] = [
        [1, 0, -1, -1, 0],
        [0, 1, 0, -1, -1],
        [-1, 0, 1, 0, -1],
        [-1, -1, 0, 1, 0],
        [0, -1, -1, 0, 1],
    ];

    #[test]
    fn every_entry_is_pinned() {
        for (row, contest) in CATEGORIES.into_iter().enumerate() {
            for (column, move_category) in CATEGORIES.into_iter().enumerate() {
                assert_eq!(
                    move_excitement(contest, move_category),
                    EXPECTED[row][column],
                    "contest {contest:?}, move {move_category:?}"
                );
            }
        }
        assert_eq!(*excitement_matrix(), EXPECTED);
        assert_eq!(EXPECTED.len() * EXPECTED[0].len(), 25);
    }

    #[test]
    fn raw_values_match_the_typed_lookup() {
        for contest in CATEGORIES {
            for move_category in CATEGORIES {
                assert_eq!(
                    move_excitement_from_raw(contest.id(), move_category.id()),
                    Ok(move_excitement(contest, move_category)),
                    "contest {contest:?}, move {move_category:?}"
                );
            }
        }
    }

    #[test]
    fn a_matching_category_excites_and_the_matrix_is_symmetric() {
        for contest in CATEGORIES {
            assert_eq!(move_excitement(contest, contest), 1, "{contest:?}");
            for move_category in CATEGORIES {
                assert_eq!(
                    move_excitement(contest, move_category),
                    move_excitement(move_category, contest),
                    "{contest:?} and {move_category:?}"
                );
            }
        }
    }

    #[test]
    fn values_stay_signed() {
        let flat: Vec<i8> = excitement_matrix().iter().flatten().copied().collect();
        assert!(flat.contains(&-1));
        assert_eq!(flat.iter().filter(|&&value| value == -1).count(), 10);
        assert_eq!(flat.iter().filter(|&&value| value == 0).count(), 10);
        assert_eq!(flat.iter().filter(|&&value| value == 1).count(), 5);
    }

    #[test]
    fn an_unknown_category_is_refused_on_either_axis() {
        for bad in [5, 6, 255] {
            assert_eq!(
                move_excitement_from_raw(bad, 0),
                Err(ContestExcitementError::UnknownContestCategory(bad))
            );
            assert_eq!(
                move_excitement_from_raw(0, bad),
                Err(ContestExcitementError::UnknownMoveCategory(bad))
            );
        }
        assert_eq!(move_excitement_from_raw(4, 4), Ok(1));
    }

    #[test]
    fn the_contest_category_is_checked_before_the_move_category() {
        assert_eq!(
            move_excitement_from_raw(5, 255),
            Err(ContestExcitementError::UnknownContestCategory(5))
        );
    }

    #[test]
    fn errors_name_the_offending_value() {
        assert!(ContestExcitementError::UnknownContestCategory(5)
            .to_string()
            .contains('5'));
        assert!(ContestExcitementError::UnknownMoveCategory(255)
            .to_string()
            .contains("255"));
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

    /// The numeric value of a `CONTEST_CATEGORY_*` name, read from
    /// `include/constants/global.h`.
    fn category_value(header: &str, name: &str) -> usize {
        let define = format!("#define {name} ");
        let line = header
            .lines()
            .find(|line| line.starts_with(&define))
            .unwrap_or_else(|| panic!("`{name}` not defined"));
        line[define.len()..].trim().parse().unwrap()
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_table() {
        let header = upstream_file("include/constants/global.h");
        assert_eq!(
            category_value(&header, "CONTEST_CATEGORIES_COUNT"),
            CONTEST_CATEGORY_COUNT
        );
        for category in CATEGORIES {
            let name = format!(
                "CONTEST_CATEGORY_{}",
                format!("{category:?}").to_uppercase()
            );
            assert_eq!(
                category_value(&header, &name),
                usize::from(category.id()),
                "{name}"
            );
        }

        let source = upstream_file("src/contest.c");
        let table = between(
            &source,
            "static const s8 sContestExcitementTable[CONTEST_CATEGORIES_COUNT][CONTEST_CATEGORIES_COUNT] =\n{",
            "\n};",
        );
        let mut parsed = [[None; CONTEST_CATEGORY_COUNT]; CONTEST_CATEGORY_COUNT];
        let mut row = None;
        for line in table.lines().map(str::trim) {
            let Some(rest) = line.strip_prefix("[CONTEST_CATEGORY_") else {
                continue;
            };
            let (name, rest) = rest.split_once(']').unwrap();
            let index = category_value(&header, &format!("CONTEST_CATEGORY_{name}"));
            let rest = rest.trim_start_matches([' ', '=']).trim();
            if rest.starts_with('{') {
                row = Some(index);
            } else {
                let value: i8 = rest.trim_end_matches(',').trim().parse().unwrap();
                let slot = &mut parsed[row.expect("entry outside a row")][index];
                assert!(slot.is_none(), "entry listed twice");
                *slot = Some(value);
            }
        }
        for (contest, row) in parsed.iter().enumerate() {
            for (move_category, value) in row.iter().enumerate() {
                assert_eq!(
                    *value,
                    Some(EXCITEMENT[contest][move_category]),
                    "contest {contest}, move {move_category}"
                );
            }
        }

        let reader = between(&source, "s8 Contest_GetMoveExcitement(u16 move)\n{", "\n}");
        assert!(
            reader.contains(
                "sContestExcitementTable[gSpecialVar_ContestCategory][gContestMoves[move].contestCategory]"
            ),
            "row is the contest's category, column the move's"
        );
    }
}
