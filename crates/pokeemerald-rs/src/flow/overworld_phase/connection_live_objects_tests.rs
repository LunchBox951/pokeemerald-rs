//! A seamless connection crossing keeps the departed visit's in-view live object events and
//! shifts them into the entered map's coordinates (`UpdateObjectEventCoordsForCameraUpdate`,
//! `RemoveObjectEventIfOutsideView`, `src/event_object_movement.c:1699-1713,2167-2189`), instead
//! of replacing the whole collection with the entered map's fresh templates.

use super::connections::MapConnections;
use super::tall_grass_tests::{
    grass_entries, route_101_phase_crossing_into_oldale,
    route_101_phase_crossing_into_oldale_with_grass, shown_image, LANDING_X, OLDALE_TOWN,
    ROUTE_101,
};
use super::test_support::*;
use super::OverworldPhase;
use assets::{MovementType, ObjectEvent, TrainerType};
use engine::overworld::collision::Collision;
use engine::overworld::metatile_behavior::MB_TALL_GRASS;
use engine::overworld::object_event::tile_is_in_view;
use engine::overworld::object_event::{LiveObjectEvent, ObjectEventCollection};
use engine::overworld::{Direction, StepOutcome, TURN_IN_PLACE_FRAMES, WALK_FRAMES_PER_TILE};
use platform::{ButtonState, Buttons};

/// Oldale's south edge is 20 tiles below Route 101's north edge in the entered map's coordinates.
const SHIFT: (i32, i32) = (0, 20);

fn npc(local_id: u8, x: i16, y: i16) -> ObjectEvent {
    ObjectEvent {
        local_id,
        graphics_id: "OBJ_EVENT_GFX_YOUNGSTER",
        x,
        y,
        elevation: 3,
        movement_type: MovementType::FaceDown,
        movement_range_x: 0,
        movement_range_y: 0,
        trainer_type: TrainerType::None,
        trainer_sight_or_berry_tree_id: "0",
        script: Some(assets::ScriptRef::new("SomeScript")),
        flag: "0",
    }
}

fn idle(phase: &mut OverworldPhase, frames: usize) {
    for _ in 0..frames {
        phase.step(ButtonState::new());
    }
}

/// A phase at rest on Route 101's north edge whose live collection holds `npcs`, each admitted.
fn route_101_with_live_npcs(
    npcs: Vec<ObjectEvent>,
) -> (OverworldPhase, &'static [ObjectEvent], std::path::PathBuf) {
    route_101_with_live_npcs_on_grass(npcs, &[])
}

/// [`route_101_with_live_npcs`] whose pack has tall grass on Route 101's `grass` cells.
fn route_101_with_live_npcs_on_grass(
    npcs: Vec<ObjectEvent>,
    grass: &[(u16, u16)],
) -> (OverworldPhase, &'static [ObjectEvent], std::path::PathBuf) {
    let (mut phase, path) = route_101_phase_crossing_into_oldale_with_grass(
        engine::overworld::metatile_behavior::MB_NORMAL,
        grass,
    );
    let templates: &'static [ObjectEvent] = Box::leak(npcs.into_boxed_slice());
    phase.object_events = ObjectEventCollection::from_templates(templates);
    idle(&mut phase, 1);
    assert_eq!(phase.map_id, ROUTE_101);
    assert_eq!(phase.player.position(), (LANDING_X, 0));
    for template in templates {
        assert!(
            entry_of(&phase, template).is_active(),
            "fixture precondition: the departed visit's {} is admitted",
            template.local_id
        );
    }
    (phase, templates, path)
}

/// The live entry seeded from exactly `template`.
fn entry_of<'p>(phase: &'p OverworldPhase, template: &'static ObjectEvent) -> &'p LiveObjectEvent {
    phase
        .object_events
        .iter()
        .find(|entry| std::ptr::eq(entry.template(), template))
        .expect("the entry is retained")
}

fn has_entry(phase: &OverworldPhase, template: &'static ObjectEvent) -> bool {
    phase
        .object_events
        .iter()
        .any(|entry| std::ptr::eq(entry.template(), template))
}

fn cross_north(phase: &mut OverworldPhase) {
    phase.step(held(Buttons::UP));
    assert_eq!(phase.map_id, OLDALE_TOWN, "the crossing rebound the scene");
}

/// The issue's failure: the crossing replaced the collection with Oldale's fresh templates, so a
/// Route 101 NPC still in view vanished instead of being shifted into Oldale's coordinates.
#[test]
fn a_crossing_keeps_an_in_view_npc_at_its_translated_tile() {
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![npc(9, 13, 4)]);
    cross_north(&mut phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert!(
        has_entry(&phase, &templates[0]),
        "the in-view Route 101 NPC survives the crossing"
    );
    let entry = entry_of(&phase, &templates[0]);
    assert!(entry.is_active());
    assert_eq!(
        entry.state().position(),
        (13 + SHIFT.0, 4 + SHIFT.1),
        "its current tile is expressed in Oldale's coordinates"
    );
    assert_eq!(entry.carried_from(), Some(ROUTE_101));
}

