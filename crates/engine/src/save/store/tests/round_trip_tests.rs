//! Full-image geometry, save/load round trips, and sector rotation.

use super::*;
use crate::save::npc_objects::{SavedNpcObject, SavedNpcObjects};

#[test]
fn flash_image_keeps_full_physical_geometry() {
    assert_eq!(NUM_SECTORS_PER_SLOT, 14);
    assert_eq!(NUM_SECTORS, 32);
    assert_eq!(FLASH_IMAGE_LEN, 131_072);
    assert_eq!(SaveStore::physical_offset(0, 0), 0);
    assert_eq!(
        SaveStore::physical_offset(1, 0),
        NUM_SECTORS_PER_SLOT * SECTOR_SIZE,
        "slot 1 sits at upstream's 14-sector offset"
    );
}

#[test]
fn counter_comparison_is_wraparound_aware() {
    assert!(second_counter_is_newer(3, 7));
    assert!(!second_counter_is_newer(7, 3));
    assert!(!second_counter_is_newer(5, 5));
    assert!(second_counter_is_newer(u32::MAX, 0));
    assert!(!second_counter_is_newer(0, u32::MAX));
}

#[test]
fn fresh_store_loads_as_empty() {
    let mut store = SaveStore::new();
    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Empty);
    assert_eq!(store.save_counter(), 0);
    assert_eq!(store.last_written_sector(), 0);
}

/// What a writer without the generation stamp does on a save: patch the
/// position over the loaded bytes, leave every other byte, and advance the
/// counter.
fn write_without_a_generation_stamp(store: &mut SaveStore, pos: Coords16) {
    let mut block1_bytes = store.base_block1.clone();
    block1_bytes[..4].copy_from_slice(&[
        pos.x.to_le_bytes()[0],
        pos.x.to_le_bytes()[1],
        pos.y.to_le_bytes()[0],
        pos.y.to_le_bytes()[1],
    ]);
    let block2_bytes = store.base_block2.clone();
    let storage_bytes = store.base_pokemon_storage.clone();
    let new_last_written_sector = (store.last_written_sector + 1) % NUM_SECTORS_PER_SLOT_U16;
    let new_save_counter = store.save_counter.wrapping_add(1);
    let slot = physical_slot_for_counter(new_save_counter);
    for sector_id in 0..NUM_SECTORS_PER_SLOT_U16 {
        let data: &[u8] = if sector_id == SECTOR_ID_SAVEBLOCK2 {
            &block2_bytes[..]
        } else if sector_id < SECTOR_ID_PKMN_STORAGE_START {
            chunk_of(
                &block1_bytes[..],
                (sector_id - SECTOR_ID_SAVEBLOCK1_START) as usize,
            )
        } else {
            chunk_of(
                &storage_bytes[..],
                (sector_id - SECTOR_ID_PKMN_STORAGE_START) as usize,
            )
        };
        let physical = ((sector_id + new_last_written_sector) % NUM_SECTORS_PER_SLOT_U16) as usize;
        store.write_physical(
            slot,
            physical,
            &Sector::write(sector_id, data, new_save_counter),
        );
    }
    store.last_written_sector = new_last_written_sector;
    store.save_counter = new_save_counter;
    store.base_block1 = block1_bytes;
}

/// A save from this build, reopened and saved by an unstamped writer that walks
/// off the position and back to it, keeps the marker, coordinates and
/// elevation pair, all still consistent; only the counter stamp differs, so
/// the pair must not be trusted.
#[test]
fn an_old_build_save_back_at_the_same_position_leaves_the_pair_untrusted() {
    let mut store = SaveStore::new();
    let mut block1 = sample_block1();
    block1.player_object_event.active = true;
    block1.player_object_event.current_elevation = 0;
    block1.player_object_event.previous_elevation = 3;
    let block2 = sample_block2();
    store.save(&block1, &block2);
    assert!(store.load().block1.player_object_event.active, "fresh save");

    write_without_a_generation_stamp(&mut store, Coords16 { x: 11, y: -20 });
    write_without_a_generation_stamp(&mut store, block1.pos);
    let reopened = store.load().block1;
    assert_eq!(reopened.pos, block1.pos);
    assert!(
        !reopened.player_object_event.active,
        "a pair stamped by an earlier save must not be trusted"
    );
}

