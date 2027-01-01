//! Random-facing object events (`MOVEMENT_TYPE_LOOK_AROUND`, `MOVEMENT_TYPE_FACE_DOWN_AND_RIGHT`)
//! driven by the production frame: [`OverworldPhase::step`] runs the live collection's
//! scheduler (`MovementType_LookAround`, `event_object_movement.c:2844-2892`;
//! `MovementType_FaceDownAndRight`, `:3434-3481`) after the frame's input, drawing on the
//! phase's field stream.
//!
//! Each placement runs alone in the phase, since the maps hold several random-facing objects
//! that legitimately interleave their draws.

use assets::{MapEventsTable, MapId, MovementType};
use engine::overworld::object_event::ObjectEventCollection;
use engine::overworld::{select_interaction_target, Direction, InteractionTarget, PlayerState};
use engine::rng::Rng;

use platform::Buttons;

use crate::flow::shared_rng_test_support::{advance_draws, FrameDraws};
use crate::flow::tests::held;

use super::fixed_facing_tests::{idle_frames, phase_over, stand_near, FLOOR_ELEVATION};
use super::test_support::{seed_before_frames, state_after_frames, FRAME_DRAWS};
use super::OverworldPhase;

const ROUTE_101: MapId = MapId("MAP_ROUTE101");

use MovementType::{FaceDownAndRight as FDR, LookAround as LA};

type Placements = &'static [(u8, MovementType)];

/// The checkpoint maps' random-facing placements (`LOOK_AROUND` in both 2F bedrooms, Route 101 and
/// Route 103; `FACE_DOWN_AND_RIGHT` on Route 103) as
/// `(local_id, movement type)`, read off `data/maps/*/map.json`. The bedrooms' ids 2 to 13 are
/// the decoration placeholders, hidden by `FLAG_DECORATION_*` until placed.
const CHECKPOINT_INVENTORY: [(&str, Placements); 4] = [
    (
        "MAP_LITTLEROOT_TOWN_BRENDANS_HOUSE_2F",
        &[
            (2, LA),
            (3, LA),
            (4, LA),
            (5, LA),
            (6, LA),
            (7, LA),
            (8, LA),
            (9, LA),
            (10, LA),
            (11, LA),
            (12, LA),
            (13, LA),
            (15, LA),
            (16, LA),
        ],
    ),
    (
        "MAP_LITTLEROOT_TOWN_MAYS_HOUSE_2F",
        &[
            (2, LA),
            (3, LA),
            (4, LA),
            (5, LA),
            (6, LA),
            (7, LA),
            (8, LA),
            (9, LA),
            (10, LA),
            (11, LA),
            (12, LA),
            (13, LA),
            (16, LA),
        ],
    ),
    ("MAP_ROUTE101", &[(1, LA), (3, LA), (5, LA)]),
    (
        "MAP_ROUTE103",
        &[(13, LA), (14, LA), (15, LA), (20, LA), (3, FDR)],
    ),
];

/// A phase running `local_id` alone over `map`'s real template, on a field stream seeded with
/// `seed`, with the player standing clear of its row and column.
fn lone_placement(map: &'static str, local_id: u8, seed: u32) -> OverworldPhase {
    let events = MapEventsTable::new().resolve(MapId(map)).unwrap();
    let mut phase = phase_over(MapId(map), events);
    let template = phase.object_events.get(local_id).unwrap().template();
    phase.object_events = ObjectEventCollection::from_templates(std::slice::from_ref(template));
    phase.rng = Rng::new(seed);
    stand_near(&mut phase, local_id);
    phase
}

fn facing(phase: &OverworldPhase, local_id: u8) -> Direction {
    phase.object_events.get(local_id).unwrap().state().facing()
}

/// The stream state after a fresh `seed` generator has presented one field frame per entry of
/// `callbacks`, each frame's callbacks drawing the stated count before the frame's own draw.
fn stream_after(seed: u32, callbacks: &[usize]) -> u32 {
    state_after_frames(seed, FRAME_DRAWS, &field_frames(callbacks))
}

/// One field frame per entry of `callbacks`, each drawing that many times in its callbacks.
fn field_frames(callbacks: &[usize]) -> Vec<FrameDraws> {
    callbacks.iter().map(|&n| FrameDraws::field(n)).collect()
}

