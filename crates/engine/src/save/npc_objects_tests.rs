use super::*;
use crate::save::block::SaveBlock1;

const ROUTE_101: (u8, u8) = (0, 16);
const WEST: u8 = 3;
const LOOK_AROUND: u8 = 1;
const SAVE_COUNTER: u32 = 9;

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
        range: Some((2, 3)),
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
    SavedNpcObjects::stamp(Some(snapshot), &mut bytes, SAVE_COUNTER);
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
fn a_records_range_sits_in_its_nibbles_and_is_flagged_and_sealed() {
    // `rangeX:4` is the low nibble and `rangeY:4` the high one of the byte at 0x19
    // (`include/global.fieldmap.h:239-243`); the record says it carries one in its padding, and
    // the stamp seals the records with a digest in the `padding2` of slots 7 to 14.
    let bytes = patched(&snapshot(vec![youngster()]));
    let at = record(0);
    assert_eq!(bytes[at + 0x19], 0x32);
    assert_eq!(bytes[at + 0x03] & 0x40, 0x40);
    assert_ne!(read_digest(&bytes), 0);
    assert_eq!(
        SavedNpcObjects::from_bytes(&bytes).unwrap().objects()[0].range,
        Some((2, 3))
    );
}

#[test]
fn a_zero_range_is_a_recorded_range_only_when_the_record_says_so() {
    // A save from before the range was recorded left byte 0x19 as the base held it -- zero
    // here -- and no flag: it decodes with no range, not with a recorded (0, 0).
    let legacy = SavedNpcObject {
        range: None,
        ..youngster()
    };
    let legacy_bytes = patched(&snapshot(vec![legacy]));
    assert_eq!(legacy_bytes[record(0) + 0x03] & 0x40, 0);
    let decoded = SavedNpcObjects::from_bytes(&legacy_bytes).unwrap();
    assert_eq!(decoded.objects()[0].range, None);

    let zero = SavedNpcObject {
        range: Some((0, 0)),
        ..youngster()
    };
    let zero_bytes = patched(&snapshot(vec![zero]));
    let decoded = SavedNpcObjects::from_bytes(&zero_bytes).unwrap();
    assert_eq!(decoded.objects()[0].range, Some((0, 0)));
}

#[test]
fn an_unrecorded_range_leaves_the_base_bytes_and_clears_a_stale_flag() {
    let mut bytes = vec![0xFFu8; SaveBlock1::PAYLOAD_LEN];
    let legacy = SavedNpcObject {
        range: None,
        ..youngster()
    };
    let saved = snapshot(vec![legacy]);
    SavedNpcObjects::patch(Some(&saved), &mut bytes);
    SavedNpcObjects::stamp(Some(&saved), &mut bytes, SAVE_COUNTER);
    assert_eq!(bytes[record(0) + 0x19], 0xFF, "range byte untouched");
    assert_eq!(bytes[record(0) + 0x03], 0xBF, "range flag cleared");
    assert_eq!(
        SavedNpcObjects::from_bytes(&bytes).unwrap().objects()[0].range,
        None
    );
}

#[test]
fn a_save_from_before_ranges_were_recorded_decodes_without_one() {
    // An earlier writer left the records without a digest; whatever its base held in the range
    // flag and byte, no range is trusted.
    let mut bytes = patched(&snapshot(vec![youngster()]));
    for index in 0..DIGEST_LEN {
        bytes[record(DIGEST_RECORD + index) + PADDING2_OFFSET] = 0;
    }
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    assert_eq!(decoded.objects().len(), 1);
    assert_eq!(decoded.objects()[0].range, None);
}

#[test]
fn a_range_an_older_writer_left_behind_is_not_trusted_after_it_restamps() {
    // A build that predates the range preserves its flag and byte while it rewrites the records
    // -- possibly of another object in the slot -- and stamps its own, later counter.
    let mut bytes = patched(&snapshot(vec![youngster()]));
    // Its `patch` rewrites the identity; its stamp is the one the digest lacks.
    let at = slot_record(1);
    bytes[at + LOCAL_ID_OFFSET] = 7;
    for (index, byte) in (SAVE_COUNTER + 1).to_le_bytes().into_iter().enumerate() {
        bytes[record(index) + PADDING2_OFFSET] = byte;
    }
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    assert_eq!(decoded.objects()[0].local_id, 7);
    assert_eq!(decoded.objects()[0].range, None);
}

#[test]
fn a_range_left_behind_by_seven_prior_writer_saves_is_not_restored_for_another_npc() {
    // The new writer saves NPC A (local id 1, range (2, 3)) in slot 1 at counter 9.
    let mut bytes = patched(&snapshot(vec![youngster()]));
    // The prior writer then reuses slot 1 for NPC B (local id 5) seven times, rewriting
    // identity and the stamp but leaving the flag bit, the range byte and the digest.
    let at = slot_record(1);
    bytes[at + LOCAL_ID_OFFSET] = 5;
    for (index, byte) in (SAVE_COUNTER + 7).to_le_bytes().into_iter().enumerate() {
        bytes[record(index) + PADDING2_OFFSET] = byte;
    }
    let decoded = SavedNpcObjects::from_bytes(&bytes).unwrap();
    let npc_b = decoded.objects()[0];
    assert_eq!(npc_b.local_id, 5);
    assert_eq!(npc_b.range, None, "NPC B must not inherit NPC A's range");
}

#[test]
fn a_range_wider_than_its_nibble_refuses_the_snapshot() {
    let wide = SavedNpcObject {
        range: Some((16, 0)),
        ..youngster()
    };
    assert_eq!(
        SavedNpcObjects::new(ROUTE_101.0, ROUTE_101.1, vec![wide]),
        None
    );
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
    // The edits above happen after the records were sealed, so the digest no longer matches and
    // no range is trusted; every other field decodes as saved.
    let unsealed = SavedNpcObject {
        range: None,
        ..youngster()
    };
    let carried = SavedNpcObject {
        map_group: 3,
        map_num: 7,
        range: None,
        ..in_slot(2)
    };
    assert_eq!(decoded.objects(), [unsealed, carried]);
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
fn the_block_round_trips_the_snapshot_through_its_public_serialization() {
    assert_eq!(youngster().range, Some((2, 3)));
    let block = SaveBlock1 {
        npc_objects: Some(snapshot(vec![youngster()])),
        ..SaveBlock1::default()
    };
    let decoded = SaveBlock1::from_bytes(&block.to_bytes(0), 0).unwrap();
    assert_eq!(decoded.npc_objects, block.npc_objects);

    let mut base = [0u8; SaveBlock1::PAYLOAD_LEN];
    block.patch_bytes(&mut base, 0);
    let patched = SaveBlock1::from_bytes(&base, 0).unwrap();
    assert_eq!(patched.npc_objects, block.npc_objects);
}

#[test]
fn the_block_round_trips_the_snapshot_and_a_legacy_block_has_none() {
    let mut block = SaveBlock1::default();
    assert!(SaveBlock1::from_bytes(&block.to_bytes(0), 0)
        .unwrap()
        .npc_objects
        .is_none());
    block.npc_objects = Some(snapshot(vec![youngster()]));
    let mut bytes = block.to_bytes(0);
    block.stamp_generation(&mut bytes, 5);
    let decoded = SaveBlock1::from_bytes(&bytes, 0).unwrap();
    assert_eq!(decoded.npc_objects, block.npc_objects);
}
