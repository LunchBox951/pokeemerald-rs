use assets::fonts::{
    FontId, FontImageRef, GlyphSources, OwnedFontGlyphSheet, OwnedGlyphSources, GLYPH_COUNT,
    SHEET_HEIGHT, SHEET_WIDTH,
};
use assets::pack::{AssetPack, ImageRef};
use engine::text::render::{Printer, PrinterInput, TextSpeed, TickEvent};
use engine::text::Token;
use pack_format::PackEntry;
use rendering::{Bgr555, Rgb888};

use super::{IntroScene, IntroStatus, TraversalRun, NUM_PAGES};
use crate::new_game::{NewGameOptions, DEFAULT_PLAYER_NAME};
use crate::pack_test_support::{
    intro_speech_entry, intro_speech_entry_from, intro_speech_table_bytes,
    invented_intro_speech_streams,
};
use crate::textbox::{FrameAssets, WindowOp, STANDARD_BOX_SCREEN_ORIGIN, STANDARD_PRINTER_ORIGIN};

const NO_INPUT: PrinterInput = PrinterInput::none();

const PRESS_A: PrinterInput = PrinterInput {
    a_pressed: true,
    b_pressed: false,
    a_held: false,
    b_held: false,
};

const PRESS_B: PrinterInput = PrinterInput {
    a_pressed: false,
    b_pressed: true,
    a_held: false,
    b_held: false,
};

const APP_A_PRESS: PrinterInput = PrinterInput {
    a_pressed: true,
    b_pressed: false,
    a_held: true,
    b_held: false,
};

const TRANSPARENT_PALETTE_INDEX: u8 = 0;
const DARK_GREY_GLYPH_PALETTE_INDEX: u8 = 1;
const SHADOW_GLYPH_PALETTE_INDEX: u8 = 2;
// The message-box palette indices upstream selects for glyph foreground and
// shadow (`pokeemerald/src/menu.c:191-201`); mirrors
// `textbox::MESSAGE_BOX_FOREGROUND_PALETTE_INDEX`/`..._SHADOW_...`.
const MESSAGE_BOX_FOREGROUND_PALETTE_INDEX: u8 = 2;
const MESSAGE_BOX_SHADOW_PALETTE_INDEX: u8 = 3;
const FONT_BIT_DEPTH: u8 = 2;
const MESSAGE_BOX_WIDTH: u32 = 56;
const MESSAGE_BOX_HEIGHT: u32 = 16;
const MESSAGE_BOX_BIT_DEPTH: u8 = 4;
const MESSAGE_BOX_PALETTE_COLOUR_COUNT: u16 = 16;
const SOLID_FRAME_PALETTE_INDEX: u8 = 1;
const TILE_SIDE: i32 = 8;
const NORMAL_A_ADVANCE_WIDTH: i32 = 6;
const GLYPH_INTERIOR_OFFSET: i32 = 4;
const MESSAGE_BOX_INTERIOR_OFFSET: i32 = 4;
const BACKDROP_PROBE: usize = 2;
const FRAMEBUFFER_WIDTH: usize = 240;
const FRAMEBUFFER_HEIGHT: usize = 160;
const EXPECTED_GLYPH_COUNT: usize = 512;
const MAX_FIRST_PROMPT_TICKS: usize = 200;
const MAX_INTRO_TICKS: usize = 5_000;
const MAX_FIRST_PAGE_TICKS: usize = 500;
const MINIMUM_GLYPHS_BEFORE_CLEAR: usize = 5;
const MAX_TRAVERSAL_TICKS: usize = 20_000;
const REAL_PACK_COMPOSITION_TICKS: usize = 5;
const MINIMUM_REAL_PACK_GLYPHS: usize = 2;

fn transparent_glyph_sheet_pixels() -> Vec<u8> {
    vec![TRANSPARENT_PALETTE_INDEX; (SHEET_WIDTH * SHEET_HEIGHT) as usize]
}

fn dark_grey_glyph_sheet_pixels() -> Vec<u8> {
    vec![DARK_GREY_GLYPH_PALETTE_INDEX; (SHEET_WIDTH * SHEET_HEIGHT) as usize]
}

fn transparent_message_box() -> FrameAssets {
    let mut palette = vec![Rgb888::BLACK; usize::from(MESSAGE_BOX_PALETTE_COLOUR_COUNT)];
    palette[usize::from(MESSAGE_BOX_FOREGROUND_PALETTE_INDEX)] = DARK_GREY_GLYPH_COLOR;
    palette[usize::from(MESSAGE_BOX_SHADOW_PALETTE_INDEX)] = SHADOW_GLYPH_COLOR;
    FrameAssets {
        pixels: vec![TRANSPARENT_PALETTE_INDEX; (MESSAGE_BOX_WIDTH * MESSAGE_BOX_HEIGHT) as usize],
        width: MESSAGE_BOX_WIDTH,
        height: MESSAGE_BOX_HEIGHT,
        palette,
    }
}

fn solid_red_message_box() -> FrameAssets {
    let mut palette = vec![Rgb888::BLACK; usize::from(MESSAGE_BOX_PALETTE_COLOUR_COUNT)];
    palette[usize::from(SOLID_FRAME_PALETTE_INDEX)] = SOLID_FRAME_COLOR;
    palette[usize::from(MESSAGE_BOX_FOREGROUND_PALETTE_INDEX)] = DARK_GREY_GLYPH_COLOR;
    palette[usize::from(MESSAGE_BOX_SHADOW_PALETTE_INDEX)] = SHADOW_GLYPH_COLOR;
    FrameAssets {
        pixels: vec![SOLID_FRAME_PALETTE_INDEX; (MESSAGE_BOX_WIDTH * MESSAGE_BOX_HEIGHT) as usize],
        width: MESSAGE_BOX_WIDTH,
        height: MESSAGE_BOX_HEIGHT,
        palette,
    }
}

const SOLID_FRAME_COLOR: Rgb888 = Rgb888 {
    r: 200,
    g: 40,
    b: 40,
};

const DARK_GREY_GLYPH_COLOR: Rgb888 = Rgb888 {
    r: 24,
    g: 24,
    b: 24,
};

const SHADOW_GLYPH_COLOR: Rgb888 = Rgb888 {
    r: 160,
    g: 160,
    b: 160,
};

/// Every font's sheet over the same `pixels`, each under its own [`FontId`].
fn synthetic_sources(pixels: &[u8]) -> OwnedGlyphSources {
    let image = ImageRef {
        width: SHEET_WIDTH,
        height: SHEET_HEIGHT,
        bit_depth: FONT_BIT_DEPTH,
        pixels,
    };
    GlyphSources::try_from_fn(|font| {
        OwnedFontGlyphSheet::new(FontImageRef::new_for_tests(font, image))
    })
    .unwrap()
}

/// The invented messages, adapted as the scene adapts a real pack's.
pub(super) fn invented_pages() -> [Vec<Token>; NUM_PAGES] {
    let bytes = intro_speech_table_bytes(&invented_intro_speech_streams());
    let table = assets::pack::IntroSpeechTable::decode(&bytes).unwrap();
    super::speech::pages(&table, DEFAULT_PLAYER_NAME).unwrap()
}

fn synthetic_scene(pixels: &[u8], speed: TextSpeed) -> IntroScene {
    IntroScene::new(
        synthetic_sources(pixels),
        transparent_message_box(),
        crate::textbox::test_keypad_icons(&[]),
        crate::textbox::test_blank_down_arrow(),
        speed,
        NewGameOptions::DEFAULT,
        invented_pages(),
    )
}

#[test]
fn starts_on_the_first_page_not_finished() {
    let pixels = transparent_glyph_sheet_pixels();
    let scene = synthetic_scene(&pixels, TextSpeed::Mid);
    assert_eq!(scene.page_index(), 0);
    assert!(!scene.is_finished());
    assert_eq!(scene.revealed_glyph_count(), 0);
}

#[test]
fn a_glyph_reveals_on_the_first_tick_at_instant_speed() {
    let pixels = transparent_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
    let status = scene.tick(NO_INPUT);
    assert_eq!(status, IntroStatus::Continue);
    assert_eq!(
        scene.revealed_glyph_count(),
        1,
        "the first glyph of page 0 reveals on frame 0"
    );
}

