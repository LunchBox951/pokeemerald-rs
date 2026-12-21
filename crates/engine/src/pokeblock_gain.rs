//! A nature's net preference for a Pokéblock's flavors.
//!
//! Re-expresses the arithmetic of `PokeblockGetGain` (`src/pokeblock.c:1407-1419`).
//! Color and feel take no part, and no random number is drawn.

use assets::pokeblock_flavors::{nature_row, FLAVOR_COUNT};
use assets::AssetError;

/// Returns how much `nature` likes a Pokéblock with the given flavor `strengths`.
///
/// `strengths` is in Spicy, Dry, Sweet, Bitter, Sour order and `nature` is the
/// Gen III numeric nature id. The gain is the sum of each strength times the
/// nature's signed entry for that flavor, so equal liked and disliked strengths
/// cancel. A nature has at most one liked and one disliked flavor, which keeps
/// the result within `-255..=255`.
///
/// # Errors
///
/// Returns [`AssetError::UnknownNature`] if `nature` is not a valid nature id.
pub fn pokeblock_gain(nature: u8, strengths: [u8; FLAVOR_COUNT]) -> Result<i16, AssetError> {
    let row = nature_row(nature)?;
    Ok(row
        .into_iter()
        .zip(strengths)
        .map(|(sign, strength)| i16::from(sign) * i16::from(strength))
        .sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    use assets::pokeblock_flavors::NATURE_COUNT;

    const NEUTRAL_NATURES: [u8; 5] = [0, 6, 12, 18, 24];
    const LONELY: u8 = 1;
    const MODEST: u8 = 15;

    #[test]
    fn lonely_likes_spicy_and_dislikes_sour() {
        assert_eq!(pokeblock_gain(LONELY, [10, 0, 0, 0, 3]), Ok(7));
    }

    #[test]
    fn a_fully_disliked_flavor_gives_the_most_negative_gain() {
        assert_eq!(pokeblock_gain(LONELY, [0, 0, 0, 0, 255]), Ok(-255));
    }

    #[test]
    fn a_fully_liked_flavor_gives_the_most_positive_gain() {
        assert_eq!(pokeblock_gain(LONELY, [255, 0, 0, 0, 0]), Ok(255));
    }

    #[test]
    fn equal_liked_and_disliked_strengths_cancel() {
        assert_eq!(pokeblock_gain(LONELY, [255; FLAVOR_COUNT]), Ok(0));
    }

    #[test]
    fn modest_dislikes_spicy_and_likes_dry() {
        assert_eq!(pokeblock_gain(MODEST, [10, 30, 0, 0, 0]), Ok(20));
    }

    #[test]
    fn neutral_natures_ignore_every_strength() {
        for nature in NEUTRAL_NATURES {
            for strengths in [
                [0; FLAVOR_COUNT],
                [255; FLAVOR_COUNT],
                [1, 2, 3, 4, 5],
                [255, 0, 255, 0, 255],
            ] {
                assert_eq!(pokeblock_gain(nature, strengths), Ok(0));
            }
        }
    }

    #[test]
    fn all_zero_strengths_give_zero_for_every_nature() {
        for nature in 0..NATURE_COUNT {
            let nature = u8::try_from(nature).unwrap();
            assert_eq!(pokeblock_gain(nature, [0; FLAVOR_COUNT]), Ok(0));
        }
    }

    #[test]
    fn unknown_natures_return_the_asset_error() {
        for nature in [25, 255] {
            assert_eq!(
                pokeblock_gain(nature, [1; FLAVOR_COUNT]),
                Err(AssetError::UnknownNature(nature))
            );
        }
    }
}