fn sample_npc_snapshot() -> SavedNpcObjects {
    let tile = Coords16 { x: 16, y: 8 };
    SavedNpcObjects::new(
        0,
        16,
        vec![SavedNpcObject {
            object_slot: 2,
            map_group: 0,
            map_num: 16,
            local_id: 1,
            movement_type: 1,
            facing_direction: 3,
            current_elevation: 0,
            previous_elevation: 4,
            initial: tile,
            current: tile,
            previous: tile,
            direction_sequence_index: 1,
        }],
    )
    .unwrap()
}

/// The non-player objects a save holds come back through the real sectors, and a later save
/// without a snapshot withdraws them rather than leaving stale records to be adopted.
#[test]
fn the_npc_snapshot_survives_a_save_and_a_snapshotless_save_withdraws_it() {
    let mut store = SaveStore::new();
    let mut block1 = sample_block1();
    block1.npc_objects = Some(sample_npc_snapshot());
    store.save(&block1, &sample_block2());
    assert_eq!(store.load().block1.npc_objects, block1.npc_objects);

    block1.npc_objects = None;
    store.save(&block1, &sample_block2());
    assert_eq!(store.load().block1.npc_objects, None);
}

/// An unstamped writer (this build's predecessor, or any that rewrites the file) advances the
/// counter and leaves the records in place: the snapshot, which it knows nothing about, is no
/// longer the state of the game and must not be applied.
#[test]
fn an_unstamped_rewrite_withdraws_the_npc_snapshot() {
    let mut store = SaveStore::new();
    let mut block1 = sample_block1();
    block1.npc_objects = Some(sample_npc_snapshot());
    store.save(&block1, &sample_block2());
    assert!(store.load().block1.npc_objects.is_some(), "fresh save");

    write_without_a_generation_stamp(&mut store, block1.pos);
    assert_eq!(store.load().block1.npc_objects, None);
}

/// An upstream-origin image -- `active` and `isPlayer` set, coordinates
/// matching `pos`, no marker, no port stamp (its `initialCoords` hold
/// upstream's own spawn coordinates) -- keeps its `(0, 4)` pair through a
/// load: only a marked record is held to the counter stamp.
#[test]
fn a_pristine_upstream_image_is_adopted_without_a_generation_stamp() {
    let mut store = SaveStore::new();
    let block1 = sample_block1();
    store.save(&block1, &sample_block2());
    let base = &mut store.base_block1;
    let slot = 0xA30;
    base[slot..slot + 0x24].fill(0);
    base[slot] = 0x01; // active:1
    base[slot + 0x02] = 0x01; // isPlayer:1
    base[slot + 0x0B] = 0x40; // current 0, previous 4
    base[slot + 0x0C..slot + 0x10].copy_from_slice(&[0x05, 0x00, 0x07, 0x00]);
    // `currentCoords` = `pos` + `MAP_OFFSET` (7): (17, -13).
    base[slot + 0x10..slot + 0x14].copy_from_slice(&[17, 0, 0xF3, 0xFF]);

    write_without_a_generation_stamp(&mut store, block1.pos);
    let event = store.load().block1.player_object_event;
    assert!(event.active, "an unmarked record carries no stamp to check");
    assert_eq!((event.current_elevation, event.previous_elevation), (0, 4));
}

#[test]
fn mail_in_the_party_and_pc_slots_survives_a_save_and_load() {
    use crate::save::{Mail, MAIL_COUNT};
    let mut block1 = sample_block1();
    for slot in [0, 5, 6, MAIL_COUNT - 1] {
        block1.mail[slot] = Mail {
            words: [0x0101 * u16::try_from(slot).unwrap() + 1; 9],
            player_name: [u8::try_from(slot).unwrap() + 1; 8],
            trainer_id: [9; 4],
            species: 0x0123,
            item_id: assets::items::ItemId::SHADOW_MAIL,
            padding: [0xA5, 0x5A],
        };
    }
    let mut store = SaveStore::new();
    store.save(&block1, &sample_block2());
    let reopened = store.load().block1;
    assert_eq!(reopened.mail, block1.mail);
}

