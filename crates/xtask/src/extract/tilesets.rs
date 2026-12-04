//! Extracts tile sheets, animations, palettes, and metatile tables for the
//! pinned tilesets.

use std::path::Path;

use super::scope::TilesetSource;
use super::{
    build_image_entry, png, push_palette_entry, push_png_entry, push_raw_bytes, read_file,
    ExtractError,
};
use pack_format::PackWriter;

const TILESET_PALETTE_COUNT: u8 = 16;
/// One metatile record in `metatiles.bin`: eight 16-bit tile references.
const METATILE_RECORD_BYTES: usize = 16;
/// One record in `metatile_attributes.bin`: a 16-bit attribute word.
const METATILE_ATTRIBUTE_BYTES: usize = 2;

/// Side of one tile in pixels.
const TILE_SIDE: u32 = 8;

/// Tiles each animation region replaces in its primary tileset, as
/// `(tileset, animation, tiles)`.
///
/// The overworld loader (`AnimatedTileset::load`) refuses a packed frame whose
/// tile count differs from its region's, so a frame of another size is refused
/// here rather than published. A test pins this table to the loader's
/// region specs.
const ANIMATION_TILE_COUNTS: [(&str, &str, u32); 6] = [
    ("general", "flower", 4),
    ("general", "water", 30),
    ("general", "sand_water_edge", 10),
    ("general", "waterfall", 6),
    ("general", "land_water_edge", 10),
    ("building", "tv_turned_on", 4),
];

/// The tile count `anim` of `tileset` must have per frame.
fn animation_tile_count(tileset: &str, anim: &str) -> Option<u32> {
    ANIMATION_TILE_COUNTS
        .iter()
        .find(|&&(t, a, _)| t == tileset && a == anim)
        .map(|&(_, _, tiles)| tiles)
}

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

