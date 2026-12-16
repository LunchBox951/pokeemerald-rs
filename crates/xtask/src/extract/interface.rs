//! Extracts the interface palettes and the text printer's down-arrow sheets.

use std::path::Path;

use super::scope::{
    DARK_DOWN_ARROW_IMAGE_ID, DARK_DOWN_ARROW_PNG, DOWN_ARROW_IMAGE_ID, DOWN_ARROW_PNG,
    MAIN_MENU_BG_PALETTE_ID,
};
use super::{build_image_entry, png, push_palette_entry, read_file, ExtractError};
use pack_format::PackWriter;

const ARROW_SHEET_WIDTH: u32 = 8;
const ARROW_SHEET_HEIGHT: u32 = 48;
const ARROW_SHEET_BIT_DEPTH: u8 = 4;

/// Extracts `graphics/fonts/down_arrow.png` as `interface/image/down_arrow`
/// and `graphics/fonts/down_arrow_alt.png` (the dark arrow, `src/text.c:72`)
/// as `interface/image/down_arrow_alt`.
///
/// Neither sheet carries a palette entry: `TextPrinterDrawDownArrow` blits
/// their pixel indices into the window, where index 0 is the colour key
/// (`src/text.c:808-829`, `src/blit.c:58-66`).
///
/// # Errors
///
/// [`ExtractError::DownArrowSheetWrongShape`] for a sheet that is not 8x48 at
/// 4bpp, the contract `AssetPack::text_printer_down_arrow` enforces on read.
pub(super) fn extract_interface_images(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    push_arrow_sheet(
        &upstream.join(DOWN_ARROW_PNG),
        DOWN_ARROW_IMAGE_ID.to_owned(),
        writer,
    )?;
    push_arrow_sheet(
        &upstream.join(DARK_DOWN_ARROW_PNG),
        DARK_DOWN_ARROW_IMAGE_ID.to_owned(),
        writer,
    )
}

fn push_arrow_sheet(path: &Path, id: String, writer: &mut PackWriter) -> Result<(), ExtractError> {
    let bytes = read_file(path)?;
    let image = png::decode(&bytes).map_err(|e| ExtractError::Png(path.to_path_buf(), e))?;
    if (image.width, image.height, image.bit_depth)
        != (ARROW_SHEET_WIDTH, ARROW_SHEET_HEIGHT, ARROW_SHEET_BIT_DEPTH)
    {
        return Err(ExtractError::DownArrowSheetWrongShape {
            path: path.to_path_buf(),
            width: image.width,
            height: image.height,
            bit_depth: image.bit_depth,
        });
    }
    writer.push(build_image_entry(path, id, image)?);
    Ok(())
}

