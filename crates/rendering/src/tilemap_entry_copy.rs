//! Rewrites one regular-background screen entry for a rectangle copy with tile
//! and palette offsets (upstream `CopyTileMapEntry`, `src/bg.c:1169-1190`).
//!
//! Entries stay raw `u16` values because the offsets carry across the fields
//! that [`crate::ScreenEntry`] decodes.

const TILE_MASK: u16 = 0x03FF;
const TILE_AND_FLIP_MASK: u16 = 0x0FFF;
/// The flip and palette bits.
const ATTRIBUTE_MASK: u16 = 0xFC00;
const PALETTE_SHIFT: u32 = 12;
const MAX_PALETTE_OFFSET: u8 = 15;

/// Returns the screen entry that replaces `old_destination_entry` when
/// `source_entry` is copied over it.
///
/// `palette_mode` selects the rule. Every result wraps to 16 bits, and only
/// mode 16 reads `old_destination_entry`:
///
/// - `0..=15`: the low 12 bits of `source_entry + tile_offset`, plus palette
///   `palette_mode + palette_offset`. The source palette is replaced, and a
///   carry out of the tile index reaches the flip bits.
/// - `16`: bits 10-15 of `old_destination_entry`, plus `palette_offset` in the
///   palette bits, with the low 10 bits of `source_entry + tile_offset` as the
///   tile. The source flips and palette are dropped.
/// - `17..=255`: `source_entry + tile_offset`, plus `palette_offset` in the
///   palette bits.
///
/// # Panics
///
/// Panics if `palette_offset` is above 15.
#[must_use]
pub fn copy_tilemap_entry(
    source_entry: u16,
    old_destination_entry: u16,
    palette_mode: u8,
    tile_offset: i16,
    palette_offset: u8,
) -> u16 {
    assert!(
        palette_offset <= MAX_PALETTE_OFFSET,
        "palette offset {palette_offset} is above {MAX_PALETTE_OFFSET}"
    );
    let offset_source = source_entry.wrapping_add_signed(tile_offset);
    let palette_increment = u16::from(palette_offset) << PALETTE_SHIFT;
    match palette_mode {
        0..=15 => (offset_source & TILE_AND_FLIP_MASK)
            .wrapping_add(u16::from(palette_mode) << PALETTE_SHIFT)
            .wrapping_add(palette_increment),
        16 => {
            let attributes =
                (old_destination_entry & ATTRIBUTE_MASK).wrapping_add(palette_increment);
            attributes | (offset_source & TILE_MASK)
        }
        _ => offset_source.wrapping_add(palette_increment),
    }
}

#[cfg(test)]
mod tests {
    use super::copy_tilemap_entry;
    use crate::tilemap::ScreenEntry;

    #[test]
    fn modes_0_to_15_replace_the_source_palette() {
        let expected = [
            0x25A5, 0x35A5, 0x45A5, 0x55A5, 0x65A5, 0x75A5, 0x85A5, 0x95A5, 0xA5A5, 0xB5A5, 0xC5A5,
            0xD5A5, 0xE5A5, 0xF5A5, 0x05A5, 0x15A5,
        ];
        for (mode, expected) in (0..=15).zip(expected) {
            for source in [0xF5A5, 0x05A5] {
                assert_eq!(
                    copy_tilemap_entry(source, 0xC123, mode, 0, 2),
                    expected,
                    "source {source:#06X}, mode {mode}"
                );
            }
        }
    }

    #[test]
    fn palette_replacement_carries_the_tile_index_into_the_flips() {
        let flipped = copy_tilemap_entry(0x03FF, 0xFFFF, 3, 1, 2);
        assert_eq!(flipped, 0x5400);
        assert_eq!(
            ScreenEntry::from_raw(flipped),
            ScreenEntry::new(0, true, false, 5)
        );

        let cleared = copy_tilemap_entry(0x0FFF, 0xFFFF, 3, 1, 2);
        assert_eq!(cleared, 0x5000);
        assert_eq!(
            ScreenEntry::from_raw(cleared),
            ScreenEntry::new(0, false, false, 5)
        );
    }

    #[test]
    fn mode_16_keeps_destination_flips_and_drops_source_flips() {
        assert_eq!(copy_tilemap_entry(0xF155, 0xACAA, 16, 0, 0), 0xAD55);
        assert_eq!(copy_tilemap_entry(0xFD55, 0xA2AA, 16, 0, 0), 0xA155);
        assert_eq!(copy_tilemap_entry(0xF155, 0xA2AA, 16, 0, 0), 0xA155);
    }

    #[test]
    fn mode_16_wraps_the_tile_index_within_10_bits() {
        assert_eq!(copy_tilemap_entry(0x03FF, 0xAC55, 16, 1, 0), 0xAC00);
    }

    #[test]
    fn mode_16_adds_the_palette_offset_to_the_destination_palette() {
        assert_eq!(copy_tilemap_entry(0xF155, 0xACAA, 16, 0, 2), 0xCD55);
        // The carry leaves bit 15 and both destination flips stay set.
        assert_eq!(copy_tilemap_entry(0xFC2A, 0xFC77, 16, 0, 1), 0x0C2A);
    }

    #[test]
    fn modes_above_16_offset_the_whole_entry() {
        for mode in [17, 255] {
            assert_eq!(copy_tilemap_entry(0xFFFF, 0xA5A5, mode, 1, 0), 0x0000);
            assert_eq!(copy_tilemap_entry(0x0FFF, 0xA5A5, mode, 1, 0), 0x1000);
            assert_eq!(copy_tilemap_entry(0xE234, 0xA5A5, mode, 32, 3), 0x1254);
            assert_eq!(copy_tilemap_entry(0xFFFF, 0, mode, i16::MAX, 15), 0x6FFE);
        }
    }

    #[test]
    fn negative_tile_offsets_wrap_at_each_rule_width() {
        for (mode, minus_one, minimum) in [
            (0, 0x0FFF, 0x0000),
            (16, 0x03FF, 0x0000),
            (17, 0xFFFF, 0x8000),
            (255, 0xFFFF, 0x8000),
        ] {
            assert_eq!(
                copy_tilemap_entry(0, 0, mode, -1, 0),
                minus_one,
                "mode {mode}"
            );
            assert_eq!(
                copy_tilemap_entry(0, 0, mode, i16::MIN, 0),
                minimum,
                "mode {mode}"
            );
        }
    }

    #[test]
    fn only_mode_16_reads_the_old_destination() {
        for mode in 0..=u8::MAX {
            let results = [0x0400, 0x0800]
                .map(|destination| copy_tilemap_entry(0x0123, destination, mode, 0, 0));
            let expected = match mode {
                0..=15 => [u16::from(mode) * 0x1000 + 0x0123; 2],
                16 => [0x0523, 0x0923],
                _ => [0x0123; 2],
            };
            assert_eq!(results, expected, "mode {mode}");
        }
    }

    #[test]
    #[should_panic(expected = "palette offset 16 is above 15")]
    fn palette_offset_16_panics() {
        let _ = copy_tilemap_entry(0, 0, 0, 0, 16);
    }

    #[test]
    #[should_panic(expected = "palette offset 255 is above 15")]
    fn palette_offset_255_panics() {
        let _ = copy_tilemap_entry(0, 0, 17, 0, 255);
    }
}
