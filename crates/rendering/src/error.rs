//! Rendering data validation errors.

use std::error::Error;
use std::fmt;

use crate::tile::BitDepth;

/// Invalid data supplied to a rendering type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderError {
    /// Packed pixel data does not contain a whole number of tiles.
    InvalidTileDataLen {
        /// Requested tile bit depth.
        bit_depth: BitDepth,
        /// Supplied byte length.
        len: usize,
    },

    /// A regular tilemap's entry count does not match its area.
    TilemapSizeMismatch {
        /// Entry count required by the dimensions.
        expected: usize,
        /// Supplied entry count.
        actual: usize,
    },

    /// A nonempty regular tilemap has unsupported dimensions or an area that
    /// overflows `usize`.
    ///
    /// Valid dimensions are at most 32x32 or exactly 64x32, 32x64, or 64x64.
    TilemapDimensionsInvalid {
        /// Supplied width in tiles.
        width_tiles: usize,
        /// Supplied height in tiles.
        height_tiles: usize,
    },

    /// An affine tilemap's tile area overflows `usize`, or a per-axis pixel
    /// extent (`width_tiles` or `height_tiles` times the tile side length)
    /// leaves the signed texture coordinates affine sampling addresses.
    AffineTilemapDimensionsInvalid {
        /// Supplied width in tiles.
        width_tiles: usize,
        /// Supplied height in tiles.
        height_tiles: usize,
    },

    /// An affine tilemap's tile-index count does not match its area.
    AffineTilemapSizeMismatch {
        /// Tile-index count required by the dimensions.
        expected: usize,
        /// Supplied tile-index count.
        actual: usize,
    },

    /// A tile handed to a tileset holds a palette index its bit depth cannot
    /// express (a 4bpp set given an index above 15).
    TileIndexExceedsBitDepth {
        /// The tileset's bit depth.
        bit_depth: BitDepth,
        /// Position of the offending tile in the supplied list.
        tile: usize,
        /// The first palette index found beyond the bit depth's range.
        index: u8,
    },

    /// A tiled bitmap dimension is not a multiple of the tile side length.
    BitmapDimensionsInvalid {
        /// Supplied width in pixels.
        width: u16,
        /// Supplied height in pixels.
        height: u16,
    },

    /// A tiled bitmap's backing length does not match its area.
    BitmapSizeMismatch {
        /// The bitmap's bit depth.
        bit_depth: BitDepth,
        /// Byte length required by the dimensions.
        expected: usize,
        /// Supplied byte length.
        actual: usize,
    },

    /// A blit's requested source rectangle leaves its source bitmap.
    BitmapSourceRectOutOfBounds {
        /// Left edge of the rectangle in source pixels.
        src_x: u16,
        /// Top edge of the rectangle in source pixels.
        src_y: u16,
        /// Requested width in pixels.
        width: u16,
        /// Requested height in pixels.
        height: u16,
        /// Width of the source bitmap in pixels.
        source_width: u16,
        /// Height of the source bitmap in pixels.
        source_height: u16,
    },
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTileDataLen { bit_depth, len } => write!(
                f,
                "tile data length {len} is not a multiple of the {bit_depth:?} tile byte size ({})",
                bit_depth.tile_byte_len(),
            ),
            Self::TilemapSizeMismatch { expected, actual } => write!(
                f,
                "tilemap expected {expected} screen entries, got {actual}"
            ),
            Self::TilemapDimensionsInvalid {
                width_tiles,
                height_tiles,
            } => write!(
                f,
                "tilemap dimensions {width_tiles}x{height_tiles} are not a valid single- or \
                 multi-screenblock size"
            ),
            Self::AffineTilemapDimensionsInvalid {
                width_tiles,
                height_tiles,
            } => write!(
                f,
                "affine tilemap dimensions {width_tiles}x{height_tiles} are not addressable"
            ),
            Self::AffineTilemapSizeMismatch { expected, actual } => write!(
                f,
                "affine tilemap expected {expected} tile indices, got {actual}"
            ),
            Self::TileIndexExceedsBitDepth {
                bit_depth,
                tile,
                index,
            } => write!(
                f,
                "tile {tile} holds palette index {index}, which a {bit_depth:?} tileset cannot hold"
            ),
            Self::BitmapDimensionsInvalid { width, height } => write!(
                f,
                "bitmap dimensions {width}x{height} are not multiples of the {} pixel tile side",
                BitDepth::TILE_DIM,
            ),
            Self::BitmapSizeMismatch {
                bit_depth,
                expected,
                actual,
            } => write!(
                f,
                "{bit_depth:?} bitmap expected {expected} bytes, got {actual}"
            ),
            Self::BitmapSourceRectOutOfBounds {
                src_x,
                src_y,
                width,
                height,
                source_width,
                source_height,
            } => write!(
                f,
                "source rectangle {width}x{height} at ({src_x}, {src_y}) leaves the \
                 {source_width}x{source_height} source bitmap"
            ),
        }
    }
}

impl Error for RenderError {}

#[cfg(test)]
mod tests {
    use super::RenderError;
    use crate::tile::BitDepth;

    #[test]
    fn display_messages_are_non_empty_and_mention_the_numbers() {
        let err = RenderError::InvalidTileDataLen {
            bit_depth: BitDepth::Bpp4,
            len: 31,
        };
        let msg = err.to_string();
        assert!(msg.contains("31"));
        assert!(msg.contains("32"));

        let err = RenderError::TileIndexExceedsBitDepth {
            bit_depth: BitDepth::Bpp4,
            tile: 3,
            index: 16,
        };
        let msg = err.to_string();
        assert!(msg.contains('3'));
        assert!(msg.contains("16"));

        let err = RenderError::TilemapSizeMismatch {
            expected: 6,
            actual: 5,
        };
        let msg = err.to_string();
        assert!(msg.contains('6'));
        assert!(msg.contains('5'));

        let err = RenderError::TilemapDimensionsInvalid {
            width_tiles: 33,
            height_tiles: 1,
        };
        let msg = err.to_string();
        assert!(msg.contains("33"));
        assert!(msg.contains('1'));

        let err = RenderError::AffineTilemapDimensionsInvalid {
            width_tiles: usize::MAX,
            height_tiles: 2,
        };
        let msg = err.to_string();
        assert!(msg.contains(&usize::MAX.to_string()));
        assert!(msg.contains('2'));

        let err = RenderError::BitmapDimensionsInvalid {
            width: 9,
            height: 16,
        };
        let msg = err.to_string();
        assert!(msg.contains("9x16"));

        let err = RenderError::BitmapSizeMismatch {
            bit_depth: BitDepth::Bpp8,
            expected: 256,
            actual: 64,
        };
        let msg = err.to_string();
        assert!(msg.contains("256"));
        assert!(msg.contains("64"));

        let err = RenderError::BitmapSourceRectOutOfBounds {
            src_x: 7,
            src_y: 3,
            width: 9,
            height: 5,
            source_width: 16,
            source_height: 24,
        };
        let msg = err.to_string();
        assert!(msg.contains("9x5 at (7, 3)"));
        assert!(msg.contains("16x24"));
    }
}