#[test]
fn save_then_load_round_trips_identical_state() {
    let mut store = SaveStore::new();
    let block1 = sample_block1();
    let block2 = sample_block2();

    store.save(&block1, &block2);
    let outcome = store.load();

    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block2, block2);
    assert_eq!(outcome.block1.pos, block1.pos);
    assert_eq!(outcome.block1.location, block1.location);
    assert_eq!(outcome.block1.continue_game_warp, block1.continue_game_warp);
    assert_eq!(outcome.block1.last_heal_location, block1.last_heal_location);
    assert_eq!(outcome.block1.player_party_count, block1.player_party_count);
    assert_eq!(outcome.block1.player_party, block1.player_party);
    assert_eq!(outcome.block1.money, block1.money);
    assert_eq!(outcome.block1.bag, block1.bag);
    assert_eq!(outcome.block1.event_data.flag_get(42), Ok(true));
    assert_eq!(
        outcome
            .block1
            .event_data
            .var_get(crate::event_data::VARS_START),
        Ok(777)
    );
}

#[test]
fn a_rotation_preserves_deferred_bytes_the_model_does_not_own() {
    const UNMODELLED_BLOCK2_OFFSET: usize = 0x16;
    const UNMODELLED_BLOCK1_CHUNK0_OFFSET: usize = 0x100;
    const UNMODELLED_BLOCK1_CHUNK2_OFFSET: usize = 0x2000;

    let block1 = sample_block1();
    let block2 = sample_block2();
    let mut store = SaveStore::new();
    store.save(&block1, &block2);

    let mut payload = block2.to_bytes();
    payload[UNMODELLED_BLOCK2_OFFSET] = 0x5A;
    let sector = Sector::write(SECTOR_ID_SAVEBLOCK2, &payload, 1);
    let pos = store.find_sector_in_slot(1, SECTOR_ID_SAVEBLOCK2);
    store.write_physical(1, pos, &sector);

    let block1_bytes = block1.to_bytes(block2.encryption_key);
    for (offset, value) in [
        (UNMODELLED_BLOCK1_CHUNK0_OFFSET, 0xA5u8),
        (UNMODELLED_BLOCK1_CHUNK2_OFFSET, 0xC3u8),
    ] {
        let chunk_num = offset / SECTOR_DATA_SIZE;
        let id = SECTOR_ID_SAVEBLOCK1_START + u16::try_from(chunk_num).unwrap();
        let mut payload = chunk_of(&block1_bytes, chunk_num).to_vec();
        payload[offset % SECTOR_DATA_SIZE] = value;
        let sector = Sector::write(id, &payload, 1);
        let pos = store.find_sector_in_slot(1, id);
        store.write_physical(1, pos, &sector);
    }

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    store.save(&outcome.block1, &outcome.block2);

    let reloaded = store.load();
    assert_eq!(reloaded.status, SaveStatus::Ok);
    assert_eq!(store.save_counter(), 2, "the rotated slot is the winner");
    assert_eq!(store.base_block2[UNMODELLED_BLOCK2_OFFSET], 0x5A);
    assert_eq!(store.base_block1[UNMODELLED_BLOCK1_CHUNK0_OFFSET], 0xA5);
    assert_eq!(store.base_block1[UNMODELLED_BLOCK1_CHUNK2_OFFSET], 0xC3);
    assert_eq!(reloaded.block2, block2);
    assert_eq!(reloaded.block1.money, block1.money);
    assert_eq!(reloaded.block1.bag, block1.bag);
}

