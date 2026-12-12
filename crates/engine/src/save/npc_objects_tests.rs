use super::*;
use crate::save::block::SaveBlock1;

const ROUTE_101: (u8, u8) = (0, 16);
const WEST: u8 = 3;
const LOOK_AROUND: u8 = 1;

fn youngster() -> SavedNpcObject {
    let tile = Coords16 { x: 16, y: 8 };
    SavedNpcObject {
        object_slot: 1,
        map_group: ROUTE_101.0,
        map_num: ROUTE_101.1,
        local_id: 1,
        movement_type: LOOK_AROUND,
        facing_direction: WEST,
        current_elevation: 0,
        previous_elevation: 4,
        initial: tile,
        current: tile,
        previous: tile,
        direction_sequence_index: 0,
    }
}

fn in_slot(object_slot: u8) -> SavedNpcObject {
    SavedNpcObject {
        object_slot,
        ..youngster()
    }
}

fn snapshot(objects: Vec<SavedNpcObject>) -> SavedNpcObjects {
    SavedNpcObjects::new(ROUTE_101.0, ROUTE_101.1, objects).unwrap()
}

fn patched(snapshot: &SavedNpcObjects) -> Vec<u8> {
    let mut bytes = vec![0u8; SaveBlock1::PAYLOAD_LEN];
    SavedNpcObjects::patch(Some(snapshot), &mut bytes);
    bytes
}

#[test]
fn records_sit_at_the_upstream_offsets_after_the_player_slot() {
    // `objectEvents` is at 0xA30 (`include/global.h:1018`), each `ObjectEvent` 0x24 bytes.
    assert_eq!(record(0), 0xA54);
    assert_eq!(record(NPC_OBJECT_CAPACITY - 1), 0xC4C);
    let bytes = patched(&snapshot(vec![youngster()]));
    let at = 0xA54;
    assert_eq!(bytes[at], 0x01, "active");
    assert_eq!(bytes[at + 0x06], LOOK_AROUND);
    assert_eq!(bytes[at + 0x08], 1, "localId");
    assert_eq!(bytes[at + 0x09], 16, "mapNum");
    assert_eq!(bytes[at + 0x0A], 0, "mapGroup");
    assert_eq!(
        bytes[at + 0x0B],
        0x40,
        "previousElevation:4 is the high nibble"
    );
    // Coordinates carry MAP_OFFSET (7), little-endian.
    assert_eq!(bytes[at + 0x0C..at + 0x10], [23, 0, 15, 0], "initialCoords");
    assert_eq!(bytes[at + 0x10..at + 0x14], [23, 0, 15, 0], "currentCoords");
    assert_eq!(
        bytes[at + 0x14..at + 0x18],
        [23, 0, 15, 0],
        "previousCoords"
    );
    assert_eq!(
        bytes[at + 0x18],
        0x03,
        "facingDirection:4 is the low nibble"
    );
}

#[test]
fn a_snapshot_round_trips_through_the_bytes() {
    let mut walked = in_slot(2);
    walked.facing_direction = 4;
    walked.previous = Coords16 { x: 16, y: 7 };
    walked.current = Coords16 { x: -3, y: 9 };
    let saved = snapshot(vec![youngster(), walked]);
    let bytes = patched(&saved);
    assert_eq!(SavedNpcObjects::from_bytes(&bytes), Some(saved));
}

#[test]
fn an_empty_snapshot_is_recognized_and_keeps_its_map() {
    let saved = snapshot(Vec::new());
    let bytes = patched(&saved);
    let decoded = SavedNpcObjects::from_bytes(&bytes).expect("marked, though no object is active");
    assert!(decoded.objects().is_empty());
    assert_eq!((decoded.map_group(), decoded.map_num()), ROUTE_101);
}

#[test]
fn bytes_without_the_marker_are_not_a_snapshot() {
    assert_eq!(
        SavedNpcObjects::from_bytes(&vec![0; SaveBlock1::PAYLOAD_LEN]),
        None
    );
    // An upstream image: live-looking records, never marked.
    let mut bytes = patched(&snapshot(vec![youngster()]));
    bytes[record(0) + MARKER_OFFSET] &= !OBJECT_EVENT_MARKER_BIT;
    assert_eq!(SavedNpcObjects::from_bytes(&bytes), None);
}

