use super::{
    darken_outside, highlight_rect, render_label, ItemWindow, MainMenuItem, MainMenuScene,
    MainMenuSceneError, MainMenuType, HEADER_TEXT_BG, HEADER_TEXT_FG,
};
use crate::textbox::{self, Coverage};
use assets::pack::{AssetPack, PackError};
use engine::text::Token;
use rendering::{Bgr555, Framebuffer, Rgb888};

const DARKEN_WEIGHT: u8 = 7;
const FONT_BIT_DEPTH: u8 = 2;
const FRAME_BIT_DEPTH: u8 = 4;
const FRAME_SIDE: u32 = 24;
const PALETTE_COLOUR_COUNT: u16 = 16;
const FRAME_BORDER_PALETTE_INDEX: u8 = 1;
const TRANSPARENT_FONT_INDEX: u8 = 0;
const OPAQUE_FOREGROUND_FONT_INDEX: u8 = 1;

#[test]
fn render_label_reveals_one_glyph_per_character_left_to_right() {
    let pixels = vec![0u8; (assets::fonts::SHEET_WIDTH * assets::fonts::SHEET_HEIGHT) as usize];
    let sources = super::blank_sources(&pixels);

    let glyphs = render_label("AB", &sources);
    assert_eq!(glyphs.len(), 2);
    assert_eq!(glyphs[0].x, 0);
    assert!(
        glyphs[1].x > glyphs[0].x,
        "glyphs must advance left to right"
    );
}

#[test]
fn is_pack_missing_matches_not_found_only() {
    let err = MainMenuSceneError::Pack(PackError::NotFound(std::path::PathBuf::from("x")));
    assert!(err.is_pack_missing());
    let err = MainMenuSceneError::Pack(PackError::UnknownAsset("x".into()));
    assert!(!err.is_pack_missing());
}

#[test]
fn item_labels_match_upstream_strings() {
    assert_eq!(MainMenuItem::Continue.label(), "CONTINUE");
    assert_eq!(MainMenuItem::NewGame.label(), "NEW GAME");
    assert_eq!(MainMenuItem::Option.label(), "OPTION");
}

#[test]
fn no_saved_game_items_have_the_upstream_order_and_geometry() {
    let menu = MainMenuType::NoSavedGame;
    assert_eq!(menu.items(), [MainMenuItem::NewGame, MainMenuItem::Option]);
    assert_eq!(
        menu.window(MainMenuItem::NewGame),
        Some(ItemWindow { top: 1, height: 2 })
    );
    assert_eq!(
        menu.window(MainMenuItem::Option),
        Some(ItemWindow { top: 5, height: 2 })
    );
    assert_eq!(
        menu.window(MainMenuItem::Continue),
        None,
        "there is nothing to continue in the no-save list"
    );
}

pub(super) fn window_of(menu: MainMenuType, item: MainMenuItem) -> ItemWindow {
    menu.window(item).expect("item belongs to this menu type")
}

/// `MENU_WIN_HCOORDS` is `WIN_RANGE(9, 231)` and `MENU_WIN_VCOORDS(0)` is
/// `WIN_RANGE(1, 31)` (`main_menu.c:283-284`).
#[test]
fn highlight_rect_matches_upstream_win0_coords_for_new_game() {
    assert_eq!(
        highlight_rect(window_of(MainMenuType::NoSavedGame, MainMenuItem::NewGame)),
        (9, 1, 231, 31)
    );
}

/// `MENU_WIN_VCOORDS(1)` is `WIN_RANGE(33, 63)` (`main_menu.c:284`).
#[test]
fn highlight_rect_matches_upstream_win0_coords_for_option() {
    assert_eq!(
        highlight_rect(window_of(MainMenuType::NoSavedGame, MainMenuItem::Option)),
        (9, 33, 231, 63)
    );
}

