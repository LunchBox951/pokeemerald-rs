//! Draws text-window frames, revealed glyphs, keypad icons, and the page-prompt
//! down arrow directly into framebuffers.
//!
//! Revealed glyphs have pixel positions inside a window, so they do not fit
//! the tile-aligned background compositor. Glyphs, keypad icons, and frame
//! tiles all draw with colors read from the loaded window palette
//! `(behavioral-fidelity)`.
//!
//! # Page-prompt down arrow
//!
//! `TextPrinterWaitWithDownArrow` draws an 8x16 arrow at the printer cursor
//! while a `\p` or `\l` prompt waits for A or B, and `TextPrinterClearDownArrow`
//! removes it (`pokeemerald/src/text.c:787-882`). [`PromptArrow`] holds that
//! pacing and records the arrow in the same ordered [`WindowOp`] list as the
//! glyphs, so a dialog, the intro scene and the battle message window share one
//! path. The battle window draws the dark sheet (`useAlternateDownArrow`,
//! `pokeemerald/src/battle_message.c:2997-3000`, `src/text.c:808-817`).

use assets::fonts::GlyphSource;
use assets::pack::{ImageRef, TextPrinterDownArrow};
use assets::KeypadIconSheet;
use engine::text::render::{
    ClearedSpan, KeypadIconPlacement, Printer, RevealedGlyph, TextColors, TickEvent,
};
use engine::text::window::{self as msgwin, FrameTile};
use rendering::{Bgr555, Framebuffer, Rgb888};

/// Palette indices upstream's message printers select for text:
/// `TEXT_COLOR_DARK_GRAY` (foreground) and `TEXT_COLOR_LIGHT_GRAY` (shadow)
/// (`pokeemerald/src/menu.c:191-201`,
/// `pokeemerald/include/constants/characters.h:234-237`) -- indices into the
/// palette `LoadMessageBoxGfx` loads for the window
/// (`pokeemerald/src/text_window.c:93-97`). They are [`TextColors::default`]'s
/// fields; a printer's inline `COLOR`/`SHADOW` controls override them per
/// glyph through [`GlyphColors::Palette`].
const MESSAGE_BOX_FOREGROUND_PALETTE_INDEX: usize = TextColors::MESSAGE_BOX.foreground as usize;
const MESSAGE_BOX_SHADOW_PALETTE_INDEX: usize = TextColors::MESSAGE_BOX.shadow as usize;
/// The window-interior palette index the message box is filled with before
/// any text prints (`TEXT_COLOR_WHITE`).
const MESSAGE_BOX_BACKGROUND_PALETTE_INDEX: u8 = TextColors::MESSAGE_BOX.background;

/// What lies under a window's text: the interior it starts from, the latest
/// whole-window fill, and the scene a transparent fill shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WindowBackdrop<'a> {
    /// The palette index the window's interior already shows before any op
    /// replays (the message box's frame interior, or a window's initial
    /// `FillWindowPixelBuffer` colour). An erase with this index restores the
    /// pre-glyph framebuffer; any other opaque index paints its palette entry.
    pub(crate) interior: u8,
    /// The colours the latest whole-window clear erased with
    /// (`Printer::cleared_window_colors`).
    pub(crate) fill: Option<TextColors>,
    /// The framebuffer as it was before the window and its surroundings were
    /// drawn, which a transparent (index 0) fill or scroll fill shows
    /// ([`needs_scene`]).
    pub(crate) scene: Option<&'a Framebuffer>,
}

impl<'a> WindowBackdrop<'a> {
    /// A message box, whose interior is `TEXT_COLOR_WHITE` (index 1).
    pub(crate) const fn message_box(
        fill: Option<TextColors>,
        scene: Option<&'a Framebuffer>,
    ) -> Self {
        Self {
            interior: MESSAGE_BOX_BACKGROUND_PALETTE_INDEX,
            fill,
            scene,
        }
    }
}

/// Glyph-role color slots [`blit_glyphs_colored`] indexes a revealed glyph's
/// pixel through -- distinct from the palette indices above.
const GLYPH_COLOR_COUNT: usize = 4;
const GLYPH_BACKGROUND_INDEX: usize = 0;
/// Glyph value the real fonts use for the rest of a cell's background.
const GLYPH_CELL_BACKGROUND_INDEX: usize = 3;
const GLYPH_FOREGROUND_INDEX: usize = 1;
const GLYPH_SHADOW_INDEX: usize = 2;

mod glyph_colors;
pub(crate) use glyph_colors::GlyphColors;

const TILE_SIZE: usize = msgwin::TILE_SIZE as usize;
const TILE_SIZE_PX: i32 = msgwin::TILE_SIZE.cast_signed();
const GLYPH_SIZE: usize = assets::fonts::GLYPH_SIZE as usize;
// GBA hardware sizes: deriving alone would let a source-constant slip
// resize every frame and glyph in lockstep and still pass the tests.
const _: () = assert!(TILE_SIZE == 8 && GLYPH_SIZE == 16);
const TRANSPARENT_PALETTE_INDEX: usize = 0;
const FRAME_TILE_BIT_DEPTH: u8 = 4;

