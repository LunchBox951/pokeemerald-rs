//! The week count the Space Center's launch counter reads
//! (`GetWeekCount`, `src/field_specials.c:940-947`; called from
//! `data/maps/MossdeepCity_SpaceCenter_1F/scripts.inc:51,71`).

/// The cap upstream applies after the quotient is stored as a `u16`.
pub const MAX_WEEK_COUNT: u16 = 9999;

/// Converts the clock's signed day count (`gLocalTime.days`, an `s16`,
/// `include/global.h:200`) to a week count.
///
/// The quotient truncates toward zero and is stored as a `u16` before the
/// cap, so a negative quotient wraps to a large value and is capped at
/// [`MAX_WEEK_COUNT`]. Days -6 through 6 give 0.
#[must_use]
pub const fn week_count(days: i16) -> u16 {
    #[expect(
        clippy::cast_sign_loss,
        reason = "upstream stores the signed quotient in a u16, so a negative one wraps"
    )]
    let wrapped_weeks = (days / 7) as u16;
    match wrapped_weeks {
        0..=MAX_WEEK_COUNT => wrapped_weeks,
        _ => MAX_WEEK_COUNT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_weeks_count_from_zero() {
        assert_eq!(week_count(0), 0);
        assert_eq!(week_count(6), 0);
        assert_eq!(week_count(7), 1);
        assert_eq!(week_count(13), 1);
        assert_eq!(week_count(14), 2);
    }

    #[test]
    fn the_largest_day_count_stays_below_the_cap() {
        assert_eq!(week_count(32767), 4681);
    }

    #[test]
    fn a_negative_quotient_wraps_and_is_capped() {
        assert_eq!(week_count(-6), 0);
        assert_eq!(week_count(-7), 9999);
        assert_eq!(week_count(-13), 9999);
        assert_eq!(week_count(-32768), 9999);
    }

    #[test]
    fn every_day_count_matches_the_wrapping_quotient() {
        for days in i16::MIN..=i16::MAX {
            let wrapped = u16::from_ne_bytes((days / 7).to_ne_bytes());
            assert_eq!(week_count(days), wrapped.min(9999), "days {days}");
        }
    }
}
