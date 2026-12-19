//! Builds the developer asset pack from a local `pokeemerald/` checkout.
//!
//! [`run`] publishes the deterministic pack at the repository's
//! [`OUTPUT_RELATIVE_PATH`]. The runtime pack resolver is intentionally not
//! used because this command owns the checkout-local build product.
//!
//! The facade owns pipeline order, checkout and output paths, and the
//! pack-entry helpers shared by several extractors. Each child module owns one
//! asset family's decoding and entries, `scope` owns the manifests naming them,
//! and `error` defines the public failure contracts.
//!
//! # Extraction scope
//!
//! The pack contains:
//!
//! - every tile image and animation, all 16 palettes, and both raw metatile
//!   tables for each tileset in `TILESETS`;
//! - every title-screen PNG, palette, and raw tilemap, with embedded PNG
//!   palettes for `emerald_version` and `press_start` and the upstream colour
//!   limit applied to `pokemon_logo`;
//! - every player and NPC PNG, the `brendan` and `may` palettes, the four
//!   generic `npc_1` through `npc_4` palettes, and the non-people sheets and
//!   palettes in `OBJECT_SHEETS` and `OBJECT_PALETTES`;
//! - the tall-grass field-effect sheet and its `general_1` palette;
//! - the map and border grids named by `LAYOUTS`;
//! - the five Latin font sheets, every text-window image and palette, and the
//!   main-menu background palette, and the text printer's down-arrow sheet; and
//! - the starter chooser's tile, Poké Ball, and circle sheets with their
//!   palettes and both Birch tilemaps;
//! - Birch's speech scene (shadow sheet, background tilemap and palettes, his
//!   sprite, and Lotad's front picture with its normal palette) and the wall
//!   clock (face and hand sheets, both gender palettes, the prompt palette, and
//!   both tilemaps);
//! - the static battler art of the starters and the checkpoint's other eleven
//!   Pokémon (`scope::BATTLERS`): front and back images with normal and shiny
//!   palettes;
//! - the Brendan and May trainer front pictures with their palettes;
//! - the Brendan and May trainer battlers: front picture, four-frame back
//!   sheet and the palette both share;
//! - the ordinary bag's screen, tilemap, sex palettes, male and female sheets
//!   and palette, rotating ball, select and HM marks, and the image and
//!   palette of every item icon `gItemIconTable` selects; and
//! - the Pokédex screen's 14 sheets with their embedded palettes, six
//!   palette files, and 15 raw tilemap and data files;
//! - the battle textbox sheet, its 32-colour palette and tilemap, and the battle-window
//!   and PP text palettes;
//! - the raw 4bpp tiles of the thirteen `gHealthboxElementsGfxTable` sheets and of
//!   the battle bar built from `hpbar_anim_unused`, `numbers1`, and `numbers2`;
//! - every checkpoint song in the song manifest (`midi::manifest`), plus the
//!   transitive voicegroup closure of those songs and every sample that closure
//!   references;
//! - the battle-message token table (`gBattleStringsTable` plus the special
//!   templates `BufferStringBattle` selects); and
//! - the naming screen's 15 sheets (the three cursors cut to their first five
//!   tiles), seven palettes, and four decoded tilemaps;
//! - the party menu's background (cut to its first 62 tiles, with all 176 palette
//!   colours and its screen), Poké Ball and held-item sheets with their palettes, the
//!   five slot tilemaps, and the confirm and cancel button tilemaps;
//! - the battle-animation catalog (`data/battle_anim_scripts.s`);
//! - the sheet and palette of every battle-effect sprite a catalog program loads;
//! - the Poké Ball's 16x48 sheet with its embedded palette and the opened-ball
//!   sheet; and
//! - the twelve non-default standard PC wallpapers (IDs 4 to 15), each a frame-then-background
//!   tile sheet, a tilemap, and two palettes.
//!
//! The battle interface also contributes the player and opponent singles health-box
//! frames, the ball-status-bar and ball-display palettes, and the enemy shadow sheet.
//!
//! # Asset id scheme
//!
//! - `tileset/<name>/{tiles,metatiles,metatile-attributes}`
//! - `tileset/<name>/anim/<animation>/<frame>` and
//!   `tileset/<name>/palette/<NN>`
//! - `title/{image,palette,raw}/<name>`
//! - `sprite/<relative-path>` and `sprite/palette/<name>`
//! - `field-effect/{image,palette}/<name>`
//! - `layout/<name>/{map,border}`
//! - `font/<name>/glyphs` and `font/keypad_icons`
//! - `text-window/{image,palette}/<stem>`
//! - `interface/image/{down_arrow,down_arrow_alt}` and `interface/palette/main_menu_bg`
//! - `starter-chooser/{image,palette,raw}/<stem>`
//! - `opening-scene/{image,palette,raw}/<name>`
//! - `evolution-scene/{image,palette,raw}/<name>`
//! - `trainer-pic/<trainer>/{front,palette}`
//! - `bag/{image,palette,raw}/<name>` and `bag/item-icon/{image,palette}/<stem>`
//! - `battle-interface/{image,palette,raw}/<name>` and
//!   `battle-interface/raw/healthbox_element/<stem>`
//! - `pokemon/<species>/{front,back}` and `pokemon/<species>/palette/{normal,shiny}`
//! - `pokedex-graphics/{image,image-palette,palette,raw}/<name>`
//! - `audio/sample/{direct-sound,programmable-wave}/<name>` and
//!   `audio/sample/direct-sound/cry/<stem>`
//! - `audio/cry/table`
//! - `audio/voicegroup/<label>` and `audio/song/<name>`
//! - `battle-message/table`
//! - `poke-ball/{image,palette}/<name>`
//! - `pc-wallpaper/<style>/{tiles,tilemap}` and
//!   `pc-wallpaper/<style>/palette/{frame,background}`
//! - `field-message/table`
//! - `trainer-defeat-speech/table`
//! - `sight-trainer-intro-speech/table`
//! - `intro-speech/table`
//! - `mom-fresh-save-message/table`
//! - `start-menu-message/table`
//! - `trainer-class-name/table`
//! - `naming-screen/{image,palette,raw}/<stem>`
//! - `party-menu/{image,palette,raw}/<name>`
//! - `door-animation/image/<sheet>` and `door-animation/table`
//! - `battle-anim/catalog`
//! - `battle-effect/<NNN>/{image,palette}`, `NNN` the three-digit effect sprite index
//!
//! Names preserve normalized upstream directory, file, or symbol names; they
//! never use linker-style `gTileset_*` identifiers.

