//! Battle-interface locator tests over a synthetic ROM and pack: the fixture
//! the sibling test modules extend, and the textbox sheet, palette and
//! tilemap coverage.

use assets::pack::{AssetPack, PackError};
use pack_format::{
    image_entry, image_entry_from_tiles, palette_entry, raw_entry, PackEntry, PackWriter,
};
use rom_import::fixture::RomFixture;

use super::frame_tests::{
    shadow_tiles, BALL_DISPLAY_AT, BALL_DISPLAY_ID, BALL_STATUS_AT, BALL_STATUS_ID, OPPONENT,
    OPPONENT_AT, OPPONENT_ID, PLAYER, PLAYER_AT, PLAYER_ID, SHADOW_AT, SHADOW_ID,
};
use super::healthbox_tests::{battle_bar, element_bytes, element_table, BAR_AT, ELEMENTS_AT};
use super::locate;
use crate::extract::scope::{battle_interface_ids, healthbox_battle_bar_id, healthbox_table_ids};
use crate::gen_rom_profile::error::GenRomProfileError;
use crate::gen_rom_profile::tests::{distinctive_tiles, lz77_literals, scratch, with_context};

const SHEET_AT: usize = 0x10_0000;
const TEXTBOX_PALETTE_AT: usize = 0x11_0000;
const WINDOW_TEXT_AT: usize = 0x12_0000;
const PP_TEXT_AT: usize = 0x13_0000;
const TILEMAP_AT: usize = 0x14_0000;
/// Free ROM space for a second copy of a root.
const SPARE_AT: usize = 0x15_0000;

pub(super) const TEXTBOX_ID: &str = "battle-interface/image/textbox";
pub(super) const TEXTBOX_PALETTE_ID: &str = "battle-interface/palette/textbox";
pub(super) const WINDOW_TEXT_ID: &str = "battle-interface/palette/window_text";
pub(super) const PP_TEXT_ID: &str = "battle-interface/palette/pp_text";
pub(super) const TILEMAP_ID: &str = "battle-interface/raw/textbox_map";

/// `count` BGR555 colours starting from `seed`, as values and ROM bytes.
pub(super) fn palette_bytes(seed: u16, count: u16) -> (Vec<u16>, Vec<u8>) {
    let colors: Vec<u16> = (0..count).map(|n| (seed + n * 0x21) & 0x7FFF).collect();
    let bytes = colors.iter().flat_map(|c| c.to_le_bytes()).collect();
    (colors, bytes)
}

pub(super) fn tilemap() -> Vec<u8> {
    (0..4096u32)
        .map(|n| u8::try_from(n * 13 % 251).expect("below 251"))
        .collect()
}

