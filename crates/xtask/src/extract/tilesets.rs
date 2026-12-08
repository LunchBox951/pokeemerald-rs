//! Extracts tile sheets, animations, palettes, and metatile tables for the
//! pinned tilesets.

use std::path::Path;

use super::scope::TilesetSource;
use super::{
    build_image_entry, png, push_palette_entry, push_png_entry, push_raw_bytes, read_file,
    ExtractError,
};
use pack_format::PackWriter;

/// Side of one tile in pixels: the overworld builds a tileset's tile sheet from
/// whole tiles only.
const TILE_SIDE: u32 = 8;
const TILESET_PALETTE_COUNT: u8 = 16;
/// One metatile record in `metatiles.bin`: eight 16-bit tile references.
const METATILE_RECORD_BYTES: usize = 16;
/// One record in `metatile_attributes.bin`: a 16-bit attribute word.
const METATILE_ATTRIBUTE_BYTES: usize = 2;

/// Refuse a checkout missing any pinned animation frame PNG.
fn require_animation_sources(anim_dir: &Path, source: TilesetSource) -> Result<(), ExtractError> {
    for &(anim, frames) in source.animations {
        for n in 0..frames {
            let path = anim_dir.join(anim).join(format!("{n}.png"));
            if !path.is_file() {
                return Err(ExtractError::ReadFailed(
                    path,
                    "required tileset animation frame is missing".to_owned(),
                ));
            }
        }
    }
    Ok(())
}

/// Refuse a base tile sheet whose width or height is not a whole number of
/// 8x8 tiles.
///
/// Overworld construction rejects such a sheet with `ImageNotTileAligned`
/// when it packs the tiles, so extraction is the only place the pack can be
/// kept from publishing a sheet that no scene can build.
fn check_tile_sheet(path: &Path, image: &png::IndexedImage) -> Result<(), ExtractError> {
    let whole_tiles = |side: u32| side != 0 && side.is_multiple_of(TILE_SIDE);
    if whole_tiles(image.width) && whole_tiles(image.height) {
        return Ok(());
    }
    Err(ExtractError::TilesetAssetMismatch {
        path: path.to_path_buf(),
        detail: format!(
            "is {}x{}: expected whole {TILE_SIDE}x{TILE_SIDE} tiles",
            image.width, image.height
        ),
    })
}

/// Pack a tileset's base `tiles.png` only if it passes [`check_tile_sheet`];
/// the generic PNG path accepts any pixel count, so it cannot be used here.
fn push_tile_sheet(path: &Path, id: String, writer: &mut PackWriter) -> Result<(), ExtractError> {
    let image =
        png::decode(&read_file(path)?).map_err(|e| ExtractError::Png(path.to_path_buf(), e))?;
    check_tile_sheet(path, &image)?;
    writer.push(build_image_entry(path, id, image)?);
    Ok(())
}

/// Refuse a metatile table pair that is empty, holds a partial record, or
/// covers a different number of metatiles than its companion.
///
/// The pack carries both tables as opaque bytes and the runtime leaves a cell
/// blank when its record is missing, so extraction is the only place a
/// malformed pair can be refused rather than published.
fn check_metatile_tables(
    metatiles_path: &Path,
    metatiles: &[u8],
    attributes_path: &Path,
    attributes: &[u8],
) -> Result<(), ExtractError> {
    let mismatch = |path: &Path, detail: String| ExtractError::TilesetAssetMismatch {
        path: path.to_path_buf(),
        detail,
    };
    if metatiles.is_empty() {
        return Err(mismatch(
            metatiles_path,
            "holds no metatile records".to_owned(),
        ));
    }
    if !metatiles.len().is_multiple_of(METATILE_RECORD_BYTES) {
        return Err(mismatch(
            metatiles_path,
            format!(
                "is {} bytes: not a whole number of {METATILE_RECORD_BYTES}-byte metatile records",
                metatiles.len()
            ),
        ));
    }
    if !attributes.len().is_multiple_of(METATILE_ATTRIBUTE_BYTES) {
        return Err(mismatch(
            attributes_path,
            format!(
                "is {} bytes: not a whole number of {METATILE_ATTRIBUTE_BYTES}-byte attribute records",
                attributes.len()
            ),
        ));
    }
    let metatile_count = metatiles.len() / METATILE_RECORD_BYTES;
    let attribute_count = attributes.len() / METATILE_ATTRIBUTE_BYTES;
    if metatile_count != attribute_count {
        return Err(mismatch(
            attributes_path,
            format!("holds {attribute_count} attribute records for {metatile_count} metatiles"),
        ));
    }
    Ok(())
}