/// Continue seeds a fresh, unadmitted collection and returns control without a frame of
/// admission; a crossing on the very first input frame must still carry the in-view NPC that
/// upstream's map load already spawned (`overworld.c:2163`).
#[test]
fn a_crossing_on_the_first_frame_after_continue_keeps_the_in_view_npc() {
    let (mut phase, path) =
        route_101_phase_crossing_into_oldale(engine::overworld::metatile_behavior::MB_NORMAL);
    let templates: &'static [ObjectEvent] = Box::leak(vec![npc(9, 13, 4)].into_boxed_slice());
    // Exactly what `from_saved` installs: `connections::seed_object_events`.
    phase.object_events = ObjectEventCollection::from_templates(templates);
    cross_north(&mut phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert!(
        has_entry(&phase, &templates[0]),
        "the in-view Route 101 NPC survives an immediate post-Continue crossing"
    );
}

/// Admission before the first input must not also advance the NPC's callback: a looking-around
/// NPC seeded with `Rng::new(0)` loads delay 32 on frame 1, holds through frame 32 and turns on
/// frame 33 (`MovementType_LookAround`, `event_object_movement.c:2844-2892`).
#[test]
fn admitting_the_initial_map_before_input_runs_each_callback_once_per_frame() {
    let (mut phase, path) =
        route_101_phase_crossing_into_oldale(engine::overworld::metatile_behavior::MB_NORMAL);
    let templates: &'static [ObjectEvent] = Box::leak(
        vec![ObjectEvent {
            movement_type: MovementType::LookAround,
            ..npc(9, 13, 4)
        }]
        .into_boxed_slice(),
    );
    phase.object_events = ObjectEventCollection::from_templates(templates);
    let mut phase = phase.with_private_object_event_rng();
    let facing = |phase: &OverworldPhase| entry_of(phase, &templates[0]).state().facing();

    idle(&mut phase, 32);
    assert_eq!(facing(&phase), Direction::South, "still holding the delay");
    idle(&mut phase, 1);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(facing(&phase), Direction::West, "turned on frame 33");
}

/// `UpdateObjectEventCoordsForCameraUpdate` shifts current, initial, and previous coordinates
/// alike (`event_object_movement.c:2167-2189`).
#[test]
fn a_survivor_keeps_its_previous_tile_translated_with_its_current_one() {
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![npc(9, 13, 4)]);
    phase
        .object_events
        .find_mut(None, 9)
        .unwrap()
        .state_mut()
        .walk(Direction::South);
    cross_north(&mut phase);
    std::fs::remove_file(path).expect("scratch pack");
    let state = entry_of(&phase, &templates[0]).state();
    assert_eq!(state.position(), (13, 25));
    assert_eq!(state.previous_position(), (13, 24));
    assert_eq!(state.template_position(), (13, 24));
    assert_eq!(state.facing(), Direction::South);
}

/// The step that crosses also moves the player one tile north, which carries the nine-row-deep
/// south edge of the spawn window past an NPC standing on it (`RemoveObjectEventIfOutsideView`,
/// `event_object_movement.c:1699-1713`).
#[test]
fn a_crossing_removes_an_npc_the_entered_view_no_longer_reaches() {
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![npc(8, 13, 8), npc(9, 13, 9)]);
    cross_north(&mut phase);
    idle(&mut phase, 20);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(phase.player.position(), (LANDING_X, 19));
    assert!(
        has_entry(&phase, &templates[0]),
        "nine rows below the entered player is still in view"
    );
    assert!(
        !has_entry(&phase, &templates[1]),
        "ten rows below the entered player is outside the view and is removed"
    );
}

