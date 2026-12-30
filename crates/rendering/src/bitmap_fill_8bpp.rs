//! Rectangle fills into a tiled 8bpp bitmap buffer.
//!
//! The buffer is laid out as 8bpp tile data: 64 bytes per 8x8 tile, tiles in
//! rows, one byte per pixel. The fill re-expresses `FillBitmapRect8Bit`
//! (`pokeemerald/src/blit.c:184-209`) for surfaces whose width is a multiple
//! of the tile side `(behavioral-fidelity)`.

use crate::error::RenderError;
use crate::tile::BitDepth;

const BYTES_PER_TILE: usize = BitDepth::Bpp8.tile_byte_len();

/// A tiled 8bpp bitmap borrowed for rectangle fills.
#[derive(Debug)]
pub struct BitmapFill8bpp<'a> {
    pixels: &'a mut [u8],
    width: u16,
    height: u16,
}

impl<'a> BitmapFill8bpp<'a> {
    /// Wraps `pixels` as a surface of `width` x `height` pixels. Bytes past the
    /// surface's last pixel are never written.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::BitmapFill8bppSurfaceInvalid`] when `width` is not
    /// a multiple of [`BitDepth::TILE_DIM`] or `pixels` ends before the
    /// surface's last pixel.
    pub fn new(pixels: &'a mut [u8], width: u16, height: u16) -> Result<Self, RenderError> {
        // With a width in whole tiles, the largest length fits even a 32-bit
        // `usize`.
        let required_len = match (width.checked_sub(1), height.checked_sub(1)) {
            (Some(last_x), Some(last_y)) => byte_offset(width, last_x, last_y) + 1,
            _ => 0,
        };
        if usize::from(width) % BitDepth::TILE_DIM != 0 || pixels.len() < required_len {
            return Err(RenderError::BitmapFill8bppSurfaceInvalid {
                width,
                height,
                len: pixels.len(),
            });
        }
        Ok(Self {
            pixels,
            width,
            height,
        })
    }

    /// Replaces each pixel of the rectangle that lies on the surface with
    /// `fill_value`. The rectangle clips at the right and bottom edges; an
    /// empty or wholly off-surface rectangle writes nothing.
    pub fn fill_rect(&mut self, x: u16, y: u16, width: u16, height: u16, fill_value: u8) {
        // Saturating is exact here: no surface edge lies past `u16::MAX`.
        let x_end = x.saturating_add(width).min(self.width);
        let y_end = y.saturating_add(height).min(self.height);
        for row in y..y_end {
            for column in x..x_end {
                self.pixels[byte_offset(self.width, column, row)] = fill_value;
            }
        }
    }
}

/// Offset of the byte holding pixel `(x, y)` on a surface `surface_width`
/// pixels wide.
fn byte_offset(surface_width: u16, x: u16, y: u16) -> usize {
    let (x, y) = (usize::from(x), usize::from(y));
    let tiles_per_row = usize::from(surface_width) / BitDepth::TILE_DIM;
    let tile = y / BitDepth::TILE_DIM * tiles_per_row + x / BitDepth::TILE_DIM;
    tile * BYTES_PER_TILE + y % BitDepth::TILE_DIM * BitDepth::TILE_DIM + x % BitDepth::TILE_DIM
}

#[cfg(test)]
mod tests {
    use super::BitmapFill8bpp;
    use crate::error::RenderError;

    /// A 16x16 surface: two tiles by two.
    const SURFACE_LEN: usize = 256;

    /// A different starting byte at every offset of the 16x16 surface.
    fn background() -> [u8; SURFACE_LEN] {
        std::array::from_fn(|offset| u8::try_from(offset).unwrap())
    }

    /// The 16x16 surface after one fill.
    fn filled(x: u16, y: u16, width: u16, height: u16, fill_value: u8) -> [u8; SURFACE_LEN] {
        let mut pixels = background();
        BitmapFill8bpp::new(&mut pixels, 16, 16)
            .unwrap()
            .fill_rect(x, y, width, height, fill_value);
        pixels
    }

    /// The untouched surface with `byte` at each of `offsets`.
    fn changed(offsets: &[usize], byte: u8) -> [u8; SURFACE_LEN] {
        let mut pixels = background();
        for &offset in offsets {
            pixels[offset] = byte;
        }
        pixels
    }

    fn invalid(width: u16, height: u16, len: usize) -> RenderError {
        RenderError::BitmapFill8bppSurfaceInvalid { width, height, len }
    }

    #[test]
    fn fill_crosses_the_tile_boundary_in_x_and_y() {
        assert_eq!(
            filled(7, 7, 2, 2, 0xA3),
            changed(&[63, 120, 135, 192], 0xA3)
        );
    }

