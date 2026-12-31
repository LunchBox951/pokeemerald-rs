//! The Battle Dome match each tournament position plays in each round.
//!
//! Source: `sIdToMatchNumber` (`src/battle_dome.c`), which the info-card code
//! reads as `sIdToMatchNumber[position][round]` to pick the match shown for a
//! tournament position.
//!
//! The row index is a tournament-tree position, not a facility trainer ID and
//! not an index into the differently ordered opponent-ID table
//! (`sIdToOpponentId`). Match numbers are zero-based: round one holds matches
//! `0` to `7`, round two `8` to `11`, the semifinals `12` and `13`, and the
//! final `14`. Every lookup refuses a position or round that is out of range
//! instead of clamping it. Opponent selection, elimination, tournament
//! simulation, bracket rendering and the other Dome tables are not ported here.

use std::error::Error;
use std::fmt;

/// The number of tournament positions (`DOME_TOURNAMENT_TRAINERS_COUNT`).
pub const TOURNAMENT_POSITION_COUNT: usize = 16;

/// The number of rounds (`DOME_ROUNDS_COUNT`).
pub const DOME_ROUND_COUNT: usize = 4;

/// A failed lookup in the Battle Dome match-assignment data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomeMatchError {
    /// The tournament position is not below [`TOURNAMENT_POSITION_COUNT`].
    UnknownPosition(usize),
    /// The round is not below [`DOME_ROUND_COUNT`].
    UnknownRound(usize),
}

impl fmt::Display for DomeMatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPosition(position) => write!(
                f,
                "unknown Battle Dome tournament position `{position}` \
                 (there are {TOURNAMENT_POSITION_COUNT})"
            ),
            Self::UnknownRound(round) => {
                write!(
                    f,
                    "unknown Battle Dome round `{round}` (there are {DOME_ROUND_COUNT})"
                )
            }
        }
    }
}

impl Error for DomeMatchError {}

/// A tournament-tree position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TournamentPosition(usize);

impl TournamentPosition {
    /// Validates a raw tournament position.
    ///
    /// # Errors
    ///
    /// Returns [`DomeMatchError::UnknownPosition`] when `index` is not below
    /// [`TOURNAMENT_POSITION_COUNT`].
    pub const fn new(index: usize) -> Result<Self, DomeMatchError> {
        if index < TOURNAMENT_POSITION_COUNT {
            Ok(Self(index))
        } else {
            Err(DomeMatchError::UnknownPosition(index))
        }
    }

    /// Returns the raw tournament position.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A tournament round. The discriminants are the upstream `DOME_ROUND*`
/// values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum DomeRound {
    First = 0,
    Second = 1,
    Semifinal = 2,
    Final = 3,
}

impl DomeRound {
    /// Every round, in upstream order.
    pub const ALL: [Self; DOME_ROUND_COUNT] =
        [Self::First, Self::Second, Self::Semifinal, Self::Final];

    /// Validates a raw round index.
    ///
    /// # Errors
    ///
    /// Returns [`DomeMatchError::UnknownRound`] when `index` is not below
    /// [`DOME_ROUND_COUNT`].
    pub const fn new(index: usize) -> Result<Self, DomeMatchError> {
        if index < DOME_ROUND_COUNT {
            Ok(Self::ALL[index])
        } else {
            Err(DomeMatchError::UnknownRound(index))
        }
    }

    /// Returns the raw upstream round index.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// `sIdToMatchNumber`, by tournament position and then round.
const MATCH_NUMBERS: [[u8; DOME_ROUND_COUNT]; TOURNAMENT_POSITION_COUNT] = [
    [0, 8, 12, 14],
    [0, 8, 12, 14],
    [1, 8, 12, 14],
    [1, 8, 12, 14],
    [2, 9, 12, 14],
    [2, 9, 12, 14],
    [3, 9, 12, 14],
    [3, 9, 12, 14],
    [4, 10, 13, 14],
    [4, 10, 13, 14],
    [5, 10, 13, 14],
    [5, 10, 13, 14],
    [6, 11, 13, 14],
    [6, 11, 13, 14],
    [7, 11, 13, 14],
    [7, 11, 13, 14],
];

/// Returns the zero-based match `position` plays in `round`.
#[must_use]
pub const fn match_number(position: TournamentPosition, round: DomeRound) -> u8 {
    MATCH_NUMBERS[position.index()][round.index()]
}

/// Returns every position's match numbers, by position and then round.
#[must_use]
pub const fn match_numbers() -> &'static [[u8; DOME_ROUND_COUNT]; TOURNAMENT_POSITION_COUNT] {
    &MATCH_NUMBERS
}