/// A ROM and pack holding all twenty-four roots, one distinct copy each.
pub(super) fn fixture() -> (Vec<u8>, Vec<PackEntry>) {
    let tiles = distinctive_tiles(256);
    let (textbox_colors, textbox_bytes) = palette_bytes(0x1000, 32);
    let (window_colors, window_bytes) = palette_bytes(0x2000, 16);
    let (pp_colors, pp_bytes) = palette_bytes(0x3000, 16);
    let map = tilemap();
    let (status_colors, status_bytes) = palette_bytes(0x4000, 16);
    let (display_colors, display_bytes) = palette_bytes(0x5000, 16);
    let rom = RomFixture::new()
        .emerald_header()
        .write(SHEET_AT, &lz77_literals(&tiles))
        .write(TEXTBOX_PALETTE_AT, &lz77_literals(&textbox_bytes))
        .write(WINDOW_TEXT_AT, &lz77_literals(&window_bytes))
        .write(PP_TEXT_AT, &pp_bytes)
        .write(TILEMAP_AT, &lz77_literals(&map))
        .write(ELEMENTS_AT, &element_table())
        .write(BAR_AT, &lz77_literals(&battle_bar()))
        .write(PLAYER_AT, &lz77_literals(&PLAYER.tiles()))
        .write(OPPONENT_AT, &lz77_literals(&OPPONENT.tiles()))
        .write(SHADOW_AT, &lz77_literals(&shadow_tiles()))
        .write(BALL_STATUS_AT, &status_bytes)
        .write(BALL_DISPLAY_AT, &display_bytes)
        .finish();
    let mut entries = vec![
        image_entry_from_tiles(TEXTBOX_ID.to_owned(), &tiles, 4, 128, 128, None).expect("sheet"),
        palette_entry(TEXTBOX_PALETTE_ID.to_owned(), &textbox_colors).expect("palette"),
        palette_entry(WINDOW_TEXT_ID.to_owned(), &window_colors).expect("palette"),
        palette_entry(PP_TEXT_ID.to_owned(), &pp_colors).expect("palette"),
        raw_entry(TILEMAP_ID.to_owned(), map),
    ];
    entries.extend(
        healthbox_table_ids()
            .into_iter()
            .enumerate()
            .map(|(index, id)| raw_entry(id, element_bytes(index))),
    );
    entries.push(raw_entry(healthbox_battle_bar_id(), battle_bar()));
    entries.extend([
        PLAYER.entry(),
        OPPONENT.entry(),
        image_entry_from_tiles(SHADOW_ID.to_owned(), &shadow_tiles(), 4, 32, 8, None)
            .expect("shadow"),
        palette_entry(BALL_STATUS_ID.to_owned(), &status_colors).expect("palette"),
        palette_entry(BALL_DISPLAY_ID.to_owned(), &display_colors).expect("palette"),
    ]);
    (rom, entries)
}

/// Plant `bytes` over the spare area of `rom`.
pub(super) fn with_spare_copy(mut rom: Vec<u8>, bytes: &[u8]) -> Vec<u8> {
    rom[SPARE_AT..SPARE_AT + bytes.len()].copy_from_slice(bytes);
    rom
}

#[test]
fn the_fixed_inventory_is_one_sheet_three_palettes_and_one_tilemap() {
    assert_eq!(
        battle_interface_ids(),
        [
            TEXTBOX_ID,
            TEXTBOX_PALETTE_ID,
            WINDOW_TEXT_ID,
            PP_TEXT_ID,
            TILEMAP_ID
        ]
    );
}

#[test]
fn each_root_must_be_stored_in_its_own_encoding() {
    // Compressed palettes stored raw, the raw palette stored compressed, and
    // the tilemap stored raw each leave the root unfound.
    let (_, textbox_bytes) = palette_bytes(0x1000, 32);
    let (_, window_bytes) = palette_bytes(0x2000, 16);
    let (_, pp_bytes) = palette_bytes(0x3000, 16);
    let (_, status_bytes) = palette_bytes(0x4000, 16);
    let (_, display_bytes) = palette_bytes(0x5000, 16);
    let cases: [(&str, usize, Vec<u8>, Vec<u8>); 8] = [
        (
            TEXTBOX_PALETTE_ID,
            TEXTBOX_PALETTE_AT,
            textbox_bytes.clone(),
            lz77_literals(&textbox_bytes),
        ),
        (
            WINDOW_TEXT_ID,
            WINDOW_TEXT_AT,
            window_bytes.clone(),
            lz77_literals(&window_bytes),
        ),
        (
            PP_TEXT_ID,
            PP_TEXT_AT,
            lz77_literals(&pp_bytes),
            pp_bytes.clone(),
        ),
        (TILEMAP_ID, TILEMAP_AT, tilemap(), lz77_literals(&tilemap())),
        // The two ball palettes are `.gbapal` runs, never compressed
        // (`src/graphics.c:354,356`).
        (
            BALL_STATUS_ID,
            BALL_STATUS_AT,
            lz77_literals(&status_bytes),
            status_bytes.clone(),
        ),
        (
            BALL_DISPLAY_ID,
            BALL_DISPLAY_AT,
            lz77_literals(&display_bytes),
            display_bytes.clone(),
        ),
        // The frames and the shadow are `.4bpp.lz`, never raw tiles
        // (`src/graphics.c:628-629,1037`).
        (
            SHADOW_ID,
            SHADOW_AT,
            shadow_tiles(),
            lz77_literals(&shadow_tiles()),
        ),
        (
            PLAYER_ID,
            PLAYER_AT,
            PLAYER.tiles(),
            lz77_literals(&PLAYER.tiles()),
        ),
    ];
    for (id, at, replacement, original) in cases {
        let (mut rom, entries) = fixture();
        rom[at..at + original.len()].fill(0);
        rom[at..at + replacement.len()].copy_from_slice(&replacement);
        with_context("battle-interface-encoding", &rom, entries, |ctx| {
            let err = locate(ctx, &mut Vec::new()).unwrap_err();
            assert!(
                matches!(&err, GenRomProfileError::NotFound { id: missing, .. } if missing == id),
                "{id}: {err}"
            );
        });
    }
}