/// The callback draws of `frames` field frames in which only the first and the last draw: a
/// placement's delay roll on frame 1, then (on the frame its delay runs out) `last` more.
fn delay_then_wait(frames: usize, last: usize) -> Vec<usize> {
    let mut draws = vec![0; frames];
    draws[0] += 1;
    if frames > 1 {
        draws[frames - 1] = last;
    }
    draws
}

/// The synthetic scene's uniform ground elevation, which every admitted object settles on.
const FIXTURE_GROUND_ELEVATION: u8 = 3;

fn assert_never_displaced(phase: &OverworldPhase, local_id: u8, what: &str) {
    let entry = phase.object_events.get(local_id).unwrap();
    let tile = (i32::from(entry.template().x), i32::from(entry.template().y));
    assert!(entry.is_active(), "{what}: admitted");
    assert_eq!(
        entry.state().position(),
        tile,
        "{what}: never leaves its tile"
    );
    assert_eq!(entry.state().previous_position(), tile, "{what}");
    // Settled elevation follows the fixture's terrain, not the authored one;
    // turning leaves both stored elevations as the first settle left them.
    assert_eq!(
        (
            entry.state().elevation(),
            entry.state().previous_elevation()
        ),
        (FIXTURE_GROUND_ELEVATION, FIXTURE_GROUND_ELEVATION),
        "{what}"
    );
    assert!(
        phase.dialog.is_none() && phase.sight_approach.is_none() && !phase.in_battle(),
        "{what}: the loop under test was not preempted"
    );
}

#[test]
fn the_inventory_matches_each_maps_authored_random_facing_placements() {
    for (map, placements) in CHECKPOINT_INVENTORY {
        let events = MapEventsTable::new().resolve(MapId(map)).unwrap();
        let mut authored: Vec<(u8, MovementType)> = events
            .object_events
            .iter()
            .filter(|e| matches!(e.movement_type, LA | FDR))
            .map(|e| (e.local_id, e.movement_type))
            .collect();
        let mut expected = placements.to_vec();
        authored.sort_by_key(|&(id, _)| id);
        expected.sort_by_key(|&(id, _)| id);
        assert_eq!(authored, expected, "{map}");
    }
}

#[test]
fn every_checkpoint_placement_follows_the_seeded_oracle_through_the_production_loop() {
    // Seed 0's first draw is 0: delay 32 on frame 1. The turn comes on frame 33, whose callbacks
    // draw a facing and a delay: the facing roll is 59774 with no frame draw (`& 3 = 2`, West;
    // `& 1 = 0`, South) and 25238 with one per frame (`& 3 = 2` and `& 1 = 0` as well).
    for (map, placements) in CHECKPOINT_INVENTORY {
        for &(local_id, movement_type) in placements {
            let what = format!("{map} local {local_id} {movement_type:?}");
            let mut phase = lone_placement(map, local_id, 0);

            idle_frames(&mut phase, 1);
            assert_eq!(phase.rng.state(), stream_after(0, &[1]), "{what}: frame 1");
            assert_eq!(facing(&phase, local_id), Direction::South, "{what}");

            idle_frames(&mut phase, 31);
            assert_eq!(
                phase.rng.state(),
                stream_after(0, &delay_then_wait(32, 0)),
                "{what}: frame 32 waits"
            );
            idle_frames(&mut phase, 1);
            assert_eq!(
                phase.rng.state(),
                stream_after(0, &delay_then_wait(33, 2)),
                "{what}: frame 33 turns"
            );
            let turned = match movement_type {
                LA => Direction::West,
                _ => Direction::South,
            };
            assert_eq!(facing(&phase, local_id), turned, "{what}");
            assert_never_displaced(&phase, local_id, &what);
        }
    }
}

#[test]
fn a_long_run_only_ever_turns_within_each_types_direction_set_and_never_moves() {
    for (map, placements) in CHECKPOINT_INVENTORY {
        for &(local_id, movement_type) in placements {
            let what = format!("{map} local {local_id} {movement_type:?}");
            let mut phase = lone_placement(map, local_id, 0x1234);
            let mut seen = Vec::new();
            for _ in 0..1200 {
                idle_frames(&mut phase, 1);
                let direction = facing(&phase, local_id);
                if !seen.contains(&direction) {
                    seen.push(direction);
                }
            }
            if movement_type == LA {
                assert!(seen.len() >= 3, "{what}: {seen:?}");
            } else {
                assert!(
                    seen.iter()
                        .all(|d| matches!(d, Direction::South | Direction::East)),
                    "{what}: {seen:?}"
                );
                assert_eq!(seen.len(), 2, "{what}: both of its facings occur");
            }
            assert_never_displaced(&phase, local_id, &what);
        }
    }
}

