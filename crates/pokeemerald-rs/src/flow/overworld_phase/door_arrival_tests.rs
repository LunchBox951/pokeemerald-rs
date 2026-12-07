//! The exit task of an arrival on an animated door (`super::door_arrival`).
//!
//! Frame numbers are the module docs' timeline: `F0` is the frame the warp
//! fires on, so the first [`OverworldPhase::step`] after the fixture is `F1`.
//! Each expectation below is derived there from upstream's task, fade and
//! movement timing, not read back from a run.

use super::door_arrival::ExitTask;
use super::test_support::{
    admitted_objects, animated_door_arrival_phase, checkout_pack_phase, held, one_f_phase,
    warp_tile_behavior, ONE_F,
};
use super::OverworldPhase;
use engine::overworld::{Direction, WALK_FRAMES_PER_TILE};
use platform::{ButtonState, Buttons};

/// The door the fixture arrives on, and the tile one step south of it.
const DOOR: (i32, i32) = (7, 16);
const BELOW_DOOR: (i32, i32) = (7, 17);

/// The metatile id the fixture's one special tile, the door, gets.
const DOOR_METATILE: u16 = 1;

/// A normal fade's updates after its begin: 17 coefficient halves and the five
/// finishing polls ([`rendering::NormalPaletteFade`]).
const FADE_UPDATES: u32 = 22;
/// The weather task sees the finished palette one frame later, and the exit
/// task one frame after that.
const FADE_WAIT_END: u32 = FADE_UPDATES + 2;
/// The frame state 1 starts the walk on.
const WALK_START: u32 = FADE_WAIT_END;
/// The frame the walk's last movement update runs on.
const WALK_END: u32 = WALK_START + WALK_FRAMES_PER_TILE as u32 - 1;
/// State 2 reads the standing-still the walk left a frame after it.
const CLOSE_START: u32 = WALK_END + 1;
/// `Task_AnimateDoor`'s updates for a close: four entries of five.
const CLOSE_UPDATES: u32 = 20;
const CLOSE_END: u32 = CLOSE_START + CLOSE_UPDATES - 1;
/// State 3 polls before the close task's last update, so sees it end a frame on.
const UNFREEZE: u32 = CLOSE_END + 1;
const UNLOCK: u32 = UNFREEZE + 1;
const FIRST_INPUT: u32 = UNLOCK + 1;

fn run_frames(phase: &mut OverworldPhase, from: u32, to: u32) {
    for _ in from..=to {
        phase.step(ButtonState::new());
    }
}

fn task_after_frame(phase: &OverworldPhase) -> Option<ExitTask> {
    phase
        .door_arrival
        .as_ref()
        .map(super::door_arrival::DoorArrival::task)
}

fn player_drawn(phase: &OverworldPhase) -> bool {
    !phase
        .scene
        .all_live_entries_for_test(&phase.object_events, &phase.player, &phase.save1.event_data)
        .is_empty()
}

#[test]
fn the_timeline_constants_match_the_derivation() {
    assert_eq!(
        (
            WALK_START,
            WALK_END,
            CLOSE_START,
            CLOSE_END,
            UNFREEZE,
            UNLOCK,
            FIRST_INPUT
        ),
        (24, 39, 40, 59, 60, 61, 62)
    );
}

