//! Extracts the bundled map layouts: each grid and border named by `LAYOUTS`.
//!
//! The runtime reads a packed grid with the committed dimensions in
//! `assets::LayoutTable`, never the upstream manifest's. Each bundled layout is
//! therefore checked against that shared shape before it is queued: a manifest
//! that declares different dimensions is refused, and the grid bytes must cover
//! every canonical cell. Trailing padding past the canonical grid is kept.

use std::path::Path;

use super::scope::LAYOUTS;
use super::{layouts_json, read_file, read_text, ExtractError};
use assets::{AssetError, LayoutId, LayoutTable};
use pack_format::PackWriter;

const BORDER_SIDE_CELLS: usize = 2;
/// Bytes in one border block (`assets::BORDER_CELLS` `u16` cells).
const BORDER_BLOCK_BYTES: usize =
    BORDER_SIDE_CELLS * BORDER_SIDE_CELLS * std::mem::size_of::<u16>();

pub(super) fn extract_layouts(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let json_path = upstream.join("data/layouts/layouts.json");
    let text = read_text(&json_path)?;
    let entries =
        layouts_json::parse(&text).map_err(|e| ExtractError::LayoutsJson(json_path.clone(), e))?;

    let table = LayoutTable::new();
    for layout in LAYOUTS {
        let entry = entries
            .iter()
            .find(|entry| entry.id == layout.upstream_id)
            .ok_or(ExtractError::UnknownLayoutInJson(
                json_path.clone(),
                layout.upstream_id,
            ))?;

        let canonical = table
            .layout(LayoutId(layout.upstream_id))
            .expect("every bundled layout has committed runtime metadata");
        if (entry.width, entry.height) != (u32::from(canonical.width), u32::from(canonical.height))
        {
            return Err(ExtractError::LayoutDimensionsMismatch {
                layout_id: layout.upstream_id,
                expected_width: canonical.width,
                expected_height: canonical.height,
                actual_width: entry.width,
                actual_height: entry.height,
            });
        }

        let map_bytes = read_file(&upstream.join(&entry.blockdata_filepath))?;
        match canonical.grid(&map_bytes) {
            Ok(_) => {}
            Err(AssetError::LayoutGridTooShort(_, expected, actual)) => {
                return Err(ExtractError::LayoutGridTooShort {
                    layout_id: layout.upstream_id,
                    expected,
                    actual,
                });
            }
            Err(other) => unreachable!("grid validation only reports a short buffer: {other}"),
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
    use super::{extract_layouts, LAYOUTS};
    use crate::extract::owned_fixture::OwnedDir;
    use crate::extract::{extract_to, upstream_present, ExtractError};
    use assets::{LayoutId, LayoutTable, MapLayout};
    use pack_format::PackWriter;
    use std::fmt::Write as _;
    use std::path::Path;

    const CELL_BYTES: usize = 2;

    fn canonical(upstream_id: &str) -> &'static MapLayout {
        let id = LAYOUTS
            .iter()
            .find(|layout| layout.upstream_id == upstream_id)
            .expect("a bundled layout")
            .upstream_id;
        LayoutTable::new()
            .layout(LayoutId(id))
            .expect("every bundled layout has runtime metadata")
    }

    /// What one fake layout declares and supplies.
    #[derive(Clone, Copy)]
    struct Source {
        width: u32,
        height: u32,
        map_len: usize,
    }

    fn canonical_source(upstream_id: &str) -> Source {
        let layout = canonical(upstream_id);
        Source {
            width: u32::from(layout.width),
            height: u32::from(layout.height),
            map_len: layout.cell_count() * CELL_BYTES,
        }
    }

    /// Writes a fake upstream whose manifest uses the parser's one-field-per-line
    /// shape; `source` picks each bundled layout's declared dimensions and map.
    fn write_upstream(root: &Path, source: impl Fn(&str) -> Source) {
        std::fs::create_dir_all(root.join("data/layouts")).unwrap();
        let mut json = String::from("{\n  \"layouts\": [\n");
        for layout in LAYOUTS {
            let source = source(layout.upstream_id);
            std::fs::write(
                root.join(format!("{}.map", layout.pack_name)),
                vec![0u8; source.map_len],
            )
            .unwrap();
            std::fs::write(root.join(format!("{}.border", layout.pack_name)), [0u8; 8]).unwrap();
            let _ = write!(
                json,
                "    {{\n      \"id\": \"{}\",\n      \"width\": {},\n      \"height\": {},\n      \"border_filepath\": \"{}.border\",\n      \"blockdata_filepath\": \"{}.map\"\n    }},\n",
                layout.upstream_id, source.width, source.height, layout.pack_name, layout.pack_name
            );
        }
        json.push_str("  ]\n}\n");
        std::fs::write(root.join("data/layouts/layouts.json"), json).unwrap();
    }

    fn extract(source: impl Fn(&str) -> Source) -> (Result<(), ExtractError>, PackWriter) {
        let root = OwnedDir::create("layout-dims").unwrap();
        write_upstream(root.path(), source);
        let mut writer = PackWriter::new();
        let result = extract_layouts(root.path(), &mut writer);
        (result, writer)
    }

    #[test]
    fn canonical_sources_extract_every_layout_and_keep_trailing_padding() {
        let padded = "LAYOUT_LITTLEROOT_TOWN_PROFESSOR_BIRCHS_LAB_WITH_TABLE";
        let (result, writer) = extract(|id| {
            let mut source = canonical_source(id);
            if id == padded {
                source.map_len += 2;
            }
            source
        });
        result.expect("canonical dimensions extract");
        assert_eq!(writer.len(), LAYOUTS.len() * 2);
    }

    #[test]
    fn extraction_rejects_source_dimensions_the_runtime_layout_does_not_declare() {
        let (result, writer) = extract(|_| Source {
            width: 1,
            height: 1,
            map_len: 2,
        });
        assert!(
            matches!(
                result,
                Err(ExtractError::LayoutDimensionsMismatch {
                    layout_id: "LAYOUT_LITTLEROOT_TOWN",
                    expected_width: 20,
                    expected_height: 20,
                    actual_width: 1,
                    actual_height: 1,
                })
            ),
            "{result:?}"
        );
        assert_eq!(writer.len(), 0, "a refused layout queues nothing");
    }

    #[test]
    fn extraction_rejects_zero_dimensions_and_names_the_layout() {
        for (width, height) in [(0, 20), (20, 0), (0, 0)] {
            let (result, writer) = extract(|id| {
                let mut source = canonical_source(id);
                if id == "LAYOUT_ROUTE101" {
                    source.width = width;
                    source.height = height;
                }
                source
            });
            let error = result.expect_err("zero dimensions are refused");
            assert!(
                matches!(
                    error,
                    ExtractError::LayoutDimensionsMismatch {
                        layout_id: "LAYOUT_ROUTE101",
                        expected_width: 20,
                        expected_height: 20,
                        actual_width,
                        actual_height,
                    } if (actual_width, actual_height) == (width, height)
                ),
                "{error:?}"
            );
            assert!(error.to_string().contains("LAYOUT_ROUTE101"));
            let route101 = LAYOUTS
                .iter()
                .position(|layout| layout.upstream_id == "LAYOUT_ROUTE101")
                .unwrap();
            assert_eq!(writer.len(), route101 * 2);
        }
    }

    #[test]
    fn extraction_rejects_a_same_size_grid_with_the_wrong_shape() {
        // 9x11 holds the same 99 cells as the committed 11x9.
        let (result, _) = extract(|id| {
            let mut source = canonical_source(id);
            if id == "LAYOUT_LITTLEROOT_TOWN_BRENDANS_HOUSE_1F" {
                (source.width, source.height) = (9, 11);
            }
            source
        });
        assert!(
            matches!(
                result,
                Err(ExtractError::LayoutDimensionsMismatch {
                    layout_id: "LAYOUT_LITTLEROOT_TOWN_BRENDANS_HOUSE_1F",
                    expected_width: 11,
                    expected_height: 9,
                    actual_width: 9,
                    actual_height: 11,
                })
            ),
            "{result:?}"
        );
    }

    #[test]
    fn extraction_does_not_narrow_oversized_dimensions_into_range() {
        let (result, _) = extract(|id| {
            let mut source = canonical_source(id);
            if id == "LAYOUT_LITTLEROOT_TOWN" {
                source.width = 65_536 + 20;
            }
            source
        });
        assert!(
            matches!(result, Err(ExtractError::LayoutDimensionsMismatch { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn extraction_rejects_a_map_shorter_than_the_canonical_grid() {
        let (result, writer) = extract(|id| {
            let mut source = canonical_source(id);
            if id == "LAYOUT_LITTLEROOT_TOWN" {
                source.map_len -= 1;
            }
            source
        });
        assert!(
            matches!(
                result,
                Err(ExtractError::LayoutGridTooShort {
                    layout_id: "LAYOUT_LITTLEROOT_TOWN",
                    expected: 800,
                    actual: 799,
                })
            ),
            "{result:?}"
        );
        assert_eq!(writer.len(), 0);
    }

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

    /// Mirrors `real` into `mirror` with symlinks, except `data/layouts/layouts.json`,
    /// which `forge` rewrites.
    #[cfg(unix)]
    fn mirror_checkout_with_forged_manifest(
        real: &Path,
        mirror: &Path,
        forge: impl Fn(&str) -> String,
    ) {
        use std::os::unix::fs::symlink;
        let link_all_except = |from: &Path, to: &Path, skip: &str| {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap() {
                let name = entry.unwrap().file_name();
                if name != skip {
                    symlink(from.join(&name), to.join(&name)).unwrap();
                }
            }
        };
        link_all_except(real, mirror, "data");
        link_all_except(&real.join("data"), &mirror.join("data"), "layouts");
        link_all_except(
            &real.join("data/layouts"),
            &mirror.join("data/layouts"),
            "layouts.json",
        );
        let text = std::fs::read_to_string(real.join("data/layouts/layouts.json")).unwrap();
        std::fs::write(mirror.join("data/layouts/layouts.json"), forge(&text)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn a_refused_layout_shape_leaves_the_existing_pack_in_place() {
        assert!(upstream_present(), "run ./init.sh first");
        let real = crate::extract::repo_root().join("pokeemerald");
        let root = OwnedDir::create("layout-keeps-pack").unwrap();
        let mirror = root.path().join("upstream");
        // Same 800 bytes as the committed 20x20, read with the wrong row stride.
        mirror_checkout_with_forged_manifest(&real, &mirror, |text| {
            let mut in_littleroot = false;
            let mut out = String::new();
            for line in text.lines() {
                if line.contains("\"id\"") {
                    in_littleroot = line.contains("\"LAYOUT_LITTLEROOT_TOWN\"");
                }
                let forged = match line.trim() {
                    "\"width\": 20," if in_littleroot => "      \"width\": 10,",
                    "\"height\": 20," if in_littleroot => "      \"height\": 40,",
                    _ => line,
                };
                out.push_str(forged);
                out.push('\n');
            }
            out
        });
        let output = root.path().join("out/assets.pack");
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        let existing = b"a usable pack from an earlier extraction".to_vec();
        std::fs::write(&output, &existing).unwrap();

        let result = crate::extract::extract_from(&mirror, &output);

        assert!(
            matches!(
                result,
                Err(ExtractError::LayoutDimensionsMismatch {
                    layout_id: "LAYOUT_LITTLEROOT_TOWN",
                    actual_width: 10,
                    actual_height: 40,
                    ..
                })
            ),
            "{result:?}"
        );
        assert_eq!(std::fs::read(&output).unwrap(), existing);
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
}
