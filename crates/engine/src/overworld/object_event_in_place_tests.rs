//! Scripted checks of the walkers and joggers in place against
//! `event_object_movement.c:4420-4448,5703-5722,5780-5802`.
//!
//! Frames are counted from one: the first `Rig::tick` admits the entry and runs its first
//! callback. The field RNG fails on any draw, so a draw anywhere fails the test.

use assets::MovementType;

use crate::overworld::direction::Direction;
use crate::overworld::object_event::StepKind;
use crate::overworld::object_event_harness::{template, Rig};

const NEVER_HIDDEN: &str = "0";
const FAR: (i32, i32) = (20, 25);
const ORIGIN: (i32, i32) = (20, 20);

fn rig_of(movement_type: MovementType) -> Rig {
    let event = template(1, 20, 20, movement_type, NEVER_HIDDEN);
    Rig::new(vec![event], FAR)
}

/// What one frame leaves of the entry: the running action and how far along it is, and the
/// walk-animation command its sprite shows.
type Frame = Option<(StepKind, u8, u8)>;

fn frames(rig: &mut Rig, count: usize) -> Vec<Frame> {
    (0..count)
        .map(|_| {
            rig.tick(1);
            let state = rig.collection.get(1).unwrap().state();
            assert_eq!(state.position(), ORIGIN, "no drift");
            assert_eq!(state.previous_position(), ORIGIN, "the tile is never left");
            state
                .step()
                .map(|step| (step.kind(), step.frames_elapsed(), step.go_command()))
        })
        .collect()
}

/// The command each frame shows, with the completing frame, which has no action left, showing the
/// command the action finished on.
fn shown_commands(rig: &mut Rig, count: usize) -> Vec<u8> {
    (0..count)
        .map(|_| {
            rig.tick(1);
            let state = rig.collection.get(1).unwrap().state();
            state
                .step()
                .map_or_else(|| state.go_command(), |step| step.go_command())
        })
        .collect()
}

fn facing(rig: &Rig) -> Direction {
    rig.collection.get(1).unwrap().state().facing()
}

fn repeated(command: u8, frames: usize) -> impl Iterator<Item = u8> {
    std::iter::repeat_n(command, frames)
}

#[test]
fn a_walker_in_place_runs_sixteen_frame_actions_back_to_back() {
    let mut rig = rig_of(MovementType::WalkInPlaceUp);
    let log = frames(&mut rig, 48);

    for (index, frame) in log.iter().enumerate() {
        let elapsed = u8::try_from(index % 16).unwrap() + 1;
        if elapsed == 16 {
            assert_eq!(*frame, None, "frame {} completes the action", index + 1);
        } else {
            let (kind, at, _) = frame.expect("an action is running");
            assert_eq!(
                (kind, at),
                (StepKind::WalkInPlace, elapsed),
                "frame {}",
                index + 1
            );
        }
    }
    assert_eq!(facing(&rig), Direction::North);
    assert!(rig.rng.is_untouched(), "the type draws nothing");
}

#[test]
fn a_walkers_animation_shows_each_command_for_eight_frames() {
    let mut rig = rig_of(MovementType::WalkInPlaceUp);
    let shown = shown_commands(&mut rig, 64);

    // The first foot, the neutral pose, the second foot and the neutral pose again: each of the
    // four commands holds eight frames, and the next action resumes on the foot after a pose.
    let expected: Vec<u8> = (0..4)
        .flat_map(|command| repeated(command, 8))
        .chain((0..4).flat_map(|command| repeated(command, 8)))
        .collect();
    assert_eq!(shown, expected);
}

#[test]
fn a_jogger_in_place_runs_eight_frame_actions_back_to_back() {
    for (movement_type, direction) in [
        (MovementType::JogInPlaceLeft, Direction::West),
        (MovementType::JogInPlaceRight, Direction::East),
    ] {
        let mut rig = rig_of(movement_type);
        let log = frames(&mut rig, 40);

        for (index, frame) in log.iter().enumerate() {
            let elapsed = u8::try_from(index % 8).unwrap() + 1;
            if elapsed == 8 {
                assert_eq!(*frame, None, "{movement_type:?} frame {}", index + 1);
            } else {
                let (kind, at, _) = frame.expect("an action is running");
                assert_eq!(
                    (kind, at),
                    (StepKind::WalkInPlaceFast, elapsed),
                    "{movement_type:?} frame {}",
                    index + 1
                );
            }
        }
        assert_eq!(facing(&rig), direction);
        assert!(rig.rng.is_untouched(), "{movement_type:?} draws nothing");
    }
}

#[test]
fn a_joggers_animation_shows_each_command_for_four_frames() {
    let mut rig = rig_of(MovementType::JogInPlaceLeft);
    let shown = shown_commands(&mut rig, 32);

    let expected: Vec<u8> = (0..4)
        .flat_map(|command| repeated(command, 4))
        .chain((0..4).flat_map(|command| repeated(command, 4)))
        .collect();
    assert_eq!(shown, expected);
}

#[test]
fn the_in_place_actions_start_on_the_frame_the_object_is_admitted() {
    for movement_type in [MovementType::WalkInPlaceUp, MovementType::JogInPlaceRight] {
        let mut rig = rig_of(movement_type);
        rig.tick(1);
        let step = rig.collection.get(1).unwrap().state().step().unwrap();
        assert_eq!(step.frames_elapsed(), 1, "{movement_type:?}");
    }
}

#[test]
fn a_frozen_object_holds_its_frame_and_resumes_where_it_stopped() {
    let mut rig = rig_of(MovementType::JogInPlaceLeft);
    rig.tick(3);
    rig.frozen = true;
    rig.tick(10);
    let held = rig.collection.get(1).unwrap().state().step().unwrap();
    assert_eq!(held.frames_elapsed(), 3);

    rig.frozen = false;
    rig.tick(1);
    let resumed = rig.collection.get(1).unwrap().state().step().unwrap();
    assert_eq!(resumed.frames_elapsed(), 4);
}

#[test]
fn a_patrol_facing_an_in_place_walker_stays_on_its_own_tile() {
    let mut rig = Rig::new(
        vec![
            template(1, 20, 20, MovementType::WalkInPlaceUp, NEVER_HIDDEN),
            template(2, 21, 20, MovementType::WalkLeftAndRight, NEVER_HIDDEN),
        ],
        FAR,
    );
    rig.tick(64);

    let walker = rig.collection.get(1).unwrap().state();
    let patrol = rig.collection.get(2).unwrap().state();
    assert_eq!(walker.position(), ORIGIN);
    assert_eq!(
        patrol.position(),
        (21, 20),
        "the walker's tile stays refused"
    );
    assert_eq!(patrol.facing(), Direction::West);
    assert!(rig.rng.is_untouched());
}