#[test]
fn clear_base_drops_the_loaded_deferred_bytes_from_the_next_save() {
    const UNMODELLED_BLOCK2_OFFSET: usize = 0x16;

    let block2 = sample_block2();
    let mut store = SaveStore::new();
    store.save(&sample_block1(), &block2);

    let mut payload = block2.to_bytes();
    payload[UNMODELLED_BLOCK2_OFFSET] = 0x5A;
    let sector = Sector::write(SECTOR_ID_SAVEBLOCK2, &payload, 1);
    let pos = store.find_sector_in_slot(1, SECTOR_ID_SAVEBLOCK2);
    store.write_physical(1, pos, &sector);

    assert_eq!(store.load().status, SaveStatus::Ok);
    assert_eq!(
        store.base_block2[UNMODELLED_BLOCK2_OFFSET], 0x5A,
        "the deferred byte is retained before the clear"
    );

    store.clear_base();
    store.save(&SaveBlock1::default(), &SaveBlock2::default());

    assert_eq!(store.load().status, SaveStatus::Ok);
    assert_eq!(
        store.base_block2[UNMODELLED_BLOCK2_OFFSET], 0,
        "a cleared base writes zeroed deferred bytes"
    );
}

#[test]
fn repeated_saves_round_trip_the_latest_state() {
    let mut store = SaveStore::new();
    let block2 = sample_block2();

    for i in 0..5u16 {
        let mut block1 = sample_block1();
        block1.pos = Coords16 {
            x: i.cast_signed(),
            y: 0,
        };
        store.save(&block1, &block2);
    }

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block1.pos, Coords16 { x: 4, y: 0 });
}

#[test]
fn sector_rotation_advances_and_wraps_each_save() {
    let mut store = SaveStore::new();
    let block1 = sample_block1();
    let block2 = sample_block2();

    assert_eq!(store.last_written_sector(), 0);
    for expected in 1..=(NUM_SECTORS_PER_SLOT_U16 * 2) {
        store.save(&block1, &block2);
        assert_eq!(
            store.last_written_sector(),
            expected % NUM_SECTORS_PER_SLOT_U16
        );
    }
    assert_eq!(
        store.save_counter(),
        u32::from(NUM_SECTORS_PER_SLOT_U16) * 2
    );
}

#[test]
fn each_save_alternates_the_physical_slot() {
    let mut store = SaveStore::new();
    let block1 = sample_block1();
    let block2 = sample_block2();

    store.save(&block1, &block2);
    assert_eq!(store.save_counter() % 2, 1);
    let first_sector = store.read_physical(1, 0);
    assert_eq!(first_sector.signature(), SECTOR_SIGNATURE);
    assert_ne!(store.read_physical(0, 0).signature(), SECTOR_SIGNATURE);

    store.save(&block1, &block2);
    assert_eq!(store.save_counter() % 2, 0);
    assert_eq!(
        store.read_physical(0, 0).signature(),
        SECTOR_SIGNATURE,
        "second save must land in the other physical slot"
    );
}

#[test]
fn save_then_load_round_trips_male_gender() {
    let mut store = SaveStore::new();
    let block1 = sample_block1();
    let block2 = SaveBlock2 {
        player_gender: PlayerGender::Male,
        ..sample_block2()
    };

    store.save(&block1, &block2);
    let outcome = store.load();

    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block2, block2);
    assert_eq!(outcome.block1.money, block1.money);
}

#[test]
fn one_untouched_empty_slot_is_not_corrupt() {
    let mut store = SaveStore::new();
    let block1 = sample_block1();
    let block2 = sample_block2();

    store.save(&block1, &block2);

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block2, block2);
}