#[test]
fn selection_starts_on_new_game_and_moves_without_wrapping() {
    let mut menu = super::synthetic_scene(MainMenuType::NoSavedGame);
    assert_eq!(menu.selected(), MainMenuItem::NewGame);

    menu.move_up();
    assert_eq!(
        menu.selected(),
        MainMenuItem::NewGame,
        "DPAD_UP on the first item must not wrap"
    );

    menu.move_down();
    assert_eq!(menu.selected(), MainMenuItem::Option);

    menu.move_down();
    assert_eq!(
        menu.selected(),
        MainMenuItem::Option,
        "DPAD_DOWN on the last item must not wrap"
    );

    menu.move_up();
    assert_eq!(menu.selected(), MainMenuItem::NewGame);
}

fn darken_fixture(bright: Rgb888) -> (Framebuffer, Coverage) {
    let mut fb = Framebuffer::new();
    fb.fill(bright);
    let mut bg0 = Coverage::recording();
    textbox::fill_rect_tracked(&mut fb, &mut bg0, (0, 0), 40, 40, bright);
    (fb, bg0)
}

#[test]
fn darken_outside_leaves_the_rect_untouched_and_darkens_painted_pixels_outside_it() {
    let bright = Rgb888 {
        r: 200,
        g: 200,
        b: 200,
    };
    let (mut fb, bg0) = darken_fixture(bright);

    darken_outside(&mut fb, &bg0, (10, 10, 20, 20));

    assert_eq!(fb.pixel(10, 10), Some(bright));
    assert_eq!(fb.pixel(19, 19), Some(bright));

    let darkened = rendering::darken(bright, DARKEN_WEIGHT);
    assert_ne!(
        darkened, bright,
        "the fixture's darken weight must be visible"
    );
    assert_eq!(fb.pixel(0, 0), Some(darkened));
    assert_eq!(
        fb.pixel(20, 20),
        Some(darkened),
        "the rect's own far edge is excluded (half-open)"
    );
}

#[test]
fn darken_outside_leaves_unpainted_backdrop_pixels_alone() {
    let bright = Rgb888 {
        r: 200,
        g: 200,
        b: 200,
    };
    let (mut fb, bg0) = darken_fixture(bright);

    darken_outside(&mut fb, &bg0, (10, 10, 20, 20));

    assert_eq!(
        fb.pixel(100, 100),
        Some(bright),
        "an unpainted (transparent-BG0) pixel outside WIN0 must not darken"
    );
    assert_eq!(
        fb.pixel(45, 5),
        Some(bright),
        "an unpainted pixel level with the painted region must not darken either"
    );
}

fn blit_header_glyph_of_index(index: u8) -> Framebuffer {
    let pixels = vec![index; (assets::fonts::SHEET_WIDTH * assets::fonts::SHEET_HEIGHT) as usize];
    let sources = super::blank_sources(&pixels);

    let glyphs = render_label("A", &sources);
    assert_eq!(glyphs.len(), 1, "one character reveals exactly one glyph");
    let mut fb = Framebuffer::new();
    textbox::blit_glyphs_colored(
        &mut fb,
        &glyphs,
        (0, 0),
        (
            i32::try_from(Framebuffer::WIDTH).unwrap(),
            i32::try_from(Framebuffer::HEIGHT).unwrap(),
        ),
        &super::HEADER_GLYPH_COLORS,
    );
    fb
}

