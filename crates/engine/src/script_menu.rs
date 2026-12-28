//! Script-menu geometry: how many tiles wide a menu is and where its left
//! column goes (`ConvertPixelWidthToTileWidth` and
//! `ScriptMenu_AdjustLeftCoordFromWidth`, `src/script_menu.c:743-765`).
//!
//! Both take and return upstream's signed 32-bit `int` and narrow nothing;
//! a caller that stores a result in a byte narrows it there. Every `i32` is
//! supported: an addition that would overflow (undefined in C) saturates,
//! which gives the same result as exact arithmetic.

/// The widest menu, and the tile column no menu's right edge goes past
/// (`MAX_MULTICHOICE_WIDTH`, `include/constants/script_menu.h:6`).
const MAX_MENU_WIDTH: i32 = 28;

/// The tile width of a menu whose widest text is `pixel_width` pixels.
///
/// Adds nine pixels of padding, divides by eight toward zero, adds one tile
/// and caps the result at 28. There is no lower limit: 0 pixels gives 2
/// tiles, and a negative width can give 0 or fewer.
#[must_use]
pub const fn pixel_width_to_tile_width(pixel_width: i32) -> i32 {
    let tile_width = pixel_width.saturating_add(9) / 8 + 1;
    if tile_width > MAX_MENU_WIDTH {
        MAX_MENU_WIDTH
    } else {
        tile_width
    }
}

/// The left tile column of a menu `width` tiles wide that asks for `left`.
///
/// `left` is kept while `left + width` is at most 28. Past that the menu
/// moves to `28 - width`, or to 0 if it is wider than 28.
#[must_use]
pub const fn adjust_left_coord_from_width(left: i32, width: i32) -> i32 {
    if left.saturating_add(width) <= MAX_MENU_WIDTH {
        left
    } else if width > MAX_MENU_WIDTH {
        0
    } else {
        MAX_MENU_WIDTH - width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_tile_widths(cases: &[(i32, i32)]) {
        for &(pixels, tiles) in cases {
            assert_eq!(pixel_width_to_tile_width(pixels), tiles, "{pixels} pixels");
        }
    }

    fn assert_left_coords(cases: &[(i32, i32, i32)]) {
        for &(left, width, adjusted) in cases {
            assert_eq!(
                adjust_left_coord_from_width(left, width),
                adjusted,
                "left {left}, width {width}"
            );
        }
    }

    #[test]
    fn tile_width_steps_every_eight_pixels_from_two_tiles() {
        assert_tile_widths(&[(0, 2), (6, 2), (7, 3), (14, 3), (15, 4)]);
    }

    #[test]
    fn tile_width_stops_at_28() {
        assert_tile_widths(&[
            (206, 27),
            (207, 28),
            (214, 28),
            (215, 28),
            (256, 28),
            (65_535, 28),
            (i32::MAX - 9, 28),
            (i32::MAX, 28),
        ]);
    }

    #[test]
    fn a_negative_pixel_width_divides_toward_zero_and_has_no_floor() {
        assert_tile_widths(&[
            (-1, 2),
            (-2, 1),
            (-16, 1),
            (-17, 0),
            (-24, 0),
            (-25, -1),
            (i32::MIN, -268_435_453),
        ]);
    }

    #[test]
    fn a_menu_reaching_exactly_tile_28_stays_and_one_past_it_moves_left() {
        assert_left_coords(&[(20, 8, 20), (21, 8, 20)]);
    }

    #[test]
    fn a_zero_width_menu_still_stops_at_the_right_edge() {
        assert_left_coords(&[(0, 0, 0), (28, 0, 28), (29, 0, 28)]);
    }

    #[test]
    fn a_full_or_oversized_menu_sits_at_zero() {
        assert_left_coords(&[(0, 28, 0), (1, 28, 0), (0, 29, 0), (10, 29, 0)]);
    }

    #[test]
    fn byte_sized_inputs_and_grid_widths_are_not_narrowed() {
        // The last two widths are a grid's column count times its column width.
        assert_left_coords(&[
            (255, 0, 28),
            (255, 1, 27),
            (1, 255, 0),
            (3, 280, 0),
            (255, 7_140, 0),
        ]);
    }

    #[test]
    fn a_fitting_right_edge_keeps_any_signed_left_coordinate() {
        assert_left_coords(&[
            (-5, 29, -5),
            (-1, 30, 0),
            (20, -3, 20),
            (i32::MIN, 0, i32::MIN),
            (i32::MIN, i32::MAX, i32::MIN),
        ]);
    }

    #[test]
    fn a_right_edge_beyond_i32_is_placed_as_the_exact_sum_would_be() {
        assert_left_coords(&[
            (i32::MAX, 0, 28),
            (i32::MAX, 1, 27),
            (i32::MAX, i32::MAX, 0),
            (i32::MIN, -1, i32::MIN),
            (i32::MIN, i32::MIN, i32::MIN),
        ]);
    }
}