/// An entry the departed visit never admitted has no upstream object to carry.
#[test]
fn an_npc_the_departed_visit_never_admitted_is_not_carried() {
    let (mut phase, path) =
        route_101_phase_crossing_into_oldale(engine::overworld::metatile_behavior::MB_NORMAL);
    let templates: &'static [ObjectEvent] = Box::leak(vec![npc(9, 13, 15)].into_boxed_slice());
    phase.object_events = ObjectEventCollection::from_templates(templates);
    idle(&mut phase, 1);
    assert!(
        !entry_of(&phase, &templates[0]).is_active(),
        "outside the window"
    );
    cross_north(&mut phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert!(!has_entry(&phase, &templates[0]));
}

/// A failed rebind returns before anything is assigned, so the departed collection is the one the
/// next frame sees.
#[test]
fn a_refused_crossing_leaves_the_departed_collection_untouched() {
    let (mut phase, templates, path) =
        route_101_with_live_npcs(vec![npc(9, 13, 4), npc(10, 13, 6)]);
    phase
        .object_events
        .find_mut(None, 10)
        .unwrap()
        .state_mut()
        .walk(Direction::East);
    let before: Vec<_> = phase
        .object_events
        .iter()
        .map(|entry| (*entry.state(), entry.is_active(), entry.carried_from()))
        .collect();
    phase.pack_source = crate::pack_source::PackSource::Explicit(
        std::path::Path::new("/nonexistent/issue-2669-refused-crossing.pack").into(),
    );

    assert!(!phase.cross_connection(OLDALE_TOWN, (LANDING_X, 19), SHIFT));
    std::fs::remove_file(path).expect("scratch pack");

    assert_eq!(phase.map_id, ROUTE_101);
    let after: Vec<_> = phase
        .object_events
        .iter()
        .map(|entry| (*entry.state(), entry.is_active(), entry.carried_from()))
        .collect();
    assert_eq!(after, before);
    assert!(templates.iter().all(|template| has_entry(&phase, template)));
}

/// The entered map's own templates are neither carried nor admitted by the crossing; the
/// scheduler admits those the view reaches once it runs.
#[test]
fn a_crossing_admits_none_of_the_entered_maps_own_events() {
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![npc(9, 13, 4)]);
    // The crossing step's own frame also runs the scheduler, so rebind by hand to look at the
    // collection the crossing itself builds.
    phase.player = engine::overworld::PlayerState::new((LANDING_X, 19), 3, Direction::North);
    assert!(phase.cross_connection(OLDALE_TOWN, (LANDING_X, 19), SHIFT));
    std::fs::remove_file(path).expect("scratch pack");

    let entered = phase.scene.map_events().object_events;
    assert!(!entered.is_empty(), "Oldale declares object events");
    let own = |entry: &&LiveObjectEvent| {
        entered
            .iter()
            .any(|template| std::ptr::eq(entry.template(), template))
    };
    assert_eq!(
        phase.object_events.iter().filter(own).count(),
        entered.len()
    );
    for entry in phase.object_events.iter().filter(own) {
        assert_eq!(entry.carried_from(), None);
        assert!(!entry.is_active(), "{}", entry.template().local_id);
    }
    assert_eq!(
        phase
            .object_events
            .iter()
            .filter(|entry| entry.carried_from().is_some())
            .map(|entry| std::ptr::eq(entry.template(), &raw const templates[0]))
            .collect::<Vec<_>>(),
        vec![true],
        "the only carried entry is the Route 101 NPC"
    );

    // The scheduler's first frame admits exactly the events the view reaches.
    idle(&mut phase, 1);
    let expected: Vec<u8> = entered
        .iter()
        .filter(|event| {
            tile_is_in_view(
                (i32::from(event.x), i32::from(event.y)),
                phase.player.position(),
            ) && engine::overworld::object_event::object_event_is_visible(
                event,
                &phase.save1.event_data,
            )
        })
        .map(|event| event.local_id)
        .collect();
    assert!(
        !expected.is_empty(),
        "fixture: the view reaches Oldale's events"
    );
    let admitted: Vec<u8> = phase
        .object_events
        .iter()
        .filter(own)
        .filter(|entry| entry.is_active())
        .map(|entry| entry.template().local_id)
        .collect();
    assert_eq!(admitted, expected);
}

/// A press at a carried NPC addresses that NPC, though the entered map declares the same local id.
#[test]
fn an_interaction_with_a_carried_npc_turns_it_and_not_the_entered_maps_namesake() {
    const MOM_SCRIPT: &str = "PlayersHouse_1F_EventScript_Mom";
    let mut mom = npc(1, 13, 1);
    mom.script = Some(assets::ScriptRef::new(MOM_SCRIPT));
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![mom]);
    cross_north(&mut phase);
    idle(&mut phase, 20);
    std::fs::remove_file(path).expect("scratch pack");
    // It steps up beside the player, who turns to it.
    phase
        .object_events
        .find_mut(Some(ROUTE_101), 1)
        .unwrap()
        .state_mut()
        .walk(Direction::North);
    phase.player.face(Direction::South);
    let namesake = phase.object_events.get(1).unwrap();
    assert_eq!(
        namesake.carried_from(),
        None,
        "fixture: Oldale declares local id 1"
    );
    let namesake_facing = namesake.state().facing();
    assert_ne!(
        namesake_facing,
        Direction::North,
        "fixture: the turn is observable"
    );

    let runtime = phase
        .scene
        .runtime()
        .with_object_events(&phase.object_events);
    let outcome = phase.interaction_tokens_this_frame(pressed(Buttons::A), &runtime);
    let Some(super::interaction::InteractionOutcome::Dialog(script)) = outcome else {
        panic!("the A press on the carried NPC opens its dialog, got {outcome:?}");
    };
    // Only the `faceplayer` turn is under test, not whether the message loads.
    let _ = phase.start_script_dialog(script);

    let carried = entry_of(&phase, &templates[0]);
    assert_eq!(carried.state().position(), (13, 20));
    assert_eq!(
        carried.state().facing(),
        Direction::North,
        "the carried NPC faces the player, who faces south"
    );
    assert_eq!(
        phase.object_events.get(1).unwrap().state().facing(),
        namesake_facing
    );
}

/// A carried Route 101 youngster, a sheet Oldale's templates never name, is bound by the entered
/// scene and drawn: the crossing must not turn a visible NPC into a solid, invisible one.
#[test]
fn a_carried_npc_whose_sheet_the_entered_map_lacks_is_still_drawn() {
    let mut youngster = npc(1, 15, 3);
    youngster.flag = "FLAG_HIDE_ROUTE_101_BIRCH_ZIGZAGOON_BATTLE";
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![youngster]);
    cross_north(&mut phase);
    std::fs::remove_file(path).expect("scratch pack");
    let entry = entry_of(&phase, &templates[0]);
    assert!(entry.is_active(), "carried and active");
    assert!(tile_is_in_view(
        entry.state().position(),
        phase.player.position()
    ));

    let shown = phase.scene.compose_live(
        &phase.player,
        &phase.save1.event_data,
        phase.tick,
        &phase.object_events,
        rendering::PaletteStage::default(),
    );
    // The hide flag is read at admission, not at draw time, so the frame without the NPC is the
    // one drawn with it walked out of the view; every other object stays where it is.
    let carried_from = entry.carried_from();
    let mut elsewhere = phase.object_events.clone();
    let moved = elsewhere
        .find_mut(carried_from, templates[0].local_id)
        .expect("the carried entry");
    for _ in 0..32 {
        moved.state_mut().walk(Direction::East);
    }
    assert!(!tile_is_in_view(
        moved.state().position(),
        phase.player.position()
    ));
    let absent = phase.scene.compose_live(
        &phase.player,
        &phase.save1.event_data,
        phase.tick,
        &elsewhere,
        rendering::PaletteStage::default(),
    );
    assert!(
        shown.pixels() != absent.pixels(),
        "the carried NPC contributes pixels to the frame"
    );
    assert!(
        phase.scene.binds_sprite("OBJ_EVENT_GFX_YOUNGSTER"),
        "the entered scene binds the carried NPC's sheet"
    );
}

