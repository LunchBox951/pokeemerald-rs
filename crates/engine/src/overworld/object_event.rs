//! Object-event visibility, spatial queries, initial facing, and live state.
//!
//! The visibility/spatial queries read the admitted entries of the runtime's bound live collection
//! ([`MapRuntime::with_object_events`]) by live position and elevation, and
//! authored templates when none is bound.
//! [`ObjectEventState`] is the movable position/elevation/facing/movement representation a caller
//! holds, either as a standalone script-local copy or, via [`ObjectEventCollection`], as one entry
//! in a map-scoped collection keyed by `local_id`. Overworld rendering, collision,
//! interaction, and trainer sight read the collection's live state; an unbound runtime still
//! consults the static templates this module also exposes.

use assets::{MovementType, ObjectEvent};

use super::collision::{ELEVATION_MULTI_LEVEL, ELEVATION_TRANSITION};
use super::direction::Direction;
use super::map_runtime::MapRuntime;
use super::player::{PlayerState, TilePos};
use crate::event_data::EventData;

#[path = "live_object_events.rs"]
mod live_object_events;
pub use live_object_events::{
    collision_in_direction, FrameContext, LiveObjectEvent, MovementRange, NpcCollision,
    ObjectEventCollection, Occupant, SavedLiveObject,
};

#[path = "object_event_motion.rs"]
mod motion;
use motion::{alternate_go_command, face_go_command};
pub use motion::{StepAction, StepKind, NORMAL_STEP_FRAMES};

/// Returns whether an object's hide flag permits it to spawn.
///
/// Unknown flag names and invalid resolved ids fail open because bundled object-event flags are
/// validated separately.
#[must_use]
pub fn object_event_is_visible(event: &ObjectEvent, event_data: &EventData) -> bool {
    let Some(hide_flag) = assets::object_event_flags::resolve(event.flag) else {
        return true;
    };
    !event_data.flag_get(hide_flag).unwrap_or(false)
}

/// Iterates visible object events in declaration order.
pub fn visible_object_events<'a>(
    object_events: &'a [ObjectEvent],
    event_data: &'a EventData,
) -> impl Iterator<Item = &'a ObjectEvent> {
    object_events
        .iter()
        .filter(move |event| object_event_is_visible(event, event_data))
}

const SPAWN_MIN_X_OFFSET: i64 = -9;
const SPAWN_MAX_X_OFFSET: i64 = 10;
const SPAWN_MIN_Y_OFFSET: i64 = -7;
const SPAWN_MAX_Y_OFFSET: i64 = 9;

/// Returns whether an object lies in upstream `TrySpawnObjectEvents`'s asymmetric
/// spawn window; admitted 32-pixel sprites reach the 256-pixel OAM wrap with no headroom.
///
/// Mirrors the window compare in `TrySpawnObjectEvents` (`event_object_movement.c:1645-1675`).
/// The offsets are taken in `i64`, so every `i32` player position is a total query: positions far
/// outside the window are simply out of view rather than an overflow.
#[must_use]
pub fn object_event_is_in_view(event: &ObjectEvent, player_position: (i32, i32)) -> bool {
    tile_is_in_view((i32::from(event.x), i32::from(event.y)), player_position)
}

/// [`object_event_is_in_view`] for an object's current tile rather than its authored one.
/// Offsets are taken in `i64`, so every `i32` tile and player position is a total query.
#[must_use]
pub fn tile_is_in_view(tile: (i32, i32), player_position: (i32, i32)) -> bool {
    let x_offset = i64::from(tile.0) - i64::from(player_position.0);
    let y_offset = i64::from(tile.1) - i64::from(player_position.1);
    (SPAWN_MIN_X_OFFSET..=SPAWN_MAX_X_OFFSET).contains(&x_offset)
        && (SPAWN_MIN_Y_OFFSET..=SPAWN_MAX_Y_OFFSET).contains(&y_offset)
}

/// Returns the first visible object at a tile and elevation: the lowest live object slot of a
/// bound collection (`field_control_avatar.c:291`), the first declared of an unbound scan.
///
/// With a bound live collection every result is already an admitted object, so `event_data` is
/// not consulted: the scheduler applied the hide flag at admission, and a flag set later leaves
/// the object where it is. An unbound runtime scans authored templates and filters them by
/// their current hide flag.
#[must_use]
pub fn visible_object_event_at<'a>(
    runtime: &MapRuntime<'a>,
    x: i32,
    y: i32,
    elevation: u8,
    event_data: &EventData,
) -> Option<&'a ObjectEvent> {
    let admitted = runtime.has_live_object_events();
    runtime
        .object_events_at(x, y, elevation)
        .find(|event| admitted || object_event_is_visible(event, event_data))
}

/// Returns the first object that blocks a step onto a tile and elevation, in declaration
/// order: one standing on the tile, or one still leaving it (`DoesObjectCollideWithObjectAt`,
/// `event_object_movement.c:4724-4741`).
///
/// [`visible_object_event_at`] identifies the object *on* a tile instead, for interaction.
/// The hide flag is read as there: only for an unbound runtime, since a bound collection's
/// scheduler applied it at admission.
#[must_use]
pub fn blocking_object_event_at<'a>(
    runtime: &MapRuntime<'a>,
    x: i32,
    y: i32,
    elevation: u8,
    event_data: &EventData,
) -> Option<&'a ObjectEvent> {
    let admitted = runtime.has_live_object_events();
    runtime
        .collision_objects_at(x, y, elevation)
        .find(|event| admitted || object_event_is_visible(event, event_data))
}

/// The tile an interaction targets, with the elevation every lookup at it uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrontTile {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) elevation: u8,
}

/// Returns the tile one step in front of the player and the elevation to query it at.
///
/// The player's own grid cell decides whether elevation is a wildcard. An off-grid player cell is
/// also a wildcard, matching `GetInFrontOfPlayerPosition` (`field_control_avatar.c:200-210`).
/// Otherwise the query uses the retained previous elevation, as `PlayerGetElevation` returns
/// `previousElevation` (`field_player_avatar.c:1192-1195`), not the collision elevation.
///
/// The front tile is the player tile plus the facing delta, as `GetInFrontOfPlayerPosition` computes it through
/// `GetXYCoordsOneStepInFrontOfPlayer` (`field_player_avatar.c:1134`);
/// a front tile outside `i32` cannot hold anything, so it yields `None` instead of overflowing.
pub(super) fn front_tile(player: &PlayerState, runtime: &MapRuntime<'_>) -> Option<FrontTile> {
    let (px, py) = player.position();
    let (dx, dy) = player.facing().delta();
    let (x, y) = (px.checked_add(dx)?, py.checked_add(dy)?);

    let elevation = match runtime.metatile_cell(px, py) {
        Some(cell) if cell.elevation != ELEVATION_TRANSITION => player.previous_elevation(),
        _ => ELEVATION_TRANSITION,
    };

    Some(FrontTile { x, y, elevation })
}

/// Returns the visible object one tile in front of the player.
///
/// `runtime` must be bound to the map containing `player`. The tile and elevation are
/// [`front_tile`]'s.
#[must_use]
pub fn facing_object_event<'a>(
    player: &PlayerState,
    runtime: &MapRuntime<'a>,
    event_data: &EventData,
) -> Option<&'a ObjectEvent> {
    let front = front_tile(player, runtime)?;
    visible_object_event_at(runtime, front.x, front.y, front.elevation, event_data)
}

