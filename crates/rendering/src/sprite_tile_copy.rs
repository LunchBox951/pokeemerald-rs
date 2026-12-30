//! Bakes background tiles, flips applied, into a packed 4bpp sprite sheet.

use crate::error::RenderError;
use crate::oam::{obj_dimensions, ObjShape};
use crate::tile::BitDepth;
use crate::tilemap::ScreenEntry;

const TILE_BYTES: usize = BitDepth::Bpp4.tile_byte_len();
const ROW_BYTES: usize = TILE_BYTES / BitDepth::TILE_DIM;
/// Entries between the starts of consecutive footprint rows in the tilemap.
const TILEMAP_PITCH: usize = 32;
const MAX_SIZE: u8 = 3;

/// Copies the tiles a sprite-sized tilemap rectangle selects into `output`.
///
/// The rectangle has the footprint of `shape` and `size`, starts at
/// `tilemap[0]`, and has rows 32 entries apart, with no clipping or wrapping at
/// column 31. Each [`ScreenEntry`] picks a tile of the packed 4bpp `tiles` and
/// its flips; its palette bank is ignored. `output` receives one 32-byte tile
/// per entry, row by row, and keeps any bytes beyond the footprint.
///
/// # Errors
///
/// Leaves `output` unchanged and returns:
///
/// - [`RenderError::SpriteTileCopySizeInvalid`] if `size` is above 3.
/// - [`RenderError::SpriteTileCopyTilemapTooShort`] if `tilemap` ends before the
///   rectangle's last entry.
/// - [`RenderError::SpriteTileCopyOutputTooShort`] if `output` cannot hold the
///   footprint.
/// - [`RenderError::SpriteTileCopyTilesTooShort`] if `tiles` ends before a
///   selected tile.
pub fn copy_sprite_tiles(
    shape: ObjShape,
    size: u8,
    tiles: &[u8],
    tilemap: &[u16],
    output: &mut [u8],
) -> Result<(), RenderError> {
    if size > MAX_SIZE {
        return Err(RenderError::SpriteTileCopySizeInvalid { size });
    }
    let (width_px, height_px) = obj_dimensions(shape, size);
    let width = width_px / BitDepth::TILE_DIM;
    let height = height_px / BitDepth::TILE_DIM;

    let required = (height - 1) * TILEMAP_PITCH + width;
    if tilemap.len() < required {
        return Err(RenderError::SpriteTileCopyTilemapTooShort {
            required,
            actual: tilemap.len(),
        });
    }
    let required = width * height * TILE_BYTES;
    if output.len() < required {
        return Err(RenderError::SpriteTileCopyOutputTooShort {
            required,
            actual: output.len(),
        });
    }

    let entries = || {
        tilemap
            .chunks(TILEMAP_PITCH)
            .take(height)
            .flat_map(|row| &row[..width])
            .map(|&raw| ScreenEntry::from_raw(raw))
    };
    for entry in entries() {
        let required = (usize::from(entry.tile_index()) + 1) * TILE_BYTES;
        if tiles.len() < required {
            return Err(RenderError::SpriteTileCopyTilesTooShort {
                tile_index: entry.tile_index(),
                required,
                actual: tiles.len(),
            });
        }
    }

    for (entry, baked) in entries().zip(output.chunks_exact_mut(TILE_BYTES)) {
        let start = usize::from(entry.tile_index()) * TILE_BYTES;
        bake_tile(entry, &tiles[start..start + TILE_BYTES], baked);
    }
    Ok(())
}

