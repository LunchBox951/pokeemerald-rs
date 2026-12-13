//! Trainer sight-cone geometry: whether a [`TrainerType::Normal`] object
//! event's facing-direction cone reaches the player.
//!
//! The trainer's position, facing, and elevation come from its
//! [`LiveObjectEvent`] state, and intermediate blockers are the
//! [`ObjectEventCollection`]'s live entries plus the player's departing tile;
//! the immutable template supplies only the trainer type, sight range, and
//! hide flag.
//!
//! A pure, stateless query over an already-decided player position, facing,
//! and world snapshot; call-site timing relative to movement is the
//! caller's concern, not this module's.

use assets::TrainerType;

use super::collision::{directionally_impassable, elevation_mismatch, elevations_compatible};
use super::direction::Direction;
use super::map_runtime::{ConnectedMapData, MapRuntime};
use super::metatile_behavior::MB_NORMAL;
use super::object_event::{LiveObjectEvent, ObjectEventCollection};
use super::player::PlayerState;

/// Whether `trainer` -- a [`TrainerType::Normal`] live object event on
/// `runtime`'s map -- currently sees `player`: its live facing-direction
/// cone, out to its template sight range, reaches `player`'s tile along a
/// clear, elevation-compatible line. `objects` supplies the other live
/// object events that can stand on the line (`trainer_see.c:301-312`). Hide flags are the
/// scheduler's admission concern, so none is read here.
///
/// Terrain reads reach the backup-layout band `maps` supplies, so a trainer a connection crossing
/// carried past the map's own edge still sees along it.
///
/// Returns `false` when `trainer` is not active (the scheduler has not admitted it, or has
/// retired it), for any other [`TrainerType`], a sight range of `0`, or an
/// [`assets::ObjectEvent::trainer_sight_or_berry_tree_id`] that fails to parse as
/// a `u8` -- the berry-tree half of that overloaded field reaching this
/// function is a caller error, not a panic.
#[must_use]
pub fn trainer_can_see_player(
    trainer: &LiveObjectEvent,
    objects: &ObjectEventCollection,
    runtime: &MapRuntime<'_>,
    maps: &dyn ConnectedMapData,
    player: &PlayerState,
) -> bool {
    let template = trainer.template();
    let state = trainer.state();
    if template.trainer_type != TrainerType::Normal {
        return false;
    }
    if !trainer.is_active() {
        return false;
    }
    let Some(sight_range) = template.trainer_sight_or_berry_tree_id.parse::<u8>().ok() else {
        return false;
    };
    if sight_range == 0 {
        return false;
    }
    let facing = state.facing();
    let trainer_pos = state.position();
    let Some(distance) = approach_distance(trainer_pos, player.position(), facing, sight_range)
    else {
        return false;
    };
    let world = SightWorld {
        trainer_id: trainer.id(),
        trainer_elevation: state.elevation(),
        objects,
        runtime,
        maps,
    };
    sight_line_clear(&world, trainer_pos, facing, distance, player)
}

/// The distance from `trainer_pos` to `player_pos` along `facing`, or
/// `None` when `player_pos` is off that axis, behind the trainer, or past
/// `range`.
fn approach_distance(
    trainer_pos: (i32, i32),
    player_pos: (i32, i32),
    facing: Direction,
    range: u8,
) -> Option<u8> {
    let (tx, ty) = trainer_pos;
    let (px, py) = player_pos;
    let range = i32::from(range);
    let distance = match facing {
        Direction::South if tx == px && py > ty && py <= ty + range => py - ty,
        Direction::North if tx == px && py < ty && py >= ty - range => ty - py,
        Direction::West if ty == py && px < tx && px >= tx - range => tx - px,
        Direction::East if ty == py && px > tx && px <= tx + range => px - tx,
        _ => return None,
    };
    u8::try_from(distance).ok()
}

/// What a sight line reads besides the trainer's own position and facing.
#[derive(Clone, Copy)]
struct SightWorld<'a> {
    /// The observing trainer's [`LiveObjectEvent::id`], which its own intermediate scan skips.
    trainer_id: u32,
    /// The trainer's live elevation.
    trainer_elevation: u8,
    /// The live object events that can block an intermediate tile or hold the final one.
    objects: &'a ObjectEventCollection,
    runtime: &'a MapRuntime<'a>,
    maps: &'a dyn ConnectedMapData,
}