#[test]
fn a_facing_changed_by_the_scheduler_is_read_back_from_the_one_live_collection() {
    // Route 101's youngster: delay 128 on frame 1, then North on frame 129. The generator must
    // stand at one fixed state, one draw into seed 81, as frame 129 begins: its facing roll
    // (32497, `& 3 = 1`, North) and its delay roll then follow. Frame 1's roll (`% 4 = 3`,
    // delay 128) comes from whichever start reaches that state, with the per-frame draws included.
    let waiting = delay_then_wait(128, 0);
    let seed = seed_before_frames(advance_draws(81, 1), FRAME_DRAWS, &field_frames(&waiting));
    let mut phase = lone_placement("MAP_ROUTE101", 1, seed);
    idle_frames(&mut phase, 128);
    assert_eq!(facing(&phase, 1), Direction::South);
    assert_eq!(phase.rng.state(), advance_draws(81, 1));
    idle_frames(&mut phase, 1);
    assert_eq!(facing(&phase, 1), Direction::North);
    assert_eq!(
        phase.rng.state(),
        stream_after(seed, &delay_then_wait(129, 2))
    );
    assert_never_displaced(&phase, 1, "Route 101 youngster");
}

mod rendered {
    use super::*;
    use engine::event_data::EventData;

    const SPRITES: [&str; 1] = ["youngster"];
    const YOUNGSTER: (i32, i32) = (16, 8);

