//! Locating object-event sprite sheets and their palettes.
//!
//! Sheets are uncompressed art located through [`super::images`], which
//! also handles duplicates.
//!
//! Several object-event palette banks appear two or three times in the ROM,
//! and unlike duplicate art only one copy is the bank the game loads under
//! a tag. `sObjectEventSpritePalettes`, the `{data, tag}` table in
//! `src/event_object_movement.c`, picks it. A unique bank's table entry
//! locates the table, whose extent then selects the real copy of each
//! ambiguous bank. A bank the table does not reference is refused, as the
//! importer rejects roots outside the table.
//!
//! The tall-grass field-effect sheet is located like any other sheet. Its
//! palette, `gFieldEffectObjectPalette1`, is bound through a field-effect
//! template and is not in that table, so it is located separately and must
//! match exactly one place in the ROM.

use rom_import::Encoding;

mod shapes;

use super::error::GenRomProfileError;
use super::images::{locate_images, ImageQuery};
use super::locate::{only_one_matching, slice_at_addr, to_offset, u16_at_addr, u32_at_addr};
use super::palettes::locate_unique;
use super::plan::{PalettePlan, ReportLine, Resolution, SpritePlan, SymbolExpectation};
use super::tilesets::len32;
use super::Context;
use crate::extract::scope::{GENERAL_1_PALETTE_ID, TALL_GRASS_IMAGE_ID};

/// One `struct SpritePalette`: a pointer, a `u16` tag, and two bytes of
/// padding.
const RECORD_BYTES: u32 = 8;
/// Offset of the `tag` field inside a record.
const FIELD_TAG: u32 = 4;
/// Offset of the padding after the tag.
const FIELD_PADDING: u32 = 6;
/// Exclusive bound on a neighbour's tag distance from the seed record for it
/// to still belong to the table. Object-event tags form one dense block.
const TAG_SPREAD: u16 = 0x100;
/// How many records the importer reads before it decides the terminator is
/// missing (`MAX_RECORDS` in `rom-import`'s `domains/sprites.rs`). The
/// terminator must sit at an index below this, or the importer refuses the
/// table, so the locator refuses it too.
const MAX_RECORDS: u32 = 128;

/// Locate every object-event sprite sheet and palette.
///
/// # Errors
///
/// [`GenRomProfileError::EntryShape`] for a sheet the overworld loads at a
/// size other than the pack entry's, before anything is searched. Any other
/// [`GenRomProfileError`] a locator raises, plus
/// [`GenRomProfileError::StructMismatch`] if `sObjectEventSpritePalettes`
/// cannot be found or does not reference exactly one copy of a bank.
pub fn locate(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<SpritePlan, GenRomProfileError> {
    super::inventory::require_sprites(ctx.pack)?;
    check_sheet_shapes(ctx)?;
    let queries: Vec<ImageQuery> = ctx
        .pack
        .ids_with_prefix("sprite/")
        .into_iter()
        .filter(|id| !id.starts_with("sprite/palette/"))
        .chain([TALL_GRASS_IMAGE_ID.to_owned()])
        .map(ImageQuery::raw)
        .collect();
    let sheets = locate_images(ctx, &queries, report)?;

    let ids = ctx.pack.ids_with_prefix("sprite/palette/");
    let mut needles = Vec::with_capacity(ids.len());
    for id in &ids {
        needles.push(ctx.pack.get(id)?.payload.clone());
    }
    let hits = ctx.raw.find_all_uncapped(&needles);

    let seed = ids
        .iter()
        .zip(hits.iter())
        .find(|(_, offsets)| offsets.len() == 1)
        .map(|(id, offsets)| (id.clone(), super::locate::to_addr(offsets[0])))
        .ok_or_else(|| GenRomProfileError::StructMismatch {
            id: "sObjectEventSpritePalettes".to_owned(),
            reason: "no object-event palette is unique, so nothing seeds the table".to_owned(),
        })?;
    let table = find_palette_table(ctx, seed.1)?;
    report.push(
        ReportLine::unique(
            "sObjectEventSpritePalettes",
            table.start,
            table.end - table.start,
        )
        .with(Resolution::StructDerived)
        .local_symbol("sObjectEventSpritePalettes")
        .note(format!("seeded from `{}`", seed.0)),
    );

    let mut palettes = Vec::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let asset = ctx.pack.get(id)?;
        let candidates: Vec<u32> = hits[index]
            .iter()
            .copied()
            .map(super::locate::to_addr)
            .collect();
        if candidates.is_empty() {
            return Err(GenRomProfileError::NotFound { id: id.clone() });
        }
        let addr = only_one_matching(
            id,
            "a reference from sObjectEventSpritePalettes",
            candidates.iter().copied(),
            |&addr| table.references(ctx, addr),
        )?;
        let (resolution, note) = if candidates.len() == 1 {
            (Resolution::UniqueSignature, None)
        } else {
            (
                Resolution::StructDerived,
                Some(format!(
                    "{} identical banks in the ROM; the palette table names this one",
                    candidates.len()
                )),
            )
        };
        let mut line = ReportLine::unique(id, addr, len32(&asset.payload))
            .with(resolution)
            .symbol_contains(["gObjectEventPal_"]);
        if let Some(note) = note {
            line = line.note(note);
        }
        report.push(line);
        palettes.push(PalettePlan {
            id: id.clone(),
            addr,
            color_count: asset.palette_colors(id)?,
            encoding: Encoding::Raw,
        });
    }

    let field_effect_palettes = locate_unique(
        ctx,
        &[GENERAL_1_PALETTE_ID.to_owned()],
        &|_| SymbolExpectation::Exact("gFieldEffectObjectPalette1".to_owned()),
        report,
    )?;

    Ok(SpritePlan {
        palette_table: table.start,
        sheets,
        palettes,
        field_effect_palettes,
    })
}