#[test]
fn patching_leaves_unmodeled_bits_and_neighbours_alone() {
    let mut bytes = vec![0xFFu8; SaveBlock1::PAYLOAD_LEN];
    SavedNpcObjects::patch(Some(&snapshot(vec![youngster()])), &mut bytes);
    let at = record(0);
    assert_eq!(bytes[at + 0x18], 0xF3, "movementDirection nibble kept");
    assert_eq!(
        bytes[at + 0x03],
        0xFF,
        "marker bit already set, padding kept"
    );
    assert_eq!(
        bytes[at + 0x02],
        0xFE,
        "isPlayer cleared, sibling bits kept"
    );
    assert_eq!(bytes[at + 0x01], 0xFF);
    assert_eq!(bytes[at + 0x04], 0xFF, "spriteId");
    assert_eq!(bytes[at + 0x1A..at + 0x21], [0xFF; 7]);
    assert_eq!(bytes[at + 0x21], 0, "directionSequenceIndex");
    assert_eq!(bytes[at + 0x22], 0xFF, "playerCopyableMovement");
    assert_eq!(
        bytes[record(1)],
        0xFE,
        "an unused slot only loses its active bit"
    );
    assert_eq!(bytes[record(1) + 0x08], 0xFF);
    assert_eq!(bytes[0xA30..record(0)], [0xFF; 0x24], "the player slot");
    assert_eq!(bytes[0xC70], 0xFF, "objectEventTemplates");
    assert_eq!(
        bytes[record(0) + 0x23],
        0xFF,
        "the stamp is the save store's"
    );
}

#[test]
fn fifteen_objects_fill_the_array() {
    let full = snapshot(NPC_SLOTS.map(in_slot).collect());
    let bytes = patched(&full);
    assert_eq!(bytes[record(NPC_OBJECT_CAPACITY - 1)], 0x01);
    assert_eq!(bytes[0xC70..0xC70 + 0x24], [0; 0x24], "templates untouched");
    assert_eq!(SavedNpcObjects::from_bytes(&bytes), Some(full));
}

#[test]
fn each_record_sits_in_its_objects_slot_with_its_direction_sequence_index() {
    let returning = SavedNpcObject {
        direction_sequence_index: 1,
        ..in_slot(3)
    };
    let saved = snapshot(vec![returning, in_slot(1)]);
    let bytes = patched(&saved);
    assert_eq!(bytes[record(0)], 0x01, "slot 1");
    assert_eq!(bytes[record(1)], 0x00, "slot 2 stays a hole");
    assert_eq!(bytes[record(2)], 0x01, "slot 3");
    assert_eq!(bytes[record(2) + 0x21], 1, "directionSequenceIndex");
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    assert_eq!(decoded.objects(), [in_slot(1), returning]);
}

#[test]
fn a_snapshot_naming_a_slot_twice_or_outside_the_array_is_refused() {
    assert_eq!(
        SavedNpcObjects::new(0, 16, vec![in_slot(2), in_slot(2)]),
        None
    );
    assert_eq!(SavedNpcObjects::new(0, 16, vec![in_slot(0)]), None);
    assert_eq!(SavedNpcObjects::new(0, 16, vec![in_slot(16)]), None);
}

#[test]
fn withdrawing_a_snapshot_clears_its_marker() {
    let mut bytes = patched(&snapshot(vec![youngster()]));
    SavedNpcObjects::patch(None, &mut bytes);
    assert_eq!(SavedNpcObjects::from_bytes(&bytes), None);

    // Only the marker bit goes: its seven sibling bits and every other byte stay as loaded.
    let mut ones = vec![0xFFu8; SaveBlock1::PAYLOAD_LEN];
    SavedNpcObjects::patch(None, &mut ones);
    assert_eq!(ones[record(0) + MARKER_OFFSET], 0x7F);
    assert!(ones
        .iter()
        .enumerate()
        .all(|(index, &byte)| byte == 0xFF || index == record(0) + MARKER_OFFSET));
}

#[test]
fn a_record_keeps_its_own_map_and_a_player_record_is_not_decoded() {
    let mut bytes = patched(&snapshot(vec![in_slot(1), in_slot(2), in_slot(3)]));
    bytes[record(1) + 0x0A] = 3;
    bytes[record(1) + 0x09] = 7;
    bytes[record(2) + 0x02] |= OBJECT_EVENT_IS_PLAYER_BIT;
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    let carried = SavedNpcObject {
        map_group: 3,
        map_num: 7,
        ..in_slot(2)
    };
    assert_eq!(decoded.objects(), [youngster(), carried]);
    assert_eq!(
        (decoded.map_group(), decoded.map_num()),
        ROUTE_101,
        "the snapshot's map is the saved map's, not any record's"
    );
}

