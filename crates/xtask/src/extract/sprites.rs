//! Extracts the player, NPC, and non-people object-event sprite sheets and
//! their palettes.

use std::path::Path;

use super::scope::{sprite_palette_ids, ObjectSheet, OBJECT_SHEETS, PEOPLE_SHEETS};
use super::{push_palette_bank_entry, push_png_entry, ExtractError};
use pack_format::PackWriter;

pub(super) const FIRST_GENERIC_NPC_PALETTE: u8 = 1;
pub(super) const LAST_GENERIC_NPC_PALETTE: u8 = 4;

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
        push_png_entry(
            &people_dir.join(format!("{stem}.png")),
            format!("sprite/{stem}"),
            writer,
        )?;
    }

    let pics_dir = upstream.join("graphics/object_events/pics");
    for sheet in OBJECT_SHEETS {
        push_png_entry(
            &object_sheet_path(&pics_dir, sheet),
            sheet.pack_id(),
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
        extract_sprites, object_sheet_path, sprite_palette_ids, ExtractError, ObjectSheet,
        PackWriter, OBJECT_SHEETS, PEOPLE_SHEETS,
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
        let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
        std::fs::create_dir_all(&palettes).expect("dir");
        for id in sprite_palette_ids() {
            let name = id.strip_prefix("sprite/palette/").expect("palette id");
            let pal = palettes.join(format!("{name}.pal"));
            std::fs::write(pal, crate::extract::jasc_palette_text(16)).expect("pal");
        }
        for stem in PEOPLE_SHEETS {
            let path = people.join(format!("{stem}.png"));
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, &png).expect("sheet");
        }
        let pics = upstream.join("graphics/object_events/pics");
        for sheet in OBJECT_SHEETS {
            let path = object_sheet_path(&pics, sheet);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, &png).expect("object sheet");
        }
        upstream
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
        let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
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
        let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
        std::fs::create_dir_all(&palettes).expect("dir");
        for id in sprite_palette_ids() {
            let name = id.strip_prefix("sprite/palette/").expect("palette id");
            let pal = palettes.join(format!("{name}.pal"));
            std::fs::write(pal, crate::extract::jasc_palette_text(16)).expect("pal");
        }
        for stem in PEOPLE_SHEETS {
            let path = people.join(format!("{stem}.png"));
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, &png).expect("sheet");
        }
        let pics = upstream.join("graphics/object_events/pics");
        for sheet in OBJECT_SHEETS {
            let path = object_sheet_path(&pics, sheet);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, &png).expect("object sheet");
        }
        extract_sprites(&upstream, &mut PackWriter::new()).expect("complete");

        std::fs::remove_file(people.join("brendan/walking.png")).expect("remove");
        let walking = extract_sprites(&upstream, &mut PackWriter::new());
        std::fs::write(people.join("brendan/walking.png"), &png).expect("restore");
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
