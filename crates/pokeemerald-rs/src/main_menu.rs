//! Main-menu scene composition and selection.

use assets::fonts::{FontGlyphSheet, FontId, GlyphSources};
use assets::pack::{AssetPack, PackError};
use engine::text::render::{Printer, PrinterInput, RevealedGlyph, TextSpeed, TickEvent};
use engine::text::window as msgwin;
use engine::text::Token;
use rendering::{Bgr555, Framebuffer, PaletteStage, Rgb888};

use crate::textbox::{self, FrameAssets};

const MENU_LEFT: i32 = 2;
const MENU_WIDTH: i32 = 26;
const WINDOW_FRAME_THICKNESS_TILES: i32 = 1;
const HIGHLIGHT_SHADOW_PADDING_PX: i32 = 1;
const UNSELECTED_DARKEN_AMOUNT: u8 = 7;
/// An empty highlight rectangle: nothing is spared from the darkening.
const NO_HIGHLIGHT: (i32, i32, i32, i32) = (0, 0, 0, 0);
/// `WIN0` over the whole `DISPLAY_WIDTH` x `DISPLAY_HEIGHT` screen
/// (`pokeemerald/src/main_menu.c:898-900`): nothing is darkened.
const FULL_SCREEN_WINDOW: (i32, i32, i32, i32) = (0, 0, 240, 160);
const LABEL_TOP_OFFSET_PX: i32 = 1;

const TILE_SIZE_PX: i32 = 8;
const _: () = assert!(msgwin::TILE_SIZE == 8);

const FRAME_ID: u8 = 0;
const BACKGROUND_PALETTE_ID: &str = "interface/palette/main_menu_bg";

// The header colours are fixed because Task_DisplayMainMenu replaces the
// loaded palette before drawing (`pokeemerald/src/main_menu.c:755-765`).
const HEADER_TEXT_BG: Rgb888 = Bgr555::from_channels(31, 31, 31).to_rgb888();
const HEADER_TEXT_FG: Rgb888 = Bgr555::from_channels(12, 12, 12).to_rgb888();
const HEADER_TEXT_SHADOW: Rgb888 = Bgr555::from_channels(26, 26, 25).to_rgb888();

const HEADER_GLYPH_COLORS: [Option<Rgb888>; 4] =
    [None, Some(HEADER_TEXT_FG), Some(HEADER_TEXT_SHADOW), None];

mod items;
mod summary;
pub use items::{ItemWindow, MainMenuItem, MainMenuType};
pub(crate) use summary::SaveSummary;
use summary::{LineX, SummaryLine};

/// An error that prevents main-menu construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MainMenuSceneError {
    /// The asset pack could not be loaded or queried.
    Pack(PackError),
    /// The normal font sheet could not be decoded.
    Font(assets::AssetError),
}

impl std::fmt::Display for MainMenuSceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pack(err) => write!(f, "main menu: {err}"),
            Self::Font(err) => write!(f, "main menu: {err}"),
        }
    }
}

impl std::error::Error for MainMenuSceneError {}

impl From<PackError> for MainMenuSceneError {
    fn from(err: PackError) -> Self {
        Self::Pack(err)
    }
}

impl From<assets::AssetError> for MainMenuSceneError {
    fn from(err: assets::AssetError) -> Self {
        Self::Font(err)
    }
}

impl MainMenuSceneError {
    /// Returns whether the asset pack is missing.
    #[must_use]
    pub const fn is_pack_missing(&self) -> bool {
        matches!(self, Self::Pack(PackError::NotFound(_)))
    }
}

/// A summary string laid out in window-local pixels.
#[derive(Debug)]
struct RenderedLine {
    x: i32,
    y: i32,
    glyphs: Vec<RevealedGlyph>,
}

#[derive(Debug)]
struct RenderedMenuItem {
    item: MainMenuItem,
    window: ItemWindow,
    glyphs: Vec<RevealedGlyph>,
    /// The saved-game summary strings, printed below the header in
    /// [`MainMenuScene::info_color`].
    lines: Vec<RenderedLine>,
}

/// A selectable main-menu scene.
#[derive(Debug)]
pub struct MainMenuScene {
    frame: FrameAssets,
    background: Rgb888,
    menu_type: MainMenuType,
    rendered_items: Vec<RenderedMenuItem>,
    selected_index: usize,
    info_color: Rgb888,
}

