//! Mom's `faceplayer` (`data/scripts/players_house.inc:299-301`): the live object event the
//! interaction selected turns toward the player as the interaction starts.

use super::interaction::InteractionOutcome;
use super::test_support::*;
use super::OverworldPhase;
use crate::pack_test_support::{
    invented_mom_message, invented_mom_message_for, mom_message_entry, mom_message_payload,
    mom_message_raw_entry, saved_name_bytes, ScratchPack,
};
use engine::overworld::{select_interaction_target, Direction, InteractionTarget, PlayerState};
use platform::{ButtonState, Buttons};

/// Mom's `local_id` and tile in Brendan's House 1F ([`ONE_F`]).
const MOM_LOCAL_ID: u8 = 1;
const MOM_TILE: (i32, i32) = (2, 6);
/// The Vigoroth beside Mom, whose script this port does not model.
const VIGOROTH_LOCAL_ID: u8 = 2;
const VIGOROTH_SCRIPT: &str = "PlayersHouse_1F_EventScript_Vigoroth2";
const FLOOR_ELEVATION: u8 = 3;

/// Each side of Mom: where the player stands and the direction they face to talk to her.
const SIDES: [((i32, i32), Direction); 4] = [
    ((2, 7), Direction::North),
    ((2, 5), Direction::South),
    ((3, 6), Direction::West),
    ((1, 6), Direction::East),
];

fn mom_facing(phase: &OverworldPhase) -> Direction {
    phase
        .object_events
        .get(MOM_LOCAL_ID)
        .expect("Brendan's House 1F declares Mom as local id 1")
        .state()
        .facing()
}

/// Turns Mom away from the player, so a passing assertion can only come from the interaction.
fn turn_mom_to(phase: &mut OverworldPhase, direction: Direction) {
    phase
        .object_events
        .get_mut(MOM_LOCAL_ID)
        .unwrap()
        .state_mut()
        .face(direction);
}

fn selected_local_id(phase: &OverworldPhase) -> Option<u8> {
    let runtime = phase
        .scene
        .runtime()
        .with_object_events(&phase.object_events);
    match select_interaction_target(&phase.player, &runtime, &phase.save1.event_data, &[]) {
        Some(InteractionTarget::Object(object)) => Some(object.local_id),
        _ => None,
    }
}

/// A pack with the assets Mom's dialog box loads and an invented message record, so the real
/// `step` can open it.
fn dialog_pack(label: &str) -> ScratchPack {
    ScratchPack::with_dialog_box(label, Some(mom_message_entry(&invented_mom_message())))
}

fn phase_beside_mom(
    position: (i32, i32),
    facing: Direction,
    pack: Option<&ScratchPack>,
) -> OverworldPhase {
    let mut phase = synthetic_phase(PlayerState::new(position, FLOOR_ELEVATION, facing), None);
    if let Some(pack) = pack {
        phase.pack_source = pack.source();
    }
    phase
}

#[test]
fn mom_turns_toward_the_player_from_each_side_before_her_dialog_prints() {
    for (position, facing) in SIDES {
        let label = format!("{}-{}", position.0, position.1);
        let pack = dialog_pack(&label);
        let mut phase = phase_beside_mom(position, facing, Some(&pack));
        turn_mom_to(&mut phase, facing);
        assert_eq!(
            mom_facing(&phase),
            facing,
            "precondition: Mom's back is to the player at {position:?}"
        );

        phase.step(pressed(Buttons::A));

        assert_eq!(
            mom_facing(&phase),
            facing.opposite(),
            "Mom must face the player who talks to her from {position:?}"
        );
        let dialog = phase
            .dialog
            .as_ref()
            .expect("the A press on Mom opens her dialog");
        assert_eq!(
            dialog.revealed_glyph_count(),
            0,
            "the turn lands on the frame the box opens, before its first glyph"
        );
    }
}

#[test]
fn mom_stays_at_her_tile_and_interactable_after_turning() {
    for (position, facing) in SIDES {
        let pack = dialog_pack("stays");
        let mut phase = phase_beside_mom(position, facing, Some(&pack));
        phase.step(pressed(Buttons::A));

        let mom = phase.object_events.get(MOM_LOCAL_ID).unwrap();
        assert_eq!(mom.state().position(), MOM_TILE);
        assert_eq!(mom.state().previous_position(), MOM_TILE);
        assert_eq!(mom.template().x, i16::try_from(MOM_TILE.0).unwrap());
        assert_eq!(
            selected_local_id(&phase),
            Some(MOM_LOCAL_ID),
            "an A press from {position:?} still selects Mom at her live tile"
        );
    }
}

#[test]
fn the_interaction_keeps_moms_dialog_text_and_adds_only_the_turn() {
    let pack = dialog_pack("text");
    for (position, facing) in SIDES {
        let mut phase = phase_beside_mom(position, facing, Some(&pack));
        phase.save2.player_name = saved_name_bytes("ADA");
        let runtime = phase
            .scene
            .runtime()
            .with_object_events(&phase.object_events);
        let outcome = phase.interaction_tokens_this_frame(pressed(Buttons::A), &runtime);
        let Some(InteractionOutcome::Dialog(script)) = outcome else {
            panic!("an A press on Mom from {position:?} must open her dialog, got {outcome:?}");
        };
        assert_eq!(
            phase.start_script_dialog(script),
            Ok(invented_mom_message_for("ADA"))
        );
        assert_eq!(mom_facing(&phase), facing.opposite());
    }
}