pub(super) fn extract_tileset(
    upstream: &Path,
    source: TilesetSource,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let base = upstream
        .join("data/tilesets")
        .join(source.category)
        .join(source.name);

    push_tile_sheet(&base.join("tiles.png"), source.tiles_id(), writer)?;

    let anim_dir = base.join("anim");
    require_animation_sources(&anim_dir, source)?;
    for &(anim, frames) in source.animations {
        for n in 0..frames {
            push_png_entry(
                &anim_dir.join(anim).join(format!("{n}.png")),
                format!("tileset/{}/anim/{anim}/{n}", source.name),
                writer,
            )?;
        }
    }

    for slot in 0..TILESET_PALETTE_COUNT {
        let pal_path = base.join("palettes").join(format!("{slot:02}.pal"));
        push_palette_entry(
            &pal_path,
            format!("tileset/{}/palette/{slot:02}", source.name),
            writer,
        )?;
    }

    let metatiles_path = base.join("metatiles.bin");
    let attributes_path = base.join("metatile_attributes.bin");
    let metatiles = read_file(&metatiles_path)?;
    let attributes = read_file(&attributes_path)?;
    check_metatile_tables(&metatiles_path, &metatiles, &attributes_path, &attributes)?;
    push_raw_bytes(
        format!("tileset/{}/metatiles", source.name),
        metatiles,
        writer,
    );
    push_raw_bytes(
        format!("tileset/{}/metatile-attributes", source.name),
        attributes,
        writer,
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{extract_tileset, ExtractError, PackWriter, TILESET_PALETTE_COUNT};
    use crate::extract::scope::{TilesetSource, TILESETS};

    /// One decodable 4-bit tile: the smallest sheet the overworld accepts.
    fn tile_aligned_png() -> Vec<u8> {
        sheet_png(8, 8)
    }

    /// A decodable 4-bit sheet of `width` x `height` pixels, all index 0.
    fn sheet_png(width: u32, height: u32) -> Vec<u8> {
        let row = vec![0u8; (width as usize).div_ceil(2)];
        let rows: Vec<u8> = (0..height).flat_map(|_| row.iter().copied()).collect();
        crate::extract::png::tests::tiny_indexed_png(4, width, height, &rows)
    }

    /// A synthetic checkout holding every source `extract_tileset` reads for
    /// `source`, each decodable.
    fn synthetic_tileset_checkout(tag: &str, source: TilesetSource) -> std::path::PathBuf {
        let upstream = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&upstream);
        let base = upstream
            .join("data/tilesets")
            .join(source.category)
            .join(source.name);
        let png = tile_aligned_png();
        std::fs::create_dir_all(base.join("palettes")).expect("dir");
        std::fs::write(base.join("tiles.png"), &png).expect("tiles");
        for slot in 0..TILESET_PALETTE_COUNT {
            let pal = base.join("palettes").join(format!("{slot:02}.pal"));
            std::fs::write(pal, "JASC-PAL\r\n0100\r\n1\r\n0 0 0\r\n").expect("pal");
        }
        std::fs::write(base.join("metatiles.bin"), [0u8; 16]).expect("metatiles");
        std::fs::write(base.join("metatile_attributes.bin"), [0u8; 2]).expect("attrs");
        for &(name, frames) in source.animations {
            let dir = base.join("anim").join(name);
            std::fs::create_dir_all(&dir).expect("dir");
            for n in 0..frames {
                std::fs::write(dir.join(format!("{n}.png")), &png).expect("frame");
            }
        }
        upstream
    }

    #[test]
    fn a_non_tile_aligned_base_sheet_is_refused() {
        let source = TILESETS[0];
        for (width, height) in [(1, 1), (1, 8), (8, 1), (12, 8), (8, 12), (16, 15), (9, 16)] {
            let upstream = synthetic_tileset_checkout("non-tile-aligned", source);
            let base = upstream
                .join("data/tilesets")
                .join(source.category)
                .join(source.name);
            let tiles = base.join("tiles.png");
            std::fs::write(&tiles, sheet_png(width, height)).expect("tiles");
            let mut writer = PackWriter::new();
            let result = extract_tileset(&upstream, source, &mut writer);
            let _ = std::fs::remove_dir_all(&upstream);
            let error = result.expect_err("a non-aligned sheet is refused");
            assert!(
                matches!(
                    &error,
                    ExtractError::TilesetAssetMismatch { path, detail }
                        if path == &tiles && detail.contains(&format!("{width}x{height}"))
                ),
                "{width}x{height}: {error:?}"
            );
            // Nothing from the refused sheet reaches the pack being built.
            assert_eq!(writer.len(), 0, "{width}x{height}");
        }
    }

    #[test]
    fn a_whole_tile_base_sheet_of_any_size_is_accepted() {
        let source = TILESETS[0];
        for (width, height) in [(8, 8), (128, 8), (8, 24), (128, 512)] {
            let upstream = synthetic_tileset_checkout("tile-aligned", source);
            let base = upstream
                .join("data/tilesets")
                .join(source.category)
                .join(source.name);
            std::fs::write(base.join("tiles.png"), sheet_png(width, height)).expect("tiles");
            let result = extract_tileset(&upstream, source, &mut PackWriter::new());
            let _ = std::fs::remove_dir_all(&upstream);
            result.unwrap_or_else(|error| panic!("{width}x{height}: {error:?}"));
        }
    }

    #[test]
    fn a_non_tile_aligned_base_sheet_leaves_the_existing_pack_in_place() {
        let general = TILESETS[0];
        let upstream = synthetic_tileset_checkout("misaligned-keeps-pack", general);
        std::fs::create_dir_all(upstream.join("graphics")).expect("graphics");
        let base = upstream
            .join("data/tilesets")
            .join(general.category)
            .join(general.name);
        let tiles = base.join("tiles.png");
        std::fs::write(&tiles, sheet_png(12, 8)).expect("tiles");
        let output = upstream.join("out/assets.pack");
        std::fs::create_dir_all(output.parent().expect("parent")).expect("out");
        let existing = b"a usable pack from an earlier extraction".to_vec();
        std::fs::write(&output, &existing).expect("existing pack");

        let result = crate::extract::extract_from(&upstream, &output);
        let kept = std::fs::read(&output);
        let _ = std::fs::remove_dir_all(&upstream);

        let error = result.expect_err("a non-aligned sheet is refused");
        assert!(
            matches!(
                &error,
                ExtractError::TilesetAssetMismatch { path, .. } if path == &tiles
            ),
            "{error:?}"
        );
        assert_eq!(kept.expect("pack still present"), existing);
    }

    #[test]
    fn untracked_animation_pngs_are_not_packed_and_ids_match_the_manifest() {
        for source in [TILESETS[0], TILESETS[1]] {
            assert!(!source.animations.is_empty(), "{}", source.name);
            let upstream = synthetic_tileset_checkout("untracked-anim", source);
            let anim = upstream
                .join("data/tilesets")
                .join(source.category)
                .join(source.name)
                .join("anim");
            let first = source.animations[0].0;
            // Neither decodable nor in the manifest: a manifest-driven
            // extractor never opens them, so a directory walk would fail.
            std::fs::write(anim.join("zz_untracked.png"), b"not a png").expect("stray");
            std::fs::write(anim.join(first).join("99.png"), b"not a png").expect("stray");
            std::fs::write(anim.join(first).join("zz.PNG"), b"not a png").expect("stray");
            std::fs::create_dir_all(anim.join("zz_dir")).expect("dir");
            std::fs::write(anim.join("zz_dir/0.png"), b"not a png").expect("stray");
            // Decodable but not in the manifest: a walk that skipped decode
            // failures would still pack them as surplus animation ids.
            let png = tile_aligned_png();
            std::fs::write(anim.join("zz_valid.png"), &png).expect("stray");
            std::fs::write(anim.join(first).join("98.png"), &png).expect("stray");

            let mut writer = PackWriter::new();
            let result = extract_tileset(&upstream, source, &mut writer);
            let _ = std::fs::remove_dir_all(&upstream);
            result.expect("complete");
            let bytes = writer.finish().expect("finish");
            let ids: Vec<String> = pack_format::parse_directory(&bytes)
                .expect("pack parses")
                .into_iter()
                .map(|entry| entry.id)
                .collect();

            let name = source.name;
            let mut expected = vec![
                source.tiles_id(),
                format!("tileset/{name}/metatiles"),
                format!("tileset/{name}/metatile-attributes"),
            ];
            expected.extend(source.animation_ids());
            expected.extend(
                (0..TILESET_PALETTE_COUNT).map(|n| format!("tileset/{name}/palette/{n:02}")),
            );
            expected.sort();
            assert_eq!(ids, expected, "{name}");
        }
    }

    #[test]
    fn truncated_or_mismatched_metatile_tables_are_refused() {
        let general = TILESETS[0];
        let cases: [(&str, &[u8], &[u8]); 6] = [
            ("empty", &[], &[]),
            ("partial-record", &[0u8; 15], &[0u8; 2]),
            ("oversized-partial-record", &[0u8; 17], &[0u8; 2]),
            ("partial-attribute", &[0u8; 16], &[0u8; 1]),
            ("coverage-mismatch", &[0u8; 32], &[0u8; 2]),
            ("attributes-cover-more", &[0u8; 16], &[0u8; 4]),
        ];
        for (tag, metatiles, attrs) in cases {
            let upstream = synthetic_tileset_checkout(&format!("metatile-{tag}"), general);
            let base = upstream
                .join("data/tilesets")
                .join(general.category)
                .join(general.name);
            std::fs::write(base.join("metatiles.bin"), metatiles).expect("metatiles");
            std::fs::write(base.join("metatile_attributes.bin"), attrs).expect("attrs");
            let mut writer = PackWriter::new();
            let result = extract_tileset(&upstream, general, &mut writer);
            let _ = std::fs::remove_dir_all(&upstream);
            let error = result.expect_err(tag);
            assert!(
                matches!(
                    &error,
                    ExtractError::TilesetAssetMismatch { path, .. }
                        if path.starts_with(&base)
                ),
                "{tag}: {error:?}"
            );
            // Nothing from a refused table reaches the pack being built.
            let bytes = writer.finish().expect("finish");
            let ids: Vec<String> = pack_format::parse_directory(&bytes)
                .expect("pack parses")
                .into_iter()
                .map(|entry| entry.id)
                .collect();
            let name = general.name;
            assert!(
                !ids.contains(&format!("tileset/{name}/metatiles"))
                    && !ids.contains(&format!("tileset/{name}/metatile-attributes")),
                "{tag}: {ids:?}"
            );
        }
    }

    #[test]
    fn a_refused_metatile_table_leaves_the_existing_pack_in_place() {
        let general = TILESETS[0];
        let upstream = synthetic_tileset_checkout("metatile-keeps-pack", general);
        // Passes the checkout guard; the first tileset is refused before any
        // other domain reads a source.
        std::fs::create_dir_all(upstream.join("graphics")).expect("graphics");
        let base = upstream
            .join("data/tilesets")
            .join(general.category)
            .join(general.name);
        std::fs::write(base.join("metatiles.bin"), [0u8; 32]).expect("metatiles");
        std::fs::write(base.join("metatile_attributes.bin"), [0u8; 2]).expect("attrs");
        let output = upstream.join("out/assets.pack");
        std::fs::create_dir_all(output.parent().expect("parent")).expect("out");
        let existing = b"a usable pack from an earlier extraction".to_vec();
        std::fs::write(&output, &existing).expect("existing pack");

        let result = crate::extract::extract_from(&upstream, &output);
        let kept = std::fs::read(&output);
        let _ = std::fs::remove_dir_all(&upstream);

        let error = result.expect_err("a mismatched pair is refused");
        assert!(
            matches!(
                &error,
                ExtractError::TilesetAssetMismatch { path, .. } if path.starts_with(&base)
            ),
            "{error:?}"
        );
        assert_eq!(kept.expect("pack still present"), existing);
    }

    #[test]
    fn matching_whole_record_metatile_tables_are_accepted() {
        let general = TILESETS[0];
        for count in [1usize, 2, 512] {
            let upstream = synthetic_tileset_checkout("metatile-whole", general);
            let base = upstream
                .join("data/tilesets")
                .join(general.category)
                .join(general.name);
            std::fs::write(base.join("metatiles.bin"), vec![0u8; count * 16]).expect("metatiles");
            std::fs::write(base.join("metatile_attributes.bin"), vec![0u8; count * 2])
                .expect("attrs");
            let result = extract_tileset(&upstream, general, &mut PackWriter::new());
            let _ = std::fs::remove_dir_all(&upstream);
            result.unwrap_or_else(|error| panic!("{count} metatiles: {error:?}"));
        }
    }

    #[test]
    fn a_checkout_missing_a_required_animation_frame_is_refused() {
        let general = TILESETS[0];
        let upstream = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-missing-anim-frame-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&upstream);
        let base = upstream
            .join("data/tilesets")
            .join(general.category)
            .join(general.name);
        let anim = base.join("anim");
        // Every source `extract_tileset` reads, each decodable, so only the
        // required-frame check can refuse the checkout.
        let png = tile_aligned_png();
        std::fs::create_dir_all(base.join("palettes")).expect("dir");
        std::fs::write(base.join("tiles.png"), &png).expect("tiles");
        for slot in 0..TILESET_PALETTE_COUNT {
            let pal = base.join("palettes").join(format!("{slot:02}.pal"));
            std::fs::write(pal, "JASC-PAL\r\n0100\r\n1\r\n0 0 0\r\n").expect("pal");
        }
        std::fs::write(base.join("metatiles.bin"), [0u8; 16]).expect("metatiles");
        std::fs::write(base.join("metatile_attributes.bin"), [0u8; 2]).expect("attrs");
        for &(name, frames) in general.animations {
            std::fs::create_dir_all(anim.join(name)).expect("dir");
            for n in 0..frames {
                std::fs::write(anim.join(name).join(format!("{n}.png")), &png).expect("frame");
            }
        }
        extract_tileset(&upstream, general, &mut PackWriter::new()).expect("complete");

        std::fs::remove_file(anim.join("water/7.png")).expect("remove");
        let one = extract_tileset(&upstream, general, &mut PackWriter::new());

        std::fs::remove_dir_all(anim.join("water")).expect("remove animation");
        let whole = extract_tileset(&upstream, general, &mut PackWriter::new());

        std::fs::remove_dir_all(&anim).expect("remove all");
        let domain = extract_tileset(&upstream, general, &mut PackWriter::new());
        std::fs::remove_dir_all(&upstream).expect("cleanup");

        let one = one.expect_err("one frame");
        assert!(
            matches!(&one, ExtractError::ReadFailed(p, _) if p == &anim.join("water/7.png")),
            "{one:?}"
        );
        let whole = whole.expect_err("one animation");
        assert!(
            matches!(&whole, ExtractError::ReadFailed(p, _) if p == &anim.join("water/0.png")),
            "{whole:?}"
        );
        let domain = domain.expect_err("domain");
        assert!(
            matches!(&domain, ExtractError::ReadFailed(p, _) if p == &anim.join("flower/0.png")),
            "{domain:?}"
        );
    }
}