impl MainMenuScene {
    /// Builds a menu with the default window frame.
    ///
    /// # Errors
    ///
    /// Returns an error if a required asset is missing or invalid.
    pub fn from_pack(
        pack: &AssetPack,
        menu_type: MainMenuType,
    ) -> Result<Self, MainMenuSceneError> {
        Self::from_pack_with_window_frame(pack, menu_type, FRAME_ID)
    }

    /// Builds a menu with the selected window frame and no saved-game summary.
    ///
    /// # Errors
    ///
    /// Returns an error if a required asset is missing or invalid.
    pub fn from_pack_with_window_frame(
        pack: &AssetPack,
        menu_type: MainMenuType,
        window_frame: u8,
    ) -> Result<Self, MainMenuSceneError> {
        Self::from_pack_with_summary(pack, menu_type, window_frame, None)
    }

    /// Builds a menu with the selected window frame, printing `summary` in the
    /// CONTINUE window.
    ///
    /// # Errors
    ///
    /// Returns an error if a required asset is missing or invalid.
    pub(crate) fn from_pack_with_summary(
        pack: &AssetPack,
        menu_type: MainMenuType,
        window_frame: u8,
        summary: Option<&SaveSummary>,
    ) -> Result<Self, MainMenuSceneError> {
        let frame = FrameAssets::from_handle(pack.text_window_frame(window_frame)?);
        let background = textbox::palette_colors(pack.palette(BACKGROUND_PALETTE_ID)?)
            .first()
            .copied()
            .unwrap_or(Rgb888::BLACK);

        let sources = load_sources(pack)?;

        Ok(Self::from_assets(
            frame, background, menu_type, summary, &sources,
        ))
    }

    fn from_assets(
        frame: FrameAssets,
        background: Rgb888,
        menu_type: MainMenuType,
        summary: Option<&SaveSummary>,
        sources: &GlyphSources<FontGlyphSheet<'_>>,
    ) -> Self {
        let rendered_items = menu_type
            .items()
            .iter()
            .map(|&item| RenderedMenuItem {
                item,
                window: menu_type
                    .window(item)
                    .expect("every item in a menu type's own list has a window in that list"),
                glyphs: render_label(item.label(), sources),
                lines: match (item, summary) {
                    (MainMenuItem::Continue, Some(summary)) => {
                        render_summary_lines(summary, sources)
                    }
                    _ => Vec::new(),
                },
            })
            .collect();

        Self {
            frame,
            background,
            menu_type,
            rendered_items,
            selected_index: 0,
            info_color: summary.map_or(HEADER_TEXT_FG, SaveSummary::text_color),
        }
    }

    /// Returns the displayed menu type.
    #[must_use]
    pub const fn menu_type(&self) -> MainMenuType {
        self.menu_type
    }

    /// Returns the selected item.
    #[must_use]
    pub fn selected(&self) -> MainMenuItem {
        self.rendered_items[self.selected_index].item
    }

    /// Whether an Up press can move the selection: upstream's
    /// `JOY_NEW(DPAD_UP) && tCurrItem > 0` guard (`main_menu.c:903`).
    #[must_use]
    pub fn can_move_up(&self) -> bool {
        self.selected_index > 0
    }

    /// Whether a Down press can move the selection: upstream's
    /// `JOY_NEW(DPAD_DOWN) && tCurrItem < numItems` guard
    /// (`main_menu.c:915`).
    #[must_use]
    pub fn can_move_down(&self) -> bool {
        self.selected_index + 1 < self.rendered_items.len()
    }

    /// Moves the selection up without wrapping.
    pub fn move_up(&mut self) {
        if self.can_move_up() {
            self.selected_index -= 1;
        }
    }

    /// Moves the selection down without wrapping.
    pub fn move_down(&mut self) {
        if self.can_move_down() {
            self.selected_index += 1;
        }
    }

    /// Composes the current menu frame.
    #[must_use]
    pub fn compose(&self) -> Framebuffer {
        self.compose_with_palette(PaletteStage::default())
    }

