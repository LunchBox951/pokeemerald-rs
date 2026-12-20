//! The Frontier Brain conversation bit masks: for each of the seven Battle
//! Frontier facilities, the two bits of the save's Brain-conversation flag
//! word that record which speech the player has already heard from that
//! facility's Brain.
//!
//! Source: `sBattledBrainBitFlags` in `src/frontier_util.c` (`:594-605`),
//! indexed by the `FRONTIER_FACILITY_*` values in
//! `include/constants/battle_frontier.h` and then by a column. Its two
//! consumers are `GetFrontierData` (`:818-847`, the
//! `FRONTIER_DATA_HEARD_BRAIN_SPEECH` case at `:846-847`) and `SetFrontierData`
//! (`:852-883`, the same case at `:881-883`).
//!
//! # Masks
//!
//! Each row holds two masks, each a single bit of a `u16`. Facility `n`
//! (Tower `0` through Pyramid `6`) owns bits `2n` and `2n + 1`: the
//! [`BeforeSymbol`](BrainConversationTier::BeforeSymbol) column is `1 << 2n`
//! and the [`AfterSymbol`](BrainConversationTier::AfterSymbol) column is
//! `1 << (2n + 1)`. The fourteen masks are pairwise distinct and their union is
//! `0x3FFF`, so no two facilities or columns share a bit.
//!
//! # How a consumer applies a mask
//!
//! The flag word is the save's `battledBrainFlags` field. Upstream applies a
//! mask in two ways, neither of which is implemented here:
//!
//! - Reading "has the player heard this speech": the mask is combined with
//!   the flag word by a bitwise AND, and the speech counts as heard when the
//!   result is nonzero.
//! - Recording that the speech was heard: the mask is combined into the flag
//!   word by a bitwise OR, which never clears a bit.
//!
//! # Choosing the column
//!
//! Upstream counts the Symbols the player holds for the facility, which is
//! `0`, `1` or `2`, and treats a count of `2` as `1` before using it as the
//! column. Callers therefore select the
//! [`BeforeSymbol`](BrainConversationTier::BeforeSymbol) column for no Symbol
//! and the [`AfterSymbol`](BrainConversationTier::AfterSymbol) column for one
//! or two Symbols. Each bit records that the Brain's introductory speech was
//! heard while the player held that many Symbols; the facility scripts set it
//! right after that speech, before the battle it introduces, so it does not
//! prove a battle was fought or won. That Symbol count and the clamp of two to
//! one are upstream's consumers' work and are not ported here: this module
//! only maps a facility and a tier to a mask.
//!
//! Data only: reading or writing Frontier saves, counting Symbols, special
//! dispatch, dialogue, the Brain identities and teams, eligibility and battle
//! setup are not ported here. A facility id outside the table is refused
//! rather than clamped.

use std::error::Error;
use std::fmt;

use crate::frontier_brain_thresholds::FRONTIER_FACILITY_COUNT;

/// A failed lookup in the Frontier Brain conversation masks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontierBrainFlagsError {
    /// The facility is not below [`FRONTIER_FACILITY_COUNT`].
    InvalidFacility(usize),
}

impl fmt::Display for FrontierBrainFlagsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFacility(facility) => write!(
                f,
                "Battle Frontier facility `{facility}` is out of range (there are \
                 {FRONTIER_FACILITY_COUNT})"
            ),
        }
    }
}

impl Error for FrontierBrainFlagsError {}

/// Which of a facility's two conversation masks to select: upstream's column
/// of `sBattledBrainBitFlags`.
///
/// A caller picks [`BeforeSymbol`](Self::BeforeSymbol) when the player holds
/// no Symbol of the facility and [`AfterSymbol`](Self::AfterSymbol) when the
/// player holds one or two, as upstream's consumers do after treating a Symbol
/// count of `2` as `1`. Each tier's bit records that the Brain's introductory
/// speech was heard in that state; it is not proof of a battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrainConversationTier {
    /// Column `0`: the speech was heard while the player held no Symbol of
    /// the facility.
    BeforeSymbol = 0,
    /// Column `1`: the speech was heard while the player held one or two
    /// Symbols of the facility.
    AfterSymbol = 1,
}

/// The masks, indexed by `FRONTIER_FACILITY_*` (Tower, Dome, Palace, Arena,
/// Factory, Pike, Pyramid) and then by [`BrainConversationTier`].
const MASKS: [[u16; 2]; FRONTIER_FACILITY_COUNT] = [
    [1 << 0, 1 << 1],
    [1 << 2, 1 << 3],
    [1 << 4, 1 << 5],
    [1 << 6, 1 << 7],
    [1 << 8, 1 << 9],
    [1 << 10, 1 << 11],
    [1 << 12, 1 << 13],
];

/// Returns the conversation bit mask of a facility's Brain for one tier,
/// indexed as `FRONTIER_FACILITY_*` (`0` for the Battle Tower through `6` for
/// the Battle Pyramid).
///
/// The result is a single bit of the save's `battledBrainFlags` word. A
/// consumer tests it with a bitwise AND against that word (nonzero means the
/// speech was heard) and records it with a bitwise OR; see the module
/// documentation.
///
/// # Errors
///
/// Returns [`FrontierBrainFlagsError::InvalidFacility`] when `facility` is not
/// below [`FRONTIER_FACILITY_COUNT`].
pub fn frontier_brain_conversation_mask(
    facility: usize,
    tier: BrainConversationTier,
) -> Result<u16, FrontierBrainFlagsError> {
    MASKS
        .get(facility)
        .map(|row| row[tier as usize])
        .ok_or(FrontierBrainFlagsError::InvalidFacility(facility))
}

#[cfg(test)]
mod tests {
    use super::*;

