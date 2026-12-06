//! Loading five-sector slots and migrating them on the next save.

use super::*;

#[test]
fn a_legacy_five_sector_slot_loads_ok_and_is_migrated_on_the_next_save() {
    let mut store = SaveStore::new();
    write_legacy_era_slot(&mut store, 1, 3, 1);

    let outcome = store.load();
    assert_eq!(
        outcome.status,
        SaveStatus::Ok,
        "a five-sector slot must still load as intact"
    );
    assert_eq!(outcome.block2, sample_block2());
    assert_eq!(outcome.block1.money, sample_block1().money);
    assert_eq!(store.save_counter(), 1);

    // The next save must rewrite a complete, upstream-shaped 14-sector
    // generation -- migrating the file out of the legacy format.
    store.save(&outcome.block1, &outcome.block2);
    let newest_slot = usize::try_from(store.save_counter() % 2).unwrap();
    for id in 0..NUM_SECTORS_PER_SLOT_U16 {
        let pos = store.find_sector_in_slot(newest_slot, id);
        assert!(store
            .read_physical(newest_slot, pos)
            .is_valid(sector_payload_len(id).unwrap()));
    }
    assert_eq!(store.load().status, SaveStatus::Ok);
}

#[test]
fn a_legacy_slot_at_every_old_rotation_loads_ok() {
    for rotation in 0..5u16 {
        let mut store = SaveStore::new();
        write_legacy_era_slot(&mut store, 0, rotation, 0);
        assert_eq!(
            store.load().status,
            SaveStatus::Ok,
            "legacy rotation {rotation} must load"
        );
    }
}

/// A signed sector anywhere in physical positions 5-13 proves this slot
/// was written by the 14-sector code, not the five-sector writer, even if that sector's own checksum is
/// damaged. Such a slot must never be silently "healed" into a legacy
/// read: a genuinely torn full-slot write must surface as damage the
/// other slot's generation recovers from, not as a false Ok.
#[test]
fn a_stray_signed_tail_sector_disqualifies_legacy_recovery() {
    let mut store = SaveStore::new();
    write_legacy_era_slot(&mut store, 0, 0, 0);

    // A checksum-damaged (but signature-valid) sector at a physical
    // position the legacy era never touched.
    let bogus = Sector::write(SECTOR_ID_PKMN_STORAGE_START, &[0xAB; 10], 1);
    store.write_physical(0, usize::from(SECTOR_ID_PKMN_STORAGE_START), &bogus);
    store.corrupt_byte(
        0,
        usize::from(SECTOR_ID_PKMN_STORAGE_START),
        SECTOR_DATA_SIZE,
    );

    let outcome = store.load();
    assert_eq!(
        outcome.status,
        SaveStatus::Corrupt,
        "a stray signed tail sector must never be accepted as an intact legacy slot"
    );
    assert_eq!(store.save_counter(), 0);
}

/// A slot with a genuinely torn full-14 write (some ids missing or
/// invalid, no legacy shape) must never be silently accepted; `load`
/// must also never mutate the underlying flash bytes while validating.
#[test]
fn a_torn_full_slot_write_is_reported_corrupt_and_load_never_mutates_flash() {
    let mut store = SaveStore::new();
    store.save(&sample_block1(), &sample_block2());
    store.save(&sample_block1(), &sample_block2());

    // Damage one PokemonStorage sector in the newest (otherwise intact)
    // slot: this must not be silently ignored as "unmodelled".
    let newest_slot = usize::try_from(store.save_counter() % 2).unwrap();
    let pos = store.find_sector_in_slot(newest_slot, SECTOR_ID_PKMN_STORAGE_START);
    store.corrupt_byte(newest_slot, pos, 0);
    let older_slot = 1 - newest_slot;
    let older_pos = store.find_sector_in_slot(older_slot, SECTOR_ID_SAVEBLOCK2);
    store.corrupt_byte(older_slot, older_pos, 0);

    let before = store.flash_image().to_vec();
    let outcome = store.load();
    assert_eq!(
        outcome.status,
        SaveStatus::Corrupt,
        "damage to a modelled sector must never be masked, even in the unmodelled range"
    );
    assert_eq!(
        store.flash_image(),
        &before[..],
        "load must never mutate the underlying flash image"
    );
}

