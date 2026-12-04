//! The Battle Frontier gambler's win-or-loss settlement
//! (`FrontierGamblerSetWonOrLost`, `src/field_specials.c:2868-2899`; called from
//! `src/frontier_util.c:801,805,809`).
//!
//! After a Frontier challenge the game settles a placed wager when the facility and battle mode
//! just played match the challenge the gambler accepted. [`EventData::frontier_gambler_set_won_or_lost`]
//! is that transition. It reads the accepted challenge, the facility and the battle mode from
//! saved variables, so the caller supplies only whether the challenge was won.
//!
//! Not modelled here: the daily challenge rotation, placing a wager, amounts and payouts, the
//! gambler's messages, Battle Point arithmetic and the battles themselves.

use crate::event_data::{EventData, EventDataError};

/// The challenge the gambler most recently accepted, as an index into [`FRONTIER_CHALLENGES`]
/// (`VAR_FRONTIER_GAMBLER_SET_CHALLENGE`, `include/constants/vars.h:68`). The settlement compares
/// against this, not against the rotating `VAR_FRONTIER_GAMBLER_CHALLENGE` (`vars.h:67`).
pub const VAR_FRONTIER_GAMBLER_SET_CHALLENGE: u16 = 0x4031;
/// The wager's state, one of the `FRONTIER_GAMBLER_*` values below
/// (`VAR_FRONTIER_GAMBLER_STATE`, `include/constants/vars.h:70`).
pub const VAR_FRONTIER_GAMBLER_STATE: u16 = 0x4033;
/// The battle mode of the challenge just played (`VAR_FRONTIER_BATTLE_MODE`,
/// `include/constants/vars.h:226`), one of the `FRONTIER_MODE_*` values below.
pub const VAR_FRONTIER_BATTLE_MODE: u16 = 0x40CE;
/// The facility of the challenge just played (`VAR_FRONTIER_FACILITY`,
/// `include/constants/vars.h:227`), one of the `FRONTIER_FACILITY_*` values below.
pub const VAR_FRONTIER_FACILITY: u16 = 0x40CF;

/// No wager is open (`FRONTIER_GAMBLER_WAITING`, `include/constants/battle_frontier.h:102`).
pub const FRONTIER_GAMBLER_WAITING: u16 = 0;
/// A wager is open and unsettled (`FRONTIER_GAMBLER_PLACED_BET`,
/// `include/constants/battle_frontier.h:103`). The only state the settlement changes.
pub const FRONTIER_GAMBLER_PLACED_BET: u16 = 1;
/// The wager's challenge was won (`FRONTIER_GAMBLER_WON`, `include/constants/battle_frontier.h:104`).
pub const FRONTIER_GAMBLER_WON: u16 = 2;
/// The wager's challenge was lost (`FRONTIER_GAMBLER_LOST`, `include/constants/battle_frontier.h:105`).
pub const FRONTIER_GAMBLER_LOST: u16 = 3;

/// Battle Tower (`FRONTIER_FACILITY_TOWER`, `include/constants/battle_frontier.h:9`).
pub const FRONTIER_FACILITY_TOWER: u16 = 0;
/// Battle Dome (`FRONTIER_FACILITY_DOME`, `include/constants/battle_frontier.h:10`).
pub const FRONTIER_FACILITY_DOME: u16 = 1;
/// Battle Palace (`FRONTIER_FACILITY_PALACE`, `include/constants/battle_frontier.h:11`).
pub const FRONTIER_FACILITY_PALACE: u16 = 2;
/// Battle Arena (`FRONTIER_FACILITY_ARENA`, `include/constants/battle_frontier.h:12`).
pub const FRONTIER_FACILITY_ARENA: u16 = 3;
/// Battle Factory (`FRONTIER_FACILITY_FACTORY`, `include/constants/battle_frontier.h:13`).
pub const FRONTIER_FACILITY_FACTORY: u16 = 4;
/// Battle Pike (`FRONTIER_FACILITY_PIKE`, `include/constants/battle_frontier.h:14`).
pub const FRONTIER_FACILITY_PIKE: u16 = 5;
/// Battle Pyramid (`FRONTIER_FACILITY_PYRAMID`, `include/constants/battle_frontier.h:15`).
pub const FRONTIER_FACILITY_PYRAMID: u16 = 6;