/// Returns the initial facing direction for a movement type.
#[must_use]
pub const fn initial_facing_direction(movement_type: MovementType) -> Direction {
    use Direction::{East, North, South, West};
    match movement_type {
        MovementType::None
        | MovementType::LookAround
        | MovementType::WanderAround
        | MovementType::WanderDownAndUp
        | MovementType::FaceDown
        | MovementType::Player
        | MovementType::BerryTreeGrowth
        | MovementType::FaceDownAndUp
        | MovementType::FaceDownAndLeft
        | MovementType::FaceDownAndRight
        | MovementType::FaceDownUpAndLeft
        | MovementType::FaceDownUpAndRight
        | MovementType::FaceDownLeftAndRight
        | MovementType::RotateCounterclockwise
        | MovementType::RotateClockwise
        | MovementType::WalkDownAndUp
        | MovementType::WalkSequenceDownUpRightLeft
        | MovementType::WalkSequenceDownUpLeftRight
        | MovementType::CopyPlayerOpposite
        | MovementType::TreeDisguise
        | MovementType::MountainDisguise
        | MovementType::CopyPlayerOppositeInGrass
        | MovementType::Buried
        | MovementType::WalkInPlaceDown
        | MovementType::JogInPlaceDown
        | MovementType::RunInPlaceDown
        | MovementType::Invisible
        | MovementType::WalkSlowlyInPlaceDown
        | MovementType::WalkSequenceDownRightLeftUp
        | MovementType::WalkSequenceDownLeftRightUp
        | MovementType::WalkSequenceDownRightUpLeft
        | MovementType::WalkSequenceDownLeftUpRight => South,

        MovementType::WanderUpAndDown
        | MovementType::FaceUp
        | MovementType::FaceUpAndLeft
        | MovementType::FaceUpAndRight
        | MovementType::FaceUpLeftAndRight
        | MovementType::WalkUpAndDown
        | MovementType::WalkSequenceUpRightLeftDown
        | MovementType::WalkSequenceUpLeftRightDown
        | MovementType::WalkSequenceUpDownRightLeft
        | MovementType::WalkSequenceUpDownLeftRight
        | MovementType::CopyPlayer
        | MovementType::CopyPlayerInGrass
        | MovementType::WalkInPlaceUp
        | MovementType::JogInPlaceUp
        | MovementType::RunInPlaceUp
        | MovementType::WalkSlowlyInPlaceUp
        | MovementType::WalkSequenceUpLeftDownRight
        | MovementType::WalkSequenceUpRightDownLeft => North,

        MovementType::WanderLeftAndRight
        | MovementType::FaceLeft
        | MovementType::FaceLeftAndRight
        | MovementType::WalkLeftAndRight
        | MovementType::WalkSequenceLeftDownUpRight
        | MovementType::WalkSequenceLeftRightDownUp
        | MovementType::WalkSequenceLeftUpDownRight
        | MovementType::WalkSequenceLeftRightUpDown
        | MovementType::CopyPlayerCounterclockwise
        | MovementType::CopyPlayerCounterclockwiseInGrass
        | MovementType::WalkInPlaceLeft
        | MovementType::JogInPlaceLeft
        | MovementType::RunInPlaceLeft
        | MovementType::WalkSlowlyInPlaceLeft
        | MovementType::WalkSequenceLeftDownRightUp
        | MovementType::WalkSequenceLeftUpRightDown => West,

        MovementType::WanderRightAndLeft
        | MovementType::FaceRight
        | MovementType::WalkRightAndLeft
        | MovementType::WalkSequenceRightLeftDownUp
        | MovementType::WalkSequenceRightDownUpLeft
        | MovementType::WalkSequenceRightLeftUpDown
        | MovementType::WalkSequenceRightUpDownLeft
        | MovementType::CopyPlayerClockwise
        | MovementType::CopyPlayerClockwiseInGrass
        | MovementType::WalkInPlaceRight
        | MovementType::JogInPlaceRight
        | MovementType::RunInPlaceRight
        | MovementType::WalkSlowlyInPlaceRight
        | MovementType::WalkSequenceRightUpLeftDown
        | MovementType::WalkSequenceRightDownLeftUp => East,
    }
}

/// Returns the stationary movement type for a trainer's facing direction.
#[must_use]
pub const fn trainer_facing_movement_type(facing: Direction) -> MovementType {
    match facing {
        Direction::South => MovementType::FaceDown,
        Direction::North => MovementType::FaceUp,
        Direction::West => MovementType::FaceLeft,
        Direction::East => MovementType::FaceRight,
    }
}

/// What a save records of an active object's [`ObjectEventState`] (`SaveObjectEvents`,
/// `load_save.c:180-186`): everything the field scheduler and a script can have changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedLiveState {
    /// The current tile.
    pub position: TilePos,
    /// The tile occupied before the latest walk.
    pub previous_position: TilePos,
    /// `currentElevation`.
    pub elevation: u8,
    /// `previousElevation`.
    pub previous_elevation: u8,
    /// `facingDirection`.
    pub facing: Direction,
    /// The current movement type.
    pub movement_type: MovementType,
    /// `initialCoords`, the template tile the object was spawned for.
    pub initial: TilePos,
    /// `directionSequenceIndex` (`include/global.fieldmap.h:251`).
    pub direction_sequence_index: u8,
    /// `range.rangeX` and `range.rangeY` (`include/global.fieldmap.h:239-243`): the range the
    /// object was admitted with, which a continue puts back unchanged. `None` for a save that
    /// predates recording it; the restore then works the range out from the template it holds,
    /// as admission does ([`LiveObjectEvent::admission_range`]).
    pub range: Option<(u8, u8)>,
}

/// Mutable position, previous-position, elevation, facing, and movement state copied from an
/// object-event template.
///
/// Template overrides remain inside this value. A map runtime observes them only through an
/// [`ObjectEventCollection`] bound to it, which then answers collision and interaction queries
/// from each object's live position and elevation and feeds overworld rendering; an unbound
/// runtime still reads the authored template coordinates. Trainer sight reads a collection
/// handed to it directly. Walking commits the destination immediately, while the owning script
/// or collection entry tracks animation time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectEventState {
    position: TilePos,
    previous_position: TilePos,
    /// `currentElevation`: the elevation collision and lookups compare against.
    elevation: u8,
    /// `previousElevation`: the elevation of the last ordinary cell, which draws the sprite.
    previous_elevation: u8,
    template_elevation: u8,
    facing: Direction,
    movement_type: MovementType,
    template_position: TilePos,
    template_movement_type: MovementType,
    step: Option<StepAction>,
    /// The command its `Go*` walk animation rests on, `0` to `3`: a spawn starts on `0`.
    go_command: u8,
}

impl ObjectEventState {
    /// Creates script-local state from a template's position, elevation, movement, and facing.
    #[must_use]
    pub fn from_template(event: &ObjectEvent) -> Self {
        let position = (i32::from(event.x), i32::from(event.y));
        Self {
            position,
            previous_position: position,
            elevation: event.elevation,
            previous_elevation: event.elevation,
            template_elevation: event.elevation,
            facing: initial_facing_direction(event.movement_type),
            movement_type: event.movement_type,
            template_position: position,
            template_movement_type: event.movement_type,
            step: None,
            go_command: 0,
        }
    }

    /// Returns the current tile.
    #[must_use]
    pub const fn position(&self) -> TilePos {
        self.position
    }

    /// Returns the tile occupied before the latest walk.
    #[must_use]
    pub const fn previous_position(&self) -> TilePos {
        self.previous_position
    }

    /// Returns the current elevation (`currentElevation`): the template's until
    /// [`Self::update_elevation`] settles it on a cell.
    #[must_use]
    pub const fn elevation(&self) -> u8 {
        self.elevation
    }