/// Whether the straight line from `trainer_pos` to the tile `distance`
/// steps away along `facing` is clear and elevation-compatible.
fn sight_line_clear(
    world: &SightWorld<'_>,
    trainer_pos: (i32, i32),
    facing: Direction,
    distance: u8,
    player: &PlayerState,
) -> bool {
    let SightWorld {
        trainer_id,
        trainer_elevation,
        objects,
        runtime,
        maps,
    } = *world;
    let (dx, dy) = facing.delta();
    let (mut x, mut y) = trainer_pos;
    // The trainer never moves during this query, so its standing-tile
    // behavior is read once and reused for every step rather than re-read
    // per tile (`trainer_see.c:328`).
    let standing_behavior = runtime
        .metatile_behavior_in_band(trainer_pos.0, trainer_pos.1, maps)
        .unwrap_or(MB_NORMAL);

    let intermediate_tiles = distance.saturating_sub(1);
    for _ in 0..intermediate_tiles {
        x += dx;
        y += dy;
        if tile_blocks_intermediate_sight(world, standing_behavior, x, y, facing, player) {
            return false;
        }
    }

    x += dx;
    y += dy;
    // The final tile is the player's own by construction (`approach_distance`
    // only ever returns `Some` for a distance measured straight to
    // `player_pos`), so it takes the terrain-then-elevation-then-object
    // order `GetCollisionAtCoords` checks in, not the intermediate-tile
    // mask (`trainer_see.c:339`); the object checks below have no
    // `ELEVATION_MULTI_LEVEL` wildcard, unlike [`elevation_mismatch`].
    let Some(cell) = runtime.metatile_cell_in_band(x, y, maps) else {
        return false;
    };
    if cell.collision != 0 {
        return false;
    }
    let target_behavior = runtime
        .metatile_behavior_in_band(x, y, maps)
        .unwrap_or(MB_NORMAL);
    if directionally_impassable(standing_behavior, target_behavior, facing) {
        return false;
    }
    if elevation_mismatch(trainer_elevation, cell.elevation) {
        return false;
    }
    // `COLLISION_OBJECT_EVENT` is `DoesObjectCollideWithObjectAt` over every active object but
    // the trainer, so the player's object or any other compatible live object holding the tile
    // by its current or previous coordinates supplies it
    // (`event_object_movement.c:4724-4739`, `trainer_see.c:397-404`).
    elevations_compatible(trainer_elevation, player.elevation())
        || objects
            .collision_objects_at(x, y, trainer_elevation)
            .any(|object| object.id() != trainer_id)
}

