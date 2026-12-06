//! A full slot beside a five-sector legacy head: which generation wins, and
//! that every later save survives the reload.

use super::*;

/// Flips `mask` in the footer counter of the sector at `position`; the
/// checksum does not cover the counter, so the sector stays valid.
fn flip_footer_counter_bits(store: &mut SaveStore, slot: usize, position: usize, mask: u8) {
    let mut bytes = *store.read_physical(slot, position).as_bytes();
    bytes[SECTOR_SIZE - size_of::<u32>()] ^= mask;
    store.write_physical(slot, position, &Sector::from_bytes(bytes));
}

fn distinct_progress() -> (SaveBlock1, SaveBlock1) {
    (
        SaveBlock1 {
            money: 111,
            ..sample_block1()
        },
        SaveBlock1 {
            money: 222,
            ..sample_block1()
        },
    )
}

/// One flipped bit in the last footer counter of an older full slot must not
/// make it look newer than the rotated legacy head beside it.
#[test]
fn a_damaged_last_footer_counter_does_not_make_an_older_full_slot_win() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];
    let last = NUM_SECTORS_PER_SLOT - 1;

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &older, &block2, &storage, 2);
    write_legacy_slot_rotated(&mut store, 1, &newer, &block2, 3, 1);
    flip_footer_counter_bits(&mut store, 0, last, 0x04);

    assert_eq!(store.read_physical(0, last).counter(), 6);
    assert!(store
        .read_physical(0, last)
        .is_valid(sector_payload_len(13).unwrap()));
    let full = store.scan_slot(0);
    assert_eq!(full.integrity, SlotIntegrity::Ok);
    assert!(!full.legacy);
    assert_eq!((full.counter, full.majority_counter), (6, Some(2)));
    let head = store.scan_slot(1);
    assert!(head.legacy);
    assert_eq!(head.counter, 3);

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block1.money, newer.money);
    assert_eq!(store.save_counter(), 3);
    assert_eq!(&store.base_pokemon_storage[..], &storage[..]);

    store.save(&outcome.block1, &outcome.block2);
    assert_eq!(store.save_counter(), 4);
    assert_eq!(store.load().block1.money, newer.money);
}

/// The damage must not hide a genuinely newer full slot either: the last
/// footer reads 0, which alone ranks the full slot below the legacy head's 3,
/// so only the majority counter 4 brings it back. The save that follows its
/// adoption must still win the next load.
#[test]
fn a_newer_full_slot_with_a_damaged_last_footer_still_loads_and_saves() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];
    let last = NUM_SECTORS_PER_SLOT - 1;

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 4);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    flip_footer_counter_bits(&mut store, 0, last, 0x04);
    assert_eq!(store.read_physical(0, last).counter(), 0);
    assert_eq!(store.scan_slot(0).majority_counter, Some(4));
    assert_eq!(store.scan_slot(1).counter, 3);

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block1.money, newer.money);

    let saved = SaveBlock1 {
        money: 333,
        ..newer
    };
    store.save(&saved, &outcome.block2);
    assert_eq!(store.load().block1.money, saved.money);
}

/// With no strict majority the last valid sector's counter is all there is,
/// and here it is the larger one.
#[test]
fn a_mixed_pair_without_a_majority_counter_compares_the_last_footer() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &older, &block2, &storage, 2);
    for position in NUM_SECTORS_PER_SLOT / 2..NUM_SECTORS_PER_SLOT {
        flip_footer_counter_bits(&mut store, 0, position, 0x04);
    }
    write_legacy_slot_rotated(&mut store, 1, &newer, &block2, 3, 1);

    assert_eq!(store.scan_slot(0).majority_counter, None);
    assert_eq!(store.load().block1.money, older.money);
}

/// A damaged last footer whose parity names the other slot must not send the
/// load to the older legacy slot, nor the next save over the full slot.
#[test]
fn a_newer_full_slot_with_an_odd_damaged_footer_loads_and_saves_from_its_own_slot() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];
    let last = NUM_SECTORS_PER_SLOT - 1;

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 4);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    flip_footer_counter_bits(&mut store, 0, last, 0x05);
    assert_eq!(store.read_physical(0, last).counter(), 1);
    assert_eq!(store.scan_slot(0).majority_counter, Some(4));

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block1.money, newer.money);
    assert_eq!(&store.base_pokemon_storage[..], &storage[..]);

    let saved = SaveBlock1 {
        money: 333,
        ..newer
    };
    store.save(&saved, &outcome.block2);
    assert_eq!(store.load().block1.money, saved.money);
}

/// A full slot whose every footer carries a counter of the other slot's
/// parity still wins on that counter, and `load` must copy it from its own
/// slot rather than from the legacy head the parity names.
#[test]
fn a_winning_full_slot_is_copied_from_its_own_slot_when_its_counter_names_the_other() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 5);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    assert_eq!(store.scan_slot(0).majority_counter, Some(5));

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block1.money, newer.money);
    assert_eq!(
        store.save_counter(),
        6,
        "one generation past the full slot's 5, so the next save lands in slot 1"
    );
}

