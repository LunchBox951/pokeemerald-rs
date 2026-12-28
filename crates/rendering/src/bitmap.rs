//! Copies between tiled bitmaps in GBA pixel layout.
//!
//! A tiled bitmap stores whole 8x8 tiles in row-major tile order, and each
//! tile's pixels row by row. In 4bpp the even pixel of a pair is the low
//! nibble.

use crate::error::RenderError;
use crate::tile::BitDepth;

/// The colour key that disables transparency.
const NO_COLOR_KEY: u8 = 0xFF;

/// Checks that `len` bytes exactly back a tiled `width` by `height` bitmap.
fn check_backing(
    bit_depth: BitDepth,
    len: usize,
    width: u16,
    height: u16,
) -> Result<(), RenderError> {
    let (columns, rows) = (usize::from(width), usize::from(height));
    if !columns.is_multiple_of(BitDepth::TILE_DIM) || !rows.is_multiple_of(BitDepth::TILE_DIM) {
        return Err(RenderError::BitmapDimensionsInvalid { width, height });
    }
    let tiles = (columns / BitDepth::TILE_DIM) * (rows / BitDepth::TILE_DIM);
    let expected = tiles * bit_depth.tile_byte_len();
    if len != expected {
        return Err(RenderError::BitmapSizeMismatch {
            bit_depth,
            expected,
            actual: len,
        });
    }
    Ok(())
}

/// The byte holding pixel `(x, y)` of a tiled bitmap `width` pixels wide.
fn byte_offset(bit_depth: BitDepth, width: u16, x: usize, y: usize) -> usize {
    let tile_columns = usize::from(width) / BitDepth::TILE_DIM;
    let tile = (y / BitDepth::TILE_DIM) * tile_columns + x / BitDepth::TILE_DIM;
    let row_len = bit_depth.tile_byte_len() / BitDepth::TILE_DIM;
    let pixels_per_byte = BitDepth::TILE_DIM / row_len;
    tile * bit_depth.tile_byte_len()
        + (y % BitDepth::TILE_DIM) * row_len
        + (x % BitDepth::TILE_DIM) / pixels_per_byte
}

/// A borrowed, fully backed, tiled 4bpp bitmap.
#[derive(Debug, Clone, Copy)]
pub struct Bitmap4bpp<'a> {
    pixels: &'a [u8],
    width: u16,
    height: u16,
}

impl<'a> Bitmap4bpp<'a> {
    /// Views `pixels` as a `width` by `height` pixel bitmap.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::BitmapDimensionsInvalid`] unless both dimensions
    /// are multiples of the tile side, and
    /// [`RenderError::BitmapSizeMismatch`] unless `pixels` holds exactly that
    /// area.
    pub fn new(pixels: &'a [u8], width: u16, height: u16) -> Result<Self, RenderError> {
        check_backing(BitDepth::Bpp4, pixels.len(), width, height)?;
        Ok(Self {
            pixels,
            width,
            height,
        })
    }
}

/// A mutably borrowed, fully backed, tiled 8bpp bitmap.
#[derive(Debug)]
pub struct Bitmap8bppMut<'a> {
    pixels: &'a mut [u8],
    width: u16,
    height: u16,
}

impl<'a> Bitmap8bppMut<'a> {
    /// Views `pixels` as a `width` by `height` pixel bitmap.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::BitmapDimensionsInvalid`] unless both dimensions
    /// are multiples of the tile side, and
    /// [`RenderError::BitmapSizeMismatch`] unless `pixels` holds exactly that
    /// area.
    pub fn new(pixels: &'a mut [u8], width: u16, height: u16) -> Result<Self, RenderError> {
        check_backing(BitDepth::Bpp8, pixels.len(), width, height)?;
        Ok(Self {
            pixels,
            width,
            height,
        })
    }
}