/// Each state runs on its upstream frame and hands over to the next.
#[test]
fn each_exit_state_runs_on_its_frame() {
    let mut phase = animated_door_arrival_phase(&[DOOR_METATILE]);
    assert_eq!(task_after_frame(&phase), Some(ExitTask::Hide), "F0");
    assert!(
        player_drawn(&phase),
        "state 0 has not hidden the player yet"
    );

    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), Some(ExitTask::WaitForFade), "F1");
    assert!(!player_drawn(&phase), "F1 hides the player");
    assert!(phase.scene.door_drawn_for_test(), "F1 draws the door open");
    assert!(!phase.scene.door_animation_running());

    run_frames(&mut phase, 2, WALK_START - 1);
    assert_eq!(
        task_after_frame(&phase),
        Some(ExitTask::WaitForFade),
        "F23: the exit task has not yet seen the weather ready"
    );
    assert!(!player_drawn(&phase));
    assert_eq!(phase.player.position(), DOOR);

    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), Some(ExitTask::WalkOff), "F24");
    assert!(player_drawn(&phase), "F24 shows the player");
    assert_eq!(phase.player.position(), BELOW_DOOR, "F24: the step commits");
    assert_eq!(phase.player.previous_position(), DOOR);
    assert_eq!(phase.player.facing(), Direction::South);
    assert!(phase.player.in_transit());

    run_frames(&mut phase, WALK_START + 1, WALK_END - 1);
    assert!(
        phase.player.in_transit(),
        "F38: the sixteenth update is due"
    );
    phase.step(ButtonState::new());
    assert!(!phase.player.in_transit(), "F39: the step's last update");
    assert_eq!(
        task_after_frame(&phase),
        Some(ExitTask::WalkOff),
        "F39: standing still is only read on the next frame"
    );
    assert!(!phase.scene.door_animation_running());

    phase.step(ButtonState::new());
    assert_eq!(
        task_after_frame(&phase),
        Some(ExitTask::WaitForClose),
        "F40"
    );
    assert!(phase.scene.door_animation_running(), "F40 starts the close");
    assert_eq!(phase.player.position(), BELOW_DOOR);

    run_frames(&mut phase, CLOSE_START + 1, CLOSE_END - 1);
    assert!(phase.scene.door_animation_running(), "F58");
    phase.step(ButtonState::new());
    assert!(
        !phase.scene.door_animation_running(),
        "F59: the close's twentieth update ends its task"
    );
    assert_eq!(
        task_after_frame(&phase),
        Some(ExitTask::WaitForClose),
        "F59: state 3 polled before that update"
    );
    assert!(phase.door_arrival.as_ref().unwrap().freezes_objects());

    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), Some(ExitTask::Unlock), "F60");
    assert!(!phase.door_arrival.as_ref().unwrap().freezes_objects());

    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), None, "F61: state 4 ends the task");
    assert_eq!(phase.player.position(), BELOW_DOOR);
    assert!(!phase.scene.door_drawn_for_test(), "the door is closed");
}

/// The door's own draws: the open frame from F1, then the close's
/// draws on its updates 1, 6, 11 and 16 (`overworld::door`'s timing).
#[test]
fn the_door_is_drawn_open_until_the_close_restores_the_map() {
    let mut phase = animated_door_arrival_phase(&[DOOR_METATILE]);
    let mut drawn = Vec::new();
    for frame in 1..=UNLOCK {
        phase.step(ButtonState::new());
        drawn.push((frame, phase.scene.door_drawn_for_test()));
    }
    for (frame, door_drawn) in drawn {
        assert_eq!(
            door_drawn,
            frame < CLOSE_START + 15,
            "F{frame}: the close restores the map on its sixteenth update"
        );
    }
}

/// A door metatile with no graphics still holds the exit: the close it asks
/// for starts no task, so state 3 finds it ended at once.
#[test]
fn a_door_without_graphics_closes_instantly() {
    let mut phase = animated_door_arrival_phase(&[]);
    run_frames(&mut phase, 1, CLOSE_START);
    assert_eq!(task_after_frame(&phase), Some(ExitTask::WaitForClose));
    assert!(!phase.scene.door_animation_running());
    assert!(!phase.scene.door_drawn_for_test());
    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), Some(ExitTask::Unlock), "F41");
    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), None, "F42");
    assert_eq!(phase.player.position(), BELOW_DOOR);
}

/// The sequence's frames read no input: a run holding every direction and
/// both fresh edges reaches each frame in the state the idle run does.
#[test]
fn input_during_the_sequence_is_ignored() {
    let mut idle = animated_door_arrival_phase(&[DOOR_METATILE]);
    let mut pressed = animated_door_arrival_phase(&[DOOR_METATILE]);
    for frame in 1..=UNLOCK {
        idle.step(ButtonState::new());
        let mut buttons = ButtonState::new();
        let held = if frame % 2 == 0 {
            Buttons::A | Buttons::START | Buttons::LEFT | Buttons::B
        } else {
            Buttons::UP | Buttons::SELECT
        };
        buttons.update(held);
        pressed.step(buttons);
        assert_eq!(
            (
                pressed.player.position(),
                pressed.player.facing(),
                pressed.player.in_transit(),
                task_after_frame(&pressed),
                pressed.dialog.is_some(),
                pressed.start_menu().is_some(),
            ),
            (
                idle.player.position(),
                idle.player.facing(),
                idle.player.in_transit(),
                task_after_frame(&idle),
                false,
                false,
            ),
            "F{frame}"
        );
    }
}

