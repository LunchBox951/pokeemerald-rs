//! One Dewford trend record: a fixed-layout codec for upstream's
//! `struct DewfordTrend` (`pokeemerald/include/global.h:641-649`).
//!
//! `SaveBlock1` holds five of these records
//! (`pokeemerald/include/global.h:1057`,
//! `pokeemerald/include/constants/global.h:65`). This codec is not yet wired
//! into [`SaveBlock1`](super::SaveBlock1), so it only converts one record to
//! and from its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 2 | `trendiness` (bits 0-6), `max_trendiness` (bits 7-13), `gaining_trendiness` (bit 14), `unused_bit` (bit 15), little-endian |
//! | `0x02` | 2 | `rand` (little-endian) |
//! | `0x04` | 4 | `words` (two little-endian halfwords) |
//!
//! # Byte preservation
//!
//! Decoding keeps every bit. Encoding truncates both scores to seven bits, so an
//! oversized value cannot spill into its neighbour.

use super::block::SaveError;

const PACKED_OFFSET: usize = 0x00;
const RAND_OFFSET: usize = 0x02;
const WORDS_OFFSET: usize = 0x04;

const SCORE_MASK: u16 = 0x7F;
const MAX_TRENDINESS_SHIFT: u32 = 7;
const GAINING_BIT: u16 = 1 << 14;
const UNUSED_BIT: u16 = 1 << 15;

/// One Dewford trend record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DewfordTrend {
    /// The phrase's current popularity. Upstream seeds it from 30 up to
    /// [`Self::max_trendiness`] and daily updates move it between zero and that
    /// maximum. Any seven-bit value decodes; higher bits are dropped on encode.
    pub trendiness: u8,
    /// The ceiling of [`Self::trendiness`]. Upstream seeds it from 30 to 127.
    /// Any seven-bit value decodes; higher bits are dropped on encode.
    pub max_trendiness: u8,
    /// Whether [`Self::trendiness`] is rising towards its maximum rather than
    /// falling towards zero. Upstream's daily update turns it round at either
    /// end.
    pub gaining_trendiness: bool,
    /// The bit for which upstream declares no member, kept so a save
    /// round-trips.
    pub unused_bit: bool,
    /// A random draw upstream stores when it seeds the record. Any value
    /// decodes.
    pub rand: u16,
    /// The phrase's two Easy Chat word IDs, in order, neither looked up nor
    /// validated.
    pub words: [u16; 2],
}