/// SAVE copies every active object, including one carried in across the connection, and an
/// ordinary continue puts it back beside the entered map's own, drawn from the carried sheet
/// (`SaveObjectEvents`, `load_save.c:180-186`; `SpawnObjectEventsOnReturnToField`,
/// `event_object_movement.c:1715-1726`).
#[test]
fn a_carried_npc_survives_save_and_continue_active_at_its_tile_and_drawn() {
    let mut youngster = npc(1, 15, 3);
    youngster.flag = "FLAG_HIDE_ROUTE_101_BIRCH_ZIGZAGOON_BATTLE";
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![youngster]);
    cross_north(&mut phase);
    let before = *entry_of(&phase, &templates[0]);
    assert_eq!(before.carried_from(), Some(ROUTE_101));
    assert!(before.is_active());

    phase.copy_party_and_objects_to_save();
    phase.save1.pos.x = i16::try_from(phase.player.position().0).unwrap();
    phase.save1.pos.y = i16::try_from(phase.player.position().1).unwrap();
    assert_eq!(
        super::saved_map_id(phase.save1.location),
        Some(OLDALE_TOWN),
        "the crossing saved the entered map as the location"
    );
    let leaked: &'static std::path::Path = Box::leak(path.clone().into_boxed_path());
    let resumed = OverworldPhase::continue_saved_game(
        crate::pack_source::PackSource::Test(leaked),
        phase.save1.clone(),
        phase.save2.clone(),
    )
    .expect("an ordinary continue of the entered map");
    std::fs::remove_file(path).expect("scratch pack");

    let entry = resumed
        .object_events
        .find(Some(ROUTE_101), 1)
        .expect("the carried NPC is restored beside Oldale's own objects");
    assert!(entry.is_active());
    assert_eq!(entry.state().position(), before.state().position());
    assert_eq!(
        entry.state().previous_position(),
        before.state().previous_position()
    );
    assert_eq!(entry.state().facing(), before.state().facing());
    assert_eq!(entry.carried_from(), Some(ROUTE_101));
    assert_eq!(
        resumed
            .object_events
            .object_events_at(
                before.state().position().0,
                before.state().position().1,
                before.state().elevation()
            )
            .count(),
        1,
        "solid at its tile before any frame"
    );
    assert!(
        resumed.scene.binds_sprite("OBJ_EVENT_GFX_YOUNGSTER"),
        "the continued scene binds the carried NPC's sheet"
    );

    let compose = |phase: &OverworldPhase, objects: &ObjectEventCollection| {
        phase.scene.compose_live(
            &phase.player,
            &phase.save1.event_data,
            0,
            objects,
            rendering::PaletteStage::default(),
        )
    };
    let shown = compose(&resumed, &resumed.object_events);
    let mut elsewhere = resumed.object_events.clone();
    let moved = elsewhere
        .find_mut(Some(ROUTE_101), 1)
        .expect("the carried entry");
    for _ in 0..32 {
        moved.state_mut().walk(Direction::East);
    }
    assert!(!tile_is_in_view(
        moved.state().position(),
        resumed.player.position()
    ));
    assert!(
        shown.pixels() != compose(&resumed, &elsewhere).pixels(),
        "the carried NPC contributes pixels to the continued frame"
    );
}

/// A carried record whose object its map does not declare refuses the whole snapshot: the
/// continue seeds the entered map's templates rather than resume with the NPC silently gone.
#[test]
fn a_carried_record_naming_no_object_refuses_the_snapshot_and_seeds_the_templates() {
    let (mut phase, _templates, path) = route_101_with_live_npcs(vec![npc(1, 15, 3)]);
    cross_north(&mut phase);
    phase.copy_party_and_objects_to_save();
    let saved = phase.save1.npc_objects.as_ref().expect("a snapshot");
    let mut unresolvable = saved.objects()[0];
    assert_eq!(unresolvable.local_id, 1);
    unresolvable.local_id = 250;
    phase.save1.npc_objects =
        engine::save::SavedNpcObjects::new(saved.map_group(), saved.map_num(), vec![unresolvable]);
    let leaked: &'static std::path::Path = Box::leak(path.clone().into_boxed_path());
    let resumed = OverworldPhase::continue_saved_game(
        crate::pack_source::PackSource::Test(leaked),
        phase.save1.clone(),
        phase.save2.clone(),
    )
    .expect("the continue still lands");
    std::fs::remove_file(path).expect("scratch pack");

    assert!(resumed
        .object_events
        .iter()
        .all(|entry| entry.carried_from().is_none()));
    assert_eq!(
        resumed.object_events.iter().count(),
        assets::MapEventsTable::new()
            .resolve(OLDALE_TOWN)
            .unwrap()
            .object_events
            .len(),
        "Oldale's own templates, seeded"
    );
}