#[test]
fn header_glyph_colors_map_each_font_index_to_the_upstream_patched_palette() {
    const BACKGROUND_INDEX: u8 = 0;
    const FOREGROUND_INDEX: u8 = 1;
    const SHADOW_INDEX: u8 = 2;
    const BOX_INDEX: u8 = 3;

    let fg = Bgr555::from_channels(12, 12, 12).to_rgb888();
    let shadow = Bgr555::from_channels(26, 26, 25).to_rgb888();
    assert_ne!(fg, shadow, "the two literals must be distinguishable");

    let fb = blit_header_glyph_of_index(FOREGROUND_INDEX);
    assert_eq!(fb.pixel(0, 0), Some(fg));
    assert_eq!(fb.pixel(5, 5), Some(fg));

    let fb = blit_header_glyph_of_index(SHADOW_INDEX);
    assert_eq!(fb.pixel(0, 0), Some(shadow));
    assert_eq!(fb.pixel(5, 5), Some(shadow));

    for transparent_index in [BACKGROUND_INDEX, BOX_INDEX] {
        let fb = blit_header_glyph_of_index(transparent_index);
        assert!(
            fb.pixels().iter().all(|&p| p == Rgb888::BLACK),
            "font index {transparent_index} must paint nothing"
        );
    }

    assert_eq!(
        HEADER_TEXT_BG,
        Bgr555::from_channels(31, 31, 31).to_rgb888()
    );
}

fn synthetic_main_menu_pack_bytes(font_index: u8) -> Vec<u8> {
    use crate::pack_test_support::{image_entry, palette_entry_with_color};

    crate::pack_test_support::pack_bytes_with_fonts(vec![
        image_entry(
            "text-window/image/1",
            FRAME_SIDE,
            FRAME_SIDE,
            FRAME_BIT_DEPTH,
            FRAME_BORDER_PALETTE_INDEX,
        ),
        palette_entry_with_color(
            "text-window/palette/1",
            PALETTE_COLOUR_COUNT,
            FRAME_BORDER_PALETTE_INDEX,
            Bgr555::from_channels(0, 31, 0),
        ),
        image_entry(
            "text-window/image/6",
            FRAME_SIDE,
            FRAME_SIDE,
            FRAME_BIT_DEPTH,
            FRAME_BORDER_PALETTE_INDEX,
        ),
        palette_entry_with_color(
            "text-window/palette/6",
            PALETTE_COLOUR_COUNT,
            FRAME_BORDER_PALETTE_INDEX,
            Bgr555::from_channels(31, 0, 0),
        ),
        image_entry(
            "font/normal/glyphs",
            assets::fonts::SHEET_WIDTH,
            assets::fonts::SHEET_HEIGHT,
            FONT_BIT_DEPTH,
            font_index,
        ),
        palette_entry_with_color(
            "interface/palette/main_menu_bg",
            PALETTE_COLOUR_COUNT,
            0,
            Bgr555::from_channels(4, 4, 16),
        ),
    ])
}

use crate::pack_test_support::ScratchClaim as TempPackGuard;

fn load_synthetic_scene() -> MainMenuScene {
    load_synthetic_scene_with_font(TRANSPARENT_FONT_INDEX)
}

pub(super) fn load_synthetic_scene_of(menu_type: MainMenuType) -> MainMenuScene {
    load_synthetic_scene_inner(TRANSPARENT_FONT_INDEX, menu_type, super::FRAME_ID)
}

pub(super) fn load_synthetic_scene_of_with_window_frame(
    menu_type: MainMenuType,
    window_frame: u8,
) -> MainMenuScene {
    load_synthetic_scene_inner(TRANSPARENT_FONT_INDEX, menu_type, window_frame)
}

pub(super) fn load_synthetic_scene_with_summary(
    font_index: u8,
    menu_type: MainMenuType,
    summary: Option<&super::SaveSummary>,
) -> MainMenuScene {
    let temp_pack = claim_synthetic_pack(font_index, super::FRAME_ID);
    let pack = AssetPack::load(temp_pack.path()).unwrap();
    MainMenuScene::from_pack_with_summary(&pack, menu_type, super::FRAME_ID, summary).unwrap()
}

fn load_synthetic_scene_with_font(font_index: u8) -> MainMenuScene {
    load_synthetic_scene_inner(font_index, MainMenuType::NoSavedGame, super::FRAME_ID)
}

