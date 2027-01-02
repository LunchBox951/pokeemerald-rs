//! Where the S.S. Tidal is, as upstream's `GetSSTidalLocation` reports it.
//!
//! Upstream (`pokeemerald/src/field_specials.c:296-350`; ids at
//! `include/constants/field_specials.h:10-25`) answers a location id and
//! writes four coordinate outputs, but only some of them in some states:
//!
//! - eight voyage states name a fixed location and write no coordinate;
//! - the two travelling states write a Route 132, 133 or 134 map number and
//!   `x` from the cruise step count;
//! - every other state writes neither, and the shared tail then still sets the
//!   map group and `y = 20` and answers the "currents" id.
//!
//! [`SSTidalLocation`] keeps those cases apart, so a fixed location has no
//! coordinate fields at all and an output that upstream leaves untouched is
//! `None` rather than a made-up value. Reading the voyage state and step count
//! from event data, applying the writes to a caller's outputs, the porthole
//! warp (`src/field_special_scene.c:281-294`) and the region-map cursor
//! (`src/region_map.c:1123-1172`) that consume the answer belong to callers.

/// A location the ship reports without any coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SSTidalFixedLocation {
    /// `SS_TIDAL_LOCATION_SLATEPORT`.
    Slateport = 1,
    /// `SS_TIDAL_LOCATION_LILYCOVE`.
    Lilycove = 2,
    /// `SS_TIDAL_LOCATION_ROUTE124`.
    Route124 = 3,
    /// `SS_TIDAL_LOCATION_ROUTE131`.
    Route131 = 4,
}

/// The ship's reported location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SSTidalLocation {
    /// A named location. Upstream writes no map group, map number, `x` or
    /// `y` here, so a caller keeps whatever it already holds.
    Fixed(SSTidalFixedLocation),
    /// `SS_TIDAL_LOCATION_CURRENTS`: the ship is travelling.
    ///
    /// `None` means upstream does not write that output and the caller's
    /// incoming value stays; it is not zero.
    Currents {
        /// The map group written by the shared tail (group 0).
        map_group: i8,
        /// The Route 132, 133 or 134 map number, or `None` in a state that
        /// assigns none.
        map_num: Option<i8>,
        /// The signed 16-bit `x`, or `None` in a state that assigns none.
        x: Option<i16>,
        /// The `y` written by the shared tail.
        y: i16,
    },
}

impl SSTidalLocation {
    /// The upstream location id: 1 to 4 for a fixed location, 0 for
    /// `SS_TIDAL_LOCATION_CURRENTS`.
    #[must_use]
    pub const fn location_id(self) -> u8 {
        match self {
            Self::Fixed(location) => location as u8,
            Self::Currents { .. } => 0,
        }
    }
}

const BOARD_SLATEPORT: u16 = 1;
const DEPART_SLATEPORT: u16 = 2;
const HALFWAY_LILYCOVE: u16 = 3;
const LAND_LILYCOVE: u16 = 4;
const BOARD_LILYCOVE: u16 = 5;
const DEPART_LILYCOVE: u16 = 6;
const HALFWAY_SLATEPORT: u16 = 7;
const LAND_SLATEPORT: u16 = 8;
const EXIT_CURRENTS_RIGHT: u16 = 9;
const EXIT_CURRENTS_LEFT: u16 = 10;

const ROUTE_MAP_GROUP: i8 = 0;
const ROUTE_132: i8 = 47;
const ROUTE_133: i8 = 48;
const ROUTE_134: i8 = 49;
const CURRENTS_Y: i16 = 20;

