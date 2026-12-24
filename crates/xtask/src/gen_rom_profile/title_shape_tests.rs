//! Title sprite sheets against the sizes the title screen takes.

use super::locate;
use super::tests::title_fixture;
use crate::gen_rom_profile::error::GenRomProfileError;
use crate::gen_rom_profile::plan::{ImagePlan, ReportLine, TitleScreenPlan};
use crate::gen_rom_profile::tests::with_context;
use pack_format::{image_entry_from_tiles, tiles_from_image, EntryKind, PackEntry};
use rom_import::fixture::RomFixture;

const VERSION: &str = "title/image/emerald_version";
const PRESS_START: &str = "title/image/press_start";

/// Lay `id`'s tile stream out as a `width`x`height` raster, leaving the ROM's
/// copy of the stream valid.
fn reflow(entries: &mut [PackEntry], id: &str, rom_depth: u8, (width, height): (u32, u32)) {
    let entry = entries
        .iter_mut()
        .find(|entry| entry.id == id)
        .expect("sheet");
    let EntryKind::Image {
        width: from_width,
        height: from_height,
        bit_depth,
    } = entry.kind
    else {
        panic!("{id} is not an image");
    };
    let tiles =
        tiles_from_image(&entry.payload, rom_depth, from_width, from_height, None).expect("tiles");
    let reflowed = image_entry_from_tiles(id.to_owned(), &tiles, rom_depth, width, height, None)
        .expect("reflowed entry");
    assert_eq!(reflowed.payload.len(), entry.payload.len(), "{id}");
    entry.payload = reflowed.payload;
    entry.kind = EntryKind::Image {
        width,
        height,
        bit_depth,
    };
}

fn locate_title(
    name: &str,
    rom: &[u8],
    entries: Vec<PackEntry>,
    report: &mut Vec<ReportLine>,
) -> Result<TitleScreenPlan, GenRomProfileError> {
    with_context(name, rom, entries, |ctx| locate(ctx, report))
}

fn assert_refused(result: &Result<TitleScreenPlan, GenRomProfileError>, sheet: &str) {
    assert!(
        matches!(result, Err(GenRomProfileError::EntryShape { id, .. }) if id == sheet),
        "{sheet}: {:?}",
        result.as_ref().map(|plan| &plan.images)
    );
}

#[test]
fn sprite_sheets_of_the_runtime_shapes_are_located() {
    let (rom, entries) = title_fixture(&[]);
    let plan = locate_title("title-shapes-whole", &rom, entries, &mut Vec::new()).expect("located");
    let shape = |id: &str| {
        let image: &ImagePlan = plan.images.iter().find(|i| i.id == id).expect("planned");
        (
            image.width,
            image.height,
            image.pack_bit_depth,
            image.rom_bit_depth,
        )
    };
    assert_eq!(shape(VERSION), (128, 32, 8, 8));
    assert_eq!(shape(PRESS_START), (160, 24, 8, 4));
}

#[test]
fn a_reshaped_version_sheet_is_refused() {
    let (rom, mut entries) = title_fixture(&[]);
    reflow(&mut entries, VERSION, 8, (64, 64));
    let result = locate_title("title-shapes-version", &rom, entries, &mut Vec::new());
    assert_refused(&result, VERSION);
}

#[test]
fn a_reshaped_press_start_sheet_is_refused() {
    let (rom, mut entries) = title_fixture(&[]);
    reflow(&mut entries, PRESS_START, 4, (80, 48));
    let result = locate_title("title-shapes-press-start", &rom, entries, &mut Vec::new());
    assert_refused(&result, PRESS_START);
}

#[test]
fn a_reshaped_sheet_is_refused_before_the_rom_is_searched() {
    let rom = RomFixture::new().emerald_header().finish();
    for (sheet, rom_depth, shape) in [(VERSION, 8, (64, 64)), (PRESS_START, 4, (80, 48))] {
        let (_, mut entries) = title_fixture(&[]);
        reflow(&mut entries, sheet, rom_depth, shape);
        let mut report = Vec::new();
        let result = locate_title("title-shapes-unsearched", &rom, entries, &mut report);
        assert_refused(&result, sheet);
        assert!(report.is_empty(), "{sheet}");
    }
}
