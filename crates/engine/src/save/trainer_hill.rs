//! The Trainer Hill challenge state: a fixed-layout codec for upstream's
//! `struct TrainerHillSave` (`pokeemerald/include/global.h:865-879`).
//!
//! `SaveBlock1` holds one of these records
//! (`pokeemerald/include/global.h:1076`). This codec is not yet wired into
//! [`SaveBlock1`](super::SaveBlock1), so it only converts the record to and
//! from its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 4 | `timer` (little-endian) |
//! | `0x04` | 4 | `best_time` (little-endian) |
//! | `0x08` | 1 | `unknown` |
//! | `0x09` | 1 | `unused` |
//! | `0x0A` | 2 | six flags (bits 0-5), `mode` (bits 6-7), `padding` (bits 8-15), little-endian |
//!
//! # Byte preservation
//!
//! Decoding keeps every bit. Encoding truncates the mode to two bits, so an
//! oversized value cannot spill into its neighbour.

use super::block::SaveError;

const TIMER_OFFSET: usize = 0x00;
const BEST_TIME_OFFSET: usize = 0x04;
const UNKNOWN_OFFSET: usize = 0x08;
const UNUSED_OFFSET: usize = 0x09;
const PACKED_OFFSET: usize = 0x0A;

const RECEIVED_PRIZE_BIT: u16 = 1 << 0;
const CHECKED_FINAL_TIME_BIT: u16 = 1 << 1;
const SPOKE_TO_OWNER_BIT: u16 = 1 << 2;
const HAS_LOST_BIT: u16 = 1 << 3;
const ECARD_SCAN_BIT: u16 = 1 << 4;
const UNNAMED_FLAG_BIT: u16 = 1 << 5;
const MODE_MASK: u16 = 0x03;
const MODE_SHIFT: u32 = 6;
const PADDING_SHIFT: u32 = 8;

/// The Trainer Hill challenge state.
///
/// [`Self::default`] is the all-zero record, not the state a new challenge
/// starts from.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag mirrors an independent bit of the stored flag word"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrainerHillSave {
    /// The challenge timer's raw stored word.
    pub timer: u32,
    /// The best time's raw stored word.
    pub best_time: u32,
    /// A byte whose purpose upstream does not name.
    pub unknown: u8,
    /// A byte upstream names as unused.
    pub unused: u8,
    /// Whether the challenge prize has been received.
    pub received_prize: bool,
    /// Whether the final time has been checked.
    pub checked_final_time: bool,
    /// Whether the player has spoken to the owner.
    pub spoke_to_owner: bool,
    /// Whether the player lost the last battle.
    pub has_lost: bool,
    /// Upstream's tentative reading: an e-card was scanned during the
    /// challenge.
    pub maybe_ecard_scan_during_challenge: bool,
    /// A flag upstream leaves unnamed. Its challenge start sets it when the
    /// challenge data fails validation and clears it otherwise.
    pub unnamed_flag: bool,
    /// The two-bit challenge mode: 0 Normal, 1 Variety, 2 Unique, 3 Expert.
    /// Higher bits are dropped on encode.
    pub mode: u8,
    /// The high byte of the flag word, which upstream leaves as padding, kept
    /// so a save round-trips.
    pub padding: u8,
}

impl TrainerHillSave {
    /// Serialized length of the record.
    pub const LEN: usize = 12;

