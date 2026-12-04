//! Mirage Island's daily value and party test.
//!
//! The island is present when the high half of a daily 32-bit value equals the
//! low half of a party member's personality (`src/time_events.c:12-52`). The
//! value lives in two saved variables ([`VAR_MIRAGE_RND_H`] and
//! [`VAR_MIRAGE_RND_L`], `include/constants/vars.h:54-55`) and advances once per
//! elapsed day through its own wrapping sequence, [`iso_randomize2`]
//! (`include/random.h:17`), which is not the global RNG's step.
//!
//! Reading the clock, deciding how many days have passed, calling the advance,
//! binding the script special and the map and weather updates belong to callers,
//! as does the unused first-time seeding.

use crate::event_data::{EventData, EventDataError};
use crate::rng::iso_randomize2;

/// Variable holding the high half of the daily value (`VAR_MIRAGE_RND_H`).
pub const VAR_MIRAGE_RND_H: u16 = 0x4024;
/// Variable holding the low half of the daily value (`VAR_MIRAGE_RND_L`).
pub const VAR_MIRAGE_RND_L: u16 = 0x4025;
/// Number of party slots the presence test reads (`PARTY_SIZE`).
pub const PARTY_SIZE: usize = 6;

/// One party slot as the presence test sees it: only the decoded species and
/// personality. Fainted and Egg entries carry no extra flag because upstream
/// does not look at one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartySlot {
    /// National species id; zero marks an empty slot.
    pub species: u16,
    /// The 32-bit personality value.
    pub personality: u32,
}

/// Reads the daily value, high half first (`GetMirageRnd`).
///
/// # Errors
///
/// Returns the [`EventDataError`] of a failed variable read.
pub fn mirage_rnd(data: &EventData) -> Result<u32, EventDataError> {
    let high = u32::from(data.var_get(VAR_MIRAGE_RND_H)?);
    let low = u32::from(data.var_get(VAR_MIRAGE_RND_L)?);
    Ok((high << 16) | low)
}

/// Stores `rnd` as its two halves (`SetMirageRnd`).
///
/// # Errors
///
/// Returns the [`EventDataError`] of a failed variable write.
pub fn set_mirage_rnd(data: &mut EventData, rnd: u32) -> Result<(), EventDataError> {
    let [h0, h1, l0, l1] = rnd.to_be_bytes();
    data.var_set(VAR_MIRAGE_RND_H, u16::from_be_bytes([h0, h1]))?;
    data.var_set(VAR_MIRAGE_RND_L, u16::from_be_bytes([l0, l1]))
}

/// Advances the stored daily value by `days` steps (`UpdateMirageRnd`). Zero
/// days leaves the value as read. Only the two variables change.
///
/// # Errors
///
/// Returns the [`EventDataError`] of a failed variable access.
pub fn update_mirage_rnd(data: &mut EventData, days: u16) -> Result<(), EventDataError> {
    let mut rnd = mirage_rnd(data)?;
    for _ in 0..days {
        rnd = iso_randomize2(rnd);
    }
    set_mirage_rnd(data, rnd)
}

