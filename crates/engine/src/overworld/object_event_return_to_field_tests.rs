use assets::MovementType;

use crate::overworld::direction::Direction;
use crate::overworld::object_event::NpcCollision;
use crate::overworld::object_event::StepKind;
use crate::overworld::object_event::NORMAL_STEP_FRAMES;
use crate::overworld::object_event_harness::{template, Rig, ScriptedRng};

use super::Lifecycle;

/// `MovementType_LookAround_Step2` draws `Random() % 4` into `sMovementDelaysMedium`
/// (`event_object_movement.c:709,2860-2868`): 3 is the 128-frame delay, 0 the 32-frame one.
#[test]
fn a_recreated_sprite_starts_its_movement_type_over_and_draws_a_new_delay() {
    let mut rig = Rig::new(
        vec![template(1, 20, 20, MovementType::LookAround, "0")],
        (20, 20),
    );
    rig.rng = ScriptedRng::new([3, 0]);
    rig.tick(5);
    assert_eq!(rig.rng.draws(), 1);

    rig.collection.recreate_sprites_on_return_to_field();
    let entry = rig.collection.get(1).unwrap();
    assert_eq!(entry.type_func_id(), 0);
    assert!(matches!(
        entry.lifecycle,
        Lifecycle::Active { delay: 0, .. }
    ));

    rig.tick(1);
    assert_eq!(rig.rng.draws(), 2);
    assert!(matches!(
        rig.collection.get(1).unwrap().lifecycle,
        Lifecycle::Active { delay: 32, .. }
    ));
}

/// `ResetObjectEventFldEffData` clears the held movement while `currentCoords` and
/// `previousCoords` stay as the interrupted walk left them (`:1784-1809`).
#[test]
fn a_recreated_sprite_drops_the_walk_in_progress_and_keeps_the_objects_tiles() {
    let mut rig = Rig::new(
        vec![template(1, 20, 20, MovementType::FaceDown, "0")],
        (20, 20),
    );
    rig.tick(1);
    let state = rig.collection.get_mut(1).unwrap().state_mut();
    state.begin_normal_walk(Direction::East);

    rig.collection.recreate_sprites_on_return_to_field();
    let state = *rig.collection.get(1).unwrap().state();
    assert!(state.step().is_none());
    assert_eq!(state.position(), (21, 20));
    assert_eq!(state.previous_position(), (20, 20));
    assert_eq!(state.facing(), Direction::East);
}

/// `MovementAction_WalkInPlace_Step1` (`:5704-5713`) only counts down; it never calls
/// `ShiftStillObjectEventCoords`, so an interrupted walk's source tile stays held.
#[test]
fn a_walk_in_place_after_a_recreated_sprite_keeps_the_interrupted_source_tile() {
    let mut rig = Rig::new(
        vec![template(1, 20, 20, MovementType::FaceDown, "0")],
        (20, 20),
    );
    rig.tick(1);
    let state = rig.collection.get_mut(1).unwrap().state_mut();
    state.begin_normal_walk(Direction::East);
    rig.collection.recreate_sprites_on_return_to_field();

    let state = rig.collection.get_mut(1).unwrap().state_mut();
    state.begin_normal_walk_in_place(Direction::East);
    assert!(
        (1..=NORMAL_STEP_FRAMES).any(|_| state.advance_step()),
        "the walk in place finishes within a normal step's {NORMAL_STEP_FRAMES} frames"
    );
    assert_eq!(state.position(), (21, 20));
    assert_eq!(state.previous_position(), (20, 20));
}

/// A patrol interrupted mid-walk restarts through `PATROL_START` (`ClearObjectEventMovement`
/// shifts no coordinates, `:4486-4493`); when its next leg is blocked it walks in place, which
/// does not release the tile the interrupted walk left, so that tile still refuses a neighbour.
#[test]
fn a_recreated_patrol_that_walks_in_place_still_holds_the_tile_its_interrupted_walk_left() {
    let mut patrol = template(1, 20, 20, MovementType::WalkUpAndDown, "0");
    patrol.movement_range_x = 2;
    patrol.movement_range_y = 2;
    let neighbour = template(2, 20, 21, MovementType::FaceDown, "0");
    let mut rig = Rig::new(vec![patrol, neighbour], (20, 25));
    // The first leg starts walking north on the first frame.
    rig.tick(2);
    let state = *rig.collection.get(1).unwrap().state();
    assert_eq!(state.position(), (20, 19));
    assert_eq!(state.previous_position(), (20, 20));

    rig.collection.recreate_sprites_on_return_to_field();
    rig.terrain.set_wall((20, 18));
    // The restart frame, then the blocked leg's first frame of walking in place.
    rig.tick(2);
    let state = *rig.collection.get(1).unwrap().state();
    assert_eq!(
        state.step().map(|step| step.kind()),
        Some(StepKind::WalkInPlace)
    );
    for _ in 0..NORMAL_STEP_FRAMES {
        if rig.collection.get(1).unwrap().state().step().is_none() {
            break;
        }
        rig.tick(1);
    }
    assert!(
        rig.collection.get(1).unwrap().state().step().is_none(),
        "the blocked leg's walk in place finishes within a normal step's {NORMAL_STEP_FRAMES} frames"
    );

    let state = *rig.collection.get(1).unwrap().state();
    assert_eq!(state.position(), (20, 19));
    assert_eq!(state.previous_position(), (20, 20));
    let neighbour_id = rig.collection.get(2).unwrap().id();
    assert_eq!(
        rig.collection
            .collision_in_direction(neighbour_id, Direction::North, None, &rig.context()),
        Some(NpcCollision::ObjectEvent)
    );
}

/// `CreateSprite` copies a zeroed sprite and the face animation `StartSpriteAnim` begins seeks
/// command 0 (`sprite.c:502-508,909-916`, `event_object_movement.c:1786-1787`), so
/// `SetStepAnimHandleAlternation` leaves the next walk on command 0 (`:4582-4598`) however far
/// the old sprite's walk cycle had run.
#[test]
fn a_recreated_sprite_starts_the_next_walk_on_the_first_foot() {
    let mut patrol = template(1, 20, 20, MovementType::WalkUpAndDown, "0");
    patrol.movement_range_x = 2;
    patrol.movement_range_y = 2;
    let mut rig = Rig::new(vec![patrol], (20, 25));
    // The first leg starts on the first frame; the second starts on the other foot.
    let mut starts = Vec::new();
    for _ in 0..64 {
        if starts.len() == 2 {
            break;
        }
        rig.tick(1);
        let step = rig.collection.get(1).unwrap().state().step();
        if let Some(step) = step.filter(|step| step.frames_elapsed() == 1) {
            starts.push(step.go_command());
        }
    }
    assert_eq!(starts.len(), 2, "both walks start within 64 frames");
    assert_eq!(starts, [0, 2]);

    rig.collection.recreate_sprites_on_return_to_field();
    let state = *rig.collection.get(1).unwrap().state();
    assert!(state.step().is_none());
    assert_eq!(state.go_command(), 0);
    let start = (0..64).find_map(|_| {
        rig.tick(1);
        rig.collection
            .get(1)
            .unwrap()
            .state()
            .step()
            .map(|step| step.go_command())
    });
    assert_eq!(
        start,
        Some(0),
        "the new sprite's first walk starts on command 0"
    );
}
