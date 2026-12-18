//! Regression tests for the text box renderer: glyph blitting, keypad icons,
//! frame tiles, coverage, and the down arrow.

use super::*;
use assets::{Glyph, GLYPH_PIXELS};
use engine::text::render::RevealedGlyph;

const GLYPH_SIZE_PX: i32 = assets::fonts::GLYPH_SIZE.cast_signed();
const OPAQUE_GLYPH_PALETTE_INDEX: u8 = 1;
const FILL_TILE_ID: u8 = 0;
const BORDER_TILE_ID: u8 = 1;
const TRANSPARENT_PIXEL: u8 = 0;
const BORDER_PIXEL: u8 = 2;
const FILL_PIXEL: u8 = 3;
const BORDER_COLOR: Rgb888 = Rgb888 { r: 200, g: 0, b: 0 };
const FILL_COLOR: Rgb888 = Rgb888 { r: 0, g: 200, b: 0 };
const OPAQUE_GLYPH_COLOR: Rgb888 = Rgb888 {
    r: 24,
    g: 24,
    b: 24,
};

/// Test-only glyph colors: only [`OPAQUE_GLYPH_PALETTE_INDEX`] paints,
/// matching the shape [`FrameAssets::glyph_colors`] produces.
const TEST_GLYPH_COLORS: [Option<Rgb888>; GLYPH_COLOR_COUNT] = {
    let mut colors = [None; GLYPH_COLOR_COUNT];
    colors[OPAQUE_GLYPH_PALETTE_INDEX as usize] = Some(OPAQUE_GLYPH_COLOR);
    colors
};

pub(super) fn opaque_glyph_at(x: i32, y: i32) -> RevealedGlyph {
    RevealedGlyph {
        x,
        y,
        glyph: Glyph {
            // The whole 16x16 cell is in-width, so the clip tests below
            // see the window clip alone.
            advance_width: u8::try_from(GLYPH_SIZE).unwrap(),
            pixels: [OPAQUE_GLYPH_PALETTE_INDEX; GLYPH_PIXELS],
        },
        colors: TextColors::default(),
        raster_height: 15,
    }
}

fn frame_sheet(pixels: &[u8]) -> ImageRef<'_> {
    ImageRef {
        width: msgwin::TILE_SIZE * 2,
        height: msgwin::TILE_SIZE,
        bit_depth: FRAME_TILE_BIT_DEPTH,
        pixels,
    }
}

fn fill_then_border_sheet() -> Vec<u8> {
    let sheet_width = TILE_SIZE * 2;
    let mut pixels = vec![TRANSPARENT_PIXEL; sheet_width * TILE_SIZE];
    for y in 0..TILE_SIZE {
        for x in 0..sheet_width {
            pixels[y * sheet_width + x] = if x < TILE_SIZE {
                FILL_PIXEL
            } else if y == 0 {
                BORDER_PIXEL
            } else {
                TRANSPARENT_PIXEL
            };
        }
    }
    pixels
}

fn test_palette() -> [Rgb888; 4] {
    [Rgb888::BLACK, Rgb888::BLACK, BORDER_COLOR, FILL_COLOR]
}

fn pixel_at(fb: &Framebuffer, point: (i32, i32)) -> Option<Rgb888> {
    let x = usize::try_from(point.0).ok()?;
    let y = usize::try_from(point.1).ok()?;
    fb.pixel(x, y)
}

#[test]
fn blit_glyphs_draws_nothing_for_a_glyph_scrolled_entirely_above_the_content_rect() {
    let mut fb = Framebuffer::new();
    let glyph = opaque_glyph_at(4, -GLYPH_SIZE_PX);

    blit_glyphs_colored(&mut fb, &[glyph], (20, 30), (200, 32), &TEST_GLYPH_COLORS);

    assert!(
        fb.pixels().iter().all(|&p| p == Rgb888::BLACK),
        "a glyph fully above the content rect must not touch the framebuffer at all"
    );
}