mod audio_samples;
mod bag;
mod battle_anim;
mod battle_effect;
mod battle_interface;
mod battle_message;
mod battler;
#[cfg(test)]
mod bundled_inventory_tests;
#[cfg(test)]
mod checkpoint_maps_tests;
pub(crate) mod cry;
pub(crate) mod door_animation;
mod error;
mod evolution_scene;
mod field_effect;
mod field_message;
mod fonts;
pub mod inflate;

mod interface;
mod intro_speech;
pub mod jasc_pal;
mod layouts;
mod layouts_json;
pub(crate) mod midi;
mod mom_fresh_save_message;
mod naming_screen;
mod opening_scene;
#[cfg(test)]
mod owned_fixture;
mod party_menu;
mod pc_wallpaper;
pub mod png;
pub(crate) mod poke_ball;
mod pokedex;
mod pokedex_graphics;
mod publish;
pub(crate) mod scope;
mod sight_trainer_intro_speech;
mod sprites;
mod start_menu_message;
mod starter_chooser;
mod text_source;
mod text_window;
mod tilesets;
mod title;
mod trainer_battler;
mod trainer_class_names;
mod trainer_defeat_speech;
mod trainer_pic;
pub(crate) mod voicegroups;
mod wav;

use std::path::{Path, PathBuf};

