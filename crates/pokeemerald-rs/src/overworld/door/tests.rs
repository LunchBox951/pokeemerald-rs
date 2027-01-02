//! Door animation tests over invented sheets and palettes.
//!
//! Expected frame orders and counts follow `src/field_door.c:135-151,389-417`
//! as described in the parent module's documentation: the close table shows
//! byte offsets 0x200, 0x100, 0 and then the map, and the task spends five
//! updates on each entry.

use assets::{
    AssetPack, DoorAnimationRecord, DoorAnimationTable, DoorSize, DoorSound, DOOR_PALETTE_SLOTS,
};
use engine::overworld::metatile_behavior::{
    MB_ANIMATED_DOOR, MB_NON_ANIMATED_DOOR, MB_PETALBURG_GYM_DOOR,
};
use engine::overworld::{Direction, PlayerState};
use rendering::{Bgr555, PaletteStage, Rgb888};

use super::{CloseTask, DoorFrame, DoorGraphic, DoorRequest, CLOSE_FRAMES};
use crate::overworld::test_support::{
    image_meta, synthetic_overworld_pack_entries_with_special_tiles, synthetic_scene_result,
    write_scratch_exclusive, write_synthetic_pack, Entry, IMAGE_KIND_TAG, RAW_KIND_TAG,
};
use crate::overworld::{OverworldScene, OverworldSceneError};

const MAP_SIZE: u16 = 12;
/// The player stands here, clear of both doors.
const PLAYER_AT: (i32, i32) = (4, 6);
/// A one-column door's bottom metatile, and the metatile id its cell gets.
const ONE_TILE_DOOR: (u16, u16) = (7, 5);
const ONE_TILE_METATILE: u16 = 1;
/// A large door's bottom-left metatile.
const LARGE_DOOR: (u16, u16) = (3, 9);
const LARGE_METATILE: u16 = 2;
const SPLIT_LAYER_BITS: u16 = 2 << 12;
const NO_DOOR_METATILE: u16 = 3;
const GYM_DOOR: (u16, u16) = (9, 3);
const GYM_METATILE: u16 = 4;
const NON_ANIMATED_DOOR: (u16, u16) = (9, 7);
const NON_ANIMATED_METATILE: u16 = 5;

/// Palette indices the sheets draw with, none of them the map ground's 5.
const SHEET_INDICES: [u8; 12] = [1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13];

fn bank_color(bank: u8, index: u8) -> u16 {
    let index = u16::from(index);
    let channel = |factor: u16, offset: u16| (index * factor + offset) & 31;
    let base = channel(7, 0) | (channel(11, 3) << 5) | (channel(13, 5) << 10);
    if bank == 0 {
        base
    } else {
        (base ^ 0x2D6B) & 0x7FFF
    }
}

fn rgb(bank: u8, index: u8) -> Rgb888 {
    Bgr555::from_raw(bank_color(bank, index)).to_rgb888()
}

/// The invented map ground, red: palette index 5 of bank 0.
fn ground() -> Rgb888 {
    Bgr555::from_raw(0x001F).to_rgb888()
}

fn sheet_pixels(width: usize, height: usize, pixel: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| pixel(x, y))
        .collect()
}

/// A 16x96 sheet of three frames; frame `f` is `SHEET_INDICES[2f]` above and
/// `SHEET_INDICES[2f + 1]` below.
fn one_tile_sheet() -> Vec<u8> {
    sheet_pixels(16, 96, |_, y| {
        let frame = y / 32;
        let lower = usize::from(y % 32 >= 16);
        SHEET_INDICES[frame * 2 + lower]
    })
}

/// A 32x96 sheet of three frames; frame `f`'s quadrants are
/// `SHEET_INDICES[4f + 2 * column + lower]`.
fn large_sheet() -> Vec<u8> {
    sheet_pixels(32, 96, |x, y| {
        let frame = y / 32;
        let column = x / 16;
        let lower = usize::from(y % 32 >= 16);
        SHEET_INDICES[frame * 4 + column * 2 + lower]
    })
}