pub(super) fn extract_interface_palettes(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    push_palette_entry(
        &upstream.join("graphics/interface/main_menu_bg.pal"),
        MAIN_MENU_BG_PALETTE_ID.to_owned(),
        writer,
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{extract_interface_images, ExtractError};
    use crate::extract::owned_fixture::OwnedDir;
    use crate::extract::png::tests::indexed_png_from_raw_with_plte;
    use crate::extract::scope::{
        DARK_DOWN_ARROW_IMAGE_ID, DARK_DOWN_ARROW_PNG, DOWN_ARROW_IMAGE_ID, DOWN_ARROW_PNG,
    };
    use crate::extract::{extract_to, png, repo_root, upstream_present};
    use pack_format::PackWriter;

    fn scratch_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-test-{name}-{}.pack",
            std::process::id()
        ))
    }

    fn assert_pack_contains_entry_id(bytes: &[u8], id: &str) {
        assert!(
            bytes
                .windows(id.len())
                .any(|window| window == id.as_bytes()),
            "missing pack entry id `{id}`"
        );
    }

    fn arrow_png(width: u32, height: u32, bit_depth: u8) -> Vec<u8> {
        let row_bytes = (width * u32::from(bit_depth)).div_ceil(8) as usize;
        let mut raw = Vec::new();
        for _ in 0..height {
            raw.push(0);
            raw.extend(std::iter::repeat_n(0x11, row_bytes));
        }
        indexed_png_from_raw_with_plte(bit_depth, width, height, &raw, &[7; 16 * 3])
    }

    /// A scratch upstream tree holding the two arrow sources. The directory is
    /// claimed exclusively and only that claimed tree is removed on drop.
    struct ArrowTree(OwnedDir);

    impl ArrowTree {
        fn new(name: &str, light: &[u8], dark: &[u8]) -> Self {
            Self::new_in(&std::env::temp_dir(), name, light, dark)
        }

        fn new_in(base: &Path, name: &str, light: &[u8], dark: &[u8]) -> Self {
            let dir = OwnedDir::create_in(base, &format!("pokeemerald-rs-arrow-{name}")).unwrap();
            std::fs::create_dir_all(dir.path().join("graphics/fonts")).unwrap();
            std::fs::write(dir.path().join(DOWN_ARROW_PNG), light).unwrap();
            std::fs::write(dir.path().join(DARK_DOWN_ARROW_PNG), dark).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            self.0.path()
        }
    }

    #[test]
    fn arrow_tree_leaves_a_preexisting_tree_at_its_candidate_path_alone() {
        let base = OwnedDir::create("pokeemerald-rs-arrow-base").unwrap();
        // The claimed name, and the unsuffixed name the fixture used to
        // delete: a tree at either must survive setup and cleanup.
        let occupied = [
            OwnedDir::candidate(base.path(), "pokeemerald-rs-arrow-preexisting", 0),
            base.path().join(format!(
                "pokeemerald-rs-arrow-preexisting-{}",
                std::process::id()
            )),
        ];
        for dir in &occupied {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(dir.join("sentinel"), "precious").unwrap();
        }
        let good = arrow_png(8, 48, 4);

        let tree = ArrowTree::new_in(base.path(), "preexisting", &good, &good);
        let mut writer = PackWriter::new();
        extract_interface_images(tree.path(), &mut writer).unwrap();
        assert!(
            !occupied.iter().any(|dir| dir == tree.path()),
            "the fixture reused an occupied path"
        );
        drop(tree);

        for dir in &occupied {
            assert_eq!(
                std::fs::read(dir.join("sentinel")).unwrap(),
                b"precious",
                "the fixture deleted the pre-existing tree at {}",
                dir.display()
            );
        }
    }

    #[test]
    fn extraction_accepts_8x48_four_bit_arrow_sheets() {
        let good = arrow_png(8, 48, 4);
        let tree = ArrowTree::new("valid", &good, &good);
        let mut writer = PackWriter::new();
        extract_interface_images(tree.path(), &mut writer).unwrap();
        assert_eq!(writer.len(), 2);
    }

    #[test]
    fn extraction_rejects_an_arrow_sheet_the_typed_accessor_rejects() {
        let good = arrow_png(8, 48, 4);
        for (width, height, bit_depth) in [(16, 48, 4), (8, 32, 4), (8, 48, 8)] {
            let bad = arrow_png(width, height, bit_depth);
            for (source, light, dark) in [
                (DOWN_ARROW_PNG, &bad, &good),
                (DARK_DOWN_ARROW_PNG, &good, &bad),
            ] {
                let tree = ArrowTree::new("shape", light, dark);
                let mut writer = PackWriter::new();
                let err = extract_interface_images(tree.path(), &mut writer).unwrap_err();
                assert!(
                    matches!(
                        &err,
                        ExtractError::DownArrowSheetWrongShape {
                            path,
                            width: w,
                            height: h,
                            bit_depth: d,
                        } if path.ends_with(source) && (*w, *h, *d) == (width, height, bit_depth)
                    ),
                    "{source} at {width}x{height} {bit_depth}bpp gave {err:?}"
                );
            }
        }
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn main_menu_bg_palette_gets_an_interface_palette_entry() {
        assert!(upstream_present(), "run ./init.sh first");
        let path = scratch_path("interface-palette");
        let report = extract_to(&path).expect("extraction should succeed against a real checkout");
        let bytes = std::fs::read(&report.output_path).unwrap();
        let id = "interface/palette/main_menu_bg";
        assert_pack_contains_entry_id(&bytes, id);
        let _ = std::fs::remove_file(report.output_path);
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn the_down_arrow_sheet_is_extracted_pixel_for_pixel() {
        assert!(upstream_present(), "run ./init.sh first");
        let path = scratch_path("interface-down-arrow");
        let report = extract_to(&path).expect("extraction should succeed against a real checkout");
        let source = std::fs::read(repo_root().join("pokeemerald").join(DOWN_ARROW_PNG)).unwrap();
        let decoded = png::decode(&source).unwrap();

        let pack = assets::AssetPack::load(&report.output_path).unwrap();
        let sheet = pack.image(DOWN_ARROW_IMAGE_ID).unwrap();
        assert_eq!((sheet.width, sheet.height, sheet.bit_depth), (8, 48, 4));
        assert_eq!(sheet.pixels, decoded.pixels);
        pack.text_printer_down_arrow()
            .expect("the typed handle accepts the extracted sheet");
        let _ = std::fs::remove_file(report.output_path);
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn the_dark_down_arrow_sheet_is_extracted_pixel_for_pixel() {
        assert!(upstream_present(), "run ./init.sh first");
        let path = scratch_path("interface-dark-down-arrow");
        let report = extract_to(&path).expect("extraction should succeed against a real checkout");
        let source =
            std::fs::read(repo_root().join("pokeemerald").join(DARK_DOWN_ARROW_PNG)).unwrap();
        let decoded = png::decode(&source).unwrap();

        let pack = assets::AssetPack::load(&report.output_path).unwrap();
        let sheet = pack.image(DARK_DOWN_ARROW_IMAGE_ID).unwrap();
        assert_eq!((sheet.width, sheet.height, sheet.bit_depth), (8, 48, 4));
        assert_eq!(sheet.pixels, decoded.pixels);
        let light = pack.image(DOWN_ARROW_IMAGE_ID).unwrap();
        assert_ne!(
            sheet.pixels, light.pixels,
            "the two sheets are distinct art"
        );
        pack.text_printer_dark_down_arrow()
            .expect("the typed handle accepts the extracted sheet");
        let _ = std::fs::remove_file(report.output_path);
    }
}
