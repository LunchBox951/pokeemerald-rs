//! The flavor masks a black Pokéblock is reassigned from the Berry Blender.
//!
//! Source: `sBlackPokeblockFlavorFlags` in `src/berry_blender.c`
//! (`:905-917`), read at `:2464-2474`. When a blend comes out black, the
//! blender discards the computed flavors and picks one of these ten rows;
//! each row is a bitmask over the flavors, where bit `n` is set for the flavor
//! whose `FLAVOR_*` value is `n` (`include/constants/berry.h:13-18`: Spicy 0,
//! Dry 1, Sweet 2, Bitter 3, Sour 4). Every row carries exactly three flavors,
//! and the ten rows are the ten distinct three-of-five combinations.
//!
//! Data only: the random pick (`Random() % ARRAY_COUNT(..)` at `:2467`), the
//! strength of `2` the blender gives each set flavor (`:2468-2473`), the
//! black-color decision, and Pokéblock construction are not ported here. A row
//! index outside the table is refused rather than wrapped.

use std::error::Error;
use std::fmt;

use crate::pokeblock_flavors::Flavor;

/// The number of black-Pokéblock flavor rows
/// (`ARRAY_COUNT(sBlackPokeblockFlavorFlags)`).
pub const BLACK_POKEBLOCK_FLAVOR_ROW_COUNT: usize = 10;

/// The number of flavors every row carries.
pub const BLACK_POKEBLOCK_FLAVORS_PER_ROW: usize = 3;

/// The flavor masks in upstream order. Bit `n` is set when the flavor with
/// index `n` ([`Flavor::index`]) is part of the row.
pub const BLACK_POKEBLOCK_FLAVOR_MASKS: [u8; BLACK_POKEBLOCK_FLAVOR_ROW_COUNT] =
    [28, 22, 19, 26, 25, 14, 13, 11, 7, 21];

/// A failed lookup in the black-Pokéblock flavor table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlackPokeblockFlavorsError {
    /// The row is not below [`BLACK_POKEBLOCK_FLAVOR_ROW_COUNT`].
    InvalidRow(usize),
}

impl fmt::Display for BlackPokeblockFlavorsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRow(row) => write!(
                f,
                "black Pokéblock flavor row `{row}` is out of range (there are \
                 {BLACK_POKEBLOCK_FLAVOR_ROW_COUNT})"
            ),
        }
    }
}

impl Error for BlackPokeblockFlavorsError {}

/// Returns the flavor bitmask of black-Pokéblock row `row`.
///
/// # Errors
///
/// Returns [`BlackPokeblockFlavorsError::InvalidRow`] if `row` is not below
/// [`BLACK_POKEBLOCK_FLAVOR_ROW_COUNT`].
pub fn black_pokeblock_flavor_mask(row: usize) -> Result<u8, BlackPokeblockFlavorsError> {
    BLACK_POKEBLOCK_FLAVOR_MASKS
        .get(row)
        .copied()
        .ok_or(BlackPokeblockFlavorsError::InvalidRow(row))
}

/// Returns the three flavors of black-Pokéblock row `row`, in upstream flavor
/// order (Spicy, Dry, Sweet, Bitter, Sour).
///
/// # Errors
///
/// Returns [`BlackPokeblockFlavorsError::InvalidRow`] if `row` is not below
/// [`BLACK_POKEBLOCK_FLAVOR_ROW_COUNT`].
pub fn black_pokeblock_flavors(
    row: usize,
) -> Result<[Flavor; BLACK_POKEBLOCK_FLAVORS_PER_ROW], BlackPokeblockFlavorsError> {
    let mask = black_pokeblock_flavor_mask(row)?;
    let mut flavors = [Flavor::Spicy; BLACK_POKEBLOCK_FLAVORS_PER_ROW];
    let mut next = 0;
    for flavor in Flavor::ALL {
        if mask >> flavor.index() & 1 == 1 {
            flavors[next] = flavor;
            next += 1;
        }
    }
    Ok(flavors)
}

