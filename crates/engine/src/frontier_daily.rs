//! Saved daily rotations for the Battle Frontier's Maniac and Gambler.
//!
//! Each rotation is an ordinary saved variable that advances by the days
//! elapsed since the last visit. Where the elapsed days come from, the daily
//! orchestration, and what each rotation position means are left to callers.

use crate::event_data::{EventData, VARS_END, VARS_START};

/// Index of the facility the Frontier Maniac talks about
/// (`VAR_FRONTIER_MANIAC_FACILITY`, `include/constants/vars.h:66`).
pub const VAR_FRONTIER_MANIAC_FACILITY: u16 = 0x402F;
/// Index of the challenge the Frontier Gambler asks for
/// (`VAR_FRONTIER_GAMBLER_CHALLENGE`, `include/constants/vars.h:67`).
pub const VAR_FRONTIER_GAMBLER_CHALLENGE: u16 = 0x4030;

/// Length of the Maniac's rotation (`FRONTIER_MANIAC_FACILITY_COUNT`,
/// `include/constants/battle_frontier.h:82`). It is not the seven facilities.
pub const FRONTIER_MANIAC_FACILITY_COUNT: u16 = 10;
/// Length of the Gambler's rotation (`FRONTIER_GAMBLER_CHALLENGE_COUNT`,
/// `include/constants/battle_frontier.h:112`).
pub const FRONTIER_GAMBLER_CHALLENGE_COUNT: u16 = 12;

const _: () = assert!(VAR_FRONTIER_MANIAC_FACILITY >= VARS_START);
const _: () = assert!(VAR_FRONTIER_GAMBLER_CHALLENGE <= VARS_END);

/// Advances the Maniac's rotation by `days_since` days
/// (`UpdateFrontierManiac`, `src/field_specials.c:2053-2058`).
pub fn update_frontier_maniac(data: &mut EventData, days_since: u16) {
    advance(
        data,
        VAR_FRONTIER_MANIAC_FACILITY,
        FRONTIER_MANIAC_FACILITY_COUNT,
        days_since,
    );
}

/// Advances the Gambler's rotation by `days_since` days
/// (`UpdateFrontierGambler`, `src/field_specials.c:2817-2822`).
pub fn update_frontier_gambler(data: &mut EventData, days_since: u16) {
    advance(
        data,
        VAR_FRONTIER_GAMBLER_CHALLENGE,
        FRONTIER_GAMBLER_CHALLENGE_COUNT,
        days_since,
    );
}

/// The sum wraps as a `u16` before the remainder, as the 16-bit variable
/// store does upstream.
fn advance(data: &mut EventData, var: u16, count: u16, days_since: u16) {
    let old = data
        .var_get(var)
        .expect("rotation variables are ordinary saved variables");
    data.var_set(var, old.wrapping_add(days_since) % count)
        .expect("rotation variables are ordinary saved variables");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::block::SaveBlock1;

    type Update = fn(&mut EventData, u16);

    fn run(update: Update, var: u16, old: u16, days: u16) -> u16 {
        let mut data = EventData::default();
        data.var_set(var, old).unwrap();
        update(&mut data, days);
        data.var_get(var).unwrap()
    }

    fn assert_same_storage(actual: &EventData, expected: &EventData) {
        assert_eq!(actual.flag_bytes(), expected.flag_bytes());
        assert_eq!(actual.vars_raw(), expected.vars_raw());
    }

    #[test]
    fn constants_match_upstream_headers() {
        assert_eq!(VAR_FRONTIER_MANIAC_FACILITY, 0x402F);
        assert_eq!(VAR_FRONTIER_GAMBLER_CHALLENGE, 0x4030);
        assert_eq!(FRONTIER_MANIAC_FACILITY_COUNT, 10);
        assert_eq!(FRONTIER_GAMBLER_CHALLENGE_COUNT, 12);
    }

    #[test]
    fn maniac_rotation_wraps_the_sum_before_the_remainder() {
        let cases = [(0, 0, 0), (9, 1, 0), (9, 65535, 8), (65535, 2, 1)];
        for (old, days, expected) in cases {
            assert_eq!(
                run(
                    update_frontier_maniac,
                    VAR_FRONTIER_MANIAC_FACILITY,
                    old,
                    days
                ),
                expected,
                "({old}, {days})"
            );
        }
    }

    #[test]
    fn gambler_rotation_wraps_the_sum_before_the_remainder() {
        let cases = [(0, 0, 0), (11, 1, 0), (11, 65535, 10), (65535, 2, 1)];
        for (old, days, expected) in cases {
            assert_eq!(
                run(
                    update_frontier_gambler,
                    VAR_FRONTIER_GAMBLER_CHALLENGE,
                    old,
                    days
                ),
                expected,
                "({old}, {days})"
            );
        }
    }

    #[test]
    fn each_update_changes_only_its_own_variable() {
        let mut data = EventData::default();
        data.var_set(VAR_FRONTIER_MANIAC_FACILITY, 7).unwrap();
        data.var_set(VAR_FRONTIER_GAMBLER_CHALLENGE, 11).unwrap();
        data.var_set(VAR_FRONTIER_GAMBLER_CHALLENGE + 1, 0x1234)
            .unwrap();
        data.var_set(VAR_FRONTIER_MANIAC_FACILITY - 1, 0x4321)
            .unwrap();
        data.flag_set(100).unwrap();
        let before = data.clone();

        update_frontier_maniac(&mut data, 5);
        assert_eq!(data.var_get(VAR_FRONTIER_MANIAC_FACILITY), Ok(2));
        let mut expected = before.clone();
        expected.var_set(VAR_FRONTIER_MANIAC_FACILITY, 2).unwrap();
        assert_same_storage(&data, &expected);

        update_frontier_gambler(&mut data, 5);
        expected.var_set(VAR_FRONTIER_GAMBLER_CHALLENGE, 4).unwrap();
        assert_same_storage(&data, &expected);
    }

    #[test]
    fn rotations_survive_a_save_round_trip() {
        let mut block = SaveBlock1::default();
        update_frontier_maniac(&mut block.event_data, 13);
        update_frontier_gambler(&mut block.event_data, 14);
        let bytes = block.to_bytes(0x1234_5678);
        let restored = SaveBlock1::from_bytes(&bytes, 0x1234_5678).unwrap();

        assert_eq!(
            restored.event_data.var_get(VAR_FRONTIER_MANIAC_FACILITY),
            Ok(3)
        );
        assert_eq!(
            restored.event_data.var_get(VAR_FRONTIER_GAMBLER_CHALLENGE),
            Ok(2)
        );
    }
}
