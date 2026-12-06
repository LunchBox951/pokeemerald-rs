//! Cell resolution: the active grid, connected maps and the border.

use super::super::*;
use super::support::*;

#[test]
fn cell_at_reads_the_grid_in_bounds_and_the_border_outside() {
    let map = SyntheticMap::new(4);
    let grid = map.grid();
    let border = map.border();

    assert_eq!(
        cell_at(&grid, &border, &[], 0, 0).metatile_id,
        INTERIOR_METATILE_ID
    );
    for position in [(-1, 0), (4, 0), (0, 4), (-50, 50)] {
        assert_eq!(
            cell_at(&grid, &border, &[], position.0, position.1).metatile_id,
            BORDER_METATILE_ID,
            "{position:?} lies outside the active grid"
        );
    }
}

#[test]
fn border_cells_use_backup_map_parity_not_layout_local() {
    let mut map = SyntheticMap::new(4);
    map.border_bytes = grid_bytes_from_metatile_ids([10, 11, 12, 13]);
    let grid = map.grid();
    let border = map.border();

    assert_eq!(
        cell_at(&grid, &border, &[], -1, 0).metatile_id,
        11,
        "west uses backup-map parity"
    );
    assert_eq!(
        cell_at(&grid, &border, &[], 0, -1).metatile_id,
        12,
        "north uses backup-map parity"
    );
    assert_eq!(
        cell_at(&grid, &border, &[], -1, -1).metatile_id,
        13,
        "northwest uses backup-map parity"
    );
    assert_eq!(
        cell_at(&grid, &border, &[], 4, 4).metatile_id,
        10,
        "southeast uses backup-map parity"
    );
}

#[test]
fn connected_cell_at_resolves_a_south_connection_with_offset() {
    let target_bytes = labeled_grid_bytes(6, 6);
    let target_layout = test_layout(6, 6);
    let grid = target_layout.grid(&target_bytes).unwrap();
    let connections = [ConnectionView {
        direction: ConnectionDirection::South,
        offset: 2,
        grid,
    }];

    assert_eq!(
        connected_cell_at(&connections, 4, 4, 3, 4)
            .unwrap()
            .metatile_id,
        labeled_metatile_id(6, 1, 0)
    );
    assert_eq!(
        connected_cell_at(&connections, 4, 4, 4, 5)
            .unwrap()
            .metatile_id,
        labeled_metatile_id(6, 2, 1)
    );
    assert!(connected_cell_at(&connections, 4, 4, 1, 4).is_none());
    assert!(connected_cell_at(&connections, 4, 4, 3, 3).is_none());
}

#[test]
fn connected_cell_at_resolves_a_north_connection_and_bounds_by_connected_height() {
    let target_bytes = labeled_grid_bytes(6, 6);
    let target_layout = test_layout(6, 6);
    let grid = target_layout.grid(&target_bytes).unwrap();
    let connections = [ConnectionView {
        direction: ConnectionDirection::North,
        offset: 1,
        grid,
    }];

    assert_eq!(
        connected_cell_at(&connections, 4, 4, 2, -1)
            .unwrap()
            .metatile_id,
        labeled_metatile_id(6, 1, 5)
    );
    assert_eq!(
        connected_cell_at(&connections, 4, 4, 2, -6)
            .unwrap()
            .metatile_id,
        labeled_metatile_id(6, 1, 0)
    );
    assert!(connected_cell_at(&connections, 4, 4, 2, -7).is_none());
}

#[test]
fn connected_cell_at_resolves_west_and_east_connections() {
    let target_bytes = labeled_grid_bytes(6, 6);
    let target_layout = test_layout(6, 6);
    let grid = target_layout.grid(&target_bytes).unwrap();
    let west = [ConnectionView {
        direction: ConnectionDirection::West,
        offset: 3,
        grid,
    }];
    assert_eq!(
        connected_cell_at(&west, 4, 4, -1, 5).unwrap().metatile_id,
        labeled_metatile_id(6, 5, 2)
    );
    assert_eq!(
        connected_cell_at(&west, 4, 4, -6, 5).unwrap().metatile_id,
        labeled_metatile_id(6, 0, 2)
    );
    assert!(connected_cell_at(&west, 4, 4, -7, 5).is_none());

    let east = [ConnectionView {
        direction: ConnectionDirection::East,
        offset: -2,
        grid,
    }];
    assert_eq!(
        connected_cell_at(&east, 4, 4, 4, 1).unwrap().metatile_id,
        labeled_metatile_id(6, 0, 3)
    );
    assert_eq!(
        connected_cell_at(&east, 4, 4, 9, 1).unwrap().metatile_id,
        labeled_metatile_id(6, 5, 3)
    );
    assert!(connected_cell_at(&east, 4, 4, 10, 1).is_none());
}

