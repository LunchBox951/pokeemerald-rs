//! Extracts the player, NPC, and non-people object-event sprite sheets and
//! their palettes.

use std::path::Path;

use super::scope::{sprite_palette_ids, ObjectSheet, OBJECT_SHEETS, PEOPLE_SHEETS};
use super::{build_image_entry, png, push_palette_entry, push_png_entry, read_file, ExtractError};
use pack_format::PackWriter;

/// Every player sheet the overworld frames: walking and running, both
/// genders (`PlayerCharacter::sprite_path` and `run_sprite_path`).
const PLAYER_PEOPLE_SHEETS: [&str; 4] = [
    "brendan/walking",
    "brendan/running",
    "may/walking",
    "may/running",
];

/// The overworld cuts each player sheet into nine 16x32 frames
/// (`avatar::pack_people_sheet_frames`: `NUM_WALK_FRAMES * FRAME_W` by
/// `FRAME_H`), and rejects any other size when it builds a scene.
const PLAYER_SHEET_WIDTH: u32 = 9 * 16;
const PLAYER_SHEET_HEIGHT: u32 = 32;

pub(super) const FIRST_GENERIC_NPC_PALETTE: u8 = 1;
pub(super) const LAST_GENERIC_NPC_PALETTE: u8 = 4;

