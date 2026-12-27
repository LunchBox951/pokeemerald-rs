//! A single intact slot beside an empty or damaged one: which counter its
//! generation-stamped objects are checked against.

use super::*;

const LAST_POSITION: usize = NUM_SECTORS_PER_SLOT - 1;

#[derive(Debug, Clone, Copy)]
enum Sibling {
    Empty,
    Error,
}

/// Every intact slot (generation 1 lives in slot 1, generation 2 in slot 0)
/// beside each kind of sibling.
const LONE_SLOTS: [(u32, Sibling); 4] = [
    (1, Sibling::Empty),
    (1, Sibling::Error),
    (2, Sibling::Empty),
    (2, Sibling::Error),
];

fn stamped_progress(generation: u32) -> SaveBlock1 {
    let mut block1 = SaveBlock1 {
        money: 100 * generation,
        ..sample_block1()
    };
    block1.player_object_event.active = true;
    block1.player_object_event.current_elevation = 0;
    block1.player_object_event.previous_elevation = 3;
    block1.npc_objects = Some(sample_npc_snapshot());
    block1
}

/// Two ordinary saves, then the slot not holding `generation` is made
/// `sibling`.
fn lone_slot(generation: u32, sibling: Sibling) -> SaveStore {
    let mut store = SaveStore::new();
    store.save(&stamped_progress(1), &sample_block2());
    store.save(&stamped_progress(2), &sample_block2());
    let other = 1 - physical_slot_for_counter(generation);
    match sibling {
        Sibling::Empty => {
            for position in 0..NUM_SECTORS_PER_SLOT {
                store.write_physical(other, position, &Sector::empty());
            }
        }
        Sibling::Error => {
            let position = store.find_sector_in_slot(other, SECTOR_ID_SAVEBLOCK2);
            store.corrupt_byte(other, position, 0);
        }
    }
    store
}

fn expected_status(sibling: Sibling) -> SaveStatus {
    match sibling {
        Sibling::Empty => SaveStatus::Ok,
        Sibling::Error => SaveStatus::Error,
    }
}

/// Reopens the image and checks the intact slot is adopted under `adopted`,
/// returning the loaded block and the generation its stamps were held to.
fn reopen(store: &SaveStore, sibling: Sibling, adopted: u32) -> (SaveBlock1, u32) {
    let mut reopened = SaveStore::from_flash_image(store.flash_image()).unwrap();
    let resolution = resolve(&reopened.scan_slot(0), &reopened.scan_slot(1));
    assert_eq!(resolution.copy_from_slot, None);
    let outcome = reopened.load();
    assert_eq!(outcome.status, expected_status(sibling));
    assert_eq!(reopened.save_counter(), adopted);
    (outcome.block1, resolution.payload_generation)
}

fn assert_objects_kept(loaded: &SaveBlock1, generation: u32) {
    let saved = stamped_progress(generation);
    assert_eq!(loaded.money, saved.money, "payload adopted");
    assert_eq!(loaded.player_object_event, saved.player_object_event);
    assert_eq!(loaded.npc_objects, saved.npc_objects);
}

fn assert_objects_withdrawn(loaded: &SaveBlock1) {
    assert!(!loaded.player_object_event.active);
    assert_eq!(loaded.npc_objects, None);
}

/// The checksum does not cover the footer counter, so one flipped bit in the
/// last one leaves the slot intact and, at the same parity, still copied.
#[test]
fn a_lone_slot_with_a_damaged_last_footer_keeps_its_stamped_objects() {
    for (generation, sibling) in LONE_SLOTS {
        let mut store = lone_slot(generation, sibling);
        let slot = physical_slot_for_counter(generation);
        let (undamaged, stamped_under) = reopen(&store, sibling, generation);
        assert_eq!(stamped_under, generation);
        assert_objects_kept(&undamaged, generation);

        flip_footer_counter_bits(&mut store, slot, LAST_POSITION, 0x02);
        let damaged = generation ^ 0x02;
        let scan = store.scan_slot(slot);
        assert_eq!(scan.integrity, SlotIntegrity::Ok);
        assert_eq!(scan.counter, damaged);
        assert_eq!(scan.majority_counter, Some(generation));

        let (loaded, stamped_under) = reopen(&store, sibling, damaged);
        assert_objects_kept(&loaded, generation);
        assert_eq!(stamped_under, generation, "{generation} {sibling:?}");
    }
}

/// Seven footers against seven leave no majority, so the adopted counter
/// stands in: the stamps survive only where it is the generation they carry.
#[test]
fn a_lone_slot_with_split_footers_holds_its_stamps_to_the_adopted_counter() {
    for (generation, sibling) in LONE_SLOTS {
        let half = NUM_SECTORS_PER_SLOT / 2;
        for (damaged_positions, adopted) in [
            (0..half, generation),
            (half..NUM_SECTORS_PER_SLOT, generation ^ 0x02),
        ] {
            let mut store = lone_slot(generation, sibling);
            let slot = physical_slot_for_counter(generation);
            for position in damaged_positions {
                flip_footer_counter_bits(&mut store, slot, position, 0x02);
            }
            assert_eq!(store.scan_slot(slot).majority_counter, None);

            let (loaded, stamped_under) = reopen(&store, sibling, adopted);
            assert_eq!(stamped_under, adopted);
            if adopted == generation {
                assert_objects_kept(&loaded, generation);
            } else {
                assert_objects_withdrawn(&loaded);
            }
        }
    }
}

/// A flip that changes parity makes the other slot the one copied, as
/// upstream's `CopySaveSlotData` would; the intact slot's majority says
/// nothing about those bytes.
#[test]
fn a_parity_changing_footer_does_not_lend_its_majority_to_the_other_slot() {
    for (generation, sibling) in LONE_SLOTS {
        let mut store = lone_slot(generation, sibling);
        let slot = physical_slot_for_counter(generation);
        flip_footer_counter_bits(&mut store, slot, LAST_POSITION, 0x01);
        let damaged = generation ^ 0x01;

        let (loaded, stamped_under) = reopen(&store, sibling, damaged);
        assert_eq!(stamped_under, damaged);
        assert_objects_withdrawn(&loaded);
    }
}

/// A five-sector head's stale tail can outvote its five sectors, so the head
/// counter alone names the generation of what was copied.
#[test]
fn a_lone_legacy_head_is_not_outvoted_by_its_stale_tail() {
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];
    for (tail, head, sibling) in [
        (2, 4, Sibling::Empty),
        (2, 4, Sibling::Error),
        (3, 5, Sibling::Empty),
        (3, 5, Sibling::Error),
    ] {
        let slot = physical_slot_for_counter(head);
        let mut store = SaveStore::new();
        write_full_slot(
            &mut store,
            slot,
            &sample_block1(),
            &sample_block2(),
            &storage,
            tail,
        );
        write_legacy_slot_rotated(
            &mut store,
            slot,
            &sample_block1(),
            &sample_block2(),
            head,
            1,
        );
        if matches!(sibling, Sibling::Error) {
            write_full_slot(
                &mut store,
                1 - slot,
                &sample_block1(),
                &sample_block2(),
                &storage,
                1,
            );
            store.corrupt_byte(1 - slot, 0, 0);
        }
        let scan = store.scan_slot(slot);
        assert!(scan.legacy);
        assert_eq!(scan.majority_counter, Some(tail));

        let resolution = resolve(&store.scan_slot(0), &store.scan_slot(1));
        assert_eq!(resolution.status, expected_status(sibling));
        assert_eq!(resolution.counter, head);
        assert_eq!(resolution.payload_generation, head);
    }
}