/// Window-local text origin `AddTextPrinterParameterized2` gives every message
/// printer: `x = currentX = 0`, `y = currentY = 1` (`pokeemerald/src/menu.c:169-180`).
pub(crate) const STANDARD_PRINTER_ORIGIN: (i32, i32) = (0, 1);

/// Screen origin of the standard field message box's content.
pub(crate) const STANDARD_BOX_SCREEN_ORIGIN: (i32, i32) = (
    msgwin::STANDARD_TILEMAP_LEFT * TILE_SIZE_PX,
    msgwin::STANDARD_TILEMAP_TOP * TILE_SIZE_PX,
);

/// Pixel size of the standard field message box's content.
pub(crate) const STANDARD_BOX_CONTENT_SIZE_PX: (i32, i32) = (
    msgwin::STANDARD_CONTENT_WIDTH * TILE_SIZE_PX,
    msgwin::STANDARD_CONTENT_HEIGHT * TILE_SIZE_PX,
);

/// Which framebuffer pixels a blit actually painted.
#[derive(Debug, Clone)]
pub(crate) struct Coverage {
    painted_pixels: Vec<bool>,
}

impl Coverage {
    /// A tracker sized to the framebuffer, with nothing painted yet.
    pub(crate) fn recording() -> Self {
        Self {
            painted_pixels: vec![false; Framebuffer::WIDTH * Framebuffer::HEIGHT],
        }
    }

    const fn disabled() -> Self {
        Self {
            painted_pixels: Vec::new(),
        }
    }

    /// Whether a blit painted this pixel. A disabled tracker and an
    /// out-of-range coordinate both answer `false`.
    pub(crate) fn is_painted(&self, x: usize, y: usize) -> bool {
        if x >= Framebuffer::WIDTH || y >= Framebuffer::HEIGHT {
            return false;
        }
        self.painted_pixels
            .get(y * Framebuffer::WIDTH + x)
            .copied()
            .unwrap_or(false)
    }

    fn mark(&mut self, x: usize, y: usize) {
        if x >= Framebuffer::WIDTH || y >= Framebuffer::HEIGHT {
            return;
        }
        if let Some(slot) = self.painted_pixels.get_mut(y * Framebuffer::WIDTH + x) {
            *slot = true;
        }
    }
}

/// Draws the final frame tile assigned to each cell.
pub(crate) fn blit_frame_tiles(
    fb: &mut Framebuffer,
    tiles: &[FrameTile],
    sheet: ImageRef<'_>,
    palette: &[Rgb888],
) {
    blit_frame_tiles_tracked(fb, &mut Coverage::disabled(), tiles, sheet, palette);
}

/// Draws frame tiles and records their opaque pixels.
pub(crate) fn blit_frame_tiles_tracked(
    fb: &mut Framebuffer,
    coverage: &mut Coverage,
    tiles: &[FrameTile],
    sheet: ImageRef<'_>,
    palette: &[Rgb888],
) {
    for (tile_index, tile) in tiles.iter().enumerate() {
        // A later tilemap assignment replaces the entire cell, including transparent pixels.
        let is_superseded = tiles[tile_index + 1..]
            .iter()
            .any(|later| later.col == tile.col && later.row == tile.row);
        if is_superseded {
            continue;
        }

        let Some(pixels) = msgwin::tile_pixels_flipped(sheet, tile.tile, tile.v_flip) else {
            continue;
        };
        let origin_x = tile.col * TILE_SIZE_PX;
        let origin_y = tile.row * TILE_SIZE_PX;
        for local_y in 0..TILE_SIZE {
            for local_x in 0..TILE_SIZE {
                let palette_index = usize::from(pixels[local_y * TILE_SIZE + local_x]);
                if palette_index == TRANSPARENT_PALETTE_INDEX {
                    continue;
                }
                let Some(&color) = palette.get(palette_index) else {
                    continue;
                };
                let (Ok(dx), Ok(dy)) = (i32::try_from(local_x), i32::try_from(local_y)) else {
                    continue;
                };
                set_pixel_checked(fb, coverage, origin_x + dx, origin_y + dy, color);
            }
        }
    }
}

/// Draws revealed glyphs inside a window's content bounds using caller-supplied colors.
pub(crate) fn blit_glyphs_colored<'a>(
    fb: &mut Framebuffer,
    glyphs: &[RevealedGlyph],
    origin: (i32, i32),
    content_size: (i32, i32),
    colors: impl Into<GlyphColors<'a>>,
) {
    blit_glyphs_colored_tracked(
        fb,
        &mut Coverage::disabled(),
        glyphs,
        origin,
        content_size,
        colors,
    );
}