    /// Returns the retained elevation (`previousElevation`) that sets the sprite's OAM priority
    /// (`sElevationToPriority[objEvent->previousElevation]`, `event_object_movement.c:7744-7745`).
    #[must_use]
    pub const fn previous_elevation(&self) -> u8 {
        self.previous_elevation
    }

    /// `ObjectEventUpdateElevation` (`event_object_movement.c:7759-7771`), given the map elevation
    /// at the current and the previous tile. Nothing changes while either is multi-level; else the
    /// current elevation takes the current cell's, and the retained one does too unless that cell
    /// is a transition, which keeps the last ordinary cell's.
    pub const fn update_elevation(&mut self, current_cell: u8, previous_cell: u8) {
        if current_cell == ELEVATION_MULTI_LEVEL || previous_cell == ELEVATION_MULTI_LEVEL {
            return;
        }
        self.elevation = current_cell;
        if current_cell != ELEVATION_TRANSITION {
            self.previous_elevation = current_cell;
        }
    }

    /// Returns the current facing direction.
    #[must_use]
    pub const fn facing(&self) -> Direction {
        self.facing
    }

    /// Returns the current movement type.
    #[must_use]
    pub const fn movement_type(&self) -> MovementType {
        self.movement_type
    }

    /// Returns this value's template-position snapshot.
    #[must_use]
    pub const fn template_position(&self) -> TilePos {
        self.template_position
    }

    /// Returns this value's template-movement snapshot.
    #[must_use]
    pub const fn template_movement_type(&self) -> MovementType {
        self.template_movement_type
    }

    /// Returns the direction opposite the current facing direction.
    #[must_use]
    pub const fn opposite_facing(&self) -> Direction {
        self.facing.opposite()
    }

    /// Changes facing without moving.
    pub const fn face(&mut self, direction: Direction) {
        self.facing = direction;
    }

    /// Commits a one-tile walk immediately without collision checks or elevation changes. The
    /// tile it leaves stays held for collision until [`Self::settle_previous_position`].
    pub const fn walk(&mut self, direction: Direction) {
        self.facing = direction;
        self.previous_position = self.position;
        let (dx, dy) = direction.delta();
        self.position = (self.position.0 + dx, self.position.1 + dy);
    }

    /// Settles the previous tile onto the current one without changing facing, as the
    /// fixed-facing face action does when it re-faces the current direction
    /// (`FaceDirection`, `event_object_movement.c:5048-5056`).
    pub const fn face_in_place(&mut self) {
        self.settle_previous_position();
        self.go_command = face_go_command(self.go_command);
    }

    /// A script's `faceplayer`: changes facing and runs the face action's animation start
    /// (`ObjectEventFaceOppositeDirection` holds a face movement action, whose `FaceDirection`
    /// calls `SetStepAnim`, `event_object_movement.c:4975-4978,5048-5055,4601-4618`), so the
    /// foot that follows is kept. Upstream runs the action once the object's current movement
    /// is done and settles the previous tile; this turn is instantaneous and leaves the tile
    /// held, so a step in progress is not cut short.
    pub const fn face_with_animation(&mut self, direction: Direction) {
        self.facing = direction;
        self.go_command = face_go_command(self.go_command);
    }

    /// The command the `Go*` walk animation rests on between steps: `0` for a fresh
    /// object, `1` or `3` once a face action or a finished step left the neutral pose, `0` or
    /// `2` while a step that began there runs. During a step, read [`StepAction::go_command`].
    #[must_use]
    pub const fn go_command(&self) -> u8 {
        self.go_command
    }

    /// `ShiftStillObjectEventCoords` (`event_object_movement.c:2162-2164`): the tile the object
    /// left stops being occupied, so a walk's finish-step elevation update reads the
    /// destination for both of its cells.
    pub const fn settle_previous_position(&mut self) {
        self.previous_position = self.position;
    }

    /// Starts a normal-speed walk: commits the destination as [`Self::walk`] does and runs the
    /// action's first frame. [`Self::advance_step`] runs the rest.
    pub const fn begin_normal_walk(&mut self, direction: Direction) {
        self.walk(direction);
        self.begin_step(StepKind::Walk, direction);
    }

    /// Starts a normal-speed walk in place, facing `direction` and staying on the tile.
    pub const fn begin_normal_walk_in_place(&mut self, direction: Direction) {
        self.face(direction);
        self.begin_step(StepKind::WalkInPlace, direction);
    }

    /// Starts a fast walk in place, facing `direction` and staying on the tile
    /// (`MovementAction_WalkInPlaceFast*_Step0`, `event_object_movement.c:5780-5802`).
    pub const fn begin_fast_walk_in_place(&mut self, direction: Direction) {
        self.face(direction);
        self.begin_step(StepKind::WalkInPlaceFast, direction);
    }

    /// Runs the animation start every walking action shares: the alternation picks the
    /// command the step starts on (`InitMovementNormal`, `event_object_movement.c:5101-5107`).
    const fn begin_step(&mut self, kind: StepKind, direction: Direction) {
        self.go_command = alternate_go_command(self.go_command);
        self.step = Some(StepAction::begin(kind, direction, self.go_command));
    }

    /// Drops the running normal-speed action without moving, as `ClearObjectEventMovement`
    /// clears the object's movement action (`event_object_movement.c:4486-4493`).
    pub const fn clear_step(&mut self) {
        if let Some(step) = self.step {
            self.go_command = step.go_command();
        }
        self.step = None;
    }

    /// Gives the object a new sprite, as `SpawnObjectEventOnReturnToField` does
    /// (`event_object_movement.c:1728-1797`): the held action is dropped as [`Self::clear_step`]
    /// drops it, and `CreateSprite` hands back a zeroed sprite whose face animation starts at
    /// command 0 (`sprite.c:159-169,502-508,909-916`), so the next walk starts on the first foot
    /// as a fresh object's does.
    pub const fn recreate_sprite(&mut self) {
        self.step = None;
        self.go_command = 0;
    }

    /// Returns the running action, if any.
    #[must_use]
    pub const fn step(&self) -> Option<StepAction> {
        self.step
    }

    /// Runs one more frame of the running action; `true` once none is left to run. Only a walk's
    /// completing frame settles the previous tile (`UpdateMovementNormal`,
    /// `event_object_movement.c:5116-5120`); a walk in place of either speed only counts down
    /// (`MovementAction_WalkInPlace_Step1`, `:5704-5713`), so the tile an interrupted walk left
    /// stays held through it.
    pub const fn advance_step(&mut self) -> bool {
        let Some(step) = &mut self.step else {
            return true;
        };
        if !step.advance() {
            return false;
        }
        let settles = matches!(step.kind(), StepKind::Walk);
        self.go_command = step.go_command();
        self.step = None;
        if settles {
            self.settle_previous_position();
        }
        true
    }

    /// Restores the position, movement type, and initial facing a respawn gives an object from
    /// this value's template snapshots, so a coordinate or movement override survives
    /// (`InitObjectEventStateFromTemplate` reads the saved template,
    /// `event_object_movement.c:1287-1330`). Both elevations return to the authored one, as
    /// `:1313-1314` sets them; the snapshots themselves are kept.
    pub const fn reinit_from_template_snapshots(&mut self) {
        self.position = self.template_position;
        self.previous_position = self.template_position;
        self.elevation = self.template_elevation;
        self.previous_elevation = self.template_elevation;
        self.movement_type = self.template_movement_type;
        self.facing = initial_facing_direction(self.template_movement_type);
        self.step = None;
        self.go_command = 0;
    }