pub use error::ExtractError;
pub use pack_format::OUTPUT_RELATIVE_PATH;
use pack_format::{EntryShapeError, PackEntry, PackWriter};
use publish::write_pack_atomically;

use scope::TILESETS;

/// Serializes tests that read or replace the checkout-local pack.
#[cfg(test)]
pub(crate) static REAL_PACK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Summary of a published asset pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractReport {
    /// Number of pack entries.
    pub entry_count: usize,
    /// Serialized pack size in bytes.
    pub pack_size: u64,
    /// Published pack path.
    pub output_path: PathBuf,
}

/// Returns the repository root independently of the process working directory.
pub(crate) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/xtask is always two levels under the repo root")
        .to_path_buf()
}

/// Returns whether the local reference checkout is available for tests.
#[cfg(test)]
#[must_use]
pub(crate) fn upstream_present() -> bool {
    repo_root().join("pokeemerald/graphics").is_dir()
}

/// Extracts and publishes the checkout-local asset pack.
///
/// # Errors
///
/// Returns [`ExtractError`] when the checkout is missing, a source is invalid
/// or unreadable, or the pack cannot be built or published.
pub fn run() -> Result<ExtractReport, ExtractError> {
    extract_to(&repo_root().join(OUTPUT_RELATIVE_PATH))
}

fn extract_to(output_path: &Path) -> Result<ExtractReport, ExtractError> {
    extract_from(&repo_root().join("pokeemerald"), output_path)
}

/// Extracts the pack from the checkout at `upstream` and publishes it to
/// `output_path`; any refusal returns before the existing pack is replaced.
fn extract_from(upstream: &Path, output_path: &Path) -> Result<ExtractReport, ExtractError> {
    let upstream = upstream.to_path_buf();
    if !upstream.join("graphics").is_dir() {
        return Err(ExtractError::MissingUpstreamCheckout(upstream));
    }

    let mut writer = PackWriter::new();

    for tileset in TILESETS {
        tilesets::extract_tileset(&upstream, tileset, &mut writer)?;
    }
    title::extract_title_screen(&upstream, &mut writer)?;
    sprites::extract_sprites(&upstream, &mut writer)?;
    field_effect::extract_field_effects(&upstream, &mut writer)?;
    trainer_pic::extract_trainer_pics(&upstream, &mut writer)?;
    trainer_battler::extract_trainer_battlers(&upstream, &mut writer)?;
    layouts::extract_layouts(&upstream, &mut writer)?;
    fonts::extract_fonts(&upstream, &mut writer)?;
    text_window::extract_text_window(&upstream, &mut writer)?;
    interface::extract_interface_images(&upstream, &mut writer)?;
    interface::extract_interface_palettes(&upstream, &mut writer)?;
    starter_chooser::extract_starter_chooser(&upstream, &mut writer)?;
    opening_scene::extract_opening_scene(&upstream, &mut writer)?;
    evolution_scene::extract_evolution_scene(&upstream, &mut writer)?;
    battler::extract_battlers(&upstream, &mut writer)?;
    bag::extract_bag(&upstream, &mut writer)?;
    pokedex_graphics::extract_pokedex_graphics(&upstream, &mut writer)?;
    battle_interface::extract_battle_interface(&upstream, &mut writer)?;
    battle_interface::extract_healthbox_elements(&upstream, &mut writer)?;
    let sample_ids = voicegroups::extract_voicegroups(&upstream, &mut writer)?;
    audio_samples::extract_audio_samples(&upstream, &sample_ids, &mut writer)?;
    cry::extract_cries(&upstream, &mut writer)?;
    midi::extract_songs(&upstream, &mut writer)?;
    battle_message::extract_battle_message(&upstream, &mut writer)?;
    field_message::extract_field_message(&upstream, &mut writer)?;
    trainer_defeat_speech::extract_trainer_defeat_speech(&upstream, &mut writer)?;
    sight_trainer_intro_speech::extract_sight_trainer_intro_speech(&upstream, &mut writer)?;
    intro_speech::extract_intro_speech(&upstream, &mut writer)?;
    mom_fresh_save_message::extract_mom_fresh_save_message(&upstream, &mut writer)?;
    start_menu_message::extract_start_menu_message(&upstream, &mut writer)?;
    trainer_class_names::extract_trainer_class_names(&upstream, &mut writer)?;
    let catalog = battle_anim::extract_battle_anim(&upstream, &mut writer)?;
    battle_effect::extract_battle_effects(&upstream, &catalog, &mut writer)?;
    battle_interface::extract_healthbox_frames(&upstream, &mut writer)?;
    naming_screen::extract_naming_screen(&upstream, &mut writer)?;
    party_menu::extract_party_menu(&upstream, &mut writer)?;
    poke_ball::extract_poke_ball(&upstream, &mut writer)?;
    door_animation::extract_door_animation(&upstream, &mut writer)?;
    pc_wallpaper::extract_pc_wallpapers(&upstream, &mut writer)?;

    let entry_count = writer.len();
    let bytes = writer.finish()?;
    let pack_size = bytes.len() as u64;

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ExtractError::WriteFailed(output_path.to_path_buf(), e.to_string()))?;
    }
    write_pack_atomically(output_path, &bytes)?;

    Ok(ExtractReport {
        entry_count,
        pack_size,
        output_path: output_path.to_path_buf(),
    })
}

