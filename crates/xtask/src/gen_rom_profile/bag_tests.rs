//! Bag locator tests over a synthetic ROM and pack.

use assets::items::ItemId;
use assets::pack::AssetPack;
use pack_format::{
    image_entry, image_entry_from_tiles, palette_entry, raw_entry, PackEntry, PackWriter,
};
use rom_import::fixture::RomFixture;
use rom_import::Encoding;

use super::locate_expected;
use crate::gen_rom_profile::error::GenRomProfileError;
use crate::gen_rom_profile::plan::Resolution;
use crate::gen_rom_profile::tests::{distinctive_tiles, lz77_literals, scratch, with_context};

const ICON_TILES: usize = 9;

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

fn palette_bytes(seed: u16) -> (Vec<u16>, Vec<u8>) {
    let colors: Vec<u16> = (0..16u16).map(|n| n * 0x0421 + seed).collect();
    let bytes = colors.iter().flat_map(|c| c.to_le_bytes()).collect();
    (colors, bytes)
}

fn icon(id: &str, tiles: &[u8]) -> PackEntry {
    image_entry_from_tiles(id.to_owned(), tiles, 4, 24, 24, None).expect("icon entry")
}

fn blob() -> Vec<u8> {
    (0..64u8)
        .map(|n| n.wrapping_mul(7).wrapping_add(3))
        .collect()
}

#[test]
fn every_bag_family_is_located_with_its_own_encoding() {
    let tiles = distinctive_tiles(ICON_TILES);
    let (bag_colors, bag_bytes) = palette_bytes(0x1111);
    let (ball_colors, ball_bytes) = palette_bytes(0x2222);
    let (icon_colors, icon_bytes) = palette_bytes(0x3333);
    let blob = blob();
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &lz77_literals(&tiles))
        .write(0x11_0000, &lz77_literals(&bag_bytes))
        .write(0x12_0000, &ball_bytes)
        .write(0x13_0000, &lz77_literals(&icon_bytes))
        .write(0x14_0000, &lz77_literals(&blob))
        .finish();
    let entries = vec![
        icon("bag/item-icon/image/potion", &tiles),
        palette_entry("bag/palette/bag".into(), &bag_colors).expect("palette"),
        palette_entry("bag/palette/rotating_ball".into(), &ball_colors).expect("palette"),
        palette_entry("bag/item-icon/palette/potion".into(), &icon_colors).expect("palette"),
        raw_entry("bag/raw/menu".into(), blob.clone()),
    ];
    let expected = ids(&[
        "bag/raw/menu",
        "bag/palette/rotating_ball",
        "bag/item-icon/palette/potion",
        "bag/palette/bag",
        "bag/item-icon/image/potion",
    ]);

    with_context("bag-families", &rom, entries, |ctx| {
        let mut report = Vec::new();
        let plan = locate_expected(ctx, &expected, &mut report).expect("located");
        assert_eq!(plan.images.len(), 1);
        assert_eq!(plan.images[0].addr, 0x0810_0000);
        assert_eq!(plan.images[0].encoding, Encoding::Lz77);
        assert_eq!(plan.images[0].tile_count, 9);
        let palettes: Vec<_> = plan
            .palettes
            .iter()
            .map(|p| (p.id.as_str(), p.addr, p.encoding, p.color_count))
            .collect();
        assert_eq!(
            palettes,
            [
                (
                    "bag/item-icon/palette/potion",
                    0x0813_0000,
                    Encoding::Lz77,
                    16
                ),
                ("bag/palette/bag", 0x0811_0000, Encoding::Lz77, 16),
                ("bag/palette/rotating_ball", 0x0812_0000, Encoding::Raw, 16),
            ]
        );
        assert_eq!(plan.raws.len(), 1);
        assert_eq!(plan.raws[0].addr, 0x0814_0000);
        assert_eq!(plan.raws[0].encoding, Encoding::Lz77);
        assert_eq!(plan.raws[0].len, 64);
        assert_eq!(report.len(), 5);
        assert!(report
            .iter()
            .all(|line| line.resolution == Resolution::UniqueSignature));
    });
}

