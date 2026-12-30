//! Bank-selective colour inversion of the faded palette buffer (S-2).
//!
//! Models `InvertPlttBuffer` (`pokeemerald/src/palette.c:492-507`). The buffer
//! is raw `u16` because a complement can set bit 15, which
//! [`Bgr555`](crate::palette::Bgr555) clears.

use crate::palette::Palette;

/// Entries in one palette buffer: the background palette, then the object
/// palette.
pub const PALETTE_BUFFER_LEN: usize = 2 * Palette::LEN;

/// Complement every entry of each bank that `selected_banks` selects, all 16
/// bits included.
///
/// Bit `n` selects the [`Palette::BANK_LEN`] entries of `faded` starting at
/// `n * Palette::BANK_LEN`. Other entries keep their values.
pub fn invert_palette_banks(faded: &mut [u16; PALETTE_BUFFER_LEN], selected_banks: u32) {
    for (bank, entries) in faded.chunks_exact_mut(Palette::BANK_LEN).enumerate() {
        if selected_banks & (1 << bank) != 0 {
            for entry in entries {
                *entry = !*entry;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::{invert_palette_banks, PALETTE_BUFFER_LEN};

    fn arbitrary_buffer() -> [u16; PALETTE_BUFFER_LEN] {
        let mut next = 0x1234_u16;
        std::array::from_fn(|_| {
            next = next.wrapping_mul(25_173).wrapping_add(13_849);
            next
        })
    }

    fn assert_inverts_only(selected_banks: u32, selected_entries: &[RangeInclusive<usize>]) {
        let original = arbitrary_buffer();
        let mut faded = original;

        invert_palette_banks(&mut faded, selected_banks);

        for (index, (&actual, &before)) in faded.iter().zip(&original).enumerate() {
            let selected = selected_entries.iter().any(|range| range.contains(&index));
            let expected = if selected { !before } else { before };
            assert_eq!(
                actual, expected,
                "mask {selected_banks:#010x}, entry {index}"
            );
        }
    }

    #[test]
    fn zero_mask_leaves_every_entry_alone() {
        assert_inverts_only(0, &[]);
    }

    #[test]
    fn all_ones_mask_complements_every_entry() {
        assert_inverts_only(u32::MAX, &[0..=511]);
    }

    #[test]
    fn a_single_bit_inverts_exactly_its_bank() {
        assert_inverts_only(1 << 0, &[0..=15]);
        assert_inverts_only(1 << 15, &[240..=255]);
        assert_inverts_only(1 << 16, &[256..=271]);
        assert_inverts_only(1 << 31, &[496..=511]);
    }

    #[test]
    fn a_sparse_mask_inverts_exactly_its_banks() {
        assert_inverts_only(0x4002_0042, &[16..=31, 96..=111, 272..=287, 480..=495]);
    }

    #[test]
    fn complement_includes_bit_15() {
        let mut faded = [0; PALETTE_BUFFER_LEN];
        faded[..4].copy_from_slice(&[0x0000, 0x7FFF, 0x8000, 0xFFFF]);

        invert_palette_banks(&mut faded, 1);

        assert_eq!(faded[..4], [0xFFFF, 0x8000, 0x7FFF, 0x0000]);
    }

    #[test]
    fn applying_a_mask_twice_restores_the_buffer() {
        let original = arbitrary_buffer();
        let mut faded = original;

        invert_palette_banks(&mut faded, 0x8001_8001);
        assert_ne!(faded, original);
        invert_palette_banks(&mut faded, 0x8001_8001);

        assert_eq!(faded, original);
    }
}