/// A newer five-sector generation beside an older full slot (a build
/// downgrade or an assembled image): `load` adopts the newer progress and
/// carries the full slot's verified storage forward under `Ok`.
#[test]
fn a_newer_legacy_slot_merges_its_blocks_with_the_older_full_slots_storage() {
    let mut store = SaveStore::new();
    // Slot 1 (odd counter 3): a genuine full 14-sector generation with
    // distinctive storage bytes.
    let block1 = sample_block1();
    let block2 = sample_block2();
    let block2_bytes = block2.to_bytes();
    let block1_bytes = block1.to_bytes(block2.encryption_key);
    let storage_bytes = vec![0xABu8; PKMN_STORAGE_PAYLOAD_LEN];
    for id in 0..NUM_SECTORS_PER_SLOT_U16 {
        let len = sector_payload_len(id).unwrap();
        let payload: &[u8] = if id == SECTOR_ID_SAVEBLOCK2 {
            &block2_bytes[..len]
        } else if id < SECTOR_ID_PKMN_STORAGE_START {
            let offset = usize::from(id - SECTOR_ID_SAVEBLOCK1_START) * SECTOR_DATA_SIZE;
            &block1_bytes[offset..offset + len]
        } else {
            let offset = usize::from(id - SECTOR_ID_PKMN_STORAGE_START) * SECTOR_DATA_SIZE;
            &storage_bytes[offset..offset + len]
        };
        store.write_physical(1, usize::from(id), &Sector::write(id, payload, 3));
    }
    // Slot 0 (even counter 4): a legacy-shaped (ids 0-4 only) generation
    // with a NEWER counter than slot 1's real generation.
    write_legacy_era_slot(&mut store, 0, 0, 4);

    let outcome = store.load();
    assert_eq!(
        outcome.status,
        SaveStatus::Ok,
        "both the legacy and the full slot are individually intact"
    );
    assert_eq!(
        store.save_counter(),
        4,
        "the newer legacy generation's counter is adopted, not the older full slot's"
    );
    assert_eq!(
        &store.base_pokemon_storage[..],
        &storage_bytes[..],
        "the full slot's real storage bytes must still be carried forward"
    );
}