/// Draws revealed glyphs and records their opaque pixels.
pub(crate) fn blit_glyphs_colored_tracked<'a>(
    fb: &mut Framebuffer,
    coverage: &mut Coverage,
    glyphs: &[RevealedGlyph],
    origin: (i32, i32),
    content_size: (i32, i32),
    colors: impl Into<GlyphColors<'a>>,
) {
    let colors = colors.into();
    let (content_width, content_height) = content_size;
    for revealed in glyphs {
        // `CopyGlyphToWindow` copies only `gCurGlyph.width` columns
        // (`pokeemerald/src/text.c:608-609`); the cell's right-hand padding is
        // not drawn. The rows were already clipped to the font's
        // `gCurGlyph.height` when the printer produced the glyph
        // (`Glyph::clipped_to_height`).
        let copied_width = GLYPH_SIZE.min(usize::from(revealed.glyph.advance_width));
        for pixel_y in 0..GLYPH_SIZE {
            for pixel_x in 0..copied_width {
                let value = revealed.glyph.pixels[pixel_y * GLYPH_SIZE + pixel_x];
                let Some(color) = colors.resolve(revealed, value, pixel_x, pixel_y) else {
                    continue;
                };
                let (Ok(pixel_x), Ok(pixel_y)) = (i32::try_from(pixel_x), i32::try_from(pixel_y))
                else {
                    continue;
                };
                let (Some(content_x), Some(content_y)) = (
                    revealed.x.checked_add(pixel_x),
                    revealed.y.checked_add(pixel_y),
                ) else {
                    continue;
                };
                if content_x < 0
                    || content_y < 0
                    || content_x >= content_width
                    || content_y >= content_height
                {
                    continue;
                }
                let screen_x = origin.0 + content_x;
                let screen_y = origin.1 + content_y;
                set_pixel_checked(fb, coverage, screen_x, screen_y, color);
            }
        }
    }
}

/// Draws one keypad icon at its window-local placement, clipped to the
/// content bounds the same way [`blit_glyphs_colored_tracked`] clips a glyph.
///
/// Upstream's `DrawKeypadIcon` blits the sheet rectangle with colour key `0`
/// and copies every other index unchanged into the window
/// (`pokeemerald/src/text.c:1609-1623`, `pokeemerald/src/window.c:398-413`), so
/// an icon pixel indexes the whole window `palette` directly rather than the
/// printer's glyph-role colours.
fn blit_keypad_icon(
    fb: &mut Framebuffer,
    icon: KeypadIconPlacement,
    icons: &KeypadIconSheet,
    palette: &[Rgb888],
    origin: (i32, i32),
    content_size: (i32, i32),
) {
    blit_indexed_rect(
        fb,
        (icon.x, icon.y),
        (u32::from(icon.width), u32::from(icon.height)),
        |x, y| icons.pixel(icon.id, x, y),
        palette,
        origin,
        content_size,
    );
}

/// Draws a `size` rectangle of window-palette indices at window-local `at`,
/// skipping the transparent index `0` and clipping to the content bounds.
/// `pixel_at(x, y)` reads the rectangle's own `(x, y)` offset.
fn blit_indexed_rect(
    fb: &mut Framebuffer,
    at: (i32, i32),
    size: (u32, u32),
    pixel_at: impl Fn(u32, u32) -> Option<u8>,
    palette: &[Rgb888],
    origin: (i32, i32),
    content_size: (i32, i32),
) {
    let (content_width, content_height) = content_size;
    for pixel_y in 0..size.1 {
        for pixel_x in 0..size.0 {
            let Some(palette_index) = pixel_at(pixel_x, pixel_y) else {
                continue;
            };
            if usize::from(palette_index) == TRANSPARENT_PALETTE_INDEX {
                continue;
            }
            let Some(&color) = palette.get(usize::from(palette_index)) else {
                continue;
            };
            let (Ok(pixel_x), Ok(pixel_y)) = (i32::try_from(pixel_x), i32::try_from(pixel_y))
            else {
                continue;
            };
            let (Some(content_x), Some(content_y)) =
                (at.0.checked_add(pixel_x), at.1.checked_add(pixel_y))
            else {
                continue;
            };
            if content_x < 0
                || content_y < 0
                || content_x >= content_width
                || content_y >= content_height
            {
                continue;
            }
            set_pixel_checked(
                fb,
                &mut Coverage::disabled(),
                origin.0 + content_x,
                origin.1 + content_y,
                color,
            );
        }
    }
}

/// One retained window effect, in the order the printer produced it.
///
/// A dialog or intro scene keeps these instead of a flat glyph list so a
/// `CLEAR`/`CLEAR_TO` can restore only its own rectangle -- including one
/// that lands mid-glyph after a backward cursor move -- while glyphs
/// revealed later still draw on top of the restored patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WindowOp {
    /// A glyph the printer revealed. Boxed: [`RevealedGlyph`] carries a full
    /// glyph bitmap, dwarfing [`ClearedSpan`] and bloating every `WindowOp`.
    Glyph(Box<RevealedGlyph>),
    /// A span a `CLEAR`/`CLEAR_TO` control erased (`Printer::cleared_span`).
    ClearSpan(ClearedSpan),
    /// A keypad icon the printer placed (`Printer::keypad_icon`).
    KeypadIcon(KeypadIconPlacement),
    /// The page-prompt down arrow ([`PromptArrow`]). Its rectangle is filled
    /// the way a `ScrollFill` is before the frame lands.
    DownArrow(Box<DownArrowDraw>),
    /// The rows a window scroll exposed ([`scroll_window_ops`]), or the
    /// rectangle `TextPrinterClearDownArrow` erased ([`PromptArrow`]), filled
    /// with the background in force. Unlike a `ClearSpan`, a background of
    /// index 0 writes transparent pixels, as `ScrollWindow`'s `PIXEL_FILL(0)`
    /// and `FillWindowPixelRect` do.
    ScrollFill(ClearedSpan),
}

