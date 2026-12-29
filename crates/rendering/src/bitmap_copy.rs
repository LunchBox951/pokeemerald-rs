//! Keyed rectangle copies between tiled 4bpp pixel buffers.
//!
//! Re-expresses `BlitBitmapRect4Bit` (`pokeemerald/src/blit.c:9-71`), which
//! windows call from `pokeemerald/src/window.c:400-427`.
//!
//! A surface is a run of [`BitDepth::Bpp4`] tiles, stored row by row, with four
//! bytes to each tile row and the left pixel of a byte in its low nibble.
//!
//! Only surface widths that are a multiple of [`BitDepth::TILE_DIM`] are
//! modelled, and the source and destination cannot share storage.

use crate::error::RenderError;
use crate::tile::BitDepth;

const TILE_BYTES: usize = BitDepth::Bpp4.tile_byte_len();
const TILE_ROW_BYTES: usize = TILE_BYTES / BitDepth::TILE_DIM;

/// The validated pixel dimensions of a surface.
#[derive(Debug, Clone, Copy)]
struct Surface {
    width: u16,
    height: u16,
}

impl Surface {
    /// Checks that `len` bytes back every pixel of a `width` by `height`
    /// surface.
    fn new(width: u16, height: u16, len: usize) -> Result<Self, RenderError> {
        let surface = Self { width, height };
        if usize::from(width) % BitDepth::TILE_DIM != 0 || len < surface.required_len() {
            return Err(RenderError::BitmapCopySurfaceInvalid { width, height, len });
        }
        Ok(surface)
    }

    /// Bytes up to and including the one holding the bottom-right pixel.
    fn required_len(self) -> usize {
        let last_x = usize::from(self.width).checked_sub(1);
        let last_y = usize::from(self.height).checked_sub(1);
        last_x
            .zip(last_y)
            .map_or(0, |(x, y)| self.byte_offset(x, y) + 1)
    }

    /// Offset of the byte holding pixel (`x`, `y`). `u16` dimensions keep
    /// every offset inside a surface below `2^31`.
    fn byte_offset(self, x: usize, y: usize) -> usize {
        let tiles_per_row = usize::from(self.width) / BitDepth::TILE_DIM;
        let tile = y / BitDepth::TILE_DIM * tiles_per_row + x / BitDepth::TILE_DIM;
        tile * TILE_BYTES + y % BitDepth::TILE_DIM * TILE_ROW_BYTES + x % BitDepth::TILE_DIM / 2
    }
}

/// Bit position of pixel `x` within its byte.
const fn nibble_shift(x: usize) -> usize {
    x % 2 * 4
}

/// A mutably borrowed 4bpp surface that rectangles are copied into.
#[derive(Debug)]
pub struct BitmapCopy4bpp<'a> {
    pixels: &'a mut [u8],
    surface: Surface,
}

impl<'a> BitmapCopy4bpp<'a> {
    /// Borrows `pixels` as a `width` by `height` pixel destination.
    ///
    /// Bytes past the surface's last pixel are never touched.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::BitmapCopySurfaceInvalid`] if `width` is not a
    /// multiple of [`BitDepth::TILE_DIM`] or `pixels` ends before the last
    /// pixel.
    pub fn new(pixels: &'a mut [u8], width: u16, height: u16) -> Result<Self, RenderError> {
        let surface = Surface::new(width, height, pixels.len())?;
        Ok(Self { pixels, surface })
    }

