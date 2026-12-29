//! Rectangle fills into a tiled 4bpp bitmap buffer.
//!
//! The buffer is laid out as 4bpp tile data: 32 bytes per 8x8 tile, tiles in
//! rows, two pixels per byte with the even X pixel in the low nibble. The fill
//! re-expresses `FillBitmapRect4Bit` (`pokeemerald/src/blit.c:73-104`) for
//! surfaces whose width is a multiple of the tile side
//! `(behavioral-fidelity)`.

use crate::error::RenderError;
use crate::tile::BitDepth;

const PIXELS_PER_BYTE: usize = 2;
const BYTES_PER_TILE: usize = BitDepth::Bpp4.tile_byte_len();
const BYTES_PER_TILE_ROW: usize = BYTES_PER_TILE / BitDepth::TILE_DIM;

/// A tiled 4bpp bitmap borrowed for rectangle fills.
#[derive(Debug)]
pub struct BitmapFill4bpp<'a> {
    pixels: &'a mut [u8],
    width: u16,
    height: u16,
}

impl<'a> BitmapFill4bpp<'a> {
    /// Wraps `pixels` as a surface of `width` x `height` pixels. Bytes past the
    /// surface's last pixel are never written.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::BitmapFillSurfaceInvalid`] when `width` is not a
    /// multiple of [`BitDepth::TILE_DIM`] or `pixels` ends before the
    /// surface's last pixel.
    pub fn new(pixels: &'a mut [u8], width: u16, height: u16) -> Result<Self, RenderError> {
        let required_len = match (width.checked_sub(1), height.checked_sub(1)) {
            (Some(last_x), Some(last_y)) => byte_offset(width, last_x, last_y) + 1,
            _ => 0,
        };
        if usize::from(width) % BitDepth::TILE_DIM != 0 || pixels.len() < required_len {
            return Err(RenderError::BitmapFillSurfaceInvalid {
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

    /// Writes the low four bits of `fill_value` to each pixel of the rectangle
    /// that lies on the surface. The rectangle clips at the right and bottom
    /// edges; an empty or wholly off-surface rectangle writes nothing.
    pub fn fill_rect(&mut self, x: u16, y: u16, width: u16, height: u16, fill_value: u8) {
        const LOW_NIBBLE: u8 = 0x0F;
        const HIGH_NIBBLE: u8 = 0xF0;

        let color = fill_value & LOW_NIBBLE;
        // Saturating is exact here: no surface edge lies past `u16::MAX`.
        let x_end = x.saturating_add(width).min(self.width);
        let y_end = y.saturating_add(height).min(self.height);
        for row in y..y_end {
            for column in x..x_end {
                let byte = &mut self.pixels[byte_offset(self.width, column, row)];
                *byte = if usize::from(column) % PIXELS_PER_BYTE == 0 {
                    (*byte & HIGH_NIBBLE) | color
                } else {
                    (*byte & LOW_NIBBLE) | (color << 4)
                };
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
    tile * BYTES_PER_TILE
        + y % BitDepth::TILE_DIM * BYTES_PER_TILE_ROW
        + x % BitDepth::TILE_DIM / PIXELS_PER_BYTE
}

#[cfg(test)]
mod tests {
    use super::BitmapFill4bpp;
    use crate::error::RenderError;

    /// Differs in both nibbles from every fill value the tests write.
    const BACKGROUND: u8 = 0xB6;
    /// A 16x16 surface: two tiles by two.
    const SURFACE_LEN: usize = 128;

    /// The 16x16 surface after one fill.
    fn filled(x: u16, y: u16, width: u16, height: u16, fill_value: u8) -> [u8; SURFACE_LEN] {
        let mut pixels = [BACKGROUND; SURFACE_LEN];
        BitmapFill4bpp::new(&mut pixels, 16, 16)
            .unwrap()
            .fill_rect(x, y, width, height, fill_value);
        pixels
    }

    /// The untouched surface with the `(offset, byte)` changes applied.
    fn changed(changes: &[(usize, u8)]) -> [u8; SURFACE_LEN] {
        let mut pixels = [BACKGROUND; SURFACE_LEN];
        for &(offset, byte) in changes {
            pixels[offset] = byte;
        }
        pixels
    }

    #[test]
    fn single_pixel_at_even_x_replaces_only_the_low_nibble() {
        assert_eq!(filled(2, 1, 1, 1, 3), changed(&[(5, 0xB3)]));
    }

    #[test]
    fn single_pixel_at_odd_x_replaces_only_the_high_nibble() {
        assert_eq!(filled(3, 1, 1, 1, 3), changed(&[(5, 0x36)]));
    }

    #[test]
    fn fill_crosses_the_tile_boundary_in_x_and_y() {
        assert_eq!(
            filled(7, 7, 2, 2, 3),
            changed(&[(31, 0x36), (60, 0xB3), (67, 0x36), (96, 0xB3)])
        );
    }

    #[test]
    fn fill_clips_at_the_right_edge() {
        assert_eq!(filled(14, 6, 5, 1, 3), changed(&[(59, 0x33)]));
    }

    #[test]
    fn fill_clips_at_the_bottom_edge() {
        assert_eq!(filled(6, 14, 1, 5, 3), changed(&[(91, 0xB3), (95, 0xB3)]));
    }

    #[test]
    fn fill_clips_extents_that_overflow_sixteen_bits() {
        assert_eq!(
            filled(15, 15, u16::MAX, u16::MAX, 3),
            changed(&[(127, 0x36)])
        );
    }

    #[test]
    fn zero_area_fill_writes_nothing() {
        for (width, height) in [(0, 6), (6, 0), (0, 0)] {
            assert_eq!(filled(3, 4, width, height, 3), changed(&[]));
        }
        assert_eq!(filled(3, 4, 1, 1, 3), changed(&[(17, 0x36)]));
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
            assert_eq!(filled(x, y, 8, 8, 3), changed(&[]), "origin ({x}, {y})");
        }
        assert_eq!(filled(15, 0, 8, 1, 3), changed(&[(35, 0x36)]));
        assert_eq!(filled(0, 15, 1, 8, 3), changed(&[(92, 0xB3)]));
    }

    #[test]
    fn fill_writes_the_low_four_bits_of_the_fill_value() {
        for (fill_value, byte) in [(0, 0x00), (15, 0xFF), (0xA3, 0x33)] {
            assert_eq!(filled(0, 0, 2, 1, fill_value), changed(&[(0, byte)]));
        }
    }

    #[test]
    fn short_backing_is_rejected_and_left_unchanged() {
        let mut pixels = [BACKGROUND; SURFACE_LEN];
        let error = BitmapFill4bpp::new(&mut pixels[..127], 16, 16).unwrap_err();
        assert_eq!(
            error,
            RenderError::BitmapFillSurfaceInvalid {
                width: 16,
                height: 16,
                len: 127,
            }
        );
        assert_eq!(pixels, changed(&[]));
    }

    #[test]
    fn width_off_the_tile_grid_is_rejected() {
        let mut pixels = [BACKGROUND; SURFACE_LEN];
        for height in [16, 0] {
            let error = BitmapFill4bpp::new(&mut pixels, 15, height).unwrap_err();
            assert_eq!(
                error,
                RenderError::BitmapFillSurfaceInvalid {
                    width: 15,
                    height,
                    len: SURFACE_LEN,
                }
            );
        }
    }

    #[test]
    fn partial_final_tile_row_needs_backing_through_its_last_pixel() {
        let mut pixels = [BACKGROUND; SURFACE_LEN];
        BitmapFill4bpp::new(&mut pixels[..100], 16, 9)
            .unwrap()
            .fill_rect(15, 8, 1, 1, 3);
        assert_eq!(pixels, changed(&[(99, 0x36)]));
        assert!(BitmapFill4bpp::new(&mut pixels[..99], 16, 9).is_err());
    }

    #[test]
    fn longer_backing_is_accepted_and_its_tail_left_unchanged() {
        let mut pixels = [BACKGROUND; SURFACE_LEN + 16];
        BitmapFill4bpp::new(&mut pixels, 16, 16)
            .unwrap()
            .fill_rect(0, 0, u16::MAX, u16::MAX, 3);
        assert_eq!(pixels[..SURFACE_LEN], [0x33; SURFACE_LEN]);
        assert_eq!(pixels[SURFACE_LEN..], [BACKGROUND; 16]);
    }

    #[test]
    fn empty_surfaces_accept_empty_backing() {
        for (width, height) in [(0, 0), (0, 8), (8, 0)] {
            BitmapFill4bpp::new(&mut [], width, height)
                .unwrap()
                .fill_rect(0, 0, 8, 8, 3);
        }
    }

    #[test]
    fn largest_surface_over_empty_backing_is_rejected() {
        assert!(BitmapFill4bpp::new(&mut [], 65528, u16::MAX).is_err());
    }
}