#[test]
fn b_mid_speech_does_not_finish_the_intro() {
    let pixels = transparent_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Mid);
    for _ in 0..5 {
        scene.tick(NO_INPUT);
    }
    assert!(!scene.is_finished());

    let status = scene.tick(PRESS_B);
    assert_eq!(
        status,
        IntroStatus::Continue,
        "B mid-speech must not finish the intro"
    );
    assert!(!scene.is_finished());
    assert_eq!(
        scene.page_index(),
        0,
        "B mid-speech must not skip to a later page either"
    );
}

fn reveal_until_the_first_prompt_wait(scene: &mut IntroScene) -> usize {
    let mut previous_glyph_count = scene.revealed_glyph_count();
    for _ in 0..MAX_FIRST_PROMPT_TICKS {
        scene.tick(NO_INPUT);
        let glyph_count = scene.revealed_glyph_count();
        if glyph_count == previous_glyph_count {
            return glyph_count;
        }
        previous_glyph_count = glyph_count;
    }
    panic!("the first prompt wait was not reached");
}

#[test]
fn b_advances_a_prompt_clear_exactly_like_a_does() {
    let pixels = transparent_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);

    let glyphs_before_clear = reveal_until_the_first_prompt_wait(&mut scene);
    assert!(
        glyphs_before_clear > 0,
        "page 0 must have revealed something first"
    );

    let status = scene.tick(PRESS_B);
    assert_eq!(status, IntroStatus::Continue);
    assert_eq!(
        scene.revealed_glyph_count(),
        0,
        "B must clear the accumulator exactly like A does"
    );
}

#[test]
fn once_finished_every_further_tick_stays_finished() {
    let mut scene = super::synthetic_finished_scene();
    assert!(scene.is_finished());
    for _ in 0..5 {
        assert_eq!(scene.tick(PRESS_A), IntroStatus::Finished);
        assert!(scene.is_finished());
    }
}

#[test]
fn confirming_every_frame_advances_through_every_page_to_the_overworld_handoff() {
    let pixels = transparent_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);

    let mut seen_pages = std::collections::BTreeSet::new();
    seen_pages.insert(scene.page_index());
    let mut status = IntroStatus::Continue;
    for _ in 0..MAX_INTRO_TICKS {
        status = scene.tick(PRESS_A);
        seen_pages.insert(scene.page_index());
        if status == IntroStatus::Finished {
            break;
        }
    }

    assert_eq!(status, IntroStatus::Finished);
    assert!(scene.is_finished());
    assert_eq!(scene.page_index(), NUM_PAGES - 1);
    assert_eq!(seen_pages, (0..NUM_PAGES).collect());
}

#[test]
fn a_page_break_clears_the_revealed_glyph_accumulator() {
    let pixels = transparent_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);

    let mut max_revealed_glyphs = 0usize;
    let mut glyph_count_decreased = false;
    for _ in 0..MAX_FIRST_PAGE_TICKS {
        scene.tick(PRESS_A);
        if scene.is_finished() {
            break;
        }
        max_revealed_glyphs = max_revealed_glyphs.max(scene.revealed_glyph_count());
        if max_revealed_glyphs > MINIMUM_GLYPHS_BEFORE_CLEAR
            && scene.revealed_glyph_count() < max_revealed_glyphs
        {
            glyph_count_decreased = true;
            break;
        }
    }
    assert!(
        glyph_count_decreased,
        "expected the glyph accumulator to shrink after a page clear"
    );
}

#[test]
fn fill_window_drops_stale_glyphs_but_keeps_the_glyph_printed_after_it() {
    let pixels = transparent_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
    // `0x0F` is `EXT_CTRL_CODE_FILL_WINDOW` (`pokeemerald/src/text.c`
    // `:1052-1056`), zero arguments per `charmap.txt:427`. `tests` is a
    // descendant of `intro`, so it can restart the scene's own printer
    // directly with a controlled token stream instead of the real speech.
    scene.printer.restart(vec![
        Token::Char('A'),
        Token::Char('B'),
        Token::ExtCtrl {
            sub: 0x0F,
            args: vec![],
        },
        Token::Char('C'),
        Token::End,
    ]);

    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
    assert_eq!(
        scene.revealed_glyph_count(),
        2,
        "both glyphs printed before FILL_WINDOW should be on screen"
    );

    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
    assert_eq!(
        scene.revealed_glyph_count(),
        1,
        "FILL_WINDOW must drop the stale glyphs, but not the one printed after it \
         in the same tick"
    );
    let WindowOp::Glyph(only_glyph) = &scene.ops[0] else {
        panic!("expected the surviving op to be a glyph")
    };
    assert_eq!(
        (only_glyph.x, only_glyph.y),
        STANDARD_PRINTER_ORIGIN,
        "the surviving glyph must be placed at the reset cursor, not the stale one"
    );
}

/// A scene printing `{SHIFT_DOWN shift_down}A\l` and then a long pause, so the
/// scroll's 16 pixels finish before the page ends.
fn scene_with_a_shifted_glyph_then_scroll(shift_down: u8) -> IntroScene {
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
    scene.printer.restart(vec![
        Token::ExtCtrl {
            sub: 0x0E,
            args: vec![shift_down],
        },
        Token::Char('A'),
        Token::PromptScroll,
        Token::ExtCtrl {
            sub: 0x08,
            args: vec![u8::MAX],
        },
        Token::End,
    ]);
    scene
}

/// Reveals the glyph, answers the scroll prompt, and lets the scroll run out.
fn scroll_past_the_prompt(scene: &mut IntroScene) {
    const FRAMES_AFTER_THE_ANSWER: usize = 8;
    scene.tick(NO_INPUT);
    scene.tick(NO_INPUT);
    scene.tick(PRESS_A);
    for _ in 0..FRAMES_AFTER_THE_ANSWER {
        scene.tick(NO_INPUT);
    }
}