fn synthetic_pack_path(font_index: u8, window_frame: u8) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "pokeemerald-rs-main-menu-test-{}-{:?}-{font_index}-{window_frame}.pack",
        std::process::id(),
        std::thread::current().id()
    ))
}

fn claim_synthetic_pack(font_index: u8, window_frame: u8) -> TempPackGuard {
    TempPackGuard::claim_with(
        synthetic_pack_path(font_index, window_frame),
        synthetic_main_menu_pack_bytes(font_index),
    )
}

fn load_synthetic_scene_inner(
    font_index: u8,
    menu_type: MainMenuType,
    window_frame: u8,
) -> MainMenuScene {
    let temp_pack = claim_synthetic_pack(font_index, window_frame);
    let pack = AssetPack::load(temp_pack.path()).unwrap();
    MainMenuScene::from_pack_with_window_frame(&pack, menu_type, window_frame).unwrap()
}

#[test]
fn the_label_printer_carries_every_font_the_pack_provides() {
    let temp_pack = claim_synthetic_pack(TRANSPARENT_FONT_INDEX, super::FRAME_ID);
    let pack = AssetPack::load(temp_pack.path()).unwrap();
    let sources = super::load_sources(&pack).unwrap();
    let printer = super::label_printer(vec![Token::End], &sources);
    crate::pack_test_support::assert_carries_every_font(&printer);
    assert_eq!(printer.selected_font(), assets::fonts::FontId::Normal);
}

#[test]
fn a_pack_missing_an_alternate_font_sheet_is_refused() {
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-main-menu-missing-font-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ));
    let bytes = crate::pack_test_support::pack_bytes(vec![crate::pack_test_support::image_entry(
        "font/normal/glyphs",
        assets::fonts::SHEET_WIDTH,
        assets::fonts::SHEET_HEIGHT,
        FONT_BIT_DEPTH,
        0,
    )]);
    let temp_pack = TempPackGuard::claim_with(path, &bytes);
    let pack = AssetPack::load(temp_pack.path()).unwrap();
    let err = super::load_sources(&pack).unwrap_err();
    assert!(
        matches!(&err, MainMenuSceneError::Pack(PackError::UnknownAsset(id)) if id == "font/small/glyphs"),
        "unexpected error: {err}"
    );
}

fn unwind_pack_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "pokeemerald-rs-main-menu-unwind-test-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ))
}

fn claim_unwind_pack() -> TempPackGuard {
    TempPackGuard::claim_with(
        unwind_pack_path(),
        synthetic_main_menu_pack_bytes(TRANSPARENT_FONT_INDEX),
    )
}

#[test]
fn temp_pack_cleanup_is_unwind_safe() {
    const DELIBERATE: &str = "deliberate panic to exercise temporary pack cleanup";

    // Setup runs outside the unwind catch so a fixture failure fails the test
    // instead of being mistaken for the deliberate panic.
    let temp_pack = claim_unwind_pack();
    let path = temp_pack.path().to_path_buf();
    assert!(path.exists(), "the scratch pack must exist while in scope");

    let result = std::panic::catch_unwind(move || {
        let _temp_pack = temp_pack;
        panic!("deliberate panic to exercise temporary pack cleanup");
    });

    let payload = result.expect_err("the deliberate panic must be observed");
    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some(DELIBERATE),
        "the unwind must come from the deliberate panic"
    );
    assert!(!path.exists(), "temporary pack must be removed on unwind");
}

/// A symlink or an occupied file planted at a main-menu scratch pack's
/// predictable path must be refused and left intact, never written through,
/// truncated, or unlinked.
#[test]
fn the_main_menu_scratch_packs_never_write_through_a_planted_entry() {
    let font_index = TRANSPARENT_FONT_INDEX;
    let expected = synthetic_main_menu_pack_bytes(font_index);
    crate::pack_test_support::assert_scratch_claim_is_exclusive(
        &synthetic_pack_path(font_index, super::FRAME_ID),
        &expected,
        || claim_synthetic_pack(font_index, super::FRAME_ID),
    );
    crate::pack_test_support::assert_scratch_claim_is_exclusive(
        &unwind_pack_path(),
        &expected,
        claim_unwind_pack,
    );
}