/// The ground Route 101's synthetic layout stands the NPCs on.
const GROUND: u8 = 3;

/// [`route_101_with_live_npcs`] over a departed scene that has tall grass on `grass`, whose
/// admitted NPCs have each had their spawn-time ground-effect pass.
fn route_101_with_npcs_on_grass(
    npcs: Vec<ObjectEvent>,
    grass: &[(u16, u16)],
) -> (OverworldPhase, &'static [ObjectEvent], std::path::PathBuf) {
    let (mut phase, templates, path) = route_101_with_live_npcs_on_grass(npcs, grass);
    let specials: Vec<_> = grass
        .iter()
        .map(|&tile| (tile, MB_TALL_GRASS, GROUND))
        .collect();
    phase.scene =
        crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites(20, 20, &specials)
            .in_room_for_test(ROUTE_101);
    idle(&mut phase, 1);
    (phase, templates, path)
}

/// The live effect count, and the image the one drawn effect shows (`None` unless exactly one is
/// drawn).
fn effects(phase: &OverworldPhase) -> (usize, Option<u16>) {
    (
        phase.scene.tall_grass_effect_count(),
        (grass_entries(phase).len() == 1).then(|| shown_image(phase)),
    )
}

/// Removing a despawned carried entry compacts the collection. An effect keyed by collection index
/// then named the wrong owner: the survivor's settled effect was re-rustled or lost.
#[test]
fn a_carried_survivor_keeps_its_grass_effect_when_an_earlier_carried_npc_leaves_view() {
    let (mut phase, templates, path) =
        route_101_with_npcs_on_grass(vec![npc(8, 13, 9), npc(9, 13, 4)], &[(13, 9), (13, 4)]);
    assert_eq!(phase.scene.tall_grass_effect_count(), 2, "both settled");
    cross_north(&mut phase);
    let right_away = effects(&phase);
    idle(&mut phase, 3);
    let later = effects(&phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert!(has_entry(&phase, &templates[1]), "the later NPC stays");
    assert!(
        !has_entry(&phase, &templates[0]),
        "the earlier NPC left the view"
    );
    assert_eq!(
        right_away,
        (1, Some(0)),
        "the survivor's settled effect carries"
    );
    assert_eq!(
        later,
        (1, Some(0)),
        "and is not re-rustled once the other leaves"
    );
}

/// The control: with no earlier carried NPC to compact away, the same effect carries.
#[test]
fn a_lone_carried_npc_keeps_its_settled_grass_effect() {
    let (mut phase, _, path) = route_101_with_npcs_on_grass(vec![npc(9, 13, 4)], &[(13, 4)]);
    cross_north(&mut phase);
    idle(&mut phase, 3);
    let after = effects(&phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(after, (1, Some(0)));
}

/// An NPC on grass that map load spawned gets its spawn-time ground effect from the departed
/// scene, so a crossing on the first input frame carries it with the NPC
/// (`DoGroundEffects_OnSpawn`, `event_object_movement.c:8078-8096`).
#[test]
fn a_crossing_on_the_first_frame_carries_an_in_view_npcs_settled_grass_effect() {
    let (mut phase, path) = route_101_phase_crossing_into_oldale_with_grass(
        engine::overworld::metatile_behavior::MB_NORMAL,
        &[(13, 4)],
    );
    phase.scene = crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites(
        20,
        20,
        &[((13, 4), MB_TALL_GRASS, GROUND)],
    )
    .in_room_for_test(ROUTE_101);
    let templates: &'static [ObjectEvent] = Box::leak(vec![npc(9, 13, 4)].into_boxed_slice());
    phase.object_events = ObjectEventCollection::from_templates(templates);
    cross_north(&mut phase);
    idle(&mut phase, 3);
    let after = effects(&phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(after, (1, Some(0)));
}

/// The same crossing when the collection was admitted as it was seeded, the way a warp or a
/// continue admits it (`connections::admit_object_events_at_map_load`): the step no longer does
/// the admission, and the NPC still gets its spawn-time pass before the input ends the visit.
#[test]
fn a_first_frame_crossing_carries_the_grass_effect_of_an_npc_admitted_at_map_load() {
    let (mut phase, path) = route_101_phase_crossing_into_oldale_with_grass(
        engine::overworld::metatile_behavior::MB_NORMAL,
        &[(13, 4)],
    );
    phase.scene = crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites(
        20,
        20,
        &[((13, 4), MB_TALL_GRASS, GROUND)],
    )
    .in_room_for_test(ROUTE_101);
    let templates: &'static [ObjectEvent] = Box::leak(vec![npc(9, 13, 4)].into_boxed_slice());
    phase.object_events = ObjectEventCollection::from_templates(templates);
    super::connections::admit_object_events_at_map_load(
        &mut phase.object_events,
        &phase.player,
        &phase.save1.event_data,
    );
    assert!(entry_of(&phase, &templates[0]).is_active());
    cross_north(&mut phase);
    idle(&mut phase, 3);
    let after = effects(&phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(after, (1, Some(0)));
}

/// `UpdateTallGrassFieldEffect` follows the camera for any owner, not only the player
/// (`field_effect_helpers.c:324-337`): an NPC that has just stepped onto grass crosses with its
/// rustle, which goes on from the image it had reached.
#[test]
fn a_carried_npc_crosses_mid_rustle_and_the_effect_continues() {
    let (mut phase, _, path) = route_101_with_npcs_on_grass(vec![npc(9, 13, 4)], &[(13, 5)]);
    assert_eq!(phase.scene.tall_grass_effect_count(), 0, "off the grass");
    phase
        .object_events
        .find_mut(None, 9)
        .unwrap()
        .state_mut()
        .walk(Direction::South);
    idle(&mut phase, 1);
    assert_eq!(shown_image(&phase), 1, "the step began a rustle");
    while shown_image(&phase) < 2 {
        idle(&mut phase, 1);
    }
    cross_north(&mut phase);
    let after = effects(&phase);
    // The effect is drawn in the entered scene without a second pass restarting it.
    idle(&mut phase, 2);
    let later = effects(&phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(after, (1, Some(2)), "carried at the image it had reached");
    assert_eq!(later.0, 1, "no second effect for the carried owner");
    assert!(
        later.1 >= Some(2),
        "the animation continues rather than restarts"
    );
}

/// The sheets Oldale Town and Route 101 load, so the return crossing can rebind Route 101.
const RETURNABLE_SPRITES: [&str; 8] = [
    "girl_3",
    "mart_employee",
    "maniac",
    "youngster",
    "prof_birch",
    "misc/birchs_bag",
    "pokemon/enemy_zigzagoon",
    "boy_2",
];

/// A phase at rest on Oldale's south edge after crossing north from Route 101 and stepping one
/// tile west, facing south, with a Route 101 NPC at `(npc_x, 0)` carried along.
fn out_and_back(npc_x: i16) -> (OverworldPhase, &'static [ObjectEvent], std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-out-and-back-{npc_x}-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ));
    crate::overworld::test_support::write_route101_oldale_layout_pack(
        &path,
        &[],
        &RETURNABLE_SPRITES,
    );
    let mut phase = OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene(20, 20),
        ROUTE_101,
        engine::overworld::PlayerState::new((LANDING_X, 0), 3, Direction::North),
        None,
    );
    phase.pack_source =
        crate::pack_source::PackSource::Test(Box::leak(path.clone().into_boxed_path()));
    let templates: &'static [ObjectEvent] = Box::leak(vec![npc(9, npc_x, 0)].into_boxed_slice());
    phase.object_events = ObjectEventCollection::from_templates(templates);
    idle(&mut phase, 1);
    assert!(entry_of(&phase, &templates[0]).is_active());
    cross_north(&mut phase);
    idle(&mut phase, WALK_FRAMES_PER_TILE.into());
    turn_and_walk_one_tile(&mut phase, Buttons::LEFT);
    for _ in 0..TURN_IN_PLACE_FRAMES {
        phase.step(held(Buttons::DOWN));
    }
    assert_eq!(phase.map_id, OLDALE_TOWN);
    assert_eq!(phase.player.position(), (12, 19));
    assert_eq!(phase.player.facing(), Direction::South);
    assert!(!phase.player.in_transit());
    let carried = entry_of(&phase, &templates[0]);
    assert!(carried.is_active());
    assert_eq!(carried.carried_from(), Some(ROUTE_101));
    assert_eq!(carried.state().position(), (i32::from(npc_x), 20));
    assert!(tile_is_in_view(
        carried.state().position(),
        phase.player.position()
    ));
    (phase, templates, path)
}

/// The step south from `phase`'s resting player, resolved the way [`OverworldPhase::step`] does.
fn return_step(phase: &OverworldPhase) -> StepOutcome {
    let runtime = phase
        .scene
        .runtime()
        .with_object_events(&phase.object_events);
    let maps = MapConnections {
        pack: &phase.connection_pack,
        source: phase.pack_source.clone(),
        departed: phase.map_id,
        departed_objects: Some(&phase.object_events),
    };
    let mut probe = phase.player;
    probe.step(
        Some(Direction::South),
        &runtime,
        &maps,
        &phase.save1.event_data,
    )
}

/// An NPC left in view by the crossing still holds its translated tile when the player returns
/// toward it from the side (`DoesObjectCollideWithObjectAt`, `event_object_movement.c:4724-4741`).
#[test]
fn a_return_toward_a_carried_npcs_translated_tile_is_refused() {
    let (mut phase, _, path) = out_and_back(12);
    assert_eq!(
        return_step(&phase),
        StepOutcome::Blocked {
            direction: Direction::South,
            collision: Collision::ObjectEvent,
        }
    );
    phase.step(held(Buttons::DOWN));
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(phase.map_id, OLDALE_TOWN, "the return never rebound");
    assert_eq!(phase.player.position(), (12, 19));
    assert!(!phase.player.in_transit());
}

/// The control: the same return one column away from the carried NPC crosses.
#[test]
fn a_return_beside_a_carried_npcs_translated_tile_crosses() {
    let (mut phase, _, path) = out_and_back(11);
    assert_eq!(
        return_step(&phase),
        StepOutcome::Crossed {
            to_map: ROUTE_101,
            to_position: (12, 0),
        }
    );
    phase.step(held(Buttons::DOWN));
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(phase.map_id, ROUTE_101);
    assert_eq!(phase.player.position(), (12, 0));
}

/// The first crossing is not refused by the entered map's authored NPC alone: Oldale's rival
/// template stands on the landing tile, but nothing has spawned there yet.
#[test]
fn a_first_crossing_is_not_refused_by_the_entered_maps_authored_npc() {
    const RIVAL_X: i32 = 11;
    let (mut phase, path) =
        route_101_phase_crossing_into_oldale(engine::overworld::metatile_behavior::MB_NORMAL);
    phase.player = engine::overworld::PlayerState::new((RIVAL_X, 0), 3, Direction::North);
    let oldale = assets::MapEventsTable::new()
        .resolve(OLDALE_TOWN)
        .expect("Oldale's events");
    let rival = oldale
        .object_events
        .iter()
        .find(|event| event.local_id == 4)
        .expect("Oldale's rival");
    assert_eq!((i32::from(rival.x), i32::from(rival.y)), (RIVAL_X, 19));
    let hide_flag = assets::object_event_flags::resolve(rival.flag).expect("a hide flag");
    phase
        .save1
        .event_data
        .flag_clear(hide_flag)
        .expect("a settable flag");
    assert!(engine::overworld::object_event::object_event_is_visible(
        rival,
        &phase.save1.event_data
    ));

    cross_north(&mut phase);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(phase.player.position(), (RIVAL_X, 19));
}

/// `DoesObjectCollideWithObjectAt` scans active objects whatever map they came from
/// (`event_object_movement.c:4724-4741`): an in-view NPC standing where the player would
/// land after the shift holds that tile, so the crossing is refused and nothing is rebound.
#[test]
fn a_carried_npc_on_the_landing_tile_refuses_the_crossing() {
    // One tile past Route 101's north edge, which the shift carries onto the landing tile.
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![npc(9, 13, -1)]);
    phase.step(held(Buttons::UP));
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(
        phase.map_id, ROUTE_101,
        "the crossing never rebound the scene"
    );
    assert_eq!(phase.player.position(), (LANDING_X, 0));
    assert!(entry_of(&phase, &templates[0]).is_active());
    assert_eq!(entry_of(&phase, &templates[0]).carried_from(), None);
}

/// A carried NPC standing on a cell of the entered map's backup band settles on the neighbour's
/// elevation through the scene's own passes, not only the scheduler's (`ObjectEventUpdateElevation`
/// reads `MapGridGetElevationAt`, which reads the backup layout, `event_object_movement.c:7759-7771`,
/// `fieldmap.c:121-314`). Oldale's south band is Route 101's north rows; the NPC authored at
/// elevation 3 on Route 101's row 0 crosses to Oldale's row 20, where Route 101's pack cell is 4,
/// so it draws at OBJ priority 1 instead of the 2 an elevation 3 gives.
#[test]
fn a_carried_npc_on_a_band_cell_settles_on_the_neighbours_elevation_and_draw_order() {
    const NPC_X: i16 = 11;
    const BAND_ELEVATION: u8 = 4;
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-carried-band-elevation-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ));
    crate::overworld::test_support::write_route101_oldale_layout_pack_with_route101_elevations(
        &path,
        &[],
        &RETURNABLE_SPRITES,
        false,
        &[((NPC_X.try_into().unwrap(), 0), BAND_ELEVATION)],
    );
    let mut phase = OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene(20, 20),
        ROUTE_101,
        engine::overworld::PlayerState::new((LANDING_X, 0), 3, Direction::North),
        None,
    );
    phase.pack_source =
        crate::pack_source::PackSource::Test(Box::leak(path.clone().into_boxed_path()));
    let templates: &'static [ObjectEvent] = Box::leak(vec![npc(9, NPC_X, 0)].into_boxed_slice());
    phase.object_events = ObjectEventCollection::from_templates(templates);
    idle(&mut phase, 1);
    let departed = entry_of(&phase, &templates[0]).state();
    assert_eq!(
        (departed.elevation(), departed.previous_elevation()),
        (3, 3),
        "fixture precondition: the departed ground is elevation 3"
    );

    cross_north(&mut phase);
    idle(&mut phase, 3);
    std::fs::remove_file(path).expect("scratch pack");
    let carried = entry_of(&phase, &templates[0]);
    assert_eq!(carried.carried_from(), Some(ROUTE_101));
    assert_eq!(
        carried.state().position(),
        (i32::from(NPC_X), 20),
        "the NPC stands in Oldale's south band, past its grid"
    );
    assert_eq!(
        (
            carried.state().elevation(),
            carried.state().previous_elevation()
        ),
        (BAND_ELEVATION, BAND_ELEVATION),
        "the band cell's elevation, not the one the NPC carried over"
    );

    let (player, event_data) = (&phase.player, &phase.save1.event_data);
    let npc_entries = phase.scene.live_entries_for_test(
        &phase.object_events,
        player,
        event_data,
        "OBJ_EVENT_GFX_YOUNGSTER",
    );
    assert_eq!(npc_entries.len(), 1, "the carried NPC is drawn");
    assert_eq!(
        npc_entries[0].priority(),
        1,
        "elevation 4 draws at priority 1"
    );
    let order = phase
        .scene
        .all_live_entries_for_test(&phase.object_events, player, event_data);
    let position = |tile: u16| order.iter().position(|entry| entry.tile_index() == tile);
    assert_eq!(
        position(npc_entries[0].tile_index()),
        Some(0),
        "drawn ahead of the player, which stands at elevation 3"
    );
}

