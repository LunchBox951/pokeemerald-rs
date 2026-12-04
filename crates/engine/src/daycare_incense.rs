//! Day Care held-incense correction of the egg species.
//!
//! Upstream's `AlterEggSpeciesWithIncenseItem` (`src/daycare.c:731-748`)
//! replaces a proposed Wynaut or Azurill egg with its ordinary form unless a
//! parent holds the matching incense. [`alter_egg_species_with_incense`] is
//! that decision as a pure function of the proposed species and the items the
//! two parents hold.
//!
//! Compatibility, finding the base species, choosing parents, reading the
//! held items out of the Day Care slots and building the egg
//! (`src/daycare.c:811-815`) belong to callers.

use assets::items::ItemId;
use assets::species::SpeciesId;

/// Returns the species the Day Care egg actually hatches into.
///
/// `species` is the proposed egg species, and `first_parent_item` and
/// `second_parent_item` are the items held by the two Day Care parents, in
/// slot order. Either parent may supply the incense, so the order does not
/// matter.
///
/// - Wynaut becomes Wobbuffet unless a parent holds Lax Incense.
/// - Azurill becomes Marill unless a parent holds Sea Incense.
/// - Every other species is returned unchanged, including Wobbuffet and
///   Marill, and the wrong incense never qualifies.
///
/// Nothing is drawn from the RNG and no save data is read or written.
#[must_use]
pub fn alter_egg_species_with_incense(
    species: SpeciesId,
    first_parent_item: ItemId,
    second_parent_item: ItemId,
) -> SpeciesId {
    let held = |incense: ItemId| first_parent_item == incense || second_parent_item == incense;
    if species == SpeciesId::WYNAUT && !held(ItemId::LAX_INCENSE) {
        SpeciesId::WOBBUFFET
    } else if species == SpeciesId::AZURILL && !held(ItemId::SEA_INCENSE) {
        SpeciesId::MARILL
    } else {
        species
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values pinned from include/constants/species.h:187,206,356,366 and
    // include/constants/items.h:250-251.
    #[test]
    fn typed_ids_match_upstream_values() {
        assert_eq!(SpeciesId::MARILL.index(), 183);
        assert_eq!(SpeciesId::WOBBUFFET.index(), 202);
        assert_eq!(SpeciesId::AZURILL.index(), 350);
        assert_eq!(SpeciesId::WYNAUT.index(), 360);
        assert_eq!(ItemId::SEA_INCENSE.index(), 220);
        assert_eq!(ItemId::LAX_INCENSE.index(), 221);
    }

    #[test]
    fn wynaut_stays_with_lax_incense_on_first_parent() {
        let got =
            alter_egg_species_with_incense(SpeciesId::WYNAUT, ItemId::LAX_INCENSE, ItemId::NONE);
        assert_eq!(got, SpeciesId::WYNAUT);
    }

    #[test]
    fn wynaut_stays_with_lax_incense_on_second_parent() {
        let got =
            alter_egg_species_with_incense(SpeciesId::WYNAUT, ItemId::NONE, ItemId::LAX_INCENSE);
        assert_eq!(got, SpeciesId::WYNAUT);
    }

    #[test]
    fn wynaut_stays_with_lax_incense_on_both_parents() {
        let got = alter_egg_species_with_incense(
            SpeciesId::WYNAUT,
            ItemId::LAX_INCENSE,
            ItemId::LAX_INCENSE,
        );
        assert_eq!(got, SpeciesId::WYNAUT);
    }

    #[test]
    fn wynaut_becomes_wobbuffet_without_incense() {
        let got = alter_egg_species_with_incense(SpeciesId::WYNAUT, ItemId::NONE, ItemId::NONE);
        assert_eq!(got, SpeciesId::WOBBUFFET);
    }

    #[test]
    fn azurill_stays_with_sea_incense_on_first_parent() {
        let got =
            alter_egg_species_with_incense(SpeciesId::AZURILL, ItemId::SEA_INCENSE, ItemId::NONE);
        assert_eq!(got, SpeciesId::AZURILL);
    }

    #[test]
    fn azurill_stays_with_sea_incense_on_second_parent() {
        let got =
            alter_egg_species_with_incense(SpeciesId::AZURILL, ItemId::NONE, ItemId::SEA_INCENSE);
        assert_eq!(got, SpeciesId::AZURILL);
    }

    #[test]
    fn azurill_stays_with_sea_incense_on_both_parents() {
        let got = alter_egg_species_with_incense(
            SpeciesId::AZURILL,
            ItemId::SEA_INCENSE,
            ItemId::SEA_INCENSE,
        );
        assert_eq!(got, SpeciesId::AZURILL);
    }

    #[test]
    fn azurill_becomes_marill_without_incense() {
        let got = alter_egg_species_with_incense(SpeciesId::AZURILL, ItemId::NONE, ItemId::NONE);
        assert_eq!(got, SpeciesId::MARILL);
    }

    #[test]
    fn wrong_incense_does_not_qualify() {
        for (first, second) in [
            (ItemId::SEA_INCENSE, ItemId::NONE),
            (ItemId::NONE, ItemId::SEA_INCENSE),
            (ItemId::SEA_INCENSE, ItemId::SEA_INCENSE),
        ] {
            assert_eq!(
                alter_egg_species_with_incense(SpeciesId::WYNAUT, first, second),
                SpeciesId::WOBBUFFET,
                "Sea Incense must not keep Wynaut ({first:?}, {second:?})"
            );
        }
        for (first, second) in [
            (ItemId::LAX_INCENSE, ItemId::NONE),
            (ItemId::NONE, ItemId::LAX_INCENSE),
            (ItemId::LAX_INCENSE, ItemId::LAX_INCENSE),
        ] {
            assert_eq!(
                alter_egg_species_with_incense(SpeciesId::AZURILL, first, second),
                SpeciesId::MARILL,
                "Lax Incense must not keep Azurill ({first:?}, {second:?})"
            );
        }
    }

    #[test]
    fn right_incense_on_one_parent_wins_over_wrong_incense_on_the_other() {
        assert_eq!(
            alter_egg_species_with_incense(
                SpeciesId::WYNAUT,
                ItemId::SEA_INCENSE,
                ItemId::LAX_INCENSE
            ),
            SpeciesId::WYNAUT
        );
        assert_eq!(
            alter_egg_species_with_incense(
                SpeciesId::AZURILL,
                ItemId::SEA_INCENSE,
                ItemId::LAX_INCENSE
            ),
            SpeciesId::AZURILL
        );
    }

    #[test]
    fn other_species_are_unchanged() {
        let items = [ItemId::NONE, ItemId::LAX_INCENSE, ItemId::SEA_INCENSE];
        let species = [
            SpeciesId::NONE,
            SpeciesId::WOBBUFFET,
            SpeciesId::MARILL,
            SpeciesId::AZUMARILL,
            SpeciesId::PICHU,
        ];
        for proposed in species {
            for first in items {
                for second in items {
                    assert_eq!(
                        alter_egg_species_with_incense(proposed, first, second),
                        proposed,
                        "{proposed:?} with ({first:?}, {second:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn every_species_other_than_the_two_babies_is_unchanged() {
        for index in 0..=u16::MAX {
            let proposed = SpeciesId(index);
            if proposed == SpeciesId::WYNAUT || proposed == SpeciesId::AZURILL {
                continue;
            }
            assert_eq!(
                alter_egg_species_with_incense(proposed, ItemId::NONE, ItemId::NONE),
                proposed
            );
        }
    }

    #[test]
    fn signature_takes_only_species_and_items() {
        // No RNG, event data or save block parameter: this coerces only if the
        // function is exactly (SpeciesId, ItemId, ItemId) -> SpeciesId.
        let _: fn(SpeciesId, ItemId, ItemId) -> SpeciesId = alter_egg_species_with_incense;
    }
}
