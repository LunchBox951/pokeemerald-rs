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

    /// A sprite tile copy was given a size index above 3.
    SpriteTileCopySizeInvalid {
        /// Supplied size index.
        size: u8,
    },

    /// A sprite tile copy's tilemap ends before the footprint's last entry.
    SpriteTileCopyTilemapTooShort {
        /// Entry count through the footprint's last entry.
        required: usize,
        /// Supplied entry count.
        actual: usize,
    },

    /// A sprite tile copy's source ends before a tile its tilemap selects.
    SpriteTileCopyTilesTooShort {
        /// The selected tile index.
        tile_index: u16,
        /// Byte count through the end of that tile.
        required: usize,
        /// Supplied byte count.
        actual: usize,
    },

    /// A sprite tile copy's output cannot hold the footprint.
    SpriteTileCopyOutputTooShort {
        /// Byte count of the packed footprint.
        required: usize,
        /// Supplied byte count.
        actual: usize,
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
            Self::SpriteTileCopySizeInvalid { size } => {
                write!(f, "sprite tile copy size {size} is outside 0..=3")
            }
            Self::SpriteTileCopyTilemapTooShort { required, actual } => write!(
                f,
                "sprite tile copy needs at least {required} tilemap entries, got {actual}"
            ),
            Self::SpriteTileCopyTilesTooShort {
                tile_index,
                required,
                actual,
            } => write!(
                f,
                "sprite tile copy tile {tile_index} needs at least {required} source bytes, \
                 got {actual}"
            ),
            Self::SpriteTileCopyOutputTooShort { required, actual } => write!(
                f,
                "sprite tile copy needs at least {required} output bytes, got {actual}"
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

    #[test]
    fn sprite_tile_copy_messages_name_what_was_short() {
        assert_eq!(
            RenderError::SpriteTileCopySizeInvalid { size: 4 }.to_string(),
            "sprite tile copy size 4 is outside 0..=3"
        );
        assert_eq!(
            RenderError::SpriteTileCopyTilemapTooShort {
                required: 34,
                actual: 33,
            }
            .to_string(),
            "sprite tile copy needs at least 34 tilemap entries, got 33"
        );
        assert_eq!(
            RenderError::SpriteTileCopyTilesTooShort {
                tile_index: 1,
                required: 64,
                actual: 63,
            }
            .to_string(),
            "sprite tile copy tile 1 needs at least 64 source bytes, got 63"
        );
        assert_eq!(
            RenderError::SpriteTileCopyOutputTooShort {
                required: 128,
                actual: 127,
            }
            .to_string(),
            "sprite tile copy needs at least 128 output bytes, got 127"
        );
    }
}