#[test]
fn compose_leaves_the_backdrop_bright_and_darkens_unselected_bg0_pixels() {
    let scene = load_synthetic_scene();
    let fb = scene.compose();

    let extracted_backdrop_color = Bgr555::from_channels(4, 4, 16).to_rgb888();
    let uncovered_backdrop = fb.pixel(5, 130);
    assert_eq!(uncovered_backdrop, Some(extracted_backdrop_color));
    assert_ne!(
        uncovered_backdrop,
        Some(rendering::darken(extracted_backdrop_color, DARKEN_WEIGHT)),
        "the backdrop is not a blend first target and must never darken"
    );

    let unselected_option_content = fb.pixel(18, 42);
    assert_eq!(
        unselected_option_content,
        Some(rendering::darken(HEADER_TEXT_BG, DARKEN_WEIGHT)),
        "BG0's own pixels outside WIN0 are the first target and must darken"
    );
}

#[test]
fn compose_keeps_the_selected_items_header_background_bright() {
    let scene = load_synthetic_scene();
    let fb = scene.compose();

    let selected_new_game_content = fb.pixel(18, 10);
    assert_eq!(selected_new_game_content, Some(HEADER_TEXT_BG));
}

#[test]
fn compose_from_synthetic_pack_darkens_the_unselected_items_content() {
    let scene = load_synthetic_scene();
    let fb = scene.compose();

    let unselected_option_content = fb.pixel(18, 42);
    let darkened_header_background = rendering::darken(HEADER_TEXT_BG, DARKEN_WEIGHT);
    assert_eq!(unselected_option_content, Some(darkened_header_background));
}

#[test]
fn compose_from_synthetic_pack_draws_the_border_from_the_extracted_frame_palette() {
    let scene = load_synthetic_scene();
    let fb = scene.compose();

    let extracted_frame_color = Bgr555::from_channels(0, 31, 0).to_rgb888();
    let selected_new_game_border = fb.pixel(10, 2);
    assert_eq!(selected_new_game_border, Some(extracted_frame_color));

    let unselected_option_border = fb.pixel(10, 34);
    assert_eq!(
        unselected_option_border,
        Some(rendering::darken(extracted_frame_color, DARKEN_WEIGHT))
    );
}

#[test]
fn compose_with_opaque_font_darkens_the_unselected_items_label_glyphs() {
    let scene = load_synthetic_scene_with_font(OPAQUE_FOREGROUND_FONT_INDEX);
    let fb = scene.compose();

    let selected_new_game_label = fb.pixel(17, 11);
    assert_eq!(selected_new_game_label, Some(HEADER_TEXT_FG));

    let unselected_option_label = fb.pixel(17, 43);
    assert_eq!(
        unselected_option_label,
        Some(rendering::darken(HEADER_TEXT_FG, DARKEN_WEIGHT)),
        "an unselected item's label glyphs must darken with its window"
    );
}

#[test]
fn compose_with_opaque_font_keeps_the_1px_text_origin_offset_and_clips_to_the_content_rect() {
    let scene = load_synthetic_scene_with_font(OPAQUE_FOREGROUND_FONT_INDEX);
    let fb = scene.compose();

    let new_game_content_above_text = fb.pixel(17, 8);
    assert_eq!(
        new_game_content_above_text,
        Some(HEADER_TEXT_BG),
        "the content rect's own top row is above the y=1 text origin"
    );
    let new_game_first_glyph_row = fb.pixel(17, 9);
    assert_eq!(
        new_game_first_glyph_row,
        Some(HEADER_TEXT_FG),
        "the first glyph row starts exactly at the y=1 text origin"
    );

    let new_game_last_content_row = fb.pixel(17, 23);
    assert_eq!(
        new_game_last_content_row,
        Some(HEADER_TEXT_FG),
        "the last content row is still glyph-reachable"
    );
    let extracted_frame_color = Bgr555::from_channels(0, 31, 0).to_rgb888();
    let new_game_border_below_content = fb.pixel(17, 24);
    assert_eq!(
        new_game_border_below_content,
        Some(extracted_frame_color),
        "the border row below the content rect must never take glyph pixels"
    );
}