/// Singles (`FRONTIER_MODE_SINGLES`, `include/constants/battle_frontier.h:21`).
pub const FRONTIER_MODE_SINGLES: u16 = 0;
/// Doubles (`FRONTIER_MODE_DOUBLES`, `include/constants/battle_frontier.h:22`).
pub const FRONTIER_MODE_DOUBLES: u16 = 1;
/// Multis (`FRONTIER_MODE_MULTIS`, `include/constants/battle_frontier.h:23`).
pub const FRONTIER_MODE_MULTIS: u16 = 2;

/// Number of challenges the gambler can accept.
pub const FRONTIER_CHALLENGE_COUNT: usize = 12;

/// Packs a facility and a mode as the catalogue stores them: the facility in the high byte
/// (`FRONTIER_CHALLENGE`, `include/constants/battle_frontier.h:6`).
const fn challenge_identity(facility: u16, mode: u16) -> u16 {
    (facility << 8) + mode
}

/// The packed identity of each challenge the gambler can accept, indexed by the value stored in
/// [`VAR_FRONTIER_GAMBLER_SET_CHALLENGE`] (`sFrontierChallenges`, `src/field_specials.c:2870-2883`).
///
/// The order is the gambler's, not the facility ids': Tower, Dome, Factory, Palace, Arena, Pike,
/// Pyramid, each with the modes it offers.
pub const FRONTIER_CHALLENGES: [u16; FRONTIER_CHALLENGE_COUNT] = [
    challenge_identity(FRONTIER_FACILITY_TOWER, FRONTIER_MODE_SINGLES),
    challenge_identity(FRONTIER_FACILITY_TOWER, FRONTIER_MODE_DOUBLES),
    challenge_identity(FRONTIER_FACILITY_TOWER, FRONTIER_MODE_MULTIS),
    challenge_identity(FRONTIER_FACILITY_DOME, FRONTIER_MODE_SINGLES),
    challenge_identity(FRONTIER_FACILITY_DOME, FRONTIER_MODE_DOUBLES),
    challenge_identity(FRONTIER_FACILITY_FACTORY, FRONTIER_MODE_SINGLES),
    challenge_identity(FRONTIER_FACILITY_FACTORY, FRONTIER_MODE_DOUBLES),
    challenge_identity(FRONTIER_FACILITY_PALACE, FRONTIER_MODE_SINGLES),
    challenge_identity(FRONTIER_FACILITY_PALACE, FRONTIER_MODE_DOUBLES),
    challenge_identity(FRONTIER_FACILITY_ARENA, FRONTIER_MODE_SINGLES),
    challenge_identity(FRONTIER_FACILITY_PIKE, FRONTIER_MODE_SINGLES),
    challenge_identity(FRONTIER_FACILITY_PYRAMID, FRONTIER_MODE_SINGLES),
];