/// Whether intermediate tile `(x, y)` -- one step along `facing`, strictly
/// between the trainer and the player -- blocks the sight line: any
/// collision bit, a directional wall, an elevation mismatch, or another
/// active object event occupying it (`DoesObjectCollideWithObjectAt` skips the
/// mover, so the observing trainer never blocks itself,
/// `event_object_movement.c:4733`), or the player's own object leaving it
/// (`event_object_movement.c:4724-4739`). An undecodable cell fails closed
/// (`true`).
fn tile_blocks_intermediate_sight(
    world: &SightWorld<'_>,
    standing_behavior: u8,
    x: i32,
    y: i32,
    facing: Direction,
    player: &PlayerState,
) -> bool {
    let SightWorld {
        trainer_id,
        trainer_elevation,
        objects,
        runtime,
        maps,
    } = *world;
    let Some(cell) = runtime.metatile_cell_in_band(x, y, maps) else {
        return true;
    };
    if cell.collision != 0 {
        return true;
    }
    let target_behavior = runtime
        .metatile_behavior_in_band(x, y, maps)
        .unwrap_or(MB_NORMAL);
    if directionally_impassable(standing_behavior, target_behavior, facing) {
        return true;
    }
    if elevation_mismatch(trainer_elevation, cell.elevation) {
        return true;
    }
    // The player is not in `objects`; its departing tile is held like a
    // walking NPC's. Its current tile is the line's end, never between.
    if player.previous_position() == (x, y)
        && elevations_compatible(trainer_elevation, player.elevation())
    {
        return true;
    }
    objects
        .collision_objects_at(x, y, trainer_elevation)
        .any(|object| object.id() != trainer_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_data::EventData;
    use crate::overworld::collision::ELEVATION_TRANSITION;
    use crate::overworld::map_runtime::NoConnectedMaps;
    use crate::overworld::metatile_behavior::MB_IMPASSABLE_EAST;
    use crate::overworld::object_event_harness::{admit, admitted, Neighbours, Terrain};
    use assets::{MapConnection, MapEvents, MapHeader, MapId, MovementType, ObjectEvent};

    fn cell(metatile_id: u16, collision: u8, elevation: u8) -> u16 {
        assets::MetatileCell {
            metatile_id,
            collision,
            elevation,
        }
        .pack()
    }

    fn grid_bytes(width: u16, height: u16, fill: u16) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(usize::from(width) * usize::from(height) * 2);
        for _ in 0..(u32::from(width) * u32::from(height)) {
            bytes.extend_from_slice(&fill.to_le_bytes());
        }
        bytes
    }

    fn set_cell(bytes: &mut [u8], width: u16, x: i32, y: i32, value: u16) {
        let x = usize::try_from(x).unwrap();
        let y = usize::try_from(y).unwrap();
        let idx = (y * usize::from(width) + x) * 2;
        bytes[idx..idx + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn header(connections: &'static [MapConnection]) -> MapHeader {
        MapHeader {
            id: MapId("MAP_TEST"),
            group: 0,
            num: 0,
            name: "Test",
            layout: assets::LayoutId("MAP_TEST"),
            music: assets::MusicId(0),
            region_map_section: assets::RegionMapSectionId("MAPSEC_NONE"),
            requires_flash: false,
            weather: assets::Weather::None,
            map_type: assets::MapType::Route,
            allow_bike: true,
            allow_escape: true,
            allow_run: true,
            show_name: false,
            battle_scene: assets::BattleScene::Normal,
            map_scripts: None,
            connections,
        }
    }

    fn trainer(
        x: i16,
        y: i16,
        elevation: u8,
        facing: MovementType,
        range: &'static str,
    ) -> ObjectEvent {
        ObjectEvent {
            local_id: 1,
            graphics_id: "OBJ_EVENT_GFX_MAN_3",
            x,
            y,
            elevation,
            movement_type: facing,
            movement_range_x: 0,
            movement_range_y: 0,
            trainer_type: TrainerType::Normal,
            trainer_sight_or_berry_tree_id: range,
            script: Some(assets::ScriptRef::new("TestTrainer_Script")),
            flag: "0",
        }
    }

    fn runtime_with_grid<'a>(
        header: &'a MapHeader,
        events: &'a MapEvents,
        width: u16,
        height: u16,
        bytes: Vec<u8>,
        primary_attributes: &'static [u8],
    ) -> MapRuntime<'a> {
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let layout = Box::leak(Box::new(assets::MapLayout {
            id: assets::LayoutId("MAP_TEST"),
            name: "Test",
            width,
            height,
            primary_tileset: "gTileset_General",
            secondary_tileset: "gTileset_General",
        }));
        let grid = layout.grid(bytes).unwrap();
        MapRuntime::new(
            MapId("MAP_TEST"),
            header,
            events,
            grid,
            assets::MetatileAttributeTable::new(primary_attributes),
            assets::MetatileAttributeTable::new(&[]),
        )
    }

    fn runtime_over<'a>(
        header: &'a MapHeader,
        events: &'a MapEvents,
        width: u16,
        height: u16,
        fill: u16,
    ) -> MapRuntime<'a> {
        runtime_with_grid(
            header,
            events,
            width,
            height,
            grid_bytes(width, height, fill),
            &[],
        )
    }

    fn empty_events() -> MapEvents {
        MapEvents {
            id: MapId("MAP_TEST"),
            shared_events_map: None,
            object_events: &[],
            warp_events: &[],
            coord_events: &[],
            bg_events: &[],
        }
    }

    fn player_at(x: i32, y: i32, elevation: u8) -> PlayerState {
        PlayerState::new((x, y), elevation, Direction::South)
    }

    /// `trainer` (local ID 1) seeded alongside `others` into a live
    /// collection, then asked whether it sees `player`.
    fn can_see(
        trainer: &ObjectEvent,
        others: &[ObjectEvent],
        runtime: &MapRuntime<'_>,
        player: &PlayerState,
        event_data: &EventData,
    ) -> bool {
        let templates: &'static [ObjectEvent] = Box::leak(
            std::iter::once(*trainer)
                .chain(others.iter().copied())
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        );
        let mut objects = ObjectEventCollection::from_templates(templates);
        admit(
            &mut objects,
            (i32::from(trainer.x), i32::from(trainer.y)),
            event_data,
        );
        let live = *objects.get(trainer.local_id).unwrap();
        trainer_can_see_player(&live, &objects, runtime, &NoConnectedMaps, player)
    }

    #[test]
    fn a_facing_trainer_within_range_on_open_ground_sees_the_player() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 8, 3);
        let event_data = EventData::new();
        assert!(can_see(&t, &[], &runtime, &player, &event_data));
    }

    #[test]
    fn a_player_one_tile_beyond_range_is_not_seen() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 9, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    #[test]
    fn a_player_off_the_facing_axis_is_not_seen() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(6, 5, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    #[test]
    fn a_player_behind_the_trainer_is_not_seen() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 2, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    #[test]
    fn a_blocked_intermediate_tile_breaks_the_line() {
        let hdr = header(&[]);
        let events = empty_events();
        let mut bytes = grid_bytes(10, 10, cell(0, 0, 3));
        set_cell(&mut bytes, 10, 5, 7, cell(0, 1, 3));
        let runtime = runtime_with_grid(&hdr, &events, 10, 10, bytes, &[]);
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 8, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    #[test]
    fn another_object_event_on_the_line_blocks_it() {
        let hdr = header(&[]);
        let blocker: &'static [ObjectEvent] = Box::leak(Box::new([ObjectEvent {
            local_id: 2,
            graphics_id: "OBJ_EVENT_GFX_MAN_3",
            x: 5,
            y: 7,
            elevation: 3,
            movement_type: MovementType::FaceDown,
            movement_range_x: 0,
            movement_range_y: 0,
            trainer_type: TrainerType::None,
            trainer_sight_or_berry_tree_id: "0",
            script: None,
            flag: "0",
        }]));
        let events = MapEvents {
            id: MapId("MAP_TEST"),
            shared_events_map: None,
            object_events: &[],
            warp_events: &[],
            coord_events: &[],
            bg_events: &[],
        };
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 8, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, blocker, &runtime, &player, &event_data));
    }

    #[test]
    fn a_hidden_object_event_on_the_line_does_not_block_it() {
        let hdr = header(&[]);
        let blocker: &'static [ObjectEvent] = Box::leak(Box::new([ObjectEvent {
            local_id: 2,
            graphics_id: "OBJ_EVENT_GFX_MAN_3",
            x: 5,
            y: 7,
            elevation: 3,
            movement_type: MovementType::FaceDown,
            movement_range_x: 0,
            movement_range_y: 0,
            trainer_type: TrainerType::None,
            trainer_sight_or_berry_tree_id: "0",
            script: None,
            flag: "FLAG_HIDE_LITTLEROOT_TOWN_BIRCH",
        }]));
        let events = MapEvents {
            id: MapId("MAP_TEST"),
            shared_events_map: None,
            object_events: &[],
            warp_events: &[],
            coord_events: &[],
            bg_events: &[],
        };
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 8, 3);
        let mut event_data = EventData::new();
        let hide_flag =
            assets::object_event_flags::resolve("FLAG_HIDE_LITTLEROOT_TOWN_BIRCH").unwrap();
        event_data.flag_set(hide_flag).unwrap();
        assert!(can_see(&t, blocker, &runtime, &player, &event_data));
    }

    /// The scheduler applies a hide flag at admission only, so a flag set afterwards leaves both
    /// the trainer's cone and a blocker on the line in place until a script removes them.
    #[test]
    fn hide_flags_set_after_admission_change_neither_the_cone_nor_the_blocker() {
        const HIDE: &str = "FLAG_HIDE_LITTLEROOT_TOWN_BIRCH";
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let mut t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        t.flag = HIDE;
        let mut blocker = trainer(5, 7, 3, MovementType::FaceDown, "0");
        blocker.local_id = 2;
        blocker.trainer_type = TrainerType::None;
        blocker.flag = HIDE;
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([t, blocker]));
        let mut objects = admitted(templates, (5, 5));
        let mut event_data = EventData::new();
        event_data
            .flag_set(assets::object_event_flags::resolve(HIDE).unwrap())
            .unwrap();
        // The scheduler reads the set flag on a frame whose camera move reconciles the view; the
        // sight query takes no flags of its own, so this pass is the only reader there is.
        admit(&mut objects, (5, 8), &event_data);
        assert!(
            [1, 2]
                .iter()
                .all(|&local_id| objects.get(local_id).unwrap().is_active()),
            "the reconciling frame retired neither flagged entry"
        );
        let live = *objects.get(1).unwrap();
        let player = player_at(5, 8, 3);
        assert!(
            !trainer_can_see_player(&live, &objects, &runtime, &NoConnectedMaps, &player),
            "the admitted blocker still stands on the line"
        );
        // The blocker holds the tile it leaves until its step settles.
        let blocker_state = objects.get_mut(2).unwrap().state_mut();
        blocker_state.walk(Direction::East);
        blocker_state.settle_previous_position();
        let live = *objects.get(1).unwrap();
        assert!(
            trainer_can_see_player(&live, &objects, &runtime, &NoConnectedMaps, &player),
            "the admitted trainer still sees once the line is clear"
        );
    }

    #[test]
    fn a_trainer_the_scheduler_never_admitted_does_not_see_the_player() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([t]));
        let objects = ObjectEventCollection::from_templates(templates);
        let live = *objects.get(1).unwrap();
        assert!(!trainer_can_see_player(
            &live,
            &objects,
            &runtime,
            &NoConnectedMaps,
            &player_at(5, 8, 3)
        ));
    }

    #[test]
    fn an_elevation_mismatched_player_is_not_seen() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        // The grid cell still reads elevation 3; only the player's own
        // object elevation (4) differs, so only the object-vs-object check
        // trips.
        let player = player_at(5, 8, 4);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    #[test]
    fn transition_elevation_is_compatible_with_anything() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, ELEVATION_TRANSITION, MovementType::FaceDown, "3");
        let player = player_at(5, 8, 9);
        let event_data = EventData::new();
        assert!(can_see(&t, &[], &runtime, &player, &event_data));
    }

    #[test]
    fn non_normal_trainer_types_are_never_seen() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let player = player_at(5, 6, 3);
        let event_data = EventData::new();
        for kind in [
            TrainerType::None,
            TrainerType::SeeAllDirections,
            TrainerType::Buried,
        ] {
            let mut t = trainer(5, 5, 3, MovementType::FaceDown, "3");
            t.trainer_type = kind;
            assert!(!can_see(&t, &[], &runtime, &player, &event_data));
        }
    }

    #[test]
    fn a_zero_sight_range_never_triggers() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "0");
        let player = player_at(5, 6, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    /// Adjacent (distance 1) needs no intermediate tiles at all -- the loop
    /// must not off-by-one into checking the player's own tile as if it
    /// were intermediate.
    #[test]
    fn an_adjacent_player_is_seen_with_no_intermediate_tiles() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "5");
        let player = player_at(5, 6, 3);
        let event_data = EventData::new();
        assert!(can_see(&t, &[], &runtime, &player, &event_data));
    }

    /// The final tile takes the whole terrain-then-elevation-then-object
    /// chain, not just its elevation arm: a collision-blocked player tile
    /// must refuse the cone even at distance 1, where there are no
    /// intermediate tiles to catch it first.
    #[test]
    fn a_collision_blocked_final_tile_is_not_seen_at_distance_one() {
        let hdr = header(&[]);
        let events = empty_events();
        let mut bytes = grid_bytes(10, 10, cell(0, 0, 3));
        set_cell(&mut bytes, 10, 5, 6, cell(0, 1, 3));
        let runtime = runtime_with_grid(&hdr, &events, 10, 10, bytes, &[]);
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 6, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    /// The same chain's directional-wall arm, again at distance 1: the
    /// trainer stands on an `MB_IMPASSABLE_SOUTH` tile, so a southward line
    /// cannot leave it even though the player is directly adjacent on open,
    /// same-elevation ground.
    #[test]
    fn a_directionally_impassable_final_tile_is_not_seen_at_distance_one() {
        use crate::overworld::metatile_behavior::MB_IMPASSABLE_SOUTH;
        let hdr = header(&[]);
        let events = empty_events();
        // `metatile_attributes.bin` is one little-endian `u16` per metatile
        // id, its low byte the behavior: id 0 stays MB_NORMAL, id 1 (the
        // trainer's own tile, below) blocks southward movement.
        let attributes: &'static [u8] = Box::leak(Box::new([MB_NORMAL, 0, MB_IMPASSABLE_SOUTH, 0]));
        let mut bytes = grid_bytes(10, 10, cell(0, 0, 3));
        set_cell(&mut bytes, 10, 5, 5, cell(1, 0, 3));
        let runtime = runtime_with_grid(&hdr, &events, 10, 10, bytes, attributes);
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 6, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    /// The final tile's object arm is [`elevations_compatible`], which --
    /// unlike [`elevation_mismatch`] -- has no `ELEVATION_MULTI_LEVEL`
    /// wildcard: a player object at elevation 15 really is at elevation 15,
    /// so it cannot collide with an ordinary trainer at elevation 3.
    #[test]
    fn a_multi_level_player_object_is_not_compatible_with_an_ordinary_trainer() {
        use crate::overworld::collision::ELEVATION_MULTI_LEVEL;
        let hdr = header(&[]);
        let events = empty_events();
        // The grid stays at elevation 3 so only the object-vs-object arm is
        // under test.
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let player = player_at(5, 6, ELEVATION_MULTI_LEVEL);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    /// Upstream's final `GetCollisionAtCoords` returns `COLLISION_OBJECT_EVENT` for any active,
    /// elevation-compatible object on the player's tile (`event_object_movement.c:4724-4739`),
    /// so another elevation-3 object sharing a multi-level tile with an elevation-4 player still
    /// makes an elevation-3 trainer report the approach distance (`trainer_see.c:397-404`).
    #[test]
    fn another_compatible_object_on_the_players_final_tile_supplies_the_collision() {
        use crate::overworld::collision::ELEVATION_MULTI_LEVEL;
        let hdr = header(&[]);
        let events = empty_events();
        let mut bytes = grid_bytes(10, 10, cell(0, 0, 3));
        set_cell(&mut bytes, 10, 5, 6, cell(0, 0, ELEVATION_MULTI_LEVEL));
        let runtime = runtime_with_grid(&hdr, &events, 10, 10, bytes, &[]);
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let mut other = trainer(5, 6, 3, MovementType::FaceDown, "0");
        other.local_id = 2;
        other.trainer_type = TrainerType::None;
        let player = player_at(5, 6, 4);
        let event_data = EventData::new();
        assert!(can_see(&t, &[other], &runtime, &player, &event_data));
    }

    /// An object that shares the final tile only through its previous coordinates still holds
    /// it (`event_object_movement.c:4734`), and an object whose elevation is incompatible
    /// with the trainer's never does (`:4736`).
    #[test]
    fn a_departing_object_holds_the_final_tile_and_an_incompatible_one_does_not() {
        use crate::overworld::collision::ELEVATION_MULTI_LEVEL;
        let hdr = header(&[]);
        let events = empty_events();
        let mut bytes = grid_bytes(10, 10, cell(0, 0, 3));
        set_cell(&mut bytes, 10, 5, 6, cell(0, 0, ELEVATION_MULTI_LEVEL));
        let runtime = runtime_with_grid(&hdr, &events, 10, 10, bytes, &[]);
        let player = player_at(5, 6, 4);
        let sees =
            |other_elevation: u8,
             edit: &dyn Fn(&mut crate::overworld::object_event::ObjectEventState)| {
                let templates: &'static [ObjectEvent] = Box::leak(
                    vec![
                        trainer(5, 5, 3, MovementType::FaceDown, "3"),
                        ObjectEvent {
                            local_id: 2,
                            trainer_type: TrainerType::None,
                            trainer_sight_or_berry_tree_id: "0",
                            ..trainer(5, 6, other_elevation, MovementType::FaceDown, "0")
                        },
                    ]
                    .into_boxed_slice(),
                );
                let mut objects = admitted(templates, (5, 5));
                edit(objects.get_mut(2).unwrap().state_mut());
                let live = *objects.get(1).unwrap();
                trainer_can_see_player(&live, &objects, &runtime, &NoConnectedMaps, &player)
            };

        // Mid-step east out of (5, 6): its current tile is (6, 6), its previous tile the final one.
        assert!(sees(3, &|s| s.begin_normal_walk(Direction::East)));
        // Once the step settles it no longer holds the tile, so the elevation-4 player alone
        // is incompatible with the elevation-3 trainer.
        assert!(!sees(3, &|s| {
            s.begin_normal_walk(Direction::East);
            while !s.advance_step() {}
        }));
        // An elevation-5 object on the tile is incompatible with the elevation-3 trainer.
        assert!(!sees(5, &|_| {}));
    }

    #[test]
    fn every_facing_direction_reaches_its_own_axis() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 20, 20, cell(0, 0, 3));
        let cases = [
            (MovementType::FaceDown, (10, 13)),
            (MovementType::FaceUp, (10, 7)),
            (MovementType::FaceLeft, (7, 10)),
            (MovementType::FaceRight, (13, 10)),
        ];
        let event_data = EventData::new();
        for (facing, player_pos) in cases {
            let t = trainer(10, 10, 3, facing, "5");
            let player = player_at(player_pos.0, player_pos.1, 3);
            assert!(
                can_see(&t, &[], &runtime, &player, &event_data),
                "{facing:?} must reach {player_pos:?}"
            );
        }
    }

    /// A trainer the scheduler never admitted (here, hidden by its set flag at admission) has no
    /// cone at all, matching upstream's scan of active slots only (`trainer_see.c:202-203`).
    #[test]
    fn a_hidden_trainer_does_not_see_the_player() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let mut t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        t.flag = "FLAG_HIDE_LITTLEROOT_TOWN_BIRCH";
        let player = player_at(5, 8, 3);
        let mut event_data = EventData::new();
        let hide_flag = assets::object_event_flags::resolve(t.flag).unwrap();
        event_data.flag_set(hide_flag).unwrap();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    /// A non-numeric sight-range string (the berry-tree half of the
    /// overloaded field reaching this function by mistake) fails closed
    /// rather than panicking.
    #[test]
    fn a_non_numeric_sight_range_never_triggers() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 10, 10, cell(0, 0, 3));
        let t = trainer(
            5,
            5,
            3,
            MovementType::FaceDown,
            "BERRY_TREE_ROUTE_103_CHERI_1",
        );
        let player = player_at(5, 6, 3);
        let event_data = EventData::new();
        assert!(!can_see(&t, &[], &runtime, &player, &event_data));
    }

    /// Builds a live collection of `templates`, applies `edit` to the entry
    /// with local ID `local_id`, and asks whether local ID 1 sees `player`.
    fn live_sees(
        templates: Vec<ObjectEvent>,
        edit: impl FnOnce(&mut crate::overworld::object_event::ObjectEventState),
        local_id: u8,
        player: &PlayerState,
    ) -> bool {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 20, 20, cell(0, 0, 3));
        let templates: &'static [ObjectEvent] = Box::leak(templates.into_boxed_slice());
        let mut objects = admitted(templates, (5, 5));
        edit(objects.get_mut(local_id).unwrap().state_mut());
        let live = *objects.get(1).unwrap();
        trainer_can_see_player(&live, &objects, &runtime, &NoConnectedMaps, player)
    }

    #[test]
    fn a_trainer_that_walked_off_its_template_tile_sees_from_its_live_tile() {
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        // Template cone covers (5, 6..=8); the live trainer stands at (8, 5).
        let walked = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.walk(Direction::East);
            s.walk(Direction::East);
            s.walk(Direction::East);
            s.face(Direction::South);
        };
        assert!(!live_sees(vec![t], walked, 1, &player_at(5, 8, 3)));
        assert!(live_sees(vec![t], walked, 1, &player_at(8, 8, 3)));
    }

    #[test]
    fn a_trainer_that_turned_sees_along_its_live_facing() {
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let turn = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.face(Direction::East);
        };
        assert!(!live_sees(vec![t], turn, 1, &player_at(5, 8, 3)));
        assert!(live_sees(vec![t], turn, 1, &player_at(8, 5, 3)));
    }

    #[test]
    fn a_blocker_that_walked_onto_or_off_the_line_changes_the_sight() {
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let mut blocker = trainer(9, 9, 3, MovementType::FaceDown, "0");
        blocker.local_id = 2;
        blocker.trainer_type = TrainerType::None;
        let player = player_at(5, 8, 3);
        // Template blocker at (9, 9) is off the line; walking it to (5, 7) blocks.
        let onto = |s: &mut crate::overworld::object_event::ObjectEventState| {
            for _ in 0..4 {
                s.walk(Direction::West);
            }
            for _ in 0..2 {
                s.walk(Direction::North);
            }
        };
        assert!(live_sees(vec![t, blocker], |_| {}, 2, &player));
        assert!(!live_sees(vec![t, blocker], onto, 2, &player));
        // A template blocker on (5, 7) stops blocking once it walks away.
        blocker.x = 5;
        blocker.y = 7;
        assert!(!live_sees(vec![t, blocker], |_| {}, 2, &player));
        let off = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.walk(Direction::East);
            s.settle_previous_position();
        };
        assert!(live_sees(vec![t, blocker], off, 2, &player));
    }

    #[test]
    fn a_trainer_never_blocks_its_own_sight_line_with_its_previous_tile() {
        // `DoesObjectCollideWithObjectAt` skips `curObject == objectEvent`
        // (`event_object_movement.c:4733`).
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let walked_then_turned = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.walk(Direction::East);
            s.face(Direction::West);
        };
        assert!(live_sees(
            vec![t],
            walked_then_turned,
            1,
            &player_at(4, 5, 3)
        ));
    }

    #[test]
    fn another_object_on_the_trainers_previous_tile_still_blocks_its_sight_line() {
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let mut other = trainer(5, 5, 3, MovementType::FaceDown, "0");
        other.local_id = 2;
        other.trainer_type = TrainerType::None;
        let walked_then_turned = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.walk(Direction::East);
            s.face(Direction::West);
        };
        assert!(!live_sees(
            vec![t, other],
            walked_then_turned,
            1,
            &player_at(4, 5, 3)
        ));
    }

    #[test]
    fn a_blocker_still_leaving_the_line_keeps_blocking_until_its_step_settles() {
        let t = trainer(5, 5, 3, MovementType::FaceDown, "3");
        let mut blocker = trainer(5, 7, 3, MovementType::FaceDown, "0");
        blocker.local_id = 2;
        blocker.trainer_type = TrainerType::None;
        let player = player_at(5, 8, 3);
        let mid_step = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.begin_normal_walk(Direction::East);
        };
        let settled = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.begin_normal_walk(Direction::East);
            while !s.advance_step() {}
        };

        assert!(
            !live_sees(vec![t, blocker], mid_step, 2, &player),
            "the walker still holds (5, 7), as `GetCollisionFlagsAtCoords` sees it"
        );
        assert!(live_sees(vec![t, blocker], settled, 2, &player));
    }

    #[test]
    fn the_player_holds_its_departing_tile_until_its_crossing_settles() {
        let hdr = header(&[]);
        let events = empty_events();
        let runtime = runtime_over(&hdr, &events, 20, 20, cell(0, 0, 3));
        let event_data = EventData::new();
        let mut player = player_at(5, 7, 3);
        let _ = player.step(
            Some(Direction::South),
            &runtime,
            &crate::overworld::NoConnectedMaps,
            &event_data,
        );
        assert_eq!(
            (player.position(), player.previous_position()),
            ((5, 8), (5, 7))
        );

        // A trainer that was facing away turns to the player's column
        // while the crossing is still in flight.
        let t = trainer(5, 5, 3, MovementType::FaceLeft, "3");
        let turn_south = |s: &mut crate::overworld::object_event::ObjectEventState| {
            s.face(Direction::South);
        };
        assert!(!live_sees(vec![t], turn_south, 1, &player));

        while player.in_transit() {
            player.tick();
        }
        assert_eq!(player.previous_position(), (5, 8));
        assert!(live_sees(vec![t], turn_south, 1, &player));
    }

    const WEST: MapId = MapId("MAP_WEST");

    /// An east-facing range-3 trainer standing at `west_x` on the west map's row 5, admitted there
    /// and carried east across the connection into the entered map's backup band.
    fn carried_west_trainer(west_x: i16) -> (ObjectEventCollection, LiveObjectEvent) {
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([trainer(
            west_x,
            5,
            3,
            MovementType::FaceRight,
            "3",
        )]));
        let mut departed = ObjectEventCollection::from_templates(templates);
        admit(&mut departed, (i32::from(west_x), 5), &EventData::new());
        let objects = departed.carry_across_connection(WEST, MapId("MAP_TEST"), &[], (-20, 0));
        let live = *objects.find(Some(WEST), 1).expect("carried trainer");
        assert!(live.is_active());
        assert_eq!(live.state().position(), (i32::from(west_x) - 20, 5));
        (objects, live)
    }

    /// A 20x20 map with a west connection to `neighbour`.
    fn entered_with_west_neighbour(neighbour: Terrain) -> (Terrain, Neighbours) {
        let entered = Terrain::flat_sized(20, 20).with_connections(vec![MapConnection {
            direction: assets::Direction::West,
            offset: 0,
            target: WEST,
        }]);
        (entered, Neighbours::new(vec![(WEST, neighbour)]))
    }

    #[test]
    fn a_trainer_carried_into_the_west_band_sees_across_the_connection() {
        let (objects, live) = carried_west_trainer(18);
        let (entered, maps) = entered_with_west_neighbour(Terrain::flat_sized(20, 20));
        let runtime = entered.runtime();
        assert!(runtime
            .metatile_cell_in_band(-1, 5, &maps)
            .is_some_and(|c| c.collision == 0 && c.elevation == 3));
        let player = player_at(0, 5, 3);
        assert!(trainer_can_see_player(
            &live, &objects, &runtime, &maps, &player
        ));
        assert!(
            !trainer_can_see_player(&live, &objects, &runtime, &NoConnectedMaps, &player),
            "without the connected maps the band tile reads nothing and blocks"
        );
    }

    /// Whether the trainer carried from the west map's `(18, 5)` sees a player at `(0, 5)`, with
    /// `neighbour` as the west map.
    fn carried_trainer_sees_across(neighbour: Terrain) -> bool {
        let (objects, live) = carried_west_trainer(18);
        let (entered, maps) = entered_with_west_neighbour(neighbour);
        trainer_can_see_player(
            &live,
            &objects,
            &entered.runtime(),
            &maps,
            &player_at(0, 5, 3),
        )
    }

    #[test]
    fn a_blocked_band_cell_breaks_the_line_of_a_carried_trainer() {
        let mut walled = Terrain::flat_sized(20, 20);
        walled.set_wall((19, 5));
        assert!(carried_trainer_sees_across(Terrain::flat_sized(20, 20)));
        assert!(!carried_trainer_sees_across(walled));
    }

    #[test]
    fn an_elevation_mismatched_band_cell_breaks_the_line_of_a_carried_trainer() {
        let mut raised = Terrain::flat_sized(20, 20);
        raised.set_elevation((19, 5), 4);
        assert!(carried_trainer_sees_across(Terrain::flat_sized(20, 20)));
        assert!(!carried_trainer_sees_across(raised));
    }

    #[test]
    fn a_band_tile_no_connection_covers_blocks_a_carried_trainer() {
        let (objects, live) = carried_west_trainer(18);
        let entered = Terrain::flat_sized(20, 20);
        let runtime = entered.runtime();
        assert!(!trainer_can_see_player(
            &live,
            &objects,
            &runtime,
            &NoConnectedMaps,
            &player_at(0, 5, 3)
        ));
    }

    #[test]
    fn an_adjacent_band_trainer_keeps_its_standing_tile_directional_wall() {
        let player = player_at(0, 5, 3);
        let (objects, live) = carried_west_trainer(19);
        let (entered, maps) = entered_with_west_neighbour(Terrain::flat_sized(20, 20));
        assert!(trainer_can_see_player(
            &live,
            &objects,
            &entered.runtime(),
            &maps,
            &player
        ));

        let mut walled = Terrain::flat_sized(20, 20);
        walled.set_behavior((19, 5), MB_IMPASSABLE_EAST);
        let (entered, maps) = entered_with_west_neighbour(walled);
        assert!(!trainer_can_see_player(
            &live,
            &objects,
            &entered.runtime(),
            &maps,
            &player
        ));
    }
}