/// The production crossing (`cross_connection`) carries the draw-order history: an NPC that led
/// the player before the crossing keeps an exact tie it reaches after it (`sSpriteOrder`,
/// `sprite.c:372-440`; `LoadMapFromCameraTransition` never calls `ResetSpriteData`).
#[test]
fn the_production_crossing_carries_the_draw_order_history() {
    // One tile east of the landing column and one row below the player's landing row.
    let (mut phase, templates, path) = route_101_with_live_npcs(vec![npc(9, 14, 1)]);
    // The departed scene binds the youngster's sheet, so it is drawn before the crossing.
    let events: &'static assets::MapEvents = Box::leak(Box::new(assets::MapEvents {
        id: assets::MapId("MAP_ROUTE122"),
        shared_events_map: None,
        object_events: templates,
        warp_events: &[],
        coord_events: &[],
        bg_events: &[],
    }));
    phase.scene =
        crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites_and_events(
            20,
            20,
            &[],
            events,
            &["youngster"],
        )
        .in_room_for_test(ROUTE_101);
    idle(&mut phase, 1);
    let leads = |phase: &OverworldPhase| {
        phase.scene.live_order_leads_for_test(
            &phase.object_events,
            &phase.player,
            &phase.save1.event_data,
            "OBJ_EVENT_GFX_YOUNGSTER",
        )
    };
    assert!(leads(&phase), "setup: the NPC one row below leads");
    cross_north(&mut phase);
    idle(&mut phase, 32);
    std::fs::remove_file(path).expect("scratch pack");
    assert_eq!(phase.player.position(), (LANDING_X, 19));
    let carried_from = entry_of(&phase, &templates[0]).carried_from();
    let moved = phase
        .object_events
        .find_mut(carried_from, templates[0].local_id)
        .expect("the carried entry");
    moved.state_mut().walk(Direction::North);
    moved.state_mut().walk(Direction::North);
    assert_eq!(moved.state().position(), (LANDING_X + 1, 19));
    phase.scene.update_object_elevations(
        &mut phase.object_events,
        &engine::overworld::NoConnectedMaps,
    );
    assert!(
        leads(&phase),
        "the tie reached after the crossing keeps the departed scene's order"
    );
}