#[test]
fn the_saved_map_survives_a_snapshot_whose_first_record_is_carried_in() {
    let carried = SavedNpcObject {
        map_group: 1,
        map_num: 2,
        ..youngster()
    };
    let bytes = patched(&snapshot(vec![carried]));
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    assert_eq!((decoded.map_group(), decoded.map_num()), ROUTE_101);
    assert_eq!(decoded.objects(), [carried]);
}

#[test]
fn the_saved_map_sits_in_the_padding_of_slots_five_and_six() {
    let bytes = patched(&snapshot(Vec::new()));
    assert_eq!(bytes[record(4) + 0x23], ROUTE_101.0);
    assert_eq!(bytes[record(5) + 0x23], ROUTE_101.1);
}

#[test]
fn the_stamp_is_checked_against_the_slot_counter() {
    let block = SaveBlock1 {
        npc_objects: Some(snapshot(vec![youngster()])),
        ..SaveBlock1::default()
    };
    let mut bytes = block.to_bytes(0);
    block.stamp_generation(&mut bytes, 0x0102_0304);
    assert_eq!(bytes[record(0) + 0x23], 0x04);
    assert_eq!(bytes[record(3) + 0x23], 0x01);

    let mut loaded = SaveBlock1::from_bytes(&bytes, 0).unwrap();
    loaded.require_generation(&bytes, 0x0102_0304);
    assert_eq!(loaded.npc_objects, block.npc_objects);

    // A later write by a build that knows nothing of the snapshot leaves it, unstamped.
    let mut stale = SaveBlock1::from_bytes(&bytes, 0).unwrap();
    stale.require_generation(&bytes, 0x0102_0305);
    assert_eq!(stale.npc_objects, None);
}

#[test]
fn the_block_round_trips_the_snapshot_and_a_legacy_block_has_none() {
    let mut block = SaveBlock1::default();
    assert!(SaveBlock1::from_bytes(&block.to_bytes(0), 0)
        .unwrap()
        .npc_objects
        .is_none());
    block.npc_objects = Some(snapshot(vec![youngster()]));
    let decoded = SaveBlock1::from_bytes(&block.to_bytes(0), 0).unwrap();
    assert_eq!(decoded.npc_objects, block.npc_objects);
}

fn trainer_template() -> SavedNpcTemplate {
    SavedNpcTemplate {
        local_id: 3,
        x: 21,
        y: -2,
        movement_type: WEST,
    }
}

fn with_templates(templates: Vec<SavedNpcTemplate>) -> SavedNpcObjects {
    snapshot(vec![youngster()])
        .with_templates(templates)
        .unwrap()
}

#[test]
fn a_template_override_sits_in_its_array_slot_at_the_upstream_offsets() {
    // `objectEventTemplates` is at 0xC70 (`include/global.h:1019`), each template 0x18 bytes
    // (`include/global.fieldmap.h:92-110`), and a template's slot is its `localId - 1`.
    assert_eq!(template(0), 0xC70);
    let bytes = patched(&with_templates(vec![trainer_template()]));
    let at = 0xC70 + 2 * 0x18;
    assert_eq!(bytes[at + 0x04..at + 0x06], 21i16.to_le_bytes(), "x");
    assert_eq!(bytes[at + 0x06..at + 0x08], (-2i16).to_le_bytes(), "y");
    assert_eq!(bytes[at + 0x09], WEST, "movementType");
    assert_eq!(bytes[at + 0x16], 1, "overridden");
    assert_eq!(bytes[template(0) + 0x16], 0);
    // `unused_9C2[6]` (`include/global.h:1014`) holds the saved map, then the stamp.
    assert_eq!(bytes[0x9C2..0x9C8], [ROUTE_101.0, ROUTE_101.1, 0, 0, 0, 0]);
    assert!(
        bytes[at..at + 0x04].iter().all(|&byte| byte == 0),
        "the fields the port does not model stay as the base held them"
    );
}