/// Returns the zero-based match the position at `position` plays in the round
/// at `round`.
///
/// # Errors
///
/// Returns [`DomeMatchError::UnknownPosition`] when `position` is not below
/// [`TOURNAMENT_POSITION_COUNT`], or [`DomeMatchError::UnknownRound`] when
/// `round` is not below [`DOME_ROUND_COUNT`]. A bad position is reported first.
pub fn match_number_at(position: usize, round: usize) -> Result<u8, DomeMatchError> {
    let position = TournamentPosition::new(position)?;
    let round = DomeRound::new(round)?;
    Ok(match_number(position, round))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 64 cells in upstream position and round order, kept apart from
    /// `MATCH_NUMBERS`; `the_fixture_follows_the_tournament_tree` ties them to
    /// the bracket shape.
    const EXPECTED: [[u8; DOME_ROUND_COUNT]; TOURNAMENT_POSITION_COUNT] = [
        [0, 8, 12, 14],
        [0, 8, 12, 14],
        [1, 8, 12, 14],
        [1, 8, 12, 14],
        [2, 9, 12, 14],
        [2, 9, 12, 14],
        [3, 9, 12, 14],
        [3, 9, 12, 14],
        [4, 10, 13, 14],
        [4, 10, 13, 14],
        [5, 10, 13, 14],
        [5, 10, 13, 14],
        [6, 11, 13, 14],
        [6, 11, 13, 14],
        [7, 11, 13, 14],
        [7, 11, 13, 14],
    ];

    #[test]
    fn every_cell_is_pinned() {
        assert_eq!(match_numbers(), &EXPECTED);
        for (position, row) in EXPECTED.iter().enumerate() {
            for (round, &expected) in row.iter().enumerate() {
                assert_eq!(
                    match_number_at(position, round),
                    Ok(expected),
                    "position {position}, round {round}"
                );
                assert_eq!(
                    match_number(
                        TournamentPosition::new(position).unwrap(),
                        DomeRound::new(round).unwrap()
                    ),
                    expected,
                    "position {position}, round {round}"
                );
            }
        }
    }

    #[test]
    fn the_fixture_follows_the_tournament_tree() {
        for (position, row) in EXPECTED.iter().enumerate() {
            let position = u8::try_from(position).unwrap();
            assert_eq!(
                *row,
                [position / 2, 8 + position / 4, 12 + position / 8, 14]
            );
        }
    }

    #[test]
    fn each_round_spans_its_match_numbers() {
        let spans = [(0_u8, 7_u8), (8, 11), (12, 13), (14, 14)];
        for (round, (low, high)) in DomeRound::ALL.into_iter().zip(spans) {
            let numbers = || match_numbers().iter().map(|row| row[round.index()]);
            assert_eq!(numbers().min(), Some(low), "{round:?}");
            assert_eq!(numbers().max(), Some(high), "{round:?}");
            for number in low..=high {
                assert_eq!(
                    numbers().filter(|&n| n == number).count(),
                    16 / usize::from(high - low + 1),
                    "{round:?} match {number}"
                );
            }
        }
    }

    #[test]
    fn every_final_is_match_fourteen() {
        for position in 0..TOURNAMENT_POSITION_COUNT {
            assert_eq!(match_number_at(position, 3), Ok(14), "{position}");
        }
    }

    #[test]
    fn mutating_the_real_table_is_caught_by_the_fixture() {
        let real = *match_numbers();
        assert_eq!(real, EXPECTED);

        let mut swapped = real;
        swapped.swap(0, 2);
        assert_ne!(swapped, EXPECTED);

        let mut wrong_cell = real;
        wrong_cell[15][1] ^= 1;
        assert_ne!(wrong_cell, EXPECTED);

        let mut transposed = real;
        transposed[0].swap(0, 1);
        assert_ne!(transposed, EXPECTED);
    }

    #[test]
    fn an_out_of_range_position_is_refused() {
        assert_eq!(
            TournamentPosition::new(15).map(TournamentPosition::index),
            Ok(15)
        );
        for position in [16, 17, usize::MAX] {
            assert_eq!(
                TournamentPosition::new(position),
                Err(DomeMatchError::UnknownPosition(position))
            );
            assert_eq!(
                match_number_at(position, 0),
                Err(DomeMatchError::UnknownPosition(position))
            );
        }
    }

    #[test]
    fn an_out_of_range_round_is_refused() {
        assert_eq!(DomeRound::new(3), Ok(DomeRound::Final));
        for round in [4, 5, usize::MAX] {
            assert_eq!(
                DomeRound::new(round),
                Err(DomeMatchError::UnknownRound(round))
            );
            assert_eq!(
                match_number_at(0, round),
                Err(DomeMatchError::UnknownRound(round))
            );
        }
    }

    #[test]
    fn a_bad_position_is_reported_before_a_bad_round() {
        assert_eq!(
            match_number_at(16, 4),
            Err(DomeMatchError::UnknownPosition(16))
        );
        assert_eq!(
            match_number_at(usize::MAX, usize::MAX),
            Err(DomeMatchError::UnknownPosition(usize::MAX))
        );
    }

    #[test]
    fn rounds_round_trip_through_their_index() {
        for (index, round) in DomeRound::ALL.into_iter().enumerate() {
            assert_eq!(round.index(), index);
            assert_eq!(DomeRound::new(index), Ok(round));
        }
    }

    #[test]
    fn errors_name_the_offending_value() {
        assert!(DomeMatchError::UnknownPosition(16)
            .to_string()
            .contains("16"));
        assert!(DomeMatchError::UnknownRound(9).to_string().contains('9'));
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
    fn upstream_source_matches_the_table() {
        let source = upstream_file("src/battle_dome.c");
        let start = source
            .find("sIdToMatchNumber[DOME_TOURNAMENT_TRAINERS_COUNT][DOME_ROUNDS_COUNT] =")
            .expect("sIdToMatchNumber not found");
        let body = &source[start..];
        let body = &body[..body.find("\n};").expect("end of sIdToMatchNumber")];

        let rows: Vec<Vec<u8>> = body
            .lines()
            .filter_map(|line| line.trim().strip_prefix('{'))
            .filter_map(|line| line.strip_suffix("},"))
            .map(|line| {
                line.split(',')
                    .map(|cell| cell.trim().parse().expect("a match number"))
                    .collect()
            })
            .collect();
        assert_eq!(rows.len(), TOURNAMENT_POSITION_COUNT);
        for (position, row) in rows.iter().enumerate() {
            assert_eq!(row.as_slice(), match_numbers()[position], "{position}");
        }
    }
}