#[test]
fn an_uncompressed_bag_image_is_found_verbatim() {
    let tiles = distinctive_tiles(4);
    let entry =
        image_entry_from_tiles("bag/image/hm".into(), &tiles, 4, 16, 16, None).expect("entry");
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &tiles)
        .finish();
    with_context("bag-raw-image", &rom, vec![entry], |ctx| {
        let mut report = Vec::new();
        let plan = locate_expected(ctx, &ids(&["bag/image/hm"]), &mut report).expect("located");
        assert_eq!(plan.images[0].encoding, Encoding::Raw);
        assert_eq!(plan.images[0].addr, 0x0810_0000);
    });
}

#[test]
fn byte_identical_icons_in_two_copies_are_reported_as_identical() {
    let tiles = distinctive_tiles(ICON_TILES);
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &lz77_literals(&tiles))
        .write(0x11_0000, &lz77_literals(&tiles))
        .finish();
    let entries = vec![
        icon("bag/item-icon/image/antidote", &tiles),
        icon("bag/item-icon/image/status_heal", &tiles),
    ];
    let expected = ids(&[
        "bag/item-icon/image/antidote",
        "bag/item-icon/image/status_heal",
    ]);
    with_context("bag-identical", &rom, entries, |ctx| {
        let mut report = Vec::new();
        let plan = locate_expected(ctx, &expected, &mut report).expect("located");
        let addrs: Vec<u32> = plan.images.iter().map(|image| image.addr).collect();
        assert_eq!(addrs, [0x0810_0000, 0x0811_0000]);
        assert!(report
            .iter()
            .all(|line| line.resolution == Resolution::ArbitraryAmongIdentical));
    });
}

#[test]
fn identical_icons_sharing_one_copy_are_ambiguous() {
    let tiles = distinctive_tiles(ICON_TILES);
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &lz77_literals(&tiles))
        .finish();
    let entries = vec![
        icon("bag/item-icon/image/antidote", &tiles),
        icon("bag/item-icon/image/status_heal", &tiles),
    ];
    let expected = ids(&[
        "bag/item-icon/image/antidote",
        "bag/item-icon/image/status_heal",
    ]);
    with_context("bag-one-copy", &rom, entries, |ctx| {
        let err = locate_expected(ctx, &expected, &mut Vec::new()).unwrap_err();
        assert!(matches!(err, GenRomProfileError::Ambiguous { .. }), "{err}");
    });
}

#[test]
fn a_palette_absent_from_the_rom_or_stored_the_wrong_way_fails_closed() {
    let (colors, bytes) = palette_bytes(0x4444);
    let entry = || palette_entry("bag/item-icon/palette/potion".into(), &colors).expect("palette");
    let expected = ids(&["bag/item-icon/palette/potion"]);

    // Present only uncompressed: an icon palette is an LZ77 root.
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &bytes)
        .finish();
    with_context("bag-palette-raw", &rom, vec![entry()], |ctx| {
        let err = locate_expected(ctx, &expected, &mut Vec::new()).unwrap_err();
        assert!(matches!(err, GenRomProfileError::NotFound { .. }), "{err}");
    });

    // Present twice: ambiguity is an error, never a first match.
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &lz77_literals(&bytes))
        .write(0x11_0000, &lz77_literals(&bytes))
        .finish();
    with_context("bag-palette-twice", &rom, vec![entry()], |ctx| {
        let err = locate_expected(ctx, &expected, &mut Vec::new()).unwrap_err();
        assert!(matches!(err, GenRomProfileError::Ambiguous { .. }), "{err}");
    });
}

#[test]
fn a_wrong_kind_or_a_stray_expected_id_is_refused() {
    let rom = RomFixture::new().emerald_header().finish();
    let wrong = raw_entry("bag/palette/bag".into(), vec![0; 32]);
    with_context("bag-wrong-kind", &rom, vec![wrong], |ctx| {
        let err = locate_expected(ctx, &ids(&["bag/palette/bag"]), &mut Vec::new()).unwrap_err();
        assert!(
            matches!(err, GenRomProfileError::WrongPackEntryKind { .. }),
            "{err}"
        );
    });

    let stray = raw_entry("bag/other/thing".into(), vec![0]);
    with_context("bag-stray", &rom, vec![stray], |ctx| {
        let err = locate_expected(ctx, &ids(&["bag/other/thing"]), &mut Vec::new()).unwrap_err();
        assert!(
            matches!(err, GenRomProfileError::StructMismatch { .. }),
            "{err}"
        );
    });
}