fn record(
    metatile: u16,
    size: DoorSize,
    palette_slots: [u8; DOOR_PALETTE_SLOTS],
    sheet: &str,
) -> DoorAnimationRecord {
    DoorAnimationRecord {
        metatile,
        sound: DoorSound::Normal,
        size,
        palette_slots,
        sheet: sheet.to_owned(),
    }
}

fn image_entry(stem: &str, width: u32, height: u32, pixels: Vec<u8>) -> Entry {
    Entry {
        id: format!("door-animation/image/{stem}"),
        kind_tag: IMAGE_KIND_TAG,
        meta: image_meta(width, height, 4),
        payload: pixels,
    }
}

fn table_entry(records: Vec<DoorAnimationRecord>) -> Entry {
    Entry {
        id: "door-animation/table".to_owned(),
        kind_tag: RAW_KIND_TAG,
        meta: vec![],
        payload: DoorAnimationTable::new(records)
            .expect("the invented table is valid")
            .encode(),
    }
}

fn load_pack(entries: Vec<Entry>) -> AssetPack {
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-door-test-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ));
    write_scratch_exclusive(&path, write_synthetic_pack(entries));
    let pack = AssetPack::load(&path).expect("the door pack loads");
    let _ = std::fs::remove_file(path);
    pack
}

/// The pack the scene tests draw from: a one-column and a large door.
fn door_pack() -> AssetPack {
    load_pack(vec![
        table_entry(vec![
            record(
                ONE_TILE_METATILE,
                DoorSize::OneTile,
                [0; DOOR_PALETTE_SLOTS],
                "one",
            ),
            record(
                LARGE_METATILE,
                DoorSize::Large,
                [0; DOOR_PALETTE_SLOTS],
                "large",
            ),
        ]),
        image_entry("one", 16, 96, one_tile_sheet()),
        image_entry("large", 32, 96, large_sheet()),
    ])
}

fn scene_with(layer_bits: Option<u16>) -> OverworldScene {
    let mut entries = synthetic_overworld_pack_entries_with_special_tiles(
        MAP_SIZE,
        MAP_SIZE,
        &[
            (ONE_TILE_DOOR, MB_ANIMATED_DOOR),
            (LARGE_DOOR, MB_ANIMATED_DOOR),
            // The same behavior as the others, but nothing in the door table.
            ((10, 2), MB_ANIMATED_DOOR),
            (GYM_DOOR, MB_PETALBURG_GYM_DOOR),
            (NON_ANIMATED_DOOR, MB_NON_ANIMATED_DOOR),
        ],
    );
    for bank in 0..2u8 {
        let palette = entries
            .iter_mut()
            .find(|entry| entry.id == format!("tileset/general/palette/{bank:02}"))
            .expect("the fixture writes every palette bank");
        palette.meta = 16u16.to_le_bytes().to_vec();
        palette.payload = (0..16u8)
            .map(|index| match (bank, index) {
                (_, 0) => 0,
                (0, 5) => 0x001F,
                _ => bank_color(bank, index),
            })
            .flat_map(u16::to_le_bytes)
            .collect();
    }
    if let Some(bits) = layer_bits {
        let attrs = entries
            .iter_mut()
            .find(|entry| entry.id == "tileset/general/metatile-attributes")
            .expect("the fixture writes attributes");
        for chunk in attrs.payload.chunks_exact_mut(2) {
            let attr = u16::from_le_bytes([chunk[0], chunk[1]]) & 0x0FFF | bits;
            chunk.copy_from_slice(&attr.to_le_bytes());
        }
    }
    synthetic_scene_result(
        write_synthetic_pack(entries),
        "gTileset_General",
        MAP_SIZE,
        MAP_SIZE,
    )
    .expect("the door fixture loads")
}

fn player() -> PlayerState {
    PlayerState::new(PLAYER_AT, 3, Direction::South)
}

