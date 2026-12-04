//! Extracts window-frame tiles and places generic or standard dialogue borders.
//!
//! Pixel extraction accepts any whole-tile image grid. Border placement returns
//! source-tile assignments in the order a tilemap compositor must apply them.

use assets::pack::ImageRef;

/// The width and height of one frame tile, in pixels.
pub const TILE_SIZE: u32 = 8;

/// The number of pixels in one frame tile.
pub const TILE_PIXELS: usize = (TILE_SIZE * TILE_SIZE) as usize;

mod border_frame {
    pub const TOP_LEFT: u8 = 0;
    pub const TOP_EDGE: u8 = 1;
    pub const TOP_RIGHT: u8 = 2;
    pub const LEFT_EDGE: u8 = 3;
    #[cfg(test)]
    pub const UNUSED_CENTER: u8 = 4;
    pub const RIGHT_EDGE: u8 = 5;
    pub const BOTTOM_LEFT: u8 = 6;
    pub const BOTTOM_EDGE: u8 = 7;
    pub const BOTTOM_RIGHT: u8 = 8;
}

mod dialogue_frame {
    pub const WING_CAP: u8 = 1;
    pub const LEFT_CORNER: u8 = 3;
    pub const HORIZONTAL_EDGE: u8 = 4;
    pub const RIGHT_CORNER: u8 = 5;
    pub const RIGHT_CAP: u8 = 6;
    pub const WING_COLUMN: u8 = 7;
    pub const INTERIOR: u8 = 9;
    pub const RIGHT_COLUMN: u8 = 10;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileOrientation {
    Normal,
    VerticallyFlipped,
}

impl TileOrientation {
    const fn is_vertically_flipped(self) -> bool {
        matches!(self, Self::VerticallyFlipped)
    }
}

/// Extracts a tile by its zero-based, row-major index.
///
/// Returns `None` unless `sheet` is a complete grid of [`TILE_SIZE`] cells and
/// `tile_index` selects a cell in that grid.
#[must_use]
pub fn tile_pixels(sheet: ImageRef<'_>, tile_index: u8) -> Option<[u8; TILE_PIXELS]> {
    tile_pixels_flipped(sheet, tile_index, false)
}

/// Extracts a tile by its zero-based, row-major index and optionally flips it
/// vertically.
///
/// Returns `None` unless `sheet` is a complete grid of [`TILE_SIZE`] cells and
/// `tile_index` selects a cell in that grid.
#[must_use]
pub fn tile_pixels_flipped(
    sheet: ImageRef<'_>,
    tile_index: u8,
    vertically_flipped: bool,
) -> Option<[u8; TILE_PIXELS]> {
    if !sheet.width.is_multiple_of(TILE_SIZE) || !sheet.height.is_multiple_of(TILE_SIZE) {
        return None;
    }
    // `ImageRef`'s fields are public and arbitrary, so nothing about
    // `sheet`'s dimensions is trusted here.
    let width = sheet.width as usize;
    let height = sheet.height as usize;
    let tile_side = TILE_SIZE as usize;
    let columns = width / tile_side;
    let rows = height / tile_side;
    let tile_index = usize::from(tile_index);
    let tile_count = columns.checked_mul(rows)?;
    if tile_index >= tile_count {
        return None;
    }
    let pixel_count = width.checked_mul(height)?;
    if sheet.pixels.len() != pixel_count {
        return None;
    }

    let tile_column = tile_index % columns;
    let tile_row = tile_index / columns;
    let origin_x = tile_column.checked_mul(tile_side)?;
    let origin_y = tile_row.checked_mul(tile_side)?;

    let mut pixels = [0u8; TILE_PIXELS];
    for destination_y in 0..tile_side {
        let source_y = if vertically_flipped {
            tile_side - destination_y - 1
        } else {
            destination_y
        };
        let source_start = origin_y
            .checked_add(source_y)?
            .checked_mul(width)?
            .checked_add(origin_x)?;
        let source_end = source_start.checked_add(tile_side)?;
        let source = sheet.pixels.get(source_start..source_end)?;

        let destination_start = destination_y.checked_mul(tile_side)?;
        let destination_end = destination_start.checked_add(tile_side)?;
        pixels
            .get_mut(destination_start..destination_end)?
            .copy_from_slice(source);
    }
    Some(pixels)
}

/// A source frame tile assigned to a destination tilemap cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameTile {
    /// Destination tilemap column.
    pub col: i32,
    /// Destination tilemap row.
    pub row: i32,
    /// Zero-based source-tile index in the frame sheet.
    pub tile: u8,
    /// Whether to flip the source tile vertically.
    pub v_flip: bool,
}

