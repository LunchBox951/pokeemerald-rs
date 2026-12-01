//! The seam is pointed at a fixture upstream tree holding the two arrow sheets,
//! one of them malformed.

use std::path::Path;

use pack_format::{raw_entry, PackWriter};

use super::owned_fixture::OwnedDir;
use super::png::tests::indexed_png_from_raw_with_plte;
use super::scope::{DARK_DOWN_ARROW_PNG, DOWN_ARROW_PNG};
use super::{interface, publish_extraction, ExtractError};

fn arrow_png(width: u32, height: u32, bit_depth: u8) -> Vec<u8> {
    let row_bytes = (width * u32::from(bit_depth)).div_ceil(8) as usize;
    let mut raw = Vec::new();
    for _ in 0..height {
        raw.push(0);
        raw.extend(std::iter::repeat_n(0x11, row_bytes));
    }
    indexed_png_from_raw_with_plte(bit_depth, width, height, &raw, &[7; 16 * 3])
}

fn fixture(light: &[u8], dark: &[u8]) -> OwnedDir {
    let dir = OwnedDir::create("pokeemerald-rs-failed-extraction").unwrap();
    let upstream = dir.path().join("upstream");
    std::fs::create_dir_all(upstream.join("graphics/fonts")).unwrap();
    std::fs::write(upstream.join(DOWN_ARROW_PNG), light).unwrap();
    std::fs::write(upstream.join(DARK_DOWN_ARROW_PNG), dark).unwrap();
    std::fs::create_dir(dir.path().join("out")).unwrap();
    dir
}

fn write_existing_pack(path: &Path) -> Vec<u8> {
    let mut writer = PackWriter::new();
    writer.push(raw_entry("test/existing".to_owned(), vec![0xAB; 64]));
    let bytes = writer.finish().unwrap();
    std::fs::write(path, &bytes).unwrap();
    bytes
}

fn directory_entries(dir: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    names
}

#[test]
fn a_malformed_arrow_sheet_leaves_the_existing_pack_byte_identical() {
    let good = arrow_png(8, 48, 4);
    // The light sheet is valid and queued before the dark one is rejected, so
    // the writer holds a publishable entry when the family fails.
    let dir = fixture(&good, &arrow_png(16, 48, 4));
    let upstream = dir.path().join("upstream");
    let output = dir.path().join("out/pack.bin");
    let before = write_existing_pack(&output);

    let err = publish_extraction(&output, |writer| {
        interface::extract_interface_images(&upstream, writer)
    })
    .unwrap_err();

    assert!(
        matches!(
            &err,
            ExtractError::DownArrowSheetWrongShape {
                path,
                width: 16,
                height: 48,
                bit_depth: 4,
            } if path == &upstream.join(DARK_DOWN_ARROW_PNG)
        ),
        "wrong error for a 16x48 dark arrow sheet: {err:?}"
    );
    assert_eq!(
        std::fs::read(&output).unwrap(),
        before,
        "the failed extraction rewrote the existing pack"
    );
    assert_eq!(
        directory_entries(&dir.path().join("out")),
        [std::ffi::OsString::from("pack.bin")],
        "the failed extraction left a staged file beside the pack"
    );
}

#[test]
fn a_failed_extraction_creates_no_pack_where_none_existed() {
    let good = arrow_png(8, 48, 4);
    let dir = fixture(&arrow_png(8, 48, 8), &good);
    let upstream = dir.path().join("upstream");
    let output = dir.path().join("out/pack.bin");

    let err = publish_extraction(&output, |writer| {
        interface::extract_interface_images(&upstream, writer)
    })
    .unwrap_err();

    assert!(
        matches!(&err, ExtractError::DownArrowSheetWrongShape { .. }),
        "wrong error for an 8bpp light arrow sheet: {err:?}"
    );
    assert!(directory_entries(&dir.path().join("out")).is_empty());
}

#[test]
fn the_same_seam_replaces_the_pack_when_every_source_is_valid() {
    let good = arrow_png(8, 48, 4);
    let dir = fixture(&good, &good);
    let upstream = dir.path().join("upstream");
    let output = dir.path().join("out/pack.bin");
    let before = write_existing_pack(&output);

    let report = publish_extraction(&output, |writer| {
        interface::extract_interface_images(&upstream, writer)
    })
    .unwrap();

    assert_eq!(report.entry_count, 2);
    assert_eq!(report.output_path, output);
    let after = std::fs::read(&output).unwrap();
    assert_ne!(after, before, "a valid extraction must replace the pack");
    assert_eq!(after.len() as u64, report.pack_size);
}