    /// Composes the current menu with `palette`'s BG transform applied to
    /// every BG-palette-derived colour (backdrop, window fill, frame and
    /// text) before the highlight darkening. The menu draws no sprites, so
    /// the OBJ transform has no effect.
    #[must_use]
    pub(crate) fn compose_with_palette(&self, palette: PaletteStage<'_>) -> Framebuffer {
        let highlight = highlight_rect(self.rendered_items[self.selected_index].window);
        self.compose_darkened_outside(palette, highlight)
    }

    /// [`Self::compose_with_palette`] with `WIN0` opened over the whole screen,
    /// as the B press does (`SetGpuReg(REG_OFFSET_WIN0H/V, ...)`,
    /// `pokeemerald/src/main_menu.c:898-900`): the BG0 darkening is a colour
    /// effect disabled inside `WIN0` (`:747-753`), so every window shows
    /// undarkened while the white fade runs.
    #[must_use]
    pub(crate) fn compose_with_open_window(&self, palette: PaletteStage<'_>) -> Framebuffer {
        self.compose_darkened_outside(palette, FULL_SCREEN_WINDOW)
    }

    /// Composes the windows with every one darkened: `Task_DisplayMainMenu`
    /// draws them before `Task_HighlightSelectedMainMenuItem` opens the
    /// selection's highlight a frame later
    /// (`pokeemerald/src/main_menu.c:747-753`, `:884-888`, `:1170-1201`).
    #[must_use]
    pub(crate) fn compose_before_highlight(&self) -> Framebuffer {
        self.compose_darkened_outside(PaletteStage::default(), NO_HIGHLIGHT)
    }

    fn compose_darkened_outside(
        &self,
        palette: PaletteStage<'_>,
        highlight: (i32, i32, i32, i32),
    ) -> Framebuffer {
        let map = |color: Rgb888| palette.bg.map_or(color, |blend| blend.transform(color));
        let frame_palette: Vec<Rgb888> = self.frame.palette.iter().map(|&c| map(c)).collect();
        let glyph_colors = HEADER_GLYPH_COLORS.map(|color| color.map(map));
        let header_background = map(HEADER_TEXT_BG);
        let info_glyph_colors =
            [None, Some(self.info_color), Some(HEADER_TEXT_SHADOW), None].map(|c| c.map(map));

        let mut fb = Framebuffer::new();
        fb.fill(map(self.background));

        let mut painted_bg0 = textbox::Coverage::recording();
        for item in &self.rendered_items {
            draw_item(
                &mut fb,
                &mut painted_bg0,
                &self.frame,
                item,
                &MenuColors {
                    frame_palette: &frame_palette,
                    header_background,
                    glyphs: &glyph_colors,
                    info_glyphs: &info_glyph_colors,
                },
            );
        }

        darken_outside(&mut fb, &painted_bg0, highlight);

        fb
    }

    /// Composes only the backdrop: the screen with no window drawn, as a
    /// reinitialised main menu shows while it fades in
    /// (`pokeemerald/src/main_menu.c:572-586`).
    #[must_use]
    pub fn compose_backdrop(&self) -> Framebuffer {
        let mut fb = Framebuffer::new();
        fb.fill(self.background);
        fb
    }

    /// Composes the current menu in the platform pixel format.
    #[must_use]
    pub fn compose_frame(&self) -> Box<platform::Frame> {
        crate::frame::to_platform_frame(&self.compose())
    }
}

/// The palette-derived source colours one menu composition draws with.
struct MenuColors<'a> {
    frame_palette: &'a [Rgb888],
    header_background: Rgb888,
    glyphs: &'a [Option<Rgb888>; 4],
    info_glyphs: &'a [Option<Rgb888>; 4],
}