#[test]
fn chunk_len_matches_the_saveblock_chunk_macro_semantics() {
    assert_eq!(
        (0..SAVE_BLOCK1_CHUNKS)
            .map(|chunk| chunk_len(SaveBlock1::PAYLOAD_LEN, chunk))
            .collect::<Vec<_>>(),
        [3968, 3968, 3968, 3848]
    );

    // sizeof(struct PokemonStorage) == 0x83D0 (see PKMN_STORAGE_PAYLOAD_LEN's
    // doc comment): eight full 3968-byte chunks plus a 2000-byte remainder.
    assert_eq!(
        (0..PKMN_STORAGE_CHUNKS)
            .map(|chunk| chunk_len(PKMN_STORAGE_PAYLOAD_LEN, chunk))
            .collect::<Vec<_>>(),
        [3968, 3968, 3968, 3968, 3968, 3968, 3968, 3968, 2000]
    );

    let two_chunk_payload_len = SECTOR_DATA_SIZE + 1;
    assert_eq!(chunk_len(two_chunk_payload_len, 0), SECTOR_DATA_SIZE);
    assert_eq!(chunk_len(two_chunk_payload_len, 1), 1);
    assert_eq!(chunk_len(two_chunk_payload_len, 2), 0);

    let short_payload_len = 10;
    assert_eq!(chunk_len(short_payload_len, 0), short_payload_len);
    assert_eq!(chunk_len(short_payload_len, 1), 0);
}

/// Upstream writes all 14 sectors of a slot at `sectorId + gLastWrittenSector`
/// modulo 14 (`pokeemerald/src/save.c:138-173`, `HandleWriteSector`), so
/// every rotation is a legitimate image to load.
#[test]
fn load_accepts_an_upstream_slot_at_every_rotation() {
    // Upstream writes generation N into slot N % NUM_SAVE_SLOTS.
    const COUNTER: u32 = 1;
    const SLOT_OF_COUNTER: usize = (COUNTER % 2) as usize;

    let block2 = sample_block2();
    let block1 = sample_block1();
    let block2_bytes = block2.to_bytes();
    let block1_bytes = block1.to_bytes(block2.encryption_key);
    let storage_bytes: Vec<u8> = (0..PKMN_STORAGE_PAYLOAD_LEN)
        .map(|i| u8::try_from(i % 251).expect("modulus fits in u8"))
        .collect();

    for rotation in 0..NUM_SECTORS_PER_SLOT_U16 {
        let mut image = vec![ERASED_FLASH_BYTE; FLASH_IMAGE_LEN];
        for id in 0..NUM_SECTORS_PER_SLOT_U16 {
            let len = sector_payload_len(id).expect("every id 0-13 is modelled");
            let payload: &[u8] = if id == SECTOR_ID_SAVEBLOCK2 {
                &block2_bytes[..len]
            } else if id < SECTOR_ID_PKMN_STORAGE_START {
                let offset = usize::from(id - SECTOR_ID_SAVEBLOCK1_START) * SECTOR_DATA_SIZE;
                &block1_bytes[offset..offset + len]
            } else {
                let offset = usize::from(id - SECTOR_ID_PKMN_STORAGE_START) * SECTOR_DATA_SIZE;
                &storage_bytes[offset..offset + len]
            };
            let physical = usize::from((id + rotation) % NUM_SECTORS_PER_SLOT_U16);
            let start = SaveStore::physical_offset(SLOT_OF_COUNTER, physical);
            image[start..start + SECTOR_SIZE]
                .copy_from_slice(Sector::write(id, payload, COUNTER).as_bytes());
        }

        let mut store = SaveStore::from_flash_image(&image).expect("exact-length image");
        let outcome = store.load();
        assert_eq!(
            outcome.status,
            SaveStatus::Ok,
            "upstream slot written at rotation {rotation} must load"
        );
        assert_eq!(outcome.block2, block2, "rotation {rotation}");
        assert_eq!(outcome.block1.pos, block1.pos, "rotation {rotation}");
        assert_eq!(outcome.block1.money, block1.money, "rotation {rotation}");
        assert_eq!(
            &store.base_pokemon_storage[..],
            &storage_bytes[..],
            "rotation {rotation} must retain the opaque PokemonStorage bytes"
        );
    }
}