    /// Decodes the record from the first [`Self::LEN`] bytes of `bytes`,
    /// keeping every bit as stored. Bytes past [`Self::LEN`] are ignored.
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
        let word = |at: usize| {
            u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
        };
        let packed = half(PACKED_OFFSET);
        Ok(Self {
            timer: word(TIMER_OFFSET),
            best_time: word(BEST_TIME_OFFSET),
            unknown: record[UNKNOWN_OFFSET],
            unused: record[UNUSED_OFFSET],
            received_prize: packed & RECEIVED_PRIZE_BIT != 0,
            checked_final_time: packed & CHECKED_FINAL_TIME_BIT != 0,
            spoke_to_owner: packed & SPOKE_TO_OWNER_BIT != 0,
            has_lost: packed & HAS_LOST_BIT != 0,
            maybe_ecard_scan_during_challenge: packed & ECARD_SCAN_BIT != 0,
            unnamed_flag: packed & UNNAMED_FLAG_BIT != 0,
            mode: ((packed >> MODE_SHIFT) & MODE_MASK) as u8,
            padding: (packed >> PADDING_SHIFT) as u8,
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let flag = |set: bool, bit: u16| if set { bit } else { 0 };
        let packed = flag(self.received_prize, RECEIVED_PRIZE_BIT)
            | flag(self.checked_final_time, CHECKED_FINAL_TIME_BIT)
            | flag(self.spoke_to_owner, SPOKE_TO_OWNER_BIT)
            | flag(self.has_lost, HAS_LOST_BIT)
            | flag(self.maybe_ecard_scan_during_challenge, ECARD_SCAN_BIT)
            | flag(self.unnamed_flag, UNNAMED_FLAG_BIT)
            | ((u16::from(self.mode) & MODE_MASK) << MODE_SHIFT)
            | (u16::from(self.padding) << PADDING_SHIFT);
        let mut out = [0u8; Self::LEN];
        out[TIMER_OFFSET..][..4].copy_from_slice(&self.timer.to_le_bytes());
        out[BEST_TIME_OFFSET..][..4].copy_from_slice(&self.best_time.to_le_bytes());
        out[UNKNOWN_OFFSET] = self.unknown;
        out[UNUSED_OFFSET] = self.unused;
        out[PACKED_OFFSET..][..2].copy_from_slice(&packed.to_le_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: [u8; TrainerHillSave::LEN] = [
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xB5, 0xC6,
    ];

    const FIXTURE_RECORD: TrainerHillSave = TrainerHillSave {
        timer: 0x4433_2211,
        best_time: 0x8877_6655,
        unknown: 0x99,
        unused: 0xAA,
        received_prize: true,
        checked_final_time: false,
        spoke_to_owner: true,
        has_lost: false,
        maybe_ecard_scan_during_challenge: true,
        unnamed_flag: true,
        mode: 2,
        padding: 0xC6,
    };

    type Edit = fn(&mut TrainerHillSave);

    fn decode(bytes: &[u8]) -> TrainerHillSave {
        TrainerHillSave::from_bytes(bytes).unwrap()
    }

    fn flags(record: &TrainerHillSave) -> [bool; 6] {
        [
            record.received_prize,
            record.checked_final_time,
            record.spoke_to_owner,
            record.has_lost,
            record.maybe_ecard_scan_during_challenge,
            record.unnamed_flag,
        ]
    }

    #[test]
    fn a_fixture_pins_every_field_offset_in_both_directions() {
        assert_eq!(decode(&FIXTURE), FIXTURE_RECORD);
        assert_eq!(FIXTURE_RECORD.to_bytes(), FIXTURE);
    }

    #[test]
    fn each_flag_alone_owns_one_bit() {
        let cases: [(u8, Edit); 6] = [
            (0x01, |r| r.received_prize = true),
            (0x02, |r| r.checked_final_time = true),
            (0x04, |r| r.spoke_to_owner = true),
            (0x08, |r| r.has_lost = true),
            (0x10, |r| r.maybe_ecard_scan_during_challenge = true),
            (0x20, |r| r.unnamed_flag = true),
        ];
        for (byte, set) in cases {
            let mut bytes = [0; TrainerHillSave::LEN];
            bytes[10] = byte;
            let mut record = TrainerHillSave::default();
            set(&mut record);
            assert_eq!(decode(&bytes), record, "{byte:#04x}");
            assert_eq!(record.to_bytes(), bytes, "{byte:#04x}");
        }
    }

    #[test]
    fn all_four_modes_decode_beside_set_flags_and_padding() {
        for (byte, mode) in [(0x35, 0), (0x75, 1), (0xB5, 2), (0xF5, 3)] {
            let mut bytes = FIXTURE;
            bytes[10] = byte;
            let record = TrainerHillSave {
                mode,
                ..FIXTURE_RECORD
            };
            assert_eq!(decode(&bytes), record, "mode {mode}");
            assert_eq!(record.to_bytes(), bytes, "mode {mode}");
        }
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..TrainerHillSave::LEN {
            let mut bytes = FIXTURE;
            for value in 0..=u8::MAX {
                bytes[at] = value;
                assert_eq!(decode(&bytes).to_bytes(), bytes, "byte {at} = {value:#04x}");
            }
        }
    }

    #[test]
    fn every_flag_word_decodes_and_round_trips() {
        let mut bytes = FIXTURE;
        for word in 0..=u16::MAX {
            bytes[10..].copy_from_slice(&word.to_le_bytes());
            let record = decode(&bytes);
            assert_eq!(
                flags(&record),
                [1, 2, 4, 8, 16, 32].map(|bit| word & bit != 0),
                "{word:#06x}"
            );
            assert_eq!(u16::from(record.mode), (word >> 6) & 3, "{word:#06x}");
            assert_eq!(u16::from(record.padding), word >> 8, "{word:#06x}");
            assert_eq!(record.to_bytes(), bytes, "{word:#06x}");
        }
    }

    #[test]
    fn the_all_zero_and_all_ones_records_round_trip() {
        let zero = [0; TrainerHillSave::LEN];
        assert_eq!(decode(&zero), TrainerHillSave::default());
        assert_eq!(TrainerHillSave::default().to_bytes(), zero);

        let ones = [0xFF; TrainerHillSave::LEN];
        let record = TrainerHillSave {
            timer: u32::MAX,
            best_time: u32::MAX,
            unknown: 0xFF,
            unused: 0xFF,
            received_prize: true,
            checked_final_time: true,
            spoke_to_owner: true,
            has_lost: true,
            maybe_ecard_scan_during_challenge: true,
            unnamed_flag: true,
            mode: 3,
            padding: 0xFF,
        };
        assert_eq!(decode(&ones), record);
        assert_eq!(record.to_bytes(), ones);
    }

    #[test]
    fn an_edit_changes_only_its_own_bits() {
        // Each case names the edit, the first byte it owns and the new bytes.
        let cases: [(&str, Edit, usize, &[u8]); 12] = [
            ("timer", |r| r.timer = 0x0102_0304, 0, &[4, 3, 2, 1]),
            (
                "best_time",
                |r| r.best_time = 0xA1B2_C3D4,
                4,
                &[0xD4, 0xC3, 0xB2, 0xA1],
            ),
            ("unknown", |r| r.unknown = 0x5A, 8, &[0x5A]),
            ("unused", |r| r.unused = 0xE7, 9, &[0xE7]),
            ("received_prize", |r| r.received_prize = false, 10, &[0xB4]),
            (
                "checked_final_time",
                |r| r.checked_final_time = true,
                10,
                &[0xB7],
            ),
            ("spoke_to_owner", |r| r.spoke_to_owner = false, 10, &[0xB1]),
            ("has_lost", |r| r.has_lost = true, 10, &[0xBD]),
            (
                "maybe_ecard_scan_during_challenge",
                |r| r.maybe_ecard_scan_during_challenge = false,
                10,
                &[0xA5],
            ),
            ("unnamed_flag", |r| r.unnamed_flag = false, 10, &[0x95]),
            ("mode", |r| r.mode = 1, 10, &[0x75]),
            ("padding", |r| r.padding = 0x5A, 11, &[0x5A]),
        ];
        for (name, edit, at, new) in cases {
            let mut record = decode(&FIXTURE);
            edit(&mut record);
            let mut expected = FIXTURE;
            expected[at..at + new.len()].copy_from_slice(new);
            assert_eq!(record.to_bytes(), expected, "{name}");
        }
    }

    #[test]
    fn an_oversized_mode_stays_inside_its_two_bits() {
        for mode in 0..=u8::MAX {
            for (flag_bits, padding) in [(0x00, 0x00), (0x3F, 0x00), (0x00, 0xFF), (0x3F, 0xFF)] {
                let mut bytes = [0; TrainerHillSave::LEN];
                bytes[10] = flag_bits;
                bytes[11] = padding;
                let mut record = decode(&bytes);
                record.mode = mode;
                bytes[10] |= (mode % 4) * 0x40;
                assert_eq!(record.to_bytes(), bytes, "mode {mode:#04x}");
            }
        }
    }

    #[test]
    fn a_shorter_input_is_refused() {
        for len in 0..TrainerHillSave::LEN {
            assert_eq!(
                TrainerHillSave::from_bytes(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 12,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(decode(&bytes), FIXTURE_RECORD);
        assert_eq!(decode(&bytes).to_bytes(), FIXTURE);
    }
}