/// The glyph-wide strip of the speech window's content, one colour per window
/// row.
fn glyph_column_rows(scene: &IntroScene) -> Vec<Vec<Option<Rgb888>>> {
    let fb = scene.compose();
    (0..crate::textbox::STANDARD_BOX_CONTENT_SIZE_PX.1)
        .map(|row| {
            (0..i32::try_from(assets::fonts::GLYPH_SIZE).unwrap())
                .map(|column| {
                    let (x, y) = box_pixel((column, row));
                    fb.pixel(x, y)
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_glyph_clipped_below_the_window_stays_hidden_after_a_scroll() {
    let blank = synthetic_scene(&transparent_glyph_sheet_pixels(), TextSpeed::Instant);
    let background = glyph_column_rows(&blank);
    // A lands at window y = 32, wholly below the 32-pixel window.
    let mut scene = scene_with_a_shifted_glyph_then_scroll(31);
    scene.tick(NO_INPUT);
    assert_eq!(glyph_column_rows(&scene), background, "before scroll");

    scroll_past_the_prompt(&mut scene);

    assert_eq!(glyph_column_rows(&scene), background, "after scroll");
}

#[test]
fn a_glyph_straddling_the_bottom_edge_keeps_only_its_revealed_rows_after_a_scroll() {
    const LAST_WINDOW_ROW: usize = 31;
    const SCROLL_PX: usize = 16;
    let blank = synthetic_scene(&transparent_glyph_sheet_pixels(), TextSpeed::Instant);
    let background = glyph_column_rows(&blank);
    // A lands at window y = 31: only its top row is inside the window.
    let mut scene = scene_with_a_shifted_glyph_then_scroll(30);
    scene.tick(NO_INPUT);
    let before = glyph_column_rows(&scene);
    assert_ne!(before[LAST_WINDOW_ROW], background[LAST_WINDOW_ROW]);
    for (row, pixels) in before.iter().enumerate().take(LAST_WINDOW_ROW) {
        assert_eq!(pixels, &background[row], "before scroll row {row}");
    }

    // Answering the prompt erases the arrow's 8-pixel-wide rectangle at the
    // cursor first (`TextPrinterClearDownArrow`, `text.c:838-849`), which
    // overlaps the part of this synthetic glyph drawn past its advance.
    let arrow_left = usize::try_from(scene.printer.cursor().0).unwrap();
    let mut moved_row = before[LAST_WINDOW_ROW].clone();
    for (column, pixel) in moved_row.iter_mut().enumerate().skip(arrow_left).take(8) {
        *pixel = background[LAST_WINDOW_ROW - SCROLL_PX][column];
    }
    assert_ne!(moved_row, background[LAST_WINDOW_ROW - SCROLL_PX]);

    scroll_past_the_prompt(&mut scene);

    // The scroll moved the revealed row up; rows clipped at reveal never come
    // back.
    let after = glyph_column_rows(&scene);
    for (row, pixels) in after.iter().enumerate() {
        let expected = if row == LAST_WINDOW_ROW - SCROLL_PX {
            &moved_row
        } else {
            &background[row]
        };
        assert_eq!(pixels, expected, "after scroll row {row}");
    }
}

/// Upstream's message printer starts at window-local (0, 1)
/// (`pokeemerald/src/menu.c:169-180`) in a window at tilemap (2, 15)
/// (`pokeemerald/src/main_menu.c` `sNewGameBirchSpeechTextWindows`), so the
/// first glyph's top-left lands at screen pixel (16, 121). The numbers are
/// literals so this fails if the shared origin constants drift together.
#[test]
fn the_first_speech_glyph_starts_at_the_upstream_screen_position() {
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
    scene.tick(NO_INPUT);

    let WindowOp::Glyph(glyph) = &scene.ops[0] else {
        panic!("expected the first op to be a glyph")
    };
    assert_eq!((glyph.x, glyph.y), (0, 1));
    assert_eq!(
        (
            STANDARD_BOX_SCREEN_ORIGIN.0 + glyph.x,
            STANDARD_BOX_SCREEN_ORIGIN.1 + glyph.y
        ),
        (16, 121)
    );
}

#[test]
fn compose_returns_native_dimensions_and_paints_the_first_revealed_glyph() {
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
    scene.tick(NO_INPUT);
    assert_eq!(scene.revealed_glyph_count(), 1);

    let fb = scene.compose();
    assert_eq!(fb.width(), FRAMEBUFFER_WIDTH);
    assert_eq!(fb.height(), FRAMEBUFFER_HEIGHT);

    let (glyph_x, glyph_y) = first_glyph_interior_position();
    assert_eq!(fb.pixel(glyph_x, glyph_y), Some(DARK_GREY_GLYPH_COLOR));
}

#[test]
fn compose_draws_the_dialogue_box_border_even_before_any_glyph_reveals() {
    let pixels = transparent_glyph_sheet_pixels();
    let scene = IntroScene::new(
        synthetic_sources(&pixels),
        solid_red_message_box(),
        crate::textbox::test_keypad_icons(&[]),
        crate::textbox::test_blank_down_arrow(),
        TextSpeed::Mid,
        NewGameOptions::DEFAULT,
        invented_pages(),
    );

    let fb = scene.compose();
    assert_eq!(fb.width(), FRAMEBUFFER_WIDTH);
    assert_eq!(fb.height(), FRAMEBUFFER_HEIGHT);

    let top_border_x = usize::try_from(STANDARD_BOX_SCREEN_ORIGIN.0).unwrap();
    let top_border_y = usize::try_from(STANDARD_BOX_SCREEN_ORIGIN.1 - TILE_SIDE).unwrap();
    assert_eq!(
        fb.pixel(top_border_x, top_border_y),
        Some(SOLID_FRAME_COLOR)
    );

    assert_eq!(
        fb.pixel(BACKDROP_PROBE, BACKDROP_PROBE),
        Some(Rgb888::BLACK)
    );
}

/// Screen pixel for a window-local content coordinate in the standard box.
fn box_pixel(content: (i32, i32)) -> (usize, usize) {
    let x = STANDARD_BOX_SCREEN_ORIGIN.0 + content.0;
    let y = STANDARD_BOX_SCREEN_ORIGIN.1 + content.1;
    (usize::try_from(x).unwrap(), usize::try_from(y).unwrap())
}

/// `[KEYPAD_ICON A_BUTTON, 'A']` mirrors the dialog regression: the speech
/// window draws the icon at the printer's placement and starts the next glyph
/// at the icon's right edge.
#[test]
fn a_keypad_icon_draws_at_the_printers_placement_and_the_next_glyph_follows_it() {
    const ICON_A_ID: u8 = 0;
    const ICON_A_WIDTH: i32 = 8;
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = IntroScene::new(
        synthetic_sources(&pixels),
        transparent_message_box(),
        crate::textbox::test_keypad_icons(&[(0, 0, 2), (3, 5, 3)]),
        crate::textbox::test_blank_down_arrow(),
        TextSpeed::Instant,
        NewGameOptions::DEFAULT,
        invented_pages(),
    );
    scene.printer.restart(vec![
        Token::KeypadIcon(ICON_A_ID),
        Token::Char('A'),
        Token::End,
    ]);

    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
    let placement = scene
        .printer
        .keypad_icon()
        .expect("the first tick places the icon");
    assert_eq!(
        (placement.x, placement.y),
        (STANDARD_PRINTER_ORIGIN.0, STANDARD_PRINTER_ORIGIN.1)
    );
    let fb = scene.compose();
    let at = |dx: i32, dy: i32| {
        let (x, y) = box_pixel((placement.x + dx, placement.y + dy));
        fb.pixel(x, y)
    };
    assert_eq!(at(0, 0), Some(DARK_GREY_GLYPH_COLOR), "icon index 2");
    assert_eq!(at(3, 5), Some(SHADOW_GLYPH_COLOR), "icon index 3");
    assert_eq!(at(ICON_A_WIDTH, 0), Some(Rgb888::BLACK), "no glyph yet");

    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
    let fb = scene.compose();
    let (glyph_x, glyph_y) = box_pixel((
        STANDARD_PRINTER_ORIGIN.0 + ICON_A_WIDTH + 4,
        STANDARD_PRINTER_ORIGIN.1 + 8,
    ));
    assert_eq!(
        fb.pixel(glyph_x, glyph_y),
        Some(DARK_GREY_GLYPH_COLOR),
        "the glyph starts after the icon"
    );
}

#[test]
fn clear_paints_the_erased_span_with_the_windows_background() {
    const CLEARED_WIDTH: u8 = 4;
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = IntroScene::new(
        synthetic_sources(&pixels),
        solid_red_message_box(),
        crate::textbox::test_keypad_icons(&[]),
        crate::textbox::test_blank_down_arrow(),
        TextSpeed::Instant,
        NewGameOptions::DEFAULT,
        invented_pages(),
    );
    // `0x0D`/`0x11` are `EXT_CTRL_CODE_SHIFT_RIGHT`/`EXT_CTRL_CODE_CLEAR`
    // (`pokeemerald/src/text.c:1063-1072`), one argument byte each per
    // `charmap.txt`. `SHIFT_RIGHT 0` moves the cursor back over the `A` just
    // printed, so `CLEAR` erases `CLEARED_WIDTH` columns, fewer than the glyph's
    // advance width, leaving its right-hand columns visible. `tests` is a
    // descendant of `intro`, so it can restart the scene's own printer
    // directly with a controlled token stream instead of the real speech.
    scene.printer.restart(vec![
        Token::Char('A'),
        Token::ExtCtrl {
            sub: 0x0D,
            args: vec![0],
        },
        Token::ExtCtrl {
            sub: 0x11,
            args: vec![CLEARED_WIDTH],
        },
        Token::End,
    ]);

    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue, "reveals 'A'");
    assert_eq!(
        scene.tick(NO_INPUT),
        IntroStatus::Continue,
        "SHIFT_RIGHT is free; CLEAR ends the frame"
    );

    let fb = scene.compose();

    let (cleared_x, cleared_y) =
        box_pixel((STANDARD_PRINTER_ORIGIN.0 + 2, STANDARD_PRINTER_ORIGIN.1 + 8));
    assert_eq!(
        fb.pixel(cleared_x, cleared_y),
        Some(SOLID_FRAME_COLOR),
        "the erased span must show the window's background, not the glyph"
    );

    let (still_glyph_x, still_glyph_y) = box_pixel((
        STANDARD_PRINTER_ORIGIN.0 + NORMAL_A_ADVANCE_WIDTH - 1,
        STANDARD_PRINTER_ORIGIN.1 + 8,
    ));
    assert_eq!(
        fb.pixel(still_glyph_x, still_glyph_y),
        Some(DARK_GREY_GLYPH_COLOR),
        "pixels past the cleared width belong to the same glyph and must stay visible"
    );
}

#[test]
fn clear_to_paints_only_up_to_its_target_column() {
    // `0x13` is `EXT_CTRL_CODE_CLEAR_TO` (`pokeemerald/src/text.c`
    // `:1077-1090`); the argument is an origin-relative column, so this
    // erases fewer pixels than the glyph's full advance width.
    const CLEAR_TO_COLUMN: u8 = 4;

    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = IntroScene::new(
        synthetic_sources(&pixels),
        solid_red_message_box(),
        crate::textbox::test_keypad_icons(&[]),
        crate::textbox::test_blank_down_arrow(),
        TextSpeed::Instant,
        NewGameOptions::DEFAULT,
        invented_pages(),
    );
    scene.printer.restart(vec![
        Token::Char('A'),
        Token::ExtCtrl {
            sub: 0x0D,
            args: vec![0],
        },
        Token::ExtCtrl {
            sub: 0x13,
            args: vec![CLEAR_TO_COLUMN],
        },
        Token::End,
    ]);

    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue, "reveals 'A'");
    assert_eq!(
        scene.tick(NO_INPUT),
        IntroStatus::Continue,
        "SHIFT_RIGHT is free; CLEAR_TO ends the frame"
    );

    let fb = scene.compose();

    let (cleared_x, cleared_y) =
        box_pixel((STANDARD_PRINTER_ORIGIN.0 + 1, STANDARD_PRINTER_ORIGIN.1 + 8));
    assert_eq!(
        fb.pixel(cleared_x, cleared_y),
        Some(SOLID_FRAME_COLOR),
        "the span up to the target column must show the window's background"
    );

    let (still_glyph_x, still_glyph_y) = box_pixel((
        STANDARD_PRINTER_ORIGIN.0 + NORMAL_A_ADVANCE_WIDTH - 1,
        STANDARD_PRINTER_ORIGIN.1 + 8,
    ));
    assert_eq!(
        fb.pixel(still_glyph_x, still_glyph_y),
        Some(DARK_GREY_GLYPH_COLOR),
        "pixels past the target column belong to the same glyph and must stay visible"
    );
}

#[test]
fn min_letter_spacing_erases_the_post_glyph_gap_after_the_glyph_draws() {
    // `0x14` is `EXT_CTRL_CODE_MIN_LETTER_SPACING`; upstream copies the glyph
    // and only then clears the gap up to the minimum (`pokeemerald/src/text.c`
    // `:1146-1156`), so the opaque glyph's pixels inside the gap must show the
    // window's background.
    const MINIMUM: u8 = 12;
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = IntroScene::new(
        synthetic_sources(&pixels),
        solid_red_message_box(),
        crate::textbox::test_keypad_icons(&[]),
        crate::textbox::test_blank_down_arrow(),
        TextSpeed::Instant,
        NewGameOptions::DEFAULT,
        invented_pages(),
    );
    scene.printer.restart(vec![
        Token::ExtCtrl {
            sub: 0x14,
            args: vec![MINIMUM],
        },
        Token::Char('A'),
        Token::End,
    ]);

    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue, "reveals 'A'");
    assert!(
        matches!(
            scene.ops.as_slice(),
            [WindowOp::Glyph(_), WindowOp::ClearSpan(_)]
        ),
        "the gap span follows the glyph in the same tick"
    );

    let fb = scene.compose();
    let probe = |x: i32| {
        let (x, y) = box_pixel((STANDARD_PRINTER_ORIGIN.0 + x, STANDARD_PRINTER_ORIGIN.1 + 8));
        fb.pixel(x, y)
    };
    assert_eq!(
        probe(2),
        Some(DARK_GREY_GLYPH_COLOR),
        "the glyph's own advance stays"
    );
    assert_eq!(
        probe(NORMAL_A_ADVANCE_WIDTH + 2),
        Some(SOLID_FRAME_COLOR),
        "the gap up to the minimum is erased after the glyph draws"
    );
    // The glyph's cell holds nothing past its advance width on screen
    // (`CopyGlyphToWindow` copies `gCurGlyph.width` columns, `text.c:608-609`),
    // so the gap's far end is the frame background whether or not the clear
    // reached it; the last copied glyph column is what stays observable.
    assert_eq!(
        probe(NORMAL_A_ADVANCE_WIDTH - 1),
        Some(DARK_GREY_GLYPH_COLOR),
        "the glyph's last copied column stays"
    );
    assert_eq!(
        probe(i32::from(MINIMUM) + 1),
        Some(SOLID_FRAME_COLOR),
        "nothing is drawn past the glyph's width or the minimum"
    );
}

#[test]
fn min_letter_spacing_gap_clear_erases_an_earlier_glyph_inside_the_gap() {
    // An earlier opaque 'A' at column 8 is overlapped by the gap that a later
    // 'A' at column 0 clears up to the minimum of 12 (`text.c:1146-1156`), so
    // only the gap's replay of the pre-glyph background can erase the seeded
    // pixels; column 13 lies past the gap and keeps the seeded glyph.
    const SKIP_TO_COLUMN: u8 = 0x12;
    const MINIMUM: u8 = 12;
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = IntroScene::new(
        synthetic_sources(&pixels),
        solid_red_message_box(),
        crate::textbox::test_keypad_icons(&[]),
        crate::textbox::test_blank_down_arrow(),
        TextSpeed::Instant,
        NewGameOptions::DEFAULT,
        invented_pages(),
    );
    scene.printer.restart(vec![
        Token::ExtCtrl {
            sub: SKIP_TO_COLUMN,
            args: vec![8],
        },
        Token::Char('A'),
        Token::ExtCtrl {
            sub: SKIP_TO_COLUMN,
            args: vec![0],
        },
        Token::ExtCtrl {
            sub: 0x14,
            args: vec![MINIMUM],
        },
        Token::Char('A'),
        Token::End,
    ]);

    for _ in 0..8 {
        if scene
            .ops
            .iter()
            .any(|op| matches!(op, WindowOp::ClearSpan(_)))
        {
            break;
        }
        scene.tick(NO_INPUT);
    }
    assert!(
        scene
            .ops
            .iter()
            .any(|op| matches!(op, WindowOp::ClearSpan(_))),
        "the second glyph queues its gap span"
    );

    let fb = scene.compose();
    let probe = |x: i32| {
        let (x, y) = box_pixel((STANDARD_PRINTER_ORIGIN.0 + x, STANDARD_PRINTER_ORIGIN.1 + 8));
        fb.pixel(x, y)
    };
    assert_eq!(
        probe(13),
        Some(DARK_GREY_GLYPH_COLOR),
        "the seeded glyph past the gap stays"
    );
    assert_eq!(
        probe(9),
        Some(SOLID_FRAME_COLOR),
        "the seeded glyph inside the gap is erased"
    );
}

const _: () = assert!(GLYPH_COUNT == EXPECTED_GLYPH_COUNT);

fn font_entry(fill_palette_index: u8) -> PackEntry {
    crate::pack_test_support::image_entry(
        "font/normal/glyphs",
        SHEET_WIDTH,
        SHEET_HEIGHT,
        FONT_BIT_DEPTH,
        fill_palette_index,
    )
}

// `Bgr555` channel values that round-trip exactly through
// `Bgr555::to_rgb888`'s 5-to-8-bit expansion (`crates/rendering/src/palette.rs:56-69`),
// so a packed-palette test can assert an exact decoded color.
const PACKED_FOREGROUND_CHANNEL: u8 = 3;
const PACKED_SHADOW_CHANNEL: u8 = 20;

const PACKED_FOREGROUND_COLOR: Rgb888 = DARK_GREY_GLYPH_COLOR;
const PACKED_SHADOW_COLOR: Rgb888 = Rgb888 {
    r: 165,
    g: 165,
    b: 165,
};

fn message_box_entries() -> Vec<PackEntry> {
    vec![
        crate::pack_test_support::image_entry(
            "text-window/image/message_box",
            MESSAGE_BOX_WIDTH,
            MESSAGE_BOX_HEIGHT,
            MESSAGE_BOX_BIT_DEPTH,
            SOLID_FRAME_PALETTE_INDEX,
        ),
        crate::pack_test_support::palette_entry_with_colors(
            "text-window/palette/message_box",
            MESSAGE_BOX_PALETTE_COLOUR_COUNT,
            &[
                (
                    MESSAGE_BOX_FOREGROUND_PALETTE_INDEX,
                    Bgr555::from_channels(
                        PACKED_FOREGROUND_CHANNEL,
                        PACKED_FOREGROUND_CHANNEL,
                        PACKED_FOREGROUND_CHANNEL,
                    ),
                ),
                (
                    MESSAGE_BOX_SHADOW_PALETTE_INDEX,
                    Bgr555::from_channels(
                        PACKED_SHADOW_CHANNEL,
                        PACKED_SHADOW_CHANNEL,
                        PACKED_SHADOW_CHANNEL,
                    ),
                ),
            ],
        ),
    ]
}

fn temp_pack_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "pokeemerald-rs-intro-test-pack-{name}-{}.pack",
        std::process::id()
    ))
}

