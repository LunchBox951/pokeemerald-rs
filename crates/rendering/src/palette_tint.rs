//! Wrapping colour deltas over mask-selected faded palette banks.

use crate::palette::Palette;

const CHANNEL_MASK: u16 = 0x1F;
const RED_SHIFT: u32 = 0;
const GREEN_SHIFT: u32 = 5;
const BLUE_SHIFT: u32 = 10;
const BIT_15: u16 = 0x8000;

/// Add one signed delta per channel to the selected banks of a faded palette
/// buffer (background banks, then sprite banks).
///
/// Bit `n` of `selected_palettes` selects entries `16n` to `16n + 15`, colour 0
/// included. Each 5-bit channel wraps on its own, and bit 15 of every entry is
/// preserved. Unselected entries are not written.
pub fn tint_pltt_buffer(
    faded: &mut [u16; 2 * Palette::LEN],
    selected_palettes: u32,
    red_delta: i8,
    green_delta: i8,
    blue_delta: i8,
) {
    let mut remaining = selected_palettes;
    for bank in faded.chunks_exact_mut(Palette::BANK_LEN) {
        if remaining == 0 {
            break;
        }
        if remaining & 1 != 0 {
            for entry in bank {
                let raw = *entry;
                *entry = (raw & BIT_15)
                    | tint_channel(raw, RED_SHIFT, red_delta)
                    | tint_channel(raw, GREEN_SHIFT, green_delta)
                    | tint_channel(raw, BLUE_SHIFT, blue_delta);
            }
        }
        remaining >>= 1;
    }
}

/// The channel of `raw` at `shift` plus `delta`, wrapped and back in place.
fn tint_channel(raw: u16, shift: u32, delta: i8) -> u16 {
    ((raw >> shift).wrapping_add_signed(i16::from(delta)) & CHANNEL_MASK) << shift
}

#[cfg(test)]
mod tests {
    use super::tint_pltt_buffer;
    use crate::palette::Palette;

    const ENTRIES: usize = 2 * Palette::LEN;

    /// A starting word, its deltas, and the word the tint leaves.
    type Case = (u16, [i8; 3], u16);

    fn tinted(raw: u16, [red, green, blue]: [i8; 3]) -> u16 {
        let mut faded = [0; ENTRIES];
        faded[0] = raw;
        tint_pltt_buffer(&mut faded, 1, red, green, blue);
        faded[0]
    }

    fn assert_cases(cases: &[Case]) {
        for &(raw, deltas, expected) in cases {
            assert_eq!(tinted(raw, deltas), expected, "{raw:#06X} by {deltas:?}");
        }
    }

    /// The channel values after `delta` single steps round the 32-value cycle.
    fn stepped_channels(delta: i8) -> [u16; 32] {
        let mut table: [u16; 32] = std::array::from_fn(|value| u16::try_from(value).unwrap());
        for _ in 0..delta.unsigned_abs() {
            if delta > 0 {
                table.rotate_left(1);
            } else {
                table.rotate_right(1);
            }
        }
        table
    }

    fn assert_every_value_and_delta(channel: usize, others: [u16; 3]) {
        for bit_15 in [0, 0x8000] {
            for delta in i8::MIN..=i8::MAX {
                let stepped = stepped_channels(delta);
                let word = |value: u16| {
                    let mut channels = others;
                    channels[channel] = value;
                    bit_15 | channels[0] | (channels[1] << 5) | (channels[2] << 10)
                };
                let mut faded = [word(0); ENTRIES];
                for (value, entry) in (0..32).zip(&mut faded) {
                    *entry = word(value);
                }
                let original = faded;
                let mut deltas = [0; 3];
                deltas[channel] = delta;

                tint_pltt_buffer(&mut faded, 0b11, deltas[0], deltas[1], deltas[2]);

                for (value, &expected) in stepped.iter().enumerate() {
                    assert_eq!(
                        faded[value],
                        word(expected),
                        "channel {channel} value {value} delta {delta} bit 15 {bit_15:#06X}"
                    );
                }
                assert_eq!(faded[32..], original[32..]);
            }
        }
    }

    #[test]
    fn every_red_value_wraps_under_every_delta() {
        assert_every_value_and_delta(0, [0, 9, 22]);
    }

    #[test]
    fn every_green_value_wraps_under_every_delta() {
        assert_every_value_and_delta(1, [3, 0, 26]);
    }

    #[test]
    fn every_blue_value_wraps_under_every_delta() {
        assert_every_value_and_delta(2, [21, 10, 0]);
    }