fn read_file(path: &Path) -> Result<Vec<u8>, ExtractError> {
    std::fs::read(path).map_err(|e| ExtractError::ReadFailed(path.to_path_buf(), e.to_string()))
}

fn read_text(path: &Path) -> Result<String, ExtractError> {
    std::fs::read_to_string(path)
        .map_err(|e| ExtractError::ReadFailed(path.to_path_buf(), e.to_string()))
}

fn push_png_entry(path: &Path, id: String, writer: &mut PackWriter) -> Result<(), ExtractError> {
    let bytes = read_file(path)?;
    let image = png::decode(&bytes).map_err(|e| ExtractError::Png(path.to_path_buf(), e))?;
    writer.push(build_image_entry(path, id, image)?);
    Ok(())
}

fn build_image_entry(
    path: &Path,
    id: String,
    image: png::IndexedImage,
) -> Result<PackEntry, ExtractError> {
    pack_format::image_entry(id, image.width, image.height, image.bit_depth, image.pixels)
        .map_err(|e| ExtractError::EntryShape(path.to_path_buf(), e))
}

fn push_palette_entry(
    path: &Path,
    id: String,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    push_palette_entry_with_limit(path, id, None, writer)
}

/// Colours in one 4bpp palette bank, the size the overworld composes sprite
/// and tileset palettes into.
const PALETTE_BANK_COLORS: usize = 16;

/// Pushes a palette that fills one whole bank, refusing any other colour count
/// rather than leaving the runtime to zero-fill or drop colours.
fn push_palette_bank_entry(
    path: &Path,
    id: String,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let text = read_text(path)?;
    let colors = jasc_pal::parse(&text).map_err(|e| ExtractError::Pal(path.to_path_buf(), e))?;
    if colors.len() != PALETTE_BANK_COLORS {
        return Err(ExtractError::PaletteBankWrongColorCount {
            path: path.to_path_buf(),
            expected: PALETTE_BANK_COLORS,
            actual: colors.len(),
        });
    }
    writer.push(build_palette_entry(path, &colors, id)?);
    Ok(())
}

/// A valid JASC palette declaring `count` colours.
#[cfg(test)]
fn jasc_palette_text(count: usize) -> String {
    let mut text = format!("JASC-PAL\r\n0100\r\n{count}\r\n");
    for _ in 0..count {
        text.push_str("0 0 0\r\n");
    }
    text
}