#[test]
fn blit_glyphs_clips_a_glyph_straddling_the_content_rects_top_edge() {
    let mut fb = Framebuffer::new();
    let origin = (20, 30);
    let glyph = opaque_glyph_at(0, -(GLYPH_SIZE_PX / 2));

    blit_glyphs_colored(&mut fb, &[glyph], origin, (200, 32), &TEST_GLYPH_COLORS);

    let row_above_content = usize::try_from(origin.1 - 1).unwrap();
    let first_content_row = usize::try_from(origin.1).unwrap();
    let first_content_column = usize::try_from(origin.0).unwrap();
    assert_eq!(
        fb.pixel(first_content_column, row_above_content),
        Some(Rgb888::BLACK)
    );
    assert_ne!(
        fb.pixel(first_content_column, first_content_row),
        Some(Rgb888::BLACK)
    );
}

#[test]
fn blit_glyphs_clips_a_glyph_past_the_content_rects_right_or_bottom_edge() {
    let mut fb = Framebuffer::new();
    let origin = (0, 0);
    let content_size = (10, 10);
    let glyph = opaque_glyph_at(0, 0);

    blit_glyphs_colored(&mut fb, &[glyph], origin, content_size, &TEST_GLYPH_COLORS);

    let inside = (content_size.0 / 2, content_size.1 / 2);
    let past_right_edge = (content_size.0 + 2, inside.1);
    let past_bottom_edge = (inside.0, content_size.1 + 2);
    assert_ne!(pixel_at(&fb, inside), Some(Rgb888::BLACK));
    assert_eq!(pixel_at(&fb, past_right_edge), Some(Rgb888::BLACK));
    assert_eq!(pixel_at(&fb, past_bottom_edge), Some(Rgb888::BLACK));
}

#[test]
fn blit_glyphs_draws_a_fully_in_bounds_glyph_unclipped() {
    let mut fb = Framebuffer::new();
    let origin = (10, 10);
    let glyph = opaque_glyph_at(0, 0);

    blit_glyphs_colored(&mut fb, &[glyph], origin, (200, 100), &TEST_GLYPH_COLORS);

    for y in origin.1..origin.1 + GLYPH_SIZE_PX {
        for x in origin.0..origin.0 + GLYPH_SIZE_PX {
            let x = usize::try_from(x).unwrap();
            let y = usize::try_from(y).unwrap();
            assert_ne!(
                fb.pixel(x, y),
                Some(Rgb888::BLACK),
                "({x}, {y}) is within the fully-visible glyph and content rect"
            );
        }
    }
}

#[test]
fn blit_glyphs_clips_cell_padding_past_the_glyph_advance_width() {
    // Upstream `CopyGlyphToWindow` copies only `gCurGlyph.width` columns
    // (`pokeemerald/src/text.c:608-609`); latin_narrow.png glyph 0xCD
    // (width 5) carries stroke pixels at local x=8..11.
    let mut fb = Framebuffer::new();
    let origin = (10, 10);
    let mut pixels = [0u8; GLYPH_PIXELS];
    pixels[3 * 16 + 8] = OPAQUE_GLYPH_PALETTE_INDEX;
    pixels[3 * 16 + 4] = OPAQUE_GLYPH_PALETTE_INDEX;
    let glyph = RevealedGlyph {
        x: 0,
        y: 0,
        glyph: Glyph {
            advance_width: 5,
            pixels,
        },
        colors: TextColors::default(),
        raster_height: 15,
    };

    blit_glyphs_colored(&mut fb, &[glyph], origin, (200, 100), &TEST_GLYPH_COLORS);

    assert_eq!(
        pixel_at(&fb, (origin.0 + 4, origin.1 + 3)),
        Some(OPAQUE_GLYPH_COLOR),
        "the last in-width column stays painted"
    );
    assert_eq!(
        pixel_at(&fb, (origin.0 + 8, origin.1 + 3)),
        Some(Rgb888::BLACK)
    );
}