    /// Puts back the live state a save recorded for an active object: both tiles, both
    /// elevations, facing, and the current movement type, as `LoadObjectEvents` copies them
    /// into `gObjectEvents` (`load_save.c:188-194`). Nothing the object was mid-way through
    /// survives, since `ReturnToField` recreates its sprite and clears its movement
    /// (`event_object_movement.c:1769-1809`, `:4895-4901`); the template snapshots, which a
    /// respawn reads, are kept.
    pub const fn restore_live(&mut self, saved: &SavedLiveState) {
        self.position = saved.position;
        self.previous_position = saved.previous_position;
        self.elevation = saved.elevation;
        self.previous_elevation = saved.previous_elevation;
        self.facing = saved.facing;
        self.movement_type = saved.movement_type;
        self.step = None;
    }

    /// Shifts the current, previous, and template-snapshot tiles by `shift`, as
    /// `UpdateObjectEventCoordsForCameraUpdate` moves a live object into the coordinates a
    /// camera update puts its map in (`event_object_movement.c:2167-2189`). Elevation, facing,
    /// and movement are kept.
    pub const fn translate(&mut self, (dx, dy): (i32, i32)) {
        self.position = (
            self.position.0.saturating_add(dx),
            self.position.1.saturating_add(dy),
        );
        self.previous_position = (
            self.previous_position.0.saturating_add(dx),
            self.previous_position.1.saturating_add(dy),
        );
        self.template_position = (
            self.template_position.0.saturating_add(dx),
            self.template_position.1.saturating_add(dy),
        );
    }

    /// Puts the template-position snapshot at `tile`, for an object restored in a map's
    /// coordinates other than its template's (one carried in across a connection): its next
    /// spawn reads the snapshot, and [`Self::translate`] shifts it with the object.
    pub const fn rebase_template_position(&mut self, tile: TilePos) {
        self.template_position = tile;
    }

    /// Changes the current movement type.
    pub const fn set_movement_type(&mut self, movement_type: MovementType) {
        self.movement_type = movement_type;
    }

    /// Copies the current tile into this value's template-position snapshot.
    pub const fn override_template_coords(&mut self) {
        self.template_position = self.position;
    }

    /// Copies a movement type into this value's template-movement snapshot.
    pub const fn override_template_movement_type(&mut self, movement_type: MovementType) {
        self.template_movement_type = movement_type;
    }

    /// Replaces the template-position, template-movement, and template-elevation snapshots with
    /// `event`'s, as a map load rewrites the templates a later spawn reads
    /// (`LoadObjEventTemplatesFromHeader`, `overworld.c:796`); the live tile, elevation, facing,
    /// and movement type are kept.
    pub fn reload_template_snapshots(&mut self, event: &ObjectEvent) {
        self.template_position = (i32::from(event.x), i32::from(event.y));
        self.template_movement_type = event.movement_type;
        self.template_elevation = event.elevation;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overworld::object_event_harness::{admit, admitted, template, Rig};
    use assets::{
        BattleScene, CoordEvent, MapConnection, MapEvents, MapHeader, MapId, MapLayout, MapType,
        MetatileAttributeTable, MetatileCell, MusicId, RegionMapSectionId, TrainerType, Weather,
    };

    fn object(local_id: u8, x: i16, y: i16, elevation: u8, flag: &'static str) -> ObjectEvent {
        ObjectEvent {
            local_id,
            graphics_id: "OBJ_EVENT_GFX_MOM",
            x,
            y,
            elevation,
            movement_type: MovementType::FaceRight,
            movement_range_x: 0,
            movement_range_y: 0,
            trainer_type: TrainerType::None,
            trainer_sight_or_berry_tree_id: "0",
            script: Some(assets::ScriptRef::new("SomeScript")),
            flag,
        }
    }

    #[test]
    fn a_never_hidden_object_is_always_visible() {
        let data = EventData::new();
        let event = object(1, 0, 0, 3, "0");
        assert!(object_event_is_visible(&event, &data));
    }

    #[test]
    fn a_set_hide_flag_makes_the_object_invisible() {
        let mut data = EventData::new();
        let event = object(
            1,
            0,
            0,
            3,
            "FLAG_HIDE_LITTLEROOT_TOWN_BRENDANS_HOUSE_RIVAL_BEDROOM",
        );
        let hide_flag = assets::object_event_flags::resolve(event.flag).unwrap();
        data.flag_set(hide_flag).unwrap();
        assert!(!object_event_is_visible(&event, &data));
    }

    #[test]
    fn an_unset_hide_flag_leaves_the_object_visible() {
        let data = EventData::new();
        let event = object(1, 0, 0, 3, "FLAG_HIDE_LITTLEROOT_TOWN_BRENDANS_HOUSE_MOM");
        assert!(object_event_is_visible(&event, &data));
    }

    #[test]
    fn the_rival_is_absent_from_the_brendans_house_bedroom_on_a_fresh_save() {
        let mut data = EventData::new();
        for &id in assets::RESET_MAP_FLAGS {
            data.flag_set(id).unwrap();
        }

        let table = assets::MapEventsTable::new();
        let events = table
            .resolve(MapId("MAP_LITTLEROOT_TOWN_BRENDANS_HOUSE_2F"))
            .unwrap();

        let rival = events
            .object_events
            .iter()
            .find(|o| o.local_id == 1)
            .expect("the rival is local_id 1 in this map's object_events");
        assert_eq!(rival.graphics_id, "OBJ_EVENT_GFX_RIVAL_BRENDAN_NORMAL");
        assert!(
            !object_event_is_visible(rival, &data),
            "the rival's bedroom object event must be hidden on a fresh save"
        );

        let visible: Vec<_> = visible_object_events(events.object_events, &data).collect();
        assert!(
            !visible.iter().any(|o| o.local_id == rival.local_id),
            "visible_object_events must skip the hidden rival entirely"
        );
    }

    fn grid_bytes_at_elevation(width: u16, height: u16, elevation: u8) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(usize::from(width) * usize::from(height) * 2);
        for _ in 0..width * height {
            bytes.extend_from_slice(
                &MetatileCell {
                    metatile_id: 0,
                    collision: 0,
                    elevation,
                }
                .pack()
                .to_le_bytes(),
            );
        }
        bytes
    }

    fn flat_grid_bytes(width: u16, height: u16) -> Vec<u8> {
        grid_bytes_at_elevation(width, height, 3)
    }

    fn runtime_with_object<'a>(grid_bytes: &'a [u8], events: &'a MapEvents) -> MapRuntime<'a> {
        runtime_sized(grid_bytes, events, 5, 5)
    }