fn draw_item(
    fb: &mut Framebuffer,
    painted_bg0: &mut textbox::Coverage,
    frame: &FrameAssets,
    item: &RenderedMenuItem,
    colors: &MenuColors<'_>,
) {
    let ItemWindow { top, height } = item.window;
    let content_origin = (MENU_LEFT * TILE_SIZE_PX, top * TILE_SIZE_PX);
    let content_size = (MENU_WIDTH * TILE_SIZE_PX, height * TILE_SIZE_PX);

    textbox::fill_rect_tracked(
        fb,
        painted_bg0,
        content_origin,
        content_size.0,
        content_size.1,
        colors.header_background,
    );

    let tiles = msgwin::border_tiles(MENU_LEFT, top, MENU_WIDTH, height);
    textbox::blit_frame_tiles_tracked(fb, painted_bg0, &tiles, frame.image(), colors.frame_palette);

    let label_origin = (content_origin.0, content_origin.1 + LABEL_TOP_OFFSET_PX);
    let label_bounds = (content_size.0, content_size.1 - LABEL_TOP_OFFSET_PX);
    textbox::blit_glyphs_colored_tracked(
        fb,
        painted_bg0,
        &item.glyphs,
        label_origin,
        label_bounds,
        colors.glyphs,
    );

    for line in &item.lines {
        textbox::blit_glyphs_colored_tracked(
            fb,
            painted_bg0,
            &line.glyphs,
            (content_origin.0 + line.x, content_origin.1 + line.y),
            (content_size.0 - line.x, content_size.1 - line.y),
            colors.info_glyphs,
        );
    }
}

/// Returns the half-open pixel bounds of an item's selection highlight.
const fn highlight_rect(window: ItemWindow) -> (i32, i32, i32, i32) {
    let frame_left = MENU_LEFT - WINDOW_FRAME_THICKNESS_TILES;
    let frame_right = MENU_LEFT + MENU_WIDTH + WINDOW_FRAME_THICKNESS_TILES;
    let frame_top = window.top - WINDOW_FRAME_THICKNESS_TILES;
    let frame_bottom = window.top + window.height + WINDOW_FRAME_THICKNESS_TILES;

    (
        frame_left * TILE_SIZE_PX + HIGHLIGHT_SHADOW_PADDING_PX,
        frame_top * TILE_SIZE_PX + HIGHLIGHT_SHADOW_PADDING_PX,
        frame_right * TILE_SIZE_PX - HIGHLIGHT_SHADOW_PADDING_PX,
        frame_bottom * TILE_SIZE_PX - HIGHLIGHT_SHADOW_PADDING_PX,
    )
}

/// Darkens painted BG0 pixels outside the highlight.
///
/// Upstream targets BG0 but not the backdrop, so transparent BG0 pixels keep
/// the backdrop colour (`pokeemerald/src/main_menu.c:745-753`).
fn darken_outside(
    fb: &mut Framebuffer,
    painted_bg0: &textbox::Coverage,
    highlight: (i32, i32, i32, i32),
) {
    let (left, top, right, bottom) = highlight;
    for y in 0..Framebuffer::HEIGHT {
        for x in 0..Framebuffer::WIDTH {
            if !painted_bg0.is_painted(x, y) {
                continue;
            }
            let (Ok(pixel_x), Ok(pixel_y)) = (i32::try_from(x), i32::try_from(y)) else {
                continue;
            };
            if pixel_x >= left && pixel_x < right && pixel_y >= top && pixel_y < bottom {
                continue;
            }
            if let Some(color) = fb.pixel(x, y) {
                fb.set_pixel(x, y, rendering::darken(color, UNSELECTED_DARKEN_AMOUNT));
            }
        }
    }
}

/// Loads a menu with the default window frame.
///
/// # Errors
///
/// Returns an error if the asset pack cannot build the menu.
pub fn load_default(menu_type: MainMenuType) -> Result<MainMenuScene, MainMenuSceneError> {
    load_default_with_window_frame(menu_type, FRAME_ID)
}

/// Loads a menu with the selected window frame.
///
/// # Errors
///
/// Returns an error if the asset pack cannot build the menu.
pub fn load_default_with_window_frame(
    menu_type: MainMenuType,
    window_frame: u8,
) -> Result<MainMenuScene, MainMenuSceneError> {
    load_with_window_frame(
        &crate::pack_source::PackSource::Runtime,
        menu_type,
        window_frame,
        None,
    )
}

pub(crate) fn load_with_window_frame(
    source: &crate::pack_source::PackSource,
    menu_type: MainMenuType,
    window_frame: u8,
    summary: Option<&SaveSummary>,
) -> Result<MainMenuScene, MainMenuSceneError> {
    let pack = source.load()?;
    MainMenuScene::from_pack_with_summary(&pack, menu_type, window_frame, summary)
}