    #[test]
    fn fill_clips_at_the_right_edge() {
        assert_eq!(filled(14, 6, 5, 1, 0xA3), changed(&[118, 119], 0xA3));
    }

    #[test]
    fn fill_clips_at_the_bottom_edge() {
        assert_eq!(filled(6, 14, 1, 5, 0xA3), changed(&[182, 190], 0xA3));
    }

    #[test]
    fn end_sums_past_sixteen_bits_do_not_wrap() {
        assert_eq!(
            filled(15, 15, u16::MAX, u16::MAX, 0xA3),
            changed(&[255], 0xA3)
        );
    }

    #[test]
    fn zero_size_fill_writes_nothing() {
        for (width, height) in [(0, 6), (6, 0), (0, 0)] {
            assert_eq!(filled(3, 4, width, height, 0xA3), background());
        }
    }

    #[test]
    fn fill_starting_at_or_past_an_edge_writes_nothing() {
        for (x, y) in [
            (16, 0),
            (17, 0),
            (u16::MAX, 0),
            (0, 16),
            (0, 17),
            (0, u16::MAX),
        ] {
            assert_eq!(filled(x, y, 8, 8, 0xA3), background(), "origin ({x}, {y})");
        }
        assert_eq!(filled(15, 0, 8, 1, 0xA3), changed(&[71], 0xA3));
        assert_eq!(filled(0, 15, 1, 8, 0xA3), changed(&[184], 0xA3));
    }

    #[test]
    fn fill_value_replaces_the_whole_byte() {
        for fill_value in [0, 15, 0xA3, 0xFF] {
            assert_eq!(
                filled(2, 1, 1, 1, fill_value),
                changed(&[10], fill_value),
                "fill value {fill_value:#04x}"
            );
        }
    }

    #[test]
    fn short_backing_is_rejected_and_left_unchanged() {
        let mut pixels = background();
        let error = BitmapFill8bpp::new(&mut pixels[..255], 16, 16).unwrap_err();
        assert_eq!(error, invalid(16, 16, 255));
        assert_eq!(pixels, background());
    }

    #[test]
    fn width_off_the_tile_grid_is_rejected_and_left_unchanged() {
        let mut pixels = background();
        for height in [16, 0] {
            let error = BitmapFill8bpp::new(&mut pixels, 15, height).unwrap_err();
            assert_eq!(error, invalid(15, height, SURFACE_LEN));
        }
        assert_eq!(pixels, background());
    }

    #[test]
    fn partial_final_tile_row_needs_backing_through_its_last_pixel() {
        let mut pixels = background();
        BitmapFill8bpp::new(&mut pixels[..200], 16, 9)
            .unwrap()
            .fill_rect(15, 8, 1, 1, 0xA3);
        assert_eq!(pixels, changed(&[199], 0xA3));
        let error = BitmapFill8bpp::new(&mut pixels[..199], 16, 9).unwrap_err();
        assert_eq!(error, invalid(16, 9, 199));
    }

    #[test]
    fn partial_final_tile_row_leaves_the_rows_below_the_surface_unchanged() {
        let mut pixels = background();
        BitmapFill8bpp::new(&mut pixels, 16, 9)
            .unwrap()
            .fill_rect(0, 0, 16, 16, 0xA3);
        let on_surface: Vec<usize> = (0..136).chain(192..200).collect();
        assert_eq!(pixels, changed(&on_surface, 0xA3));
    }

    #[test]
    fn longer_backing_is_accepted_and_its_tail_left_unchanged() {
        let mut pixels = [0x5C; SURFACE_LEN + 16];
        BitmapFill8bpp::new(&mut pixels, 16, 16)
            .unwrap()
            .fill_rect(0, 0, u16::MAX, u16::MAX, 0xA3);
        assert_eq!(pixels[..SURFACE_LEN], [0xA3; SURFACE_LEN]);
        assert_eq!(pixels[SURFACE_LEN..], [0x5C; 16]);
    }

    #[test]
    fn empty_surfaces_accept_empty_backing() {
        for (width, height) in [(0, 0), (0, 8), (8, 0)] {
            BitmapFill8bpp::new(&mut [], width, height)
                .unwrap()
                .fill_rect(0, 0, 8, 8, 0xA3);
        }
    }

    #[test]
    fn largest_surface_over_empty_backing_is_rejected() {
        let error = BitmapFill8bpp::new(&mut [], 65528, u16::MAX).unwrap_err();
        assert_eq!(error, invalid(65528, u16::MAX, 0));
    }
}