/// Scrolls a window's retained `ops` up by `dy` and fills the rows that
/// scroll into view with `colors.background`, as `ScrollWindow` does with
/// `PIXEL_FILL(bgColor)` (`pokeemerald/src/text.c:1196-1201`).
///
/// The fill is a [`WindowOp::ScrollFill`] across the content width at the
/// bottom `dy` rows, so a later scroll carries it up with everything else.
pub(crate) fn scroll_window_ops(
    ops: &mut Vec<WindowOp>,
    dy: i32,
    colors: TextColors,
    content_size: (i32, i32),
) {
    for op in ops.iter_mut() {
        op.shift_y(-dy);
    }
    ops.push(WindowOp::ScrollFill(ClearedSpan {
        x: 0,
        y: content_size.1.saturating_sub(dy),
        width: content_size.0,
        height: dy,
        colors,
    }));
}

impl WindowOp {
    /// Shifts this op vertically by a window scroll.
    pub(crate) fn shift_y(&mut self, dy: i32) {
        match self {
            Self::Glyph(glyph) => glyph.y = glyph.y.saturating_add(dy),
            Self::ClearSpan(span) | Self::ScrollFill(span) => span.y = span.y.saturating_add(dy),
            Self::KeypadIcon(icon) => icon.y = icon.y.saturating_add(dy),
            Self::DownArrow(arrow) => arrow.y = arrow.y.saturating_add(dy),
        }
    }

    /// This op without its rows at or below a window's bottom edge, or `None`
    /// when nothing of it lies inside a window `content_height` pixels tall.
    /// Rows above the top edge need no clip: a scroll only moves content up,
    /// so they never return.
    ///
    /// Upstream draws into the window bitmap, which clips at its bottom edge
    /// (`CopyGlyphToWindow`, `src/text.c`); `ScrollWindow` later moves only
    /// pixels already in that bitmap, so a row clipped at reveal never comes
    /// back into view. A window that retains ops and replays them after every
    /// scroll shift reproduces that by clipping once, at reveal time, through
    /// this method or [`push_clipped`].
    pub(crate) fn clipped_below(self, content_height: i32) -> Option<Self> {
        match self {
            Self::Glyph(mut revealed) => {
                let visible_rows = content_height.saturating_sub(revealed.y);
                if visible_rows <= 0 {
                    return None;
                }
                let visible_rows = usize::try_from(visible_rows).unwrap_or(usize::MAX);
                if let Some(hidden) = revealed
                    .glyph
                    .pixels
                    .get_mut(visible_rows.saturating_mul(GLYPH_SIZE)..)
                {
                    hidden.fill(0);
                }
                Some(Self::Glyph(revealed))
            }
            Self::ClearSpan(mut span) => {
                span.height = span.height.min(content_height.saturating_sub(span.y));
                (span.height > 0).then_some(Self::ClearSpan(span))
            }
            Self::ScrollFill(mut span) => {
                span.height = span.height.min(content_height.saturating_sub(span.y));
                (span.height > 0).then_some(Self::ScrollFill(span))
            }
            Self::KeypadIcon(mut icon) => {
                let visible_rows = content_height.saturating_sub(icon.y);
                if visible_rows <= 0 {
                    return None;
                }
                icon.height = icon
                    .height
                    .min(u8::try_from(visible_rows).unwrap_or(u8::MAX));
                Some(Self::KeypadIcon(icon))
            }
            Self::DownArrow(mut arrow) => {
                arrow.height = arrow.height.min(content_height.saturating_sub(arrow.y));
                (arrow.height > 0).then_some(Self::DownArrow(arrow))
            }
        }
    }
}

/// Retains `op` in `ops` with the rows below a `content_height`-pixel window
/// removed; an op wholly below it is dropped. See [`WindowOp::clipped_below`].
pub(crate) fn push_clipped(ops: &mut Vec<WindowOp>, op: WindowOp, content_height: i32) {
    if let Some(op) = op.clipped_below(content_height) {
        ops.push(op);
    }
}

const ARROW_WIDTH: u32 = 8;
const ARROW_HEIGHT: u32 = 16;
const ARROW_PIXELS: usize = (ARROW_WIDTH * ARROW_HEIGHT) as usize;
/// `downArrowDelay = 8` after each draw (`pokeemerald/src/text.c:831`): the
/// arrow redraws on every ninth waiting frame.
const ARROW_REDRAW_DELAY: u8 = 8;
/// `downArrowYPosIdx` is a two-bit field (`pokeemerald/include/text.h`).
const ARROW_FRAME_MASK: u8 = 0b11;