#[test]
fn opaque_pokemon_storage_round_trips_and_is_rewritten_every_save() {
    let block1 = sample_block1();
    let block2 = sample_block2();
    let mut store = SaveStore::new();
    store.save(&block1, &block2);

    // Imitate importing an upstream image with real box contents by
    // directly patching the retained opaque base, then re-saving so the
    // patched bytes get written through the normal save path.
    let mut patched_storage = store.base_pokemon_storage.clone();
    for (i, byte) in patched_storage.iter_mut().enumerate() {
        *byte = u8::try_from(i % 199).expect("modulus fits in u8");
    }
    store.base_pokemon_storage = patched_storage.clone();
    store.save(&block1, &block2);

    let newest_slot = usize::try_from(store.save_counter() % 2).unwrap();
    for id in SECTOR_ID_PKMN_STORAGE_START..NUM_SECTORS_PER_SLOT_U16 {
        let pos = store.find_sector_in_slot(newest_slot, id);
        let sector = store.read_physical(newest_slot, pos);
        let len = sector_payload_len(id).unwrap();
        assert!(
            sector.is_valid(len),
            "storage sector {id} must be rechecksummed on every save"
        );
        let offset = usize::from(id - SECTOR_ID_PKMN_STORAGE_START) * SECTOR_DATA_SIZE;
        assert_eq!(
            &sector.data()[..len],
            &patched_storage[offset..offset + len]
        );
    }

    let outcome = store.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(&store.base_pokemon_storage[..], &patched_storage[..]);
}

#[test]
fn a_freshly_originated_save_writes_valid_placeholder_storage_sectors_immediately() {
    let mut store = SaveStore::new();
    assert_eq!(
        store.load().status,
        SaveStatus::Empty,
        "an unsaved store has no signed sectors yet"
    );

    store.save(&sample_block1(), &sample_block2());
    let newest_slot = usize::try_from(store.save_counter() % 2).unwrap();
    for id in 0..NUM_SECTORS_PER_SLOT_U16 {
        let pos = store.find_sector_in_slot(newest_slot, id);
        let sector = store.read_physical(newest_slot, pos);
        let len = sector_payload_len(id).unwrap();
        assert!(
            sector.is_valid(len),
            "the first save must satisfy upstream's all-14-valid invariant (id {id})"
        );
    }
    assert_eq!(
        store.load().status,
        SaveStatus::Ok,
        "the first save alone must be a complete, loadable 14-sector generation"
    );
}

#[test]
fn menu_owned_state_survives_save_and_continue_without_disturbing_other_bytes() {
    use crate::save::block::{BattleStyle, ButtonMode, PlayTime, SoundMode};
    use crate::save::game_stats::GameStat;

    // Hand-checked regions: party, money, bag, event flags/vars, Pokédex.
    const PRESERVED_BLOCK1: [std::ops::Range<usize>; 4] =
        [0x234..0x848, 0x1270..0x159C, 0x0000..0x0234, 0x169C..0x3D88];
    const PRESERVED_BLOCK2: [std::ops::Range<usize>; 3] =
        [0x00..0x0E, 0x16..0x18, 0x18..SaveBlock2::PAYLOAD_LEN];

    let block1 = sample_block1();
    let block2 = sample_block2();
    let mut store = SaveStore::new();
    store.save(&block1, &block2);

    let before1 = store.base_block1.clone();
    let before2 = store.base_block2.clone();

    let mut menu1 = block1.clone();
    let mut menu2 = block2.clone();
    menu2.play_time = PlayTime {
        hours: 12,
        minutes: 34,
        seconds: 56,
        vblanks: 7,
    };
    menu2.options_button_mode = ButtonMode::Lr;
    menu2.options_sound = SoundMode::Stereo;
    menu2.options_battle_style = BattleStyle::Set;
    menu2.options_battle_scene_off = true;
    menu1.game_stats.set(GameStat::SavedGame, 3);
    menu1.game_stats.set(GameStat::CheckedPokedex, 9);
    store.save(&menu1, &menu2);

    let mut reopened = SaveStore::from_flash_image(store.flash_image()).expect("valid image");
    let outcome = reopened.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block2, menu2);
    assert_eq!(outcome.block1.game_stats, menu1.game_stats);
    assert_eq!(outcome.block1.money, block1.money);
    assert_eq!(outcome.block1.bag, block1.bag);
    assert_eq!(outcome.block1.player_party, block1.player_party);

    for range in PRESERVED_BLOCK1 {
        assert_eq!(
            reopened.base_block1[range.clone()],
            before1[range.clone()],
            "block 1 bytes {range:?} must not move"
        );
    }
    for range in PRESERVED_BLOCK2 {
        assert_eq!(
            reopened.base_block2[range.clone()],
            before2[range.clone()],
            "block 2 bytes {range:?} must not move"
        );
    }
}

