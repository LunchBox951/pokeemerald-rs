//! How far the battle EXP bar moves for one change in experience.

const EXP_BAR_PIXELS: u8 = 64;

/// `GetScaledExpFraction` for the 64-pixel EXP bar (`src/battle_interface.c:2497`-`:2515`):
/// positive `received` lowers it; zero also when `max` is zero or `old` exceeds it.
#[must_use]
pub fn exp_bar_pixel_distance(old: u32, received: i32, max: u32) -> u8 {
    if max == 0 || old > max {
        return 0;
    }
    let (old, max) = (i64::from(old), i64::from(max));
    let new = (old - i64::from(received)).clamp(0, max);
    let pixels = |value: i64| value * i64::from(EXP_BAR_PIXELS) / max;
    u8::try_from(pixels(old).abs_diff(pixels(new))).unwrap_or(EXP_BAR_PIXELS)
}

#[cfg(test)]
mod tests {
    use super::exp_bar_pixel_distance;

    #[test]
    fn no_change_moves_no_pixels() {
        assert_eq!(exp_bar_pixel_distance(50, 0, 100), 0);
    }

    #[test]
    fn a_change_within_one_pixel_returns_zero_not_a_minimum_step() {
        assert_eq!(exp_bar_pixel_distance(50, -1, 1000), 0);
    }

    #[test]
    fn scales_each_end_before_subtracting() {
        assert_eq!(exp_bar_pixel_distance(10, -1, 100), 1);
    }

    #[test]
    fn a_negative_received_value_raises_the_bar_and_a_positive_one_lowers_it() {
        assert_eq!(exp_bar_pixel_distance(75, 35, 100), 23);
        assert_eq!(exp_bar_pixel_distance(0, -100, 100), 64);
    }

    #[test]
    fn clamps_the_new_value_at_zero() {
        assert_eq!(exp_bar_pixel_distance(10, 20, 100), 6);
    }

    #[test]
    fn clamps_the_new_value_at_the_maximum() {
        assert_eq!(exp_bar_pixel_distance(90, -20, 100), 7);
    }

    #[test]
    fn handles_experience_spans_wider_than_sixteen_bits() {
        assert_eq!(exp_bar_pixel_distance(75_000, 35_000, 100_000), 23);
    }

    #[test]
    fn inputs_outside_the_bar_return_zero() {
        assert_eq!(exp_bar_pixel_distance(0, -1, 0), 0);
        assert_eq!(exp_bar_pixel_distance(150, 100, 100), 0);
    }
}
