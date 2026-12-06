//! `camera_lag_px`: the pixels the camera still owes a walking or sliding player.

use super::super::*;
use super::support::*;
use assets::MapId;
use engine::overworld::{Direction as EngineDirection, WALK_FRAMES_PER_TILE};

/// A player who entered an `MB_SLIDE_EAST` tile ordinarily, then had
/// `elapsed` frames of the tile's own eight-frame forced dispatch
/// drained -- proves [`camera_lag_px`] reads the active crossing's own
/// duration rather than assuming [`WALK_FRAMES_PER_TILE`].
fn player_mid_dispatched_slide(elapsed: u8) -> PlayerState {
    const MAP_SIZE: u16 = 10;
    const SLIDE_TILE: (u16, u16) = (5, 5);
    const SLIDE_METATILE_ID: u16 = 1;

    let mut grid_bytes = uniform_grid_bytes(MAP_SIZE, MAP_SIZE, INTERIOR_METATILE_ID);
    let slide_offset =
        (usize::from(SLIDE_TILE.1) * usize::from(MAP_SIZE) + usize::from(SLIDE_TILE.0)) * 2;
    let slide_cell_bytes = cell(SLIDE_METATILE_ID, 0, WALKABLE_ELEVATION).to_le_bytes();
    grid_bytes[slide_offset..slide_offset + 2].copy_from_slice(&slide_cell_bytes);

    let layout = test_layout(MAP_SIZE, MAP_SIZE);
    let grid = layout.grid(&grid_bytes).unwrap();
    let header = test_header();
    let events = test_events();
    let attrs = [
        u16::from(engine::overworld::metatile_behavior::MB_NORMAL).to_le_bytes(),
        u16::from(engine::overworld::metatile_behavior::MB_SLIDE_EAST).to_le_bytes(),
    ]
    .concat();
    let runtime = engine::overworld::MapRuntime::new(
        MapId("MAP_TEST"),
        &header,
        &events,
        grid,
        MetatileAttributeTable::new(&attrs),
        MetatileAttributeTable::new(&[]),
    );
    let no_connections = |_: MapId| -> Option<(u16, u16)> { None };

    let entry = (i32::from(SLIDE_TILE.0) - 1, i32::from(SLIDE_TILE.1));
    let mut player = PlayerState::new(entry, WALKABLE_ELEVATION, EngineDirection::East);
    assert!(
        matches!(
            player.step(
                Some(EngineDirection::East),
                &runtime,
                &no_connections,
                &NO_FLAGS
            ),
            engine::overworld::StepOutcome::Advanced { .. }
        ),
        "fixture precondition: the slide tile is entered like ordinary ground"
    );
    for _ in 0..WALK_FRAMES_PER_TILE {
        player.tick();
    }
    assert!(
        matches!(
            player.step(None, &runtime, &no_connections, &NO_FLAGS),
            engine::overworld::StepOutcome::Advanced { .. }
        ),
        "fixture precondition: the no-input poll dispatches the slide \
         tile's own crossing"
    );
    for _ in 0..elapsed {
        player.tick();
    }
    player
}

#[test]
fn camera_lag_px_owes_a_full_metatile_of_pixels_at_slide_start_and_two_per_frame() {
    use engine::overworld::SLIDE_FRAMES_PER_TILE;

    let start = player_mid_dispatched_slide(0);
    assert!(
        start.in_transit(),
        "fixture precondition: still mid-crossing"
    );
    assert_eq!(
        camera_lag_px(&start),
        (METATILE_PX, 0),
        "a dispatched slide crossing starts owing a full metatile of \
         pixels, the same as any other crossing: a tile is always \
         METATILE_PX wide regardless of its own frame count"
    );

    let mid = player_mid_dispatched_slide(SLIDE_FRAMES_PER_TILE / 2);
    assert!(mid.in_transit());
    assert_eq!(
        camera_lag_px(&mid),
        (METATILE_PX / 2, 0),
        "an eight-frame slide crossing covers two pixels per frame, not \
         one, so it is already half-owed at its own halfway point"
    );

    let last = player_mid_dispatched_slide(SLIDE_FRAMES_PER_TILE - 1);
    assert!(last.in_transit());
    assert_eq!(camera_lag_px(&last), (2, 0));

    let settled = player_mid_dispatched_slide(SLIDE_FRAMES_PER_TILE);
    assert!(
        !settled.in_transit(),
        "an eight-frame slide crossing must drain in exactly eight frames"
    );
    assert_eq!(camera_lag_px(&settled), (0, 0));
}

#[test]
fn camera_lag_px_is_zero_at_rest_and_the_remaining_signed_pixels_mid_step() {
    const ELAPSED: u8 = 6;
    let expected_remaining = i32::from(WALK_FRAMES_PER_TILE - ELAPSED);

    let at_rest = PlayerState::new((5, 5), WALKABLE_ELEVATION, EngineDirection::West);
    assert!(!at_rest.in_transit());
    assert_eq!(
        camera_lag_px(&at_rest),
        (0, 0),
        "a player who is not stepping owes no lag on either axis"
    );

    let west = player_after_step_frames(EngineDirection::West, ELAPSED);
    assert!(west.in_transit());
    assert_eq!(west.step_progress(), ELAPSED);
    assert_eq!(camera_lag_px(&west), (-expected_remaining, 0));

    let last = player_after_step_frames(EngineDirection::West, WALK_FRAMES_PER_TILE - 1);
    assert!(last.in_transit());
    assert_eq!(camera_lag_px(&last), (-1, 0));
    let settled = player_after_step_frames(EngineDirection::West, WALK_FRAMES_PER_TILE);
    assert!(!settled.in_transit());
    assert_eq!(camera_lag_px(&settled), (0, 0));

    let north = player_after_step_frames(EngineDirection::North, ELAPSED);
    assert_eq!(camera_lag_px(&north), (0, -expected_remaining));
    let south = player_after_step_frames(EngineDirection::South, ELAPSED);
    assert_eq!(camera_lag_px(&south), (0, expected_remaining));
    let east = player_after_step_frames(EngineDirection::East, ELAPSED);
    assert_eq!(camera_lag_px(&east), (expected_remaining, 0));
}

#[test]
fn camera_lag_px_follows_the_committed_step_after_a_scripted_face_turn() {
    const ELAPSED: u8 = 6;
    let expected_remaining = i32::from(WALK_FRAMES_PER_TILE - ELAPSED);

    let mut player = player_after_step_frames(EngineDirection::South, ELAPSED);
    assert!(player.in_transit(), "the fixture must remain mid-step");
    assert_eq!(camera_lag_px(&player), (0, expected_remaining));

    player.face(EngineDirection::West);
    assert_eq!(player.facing(), EngineDirection::West);
    assert!(player.in_transit(), "facing does not interrupt the step");
    assert_eq!(
        camera_lag_px(&player),
        (0, expected_remaining),
        "the committed south step still owes its vertical pixels"
    );
}
