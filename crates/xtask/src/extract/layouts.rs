//! Extracts the bundled map layouts: each grid and border named by `LAYOUTS`.

use std::collections::BTreeMap;
use std::path::Path;

use super::layouts_json::LayoutJsonEntry;
use super::scope::{LayoutSource, LAYOUTS, TILESETS};
use super::{layouts_json, read_file, read_text, ExtractError};
use pack_format::PackWriter;

/// Metatile ids below this index a layout's primary tileset; the rest index
/// its secondary tileset from zero. `NUM_METATILES_IN_PRIMARY`
/// (`pokeemerald/include/fieldmap.h:6`), the split `GetMetatileAttributesById`
/// (`pokeemerald/src/fieldmap.c:375-389`) and the overworld's `metatile_layers`
/// both apply.
const NUM_METATILES_IN_PRIMARY: u16 = 512;
/// The metatile id bits of a grid or border cell (`MAPGRID_METATILE_ID_MASK`,
/// `pokeemerald/include/global.fieldmap.h:7`); the rest hold collision and
/// elevation.
const METATILE_ID_MASK: u16 = 0x03FF;
/// Prefix of a tileset label in `layouts.json`.
const TILESET_LABEL_PREFIX: &str = "gTileset_";

/// An extracted tileset and the whole records its `metatiles.bin` holds.
type TableRecords = (&'static str, usize);

/// Whole metatile records each extracted tileset's `metatiles.bin` holds, by
/// tileset name.
pub(super) type MetatileRecords = BTreeMap<&'static str, usize>;

const BORDER_SIDE_CELLS: usize = 2;
/// Bytes in one border block, which `crates/assets` fixes independently; this
/// pipeline never depends on that crate.
const BORDER_BLOCK_BYTES: usize =
    BORDER_SIDE_CELLS * BORDER_SIDE_CELLS * std::mem::size_of::<u16>();

/// Refuse a bundled layout that uses a metatile the extracted tables do not
/// hold, naming the layout and the short tileset.
///
/// Checked against `records` so a table pair that agrees with itself but lost
/// whole records is still refused: the overworld leaves the cell of a missing
/// record blank, and extraction is the only place that can say so. Covers the
/// declared grid and the border of every layout in `LAYOUTS`.
///
/// # Errors
///
/// Returns [`ExtractError::LayoutMetatileBeyondTable`] for the first cell past
/// a table, [`ExtractError::LayoutTilesetNotExtracted`] for a layout whose
/// tileset the manifest does not carry, and the manifest and source read
/// failures [`extract_layouts`] reports.
pub(super) fn check_metatile_coverage(
    upstream: &Path,
    records: &MetatileRecords,
) -> Result<(), ExtractError> {
    let (json_path, entries) = read_manifest(upstream)?;
    for layout in LAYOUTS {
        let entry = find_entry(&json_path, &entries, layout)?;
        let primary = table_of(layout, &entry.primary_tileset, records)?;
        let secondary = table_of(layout, &entry.secondary_tileset, records)?;

        let grid = read_file(&upstream.join(&entry.blockdata_filepath))?;
        let border = read_file(&upstream.join(&entry.border_filepath))?;
        let width = usize::try_from(entry.width).unwrap_or(usize::MAX);
        let height = usize::try_from(entry.height).unwrap_or(usize::MAX);
        // Surplus bytes past the declared grid are never drawn, so are not read.
        let cells = width.saturating_mul(height);
        let ids = grid
            .chunks_exact(std::mem::size_of::<u16>())
            .take(cells)
            .chain(border.chunks_exact(std::mem::size_of::<u16>()))
            .map(|cell| u16::from_le_bytes([cell[0], cell[1]]) & METATILE_ID_MASK);
        check_metatile_ids(layout.upstream_id, primary, secondary, ids)?;
    }
    Ok(())
}

/// The extracted table behind a `gTileset_*` label of `layout`.
fn table_of(
    layout: LayoutSource,
    label: &str,
    records: &MetatileRecords,
) -> Result<TableRecords, ExtractError> {
    let not_extracted = || ExtractError::LayoutTilesetNotExtracted {
        layout_id: layout.upstream_id.to_owned(),
        tileset: label.to_owned(),
    };
    let wanted = snake(
        label
            .strip_prefix(TILESET_LABEL_PREFIX)
            .ok_or_else(not_extracted)?,
    );
    let tileset = TILESETS
        .iter()
        .find(|tileset| tileset.name == wanted)
        .ok_or_else(not_extracted)?;
    let count = records
        .get(tileset.name)
        .copied()
        .ok_or_else(not_extracted)?;
    Ok((tileset.name, count))
}

/// `CamelCase` as the `snake_case` directory upstream names it.
fn snake(camel: &str) -> String {
    let mut out = String::new();
    for (index, ch) in camel.chars().enumerate() {
        if ch.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

/// Refuse the first metatile id of `layout_id` its tables do not hold: an id
/// below [`NUM_METATILES_IN_PRIMARY`] is a record of `primary`, any other is
/// the record `id - NUM_METATILES_IN_PRIMARY` of `secondary`.
fn check_metatile_ids(
    layout_id: &'static str,
    primary: TableRecords,
    secondary: TableRecords,
    ids: impl IntoIterator<Item = u16>,
) -> Result<(), ExtractError> {
    for metatile_id in ids {
        let ((tileset, records), record) = if metatile_id < NUM_METATILES_IN_PRIMARY {
            (primary, metatile_id)
        } else {
            (secondary, metatile_id - NUM_METATILES_IN_PRIMARY)
        };
        if usize::from(record) >= records {
            return Err(ExtractError::LayoutMetatileBeyondTable {
                layout_id,
                tileset,
                metatile_id,
                records,
            });
        }
    }
    Ok(())
}

fn read_manifest(
    upstream: &Path,
) -> Result<(std::path::PathBuf, Vec<LayoutJsonEntry>), ExtractError> {
    let json_path = upstream.join("data/layouts/layouts.json");
    let text = read_text(&json_path)?;
    let entries =
        layouts_json::parse(&text).map_err(|e| ExtractError::LayoutsJson(json_path.clone(), e))?;
    Ok((json_path, entries))
}

fn find_entry<'a>(
    json_path: &Path,
    entries: &'a [LayoutJsonEntry],
    layout: LayoutSource,
) -> Result<&'a LayoutJsonEntry, ExtractError> {
    entries
        .iter()
        .find(|entry| entry.id == layout.upstream_id)
        .ok_or(ExtractError::UnknownLayoutInJson(
            json_path.to_path_buf(),
            layout.upstream_id,
        ))
}

pub(super) fn extract_layouts(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let (json_path, entries) = read_manifest(upstream)?;

    for layout in LAYOUTS {
        let entry = find_entry(&json_path, &entries, layout)?;

        let map_bytes = read_file(&upstream.join(&entry.blockdata_filepath))?;
        let width = usize::try_from(entry.width).unwrap_or(usize::MAX);
        let height = usize::try_from(entry.height).unwrap_or(usize::MAX);
        let expected_min = width
            .saturating_mul(height)
            .saturating_mul(std::mem::size_of::<u16>());
        if map_bytes.len() < expected_min {
            return Err(ExtractError::LayoutGridTooShort {
                layout_id: layout.upstream_id,
                expected: expected_min,
                actual: map_bytes.len(),
            });
        }
        writer.push(pack_format::raw_entry(
            format!("layout/{}/map", layout.pack_name),
            map_bytes,
        ));

        let border_bytes = read_file(&upstream.join(&entry.border_filepath))?;
        if border_bytes.len() != BORDER_BLOCK_BYTES {
            return Err(ExtractError::LayoutBorderWrongSize {
                layout_id: layout.upstream_id,
                actual: border_bytes.len(),
            });
        }
        writer.push(pack_format::raw_entry(
            format!("layout/{}/border", layout.pack_name),
            border_bytes,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_metatile_coverage, check_metatile_ids, MetatileRecords, LAYOUTS};
    use crate::extract::scope::{TilesetSource, TILESETS};
    use crate::extract::{extract_from, extract_to, upstream_present, ExtractError};
    use std::fmt::Write as _;
    use std::path::{Path, PathBuf};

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

    #[test]
    fn layouts_list_has_no_duplicate_ids_or_names() {
        let ids: Vec<_> = LAYOUTS.iter().map(|layout| layout.upstream_id).collect();
        let names: Vec<_> = LAYOUTS.iter().map(|layout| layout.pack_name).collect();
        let unique_ids: std::collections::HashSet<_> = ids.iter().collect();
        let unique_names: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(ids.len(), unique_ids.len(), "duplicate LAYOUT_* id");
        assert_eq!(names.len(), unique_names.len(), "duplicate pack name");
        for layout in LAYOUTS {
            assert_eq!(
                layout.upstream_id.to_lowercase(),
                format!("layout_{}", layout.pack_name),
                "a pack name is its `LAYOUT_*` id without the prefix, lowercased"
            );
        }
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn layout_grids_are_extracted() {
        assert!(upstream_present(), "run ./init.sh first");
        let path = scratch_path("layouts");
        let report = extract_to(&path).expect("extraction should succeed against a real checkout");
        let bytes = std::fs::read(&report.output_path).unwrap();
        for layout in LAYOUTS {
            for suffix in ["map", "border"] {
                let id = format!("layout/{}/{suffix}", layout.pack_name);
                assert_pack_contains_entry_id(&bytes, &id);
            }
        }
        let _ = std::fs::remove_file(report.output_path);
    }

    /// Every extracted tileset holding `count` records.
    fn records_of(count: usize) -> MetatileRecords {
        TILESETS.iter().map(|t| (t.name, count)).collect()
    }

    fn layout_beyond(error: ExtractError) -> (String, String, u16, usize) {
        match error {
            ExtractError::LayoutMetatileBeyondTable {
                layout_id,
                tileset,
                metatile_id,
                records,
            } => (
                layout_id.to_owned(),
                tileset.to_owned(),
                metatile_id,
                records,
            ),
            other => panic!("wrong error: {other:?}"),
        }
    }

    #[test]
    fn metatile_ids_split_between_the_primary_and_secondary_table_at_512() {
        let ids = |ids: &[u16]| ids.to_vec();
        // Primary ids 0..=511 are primary records; 512.. are secondary 0...
        check_metatile_ids("L", ("p", 512), ("s", 1), ids(&[0, 511, 512])).expect("covered");
        check_metatile_ids("L", ("p", 512), ("s", 144), ids(&[655])).expect("last secondary");

        // One record short of the primary id 511.
        let error = check_metatile_ids("L", ("p", 511), ("s", 512), ids(&[510, 511, 700]))
            .expect_err("primary 511 is missing");
        assert_eq!(layout_beyond(error), ("L".into(), "p".into(), 511, 511));

        // The secondary table is indexed from zero, not by the raw id.
        let error = check_metatile_ids("L", ("p", 512), ("s", 1), ids(&[512, 513]))
            .expect_err("secondary 1 is missing");
        assert_eq!(layout_beyond(error), ("L".into(), "s".into(), 513, 1));

        // A short primary table does not excuse a secondary id, and a long
        // secondary table does not cover a primary id.
        check_metatile_ids("L", ("p", 1), ("s", 512), ids(&[512, 1023])).expect("secondary only");
        let error = check_metatile_ids("L", ("p", 1), ("s", 512), ids(&[1]))
            .expect_err("primary 1 is missing");
        assert_eq!(layout_beyond(error), ("L".into(), "p".into(), 1, 1));
    }

    /// Writes `layouts.json` and a 1x1 grid and a border for every layout in
    /// `LAYOUTS`, each using the General and Petalburg tilesets.
    fn write_layouts(upstream: &Path, cell: u16, border: [u16; 4], surplus: &[u8]) {
        let dir = upstream.join("data/layouts");
        std::fs::create_dir_all(&dir).expect("layouts dir");
        let mut json =
            String::from("{\n  \"layouts_table_label\": \"gMapLayouts\",\n  \"layouts\": [\n");
        for (n, layout) in LAYOUTS.iter().enumerate() {
            let sep = if n + 1 == LAYOUTS.len() { "" } else { "," };
            let _ = write!(
                json,
                "    {{\n      \"id\": \"{}\",\n      \"width\": 1,\n      \"height\": 1,\n      \"primary_tileset\": \"gTileset_General\",\n      \"secondary_tileset\": \"gTileset_Petalburg\",\n      \"border_filepath\": \"data/layouts/{name}/border.bin\",\n      \"blockdata_filepath\": \"data/layouts/{name}/map.bin\"\n    }}{sep}\n",
                layout.upstream_id,
                name = layout.pack_name,
            );
            let folder = dir.join(layout.pack_name);
            std::fs::create_dir_all(&folder).expect("layout dir");
            // Only the first layout is under test; the rest use record 0.
            let first = n == 0;
            let mut grid = (if first { cell } else { 0 }).to_le_bytes().to_vec();
            grid.extend_from_slice(surplus);
            std::fs::write(folder.join("map.bin"), grid).expect("grid");
            let border: Vec<u8> = border
                .iter()
                .flat_map(|c| (if first { *c } else { 0 }).to_le_bytes())
                .collect();
            std::fs::write(folder.join("border.bin"), border).expect("border");
        }
        json.push_str("  ]\n}\n");
        std::fs::write(dir.join("layouts.json"), json).expect("json");
    }

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-layout-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn the_declared_grid_and_the_border_are_checked_against_the_tables() {
        /// A case's name, grid cell, border cells, grid surplus and the refused id.
        type Case = (&'static str, u16, [u16; 4], &'static [u8], Option<u16>);
        let cases: [Case; 6] = [
            ("covered", 511, [0; 4], &[], None),
            // Id 512 is the secondary table's only record.
            ("secondary-first", 512, [0, 0, 0, 512], &[], None),
            // Collision and elevation bits do not make an id larger.
            ("masked", 0xFC00 | 511, [0; 4], &[], None),
            // Padding past the declared 1x1 grid is never drawn.
            ("surplus", 0, [0; 4], &[0xFF, 0x03], None),
            ("grid", 700, [900, 0, 0, 0], &[], Some(700)),
            ("border", 0, [0, 0, 0, 513], &[], Some(513)),
        ];
        for (tag, cell, border, surplus, refused) in cases {
            let upstream = scratch_dir(tag);
            write_layouts(&upstream, cell, border, surplus);
            // 512 primary records; one secondary record covers id 512 only.
            let mut records = records_of(1);
            records.insert("general", 512);
            let result = check_metatile_coverage(&upstream, &records);
            let _ = std::fs::remove_dir_all(&upstream);
            match (result, refused) {
                (Ok(()), None) => {}
                (Err(error), Some(id)) => {
                    let (layout, tileset, metatile_id, count) = layout_beyond(error);
                    assert_eq!(layout, LAYOUTS[0].upstream_id, "{tag}");
                    assert_eq!(tileset, "petalburg", "{tag}");
                    assert_eq!((metatile_id, count), (id, 1), "{tag}");
                }
                (result, _) => panic!("{tag}: {result:?}"),
            }
        }
    }

    #[test]
    fn a_layout_naming_a_tileset_the_manifest_does_not_carry_is_refused() {
        let upstream = scratch_dir("unknown-tileset");
        write_layouts(&upstream, 0, [0; 4], &[]);
        let json = upstream.join("data/layouts/layouts.json");
        let text = std::fs::read_to_string(&json).expect("json");
        std::fs::write(
            &json,
            text.replacen("gTileset_Petalburg", "gTileset_Slateport", 1),
        )
        .expect("json");
        let result = check_metatile_coverage(&upstream, &records_of(512));
        let _ = std::fs::remove_dir_all(&upstream);
        match result {
            Err(ExtractError::LayoutTilesetNotExtracted { layout_id, tileset }) => {
                assert_eq!(layout_id, LAYOUTS[0].upstream_id);
                assert_eq!(tileset, "gTileset_Slateport");
            }
            other => panic!("{other:?}"),
        }
    }

    /// The smallest decodable frame for `anim`, sized in whole 8x8 tiles to
    /// the region it replaces so the fixture also stays valid once frames are
    /// size-checked.
    fn animation_frame(anim: &str) -> Vec<u8> {
        let tiles: u32 = match anim {
            "flower" | "tv_turned_on" => 4,
            "water" => 30,
            "waterfall" => 6,
            _ => 10,
        };
        let pixels = vec![0u8; usize::try_from(8 * 8 * tiles).expect("size")];
        crate::extract::png::tests::tiny_indexed_png(8, 8, 8 * tiles, &pixels)
    }

    /// A checkout holding every tileset source and `layouts.json`, with the
    /// tilesets' tables `records` long and one layout cell using `cell`.
    fn synthetic_checkout(tag: &str, records: usize, cell: u16) -> PathBuf {
        let upstream = scratch_dir(tag);
        std::fs::create_dir_all(upstream.join("graphics")).expect("graphics");
        let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
        for source in TILESETS {
            let TilesetSource {
                category,
                name,
                animations,
            } = source;
            let base = upstream.join("data/tilesets").join(category).join(name);
            std::fs::create_dir_all(base.join("palettes")).expect("palettes");
            std::fs::write(base.join("tiles.png"), &png).expect("tiles");
            for slot in 0..16 {
                std::fs::write(
                    base.join("palettes").join(format!("{slot:02}.pal")),
                    "JASC-PAL\r\n0100\r\n1\r\n0 0 0\r\n",
                )
                .expect("pal");
            }
            std::fs::write(base.join("metatiles.bin"), vec![0u8; records * 16]).expect("meta");
            std::fs::write(base.join("metatile_attributes.bin"), vec![0u8; records * 2])
                .expect("attrs");
            for &(anim, frames) in animations {
                let dir = base.join("anim").join(anim);
                std::fs::create_dir_all(&dir).expect("anim");
                for n in 0..frames {
                    std::fs::write(dir.join(format!("{n}.png")), animation_frame(anim))
                        .expect("frame");
                }
            }
        }
        write_layouts(&upstream, cell, [0; 4], &[]);
        upstream
    }

    #[test]
    fn a_layout_metatile_past_the_tables_is_refused_and_keeps_the_existing_pack() {
        // Both tables of every tileset hold one record and agree, so the
        // pair check accepts them; the layout's id 3 has no record.
        let upstream = synthetic_checkout("short-tables-keep-pack", 1, 3);
        let output = upstream.join("out/assets.pack");
        std::fs::create_dir_all(output.parent().expect("parent")).expect("out");
        let existing = b"a usable pack from an earlier extraction".to_vec();
        std::fs::write(&output, &existing).expect("existing pack");

        let result = extract_from(&upstream, &output);
        let kept = std::fs::read(&output);
        let _ = std::fs::remove_dir_all(&upstream);

        let error = result.expect_err("a layout beyond the tables is refused");
        let rendered = error.to_string();
        assert_eq!(
            layout_beyond(error),
            (LAYOUTS[0].upstream_id.into(), "general".into(), 3, 1)
        );
        assert!(rendered.contains("general") && rendered.contains(LAYOUTS[0].upstream_id));
        assert_eq!(kept.expect("pack still present"), existing);
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn real_general_tables_cut_to_one_equal_record_are_refused_and_the_pack_kept() {
        assert!(upstream_present(), "run ./init.sh first");
        let general = TILESETS[0];
        let real = crate::extract::repo_root().join("pokeemerald");
        let upstream = scratch_dir("real-truncated");
        shadow(
            &real,
            &upstream,
            &["data", "tilesets", general.category, general.name, "-"],
        );
        let table = |checkout: &Path, file: &str| {
            checkout
                .join("data/tilesets")
                .join(general.category)
                .join(general.name)
                .join(file)
        };
        let meta = std::fs::read(table(&real, "metatiles.bin")).expect("real");
        let attrs = std::fs::read(table(&real, "metatile_attributes.bin")).expect("real");
        assert_eq!((meta.len() / 16, attrs.len() / 2), (512, 512));
        // The shadow links these to the real files: unlink before writing, or
        // the write would cut the shared checkout itself.
        for file in ["metatiles.bin", "metatile_attributes.bin"] {
            std::fs::remove_file(table(&upstream, file)).expect("unlink the shadow link");
        }
        // One complete record each: the pair agrees, but the maps use more.
        // One complete record each: the pair agrees, but the maps use more.
        std::fs::write(table(&upstream, "metatiles.bin"), &meta[..16]).expect("meta");
        std::fs::write(table(&upstream, "metatile_attributes.bin"), &attrs[..2]).expect("attrs");
        // Not under the shadow: a real `out/` would be linked into it.
        let out_dir = scratch_dir("real-truncated-out");
        let output = out_dir.join("assets.pack");
        let existing = b"a usable pack from an earlier extraction".to_vec();
        std::fs::write(&output, &existing).expect("existing pack");

        let result = extract_from(&upstream, &output);
        let kept = std::fs::read(&output);
        let _ = std::fs::remove_dir_all(&upstream);
        let _ = std::fs::remove_dir_all(&out_dir);

        let (layout, tileset, _, records) =
            layout_beyond(result.expect_err("truncated General tables are refused"));
        assert_eq!(
            (layout.as_str(), tileset.as_str(), records),
            ("LAYOUT_LITTLEROOT_TOWN", "general", 1)
        );
        assert_eq!(kept.expect("pack still present"), existing);
    }

    #[cfg(unix)]
    /// Mirrors `src` at `dst` with symlinks, descending only along `keep`
    /// (a trailing `"-"` leaves that last directory empty).
    fn shadow(src: &Path, dst: &Path, keep: &[&str]) {
        std::fs::create_dir_all(dst).expect("dir");
        for entry in std::fs::read_dir(src).expect("read") {
            let entry = entry.expect("entry");
            let name = entry.file_name();
            if keep
                .first()
                .is_some_and(|k| std::ffi::OsStr::new(k) == name)
            {
                if keep.len() > 1 {
                    shadow(&entry.path(), &dst.join(&name), &keep[1..]);
                }
            } else {
                std::os::unix::fs::symlink(entry.path(), dst.join(&name)).expect("link");
            }
        }
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn every_bundled_layout_fits_the_real_tileset_tables() {
        assert!(upstream_present(), "run ./init.sh first");
        let upstream = crate::extract::repo_root().join("pokeemerald");
        let records = crate::extract::tilesets::metatile_record_counts(&upstream).expect("counts");
        assert_eq!(records["general"], 512);
        check_metatile_coverage(&upstream, &records).expect("the pinned tables cover every layout");
    }
}
