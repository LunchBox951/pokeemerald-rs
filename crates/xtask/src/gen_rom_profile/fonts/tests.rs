//! The keypad-icon sheet is found as plain row-major 4bpp tiles.

use assets::keypad_icons::{KeypadIconSheet, SHEET_HEIGHT, SHEET_WIDTH};
use assets::pack::AssetPack;
use pack_format::{image_entry, image_entry_from_tiles, PackEntry, PackWriter};
use rom_import::fixture::RomFixture;
use rom_import::Encoding;

use super::{locate_keypad_icons, KEYPAD_ICONS_ID};
use crate::gen_rom_profile::error::GenRomProfileError;
use crate::gen_rom_profile::plan::SymbolExpectation;
use crate::gen_rom_profile::tests::{scratch, with_context};

/// The sheet is 16x4 tiles of 32 bytes.
const SHEET_TILES: usize = 64;

/// Sixty-four tiles no two of which share a byte pattern.
fn sheet_tiles() -> Vec<u8> {
    (0..SHEET_TILES * 32)
        .map(|n| u8::try_from(n / 32).unwrap().wrapping_mul(37) ^ u8::try_from(n % 32).unwrap())
        .collect()
}

fn sheet_entry(tiles: &[u8]) -> pack_format::PackEntry {
    image_entry_from_tiles(KEYPAD_ICONS_ID.into(), tiles, 4, 128, 32, Some((1, 1))).expect("entry")
}

#[test]
fn the_sheet_is_found_once_as_row_major_tiles_and_named_for_its_static() {
    let tiles = sheet_tiles();
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &tiles)
        .finish();

    with_context("keypad-found", &rom, vec![sheet_entry(&tiles)], |ctx| {
        let mut report = Vec::new();
        let plans = locate_keypad_icons(ctx, &mut report).expect("found");
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].id, KEYPAD_ICONS_ID);
        assert_eq!(plans[0].addr, 0x0810_0000);
        assert_eq!(plans[0].encoding, Encoding::Raw);
        assert_eq!((plans[0].width, plans[0].height), (128, 32));
        assert_eq!(plans[0].rom_bit_depth, 4);
        assert_eq!(plans[0].tile_count, 64);
        // Several walks give the same bytes for a whole-image grid; the
        // largest is reported, as upstream wrote it.
        assert_eq!((plans[0].metatile_width, plans[0].metatile_height), (16, 4));
        assert_eq!(
            report[0].symbol,
            SymbolExpectation::Local("sKeypadIconTiles".to_owned())
        );
    });
}

#[test]
fn a_sheet_with_two_tiles_swapped_is_not_found() {
    // No metatile walk reproduces a lone swap, so the bytes are not the sheet.
    let tiles = sheet_tiles();
    let mut swapped = tiles.clone();
    swapped[..64].rotate_left(32);
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &swapped)
        .finish();

    with_context("keypad-swapped", &rom, vec![sheet_entry(&tiles)], |ctx| {
        let err = locate_keypad_icons(ctx, &mut Vec::new()).unwrap_err();
        assert!(
            matches!(&err, GenRomProfileError::NotFound { id } if id == KEYPAD_ICONS_ID),
            "{err}"
        );
    });
}

#[test]
fn a_pack_without_the_sheet_is_refused() {
    let rom = RomFixture::new().emerald_header().finish();
    with_context("keypad-missing", &rom, Vec::new(), |ctx| {
        let err = locate_keypad_icons(ctx, &mut Vec::new()).unwrap_err();
        assert!(
            matches!(&err, GenRomProfileError::MissingPackEntry(id) if id == KEYPAD_ICONS_ID),
            "{err}"
        );
    });
}

/// Whether the runtime's keypad accessor and sheet validator refuse `entry`.
/// `name` keeps each test's scratch directory apart, as the tests run in parallel.
fn runtime_rejects(name: &str, entry: PackEntry) -> bool {
    let dir = scratch(name);
    let path = dir.join("runtime.pack");
    let mut writer = PackWriter::new();
    writer.push(entry);
    std::fs::write(&path, writer.finish().expect("pack")).expect("write pack");
    let pack = AssetPack::load(&path).expect("load pack");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
    KeypadIconSheet::new(pack.keypad_icons().expect("keypad entry")).is_err()
}

#[test]
fn the_runtime_shape_is_the_one_the_runtime_exports() {
    assert_eq!((SHEET_WIDTH, SHEET_HEIGHT), (128, 32));
    assert!(!runtime_rejects(
        "keypad-runtime-ok",
        sheet_entry(&sheet_tiles())
    ));
}

#[test]
fn a_sheet_the_runtime_would_refuse_is_refused() {
    // The ROM holds the sheet's own 64 tiles, so only the pack entry's shape
    // is wrong: every case below would otherwise be located and planned at
    // the entry's own size.
    let tiles = sheet_tiles();
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &tiles)
        .finish();
    // A builder per case: an entry is consumed by the pack that holds it.
    let entry = |label: &str| match label {
        "tall" => wrong_tiles(&tiles, 32, 128),
        "square" => wrong_tiles(&tiles, 64, 64),
        "wide" => wrong_tiles(&tiles, 256, 16),
        _ => image_entry(
            KEYPAD_ICONS_ID.into(),
            128,
            32,
            8,
            sheet_entry(&tiles).payload,
        )
        .expect("entry"),
    };
    for label in ["tall", "square", "wide", "eight bits"] {
        assert!(
            runtime_rejects("keypad-runtime-refused", entry(label)),
            "{label}: the runtime accepts it, so the case proves nothing"
        );
        with_context("keypad-wrong-shape", &rom, vec![entry(label)], |ctx| {
            let mut report = Vec::new();
            let err = locate_keypad_icons(ctx, &mut report).unwrap_err();
            assert!(
                matches!(&err, GenRomProfileError::EntryShape { id, .. } if id == KEYPAD_ICONS_ID),
                "{label}: {err}"
            );
            assert!(report.is_empty(), "{label}");
        });
    }
}

/// The sheet's tiles as a 4bpp entry of another size.
fn wrong_tiles(tiles: &[u8], width: u32, height: u32) -> PackEntry {
    image_entry_from_tiles(
        KEYPAD_ICONS_ID.into(),
        tiles,
        4,
        width,
        height,
        Some((1, 1)),
    )
    .expect("entry")
}