fn push_palette_entry_with_limit(
    path: &Path,
    id: String,
    color_limit: Option<usize>,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let text = read_text(path)?;
    let mut colors =
        jasc_pal::parse(&text).map_err(|e| ExtractError::Pal(path.to_path_buf(), e))?;
    if let Some(color_limit) = color_limit {
        if colors.len() < color_limit {
            return Err(ExtractError::PaletteShorterThanCut {
                path: path.to_path_buf(),
                cut: color_limit,
                actual: colors.len(),
            });
        }
        colors.truncate(color_limit);
    }
    writer.push(build_palette_entry(path, &colors, id)?);
    Ok(())
}

fn build_palette_entry(
    path: &Path,
    colors: &[jasc_pal::Rgb888],
    id: String,
) -> Result<PackEntry, ExtractError> {
    let colors: Vec<u16> = colors.iter().map(|c| c.to_gba555()).collect();
    pack_format::palette_entry(id, &colors).map_err(|e| match e {
        EntryShapeError::PaletteColorCountUnrepresentable(actual) => {
            ExtractError::PaletteColorCountUnrepresentable(path.to_path_buf(), actual)
        }
        other => ExtractError::EntryShape(path.to_path_buf(), other),
    })
}

fn push_raw_entry(path: &Path, id: String, writer: &mut PackWriter) -> Result<(), ExtractError> {
    let payload = read_file(path)?;
    push_raw_bytes(id, payload, writer);
    Ok(())
}

fn push_raw_bytes(id: String, payload: Vec<u8>, writer: &mut PackWriter) {
    writer.push(pack_format::raw_entry(id, payload));
}

#[cfg(test)]
mod tests {
    use super::owned_fixture::OwnedDir;
    use super::{extract_to, jasc_pal, upstream_present, ExtractError};
    use std::path::{Path, PathBuf};

    const ROUND_TRIP_PREFIX: &str = "pokeemerald-rs-extract-test-full-round-trip";
    const DETERMINISM_PREFIX: &str = "pokeemerald-rs-extract-test-determinism";

    /// Claims a fresh private directory under `base` for one test's pack. The
    /// pack is published inside it, so the test never writes to, replaces, or
    /// deletes a name it did not create.
    fn scratch_dir(base: &Path, prefix: &str) -> OwnedDir {
        OwnedDir::create_in(base, prefix).expect("a claimed scratch directory")
    }

    /// The name `OwnedDir` tries first for `prefix` under `base`.
    fn first_candidate(base: &Path, prefix: &str) -> PathBuf {
        base.join(format!("{prefix}-{}-0", std::process::id()))
    }

    fn check_full_extraction_round_trips(base: &Path) {
        assert!(upstream_present(), "run ./init.sh first");
        let scratch = scratch_dir(base, ROUND_TRIP_PREFIX);
        let report = extract_to(&scratch.path().join("pokeemerald.pack"))
            .expect("extraction should succeed against a real checkout");
        assert!(report.entry_count > 0);
        assert!(report.pack_size > 0);
        assert!(report.output_path.is_file());
    }