#[test]
fn a_missing_bag_entry_is_refused_before_any_report_line() {
    let rom = RomFixture::new().emerald_header().finish();
    with_context("bag-missing", &rom, vec![], |ctx| {
        let mut report = Vec::new();
        let err = locate_expected(ctx, &ids(&["bag/raw/menu"]), &mut report).unwrap_err();
        assert!(
            matches!(&err, GenRomProfileError::MissingPackEntry(id) if id == "bag/raw/menu"),
            "{err}"
        );
        assert!(report.is_empty());
    });
}

#[test]
fn static_bag_roots_survive_a_map_that_omits_locals() {
    use crate::gen_rom_profile::plan::SymbolExpectation;
    use crate::gen_rom_profile::tests::assert_survives_ld_map;

    // `locate_expected` (through `locate_images` and `locate_palettes`) builds
    // every report line, so the test fails if either stops marking an upstream
    // `static` root as local.
    let ball_tiles = distinctive_tiles(4);
    // The select button is 24x16: six tiles.
    let select_tiles: Vec<u8> = distinctive_tiles(6)
        .iter()
        .map(|byte| byte ^ 0x5a)
        .collect();
    let (ball_colors, ball_bytes) = palette_bytes(0x2222);
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &ball_tiles)
        .write(0x11_0000, &select_tiles)
        .write(0x12_0000, &ball_bytes)
        .finish();
    let entries = vec![
        image_entry_from_tiles(
            "bag/image/rotating_ball".into(),
            &ball_tiles,
            4,
            16,
            16,
            None,
        )
        .expect("image"),
        image_entry_from_tiles(
            "bag/image/select_button".into(),
            &select_tiles,
            4,
            24,
            16,
            None,
        )
        .expect("image"),
        palette_entry("bag/palette/rotating_ball".into(), &ball_colors).expect("palette"),
    ];
    let expected = ids(&[
        "bag/image/rotating_ball",
        "bag/image/select_button",
        "bag/palette/rotating_ball",
    ]);

    with_context("bag-statics", &rom, entries, |ctx| {
        let mut report = Vec::new();
        locate_expected(ctx, &expected, &mut report).expect("located");
        assert_eq!(report.len(), 3);
        assert!(report
            .iter()
            .any(|line| line.id == "bag/image/select_button"
                && line.symbol == SymbolExpectation::Local("sRegisteredSelect_Gfx".to_owned())));
        assert_survives_ld_map("bag-statics-map", 0x0818_0000, &mut report);
    });
    // A global bag palette keeps its map check.
    assert_eq!(
        super::palette_symbol("bag/palette/bag"),
        SymbolExpectation::Unnamed
    );
}

#[test]
fn the_scroll_indicator_and_swap_line_sheets_keep_their_upstream_encodings() {
    use crate::gen_rom_profile::plan::SymbolExpectation;

    // `list_menu.c:289-290`: LZ77 sheet, uncompressed `static` palette.
    // `graphics.c:1151-1152`: LZ77 sheet and LZ77 palette, both global.
    let arrow_tiles = distinctive_tiles(8);
    let line_tiles: Vec<u8> = arrow_tiles.iter().map(|byte| byte ^ 0x5a).collect();
    let (red_colors, red_bytes) = palette_bytes(0x5555);
    let (line_colors, line_bytes) = palette_bytes(0x6666);
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &lz77_literals(&arrow_tiles))
        .write(0x11_0000, &red_bytes)
        .write(0x12_0000, &lz77_literals(&line_tiles))
        .write(0x13_0000, &lz77_literals(&line_bytes))
        .finish();
    let sheet = |id: &str, tiles: &[u8]| {
        image_entry_from_tiles(id.into(), tiles, 4, 16, 32, None).expect("image")
    };
    let entries = vec![
        sheet("bag/image/scroll_indicator", &arrow_tiles),
        palette_entry("bag/palette/scroll_indicator".into(), &red_colors).expect("palette"),
        sheet("bag/image/swap_line", &line_tiles),
        palette_entry("bag/palette/swap_line".into(), &line_colors).expect("palette"),
    ];
    let expected = ids(&[
        "bag/palette/swap_line",
        "bag/image/swap_line",
        "bag/palette/scroll_indicator",
        "bag/image/scroll_indicator",
    ]);

    with_context("bag-scroll-swap", &rom, entries, |ctx| {
        let mut report = Vec::new();
        let plan = locate_expected(ctx, &expected, &mut report).expect("located");
        let images: Vec<_> = plan
            .images
            .iter()
            .map(|p| (p.id.as_str(), p.addr, p.encoding, p.tile_count))
            .collect();
        assert_eq!(
            images,
            [
                ("bag/image/scroll_indicator", 0x0810_0000, Encoding::Lz77, 8),
                ("bag/image/swap_line", 0x0812_0000, Encoding::Lz77, 8),
            ]
        );
        let palettes: Vec<_> = plan
            .palettes
            .iter()
            .map(|p| (p.id.as_str(), p.addr, p.encoding, p.color_count))
            .collect();
        assert_eq!(
            palettes,
            [
                (
                    "bag/palette/scroll_indicator",
                    0x0811_0000,
                    Encoding::Raw,
                    16
                ),
                ("bag/palette/swap_line", 0x0813_0000, Encoding::Lz77, 16),
            ]
        );
        let symbol = |id: &str| {
            report
                .iter()
                .find(|line| line.id == id)
                .unwrap()
                .symbol
                .clone()
        };
        assert_eq!(
            symbol("bag/image/scroll_indicator"),
            SymbolExpectation::Local("sScrollIndicator_Gfx".to_owned())
        );
        assert_eq!(
            symbol("bag/palette/scroll_indicator"),
            SymbolExpectation::Local("sRedInterface_Pal".to_owned())
        );
        assert_eq!(symbol("bag/image/swap_line"), SymbolExpectation::Unnamed);
        assert_eq!(symbol("bag/palette/swap_line"), SymbolExpectation::Unnamed);
    });
}