fn compose(scene: &OverworldScene) -> rendering::Framebuffer {
    scene.compose_with_sprite_entries(&player(), 0, &[], PaletteStage::default())
}

/// The pixel at the centre of world metatile `(x, y)` with the player at
/// [`PLAYER_AT`]: the view puts the player in column 7, row 5, and the
/// resting scroll raises the map by half a metatile.
fn cell_pixel(frame: &rendering::Framebuffer, x: i32, y: i32) -> Rgb888 {
    let screen_x = (x - PLAYER_AT.0 + 7) * 16 + 8;
    let screen_y = (y - PLAYER_AT.1 + 5) * 16 - 8 + 8;
    frame
        .pixel(
            usize::try_from(screen_x).unwrap(),
            usize::try_from(screen_y).unwrap(),
        )
        .expect("the cell is on screen")
}

fn pos(cell: (u16, u16)) -> (i32, i32) {
    (i32::from(cell.0), i32::from(cell.1))
}

fn shown(scene: &OverworldScene) -> Option<usize> {
    scene.door.as_ref().and_then(|door| door.shown)
}

#[test]
fn a_close_task_draws_each_entry_once_after_five_updates_apiece() {
    let mut task = CloseTask::new();
    let mut trace = Vec::new();
    for update in 1..=20 {
        let step = task.update();
        trace.push((update, step.drawn, step.running));
    }
    let draws: Vec<_> = trace
        .iter()
        .filter_map(|&(update, drawn, _)| drawn.map(|frame| (update, frame)))
        .collect();
    assert_eq!(
        draws,
        [
            (1, DoorFrame::Offset(0x200)),
            (6, DoorFrame::Offset(0x100)),
            (11, DoorFrame::Offset(0)),
            (16, DoorFrame::Closed),
        ]
    );
    assert_eq!(CLOSE_FRAMES.len(), 4);
    let alive_until: Vec<_> = trace
        .iter()
        .filter(|&&(_, _, running)| !running)
        .map(|&(update, _, _)| update)
        .collect();
    assert_eq!(
        alive_until,
        [20],
        "the task ends on its twentieth update, four after the map is restored"
    );
}

#[test]
fn both_door_sizes_close_in_the_same_frame_order_and_count() {
    for (door, name) in [(ONE_TILE_DOOR, "one tile"), (LARGE_DOOR, "large")] {
        let pack = door_pack();
        let mut scene = scene_with(None);
        assert_eq!(
            scene.set_door_opened(&pack, pos(door)).unwrap(),
            DoorRequest::Accepted
        );
        assert_eq!(shown(&scene), Some(0x200), "{name}: opens at once");
        assert!(
            !scene.door_animation_running(),
            "{name}: opening is no task"
        );

        assert_eq!(
            scene.animate_door_close(&pack, pos(door)).unwrap(),
            DoorRequest::Accepted
        );
        assert_eq!(
            shown(&scene),
            Some(0x200),
            "{name}: still open before update 1"
        );
        assert!(scene.door_animation_running());

        let mut trace = Vec::new();
        for _ in 1..=21 {
            let running = scene.update_door_animation();
            trace.push((shown(&scene), running, scene.door_animation_running()));
        }
        let mut expected = Vec::new();
        expected.extend([(Some(0x200), true, true); 5]);
        expected.extend([(Some(0x100), true, true); 5]);
        expected.extend([(Some(0), true, true); 5]);
        expected.extend([(None, true, true); 4]);
        expected.extend([(None, false, false); 2]);
        assert_eq!(trace, expected, "{name}");
    }
}