    #[test]
    fn thirty_one_plus_one_is_zero_without_carry() {
        assert_cases(&[
            (0xD93F, [1, 0, 0], 0xD920),
            (0x593F, [1, 0, 0], 0x5920),
            (0xEBE3, [0, 1, 0], 0xE803),
            (0x6BE3, [0, 1, 0], 0x6803),
            (0xFD55, [0, 0, 1], 0x8155),
            (0x7D55, [0, 0, 1], 0x0155),
        ]);
    }

    #[test]
    fn zero_minus_one_is_thirty_one_without_borrow() {
        assert_cases(&[
            (0xD920, [-1, 0, 0], 0xD93F),
            (0x5920, [-1, 0, 0], 0x593F),
            (0xE803, [0, -1, 0], 0xEBE3),
            (0x6803, [0, -1, 0], 0x6BE3),
            (0x8155, [0, 0, -1], 0xFD55),
            (0x0155, [0, 0, -1], 0x7D55),
        ]);
    }

    #[test]
    fn mixed_deltas_wrap_each_channel_separately() {
        assert_cases(&[(0xFC1F, [1, -1, 1], 0x83E0), (0x7C1F, [1, -1, 1], 0x03E0)]);
    }

    #[test]
    fn delta_minus_128_is_four_whole_cycles() {
        assert_cases(&[
            (0xD6B5, [-128, 0, 0], 0xD6B5),
            (0xD6B5, [0, -128, 0], 0xD6B5),
            (0xD6B5, [0, 0, -128], 0xD6B5),
            (0x56B5, [-128, -128, -128], 0x56B5),
        ]);
    }

    #[test]
    fn delta_127_is_one_short_of_four_cycles() {
        assert_cases(&[
            (0x8000, [127, 0, 0], 0x801F),
            (0x8000, [0, 127, 0], 0x83E0),
            (0x8000, [0, 0, 127], 0xFC00),
            (0x8000, [127, 127, 127], 0xFFFF),
            (0x0000, [127, 127, 127], 0x7FFF),
        ]);
    }

    #[test]
    fn repeated_tints_compound_on_the_buffer() {
        let mut faded = [0xD93F; ENTRIES];
        tint_pltt_buffer(&mut faded, 1, 1, 0, 0);
        assert_eq!(faded[0], 0xD920);
        tint_pltt_buffer(&mut faded, 1, 1, 0, 0);
        assert_eq!(faded[0], 0xD921);
    }

    fn assert_mask_selects(mask: u32, banks: &[usize]) {
        let mut faded: [u16; ENTRIES] =
            std::array::from_fn(|index| if index % 2 == 0 { 0xD93F } else { 0x593F });
        tint_pltt_buffer(&mut faded, mask, 1, 0, 0);
        for (index, &entry) in faded.iter().enumerate() {
            let selected = banks.contains(&(index / 16));
            let expected = match (selected, index % 2 == 0) {
                (true, true) => 0xD920,
                (true, false) => 0x5920,
                (false, true) => 0xD93F,
                (false, false) => 0x593F,
            };
            assert_eq!(entry, expected, "mask {mask:#010X} entry {index}");
        }
    }

    #[test]
    fn each_single_bank_mask_selects_only_its_bank() {
        for bank in 0..32 {
            assert_mask_selects(1 << bank, &[bank]);
        }
    }

    #[test]
    fn bank_15_is_entries_240_to_255() {
        assert_mask_selects(0x0000_8000, &[15]);
    }

    #[test]
    fn bank_16_is_entries_256_to_271() {
        assert_mask_selects(0x0001_0000, &[16]);
    }

    #[test]
    fn bank_31_is_entries_496_to_511() {
        assert_mask_selects(0x8000_0000, &[31]);
    }

    #[test]
    fn full_mask_selects_every_bank() {
        let banks: Vec<usize> = (0..32).collect();
        assert_mask_selects(u32::MAX, &banks);
    }

    #[test]
    fn sparse_mask_selects_only_its_banks() {
        assert_mask_selects(0x8001_8001, &[0, 15, 16, 31]);
    }

    fn distinct_words() -> [u16; ENTRIES] {
        std::array::from_fn(|index| u16::try_from(index).unwrap() * 0x007F)
    }

    #[test]
    fn zero_mask_leaves_the_buffer_unchanged() {
        let mut faded = distinct_words();
        tint_pltt_buffer(&mut faded, 0, -128, 127, 1);
        assert_eq!(faded, distinct_words());
    }

    #[test]
    fn zero_delta_leaves_every_entry_bit_identical() {
        for mask in [u32::MAX, 0x8001_8001] {
            let mut faded = distinct_words();
            tint_pltt_buffer(&mut faded, mask, 0, 0, 0);
            assert_eq!(faded, distinct_words(), "mask {mask:#010X}");
        }
    }
}