/// Copies a `width` by `height` rectangle of `src` into `dst`, clipped at the
/// right and bottom edges of `dst`.
///
/// Each written byte is the source pixel's index in the 16-colour bank named by
/// the low four bits of `palette_offset`. A `color_key` of `0xFF` writes every
/// pixel. Any other key leaves the destination byte untouched where an
/// even-column source pixel equals the whole key byte, or an odd-column source
/// pixel equals the key's low four bits, so a key of `0x10` skips index 0 in
/// odd source columns only.
///
/// # Errors
///
/// Returns [`RenderError::BitmapSourceRectOutOfBounds`], before writing
/// anything, if the requested rectangle leaves `src`, even where destination
/// clipping would discard the excess.
#[expect(
    clippy::too_many_arguments,
    reason = "origins, extent, key and palette are independent blit inputs"
)]
pub fn blit_4bpp_to_8bpp(
    src: &Bitmap4bpp<'_>,
    dst: &mut Bitmap8bppMut<'_>,
    src_x: u16,
    src_y: u16,
    dst_x: u16,
    dst_y: u16,
    width: u16,
    height: u16,
    color_key: u8,
    palette_offset: u8,
) -> Result<(), RenderError> {
    let fits = |origin: u16, extent: u16, limit: u16| {
        limit.checked_sub(origin).is_some_and(|room| extent <= room)
    };
    if !fits(src_x, width, src.width) || !fits(src_y, height, src.height) {
        return Err(RenderError::BitmapSourceRectOutOfBounds {
            src_x,
            src_y,
            width,
            height,
            source_width: src.width,
            source_height: src.height,
        });
    }

    let palette_base = (palette_offset & 0x0F) << 4;
    let columns = width.min(dst.width.saturating_sub(dst_x));
    let rows = height.min(dst.height.saturating_sub(dst_y));
    for row in 0..usize::from(rows) {
        let source_y = usize::from(src_y) + row;
        let target_y = usize::from(dst_y) + row;
        for column in 0..usize::from(columns) {
            let source_x = usize::from(src_x) + column;
            let pair = src.pixels[byte_offset(BitDepth::Bpp4, src.width, source_x, source_y)];
            let (index, key) = if source_x.is_multiple_of(2) {
                (pair & 0x0F, color_key)
            } else {
                (pair >> 4, color_key & 0x0F)
            };
            if color_key != NO_COLOR_KEY && index == key {
                continue;
            }
            let target_x = usize::from(dst_x) + column;
            let target = byte_offset(BitDepth::Bpp8, dst.width, target_x, target_y);
            dst.pixels[target] = palette_base | index;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{blit_4bpp_to_8bpp, Bitmap4bpp, Bitmap8bppMut};
    use crate::error::RenderError;
    use crate::tile::BitDepth;

    const FILL: u8 = 0xCC;
    const GUARD: u8 = 0xD7;
    const GUARD_LEN: usize = 2;

    /// A `len` byte destination of [`FILL`] between two runs of [`GUARD`].
    fn guarded(len: usize) -> Vec<u8> {
        let mut bytes = vec![GUARD; len + 2 * GUARD_LEN];
        bytes[GUARD_LEN..GUARD_LEN + len].fill(FILL);
        bytes
    }

    /// [`guarded`] with `changes` applied at offsets inside the destination.
    fn guarded_with(len: usize, changes: &[(usize, u8)]) -> Vec<u8> {
        let mut bytes = guarded(len);
        for &(offset, value) in changes {
            bytes[GUARD_LEN + offset] = value;
        }
        bytes
    }

    fn target(bytes: &mut [u8]) -> &mut [u8] {
        let end = bytes.len() - GUARD_LEN;
        &mut bytes[GUARD_LEN..end]
    }

    #[test]
    fn copy_crosses_tile_boundaries_of_both_surfaces_from_an_odd_source_column() {
        // Source is 24 pixels (three tiles) wide, destination 16 (two).
        let mut source = [0xBC; 192];
        for (offset, value) in [
            (31, 0x1E),
            (60, 0x32),
            (99, 0x4E),
            (128, 0x65),
            (103, 0x7E),
            (132, 0x98),
        ] {
            source[offset] = value;
        }
        let src = Bitmap4bpp::new(&source, 24, 16).unwrap();
        let mut bytes = guarded(256);
        let mut dst = Bitmap8bppMut::new(target(&mut bytes), 16, 16).unwrap();

        blit_4bpp_to_8bpp(&src, &mut dst, 7, 7, 7, 7, 3, 3, 0xFF, 0xBA).unwrap();

        let changes = [
            (63, 0xA1),
            (120, 0xA2),
            (121, 0xA3),
            (135, 0xA4),
            (192, 0xA5),
            (193, 0xA6),
            (143, 0xA7),
            (200, 0xA8),
            (201, 0xA9),
        ];
        assert_eq!(bytes, guarded_with(256, &changes));
    }

    #[test]
    fn copy_clips_at_the_destination_right_and_bottom_edges() {
        // Source pixels (1,1), (2,1), (1,2) and (2,2) hold 1, 2, 3 and 4.
        let mut source = [0xEE; 128];
        source[4] = 0x10;
        source[5] = 0x02;
        source[8] = 0x30;
        source[9] = 0x04;
        let src = Bitmap4bpp::new(&source, 16, 16).unwrap();

        let cases = [
            ((14, 6), (4, 2), [118, 119, 126, 127]),
            ((6, 14), (2, 4), [182, 183, 190, 191]),
            ((14, 14), (4, 4), [246, 247, 254, 255]),
        ];
        for ((dst_x, dst_y), (width, height), offsets) in cases {
            let mut bytes = guarded(256);
            let mut dst = Bitmap8bppMut::new(target(&mut bytes), 16, 16).unwrap();

            blit_4bpp_to_8bpp(
                &src, &mut dst, 1, 1, dst_x, dst_y, width, height, 0xFF, 0xC2,
            )
            .unwrap();

            let changes = [
                (offsets[0], 0x21),
                (offsets[1], 0x22),
                (offsets[2], 0x23),
                (offsets[3], 0x24),
            ];
            assert_eq!(bytes, guarded_with(256, &changes), "({dst_x}, {dst_y})");
        }
    }

    #[test]
    fn origin_at_or_beyond_a_destination_edge_writes_nothing() {
        let source = [0x11; 32];
        let src = Bitmap4bpp::new(&source, 8, 8).unwrap();

        for (dst_x, dst_y) in [
            (16, 0),
            (17, 0),
            (u16::MAX, 0),
            (0, 16),
            (0, 17),
            (0, u16::MAX),
        ] {
            let mut bytes = guarded(256);
            let mut dst = Bitmap8bppMut::new(target(&mut bytes), 16, 16).unwrap();

            blit_4bpp_to_8bpp(&src, &mut dst, 0, 0, dst_x, dst_y, 8, 8, 0xFF, 0).unwrap();

            assert_eq!(bytes, guarded(256), "({dst_x}, {dst_y})");
        }
    }

    #[test]
    fn colour_key_compares_each_nibble_position_differently() {
        // The first row's pixels hold 0, 0, 0, 1, 1, 2, 0, 15.
        let mut source = [0; 32];
        source[..4].copy_from_slice(&[0x00, 0x10, 0x21, 0xF0]);
        let src = Bitmap4bpp::new(&source, 8, 8).unwrap();

        let cases = [
            (0x00, [FILL, FILL, FILL, 0x31, 0x31, 0x32, FILL, 0x3F]),
            (0xFF, [0x30, 0x30, 0x30, 0x31, 0x31, 0x32, 0x30, 0x3F]),
            (0x10, [0x30, FILL, 0x30, 0x31, 0x31, 0x32, 0x30, 0x3F]),
            (0x21, [0x30, 0x30, 0x30, FILL, 0x31, 0x32, 0x30, 0x3F]),
        ];
        for (color_key, row) in cases {
            for palette_offset in [0x03, 0xB3] {
                for src_x in [0, 1] {
                    let mut bytes = guarded(64);
                    let mut dst = Bitmap8bppMut::new(target(&mut bytes), 8, 8).unwrap();

                    blit_4bpp_to_8bpp(
                        &src,
                        &mut dst,
                        src_x,
                        0,
                        0,
                        0,
                        8 - src_x,
                        1,
                        color_key,
                        palette_offset,
                    )
                    .unwrap();

                    let changes: Vec<_> = row[usize::from(src_x)..]
                        .iter()
                        .copied()
                        .enumerate()
                        .collect();
                    assert_eq!(
                        bytes,
                        guarded_with(64, &changes),
                        "key {color_key:#04x}, palette {palette_offset:#04x}, source x {src_x}"
                    );
                }
            }
        }
    }

    #[test]
    fn palette_offset_uses_only_its_low_four_bits() {
        let mut source = [0; 32];
        source[..4].copy_from_slice(&[0x00, 0x10, 0x21, 0xF0]);
        let src = Bitmap4bpp::new(&source, 8, 8).unwrap();

        for palette_offset in [0x0F, 0xFF] {
            let mut bytes = guarded(64);
            let mut dst = Bitmap8bppMut::new(target(&mut bytes), 8, 8).unwrap();

            blit_4bpp_to_8bpp(&src, &mut dst, 0, 0, 0, 0, 8, 1, 0xFF, palette_offset).unwrap();

            let row = [0xF0, 0xF0, 0xF0, 0xF1, 0xF1, 0xF2, 0xF0, 0xFF];
            let changes: Vec<_> = row.into_iter().enumerate().collect();
            assert_eq!(bytes, guarded_with(64, &changes), "{palette_offset:#04x}");
        }
    }

    #[test]
    fn zero_sized_copy_writes_nothing() {
        let source = [0x11; 32];
        let src = Bitmap4bpp::new(&source, 8, 8).unwrap();

        for (src_x, src_y, width, height) in [(0, 0, 0, 8), (0, 0, 8, 0), (8, 8, 0, 0)] {
            let mut bytes = guarded(64);
            let mut dst = Bitmap8bppMut::new(target(&mut bytes), 8, 8).unwrap();

            blit_4bpp_to_8bpp(&src, &mut dst, src_x, src_y, 0, 0, width, height, 0xFF, 0).unwrap();

            assert_eq!(bytes, guarded(64));
        }
    }

    #[test]
    fn empty_surfaces_accept_empty_backing() {
        for (width, height) in [(0, 8), (8, 0), (0, 0)] {
            let src = Bitmap4bpp::new(&[], width, height).unwrap();
            let mut dst = Bitmap8bppMut::new(&mut [], width, height).unwrap();

            blit_4bpp_to_8bpp(&src, &mut dst, 0, 0, 0, 0, 0, 0, 0, 0).unwrap();
        }
    }

    #[test]
    fn surfaces_reject_dimensions_that_are_not_tile_aligned() {
        for (width, height) in [(9, 8), (8, 9)] {
            let expected = RenderError::BitmapDimensionsInvalid { width, height };

            assert_eq!(
                Bitmap4bpp::new(&[0; 64], width, height).unwrap_err(),
                expected
            );
            assert_eq!(
                Bitmap8bppMut::new(&mut [0; 128], width, height).unwrap_err(),
                expected
            );
        }
    }

    #[test]
    fn surfaces_reject_backing_that_does_not_match_their_area() {
        for (width, height, expected, actual) in [(8, 8, 32, 31), (8, 8, 32, 33), (16, 16, 128, 32)]
        {
            assert_eq!(
                Bitmap4bpp::new(&vec![0; actual], width, height).unwrap_err(),
                RenderError::BitmapSizeMismatch {
                    bit_depth: BitDepth::Bpp4,
                    expected,
                    actual,
                }
            );
        }
        for (width, height, expected, actual) in [(8, 8, 64, 63), (8, 8, 64, 65), (16, 16, 256, 64)]
        {
            assert_eq!(
                Bitmap8bppMut::new(&mut vec![0; actual], width, height).unwrap_err(),
                RenderError::BitmapSizeMismatch {
                    bit_depth: BitDepth::Bpp8,
                    expected,
                    actual,
                }
            );
        }
    }

    #[test]
    fn source_rectangle_outside_the_source_is_rejected_before_any_write() {
        let source = [0x11; 32];
        let src = Bitmap4bpp::new(&source, 8, 8).unwrap();

        // (source x, source y, destination x, width, height)
        for (src_x, src_y, dst_x, width, height) in [
            (7, 0, 0, 2, 1),
            (0, 7, 0, 1, 2),
            (0, 0, 7, 9, 1),
            (0, 0, u16::MAX, 9, 1),
            (7, 0, 0, u16::MAX, 1),
            (0, 7, 0, 1, u16::MAX),
            (9, 0, 0, 0, 1),
            (0, 9, 0, 1, 0),
        ] {
            let mut bytes = guarded(64);
            let mut dst = Bitmap8bppMut::new(target(&mut bytes), 8, 8).unwrap();

            let result = blit_4bpp_to_8bpp(
                &src, &mut dst, src_x, src_y, dst_x, 0, width, height, 0xFF, 0,
            );

            assert_eq!(
                result,
                Err(RenderError::BitmapSourceRectOutOfBounds {
                    src_x,
                    src_y,
                    width,
                    height,
                    source_width: 8,
                    source_height: 8,
                })
            );
            assert_eq!(bytes, guarded(64));
        }
    }
}