/// An owned copy of the printer's down-arrow frames.
///
/// [`TextPrinterDownArrow`] borrows the asset pack; a dialog outlives the
/// pack's borrow, so it keeps its own copy, as it does the keypad-icon sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DownArrowSheet {
    frames: [[u8; ARROW_PIXELS]; TextPrinterDownArrow::FRAME_COUNT],
}

impl DownArrowSheet {
    /// Copies each frame of the pack's validated arrow.
    pub(crate) fn new(arrow: &TextPrinterDownArrow<'_>) -> Self {
        let mut frames = [[0u8; ARROW_PIXELS]; TextPrinterDownArrow::FRAME_COUNT];
        for (index, frame) in frames.iter_mut().enumerate() {
            let index = u8::try_from(index).expect("the frame count is four");
            frame.copy_from_slice(arrow.frame(index).pixels);
        }
        Self { frames }
    }

    fn draw(&self, x: i32, y: i32, frame: u8, colors: TextColors) -> Box<DownArrowDraw> {
        Box::new(DownArrowDraw {
            x,
            y,
            height: ARROW_HEIGHT.cast_signed(),
            colors,
            pixels: self.frames[usize::from(frame & ARROW_FRAME_MASK)],
        })
    }
}

/// One drawing of the down arrow: its window-local top-left corner and the
/// 8x16 frame `TextPrinterDrawDownArrow` blitted there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DownArrowDraw {
    x: i32,
    y: i32,
    /// The rows inside the window: [`ARROW_HEIGHT`] unless the window's
    /// bottom edge cut the arrow ([`WindowOp::clipped_below`]).
    height: i32,
    /// The printer colours when it drew; `colors.background` is the
    /// `bgColor` its rectangle is filled with (`pokeemerald/src/text.c:800-807`).
    colors: TextColors,
    pixels: [u8; ARROW_PIXELS],
}

impl DownArrowDraw {
    /// The rectangle `TextPrinterDrawDownArrow` and
    /// `TextPrinterClearDownArrow` fill with the background first.
    fn rect(&self) -> ClearedSpan {
        ClearedSpan {
            height: self.height,
            ..arrow_rect(self.x, self.y, self.colors)
        }
    }

    fn pixel(&self, x: u32, y: u32) -> Option<u8> {
        if x >= ARROW_WIDTH || y >= ARROW_HEIGHT || i64::from(y) >= i64::from(self.height) {
            return None;
        }
        self.pixels
            .get(usize::try_from(y * ARROW_WIDTH + x).ok()?)
            .copied()
    }
}

const fn arrow_rect(x: i32, y: i32, colors: TextColors) -> ClearedSpan {
    ClearedSpan {
        x,
        y,
        width: ARROW_WIDTH.cast_signed(),
        height: ARROW_HEIGHT.cast_signed(),
        colors,
    }
}

/// The printer state a [`PromptArrow`] reads after a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ArrowWindow {
    /// The printer's cursor *after* the tick (`Printer::cursor`).
    pub(crate) cursor: (i32, i32),
    /// The printer's colours (`Printer::colors`); the background fills the
    /// arrow's rectangle.
    pub(crate) colors: TextColors,
    /// The window's content height, which clips the arrow at reveal time
    /// ([`WindowOp::clipped_below`]).
    pub(crate) content_height: i32,
}

/// Where a waiting prompt's arrow sits and how far its bob has advanced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ArrowWait {
    x: i32,
    y: i32,
    /// `downArrowDelay`.
    delay: u8,
    /// `downArrowYPosIdx`.
    frame: u8,
}

impl ArrowWait {
    /// A wait that has not drawn yet (`TextPrinterInitDownArrowCounters`).
    const fn at(cursor: (i32, i32)) -> Self {
        Self {
            x: cursor.0,
            y: cursor.1,
            delay: 0,
            frame: 0,
        }
    }
}

/// The pacing of `TextPrinterWaitWithDownArrow` for one printer
/// (`pokeemerald/src/text.c:787-882`).
///
/// Feed [`Self::follow`] every [`TickEvent`] of the printer, with the owner's
/// op list. The tick that reaches a `\p` or `\l` only arms the wait, as
/// upstream's `RENDER_UPDATE` does; the arrow first draws one frame later and
/// then redraws every ninth. Confirming a scroll erases the arrow
/// (`TextPrinterClearDownArrow`) with a [`WindowOp::ScrollFill`], since
/// `FillWindowPixelRect` writes a transparent background too
/// (`pokeemerald/src/text.c:838-849`); confirming a page clear empties the
/// window, so the owner's own clear removes it.
///
/// An auto-scroll printer never gets an arrow, but still gets that erase. The
/// select sound effect of `TextPrinterWaitWithDownArrow` is not modelled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PromptArrow {
    wait: Option<ArrowWait>,
}

