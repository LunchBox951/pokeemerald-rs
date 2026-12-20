//! Lead party slot selection for field specials.

/// `SPECIES_NONE` (`include/constants/species.h:4`): an empty slot.
const SPECIES_NONE: u16 = 0;

/// `SPECIES_EGG` (`include/constants/species.h:418`).
const SPECIES_EGG: u16 = 412;

/// Returns the index of the first party entry that is neither an Egg nor
/// empty, as upstream's `GetLeadMonIndex` (`src/field_specials.c:1531-1542`)
/// does, or 0 when there is none, an empty party included. HP is not read.
///
/// `party_species_or_egg` holds one `MON_DATA_SPECIES_OR_EGG` value per slot
/// of the party the caller already counted (`CalculatePlayerPartyCount`).
/// Never fails and draws no random number.
///
/// Not modelled: decoding and counting the party, dispatching the special
/// and the callers that read the chosen slot.
#[must_use]
pub fn lead_mon_index(party_species_or_egg: &[u16]) -> usize {
    party_species_or_egg
        .iter()
        .position(|&species| species != SPECIES_EGG && species != SPECIES_NONE)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MUDKIP: u16 = 277;

    #[test]
    fn species_constants_match_the_header() {
        assert_eq!(SPECIES_NONE, 0);
        assert_eq!(SPECIES_EGG, 412);
    }

    #[test]
    fn an_empty_party_selects_slot_zero() {
        assert_eq!(lead_mon_index(&[]), 0);
    }

    #[test]
    fn a_lone_pokemon_is_slot_zero() {
        assert_eq!(lead_mon_index(&[MUDKIP]), 0);
    }

    #[test]
    fn eggs_ahead_of_a_pokemon_are_skipped() {
        assert_eq!(lead_mon_index(&[SPECIES_EGG, MUDKIP]), 1);
        assert_eq!(lead_mon_index(&[SPECIES_EGG, SPECIES_EGG, MUDKIP]), 2);
        let party = [
            SPECIES_EGG,
            SPECIES_EGG,
            SPECIES_EGG,
            SPECIES_EGG,
            SPECIES_EGG,
            MUDKIP,
        ];
        assert_eq!(lead_mon_index(&party), 5);
    }

    #[test]
    fn a_party_of_only_eggs_falls_back_to_slot_zero() {
        assert_eq!(lead_mon_index(&[SPECIES_EGG; 6]), 0);
        assert_eq!(lead_mon_index(&[SPECIES_EGG]), 0);
    }

    #[test]
    fn empty_entries_are_never_selected() {
        assert_eq!(lead_mon_index(&[SPECIES_NONE, MUDKIP]), 1);
        assert_eq!(lead_mon_index(&[SPECIES_NONE, SPECIES_EGG, MUDKIP]), 2);
        assert_eq!(lead_mon_index(&[SPECIES_NONE, SPECIES_EGG]), 0);
        assert_eq!(lead_mon_index(&[SPECIES_NONE; 6]), 0);
    }

    #[test]
    fn the_first_qualifying_entry_wins() {
        assert_eq!(lead_mon_index(&[MUDKIP, 252, 255]), 0);
        assert_eq!(lead_mon_index(&[SPECIES_EGG, 252, MUDKIP]), 1);
    }
}
