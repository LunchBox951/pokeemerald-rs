//! Shoal Cave tide flag refresh from the local hour.

use assets::MapType;

use crate::event_data::{EventData, FLAGS_COUNT};

/// `FLAG_SYS_SHOAL_TIDE` (`include/constants/flags.h:1418`, `SYSTEM_FLAGS + 0x3A`).
pub const FLAG_SYS_SHOAL_TIDE: u16 = 0x89A;

const _: () = assert!(FLAG_SYS_SHOAL_TIDE < FLAGS_COUNT);

/// Number of hours in a local day.
pub const HOURS_PER_DAY: u8 = 24;

/// An hour of the local day, always in `0..24`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalHour(u8);

/// The hour given to [`LocalHour::new`] was 24 or above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLocalHour(pub u8);

impl std::fmt::Display for InvalidLocalHour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "local hour {} is not below {HOURS_PER_DAY}", self.0)
    }
}

impl std::error::Error for InvalidLocalHour {}

impl LocalHour {
    /// Wraps an hour of the local day.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidLocalHour`] for an hour of 24 or above. Upstream indexes
    /// its 24-entry table with the unchecked hour; this refuses instead of
    /// reading past the table.
    pub const fn new(hour: u8) -> Result<Self, InvalidLocalHour> {
        if hour < HOURS_PER_DAY {
            Ok(Self(hour))
        } else {
            Err(InvalidLocalHour(hour))
        }
    }