fn assert_backup_map_band_edge(
    direction: ConnectionDirection,
    covered_world: (i32, i32),
    connected_target: (u16, u16),
    outside_world: (i32, i32),
) {
    const ACTIVE: u16 = 4;
    const CONNECTED: u16 = 16;

    let target_bytes = labeled_grid_bytes(CONNECTED, CONNECTED);
    let target_layout = test_layout(CONNECTED, CONNECTED);
    let grid = target_layout.grid(&target_bytes).unwrap();
    let connection = [ConnectionView {
        direction,
        offset: 0,
        grid,
    }];

    let covered_cell = connected_cell_at(
        &connection,
        ACTIVE,
        ACTIVE,
        covered_world.0,
        covered_world.1,
    )
    .unwrap();
    assert_eq!(
        covered_cell.metatile_id,
        labeled_metatile_id(CONNECTED, connected_target.0, connected_target.1),
        "the {direction:?} edge of the backup-map band must resolve"
    );
    assert!(
        connected_cell_at(
            &connection,
            ACTIVE,
            ACTIVE,
            outside_world.0,
            outside_world.1,
        )
        .is_none(),
        "one cell past the {direction:?} edge must not resolve"
    );
}

// Upstream's band extents, pinned independently so the assertions
// below cannot drift with an accidental MAP_OFFSET change.
const _: () = assert!(
    BACKUP_MAP_MIN == -7 && BACKUP_MAP_MAX_PAST_EAST == 7 && BACKUP_MAP_MAX_PAST_SOUTH == 6
);

#[test]
fn connected_cell_at_stops_at_upstreams_backup_map_band_edge() {
    const ACTIVE: i32 = 4;
    const CONNECTED: i32 = 16;
    const CROSS_AXIS: i32 = 2;

    assert_backup_map_band_edge(
        ConnectionDirection::West,
        (BACKUP_MAP_MIN, CROSS_AXIS),
        (
            u16::try_from(CONNECTED + BACKUP_MAP_MIN).unwrap(),
            u16::try_from(CROSS_AXIS).unwrap(),
        ),
        (BACKUP_MAP_MIN - 1, CROSS_AXIS),
    );
    assert_backup_map_band_edge(
        ConnectionDirection::East,
        (ACTIVE + BACKUP_MAP_MAX_PAST_EAST, CROSS_AXIS),
        (
            u16::try_from(BACKUP_MAP_MAX_PAST_EAST).unwrap(),
            u16::try_from(CROSS_AXIS).unwrap(),
        ),
        (ACTIVE + BACKUP_MAP_MAX_PAST_EAST + 1, CROSS_AXIS),
    );
    assert_backup_map_band_edge(
        ConnectionDirection::North,
        (CROSS_AXIS, BACKUP_MAP_MIN),
        (
            u16::try_from(CROSS_AXIS).unwrap(),
            u16::try_from(CONNECTED + BACKUP_MAP_MIN).unwrap(),
        ),
        (CROSS_AXIS, BACKUP_MAP_MIN - 1),
    );
    assert_backup_map_band_edge(
        ConnectionDirection::South,
        (CROSS_AXIS, ACTIVE + BACKUP_MAP_MAX_PAST_SOUTH),
        (
            u16::try_from(CROSS_AXIS).unwrap(),
            u16::try_from(BACKUP_MAP_MAX_PAST_SOUTH).unwrap(),
        ),
        (CROSS_AXIS, ACTIVE + BACKUP_MAP_MAX_PAST_SOUTH + 1),
    );
}

#[test]
fn cell_at_falls_back_to_the_border_one_step_past_the_backup_map_band() {
    const CONNECTED_SIZE: u16 = 16;

    let map = SyntheticMap::new(4);
    let grid = map.grid();
    let border = map.border();

    let target_bytes = labeled_grid_bytes(CONNECTED_SIZE, CONNECTED_SIZE);
    let target_layout = test_layout(CONNECTED_SIZE, CONNECTED_SIZE);
    let connections = [ConnectionView {
        direction: ConnectionDirection::West,
        offset: 0,
        grid: target_layout.grid(&target_bytes).unwrap(),
    }];

    assert_eq!(
        cell_at(&grid, &border, &connections, BACKUP_MAP_MIN, 2).metatile_id,
        labeled_metatile_id(
            CONNECTED_SIZE,
            u16::try_from(i32::from(CONNECTED_SIZE) + BACKUP_MAP_MIN).unwrap(),
            2
        ),
        "the westmost backed coordinate resolves connected content"
    );
    assert_eq!(
        cell_at(&grid, &border, &connections, BACKUP_MAP_MIN - 1, 2).metatile_id,
        BORDER_METATILE_ID,
        "the next coordinate falls back to the border"
    );
}