/// Owns a temporary pack file through a [`crate::pack_test_support::ScratchClaim`]:
/// the path it exclusively claimed and the open handle that claim returned.
/// Drop removes the path only while it still names the claimed file, so a
/// fallible load or a failed assertion that unwinds still cleans up the
/// scratch file, and a failed claim or a replaced entry is never removed.
struct TempPackGuard {
    claim: crate::pack_test_support::ScratchClaim,
}

impl TempPackGuard {
    /// Exclusively claims `path` (never following a planted symlink or
    /// truncating an occupant) and writes `entries` through the owned handle.
    fn create(path: std::path::PathBuf, entries: Vec<PackEntry>) -> Self {
        let mut guard = Self {
            claim: crate::pack_test_support::ScratchClaim::claim(path),
        };
        guard.regenerate(entries);
        guard
    }

    /// Replaces the pack's bytes through the owned handle, never reopening
    /// the shared pathname.
    fn regenerate(&mut self, entries: Vec<PackEntry>) {
        use std::io::{Seek as _, Write as _};
        let file = self.claim.file_mut();
        file.set_len(0).unwrap();
        file.rewind().unwrap();
        file.write_all(&crate::pack_test_support::pack_bytes_with_fonts(entries))
            .unwrap();
    }

    fn path(&self) -> &std::path::Path {
        self.claim.path()
    }
}

