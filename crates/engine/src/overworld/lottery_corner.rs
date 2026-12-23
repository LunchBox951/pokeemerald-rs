//! Lottery Corner number reset, reseed, storage, and digit matching
//! (`src/lottery_corner.c`).

use assets::items::ItemId;

use crate::event_data::{EventData, EventDataError};
use crate::rng::{iso_randomize2, RandomSource};

/// Variable holding the lottery prize waiting to be collected
/// (`VAR_POKELOT_PRIZE_ITEM`, `include/constants/vars.h:89`).
pub const VAR_POKELOT_PRIZE_ITEM: u16 = 0x4045;

/// Variable holding the low 16 bits of the lottery number (`VAR_POKELOT_RND1`,
/// `include/constants/vars.h:95`).
pub const VAR_POKELOT_RND1: u16 = 0x404B;
/// Variable holding the high 16 bits of the lottery number (`VAR_POKELOT_RND2`,
/// `include/constants/vars.h:96`).
pub const VAR_POKELOT_RND2: u16 = 0x404C;
/// Most decimal digits compared (the loop bound in `GetMatchingDigits`,
/// `src/lottery_corner.c:127`).
pub const MAX_MATCHING_DIGITS: u8 = 5;

/// Counts the equal decimal digits shared by `win_number` and `ot_id`, from the
/// units place upward, stopping at the first difference or after
/// [`MAX_MATCHING_DIGITS`] digits (`GetMatchingDigits`, `src/lottery_corner.c:122-143`).
///
/// A number shorter than five digits reads as zero in its missing places, so
/// those places match another number's zeros.
#[must_use]
pub fn matching_digits(win_number: u16, ot_id: u16) -> u8 {
    let mut win_rest = win_number;
    let mut id_rest = ot_id;
    let mut matched = 0;
    while matched < MAX_MATCHING_DIGITS && win_rest % 10 == id_rest % 10 {
        win_rest /= 10;
        id_rest /= 10;
        matched += 1;
    }
    matched
}

/// Stores `lottery_num` across [`VAR_POKELOT_RND1`] (low word) and
/// [`VAR_POKELOT_RND2`] (high word) (`SetLotteryNumber`, `src/lottery_corner.c:146-152`).
///
/// # Errors
///
/// Returns [`EventDataError::OutOfRange`] if a variable id is unsupported; the
/// two ids are fixed in range, so it cannot occur.
pub fn set_lottery_number(
    event_data: &mut EventData,
    lottery_num: u32,
) -> Result<(), EventDataError> {
    let [b0, b1, b2, b3] = lottery_num.to_le_bytes();
    event_data.var_set(VAR_POKELOT_RND1, u16::from_le_bytes([b0, b1]))?;
    event_data.var_set(VAR_POKELOT_RND2, u16::from_le_bytes([b2, b3]))
}

/// Stores a fresh number from two draws, the first as the low half, then
/// clears [`VAR_POKELOT_PRIZE_ITEM`] to no item (`ResetLotteryCorner`,
/// `src/lottery_corner.c:24-30`).
///
/// # Errors
///
/// Returns [`EventDataError::OutOfRange`] if a variable id is unsupported; the
/// ids are fixed in range, so it cannot occur.
pub fn reset_lottery_corner(
    event_data: &mut EventData,
    rng: &mut impl RandomSource,
) -> Result<(), EventDataError> {
    set_lottery_number(event_data, rng.next_u32())?;
    event_data.var_set(VAR_POKELOT_PRIZE_ITEM, ItemId::NONE.index())
}

/// Draws once, advances the widened draw through [`iso_randomize2`] `count`
/// times, and stores the result (`SetRandomLotteryNumber`,
/// `src/lottery_corner.c:32-40`). The prize variable is left as it is.
///
/// # Errors
///
/// Returns [`EventDataError::OutOfRange`] if a variable id is unsupported; the
/// ids are fixed in range, so it cannot occur.
pub fn set_random_lottery_number(
    event_data: &mut EventData,
    count: u16,
    rng: &mut impl RandomSource,
) -> Result<(), EventDataError> {
    let mut lottery_num = u32::from(rng.next_u16());
    for _ in 0..count {
        lottery_num = iso_randomize2(lottery_num);
    }
    set_lottery_number(event_data, lottery_num)
}

