//! The Walda wallpaper customization record: a fixed-layout codec for
//! upstream's `struct WaldaPhrase` (`pokeemerald/include/global.h:849-857`).
//!
//! `SaveBlock1` holds one such record
//! (`pokeemerald/include/global.h:1077`). This codec is not yet wired into
//! [`SaveBlock1`](super::SaveBlock1), so it only converts one record to and
//! from its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 4 | `colors` (two little-endian halfwords: background, foreground) |
//! | `0x04` | 16 | `text` |
//! | `0x14` | 1 | `icon_id` |
//! | `0x15` | 1 | `pattern_id` |
//! | `0x16` | 1 | `pattern_unlocked` |
//! | `0x17` | 1 | `padding` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored. No colour bit is masked, no ID or text byte
//! is validated, and the `pattern_unlocked` byte stays a plain `u8`. Upstream
//! declares no member for the last byte, which only aligns the record; it is
//! kept rather than zeroed.

use super::block::SaveError;

const COLORS_OFFSET: usize = 0x00;
const TEXT_OFFSET: usize = 0x04;
const ICON_ID_OFFSET: usize = 0x14;
const PATTERN_ID_OFFSET: usize = 0x15;
const PATTERN_UNLOCKED_OFFSET: usize = 0x16;
const PADDING_OFFSET: usize = 0x17;

/// Length of [`WaldaPhrase::text`].
const TEXT_LEN: usize = 16;

/// One Walda wallpaper customization record, every byte kept as stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WaldaPhrase {
    /// The wallpaper's background and foreground colours, in that order.
    pub colors: [u16; 2],
    /// The phrase's text bytes, not decoded, with or without a terminator.
    pub text: [u8; TEXT_LEN],
    /// The wallpaper's icon. Any value decodes.
    pub icon_id: u8,
    /// The wallpaper's pattern. Any value decodes.
    pub pattern_id: u8,
    /// Upstream's `bool8` saying whether the wallpaper is unlocked.
    pub pattern_unlocked: u8,
    /// The alignment byte, kept so a save round-trips.
    pub padding: u8,
}

impl WaldaPhrase {
    /// Serialized length of the record.
    pub const LEN: usize = 24;

    /// Decodes the record from the first [`Self::LEN`] bytes of `bytes`,
    /// keeping every byte as stored. Bytes past [`Self::LEN`] are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::Truncated`] when `bytes` is shorter than
    /// [`Self::LEN`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        let Some(record) = bytes.first_chunk::<{ Self::LEN }>() else {
            return Err(SaveError::Truncated {
                expected: Self::LEN,
                got: bytes.len(),
            });
        };
        let half = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        let mut text = [0u8; TEXT_LEN];
        text.copy_from_slice(&record[TEXT_OFFSET..][..TEXT_LEN]);
        Ok(Self {
            colors: [half(COLORS_OFFSET), half(COLORS_OFFSET + 2)],
            text,
            icon_id: record[ICON_ID_OFFSET],
            pattern_id: record[PATTERN_ID_OFFSET],
            pattern_unlocked: record[PATTERN_UNLOCKED_OFFSET],
            padding: record[PADDING_OFFSET],
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[COLORS_OFFSET..][..2].copy_from_slice(&self.colors[0].to_le_bytes());
        out[COLORS_OFFSET + 2..][..2].copy_from_slice(&self.colors[1].to_le_bytes());
        out[TEXT_OFFSET..][..TEXT_LEN].copy_from_slice(&self.text);
        out[ICON_ID_OFFSET] = self.icon_id;
        out[PATTERN_ID_OFFSET] = self.pattern_id;
        out[PATTERN_UNLOCKED_OFFSET] = self.pattern_unlocked;
        out[PADDING_OFFSET] = self.padding;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: [u8; WaldaPhrase::LEN] = [
        0x11, 0x92, 0x33, 0xB4, // colors
        0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, // text
        0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, // text
        0xE1, 0xE2, 0x7E, 0xA5, // icon_id, pattern_id, pattern_unlocked, padding
    ];

    const FIXTURE_RECORD: WaldaPhrase = WaldaPhrase {
        colors: [0x9211, 0xB433],
        text: [
            0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D,
            0x4E, 0x4F,
        ],
        icon_id: 0xE1,
        pattern_id: 0xE2,
        pattern_unlocked: 0x7E,
        padding: 0xA5,
    };

    fn decode(bytes: &[u8]) -> WaldaPhrase {
        WaldaPhrase::from_bytes(bytes).unwrap()
    }

    #[test]
    fn a_fixture_pins_every_field_offset_in_both_directions() {
        assert_eq!(decode(&FIXTURE), FIXTURE_RECORD);
        assert_eq!(FIXTURE_RECORD.to_bytes(), FIXTURE);
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..WaldaPhrase::LEN {
            for value in 0..=u8::MAX {
                let mut bytes = FIXTURE;
                bytes[at] = value;
                assert_eq!(decode(&bytes).to_bytes(), bytes, "byte {at} = {value:#04x}");
            }
        }
    }

    #[test]
    fn the_all_zero_record_round_trips() {
        assert_eq!(decode(&[0; 24]), WaldaPhrase::default());
        assert_eq!(WaldaPhrase::default().to_bytes(), [0; 24]);
    }

    #[test]
    fn a_23_byte_or_shorter_input_is_truncated() {
        for len in 0..=23 {
            assert_eq!(
                WaldaPhrase::from_bytes(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 24,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xEE; 8]);
        let record = decode(&bytes);
        assert_eq!(record, FIXTURE_RECORD);
        assert_eq!(record.to_bytes(), FIXTURE);
    }
}
