//! The five favorite-Pokéblock reference recipes, one per flavor.
//!
//! Source: `sFavoritePokeblocksTable` (`src/pokeblock.c:300-307`), whose rows
//! use the `struct Pokeblock` layout (`include/global.h:596-605`) and the
//! `PBLOCK_CLR_*` ids (`include/pokeblock.h:6-23`). Upstream probes these
//! blocks to find the color a nature prefers (`CopyMonFavoritePokeblockName`,
//! `src/pokeblock.c:1428-1442`); they are not rewards or inventory. Rows are
//! indexed by [`Flavor`] in upstream order, and a raw index outside
//! [`FLAVOR_COUNT`] is rejected, never clamped.
//!
//! This is data only. The preference calculation, color names, feeding,
//! inventory serialization and every UI are not ported here.

use std::error::Error;
use std::fmt;

use crate::pokeblock_flavors::{Flavor, FLAVOR_COUNT};

/// `PBLOCK_CLR_RED`.
const PBLOCK_CLR_RED: u8 = 1;
/// `PBLOCK_CLR_BLUE`.
const PBLOCK_CLR_BLUE: u8 = 2;
/// `PBLOCK_CLR_PINK`.
const PBLOCK_CLR_PINK: u8 = 3;
/// `PBLOCK_CLR_GREEN`.
const PBLOCK_CLR_GREEN: u8 = 4;
/// `PBLOCK_CLR_YELLOW`.
const PBLOCK_CLR_YELLOW: u8 = 5;

/// A failed lookup in the favorite-Pokéblock table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoritePokeblockError {
    /// The flavor index is not below [`FLAVOR_COUNT`].
    UnknownFlavor(usize),
}

impl fmt::Display for FavoritePokeblockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlavor(index) => write!(
                f,
                "unknown favorite-Pokéblock flavor index `{index}` (there are {FLAVOR_COUNT})"
            ),
        }
    }
}

impl Error for FavoritePokeblockError {}

/// One reference recipe: the Pokéblock color, its flavor strengths and its feel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FavoritePokeblock {
    /// The `PBLOCK_CLR_*` id.
    pub color: u8,
    /// The strength of each flavor, in [`Flavor::ALL`] order.
    pub strengths: [u8; FLAVOR_COUNT],
    /// The feel value (`struct Pokeblock::feel`).
    pub feel: u8,
}

impl FavoritePokeblock {
    /// Returns the strength of `flavor` in this recipe.
    #[must_use]
    pub const fn strength(&self, flavor: Flavor) -> u8 {
        self.strengths[flavor.index()]
    }
}

/// `sFavoritePokeblocksTable`, in [`Flavor::ALL`] order.
const TABLE: [FavoritePokeblock; FLAVOR_COUNT] = [
    FavoritePokeblock {
        color: PBLOCK_CLR_RED,
        strengths: [20, 0, 0, 0, 0],
        feel: 20,
    },
    FavoritePokeblock {
        color: PBLOCK_CLR_BLUE,
        strengths: [0, 20, 0, 0, 0],
        feel: 20,
    },
    FavoritePokeblock {
        color: PBLOCK_CLR_PINK,
        strengths: [0, 0, 20, 0, 0],
        feel: 20,
    },
    FavoritePokeblock {
        color: PBLOCK_CLR_GREEN,
        strengths: [0, 0, 0, 20, 0],
        feel: 20,
    },
    FavoritePokeblock {
        color: PBLOCK_CLR_YELLOW,
        strengths: [0, 0, 0, 0, 20],
        feel: 20,
    },
];

/// Returns the five reference recipes in [`Flavor::ALL`] order.
#[must_use]
pub const fn favorite_pokeblocks() -> &'static [FavoritePokeblock; FLAVOR_COUNT] {
    &TABLE
}

/// Returns the reference recipe for `flavor`.
#[must_use]
pub const fn favorite_pokeblock(flavor: Flavor) -> FavoritePokeblock {
    TABLE[flavor.index()]
}