// Rectangles are requested in exact `i64` cell coordinates and clamped onto
// the `i32` tilemap once, so a clipped span collapses onto the limit and an
// empty request (last before first) paints nothing.
fn fill_rect(
    tiles: &mut Vec<FrameTile>,
    source_tile: u8,
    orientation: TileOrientation,
    rect: Cells,
) {
    let (first_column, first_row, last_column, last_row) = rect;
    if last_column < first_column || last_row < first_row {
        return;
    }
    for row in clamp_cell(first_row)..=clamp_cell(last_row) {
        for col in clamp_cell(first_column)..=clamp_cell(last_column) {
            tiles.push(FrameTile {
                col,
                row,
                tile: source_tile,
                v_flip: orientation.is_vertically_flipped(),
            });
        }
    }
}

/// An inclusive cell rectangle: first column, first row, last column, last row.
type Cells = (i64, i64, i64, i64);

/// The widest content extent a frame will lay out, in tiles: upstream's
/// window geometry is `u8`, so nothing wider is ever requested.
pub const MAX_EXTENT_TILES: i32 = 255;

fn clamp_extent(extent: i32) -> i64 {
    i64::from(extent.min(MAX_EXTENT_TILES))
}

fn clamp_cell(exact: i64) -> i32 {
    i32::try_from(exact.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(i32::MAX)
}

/// Places a one-tile-thick frame outside a window's content rectangle.
///
/// The source sheet is a 3-by-3 grid whose center tile is unused. `width` and
/// `height` describe the content rectangle in tiles.
///
/// Never panics: cells clamp onto `i32`'s bounds, `width` and `height` clamp
/// to [`MAX_EXTENT_TILES`], and a nonpositive extent omits that edge's fill.
#[must_use]
pub fn border_tiles(
    tilemap_left: i32,
    tilemap_top: i32,
    width: i32,
    height: i32,
) -> Vec<FrameTile> {
    use border_frame as tile;
    use TileOrientation::Normal;

    let mut tiles = Vec::new();
    let left = i64::from(tilemap_left);
    let top = i64::from(tilemap_top);
    let right = left + clamp_extent(width);
    let bottom = top + clamp_extent(height);
    let border_left = left - 1;
    let border_top = top - 1;

    let rectangles = [
        (
            tile::TOP_LEFT,
            (border_left, border_top, border_left, border_top),
        ),
        (tile::TOP_EDGE, (left, border_top, right - 1, border_top)),
        (tile::TOP_RIGHT, (right, border_top, right, border_top)),
        (tile::LEFT_EDGE, (border_left, top, border_left, bottom - 1)),
        (tile::RIGHT_EDGE, (right, top, right, bottom - 1)),
        (
            tile::BOTTOM_LEFT,
            (border_left, bottom, border_left, bottom),
        ),
        (tile::BOTTOM_EDGE, (left, bottom, right - 1, bottom)),
        (tile::BOTTOM_RIGHT, (right, bottom, right, bottom)),
    ];
    for (source_tile, rect) in rectangles {
        fill_rect(&mut tiles, source_tile, Normal, rect);
    }

    tiles
}

/// Standard field-message content rectangle's left tilemap column.
pub const STANDARD_TILEMAP_LEFT: i32 = 2;
/// Standard field-message content rectangle's top tilemap row.
pub const STANDARD_TILEMAP_TOP: i32 = 15;
/// Standard field-message content width, in tiles.
pub const STANDARD_CONTENT_WIDTH: i32 = 27;
/// Standard field-message content height, in tiles.
pub const STANDARD_CONTENT_HEIGHT: i32 = 4;

const DIALOGUE_WING_WIDTH: i32 = 2;
/// The literal row count `WindowFunc_DrawDialogueFrame` gives each of the
/// three dialogue-box body fills (wing column, interior, right column),
/// independent of `height`; only the bottom border uses `height`
/// (`pokeemerald/src/menu.c:356-410`).
const DIALOGUE_FILL_ROWS: i64 = 5;
type TileRect = (u8, TileOrientation, Cells);

/// Tilemap geometry for a dialogue box's content rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageBoxLayout {
    /// Content rectangle's left tilemap column.
    pub tilemap_left: i32,
    /// Content rectangle's top tilemap row.
    pub tilemap_top: i32,
    /// Content width, in tiles.
    pub content_width: i32,
    /// Content height, in tiles.
    ///
    /// Positions only the dialogue frame's bottom border; the body fills are
    /// `DIALOGUE_FILL_ROWS` tall.
    pub content_height: i32,
}

