//! The expiry step of the abnormal weather that leads to Kyogre and Groudon (`AbnormalWeatherHasExpired`,
//! `pokeemerald/src/field_specials.c:3501-3580`).
//!
//! Only the transition is modelled. Reading and writing the three event variables, the per-step caller, event
//! creation and the weather itself belong to callers.

use crate::save::WarpData;

/// Steps the weather lasts; the counter expires once it climbs past this.
const STEP_LIMIT: u16 = 999;

/// One of the sixteen `ABNORMAL_WEATHER_*` locations (`include/constants/weather.h:44-65`), numbered 1 to 16,
/// two on each of eight routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AbnormalWeatherLocation(u8);

/// Why a stored abnormal-weather location was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbnormalWeatherError {
    /// A `VAR_ABNORMAL_WEATHER_LOCATION` value above 16, which upstream would index past its route table.
    LocationOutOfRange(u16),
}

impl std::fmt::Display for AbnormalWeatherError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LocationOutOfRange(raw) => {
                write!(
                    f,
                    "abnormal weather location {raw} is past the 16-entry route table"
                )
            }
        }
    }
}

impl std::error::Error for AbnormalWeatherError {}

/// Map number, in group 0, of Routes 114, 115, 116, 118, 105, 125, 127 and 129; each serves two consecutive
/// locations (`src/field_specials.c:3504-3522`).
const ROUTE_MAP_NUMS: [i8; 8] = [29, 30, 31, 33, 20, 40, 42, 44];

/// Group of the Marine and Terra Cave maps, which end the weather.
const CAVE_MAP_GROUP: i8 = 24;
/// Map numbers in [`CAVE_MAP_GROUP`]: the underwater Marine Cave, then each cave's entrance and end.
const CAVE_MAP_NUMS: [i8; 5] = [101, 102, 103, 104, 105];
/// Map numbers in group 0 of the underwater Routes 127, 129, 105 and 125, which end the weather.
const UNDERWATER_ROUTE_MAP_NUMS: [i8; 4] = [52, 54, 55, 56];

impl AbnormalWeatherLocation {
    /// Reads a stored location variable: `Ok(None)` for none (0), a location for 1 to 16.
    ///
    /// # Errors
    ///
    /// Refuses a value above 16, which upstream would use to index past its route table.
    pub fn from_var(raw: u16) -> Result<Option<Self>, AbnormalWeatherError> {
        match u8::try_from(raw) {
            Ok(0) => Ok(None),
            Ok(place @ 1..=16) => Ok(Some(Self(place))),
            _ => Err(AbnormalWeatherError::LocationOutOfRange(raw)),
        }
    }

    /// The variable value of this location, 1 to 16.
    #[must_use]
    pub const fn var(self) -> u16 {
        self.0 as u16
    }

    /// The map number, in map group 0, of the route this location is on.
    #[must_use]
    pub const fn route_map_num(self) -> i8 {
        ROUTE_MAP_NUMS[(self.0 as usize - 1) / 2]
    }
}

/// What one expiry step changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpiryStep {
    /// The step counter to store.
    pub steps: u16,
    /// The location to store.
    pub location: Option<AbnormalWeatherLocation>,
    /// Whether to set `VAR_SHOULD_END_ABNORMAL_WEATHER`.
    pub should_end_weather: bool,
    /// Whether the weather has expired on its own route, the step's boolean result.
    pub expired: bool,
}