impl PromptArrow {
    /// Records the arrow effect of one frame of `printer`, which just
    /// returned `event`, into `ops`: the one entry point for its owners.
    pub(crate) fn follow<S: GlyphSource>(
        &mut self,
        printer: &Printer<S>,
        event: &TickEvent,
        content_height: i32,
        sheet: &DownArrowSheet,
        ops: &mut Vec<WindowOp>,
    ) {
        let window = ArrowWindow {
            cursor: printer.cursor(),
            colors: printer.colors(),
            content_height,
        };
        let waiting = matches!(event, TickEvent::AwaitingScroll | TickEvent::AwaitingClear);
        if printer.is_auto_scroll() && waiting {
            // `TextPrinterWaitWithDownArrow` never draws in auto mode, but a
            // scroll prompt's release still erases the arrow's rectangle at
            // the cursor (`text.c:865-871`, `:1180-1183`): keep that spot.
            self.wait.get_or_insert(ArrowWait::at(window.cursor));
        } else {
            self.tick(event, window, sheet, ops);
        }
    }

    /// Records the arrow effect of one printer frame into `ops`.
    ///
    /// `window.cursor` is the printer's cursor *after* the tick; a waiting
    /// printer does not move it until its confirm tick, which this reads from
    /// the wait it armed instead.
    fn tick(
        &mut self,
        event: &TickEvent,
        window: ArrowWindow,
        sheet: &DownArrowSheet,
        ops: &mut Vec<WindowOp>,
    ) {
        let ArrowWindow {
            cursor,
            colors,
            content_height,
        } = window;
        match event {
            TickEvent::AwaitingScroll | TickEvent::AwaitingClear => match &mut self.wait {
                None => self.wait = Some(ArrowWait::at(cursor)),
                Some(wait) if wait.delay != 0 => wait.delay -= 1,
                Some(wait) => {
                    Self::drop_trailing_arrow(ops);
                    push_clipped(
                        ops,
                        WindowOp::DownArrow(sheet.draw(wait.x, wait.y, wait.frame, colors)),
                        content_height,
                    );
                    wait.delay = ARROW_REDRAW_DELAY;
                    wait.frame = wait.frame.wrapping_add(1) & ARROW_FRAME_MASK;
                }
            },
            TickEvent::ScrollStarted => {
                if let Some(wait) = self.wait.take() {
                    Self::drop_trailing_arrow(ops);
                    push_clipped(
                        ops,
                        WindowOp::ScrollFill(arrow_rect(wait.x, wait.y, colors)),
                        content_height,
                    );
                }
            }
            TickEvent::Cleared => self.wait = None,
            _ => {}
        }
    }

    /// A redraw replaces the arrow it follows: both fill the same rectangle
    /// first, so keeping the older one would only grow the op list.
    fn drop_trailing_arrow(ops: &mut Vec<WindowOp>) {
        if matches!(ops.last(), Some(WindowOp::DownArrow(_))) {
            ops.pop();
        }
    }
}

/// Replays ordered glyph, keypad-icon, down-arrow, and clear-span ops onto `fb`, which
/// must already hold the window's frame tiles and nothing else.
///
/// Each glyph maps the [`TextColors`] it carries through `palette`, the
/// window's loaded palette, so a `COLOR` or `SHADOW` control recolors only the
/// glyphs revealed after it. `backdrop` gives the window's interior index, the
/// latest whole-window fill, and the scene a transparent fill shows.
///
/// A `ClearSpan` erases its window-local rectangle with its own background
/// (see [`Eraser::erase`]) before any later glyph lands, covering
/// whatever an earlier op painted there, partial glyph included
/// (`pokeemerald/src/text.c:649-674`, `:1063-1090`).
pub(crate) fn compose_window_ops(
    fb: &mut Framebuffer,
    ops: &[WindowOp],
    origin: (i32, i32),
    content_size: (i32, i32),
    icons: &KeypadIconSheet,
    palette: &[Rgb888],
    backdrop: WindowBackdrop<'_>,
) {
    let eraser = Eraser {
        background: fb.clone(),
        interior: backdrop.interior,
        palette,
        origin,
        content_size,
    };
    if let Some(fill) = backdrop.fill {
        let full = ClearedSpan {
            x: 0,
            y: 0,
            width: content_size.0,
            height: content_size.1,
            colors: fill,
        };
        eraser.erase(fb, full, backdrop.scene);
    }
    for op in ops {
        match op {
            WindowOp::Glyph(glyph) => {
                blit_glyphs_colored(
                    fb,
                    std::slice::from_ref(glyph.as_ref()),
                    origin,
                    content_size,
                    GlyphColors::Palette(palette),
                );
            }
            WindowOp::KeypadIcon(icon) => {
                blit_keypad_icon(fb, *icon, icons, palette, origin, content_size);
            }
            WindowOp::ClearSpan(span) => {
                eraser.erase(fb, *span, None);
            }
            WindowOp::ScrollFill(span) => {
                eraser.erase(fb, *span, backdrop.scene);
            }
            WindowOp::DownArrow(arrow) => {
                // `FillWindowPixelRect` with the background colour, then the
                // blit (`text.c:800-830`).
                eraser.erase(fb, arrow.rect(), backdrop.scene);
                blit_indexed_rect(
                    fb,
                    (arrow.x, arrow.y),
                    (ARROW_WIDTH, ARROW_HEIGHT),
                    |x, y| arrow.pixel(x, y),
                    palette,
                    origin,
                    content_size,
                );
            }
        }
    }
}