/// Refuse a sheet whose size the overworld rejects, before the sheets are
/// located: the search would otherwise plan the entry's own width and height
/// for a ROM that holds the right tiles.
fn check_sheet_shapes(ctx: &Context<'_>) -> Result<(), GenRomProfileError> {
    let ids = ctx
        .pack
        .ids_with_prefix("sprite/")
        .into_iter()
        .chain([TALL_GRASS_IMAGE_ID.to_owned()]);
    for id in ids {
        let Some((want_width, want_height)) = shapes::required(&id) else {
            continue;
        };
        let (width, height, _) = ctx.pack.get(&id)?.image_shape(&id)?;
        if (width, height) != (want_width, want_height) {
            return Err(GenRomProfileError::EntryShape {
                id,
                reason: format!(
                    "is {width}x{height}: the overworld takes {want_width}x{want_height}"
                ),
            });
        }
    }
    Ok(())
}

/// The extent of `sObjectEventSpritePalettes`, in GBA bus addresses.
struct PaletteTable {
    start: u32,
    end: u32,
}

impl PaletteTable {
    /// Whether some record in the table points at `target`.
    fn references(&self, ctx: &Context<'_>, target: u32) -> bool {
        let mut at = self.start;
        while at < self.end {
            if u32_at_addr(ctx.rom, at) == Some(target) {
                return true;
            }
            at += RECORD_BYTES;
        }
        false
    }
}