/// Joins [`VAR_POKELOT_RND2`] (high word) and [`VAR_POKELOT_RND1`] (low word)
/// into the stored lottery number (`GetLotteryNumber`, `src/lottery_corner.c:154-160`).
///
/// # Errors
///
/// Returns [`EventDataError::OutOfRange`] if a variable id is unsupported; the
/// two ids are fixed in range, so it cannot occur.
pub fn get_lottery_number(event_data: &EventData) -> Result<u32, EventDataError> {
    let low = event_data.var_get(VAR_POKELOT_RND1)?;
    let high = event_data.var_get(VAR_POKELOT_RND2)?;
    Ok(u32::from(high) << 16 | u32::from(low))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Replays fixed draws and fails on a draw past the end; `finish` fails on
    /// a draw never taken, so each test pins the exact draw count.
    struct Scripted {
        draws: Vec<u16>,
        taken: usize,
    }

    impl Scripted {
        fn new(draws: &[u16]) -> Self {
            Self {
                draws: draws.to_vec(),
                taken: 0,
            }
        }

        fn finish(&self) {
            assert_eq!(self.taken, self.draws.len(), "draws left unconsumed");
        }
    }

    impl RandomSource for Scripted {
        fn next_u16(&mut self) -> u16 {
            let draw = *self
                .draws
                .get(self.taken)
                .expect("the lottery drew more than the script allows");
            self.taken += 1;
            draw
        }
    }

    /// State with every variable a lottery transition may write already
    /// nonzero, beside unrelated neighbors and a flag.
    fn occupied_state() -> EventData {
        let mut data = EventData::new();
        set_lottery_number(&mut data, u32::MAX).unwrap();
        data.var_set(VAR_POKELOT_PRIZE_ITEM, 182).unwrap();
        for neighbor in [
            VAR_POKELOT_PRIZE_ITEM - 1,
            VAR_POKELOT_PRIZE_ITEM + 1,
            VAR_POKELOT_RND1 - 1,
            VAR_POKELOT_RND2 + 1,
        ] {
            data.var_set(neighbor, 0x1111).unwrap();
        }
        data.flag_set(0x88D).unwrap();
        data
    }

    /// Asserts that `after` is `before` with only `writes` applied.
    fn assert_only_writes(before: &EventData, after: &EventData, writes: &[(u16, u16)]) {
        let mut expected = before.clone();
        for &(id, value) in writes {
            expected.var_set(id, value).unwrap();
        }
        assert_eq!(after.vars_raw(), expected.vars_raw());
        assert_eq!(after.flag_bytes(), expected.flag_bytes());
    }

    #[test]
    fn reset_draws_low_then_high_and_clears_the_prize() {
        for (draws, low, high) in [
            ([0x1234, 0xABCD], 0x1234, 0xABCD),
            ([0, 0], 0, 0),
            ([0xFFFF, 0xFFFF], 0xFFFF, 0xFFFF),
        ] {
            let before = occupied_state();
            let mut data = before.clone();
            let mut rng = Scripted::new(&draws);

            reset_lottery_corner(&mut data, &mut rng).unwrap();

            rng.finish();
            assert_only_writes(
                &before,
                &data,
                &[
                    (VAR_POKELOT_RND1, low),
                    (VAR_POKELOT_RND2, high),
                    (VAR_POKELOT_PRIZE_ITEM, 0),
                ],
            );
        }
    }

    #[test]
    fn reseed_applies_the_alternate_transform_count_times_to_one_draw() {
        // Each expected pair is the draw advanced `count` times by
        // `x * 1_103_515_245 + 12_345` modulo 2^32, computed outside this crate.
        for (draw, count, low, high) in [
            (0x1234, 0, 0x1234, 0x0000),
            (0x1234, 1, 0xC85D, 0x4DCB),
            (0x1234, u16::MAX, 0x9107, 0xAF77),
            (0, 1, 0x3039, 0x0000),
        ] {
            let before = occupied_state();
            let mut data = before.clone();
            let mut rng = Scripted::new(&[draw]);

            set_random_lottery_number(&mut data, count, &mut rng).unwrap();

            rng.finish();
            assert_only_writes(
                &before,
                &data,
                &[(VAR_POKELOT_RND1, low), (VAR_POKELOT_RND2, high)],
            );
        }
    }

    #[test]
    fn no_match_when_units_digits_differ() {
        assert_eq!(matching_digits(12345, 12344), 0);
        assert_eq!(matching_digits(1, 2), 0);
    }

    #[test]
    fn one_digit_matches_when_only_the_units_digit_agrees() {
        assert_eq!(matching_digits(12345, 22225), 1);
        assert_eq!(matching_digits(40005, 12345), 1);
    }

    #[test]
    fn partial_run_stops_at_the_first_difference() {
        assert_eq!(matching_digits(12345, 19345), 3);
        assert_eq!(matching_digits(12345, 12945), 2);
        assert_eq!(matching_digits(12345, 62345), 4);
        // Equal digits beyond the first difference do not count.
        assert_eq!(matching_digits(12345, 12395), 1);
    }

    #[test]
    fn full_match_counts_five_digits() {
        assert_eq!(matching_digits(12345, 12345), 5);
        assert_eq!(matching_digits(65535, 65535), 5);
    }

    #[test]
    fn leading_zeroes_count_as_matching_digits() {
        assert_eq!(matching_digits(7, 7), 5);
        assert_eq!(matching_digits(0, 0), 5);
        assert_eq!(matching_digits(42, 42), 5);
        // A short number reads as zero-padded to five places.
        assert_eq!(matching_digits(45, 10045), 4);
        assert_eq!(matching_digits(45, 10145), 2);
        assert_eq!(matching_digits(345, 60345), 4);
        assert_eq!(matching_digits(65535, 5535), 4);
    }

    #[test]
    fn storing_writes_low_word_to_rnd1_and_high_word_to_rnd2() {
        let mut data = EventData::new();
        set_lottery_number(&mut data, 0x1234_5678).unwrap();
        assert_eq!(data.var_get(VAR_POKELOT_RND1), Ok(0x5678));
        assert_eq!(data.var_get(VAR_POKELOT_RND2), Ok(0x1234));
    }

    #[test]
    fn variable_ids_match_upstream() {
        assert_eq!(VAR_POKELOT_RND1, 0x404B);
        assert_eq!(VAR_POKELOT_RND2, 0x404C);
        assert_eq!(VAR_POKELOT_PRIZE_ITEM, 0x4045);
    }

    #[test]
    fn number_round_trips_for_zero_largest_and_unequal_words() {
        for number in [
            0,
            1,
            99_999,
            0xFFFF,
            0x1_0000,
            0x1234_5678,
            0xABCD_0001,
            u32::MAX,
        ] {
            let mut data = EventData::new();
            set_lottery_number(&mut data, number).unwrap();
            assert_eq!(get_lottery_number(&data), Ok(number));
        }
    }

    #[test]
    fn storing_overwrites_a_previous_number() {
        let mut data = EventData::new();
        set_lottery_number(&mut data, u32::MAX).unwrap();
        set_lottery_number(&mut data, 0).unwrap();
        assert_eq!(get_lottery_number(&data), Ok(0));
    }

    #[test]
    fn storing_leaves_other_variables_and_flags_unchanged() {
        let mut data = EventData::new();
        data.var_set(VAR_POKELOT_RND1 - 1, 0x1111).unwrap();
        data.var_set(VAR_POKELOT_RND2 + 1, 0x2222).unwrap();
        data.flag_set(0x88D).unwrap();
        let before = data.clone();

        set_lottery_number(&mut data, 0xDEAD_BEEF).unwrap();

        let changed: Vec<usize> = (0..data.vars_raw().len())
            .filter(|&i| data.vars_raw()[i] != before.vars_raw()[i])
            .collect();
        assert_eq!(
            changed,
            [
                usize::from(VAR_POKELOT_RND1 - crate::event_data::VARS_START),
                usize::from(VAR_POKELOT_RND2 - crate::event_data::VARS_START),
            ]
        );
        assert_eq!(data.flag_bytes(), before.flag_bytes());
        assert_eq!(data.var_get(VAR_POKELOT_RND1 - 1), Ok(0x1111));
        assert_eq!(data.var_get(VAR_POKELOT_RND2 + 1), Ok(0x2222));
    }

    #[test]
    fn number_survives_a_save_round_trip() {
        let mut data = EventData::new();
        set_lottery_number(&mut data, 0xCAFE_0042).unwrap();
        data.flag_set(0x88D).unwrap();

        let restored = EventData::from_saved_state(*data.flag_bytes(), *data.vars_raw());

        assert_eq!(get_lottery_number(&restored), Ok(0xCAFE_0042));
        assert_eq!(restored.flag_get(0x88D), Ok(true));
        assert_eq!(restored.vars_raw(), data.vars_raw());
    }
}