/// Tests the first [`PARTY_SIZE`] slots of `party` against `daily`
/// (`IsMirageIslandPresent`). A slot counts when its species is nonzero and its
/// personality's low 16 bits equal the high 16 bits of `daily`. Fainted and Egg
/// entries are not excluded, and slots past the sixth are not read.
#[must_use]
pub fn is_mirage_island_present(daily: u32, party: &[PartySlot]) -> bool {
    let wanted = daily >> 16;
    party
        .iter()
        .take(PARTY_SIZE)
        .any(|slot| slot.species != 0 && (slot.personality & 0xFFFF) == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    const SPECIES_EGG: u16 = 412;
    const WURMPLE: u16 = 290;
    const DAILY: u32 = 0x1234_5678;
    const MATCHING: u32 = 0xABCD_1234;
    const SWAPPED: u32 = 0x1234_ABCD;

    fn data_with(rnd: u32) -> EventData {
        let mut data = EventData::new();
        set_mirage_rnd(&mut data, rnd).unwrap();
        data
    }

    fn slot(species: u16, personality: u32) -> PartySlot {
        PartySlot {
            species,
            personality,
        }
    }

    fn filler() -> PartySlot {
        slot(WURMPLE, 0xFFFF_FFFF)
    }

    #[test]
    fn seed_zero_advances_by_the_pinned_sequence() {
        let expected = [
            (0_u16, 0x0000_0000_u32),
            (1, 0x0000_3039),
            (2, 0xD3DC_167E),
            (3, 0xA704_27DF),
        ];
        for (days, value) in expected {
            let mut data = data_with(0);
            update_mirage_rnd(&mut data, days).unwrap();
            assert_eq!(mirage_rnd(&data).unwrap(), value, "{days} days");
        }
    }

    #[test]
    fn the_all_ones_seed_wraps_in_one_day() {
        let mut data = data_with(0xFFFF_FFFF);
        update_mirage_rnd(&mut data, 1).unwrap();
        assert_eq!(mirage_rnd(&data).unwrap(), 0xBE39_E1CC);
    }

    #[test]
    fn advancing_by_days_equals_advancing_one_day_at_a_time() {
        let mut together = data_with(0xDEAD_BEEF);
        update_mirage_rnd(&mut together, 5).unwrap();
        let mut stepped = data_with(0xDEAD_BEEF);
        for _ in 0..5 {
            update_mirage_rnd(&mut stepped, 1).unwrap();
        }
        assert_eq!(
            mirage_rnd(&together).unwrap(),
            mirage_rnd(&stepped).unwrap()
        );
    }

    #[test]
    fn the_halves_round_trip_through_their_variables() {
        let mut data = EventData::new();
        set_mirage_rnd(&mut data, 0x1234_ABCD).unwrap();
        assert_eq!(data.var_get(0x4024).unwrap(), 0x1234);
        assert_eq!(data.var_get(0x4025).unwrap(), 0xABCD);
        assert_eq!(mirage_rnd(&data).unwrap(), 0x1234_ABCD);

        data.var_set(0x4024, 0xFFFF).unwrap();
        data.var_set(0x4025, 0x0001).unwrap();
        assert_eq!(mirage_rnd(&data).unwrap(), 0xFFFF_0001);
    }

    #[test]
    fn other_event_data_and_the_global_rng_are_untouched() {
        let mut data = EventData::new();
        data.flag_set(0x0801).unwrap();
        data.var_set(0x4023, 0x7777).unwrap();
        data.var_set(0x4026, 0x1357).unwrap();
        data.var_set(0x8004, 0x2468).unwrap();
        set_mirage_rnd(&mut data, 0x0102_0304).unwrap();
        let before = data.clone();

        let mut rng = Rng::new(0xC0FF_EE11);
        let mut twin = rng.clone();
        update_mirage_rnd(&mut data, 3).unwrap();

        assert_eq!(data.flag_bytes(), before.flag_bytes());
        for (index, (after, prior)) in data.vars_raw().iter().zip(before.vars_raw()).enumerate() {
            let id = 0x4000 + u16::try_from(index).unwrap();
            if id == VAR_MIRAGE_RND_H || id == VAR_MIRAGE_RND_L {
                continue;
            }
            assert_eq!(after, prior, "variable {id:#06x}");
        }
        assert_eq!(data.var_get(0x8004).unwrap(), 0x2468);
        for _ in 0..4 {
            assert_eq!(rng.next_u32(), twin.next_u32());
        }
    }

    #[test]
    fn a_personality_whose_low_half_is_the_daily_high_half_matches() {
        assert!(is_mirage_island_present(DAILY, &[slot(WURMPLE, MATCHING)]));
    }

    #[test]
    fn a_personality_whose_high_half_is_the_daily_high_half_does_not() {
        assert!(!is_mirage_island_present(DAILY, &[slot(WURMPLE, SWAPPED)]));
    }

    #[test]
    fn the_daily_low_half_is_not_compared() {
        assert!(!is_mirage_island_present(
            DAILY,
            &[slot(WURMPLE, 0x0000_5678)]
        ));
    }

    #[test]
    fn an_empty_slot_cannot_match() {
        assert!(!is_mirage_island_present(DAILY, &[slot(0, MATCHING)]));
        assert!(!is_mirage_island_present(DAILY, &[]));
    }

    #[test]
    fn a_fainted_entry_still_matches() {
        // The test reads species and personality only; a fainted member is
        // indistinguishable from a healthy one.
        assert!(is_mirage_island_present(DAILY, &[slot(WURMPLE, MATCHING)]));
    }

    #[test]
    fn an_egg_entry_still_matches() {
        assert!(is_mirage_island_present(
            DAILY,
            &[filler(), slot(SPECIES_EGG, MATCHING)]
        ));
    }

    #[test]
    fn the_sixth_slot_matches() {
        let mut party = [filler(); PARTY_SIZE];
        party[PARTY_SIZE - 1] = slot(WURMPLE, MATCHING);
        assert!(is_mirage_island_present(DAILY, &party));
    }

    #[test]
    fn every_slot_position_matches() {
        for position in 0..PARTY_SIZE {
            let mut party = [filler(); PARTY_SIZE];
            party[position] = slot(WURMPLE, MATCHING);
            assert!(is_mirage_island_present(DAILY, &party), "slot {position}");
        }
    }

    #[test]
    fn a_seventh_entry_is_not_read() {
        let mut party = [filler(); PARTY_SIZE + 1];
        party[PARTY_SIZE] = slot(WURMPLE, MATCHING);
        assert!(!is_mirage_island_present(DAILY, &party));
    }
}