#[test]
fn blit_glyphs_draws_nothing_for_a_zero_width_glyph() {
    let mut fb = Framebuffer::new();
    let mut glyph = opaque_glyph_at(0, 0);
    glyph.glyph.advance_width = 0;

    blit_glyphs_colored(&mut fb, &[glyph], (10, 10), (200, 100), &TEST_GLYPH_COLORS);

    assert_eq!(pixel_at(&fb, (10, 10)), Some(Rgb888::BLACK));
}

#[test]
fn blit_glyphs_skips_a_glyph_at_the_i32_maximum_without_overflowing() {
    let mut fb = Framebuffer::new();
    let glyph = opaque_glyph_at(i32::MAX, i32::MAX);

    blit_glyphs_colored(&mut fb, &[glyph], (0, 0), (200, 32), &TEST_GLYPH_COLORS);

    assert!(fb.pixels().iter().all(|&p| p == Rgb888::BLACK));
}

const ICON_FIRST_COLOR: Rgb888 = Rgb888 { r: 1, g: 2, b: 3 };
const ICON_SECOND_COLOR: Rgb888 = Rgb888 { r: 4, g: 5, b: 6 };
const ICON_THIRD_COLOR: Rgb888 = Rgb888 { r: 7, g: 8, b: 9 };
const ICON_CONTENT_SIZE: (i32, i32) = (200, 32);
const ICON_ORIGIN: (i32, i32) = (20, 30);
/// Icon `A` (id 0, tile 0, 8x12), drawn at the window origin.
const ICON_A_AT_ORIGIN: KeypadIconPlacement = KeypadIconPlacement {
    x: 0,
    y: 0,
    id: 0,
    width: 8,
    height: 12,
};

/// A window palette whose slots 1 to 3 are distinct and whose glyph-role
/// colors differ from all of them, so an icon recoloured through the
/// glyph roles is caught.
fn icon_palette() -> Vec<Rgb888> {
    let mut palette = vec![Rgb888::BLACK; 16];
    palette[1] = ICON_FIRST_COLOR;
    palette[2] = ICON_SECOND_COLOR;
    palette[3] = ICON_THIRD_COLOR;
    palette
}

fn compose_icon_ops(ops: &[WindowOp], icons: &KeypadIconSheet) -> Framebuffer {
    let mut fb = Framebuffer::new();
    compose_window_ops(
        &mut fb,
        ops,
        ICON_ORIGIN,
        ICON_CONTENT_SIZE,
        icons,
        &icon_palette(),
        WindowBackdrop::message_box(None, None),
    );
    fb
}

#[test]
fn a_keypad_icon_copies_window_palette_indices_and_skips_zero() {
    let icons = test_keypad_icons(&[(0, 0, 1), (1, 0, 2), (2, 0, 3), (7, 11, 2)]);

    let fb = compose_icon_ops(&[WindowOp::KeypadIcon(ICON_A_AT_ORIGIN)], &icons);

    // Index 1 is the window palette's slot 1, not the glyph foreground role.
    assert_eq!(pixel_at(&fb, (20, 30)), Some(ICON_FIRST_COLOR));
    assert_eq!(pixel_at(&fb, (21, 30)), Some(ICON_SECOND_COLOR));
    assert_eq!(pixel_at(&fb, (22, 30)), Some(ICON_THIRD_COLOR));
    assert_eq!(pixel_at(&fb, (27, 41)), Some(ICON_SECOND_COLOR));
    assert_eq!(pixel_at(&fb, (23, 30)), Some(Rgb888::BLACK), "index 0");
}