/// Advances the abnormal weather by one step taken on `map`.
#[must_use]
pub fn step_expiry(
    steps: u16,
    location: Option<AbnormalWeatherLocation>,
    map: &WarpData,
) -> ExpiryStep {
    let Some(place) = location else {
        return ExpiryStep {
            steps,
            location,
            should_end_weather: false,
            expired: false,
        };
    };
    let counted = steps.wrapping_add(1);
    if counted <= STEP_LIMIT {
        return ExpiryStep {
            steps: counted,
            location,
            should_end_weather: false,
            expired: false,
        };
    }

    let in_ending_map = (map.map_group == CAVE_MAP_GROUP && CAVE_MAP_NUMS.contains(&map.map_num))
        || (map.map_group == 0 && UNDERWATER_ROUTE_MAP_NUMS.contains(&map.map_num));
    let on_own_route = map.map_group == 0 && map.map_num == place.route_map_num();
    if in_ending_map {
        ExpiryStep {
            steps: 0,
            location,
            should_end_weather: true,
            expired: false,
        }
    } else if on_own_route {
        ExpiryStep {
            steps: 0,
            location,
            should_end_weather: false,
            expired: true,
        }
    } else {
        ExpiryStep {
            steps: 0,
            location: None,
            should_end_weather: false,
            expired: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::{MapHeaderTable, MapId};

    fn at(map_group: i8, map_num: i8) -> WarpData {
        WarpData {
            map_group,
            map_num,
            ..WarpData::default()
        }
    }

    fn loc(raw: u16) -> Option<AbnormalWeatherLocation> {
        AbnormalWeatherLocation::from_var(raw).unwrap()
    }

    const ROUTE_114: (i8, i8) = (0, 29);
    const TERRA_CAVE_END: (i8, i8) = (24, 105);

    fn step(steps: u16, raw_location: u16, (group, num): (i8, i8)) -> ExpiryStep {
        step_expiry(steps, loc(raw_location), &at(group, num))
    }

    #[test]
    fn counter_below_the_limit_is_stored_incremented() {
        let out = step(998, 1, ROUTE_114);
        assert_eq!(out.steps, 999);
        assert!(!out.expired);
        assert!(!out.should_end_weather);
        assert_eq!(out.location, loc(1));
        assert_eq!(step(0, 1, TERRA_CAVE_END).steps, 1);
    }

    #[test]
    fn counter_past_the_limit_resets_and_takes_the_map_branch() {
        let on_route = step(999, 1, ROUTE_114);
        assert_eq!(on_route.steps, 0);
        assert!(on_route.expired);
        assert_eq!(on_route.location, loc(1));
        let in_cave = step(999, 1, TERRA_CAVE_END);
        assert_eq!(in_cave.steps, 0);
        assert!(in_cave.should_end_weather);
        let elsewhere = step(999, 1, (0, 0));
        assert_eq!(elsewhere.steps, 0);
        assert_eq!(elsewhere.location, None);
    }

    #[test]
    fn a_stored_counter_already_past_the_limit_expires() {
        assert_eq!(step(5000, 1, ROUTE_114).steps, 0);
        assert!(step(5000, 1, ROUTE_114).expired);
    }

    #[test]
    fn the_counter_wraps_at_sixteen_bits_without_expiring() {
        let out = step(u16::MAX, 1, ROUTE_114);
        assert_eq!(out.steps, 0);
        assert!(!out.expired);
    }

    #[test]
    fn no_location_leaves_everything_untouched() {
        for steps in [0, 500, 999, 1500, u16::MAX] {
            let out = step_expiry(steps, None, &at(24, 105));
            assert_eq!(
                out,
                ExpiryStep {
                    steps,
                    location: None,
                    should_end_weather: false,
                    expired: false,
                }
            );
        }
    }

    #[test]
    fn route_114_expires_for_both_of_its_locations() {
        for raw in [1, 2] {
            let out = step(999, raw, ROUTE_114);
            assert!(out.expired, "location {raw}");
            assert_eq!(out.location, loc(raw));
            assert!(!out.should_end_weather);
        }
    }

    #[test]
    fn another_route_clears_the_location() {
        for raw in [1, 2] {
            let out = step(999, raw, (0, 30));
            assert!(!out.expired);
            assert_eq!(out.location, None);
            assert!(!out.should_end_weather);
        }
    }

    #[test]
    fn the_route_map_number_must_be_in_group_zero() {
        let out = step(999, 1, (1, 29));
        assert!(!out.expired);
        assert_eq!(out.location, None);
    }

    #[test]
    fn each_cave_map_ends_the_weather_and_keeps_the_location() {
        let caves = [
            (24, 101), // Underwater Marine Cave
            (24, 102), // Marine Cave entrance
            (24, 103), // Marine Cave end
            (24, 104), // Terra Cave entrance
            (24, 105), // Terra Cave end
        ];
        for (group, num) in caves {
            let out = step(999, 3, (group, num));
            assert!(out.should_end_weather, "map {group}.{num}");
            assert!(!out.expired);
            assert_eq!(out.location, loc(3));
            assert_eq!(out.steps, 0);
        }
    }

    #[test]
    fn each_underwater_route_map_ends_the_weather_and_keeps_the_location() {
        for num in [52, 54, 55, 56] {
            let out = step(999, 12, (0, num));
            assert!(out.should_end_weather, "map 0.{num}");
            assert!(!out.expired);
            assert_eq!(out.location, loc(12));
            assert_eq!(out.steps, 0);
        }
    }

    #[test]
    fn cave_map_numbers_in_another_group_do_not_end_the_weather() {
        for (group, num) in [(23, 105), (25, 101), (1, 52), (24, 100), (24, 106), (0, 53)] {
            let out = step(999, 3, (group, num));
            assert!(!out.should_end_weather, "map {group}.{num}");
            assert_eq!(out.location, None);
        }
    }

    #[test]
    fn each_location_expires_only_on_its_own_route() {
        let route_pairs = [
            "MAP_ROUTE114",
            "MAP_ROUTE115",
            "MAP_ROUTE116",
            "MAP_ROUTE118",
            "MAP_ROUTE105",
            "MAP_ROUTE125",
            "MAP_ROUTE127",
            "MAP_ROUTE129",
        ];
        let table = MapHeaderTable::new();
        for raw in 1..=16u16 {
            let own = loc(raw).unwrap().route_map_num();
            let header = table.get_by_position(0, own.cast_unsigned()).unwrap();
            assert_eq!(
                header.id,
                MapId(route_pairs[usize::from((raw - 1) / 2)]),
                "location {raw}"
            );
        }
    }

    #[test]
    fn a_location_never_expires_on_another_locations_route() {
        for raw in 1..=16u16 {
            for other in 1..=16u16 {
                let own = loc(other).unwrap().route_map_num();
                let out = step(999, raw, (0, own));
                let same_route = loc(raw).unwrap().route_map_num() == own;
                assert_eq!(
                    out.expired, same_route,
                    "location {raw} on route of {other}"
                );
                assert_eq!(out.location.is_some(), same_route);
            }
        }
    }

    #[test]
    fn cave_and_underwater_literals_name_the_upstream_maps() {
        let table = MapHeaderTable::new();
        let named = [
            ((24, 101), "MAP_UNDERWATER_MARINE_CAVE"),
            ((24, 102), "MAP_MARINE_CAVE_ENTRANCE"),
            ((24, 103), "MAP_MARINE_CAVE_END"),
            ((24, 104), "MAP_TERRA_CAVE_ENTRANCE"),
            ((24, 105), "MAP_TERRA_CAVE_END"),
            ((0, 52), "MAP_UNDERWATER_ROUTE127"),
            ((0, 54), "MAP_UNDERWATER_ROUTE129"),
            ((0, 55), "MAP_UNDERWATER_ROUTE105"),
            ((0, 56), "MAP_UNDERWATER_ROUTE125"),
        ];
        for ((group, num), name) in named {
            let header = table.get_by_position(group, num).unwrap();
            assert_eq!(header.id, MapId(name));
        }
    }

    #[test]
    fn a_refused_location_propagates_as_a_standard_error_naming_the_value() {
        fn read(raw: u16) -> Result<Option<AbnormalWeatherLocation>, Box<dyn std::error::Error>> {
            Ok(AbnormalWeatherLocation::from_var(raw)?)
        }
        let message = read(17).unwrap_err().to_string();
        assert!(message.contains("17"), "{message}");
        assert!(read(16).is_ok());
    }

    #[test]
    fn location_variable_round_trips_and_refuses_values_past_the_table() {
        assert_eq!(AbnormalWeatherLocation::from_var(0), Ok(None));
        for raw in 1..=16 {
            assert_eq!(loc(raw).unwrap().var(), raw);
        }
        assert_eq!(
            AbnormalWeatherLocation::from_var(17),
            Err(AbnormalWeatherError::LocationOutOfRange(17))
        );
        assert_eq!(
            AbnormalWeatherLocation::from_var(u16::MAX),
            Err(AbnormalWeatherError::LocationOutOfRange(u16::MAX))
        );
    }
}