#[test]
fn the_menu_info_sheet_and_palettes_are_located_uncompressed() {
    use crate::gen_rom_profile::plan::SymbolExpectation;

    // `graphics.c:1264-1267`: global `.4bpp` sheet and three `.gbapal` palettes,
    // all linked uncompressed.
    let tiles = distinctive_tiles(256);
    let (first_colors, first_bytes) = palette_bytes(0x7001);
    let (second_colors, second_bytes) = palette_bytes(0x7002);
    let (third_colors, third_bytes) = palette_bytes(0x7003);
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x10_0000, &first_bytes)
        .write(0x10_0020, &second_bytes)
        .write(0x10_0040, &third_bytes)
        .write(0x10_0060, &tiles)
        .finish();
    let entries = vec![
        image_entry_from_tiles("bag/image/menu_info".into(), &tiles, 4, 128, 128, None)
            .expect("image"),
        palette_entry("bag/palette/menu_info1".into(), &first_colors).expect("palette"),
        palette_entry("bag/palette/menu_info2".into(), &second_colors).expect("palette"),
        palette_entry("bag/palette/menu_info3".into(), &third_colors).expect("palette"),
    ];
    let expected = ids(&[
        "bag/palette/menu_info3",
        "bag/image/menu_info",
        "bag/palette/menu_info1",
        "bag/palette/menu_info2",
    ]);

    with_context("bag-menu-info", &rom, entries, |ctx| {
        let mut report = Vec::new();
        let plan = locate_expected(ctx, &expected, &mut report).expect("located");
        let images: Vec<_> = plan
            .images
            .iter()
            .map(|p| (p.id.as_str(), p.addr, p.encoding, p.tile_count))
            .collect();
        assert_eq!(
            images,
            [("bag/image/menu_info", 0x0810_0060, Encoding::Raw, 256)]
        );
        let palettes: Vec<_> = plan
            .palettes
            .iter()
            .map(|p| (p.id.as_str(), p.addr, p.encoding, p.color_count))
            .collect();
        assert_eq!(
            palettes,
            [
                ("bag/palette/menu_info1", 0x0810_0000, Encoding::Raw, 16),
                ("bag/palette/menu_info2", 0x0810_0020, Encoding::Raw, 16),
                ("bag/palette/menu_info3", 0x0810_0040, Encoding::Raw, 16),
            ]
        );
        assert!(report
            .iter()
            .all(|line| line.symbol == SymbolExpectation::Unnamed));
    });
}