#[test]
fn a_keypad_icon_is_drawn_at_its_reported_position_and_confined_to_its_size() {
    // Marks one pixel right of and one below icon A's 8x12 rectangle.
    let icons = test_keypad_icons(&[(0, 0, 2), (8, 0, 3), (0, 12, 3)]);
    let placement = KeypadIconPlacement {
        x: 10,
        y: 4,
        ..ICON_A_AT_ORIGIN
    };

    let fb = compose_icon_ops(&[WindowOp::KeypadIcon(placement)], &icons);

    assert_eq!(pixel_at(&fb, (30, 34)), Some(ICON_SECOND_COLOR));
    assert_eq!(pixel_at(&fb, (38, 34)), Some(Rgb888::BLACK), "past width");
    assert_eq!(pixel_at(&fb, (30, 46)), Some(Rgb888::BLACK), "past height");
    assert_eq!(pixel_at(&fb, (20, 30)), Some(Rgb888::BLACK), "origin");
}

#[test]
fn a_keypad_icon_on_the_third_tile_row_reads_the_sheet_at_its_own_origin() {
    // Icon 10 (UPDOWN) is tile 0x20: sheet position (0, 16).
    let icons = test_keypad_icons(&[(0, 16, 3), (0, 0, 2)]);
    let placement = KeypadIconPlacement {
        id: 10,
        ..ICON_A_AT_ORIGIN
    };

    let fb = compose_icon_ops(&[WindowOp::KeypadIcon(placement)], &icons);

    assert_eq!(pixel_at(&fb, (20, 30)), Some(ICON_THIRD_COLOR));
}

#[test]
fn a_keypad_icon_is_clipped_to_the_content_rect() {
    let rows: Vec<(u32, u32, u8)> = (0..12).map(|y| (0, y, 2)).collect();
    let icons = test_keypad_icons(&rows);
    let above = KeypadIconPlacement {
        y: -6,
        ..ICON_A_AT_ORIGIN
    };

    let fb = compose_icon_ops(&[WindowOp::KeypadIcon(above)], &icons);

    assert_eq!(
        pixel_at(&fb, (20, 29)),
        Some(Rgb888::BLACK),
        "above the window"
    );
    assert_eq!(pixel_at(&fb, (20, 30)), Some(ICON_SECOND_COLOR));
    assert_eq!(pixel_at(&fb, (20, 35)), Some(ICON_SECOND_COLOR));
    assert_eq!(
        pixel_at(&fb, (20, 36)),
        Some(Rgb888::BLACK),
        "past the icon"
    );

    let past_right = KeypadIconPlacement {
        x: ICON_CONTENT_SIZE.0 - 1,
        ..ICON_A_AT_ORIGIN
    };
    let fb = compose_icon_ops(&[WindowOp::KeypadIcon(past_right)], &icons);
    assert_eq!(pixel_at(&fb, (219, 30)), Some(ICON_SECOND_COLOR));
    assert_eq!(pixel_at(&fb, (220, 30)), Some(Rgb888::BLACK), "outside");
}

#[test]
fn a_later_clear_span_erases_an_earlier_keypad_icon() {
    let icons = test_keypad_icons(&[(0, 0, 2)]);
    let ops = [
        WindowOp::KeypadIcon(ICON_A_AT_ORIGIN),
        WindowOp::ClearSpan(ClearedSpan {
            x: 0,
            y: 0,
            width: 8,
            height: 12,
            colors: TextColors::default(),
        }),
    ];

    let fb = compose_icon_ops(&ops, &icons);

    assert_eq!(pixel_at(&fb, (20, 30)), Some(Rgb888::BLACK));
}

#[test]
fn a_window_scroll_moves_a_keypad_icon() {
    let mut op = WindowOp::KeypadIcon(ICON_A_AT_ORIGIN);

    op.shift_y(-4);

    assert_eq!(
        op,
        WindowOp::KeypadIcon(KeypadIconPlacement {
            y: -4,
            ..ICON_A_AT_ORIGIN
        })
    );
}

