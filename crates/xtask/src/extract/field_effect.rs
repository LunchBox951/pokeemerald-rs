//! Extracts the field-effect sprite sheets and the palette they draw with.
//!
//! Upstream keeps these outside `graphics/object_events`: the pictures live in
//! `graphics/field_effects/pics` and bind palettes from
//! `graphics/field_effects/palettes` through `gFieldEffectObjectTemplate_*`.

use std::path::Path;

use super::scope::{GENERAL_1_PALETTE_ID, TALL_GRASS_IMAGE_ID};
use super::{build_image_entry, png, push_palette_entry, read_file, ExtractError};
use pack_format::PackWriter;

/// Cells in the sheet: `sPicTable_TallGrass` lists five 2x2-tile frames of
/// `gFieldEffectObjectPic_TallGrass` (`field_effect_objects.h:71-77`).
const SHEET_CELL_COUNT: u32 = 5;
const SHEET_CELL_PX: u32 = 16;
const SHEET_BIT_DEPTH: u8 = 4;

/// Extracts the tall-grass sheet and its palette, queuing both or neither.
///
/// The sheet must be the shape the overworld scene's loader accepts
/// (`pack_cells` in `crates/pokeemerald-rs/src/overworld/grass.rs`), which
/// `xtask` cannot import without the optional `scenes` dependency.
pub(super) fn extract_field_effects(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let root = upstream.join("graphics/field_effects");
    let sheet_path = root.join("pics/tall_grass.png");
    let image = png::decode(&read_file(&sheet_path)?)
        .map_err(|e| ExtractError::Png(sheet_path.clone(), e))?;
    validate_tall_grass_sheet(&sheet_path, &image)?;
    let sheet = build_image_entry(&sheet_path, TALL_GRASS_IMAGE_ID.to_owned(), image)?;
    push_palette_entry(
        &root.join("palettes/general_1.pal"),
        GENERAL_1_PALETTE_ID.to_owned(),
        writer,
    )?;
    writer.push(sheet);
    Ok(())
}