#[test]
fn template_overrides_round_trip_through_the_bytes() {
    let templates = vec![
        SavedNpcTemplate {
            local_id: 64,
            ..trainer_template()
        },
        trainer_template(),
    ];
    let saved = with_templates(templates);
    assert_eq!(
        saved.templates()[0],
        trainer_template(),
        "in local id order"
    );
    let decoded = SavedNpcObjects::from_bytes(&patched(&saved)).unwrap();
    assert_eq!(decoded, saved);

    let block = SaveBlock1 {
        npc_objects: Some(saved.clone()),
        ..SaveBlock1::default()
    };
    let decoded = SaveBlock1::from_bytes(&block.to_bytes(0), 0).unwrap();
    assert_eq!(
        decoded.npc_objects,
        Some(saved),
        "without the store's stamp"
    );
}

#[test]
fn a_snapshot_with_no_overrides_decodes_with_none_and_clears_the_ones_it_replaces() {
    assert!(snapshot(vec![youngster()]).templates().is_empty());
    let mut bytes = patched(&with_templates(vec![trainer_template()]));
    SavedNpcObjects::patch(Some(&snapshot(vec![youngster()])), &mut bytes);
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    assert!(decoded.templates().is_empty());
}

#[test]
fn a_snapshot_written_before_overrides_were_recorded_has_none() {
    // Its template region is whatever the base held -- zero, or an upstream template array whose
    // `padding3` bytes may hold anything -- and the snapshot does not say it records templates.
    let mut bytes = patched(&with_templates(vec![trainer_template()]));
    bytes[record(0) + MARKER_OFFSET] &= !TEMPLATES_RECORDED_BIT;
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    assert!(decoded.templates().is_empty());
    assert_eq!(decoded.objects(), [youngster()], "the objects still load");

    let mut legacy = vec![0xFFu8; SaveBlock1::PAYLOAD_LEN];
    legacy[record(0) + MARKER_OFFSET] = OBJECT_EVENT_MARKER_BIT;
    legacy[record(0)] = 0;
    assert!(SavedNpcObjects::from_bytes(&legacy)
        .unwrap()
        .templates()
        .is_empty());
}

#[test]
fn overrides_a_build_without_them_left_behind_are_not_read() {
    let block = SaveBlock1 {
        npc_objects: Some(with_templates(vec![trainer_template()])),
        ..SaveBlock1::default()
    };
    let mut bytes = block.to_bytes(0);
    block.stamp_generation(&mut bytes, 7);
    let loaded = SaveBlock1::from_bytes(&bytes, 0).unwrap();
    assert_eq!(loaded.npc_objects, block.npc_objects);

    // An older build rewrote the file: it kept the template bytes and the bit, restamped the
    // snapshot, and (here) named another map.
    let mut rewritten = bytes;
    for (index, byte) in 8u32.to_le_bytes().into_iter().enumerate() {
        rewritten[record(index) + 0x23] = byte;
    }
    let decoded = SavedNpcObjects::from_bytes(&rewritten).unwrap();
    assert!(decoded.templates().is_empty(), "the stamp moved on");

    // No later stamp, whatever its low byte, or map is mistaken for the one the overrides were
    // written under: the binding holds the map and stamp exactly.
    for later in 8..=1024u32 {
        for (index, byte) in later.to_le_bytes().into_iter().enumerate() {
            rewritten[record(index) + 0x23] = byte;
        }
        assert!(SavedNpcObjects::from_bytes(&rewritten)
            .unwrap()
            .templates()
            .is_empty());
    }

    for map_num in (0..=u8::MAX).filter(|&num| num != ROUTE_101.1) {
        let mut moved = bytes;
        moved[record(MAP_NUM_RECORD) + 0x23] = map_num;
        assert!(SavedNpcObjects::from_bytes(&moved)
            .unwrap()
            .templates()
            .is_empty());
    }
}

#[test]
fn a_template_naming_a_slot_twice_or_outside_the_array_is_refused() {
    let snapshot = snapshot(vec![youngster()]);
    assert!(snapshot
        .clone()
        .with_templates(vec![trainer_template(), trainer_template()])
        .is_none());
    for local_id in [0, 65] {
        assert!(snapshot
            .clone()
            .with_templates(vec![SavedNpcTemplate {
                local_id,
                ..trainer_template()
            }])
            .is_none());
    }
}

#[test]
fn withdrawing_a_snapshot_withdraws_its_overrides() {
    let mut bytes = patched(&with_templates(vec![trainer_template()]));
    SavedNpcObjects::patch(None, &mut bytes);
    assert_eq!(SavedNpcObjects::from_bytes(&bytes), None);
}