/// Full slot 0 at generation 5 beside legacy generation 3: the full slot
/// wins, but generation 5's parity names slot 0 as the next write target. The
/// save after the load must go to slot 1 and leave the only full copy alone.
#[test]
fn a_save_after_an_opposite_parity_win_leaves_the_only_full_copy() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 5);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);

    let outcome = store.load();
    assert_eq!(outcome.block1.money, newer.money);

    let saved = SaveBlock1 {
        money: 333,
        ..newer
    };
    store.save(&saved, &outcome.block2);

    let kept = store.scan_slot(0);
    assert_eq!(
        (kept.integrity, kept.legacy, kept.counter),
        (SlotIntegrity::Ok, false, 5),
        "slot 0 must keep its generation-5 copy"
    );
    let written = store.scan_slot(1);
    assert_eq!(
        (written.integrity, written.legacy),
        (SlotIntegrity::Ok, false)
    );
    assert!(second_counter_is_newer(kept.counter, written.counter));
    assert_eq!(store.load().block1.money, saved.money);
}

/// With no strict majority the last footer is the full slot's counter. Seven
/// footers read 7 and seven read 6, so the winning slot 0 carries an odd
/// counter; the next save must still go to slot 1.
#[test]
fn a_save_after_a_no_majority_odd_footer_win_leaves_the_only_full_copy() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 6);
    for position in NUM_SECTORS_PER_SLOT / 2..NUM_SECTORS_PER_SLOT {
        flip_footer_counter_bits(&mut store, 0, position, 0x01);
    }
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    let before = store.scan_slot(0);
    assert_eq!((before.counter, before.majority_counter), (7, None));

    let outcome = store.load();
    assert_eq!(outcome.block1.money, newer.money);

    let saved = SaveBlock1 {
        money: 333,
        ..newer
    };
    store.save(&saved, &outcome.block2);
    let after = store.scan_slot(0);
    assert_eq!(
        (after.integrity, after.counter, after.majority_counter),
        (before.integrity, 7, None),
        "slot 0 must be left untouched"
    );
    assert_eq!(store.load().block1.money, saved.money);
}

/// Full slot 0 at generation 4 with its last footer damaged to `u32::MAX`
/// beside legacy generation 3. The first save lands in slot 1 at generation 5;
/// slot 0's surviving footer still outranks it on the next full/full load,
/// which copies slot 1 by parity. The save after that must not wrap to
/// generation 0 over slot 0 and lose to slot 1's 5.
#[test]
fn a_max_footer_outlier_keeps_every_later_save_across_reloads() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];
    let last = NUM_SECTORS_PER_SLOT - 1;

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 4);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    let mut bytes = *store.read_physical(0, last).as_bytes();
    bytes[SECTOR_SIZE - size_of::<u32>()..].copy_from_slice(&u32::MAX.to_le_bytes());
    store.write_physical(0, last, &Sector::from_bytes(bytes));
    assert_eq!(store.read_physical(0, last).counter(), u32::MAX);
    assert_eq!(store.scan_slot(0).majority_counter, Some(4));

    let outcome = store.load();
    assert_eq!(outcome.block1.money, newer.money);
    let first = SaveBlock1 {
        money: 333,
        ..newer.clone()
    };
    store.save(&first, &outcome.block2);
    let reloaded = store.load();
    assert_eq!(reloaded.block1.money, first.money);

    let second = SaveBlock1 {
        money: 444,
        ..newer.clone()
    };
    store.save(&second, &reloaded.block2);
    assert_eq!(store.load().block1.money, second.money, "latest save lost");

    let third = SaveBlock1 {
        money: 555,
        ..newer.clone()
    };
    store.save(&third, &reloaded.block2);
    assert_eq!(store.load().block1.money, third.money);
}

/// A damaged last footer that keeps the full slot's parity but reads newer
/// stays the adopted counter: it is what the next full/full comparison sees
/// in that slot, so a save numbered from the majority generation would lose
/// to it on the following load.
#[test]
fn a_save_after_an_upward_damaged_footer_of_the_same_parity_wins_the_next_load() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 4);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    flip_footer_counter_bits(&mut store, 0, NUM_SECTORS_PER_SLOT - 1, 0x02);
    assert_eq!(store.scan_slot(0).majority_counter, Some(4));

    let outcome = store.load();
    assert_eq!(outcome.block1.money, newer.money);
    let saved = SaveBlock1 {
        money: 333,
        ..newer
    };
    store.save(&saved, &outcome.block2);
    assert_eq!(store.load().block1.money, saved.money);
}