impl DewfordTrend {
    /// Serialized length of the record.
    pub const LEN: usize = 8;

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
        let packed = half(PACKED_OFFSET);
        Ok(Self {
            trendiness: (packed & SCORE_MASK) as u8,
            max_trendiness: ((packed >> MAX_TRENDINESS_SHIFT) & SCORE_MASK) as u8,
            gaining_trendiness: packed & GAINING_BIT != 0,
            unused_bit: packed & UNUSED_BIT != 0,
            rand: half(RAND_OFFSET),
            words: [half(WORDS_OFFSET), half(WORDS_OFFSET + 2)],
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let packed = (u16::from(self.trendiness) & SCORE_MASK)
            | ((u16::from(self.max_trendiness) & SCORE_MASK) << MAX_TRENDINESS_SHIFT)
            | if self.gaining_trendiness {
                GAINING_BIT
            } else {
                0
            }
            | if self.unused_bit { UNUSED_BIT } else { 0 };
        let mut out = [0u8; Self::LEN];
        out[PACKED_OFFSET..][..2].copy_from_slice(&packed.to_le_bytes());
        out[RAND_OFFSET..][..2].copy_from_slice(&self.rand.to_le_bytes());
        out[WORDS_OFFSET..][..2].copy_from_slice(&self.words[0].to_le_bytes());
        out[WORDS_OFFSET + 2..].copy_from_slice(&self.words[1].to_le_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: [u8; DewfordTrend::LEN] = [0xA5, 0xEA, 0x34, 0x12, 0xCD, 0xAB, 0x10, 0xFE];

    fn decode(bytes: &[u8]) -> DewfordTrend {
        DewfordTrend::from_bytes(bytes).unwrap()
    }

    #[test]
    fn a_fixture_decodes_every_field_and_round_trips() {
        let trend = decode(&FIXTURE);
        assert_eq!(
            trend,
            DewfordTrend {
                trendiness: 37,
                max_trendiness: 85,
                gaining_trendiness: true,
                unused_bit: true,
                rand: 0x1234,
                words: [0xABCD, 0xFE10],
            }
        );
        assert_eq!(trend.to_bytes(), FIXTURE);
    }

    #[test]
    fn every_packed_word_decodes_and_round_trips() {
        let mut bytes = FIXTURE;
        for packed in 0..=u16::MAX {
            bytes[..2].copy_from_slice(&packed.to_le_bytes());
            let trend = decode(&bytes);
            assert_eq!(
                u16::from(trend.trendiness),
                packed & 0x007F,
                "{packed:#06x}"
            );
            assert_eq!(
                u16::from(trend.max_trendiness),
                (packed & 0x3F80) >> 7,
                "{packed:#06x}"
            );
            assert_eq!(
                trend.gaining_trendiness,
                packed & 0x4000 != 0,
                "{packed:#06x}"
            );
            assert_eq!(trend.unused_bit, packed & 0x8000 != 0, "{packed:#06x}");
            assert_eq!(trend.to_bytes(), bytes, "{packed:#06x}");
        }
    }

    #[test]
    fn the_all_zero_and_all_ones_records_round_trip() {
        assert_eq!(decode(&[0; 8]), DewfordTrend::default());
        assert_eq!(DewfordTrend::default().to_bytes(), [0; 8]);

        let ones = decode(&[0xFF; 8]);
        assert_eq!(
            ones,
            DewfordTrend {
                trendiness: 127,
                max_trendiness: 127,
                gaining_trendiness: true,
                unused_bit: true,
                rand: 0xFFFF,
                words: [0xFFFF; 2],
            }
        );
        assert_eq!(ones.to_bytes(), [0xFF; 8]);
    }

    #[test]
    fn a_field_update_preserves_every_other_bit() {
        type Edit = fn(&mut DewfordTrend);
        let cases: [(&str, Edit, [u8; DewfordTrend::LEN]); 8] = [
            (
                "trendiness",
                |t| t.trendiness = 0x12,
                [0x92, 0xEA, 0x34, 0x12, 0xCD, 0xAB, 0x10, 0xFE],
            ),
            (
                "max_trendiness",
                |t| t.max_trendiness = 0x23,
                [0xA5, 0xD1, 0x34, 0x12, 0xCD, 0xAB, 0x10, 0xFE],
            ),
            (
                "gaining_trendiness",
                |t| t.gaining_trendiness = false,
                [0xA5, 0xAA, 0x34, 0x12, 0xCD, 0xAB, 0x10, 0xFE],
            ),
            (
                "unused_bit",
                |t| t.unused_bit = false,
                [0xA5, 0x6A, 0x34, 0x12, 0xCD, 0xAB, 0x10, 0xFE],
            ),
            (
                "rand",
                |t| t.rand = 0x5678,
                [0xA5, 0xEA, 0x78, 0x56, 0xCD, 0xAB, 0x10, 0xFE],
            ),
            (
                "first word",
                |t| t.words[0] = 0x0102,
                [0xA5, 0xEA, 0x34, 0x12, 0x02, 0x01, 0x10, 0xFE],
            ),
            (
                "second word",
                |t| t.words[1] = 0x0304,
                [0xA5, 0xEA, 0x34, 0x12, 0xCD, 0xAB, 0x04, 0x03],
            ),
            (
                "oversized scores",
                |t| {
                    t.trendiness = 0xC8;
                    t.max_trendiness = 0x80;
                },
                [0x48, 0xC0, 0x34, 0x12, 0xCD, 0xAB, 0x10, 0xFE],
            ),
        ];
        for (name, edit, expected) in cases {
            let mut trend = decode(&FIXTURE);
            edit(&mut trend);
            assert_eq!(trend.to_bytes(), expected, "{name}");
        }
    }

    #[test]
    fn a_score_update_leaves_a_clear_unused_bit_clear() {
        let mut trend = decode(&[0; 8]);
        trend.trendiness = 0xFF;
        trend.max_trendiness = 0xFF;
        trend.gaining_trendiness = true;
        assert_eq!(trend.to_bytes(), [0xFF, 0x7F, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_shorter_input_is_refused() {
        for len in 0..DewfordTrend::LEN {
            assert_eq!(
                DewfordTrend::from_bytes(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 8,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xEE; 8]);
        assert_eq!(decode(&bytes), decode(&FIXTURE));
    }
}
