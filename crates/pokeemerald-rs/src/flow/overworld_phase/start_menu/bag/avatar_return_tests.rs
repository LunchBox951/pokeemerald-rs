//! What the field's reload resets in the player's avatar on the way back
//! from the bag.

use engine::overworld::metatile_behavior::MB_SLIDE_EAST;
use engine::overworld::{Direction, PlayerState, WALK_FRAMES_PER_TILE};
use platform::Buttons;

use super::test_support::Session;
use super::OverworldPhase;
use crate::bag_menu::host_fixture;
use crate::overworld::test_support::{synthetic_scene, synthetic_scene_with_special_tile};

const GROUND: u8 = 3;
const LITTLEROOT: assets::MapId = assets::MapId("MAP_LITTLEROOT_TOWN");

/// A session whose player has just finished a held walk east onto `(5, 4)`,
/// with no keypad poll since the landing.
fn session_after_a_held_step(label: &str) -> Session {
    let phase = OverworldPhase::for_test(
        synthetic_scene(20, 20),
        LITTLEROOT,
        PlayerState::new((4, 4), GROUND, Direction::East),
        None,
    );
    let mut session = Session::with_phase(label, &host_fixture::pack_bytes(), phase);
    for _ in 0..WALK_FRAMES_PER_TILE {
        session.frame(Buttons::RIGHT);
    }
    assert_eq!(session.phase().player.position(), (5, 4));
    session
}

/// `ShowStartMenu` leaves `runningState` alone (`start_menu.c:581-588`), so a
/// menu closed without the bag trip keeps the walking streak: the next
/// direction steps without turning first (`CheckMovementInputNotOnBike`,
/// `field_player_avatar.c:587-595`).
#[test]
fn closing_the_menu_without_the_bag_keeps_the_walking_streak() {
    let mut session = session_after_a_held_step("streak-kept");
    session.open_start_menu();
    session.frame(Buttons::B);
    session.frame(Buttons::UP);
    assert!(session.phase().player.in_transit());
    assert_eq!(session.phase().player.turn_frames_remaining(), 0);
}

/// `ClearPlayerAvatarInfo` zeroes `runningState` on the way back from the bag
/// (`field_player_avatar.c:1337-1340`; `event_object_movement.c:1719`), so the
/// first direction the returned field reads that differs from the facing turns
/// the player instead of stepping, however recently it was walking.
#[test]
fn bag_return_ends_the_walking_streak() {
    let mut session = session_after_a_held_step("streak-reset");
    session.open_the_bag();
    session.close_the_bag();
    session.frame(Buttons::B);
    session.frame(Buttons::UP);
    let player = &session.phase().player;
    assert!(!player.in_transit(), "the first UP turns, it does not step");
    assert_eq!(player.position(), (5, 4));
    assert_eq!(player.facing(), Direction::North);
    assert!(player.turn_frames_remaining() > 0);
}

/// A manual step into a wall on a forced-movement tile arms it
/// (`field_player_avatar.c:401-405`); recovery sets `CONTROLLABLE`, so the
/// returned field does not dispatch the tile's forced movement until a new
/// attempt (`GetForcedMovementByMetatileBehavior`, `:412-427`).
#[test]
fn bag_return_disarms_forced_movement() {
    let phase = OverworldPhase::for_test(
        synthetic_scene_with_special_tile(7, 10, (6, 4), MB_SLIDE_EAST),
        LITTLEROOT,
        PlayerState::new((6, 4), GROUND, Direction::East),
        None,
    );
    let mut session = Session::with_phase("forced-disarm", &host_fixture::pack_bytes(), phase);
    session.frame(Buttons::RIGHT);
    assert!(
        session.phase().player.forced_movement_armed(),
        "setup: the blocked step arms the slide tile"
    );
    session.open_the_bag();
    session.close_the_bag();
    assert!(!session.phase().player.forced_movement_armed());
}