#[test]
fn restore_cleared_span_skips_a_span_reaching_past_the_i32_maximum() {
    let mut fb = Framebuffer::new();
    let background = fb.clone();
    let span = ClearedSpan {
        x: i32::MAX - 10,
        y: i32::MAX,
        width: 255,
        height: 14,
        colors: TextColors::default(),
    };

    restore_cleared_span(&mut fb, &background, span, (0, 0), (200, 32));

    assert!(fb.pixels().iter().all(|&p| p == Rgb888::BLACK));
}

#[test]
fn final_frame_tile_replaces_transparent_pixels_in_a_superseded_tile() {
    let pixels = fill_then_border_sheet();
    let sheet = frame_sheet(&pixels);
    let palette = test_palette();
    let tiles = [
        FrameTile {
            col: 0,
            row: 0,
            tile: FILL_TILE_ID,
            v_flip: false,
        },
        FrameTile {
            col: 0,
            row: 0,
            tile: BORDER_TILE_ID,
            v_flip: false,
        },
    ];

    let mut fb = Framebuffer::new();
    blit_frame_tiles(&mut fb, &tiles, sheet, &palette);

    assert_eq!(fb.pixel(0, 0), Some(BORDER_COLOR));
    for y in 1..TILE_SIZE {
        assert_eq!(
            fb.pixel(0, y),
            Some(Rgb888::BLACK),
            "row {y} must not still show the superseded fill tile's pixel"
        );
    }
}

#[test]
fn blit_frame_tiles_draws_every_tile_when_no_two_share_a_cell() {
    let pixels = fill_then_border_sheet();
    let sheet = frame_sheet(&pixels);
    let palette = test_palette();
    let first_cell = FrameTile {
        col: 0,
        row: 0,
        tile: FILL_TILE_ID,
        v_flip: false,
    };
    let second_cell = FrameTile {
        col: 5,
        row: 5,
        tile: FILL_TILE_ID,
        v_flip: false,
    };
    let tiles = [first_cell, second_cell];

    let mut fb = Framebuffer::new();
    blit_frame_tiles(&mut fb, &tiles, sheet, &palette);

    let second_x = usize::try_from(second_cell.col * TILE_SIZE_PX).unwrap();
    let second_y = usize::try_from(second_cell.row * TILE_SIZE_PX).unwrap();
    assert_eq!(fb.pixel(0, 0), Some(FILL_COLOR));
    assert_eq!(fb.pixel(second_x, second_y), Some(FILL_COLOR));
}

// `WIDTH` is 240 == 15 * 2^4, so this `y` makes `y * WIDTH` a multiple
// of `2^usize::BITS`: an unchecked index would wrap back to the origin.
#[test]
fn coverage_rejects_out_of_range_y_that_would_alias_a_painted_pixel() {
    let mut coverage = Coverage::recording();
    coverage.mark(0, 0);
    let wrapping_y = 1usize << (usize::BITS - 4);

    assert!(coverage.is_painted(0, 0));
    assert!(!coverage.is_painted(0, wrapping_y));
}

#[test]
fn coverage_mark_rejects_out_of_range_y_without_touching_real_pixels() {
    let mut coverage = Coverage::recording();
    let wrapping_y = 1usize << (usize::BITS - 4);

    coverage.mark(0, usize::MAX);
    coverage.mark(0, wrapping_y);

    assert!(!coverage.is_painted(0, 0));
}