/// The first frame that reads input is `F62`: a held direction that is not the
/// facing turns first, because the held step left `runningState` at
/// `NOT_MOVING` (`field_player_avatar.c:353-379,587-595`); the facing's own
/// direction steps at once.
#[test]
fn the_frame_after_the_unlock_reads_input() {
    let mut stepping = animated_door_arrival_phase(&[DOOR_METATILE]);
    run_frames(&mut stepping, 1, UNLOCK);
    stepping.step(held(Buttons::DOWN));
    assert_eq!(stepping.player.position(), (BELOW_DOOR.0, BELOW_DOOR.1 + 1));

    let mut turning = animated_door_arrival_phase(&[DOOR_METATILE]);
    run_frames(&mut turning, 1, UNLOCK);
    turning.step(held(Buttons::RIGHT));
    assert_eq!(
        turning.player.position(),
        BELOW_DOOR,
        "the first frame turns"
    );
    assert_eq!(turning.player.facing(), Direction::East);
    assert!(!turning.player.in_transit());
}

/// No `tookStep` consumer sees the walk's landing: nothing is latched for a
/// later frame and no step is counted.
#[test]
fn the_held_step_latches_no_landing() {
    let mut phase = animated_door_arrival_phase(&[DOOR_METATILE]);
    let steps = phase.save1.game_stats.get(engine::save::GameStat::Steps);
    for frame in 1..=FIRST_INPUT {
        phase.step(ButtonState::new());
        assert!(phase.pending_landing.is_none(), "F{frame}");
        assert!(phase.pending_turn.is_none(), "F{frame}");
    }
    assert_eq!(
        phase.save1.game_stats.get(engine::save::GameStat::Steps),
        steps
    );
    assert_eq!(
        (i32::from(phase.save1.pos.x), i32::from(phase.save1.pos.y)),
        BELOW_DOOR
    );
}

/// A wanderer live on arrival draws nothing while the object events are
/// frozen, and its first delay on the frame state 3 unfreezes them.
#[test]
fn a_wanderer_draws_no_rng_until_the_unfreeze() {
    let mut phase = animated_door_arrival_phase(&[DOOR_METATILE]);
    let templates: &'static [assets::ObjectEvent] = Box::leak(Box::new([assets::ObjectEvent {
        local_id: 1,
        graphics_id: "OBJ_EVENT_GFX_BOY_1",
        x: 10,
        y: 17,
        elevation: 3,
        movement_type: assets::MovementType::WanderAround,
        movement_range_x: 2,
        movement_range_y: 2,
        trainer_type: assets::TrainerType::None,
        trainer_sight_or_berry_tree_id: "0",
        script: None,
        flag: "0",
    }]));
    phase.object_events = admitted_objects(templates, &phase.player, &phase.save1.event_data);
    assert_eq!(
        phase.object_events.iter().count(),
        1,
        "the wanderer is live"
    );
    phase.object_event_rng = Some(engine::rng::Rng::new(0));
    for frame in 1..UNFREEZE {
        phase.step(ButtonState::new());
        assert_eq!(
            super::test_support::object_event_stream_state(&phase),
            0,
            "F{frame}: a frozen object event draws nothing"
        );
    }
    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), Some(ExitTask::Unlock));
    assert_eq!(
        super::test_support::object_event_stream_state(&phase),
        24_691,
        "F60: the unfrozen wanderer draws its first delay, one LCG step from 0"
    );
    phase.step(ButtonState::new());
    assert_eq!(
        super::test_support::object_event_stream_state(&phase),
        24_691,
        "F61"
    );
}

const LITTLEROOT: assets::MapId = assets::MapId("MAP_LITTLEROOT_TOWN");

