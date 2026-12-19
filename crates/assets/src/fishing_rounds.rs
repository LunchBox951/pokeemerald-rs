//! The per-rod settings of the fishing dot game's rounds: how many rounds are
//! required, and the chance of an extra round, by the number of rounds played.
//!
//! Source: the function-local tables `minRounds1` and `minRounds2` in
//! `Fishing_GetRodOut` (`src/field_player_avatar.c:1754-1769`) and
//! `moreDotsChance` in `Fishing_CheckMoreDots` (`src/field_player_avatar.c:1908-1930`),
//! each indexed by the rod's secondary ID (`OLD_ROD`, `GOOD_ROD`, `SUPER_ROD`,
//! `include/constants/items.h:460-462`). Rods are the crate's [`FishingRod`].
//!
//! The required rounds are a base plus a random draw below a modulus, so the
//! second value is a *modulus* (an exclusive bound), not an inclusive maximum.
//! A modulus of `1` leaves no choice: the base alone. This module only stores
//! the two numbers. The draw, the round counter, the bite and reaction timing,
//! the dot rendering, the encounter tables and the battle start are not
//! ported here.
//!
//! The extra-round chances are indexed by the count of rounds already played
//! (upstream's `tRoundsPlayed`), as `moreDotsChance[rod][tRoundsPlayed]` is.
//! Upstream only reads an entry while that count is below `2`; the count is
//! already `1` by the time the check runs after a round, so the count-`1`
//! entries are the ones its flow reaches and the count-`0` entries are stored
//! but not read by it. Every lookup refuses a raw rod or a rounds-played count
//! outside the table instead of clamping it.

use std::error::Error;
use std::fmt;

use crate::wild_encounters::FishingRod;

/// The number of rods (`OLD_ROD`, `GOOD_ROD`, `SUPER_ROD`).
pub const ROD_COUNT: usize = 3;

/// The number of rounds-played counts the extra-round table holds, `0` and `1`
/// (the second dimension of `moreDotsChance`).
pub const EXTRA_ROUND_CHANCE_ROUNDS: usize = 2;

/// A failed lookup in the fishing round settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FishingRoundsError {
    /// The raw rod value is not below [`ROD_COUNT`].
    UnknownRod(u8),
    /// The rounds-played count is not below [`EXTRA_ROUND_CHANCE_ROUNDS`].
    UnknownRound(usize),
}

impl fmt::Display for FishingRoundsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownRod(rod) => {
                write!(f, "unknown fishing rod `{rod}` (there are {ROD_COUNT})")
            }
            Self::UnknownRound(round) => write!(
                f,
                "rounds-played count `{round}` has no extra-round chance (the table \
                 holds {EXTRA_ROUND_CHANCE_ROUNDS})"
            ),
        }
    }
}

impl Error for FishingRoundsError {}

/// The required rounds of one rod: `base` plus a draw below `modulus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequiredRounds {
    base: u8,
    modulus: u8,
}

impl RequiredRounds {
    /// Returns the fixed part of the required rounds (`minRounds1`).
    #[must_use]
    pub const fn base(self) -> u8 {
        self.base
    }

    /// Returns the modulus of the random part (`minRounds2`): the draw is taken
    /// modulo this value, so the added amount is below it, never equal to it.
    /// It is never `0`.
    #[must_use]
    pub const fn modulus(self) -> u8 {
        self.modulus
    }
}

/// Validates a raw rod secondary ID (`OLD_ROD` is `0`, `GOOD_ROD` is `1`,
/// `SUPER_ROD` is `2`).
///
/// # Errors
///
/// Returns [`FishingRoundsError::UnknownRod`] when `value` is not below
/// [`ROD_COUNT`].
pub const fn rod_from_raw(value: u8) -> Result<FishingRod, FishingRoundsError> {
    match value {
        0 => Ok(FishingRod::Old),
        1 => Ok(FishingRod::Good),
        2 => Ok(FishingRod::Super),
        _ => Err(FishingRoundsError::UnknownRod(value)),
    }
}

/// Returns the required-round settings of `rod`.
#[must_use]
pub const fn required_rounds(rod: FishingRod) -> RequiredRounds {
    match rod {
        FishingRod::Old => RequiredRounds {
            base: 1,
            modulus: 1,
        },
        FishingRod::Good => RequiredRounds {
            base: 1,
            modulus: 3,
        },
        FishingRod::Super => RequiredRounds {
            base: 1,
            modulus: 6,
        },
    }
}

/// Returns the `moreDotsChance` row of `rod`, indexed by the number of rounds
/// already played.
const fn extra_round_chances(rod: FishingRod) -> [u8; EXTRA_ROUND_CHANCE_ROUNDS] {
    match rod {
        FishingRod::Old => [0, 0],
        FishingRod::Good => [40, 10],
        FishingRod::Super => [70, 30],
    }
}