/// Find the table by the one record that points at a bank found only once.
fn find_palette_table(ctx: &Context<'_>, seed: u32) -> Result<PaletteTable, GenRomProfileError> {
    let id = "sObjectEventSpritePalettes";
    let record = only_one_matching(
        id,
        "the `struct SpritePalette` layout",
        ctx.pointers.refs_to(seed).iter().copied(),
        |&at| record_shape(ctx, at).is_some(),
    )?;
    let seed_tag = record_shape(ctx, record).ok_or_else(|| GenRomProfileError::StructMismatch {
        id: id.to_owned(),
        reason: "the seed record stopped reading as one".to_owned(),
    })?;

    let mut start = record;
    while let Some(previous) = start.checked_sub(RECORD_BYTES) {
        if !is_neighbour(ctx, previous, seed_tag) {
            break;
        }
        start = previous;
    }
    let mut end = record + RECORD_BYTES;
    while is_neighbour(ctx, end, seed_tag) {
        end += RECORD_BYTES;
    }
    // The importer reads whole records up to one with a NULL `data`, so a
    // table ending in anything else (filler, a stray record) or whose
    // terminator record is cut short by the image end is one it cannot read.
    let terminator = slice_at_addr(ctx.rom, end, RECORD_BYTES as usize);
    if terminator.map(|record| &record[..4]) != Some(&[0, 0, 0, 0]) {
        return Err(GenRomProfileError::StructMismatch {
            id: id.to_owned(),
            reason: format!("the table at {start:#010X} does not end in a NULL terminator"),
        });
    }
    let live = (end - start) / RECORD_BYTES;
    if live >= MAX_RECORDS {
        return Err(GenRomProfileError::StructMismatch {
            id: id.to_owned(),
            reason: format!(
                "the table at {start:#010X} holds {live} records, so its terminator is past \
                 the importer's {MAX_RECORDS}-record bound"
            ),
        });
    }
    Ok(PaletteTable { start, end })
}

/// The tag of a well-formed `struct SpritePalette` at `at`, if it is one.
fn record_shape(ctx: &Context<'_>, at: u32) -> Option<u16> {
    let data = u32_at_addr(ctx.rom, at)?;
    to_offset(data)?;
    if u16_at_addr(ctx.rom, at + FIELD_PADDING)? != 0 {
        return None;
    }
    let tag = u16_at_addr(ctx.rom, at + FIELD_TAG)?;
    (tag != 0).then_some(tag)
}

/// Whether `at` continues the same table as a record tagged `seed_tag`.
fn is_neighbour(ctx: &Context<'_>, at: u32, seed_tag: u16) -> bool {
    record_shape(ctx, at).is_some_and(|tag| tag.abs_diff(seed_tag) < TAG_SPREAD)
}

#[cfg(test)]
mod tests {
    use pack_format::{image_entry_from_tiles, palette_entry, PackEntry};
    use rom_import::fixture::RomFixture;

    use super::{locate, PaletteTable, RECORD_BYTES};
    use crate::extract::scope::{GENERAL_1_PALETTE_ID, TALL_GRASS_IMAGE_ID};
    use crate::gen_rom_profile::error::GenRomProfileError;
    use crate::gen_rom_profile::plan::{Resolution, SymbolExpectation};
    use crate::gen_rom_profile::tests::{cross_check_ld_map, distinctive_tiles, with_context};

    /// Where the fixture plants the tall-grass sheet and its palette.
    const GRASS_SHEET_AT: usize = 0x2_0000;
    const GRASS_PALETTE_AT: usize = 0x2_1000;
    /// The tall-grass sheet is five frames of 2x2 tiles.
    const GRASS_TILES: usize = 20;

    const SEED: &str = "sprite/palette/a_seed";
    const TARGET: &str = "sprite/palette/z_target";

    #[test]
    fn a_table_spans_whole_records() {
        let table = PaletteTable {
            start: 0x0850_BBC8,
            end: 0x0850_BBC8 + RECORD_BYTES * 4,
        };
        assert_eq!(table.end - table.start, 32);
    }

    fn colors(base: u16) -> Vec<u16> {
        (0..16u16).map(|index| base + index * 0x0421).collect()
    }

    fn bytes(colors: &[u16]) -> Vec<u8> {
        colors.iter().flat_map(|c| c.to_le_bytes()).collect()
    }