#[test]
fn each_interaction_reads_the_name_saved_at_that_moment() {
    let pack = dialog_pack("rename");
    let mut phase = phase_beside_mom((2, 7), Direction::North, Some(&pack));
    for name in ["ADA", "JUNIPER", "ADA"] {
        phase.save2.player_name = saved_name_bytes(name);
        let runtime = phase
            .scene
            .runtime()
            .with_object_events(&phase.object_events);
        let outcome = phase.interaction_tokens_this_frame(pressed(Buttons::A), &runtime);
        let Some(InteractionOutcome::Dialog(script)) = outcome else {
            panic!("an A press on Mom must open her dialog, got {outcome:?}");
        };
        assert_eq!(
            phase.start_script_dialog(script),
            Ok(invented_mom_message_for(name))
        );
    }
}

/// The production `step` opens Mom's box from the packed record, and what prints is the
/// message for the name saved when she was spoken to.
#[test]
fn the_opened_box_prints_the_packed_message_with_the_saved_name() {
    let pack = dialog_pack("prints");
    let mut shown = Vec::new();
    for name in ["ADA", "JUNIPER"] {
        let mut phase = phase_beside_mom((2, 7), Direction::North, Some(&pack));
        phase.save2.player_name = saved_name_bytes(name);
        phase.step(pressed(Buttons::A));
        assert!(phase.dialog.is_some(), "the A press on Mom opens her box");
        for _ in 0..400 {
            phase.step(ButtonState::new());
        }
        let printed = phase.dialog.as_ref().unwrap().revealed_glyph_count();
        let expected = invented_mom_message_for(name)
            .iter()
            .filter(|token| matches!(token, engine::text::Token::Char(_)))
            .count();
        assert_eq!(printed, expected, "saved name {name}");
        shown.push(printed);
    }
    assert!(
        shown[0] < shown[1],
        "a longer saved name prints more glyphs: {shown:?}"
    );
}

/// A recognised script whose record is unusable still takes the frame and still owes its
/// `faceplayer` turn; it opens no box, and is never an unmodelled script.
#[test]
fn a_missing_or_malformed_record_turns_mom_claims_the_frame_and_opens_no_box() {
    let mut malformed = mom_message_payload(&invented_mom_message());
    malformed.truncate(malformed.len() - 2);
    let packs = [
        ScratchPack::with_dialog_box("no-record", None),
        ScratchPack::with_dialog_box("bad-record", Some(mom_message_raw_entry(malformed))),
    ];
    for pack in &packs {
        for (position, facing) in SIDES {
            let mut phase = phase_beside_mom(position, facing, Some(pack));
            turn_mom_to(&mut phase, facing);
            let runtime = phase
                .scene
                .runtime()
                .with_object_events(&phase.object_events);
            let outcome = phase.interaction_tokens_this_frame(pressed(Buttons::A), &runtime);
            assert!(
                matches!(
                    &outcome,
                    Some(InteractionOutcome::Dialog(script)) if script.tokens.is_err()
                ),
                "an unusable record must stay a recognised dialog carrying its pack error,                  got {outcome:?}"
            );

            phase.step(pressed(Buttons::A | Buttons::LEFT | Buttons::RIGHT));

            assert!(phase.dialog.is_none(), "no box opens without a message");
            assert_eq!(
                mom_facing(&phase),
                facing.opposite(),
                "the turn still lands"
            );
            assert_eq!(
                phase.player.position(),
                position,
                "the press still consumes the frame"
            );
        }
    }
}

#[test]
fn an_object_whose_script_has_no_faceplayer_keeps_its_facing() {
    let mut phase = phase_beside_mom((1, 4), Direction::North, None);
    // A fresh save hides this Vigoroth; unhide it so the press selects an object whose script has no `faceplayer`.
    let hide_flag = assets::object_event_flags::resolve(
        phase
            .object_events
            .get(VIGOROTH_LOCAL_ID)
            .unwrap()
            .template()
            .flag,
    )
    .expect("the Vigoroth carries a hide flag");
    phase.save1.event_data.flag_clear(hide_flag).unwrap();
    run_camera_update(&mut phase);
    let vigoroth = phase.object_events.get(VIGOROTH_LOCAL_ID).unwrap();
    assert_eq!(
        vigoroth.template().script.map(assets::ScriptRef::id),
        Some(VIGOROTH_SCRIPT)
    );
    assert_eq!(vigoroth.state().position(), (1, 3), "fixture precondition");
    assert_eq!(selected_local_id(&phase), Some(VIGOROTH_LOCAL_ID));
    // The map patrols this Vigoroth; stand it still so the scheduler's own steps
    // do not read as the interaction touching it.
    phase
        .object_events
        .get_mut(VIGOROTH_LOCAL_ID)
        .unwrap()
        .state_mut()
        .set_movement_type(assets::MovementType::FaceRight);
    // The re-typed object's own face action runs on its first frames and leaves the walk
    // animation on its neutral pose; let it finish so the snapshot is what a still object holds.
    for _ in 0..3 {
        phase.step(platform::ButtonState::new());
    }
    let vigoroth_before = *phase.object_events.get(VIGOROTH_LOCAL_ID).unwrap().state();
    let mom_before = mom_facing(&phase);

    phase.step(pressed(Buttons::A));

    assert!(phase.dialog.is_none(), "an unmodelled script opens no box");
    assert_eq!(
        *phase.object_events.get(VIGOROTH_LOCAL_ID).unwrap().state(),
        vigoroth_before,
        "an unmodelled interaction must not touch the selected object"
    );
    assert_eq!(mom_facing(&phase), mom_before);
}
