//! The Battle Frontier banned-species list: the ten species the Frontier
//! refuses to admit.
//!
//! Source: `gFrontierBannedSpecies` in `src/frontier_util.c` (`:679-683`),
//! read at `:1981-1984` and `:2072-2082` and in `src/party_menu.c`
//! (`:5611-5613`). The upstream `0xFFFF` terminator is not a row here.
//!
//! Data and membership only: the egg, duplicate-species and held-item
//! eligibility checks, the caught-banned-species name list, and the party-menu
//! wiring are not ported here.

use crate::species::SpeciesId;

/// The number of species on the banned list (the terminator is not counted).
pub const FRONTIER_BANNED_SPECIES_COUNT: usize = 10;

/// The banned species in upstream order.
pub const FRONTIER_BANNED_SPECIES: [SpeciesId; FRONTIER_BANNED_SPECIES_COUNT] = [
    SpeciesId::MEW,
    SpeciesId::MEWTWO,
    SpeciesId::HO_OH,
    SpeciesId::LUGIA,
    SpeciesId::CELEBI,
    SpeciesId::KYOGRE,
    SpeciesId::GROUDON,
    SpeciesId::RAYQUAZA,
    SpeciesId::JIRACHI,
    SpeciesId::DEOXYS,
];

/// Returns whether the Battle Frontier refuses `species`.
#[must_use]
pub fn is_frontier_banned(species: SpeciesId) -> bool {
    FRONTIER_BANNED_SPECIES.contains(&species)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_the_ten_species_in_upstream_order() {
        assert_eq!(
            FRONTIER_BANNED_SPECIES,
            [
                SpeciesId(151),
                SpeciesId(150),
                SpeciesId(250),
                SpeciesId(249),
                SpeciesId(251),
                SpeciesId(404),
                SpeciesId(405),
                SpeciesId(406),
                SpeciesId(409),
                SpeciesId(410),
            ]
        );
    }

    #[test]
    fn every_listed_species_is_banned() {
        for species in FRONTIER_BANNED_SPECIES {
            assert!(is_frontier_banned(species), "{species:?}");
        }
    }

    #[test]
    fn unlisted_values_are_not_banned() {
        assert!(!is_frontier_banned(SpeciesId::NONE));
        assert!(!is_frontier_banned(SpeciesId(25)));
        assert!(!is_frontier_banned(SpeciesId(0xFFFF)));
    }
}
