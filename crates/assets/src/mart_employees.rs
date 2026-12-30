//! The twelve Poké Mart maps and the local object id of each one's clerk.
//!
//! Source: `sPokeMarts` (`src/field_specials.c:3590-3604`), the table
//! `GetMartEmployeeObjectEventId` scans (`:3606-3615`); the
//! `LOCALID_*_MART_CLERK` ids come from the clerk's `local_id` in each map's
//! `data/maps/*/map.json`. Rows keep upstream order and name their map with
//! the shared [`MapId`], so a row's `(group, number)` position is read from
//! [`MapHeaderTable`] rather than stored a second time.
//!
//! Every clerk's local id is `1`, and the upstream wrapper's fallback for a map
//! outside the table is also `1`, so the id alone cannot say whether a map has
//! a row. The lookups here return the row, or `None` for a real map that has
//! none, and never substitute the fallback.
//!
//! This is data only. The field special itself, its fallback, the
//! questionnaire script that calls it and the object-event lookup are not
//! ported here.

use std::error::Error;
use std::fmt;

use crate::map_headers::MapHeaderTable;
use crate::wild_encounters::MapId;

/// The number of Poké Mart rows (`ARRAY_COUNT(sPokeMarts)`).
pub const MART_EMPLOYEE_COUNT: usize = 12;

/// A failed lookup of a Poké Mart employee row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MartEmployeeError {
    /// The map name is not in the map-header table.
    UnknownMap(&'static str),
    /// No map sits at this `(group, number)` position.
    UnknownPosition {
        /// The `MAP_GROUP` that was asked for.
        group: u8,
        /// The `MAP_NUM` that was asked for.
        num: u8,
    },
}

impl fmt::Display for MartEmployeeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownMap(name) => write!(f, "unknown map `{name}` (not in the map headers)"),
            Self::UnknownPosition { group, num } => {
                write!(f, "no map at group {group}, number {num}")
            }
        }
    }
}

impl Error for MartEmployeeError {}

/// One `sPokeMarts` row: a Poké Mart map and its clerk's local object id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MartEmployee {
    map: MapId,
    local_id: u8,
}

impl MartEmployee {
    /// Returns the Poké Mart map this row is for.
    #[must_use]
    pub const fn map(self) -> MapId {
        self.map
    }

    /// Returns the local object id of the clerk on [`Self::map`]; `1` for every
    /// row.
    #[must_use]
    pub const fn local_id(self) -> u8 {
        self.local_id
    }
}

const fn row(map: &'static str) -> MartEmployee {
    MartEmployee {
        map: MapId(map),
        local_id: 1,
    }
}

/// The rows, in upstream order.
const ROWS: [MartEmployee; MART_EMPLOYEE_COUNT] = [
    row("MAP_OLDALE_TOWN_MART"),
    row("MAP_LAVARIDGE_TOWN_MART"),
    row("MAP_FALLARBOR_TOWN_MART"),
    row("MAP_VERDANTURF_TOWN_MART"),
    row("MAP_PETALBURG_CITY_MART"),
    row("MAP_SLATEPORT_CITY_MART"),
    row("MAP_MAUVILLE_CITY_MART"),
    row("MAP_RUSTBORO_CITY_MART"),
    row("MAP_FORTREE_CITY_MART"),
    row("MAP_MOSSDEEP_CITY_MART"),
    row("MAP_SOOTOPOLIS_CITY_MART"),
    row("MAP_BATTLE_FRONTIER_MART"),
];

/// Returns all [`MART_EMPLOYEE_COUNT`] rows, Oldale first, in upstream order.
#[must_use]
pub const fn mart_employees() -> &'static [MartEmployee; MART_EMPLOYEE_COUNT] {
    &ROWS
}

fn row_for(map: MapId) -> Option<MartEmployee> {
    ROWS.iter().copied().find(|row| row.map == map)
}

/// Returns the row for `map`: `Some` when `map` is one of the twelve Marts and
/// `None` when it is a real map that has no row.
///
/// # Errors
///
/// Returns [`MartEmployeeError::UnknownMap`] when `map` is not in the
/// map-header table.
pub fn mart_employee(map: MapId) -> Result<Option<MartEmployee>, MartEmployeeError> {
    MapHeaderTable::new()
        .header(map)
        .map_err(|_| MartEmployeeError::UnknownMap(map.name()))?;
    Ok(row_for(map))
}