/// Packs one people sheet as `sprite/<stem>`. A player sheet must be exactly
/// the size the overworld frames; refusing it here keeps a pack the overworld
/// would reject from being published.
///
/// # Errors
///
/// [`ExtractError::PlayerSheetWrongDimensions`] for a decodable player sheet of
/// any other size; the read and decode errors of [`push_png_entry`] otherwise.
fn push_people_sheet(
    people_dir: &Path,
    stem: &str,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let path = people_dir.join(format!("{stem}.png"));
    let id = format!("sprite/{stem}");
    if !PLAYER_PEOPLE_SHEETS.contains(&stem) {
        return push_png_entry(&path, id, writer);
    }
    let bytes = read_file(&path)?;
    let image = png::decode(&bytes).map_err(|e| ExtractError::Png(path.clone(), e))?;
    if (image.width, image.height) != (PLAYER_SHEET_WIDTH, PLAYER_SHEET_HEIGHT) {
        return Err(ExtractError::PlayerSheetWrongDimensions {
            path,
            width: image.width,
            height: image.height,
            expected_width: PLAYER_SHEET_WIDTH,
            expected_height: PLAYER_SHEET_HEIGHT,
        });
    }
    writer.push(build_image_entry(&path, id, image)?);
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
        push_people_sheet(&people_dir, stem, writer)?;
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
        push_palette_entry(&path, id, writer)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        extract_sprites, object_sheet_path, sprite_palette_ids, ExtractError, ObjectSheet,
        PackWriter, OBJECT_SHEETS, PEOPLE_SHEETS, PLAYER_PEOPLE_SHEETS, PLAYER_SHEET_HEIGHT,
        PLAYER_SHEET_WIDTH,
    };
    use crate::extract::owned_fixture::OwnedDir;
    use crate::extract::scope::sprite_sheet_ids;
    use std::path::{Path, PathBuf};

    /// A decodable 4bpp sheet of the given size, every pixel index 0.
    fn blank_sheet(width: u32, height: u32) -> Vec<u8> {
        let packed_rows = vec![0u8; (width as usize / 2) * height as usize];
        crate::extract::png::tests::tiny_indexed_png(4, width, height, &packed_rows)
    }

    /// A synthetic checkout holding every pinned sprite source, each
    /// decodable. The four player sheets (both genders, walking and running)
    /// are 144x32, the shape the overworld frames; every other sheet is a
    /// small stand-in the extractor does not size-check. The checkout is a
    /// directory this test claimed, removed only while it still owns it.
    fn synthetic_sprite_checkout(tag: &str) -> OwnedDir {
        let owned = OwnedDir::create(&format!("pokeemerald-rs-extract-{tag}")).expect("claim");
        let upstream = owned.path();
        let people = upstream.join("graphics/object_events/pics/people");
        let palettes = upstream.join("graphics/object_events/palettes");
        let png = crate::extract::png::tests::tiny_indexed_png(8, 1, 1, &[0]);
        let player_png = blank_sheet(PLAYER_SHEET_WIDTH, PLAYER_SHEET_HEIGHT);
        std::fs::create_dir_all(&palettes).expect("dir");
        for id in sprite_palette_ids() {
            let name = id.strip_prefix("sprite/palette/").expect("palette id");
            let pal = palettes.join(format!("{name}.pal"));
            std::fs::write(pal, "JASC-PAL\r\n0100\r\n1\r\n0 0 0\r\n").expect("pal");
        }
        for stem in PEOPLE_SHEETS {
            let path = people.join(format!("{stem}.png"));
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            let sheet = if PLAYER_PEOPLE_SHEETS.contains(&stem) {
                &player_png
            } else {
                &png
            };
            std::fs::write(path, sheet).expect("sheet");
        }
        let pics = upstream.join("graphics/object_events/pics");
        for sheet in OBJECT_SHEETS {
            let path = object_sheet_path(&pics, sheet);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, &png).expect("object sheet");
        }
        owned
    }

    fn packed_ids(upstream: &Path) -> Vec<String> {
        let mut writer = PackWriter::new();
        extract_sprites(upstream, &mut writer).expect("complete");
        let bytes = writer.finish().expect("finish");
        pack_format::parse_directory(&bytes)
            .expect("pack parses")
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    }

    #[test]
    fn untracked_people_files_are_not_packed_and_ids_match_the_manifest() {
        let checkout = synthetic_sprite_checkout("untracked-sprite");
        let upstream = checkout.path();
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
        assert_eq!(packed_ids(upstream), expected);
    }

    #[test]
    fn a_checkout_missing_a_required_sprite_sheet_is_refused() {
        let checkout = synthetic_sprite_checkout("missing-sprite");
        let upstream = checkout.path();
        let people = upstream.join("graphics/object_events/pics/people");
        let pics = upstream.join("graphics/object_events/pics");
        let player_png = blank_sheet(PLAYER_SHEET_WIDTH, PLAYER_SHEET_HEIGHT);
        extract_sprites(upstream, &mut PackWriter::new()).expect("complete");

        std::fs::remove_file(people.join("brendan/walking.png")).expect("remove");
        let walking = extract_sprites(upstream, &mut PackWriter::new());
        std::fs::write(people.join("brendan/walking.png"), &player_png).expect("restore");
        let truck = object_sheet_path(
            &pics,
            ObjectSheet {
                dir: "misc",
                stem: "truck",
            },
        );
        std::fs::remove_file(&truck).expect("remove truck");
        let object = extract_sprites(upstream, &mut PackWriter::new());
        std::fs::remove_file(people.join("may/running.png")).expect("remove");
        std::fs::remove_dir_all(&people).expect("remove all");
        let domain = extract_sprites(upstream, &mut PackWriter::new());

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

    /// Replaces one people sheet with a decodable 4bpp PNG of the given size
    /// and returns what extraction made of the checkout.
    fn extract_with_sheet(
        tag: &str,
        stem: &str,
        width: u32,
        height: u32,
    ) -> (PathBuf, Result<(), ExtractError>) {
        let checkout = synthetic_sprite_checkout(tag);
        let path = checkout
            .path()
            .join(format!("graphics/object_events/pics/people/{stem}.png"));
        std::fs::write(&path, blank_sheet(width, height)).expect("replace sheet");
        let result = extract_sprites(checkout.path(), &mut PackWriter::new());
        (path, result)
    }

    #[test]
    fn a_player_sheet_the_overworld_cannot_frame_is_refused_naming_both_sizes() {
        // The overworld packs each player sheet as nine 16x32 frames (144x32).
        for stem in PLAYER_PEOPLE_SHEETS {
            let tag = format!("wrong-player-{}", stem.replace('/', "-"));
            let (path, result) = extract_with_sheet(&tag, stem, 8, 8);
            let error = result.expect_err("an 8x8 player sheet was packed");
            assert!(
                matches!(
                    &error,
                    ExtractError::PlayerSheetWrongDimensions {
                        path: got, width: 8, height: 8,
                        expected_width: 144, expected_height: 32,
                    } if got == &path
                ),
                "{stem}: {error:?}"
            );
            let message = error.to_string();
            assert!(
                message.contains(&format!("{stem}.png"))
                    && message.contains("8x8")
                    && message.contains("144x32"),
                "the message must name the sheet and both sizes: {message}"
            );
        }
    }

    #[test]
    fn each_axis_of_a_player_sheet_is_checked() {
        // Right height, wrong width; right width, wrong height.
        for (width, height) in [(128, 32), (144, 16), (160, 32)] {
            let (_, result) = extract_with_sheet("wrong-axis", "may/walking", width, height);
            assert!(
                matches!(result, Err(ExtractError::PlayerSheetWrongDimensions { .. })),
                "{width}x{height}: {result:?}"
            );
        }
    }

    #[test]
    fn a_wrong_sized_non_player_sheet_is_still_packed() {
        // Only the sheets the player avatar frames carry the contract; the
        // 8x1 stand-ins the fixture gives every other sheet must stay valid.
        let (_, result) = extract_with_sheet("wrong-npc", "brendan/fishing", 8, 8);
        result.expect("a non-player people sheet has no framing contract");
    }
}
