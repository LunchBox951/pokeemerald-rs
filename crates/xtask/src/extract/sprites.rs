//! Extracts the player, NPC, and non-people object-event sprite sheets and
//! their palettes.
//!
//! A sheet the overworld frames at a fixed size is checked against that size
//! before it is queued, so a wrong-sized upstream sheet refuses the extraction
//! instead of reaching the pack and failing at scene load.

use std::path::Path;

use super::scope::{sprite_palette_ids, ObjectSheet, OBJECT_SHEETS, PEOPLE_SHEETS};
use super::{build_image_entry, png, push_palette_bank_entry, read_file, ExtractError};
use pack_format::PackWriter;

pub(super) const FIRST_GENERIC_NPC_PALETTE: u8 = 1;
pub(super) const LAST_GENERIC_NPC_PALETTE: u8 = 4;

/// The people sheets the overworld draws as nine 16x32 frames, one row of
/// `PEOPLE_SHEETS` in `overworld/npc.rs`, each checked at [`NPC_PEOPLE_SIZE`].
/// The player sheets are not here: the avatar loader owns them (#3963).
const NPC_PEOPLE_SHEETS: [&str; 26] = [
    "mom",
    "twin",
    "fat_man",
    "boy_2",
    "prof_birch",
    "woman_4",
    "gym_leaders/norman",
    "scientist_1",
    "mart_employee",
    "girl_3",
    "maniac",
    "man_3",
    "woman_2",
    "boy_1",
    "pokefan_m",
    "black_belt",
    "man_5",
    "swimmer_f",
    "swimmer_m",
    "fisherman",
    "gentleman",
    "pokefan_f",
    "school_kid_m",
    "teala",
    "woman_5",
    "youngster",
];

/// Nine 16x32 frames side by side (`ObjectSheet::people`).
const NPC_PEOPLE_SIZE: (u32, u32) = (16 * 9, 32);

/// The other sheets the overworld frames: path under `sprite/`, one frame's
/// width and height in pixels, and the frame count, as the `ObjectSheet` rows
/// of `overworld/npc/sheets.rs` declare them. `berry_trees/dirt_pile` and
/// `berry_trees/sprout` have no row there and are packed as upstream ships them.
const FRAMED_SHEETS: [(&str, u32, u32, u32); 14] = [
    ("ninja_boy", 16, 16, 9),
    ("nurse", 16, 32, 4),
    ("mystery_event_deliveryman", 16, 32, 3),
    ("berry_trees/cheri", 16, 32, 6),
    ("berry_trees/leppa", 16, 32, 6),
    ("dolls/pichu_doll", 16, 16, 1),
    ("dolls/swablu_doll", 16, 16, 1),
    ("misc/birchs_bag", 16, 16, 1),
    ("misc/cuttable_tree", 16, 16, 4),
    ("misc/item_ball", 16, 16, 1),
    ("misc/moving_box", 16, 16, 1),
    ("misc/truck", 48, 48, 1),
    ("pokemon/enemy_zigzagoon", 32, 32, 9),
    ("pokemon/vigoroth", 32, 32, 5),
];

/// The whole-sheet size the overworld requires of the sheet at `path` (its pack
/// id without `sprite/`), or `None` when it places no requirement on it.
fn expected_size(path: &str) -> Option<(u32, u32)> {
    if NPC_PEOPLE_SHEETS.contains(&path) {
        return Some(NPC_PEOPLE_SIZE);
    }
    FRAMED_SHEETS
        .iter()
        .find(|(sheet, ..)| *sheet == path)
        .map(|&(_, width, height, cells)| (width * cells, height))
}

/// Decodes the PNG at `path` and queues it as `sprite/{sprite_path}`, refusing
/// it first when the overworld requires another size of that sheet.
fn push_sheet(path: &Path, sprite_path: &str, writer: &mut PackWriter) -> Result<(), ExtractError> {
    let bytes = read_file(path)?;
    let image = png::decode(&bytes).map_err(|e| ExtractError::Png(path.to_path_buf(), e))?;
    if let Some((expected_width, expected_height)) = expected_size(sprite_path) {
        if (image.width, image.height) != (expected_width, expected_height) {
            return Err(ExtractError::SpriteSheetWrongDimensions {
                path: path.to_path_buf(),
                id: format!("sprite/{sprite_path}"),
                width: image.width,
                height: image.height,
                expected_width,
                expected_height,
            });
        }
    }
    writer.push(build_image_entry(
        path,
        format!("sprite/{sprite_path}"),
        image,
    )?);
    Ok(())
}