impl EventData {
    /// Settles an open Frontier Gambler wager after a challenge
    /// (`FrontierGamblerSetWonOrLost`, `src/field_specials.c:2868-2899`) and returns whether it
    /// did.
    ///
    /// With [`VAR_FRONTIER_GAMBLER_STATE`] at [`FRONTIER_GAMBLER_PLACED_BET`], the packed
    /// facility and battle mode just played are compared with the catalogue entry the stored
    /// [`VAR_FRONTIER_GAMBLER_SET_CHALLENGE`] indexes. On a match the state becomes
    /// [`FRONTIER_GAMBLER_WON`] when `won` and [`FRONTIER_GAMBLER_LOST`] otherwise. Every other
    /// case, including any other state or a facility or mode mismatch, changes nothing and
    /// returns `false`. No other variable is written, and nothing draws from the RNG.
    ///
    /// The packing is the upstream integer arithmetic, `(facility << 8) + mode` with no byte
    /// limit, so a mode value of 0x100 or more carries into the facility byte exactly as it does
    /// upstream.
    ///
    /// A stored challenge at or beyond [`FRONTIER_CHALLENGE_COUNT`] has no catalogue entry.
    /// Upstream indexes past the end of its table there (undefined behaviour in C); this settles
    /// nothing instead.
    ///
    /// # Errors
    ///
    /// Returns [`EventDataError::OutOfRange`] if a variable access fails. The ids used here are
    /// all ordinary variables, so this does not occur.
    pub fn frontier_gambler_set_won_or_lost(&mut self, won: bool) -> Result<bool, EventDataError> {
        let battle_mode = self.var_get(VAR_FRONTIER_BATTLE_MODE)?;
        let challenge = self.var_get(VAR_FRONTIER_GAMBLER_SET_CHALLENGE)?;
        let facility = self.var_get(VAR_FRONTIER_FACILITY)?;

        if self.var_get(VAR_FRONTIER_GAMBLER_STATE)? != FRONTIER_GAMBLER_PLACED_BET {
            return Ok(false);
        }
        let Some(&accepted) = FRONTIER_CHALLENGES.get(usize::from(challenge)) else {
            return Ok(false);
        };
        let played = (u32::from(facility) << 8) + u32::from(battle_mode);
        if u32::from(accepted) != played {
            return Ok(false);
        }
        let settled = if won {
            FRONTIER_GAMBLER_WON
        } else {
            FRONTIER_GAMBLER_LOST
        };
        self.var_set(VAR_FRONTIER_GAMBLER_STATE, settled)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_data::{
        FLAGS_COUNT, SPECIAL_FLAGS_END, SPECIAL_FLAGS_START, SPECIAL_VARS_END, SPECIAL_VARS_START,
        VARS_END, VARS_START,
    };

    /// The rotating challenge (`VAR_FRONTIER_GAMBLER_CHALLENGE`, `vars.h:67`) and the wager
    /// amount (`VAR_FRONTIER_GAMBLER_AMOUNT_BET`, `vars.h:69`); neither is settled here.
    const VAR_FRONTIER_GAMBLER_CHALLENGE: u16 = 0x4030;
    const VAR_FRONTIER_GAMBLER_AMOUNT_BET: u16 = 0x4032;

    /// The catalogue as (facility, mode) pairs, in the gambler's order.
    const CATALOGUE: [(u16, u16); FRONTIER_CHALLENGE_COUNT] = [
        (FRONTIER_FACILITY_TOWER, FRONTIER_MODE_SINGLES),
        (FRONTIER_FACILITY_TOWER, FRONTIER_MODE_DOUBLES),
        (FRONTIER_FACILITY_TOWER, FRONTIER_MODE_MULTIS),
        (FRONTIER_FACILITY_DOME, FRONTIER_MODE_SINGLES),
        (FRONTIER_FACILITY_DOME, FRONTIER_MODE_DOUBLES),
        (FRONTIER_FACILITY_FACTORY, FRONTIER_MODE_SINGLES),
        (FRONTIER_FACILITY_FACTORY, FRONTIER_MODE_DOUBLES),
        (FRONTIER_FACILITY_PALACE, FRONTIER_MODE_SINGLES),
        (FRONTIER_FACILITY_PALACE, FRONTIER_MODE_DOUBLES),
        (FRONTIER_FACILITY_ARENA, FRONTIER_MODE_SINGLES),
        (FRONTIER_FACILITY_PIKE, FRONTIER_MODE_SINGLES),
        (FRONTIER_FACILITY_PYRAMID, FRONTIER_MODE_SINGLES),
    ];

    /// Event data holding the wager `state`, the accepted `challenge` index, and the facility
    /// and mode just played, with unrelated variables and flags set so a stray write shows.
    fn event_data(state: u16, challenge: u16, facility: u16, mode: u16) -> EventData {
        let mut data = EventData::default();
        data.var_set(VAR_FRONTIER_GAMBLER_STATE, state).unwrap();
        data.var_set(VAR_FRONTIER_GAMBLER_SET_CHALLENGE, challenge)
            .unwrap();
        data.var_set(VAR_FRONTIER_FACILITY, facility).unwrap();
        data.var_set(VAR_FRONTIER_BATTLE_MODE, mode).unwrap();
        data.var_set(VAR_FRONTIER_GAMBLER_CHALLENGE, 7).unwrap();
        data.var_set(VAR_FRONTIER_GAMBLER_AMOUNT_BET, 2).unwrap();
        data.var_set(0x4040, 0xBEEF).unwrap();
        data.var_set(SPECIAL_VARS_START, 0x1234).unwrap();
        data.flag_set(0x860).unwrap();
        data.flag_set(SPECIAL_FLAGS_START).unwrap();
        data
    }

    /// Every variable and flag the event data holds, by id.
    fn snapshot(data: &EventData) -> (Vec<u16>, Vec<bool>) {
        let vars = (VARS_START..=VARS_END)
            .chain(SPECIAL_VARS_START..=SPECIAL_VARS_END)
            .map(|id| data.var_get(id).unwrap())
            .collect();
        let flags = (0..FLAGS_COUNT)
            .chain(SPECIAL_FLAGS_START..=SPECIAL_FLAGS_END)
            .map(|id| data.flag_get(id).unwrap())
            .collect();
        (vars, flags)
    }

    fn state(data: &EventData) -> u16 {
        data.var_get(VAR_FRONTIER_GAMBLER_STATE).unwrap()
    }

    #[test]
    fn the_variable_ids_match_the_upstream_headers() {
        assert_eq!(VAR_FRONTIER_GAMBLER_SET_CHALLENGE, 0x4031);
        assert_eq!(VAR_FRONTIER_GAMBLER_STATE, 0x4033);
        assert_eq!(VAR_FRONTIER_BATTLE_MODE, 0x40CE);
        assert_eq!(VAR_FRONTIER_FACILITY, 0x40CF);
        assert_eq!(FRONTIER_GAMBLER_WAITING, 0);
        assert_eq!(FRONTIER_GAMBLER_PLACED_BET, 1);
        assert_eq!(FRONTIER_GAMBLER_WON, 2);
        assert_eq!(FRONTIER_GAMBLER_LOST, 3);
    }

    #[test]
    fn the_twelve_packed_identities_are_in_catalogue_order() {
        assert_eq!(
            FRONTIER_CHALLENGES,
            [
                0x0000, 0x0001, 0x0002, 0x0100, 0x0101, 0x0400, 0x0401, 0x0200, 0x0201, 0x0300,
                0x0500, 0x0600
            ]
        );
        for (identity, (facility, mode)) in FRONTIER_CHALLENGES.iter().zip(CATALOGUE) {
            assert_eq!(*identity, (facility << 8) + mode);
        }
    }

    #[test]
    fn a_matching_challenge_moves_a_placed_bet_to_won_on_a_win() {
        for (index, (facility, mode)) in CATALOGUE.into_iter().enumerate() {
            let mut data = event_data(
                FRONTIER_GAMBLER_PLACED_BET,
                u16::try_from(index).unwrap(),
                facility,
                mode,
            );
            assert_eq!(data.frontier_gambler_set_won_or_lost(true), Ok(true));
            assert_eq!(state(&data), FRONTIER_GAMBLER_WON, "challenge {index}");
        }
    }

    #[test]
    fn a_matching_challenge_moves_a_placed_bet_to_lost_on_a_loss() {
        for (index, (facility, mode)) in CATALOGUE.into_iter().enumerate() {
            let mut data = event_data(
                FRONTIER_GAMBLER_PLACED_BET,
                u16::try_from(index).unwrap(),
                facility,
                mode,
            );
            assert_eq!(data.frontier_gambler_set_won_or_lost(false), Ok(true));
            assert_eq!(state(&data), FRONTIER_GAMBLER_LOST, "challenge {index}");
        }
    }

    #[test]
    fn a_facility_mismatch_changes_nothing() {
        for (index, (facility, mode)) in CATALOGUE.into_iter().enumerate() {
            for other in (0..=7).filter(|other| *other != facility) {
                for won in [true, false] {
                    let mut data = event_data(
                        FRONTIER_GAMBLER_PLACED_BET,
                        u16::try_from(index).unwrap(),
                        other,
                        mode,
                    );
                    let before = snapshot(&data);
                    assert_eq!(data.frontier_gambler_set_won_or_lost(won), Ok(false));
                    assert_eq!(
                        snapshot(&data),
                        before,
                        "challenge {index} facility {other}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_mode_mismatch_changes_nothing() {
        for (index, (facility, mode)) in CATALOGUE.into_iter().enumerate() {
            for other in (0..=4).filter(|other| *other != mode) {
                for won in [true, false] {
                    let mut data = event_data(
                        FRONTIER_GAMBLER_PLACED_BET,
                        u16::try_from(index).unwrap(),
                        facility,
                        other,
                    );
                    let before = snapshot(&data);
                    assert_eq!(data.frontier_gambler_set_won_or_lost(won), Ok(false));
                    assert_eq!(snapshot(&data), before, "challenge {index} mode {other}");
                }
            }
        }
    }

    #[test]
    fn a_state_other_than_placed_bet_changes_nothing() {
        for initial in [
            FRONTIER_GAMBLER_WAITING,
            FRONTIER_GAMBLER_WON,
            FRONTIER_GAMBLER_LOST,
        ] {
            for (index, (facility, mode)) in CATALOGUE.into_iter().enumerate() {
                for won in [true, false] {
                    let mut data =
                        event_data(initial, u16::try_from(index).unwrap(), facility, mode);
                    let before = snapshot(&data);
                    assert_eq!(data.frontier_gambler_set_won_or_lost(won), Ok(false));
                    assert_eq!(snapshot(&data), before, "state {initial} challenge {index}");
                }
            }
        }
    }

    #[test]
    fn only_the_state_variable_changes() {
        let mut data = event_data(
            FRONTIER_GAMBLER_PLACED_BET,
            3,
            FRONTIER_FACILITY_DOME,
            FRONTIER_MODE_SINGLES,
        );
        let (mut vars, flags) = snapshot(&data);
        assert_eq!(data.frontier_gambler_set_won_or_lost(true), Ok(true));
        let slot = usize::from(VAR_FRONTIER_GAMBLER_STATE - VARS_START);
        assert_eq!(vars[slot], FRONTIER_GAMBLER_PLACED_BET);
        vars[slot] = FRONTIER_GAMBLER_WON;
        assert_eq!(snapshot(&data), (vars, flags));
        assert_eq!(data.var_get(VAR_FRONTIER_GAMBLER_AMOUNT_BET), Ok(2));
        assert_eq!(data.var_get(VAR_FRONTIER_GAMBLER_CHALLENGE), Ok(7));
    }

    #[test]
    fn the_accepted_challenge_decides_not_the_rotating_one() {
        // Accepted: Dome singles (index 3). Rotating: Pike singles (index 10).
        let mut data = event_data(
            FRONTIER_GAMBLER_PLACED_BET,
            3,
            FRONTIER_FACILITY_DOME,
            FRONTIER_MODE_SINGLES,
        );
        data.var_set(VAR_FRONTIER_GAMBLER_CHALLENGE, 10).unwrap();
        assert_eq!(data.frontier_gambler_set_won_or_lost(true), Ok(true));
        assert_eq!(state(&data), FRONTIER_GAMBLER_WON);

        // Playing today's rotating challenge does not settle a wager on another one.
        let mut data = event_data(
            FRONTIER_GAMBLER_PLACED_BET,
            3,
            FRONTIER_FACILITY_PIKE,
            FRONTIER_MODE_SINGLES,
        );
        data.var_set(VAR_FRONTIER_GAMBLER_CHALLENGE, 10).unwrap();
        assert_eq!(data.frontier_gambler_set_won_or_lost(true), Ok(false));
        assert_eq!(state(&data), FRONTIER_GAMBLER_PLACED_BET);
    }

    #[test]
    fn a_stored_challenge_past_the_catalogue_settles_nothing() {
        for challenge in [12, 13, 0x00FF, u16::MAX] {
            // Facility 0 and mode 0 would match index 0, and the table has no entry here.
            let mut data = event_data(
                FRONTIER_GAMBLER_PLACED_BET,
                challenge,
                FRONTIER_FACILITY_TOWER,
                FRONTIER_MODE_SINGLES,
            );
            let before = snapshot(&data);
            assert_eq!(data.frontier_gambler_set_won_or_lost(true), Ok(false));
            assert_eq!(snapshot(&data), before, "challenge {challenge}");
        }
    }

    #[test]
    fn the_packing_carries_a_wide_mode_into_the_facility_byte_as_upstream_does() {
        // Upstream adds the mode to `facility << 8`, so facility 0 with mode 0x100 packs to
        // 0x0100, Dome singles.
        let mut data = event_data(FRONTIER_GAMBLER_PLACED_BET, 3, 0, 0x100);
        assert_eq!(data.frontier_gambler_set_won_or_lost(true), Ok(true));
        assert_eq!(state(&data), FRONTIER_GAMBLER_WON);
    }

    #[test]
    fn the_settlement_takes_no_rng() {
        // The signature is the whole input: the event data and the result.
        let _: fn(&mut EventData, bool) -> Result<bool, EventDataError> =
            EventData::frontier_gambler_set_won_or_lost;
    }
}