    fn check_extraction_is_byte_identical_across_runs(base: &Path) {
        assert!(upstream_present(), "run ./init.sh first");
        let scratch = scratch_dir(base, DETERMINISM_PREFIX);
        let path = scratch.path().join("pokeemerald.pack");
        let first = std::fs::read(extract_to(&path).unwrap().output_path).unwrap();
        let second = std::fs::read(extract_to(&path).unwrap().output_path).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn full_extraction_round_trips_locally() {
        check_full_extraction_round_trips(&std::env::temp_dir());
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn extraction_is_byte_identical_across_runs() {
        check_extraction_is_byte_identical_across_runs(&std::env::temp_dir());
    }

    /// Plants a file at each name an extract test could publish to under a
    /// private base: its first claimed-directory candidate, and the
    /// `{prefix}-{pid}.pack` file path the tests used to write directly. Returns
    /// the base plus the planted paths.
    fn plant_occupied_candidates() -> (OwnedDir, Vec<PathBuf>) {
        let base = OwnedDir::create("pokeemerald-rs-extract-test-base").unwrap();
        let planted = [ROUND_TRIP_PREFIX, DETERMINISM_PREFIX]
            .into_iter()
            .flat_map(|prefix| {
                [
                    first_candidate(base.path(), prefix),
                    base.path()
                        .join(format!("{prefix}-{}.pack", std::process::id())),
                ]
            })
            .collect::<Vec<_>>();
        for path in &planted {
            std::fs::write(path, b"unrelated pre-existing file").unwrap();
        }
        (base, planted)
    }

    fn assert_planted_files_survive(planted: &[PathBuf]) {
        for path in planted {
            assert_eq!(
                std::fs::read(path).ok().as_deref(),
                Some(&b"unrelated pre-existing file"[..]),
                "pre-existing file at {} was replaced or removed",
                path.display()
            );
        }
    }

    #[test]
    fn scratch_dir_skips_an_occupied_candidate_and_leaves_it_intact() {
        let (base, planted) = plant_occupied_candidates();
        for prefix in [ROUND_TRIP_PREFIX, DETERMINISM_PREFIX] {
            let scratch = scratch_dir(base.path(), prefix);
            assert_ne!(scratch.path(), first_candidate(base.path(), prefix));
            assert!(scratch.path().is_dir());
        }
        assert_planted_files_survive(&planted);
    }

    #[test]
    #[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
    fn ignored_extract_tests_leave_an_occupied_candidate_intact() {
        let (base, planted) = plant_occupied_candidates();
        check_full_extraction_round_trips(base.path());
        check_extraction_is_byte_identical_across_runs(base.path());
        assert_planted_files_survive(&planted);
    }

    #[test]
    fn missing_upstream_checkout_message_points_to_init_sh() {
        let err = ExtractError::MissingUpstreamCheckout(std::path::PathBuf::from("/nowhere"));
        let rendered = err.to_string();
        assert!(rendered.contains("init.sh"));
        assert!(rendered.contains("cargo xtask extract"));
    }

    #[test]
    fn oversized_jasc_palette_is_rejected_not_truncated() {
        let count = usize::from(u16::MAX) + 1;
        let text = format!("JASC-PAL\r\n0100\r\n{count}\r\n");

        let dir = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-oversized-jasc-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("oversized.pal");
        std::fs::write(&path, &text).unwrap();

        let mut writer = pack_format::PackWriter::new();
        let err =
            super::push_palette_entry(&path, "test/palette".to_owned(), &mut writer).unwrap_err();
        assert!(
            matches!(
                &err,
                ExtractError::Pal(error_path, jasc_pal::JascPalError::TooManyColors { declared, .. })
                    if error_path == &path && *declared == count
            ),
            "wrong error for a {count}-colour JASC palette: {err:?}"
        );
        assert_eq!(writer.len(), 0, "oversized palette must not be serialized");

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn zero_colour_jasc_palette_is_rejected_without_queuing_an_entry() {
        let dir = std::env::temp_dir().join(format!(
            "pokeemerald-rs-extract-zero-jasc-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("zero.pal");
        std::fs::write(&path, "JASC-PAL\r\n0100\r\n0\r\n").unwrap();

        let mut writer = pack_format::PackWriter::new();
        let err =
            super::push_palette_entry(&path, "test/palette".to_owned(), &mut writer).unwrap_err();
        assert!(
            matches!(
                &err,
                ExtractError::Pal(error_path, jasc_pal::JascPalError::NoColors)
                    if error_path == &path
            ),
            "wrong error for a zero-colour JASC palette: {err:?}"
        );
        assert_eq!(writer.len(), 0, "zero-colour palette must not be queued");

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