/// Locates the ship from the voyage state and the cruise step count.
///
/// Both inputs are the raw `u16` event variables. Step comparisons use the
/// unsigned count, and `x` keeps the low 16 bits of the arithmetic as a signed
/// value, as upstream's `s16` store does; counts past the 205-step cruise
/// length are not rejected. Nothing is read or written besides the arguments.
#[must_use]
pub const fn ss_tidal_location(state: u16, cruise_steps: u16) -> SSTidalLocation {
    let fixed = match state {
        BOARD_SLATEPORT | LAND_SLATEPORT => Some(SSTidalFixedLocation::Slateport),
        HALFWAY_LILYCOVE | EXIT_CURRENTS_RIGHT => Some(SSTidalFixedLocation::Route131),
        LAND_LILYCOVE | BOARD_LILYCOVE => Some(SSTidalFixedLocation::Lilycove),
        DEPART_LILYCOVE | EXIT_CURRENTS_LEFT => Some(SSTidalFixedLocation::Route124),
        _ => None,
    };
    if let Some(location) = fixed {
        return SSTidalLocation::Fixed(location);
    }

    let steps = cruise_steps;
    let position = match state {
        DEPART_SLATEPORT => Some(if steps < 60 {
            (ROUTE_134, steps.wrapping_add(19))
        } else if steps < 140 {
            (ROUTE_133, steps.wrapping_sub(60))
        } else {
            (ROUTE_132, steps.wrapping_sub(140))
        }),
        HALFWAY_SLATEPORT => Some(if steps < 66 {
            (ROUTE_132, 65u16.wrapping_sub(steps))
        } else if steps < 146 {
            (ROUTE_133, 145u16.wrapping_sub(steps))
        } else {
            (ROUTE_134, 224u16.wrapping_sub(steps))
        }),
        _ => None,
    };
    let (map_num, x) = match position {
        Some((map_num, x)) => (Some(map_num), Some(x.cast_signed())),
        None => (None, None),
    };
    SSTidalLocation::Currents {
        map_group: ROUTE_MAP_GROUP,
        map_num,
        x,
        y: CURRENTS_Y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_data::{EventData, VAR_CRUISE_STEP_COUNT};

    /// `VAR_SS_TIDAL_STATE` (`include/constants/vars.h:94`, `:200`).
    const VAR_SS_TIDAL_STATE: u16 = 0x40B4;

    fn travelling(map_num: i8, x: i16) -> SSTidalLocation {
        SSTidalLocation::Currents {
            map_group: 0,
            map_num: Some(map_num),
            x: Some(x),
            y: 20,
        }
    }

    /// The shared tail with no map number or `x` assigned.
    const NOTHING_ASSIGNED: SSTidalLocation = SSTidalLocation::Currents {
        map_group: 0,
        map_num: None,
        x: None,
        y: 20,
    };

    #[test]
    fn the_eight_fixed_states_name_their_location_with_no_coordinate() {
        use SSTidalFixedLocation::{Lilycove, Route124, Route131, Slateport};
        // (state, location, location id) from `field_specials.h:10-25` and
        // `field_specials.c:301-312`.
        let table = [
            (1, Slateport, 1),
            (3, Route131, 4),
            (4, Lilycove, 2),
            (5, Lilycove, 2),
            (6, Route124, 3),
            (8, Slateport, 1),
            (9, Route131, 4),
            (10, Route124, 3),
        ];
        for (state, location, id) in table {
            for steps in [0, 205, u16::MAX] {
                let reported = ss_tidal_location(state, steps);
                assert_eq!(reported, SSTidalLocation::Fixed(location), "state {state}");
                assert_eq!(reported.location_id(), id, "state {state}");
                assert_eq!(location as u8, id);
            }
        }
    }

    #[test]
    fn travelling_results_report_the_currents_id() {
        assert_eq!(ss_tidal_location(2, 0).location_id(), 0);
        assert_eq!(ss_tidal_location(7, 0).location_id(), 0);
        assert_eq!(ss_tidal_location(0, 0).location_id(), 0);
    }

    #[test]
    fn depart_slateport_steps_59_to_60_leave_route_134_x78_for_route_133_x0() {
        assert_eq!(ss_tidal_location(2, 0), travelling(49, 19));
        assert_eq!(ss_tidal_location(2, 59), travelling(49, 78));
        assert_eq!(ss_tidal_location(2, 60), travelling(48, 0));
    }

    #[test]
    fn depart_slateport_steps_139_to_140_leave_route_133_x79_for_route_132_x0() {
        assert_eq!(ss_tidal_location(2, 64), travelling(48, 4));
        assert_eq!(ss_tidal_location(2, 139), travelling(48, 79));
        assert_eq!(ss_tidal_location(2, 140), travelling(47, 0));
        assert_eq!(ss_tidal_location(2, 204), travelling(47, 64));
        assert_eq!(ss_tidal_location(2, 205), travelling(47, 65));
    }

    #[test]
    fn halfway_slateport_steps_65_to_66_leave_route_132_x0_for_route_133_x79() {
        assert_eq!(ss_tidal_location(7, 0), travelling(47, 65));
        assert_eq!(ss_tidal_location(7, 64), travelling(47, 1));
        assert_eq!(ss_tidal_location(7, 65), travelling(47, 0));
        assert_eq!(ss_tidal_location(7, 66), travelling(48, 79));
    }

    #[test]
    fn halfway_slateport_steps_145_to_146_leave_route_133_x0_for_route_134_x78() {
        assert_eq!(ss_tidal_location(7, 145), travelling(48, 0));
        assert_eq!(ss_tidal_location(7, 146), travelling(49, 78));
        assert_eq!(ss_tidal_location(7, 204), travelling(49, 20));
        assert_eq!(ss_tidal_location(7, 205), travelling(49, 19));
    }

    #[test]
    fn counts_past_the_cruise_length_wrap_into_a_signed_16_bit_x() {
        // Unsigned comparisons pick the last segment; only the store narrows.
        assert_eq!(ss_tidal_location(2, 32907), travelling(47, 32767));
        assert_eq!(ss_tidal_location(2, 32908), travelling(47, -32768));
        assert_eq!(ss_tidal_location(2, u16::MAX), travelling(47, -141));
        assert_eq!(ss_tidal_location(7, 224), travelling(49, 0));
        assert_eq!(ss_tidal_location(7, 225), travelling(49, -1));
        assert_eq!(ss_tidal_location(7, 32992), travelling(49, -32768));
        assert_eq!(ss_tidal_location(7, 32993), travelling(49, 32767));
        assert_eq!(ss_tidal_location(7, u16::MAX), travelling(49, 225));
    }

    #[test]
    fn unhandled_states_fall_through_to_group_0_and_y_20_with_nothing_else_assigned() {
        // Upstream's switch has no case for these, so only the shared tail
        // runs. State 257 would be state 1 if the state were narrowed to u8.
        for state in [0, 11, 257, u16::MAX] {
            for steps in [0, u16::MAX] {
                assert_eq!(
                    ss_tidal_location(state, steps),
                    NOTHING_ASSIGNED,
                    "state {state}, steps {steps}"
                );
            }
        }
    }

    #[test]
    fn untouched_outputs_keep_the_callers_incoming_values() {
        // Applying a result the way a caller would: a `None` leaves the
        // incoming value, the tail's group and `y` always replace theirs.
        let (num, x) = (12i8, -123i16);
        let SSTidalLocation::Currents {
            map_group,
            map_num,
            x: new_x,
            y,
        } = ss_tidal_location(0, 0)
        else {
            panic!("state 0 is not a fixed location");
        };
        let (num, x) = (map_num.unwrap_or(num), new_x.unwrap_or(x));
        assert_eq!((map_group, num, x, y), (0, 12, -123, 20));
    }

    #[test]
    fn the_query_reads_event_data_without_changing_it() {
        let mut data = EventData::new();
        data.var_set(VAR_SS_TIDAL_STATE, 2).unwrap();
        data.var_set(VAR_CRUISE_STEP_COUNT, 64).unwrap();
        let flags = *data.flag_bytes();
        let vars = *data.vars_raw();

        let state = data.var_get(VAR_SS_TIDAL_STATE).unwrap();
        let steps = data.var_get(VAR_CRUISE_STEP_COUNT).unwrap();
        assert_eq!(ss_tidal_location(state, steps), travelling(48, 4));
        assert_eq!(ss_tidal_location(state, steps), travelling(48, 4));

        assert_eq!(*data.flag_bytes(), flags);
        assert_eq!(*data.vars_raw(), vars);
        assert_eq!(data.var_get(VAR_SS_TIDAL_STATE), Ok(2));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(64));
    }
}