/// Whether composing `ops` and `window_fill` needs the pre-frame scene: a
/// whole-window fill, a `ScrollFill`, or a `DownArrow` with background 0,
/// which [`compose_window_ops`] restores from it.
pub(crate) fn needs_scene(ops: &[WindowOp], window_fill: Option<TextColors>) -> bool {
    window_fill.is_some_and(|fill| fill.background == 0)
        || ops.iter().any(|op| match op {
            WindowOp::ScrollFill(span) => span.colors.background == 0,
            WindowOp::DownArrow(arrow) => arrow.colors.background == 0,
            WindowOp::Glyph(_) | WindowOp::ClearSpan(_) | WindowOp::KeypadIcon(_) => false,
        })
}

/// Erases spans inside one window during a [`compose_window_ops`] replay.
struct Eraser<'a> {
    /// The composed framebuffer before any op replayed: the window interior.
    background: Framebuffer,
    /// The palette index that interior shows ([`WindowBackdrop::interior`]).
    interior: u8,
    palette: &'a [Rgb888],
    origin: (i32, i32),
    content_size: (i32, i32),
}

impl Eraser<'_> {
    /// Erases `span` with `span.colors.background`.
    ///
    /// Index 0 is transparent. A scroll fill and a whole-window fill write
    /// pixel value 0 (`ScrollWindow`, `pokeemerald/src/text.c:1196-1201`), so
    /// they restore the `scene` beneath the window; with no `scene` there is
    /// nothing to restore and nothing is painted. A `CLEAR`/`CLEAR_TO` span
    /// never gets a `scene`: upstream's `ClearTextSpan` skips painting when the
    /// background is transparent (`pokeemerald/src/text.c:649-674`). The
    /// window's own interior index restores from `background`, the pre-glyph
    /// composed framebuffer. Any other index fills with that palette entry, as
    /// the window bitmap holds that index (`FillWindowPixelRect`,
    /// `ScrollWindow`); a missing entry is skipped.
    fn erase(&self, fb: &mut Framebuffer, span: ClearedSpan, scene: Option<&Framebuffer>) {
        let (origin, content_size) = (self.origin, self.content_size);
        match span.colors.background {
            index if usize::from(index) == TRANSPARENT_PALETTE_INDEX => {
                if let Some(scene) = scene {
                    restore_cleared_span(fb, scene, span, origin, content_size);
                }
            }
            index if index == self.interior => {
                restore_cleared_span(fb, &self.background, span, origin, content_size);
            }
            index => {
                if let Some(&color) = self.palette.get(usize::from(index)) {
                    paint_cleared_span(fb, color, span, origin, content_size);
                }
            }
        }
    }
}

/// Fills `span`'s window-local rectangle with `color`, clipped the way
/// [`restore_cleared_span`] clips.
fn paint_cleared_span(
    fb: &mut Framebuffer,
    color: Rgb888,
    span: ClearedSpan,
    origin: (i32, i32),
    content_size: (i32, i32),
) {
    for_each_span_pixel(span, origin, content_size, |x, y| fb.set_pixel(x, y, color));
}

/// Calls `visit` with the framebuffer position of every pixel of `span` that
/// lies inside the content bounds. A pixel whose coordinate leaves the `i32`
/// range lies outside the content and is skipped.
fn for_each_span_pixel(
    span: ClearedSpan,
    origin: (i32, i32),
    content_size: (i32, i32),
    mut visit: impl FnMut(usize, usize),
) {
    let (content_width, content_height) = content_size;
    for dy in 0..span.height {
        for dx in 0..span.width {
            let (Some(content_x), Some(content_y)) =
                (span.x.checked_add(dx), span.y.checked_add(dy))
            else {
                continue;
            };
            if content_x < 0
                || content_y < 0
                || content_x >= content_width
                || content_y >= content_height
            {
                continue;
            }
            let screen_x = origin.0 + content_x;
            let screen_y = origin.1 + content_y;
            let (Ok(x), Ok(y)) = (usize::try_from(screen_x), usize::try_from(screen_y)) else {
                continue;
            };
            visit(x, y);
        }
    }
}

/// Copies `span`'s window-local rectangle from `background` onto `fb`,
/// clipped to the content bounds the same way [`blit_glyphs_colored_tracked`]
/// clips a glyph.
fn restore_cleared_span(
    fb: &mut Framebuffer,
    background: &Framebuffer,
    span: ClearedSpan,
    origin: (i32, i32),
    content_size: (i32, i32),
) {
    for_each_span_pixel(span, origin, content_size, |x, y| {
        if let Some(color) = background.pixel(x, y) {
            fb.set_pixel(x, y, color);
        }
    });
}

/// Owned frame tile pixels and their decoded palette.
#[derive(Debug, Clone)]
pub(crate) struct FrameAssets {
    pub(crate) pixels: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) palette: Vec<Rgb888>,
}