#[test]
fn the_one_tile_door_draws_open_mid_close_and_then_the_unmodified_map() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    let baseline = compose(&scene);
    let (x, y) = pos(ONE_TILE_DOOR);
    assert_eq!(cell_pixel(&baseline, x, y), ground());

    scene.set_door_opened(&pack, (x, y)).unwrap();
    // Offset 0x200 is the sheet's third frame: indices 6 above, 7 below.
    let opened = compose(&scene);
    assert_eq!(cell_pixel(&opened, x, y - 1), rgb(0, 6));
    assert_eq!(cell_pixel(&opened, x, y), rgb(0, 7));
    assert_eq!(
        cell_pixel(&opened, x + 1, y),
        ground(),
        "no neighbour changes"
    );
    assert_eq!(cell_pixel(&opened, x - 1, y - 1), ground());

    scene.animate_door_close(&pack, (x, y)).unwrap();
    for _ in 0..6 {
        scene.update_door_animation();
    }
    // Update 6 draws offset 0x100, the second frame: 3 above, 4 below.
    let mid_close = compose(&scene);
    assert_eq!(cell_pixel(&mid_close, x, y - 1), rgb(0, 3));
    assert_eq!(cell_pixel(&mid_close, x, y), rgb(0, 4));

    for _ in 6..11 {
        scene.update_door_animation();
    }
    // Update 11 draws offset 0, the first frame: 1 above, 2 below.
    let last_frame = compose(&scene);
    assert_eq!(cell_pixel(&last_frame, x, y - 1), rgb(0, 1));
    assert_eq!(cell_pixel(&last_frame, x, y), rgb(0, 2));

    for _ in 11..16 {
        scene.update_door_animation();
    }
    assert!(scene.door_animation_running(), "the task outlives the draw");
    assert_eq!(compose(&scene).pixels(), baseline.pixels());

    for _ in 16..20 {
        scene.update_door_animation();
    }
    assert!(!scene.door_animation_running());
    assert_eq!(compose(&scene).pixels(), baseline.pixels());
}

#[test]
fn the_large_door_reads_its_sheet_at_the_ordinary_tables_byte_offsets() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    let baseline = compose(&scene);
    let (x, y) = pos(LARGE_DOOR);
    let quadrants = |frame: &rendering::Framebuffer| {
        [
            cell_pixel(frame, x, y - 1),
            cell_pixel(frame, x, y),
            cell_pixel(frame, x + 1, y - 1),
            cell_pixel(frame, x + 1, y),
        ]
    };

    scene.set_door_opened(&pack, (x, y)).unwrap();
    // Offset 0x200 is the second frame's 16 tiles: its left column's quadrants
    // 6 and 7, then its right column's 8 and 9.
    assert_eq!(
        quadrants(&compose(&scene)),
        [rgb(0, 6), rgb(0, 7), rgb(0, 8), rgb(0, 9)]
    );

    scene.animate_door_close(&pack, (x, y)).unwrap();
    for _ in 0..6 {
        scene.update_door_animation();
    }
    // Offset 0x100 is eight tiles in: the first frame's right column (3, 4),
    // then the second frame's left column (6, 7).
    assert_eq!(
        quadrants(&compose(&scene)),
        [rgb(0, 3), rgb(0, 4), rgb(0, 6), rgb(0, 7)]
    );

    for _ in 6..11 {
        scene.update_door_animation();
    }
    // Offset 0 is the first frame: left (1, 2), right (3, 4).
    assert_eq!(
        quadrants(&compose(&scene)),
        [rgb(0, 1), rgb(0, 2), rgb(0, 3), rgb(0, 4)]
    );

    for _ in 11..20 {
        scene.update_door_animation();
    }
    assert!(!scene.door_animation_running());
    assert_eq!(compose(&scene).pixels(), baseline.pixels());
}