    /// Route 101's real youngster alone (the synthetic scene binds only people sheets, not the
    /// bag's) on a roomy scene, the player one tile south of him looking at him.
    fn route_101_beside_the_youngster(seed: u32) -> OverworldPhase {
        let route_101 = MapEventsTable::new().resolve(ROUTE_101).unwrap();
        let youngster = std::slice::from_ref(route_101.object_events.first().unwrap());
        assert_eq!(youngster[0].local_id, 1);
        let events: &'static assets::MapEvents = Box::leak(Box::new(assets::MapEvents {
            object_events: youngster,
            warp_events: &[],
            coord_events: &[],
            bg_events: &[],
            ..*route_101
        }));
        let mut phase = OverworldPhase::for_test(
            crate::overworld::test_support::synthetic_scene_with_events(100, 100, events, &SPRITES),
            ROUTE_101,
            PlayerState::new(
                (YOUNGSTER.0, YOUNGSTER.1 + 1),
                FLOOR_ELEVATION,
                Direction::North,
            ),
            None,
        );
        phase.rng = Rng::new(seed);
        phase
    }

    fn selected(phase: &OverworldPhase) -> Option<u8> {
        let runtime = phase
            .scene
            .runtime()
            .with_object_events(&phase.object_events);
        match select_interaction_target(&phase.player, &runtime, &EventData::new(), &[]) {
            Some(InteractionTarget::Object(object)) => Some(object.local_id),
            _ => None,
        }
    }

    /// Route 101's real youngster alone on a roomy scene, as a continue's loaded scene.
    fn youngster_scene() -> crate::overworld::OverworldScene {
        let route_101 = MapEventsTable::new().resolve(ROUTE_101).unwrap();
        let youngster = std::slice::from_ref(route_101.object_events.first().unwrap());
        let events: &'static assets::MapEvents = Box::leak(Box::new(assets::MapEvents {
            object_events: youngster,
            warp_events: &[],
            coord_events: &[],
            bg_events: &[],
            ..*route_101
        }));
        crate::overworld::test_support::synthetic_scene_with_events(100, 100, events, &SPRITES)
            .in_room_for_test(ROUTE_101)
    }

    #[test]
    fn a_scheduler_turned_facing_survives_save_and_ordinary_continue() {
        let mut phase = route_101_beside_the_youngster(0);
        assert_eq!(
            phase.object_events.get(1).unwrap().state().movement_type(),
            MovementType::LookAround
        );
        idle_frames(&mut phase, 1);
        assert_eq!(facing(&phase, 1), Direction::South, "the authored facing");
        // Seed 0 turns him West on frame 33.
        idle_frames(&mut phase, 32);
        assert_eq!(facing(&phase, 1), Direction::West);
        phase.copy_party_and_objects_to_save();
        phase.save1.pos.x = i16::try_from(phase.player.position().0).unwrap();
        phase.save1.pos.y = i16::try_from(phase.player.position().1).unwrap();

        let resumed = OverworldPhase::from_saved(
            youngster_scene(),
            ROUTE_101,
            phase.save1.clone(),
            phase.save2.clone(),
        );
        let youngster = resumed.object_events.get(1).unwrap();
        assert!(youngster.is_active(), "an active object is respawned");
        assert_eq!(youngster.state().position(), YOUNGSTER);
        assert_eq!(
            youngster.state().facing(),
            Direction::West,
            "upstream restores the saved objectEvents' facing on CONTINUE"
        );
    }

    /// The youngster after seed 0's frame-33 turn to the West, in a phase whose save1 holds the
    /// player's tile as a step leaves it.
    fn turned_west() -> OverworldPhase {
        let mut phase = route_101_beside_the_youngster(0);
        idle_frames(&mut phase, 1);
        assert_eq!(facing(&phase, 1), Direction::South, "the authored facing");
        idle_frames(&mut phase, 32);
        assert_eq!(facing(&phase, 1), Direction::West);
        phase.save1.pos.x = i16::try_from(phase.player.position().0).unwrap();
        phase.save1.pos.y = i16::try_from(phase.player.position().1).unwrap();
        phase
    }

    fn continued(
        block1: engine::save::SaveBlock1,
        block2: engine::save::SaveBlock2,
    ) -> OverworldPhase {
        OverworldPhase::from_saved(youngster_scene(), ROUTE_101, block1, block2)
    }

    #[test]
    fn a_turn_survives_the_real_save_file_and_a_resumed_frame() {
        let temp = crate::flow::tests::TempSave::new("npc-facing");
        let mut slot = temp.slot();
        let mut phase = turned_west();
        crate::flow::save_continue_support::save_from_the_start_menu(&mut phase, &mut slot);

        let loaded = slot.load();
        let objects = loaded
            .block1
            .npc_objects
            .as_ref()
            .expect("this build's snapshot");
        assert_eq!(objects.objects().len(), 1);
        assert_eq!(
            objects.objects()[0].facing_direction,
            Direction::West.to_dir_id()
        );

        let mut resumed = continued(loaded.block1, loaded.block2);
        assert_eq!(
            facing(&resumed, 1),
            Direction::West,
            "before any resumed frame"
        );
        assert!(resumed.object_events.get(1).unwrap().is_active());
        idle_frames(&mut resumed, 1);
        assert_eq!(facing(&resumed, 1), Direction::West);
        assert_eq!(
            resumed.object_events.get(1).unwrap().state().position(),
            YOUNGSTER
        );
    }

    #[test]
    fn a_save_without_a_snapshot_seeds_the_templates_as_before() {
        let mut phase = turned_west();
        phase.copy_party_and_objects_to_save();
        phase.save1.npc_objects = None;

        let resumed = continued(phase.save1.clone(), phase.save2.clone());

        let youngster = resumed.object_events.get(1).unwrap();
        assert_eq!(youngster.state().facing(), Direction::South);
        assert!(
            youngster.is_active(),
            "admitted at map load, as a fresh entry is"
        );
    }

    #[test]
    fn a_snapshot_of_another_map_is_not_applied() {
        let mut phase = turned_west();
        phase.copy_party_and_objects_to_save();
        let objects = phase.save1.npc_objects.as_ref().unwrap();
        phase.save1.npc_objects = engine::save::SavedNpcObjects::new(
            objects.map_group(),
            objects.map_num() + 1,
            objects.objects().to_vec(),
        );

        let resumed = continued(phase.save1.clone(), phase.save2.clone());

        assert_eq!(facing(&resumed, 1), Direction::South);
    }

    #[test]
    fn a_snapshot_with_an_unreadable_record_is_refused_whole() {
        let mut phase = turned_west();
        phase.copy_party_and_objects_to_save();
        let objects = phase.save1.npc_objects.as_ref().unwrap();
        let mut unreadable = objects.objects()[0];
        unreadable.movement_type = 0xFF;
        phase.save1.npc_objects = engine::save::SavedNpcObjects::new(
            objects.map_group(),
            objects.map_num(),
            vec![unreadable],
        );

        let resumed = continued(phase.save1.clone(), phase.save2.clone());

        let youngster = resumed.object_events.get(1).unwrap();
        assert!(
            youngster.is_active(),
            "the templates are seeded and admitted instead"
        );
        assert_eq!(youngster.state().facing(), Direction::South);
    }

    #[test]
    fn a_continue_puts_each_object_back_in_its_saved_slot_and_saves_it_there_again() {
        let mut phase = turned_west();
        phase.copy_party_and_objects_to_save();
        let objects = phase.save1.npc_objects.as_ref().unwrap();
        let moved = engine::save::SavedNpcObject {
            object_slot: 4,
            direction_sequence_index: 1,
            ..objects.objects()[0]
        };
        phase.save1.npc_objects =
            engine::save::SavedNpcObjects::new(objects.map_group(), objects.map_num(), vec![moved]);

        let mut resumed = continued(phase.save1.clone(), phase.save2.clone());

        assert_eq!(resumed.object_events.get(1).unwrap().object_slot(), Some(4));
        resumed.copy_party_and_objects_to_save();
        assert_eq!(
            resumed.save1.npc_objects.as_ref().unwrap().objects(),
            [moved]
        );
    }

    /// The range the first saved object of `phase` carries when it is saved again.
    fn resaved_range(phase: &OverworldPhase) -> Option<(u8, u8)> {
        phase.object_events.saved_objects()[0].state.range
    }

    #[test]
    fn a_continue_keeps_the_range_a_save_recorded_instead_of_the_templates() {
        let mut phase = turned_west();
        phase.copy_party_and_objects_to_save();
        let objects = phase.save1.npc_objects.as_ref().unwrap();
        let recorded = objects.objects()[0];
        assert!(
            recorded.range.is_some(),
            "a save records the admitted range"
        );
        let live = engine::save::SavedNpcObject {
            range: Some((4, 5)),
            ..recorded
        };
        phase.save1.npc_objects =
            engine::save::SavedNpcObjects::new(objects.map_group(), objects.map_num(), vec![live]);

        let resumed = continued(phase.save1.clone(), phase.save2.clone());

        assert_eq!(resaved_range(&resumed), Some((4, 5)));
    }

    #[test]
    fn a_save_without_a_recorded_range_still_continues_with_the_templates_range() {
        let mut phase = turned_west();
        phase.copy_party_and_objects_to_save();
        let templates_range = resaved_range(&phase);
        let objects = phase.save1.npc_objects.as_ref().unwrap();
        let legacy = engine::save::SavedNpcObject {
            range: None,
            ..objects.objects()[0]
        };
        phase.save1.npc_objects = engine::save::SavedNpcObjects::new(
            objects.map_group(),
            objects.map_num(),
            vec![legacy],
        );

        let resumed = continued(phase.save1.clone(), phase.save2.clone());

        assert_eq!(facing(&resumed, 1), Direction::West, "the snapshot applies");
        assert_eq!(resaved_range(&resumed), templates_range);
    }

    #[test]
    fn a_recorded_range_survives_the_real_save_file() {
        let temp = crate::flow::tests::TempSave::new("npc-range");
        let mut slot = temp.slot();
        let mut phase = turned_west();
        crate::flow::save_continue_support::save_from_the_start_menu(&mut phase, &mut slot);
        let live = resaved_range(&phase);
        assert!(live.is_some());

        let loaded = slot.load();
        let objects = loaded.block1.npc_objects.as_ref().expect("a snapshot");
        assert_eq!(objects.objects()[0].range, live);
    }

    #[test]
    fn an_empty_snapshot_respawns_nothing_until_the_player_moves() {
        let mut phase = turned_west();
        assert!(phase.object_events.remove_by_local_id(1));
        phase.copy_party_and_objects_to_save();
        assert!(phase
            .save1
            .npc_objects
            .as_ref()
            .unwrap()
            .objects()
            .is_empty());

        let resumed = continued(phase.save1.clone(), phase.save2.clone());

        assert!(
            !resumed.object_events.get(1).unwrap().is_active(),
            "no object was active at save time"
        );
    }

    #[test]
    fn turns_change_facing_but_leave_the_interaction_target_and_the_composed_frame_alone() {
        let mut phase = route_101_beside_the_youngster(0);
        idle_frames(&mut phase, 1);
        let first_frame = phase.compose_frame();
        assert_eq!(facing(&phase, 1), Direction::South);
        assert_eq!(selected(&phase), Some(1));

        // Seed 0 turns him West on frame 33.
        idle_frames(&mut phase, 32);
        assert_eq!(facing(&phase, 1), Direction::West);
        assert_eq!(
            selected(&phase),
            Some(1),
            "still where the player is facing"
        );
        assert!(
            phase.compose_frame() == first_frame,
            "a turn on the spot repaints the same placement"
        );
        assert_never_displaced(&phase, 1, "Route 101 youngster");
    }

    #[test]
    fn a_scheduler_turn_repaints_the_live_objects_new_facing_frame() {
        let route_101 = MapEventsTable::new().resolve(ROUTE_101).unwrap();
        let youngster = std::slice::from_ref(route_101.object_events.first().unwrap());
        let events: &'static assets::MapEvents = Box::leak(Box::new(assets::MapEvents {
            object_events: youngster,
            warp_events: &[],
            coord_events: &[],
            bg_events: &[],
            ..*route_101
        }));
        let mut phase = OverworldPhase::for_test(
            crate::overworld::test_support::synthetic_scene_with_events_and_distinct_side_frame(
                100, 100, events, &SPRITES,
            ),
            ROUTE_101,
            PlayerState::new(
                (YOUNGSTER.0, YOUNGSTER.1 + 1),
                FLOOR_ELEVATION,
                Direction::North,
            ),
            None,
        );
        phase.rng = Rng::new(0);
        idle_frames(&mut phase, 1);
        let south_frame = phase.compose_frame();
        assert_eq!(facing(&phase, 1), Direction::South);
        idle_frames(&mut phase, 32);
        assert_eq!(facing(&phase, 1), Direction::West);
        assert!(
            phase.compose_frame() != south_frame,
            "the production frame paints the live object's new facing"
        );
        assert_never_displaced(&phase, 1, "Route 101 youngster");
    }

    #[test]
    fn a_displaced_object_is_not_found_and_does_paint_elsewhere() {
        let mut phase = route_101_beside_the_youngster(0);
        idle_frames(&mut phase, 1);
        let first_frame = phase.compose_frame();

        phase
            .object_events
            .get_mut(1)
            .unwrap()
            .state_mut()
            .walk(Direction::East);
        assert_eq!(selected(&phase), None);
        assert!(
            phase.compose_frame() != first_frame,
            "the control: a one-tile walk is visible in the same frame"
        );
    }
}

