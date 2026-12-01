//! The Low Kick weight-to-power rows: five pairs of a weight limit and the base
//! power Low Kick uses for a target lighter than that limit.
//!
//! Source: `sWeightToDamageTable` (`src/battle_script_commands.c:773-782`), read
//! by `Cmd_weightdamagecalculation` (`src/battle_script_commands.c:9467-9481`).
//! The table is a flat run of `u16` pairs closed by a `0xFFFF, 0xFFFF`
//! terminator; here each pair is one [`LowKickRow`] and the terminator is not
//! data, so no lookup ever returns it. Rows are indexed from `0` in upstream
//! order and every lookup refuses an index outside them instead of clamping it.
//!
//! The upstream comment above the table says "min. weight (hectograms)", but
//! the consumer does not read the first value that way. It walks the rows in
//! order and stops at the first row whose limit is strictly greater than the
//! target's weight in hectograms, so the limit is an **exclusive upper bound**:
//! a target of exactly 100 hectograms skips the `(100, 20)` row and meets the
//! `(250, 40)` row. A target no row stops at (2000 hectograms or more) uses a
//! base power of 120 that belongs to the consumer, not to the table; it is
//! deliberately not a sixth row here.
//!
//! This is data only. Species weights, choosing the power in battle, Low Kick
//! execution and AI scoring are not ported here.

use std::error::Error;
use std::fmt;

/// The number of weight-to-power rows, not counting the `0xFFFF` terminator.
pub const LOW_KICK_ROW_COUNT: usize = 5;

/// A failed lookup in the Low Kick weight-to-power rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LowKickError {
    /// The row index is not below [`LOW_KICK_ROW_COUNT`].
    UnknownRow(usize),
}

impl fmt::Display for LowKickError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownRow(row) => write!(
                f,
                "unknown Low Kick weight row `{row}` (there are {LOW_KICK_ROW_COUNT})"
            ),
        }
    }
}

impl Error for LowKickError {}

/// One Low Kick row: a weight limit and the base power for a lighter target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LowKickRow {
    weight_limit: u16,
    power: u16,
}

impl LowKickRow {
    /// Returns this row's weight limit in hectograms: the **exclusive** upper
    /// bound the consumer compares against. The row applies to a target whose
    /// weight is strictly below it (and not below an earlier row's limit).
    /// Upstream's comment calls this a minimum weight; the consumer does not
    /// read it that way.
    #[must_use]
    pub const fn weight_limit(self) -> u16 {
        self.weight_limit
    }

    /// Returns this row's base power (`gDynamicBasePower` once the row is
    /// chosen), a value in `20..=100`.
    #[must_use]
    pub const fn power(self) -> u16 {
        self.power
    }
}

/// The rows, in upstream order, without the terminator.
const ROWS: [LowKickRow; LOW_KICK_ROW_COUNT] = [
    LowKickRow {
        weight_limit: 100,
        power: 20,
    },
    LowKickRow {
        weight_limit: 250,
        power: 40,
    },
    LowKickRow {
        weight_limit: 500,
        power: 60,
    },
    LowKickRow {
        weight_limit: 1000,
        power: 80,
    },
    LowKickRow {
        weight_limit: 2000,
        power: 100,
    },
];

/// Returns all [`LOW_KICK_ROW_COUNT`] rows, in upstream order, ascending by
/// weight limit. The `0xFFFF` terminator is not included.
#[must_use]
pub const fn low_kick_rows() -> &'static [LowKickRow; LOW_KICK_ROW_COUNT] {
    &ROWS
}

