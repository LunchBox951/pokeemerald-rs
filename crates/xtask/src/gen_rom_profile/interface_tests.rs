//! Interface locator tests over a synthetic ROM and pack.

use pack_format::{image_entry_from_tiles, palette_entry, PackEntry};
use rom_import::fixture::RomFixture;
use rom_import::Encoding;

use super::locate;
use crate::gen_rom_profile::error::GenRomProfileError;
use crate::gen_rom_profile::plan::{ReportLine, Resolution, SymbolExpectation};
use crate::gen_rom_profile::tests::{cross_check_ld_map, distinctive_tiles, with_context};

const ARROW: &str = "interface/image/down_arrow";
const DARK_ARROW: &str = "interface/image/down_arrow_alt";
const PALETTE: &str = "interface/palette/main_menu_bg";
/// `down_arrow.png` is one column of six tiles.
const ARROW_TILES: usize = 6;
const ARROW_AT: usize = 0x10_0000;
const DARK_ARROW_AT: usize = 0x10_8000;
const PALETTE_AT: usize = 0x11_0000;

fn arrow_tiles() -> Vec<u8> {
    distinctive_tiles(ARROW_TILES)
}

fn palette_colors() -> Vec<u16> {
    (0..16u16).map(|n| n * 0x0421 + 0x0111).collect()
}

/// The dark sheet: the light sheet's bytes shifted, so a search for one never
/// matches the other.
fn dark_arrow_tiles() -> Vec<u8> {
    arrow_tiles()
        .into_iter()
        .map(|byte| byte.wrapping_add(1))
        .collect()
}

fn arrow_entry() -> PackEntry {
    image_entry_from_tiles(ARROW.to_owned(), &arrow_tiles(), 4, 8, 48, None).expect("arrow entry")
}

fn dark_arrow_entry() -> PackEntry {
    image_entry_from_tiles(DARK_ARROW.to_owned(), &dark_arrow_tiles(), 4, 8, 48, None)
        .expect("dark arrow entry")
}

fn entries() -> Vec<PackEntry> {
    vec![
        arrow_entry(),
        dark_arrow_entry(),
        palette_entry(PALETTE.to_owned(), &palette_colors()).expect("palette"),
    ]
}

fn palette_bytes() -> Vec<u8> {
    palette_colors()
        .iter()
        .flat_map(|color| color.to_le_bytes())
        .collect()
}

fn rom_with(arrow_copies: &[usize]) -> Vec<u8> {
    let palette: Vec<u8> = palette_colors()
        .iter()
        .flat_map(|color| color.to_le_bytes())
        .collect();
    let mut rom = RomFixture::new().emerald_header();
    for &at in arrow_copies {
        rom = rom.write(at, &arrow_tiles());
    }
    rom.write(DARK_ARROW_AT, &dark_arrow_tiles())
        .write(PALETTE_AT, &palette)
        .finish()
}

#[test]
fn the_down_arrow_is_located_as_raw_four_bit_tiles() {
    with_context(
        "interface-arrow",
        &rom_with(&[ARROW_AT]),
        entries(),
        |ctx| {
            let mut report = Vec::new();
            let plan = locate(ctx, &mut report).expect("located");

            assert_eq!(plan.images.len(), 2);
            for (id, addr) in [(ARROW, 0x0810_0000), (DARK_ARROW, 0x0810_8000)] {
                let image = plan.images.iter().find(|image| image.id == id).expect(id);
                assert_eq!(image.addr, addr, "{id}");
                assert_eq!(image.encoding, Encoding::Raw);
                assert_eq!((image.rom_bit_depth, image.pack_bit_depth), (4, 4));
                assert_eq!((image.width, image.height), (8, 48));
                assert_eq!(image.tile_count, 6);
            }
            assert_eq!(plan.palettes.len(), 1);

            assert_eq!(report.len(), 3);
            assert!(report
                .iter()
                .all(|line| line.resolution == Resolution::UniqueSignature));
        },
    );
}

#[test]
fn the_down_arrow_is_a_translation_unit_local_static() {
    with_context(
        "interface-arrow-map",
        &rom_with(&[ARROW_AT]),
        entries(),
        |ctx| {
            let mut report = Vec::new();
            locate(ctx, &mut report).expect("located");
            for (id, symbol) in [
                (ARROW, "sDownArrowTiles"),
                (DARK_ARROW, "sDarkDownArrowTiles"),
            ] {
                let line = report.iter().find(|line| line.id == id).expect(id);
                assert_eq!(line.symbol, SymbolExpectation::Local(symbol.to_owned()));
            }
            // A map with no symbol at all is unreadable, so give it one global root.
            report.push(ReportLine::unique("global/root", 0x0820_0000, 4));
            let check = cross_check_ld_map("interface-arrow-map", &mut report, &[])
                .expect("a static the map cannot list must not fail the cross-check");
            assert_eq!((check.local, check.confirmed), (3, 1));
        },
    );
}