#[test]
fn door_tiles_take_their_palette_bank_from_the_slot_of_their_half() {
    let pack = load_pack(vec![
        table_entry(vec![
            record(
                ONE_TILE_METATILE,
                DoorSize::OneTile,
                [0, 0, 0, 0, 1, 1, 1, 1],
                "one",
            ),
            record(
                LARGE_METATILE,
                DoorSize::Large,
                [1, 1, 1, 1, 0, 0, 0, 0],
                "large",
            ),
        ]),
        image_entry("one", 16, 96, one_tile_sheet()),
        image_entry("large", 32, 96, large_sheet()),
    ]);
    let mut scene = scene_with(None);
    let (x, y) = pos(ONE_TILE_DOOR);
    scene.set_door_opened(&pack, (x, y)).unwrap();
    let frame = compose(&scene);
    assert_eq!(
        cell_pixel(&frame, x, y - 1),
        rgb(0, 6),
        "upper half: slots 0-3"
    );
    assert_eq!(cell_pixel(&frame, x, y), rgb(1, 7), "lower half: slots 4-7");

    let (x, y) = pos(LARGE_DOOR);
    scene.set_door_opened(&pack, (x, y)).unwrap();
    let frame = compose(&scene);
    assert_eq!(cell_pixel(&frame, x, y - 1), rgb(1, 6));
    assert_eq!(cell_pixel(&frame, x, y), rgb(0, 7));
    assert_eq!(
        cell_pixel(&frame, x + 1, y - 1),
        rgb(1, 8),
        "the right column repeats the slots"
    );
    assert_eq!(cell_pixel(&frame, x + 1, y), rgb(0, 9));
}

#[test]
fn a_door_replaces_the_upper_layer_of_the_metatile_it_covers() {
    let pack = door_pack();
    let mut scene = scene_with(Some(SPLIT_LAYER_BITS));
    let (x, y) = pos(ONE_TILE_DOOR);
    let baseline = compose(&scene);
    assert_eq!(
        cell_pixel(&baseline, x, y - 1),
        ground(),
        "control: the split map's own top layer draws"
    );

    scene.set_door_opened(&pack, (x, y)).unwrap();
    let frame = compose(&scene);
    assert_eq!(
        cell_pixel(&frame, x, y - 1),
        rgb(0, 6),
        "the map's top-layer tile no longer covers the door"
    );
    assert_eq!(cell_pixel(&frame, x, y), rgb(0, 7));
}

#[test]
fn a_sprite_stays_in_front_of_the_door() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    let (x, y) = pos(ONE_TILE_DOOR);
    // The player stands on the door's cell; its sprite is the fixture's blue.
    let on_door = PlayerState::new((x, y), 3, Direction::South);
    let event_data = engine::event_data::EventData::new();
    let screen = |frame: &rendering::Framebuffer, dy: usize| {
        frame
            .pixel(7 * 16 + 8, 5 * 16 - 8 + 8 + dy)
            .expect("on screen")
    };
    let before = scene.compose(&on_door, &event_data, 0);

    scene.set_door_opened(&pack, (x, y)).unwrap();
    let after = scene.compose(&on_door, &event_data, 0);
    assert_eq!(screen(&after, 0), screen(&before, 0));
    assert_ne!(
        screen(&after, 0),
        rgb(0, 7),
        "the sprite is not the door's pixel"
    );
}

#[test]
fn a_door_metatile_without_a_record_leaves_the_map_alone_and_is_already_done() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    let baseline = compose(&scene);
    let unlisted = ((10, 2), NO_DOOR_METATILE);
    let at = pos(unlisted.0);

    assert_eq!(
        scene.set_door_opened(&pack, at).unwrap(),
        DoorRequest::NoAnimation
    );
    assert_eq!(
        scene.animate_door_close(&pack, at).unwrap(),
        DoorRequest::NoAnimation
    );
    assert!(!scene.door_animation_running());
    assert!(!scene.update_door_animation());
    assert_eq!(compose(&scene).pixels(), baseline.pixels());
}