    fn runtime_sized<'a>(
        grid_bytes: &'a [u8],
        events: &'a MapEvents,
        width: u16,
        height: u16,
    ) -> MapRuntime<'a> {
        static HEADER: MapHeader = MapHeader {
            id: MapId("MAP_TEST"),
            group: 0,
            num: 0,
            name: "MapTest",
            layout: assets::LayoutId("MAP_TEST"),
            music: MusicId(0),
            region_map_section: RegionMapSectionId("MAPSEC_NONE"),
            requires_flash: false,
            weather: Weather::None,
            map_type: MapType::Indoor,
            allow_bike: false,
            allow_escape: false,
            allow_run: false,
            show_name: false,
            battle_scene: BattleScene::Normal,
            map_scripts: None,
            connections: &[] as &[MapConnection],
        };
        let layout = MapLayout {
            id: assets::LayoutId("MAP_TEST"),
            name: "MapTest",
            width,
            height,
            primary_tileset: "gTileset_General",
            secondary_tileset: "gTileset_General",
        };
        let grid = layout.grid(grid_bytes).unwrap();
        MapRuntime::new(
            MapId("MAP_TEST"),
            &HEADER,
            events,
            grid,
            MetatileAttributeTable::new(&[]),
            MetatileAttributeTable::new(&[]),
        )
    }

    fn events_with(object_events: &'static [ObjectEvent]) -> MapEvents {
        MapEvents {
            id: MapId("MAP_TEST"),
            shared_events_map: None,
            object_events,
            warp_events: &[],
            coord_events: &[] as &[CoordEvent],
            bg_events: &[],
        }
    }

    #[test]
    fn facing_object_event_finds_a_visible_object_directly_ahead() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 2, 1, 3, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();

        let player = PlayerState::new((2, 2), 3, Direction::North);
        let found = facing_object_event(&player, &runtime, &data).unwrap();
        assert_eq!(found.local_id, 1);
    }

    #[test]
    fn in_view_is_total_at_extreme_player_coordinates() {
        let event = object(1, 0, 0, 3, "0");
        for p in [i32::MIN, i32::MAX] {
            assert!(!object_event_is_in_view(&event, (p, 0)));
            assert!(!object_event_is_in_view(&event, (0, p)));
            assert!(!object_event_is_in_view(&event, (p, p)));
        }
        assert!(object_event_is_in_view(&event, (0, 0)));
    }

    #[test]
    fn facing_object_event_is_total_at_extreme_player_coordinates() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 2, 1, 3, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();
        for (pos, facing) in [
            ((i32::MAX, 0), Direction::East),
            ((i32::MIN, 0), Direction::West),
            ((0, i32::MAX), Direction::South),
            ((0, i32::MIN), Direction::North),
            ((i32::MAX, i32::MAX), Direction::East),
            ((i32::MIN, i32::MIN), Direction::North),
        ] {
            let player = PlayerState::new(pos, 3, facing);
            assert!(facing_object_event(&player, &runtime, &data).is_none());
        }
    }

    #[test]
    fn facing_object_event_finds_nothing_when_facing_the_wrong_way() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 2, 1, 3, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();

        let player = PlayerState::new((2, 2), 3, Direction::South);
        assert!(facing_object_event(&player, &runtime, &data).is_none());
    }

    #[test]
    fn facing_object_event_finds_nothing_when_the_object_is_two_tiles_away() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 2, 0, 3, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();

        let player = PlayerState::new((2, 2), 3, Direction::North);
        assert!(facing_object_event(&player, &runtime, &data).is_none());
    }

    #[test]
    fn facing_object_event_skips_a_hidden_object() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(
            1,
            2,
            1,
            3,
            "FLAG_HIDE_LITTLEROOT_TOWN_BRENDANS_HOUSE_RIVAL_BEDROOM",
        )]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let mut data = EventData::new();
        let hide_flag = assets::object_event_flags::resolve(
            "FLAG_HIDE_LITTLEROOT_TOWN_BRENDANS_HOUSE_RIVAL_BEDROOM",
        )
        .unwrap();
        data.flag_set(hide_flag).unwrap();

        let player = PlayerState::new((2, 2), 3, Direction::North);
        assert!(facing_object_event(&player, &runtime, &data).is_none());
    }

    #[test]
    fn facing_object_event_respects_elevation() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 2, 1, 5, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();

        let player = PlayerState::new((2, 2), 3, Direction::North);
        assert!(facing_object_event(&player, &runtime, &data).is_none());
    }

    fn live_collection(
        templates: &'static [ObjectEvent],
        moves: &[(u8, Direction)],
    ) -> &'static ObjectEventCollection {
        let mut collection = admitted(templates, (2, 2));
        for &(id, direction) in moves {
            collection.get_mut(id).unwrap().state_mut().walk(direction);
        }
        Box::leak(Box::new(collection))
    }

    fn ids_at(runtime: &MapRuntime<'_>, x: i32, y: i32, elevation: u8) -> Vec<u8> {
        runtime
            .object_events_at(x, y, elevation)
            .map(|o| o.local_id)
            .collect()
    }

    #[test]
    fn a_moved_object_vacates_its_authored_tile_and_occupies_its_live_tile() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([object(9, 2, 2, 3, "0")]));
        let events = events_with(templates);
        let live = live_collection(templates, &[(9, Direction::East)]);
        let runtime = runtime_with_object(&grid_bytes, &events).with_object_events(live);

        assert_eq!(ids_at(&runtime, 2, 2, 3), Vec::<u8>::new());
        assert_eq!(ids_at(&runtime, 3, 2, 3), vec![9]);
        let found = runtime.object_events_at(3, 2, 3).next().unwrap();
        assert!(
            std::ptr::eq(found, &raw const templates[0]),
            "template metadata is kept"
        );
        assert_eq!((found.x, found.y), (2, 2));

        let unbound = runtime_with_object(&grid_bytes, &events);
        assert_eq!(ids_at(&unbound, 2, 2, 3), vec![9]);
        assert_eq!(ids_at(&unbound, 3, 2, 3), Vec::<u8>::new());
    }

    #[test]
    fn an_empty_bound_collection_does_not_fall_back_to_templates() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([object(9, 2, 2, 3, "0")]));
        let events = events_with(templates);
        let empty: &'static ObjectEventCollection =
            Box::leak(Box::new(ObjectEventCollection::from_templates(&[])));
        let runtime = runtime_with_object(&grid_bytes, &events).with_object_events(empty);
        assert_eq!(ids_at(&runtime, 2, 2, 3), Vec::<u8>::new());
    }

    #[test]
    fn live_stacks_keep_declaration_order_and_a_hidden_entry_is_never_admitted_into_one() {
        const RIVAL: &str = "FLAG_HIDE_LITTLEROOT_TOWN_BRENDANS_HOUSE_RIVAL_BEDROOM";
        let grid_bytes = flat_grid_bytes(5, 5);
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([
            object(9, 1, 2, 3, RIVAL),
            object(2, 4, 2, 3, "0"),
        ]));
        let events = events_with(templates);
        let stacked = |hidden: bool| -> &'static ObjectEventCollection {
            let mut data = EventData::new();
            if hidden {
                data.flag_set(assets::object_event_flags::resolve(RIVAL).unwrap())
                    .unwrap();
            }
            let mut collection = ObjectEventCollection::from_templates(templates);
            admit(&mut collection, (2, 2), &data);
            for (id, direction) in [
                (9, Direction::East),
                (9, Direction::East),
                (2, Direction::West),
            ] {
                collection.get_mut(id).unwrap().state_mut().walk(direction);
            }
            Box::leak(Box::new(collection))
        };
        let ids = |live: &'static ObjectEventCollection| {
            let runtime = runtime_with_object(&grid_bytes, &events).with_object_events(live);
            (
                ids_at(&runtime, 3, 2, 3),
                visible_object_event_at(&runtime, 3, 2, 3, &EventData::new()).map(|o| o.local_id),
            )
        };

        assert_eq!(ids(stacked(false)), (vec![9, 2], Some(9)));
        assert_eq!(ids(stacked(true)), (vec![2], Some(2)));
    }

    #[test]
    fn live_elevation_is_compared_with_the_wildcard_rule() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([object(9, 2, 2, 3, "0")]));
        let events = events_with(templates);
        let mut collection = admitted(templates, (2, 2));
        let state = collection.get_mut(9).unwrap().state_mut();
        state.walk(Direction::East);
        state.elevation = 5;
        let live: &'static ObjectEventCollection = Box::leak(Box::new(collection));
        let runtime = runtime_with_object(&grid_bytes, &events).with_object_events(live);

        assert_eq!(ids_at(&runtime, 3, 2, 3), Vec::<u8>::new());
        assert_eq!(ids_at(&runtime, 3, 2, 5), vec![9]);
        assert_eq!(ids_at(&runtime, 3, 2, 0), vec![9]);
    }

    const HIDE: &str = "FLAG_HIDE_LITTLEROOT_TOWN_BRENDANS_HOUSE_MOM";

    fn hide_flag() -> u16 {
        assets::object_event_flags::resolve(HIDE).unwrap()
    }

    /// The `Rig`'s lone entry (local id 1 at (2, 2)) as the runtime's bound collection, queried
    /// through [`visible_object_event_at`].
    fn visible_in_rig(rig: &Rig) -> Option<u8> {
        let grid_bytes = flat_grid_bytes(5, 5);
        let templates: &'static [ObjectEvent] =
            std::slice::from_ref(rig.collection.get(1).unwrap().template());
        let events = events_with(templates);
        let runtime = runtime_with_object(&grid_bytes, &events).with_object_events(&rig.collection);
        visible_object_event_at(&runtime, 2, 2, 3, &rig.event_data).map(|o| o.local_id)
    }

    #[test]
    fn an_unadmitted_object_is_not_query_visible_after_its_hide_flag_clears() {
        let mut rig = Rig::new(vec![template(1, 2, 2, MovementType::FaceUp, HIDE)], (2, 2));
        rig.event_data.flag_set(hide_flag()).unwrap();
        rig.tick(1);
        rig.event_data.flag_clear(hide_flag()).unwrap();
        rig.tick(10);
        assert!(
            !rig.collection.get(1).unwrap().is_active(),
            "the camera never moved, so the scheduler never admitted it"
        );
        assert_eq!(visible_in_rig(&rig), None);

        rig.player = (3, 2);
        rig.tick(1);
        assert_eq!(
            visible_in_rig(&rig),
            Some(1),
            "the next camera update admits it"
        );
    }

    #[test]
    fn an_admitted_object_stays_query_visible_after_its_hide_flag_is_set() {
        let mut rig = Rig::new(vec![template(1, 2, 2, MovementType::FaceUp, HIDE)], (2, 2));
        rig.tick(1);
        assert_eq!(visible_in_rig(&rig), Some(1));
        rig.event_data.flag_set(hide_flag()).unwrap();
        rig.tick(10);
        assert!(rig.collection.get(1).unwrap().is_active());
        assert_eq!(
            visible_in_rig(&rig),
            Some(1),
            "only a script's removal retires it, not the flag"
        );
    }

    #[test]
    fn facing_object_event_finds_the_object_at_its_live_tile() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let templates: &'static [ObjectEvent] = Box::leak(Box::new([object(9, 2, 0, 3, "0")]));
        let events = events_with(templates);
        let live = live_collection(templates, &[(9, Direction::South)]);
        let runtime = runtime_with_object(&grid_bytes, &events).with_object_events(live);
        let data = EventData::new();

        let player = PlayerState::new((2, 2), 3, Direction::North);
        assert_eq!(
            facing_object_event(&player, &runtime, &data).map(|o| o.local_id),
            Some(9)
        );
        let player = PlayerState::new((2, 1), 3, Direction::North);
        assert!(facing_object_event(&player, &runtime, &data).is_none());
    }

    #[test]
    fn the_in_view_window_matches_upstreams_spawn_rectangle() {
        let player = (20, 20);
        let at = |x: i16, y: i16| object_event_is_in_view(&object(1, x, y, 3, "0"), player);

        assert!(at(20, 20), "the player's own tile is trivially in view");

        assert!(at(11, 20));
        assert!(!at(10, 20));
        assert!(at(30, 20));
        assert!(!at(31, 20));

        assert!(at(20, 13));
        assert!(!at(20, 12));
        assert!(at(20, 29));
        assert!(!at(20, 30));

        assert!(at(11, 13));
        assert!(!at(10, 13));
        assert!(!at(11, 12));
    }

    #[test]
    fn the_littleroot_boy_is_out_of_view_from_the_maps_north_edge() {
        let events = assets::MapEventsTable::new()
            .resolve(MapId("MAP_LITTLEROOT_TOWN"))
            .expect("a bundled map must resolve in the generated table");
        let boy = events
            .object_events
            .iter()
            .find(|o| o.graphics_id == "OBJ_EVENT_GFX_BOY_2")
            .expect("Littleroot Town's object events include the boy");
        assert_eq!(
            (boy.x, boy.y, boy.flag),
            (14, 17, "0"),
            "fixture precondition: his real map.json position, and no hide flag"
        );
        assert!(
            object_event_is_visible(boy, &EventData::new()),
            "fixture precondition: nothing can hide him"
        );

        assert!(!object_event_is_in_view(boy, (14, 1)));
        assert!(object_event_is_in_view(boy, (14, 8)));
    }

    #[test]
    fn facing_object_event_does_not_wildcard_when_only_the_facing_tile_is_a_transition() {
        let mut grid_bytes = flat_grid_bytes(5, 5);
        let (fx, fy) = (2usize, 1usize);
        let bytes_per_cell = std::mem::size_of::<u16>();
        let facing_index = (fy * 5 + fx) * bytes_per_cell;
        let transition = MetatileCell {
            metatile_id: 0,
            collision: 0,
            elevation: ELEVATION_TRANSITION,
        }
        .pack()
        .to_le_bytes();
        grid_bytes[facing_index..facing_index + bytes_per_cell].copy_from_slice(&transition);

        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 2, 1, 5, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();

        let player = PlayerState::new((2, 2), 3, Direction::North);
        assert_eq!(
            runtime.metatile_cell(2, 1).unwrap().elevation,
            ELEVATION_TRANSITION,
            "fixture precondition: the FACING tile is the transition"
        );
        assert_ne!(
            runtime.metatile_cell(2, 2).unwrap().elevation,
            ELEVATION_TRANSITION,
            "fixture precondition: the player's OWN tile is not"
        );
        assert!(
            facing_object_event(&player, &runtime, &data).is_none(),
            "only the player's own tile widens the query to the wildcard; \
             reading the facing tile's elevation here would wrongly match \
             the elevation-5 object"
        );
    }

    #[test]
    fn facing_object_event_queries_with_the_wildcard_when_the_players_own_tile_is_a_transition() {
        let grid_bytes = grid_bytes_at_elevation(5, 5, ELEVATION_TRANSITION);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 2, 1, 5, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();

        let player = PlayerState::new((2, 2), 3, Direction::North);
        assert_eq!(
            runtime.metatile_cell(2, 2).unwrap().elevation,
            ELEVATION_TRANSITION,
            "the fixture's own precondition: the player stands on a transition tile"
        );
        let found = facing_object_event(&player, &runtime, &data)
            .expect("a transition tile queries with the wildcard, matching any elevation");
        assert_eq!(found.local_id, 1);
    }

    fn facing_id_with_saved_pair(current: u8, previous: u8, levels: &[u8]) -> Option<u8> {
        let grid_bytes =
            grid_bytes_at_elevation(5, 5, super::super::collision::ELEVATION_MULTI_LEVEL);
        let object_events: &'static [ObjectEvent] = Box::leak(
            levels
                .iter()
                .enumerate()
                .map(|(i, &level)| object(u8::try_from(i + 1).unwrap(), 2, 1, level, "0"))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        );
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let player =
            PlayerState::with_saved_elevations((2, 2), current, previous, Direction::North);
        assert_eq!(
            (player.elevation(), player.previous_elevation()),
            (current, previous)
        );
        facing_object_event(&player, &runtime, &EventData::new()).map(|o| o.local_id)
    }

    #[test]
    fn facing_object_event_rejects_wrong_level_stacked_objects() {
        // Upstream queries previousElevation 3 (field_control_avatar.c:204-209,
        // field_player_avatar.c:1192-1195); the current-elevation 0 wildcard must not match.
        assert_eq!(facing_id_with_saved_pair(0, 3, &[5, 7]), None);
    }

    #[test]
    fn facing_object_event_selects_the_retained_level_after_a_wrong_level() {
        assert_eq!(facing_id_with_saved_pair(0, 3, &[5, 3]), Some(2));
    }

    #[test]
    fn facing_object_event_uses_previous_not_current_restored_elevation() {
        assert_eq!(facing_id_with_saved_pair(3, 5, &[3, 5]), Some(2));
        assert_eq!(facing_id_with_saved_pair(5, 3, &[3, 5]), Some(1));
        assert_eq!(facing_id_with_saved_pair(3, 0, &[5, 3]), Some(1));
    }

    #[test]
    fn facing_object_event_queries_with_the_wildcard_when_the_player_stands_off_the_grid() {
        let grid_bytes = flat_grid_bytes(5, 5);
        let object_events: &'static [ObjectEvent] = Box::leak(Box::new([object(1, 4, 2, 5, "0")]));
        let events = events_with(object_events);
        let runtime = runtime_with_object(&grid_bytes, &events);
        let data = EventData::new();

        let player = PlayerState::new((5, 2), 3, Direction::West);
        assert!(
            runtime.metatile_cell(5, 2).is_none(),
            "the fixture's own precondition: the player's tile is off the grid"
        );
        let found = facing_object_event(&player, &runtime, &data)
            .expect("an off-grid tile resolves to the transition wildcard, matching any elevation");
        assert_eq!(found.local_id, 1);
    }

    #[test]
    fn a_hidden_first_stack_selects_the_first_visible_template_not_the_first_declared() {
        let events = assets::MapEventsTable::new()
            .resolve(MapId("MAP_LITTLEROOT_TOWN_PROFESSOR_BIRCHS_LAB"))
            .expect("a bundled map must resolve in the generated table");
        let balls: Vec<&ObjectEvent> = events
            .object_events
            .iter()
            .filter(|o| (o.x, o.y) == (6, 8))
            .collect();
        assert_eq!(
            balls
                .iter()
                .map(|o| o.script.map(assets::ScriptRef::id))
                .collect::<Vec<_>>(),
            vec![
                Some("LittlerootTown_ProfessorBirchsLab_EventScript_Cyndaquil"),
                Some("LittlerootTown_ProfessorBirchsLab_EventScript_Totodile"),
                Some("LittlerootTown_ProfessorBirchsLab_EventScript_Chikorita"),
            ],
            "fixture precondition: three starter balls stacked on (6, 8), in \
             this declaration order"
        );

        let grid_bytes = flat_grid_bytes(10, 10);
        let runtime = runtime_sized(&grid_bytes, events, 10, 10);
        let flag = |name: &'static str| {
            assets::object_event_flags::resolve(name).expect("a real FLAG_HIDE_* name must resolve")
        };
        let cyndaquil = flag("FLAG_HIDE_LITTLEROOT_TOWN_BIRCHS_LAB_POKEBALL_CYNDAQUIL");
        let totodile = flag("FLAG_HIDE_LITTLEROOT_TOWN_BIRCHS_LAB_POKEBALL_TOTODILE");
        let chikorita = flag("FLAG_HIDE_LITTLEROOT_TOWN_BIRCHS_LAB_POKEBALL_CHIKORITA");

        let mut data = EventData::new();
        assert_eq!(
            visible_object_event_at(&runtime, 6, 8, 3, &data)
                .and_then(|o| o.script)
                .map(assets::ScriptRef::id),
            Some("LittlerootTown_ProfessorBirchsLab_EventScript_Cyndaquil")
        );

        data.flag_set(cyndaquil).unwrap();
        assert_eq!(
            visible_object_event_at(&runtime, 6, 8, 3, &data)
                .and_then(|o| o.script)
                .map(assets::ScriptRef::id),
            Some("LittlerootTown_ProfessorBirchsLab_EventScript_Totodile"),
            "a hidden first template must be scanned past, not returned and \
             then rejected"
        );

        data.flag_set(totodile).unwrap();
        assert_eq!(
            visible_object_event_at(&runtime, 6, 8, 3, &data)
                .and_then(|o| o.script)
                .map(assets::ScriptRef::id),
            Some("LittlerootTown_ProfessorBirchsLab_EventScript_Chikorita")
        );

        data.flag_set(chikorita).unwrap();
        assert!(visible_object_event_at(&runtime, 6, 8, 3, &data).is_none());

        let mut data = EventData::new();
        data.flag_set(cyndaquil).unwrap();
        let player = PlayerState::new((6, 9), 3, Direction::North);
        assert_eq!(
            facing_object_event(&player, &runtime, &data)
                .and_then(|o| o.script)
                .map(assets::ScriptRef::id),
            Some("LittlerootTown_ProfessorBirchsLab_EventScript_Totodile")
        );
    }

    #[test]
    fn every_resolvable_object_event_flag_id_is_in_range() {
        let data = EventData::new();
        let table = assets::MapEventsTable::new();
        let mut checked = 0usize;
        for events in table.iter() {
            for object in events.object_events {
                if let Some(id) = assets::object_event_flags::resolve(object.flag) {
                    assert!(
                        data.flag_get(id).is_ok(),
                        "{:?}: object event {:?} resolves {:?} to the out-of-range flag id {id:#x}",
                        events.id,
                        object.graphics_id,
                        object.flag,
                    );
                    checked += 1;
                }
            }
        }
        assert!(
            checked > 0,
            "the generated table must contain resolvable object-event flags"
        );
    }

    const INITIAL_FACING_BY_ID: [(MovementType, Direction); 81] = {
        use Direction::{East, North, South, West};
        use MovementType as M;
        [
            (M::None, South),
            (M::LookAround, South),
            (M::WanderAround, South),
            (M::WanderUpAndDown, North),
            (M::WanderDownAndUp, South),
            (M::WanderLeftAndRight, West),
            (M::WanderRightAndLeft, East),
            (M::FaceUp, North),
            (M::FaceDown, South),
            (M::FaceLeft, West),
            (M::FaceRight, East),
            (M::Player, South),
            (M::BerryTreeGrowth, South),
            (M::FaceDownAndUp, South),
            (M::FaceLeftAndRight, West),
            (M::FaceUpAndLeft, North),
            (M::FaceUpAndRight, North),
            (M::FaceDownAndLeft, South),
            (M::FaceDownAndRight, South),
            (M::FaceDownUpAndLeft, South),
            (M::FaceDownUpAndRight, South),
            (M::FaceUpLeftAndRight, North),
            (M::FaceDownLeftAndRight, South),
            (M::RotateCounterclockwise, South),
            (M::RotateClockwise, South),
            (M::WalkUpAndDown, North),
            (M::WalkDownAndUp, South),
            (M::WalkLeftAndRight, West),
            (M::WalkRightAndLeft, East),
            (M::WalkSequenceUpRightLeftDown, North),
            (M::WalkSequenceRightLeftDownUp, East),
            (M::WalkSequenceDownUpRightLeft, South),
            (M::WalkSequenceLeftDownUpRight, West),
            (M::WalkSequenceUpLeftRightDown, North),
            (M::WalkSequenceLeftRightDownUp, West),
            (M::WalkSequenceDownUpLeftRight, South),
            (M::WalkSequenceRightDownUpLeft, East),
            (M::WalkSequenceLeftUpDownRight, West),
            (M::WalkSequenceUpDownRightLeft, North),
            (M::WalkSequenceRightLeftUpDown, East),
            (M::WalkSequenceDownRightLeftUp, South),
            (M::WalkSequenceRightUpDownLeft, East),
            (M::WalkSequenceUpDownLeftRight, North),
            (M::WalkSequenceLeftRightUpDown, West),
            (M::WalkSequenceDownLeftRightUp, South),
            (M::WalkSequenceUpLeftDownRight, North),
            (M::WalkSequenceDownRightUpLeft, South),
            (M::WalkSequenceLeftDownRightUp, West),
            (M::WalkSequenceRightUpLeftDown, East),
            (M::WalkSequenceUpRightDownLeft, North),
            (M::WalkSequenceDownLeftUpRight, South),
            (M::WalkSequenceLeftUpRightDown, West),
            (M::WalkSequenceRightDownLeftUp, East),
            (M::CopyPlayer, North),
            (M::CopyPlayerOpposite, South),
            (M::CopyPlayerCounterclockwise, West),
            (M::CopyPlayerClockwise, East),
            (M::TreeDisguise, South),
            (M::MountainDisguise, South),
            (M::CopyPlayerInGrass, North),
            (M::CopyPlayerOppositeInGrass, South),
            (M::CopyPlayerCounterclockwiseInGrass, West),
            (M::CopyPlayerClockwiseInGrass, East),
            (M::Buried, South),
            (M::WalkInPlaceDown, South),
            (M::WalkInPlaceUp, North),
            (M::WalkInPlaceLeft, West),
            (M::WalkInPlaceRight, East),
            (M::JogInPlaceDown, South),
            (M::JogInPlaceUp, North),
            (M::JogInPlaceLeft, West),
            (M::JogInPlaceRight, East),
            (M::RunInPlaceDown, South),
            (M::RunInPlaceUp, North),
            (M::RunInPlaceLeft, West),
            (M::RunInPlaceRight, East),
            (M::Invisible, South),
            (M::WalkSlowlyInPlaceDown, South),
            (M::WalkSlowlyInPlaceUp, North),
            (M::WalkSlowlyInPlaceLeft, West),
            (M::WalkSlowlyInPlaceRight, East),
        ]
    };

    #[test]
    fn initial_facing_direction_matches_every_one_of_upstreams_81_table_entries() {
        for (id, &(movement_type, expected)) in INITIAL_FACING_BY_ID.iter().enumerate() {
            let raw = u8::try_from(id).unwrap();
            assert_eq!(MovementType::from_id(raw).unwrap(), movement_type);
            assert_eq!(
                initial_facing_direction(movement_type),
                expected,
                "MOVEMENT_TYPE id {id} ({movement_type:?}) disagrees with \
                 gInitialMovementTypeFacingDirections"
            );
        }

        assert!(
            MovementType::from_id(81).is_err(),
            "upstream's table has exactly 81 entries -- a 82nd modelled \
             MovementType would need its own transcribed arm above"
        );
    }

    #[test]
    fn a_stopped_trainers_movement_type_respawns_facing_the_way_it_stopped() {
        let expected = [
            (Direction::South, MovementType::FaceDown),
            (Direction::North, MovementType::FaceUp),
            (Direction::West, MovementType::FaceLeft),
            (Direction::East, MovementType::FaceRight),
        ];
        for (facing, movement_type) in expected {
            assert_eq!(trainer_facing_movement_type(facing), movement_type);
            assert_eq!(initial_facing_direction(movement_type), facing);
        }
    }

    #[test]
    fn object_event_state_spawns_on_its_template_tile_facing_its_template_direction() {
        let mut event = object(1, 12, 34, 3, "0");
        event.movement_type = MovementType::FaceUp;
        let state = ObjectEventState::from_template(&event);

        assert_eq!(state.position(), (12, 34));
        assert_eq!(state.previous_position(), (12, 34));
        assert_eq!(state.elevation(), 3);
        assert_eq!(state.facing(), Direction::North);
        assert_eq!(state.movement_type(), MovementType::FaceUp);
        assert_eq!(state.template_position(), (12, 34));
        assert_eq!(state.template_movement_type(), MovementType::FaceUp);
    }

    #[test]
    fn walking_commits_the_destination_tile_and_retains_the_vacated_one() {
        let event = object(1, 5, 5, 3, "0");
        let mut state = ObjectEventState::from_template(&event);

        state.walk(Direction::South);
        assert_eq!(state.position(), (5, 6));
        assert_eq!(state.previous_position(), (5, 5));
        assert_eq!(state.facing(), Direction::South);

        state.walk(Direction::South);
        assert_eq!(state.position(), (5, 7));
        assert_eq!(state.previous_position(), (5, 6));

        assert_eq!(state.template_position(), (5, 5));
    }

    #[test]
    fn the_stop_sequence_writes_the_stopping_tile_and_facing_back_to_the_template() {
        let mut event = object(1, 5, 5, 3, "0");
        event.movement_type = MovementType::FaceDown;
        let mut state = ObjectEventState::from_template(&event);
        state.walk(Direction::South);
        state.walk(Direction::South);

        state.face(Direction::East);
        let movement_type = trainer_facing_movement_type(state.facing());
        state.set_movement_type(movement_type);
        state.override_template_movement_type(movement_type);
        state.override_template_coords();

        assert_eq!(state.facing(), Direction::East);
        assert_eq!(state.opposite_facing(), Direction::West);
        assert_eq!(state.movement_type(), MovementType::FaceRight);
        assert_eq!(state.template_movement_type(), MovementType::FaceRight);
        assert_eq!(
            state.template_position(),
            (5, 7),
            "the template now names the tile the trainer stopped on"
        );
        assert_eq!(
            state.elevation(),
            3,
            "elevation is not modelled for a walking object event (`walk`'s own docs)"
        );
    }

    /// `ObjectEventUpdateElevation` (`event_object_movement.c:7759-7771`).
    #[test]
    fn update_elevation_follows_upstreams_multi_level_and_transition_rules() {
        let mut state = ObjectEventState::from_template(&object(1, 0, 0, 3, "0"));
        assert_eq!((state.elevation(), state.previous_elevation()), (3, 3));

        state.update_elevation(4, 4);
        assert_eq!((state.elevation(), state.previous_elevation()), (4, 4));

        state.update_elevation(ELEVATION_TRANSITION, 4);
        assert_eq!(
            (state.elevation(), state.previous_elevation()),
            (ELEVATION_TRANSITION, 4),
            "a transition cell keeps the retained elevation"
        );

        state.update_elevation(ELEVATION_MULTI_LEVEL, 6);
        state.update_elevation(6, ELEVATION_MULTI_LEVEL);
        assert_eq!(
            (state.elevation(), state.previous_elevation()),
            (ELEVATION_TRANSITION, 4),
            "either multi-level cell skips the update"
        );

        state.update_elevation(6, ELEVATION_TRANSITION);
        assert_eq!((state.elevation(), state.previous_elevation()), (6, 6));
    }

    /// `InitObjectEventStateFromTemplate` sets both elevations from the template
    /// (`event_object_movement.c:1313-1314`).
    #[test]
    fn a_respawn_restores_both_elevations_to_the_authored_one() {
        let mut state = ObjectEventState::from_template(&object(1, 0, 0, 3, "0"));
        state.update_elevation(6, 6);
        state.reinit_from_template_snapshots();
        assert_eq!((state.elevation(), state.previous_elevation()), (3, 3));
    }
}
