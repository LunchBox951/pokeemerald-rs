//! Packed rectangle copies into 32-entry-wide tilemap storage.

use crate::error::RenderError;

const DESTINATION_PITCH: usize = 32;

/// Copies the tightly packed `width` x `height` rectangle at the start of
/// `source` into `destination`, at column `left` of row `top`.
///
/// Source rows are `width` entries apart and destination rows 32. Entries copy
/// whole. Nothing clips or wraps: a row that passes column 31 runs on into the
/// next row's storage, and rows are written in order, so a later one wins where
/// two overlap. Zero `width` or `height` writes nothing and accepts any input.
///
/// The separate borrows rule out the overlapping source and destination that
/// upstream `SetTilemapRect` (`src/palette_util.c`) would accept.
///
/// # Errors
///
/// [`RenderError::TilemapCopyOutOfBounds`] when a nonempty rectangle needs
/// entries past either slice, leaving `destination` unchanged.
pub fn copy_tilemap_rect(
    destination: &mut [u16],
    source: &[u16],
    left: usize,
    top: usize,
    width: usize,
    height: usize,
) -> Result<(), RenderError> {
    if width == 0 || height == 0 {
        return Ok(());
    }
    let out_of_bounds = RenderError::TilemapCopyOutOfBounds {
        left,
        top,
        width,
        height,
        source_len: source.len(),
        destination_len: destination.len(),
    };
    let packed = width
        .checked_mul(height)
        .and_then(|len| source.get(..len))
        .ok_or(out_of_bounds)?;
    let destination_end = top
        .checked_add(height - 1)
        .and_then(|last_row| last_row.checked_mul(DESTINATION_PITCH))
        .and_then(|row_start| row_start.checked_add(left))
        .and_then(|start| start.checked_add(width));
    if destination_end.is_none_or(|end| end > destination.len()) {
        return Err(out_of_bounds);
    }

    for (row, entries) in packed.chunks_exact(width).enumerate() {
        let start = (top + row) * DESTINATION_PITCH + left;
        destination[start..start + width].copy_from_slice(entries);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::copy_tilemap_rect;
    use crate::error::RenderError;
    use crate::tilemap::ScreenEntry;

    /// A 3x2 rectangle whose entries differ in tile, flips and palette bank.
    const PACKED: [u16; 6] = [0xA401, 0x5802, 0xFC03, 0x1004, 0x2405, 0x3806];
    const UNTOUCHED: u16 = 0xD6A5;

    #[test]
    fn packed_source_rows_copy_into_32_entry_destination_rows() {
        let mut source = PACKED.to_vec();
        source.push(0xBEEF);
        let mut destination = [UNTOUCHED; 128];

        copy_tilemap_rect(&mut destination, &source, 5, 2, 3, 2).unwrap();

        assert_eq!(destination[69..72], [0xA401, 0x5802, 0xFC03]);
        assert_eq!(destination[101..104], [0x1004, 0x2405, 0x3806]);
        assert_eq!(
            ScreenEntry::from_raw(destination[69]),
            ScreenEntry::new(1, true, false, 10)
        );
        assert_eq!(
            ScreenEntry::from_raw(destination[70]),
            ScreenEntry::new(2, false, true, 5)
        );
        assert_eq!(
            ScreenEntry::from_raw(destination[71]),
            ScreenEntry::new(3, true, true, 15)
        );
    }

    #[test]
    fn copy_preserves_every_entry_outside_its_destination_spans() {
        let mut destination: Vec<u16> = (0x8000..0x8080).collect();
        let mut expected = destination.clone();
        for (index, entry) in [69, 70, 71, 101, 102, 103].into_iter().zip(PACKED) {
            expected[index] = entry;
        }

        copy_tilemap_rect(&mut destination, &PACKED, 5, 2, 3, 2).unwrap();

        assert_eq!(destination, expected);
    }

    #[test]
    fn copy_past_column_31_continues_through_linear_storage() {
        let mut destination = [UNTOUCHED; 128];
        let mut expected = [UNTOUCHED; 128];
        for (index, entry) in [63, 64, 65, 95, 96, 97].into_iter().zip(PACKED) {
            expected[index] = entry;
        }

        copy_tilemap_rect(&mut destination, &PACKED, 31, 1, 3, 2).unwrap();

        assert_eq!(destination, expected);
    }

    #[test]
    fn zero_width_or_height_writes_nothing() {
        let mut destination = [UNTOUCHED; 8];

        for (width, height) in [(0, usize::MAX), (usize::MAX, 0), (0, 0)] {
            for target in [&mut destination[..], &mut []] {
                let result = copy_tilemap_rect(target, &[], usize::MAX, usize::MAX, width, height);
                assert_eq!(result, Ok(()));
            }
        }
        assert_eq!(destination, [UNTOUCHED; 8]);

        // The smallest nonempty rectangle does write.
        copy_tilemap_rect(&mut destination, &PACKED, 0, 0, 1, 1).unwrap();
        assert_eq!(destination[0], PACKED[0]);
    }

    #[test]
    fn short_source_or_destination_errors_before_any_write() {
        // The second row ends at entry 104; the first row fits both cases.
        for (source_len, destination_len) in [(5, 128), (6, 103)] {
            let mut destination = vec![UNTOUCHED; destination_len];

            let result = copy_tilemap_rect(&mut destination, &PACKED[..source_len], 5, 2, 3, 2);

            assert_eq!(
                result,
                Err(RenderError::TilemapCopyOutOfBounds {
                    left: 5,
                    top: 2,
                    width: 3,
                    height: 2,
                    source_len,
                    destination_len,
                })
            );
            assert_eq!(destination, vec![UNTOUCHED; destination_len]);
        }

        let mut exact_fit = [UNTOUCHED; 104];
        copy_tilemap_rect(&mut exact_fit, &PACKED, 5, 2, 3, 2).unwrap();
        assert_eq!(exact_fit[101..], [0x1004, 0x2405, 0x3806]);
    }

    #[test]
    fn overflowing_ranges_error_without_writes() {
        // (left, top, width, height), one per step of the range arithmetic.
        let cases = [
            (0, 0, usize::MAX, 2),
            (0, usize::MAX, 1, 2),
            (0, usize::MAX / 32 + 1, 1, 1),
            (usize::MAX, 1, 1, 1),
            (usize::MAX, 0, 1, 1),
        ];

        for (left, top, width, height) in cases {
            let mut destination = [UNTOUCHED; 64];

            let result = copy_tilemap_rect(&mut destination, &PACKED, left, top, width, height);

            assert_eq!(
                result,
                Err(RenderError::TilemapCopyOutOfBounds {
                    left,
                    top,
                    width,
                    height,
                    source_len: 6,
                    destination_len: 64,
                })
            );
            assert_eq!(destination, [UNTOUCHED; 64]);
        }
    }

    #[test]
    fn rows_wider_than_the_pitch_are_written_in_order() {
        let source: Vec<u16> = (1..=68).collect();
        let mut destination = [UNTOUCHED; 66];

        copy_tilemap_rect(&mut destination, &source, 0, 0, 34, 2).unwrap();

        assert_eq!(destination[..32], source[..32]);
        assert_eq!(destination[32..], source[34..]);
    }
}