#[test]
fn a_cell_without_door_behavior_is_not_animated_even_with_a_record() {
    let pack = load_pack(vec![
        table_entry(vec![record(
            0,
            DoorSize::OneTile,
            [0; DOOR_PALETTE_SLOTS],
            "one",
        )]),
        image_entry("one", 16, 96, one_tile_sheet()),
    ]);
    let mut scene = scene_with(None);
    let baseline = compose(&scene);
    // Metatile 0 is ordinary ground whose behavior is not a door's.
    assert_eq!(
        scene.set_door_opened(&pack, (1, 1)).unwrap(),
        DoorRequest::NoAnimation
    );
    assert_eq!(
        scene.animate_door_close(&pack, (1, 1)).unwrap(),
        DoorRequest::NoAnimation
    );
    assert!(!scene.door_animation_running());
    assert_eq!(compose(&scene).pixels(), baseline.pixels());
}

#[test]
fn a_second_close_while_one_runs_is_refused_and_changes_nothing() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    scene.animate_door_close(&pack, pos(ONE_TILE_DOOR)).unwrap();
    for _ in 0..7 {
        scene.update_door_animation();
    }
    assert_eq!(shown(&scene), Some(0x100));

    assert_eq!(
        scene.animate_door_close(&pack, pos(LARGE_DOOR)).unwrap(),
        DoorRequest::Busy
    );
    assert_eq!(
        scene.set_door_opened(&pack, pos(LARGE_DOOR)).unwrap(),
        DoorRequest::Busy
    );
    assert_eq!(shown(&scene), Some(0x100), "the running close is untouched");
    // The running door itself shows open at once while its task carries on:
    // update 11 is the next draw, at offset 0.
    assert_eq!(
        scene.set_door_opened(&pack, pos(ONE_TILE_DOOR)).unwrap(),
        DoorRequest::Accepted
    );
    assert_eq!(shown(&scene), Some(0x200));
    assert!(scene.door_animation_running());
    for _ in 7..10 {
        scene.update_door_animation();
        assert_eq!(shown(&scene), Some(0x200));
    }
    scene.update_door_animation();
    assert_eq!(shown(&scene), Some(0));
    for _ in 11..20 {
        scene.update_door_animation();
    }
    assert!(
        !scene.door_animation_running(),
        "and still ends on update 20"
    );
}

#[test]
fn composing_again_never_ages_the_animation() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    scene.animate_door_close(&pack, pos(ONE_TILE_DOOR)).unwrap();
    scene.update_door_animation();
    let first = compose(&scene);
    for _ in 0..30 {
        let _ = compose(&scene);
    }
    assert_eq!(compose(&scene).pixels(), first.pixels());
    assert!(scene.door_animation_running());
}

#[test]
fn a_missing_sheet_or_table_is_an_error_that_draws_nothing() {
    let mut scene = scene_with(None);
    let baseline = compose(&scene);
    let no_sheet = load_pack(vec![table_entry(vec![record(
        ONE_TILE_METATILE,
        DoorSize::OneTile,
        [0; DOOR_PALETTE_SLOTS],
        "one",
    )])]);
    assert!(matches!(
        scene.set_door_opened(&no_sheet, pos(ONE_TILE_DOOR)),
        Err(OverworldSceneError::Pack(_))
    ));
    let no_table = load_pack(vec![image_entry("one", 16, 96, one_tile_sheet())]);
    assert!(matches!(
        scene.animate_door_close(&no_table, pos(ONE_TILE_DOOR)),
        Err(OverworldSceneError::Pack(_))
    ));
    assert!(!scene.door_animation_running());
    assert_eq!(compose(&scene).pixels(), baseline.pixels());
}

#[test]
fn a_sheet_too_short_for_the_open_frame_is_an_error_that_draws_nothing() {
    // 16x64 holds two frames: 512 bytes, not the 768 the 0x200 offset reaches.
    let short = load_pack(vec![
        table_entry(vec![record(
            ONE_TILE_METATILE,
            DoorSize::OneTile,
            [0; DOOR_PALETTE_SLOTS],
            "one",
        )]),
        image_entry("one", 16, 64, vec![1; 16 * 64]),
    ]);
    let mut scene = scene_with(None);
    let baseline = compose(&scene);
    assert!(matches!(
        scene.set_door_opened(&short, pos(ONE_TILE_DOOR)),
        Err(OverworldSceneError::DoorSheetTooShort {
            sheet_bytes: 512,
            needed_bytes: 768
        })
    ));
    assert!(scene
        .animate_door_close(&short, pos(ONE_TILE_DOOR))
        .is_err());
    assert_eq!(compose(&scene).pixels(), baseline.pixels());
}