#[test]
fn a_coin_balance_survives_save_and_load_without_disturbing_neighbouring_bytes() {
    let mut block1 = sample_block1();
    let block2 = sample_block2();
    assert_ne!(
        block2.encryption_key & 0xFFFF,
        0,
        "test needs a key low half"
    );
    let mut store = SaveStore::new();
    store.save(&block1, &block2);
    let before = store.base_block1.clone();

    block1.coins.set(9999);
    store.save(&block1, &block2);

    let mut reopened = SaveStore::from_flash_image(store.flash_image()).expect("valid image");
    let outcome = reopened.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    assert_eq!(outcome.block1.coins.get(), 9999);
    assert_eq!(outcome.block1.money, block1.money);
    assert_eq!(outcome.block1.registered_item, block1.registered_item);
    assert_eq!(reopened.base_block1[..0x494], before[..0x494]);
    assert_eq!(reopened.base_block1[0x496..], before[0x496..]);
}

#[test]
fn an_edited_rematch_array_survives_save_and_load_beside_preserved_bytes() {
    // Bytes the model does not own, around the array and in a later chunk.
    const PRESERVED: [(usize, u8); 5] = [
        (0x100, 0xA5),
        (0x9C7, 0x3C),
        (0xA2E, 0xC3),
        (0xA2F, 0x5E),
        (0x2000, 0x7D),
    ];

    let block2 = sample_block2();
    let mut block1 = sample_block1();
    block1.trainer_rematch_step_counter = 0x1234;
    let mut store = SaveStore::new();
    store.save(&block1, &block2);

    let mut image = block1.to_bytes(block2.encryption_key);
    image[0x9CA] = 0x80;
    image[0xA17] = 0xFE;
    image[0xA2D] = 0xFF;
    for (offset, value) in PRESERVED {
        image[offset] = value;
    }
    for chunk_num in [0, 2] {
        let id = SECTOR_ID_SAVEBLOCK1_START + u16::try_from(chunk_num).unwrap();
        let sector = Sector::write(id, chunk_of(&image, chunk_num), 1);
        let pos = store.find_sector_in_slot(1, id);
        store.write_physical(1, pos, &sector);
    }

    let mut imported = SaveStore::from_flash_image(store.flash_image()).expect("valid image");
    let mut outcome = imported.load();
    assert_eq!(outcome.status, SaveStatus::Ok);
    let mut expected = [0; 100];
    (expected[0], expected[77], expected[99]) = (0x80, 0xFE, 0xFF);
    assert_eq!(outcome.block1.trainer_rematches, expected);

    (expected[0], expected[1], expected[99]) = (0, 0x4E, 0x01);
    outcome.block1.trainer_rematches = expected;
    imported.save(&outcome.block1, &outcome.block2);

    let mut reopened = SaveStore::from_flash_image(imported.flash_image()).expect("valid image");
    let reloaded = reopened.load();
    assert_eq!(reloaded.status, SaveStatus::Ok);
    assert_eq!(reloaded.block1.trainer_rematches, expected);
    assert_eq!(reloaded.block1.trainer_rematch_step_counter, 0x1234);
    for (offset, value) in PRESERVED {
        assert_eq!(reopened.base_block1[offset], value, "byte {offset:#X}");
    }
    assert_eq!(reopened.base_block1[..0x9CA], image[..0x9CA]);
    assert_eq!(reopened.base_block1[0xA2E..], image[0xA2E..]);
}