#[test]
fn an_arrow_the_rom_does_not_hold_is_not_found() {
    with_context("interface-arrow-absent", &rom_with(&[]), entries(), |ctx| {
        let err = locate(ctx, &mut Vec::new()).unwrap_err();
        assert!(matches!(err, GenRomProfileError::NotFound { .. }), "{err}");
    });
}

#[test]
fn a_second_copy_of_the_arrow_is_ambiguous_rather_than_paired() {
    let rom = rom_with(&[ARROW_AT, ARROW_AT + 0x1000]);
    with_context("interface-arrow-twin", &rom, entries(), |ctx| {
        let err = locate(ctx, &mut Vec::new()).unwrap_err();
        assert!(matches!(err, GenRomProfileError::Ambiguous { .. }), "{err}");
    });
}

#[test]
fn a_dark_arrow_the_rom_does_not_hold_is_not_found() {
    // The light sheet alone must not satisfy the dark sheet's search.
    let mut rom = RomFixture::new().emerald_header();
    rom = rom.write(ARROW_AT, &arrow_tiles());
    let palette: Vec<u8> = palette_colors()
        .iter()
        .flat_map(|color| color.to_le_bytes())
        .collect();
    let rom = rom.write(PALETTE_AT, &palette).finish();
    with_context("interface-dark-arrow-absent", &rom, entries(), |ctx| {
        let err = locate(ctx, &mut Vec::new()).unwrap_err();
        assert!(
            matches!(&err, GenRomProfileError::NotFound { id, .. } if id == DARK_ARROW),
            "{err}"
        );
    });
}

#[test]
fn a_second_copy_of_the_dark_arrow_is_ambiguous_rather_than_paired() {
    let rom = RomFixture::new()
        .emerald_header()
        .write(ARROW_AT, &arrow_tiles())
        .write(DARK_ARROW_AT, &dark_arrow_tiles())
        .write(DARK_ARROW_AT + 0x1000, &dark_arrow_tiles())
        .finish();
    with_context("interface-dark-arrow-twin", &rom, entries(), |ctx| {
        let err = locate(ctx, &mut Vec::new()).unwrap_err();
        assert!(matches!(err, GenRomProfileError::Ambiguous { .. }), "{err}");
    });
}

/// Locate with `light` and `dark` swapped in for the valid arrow entries.
fn locate_with(
    name: &str,
    rom: &[u8],
    light: PackEntry,
    dark: PackEntry,
) -> Result<super::InterfacePlan, GenRomProfileError> {
    let entries = vec![
        light,
        dark,
        palette_entry(PALETTE.to_owned(), &palette_colors()).expect("palette"),
    ];
    with_context(name, rom, entries, |ctx| locate(ctx, &mut Vec::new()))
}

fn assert_entry_shape(result: &Result<super::InterfacePlan, GenRomProfileError>, id: &str) {
    assert!(
        matches!(result, Err(GenRomProfileError::EntryShape { id: got, .. }) if got == id),
        "{result:?}"
    );
}

#[test]
fn a_reshaped_arrow_sheet_is_refused() {
    // The same six tiles laid out as 48x8 keep the ROM signature but not the
    // 8x48 shape the text printer accessors require.
    let reshaped =
        image_entry_from_tiles(ARROW.to_owned(), &arrow_tiles(), 4, 48, 8, None).expect("entry");
    let result = locate_with(
        "interface-arrow-reshaped",
        &rom_with(&[ARROW_AT]),
        reshaped,
        dark_arrow_entry(),
    );
    assert_entry_shape(&result, ARROW);
}

#[test]
fn a_reshaped_dark_arrow_sheet_is_refused() {
    let reshaped =
        image_entry_from_tiles(DARK_ARROW.to_owned(), &dark_arrow_tiles(), 4, 16, 24, None)
            .expect("entry");
    let result = locate_with(
        "interface-dark-arrow-reshaped",
        &rom_with(&[ARROW_AT]),
        arrow_entry(),
        reshaped,
    );
    assert_entry_shape(&result, DARK_ARROW);
}

#[test]
fn an_eight_bit_arrow_sheet_is_refused() {
    // 8x48 as the text printer wants, but 8bpp. The ROM holds the entry's own
    // bytes, so the search would match; only the shape check refuses it.
    let eight_bit = distinctive_tiles(12);
    let wide = image_entry_from_tiles(ARROW.to_owned(), &eight_bit, 8, 8, 48, None).expect("entry");
    let rom = RomFixture::new()
        .emerald_header()
        .write(ARROW_AT, &eight_bit)
        .write(DARK_ARROW_AT, &dark_arrow_tiles())
        .write(PALETTE_AT, &palette_bytes())
        .finish();
    let result = locate_with("interface-arrow-eight-bit", &rom, wide, dark_arrow_entry());
    assert_entry_shape(&result, ARROW);
}