/// A sheet whose every 8x8 tile holds its own number as the pixel value.
fn numbered_tiles_sheet(
    width: usize,
    height: usize,
    number: impl Fn(usize, usize) -> u8,
) -> Vec<u8> {
    sheet_pixels(width, height, |x, y| number(x / 8, y / 8))
}

fn packed_tile_numbers(graphic: &DoorGraphic) -> Vec<u8> {
    graphic
        .tiles
        .chunks_exact(32)
        .map(|tile| {
            assert!(tile.iter().all(|&byte| byte == tile[0]), "a tile is solid");
            tile[0] & 0x0F
        })
        .collect()
}

#[test]
fn a_one_column_sheet_keeps_plain_tile_order() {
    // Tile (tx, ty) of the 2-by-12 tile sheet is numbered 2 * ty + tx, mod 16.
    let pack = load_pack(vec![
        table_entry(vec![record(
            ONE_TILE_METATILE,
            DoorSize::OneTile,
            [0; DOOR_PALETTE_SLOTS],
            "one",
        )]),
        image_entry(
            "one",
            16,
            96,
            numbered_tiles_sheet(16, 96, |tx, ty| u8::try_from((2 * ty + tx) % 16).unwrap()),
        ),
    ]);
    let graphic = DoorGraphic::load(&pack, ONE_TILE_METATILE)
        .unwrap()
        .unwrap();
    let expected: Vec<u8> = (0..24)
        .map(|tile| u8::try_from(tile % 16).unwrap())
        .collect();
    assert_eq!(packed_tile_numbers(&graphic), expected);
}

#[test]
fn a_large_sheet_streams_each_frames_left_column_then_its_right() {
    // Within a 4-by-4 tile frame, tile (tx, ty) is numbered 4 * ty + tx.
    let pack = load_pack(vec![
        table_entry(vec![record(
            LARGE_METATILE,
            DoorSize::Large,
            [0; DOOR_PALETTE_SLOTS],
            "large",
        )]),
        image_entry(
            "large",
            32,
            96,
            numbered_tiles_sheet(32, 96, |tx, ty| u8::try_from(4 * (ty % 4) + tx).unwrap()),
        ),
    ]);
    let graphic = DoorGraphic::load(&pack, LARGE_METATILE).unwrap().unwrap();
    let numbers = packed_tile_numbers(&graphic);
    assert_eq!(numbers.len(), 48);
    // Left column's two-by-four tiles, then the right column's.
    assert_eq!(
        numbers[..16],
        [0, 1, 4, 5, 8, 9, 12, 13, 2, 3, 6, 7, 10, 11, 14, 15]
    );
    assert_eq!(numbers[16..32], numbers[..16], "the next frame repeats it");
}

#[test]
fn the_door_tiles_overwrite_the_last_slots_and_leave_the_blank_fallback_alone() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    scene.set_door_opened(&pack, pos(ONE_TILE_DOOR)).unwrap();
    let door = scene.door_frame().expect("the open door is drawn");

    let mut bytes = vec![0xAA; 600 * 32];
    door.stage_tiles(&mut bytes);
    assert_eq!(bytes.len(), 1024 * 32);
    assert!(bytes[..600 * 32].iter().all(|&byte| byte == 0xAA));
    assert!(bytes[600 * 32..1016 * 32].iter().all(|&byte| byte == 0));
    // The opened frame's upper tiles are index 6, the lower 7.
    assert!(bytes[1016 * 32..1020 * 32].iter().all(|&byte| byte == 0x66));
    assert!(bytes[1020 * 32..].iter().all(|&byte| byte == 0x77));

    assert_eq!(door.blank_tile_index(900), 900);
    assert_eq!(door.blank_tile_index(1015), 1015);
    assert_eq!(
        door.blank_tile_index(1016),
        0,
        "a blank in the reserved tiles would paint door pixels"
    );
    assert_eq!(door.blank_tile_index(1023), 0);

    scene.set_door_opened(&pack, pos(LARGE_DOOR)).unwrap();
    let large = scene.door_frame().unwrap();
    assert_eq!(
        large.blank_tile_index(1015),
        0,
        "a large door reserves 16 slots"
    );
    assert_eq!(large.blank_tile_index(1007), 1007);
}