/// A carried NPC's ground-effect passes read the backup layout like the scheduler's terrain does
/// (`MapGridGetMetatileBehaviorAt`, `fieldmap.c:121-314,375-388`; `DoGroundEffects_OnBeginStep`,
/// `event_object_movement.c:8098-8116`; `UpdateTallGrassFieldEffect`,
/// `field_effect_helpers.c:324-337`). Oldale's south band holds Route 101's north rows, decoded by
/// Oldale's tileset: Route 101's `(13, 5)` is `(13, 25)` there, and reads as tall grass.
#[test]
fn a_carried_npc_stepping_onto_band_tall_grass_rustles_for_the_whole_animation() {
    const BAND_GRASS: (i32, i32) = (13, 25);
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-band-grass-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ));
    let _pack = crate::pack_test_support::ScratchClaim::claim_with(
        path.clone(),
        crate::overworld::test_support::route101_oldale_pack_bytes_with_route101_grass(
            &[],
            &[(13, 5)],
            &super::tall_grass_tests::CROSSING_SPRITES,
        ),
    );
    let mut phase = OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene_with_tall_grass_sprites(20, 20, &[]),
        ROUTE_101,
        engine::overworld::PlayerState::new((LANDING_X, 0), GROUND, Direction::North),
        None,
    );
    phase.pack_source = crate::pack_source::PackSource::Test(Box::leak(path.into_boxed_path()));
    let templates: &'static [ObjectEvent] = Box::leak(vec![npc(9, 13, 4)].into_boxed_slice());
    phase.object_events = ObjectEventCollection::from_templates(templates);
    idle(&mut phase, 1);
    cross_north(&mut phase);
    idle(&mut phase, 3);
    assert_eq!(
        entry_of(&phase, &templates[0]).state().position(),
        (13, 24),
        "fixture precondition: the NPC stands in Oldale's south band"
    );
    assert_eq!(phase.scene.tall_grass_effect_count(), 0);
    let maps = MapConnections {
        pack: &phase.connection_pack,
        source: phase.pack_source.clone(),
        departed: phase.map_id,
        departed_objects: None,
    };
    assert_eq!(
        phase
            .scene
            .runtime()
            .metatile_behavior_in_band(BAND_GRASS.0, BAND_GRASS.1, &maps),
        Some(MB_TALL_GRASS),
        "fixture precondition: the band tile decodes as tall grass"
    );

    phase
        .object_events
        .find_mut(Some(ROUTE_101), 9)
        .unwrap()
        .state_mut()
        .walk(Direction::South);
    idle(&mut phase, 1);
    assert_eq!(
        entry_of(&phase, &templates[0]).state().position(),
        BAND_GRASS,
        "fixture precondition: the NPC stepped onto the band tile"
    );
    assert_eq!(shown_image(&phase), 1, "the step began a rustle");
    idle(&mut phase, 15);
    assert_eq!(
        shown_image(&phase),
        2,
        "the rustle plays on past its first image"
    );
    idle(&mut phase, 60);
    assert_eq!(
        phase.scene.tall_grass_effect_count(),
        1,
        "the owner still stands on the grass"
    );

    for _ in 0..2 {
        phase
            .object_events
            .find_mut(Some(ROUTE_101), 9)
            .unwrap()
            .state_mut()
            .walk(Direction::North);
        idle(&mut phase, 30);
    }
    assert_eq!(
        phase.scene.tall_grass_effect_count(),
        0,
        "the rustle ends once its owner has left and the animation has finished"
    );
}