/// Every modelled Latin font's sheet, which a main-menu label's printer
/// carries so a later `FONT` control can select one.
fn load_sources(pack: &AssetPack) -> Result<GlyphSources<FontGlyphSheet<'_>>, MainMenuSceneError> {
    GlyphSources::try_from_fn(|font| {
        Ok::<_, MainMenuSceneError>(FontGlyphSheet::new(pack.font(font)?)?)
    })
}

/// The instant Normal-font printer that renders `tokens`.
fn label_printer<'a>(
    tokens: Vec<Token>,
    sources: &GlyphSources<FontGlyphSheet<'a>>,
) -> Printer<FontGlyphSheet<'a>> {
    Printer::with_sources(
        tokens,
        sources.clone(),
        FontId::Normal,
        TextSpeed::Instant,
        (0, 0),
    )
}

fn render_label(label: &str, sources: &GlyphSources<FontGlyphSheet<'_>>) -> Vec<RevealedGlyph> {
    render_tokens(label.chars().map(Token::Char).collect(), sources)
}

/// Lays out the summary strings, right-aligned ones by their pixel width in
/// the Normal font (`GetStringRightAlignXOffset`).
fn render_summary_lines(
    summary: &SaveSummary,
    sources: &GlyphSources<FontGlyphSheet<'_>>,
) -> Vec<RenderedLine> {
    summary
        .lines()
        .into_iter()
        .map(|SummaryLine { x, y, tokens }| {
            let glyphs = render_tokens(tokens, sources);
            let x = match x {
                LineX::Left(x) => x,
                LineX::RightEdge(edge) => edge - advance_of(&glyphs),
            };
            RenderedLine { x, y, glyphs }
        })
        .collect()
}

fn advance_of(glyphs: &[RevealedGlyph]) -> i32 {
    glyphs
        .iter()
        .map(|g| i32::from(g.glyph.advance_width))
        .sum()
}

/// Render calls an instant print may spend on one string (`AddTextPrinter`,
/// `pokeemerald/src/text.c:300-307`). A control can cost calls that draw
/// nothing, and a saved name may carry any control.
const INSTANT_PRINT_RENDER_CALLS: usize = 0x400;

fn render_tokens(
    mut tokens: Vec<Token>,
    sources: &GlyphSources<FontGlyphSheet<'_>>,
) -> Vec<RevealedGlyph> {
    tokens.push(Token::End);
    let mut glyphs = Vec::with_capacity(tokens.len());

    let mut printer = label_printer(tokens, sources);
    for _ in 0..INSTANT_PRINT_RENDER_CALLS {
        match printer.tick(PrinterInput::none()) {
            TickEvent::Glyph(g) => glyphs.push(*g),
            TickEvent::Finished => break,
            _ => {}
        }
    }
    glyphs
}

/// A blank sheet for every font, each identified as its own [`FontId`].
#[cfg(test)]
pub(crate) fn blank_sources(pixels: &[u8]) -> GlyphSources<FontGlyphSheet<'_>> {
    use assets::fonts::FontImageRef;
    use assets::pack::ImageRef;

    GlyphSources::try_from_fn(|font| {
        let image = ImageRef {
            width: assets::fonts::SHEET_WIDTH,
            height: assets::fonts::SHEET_HEIGHT,
            bit_depth: 2,
            pixels,
        };
        FontGlyphSheet::new(FontImageRef::new_for_tests(font, image))
    })
    .unwrap()
}

#[cfg(test)]
pub(crate) fn synthetic_scene(menu_type: MainMenuType) -> MainMenuScene {
    let pixels = vec![0u8; (assets::fonts::SHEET_WIDTH * assets::fonts::SHEET_HEIGHT) as usize];
    let sources = blank_sources(&pixels);

    let frame = FrameAssets {
        pixels: vec![0u8; 24 * 24],
        width: 24,
        height: 24,
        palette: vec![Rgb888::BLACK; 16],
    };

    MainMenuScene::from_assets(frame, Rgb888::BLACK, menu_type, None, &sources)
}

#[cfg(test)]
mod saved_game_tests;
#[cfg(test)]
mod summary_tests;
#[cfg(test)]
mod tests;