/// The production path end to end: the doormat's arrow warp lands on
/// Littleroot's real front door, whose exit then runs the table above. The
/// warp's own frame is `F0`; the town's two wanderers draw nothing from the
/// shared stream until `F60`, where upstream first runs them.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_front_door_warp_plays_the_exit_with_the_town_frozen() {
    let (door, behavior) = warp_tile_behavior(LITTLEROOT, 1);
    assert_eq!(door, (5, 8), "Littleroot's warp #1: the front door");
    assert_eq!(
        behavior,
        engine::overworld::metatile_behavior::MB_ANIMATED_DOOR
    );

    let mut phase = one_f_phase((8, 8), Direction::South);
    let before_warp = phase.rng.state();
    phase.step(held(Buttons::DOWN));
    assert_eq!(phase.map_id, LITTLEROOT, "F0 fires the warp");
    assert_eq!(phase.player.position(), (5, 8));
    assert_eq!(task_after_frame(&phase), Some(ExitTask::Hide), "F0");
    assert_eq!(
        phase.rng.state(),
        before_warp,
        "F0: the town's objects have not run, as upstream's map load runs none"
    );
    assert!(
        phase.object_events.iter().count() >= 2,
        "the town's wanderers are live on arrival"
    );

    for frame in 1..UNFREEZE {
        phase.step(held(Buttons::DOWN));
        assert_eq!(
            phase.rng.state(),
            before_warp,
            "F{frame}: the town is frozen"
        );
        assert_eq!(
            phase.player.position().0,
            5,
            "F{frame}: input steers nothing"
        );
    }
    phase.step(ButtonState::new());
    assert_ne!(phase.rng.state(), before_warp, "F60: the wanderers run");
    phase.step(ButtonState::new());
    assert_eq!(task_after_frame(&phase), None, "F61");
    assert_eq!(
        phase.player.position(),
        (5, 9),
        "one tile south of the door"
    );
    assert!(!phase.player.in_transit());
}

/// An arrival on a non-animated door runs no exit task: the player can step
/// on the first frame (`Task_ExitNonAnimDoor` is not modelled).
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_non_animated_door_arrival_runs_no_exit() {
    let mut phase = checkout_pack_phase();
    phase.warp_to(ONE_F, 2);
    assert_eq!(phase.player.position(), (8, 2));
    assert!(phase.door_arrival.is_none());
    phase.step(held(Buttons::DOWN));
    assert_eq!(phase.player.position(), (8, 3), "the first frame steps");
    assert!(phase.player.in_transit());
}

/// An arrival on a non-door tile, the doormat, runs no exit task either: the
/// first held direction turns the player and the second takes the warp.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_non_door_arrival_runs_no_exit() {
    let mut phase = one_f_phase((0, 0), Direction::South);
    phase.warp_to(ONE_F, 1);
    assert_eq!(phase.player.position(), (8, 8));
    assert!(phase.door_arrival.is_none());
    phase.step(held(Buttons::DOWN));
    assert_eq!(
        phase.player.facing(),
        Direction::South,
        "the first frame turns"
    );
    assert!(phase.door_arrival.is_none());
}

/// The fade-in holds the frame under its palette stage until the exit's
/// fade finishes, then the unstaged frame returns.
#[test]
fn the_fade_stages_the_frame_until_it_finishes() {
    let mut phase = animated_door_arrival_phase(&[DOOR_METATILE]);
    let unstaged =
        |phase: &OverworldPhase| phase.compose_frame_staged(rendering::PaletteStage::default());
    assert_ne!(
        *phase.compose_frame(),
        *unstaged(&phase),
        "F0 is still faded"
    );
    run_frames(&mut phase, 1, 2);
    assert_ne!(*phase.compose_frame(), *unstaged(&phase), "F2 is mid-fade");
    run_frames(&mut phase, 3, UNLOCK);
    assert_eq!(
        *phase.compose_frame(),
        *unstaged(&phase),
        "F61: the fade is done"
    );
}

/// Only an animated door starts an exit: a non-animated door and an ordinary
/// tile start none (their tasks are not modelled).
#[test]
fn only_an_animated_door_tile_begins_an_exit() {
    use engine::overworld::metatile_behavior::{MB_ANIMATED_DOOR, MB_NON_ANIMATED_DOOR};
    for (behavior, begins) in [(MB_ANIMATED_DOOR, true), (MB_NON_ANIMATED_DOOR, false)] {
        let scene = crate::overworld::test_support::synthetic_scene_with_special_tile(
            4,
            4,
            (1, 1),
            behavior,
        );
        assert_eq!(
            super::door_arrival::DoorArrival::begin(&scene, (1, 1)).is_some(),
            begins,
            "behavior {behavior}"
        );
        assert!(
            super::door_arrival::DoorArrival::begin(&scene, (2, 2)).is_none(),
            "an ordinary tile starts no exit"
        );
    }
}