/// Refuse a checkout missing any pinned people sheet PNG.
fn require_sprite_sources(people_dir: &Path) -> Result<(), ExtractError> {
    for stem in PEOPLE_SHEETS {
        let path = people_dir.join(format!("{stem}.png"));
        if !path.is_file() {
            return Err(ExtractError::ReadFailed(
                path,
                "required people sprite sheet is missing".to_owned(),
            ));
        }
    }
    Ok(())
}

fn object_sheet_path(pics_dir: &Path, sheet: ObjectSheet) -> std::path::PathBuf {
    pics_dir.join(sheet.dir).join(format!("{}.png", sheet.stem))
}

pub(super) fn extract_sprites(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let people_dir = upstream.join("graphics/object_events/pics/people");
    require_sprite_sources(&people_dir)?;
    for stem in PEOPLE_SHEETS {
        push_sheet(&people_dir.join(format!("{stem}.png")), stem, writer)?;
    }

    let pics_dir = upstream.join("graphics/object_events/pics");
    for sheet in OBJECT_SHEETS {
        push_sheet(
            &object_sheet_path(&pics_dir, sheet),
            &format!("{}/{}", sheet.dir, sheet.stem),
            writer,
        )?;
    }

    let palettes_dir = upstream.join("graphics/object_events/palettes");
    for id in sprite_palette_ids() {
        let name = id
            .strip_prefix("sprite/palette/")
            .expect("sprite palette inventory uses the palette prefix");
        let path = palettes_dir.join(format!("{name}.pal"));
        push_palette_bank_entry(&path, id, writer)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        expected_size, extract_sprites, object_sheet_path, sprite_palette_ids, ExtractError,
        ObjectSheet, PackWriter, FRAMED_SHEETS, NPC_PEOPLE_SHEETS, OBJECT_SHEETS, PEOPLE_SHEETS,
    };
    use crate::extract::scope::sprite_sheet_ids;
    use std::path::{Path, PathBuf};

    /// A synthetic checkout holding every pinned sprite source, each decodable.
    fn synthetic_sprite_checkout(tag: &str) -> PathBuf {
        let upstream = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&upstream);
        let people = upstream.join("graphics/object_events/pics/people");
        let palettes = upstream.join("graphics/object_events/palettes");
        std::fs::create_dir_all(&palettes).expect("dir");
        for id in sprite_palette_ids() {
            let name = id.strip_prefix("sprite/palette/").expect("palette id");
            let pal = palettes.join(format!("{name}.pal"));
            std::fs::write(pal, crate::extract::jasc_palette_text(16)).expect("pal");
        }
        for stem in PEOPLE_SHEETS {
            let path = people.join(format!("{stem}.png"));
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, sheet_png(stem)).expect("sheet");
        }
        let pics = upstream.join("graphics/object_events/pics");
        for sheet in OBJECT_SHEETS {
            let path = object_sheet_path(&pics, sheet);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, sheet_png(&format!("{}/{}", sheet.dir, sheet.stem)))
                .expect("object sheet");
        }
        upstream
    }

    /// A decodable PNG of the size the overworld requires of `path`, or 1x1
    /// for a sheet it places no requirement on.
    fn sized_png(width: u32, height: u32) -> Vec<u8> {
        let pixels = vec![0u8; usize::try_from(width * height).expect("pixels")];
        crate::extract::png::tests::tiny_indexed_png(8, width, height, &pixels)
    }

    fn sheet_png(path: &str) -> Vec<u8> {
        let (width, height) = expected_size(path).unwrap_or((1, 1));
        sized_png(width, height)
    }

    fn packed_ids(upstream: &Path) -> Vec<String> {
        let mut writer = PackWriter::new();
        let result = extract_sprites(upstream, &mut writer);
        let _ = std::fs::remove_dir_all(upstream);
        result.expect("complete");
        let bytes = writer.finish().expect("finish");
        pack_format::parse_directory(&bytes)
            .expect("pack parses")
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    }

    #[test]
    fn untracked_people_files_are_not_packed_and_ids_match_the_manifest() {
        let upstream = synthetic_sprite_checkout("untracked-sprite");
        let people = upstream.join("graphics/object_events/pics/people");
        // Neither decodable nor in the manifest: a manifest-driven extractor
        // never opens them, so a directory walk would fail on them.
        std::fs::write(people.join("zz_untracked.png"), b"not a png").expect("stray");
        std::fs::write(people.join("brendan/zz_untracked.PNG"), b"not a png").expect("stray");
        std::fs::create_dir_all(people.join("zz_dir")).expect("dir");
        std::fs::write(people.join("zz_dir/nested.png"), b"not a png").expect("stray");
        // Decodable but not in the manifest: a walk that skipped decode
        // failures would still pack them as surplus `sprite/*` ids.
        let png = sized_png(1, 1);
        std::fs::write(people.join("zz_valid.png"), &png).expect("stray");
        std::fs::write(people.join("zz_dir/valid.png"), &png).expect("stray");

        let mut expected: Vec<String> = sprite_sheet_ids();
        expected.extend(sprite_palette_ids());
        expected.sort();
        assert_eq!(packed_ids(&upstream), expected);
    }

    #[test]
    fn a_checkout_missing_a_required_sprite_sheet_is_refused() {
        let upstream = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-missing-sprite-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&upstream);
        let people = upstream.join("graphics/object_events/pics/people");
        let palettes = upstream.join("graphics/object_events/palettes");
        std::fs::create_dir_all(&palettes).expect("dir");
        for id in sprite_palette_ids() {
            let name = id.strip_prefix("sprite/palette/").expect("palette id");
            let pal = palettes.join(format!("{name}.pal"));
            std::fs::write(pal, crate::extract::jasc_palette_text(16)).expect("pal");
        }
        for stem in PEOPLE_SHEETS {
            let path = people.join(format!("{stem}.png"));
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, sheet_png(stem)).expect("sheet");
        }
        let pics = upstream.join("graphics/object_events/pics");
        for sheet in OBJECT_SHEETS {
            let path = object_sheet_path(&pics, sheet);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, sheet_png(&format!("{}/{}", sheet.dir, sheet.stem)))
                .expect("object sheet");
        }
        extract_sprites(&upstream, &mut PackWriter::new()).expect("complete");

        std::fs::remove_file(people.join("brendan/walking.png")).expect("remove");
        let walking = extract_sprites(&upstream, &mut PackWriter::new());
        std::fs::write(
            people.join("brendan/walking.png"),
            sheet_png("brendan/walking"),
        )
        .expect("restore");
        let truck = object_sheet_path(
            &pics,
            ObjectSheet {
                dir: "misc",
                stem: "truck",
            },
        );
        std::fs::remove_file(&truck).expect("remove truck");
        let object = extract_sprites(&upstream, &mut PackWriter::new());
        std::fs::remove_file(people.join("may/running.png")).expect("remove");
        std::fs::remove_dir_all(&people).expect("remove all");
        let domain = extract_sprites(&upstream, &mut PackWriter::new());
        std::fs::remove_dir_all(&upstream).expect("cleanup");

        let walking = walking.expect_err("walking");
        assert!(
            matches!(&walking, ExtractError::ReadFailed(p, _) if p == &people.join("brendan/walking.png")),
            "{walking:?}"
        );
        let object = object.expect_err("object sheet");
        assert!(
            matches!(&object, ExtractError::ReadFailed(p, _) if p.ends_with("misc/truck.png")),
            "{object:?}"
        );
        let domain = domain.expect_err("domain");
        assert!(
            matches!(&domain, ExtractError::ReadFailed(p, _) if p == &people.join(format!("{}.png", PEOPLE_SHEETS[0]))),
            "{domain:?}"
        );
    }

    /// Rewrites `upstream`'s sheet at `path` (relative to the people or pics
    /// directory, without `.png`) as a PNG of `width` x `height`.
    fn resize_sheet(upstream: &Path, path: &str, width: u32, height: u32) -> PathBuf {
        let pics = upstream.join("graphics/object_events/pics");
        let file = if PEOPLE_SHEETS.contains(&path) {
            pics.join("people").join(format!("{path}.png"))
        } else {
            pics.join(format!("{path}.png"))
        };
        std::fs::write(&file, sized_png(width, height)).expect("resized sheet");
        file
    }

    #[test]
    fn a_truck_sheet_with_the_wrong_geometry_is_refused() {
        // The runtime requires `misc/truck` to be 48x48
        // (`overworld/npc/sheets.rs`); a 1x1 sheet is refused.
        let upstream = synthetic_sprite_checkout("truck-geometry");
        let truck = resize_sheet(&upstream, "misc/truck", 1, 1);
        let mut writer = PackWriter::new();
        let result = extract_sprites(&upstream, &mut writer);
        let _ = std::fs::remove_dir_all(&upstream);
        let error = result.expect_err("a 1x1 misc/truck sheet was packed");
        assert!(
            matches!(
                &error,
                ExtractError::SpriteSheetWrongDimensions {
                    path, id, width: 1, height: 1, expected_width: 48, expected_height: 48,
                } if path == &truck && id == "sprite/misc/truck"
            ),
            "{error:?}"
        );
        assert!(error.to_string().contains("sprite/misc/truck"), "{error}");
        let bytes = writer.finish().expect("finish");
        let ids: Vec<String> = pack_format::parse_directory(&bytes)
            .expect("pack parses")
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        assert!(!ids.iter().any(|id| id == "sprite/misc/truck"), "{ids:?}");
    }

    #[test]
    fn every_sheet_the_overworld_frames_is_refused_at_the_wrong_size() {
        // Each row: sheet path, the size the overworld requires of it
        // (`overworld/npc.rs` `PEOPLE_SHEETS`, `overworld/npc/sheets.rs`).
        let required: [(&str, (u32, u32)); 13] = [
            ("mom", (144, 32)),
            ("gym_leaders/norman", (144, 32)),
            ("youngster", (144, 32)),
            ("ninja_boy", (144, 16)),
            ("nurse", (64, 32)),
            ("mystery_event_deliveryman", (48, 32)),
            ("berry_trees/cheri", (96, 32)),
            ("berry_trees/leppa", (96, 32)),
            ("dolls/pichu_doll", (16, 16)),
            ("misc/cuttable_tree", (64, 16)),
            ("misc/truck", (48, 48)),
            ("pokemon/enemy_zigzagoon", (288, 32)),
            ("pokemon/vigoroth", (160, 32)),
        ];
        for (path, (width, height)) in required {
            assert_eq!(expected_size(path), Some((width, height)), "{path}");
            for (bad_width, bad_height) in [(width + 1, height), (width, height + 1), (1, 1)] {
                let upstream = synthetic_sprite_checkout("sheet-geometry");
                let file = resize_sheet(&upstream, path, bad_width, bad_height);
                let result = extract_sprites(&upstream, &mut PackWriter::new());
                let _ = std::fs::remove_dir_all(&upstream);
                let error = result.expect_err("a wrong-sized sheet is refused");
                assert!(
                    matches!(
                        &error,
                        ExtractError::SpriteSheetWrongDimensions {
                            path: refused, id, width: w, height: h,
                            expected_width, expected_height,
                        } if refused == &file
                            && *id == format!("sprite/{path}")
                            && (*w, *h) == (bad_width, bad_height)
                            && (*expected_width, *expected_height) == (width, height)
                    ),
                    "{path} at {bad_width}x{bad_height}: {error:?}"
                );
            }
        }
    }

    #[test]
    fn sheets_the_overworld_does_not_frame_are_packed_at_any_size() {
        // The player sheets belong to the avatar loader (#3963); the berry
        // stages `dirt_pile` and `sprout` have no runtime row yet.
        let upstream = synthetic_sprite_checkout("unframed-sheets");
        for path in [
            "brendan/walking",
            "ruby_sapphire_may/walking",
            "cycling_triathlete_f",
            "berry_trees/dirt_pile",
            "berry_trees/sprout",
        ] {
            assert_eq!(expected_size(path), None, "{path}");
            resize_sheet(&upstream, path, 3, 5);
        }
        assert_eq!(
            packed_ids(&upstream).len(),
            sprite_sheet_ids().len() + sprite_palette_ids().len()
        );
    }

    #[test]
    fn every_framed_sheet_is_in_the_extraction_manifest() {
        for path in NPC_PEOPLE_SHEETS {
            assert!(PEOPLE_SHEETS.contains(&path), "{path}");
        }
        for (path, ..) in FRAMED_SHEETS {
            let in_objects = OBJECT_SHEETS
                .iter()
                .any(|sheet| format!("{}/{}", sheet.dir, sheet.stem) == path);
            assert!(PEOPLE_SHEETS.contains(&path) || in_objects, "{path}");
        }
        let unframed: Vec<String> = OBJECT_SHEETS
            .iter()
            .map(|sheet| format!("{}/{}", sheet.dir, sheet.stem))
            .filter(|path| expected_size(path).is_none())
            .collect();
        assert_eq!(unframed, ["berry_trees/dirt_pile", "berry_trees/sprout"]);
    }

    /// Mirrors `real` into `mirror` with directories only along `through` and
    /// symlinks for everything else, then writes `file` under `through`.
    #[cfg(unix)]
    fn mirror_with_file(real: &Path, mirror: &Path, through: &[&str], name: &str, bytes: &[u8]) {
        std::fs::create_dir_all(mirror).expect("mirror dir");
        for entry in std::fs::read_dir(real).expect("read real dir") {
            let entry = entry.expect("entry");
            let file_name = entry.file_name();
            if through.first().is_some_and(|next| file_name == *next) {
                continue;
            }
            if through.is_empty() && file_name == name {
                continue;
            }
            std::os::unix::fs::symlink(entry.path(), mirror.join(&file_name)).expect("symlink");
        }
        match through.split_first() {
            Some((next, rest)) => {
                mirror_with_file(&real.join(next), &mirror.join(next), rest, name, bytes);
            }
            None => std::fs::write(mirror.join(name), bytes).expect("override"),
        }
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn a_refused_sprite_sheet_leaves_the_existing_pack_in_place() {
        assert!(crate::extract::upstream_present(), "run ./init.sh first");
        let real = crate::extract::repo_root().join("pokeemerald");
        let upstream = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-sprite-keeps-pack-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&upstream);
        mirror_with_file(
            &real,
            &upstream,
            &["graphics", "object_events", "pics", "misc"],
            "truck.png",
            &sized_png(1, 1),
        );
        let output = upstream.join("out/assets.pack");
        std::fs::create_dir_all(output.parent().expect("parent")).expect("out");
        let existing = b"a usable pack from an earlier extraction".to_vec();
        std::fs::write(&output, &existing).expect("existing pack");

        let result = crate::extract::extract_from(&upstream, &output);
        let kept = std::fs::read(&output);
        let _ = std::fs::remove_dir_all(&upstream);

        let error = result.expect_err("a 1x1 truck is refused");
        assert!(
            matches!(
                &error,
                ExtractError::SpriteSheetWrongDimensions { id, .. } if id == "sprite/misc/truck"
            ),
            "{error:?}"
        );
        assert_eq!(kept.expect("pack still present"), existing);
    }

    #[test]
    fn a_sprite_palette_that_is_not_a_whole_bank_is_refused() {
        let palette_ids = sprite_palette_ids();
        let id = palette_ids.first().expect("a sprite palette");
        let name = id.strip_prefix("sprite/palette/").expect("palette id");
        for count in [1usize, 15, 17, 32] {
            let upstream = synthetic_sprite_checkout(&format!("sprite-palette-{count}"));
            let pal = upstream
                .join("graphics/object_events/palettes")
                .join(format!("{name}.pal"));
            std::fs::write(&pal, crate::extract::jasc_palette_text(count)).expect("pal");
            let mut writer = PackWriter::new();
            let result = extract_sprites(&upstream, &mut writer);
            let _ = std::fs::remove_dir_all(&upstream);
            let error = result.expect_err("a short or oversized bank is refused");
            assert!(
                matches!(
                    &error,
                    ExtractError::PaletteBankWrongColorCount { path, expected: 16, actual }
                        if path == &pal && *actual == count
                ),
                "{count}: {error:?}"
            );
            let bytes = writer.finish().expect("finish");
            let ids: Vec<String> = pack_format::parse_directory(&bytes)
                .expect("pack parses")
                .into_iter()
                .map(|entry| entry.id)
                .collect();
            assert!(!ids.contains(id), "{count}: refused palette was queued");
        }
    }
}