/// Writes `source` to `baked` with the entry's flips applied.
fn bake_tile(entry: ScreenEntry, source: &[u8], baked: &mut [u8]) {
    for (row, pixels) in baked.chunks_exact_mut(ROW_BYTES).enumerate() {
        let source_row = if entry.v_flip() {
            BitDepth::TILE_DIM - 1 - row
        } else {
            row
        };
        pixels.copy_from_slice(&source[source_row * ROW_BYTES..][..ROW_BYTES]);
        if entry.h_flip() {
            pixels.reverse();
            for byte in pixels {
                *byte = byte.rotate_left(4);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::copy_sprite_tiles;
    use crate::error::RenderError;
    use crate::oam::ObjShape;

    const H_FLIP: u16 = 0x0400;
    const V_FLIP: u16 = 0x0800;
    const UNTOUCHED: u8 = 0xA5;

    /// Every shape and size with its width and height in tiles.
    const FOOTPRINTS: [(ObjShape, u8, usize, usize); 12] = [
        (ObjShape::Square, 0, 1, 1),
        (ObjShape::Square, 1, 2, 2),
        (ObjShape::Square, 2, 4, 4),
        (ObjShape::Square, 3, 8, 8),
        (ObjShape::Horizontal, 0, 2, 1),
        (ObjShape::Horizontal, 1, 4, 1),
        (ObjShape::Horizontal, 2, 4, 2),
        (ObjShape::Horizontal, 3, 8, 4),
        (ObjShape::Vertical, 0, 1, 2),
        (ObjShape::Vertical, 1, 1, 4),
        (ObjShape::Vertical, 2, 2, 4),
        (ObjShape::Vertical, 3, 4, 8),
    ];

    /// A tile with no horizontal or vertical symmetry.
    const ASYMMETRIC: [u8; 32] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, //
        0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, //
        0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, //
        0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F,
    ];

    #[test]
    fn every_footprint_packs_rows_from_a_32_entry_pitch() {
        for (shape, size, width, height) in FOOTPRINTS {
            let entry_count = (height - 1) * 32 + width;
            // Gaps between rows select a tile the source does not hold.
            let mut tilemap = vec![0x03FF; entry_count];
            for y in 0..height {
                for x in 0..width {
                    tilemap[y * 32 + x] = u16::try_from(y * 32 + x).unwrap();
                }
            }
            let tiles: Vec<u8> = (0..entry_count)
                .flat_map(|tile| [u8::try_from(tile).unwrap(); 32])
                .collect();
            let mut output = vec![UNTOUCHED; width * height * 32 + 7];

            copy_sprite_tiles(shape, size, &tiles, &tilemap, &mut output).unwrap();

            let mut expected: Vec<u8> = (0..height)
                .flat_map(|y| (0..width).map(move |x| y * 32 + x))
                .flat_map(|tile| [u8::try_from(tile).unwrap(); 32])
                .collect();
            expected.extend([UNTOUCHED; 7]);
            assert_eq!(output, expected, "{shape:?} size {size}");
        }
    }

    #[test]
    fn flip_bits_mirror_rows_and_nibbles_within_each_tile() {
        let horizontal: [u8; 32] = [
            0x30, 0x20, 0x10, 0x00, 0x70, 0x60, 0x50, 0x40, //
            0xB0, 0xA0, 0x90, 0x80, 0xF0, 0xE0, 0xD0, 0xC0, //
            0x31, 0x21, 0x11, 0x01, 0x71, 0x61, 0x51, 0x41, //
            0xB1, 0xA1, 0x91, 0x81, 0xF1, 0xE1, 0xD1, 0xC1,
        ];
        let vertical: [u8; 32] = [
            0x1C, 0x1D, 0x1E, 0x1F, 0x18, 0x19, 0x1A, 0x1B, //
            0x14, 0x15, 0x16, 0x17, 0x10, 0x11, 0x12, 0x13, //
            0x0C, 0x0D, 0x0E, 0x0F, 0x08, 0x09, 0x0A, 0x0B, //
            0x04, 0x05, 0x06, 0x07, 0x00, 0x01, 0x02, 0x03,
        ];
        let both: [u8; 32] = [
            0xF1, 0xE1, 0xD1, 0xC1, 0xB1, 0xA1, 0x91, 0x81, //
            0x71, 0x61, 0x51, 0x41, 0x31, 0x21, 0x11, 0x01, //
            0xF0, 0xE0, 0xD0, 0xC0, 0xB0, 0xA0, 0x90, 0x80, //
            0x70, 0x60, 0x50, 0x40, 0x30, 0x20, 0x10, 0x00,
        ];

        for (entry, expected) in [
            (0, ASYMMETRIC),
            (H_FLIP, horizontal),
            (V_FLIP, vertical),
            (H_FLIP | V_FLIP, both),
        ] {
            let mut output = [UNTOUCHED; 32];
            copy_sprite_tiles(ObjShape::Square, 0, &ASYMMETRIC, &[entry], &mut output).unwrap();
            assert_eq!(output, expected, "entry {entry:#06x}");

            let mut output = [UNTOUCHED; 32];
            copy_sprite_tiles(ObjShape::Square, 0, &[0; 32], &[entry], &mut output).unwrap();
            assert_eq!(output, [0; 32], "zero pixels, entry {entry:#06x}");
        }
    }

    #[test]
    fn ten_bit_indices_select_tiles_and_palette_bits_are_ignored() {
        let mut tiles = vec![0xEE; 1024 * 32];
        tiles[..32].fill(0x21);
        tiles[1023 * 32..].fill(0x43);
        let mut expected = [0x21; 64];
        expected[32..].fill(0x43);

        for palette_bits in [0x0000, 0x1000, 0xF000] {
            let tilemap = [palette_bits, palette_bits | 1023];
            let mut output = [UNTOUCHED; 64];
            copy_sprite_tiles(ObjShape::Horizontal, 0, &tiles, &tilemap, &mut output).unwrap();
            assert_eq!(output, expected, "palette bits {palette_bits:#06x}");
        }

        let flipped = |palette_bits: u16| {
            let mut output = [UNTOUCHED; 32];
            let entry = palette_bits | H_FLIP | V_FLIP;
            copy_sprite_tiles(ObjShape::Square, 0, &ASYMMETRIC, &[entry], &mut output).unwrap();
            output
        };
        assert_eq!(flipped(0xF000), flipped(0));
    }

    #[test]
    fn a_start_past_column_31_reads_straight_on_at_a_32_entry_pitch() {
        let mut whole_map = [0x03FF; 65];
        whole_map[31] = 1;
        whole_map[32] = 2;
        whole_map[63] = 3;
        whole_map[64] = 4;
        let tiles: Vec<u8> = [0x00, 0x11, 0x22, 0x33, 0x44]
            .into_iter()
            .flat_map(|fill| [fill; 32])
            .collect();
        let mut output = [UNTOUCHED; 130];

        copy_sprite_tiles(ObjShape::Square, 1, &tiles, &whole_map[31..], &mut output).unwrap();

        assert_eq!(output[..32], [0x11; 32]);
        assert_eq!(output[32..64], [0x22; 32]);
        assert_eq!(output[64..96], [0x33; 32]);
        assert_eq!(output[96..128], [0x44; 32]);
        assert_eq!(output[128..], [UNTOUCHED; 2]);
    }

    #[test]
    fn entries_after_the_last_footprint_entry_are_not_validated() {
        let mut tilemap = [0x03FF; 64];
        for index in [0, 1, 32, 33] {
            tilemap[index] = 0;
        }
        let mut output = [UNTOUCHED; 128];

        copy_sprite_tiles(ObjShape::Square, 1, &[0x5A; 33], &tilemap, &mut output).unwrap();

        assert_eq!(output, [0x5A; 128]);
    }

    fn assert_rejected(
        size: u8,
        tiles: &[u8],
        tilemap: &[u16],
        output_len: usize,
        expected: RenderError,
    ) {
        let before: Vec<u8> = (0..=u8::MAX).cycle().take(output_len).collect();
        let mut output = before.clone();
        let result = copy_sprite_tiles(ObjShape::Square, size, tiles, tilemap, &mut output);
        assert_eq!(result, Err(expected));
        assert_eq!(output, before);
    }

    #[test]
    fn a_size_above_3_is_rejected_rather_than_masked() {
        for size in [4, u8::MAX] {
            assert_rejected(
                size,
                &[0; 32],
                &[0; 232],
                2048,
                RenderError::SpriteTileCopySizeInvalid { size },
            );
        }
    }

    #[test]
    fn a_short_tilemap_is_rejected_before_any_write() {
        for (size, actual, required) in [(0, 0, 1), (1, 33, 34), (3, 231, 232)] {
            assert_rejected(
                size,
                &[0; 32],
                &vec![0; actual],
                2048,
                RenderError::SpriteTileCopyTilemapTooShort { required, actual },
            );
        }
    }

    #[test]
    fn a_short_output_is_rejected_before_any_write() {
        for (size, actual, required) in [(0, 31, 32), (1, 127, 128)] {
            assert_rejected(
                size,
                &[0; 32],
                &[0; 34],
                actual,
                RenderError::SpriteTileCopyOutputTooShort { required, actual },
            );
        }
    }

    #[test]
    fn a_short_tile_source_is_rejected_before_any_write() {
        // Only the last selected entry is out of range.
        let mut tilemap = [0; 34];
        tilemap[33] = 1;
        for actual in [32, 63] {
            assert_rejected(
                1,
                &vec![0; actual],
                &tilemap,
                128,
                RenderError::SpriteTileCopyTilesTooShort {
                    tile_index: 1,
                    required: 64,
                    actual,
                },
            );
        }
        for (tile_index, actual, required) in [(0, 31, 32), (1023, 32767, 32768)] {
            assert_rejected(
                0,
                &vec![0; actual],
                &[tile_index],
                32,
                RenderError::SpriteTileCopyTilesTooShort {
                    tile_index,
                    required,
                    actual,
                },
            );
        }
    }
}