    /// Copies a rectangle of `source` into this surface.
    ///
    /// Sizes are `(width, height)` and origins are `(x, y)`, all in pixels.
    /// `copy_size` is clipped at this surface's right and bottom edges, and a
    /// copy clipped to nothing reads no source pixel. A source pixel equal to
    /// the whole `color_key` byte is skipped, so `0xFF`, like any key above
    /// `0x0F`, copies every pixel.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::BitmapCopySurfaceInvalid`] if `source` does not
    /// back a `source_size` surface, or
    /// [`RenderError::BitmapCopySourceRectOutOfBounds`] if the clipped copy
    /// would read outside that surface. The destination is unchanged on error.
    pub fn copy_rect(
        &mut self,
        source: &[u8],
        source_size: (u16, u16),
        source_origin: (u16, u16),
        destination_origin: (u16, u16),
        copy_size: (u16, u16),
        color_key: u8,
    ) -> Result<(), RenderError> {
        let (source_width, source_height) = source_size;
        let source_surface = Surface::new(source_width, source_height, source.len())?;

        let (src_x, src_y) = source_origin;
        let (dst_x, dst_y) = destination_origin;
        let width = copy_size.0.min(self.surface.width.saturating_sub(dst_x));
        let height = copy_size.1.min(self.surface.height.saturating_sub(dst_y));
        if width == 0 || height == 0 {
            return Ok(());
        }
        if u32::from(src_x) + u32::from(width) > u32::from(source_width)
            || u32::from(src_y) + u32::from(height) > u32::from(source_height)
        {
            return Err(RenderError::BitmapCopySourceRectOutOfBounds {
                src_x,
                src_y,
                width,
                height,
                source_width,
                source_height,
            });
        }

        for row in 0..usize::from(height) {
            for column in 0..usize::from(width) {
                let x = usize::from(src_x) + column;
                let y = usize::from(src_y) + row;
                let pixel = (source[source_surface.byte_offset(x, y)] >> nibble_shift(x)) & 0x0F;
                if pixel == color_key {
                    continue;
                }

                let x = usize::from(dst_x) + column;
                let y = usize::from(dst_y) + row;
                let byte = &mut self.pixels[self.surface.byte_offset(x, y)];
                let shift = nibble_shift(x);
                *byte = (*byte & !(0x0F << shift)) | (pixel << shift);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::BitmapCopy4bpp;
    use crate::error::RenderError;

    /// Destination filler: pixel A in the low nibble, pixel B in the high one.
    const BACKGROUND: u8 = 0xBA;

    /// `len` bytes of `fill`, with the listed `(offset, byte)` replacements.
    fn bytes_with(len: usize, fill: u8, edits: &[(usize, u8)]) -> Vec<u8> {
        let mut bytes = vec![fill; len];
        for &(offset, value) in edits {
            bytes[offset] = value;
        }
        bytes
    }

    #[test]
    fn all_four_x_parity_pairs_are_byte_exact() {
        // Source row 0 holds pixels 1..=8, left to right.
        let source = bytes_with(32, 0, &[(0, 0x21), (1, 0x43), (2, 0x65), (3, 0x87)]);
        let cases = [
            (0, 2, [(1, 0x21), (2, 0xB3)]),
            (0, 3, [(1, 0x1A), (2, 0x32)]),
            (1, 2, [(1, 0x32), (2, 0xB4)]),
            (1, 3, [(1, 0x2A), (2, 0x43)]),
        ];
        for (src_x, dst_x, edits) in cases {
            let mut pixels = vec![BACKGROUND; 32];
            BitmapCopy4bpp::new(&mut pixels, 8, 8)
                .unwrap()
                .copy_rect(&source, (8, 8), (src_x, 0), (dst_x, 0), (3, 1), 0xFF)
                .unwrap();
            assert_eq!(
                pixels,
                bytes_with(32, BACKGROUND, &edits),
                "source x {src_x}, destination x {dst_x}"
            );
        }
    }

    #[test]
    fn copy_crosses_x_and_y_tile_boundaries_with_independent_surface_widths() {
        // Three source tiles per row against two destination tiles per row.
        let source = bytes_with(
            192,
            0xEE,
            &[(31, 0x1E), (60, 0xE2), (99, 0x3E), (128, 0xE4)],
        );
        let mut pixels = vec![BACKGROUND; 128];

        BitmapCopy4bpp::new(&mut pixels, 16, 16)
            .unwrap()
            .copy_rect(&source, (24, 16), (7, 7), (7, 7), (2, 2), 0xFF)
            .unwrap();

        let edits = [(31, 0x1A), (60, 0xB2), (67, 0x3A), (96, 0xB4)];
        assert_eq!(pixels, bytes_with(128, BACKGROUND, &edits));
    }

    #[test]
    fn destination_clipping_zero_size_and_guard_bytes_are_exact() {
        let source = bytes_with(
            32,
            0,
            &[
                (0, 0x21),
                (1, 0x43),
                (4, 0x65),
                (5, 0x87),
                (8, 0xA9),
                (9, 0xCB),
            ],
        );
        // A 16x9 surface needs 100 bytes. One guard precedes it, one spare
        // byte is lent with it, and one guard follows the borrow.
        let untouched = bytes_with(103, BACKGROUND, &[(0, 0xD7), (101, 0xC6), (102, 0xE9)]);
        let copy = |dst: (u16, u16), size: (u16, u16), src: (u16, u16)| {
            let mut backing = untouched.clone();
            BitmapCopy4bpp::new(&mut backing[1..102], 16, 9)
                .unwrap()
                .copy_rect(&source, (8, 8), src, dst, size, 0xFF)
                .unwrap();
            backing
        };
        let expect = |edits: &[(usize, u8)]| {
            let mut backing = untouched.clone();
            for &(offset, value) in edits {
                backing[1 + offset] = value;
            }
            backing
        };

        assert_eq!(
            copy((14, 7), (4, 3), (0, 0)),
            expect(&[(63, 0x21), (99, 0x65)])
        );
        assert_eq!(copy((15, 8), (4, 3), (0, 0)), expect(&[(99, 0x1A)]));

        for size in [(0, 3), (4, 0), (0, 0)] {
            assert_eq!(copy((0, 0), size, (0, 0)), untouched, "size {size:?}");
            assert_eq!(
                copy((0, 0), size, (u16::MAX, u16::MAX)),
                untouched,
                "size {size:?} from outside the source"
            );
        }
        for dst in [
            (16, 0),
            (17, 0),
            (u16::MAX, 0),
            (0, 9),
            (0, 10),
            (0, u16::MAX),
        ] {
            assert_eq!(
                copy(dst, (u16::MAX, u16::MAX), (1, 1)),
                untouched,
                "destination {dst:?}"
            );
        }
    }

    #[test]
    fn color_key_compares_the_whole_byte_and_ff_copies_pixel_zero() {
        // Source pixels 0, 1, 2, 3.
        let source = bytes_with(32, 0, &[(0, 0x10), (1, 0x32)]);
        let cases = [
            (0xFF, [(0, 0x10), (1, 0x32)]),
            (0x00, [(0, 0x1A), (1, 0x32)]),
            (0x10, [(0, 0x10), (1, 0x32)]),
        ];
        for (color_key, edits) in cases {
            let mut pixels = vec![BACKGROUND; 32];
            BitmapCopy4bpp::new(&mut pixels, 8, 8)
                .unwrap()
                .copy_rect(&source, (8, 8), (0, 0), (0, 0), (4, 1), color_key)
                .unwrap();
            assert_eq!(
                pixels,
                bytes_with(32, BACKGROUND, &edits),
                "color key {color_key:#04X}"
            );
        }
    }

    #[test]
    fn invalid_source_rect_or_short_surface_errors_before_any_write() {
        let source = vec![0x11; 32];
        let mut pixels = vec![BACKGROUND; 128];
        let mut destination = BitmapCopy4bpp::new(&mut pixels, 16, 16).unwrap();

        // The first pixel or row of the first two cases is inside the source.
        let outside = [
            ((7, 0), (2, 1)),
            ((0, 7), (1, 2)),
            ((8, 0), (1, 1)),
            ((u16::MAX, 0), (1, 1)),
        ];
        for ((src_x, src_y), (width, height)) in outside {
            assert_eq!(
                destination.copy_rect(
                    &source,
                    (8, 8),
                    (src_x, src_y),
                    (0, 0),
                    (width, height),
                    0xFF
                ),
                Err(RenderError::BitmapCopySourceRectOutOfBounds {
                    src_x,
                    src_y,
                    width,
                    height,
                    source_width: 8,
                    source_height: 8,
                })
            );
        }

        // One pixel, an empty copy and a fully clipped copy all reject a
        // source that is one byte short of its declared surface.
        for (dst, size) in [((0, 0), (1, 1)), ((0, 0), (0, 0)), ((16, 16), (1, 1))] {
            assert_eq!(
                destination.copy_rect(&source[..31], (8, 8), (0, 0), dst, size, 0xFF),
                Err(RenderError::BitmapCopySurfaceInvalid {
                    width: 8,
                    height: 8,
                    len: 31,
                })
            );
        }
        assert_eq!(pixels, vec![BACKGROUND; 128]);

        let mut short = vec![BACKGROUND; 127];
        assert_eq!(
            BitmapCopy4bpp::new(&mut short, 16, 16).unwrap_err(),
            RenderError::BitmapCopySurfaceInvalid {
                width: 16,
                height: 16,
                len: 127,
            }
        );
        assert_eq!(short, vec![BACKGROUND; 127]);
    }

    #[test]
    fn source_validation_uses_only_the_destination_clipped_read_rectangle() {
        let source = bytes_with(32, 0, &[(31, 0xDE)]);
        let mut pixels = vec![BACKGROUND; 128];

        BitmapCopy4bpp::new(&mut pixels, 16, 16)
            .unwrap()
            .copy_rect(
                &source,
                (8, 8),
                (7, 7),
                (15, 15),
                (u16::MAX, u16::MAX),
                0xFF,
            )
            .unwrap();

        assert_eq!(pixels, bytes_with(128, BACKGROUND, &[(127, 0xDA)]));
    }

    #[test]
    fn partial_height_surfaces_need_storage_through_the_last_pixel() {
        let source = bytes_with(100, 0, &[(99, 0xC2)]);
        let mut pixels = vec![BACKGROUND; 164];

        BitmapCopy4bpp::new(&mut pixels, 24, 9)
            .unwrap()
            .copy_rect(&source, (16, 9), (15, 8), (23, 8), (1, 1), 0xFF)
            .unwrap();

        assert_eq!(pixels, bytes_with(164, BACKGROUND, &[(163, 0xCA)]));
        assert!(BitmapCopy4bpp::new(&mut pixels[..163], 24, 9).is_err());
        assert!(BitmapCopy4bpp::new(&mut pixels, 24, 9)
            .unwrap()
            .copy_rect(&source[..99], (16, 9), (0, 0), (0, 0), (1, 1), 0xFF)
            .is_err());
    }

    #[test]
    fn surface_width_is_checked_even_for_empty_surfaces() {
        let mut pixels = vec![0; 128];
        for (width, height) in [(7, 0), (7, 8), (15, 0), (15, 8)] {
            let invalid = |len| RenderError::BitmapCopySurfaceInvalid { width, height, len };
            assert_eq!(
                BitmapCopy4bpp::new(&mut pixels, width, height).unwrap_err(),
                invalid(128)
            );
            assert_eq!(
                BitmapCopy4bpp::new(&mut [], 8, 0).unwrap().copy_rect(
                    &pixels,
                    (width, height),
                    (0, 0),
                    (0, 0),
                    (0, 0),
                    0xFF
                ),
                Err(invalid(128))
            );
        }
        for (width, height) in [(0, 0), (0, 8), (8, 0)] {
            BitmapCopy4bpp::new(&mut [], width, height)
                .unwrap()
                .copy_rect(&[], (width, height), (0, 0), (0, 0), (1, 1), 0xFF)
                .unwrap();
        }
    }

    #[test]
    fn largest_declared_surface_over_no_storage_is_an_error() {
        assert_eq!(
            BitmapCopy4bpp::new(&mut [], 65528, u16::MAX).unwrap_err(),
            RenderError::BitmapCopySurfaceInvalid {
                width: 65528,
                height: u16::MAX,
                len: 0,
            }
        );
    }

    #[test]
    fn copy_error_messages_name_the_geometry() {
        let surface = RenderError::BitmapCopySurfaceInvalid {
            width: 15,
            height: 16,
            len: 127,
        }
        .to_string();
        for part in ["15x16", "127", "multiple of 8"] {
            assert!(surface.contains(part), "{surface}");
        }

        let rectangle = RenderError::BitmapCopySourceRectOutOfBounds {
            src_x: 7,
            src_y: 3,
            width: 9,
            height: 5,
            source_width: 24,
            source_height: 40,
        }
        .to_string();
        for part in ["9x5", "(7, 3)", "24x40"] {
            assert!(rectangle.contains(part), "{rectangle}");
        }
    }
}