#[test]
fn compose_from_synthetic_pack_is_deterministic_and_selection_changes_the_frame() {
    let mut scene = load_synthetic_scene();

    let first = scene.compose();
    let second = scene.compose();
    assert_eq!(
        first.pixels(),
        second.pixels(),
        "composing the same selection twice must be deterministic"
    );

    scene.move_down();
    let after_move = scene.compose();
    assert_ne!(
        first.pixels(),
        after_move.pixels(),
        "moving the selection must change the composed highlight"
    );
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn checkout_pack_composes_the_continue_summary_in_the_gender_colour() {
    let pack = AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let compose_named = |name: &[u8; PLAYER_NAME_LEN]| {
        let summary = super::SaveSummary::from_save(
            &engine::save::SaveBlock1::default(),
            &engine::save::SaveBlock2 {
                player_name: *name,
                ..Default::default()
            },
        );
        let frame = MainMenuScene::from_pack_with_summary(
            &pack,
            MainMenuType::SavedGame,
            super::FRAME_ID,
            Some(&summary),
        )
        .expect("run `cargo xtask extract` first")
        .compose();
        (summary, frame)
    };

    let fixture_name = gen3_player_name("RUSTY");
    assert_decodes_to_rusty(fixture_name);
    let (summary, with_summary) = compose_named(&fixture_name);
    let (_, nameless) = compose_named(&gen3_player_name(""));
    let (_, other_name) = compose_named(&gen3_player_name("ASH"));
    let without = MainMenuScene::from_pack(&pack, MainMenuType::SavedGame)
        .expect("run `cargo xtask extract` first")
        .compose();

    let info_pixels = with_summary
        .pixels()
        .iter()
        .filter(|&&p| p == summary.text_color())
        .count();
    assert!(
        info_pixels > 0,
        "the summary must paint in the male text colour"
    );
    assert_ne!(with_summary.pixels(), without.pixels());
    assert!(
        with_summary.pixels() != nameless.pixels(),
        "the player name must render: a nameless summary must look different"
    );
    assert!(
        with_summary.pixels() != other_name.pixels(),
        "the rendered name must follow the saved name"
    );
}

const PLAYER_NAME_LEN: usize = 8;

fn gen3_player_name(name: &str) -> [u8; PLAYER_NAME_LEN] {
    let mut player_name = [engine::text::EOS; PLAYER_NAME_LEN];
    let encoded = engine::text::encode_str(name).unwrap();
    player_name[..encoded.len()].copy_from_slice(&encoded);
    player_name
}

fn assert_decodes_to_rusty(player_name: [u8; PLAYER_NAME_LEN]) {
    assert_eq!(
        engine::text::decode_to_string(&player_name).ok().as_deref(),
        Some("RUSTY"),
        "the fixture's player_name must be Gen-3 encoded so the intended name renders"
    );
}

#[test]
fn the_summary_fixture_name_is_gen3_encoded_rusty() {
    assert_decodes_to_rusty(gen3_player_name("RUSTY"));
    let ascii: [u8; PLAYER_NAME_LEN] = *b"RUSTY\xFF\xFF\xFF";
    assert_ne!(
        engine::text::decode_to_string(&ascii).ok().as_deref(),
        Some("RUSTY"),
        "ASCII bytes are not the Gen-3 encoding of the name"
    );
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn checkout_pack_composes_non_blank_deterministic_frames_for_both_selection_states() {
    let pack = AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let mut scene = MainMenuScene::from_pack(&pack, MainMenuType::NoSavedGame)
        .expect("run `cargo xtask extract` first");

    let new_game_first = scene.compose();
    let new_game_second = scene.compose();
    assert_eq!(
        new_game_first.pixels(),
        new_game_second.pixels(),
        "composing the same selection twice must be deterministic"
    );
    assert!(
        new_game_first.pixels().iter().any(|&p| p != Rgb888::BLACK),
        "the NEW GAME frame must be non-blank"
    );

    scene.move_down();
    assert_eq!(scene.selected(), MainMenuItem::Option);
    let option_first = scene.compose();
    let option_second = scene.compose();
    assert_eq!(
        option_first.pixels(),
        option_second.pixels(),
        "composing the OPTION selection twice must be deterministic"
    );
    assert!(
        option_first.pixels().iter().any(|&p| p != Rgb888::BLACK),
        "the OPTION frame must be non-blank"
    );

    assert_ne!(
        new_game_first.pixels(),
        option_first.pixels(),
        "the two selection states must render a different highlight"
    );

    scene.move_down();
    assert_eq!(
        scene.selected(),
        MainMenuItem::Option,
        "DPAD_DOWN on the last item must not wrap"
    );
    scene.move_up();
    assert_eq!(scene.selected(), MainMenuItem::NewGame);
    scene.move_up();
    assert_eq!(
        scene.selected(),
        MainMenuItem::NewGame,
        "DPAD_UP on the first item must not wrap"
    );
}

#[test]
fn compose_with_palette_fades_source_colors_before_the_highlight_darkening() {
    use rendering::{NormalPaletteFade, PaletteFadeTarget};

    // Independent 5-bit black fade of white at coefficient 8: 31 + (-31 * 8 >> 4)
    // = 15, expanded to 123.
    let faded_white = rgb(123, 123, 123);

    let scene = load_synthetic_scene();
    let mut fade = NormalPaletteFade::begin(PaletteFadeTarget::Black);
    while fade.bg_blend().coefficient() < 8 {
        fade.update();
    }
    let fb = scene.compose_with_palette(fade.palette_stage());

    assert_eq!(fb.pixel(18, 10), Some(faded_white), "selected header");
    let unselected = fb.pixel(18, 42);
    assert_eq!(
        unselected,
        Some(rendering::darken(faded_white, DARKEN_WEIGHT)),
        "the fade runs before the darkening"
    );
    let darkened_then_faded = {
        let d = rendering::darken(HEADER_TEXT_BG, DARKEN_WEIGHT);
        let fade5 = |c: u8| {
            let c5 = i32::from(c >> 3);
            let f = c5 + ((-c5 * 8) >> 4);
            u8::try_from((f << 3) | (f >> 2)).unwrap()
        };
        rgb(fade5(d.r), fade5(d.g), fade5(d.b))
    };
    assert_ne!(unselected, Some(darkened_then_faded));

    let backdrop = Bgr555::from_channels(4, 4, 16).to_rgb888();
    let faded_backdrop = |c: u8| {
        let c5 = i32::from(c >> 3);
        let f = c5 + ((-c5 * 8) >> 4);
        u8::try_from((f << 3) | (f >> 2)).unwrap()
    };
    assert_eq!(
        fb.pixel(5, 130),
        Some(rgb(
            faded_backdrop(backdrop.r),
            faded_backdrop(backdrop.g),
            faded_backdrop(backdrop.b)
        ))
    );

    let unchanged = scene.compose_with_palette(rendering::PaletteStage::default());
    assert_eq!(unchanged.pixels(), scene.compose().pixels());
}

fn rgb(r: u8, g: u8, b: u8) -> Rgb888 {
    Rgb888 { r, g, b }
}