#[test]
fn every_raw_bag_palette_must_be_a_sixteen_colour_bank() {
    // The bag runtime (`crates/assets/src/pack/bag.rs` `bag_palette`) refuses
    // any other size, so the generator must not emit a root it would reject,
    // even when the ROM holds the pack's bytes at one unique address.
    let raw_palettes = [
        "bag/palette/rotating_ball",
        "bag/palette/scroll_indicator",
        "bag/palette/menu_info1",
        "bag/palette/menu_info2",
        "bag/palette/menu_info3",
    ];
    // The ROM keeps the whole run, so every prefix below matches exactly once.
    let run: Vec<u16> = (0..32u16).map(|n| n * 0x0421 + 0x2222).collect();
    let run_bytes: Vec<u8> = run.iter().flat_map(|c| c.to_le_bytes()).collect();
    let rom = RomFixture::new()
        .emerald_header()
        .write(0x12_0000, &run_bytes)
        .finish();
    for id in raw_palettes {
        for colour_count in [8usize, 15, 17, 32] {
            let entries = vec![palette_entry(id.into(), &run[..colour_count]).expect("palette")];
            let expected = ids(&[id]);

            with_context("bag-wrong-size-palette", &rom, entries, |ctx| {
                let mut report = Vec::new();
                let err = locate_expected(ctx, &expected, &mut report).unwrap_err();
                assert!(
                    matches!(&err, GenRomProfileError::EntryShape { id: bad, .. } if bad == id),
                    "{id} with {colour_count} colours: {err}"
                );
                assert!(report.is_empty(), "{id} with {colour_count} colours");
            });
        }
    }
}