/// Decode one animation frame, refuse it unless it covers its region's tile
/// count, and push it.
fn push_animation_frame(
    path: &Path,
    source: TilesetSource,
    anim: &'static str,
    frame: u32,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let bytes = read_file(path)?;
    let image = png::decode(&bytes).map_err(|e| ExtractError::Png(path.to_path_buf(), e))?;
    let expected_tiles = animation_tile_count(source.name, anim).ok_or_else(|| {
        ExtractError::TilesetAssetMismatch {
            path: path.to_path_buf(),
            detail: "belongs to an animation with no configured tile count".to_owned(),
        }
    })?;
    let aligned = image.width.is_multiple_of(TILE_SIDE) && image.height.is_multiple_of(TILE_SIDE);
    let tiles = u64::from(image.width / TILE_SIDE) * u64::from(image.height / TILE_SIDE);
    if !aligned || tiles != u64::from(expected_tiles) {
        return Err(ExtractError::TilesetAnimationFrameSize {
            path: path.to_path_buf(),
            tileset: source.name,
            region: anim,
            frame,
            expected_tiles,
            width: image.width,
            height: image.height,
        });
    }
    writer.push(build_image_entry(
        path,
        format!("tileset/{}/anim/{anim}/{frame}", source.name),
        image,
    )?);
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

    push_png_entry(&base.join("tiles.png"), source.tiles_id(), writer)?;

    let anim_dir = base.join("anim");
    require_animation_sources(&anim_dir, source)?;
    for &(anim, frames) in source.animations {
        for n in 0..frames {
            push_animation_frame(
                &anim_dir.join(anim).join(format!("{n}.png")),
                source,
                anim,
                n,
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
    use super::{
        animation_tile_count, extract_tileset, ExtractError, PackWriter, ANIMATION_TILE_COUNTS,
        TILESET_PALETTE_COUNT,
    };
    use crate::extract::scope::{TilesetSource, TILESETS};

    /// A decodable four-bit frame one tile wide and `tiles` tiles tall: the
    /// size the overworld loader requires of `anim` in `tileset`.
    fn animation_frame_png(tileset: &str, anim: &str) -> Vec<u8> {
        let tiles = animation_tile_count(tileset, anim).expect("configured animation");
        frame_png_of_tiles(tiles)
    }

    fn frame_png_of_tiles(tiles: u32) -> Vec<u8> {
        let rows = vec![0u8; 32 * usize::try_from(tiles).expect("tiles")];
        crate::extract::png::tests::tiny_indexed_png(4, 8, 8 * tiles, &rows)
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
        let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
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
            let frame = animation_frame_png(source.name, name);
            for n in 0..frames {
                std::fs::write(dir.join(format!("{n}.png")), &frame).expect("frame");
            }
        }
        upstream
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
            let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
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
        let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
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
            let frame = animation_frame_png(general.name, name);
            for n in 0..frames {
                std::fs::write(anim.join(name).join(format!("{n}.png")), &frame).expect("frame");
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

    #[test]
    fn an_animation_frame_with_the_wrong_tile_count_is_refused() {
        let general = TILESETS[0];
        let upstream = synthetic_tileset_checkout("anim-wrong-size", general);
        let flower0 = upstream
            .join("data/tilesets")
            .join(general.category)
            .join(general.name)
            .join("anim/flower/0.png");
        // A valid indexed 4bpp 8x8 frame: one tile, where the runtime needs four.
        let one_tile = crate::extract::png::tests::tiny_indexed_png(4, 8, 8, &[0u8; 32]);
        std::fs::write(&flower0, one_tile).expect("frame");
        let mut writer = PackWriter::new();
        let result = extract_tileset(&upstream, general, &mut writer);
        let _ = std::fs::remove_dir_all(&upstream);
        assert!(
            matches!(
                &result,
                Err(ExtractError::TilesetAnimationFrameSize {
                    path, tileset: "general", region: "flower", frame: 0,
                    expected_tiles: 4, width: 8, height: 8,
                }) if path == &flower0
            ),
            "wrong-sized animation frame was published: {result:?}"
        );
    }

    #[test]
    fn every_animation_region_refuses_a_frame_of_another_size() {
        for source in [TILESETS[0], TILESETS[1]] {
            for &(anim, frames) in source.animations {
                let expected = animation_tile_count(source.name, anim).expect("configured");
                let last = frames - 1;
                // Short, long, and a tile-count-matching frame that is not a
                // whole number of tiles wide.
                let cases = [
                    (
                        "short",
                        frame_png_of_tiles(expected - 1),
                        8,
                        8 * (expected - 1),
                    ),
                    (
                        "long",
                        frame_png_of_tiles(expected + 1),
                        8,
                        8 * (expected + 1),
                    ),
                    (
                        "ragged",
                        crate::extract::png::tests::tiny_indexed_png(
                            4,
                            12,
                            8 * expected,
                            &vec![0u8; 6 * 8 * usize::try_from(expected).expect("tiles")],
                        ),
                        12,
                        8 * expected,
                    ),
                ];
                for (tag, png, width, height) in cases {
                    let upstream = synthetic_tileset_checkout("anim-every-region", source);
                    let frame = upstream
                        .join("data/tilesets")
                        .join(source.category)
                        .join(source.name)
                        .join("anim")
                        .join(anim)
                        .join(format!("{last}.png"));
                    std::fs::write(&frame, png).expect("frame");
                    let result = extract_tileset(&upstream, source, &mut PackWriter::new());
                    let _ = std::fs::remove_dir_all(&upstream);
                    let error = result.expect_err(tag);
                    assert!(
                        matches!(
                            &error,
                            ExtractError::TilesetAnimationFrameSize {
                                path, tileset, region, frame: n,
                                expected_tiles, width: w, height: h,
                            } if path == &frame
                                && *tileset == source.name
                                && *region == anim
                                && *n == last
                                && *expected_tiles == expected
                                && (*w, *h) == (width, height)
                        ),
                        "{} {anim} {tag}: {error:?}",
                        source.name
                    );
                }
            }
        }
    }

    #[test]
    fn a_refused_animation_frame_leaves_the_existing_pack_in_place() {
        let general = TILESETS[0];
        let upstream = synthetic_tileset_checkout("anim-keeps-pack", general);
        std::fs::create_dir_all(upstream.join("graphics")).expect("graphics");
        let flower0 = upstream
            .join("data/tilesets")
            .join(general.category)
            .join(general.name)
            .join("anim/flower/0.png");
        std::fs::write(&flower0, frame_png_of_tiles(1)).expect("frame");
        let output = upstream.join("out/assets.pack");
        std::fs::create_dir_all(output.parent().expect("parent")).expect("out");
        let existing = b"a usable pack from an earlier extraction".to_vec();
        std::fs::write(&output, &existing).expect("existing pack");

        let result = crate::extract::extract_from(&upstream, &output);
        let kept = std::fs::read(&output);
        let _ = std::fs::remove_dir_all(&upstream);

        let error = result.expect_err("a wrong-sized frame is refused");
        assert!(
            matches!(
                &error,
                ExtractError::TilesetAnimationFrameSize { path, .. } if path == &flower0
            ),
            "{error:?}"
        );
        assert_eq!(kept.expect("pack still present"), existing);
    }

    #[test]
    fn the_tile_counts_cover_exactly_the_manifest_animations() {
        let mut manifest: Vec<(&str, &str)> = TILESETS
            .iter()
            .flat_map(|source| {
                source
                    .animations
                    .iter()
                    .map(|&(anim, _)| (source.name, anim))
            })
            .collect();
        let mut counted: Vec<(&str, &str)> = ANIMATION_TILE_COUNTS
            .iter()
            .map(|&(tileset, anim, _)| (tileset, anim))
            .collect();
        manifest.sort_unstable();
        counted.sort_unstable();
        assert_eq!(counted, manifest);
    }

    /// Each `(asset_name, tile_count)` of the runtime's `const_name` region
    /// table, read from its source text.
    fn runtime_region_tile_counts(runtime: &str, const_name: &str) -> Vec<(String, u32)> {
        let start = runtime
            .find(&format!("const {const_name}:"))
            .unwrap_or_else(|| panic!("runtime region table {const_name} moved"));
        let table = &runtime[start..];
        let table = &table[..table.find("];").expect("table end")];
        let mut name = None;
        let mut regions = Vec::new();
        for line in table.lines().map(str::trim) {
            if let Some(value) = line.strip_prefix("asset_name: \"") {
                name = Some(value.trim_end_matches("\",").to_owned());
            } else if let Some(value) = line.strip_prefix("tile_count: ") {
                let count = value.trim_end_matches(',').parse().expect("tile count");
                regions.push((name.take().expect("asset name precedes tile count"), count));
            }
        }
        regions
    }

    #[test]
    fn the_tile_counts_match_the_overworld_loaders_region_specs() {
        let runtime = include_str!("../../../pokeemerald-rs/src/overworld/tileset_anims.rs");
        let mut from_runtime: Vec<(String, String, u32)> = Vec::new();
        for (tileset, table) in [
            ("general", "GENERAL_REGIONS"),
            ("building", "BUILDING_REGIONS"),
        ] {
            for (anim, tiles) in runtime_region_tile_counts(runtime, table) {
                from_runtime.push((tileset.to_owned(), anim, tiles));
            }
        }
        let mut here: Vec<(String, String, u32)> = ANIMATION_TILE_COUNTS
            .iter()
            .map(|&(tileset, anim, tiles)| (tileset.to_owned(), anim.to_owned(), tiles))
            .collect();
        from_runtime.sort();
        here.sort();
        assert!(!from_runtime.is_empty());
        assert_eq!(here, from_runtime);
    }
}