    fn record(data: u32, tag: u16) -> Vec<u8> {
        let mut out = data.to_le_bytes().to_vec();
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    /// The record with a NULL `data` that ends `sObjectEventSpritePalettes`.
    fn terminator() -> Vec<u8> {
        record(0, 0)
    }

    /// Where the fixture plants the first sheet, clear of the palettes, the
    /// table and the tall-grass sheet.
    const SHEETS_AT: usize = 0x10_0000;

    /// The size sheet `id` is packed at: what the overworld takes, else one
    /// tile.
    fn sheet_size(id: &str) -> (u32, u32) {
        super::shapes::required(id).unwrap_or((8, 8))
    }

    /// Distinct 4bpp art for sheet `index`, repeated to fill `width`x`height`.
    fn sheet_art(index: usize, (width, height): (u32, u32)) -> Vec<u8> {
        let mut tile = [0x12; 32];
        tile[0] = u8::try_from(index).expect("sheet index fits a byte");
        let tiles = usize::try_from(width / 8 * (height / 8)).expect("a tile count");
        tile.repeat(tiles)
    }

    /// `ids` packed at their [`sheet_size`] from [`sheet_art`].
    fn sheet_entries(ids: &[String]) -> Vec<PackEntry> {
        ids.iter()
            .enumerate()
            .map(|(index, id)| {
                let (width, height) = sheet_size(id);
                let art = sheet_art(index, (width, height));
                image_entry_from_tiles(id.clone(), &art, 4, width, height, None).expect("sheet")
            })
            .collect()
    }

    /// A pack holding every required sheet plus the seed and target
    /// palettes, and a ROM planting the table `records` and the palettes at
    /// `target_copies`.
    fn fixture(records: &[Vec<u8>], target_copies: &[usize]) -> (Vec<u8>, Vec<PackEntry>) {
        fixture_with_grass_palette(records, target_copies, &[GRASS_PALETTE_AT])
    }

    /// [`fixture`] with the field-effect palette planted at each of
    /// `grass_palette_copies`.
    fn fixture_with_grass_palette(
        records: &[Vec<u8>],
        target_copies: &[usize],
        grass_palette_copies: &[usize],
    ) -> (Vec<u8>, Vec<PackEntry>) {
        let seed = colors(0x0100);
        let target = colors(0x0200);
        let sheet_ids = crate::extract::scope::sprite_sheet_ids();
        let mut entries = sheet_entries(&sheet_ids);
        let grass_tiles = distinctive_tiles(GRASS_TILES);
        entries.push(
            image_entry_from_tiles(
                TALL_GRASS_IMAGE_ID.into(),
                &grass_tiles,
                4,
                80,
                16,
                Some((2, 2)),
            )
            .expect("tall grass"),
        );
        let grass_palette = colors(0x0300);
        entries
            .push(palette_entry(GENERAL_1_PALETTE_ID.into(), &grass_palette).expect("general 1"));
        entries.push(palette_entry(SEED.into(), &seed).expect("seed"));
        entries.push(palette_entry(TARGET.into(), &target).expect("target"));
        // Fixed banks alias the planted seed; these tests vary only TARGET.
        for id in crate::extract::scope::sprite_palette_ids() {
            entries.push(palette_entry(id, &seed).expect("fixed sprite palette"));
        }
        let mut rom = RomFixture::new()
            .emerald_header()
            .write(0x2000, &bytes(&seed));
        // Each sheet gets distinct art and one copy: ids sharing art would
        // need a copy apiece.
        let mut at = SHEETS_AT;
        for (index, id) in sheet_ids.iter().enumerate() {
            let art = sheet_art(index, sheet_size(id));
            rom = rom.write(at, &art);
            at += art.len().next_multiple_of(0x40);
        }
        for &at in target_copies {
            rom = rom.write(at, &bytes(&target));
        }
        rom = rom.write(GRASS_SHEET_AT, &grass_tiles);
        for &at in grass_palette_copies {
            rom = rom.write(at, &bytes(&grass_palette));
        }
        let table: Vec<u8> = records.concat();
        (rom.write(0x4000, &table).finish(), entries)
    }

    /// `entries` with `id` repacked at `size` from the art the ROM holds for
    /// it, cut to the new raster.
    fn reshaped(
        mut entries: Vec<PackEntry>,
        id: &str,
        (width, height): (u32, u32),
    ) -> Vec<PackEntry> {
        let art = if id == TALL_GRASS_IMAGE_ID {
            distinctive_tiles(GRASS_TILES)
        } else {
            let index = crate::extract::scope::sprite_sheet_ids()
                .iter()
                .position(|sheet| sheet == id)
                .expect("an inventory sheet");
            sheet_art(index, sheet_size(id))
        };
        let tiles = usize::try_from(width / 8 * (height / 8)).expect("a tile count");
        let entry = entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .expect("a packed sheet");
        *entry = image_entry_from_tiles(
            id.into(),
            &art[..art.len().min(tiles * 32)],
            4,
            width,
            height,
            None,
        )
        .expect("reshaped sheet");
        entries
    }

    fn records_for_shape_tests() -> Vec<Vec<u8>> {
        vec![
            record(0x0800_2000, 0x1100),
            record(0x0800_3000, 0x1101),
            terminator(),
        ]
    }

    #[test]
    fn a_player_walking_sheet_the_avatar_rejects_is_refused() {
        // The avatar takes 144x32.
        let (rom, entries) = fixture(&records_for_shape_tests(), &[0x3000]);
        let entries = reshaped(entries, "sprite/brendan/walking", (8, 8));
        with_context("player-sheet-geometry", &rom, entries, |ctx| {
            let mut report = Vec::new();
            let result = locate(ctx, &mut report);
            assert!(
                matches!(&result, Err(GenRomProfileError::EntryShape { id, .. }) if id == "sprite/brendan/walking"),
                "expected EntryShape for sprite/brendan/walking, got {:?}",
                result.map(|plan| plan
                    .sheets
                    .iter()
                    .find(|s| s.id == "sprite/brendan/walking")
                    .map(|s| (s.width, s.height)))
            );
            assert!(report.is_empty(), "nothing was located before the refusal");
        });
    }

    /// Every sheet the overworld loads, in inventory order.
    fn enforced_ids() -> Vec<String> {
        crate::extract::scope::sprite_sheet_ids()
            .into_iter()
            .chain([TALL_GRASS_IMAGE_ID.to_owned()])
            .filter(|id| super::shapes::required(id).is_some())
            .collect()
    }

    #[test]
    fn every_sheet_the_overworld_loads_is_refused_at_another_size() {
        let ids = enforced_ids();
        assert_eq!(ids.len(), 45);
        for id in &ids {
            let (width, height) = super::shapes::required(id).expect("enforced");
            // The same tiles as a different raster: byte agreement cannot tell them apart.
            let wrong = (width * 2, height / 2);
            let (rom, entries) = fixture(&records_for_shape_tests(), &[0x3000]);
            let entries = reshaped(entries, id, wrong);
            with_context("sprite-shape-refused", &rom, entries, |ctx| {
                match locate(ctx, &mut Vec::new()) {
                    Err(GenRomProfileError::EntryShape {
                        id: refused,
                        reason,
                    }) => {
                        assert_eq!(&refused, id);
                        assert!(
                            reason.contains(&format!("{}x{}", wrong.0, wrong.1))
                                && reason.contains(&format!("{width}x{height}")),
                            "{id}: {reason}"
                        );
                    }
                    other => panic!("{id}: expected EntryShape, got {other:?}"),
                }
            });
        }
    }

    #[test]
    fn the_sheets_are_located_at_the_sizes_the_overworld_takes() {
        let (rom, entries) = fixture(&records_for_shape_tests(), &[0x3000]);
        with_context("sprite-shape-accepted", &rom, entries, |ctx| {
            let plan = locate(ctx, &mut Vec::new()).expect("located");
            let size_of = |id: &str| {
                plan.sheets
                    .iter()
                    .find(|sheet| sheet.id == id)
                    .map(|sheet| (sheet.width, sheet.height))
            };
            for (id, size) in [
                ("sprite/brendan/running", (144, 32)),
                ("sprite/may/walking", (144, 32)),
                ("sprite/nurse", (64, 32)),
                ("sprite/ninja_boy", (144, 16)),
                ("sprite/misc/truck", (48, 48)),
                ("sprite/pokemon/enemy_zigzagoon", (288, 32)),
                (TALL_GRASS_IMAGE_ID, (80, 16)),
            ] {
                assert_eq!(size_of(id), Some(size), "{id}");
            }
            // A sheet the overworld never loads is taken at whatever size it has.
            assert_eq!(size_of("sprite/brendan/acro_bike"), Some((8, 8)));
        });
    }

    #[test]
    fn a_unique_palette_the_table_omits_is_refused() {
        let (rom, entries) = fixture(&[record(0x0800_2000, 0x1100), terminator()], &[0x3000]);
        with_context("sprite-palette-omitted", &rom, entries, |ctx| {
            let mut report = Vec::new();
            let err = locate(ctx, &mut report).unwrap_err();
            match err {
                GenRomProfileError::StructMismatch { id, reason } => {
                    assert_eq!(id, TARGET);
                    assert!(reason.contains("sObjectEventSpritePalettes"), "{reason}");
                }
                other => panic!("expected StructMismatch, got {other}"),
            }
            assert!(report
                .iter()
                .all(|line| !format!("{line:?}").contains(TARGET)));
        });
    }

    #[test]
    fn a_unique_palette_the_table_references_is_emitted() {
        let records = [
            record(0x0800_2000, 0x1100),
            record(0x0800_3000, 0x1101),
            terminator(),
        ];
        let (rom, entries) = fixture(&records, &[0x3000]);
        with_context("sprite-palette-listed", &rom, entries, |ctx| {
            let plan = locate(ctx, &mut Vec::new()).expect("located");
            assert_eq!(plan.palette_table, 0x0800_4000);
            let target = plan
                .palettes
                .iter()
                .find(|p| p.id == TARGET)
                .expect("target");
            assert_eq!(target.addr, 0x0800_3000);
            assert_eq!(target.color_count, 16);
        });
    }

    #[test]
    fn a_table_ending_in_filler_without_a_terminator_is_refused() {
        // Two live records then 0xFF filler: the importer reads on past the
        // records, parses 0xFFFF_FFFF as a pointer and fails.
        let records = [record(0x0800_2000, 0x1100), record(0x0800_3000, 0x1101)];
        let (rom, entries) = fixture(&records, &[0x3000]);
        with_context("sprite-palette-unterminated", &rom, entries, |ctx| {
            let result = locate(ctx, &mut Vec::new());
            assert!(result.is_err(), "an unterminated table was located");
        });
    }

    /// `live` records tagged in one dense block, the first naming the seed
    /// bank and the rest the target bank, then a terminator.
    fn terminated_table(live: u16) -> Vec<Vec<u8>> {
        let mut records = vec![record(0x0800_2000, 0x1100)];
        for index in 1..live {
            records.push(record(0x0800_3000, 0x1100 + index));
        }
        records.push(terminator());
        records
    }

    fn assert_refused_for(name: &str, records: &[Vec<u8>], needle: &str) {
        let (rom, entries) = fixture(records, &[0x3000]);
        with_context(name, &rom, entries, |ctx| {
            match locate(ctx, &mut Vec::new()).unwrap_err() {
                GenRomProfileError::StructMismatch { id, reason } => {
                    assert_eq!(id, "sObjectEventSpritePalettes");
                    assert!(reason.contains(needle), "{reason}");
                }
                other => panic!("expected StructMismatch, got {other}"),
            }
        });
    }

    #[test]
    fn an_unterminated_table_names_the_missing_terminator() {
        let records = [record(0x0800_2000, 0x1100), record(0x0800_3000, 0x1101)];
        assert_refused_for("sprite-palette-no-nul", &records, "NULL terminator");
    }

    #[test]
    fn a_table_one_record_under_the_importer_bound_is_located() {
        // 127 live records put the terminator at index 127, the last one the
        // importer reads.
        let (rom, entries) = fixture(&terminated_table(127), &[0x3000]);
        with_context("sprite-palette-bound-ok", &rom, entries, |ctx| {
            let plan = locate(ctx, &mut Vec::new()).expect("located");
            assert_eq!(plan.palette_table, 0x0800_4000);
        });
    }

    #[test]
    fn a_table_past_the_importer_bound_is_refused() {
        // 128 live records put the terminator at index 128: the importer
        // gives up at its 128-record bound before reaching it.
        assert_refused_for(
            "sprite-palette-too-long",
            &terminated_table(128),
            "128-record bound",
        );
    }

    #[test]
    fn a_duplicated_palette_resolves_to_the_copy_the_table_names() {
        let records = [
            record(0x0800_2000, 0x1100),
            record(0x0800_5000, 0x1101),
            terminator(),
        ];
        let (rom, entries) = fixture(&records, &[0x3000, 0x5000]);
        with_context("sprite-palette-duplicate", &rom, entries, |ctx| {
            let mut report = Vec::new();
            let plan = locate(ctx, &mut report).expect("located");
            let target = plan
                .palettes
                .iter()
                .find(|p| p.id == TARGET)
                .expect("target");
            assert_eq!(target.addr, 0x0800_5000);
        });
    }

    #[test]
    fn a_palette_named_by_the_table_after_sixteen_lower_copies_is_still_found() {
        // Sixteen unreferenced copies fill the ordinary search cap below the
        // copy the table names.
        let records = [
            record(0x0800_2000, 0x1100),
            record(0x0803_0000, 0x1101),
            terminator(),
        ];
        let mut copies: Vec<usize> = (0..16).map(|copy| 0x5000 + copy * 0x40).collect();
        copies.push(0x3_0000);
        let (rom, entries) = fixture(&records, &copies);
        with_context("sprite-palette-seventeen", &rom, entries, |ctx| {
            let plan = locate(ctx, &mut Vec::new()).expect("located");
            let target = plan
                .palettes
                .iter()
                .find(|p| p.id == TARGET)
                .expect("target");
            assert_eq!(target.addr, 0x0803_0000);
        });
    }

    #[test]
    fn a_gnu_ld_map_that_omits_the_static_table_does_not_reject_it() {
        let records = [
            record(0x0800_2000, 0x1100),
            record(0x0800_3000, 0x1101),
            terminator(),
        ];
        let (rom, entries) = fixture(&records, &[0x3000]);
        with_context("sprite-palette-static-map", &rom, entries, |ctx| {
            let mut report = Vec::new();
            let plan = locate(ctx, &mut report).expect("located");
            report.retain(|line| line.id == "sObjectEventSpritePalettes");
            assert_eq!(report.len(), 1);
            crate::gen_rom_profile::tests::assert_survives_ld_map(
                "sprite-palette-static-map",
                plan.palette_table,
                &mut report,
            );
        });
    }

    #[test]
    fn a_terminator_cut_short_by_the_image_end_is_refused() {
        // Two live records end four bytes before the image end, so only the
        // terminator's `data` field fits: the importer's eight-byte read of
        // that record is Truncated, so the locator must refuse the table.
        let (mut rom, entries) = fixture(&[], &[0x3000]);
        let len = rom.len();
        let tail: Vec<u8> = [
            record(0x0800_2000, 0x1100),
            record(0x0800_3000, 0x1101),
            vec![0, 0, 0, 0],
        ]
        .concat();
        rom[len - tail.len()..].copy_from_slice(&tail);
        with_context("sprite-palette-short-terminator", &rom, entries, |ctx| {
            let result = locate(ctx, &mut Vec::new());
            assert!(
                result.is_err(),
                "located a table whose terminator the importer cannot read: {:?}",
                result.map(|plan| plan.palette_table)
            );
        });
    }

    #[test]
    fn the_importer_accepts_the_plan_the_locator_emits_at_the_bound() {
        let (rom, entries) = fixture(&terminated_table(127), &[0x3000]);
        with_context("sprite-palette-bound-import", &rom, entries, |ctx| {
            let plan = locate(ctx, &mut Vec::new()).expect("located");
            let reader = rom_import::RomReader::new(ctx.rom);
            let table = rom_import::GbaPtr::new(plan.palette_table).expect("a ROM address");
            let named = rom_import::sprite_palette_table(&reader, table)
                .expect("the importer reads the located table");
            for palette in &plan.palettes {
                let addr = rom_import::GbaPtr::new(palette.addr).expect("a ROM address");
                assert!(named.contains(&addr), "{} not named", palette.id);
            }
        });
    }

    const GRASS_RECORDS: [(u32, u16); 2] = [(0x0800_2000, 0x1100), (0x0800_3000, 0x1101)];

    /// The two live records, then the terminator the importer stops at.
    fn grass_records() -> Vec<Vec<u8>> {
        GRASS_RECORDS
            .iter()
            .map(|&(data, tag)| record(data, tag))
            .chain([terminator()])
            .collect()
    }

    #[test]
    fn the_tall_grass_sheet_and_palette_are_located_outside_the_object_event_table() {
        let (rom, entries) = fixture(&grass_records(), &[0x3000]);
        with_context("sprite-tall-grass", &rom, entries, |ctx| {
            let mut report = Vec::new();
            let plan = locate(ctx, &mut report).expect("located");

            let sheet = plan
                .sheets
                .iter()
                .find(|sheet| sheet.id == TALL_GRASS_IMAGE_ID)
                .expect("the tall-grass sheet");
            assert_eq!(sheet.addr, 0x0802_0000);
            assert_eq!(
                (sheet.width, sheet.height, sheet.pack_bit_depth),
                (80, 16, 4)
            );
            assert_eq!((sheet.metatile_width, sheet.metatile_height), (2, 2));
            assert_eq!(sheet.tile_count, 20);

            assert_eq!(plan.field_effect_palettes.len(), 1);
            let palette = &plan.field_effect_palettes[0];
            assert_eq!(palette.id, GENERAL_1_PALETTE_ID);
            assert_eq!(palette.addr, 0x0802_1000);
            assert_eq!(palette.color_count, 16);
            assert!(
                plan.palettes.iter().all(|p| p.id != GENERAL_1_PALETTE_ID),
                "the object-event palette table does not name it"
            );

            let line = report
                .iter()
                .find(|line| line.id == GENERAL_1_PALETTE_ID)
                .expect("a report line");
            assert_eq!(line.resolution, Resolution::UniqueSignature);
            assert_eq!(
                line.symbol,
                SymbolExpectation::Exact("gFieldEffectObjectPalette1".to_owned())
            );
        });
    }

    #[test]
    fn a_tall_grass_palette_stored_twice_is_ambiguous() {
        let (rom, entries) = fixture_with_grass_palette(
            &grass_records(),
            &[0x3000],
            &[GRASS_PALETTE_AT, GRASS_PALETTE_AT + 0x1000],
        );
        with_context("sprite-tall-grass-twice", &rom, entries, |ctx| {
            let err = locate(ctx, &mut Vec::new()).unwrap_err();
            assert!(
                matches!(&err, GenRomProfileError::Ambiguous { id, .. } if id == GENERAL_1_PALETTE_ID),
                "{err}"
            );
        });
    }

    #[test]
    fn a_tall_grass_palette_absent_from_the_rom_is_not_found() {
        let (rom, entries) = fixture_with_grass_palette(&grass_records(), &[0x3000], &[]);
        with_context("sprite-tall-grass-absent", &rom, entries, |ctx| {
            let err = locate(ctx, &mut Vec::new()).unwrap_err();
            assert!(
                matches!(&err, GenRomProfileError::NotFound { id } if id == GENERAL_1_PALETTE_ID),
                "{err}"
            );
        });
    }

    #[test]
    fn the_tall_grass_roots_need_their_global_map_symbols() {
        for id in [TALL_GRASS_IMAGE_ID, GENERAL_1_PALETTE_ID] {
            let (rom, entries) = fixture(&grass_records(), &[0x3000]);
            with_context("sprite-tall-grass-map", &rom, entries, |ctx| {
                let mut report = Vec::new();
                locate(ctx, &mut report).expect("located");
                cross_check_ld_map("sprite-tall-grass-map", &mut report, &[])
                    .expect("a correct map names both roots");
                let err = cross_check_ld_map("sprite-tall-grass-map", &mut report, &[id])
                    .expect_err("a root missing from the map is a mismatch");
                assert!(
                    matches!(&err, GenRomProfileError::MapMismatch { id: bad, .. } if bad == id),
                    "{id}: {err}"
                );
            });
        }
    }
}