/// A newer five-sector slot keeps its progress; the older full slot
/// contributes only its opaque `PokemonStorage`.
#[test]
fn migrating_a_newer_legacy_slot_keeps_its_progress_and_the_full_slot_storage() {
    let block2 = sample_block2();
    let older_block1 = SaveBlock1 {
        money: 111,
        ..sample_block1()
    };
    let newer_block1 = SaveBlock1 {
        money: 222,
        ..sample_block1()
    };
    let storage_bytes = vec![0xABu8; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    write_full_slot(&mut store, 1, &older_block1, &block2, &storage_bytes, 3);
    write_legacy_slot(&mut store, 0, &newer_block1, &block2, 4);

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(
        outcome.block1.money, newer_block1.money,
        "the newer legacy generation's player progress must survive migration"
    );
    assert_eq!(
        &store.base_pokemon_storage[..],
        &storage_bytes[..],
        "the older full slot's opaque storage must still be carried forward"
    );
}

/// Counter parity binds a generation to a physical slot only through
/// `SaveStore::save`; an assembled image can break it. The merge must take
/// `PokemonStorage` from the full slot the scan found, not the parity slot.
#[test]
fn a_legacy_full_merge_takes_storage_from_the_scanned_full_slot() {
    let block2 = sample_block2();
    let older_block1 = SaveBlock1 {
        money: 111,
        ..sample_block1()
    };
    let newer_block1 = SaveBlock1 {
        money: 222,
        ..sample_block1()
    };
    let storage_bytes = vec![0xABu8; PKMN_STORAGE_PAYLOAD_LEN];

    // Both counters share the legacy head's parity, so resolving the
    // donor slot through `physical_slot_for_counter` lands back on the
    // legacy slot itself.
    for (legacy_slot, legacy_counter, full_counter) in [(0usize, 6u32, 4u32), (1, 7, 5)] {
        let full_slot = 1 - legacy_slot;
        let mut store = SaveStore::new();
        write_full_slot(
            &mut store,
            full_slot,
            &older_block1,
            &block2,
            &storage_bytes,
            full_counter,
        );
        write_legacy_slot(
            &mut store,
            legacy_slot,
            &newer_block1,
            &block2,
            legacy_counter,
        );

        let outcome = store.load();
        assert_eq!(outcome.status, SaveStatus::Ok);
        assert_eq!(
            store.save_counter(),
            legacy_counter,
            "the newer legacy generation's counter is still adopted"
        );
        assert_eq!(
            outcome.block1.money, newer_block1.money,
            "the newer legacy generation's progress must survive"
        );
        assert_eq!(
            &store.base_pokemon_storage[..],
            &storage_bytes[..],
            "storage must come from the full slot the scan found, not from \
             whichever slot the donor counter's parity happens to name"
        );
    }
}

/// A legacy five-sector write over an imported full-generation slot
/// leaves that generation's tail sectors, still checksum-valid under
/// their own older counter, in positions 5-13. `scan_slot` must accept
/// the newer legacy progress despite that signed tail, and storage must
/// still come from the newest complete generation, not the stale tail.
#[test]
fn a_legacy_era_save_over_an_imported_image_keeps_its_progress_and_storage() {
    let block2 = sample_block2();
    // A distinct SaveBlock2 (and so encryption key) for the legacy
    // write: reusing `block2` would hide a regression where a stale
    // tail sector for id 0 overwrites the legacy head's own, since
    // identical bytes make that overwrite unobservable.
    let legacy_block2 = SaveBlock2 {
        player_trainer_id: [0x11; TRAINER_ID_LENGTH],
        encryption_key: 0x1111_2222,
        ..sample_block2()
    };
    let counter_13_block1 = SaveBlock1 {
        money: 13,
        ..sample_block1()
    };
    let counter_14_block1 = SaveBlock1 {
        money: 14,
        ..sample_block1()
    };
    let counter_15_block1 = SaveBlock1 {
        money: 15,
        ..sample_block1()
    };

    let mut store = SaveStore::new();
    // Twelve throwaway generations rotate the store to the exact
    // physical layout that two real, ordinary rotated full saves at
    // counters 13 and 14 leave behind, both landing in slot 1 then slot
    // 0 by parity, exactly as `SaveStore::save` would in play.
    for _ in 0..12 {
        store.save(&sample_block1(), &block2);
    }
    assert_eq!(store.save_counter(), 12);

    store.base_pokemon_storage.fill(0x0D);
    store.save(&counter_13_block1, &block2);
    assert_eq!(store.save_counter(), 13);
    assert_eq!(store.last_written_sector(), 13);
    let counter_13_storage = store.base_pokemon_storage.clone();

    store.base_pokemon_storage.fill(0x0E);
    store.save(&counter_14_block1, &block2);
    assert_eq!(store.save_counter(), 14);
    assert_eq!(store.last_written_sector(), 0);
    let counter_14_storage = store.base_pokemon_storage.clone();
    assert_ne!(&counter_13_storage[..], &counter_14_storage[..]);

    // The legacy writer touches only physical positions 0-4, leaving the
    // signed counter-13 tail from the imported full generation (slot 1,
    // physical positions 5-13) in place underneath it. That tail
    // includes id 0 (SaveBlock2) at physical position 13.
    write_legacy_slot(&mut store, 1, &counter_15_block1, &legacy_block2, 15);

    let outcome = store.load();
    assert_eq!(
        outcome.status,
        SaveStatus::Ok,
        "a stale, strictly-older signed tail must not disqualify the newer legacy generation"
    );
    assert_eq!(
        store.save_counter(),
        15,
        "the legacy generation's own counter must be adopted, not the stale tail's"
    );
    assert_eq!(
        outcome.block1.money, counter_15_block1.money,
        "the counter-15 legacy generation's progress must win"
    );
    assert_eq!(
        outcome.block2, legacy_block2,
        "the legacy generation's own SaveBlock2 must win, not the stale tail's id-0 remnant"
    );
    assert_eq!(
        store.last_written_sector(),
        0,
        "rotation must be recovered from the legacy head's own id 0, not the stale tail's"
    );
    assert_eq!(
        &store.base_pokemon_storage[..],
        &counter_14_storage[..],
        "the newest complete storage generation must win, not the stale incomplete tail"
    );
}

/// Both slots hold five-sector legacy heads over still-signed full
/// tails, the shape a five-sector writer leaves after two saves over an
/// imported image. With no full-format slot to donate from, `load` must
/// take storage from the newest complete verified tail rather than zero
/// it.
#[test]
fn two_legacy_slots_over_an_imported_image_keep_the_newest_verified_tail() {
    let block2 = sample_block2();
    let legacy_block2 = SaveBlock2 {
        player_trainer_id: [0x11; TRAINER_ID_LENGTH],
        encryption_key: 0x1111_2222,
        ..sample_block2()
    };
    let counter_15_block1 = SaveBlock1 {
        money: 15,
        ..sample_block1()
    };
    let counter_16_block1 = SaveBlock1 {
        money: 16,
        ..sample_block1()
    };

    let mut store = SaveStore::new();
    // Rotate to the layout two ordinary full saves at counters 13 and 14
    // leave: counter 13 in slot 1 at rotation 13, counter 14 in slot 0
    // at rotation 0 -- exactly what an imported cartridge image holds.
    for _ in 0..12 {
        store.save(&sample_block1(), &block2);
    }
    store.base_pokemon_storage.fill(0x0D);
    store.save(&sample_block1(), &block2);
    assert_eq!(store.save_counter(), 13);
    store.base_pokemon_storage.fill(0x0E);
    store.save(&sample_block1(), &block2);
    assert_eq!(store.save_counter(), 14);
    assert_eq!(store.last_written_sector(), 0);
    let counter_14_storage = store.base_pokemon_storage.clone();

    // Two five-sector saves, into slot 1 then slot 0 by parity. Slot 0's
    // counter-14 tail keeps ids 5-13 at positions 5-13 (rotation zero),
    // a complete storage generation; slot 1's counter-13 tail is the
    // rotation-13 remnant, missing id 5, and so cannot donate.
    write_legacy_slot(&mut store, 1, &counter_15_block1, &legacy_block2, 15);
    write_legacy_slot(&mut store, 0, &counter_16_block1, &legacy_block2, 16);

    let outcome = store.load();
    assert_eq!(
        outcome.status,
        SaveStatus::Ok,
        "each slot is an intact legacy generation over a strictly-older signed tail"
    );
    assert_eq!(
        store.save_counter(),
        16,
        "the newer legacy head's own counter must be adopted"
    );
    assert_eq!(
        outcome.block1.money, counter_16_block1.money,
        "the newer legacy generation's progress must win"
    );
    assert_eq!(
        outcome.block2, legacy_block2,
        "progress must come from the legacy head, never from a tail remnant"
    );
    assert_eq!(
        store.last_written_sector(),
        0,
        "rotation must still be recovered from the legacy head's own id 0"
    );
    assert_eq!(
        &store.base_pokemon_storage[..],
        &counter_14_storage[..],
        "the boxed Pokemon still present in the adopted slot's verified tail must \
         survive, not be zeroed and then overwritten by the next save"
    );
}

/// The same loss with only one accepted slot: a legacy head over a
/// complete, strictly-older signed tail while the other slot is fully
/// erased. `resolve` reaches this through its single-slot arms rather
/// than [`SaveStore::resolve_both_ok`], so the donor must be offered
/// there too.
#[test]
fn a_lone_legacy_slot_still_donates_its_own_verified_storage_tail() {
    let block2 = sample_block2();
    let older_block1 = SaveBlock1 {
        money: 111,
        ..sample_block1()
    };
    let newer_block1 = SaveBlock1 {
        money: 222,
        ..sample_block1()
    };
    let storage_bytes = vec![0xABu8; PKMN_STORAGE_PAYLOAD_LEN];

    let mut store = SaveStore::new();
    // Slot 1 held a full generation at counter 2; a five-sector write at
    // counter 3 replaced positions 0-4 only. Slot 0 is untouched flash.
    write_full_slot(&mut store, 1, &older_block1, &block2, &storage_bytes, 2);
    write_legacy_slot(&mut store, 1, &newer_block1, &block2, 3);

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(store.save_counter(), 3);
    assert_eq!(
        outcome.block1.money, newer_block1.money,
        "progress still comes from the legacy head, never the stale tail"
    );
    assert_eq!(
        &store.base_pokemon_storage[..],
        &storage_bytes[..],
        "the tail's verified storage must survive even with no second slot"
    );
}

/// Ids 1 and 2 are both full-length `SaveBlock1` chunks, so exchanging their
/// unchecksummed footer ids at the sectors' physical positions keeps both
/// sectors valid while no five-sector writer rotation could have laid them
/// out that way.
fn exchange_save_block1_ids_1_and_2(store: &mut SaveStore, slot: usize, rotation: usize) {
    let first = (1 + rotation) % 5;
    let second = (2 + rotation) % 5;
    relabel_footer_id(store, slot, first, 2);
    relabel_footer_id(store, slot, second, 1);
    for position in [first, second] {
        assert!(
            store
                .read_physical(slot, position)
                .is_valid(sector_payload_len(1).unwrap()),
            "the exchange must leave both sectors checksum-valid"
        );
    }
}

/// A head whose ids sit in no five-sector writer rotation is no legacy
/// generation, whatever rotation it started from: it reads as damage, so the
/// intact full generation in the other slot is what loads, as it does for any
/// other refused legacy head ([`resolve`]'s `(Ok, Error)` row).
///
/// [`resolve`]: super::super::survey::resolve
#[test]
fn an_exchanged_id_legacy_head_falls_back_to_the_other_intact_slot() {
    let older_block1 = SaveBlock1 {
        money: 111,
        ..sample_block1()
    };
    let newer_block1 = SaveBlock1 {
        money: 222,
        ..sample_block1()
    };
    let block2 = sample_block2();
    let storage_bytes = vec![0xABu8; PKMN_STORAGE_PAYLOAD_LEN];
    for rotation in 0..5u16 {
        let mut store = SaveStore::new();
        // Counter 2 lives in slot 0, counter 3 in slot 1.
        write_full_slot(&mut store, 0, &older_block1, &block2, &storage_bytes, 2);
        write_legacy_slot_rotated(&mut store, 1, &newer_block1, &block2, 3, rotation);
        exchange_save_block1_ids_1_and_2(&mut store, 1, usize::from(rotation));

        let scan = store.scan_slot(1);
        assert_eq!(scan.integrity, SlotIntegrity::Error, "rotation {rotation}");
        assert!(!scan.legacy, "rotation {rotation}");

        let outcome = store.load();
        assert_eq!(outcome.status, SaveStatus::Error, "rotation {rotation}");
        assert_eq!(store.save_counter(), 2, "rotation {rotation}");
        assert_eq!(
            outcome.block1.money, older_block1.money,
            "rotation {rotation}: the refused head's chunks must not load"
        );
        assert_eq!(
            &store.base_pokemon_storage[..],
            &storage_bytes[..],
            "rotation {rotation}"
        );
    }
}

/// With no other slot to fall back to, a refused legacy head reads Corrupt
/// at counter zero rather than loading as an intact generation.
#[test]
fn an_exchanged_id_legacy_head_with_no_other_slot_reads_corrupt() {
    for rotation in 0..5u16 {
        let mut store = SaveStore::new();
        write_legacy_slot_rotated(
            &mut store,
            1,
            &sample_block1(),
            &sample_block2(),
            3,
            rotation,
        );
        exchange_save_block1_ids_1_and_2(&mut store, 1, usize::from(rotation));

        let outcome = store.load();
        assert_eq!(outcome.status, SaveStatus::Corrupt, "rotation {rotation}");
        assert_eq!(store.save_counter(), 0, "rotation {rotation}");
    }
}

/// Every checksum-valid arrangement of ids 0-4 over positions 0-4 under one
/// counter: exactly the five rotations the five-sector writer produced are
/// intact legacy heads, the other 115 are not.
#[test]
fn only_the_five_writer_rotations_of_a_legacy_head_are_intact() {
    fn permutations(items: &mut [usize], k: usize, out: &mut Vec<Vec<usize>>) {
        if k == items.len() {
            out.push(items.to_vec());
            return;
        }
        for i in k..items.len() {
            items.swap(k, i);
            permutations(items, k + 1, out);
            items.swap(k, i);
        }
    }

    let mut reference = SaveStore::new();
    write_legacy_slot(&mut reference, 1, &sample_block1(), &sample_block2(), 3);
    let sectors: Vec<Sector> = (0..5).map(|id| reference.read_physical(1, id)).collect();

    let mut arrangements = Vec::new();
    permutations(&mut [0, 1, 2, 3, 4], 0, &mut arrangements);
    assert_eq!(arrangements.len(), 120);

    let mut intact = 0;
    for arrangement in &arrangements {
        // `arrangement[position]` is the id placed at `position`.
        let mut store = SaveStore::new();
        for (position, &id) in arrangement.iter().enumerate() {
            store.write_physical(1, position, &sectors[id]);
        }
        let is_writer_rotation = (0..5).any(|rotation| {
            arrangement
                .iter()
                .enumerate()
                .all(|(position, &id)| position == (id + rotation) % 5)
        });
        let scan = store.scan_slot(1);
        assert_eq!(
            scan.integrity == SlotIntegrity::Ok && scan.legacy,
            is_writer_rotation,
            "arrangement {arrangement:?}"
        );
        if is_writer_rotation {
            intact += 1;
        }
    }
    assert_eq!(intact, 5);
}

/// The rotation rule always gates the legacy classification, but gates `Ok` only when
/// the 14 ids are not all checksum-valid.
#[test]
fn an_intact_slot_is_legacy_only_when_a_coherent_head_leads_a_stale_tail() {
    let storage = vec![0x0E; PKMN_STORAGE_PAYLOAD_LEN];

    // (a)
    let mut store = SaveStore::new();
    write_legacy_slot(&mut store, 0, &sample_block1(), &sample_block2(), 16);
    let scan = store.scan_slot(0);
    assert_eq!(scan.integrity, SlotIntegrity::Ok, "(a)");
    assert!(scan.legacy, "(a)");

    // (b)
    let mut store = SaveStore::new();
    write_full_slot(
        &mut store,
        0,
        &sample_block1(),
        &sample_block2(),
        &storage,
        14,
    );
    write_legacy_slot(&mut store, 0, &sample_block1(), &sample_block2(), 16);
    for id in 0..NUM_SECTORS_PER_SLOT_U16 {
        let position = store.find_sector_in_slot(0, id);
        assert!(
            store
                .read_physical(0, position)
                .is_valid(sector_payload_len(id).unwrap()),
            "(b) id {id} must be checksum-valid"
        );
    }
    let scan = store.scan_slot(0);
    assert_eq!(scan.integrity, SlotIntegrity::Ok, "(b)");
    assert!(scan.legacy, "(b): a coherent head leads the older tail");
    assert_eq!(scan.counter, 16, "(b): the head's counter is adopted");

    // (c)
    let mut store = SaveStore::new();
    write_full_slot(
        &mut store,
        0,
        &sample_block1(),
        &sample_block2(),
        &storage,
        14,
    );
    let scan = store.scan_slot(0);
    assert_eq!(scan.integrity, SlotIntegrity::Ok, "(c)");
    assert!(!scan.legacy, "(c)");
}

/// The residual the rotation rule leaves: upstream's all-14-ids rule keeps the slot `Ok`.
#[test]
fn an_exchanged_id_head_over_a_complete_tail_is_ok_but_not_legacy() {
    let storage = vec![0x0E; PKMN_STORAGE_PAYLOAD_LEN];
    let mut store = SaveStore::new();
    write_full_slot(
        &mut store,
        0,
        &sample_block1(),
        &sample_block2(),
        &storage,
        14,
    );
    write_legacy_slot(&mut store, 0, &sample_block1(), &sample_block2(), 16);
    exchange_save_block1_ids_1_and_2(&mut store, 0, 0);

    let scan = store.scan_slot(0);
    assert_eq!(scan.integrity, SlotIntegrity::Ok);
    assert!(!scan.legacy);
    assert_eq!(
        scan.counter, 14,
        "without the legacy claim the head's counter 16 is not adopted"
    );
}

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