fn load_scene_from_pack(path: &std::path::Path) -> Result<IntroScene, super::IntroSceneError> {
    let pack = assets::pack::AssetPack::load(path)?;
    IntroScene::from_pack(&pack)
}

fn first_glyph_interior_position() -> (usize, usize) {
    (
        usize::try_from(
            STANDARD_BOX_SCREEN_ORIGIN.0 + STANDARD_PRINTER_ORIGIN.0 + GLYPH_INTERIOR_OFFSET,
        )
        .unwrap(),
        usize::try_from(
            STANDARD_BOX_SCREEN_ORIGIN.1 + STANDARD_PRINTER_ORIGIN.1 + GLYPH_INTERIOR_OFFSET,
        )
        .unwrap(),
    )
}

fn first_glyph_pixel(scene: &IntroScene) -> Option<Rgb888> {
    let fb = scene.compose();
    let (x, y) = first_glyph_interior_position();
    fb.pixel(x, y)
}

#[test]
fn a_pack_missing_message_box_fails_to_build_a_scene() {
    let temp_pack = TempPackGuard::create(
        temp_pack_path("no-message-box"),
        vec![font_entry(TRANSPARENT_PALETTE_INDEX), intro_speech_entry()],
    );
    let pack = assets::pack::AssetPack::load(temp_pack.path()).unwrap();

    let err = IntroScene::from_pack(&pack).unwrap_err();
    assert!(
        matches!(err, super::IntroSceneError::Pack(_)),
        "a pack with no message_box entry at all must fail with a Pack error, got {err:?}"
    );
}

/// A pack that renders but whose speech entry is `speech`, or absent for
/// `None`, refused at scene construction.
fn scene_error_for_speech(name: &str, speech: Option<Vec<u8>>) -> super::IntroSceneError {
    let mut entries = message_box_entries();
    entries.push(font_entry(TRANSPARENT_PALETTE_INDEX));
    entries.extend(speech.map(|bytes| {
        pack_format::raw_entry(crate::pack_test_support::INTRO_SPEECH_PACK_ID.into(), bytes)
    }));
    let temp_pack = TempPackGuard::create(temp_pack_path(name), entries);
    let pack = assets::pack::AssetPack::load(temp_pack.path()).unwrap();
    IntroScene::from_pack(&pack).expect_err("a missing or malformed speech must refuse the scene")
}

#[test]
fn a_pack_without_the_speech_entry_is_refused_and_builds_no_scene() {
    let err = scene_error_for_speech("no-speech", None);
    assert_eq!(
        err,
        super::IntroSceneError::Pack(assets::pack::PackError::UnknownAsset(
            crate::pack_test_support::INTRO_SPEECH_PACK_ID.into()
        )),
    );
}

#[test]
fn a_malformed_speech_entry_is_refused_and_builds_no_scene() {
    let good = intro_speech_table_bytes(&invented_intro_speech_streams());
    let mut bad_magic = good.clone();
    bad_magic[0] ^= 0xFF;
    let truncated = good[..good.len() - 3].to_vec();
    for (name, bytes, expected) in [
        (
            "bad-magic-speech",
            bad_magic,
            assets::pack::IntroSpeechError::BadMagic,
        ),
        (
            "truncated-speech",
            truncated,
            assets::pack::IntroSpeechError::Truncated,
        ),
    ] {
        let err = scene_error_for_speech(name, Some(bytes));
        assert!(
            matches!(
                &err,
                super::IntroSceneError::Pack(assets::pack::PackError::IntroSpeechDecode {
                    source, ..
                }) if *source == expected
            ),
            "{name}: {err:?}"
        );
    }
}

#[test]
fn a_speech_the_text_decoder_rejects_is_refused_and_builds_no_scene() {
    // `0x60` is no Gen-3 glyph, yet the table schema accepts any non-control
    // byte before the terminator.
    let mut streams = invented_intro_speech_streams();
    streams[0] = vec![0x60, 0xFF];
    let err = scene_error_for_speech(
        "undecodable-speech",
        Some(intro_speech_table_bytes(&streams)),
    );
    assert!(
        matches!(
            err,
            super::IntroSceneError::Speech(assets::pack::IntroSpeechError::MalformedString {
                position: 0,
                ..
            })
        ),
        "{err:?}"
    );
}

/// Issue #1125 (behavioral-fidelity review): `GetPlayerTextSpeedDelay`
/// write-back-repairs an out-of-range `gSaveBlock2Ptr->optionsTextSpeed` to
/// `OPTIONS_TEXT_SPEED_MID` the moment it first selects a print delay
/// (`pokeemerald/src/menu.c:481-487`) -- and Birch's speech is the very
/// first message a NEW GAME ever prints, so a raw byte a boot-recovered save
/// carried past FAST must not survive `from_pack_with_options` unrepaired:
/// upstream's `NewGameInitData` never re-validates it afterward.
#[test]
fn from_pack_with_options_repairs_an_out_of_range_text_speed() {
    use super::NewGameOptions;

    const RAW_OUT_OF_RANGE: u8 = 5;
    const WINDOW_FRAME: u8 = 7;

    let mut entries = message_box_entries();
    entries.push(intro_speech_entry());
    entries.push(font_entry(TRANSPARENT_PALETTE_INDEX));
    let temp_pack = TempPackGuard::create(temp_pack_path("out-of-range-speed"), entries);
    let pack = assets::pack::AssetPack::load(temp_pack.path()).unwrap();

    let scene = IntroScene::from_pack_with_options(
        &pack,
        NewGameOptions {
            text_speed: RAW_OUT_OF_RANGE,
            window_frame_type: WINDOW_FRAME,
            ..NewGameOptions::DEFAULT
        },
    )
    .expect("the synthetic pack has both required entries");

    crate::pack_test_support::assert_carries_every_font(&scene.printer);
    assert_eq!(
        scene.new_game_options(),
        NewGameOptions {
            text_speed: 1,
            window_frame_type: WINDOW_FRAME,
            ..NewGameOptions::DEFAULT
        },
        "an out-of-range optionsTextSpeed must be repaired to MID before a \
         NEW GAME carries it onward, exactly like GetPlayerTextSpeedDelay's \
         own live write-back -- optionsWindowFrameType is untouched, since \
         nothing upstream write-back-repairs it the same way"
    );
}