fn validate_tall_grass_sheet(path: &Path, image: &png::IndexedImage) -> Result<(), ExtractError> {
    if image.width != SHEET_CELL_COUNT * SHEET_CELL_PX
        || image.height != SHEET_CELL_PX
        || image.bit_depth != SHEET_BIT_DEPTH
    {
        return Err(ExtractError::TallGrassSheetWrongShape {
            path: path.to_path_buf(),
            width: image.width,
            height: image.height,
            bit_depth: image.bit_depth,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        extract_field_effects, validate_tall_grass_sheet, ExtractError, SHEET_BIT_DEPTH,
        SHEET_CELL_COUNT, SHEET_CELL_PX,
    };
    use crate::extract::png;
    use pack_format::PackWriter;

    fn scratch_checkout(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-field-effect-{name}-{}",
            std::process::id()
        ))
    }

    fn sheet_png(bit_depth: u8, width: u32, height: u32) -> Vec<u8> {
        let row_bytes = (width as usize * usize::from(bit_depth)).div_ceil(8);
        let rows = vec![0; row_bytes * height as usize];
        png::tests::tiny_indexed_png(bit_depth, width, height, &rows)
    }

    fn accepted_sheet() -> Vec<u8> {
        sheet_png(4, 80, 16)
    }

    fn write_checkout(name: &str, sheet: &[u8], palette: bool) -> std::path::PathBuf {
        let upstream = scratch_checkout(name);
        let _ = std::fs::remove_dir_all(&upstream);
        let pics = upstream.join("graphics/field_effects/pics");
        let palettes = upstream.join("graphics/field_effects/palettes");
        std::fs::create_dir_all(&pics).expect("dir");
        std::fs::create_dir_all(&palettes).expect("dir");
        std::fs::write(pics.join("tall_grass.png"), sheet).expect("sheet");
        if palette {
            std::fs::write(
                palettes.join("general_1.pal"),
                "JASC-PAL\r\n0100\r\n1\r\n0 0 0\r\n",
            )
            .expect("palette");
        }
        upstream
    }

    #[test]
    fn a_checkout_missing_the_tall_grass_sources_is_refused() {
        let upstream = write_checkout("missing", &accepted_sheet(), true);
        let pics = upstream.join("graphics/field_effects/pics");
        let palettes = upstream.join("graphics/field_effects/palettes");

        let mut writer = PackWriter::new();
        extract_field_effects(&upstream, &mut writer).expect("complete");
        assert_eq!(writer.len(), 2, "the sheet and its palette");

        std::fs::remove_file(palettes.join("general_1.pal")).expect("remove palette");
        let palette = extract_field_effects(&upstream, &mut PackWriter::new());
        std::fs::remove_file(pics.join("tall_grass.png")).expect("remove sheet");
        let sheet = extract_field_effects(&upstream, &mut PackWriter::new());
        std::fs::remove_dir_all(&upstream).expect("cleanup");

        let palette = palette.expect_err("palette");
        assert!(
            matches!(&palette, ExtractError::ReadFailed(p, _) if p.ends_with("palettes/general_1.pal")),
            "{palette:?}"
        );
        let sheet = sheet.expect_err("sheet");
        assert!(
            matches!(&sheet, ExtractError::ReadFailed(p, _) if p.ends_with("pics/tall_grass.png")),
            "{sheet:?}"
        );
    }

    #[test]
    fn a_tall_grass_sheet_that_is_not_80_by_16_is_refused() {
        let upstream = write_checkout("wrong-dimensions", &sheet_png(8, 1, 1), true);
        let mut writer = PackWriter::new();
        let result = extract_field_effects(&upstream, &mut writer);
        std::fs::remove_dir_all(&upstream).expect("cleanup");

        assert!(
            matches!(
                &result,
                Err(ExtractError::TallGrassSheetWrongShape {
                    path,
                    width: 1,
                    height: 1,
                    bit_depth: 8,
                }) if path.ends_with("pics/tall_grass.png")
            ),
            "{result:?}"
        );
        assert_eq!(writer.len(), 0, "a refused sheet queues nothing");
    }

    #[test]
    fn a_refused_extraction_queues_nothing() {
        let sheet_only = write_checkout("palette-missing", &accepted_sheet(), false);
        let mut writer = PackWriter::new();
        let result = extract_field_effects(&sheet_only, &mut writer);
        std::fs::remove_dir_all(&sheet_only).expect("cleanup");

        assert!(
            matches!(&result, Err(ExtractError::ReadFailed(p, _)) if p.ends_with("general_1.pal")),
            "{result:?}"
        );
        assert_eq!(
            writer.len(),
            0,
            "a sheet without its palette must not be queued"
        );
    }

    #[test]
    fn the_sheet_must_be_exactly_five_16_pixel_cells_at_4bpp() {
        assert_eq!(
            (
                SHEET_CELL_COUNT * SHEET_CELL_PX,
                SHEET_CELL_PX,
                SHEET_BIT_DEPTH
            ),
            (80, 16, 4),
            "`pack_cells` in crates/pokeemerald-rs/src/overworld/grass.rs requires 80x16"
        );
        let path = std::path::Path::new("graphics/field_effects/pics/tall_grass.png");
        let image = |width: u32, height: u32, bit_depth: u8| png::IndexedImage {
            width,
            height,
            bit_depth,
            pixels: Vec::new(),
            palette: Vec::new(),
        };

        validate_tall_grass_sheet(path, &image(80, 16, 4)).expect("the runtime's sheet");

        for (width, height, bit_depth) in [
            (1, 1, 8),
            (16, 16, 4),
            (79, 16, 4),
            (81, 16, 4),
            (80, 15, 4),
            (80, 32, 4),
            (16, 80, 4),
            (80, 16, 8),
            (80, 16, 2),
        ] {
            let err =
                validate_tall_grass_sheet(path, &image(width, height, bit_depth)).unwrap_err();
            assert!(
                matches!(
                    err,
                    ExtractError::TallGrassSheetWrongShape {
                        path: error_path,
                        width: error_width,
                        height: error_height,
                        bit_depth: error_bit_depth,
                    } if error_path == path
                        && error_width == width
                        && error_height == height
                        && error_bit_depth == bit_depth
                ),
                "wrong outcome for a {width}x{height}/{bit_depth}bpp sheet"
            );
        }
    }
}