#[test]
fn a_compressed_palette_or_tilemap_present_twice_is_ambiguous() {
    let (_, textbox_bytes) = palette_bytes(0x1000, 32);
    let (_, window_bytes) = palette_bytes(0x2000, 16);
    for (id, copy) in [
        (TEXTBOX_PALETTE_ID, lz77_literals(&textbox_bytes)),
        (WINDOW_TEXT_ID, lz77_literals(&window_bytes)),
        (TILEMAP_ID, lz77_literals(&tilemap())),
    ] {
        let (rom, entries) = fixture();
        let rom = with_spare_copy(rom, &copy);
        with_context("battle-interface-twice", &rom, entries, |ctx| {
            let err = locate(ctx, &mut Vec::new()).unwrap_err();
            assert!(
                matches!(&err, GenRomProfileError::Ambiguous { id: named, .. } if named == id),
                "{id}: {err}"
            );
        });
    }
}

/// Re-declare image `id` of `entries` with the same pixels under `width`,
/// `height`, and `bit_depth`.
fn reshape(entries: &mut [PackEntry], id: &str, (width, height): (u32, u32), bit_depth: u8) {
    let entry = entries
        .iter_mut()
        .find(|entry| entry.id == id)
        .expect("image entry");
    *entry = image_entry(
        id.to_owned(),
        width,
        height,
        bit_depth,
        entry.payload.clone(),
    )
    .expect("same pixel count");
}

#[test]
fn an_image_with_the_runtime_shape_is_still_located() {
    // The pixels are unchanged, so re-declaring the shape the runtime takes
    // must not be refused.
    let (rom, mut entries) = fixture();
    for (id, size) in [
        (TEXTBOX_ID, (128, 128)),
        (PLAYER_ID, (128, 64)),
        (OPPONENT_ID, (128, 32)),
        (SHADOW_ID, (32, 8)),
    ] {
        reshape(&mut entries, id, size, 4);
    }
    with_context("battle-interface-runtime-shapes", &rom, entries, |ctx| {
        locate(ctx, &mut Vec::new()).expect("located");
    });
}