    /// Returns the hour, `0..24`.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Whether the shoal is at high tide at `hour`: hours 0 to 2, 9 to 14 and
/// 21 to 23 (the `tide` table in `UpdateShoalTideFlag`).
#[must_use]
pub const fn is_high_tide(hour: LocalHour) -> bool {
    matches!(hour.0, 0..=2 | 9..=14 | 21..=23)
}

/// The outdoor test `UpdateShoalTideFlag` applies to the last-used warp's map
/// type (`IsMapTypeOutdoors`, `src/overworld.c:1354-1363`). Underwater counts.
const fn is_outdoors(map_type: MapType) -> bool {
    matches!(
        map_type,
        MapType::Route | MapType::Town | MapType::Underwater | MapType::City | MapType::OceanRoute
    )
}

/// Refreshes `FLAG_SYS_SHOAL_TIDE` (`UpdateShoalTideFlag`,
/// `src/time_events.c:54-92`) and returns whether it did.
///
/// `last_warp_map_type` is the type of the map the player's last-used warp
/// led to, not necessarily the current map. Only an outdoor type refreshes the
/// flag: it is set at a high-tide hour and cleared otherwise. Any other type
/// leaves the flag as it was and returns `false`. Only the tide flag is
/// written, and no random number is drawn. The caller supplies the local hour
/// and runs the update.
pub fn update_shoal_tide_flag(
    data: &mut EventData,
    hour: LocalHour,
    last_warp_map_type: MapType,
) -> bool {
    if !is_outdoors(last_warp_map_type) {
        return false;
    }
    let written = if is_high_tide(hour) {
        data.flag_set(FLAG_SYS_SHOAL_TIDE)
    } else {
        data.flag_clear(FLAG_SYS_SHOAL_TIDE)
    };
    debug_assert!(written.is_ok(), "the tide flag id is an ordinary flag");
    written.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_data::{VARS_COUNT, VARS_START};

    const ALL_MAP_TYPES: [MapType; 10] = [
        MapType::None,
        MapType::Town,
        MapType::City,
        MapType::Route,
        MapType::Underground,
        MapType::Underwater,
        MapType::OceanRoute,
        MapType::Unknown,
        MapType::Indoor,
        MapType::SecretBase,
    ];
    const OUTDOOR: [MapType; 5] = [
        MapType::Town,
        MapType::City,
        MapType::Route,
        MapType::Underwater,
        MapType::OceanRoute,
    ];

    fn is_high_tide_hour(hour: u8) -> bool {
        matches!(hour, 0..=2 | 9..=14 | 21..=23)
    }

    fn differing_bytes(a: &EventData, b: &EventData) -> Vec<usize> {
        (0..a.flag_bytes().len())
            .filter(|&i| a.flag_bytes()[i] != b.flag_bytes()[i])
            .collect()
    }

    fn hour(hour: u8) -> LocalHour {
        LocalHour::new(hour).unwrap()
    }

    fn data_with_tide(tide: bool) -> EventData {
        let mut data = EventData::new();
        if tide {
            data.flag_set(FLAG_SYS_SHOAL_TIDE).unwrap();
        }
        data
    }

    #[test]
    fn flag_id_is_pinned() {
        assert_eq!(FLAG_SYS_SHOAL_TIDE, 0x860 + 0x3A);
        assert_eq!(FLAG_SYS_SHOAL_TIDE, 0x89A);
    }

    #[test]
    fn outdoor_types_follow_the_tide_table_at_all_24_hours() {
        for map_type in OUTDOOR {
            for h in 0..HOURS_PER_DAY {
                for initial in [false, true] {
                    let mut data = data_with_tide(initial);
                    assert!(update_shoal_tide_flag(&mut data, hour(h), map_type));
                    assert_eq!(
                        data.flag_get(FLAG_SYS_SHOAL_TIDE),
                        Ok(is_high_tide_hour(h)),
                        "{map_type:?} hour {h} initial {initial}"
                    );
                }
            }
        }
    }

    #[test]
    fn high_tide_hours_are_exactly_the_three_windows() {
        let high: Vec<u8> = (0..HOURS_PER_DAY)
            .filter(|&h| {
                let mut data = EventData::new();
                update_shoal_tide_flag(&mut data, hour(h), MapType::Route);
                data.flag_get(FLAG_SYS_SHOAL_TIDE) == Ok(true)
            })
            .collect();
        assert_eq!(high, [0, 1, 2, 9, 10, 11, 12, 13, 14, 21, 22, 23]);
    }

    #[test]
    fn non_outdoor_types_keep_both_flag_states_at_every_hour() {
        for map_type in ALL_MAP_TYPES.into_iter().filter(|t| !OUTDOOR.contains(t)) {
            for h in 0..HOURS_PER_DAY {
                for initial in [false, true] {
                    let mut data = data_with_tide(initial);
                    let before = data.clone();
                    assert!(!update_shoal_tide_flag(&mut data, hour(h), map_type));
                    assert_eq!(data.flag_bytes(), before.flag_bytes(), "{map_type:?} {h}");
                    assert_eq!(data.vars_raw(), before.vars_raw());
                    assert_eq!(data.flag_get(FLAG_SYS_SHOAL_TIDE), Ok(initial));
                }
            }
        }
    }

    #[test]
    fn only_the_tide_flag_changes() {
        for h in [0, 3, 12, 20] {
            for initial in [false, true] {
                let mut data = data_with_tide(initial);
                data.flag_set(0x21).unwrap();
                data.flag_set(FLAG_SYS_SHOAL_TIDE - 1).unwrap();
                data.flag_set(FLAG_SYS_SHOAL_TIDE + 1).unwrap();
                data.var_set(VARS_START, 0x1234).unwrap();
                let before = data.clone();
                update_shoal_tide_flag(&mut data, hour(h), MapType::Town);
                let changed = initial != is_high_tide_hour(h);
                let expected: &[usize] = if changed {
                    &[usize::from(FLAG_SYS_SHOAL_TIDE) / 8]
                } else {
                    &[]
                };
                assert_eq!(differing_bytes(&data, &before), expected, "hour {h}");
                assert_eq!(data.flag_get(FLAG_SYS_SHOAL_TIDE), Ok(is_high_tide_hour(h)));
                for id in [0x21, FLAG_SYS_SHOAL_TIDE - 1, FLAG_SYS_SHOAL_TIDE + 1] {
                    assert_eq!(data.flag_get(id), Ok(true), "flag {id:#x}");
                }
                assert_eq!(data.vars_raw(), before.vars_raw());
            }
        }
    }

    #[test]
    fn tide_flag_survives_a_save_round_trip() {
        for h in [3, 10] {
            let mut data = EventData::new();
            update_shoal_tide_flag(&mut data, hour(h), MapType::OceanRoute);
            let restored = EventData::from_saved_state(*data.flag_bytes(), *data.vars_raw());
            assert_eq!(
                restored.flag_get(FLAG_SYS_SHOAL_TIDE),
                Ok(is_high_tide_hour(h))
            );
            assert_eq!(restored.flag_bytes(), data.flag_bytes());
            assert_eq!(restored.vars_raw().len(), VARS_COUNT);
        }
    }

    #[test]
    fn no_rng_draw_is_made() {
        // Upstream makes no random call here. The signature takes no random
        // source and no other global state, so no stream can advance.
        let _: fn(&mut EventData, LocalHour, MapType) -> bool = update_shoal_tide_flag;
    }

    #[test]
    fn hours_of_24_and_above_are_refused() {
        assert_eq!(LocalHour::new(23).map(LocalHour::get), Ok(23));
        for h in [24, 25, 100, 255] {
            assert_eq!(LocalHour::new(h), Err(InvalidLocalHour(h)));
        }
        assert_eq!(
            InvalidLocalHour(24).to_string(),
            "local hour 24 is not below 24"
        );
    }
}