/// Returns the row for the map at `(group, num)`, matching the position scan
/// `GetMartEmployeeObjectEventId` does: `Some` for one of the twelve Marts and
/// `None` for a real map that has no row.
///
/// # Errors
///
/// Returns [`MartEmployeeError::UnknownPosition`] when no map sits at
/// `(group, num)`.
pub fn mart_employee_at(group: u8, num: u8) -> Result<Option<MartEmployee>, MartEmployeeError> {
    let header = MapHeaderTable::new()
        .get_by_position(group, num)
        .ok_or(MartEmployeeError::UnknownPosition { group, num })?;
    Ok(row_for(header.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(map, group, number)` per row, in order; positions re-derived from
    /// `data/maps/map_groups.json`.
    const EXPECTED: [(&str, u8, u8); MART_EMPLOYEE_COUNT] = [
        ("MAP_OLDALE_TOWN_MART", 2, 4),
        ("MAP_LAVARIDGE_TOWN_MART", 4, 4),
        ("MAP_FALLARBOR_TOWN_MART", 5, 0),
        ("MAP_VERDANTURF_TOWN_MART", 6, 3),
        ("MAP_PETALBURG_CITY_MART", 8, 6),
        ("MAP_SLATEPORT_CITY_MART", 9, 13),
        ("MAP_MAUVILLE_CITY_MART", 10, 7),
        ("MAP_RUSTBORO_CITY_MART", 11, 7),
        ("MAP_FORTREE_CITY_MART", 12, 4),
        ("MAP_MOSSDEEP_CITY_MART", 14, 5),
        ("MAP_SOOTOPOLIS_CITY_MART", 15, 4),
        ("MAP_BATTLE_FRONTIER_MART", 26, 55),
    ];

    #[test]
    fn the_rows_are_the_twelve_marts_in_upstream_order() {
        let rows = mart_employees();
        assert_eq!(rows.len(), 12);
        for (row, (name, _, _)) in rows.iter().zip(EXPECTED) {
            assert_eq!(row.map(), MapId(name));
            assert_eq!(row.local_id(), 1, "{name}");
        }
    }

    #[test]
    fn each_row_sits_at_its_pinned_position() {
        let headers = MapHeaderTable::new();
        for (name, group, num) in EXPECTED {
            let header = headers.get_by_position(group, num).expect(name);
            assert_eq!(header.id, MapId(name), "position ({group}, {num})");
            assert_eq!((header.group, header.num), (group, num), "{name}");
        }
    }

    #[test]
    fn each_mart_is_a_member_by_map_and_by_position() {
        for (name, group, num) in EXPECTED {
            let by_map = mart_employee(MapId(name)).unwrap();
            let by_position = mart_employee_at(group, num).unwrap();
            let found = by_map.unwrap_or_else(|| panic!("{name} has no row"));
            assert_eq!(found.map(), MapId(name));
            assert_eq!(found.local_id(), 1);
            assert_eq!(by_position, by_map, "{name}");
        }
    }

    #[test]
    fn the_unused_lilycove_mart_has_no_row() {
        let map = MapId("MAP_LILYCOVE_CITY_UNUSED_MART");
        assert_eq!(mart_employee(map), Ok(None));
    }

    #[test]
    fn a_real_non_mart_map_has_no_row_instead_of_the_fallback() {
        let headers = MapHeaderTable::new();
        for header in headers.iter() {
            let listed = EXPECTED.iter().any(|(name, _, _)| MapId(name) == header.id);
            assert_eq!(
                mart_employee(header.id).unwrap().is_some(),
                listed,
                "{}",
                header.id.name()
            );
            assert_eq!(
                mart_employee_at(header.group, header.num)
                    .unwrap()
                    .is_some(),
                listed,
                "{}",
                header.id.name()
            );
        }
        assert_eq!(mart_employee(MapId("MAP_LITTLEROOT_TOWN")), Ok(None));
        assert_eq!(mart_employee_at(0, 0), Ok(None));
    }

    #[test]
    fn a_name_outside_the_map_headers_is_refused() {
        assert_eq!(
            mart_employee(MapId("MAP_NOT_A_MAP")),
            Err(MartEmployeeError::UnknownMap("MAP_NOT_A_MAP"))
        );
        assert_eq!(
            mart_employee(MapId("")),
            Err(MartEmployeeError::UnknownMap(""))
        );
    }

    #[test]
    fn a_position_outside_the_map_headers_is_refused() {
        let headers = MapHeaderTable::new();
        let one_past_a_group = |group: u8| {
            let count = headers.group(group).expect("group exists").maps.len();
            (group, u8::try_from(count).unwrap())
        };
        let mut missing = vec![one_past_a_group(2), one_past_a_group(26)];
        missing.extend([(2, 255), (255, 0), (255, 255)]);
        for (group, num) in missing {
            assert_eq!(
                mart_employee_at(group, num),
                Err(MartEmployeeError::UnknownPosition { group, num })
            );
        }
    }

    #[test]
    fn the_errors_name_what_was_asked_for() {
        assert!(MartEmployeeError::UnknownMap("MAP_X")
            .to_string()
            .contains("MAP_X"));
        let message = MartEmployeeError::UnknownPosition { group: 7, num: 99 }.to_string();
        assert!(message.contains('7') && message.contains("99"));
    }

    /// Reads a file of the pinned upstream checkout.
    fn upstream_file(relative: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("crate sits two levels below the workspace root")
            .join("pokeemerald");
        std::fs::read_to_string(root.join(relative)).unwrap_or_else(|error| {
            panic!("cannot read pokeemerald/{relative}: {error}; run ./init.sh")
        })
    }

    /// The text between `start` and the next `end` after it.
    fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source
            .find(start)
            .unwrap_or_else(|| panic!("`{start}` not found"))
            + start.len();
        let length = source[from..]
            .find(end)
            .unwrap_or_else(|| panic!("`{end}` not found after `{start}`"));
        &source[from..from + length]
    }

    /// The 1-based object-event index of `local_id_name` on `map_name`, found
    /// by counting object entries in that map's `map.json` up to its
    /// `local_id`, as the upstream build numbers `LOCALID_*` constants.
    fn local_id_in_map_json(map_name: &str, local_id_name: &str) -> u8 {
        let maps = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("crate sits two levels below the workspace root")
            .join("pokeemerald/data/maps");
        let wanted = format!("\"id\": \"{map_name}\"");
        for entry in std::fs::read_dir(&maps).expect("data/maps; run ./init.sh") {
            let path = entry.unwrap().path().join("map.json");
            let Ok(json) = std::fs::read_to_string(&path) else {
                continue;
            };
            if !json.lines().take(3).any(|line| line.contains(&wanted)) {
                continue;
            }
            let objects = between(&json, "\"object_events\": [", "\"warp_events\"");
            let marker = format!("\"local_id\": \"{local_id_name}\"");
            let before = objects
                .find(&marker)
                .unwrap_or_else(|| panic!("`{local_id_name}` not in {map_name}"));
            return u8::try_from(objects[..before].matches("\"graphics_id\"").count() + 1).unwrap();
        }
        panic!("no map.json for {map_name}");
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_table() {
        let source = upstream_file("src/field_specials.c");
        let body = between(&source, "static const u8 sPokeMarts[][3] =", "};");
        let upstream: Vec<(String, String)> = body
            .lines()
            .filter(|line| line.contains("MAP_GROUP("))
            .map(|line| {
                let map = between(line, "MAP_GROUP(", ")").to_string();
                let local = line
                    .trim()
                    .trim_end_matches(',')
                    .trim_end_matches('}')
                    .rsplit(',')
                    .next()
                    .unwrap()
                    .trim()
                    .to_string();
                (map, local)
            })
            .collect();

        assert_eq!(upstream.len(), MART_EMPLOYEE_COUNT);
        for (index, (map, local)) in upstream.iter().enumerate() {
            let employee = mart_employees()[index];
            assert_eq!(employee.map().name(), map, "row {index} map");
            assert_eq!(
                employee.local_id(),
                local_id_in_map_json(map, local),
                "row {index} local id"
            );
        }
    }
}