/// The arrow fills its 8x16 rectangle with the window background first
/// (`FillWindowPixelRect`, `text.c:800-817`), then blits its frame with
/// index 0 transparent; rows past the content bounds are clipped.
#[test]
fn a_down_arrow_erases_its_rectangle_then_draws_its_frame_clipped_to_the_window() {
    let sheet = test_down_arrow(2);
    // Frame 3 marks row 3. The window's bottom edge is at row 4 of the
    // content, so a rectangle starting at row 2 keeps only two rows.
    let arrow = WindowOp::DownArrow(sheet.draw(1, 2, 3, TextColors::default()));
    let background = Rgb888 { r: 9, g: 9, b: 9 };
    let mut fb = Framebuffer::new();
    fb.fill(background);
    let content = (20, 4);
    let stale = WindowOp::Glyph(Box::new(opaque_glyph_at(0, 0)));

    compose_window_ops(
        &mut fb,
        &[stale, arrow],
        (0, 0),
        content,
        &test_keypad_icons(&[]),
        &icon_palette(),
        WindowBackdrop::message_box(None, None),
    );

    // The marker lands on row 2 + 3 = 5, outside the 4-row window: it is clipped,
    // and the glyph pixels the erase covered are restored to the background.
    assert_eq!(
        pixel_at(&fb, (1, 2)),
        Some(background),
        "erased glyph pixel"
    );
    assert_eq!(pixel_at(&fb, (1, 5)), Some(background), "clipped marker");
    assert_eq!(
        pixel_at(&fb, (0, 0)),
        Some(ICON_SECOND_COLOR),
        "the glyph outside the arrow rectangle stays"
    );
}

/// `FillWindowPixelRect` writes `bgColor` whatever it is
/// (`text.c:800-807`, `:838-849`): a transparent background shows the
/// scene under the window, for the draw and for the erase alike, and any
/// other index paints that palette entry.
#[test]
fn a_down_arrow_and_its_erase_fill_with_the_printer_background() {
    let transparent = TextColors {
        background: 0,
        ..TextColors::default()
    };
    let painted = TextColors {
        background: 3,
        ..TextColors::default()
    };
    let window = |colors| ArrowWindow {
        cursor: (0, 0),
        colors,
        content_height: 32,
    };
    let scene_color = Rgb888 { r: 5, g: 6, b: 7 };
    let mut scene = Framebuffer::new();
    scene.fill(scene_color);
    let stale = || WindowOp::Glyph(Box::new(opaque_glyph_at(0, 0)));
    let compose = |ops: &[WindowOp]| {
        let mut fb = Framebuffer::new();
        compose_window_ops(
            &mut fb,
            ops,
            (0, 0),
            (20, 32),
            &test_keypad_icons(&[]),
            &icon_palette(),
            WindowBackdrop::message_box(None, Some(&scene)),
        );
        fb
    };
    let sheet = test_blank_down_arrow();

    // Arm, then draw.
    let mut arrow = PromptArrow::default();
    let mut ops = vec![stale()];
    arrow.tick(
        &TickEvent::AwaitingScroll,
        window(transparent),
        &sheet,
        &mut ops,
    );
    arrow.tick(
        &TickEvent::AwaitingScroll,
        window(transparent),
        &sheet,
        &mut ops,
    );
    assert!(matches!(ops.last(), Some(WindowOp::DownArrow(_))));
    assert!(needs_scene(&ops, None));
    assert_eq!(pixel_at(&compose(&ops), (1, 2)), Some(scene_color));

    // The confirm erases with the same fill, not a `ClearSpan`, which
    // would skip a transparent background and leave the glyph.
    arrow.tick(
        &TickEvent::ScrollStarted,
        window(transparent),
        &sheet,
        &mut ops,
    );
    assert!(matches!(ops.last(), Some(WindowOp::ScrollFill(_))));
    assert!(needs_scene(&ops, None));
    assert_eq!(pixel_at(&compose(&ops), (1, 2)), Some(scene_color));

    let mut arrow = PromptArrow::default();
    let mut ops = vec![stale()];
    arrow.tick(
        &TickEvent::AwaitingScroll,
        window(painted),
        &sheet,
        &mut ops,
    );
    arrow.tick(
        &TickEvent::AwaitingScroll,
        window(painted),
        &sheet,
        &mut ops,
    );
    assert!(!needs_scene(&ops, None));
    assert_eq!(pixel_at(&compose(&ops), (1, 2)), Some(ICON_THIRD_COLOR));
}