#[test]
fn the_petalburg_gym_door_animates_but_a_non_animated_door_does_not() {
    let pack = load_pack(vec![
        table_entry(vec![
            record(
                GYM_METATILE,
                DoorSize::OneTile,
                [0; DOOR_PALETTE_SLOTS],
                "one",
            ),
            record(
                NON_ANIMATED_METATILE,
                DoorSize::OneTile,
                [0; DOOR_PALETTE_SLOTS],
                "one",
            ),
        ]),
        image_entry("one", 16, 96, one_tile_sheet()),
    ]);
    let mut scene = scene_with(None);
    let baseline = compose(&scene);

    assert_eq!(
        scene
            .set_door_opened(&pack, pos(NON_ANIMATED_DOOR))
            .unwrap(),
        DoorRequest::NoAnimation
    );
    assert_eq!(
        scene
            .animate_door_close(&pack, pos(NON_ANIMATED_DOOR))
            .unwrap(),
        DoorRequest::NoAnimation
    );
    assert_eq!(compose(&scene).pixels(), baseline.pixels());

    assert_eq!(
        scene.set_door_opened(&pack, pos(GYM_DOOR)).unwrap(),
        DoorRequest::Accepted
    );
    let (x, y) = pos(GYM_DOOR);
    assert_eq!(cell_pixel(&compose(&scene), x, y), rgb(0, 7));
    assert_eq!(
        scene.animate_door_close(&pack, (x, y)).unwrap(),
        DoorRequest::Accepted
    );
}

#[test]
fn a_door_reopened_after_the_closed_frame_stays_drawn_when_the_task_ends() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    scene.animate_door_close(&pack, pos(ONE_TILE_DOOR)).unwrap();
    for _ in 0..16 {
        scene.update_door_animation();
    }
    assert_eq!(shown(&scene), None, "update 16 restores the map");
    assert_eq!(
        scene.set_door_opened(&pack, pos(ONE_TILE_DOOR)).unwrap(),
        DoorRequest::Accepted
    );
    assert_eq!(shown(&scene), Some(0x200));
    for _ in 16..20 {
        scene.update_door_animation();
    }
    assert!(!scene.door_animation_running());
    assert_eq!(
        shown(&scene),
        Some(0x200),
        "upstream only destroys the task; the reopened door's tiles stay"
    );
}

#[test]
fn a_door_reopened_mid_close_is_overwritten_by_the_draws_still_to_come() {
    let pack = door_pack();
    let mut scene = scene_with(None);
    scene.animate_door_close(&pack, pos(ONE_TILE_DOOR)).unwrap();
    for _ in 0..7 {
        scene.update_door_animation();
    }
    scene.set_door_opened(&pack, pos(ONE_TILE_DOOR)).unwrap();
    assert_eq!(shown(&scene), Some(0x200));
    // The draw on update 11 lands over the reopened door, and the one on 16
    // restores the map, as each entry of the running task draws regardless.
    for _ in 7..11 {
        scene.update_door_animation();
    }
    assert_eq!(shown(&scene), Some(0));
    for _ in 11..16 {
        scene.update_door_animation();
    }
    assert_eq!(shown(&scene), None);
    for _ in 16..20 {
        scene.update_door_animation();
    }
    assert!(!scene.door_animation_running());
    assert!(
        scene.door.is_none(),
        "the finished close leaves the map alone"
    );
}