#[test]
fn each_image_with_unchanged_tiles_but_other_dimensions_is_refused() {
    // The runtime takes the textbox at 128x128, the singles frames at 128x64
    // and 128x32, and the shadow at 32x8 (`AssetPack::battle_interface`,
    // `singles_healthbox_frames`, `enemy_mon_shadow`). Each is the ROM's own
    // tiles laid out in a shape the runtime rejects.
    let cases: [(&str, Vec<u8>, (u32, u32)); 4] = [
        (TEXTBOX_ID, distinctive_tiles(256), (64, 256)),
        (PLAYER_ID, PLAYER.tiles(), (64, 128)),
        (OPPONENT_ID, OPPONENT.tiles(), (64, 64)),
        (SHADOW_ID, shadow_tiles(), (8, 32)),
    ];
    for (id, tiles, (width, height)) in cases {
        let (rom, mut entries) = fixture();
        let entry = entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .expect("image entry");
        *entry = image_entry_from_tiles(id.to_owned(), &tiles, 4, width, height, None)
            .expect("reshaped image");
        with_context("battle-interface-reshaped", &rom, entries, |ctx| {
            let result = locate(ctx, &mut Vec::new());
            assert!(
                matches!(&result, Err(GenRomProfileError::EntryShape { id: named, .. }) if named == id),
                "{id} as {width}x{height}: {:?}",
                result.map(|plan| plan.images.len())
            );
        });
    }
}

#[test]
fn each_image_declared_at_another_depth_is_refused() {
    for (id, size) in [
        (TEXTBOX_ID, (128, 128)),
        (PLAYER_ID, (128, 64)),
        (OPPONENT_ID, (128, 32)),
        (SHADOW_ID, (32, 8)),
    ] {
        let (rom, mut entries) = fixture();
        reshape(&mut entries, id, size, 8);
        with_context("battle-interface-depth", &rom, entries, |ctx| {
            let result = locate(ctx, &mut Vec::new());
            assert!(
                matches!(&result, Err(GenRomProfileError::EntryShape { id: named, .. }) if named == id),
                "{id} at 8bpp: {:?}",
                result.map(|plan| plan.images.len())
            );
        });
    }
}

/// Load `entries` as the runtime's pack, so a case can be held against
/// `AssetPack::battle_interface` itself.
fn runtime_pack(name: &str, entries: Vec<PackEntry>) -> AssetPack {
    let dir = scratch(name);
    let path = dir.join("runtime.pack");
    let mut writer = PackWriter::new();
    for entry in entries {
        writer.push(entry);
    }
    std::fs::write(&path, writer.finish().expect("pack")).expect("write pack");
    let pack = AssetPack::load(&path).expect("load pack");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
    pack
}

#[test]
fn a_textbox_tilemap_of_another_length_is_refused() {
    let control = runtime_pack("battle-interface-runtime-control", fixture().1);
    control
        .battle_interface()
        .expect("the full-size interface loads");

    for len in [32, 4094, 4098] {
        let map: Vec<u8> = tilemap()
            .into_iter()
            .map(|b| b ^ 0x55)
            .cycle()
            .take(len)
            .collect();
        let interface = || {
            let (rom, mut entries) = fixture();
            let rom = with_spare_copy(rom, &lz77_literals(&map));
            entries.retain(|entry| entry.id != TILEMAP_ID);
            entries.push(raw_entry(TILEMAP_ID.to_owned(), map.clone()));
            (rom, entries)
        };

        let pack = runtime_pack("battle-interface-runtime-length", interface().1);
        let result = pack.battle_interface();
        assert!(
            matches!(&result, Err(PackError::MalformedBattleInterfaceAsset { id, .. }) if id == TILEMAP_ID),
            "{TILEMAP_ID} at {len} bytes: {result:?}"
        );

        let (rom, entries) = interface();
        with_context("battle-interface-tilemap-length", &rom, entries, |ctx| {
            // The ROM does hold the payload, exactly once.
            let hits = ctx.lz77.find_all(std::slice::from_ref(&map));
            assert_eq!(
                hits[0],
                [u32::try_from(SPARE_AT).expect("in ROM")],
                "{TILEMAP_ID} at {len} bytes"
            );

            let mut report = Vec::new();
            let result = locate(ctx, &mut report).map(|plan| plan.tilemaps);
            assert!(
                matches!(&result, Err(GenRomProfileError::EntryShape { id: named, .. }) if named == TILEMAP_ID),
                "{TILEMAP_ID} at {len} bytes: {result:?}"
            );
            assert!(report.is_empty());
        });
    }
}