impl MessageBoxLayout {
    /// The standard field-message dialogue box.
    pub const STANDARD: Self = Self {
        tilemap_left: STANDARD_TILEMAP_LEFT,
        tilemap_top: STANDARD_TILEMAP_TOP,
        content_width: STANDARD_CONTENT_WIDTH,
        content_height: STANDARD_CONTENT_HEIGHT,
    };

    /// Places the standard dialogue frame and interior in tilemap write order.
    ///
    /// The vertically flipped bottom border, positioned by `content_height`,
    /// must remain later in the returned sequence than the
    /// `DIALOGUE_FILL_ROWS`-tall body fills so a last-write-wins compositor
    /// matches `WindowFunc_DrawDialogueFrame` in `pokeemerald/src/menu.c`.
    ///
    /// Never panics: cells clamp onto `i32`'s bounds and extents clamp to
    /// [`MAX_EXTENT_TILES`]. A negative `content_width` omits the interior
    /// fill; zero keeps upstream's one extra fill cell.
    #[must_use]
    pub fn frame_tiles(&self) -> Vec<FrameTile> {
        let rectangles = self
            .top_and_fill_rectangles()
            .into_iter()
            .chain(self.bottom_border_rectangles());
        let mut tiles = Vec::new();
        for (source_tile, orientation, rect) in rectangles {
            fill_rect(&mut tiles, source_tile, orientation, rect);
        }
        tiles
    }

    fn top_and_fill_rectangles(&self) -> [TileRect; 8] {
        use dialogue_frame as tile;
        use TileOrientation::Normal;

        let left = i64::from(self.tilemap_left);
        let top = i64::from(self.tilemap_top);
        let right = left + clamp_extent(self.content_width);
        let wing = left - i64::from(DIALOGUE_WING_WIDTH);
        let inside = left - 1;
        let corner = right - 1;
        let top_row = top - 1;
        let fill_bottom = top + DIALOGUE_FILL_ROWS - 1;

        [
            (tile::WING_CAP, Normal, (wing, top_row, wing, top_row)),
            (
                tile::LEFT_CORNER,
                Normal,
                (inside, top_row, inside, top_row),
            ),
            (
                tile::HORIZONTAL_EDGE,
                Normal,
                (left, top_row, corner - 1, top_row),
            ),
            (
                tile::RIGHT_CORNER,
                Normal,
                (corner, top_row, corner, top_row),
            ),
            (tile::RIGHT_CAP, Normal, (right, top_row, right, top_row)),
            (tile::WING_COLUMN, Normal, (wing, top, wing, fill_bottom)),
            (tile::INTERIOR, Normal, (inside, top, corner, fill_bottom)),
            (tile::RIGHT_COLUMN, Normal, (right, top, right, fill_bottom)),
        ]
    }

    fn bottom_border_rectangles(&self) -> [TileRect; 5] {
        use dialogue_frame as tile;
        use TileOrientation::VerticallyFlipped as Flipped;

        let left = i64::from(self.tilemap_left);
        let right = left + clamp_extent(self.content_width);
        let bottom = i64::from(self.tilemap_top) + clamp_extent(self.content_height);
        let wing = left - i64::from(DIALOGUE_WING_WIDTH);
        let inside = left - 1;
        let corner = right - 1;

        [
            (tile::WING_CAP, Flipped, (wing, bottom, wing, bottom)),
            (tile::LEFT_CORNER, Flipped, (inside, bottom, inside, bottom)),
            (
                tile::HORIZONTAL_EDGE,
                Flipped,
                (left, bottom, corner - 1, bottom),
            ),
            (
                tile::RIGHT_CORNER,
                Flipped,
                (corner, bottom, corner, bottom),
            ),
            (tile::RIGHT_CAP, Flipped, (right, bottom, right, bottom)),
        ]
    }
}

#[cfg(test)]
mod tests;