    use BrainConversationTier::{AfterSymbol, BeforeSymbol};

    /// The upstream rows as literal `(before, after)` pairs, in facility
    /// order: Tower, Dome, Palace, Arena, Factory, Pike, Pyramid.
    const PAIRS: [(u16, u16); 7] = [
        (1, 2),
        (4, 8),
        (16, 32),
        (64, 128),
        (256, 512),
        (1024, 2048),
        (4096, 8192),
    ];

    fn mask(facility: usize, tier: BrainConversationTier) -> u16 {
        frontier_brain_conversation_mask(facility, tier).expect("facility is in range")
    }

    #[test]
    fn every_facility_row_is_pinned_pair_by_pair() {
        assert_eq!(FRONTIER_FACILITY_COUNT, 7);
        for (facility, (before, after)) in PAIRS.into_iter().enumerate() {
            assert_eq!(mask(facility, BeforeSymbol), before, "before {facility}");
            assert_eq!(mask(facility, AfterSymbol), after, "after {facility}");
        }
    }

    #[test]
    fn the_masks_are_named_rows_in_facility_order() {
        // Tower, Dome, Palace, Arena, Factory, Pike, Pyramid, one by one.
        assert_eq!((mask(0, BeforeSymbol), mask(0, AfterSymbol)), (1, 2));
        assert_eq!((mask(1, BeforeSymbol), mask(1, AfterSymbol)), (4, 8));
        assert_eq!((mask(2, BeforeSymbol), mask(2, AfterSymbol)), (16, 32));
        assert_eq!((mask(3, BeforeSymbol), mask(3, AfterSymbol)), (64, 128));
        assert_eq!((mask(4, BeforeSymbol), mask(4, AfterSymbol)), (256, 512));
        assert_eq!((mask(5, BeforeSymbol), mask(5, AfterSymbol)), (1024, 2048));
        assert_eq!((mask(6, BeforeSymbol), mask(6, AfterSymbol)), (4096, 8192));
    }

    #[test]
    fn all_fourteen_masks_are_distinct_single_bits_covering_the_low_fourteen() {
        let all: Vec<u16> = (0..FRONTIER_FACILITY_COUNT)
            .flat_map(|facility| [mask(facility, BeforeSymbol), mask(facility, AfterSymbol)])
            .collect();
        assert_eq!(all.len(), 14);
        for value in &all {
            assert_eq!(value.count_ones(), 1, "{value:#x} is a single bit");
        }
        let union = all.iter().fold(0_u16, |acc, value| acc | value);
        assert_eq!(union, 0x3FFF);
        let mut sorted = all.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 14, "no two masks share a bit");
    }

    #[test]
    fn a_facility_outside_the_table_is_refused_for_both_tiers() {
        for facility in [7, 8, 255, usize::MAX] {
            for tier in [BeforeSymbol, AfterSymbol] {
                assert_eq!(
                    frontier_brain_conversation_mask(facility, tier),
                    Err(FrontierBrainFlagsError::InvalidFacility(facility)),
                    "facility {facility}"
                );
            }
        }
    }

    #[test]
    fn the_error_names_the_offending_facility() {
        assert_eq!(
            FrontierBrainFlagsError::InvalidFacility(9).to_string(),
            "Battle Frontier facility `9` is out of range (there are 7)"
        );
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

    /// The `FRONTIER_FACILITY_*` ids, by name, from the upstream header.
    fn facility_ids() -> std::collections::HashMap<String, usize> {
        upstream_file("include/constants/battle_frontier.h")
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                (words.next()? == "#define").then_some(())?;
                let name = words.next()?;
                name.starts_with("FRONTIER_FACILITY_").then_some(())?;
                Some((name.to_owned(), words.next()?.parse().ok()?))
            })
            .collect()
    }

    /// Evaluates upstream's `1 << n` mask expression.
    fn parse_mask(expression: &str) -> u16 {
        let shift: u32 = expression
            .trim()
            .strip_prefix("1 <<")
            .unwrap_or_else(|| panic!("`1 << n` expected: `{expression}`"))
            .trim()
            .parse()
            .expect("a shift count");
        1_u16 << shift
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn the_upstream_table_matches() {
        let ids = facility_ids();
        assert_eq!(ids.len(), FRONTIER_FACILITY_COUNT);
        let source = upstream_file("src/frontier_util.c");
        let declaration = "sBattledBrainBitFlags[NUM_FRONTIER_FACILITIES][2]";
        let start = source
            .find(declaration)
            .unwrap_or_else(|| panic!("`{declaration}` not found"));
        let body = &source[start..];
        let open = body.find("=\n{").expect("initializer opens") + 3;
        let close = body.find("\n};").expect("initializer closes");
        let mut rows = vec![None; FRONTIER_FACILITY_COUNT];
        for line in body[open..close].trim().lines() {
            let (index, values) = line.trim().split_once(']').expect("indexed row");
            let facility = ids[index.trim_start_matches('[').trim()];
            let values = values
                .trim()
                .strip_prefix('=')
                .unwrap_or_else(|| panic!("`=` expected: `{line}`"))
                .trim()
                .trim_end_matches(',')
                .strip_prefix('{')
                .and_then(|rest| rest.strip_suffix('}'))
                .unwrap_or_else(|| panic!("braced row expected: `{line}`"));
            let (before, after) = values.split_once(',').expect("two masks");
            rows[facility] = Some((parse_mask(before), parse_mask(after)));
        }
        for (facility, row) in rows.into_iter().enumerate() {
            let (before, after) = row.expect("every facility has a row");
            assert_eq!(mask(facility, BeforeSymbol), before, "before {facility}");
            assert_eq!(mask(facility, AfterSymbol), after, "after {facility}");
        }
    }
}