mod running_nearby {
    use super::*;

    const DAISY: u8 = 3;
    const FLAG_SYS_B_DASH: u16 = 0x8C0;

    /// Daisy (`MOVEMENT_TYPE_FACE_DOWN_AND_RIGHT`, a Normal trainer of sight range 3, at
    /// (71, 11)) after her first frame, with the shoes and the player four tiles east of her
    /// and two south, off her row and column so no cone reaches.
    fn daisy_waiting() -> OverworldPhase {
        let mut phase = lone_placement("MAP_ROUTE103", DAISY, 0);
        phase.save1.event_data.flag_set(FLAG_SYS_B_DASH).unwrap();
        phase.player = PlayerState::new((75, 13), FLOOR_ELEVATION, Direction::West);
        idle_frames(&mut phase, 1);
        assert_eq!(phase.rng.state(), stream_after(0, &[1]));
        phase
    }

    #[test]
    fn a_run_into_range_turns_her_early_toward_the_player_without_a_facing_draw() {
        let mut phase = daisy_waiting();
        phase.step(held(Buttons::B | Buttons::LEFT));
        assert_eq!(phase.player.position(), (74, 13));
        assert!(phase.player.dashing());

        // Offset (3, 2): the horizontal axis dominates, East. The wake draws only the next delay.
        assert_eq!(facing(&phase, DAISY), Direction::East);
        assert_eq!(phase.rng.state(), stream_after(0, &[1, 1]));
        assert_never_displaced(&phase, DAISY, "Daisy");
    }

    #[test]
    fn a_walk_into_the_same_range_leaves_her_waiting_out_her_delay() {
        let mut phase = daisy_waiting();
        phase.step(held(Buttons::LEFT));
        assert_eq!(phase.player.position(), (74, 13));
        assert!(!phase.player.dashing());

        assert_eq!(facing(&phase, DAISY), Direction::South);
        assert_eq!(phase.rng.state(), stream_after(0, &[1, 0]));
    }

    #[test]
    fn a_run_outside_the_range_square_does_not_wake_her() {
        let mut phase = daisy_waiting();
        phase.player = PlayerState::new((76, 13), FLOOR_ELEVATION, Direction::West);
        phase.step(held(Buttons::B | Buttons::LEFT));
        assert_eq!(phase.player.position(), (75, 13));
        assert!(phase.player.dashing());

        assert_eq!(facing(&phase, DAISY), Direction::South);
        assert_eq!(phase.rng.state(), stream_after(0, &[1, 0]));
    }
}