/// Every bag image the runtime reads with its one shape and an alternative
/// shape of the same tile count (`crates/assets/src/pack/bag.rs`, `bag_sheet`):
/// the sizes `bag_assets`, `scroll_indicator`, `swap_line`, `menu_info` and
/// `item_icon` take. The runtime keeps its table private, so the tests below
/// hold the generator's table against the runtime accessors themselves.
/// A sheet's id, its runtime size, and an alternative size of the same tile count.
type Sheet = (&'static str, (u32, u32), (u32, u32));

const SHEETS: [Sheet; 10] = [
    ("bag/image/menu", (128, 32), (32, 128)),
    ("bag/image/male", (64, 384), (384, 64)),
    ("bag/image/female", (64, 384), (128, 192)),
    ("bag/image/rotating_ball", (16, 16), (32, 8)),
    ("bag/image/select_button", (24, 16), (16, 24)),
    ("bag/image/hm", (16, 16), (8, 32)),
    ("bag/image/scroll_indicator", (16, 32), (32, 16)),
    ("bag/image/swap_line", (16, 32), (8, 64)),
    ("bag/image/menu_info", (128, 128), (256, 64)),
    ("bag/item-icon/image/potion", (24, 24), (72, 8)),
];

/// The item whose icon is `bag/item-icon/{image,palette}/potion`.
const POTION: ItemId = ItemId(13);

fn tile_count((width, height): (u32, u32)) -> usize {
    (width as usize / 8) * (height as usize / 8)
}

/// The ROM tiles of sheet `index`, distinct from every other sheet's.
fn sheet_tiles(index: usize, size: (u32, u32)) -> Vec<u8> {
    let salt = u8::try_from(index).expect("few sheets") * 0x13 + 1;
    distinctive_tiles(tile_count(size))
        .iter()
        .map(|byte| byte ^ salt)
        .collect()
}

/// Every sheet at the runtime's shape, except `replacement`'s id when given.
fn runtime_images(replacement: Option<PackEntry>) -> Vec<PackEntry> {
    let mut images: Vec<PackEntry> = SHEETS
        .iter()
        .enumerate()
        .filter(|(_, &(id, ..))| replacement.as_ref().is_none_or(|entry| entry.id != id))
        .map(|(index, &(id, (width, height), _))| {
            let tiles = sheet_tiles(index, (width, height));
            image_entry_from_tiles(id.into(), &tiles, 4, width, height, None).expect("image")
        })
        .collect();
    images.extend(replacement);
    images
}

/// A ROM holding every sheet's tiles exactly as upstream stores them.
fn sheet_rom() -> Vec<u8> {
    let mut rom = RomFixture::new().emerald_header();
    for (index, &(id, size, _)) in SHEETS.iter().enumerate() {
        let tiles = sheet_tiles(index, size);
        let at = 0x10_0000 + 0x1_0000 * index;
        rom = if super::encoding_of(id) == Encoding::Raw {
            rom.write(at, &tiles)
        } else {
            rom.write(at, &lz77_literals(&tiles))
        };
    }
    rom.finish()
}

/// `images` plus every palette and the tilemap the runtime also needs, loaded
/// as the runtime's pack so a case can be held against its accessors.
fn runtime_pack(name: &str, images: Vec<PackEntry>) -> AssetPack {
    let colors = |count: u16| -> Vec<u16> { (0..count).map(|n| n * 0x0421).collect() };
    let mut entries = images;
    for (id, count) in [
        ("bag/palette/menu/male", 32),
        ("bag/palette/menu/female", 32),
        ("bag/palette/bag", 16),
        ("bag/palette/rotating_ball", 16),
        ("bag/palette/scroll_indicator", 16),
        ("bag/palette/swap_line", 16),
        ("bag/palette/menu_info1", 16),
        ("bag/palette/menu_info2", 16),
        ("bag/palette/menu_info3", 16),
        ("bag/item-icon/palette/potion", 16),
    ] {
        entries.push(palette_entry(id.into(), &colors(count)).expect("palette"));
    }
    entries.push(raw_entry("bag/raw/menu".into(), vec![0; 32 * 32 * 2]));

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

/// Whether the runtime accessor that reads image `id` rejects `pack`.
fn runtime_rejects(pack: &AssetPack, id: &str) -> bool {
    let bag = pack.bag_assets();
    match id {
        "bag/image/scroll_indicator" => bag.expect("fixed sheets").scroll_indicator().is_err(),
        "bag/image/swap_line" => bag.expect("fixed sheets").swap_line().is_err(),
        "bag/image/menu_info" => bag.expect("fixed sheets").menu_info().is_err(),
        "bag/item-icon/image/potion" => bag.expect("fixed sheets").item_icon(POTION).is_err(),
        _ => bag.is_err(),
    }
}

#[test]
fn every_bag_image_with_the_runtime_shape_is_located() {
    let pack = runtime_pack("bag-runtime-ok", runtime_images(None));
    for (id, ..) in SHEETS {
        assert!(!runtime_rejects(&pack, id), "{id}: the runtime refuses it");
    }
    let expected: Vec<String> = SHEETS.iter().map(|&(id, ..)| id.to_owned()).collect();
    with_context("bag-shapes-ok", &sheet_rom(), runtime_images(None), |ctx| {
        let plan = locate_expected(ctx, &expected, &mut Vec::new()).expect("located");
        assert_eq!(plan.images.len(), SHEETS.len());
        for (id, (width, height), _) in SHEETS {
            let planned = plan.images.iter().find(|p| p.id == id).expect("planned");
            assert_eq!((planned.width, planned.height), (width, height), "{id}");
            assert_eq!(planned.pack_bit_depth, 4, "{id}");
        }
    });
}

#[test]
fn a_bag_image_the_runtime_would_refuse_is_refused() {
    let rom = sheet_rom();
    let expected: Vec<String> = SHEETS.iter().map(|&(id, ..)| id.to_owned()).collect();
    for (index, &(id, size, (other_width, other_height))) in SHEETS.iter().enumerate() {
        let tiles = sheet_tiles(index, size);
        let pixels = runtime_images(None)
            .into_iter()
            .find(|entry| entry.id == id)
            .expect("entry")
            .payload;
        // The ROM's own tiles at other dimensions, then the same pixels at
        // another depth.
        let wrong = |label: &str| {
            if label == "dimensions" {
                image_entry_from_tiles(id.into(), &tiles, 4, other_width, other_height, None)
            } else {
                image_entry(id.into(), size.0, size.1, 8, pixels.clone())
            }
            .expect("image")
        };
        for label in ["dimensions", "depth"] {
            let runtime = runtime_pack("bag-shape-runtime", runtime_images(Some(wrong(label))));
            assert!(
                runtime_rejects(&runtime, id),
                "{id} with other {label}: the runtime accepts it, so the case proves nothing"
            );
            with_context(
                "bag-shape-refused",
                &rom,
                runtime_images(Some(wrong(label))),
                |ctx| {
                    let mut report = Vec::new();
                    let result = locate_expected(ctx, &expected, &mut report);
                    assert!(
                        matches!(&result, Err(GenRomProfileError::EntryShape { id: bad, .. }) if bad == id),
                        "{id} with other {label}: {:?}",
                        result.map(|plan| plan.images.len())
                    );
                    assert!(report.is_empty(), "{id} with other {label}");
                },
            );
        }
    }
}