/// Returns the extra-round chance value stored for `rounds_played`, the count of
/// rounds already played (upstream's `tRoundsPlayed`, the second index of
/// `moreDotsChance`).
///
/// Upstream increments that count when a round's dots finish, before it reads
/// this table, and reads it only while the count is below `2`. The count is
/// therefore `1` when the check follows the first round, which is the only
/// entry its flow reaches; the count-`0` entry is stored data it never reads.
///
/// Upstream draws a number from `0..100` and plays another round when this
/// value is greater than it, so the value reads as a percentage.
///
/// # Errors
///
/// Returns [`FishingRoundsError::UnknownRound`] when `rounds_played` is not
/// below [`EXTRA_ROUND_CHANCE_ROUNDS`].
pub fn extra_round_chance(rod: FishingRod, rounds_played: usize) -> Result<u8, FishingRoundsError> {
    extra_round_chances(rod)
        .get(rounds_played)
        .copied()
        .ok_or(FishingRoundsError::UnknownRound(rounds_played))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RODS: [FishingRod; ROD_COUNT] = [FishingRod::Old, FishingRod::Good, FishingRod::Super];

    /// (base, modulus) per rod, read independently of the match arms from
    /// `src/field_player_avatar.c:1754-1769`.
    const EXPECTED_ROUNDS: [(u8, u8); ROD_COUNT] = [(1, 1), (1, 3), (1, 6)];

    /// Extra-round chances per rod, from `src/field_player_avatar.c:1908-1930`.
    const EXPECTED_CHANCES: [[u8; 2]; ROD_COUNT] = [[0, 0], [40, 10], [70, 30]];

    #[test]
    fn required_rounds_are_pinned() {
        for (rod, (base, modulus)) in RODS.into_iter().zip(EXPECTED_ROUNDS) {
            let rounds = required_rounds(rod);
            assert_eq!(rounds.base(), base, "{rod:?} base");
            assert_eq!(rounds.modulus(), modulus, "{rod:?} modulus");
            assert_ne!(rounds.modulus(), 0, "{rod:?} modulus is a divisor");
        }
    }

    #[test]
    fn extra_round_chances_are_pinned() {
        for (rod, chances) in RODS.into_iter().zip(EXPECTED_CHANCES) {
            for (round, chance) in chances.into_iter().enumerate() {
                assert_eq!(
                    extra_round_chance(rod, round),
                    Ok(chance),
                    "{rod:?} round {round}"
                );
            }
        }
    }

    #[test]
    fn a_rounds_played_count_without_a_chance_is_refused() {
        for rod in RODS {
            for round in [EXTRA_ROUND_CHANCE_ROUNDS, 3, usize::MAX] {
                assert_eq!(
                    extra_round_chance(rod, round),
                    Err(FishingRoundsError::UnknownRound(round))
                );
            }
        }
        assert_eq!(
            extra_round_chance(FishingRod::Super, 2),
            Err(FishingRoundsError::UnknownRound(2))
        );
    }

    #[test]
    fn raw_rods_are_admitted_in_upstream_order() {
        assert_eq!(rod_from_raw(0), Ok(FishingRod::Old));
        assert_eq!(rod_from_raw(1), Ok(FishingRod::Good));
        assert_eq!(rod_from_raw(2), Ok(FishingRod::Super));
    }

    #[test]
    fn an_unknown_raw_rod_is_refused() {
        for value in [3, 255] {
            assert_eq!(
                rod_from_raw(value),
                Err(FishingRoundsError::UnknownRod(value))
            );
        }
    }

    #[test]
    fn the_errors_name_the_offending_value() {
        assert!(FishingRoundsError::UnknownRod(77)
            .to_string()
            .contains("77"));
        assert!(FishingRoundsError::UnknownRound(9)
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

    /// The rod secondary ID `#define NAME value` from `items.h`.
    fn rod_id(items: &str, name: &str) -> usize {
        items
            .lines()
            .find(|line| line.split_whitespace().nth(1) == Some(name))
            .unwrap_or_else(|| panic!("`{name}` not found in items.h"))
            .split_whitespace()
            .nth(2)
            .unwrap()
            .parse()
            .unwrap()
    }

    /// The integers inside `text`, in order.
    fn numbers(text: &str) -> Vec<u8> {
        text.split(|c: char| !c.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse().unwrap())
            .collect()
    }

    /// Parses a `[ROD] = value,` table body into one entry per rod, indexed by
    /// the rod's secondary ID.
    fn rows(items: &str, body: &str) -> [Vec<u8>; ROD_COUNT] {
        let mut table: [Vec<u8>; ROD_COUNT] = Default::default();
        for line in body.lines().filter(|line| line.contains('[')) {
            let (name, value) = line.split_once('=').unwrap();
            let name = name.trim().trim_start_matches('[').trim_end_matches(']');
            table[rod_id(items, name)] = numbers(value);
        }
        table
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_tables() {
        let source = upstream_file("src/field_player_avatar.c");
        let items = upstream_file("include/constants/items.h");

        assert_eq!(
            [
                rod_id(&items, "OLD_ROD"),
                rod_id(&items, "GOOD_ROD"),
                rod_id(&items, "SUPER_ROD")
            ],
            [0, 1, 2]
        );

        let base = rows(&items, between(&source, "const s16 minRounds1[] = {", "};"));
        let modulus = rows(&items, between(&source, "const s16 minRounds2[] = {", "};"));
        let chances = rows(
            &items,
            between(&source, "const s16 moreDotsChance[][2] =", "};"),
        );

        for (index, rod) in RODS.into_iter().enumerate() {
            let rounds = required_rounds(rod);
            assert_eq!(base[index], [rounds.base()], "{rod:?} base");
            assert_eq!(modulus[index], [rounds.modulus()], "{rod:?} modulus");
            assert_eq!(chances[index].len(), EXTRA_ROUND_CHANCE_ROUNDS);
            for (round, chance) in chances[index].iter().enumerate() {
                assert_eq!(
                    extra_round_chance(rod, round),
                    Ok(*chance),
                    "{rod:?} round {round}"
                );
            }
        }
    }
}