/// Returns whether black-Pokéblock row `row` includes `flavor`.
///
/// # Errors
///
/// Returns [`BlackPokeblockFlavorsError::InvalidRow`] if `row` is not below
/// [`BLACK_POKEBLOCK_FLAVOR_ROW_COUNT`].
pub fn black_pokeblock_has_flavor(
    row: usize,
    flavor: Flavor,
) -> Result<bool, BlackPokeblockFlavorsError> {
    Ok(black_pokeblock_flavor_mask(row)? >> flavor.index() & 1 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokeblock_flavors::FLAVOR_COUNT;

    #[test]
    fn masks_are_the_ten_rows_in_upstream_order() {
        assert_eq!(
            BLACK_POKEBLOCK_FLAVOR_MASKS,
            [28, 22, 19, 26, 25, 14, 13, 11, 7, 21]
        );
    }

    #[test]
    fn every_mask_has_exactly_three_flavor_bits_and_no_others() {
        for mask in BLACK_POKEBLOCK_FLAVOR_MASKS {
            assert_eq!(mask.count_ones() as usize, BLACK_POKEBLOCK_FLAVORS_PER_ROW);
            assert_eq!(mask >> FLAVOR_COUNT, 0, "{mask:#b}");
        }
    }

    #[test]
    fn every_three_of_five_combination_occurs_once() {
        let mut seen = [false; 1 << FLAVOR_COUNT];
        for mask in BLACK_POKEBLOCK_FLAVOR_MASKS {
            assert!(!seen[usize::from(mask)], "duplicate mask {mask}");
            seen[usize::from(mask)] = true;
        }
        let combinations = (0u8..1 << FLAVOR_COUNT)
            .filter(|mask| mask.count_ones() == 3)
            .count();
        assert_eq!(combinations, BLACK_POKEBLOCK_FLAVOR_ROW_COUNT);
        for mask in 0u8..1 << FLAVOR_COUNT {
            assert_eq!(seen[usize::from(mask)], mask.count_ones() == 3, "{mask}");
        }
    }

    #[test]
    fn row_zero_holds_sweet_bitter_sour() {
        assert_eq!(
            black_pokeblock_flavors(0),
            Ok([Flavor::Sweet, Flavor::Bitter, Flavor::Sour])
        );
    }

    #[test]
    fn row_eight_holds_spicy_dry_sweet() {
        assert_eq!(
            black_pokeblock_flavors(8),
            Ok([Flavor::Spicy, Flavor::Dry, Flavor::Sweet])
        );
    }

    #[test]
    fn flavor_lists_match_the_masks_for_every_row() {
        for (row, mask) in BLACK_POKEBLOCK_FLAVOR_MASKS.into_iter().enumerate() {
            let flavors = black_pokeblock_flavors(row).unwrap();
            let rebuilt = flavors.iter().fold(0u8, |acc, f| acc | 1 << f.index());
            assert_eq!(rebuilt, mask, "row {row}");
            for flavor in Flavor::ALL {
                assert_eq!(
                    black_pokeblock_has_flavor(row, flavor),
                    Ok(flavors.contains(&flavor)),
                    "row {row} {flavor:?}"
                );
            }
        }
    }

    #[test]
    fn invalid_rows_are_rejected() {
        let err = BlackPokeblockFlavorsError::InvalidRow(10);
        assert_eq!(black_pokeblock_flavor_mask(10), Err(err));
        assert_eq!(black_pokeblock_flavors(10), Err(err));
        assert_eq!(black_pokeblock_has_flavor(10, Flavor::Sour), Err(err));
        assert_eq!(
            black_pokeblock_flavor_mask(usize::MAX),
            Err(BlackPokeblockFlavorsError::InvalidRow(usize::MAX))
        );
    }
}