/// [`super::normalized_text_speed`]'s own boundary: every valid raw value
/// (`0..=2`) survives unchanged, and only values above `FAST` are repaired.
#[test]
fn normalized_text_speed_only_repairs_values_above_fast() {
    for valid in 0..=2u8 {
        assert_eq!(super::normalized_text_speed(valid), valid);
    }
    for invalid in [3u8, 5, 7, u8::MAX] {
        assert_eq!(super::normalized_text_speed(invalid), 1);
    }
}

/// The invented streams with page 0 replaced, for a pack regenerated under a
/// live scene.
fn regenerated_speech_streams() -> [Vec<u8>; NUM_PAGES] {
    let mut streams = invented_intro_speech_streams();
    streams[0] = engine::text::encode_str("Regenerated zero").unwrap();
    streams
}

#[test]
fn a_second_load_after_the_pack_is_regenerated_sees_the_new_bytes() {
    let mut entries = message_box_entries();
    entries.push(intro_speech_entry());
    entries.push(font_entry(DARK_GREY_GLYPH_PALETTE_INDEX));
    let mut temp_pack = TempPackGuard::create(temp_pack_path("regenerated"), entries);

    let mut first = load_scene_from_pack(temp_pack.path())
        .expect("the synthetic pack has both required entries");
    first.tick(NO_INPUT);
    assert_eq!(
        first_glyph_pixel(&first),
        Some(PACKED_FOREGROUND_COLOR),
        "the first load must render the pack that was on disk then"
    );
    assert_eq!(first.pages, invented_pages());

    let mut entries = message_box_entries();
    entries.push(intro_speech_entry_from(&regenerated_speech_streams()));
    entries.push(font_entry(SHADOW_GLYPH_PALETTE_INDEX));
    temp_pack.regenerate(entries);

    let mut second =
        load_scene_from_pack(temp_pack.path()).expect("the regenerated pack is still well-formed");
    second.tick(NO_INPUT);
    assert_eq!(
        first_glyph_pixel(&second),
        Some(PACKED_SHADOW_COLOR),
        "a load after the pack changed must render the new bytes, not a cached first-load pack"
    );
    assert_ne!(second.pages[0], first.pages[0]);
    assert_eq!(second.pages[1..], first.pages[1..]);

    assert_eq!(
        first_glyph_pixel(&first),
        Some(PACKED_FOREGROUND_COLOR),
        "an already-built scene must keep rendering its own owned bytes"
    );
    assert_eq!(first.pages, invented_pages());
}

#[test]
fn a_temp_pack_is_gone_after_a_filesystem_backed_test_body_unwinds() {
    // Write and verify the pack outside `catch_unwind` so a setup failure
    // here fails this test outright instead of being swallowed as if it
    // were the deliberate panic below.
    let path = temp_pack_path("unwind-cleanup");
    let temp_pack =
        TempPackGuard::create(path.clone(), vec![font_entry(TRANSPARENT_PALETTE_INDEX)]);
    assert!(
        path.is_file(),
        "the synthetic pack must reach the disk first"
    );

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // The shape of every filesystem-backed intro test: guard the
        // already-written path, then run fallible loads and assertions.
        // This stands in for one of those assertions failing.
        let _temp_pack = temp_pack;
        panic!("a filesystem-backed intro test fails one of its assertions");
    }));

    assert!(result.is_err(), "the deliberate panic must be observed");
    assert!(
        !path.exists(),
        "a filesystem-backed intro test must not leave {} in the temp directory when its body unwinds",
        path.display()
    );
}

/// The live tests' bare scratch names; each is also planted against below.
const LIVE_SCRATCH_NAMES: [&str; 9] = [
    "no-message-box",
    "out-of-range-speed",
    "regenerated",
    "unwind-cleanup",
    "no-speech",
    "bad-magic-speech",
    "truncated-speech",
    "undecodable-speech",
    "pack-pages",
];

/// The probe-only path the planted-entry regression plants against for a live
/// test's scratch `name`. The regression unlinks and replaces its target, so
/// it must never share a path with a test running in parallel.
fn planted_probe_path(name: &str) -> std::path::PathBuf {
    temp_pack_path(&format!("planted-{name}"))
}

/// Every intro pack path is as predictable as its name and the process id, so
/// a symlink or an occupied file planted there must be refused and left
/// intact, never written through, truncated in place, or unlinked.
#[test]
fn the_intro_scratch_packs_never_write_through_a_planted_entry() {
    for name in LIVE_SCRATCH_NAMES {
        let path = planted_probe_path(name);
        let entries = || vec![font_entry(TRANSPARENT_PALETTE_INDEX)];
        let expected = crate::pack_test_support::pack_bytes_with_fonts(entries());
        crate::pack_test_support::assert_scratch_claim_is_exclusive(&path, &expected, || {
            TempPackGuard::create(path.clone(), entries())
        });
    }
}

/// The planted-entry regression replaces and removes only its own probe
/// paths, so it cannot substitute or delete a live fixture another test holds
/// under a bare scratch name while the two run in parallel.
#[test]
fn the_planted_entry_regression_never_targets_a_live_scratch_path() {
    let live: Vec<_> = LIVE_SCRATCH_NAMES
        .iter()
        .map(|n| temp_pack_path(n))
        .collect();
    for name in LIVE_SCRATCH_NAMES {
        let probe = planted_probe_path(name);
        assert!(
            !live.contains(&probe),
            "the regression's probe path {} is a live test's scratch path",
            probe.display()
        );
    }
}

/// Regeneration rewrites the pack through the handle the claim returned, so
/// a symlink swapped in at the pathname after the claim receives nothing.
#[cfg(unix)]
#[test]
fn regenerating_a_pack_writes_through_the_owned_handle_not_the_pathname() {
    let path = temp_pack_path("regenerate-owned-handle");
    let mut temp_pack =
        TempPackGuard::create(path.clone(), vec![font_entry(TRANSPARENT_PALETTE_INDEX)]);

    let victim = temp_pack_path("regenerate-owned-handle-victim");
    crate::pack_test_support::write_scratch_exclusive(&victim, b"victim must survive");
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&victim, &path).unwrap();

    temp_pack.regenerate(vec![font_entry(SHADOW_GLYPH_PALETTE_INDEX)]);

    let after = std::fs::read(&victim).unwrap();
    drop(temp_pack);
    // The guard leaves the planted link alone, so the test removes it.
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&victim);
    assert_eq!(
        after, b"victim must survive",
        "regeneration followed the pathname instead of the owned handle"
    );
}

#[test]
fn without_a_default_pack_repeated_loads_keep_reporting_missing() {
    if assets::pack::AssetPack::default_path().is_file() {
        return;
    }

    let first = super::load_default().unwrap_err();
    assert!(first.is_pack_missing());
    let second = super::load_default().unwrap_err();
    assert!(second.is_pack_missing());
}

fn derive_traversal_runs(pages: &[Vec<Token>; NUM_PAGES]) -> Vec<TraversalRun> {
    let pixels = transparent_glyph_sheet_pixels();
    let mut printer = Printer::with_sources(
        pages[0].clone(),
        synthetic_sources(&pixels),
        FontId::Normal,
        TextSpeed::Mid,
        STANDARD_PRINTER_ORIGIN,
    )
    .with_ab_speed_up_print();

    let mut runs = Vec::new();
    let mut frames_without_input = 0;
    let mut page_index = 0;
    let mut press_confirm_next_frame = false;
    for _ in 0..MAX_TRAVERSAL_TICKS {
        if press_confirm_next_frame {
            printer.tick(APP_A_PRESS);
            press_confirm_next_frame = false;
            continue;
        }
        let event = printer.tick(NO_INPUT);
        frames_without_input += 1;
        match event {
            TickEvent::AwaitingClear | TickEvent::AwaitingScroll => {
                runs.push(TraversalRun {
                    frames: frames_without_input,
                    confirm_after: true,
                });
                frames_without_input = 0;
                press_confirm_next_frame = true;
            }
            TickEvent::ScrollFinished => {
                runs.push(TraversalRun {
                    frames: frames_without_input,
                    confirm_after: false,
                });
                frames_without_input = 0;
            }
            TickEvent::Finished => {
                runs.push(TraversalRun {
                    frames: frames_without_input,
                    confirm_after: false,
                });
                frames_without_input = 0;
                page_index += 1;
                if page_index == NUM_PAGES {
                    return runs;
                }
                printer.restart(pages[page_index].clone());
            }
            _ => {}
        }
    }
    panic!("the speech never terminated: {} runs so far", runs.len());
}