impl FrameAssets {
    /// Owned copies of a pack window frame's tiles and decoded palette.
    pub(crate) fn from_handle(handle: assets::pack::WindowFrameHandle<'_>) -> Self {
        Self {
            pixels: handle.tiles.pixels.to_vec(),
            width: handle.tiles.width,
            height: handle.tiles.height,
            palette: palette_colors(handle.palette),
        }
    }

    /// The frame tiles as the blitters' borrowed image shape.
    pub(crate) fn image(&self) -> ImageRef<'_> {
        ImageRef {
            width: self.width,
            height: self.height,
            bit_depth: FRAME_TILE_BIT_DEPTH,
            pixels: &self.pixels,
        }
    }

    /// Message-box glyph colors read from this frame's loaded palette, at
    /// the indices upstream's message printers select
    /// (`pokeemerald/src/menu.c:191-201`, `pokeemerald/src/text_window.c:93-97`).
    /// A palette shorter than the loaded index leaves that role transparent.
    ///
    /// These are fixed role slots for callers that blit glyphs with one
    /// default color pair ([`GlyphColors::Roles`]); the message-box and intro
    /// compositors instead map each glyph's carried inline `COLOR`/`SHADOW`
    /// selection through the palette ([`compose_window_ops`]).
    pub(crate) fn glyph_colors(&self) -> [Option<Rgb888>; GLYPH_COLOR_COUNT] {
        let palette_color = |index: usize| self.palette.get(index).copied();
        let mut colors = [None; GLYPH_COLOR_COUNT];
        colors[GLYPH_FOREGROUND_INDEX] = palette_color(MESSAGE_BOX_FOREGROUND_PALETTE_INDEX);
        colors[GLYPH_SHADOW_INDEX] = palette_color(MESSAGE_BOX_SHADOW_PALETTE_INDEX);
        colors
    }
}

/// Decodes every BGR555 entry in a packed palette.
pub(crate) fn palette_colors(palette: assets::pack::PaletteRef<'_>) -> Vec<Rgb888> {
    palette
        .colors()
        .map(|color| Bgr555::from_raw(color).to_rgb888())
        .collect()
}

/// Fills a pixel rectangle and records its coverage.
pub(crate) fn fill_rect_tracked(
    fb: &mut Framebuffer,
    coverage: &mut Coverage,
    origin: (i32, i32),
    width: i32,
    height: i32,
    color: Rgb888,
) {
    for dy in 0..height {
        for dx in 0..width {
            set_pixel_checked(fb, coverage, origin.0 + dx, origin.1 + dy, color);
        }
    }
}

/// Fills a pixel rectangle.
pub(crate) fn fill_rect(
    fb: &mut Framebuffer,
    origin: (i32, i32),
    width: i32,
    height: i32,
    color: Rgb888,
) {
    fill_rect_tracked(fb, &mut Coverage::disabled(), origin, width, height, color);
}

fn set_pixel_checked(fb: &mut Framebuffer, coverage: &mut Coverage, x: i32, y: i32, color: Rgb888) {
    let Ok(x) = usize::try_from(x) else { return };
    let Ok(y) = usize::try_from(y) else { return };
    if x < Framebuffer::WIDTH && y < Framebuffer::HEIGHT {
        fb.set_pixel(x, y, color);
        coverage.mark(x, y);
    }
}

/// A keypad-icon sheet that is transparent except at the given sheet
/// positions, each `(x, y, palette index)`.
#[cfg(test)]
pub(crate) fn test_keypad_icons(marks: &[(u32, u32, u8)]) -> KeypadIconSheet {
    use assets::keypad_icons::{SHEET_HEIGHT, SHEET_WIDTH};

    let mut pixels = vec![0u8; (SHEET_WIDTH * SHEET_HEIGHT) as usize];
    for &(x, y, index) in marks {
        pixels[(y * SHEET_WIDTH + x) as usize] = index;
    }
    KeypadIconSheet::new(ImageRef {
        width: SHEET_WIDTH,
        height: SHEET_HEIGHT,
        bit_depth: 4,
        pixels: &pixels,
    })
    .expect("this is the exact real keypad-icon sheet shape")
}

/// A down-arrow sheet whose frame `n` is transparent except for one pixel
/// at row `n`, column 0, holding palette index `index`.
#[cfg(test)]
pub(crate) fn test_down_arrow(index: u8) -> DownArrowSheet {
    let mut frames = [[0u8; ARROW_PIXELS]; TextPrinterDownArrow::FRAME_COUNT];
    for (row, frame) in frames.iter_mut().enumerate() {
        frame[row * ARROW_WIDTH as usize] = index;
    }
    DownArrowSheet { frames }
}

/// A down-arrow sheet that draws nothing.
#[cfg(test)]
pub(crate) fn test_blank_down_arrow() -> DownArrowSheet {
    DownArrowSheet {
        frames: [[0u8; ARROW_PIXELS]; TextPrinterDownArrow::FRAME_COUNT],
    }
}

#[cfg(test)]
#[path = "textbox/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "textbox/color_tests.rs"]
mod color_tests;