/// Returns the row at `index`, where `0` is the first row upstream.
///
/// # Errors
///
/// Returns [`LowKickError::UnknownRow`] when `index` is not below
/// [`LOW_KICK_ROW_COUNT`]; the terminator is never returned as a row.
pub fn low_kick_row(index: usize) -> Result<LowKickRow, LowKickError> {
    ROWS.get(index)
        .copied()
        .ok_or(LowKickError::UnknownRow(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (weight limit, power) per row, read independently of `ROWS` from
    /// `src/battle_script_commands.c:773-782`.
    const EXPECTED: [(u16, u16); LOW_KICK_ROW_COUNT] =
        [(100, 20), (250, 40), (500, 60), (1000, 80), (2000, 100)];

    #[test]
    fn every_row_is_pinned() {
        for (index, (limit, power)) in EXPECTED.into_iter().enumerate() {
            let row = low_kick_row(index).unwrap();
            assert_eq!(row.weight_limit(), limit, "row {index} weight limit");
            assert_eq!(row.power(), power, "row {index} power");
        }
    }

    #[test]
    fn the_list_is_ordered_and_matches_the_lookup() {
        assert_eq!(low_kick_rows().len(), 5);
        for (index, row) in low_kick_rows().iter().enumerate() {
            assert_eq!(low_kick_row(index), Ok(*row));
        }
        assert!(low_kick_rows().windows(2).all(|pair| {
            pair[0].weight_limit() < pair[1].weight_limit() && pair[0].power() < pair[1].power()
        }));
    }

    #[test]
    fn the_terminator_is_never_returned_as_data() {
        assert!(low_kick_rows()
            .iter()
            .all(|row| row.weight_limit() != 0xFFFF && row.power() != 0xFFFF));
        assert_eq!(
            low_kick_row(LOW_KICK_ROW_COUNT),
            Err(LowKickError::UnknownRow(LOW_KICK_ROW_COUNT))
        );
    }

    #[test]
    fn the_weight_limit_is_an_exclusive_upper_bound() {
        // The consumer stops at the first row whose limit is strictly greater
        // than the target's weight: a weight equal to a limit moves on.
        let first_above = |weight: u16| {
            low_kick_rows()
                .iter()
                .find(|row| row.weight_limit() > weight)
                .map(|row| row.power())
        };
        assert_eq!(first_above(0), Some(20));
        assert_eq!(first_above(99), Some(20));
        assert_eq!(first_above(100), Some(40));
        assert_eq!(first_above(1999), Some(100));
        // No row stops at 2000; the 120 fallback is the consumer's, not a row.
        assert_eq!(first_above(2000), None);
    }

    #[test]
    fn an_invalid_row_is_refused() {
        assert_eq!(
            low_kick_row(usize::MAX),
            Err(LowKickError::UnknownRow(usize::MAX))
        );
    }

    #[test]
    fn the_error_names_the_offending_row() {
        assert!(LowKickError::UnknownRow(9).to_string().contains('9'));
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

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_rows() {
        let source = upstream_file("src/battle_script_commands.c");
        let values: Vec<u16> = between(
            &source,
            "static const u16 sWeightToDamageTable[] =\n{",
            "};",
        )
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| match value.strip_prefix("0x") {
            Some(hex) => u16::from_str_radix(hex, 16).unwrap(),
            None => value.parse().unwrap(),
        })
        .collect();

        // Five pairs, then the terminator pair, and nothing after it.
        assert_eq!(values.len(), LOW_KICK_ROW_COUNT * 2 + 2);
        assert_eq!(values[LOW_KICK_ROW_COUNT * 2..], [0xFFFF, 0xFFFF]);
        for (index, row) in low_kick_rows().iter().enumerate() {
            assert_eq!(row.weight_limit(), values[index * 2], "row {index} limit");
            assert_eq!(row.power(), values[index * 2 + 1], "row {index} power");
        }

        // The consumer reads the first value as a strict upper bound and
        // falls back to 120 past the terminator.
        let consumer = between(
            &source,
            "static void Cmd_weightdamagecalculation(void)\n{",
            "gBattlescriptCurrInstr++;",
        );
        assert!(consumer.contains("sWeightToDamageTable[i] != 0xFFFF"));
        assert!(consumer.contains("sWeightToDamageTable[i] > GetPokedexHeightWeight("));
        assert!(consumer.contains("gDynamicBasePower = 120;"));
    }
}