/// The window bitmap clips the arrow at its bottom edge when it is drawn,
/// so a later scroll brings none of the cut rows back
/// ([`WindowOp::clipped_below`]).
#[test]
fn a_down_arrow_is_cut_at_the_window_bottom_when_it_is_drawn() {
    let window = ArrowWindow {
        cursor: (0, 24),
        colors: TextColors::default(),
        content_height: 32,
    };
    let sheet = test_down_arrow(2);
    let mut arrow = PromptArrow::default();
    let mut ops = Vec::new();
    arrow.tick(&TickEvent::AwaitingScroll, window, &sheet, &mut ops);
    arrow.tick(&TickEvent::AwaitingScroll, window, &sheet, &mut ops);
    let Some(WindowOp::DownArrow(drawn)) = ops.last() else {
        panic!("the second waiting frame draws the arrow");
    };
    assert_eq!(drawn.rect().height, 8);
    assert_eq!(drawn.pixel(0, 7), Some(0));
    assert_eq!(drawn.pixel(0, 8), None, "a row below the window");

    let below = WindowOp::DownArrow(sheet.draw(0, 32, 0, TextColors::default()));
    assert_eq!(below.clipped_below(32), None);
}

#[test]
fn a_window_scroll_moves_a_down_arrow_with_its_window() {
    let mut op = WindowOp::DownArrow(test_down_arrow(2).draw(4, 20, 0, TextColors::default()));
    op.shift_y(-16);
    let WindowOp::DownArrow(arrow) = op else {
        unreachable!()
    };
    assert_eq!((arrow.x, arrow.y), (4, 4));
}

const WINDOW_HEIGHT_PX: i32 = 32;

fn icon_at(y: i32) -> WindowOp {
    WindowOp::KeypadIcon(KeypadIconPlacement {
        x: 0,
        y,
        id: 0,
        width: 8,
        height: 12,
    })
}

#[test]
fn a_keypad_icon_keeps_only_the_rows_inside_the_window() {
    assert_eq!(
        icon_at(20).clipped_below(WINDOW_HEIGHT_PX),
        Some(icon_at(20))
    );
    let Some(WindowOp::KeypadIcon(partial)) = icon_at(28).clipped_below(WINDOW_HEIGHT_PX) else {
        panic!("an icon straddling the edge keeps its top rows");
    };
    assert_eq!(partial.height, 4);
    assert_eq!(
        icon_at(WINDOW_HEIGHT_PX).clipped_below(WINDOW_HEIGHT_PX),
        None
    );
}

#[test]
fn a_cleared_span_is_cut_at_the_window_bottom() {
    let span = |y| {
        WindowOp::ClearSpan(ClearedSpan {
            x: 0,
            y,
            width: 8,
            height: 16,
            colors: TextColors::default(),
        })
    };
    let Some(WindowOp::ClearSpan(partial)) = span(24).clipped_below(WINDOW_HEIGHT_PX) else {
        panic!("a span straddling the edge keeps its top rows");
    };
    assert_eq!(partial.height, 8);
    assert_eq!(span(WINDOW_HEIGHT_PX).clipped_below(WINDOW_HEIGHT_PX), None);
}

#[test]
fn a_glyph_loses_the_rows_below_the_window_and_is_dropped_when_wholly_outside() {
    let painted_rows = |y| {
        let op = WindowOp::Glyph(Box::new(opaque_glyph_at(0, y)));
        let Some(WindowOp::Glyph(glyph)) = op.clipped_below(WINDOW_HEIGHT_PX) else {
            return None;
        };
        Some(
            glyph
                .glyph
                .pixels
                .chunks(GLYPH_SIZE)
                .filter(|row| row.iter().any(|&pixel| pixel != 0))
                .count(),
        )
    };
    assert_eq!(painted_rows(0), Some(GLYPH_SIZE));
    assert_eq!(painted_rows(WINDOW_HEIGHT_PX - 5), Some(5));
    assert_eq!(painted_rows(WINDOW_HEIGHT_PX), None);
}
