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

    /// A 4bpp copy surface has a width that is not a multiple of the tile
    /// side, or storage that ends before its last pixel.
    BitmapCopySurfaceInvalid {
        /// Declared surface width in pixels.
        width: u16,
        /// Declared surface height in pixels.
        height: u16,
        /// Supplied byte length.
        len: usize,
    },

    /// The part of a 4bpp copy that the destination keeps reads outside the
    /// source surface.
    BitmapCopySourceRectOutOfBounds {
        /// Left edge of the read rectangle in source pixels.
        src_x: u16,
        /// Top edge of the read rectangle in source pixels.
        src_y: u16,
        /// Width of the read rectangle, after destination clipping.
        width: u16,
        /// Height of the read rectangle, after destination clipping.
        height: u16,
        /// Source surface width in pixels.
        source_width: u16,
        /// Source surface height in pixels.
        source_height: u16,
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
            Self::BitmapCopySurfaceInvalid { width, height, len } => write!(
                f,
                "4bpp copy surface {width}x{height} over {len} bytes needs a width that is a \
                 multiple of {} and storage through its last pixel",
                BitDepth::TILE_DIM,
            ),
            Self::BitmapCopySourceRectOutOfBounds {
                src_x,
                src_y,
                width,
                height,
                source_width,
                source_height,
            } => write!(
                f,
                "source read rectangle {width}x{height} at ({src_x}, {src_y}) leaves the \
                 {source_width}x{source_height} 4bpp copy surface"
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
    }
}