/// Returns the reference recipe at the raw flavor `index`.
///
/// # Errors
///
/// Returns [`FavoritePokeblockError::UnknownFlavor`] if `index` is not below
/// [`FLAVOR_COUNT`].
pub fn favorite_pokeblock_at(index: usize) -> Result<FavoritePokeblock, FavoritePokeblockError> {
    TABLE
        .get(index)
        .copied()
        .ok_or(FavoritePokeblockError::UnknownFlavor(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    use Flavor::{Bitter, Dry, Sour, Spicy, Sweet};

    /// The issue's pinned rows as `(color, spicy, dry, sweet, bitter, sour, feel)`.
    const PINNED: [(Flavor, [u8; 7]); FLAVOR_COUNT] = [
        (Spicy, [1, 20, 0, 0, 0, 0, 20]),
        (Dry, [2, 0, 20, 0, 0, 0, 20]),
        (Sweet, [3, 0, 0, 20, 0, 0, 20]),
        (Bitter, [4, 0, 0, 0, 20, 0, 20]),
        (Sour, [5, 0, 0, 0, 0, 20, 20]),
    ];

    fn tuple(recipe: FavoritePokeblock) -> [u8; 7] {
        let [spicy, dry, sweet, bitter, sour] = recipe.strengths;
        [recipe.color, spicy, dry, sweet, bitter, sour, recipe.feel]
    }

    #[test]
    fn every_row_matches_its_pinned_recipe() {
        for (flavor, expected) in PINNED {
            assert_eq!(tuple(favorite_pokeblock(flavor)), expected, "{flavor:?}");
            assert_eq!(
                tuple(favorite_pokeblock_at(flavor.index()).unwrap()),
                expected,
                "{flavor:?} by index"
            );
        }
    }

    #[test]
    fn iteration_follows_flavor_order() {
        let flavors: Vec<Flavor> = PINNED.iter().map(|(flavor, _)| *flavor).collect();
        assert_eq!(flavors, Flavor::ALL);
        for (index, recipe) in favorite_pokeblocks().iter().enumerate() {
            assert_eq!(*recipe, favorite_pokeblock(Flavor::ALL[index]));
        }
    }

    #[test]
    fn every_recipe_has_feel_twenty_and_one_flavor_at_twenty() {
        for flavor in Flavor::ALL {
            let recipe = favorite_pokeblock(flavor);
            assert_eq!(recipe.feel, 20, "{flavor:?}");
            for other in Flavor::ALL {
                let expected = if other == flavor { 20 } else { 0 };
                assert_eq!(recipe.strength(other), expected, "{flavor:?}/{other:?}");
            }
        }
    }

    #[test]
    fn out_of_range_indexes_are_rejected() {
        for bad in [FLAVOR_COUNT, FLAVOR_COUNT + 1, usize::MAX] {
            assert_eq!(
                favorite_pokeblock_at(bad),
                Err(FavoritePokeblockError::UnknownFlavor(bad))
            );
        }
    }

    #[test]
    fn the_error_names_the_offending_index() {
        assert_eq!(
            FavoritePokeblockError::UnknownFlavor(5).to_string(),
            "unknown favorite-Pokéblock flavor index `5` (there are 5)"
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
    fn upstream_source_matches_the_table() {
        let source = upstream_file("src/pokeblock.c");
        let header = upstream_file("include/pokeblock.h");

        let color_names: Vec<&str> = between(&header, "enum\n{", "};")
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        let color_id = |name: &str| {
            let position = color_names
                .iter()
                .position(|candidate| *candidate == name)
                .unwrap_or_else(|| panic!("`{name}` not found in pokeblock.h"));
            u8::try_from(position).unwrap()
        };

        let body = between(
            &source,
            "static const struct Pokeblock sFavoritePokeblocksTable[FLAVOR_COUNT] =\n{",
            "};",
        );
        let rows: Vec<&str> = body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(rows.len(), FLAVOR_COUNT);

        for (flavor, row) in Flavor::ALL.into_iter().zip(rows) {
            let (designator, record) = row.split_once('=').unwrap();
            let name = format!("FLAVOR_{}", format!("{flavor:?}").to_uppercase());
            assert_eq!(designator.trim(), format!("[{name}]"), "{flavor:?} slot");

            let fields: Vec<&str> = record
                .trim()
                .trim_start_matches('{')
                .trim_end_matches(|c| c == ',' || c == '}')
                .split(',')
                .map(str::trim)
                .collect();
            assert_eq!(fields.len(), 7, "{flavor:?} fields");

            let recipe = favorite_pokeblock(flavor);
            assert_eq!(recipe.color, color_id(fields[0]), "{flavor:?} color");
            for (strength, field) in recipe.strengths.iter().zip(&fields[1..6]) {
                assert_eq!(*strength, field.parse::<u8>().unwrap(), "{flavor:?}");
            }
            assert_eq!(recipe.feel, fields[6].parse::<u8>().unwrap(), "{flavor:?}");
        }
    }
}