/// [`super::TRAVERSAL_RUNS`] is the printer timing of the real speech, so only
/// a pack that holds it can check the table.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn real_pack_speech_derives_the_pinned_traversal_table() {
    let pack = AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let pages = super::speech::pages(&pack.intro_speeches().unwrap(), DEFAULT_PLAYER_NAME)
        .expect("the extracted speech decodes");
    assert_eq!(derive_traversal_runs(&pages), super::TRAVERSAL_RUNS);
}

fn run(frames: u32, confirm_after: bool) -> TraversalRun {
    TraversalRun {
        frames,
        confirm_after,
    }
}

#[test]
fn the_traversal_derivation_follows_the_invented_pages_waits() {
    assert_eq!(
        derive_traversal_runs(&invented_pages()),
        [
            run(69, true),
            run(52, true),
            run(4, false),
            run(82, true),
            run(4, false),
            run(60, true),
            run(9, false),
            run(36, true),
            run(4, false),
            run(49, true),
            run(4, false),
            run(49, true),
            run(4, false),
            run(49, true),
            run(4, false),
            run(41, true),
            run(16, true),
            run(4, false),
            run(45, true),
            run(4, false),
        ]
    );
}

#[test]
fn traversal_frames_totals_the_table() {
    let total: usize = super::TRAVERSAL_RUNS
        .iter()
        .map(|run| run.frames as usize + usize::from(run.confirm_after))
        .sum();
    assert_eq!(super::TRAVERSAL_FRAMES, total);
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn real_pack_composes_a_non_blank_intro_frame() {
    let pack = AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let mut scene = IntroScene::from_pack(&pack).expect("run `cargo xtask extract` first");
    for _ in 0..REAL_PACK_COMPOSITION_TICKS {
        scene.tick(NO_INPUT);
    }
    assert!(scene.revealed_glyph_count() >= MINIMUM_REAL_PACK_GLYPHS);

    let fb = scene.compose();
    assert!(
        fb.pixels().iter().any(|&p| p != Rgb888::BLACK),
        "a few ticks in, the real dialogue box and at least one glyph must have painted something"
    );

    let message_box_interior = fb
        .pixel(
            usize::try_from(STANDARD_BOX_SCREEN_ORIGIN.0 + MESSAGE_BOX_INTERIOR_OFFSET).unwrap(),
            usize::try_from(STANDARD_BOX_SCREEN_ORIGIN.1 + MESSAGE_BOX_INTERIOR_OFFSET).unwrap(),
        )
        .expect("in bounds");
    let empty_backdrop = fb.pixel(BACKDROP_PROBE, BACKDROP_PROBE).expect("in bounds");
    assert_ne!(
        message_box_interior, empty_backdrop,
        "the real dialogue box must look different from the empty backdrop around it"
    );
}

#[test]
fn a_selected_identity_replaces_the_default_for_the_handoff() {
    let pixels = transparent_glyph_sheet_pixels();
    let scene = synthetic_scene(&pixels, TextSpeed::Mid);
    assert_eq!(
        scene.new_game_identity(),
        crate::new_game::NewGameIdentity::DEFAULT
    );
    let selected =
        crate::new_game::NewGameIdentity::new("LEAF", engine::save::PlayerGender::Female).unwrap();
    assert_eq!(scene.with_identity(selected).new_game_identity(), selected);
}

#[test]
fn the_composed_first_glyph_top_left_pixel_is_at_16_121() {
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
    scene.tick(NO_INPUT);
    let fb = scene.compose();
    assert_eq!(fb.pixel(16, 121), Some(DARK_GREY_GLYPH_COLOR));
    assert_ne!(fb.pixel(15, 121), Some(DARK_GREY_GLYPH_COLOR));
    assert_ne!(fb.pixel(16, 120), Some(DARK_GREY_GLYPH_COLOR));
}

/// Birch's `{P}` and `{L}` prompts wait on the shared printer's down arrow
/// (`pokeemerald/src/text.c:787-882`): it draws a frame after the wait begins,
/// erases the glyph pixels under its 8x16 rectangle, and is gone once A or B
/// advances the page.
#[test]
fn a_page_prompt_shows_the_down_arrow_until_a_or_b_advances_it() {
    const ARROW_WIDTH: i32 = 8;
    const ARROW_HEIGHT: i32 = 16;
    const MARKER_PALETTE_INDEX: u8 = 2;
    const SKIP_TO_COLUMN: u8 = 0x12;
    for (prompt, press) in [
        (Token::PromptClear, PRESS_A),
        (Token::PromptClear, PRESS_B),
        (Token::PromptScroll, PRESS_A),
        (Token::PromptScroll, PRESS_B),
    ] {
        let pixels = dark_grey_glyph_sheet_pixels();
        let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
        scene.down_arrow = crate::textbox::test_down_arrow(MARKER_PALETTE_INDEX);
        // The cursor returns to column 0, so the arrow's rectangle lies over
        // 'A''s own columns: cell padding past its width is never painted.
        scene.printer.restart(vec![
            Token::Char('A'),
            Token::ExtCtrl {
                sub: SKIP_TO_COLUMN,
                args: vec![0],
            },
            prompt,
            Token::Char('B'),
            Token::End,
        ]);

        // 'A' prints, then the tick that reaches the prompt arms the wait.
        for _ in 0..2 {
            assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
        }
        let (cursor_x, cursor_y) = scene.printer.cursor();
        let pixel_in_arrow = |scene: &IntroScene, dx: i32, dy: i32| {
            let (x, y) = box_pixel((cursor_x + dx, cursor_y + dy));
            scene.compose().pixel(x, y)
        };
        assert_eq!(
            pixel_in_arrow(&scene, 1, 0),
            Some(DARK_GREY_GLYPH_COLOR),
            "no arrow yet: the glyph's pixels still fill the rectangle"
        );

        assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
        assert_eq!(pixel_in_arrow(&scene, 0, 0), Some(DARK_GREY_GLYPH_COLOR));
        for dy in 0..ARROW_HEIGHT {
            for dx in 0..ARROW_WIDTH {
                let expected = if (dx, dy) == (0, 0) {
                    DARK_GREY_GLYPH_COLOR
                } else {
                    Rgb888::BLACK
                };
                assert_eq!(
                    pixel_in_arrow(&scene, dx, dy),
                    Some(expected),
                    "arrow frame 0 at ({dx}, {dy})"
                );
            }
        }

        // Nine waiting frames later the bob advances to frame 1.
        for _ in 0..9 {
            assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
        }
        assert_eq!(pixel_in_arrow(&scene, 0, 0), Some(Rgb888::BLACK));
        assert_eq!(pixel_in_arrow(&scene, 0, 1), Some(DARK_GREY_GLYPH_COLOR));

        assert_eq!(scene.tick(press), IntroStatus::Continue);
        for dy in 0..ARROW_HEIGHT {
            for dx in 0..ARROW_WIDTH {
                assert_eq!(
                    pixel_in_arrow(&scene, dx, dy),
                    Some(Rgb888::BLACK),
                    "the arrow is gone after the press, at ({dx}, {dy})"
                );
            }
        }
    }
}

fn scene_has_down_arrow(scene: &IntroScene) -> bool {
    scene
        .ops
        .iter()
        .any(|op| matches!(op, WindowOp::DownArrow(_)))
}

/// Upstream's name-prompt message ends in `$` (`birch_speech.inc:38-40`) and
/// then waits for A/B in `Task_NewGameBirchSpeech_WaitPressBeforeNameChoice`
/// (`main_menu.c:1588-1595`) with no down arrow. The synthetic `{P}` standing in
/// for that wait must not draw one.
#[test]
fn the_name_prompt_wait_draws_no_down_arrow() {
    let pixels = dark_grey_glyph_sheet_pixels();
    let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
    scene.down_arrow = crate::textbox::test_down_arrow(2);
    scene.page_index = 4;
    scene.printer.restart(invented_pages()[4].clone());
    for _ in 0..120 {
        assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
        assert_eq!(scene.page_index, 4);
    }
    assert!(
        !scene_has_down_arrow(&scene),
        "a down arrow was drawn during the synthetic name-prompt wait"
    );
}

/// Each page draws the arrow exactly when upstream's text for it has a real
/// `\p`/`\l` (`birch_speech.inc`); pages 3 to 5 end in `$`, so their closing
/// `{P}` is a stand-in wait. Waiting well past the first prompt, the arrow is
/// up on every genuine page and never on a synthetic one.
#[test]
fn only_pages_with_genuine_prompts_draw_the_down_arrow() {
    const GENUINE: [bool; NUM_PAGES] = [true, true, true, false, false, false, true, true];
    // The longest lead-in is page 1's 96-frame pause.
    const TICKS_PAST_FIRST_PROMPT: usize = 400;
    for (page, genuine) in GENUINE.into_iter().enumerate() {
        let pixels = dark_grey_glyph_sheet_pixels();
        let mut scene = synthetic_scene(&pixels, TextSpeed::Instant);
        scene.down_arrow = crate::textbox::test_down_arrow(2);
        scene.page_index = page;
        scene.printer.restart(invented_pages()[page].clone());
        let mut drew = false;
        for _ in 0..TICKS_PAST_FIRST_PROMPT {
            assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
            drew |= scene_has_down_arrow(&scene);
        }
        assert_eq!(drew, genuine, "page {page}");
        assert_eq!(scene.page_index, page, "page {page} still waits");
    }
}

// -- Auto-scroll waits draw no arrow (`text.c:865-884`) ------------------------

/// `EXT_CTRL_CODE_SKIP` and `EXT_CTRL_CODE_PAUSE_UNTIL_PRESS`.
const SKIP: u8 = 0x12;
const PAUSE_UNTIL_PRESS: u8 = 0x09;
/// Waiting calls after the arming frame that leave an auto-scroll prompt
/// waiting; the next one releases it (`TextPrinterWaitAutoMode`,
/// `text.c:850-863`).
const AUTO_WAITING_CALLS: usize = 49;

/// Page 0 draws an arrow at its genuine prompts (`speech::page_draws_down_arrow`),
/// so a stream restarted there would show one if suppression failed.
fn arrow_scene_with_stream(pixels: &[u8], tokens: Vec<Token>, auto: bool) -> IntroScene {
    let mut scene = synthetic_scene(pixels, TextSpeed::Instant);
    scene.down_arrow = crate::textbox::test_down_arrow(SHADOW_GLYPH_PALETTE_INDEX);
    if auto {
        scene = IntroScene {
            printer: scene.printer.with_auto_scroll(),
            ..scene
        };
    }
    scene.printer.restart(tokens);
    scene
}

#[test]
fn an_auto_scroll_wait_draws_no_arrow_on_any_of_its_fifty_frames() {
    let pixels = dark_grey_glyph_sheet_pixels();
    let stream = |wait| vec![Token::Char('A'), wait, Token::Char('B'), Token::End];
    let waits = [
        ("clear", Token::PromptClear),
        ("scroll", Token::PromptScroll),
        (
            "pause until press",
            Token::ExtCtrl {
                sub: PAUSE_UNTIL_PRESS,
                args: vec![],
            },
        ),
    ];
    for (name, wait) in waits {
        for input in [NO_INPUT, PRESS_A, PRESS_B] {
            let mut scene = arrow_scene_with_stream(&pixels, stream(wait.clone()), true);
            for _ in 0..2 {
                assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
                assert!(!scene_has_down_arrow(&scene), "{name}: arrow before wait");
            }
            let waiting_cursor = scene.printer.cursor();
            for call in 1..=AUTO_WAITING_CALLS {
                assert_eq!(scene.tick(input), IntroStatus::Continue);
                assert!(!scene_has_down_arrow(&scene), "{name}: waiting call {call}");
                assert_eq!(scene.printer.cursor(), waiting_cursor, "{name}: cursor");
                assert_eq!(scene.page_index, 0, "{name}: page up");
            }
            assert_eq!(scene.tick(input), IntroStatus::Continue);
            assert!(!scene_has_down_arrow(&scene), "{name}: releasing call");
            let released = (scene.ops.len(), scene.printer.cursor());

            // Manual mode confirmed on its first waiting frame leaves the same
            // state, and both then print 'B', end the page, and start page 1
            // (the restart keeps the printer's mode).
            let mut manual = arrow_scene_with_stream(&pixels, stream(wait.clone()), false);
            for _ in 0..2 {
                let _ = manual.tick(NO_INPUT);
            }
            let _ = manual.tick(PRESS_A);
            assert_eq!(
                (manual.ops.len(), manual.printer.cursor()),
                released,
                "{name}: the page advances as in manual mode"
            );
            for scene in [&mut scene, &mut manual] {
                let mut frames = 0;
                while scene.page_index == 0 {
                    assert_eq!(scene.tick(NO_INPUT), IntroStatus::Continue);
                    assert!(!scene_has_down_arrow(scene), "{name}: after release");
                    frames += 1;
                    assert!(frames <= 8, "{name}: the page never ended");
                }
                assert_eq!(scene.page_index, 1, "{name}: next page");
            }
            assert!(scene.printer.is_auto_scroll(), "{name}: mode kept");
        }
    }
}

/// A scroll prompt's release fills the 8x16 rectangle at the cursor even when
/// no arrow was drawn (`TextPrinterClearDownArrow`, `text.c:1180-1188`).
#[test]
fn an_auto_scroll_release_erases_the_cursor_rectangle_as_manual_mode_does() {
    const CURSOR_X: i32 = 2;
    let pixels = dark_grey_glyph_sheet_pixels();
    let stream = || {
        vec![
            Token::Char('A'),
            Token::ExtCtrl {
                sub: SKIP,
                args: vec![2],
            },
            Token::PromptScroll,
            Token::Char('B'),
            Token::End,
        ]
    };
    let pixel = |scene: &IntroScene, x: i32| {
        let (px, py) = box_pixel((x, STANDARD_PRINTER_ORIGIN.1));
        scene.compose().pixel(px, py)
    };

    let mut auto = arrow_scene_with_stream(&pixels, stream(), true);
    for _ in 0..2 {
        let _ = auto.tick(NO_INPUT);
    }
    assert_eq!(auto.printer.cursor().0, CURSOR_X);
    for _ in 0..AUTO_WAITING_CALLS {
        let _ = auto.tick(NO_INPUT);
        assert_eq!(pixel(&auto, CURSOR_X + 1), Some(DARK_GREY_GLYPH_COLOR));
    }
    let _ = auto.tick(NO_INPUT);

    let mut manual = arrow_scene_with_stream(&pixels, stream(), false);
    for _ in 0..2 {
        let _ = manual.tick(NO_INPUT);
    }
    let _ = manual.tick(PRESS_A);

    for scene in [&auto, &manual] {
        assert_eq!(pixel(scene, CURSOR_X - 1), Some(DARK_GREY_GLYPH_COLOR));
        assert_eq!(pixel(scene, CURSOR_X + 1), Some(Rgb888::BLACK));
    }
    let (auto_fb, manual_fb) = (auto.compose(), manual.compose());
    for y in 0..FRAMEBUFFER_HEIGHT {
        for x in 0..FRAMEBUFFER_WIDTH {
            assert_eq!(auto_fb.pixel(x, y), manual_fb.pixel(x, y), "({x}, {y})");
        }
    }
}

#[test]
fn a_scene_loaded_from_a_pack_speaks_the_packs_pages_with_the_default_name() {
    let mut entries = message_box_entries();
    entries.push(intro_speech_entry());
    entries.push(font_entry(TRANSPARENT_PALETTE_INDEX));
    let temp_pack = TempPackGuard::create(temp_pack_path("pack-pages"), entries);
    let scene = load_scene_from_pack(temp_pack.path()).unwrap();

    let chars = |text: &str| text.chars().map(Token::Char).collect::<Vec<_>>();
    let name = || chars(DEFAULT_PLAYER_NAME);
    assert_eq!(
        scene.pages[5],
        [
            chars("Pilot\u{2019}s "),
            name(),
            chars("?"),
            vec![Token::PromptClear, Token::End]
        ]
        .concat()
    );
    assert_eq!(
        scene.pages[6],
        [
            chars("Cobalt "),
            name(),
            vec![Token::PromptClear],
            chars("six"),
            vec![Token::PromptClear, Token::End]
        ]
        .concat()
    );
    assert_eq!(scene.pages, invented_pages());
}