#[test]
fn connected_cell_at_ignores_dive_and_emerge_connections() {
    let target_bytes = labeled_grid_bytes(6, 6);
    let target_layout = test_layout(6, 6);
    let grid = target_layout.grid(&target_bytes).unwrap();
    let connections = [
        ConnectionView {
            direction: ConnectionDirection::Dive,
            offset: 0,
            grid,
        },
        ConnectionView {
            direction: ConnectionDirection::Emerge,
            offset: 0,
            grid,
        },
    ];
    assert!(connected_cell_at(&connections, 4, 4, 2, 4).is_none());
    assert!(connected_cell_at(&connections, 4, 4, -1, 2).is_none());
}

#[test]
fn connected_cell_at_lets_a_later_declared_connection_overwrite_an_earlier_one() {
    let first_bytes = labeled_grid_bytes(6, 6);
    let first_layout = test_layout(6, 6);
    let first = first_layout.grid(&first_bytes).unwrap();
    let second_metatile_id = 99;
    let second_bytes = uniform_grid_bytes(6, 6, second_metatile_id);
    let second_layout = test_layout(6, 6);
    let second = second_layout.grid(&second_bytes).unwrap();

    let connections = [
        ConnectionView {
            direction: ConnectionDirection::South,
            offset: 0,
            grid: first,
        },
        ConnectionView {
            direction: ConnectionDirection::South,
            offset: 0,
            grid: second,
        },
    ];
    assert_eq!(
        connected_cell_at(&connections, 4, 4, 1, 4)
            .unwrap()
            .metatile_id,
        second_metatile_id,
        "the later-declared connection must win where both cover the same cell"
    );

    let south_at_corner = ConnectionView {
        direction: ConnectionDirection::South,
        offset: -1,
        grid: first,
    };
    let west_at_corner = ConnectionView {
        direction: ConnectionDirection::West,
        offset: 0,
        grid: second,
    };
    assert_eq!(
        connected_cell_at(std::slice::from_ref(&south_at_corner), 4, 4, -1, 4)
            .unwrap()
            .metatile_id,
        labeled_metatile_id(6, 0, 0),
        "the South arm alone must resolve at the corner"
    );
    assert_eq!(
        connected_cell_at(std::slice::from_ref(&west_at_corner), 4, 4, -1, 4)
            .unwrap()
            .metatile_id,
        second_metatile_id,
        "the West arm alone must resolve at the corner"
    );
    let corner = [south_at_corner, west_at_corner];
    assert_eq!(
        connected_cell_at(&corner, 4, 4, -1, 4).unwrap().metatile_id,
        second_metatile_id,
        "at a corner, the later-declared direction must win"
    );
    let [south_at_corner, west_at_corner] = corner;
    let corner_reversed = [west_at_corner, south_at_corner];
    assert_eq!(
        connected_cell_at(&corner_reversed, 4, 4, -1, 4)
            .unwrap()
            .metatile_id,
        labeled_metatile_id(6, 0, 0),
        "reversing the declaration order must reverse which direction wins"
    );
}

#[test]
fn cell_at_prefers_the_grid_then_a_connection_then_the_border() {
    let map = SyntheticMap::new(4);
    let grid = map.grid();
    let border = map.border();

    let target_bytes = labeled_grid_bytes(3, 3);
    let target_layout = test_layout(3, 3);
    let target_grid = target_layout.grid(&target_bytes).unwrap();
    let connections = [ConnectionView {
        direction: ConnectionDirection::South,
        offset: 0,
        grid: target_grid,
    }];

    assert_eq!(
        cell_at(&grid, &border, &connections, 0, 0).metatile_id,
        INTERIOR_METATILE_ID,
        "the active grid has first precedence"
    );
    assert_eq!(
        cell_at(&grid, &border, &connections, 1, 4).metatile_id,
        labeled_metatile_id(3, 1, 0),
        "a matching connection has second precedence"
    );
    for position in [(3, 4), (-1, 0)] {
        assert_eq!(
            cell_at(&grid, &border, &connections, position.0, position.1).metatile_id,
            BORDER_METATILE_ID,
            "{position:?} is covered by neither grid nor connection"
        );
    }
}

#[test]
fn cell_at_resolves_extreme_coordinates_to_the_border() {
    let map = SyntheticMap::new(4);
    let grid = map.grid();
    let border = map.border();
    for (x, y) in [(i32::MAX, 0), (i32::MIN, 0), (0, i32::MAX), (0, i32::MIN)] {
        assert_eq!(
            cell_at(&grid, &border, &[], x, y).metatile_id,
            BORDER_METATILE_ID
        );
    }
}