/// Full slot 0 generation 4 with its last footer damaged to 7 beside legacy
/// generation 3: the save after the mixed load writes generation 5 into slot
/// 1, and the following load must keep that save's stamped object state.
#[test]
fn a_save_after_an_odd_upward_damaged_footer_keeps_its_stamped_state() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, 4);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    flip_footer_counter_bits(&mut store, 0, NUM_SECTORS_PER_SLOT - 1, 0x03);
    assert_eq!(
        store.read_physical(0, NUM_SECTORS_PER_SLOT - 1).counter(),
        7
    );
    assert_eq!(store.scan_slot(0).majority_counter, Some(4));

    let outcome = store.load();
    assert_eq!(outcome.block1.money, newer.money);
    let mut saved = SaveBlock1 {
        money: 333,
        ..newer
    };
    saved.player_object_event.active = true;
    store.save(&saved, &outcome.block2);
    assert_eq!(store.save_counter(), 5);

    let reloaded = store.load();
    assert_eq!(reloaded.block1.money, saved.money);
    assert!(
        reloaded.block1.player_object_event.active,
        "the generation-5 save's stamped player object must survive"
    );
}

/// A full slot that wins on its majority generation 4 with a last footer
/// damaged to 0 must keep the objects stamped with generation 4.
#[test]
fn a_full_slot_with_a_zeroed_last_footer_keeps_its_generation_stamped_objects() {
    let (older, mut newer) = distinct_progress();
    newer.player_object_event.active = true;
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];
    let last = NUM_SECTORS_PER_SLOT - 1;

    let mut block1_bytes = newer.to_bytes(block2.encryption_key);
    newer.stamp_generation(&mut block1_bytes, 4);
    let block2_bytes = block2.to_bytes();
    let mut store = SaveStore::new();
    for id in 0..NUM_SECTORS_PER_SLOT_U16 {
        let len = sector_payload_len(id).unwrap();
        let payload: &[u8] = if id == SECTOR_ID_SAVEBLOCK2 {
            &block2_bytes[..len]
        } else if id < SECTOR_ID_PKMN_STORAGE_START {
            let offset = usize::from(id - SECTOR_ID_SAVEBLOCK1_START) * SECTOR_DATA_SIZE;
            &block1_bytes[offset..offset + len]
        } else {
            let offset = usize::from(id - SECTOR_ID_PKMN_STORAGE_START) * SECTOR_DATA_SIZE;
            &storage[offset..offset + len]
        };
        store.write_physical(0, usize::from(id), &Sector::write(id, payload, 4));
    }
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    flip_footer_counter_bits(&mut store, 0, last, 0x04);
    assert_eq!(store.read_physical(0, last).counter(), 0);
    assert_eq!(store.scan_slot(0).majority_counter, Some(4));

    let outcome = store.load();
    assert_eq!(
        outcome.block1.money, newer.money,
        "full slot payload adopted"
    );
    assert!(
        outcome.block1.player_object_event.active,
        "objects stamped with the payload generation 4 must survive (save_counter={})",
        store.save_counter()
    );
}

/// Full slot 0 with every footer at `u32::MAX` beside legacy generation 3.
/// The full slot wins; each later save must still win the next load across the
/// counter's wrap to 0.
#[test]
fn a_unanimous_max_footer_full_slot_keeps_every_later_save_across_reloads() {
    let (older, newer) = distinct_progress();
    let block2 = sample_block2();
    let storage = vec![0xAB; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 0, &newer, &block2, &storage, u32::MAX);
    write_legacy_slot_rotated(&mut store, 1, &older, &block2, 3, 1);
    assert_eq!(store.scan_slot(0).majority_counter, Some(u32::MAX));

    let mut outcome = store.load();
    assert_eq!(outcome.block1.money, newer.money);
    for money in [333, 444, 555, 666] {
        let saved = SaveBlock1 {
            money,
            ..newer.clone()
        };
        store.save(&saved, &outcome.block2);
        outcome = store.load();
        assert_eq!(outcome.block1.money, money, "latest save lost");
    }
}

/// A save numbered one generation past an opposite-parity win sits two
/// counters from its neighbour, which can straddle the wrap; counters further
/// apart keep upstream's plain order, so a damaged high footer still ranks as
/// it did.
#[test]
fn counter_order_reads_a_two_slot_gap_across_the_wrap_and_keeps_distant_counters_plain() {
    assert!(second_counter_is_newer(u32::MAX, 1));
    assert!(second_counter_is_newer(u32::MAX - 1, 0));
    assert!(!second_counter_is_newer(1, u32::MAX));
    assert!(!second_counter_is_newer(0, u32::MAX - 1));
    assert!(!second_counter_is_newer(u32::MAX, 3));
    assert!(second_counter_is_newer(3, u32::MAX));
    assert!(second_counter_is_newer(3, 0x8000_0004));
}
