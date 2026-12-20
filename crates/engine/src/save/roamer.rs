//! The roaming Pokémon record: a fixed-layout codec for upstream's
//! `struct Roamer` (`pokeemerald/include/global.h:607-622`).
//!
//! The record is 0x1C bytes. Upstream keeps one such record in `SaveBlock1` at
//! offset `0x31DC` (`pokeemerald/include/global.h:1061-1065`), between the
//! external event flags and the Enigma berry. This codec is not yet wired into
//! the save block: [`SaveBlock1`](super::SaveBlock1) neither holds a [`Roamer`]
//! nor reads or writes those bytes through it, so this module only converts
//! one record to and from its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 4 | `ivs` (little-endian) |
//! | `0x04` | 4 | `personality` (little-endian) |
//! | `0x08` | 2 | `species` (little-endian) |
//! | `0x0A` | 2 | `hp` (little-endian) |
//! | `0x0C` | 1 | `level` |
//! | `0x0D` | 1 | `status` |
//! | `0x0E` | 1 | `cool` |
//! | `0x0F` | 1 | `beauty` |
//! | `0x10` | 1 | `cute` |
//! | `0x11` | 1 | `smart` |
//! | `0x12` | 1 | `tough` |
//! | `0x13` | 1 | `active` |
//! | `0x14` | 8 | `filler` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored. The `status` byte is kept as is, the
//! `active` byte is a plain `u8` (upstream writes 1 and 0 but a loaded save
//! may hold any value, which [`Roamer::is_active`] reads as "non-zero"), and
//! the filler is kept rather than zeroed. The values the game itself writes
//! are visible in its own use of the fields (`pokeemerald/src/roamer.c:64-68`,
//! `:84-104`, `:229-239`); this codec does not enforce them.

use super::block::SaveError;

const IVS_OFFSET: usize = 0x00;
const PERSONALITY_OFFSET: usize = 0x04;
const SPECIES_OFFSET: usize = 0x08;
const HP_OFFSET: usize = 0x0A;
const LEVEL_OFFSET: usize = 0x0C;
const STATUS_OFFSET: usize = 0x0D;
const COOL_OFFSET: usize = 0x0E;
const BEAUTY_OFFSET: usize = 0x0F;
const CUTE_OFFSET: usize = 0x10;
const SMART_OFFSET: usize = 0x11;
const TOUGH_OFFSET: usize = 0x12;
const ACTIVE_OFFSET: usize = 0x13;
const FILLER_OFFSET: usize = 0x14;

/// Length of [`Roamer::filler`].
const FILLER_LEN: usize = 8;

/// One roaming Pokémon record, every byte kept as stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Roamer {
    /// The packed individual-values word, kept whole at `0x00`.
    pub ivs: u32,
    /// The personality value at `0x04`, kept whole.
    pub personality: u32,
    /// The species index at `0x08`, whatever its value.
    pub species: u16,
    /// The hit points at `0x0A`; upstream sets the maximum at creation and the
    /// battle's remaining value afterwards.
    pub hp: u16,
    /// The level byte at `0x0C`.
    pub level: u8,
    /// The status byte at `0x0D`, stored as given with no masking.
    pub status: u8,
    /// The cool contest condition at `0x0E`.
    pub cool: u8,
    /// The beauty contest condition at `0x0F`.
    pub beauty: u8,
    /// The cute contest condition at `0x10`.
    pub cute: u8,
    /// The smart contest condition at `0x11`.
    pub smart: u8,
    /// The tough contest condition at `0x12`.
    pub tough: u8,
    /// The `bool8` at `0x13`, kept as the stored byte so a value other than 0
    /// or 1 survives a round trip.
    pub active: u8,
    /// The eight bytes at `0x14`-`0x1B`, kept as stored.
    pub filler: [u8; FILLER_LEN],
}

impl Roamer {
    /// Serialized length of the record.
    pub const LEN: usize = 0x1C;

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
        let word = |at: usize| {
            u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
        };
        let half = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        let mut filler = [0u8; FILLER_LEN];
        filler.copy_from_slice(&record[FILLER_OFFSET..]);
        Ok(Self {
            ivs: word(IVS_OFFSET),
            personality: word(PERSONALITY_OFFSET),
            species: half(SPECIES_OFFSET),
            hp: half(HP_OFFSET),
            level: record[LEVEL_OFFSET],
            status: record[STATUS_OFFSET],
            cool: record[COOL_OFFSET],
            beauty: record[BEAUTY_OFFSET],
            cute: record[CUTE_OFFSET],
            smart: record[SMART_OFFSET],
            tough: record[TOUGH_OFFSET],
            active: record[ACTIVE_OFFSET],
            filler,
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[IVS_OFFSET..][..4].copy_from_slice(&self.ivs.to_le_bytes());
        out[PERSONALITY_OFFSET..][..4].copy_from_slice(&self.personality.to_le_bytes());
        out[SPECIES_OFFSET..][..2].copy_from_slice(&self.species.to_le_bytes());
        out[HP_OFFSET..][..2].copy_from_slice(&self.hp.to_le_bytes());
        out[LEVEL_OFFSET] = self.level;
        out[STATUS_OFFSET] = self.status;
        out[COOL_OFFSET] = self.cool;
        out[BEAUTY_OFFSET] = self.beauty;
        out[CUTE_OFFSET] = self.cute;
        out[SMART_OFFSET] = self.smart;
        out[TOUGH_OFFSET] = self.tough;
        out[ACTIVE_OFFSET] = self.active;
        out[FILLER_OFFSET..].copy_from_slice(&self.filler);
        out
    }

    /// Whether `active` is non-zero, as C reads a `bool8`. The stored byte is
    /// never changed by this reading.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with a distinct value in every byte.
    fn fixture() -> [u8; Roamer::LEN] {
        [
            0x11, 0x22, 0x33, 0x44, // ivs
            0x55, 0x66, 0x77, 0x88, // personality
            0x99, 0xAA, // species
            0xBB, 0xCC, // hp
            0x28, // level
            0x07, // status
            0x01, 0x02, 0x03, 0x04, 0x05, // cool beauty cute smart tough
            0x7E, // active, non-canonical
            0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, // filler
        ]
    }

    #[test]
    fn the_record_is_28_bytes() {
        assert_eq!(Roamer::LEN, 0x1C);
        assert_eq!(Roamer::default().to_bytes().len(), 0x1C);
    }

    #[test]
    fn fields_decode_from_their_documented_offsets() {
        let roamer = Roamer::from_bytes(&fixture()).unwrap();
        assert_eq!(roamer.ivs, 0x4433_2211);
        assert_eq!(roamer.personality, 0x8877_6655);
        assert_eq!(roamer.species, 0xAA99);
        assert_eq!(roamer.hp, 0xCCBB);
        assert_eq!(roamer.level, 0x28);
        assert_eq!(roamer.status, 0x07);
        assert_eq!(
            [
                roamer.cool,
                roamer.beauty,
                roamer.cute,
                roamer.smart,
                roamer.tough
            ],
            [1, 2, 3, 4, 5]
        );
        assert_eq!(roamer.active, 0x7E);
        assert_eq!(
            roamer.filler,
            [0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7]
        );
    }

    #[test]
    fn a_fixture_round_trips_exactly() {
        let bytes = fixture();
        assert_eq!(Roamer::from_bytes(&bytes).unwrap().to_bytes(), bytes);
    }

    #[test]
    fn a_non_canonical_active_byte_and_filler_survive() {
        let roamer = Roamer::from_bytes(&fixture()).unwrap();
        assert!(roamer.is_active());
        let out = roamer.to_bytes();
        assert_eq!(out[0x13], 0x7E);
        assert_eq!(
            out[0x14..],
            [0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7]
        );
    }

    #[test]
    fn an_inactive_byte_reads_inactive() {
        let mut bytes = fixture();
        bytes[0x13] = 0;
        assert!(!Roamer::from_bytes(&bytes).unwrap().is_active());
    }

    #[test]
    fn a_status_byte_is_not_normalised() {
        let mut bytes = fixture();
        for status in [0x00, 0x08, 0x40, 0xFF] {
            bytes[0x0D] = status;
            let roamer = Roamer::from_bytes(&bytes).unwrap();
            assert_eq!(roamer.status, status);
            assert_eq!(roamer.to_bytes(), bytes);
        }
    }

    /// Changing one modelled field changes exactly its documented bytes.
    #[test]
    fn each_field_writes_only_its_own_bytes() {
        let base = Roamer::from_bytes(&fixture()).unwrap();
        let cases: [(&str, Roamer, std::ops::Range<usize>); 13] = [
            (
                "ivs",
                Roamer {
                    ivs: !base.ivs,
                    ..base
                },
                0x00..0x04,
            ),
            (
                "personality",
                Roamer {
                    personality: !base.personality,
                    ..base
                },
                0x04..0x08,
            ),
            (
                "species",
                Roamer {
                    species: !base.species,
                    ..base
                },
                0x08..0x0A,
            ),
            (
                "hp",
                Roamer {
                    hp: !base.hp,
                    ..base
                },
                0x0A..0x0C,
            ),
            (
                "level",
                Roamer {
                    level: !base.level,
                    ..base
                },
                0x0C..0x0D,
            ),
            (
                "status",
                Roamer {
                    status: !base.status,
                    ..base
                },
                0x0D..0x0E,
            ),
            (
                "cool",
                Roamer {
                    cool: !base.cool,
                    ..base
                },
                0x0E..0x0F,
            ),
            (
                "beauty",
                Roamer {
                    beauty: !base.beauty,
                    ..base
                },
                0x0F..0x10,
            ),
            (
                "cute",
                Roamer {
                    cute: !base.cute,
                    ..base
                },
                0x10..0x11,
            ),
            (
                "smart",
                Roamer {
                    smart: !base.smart,
                    ..base
                },
                0x11..0x12,
            ),
            (
                "tough",
                Roamer {
                    tough: !base.tough,
                    ..base
                },
                0x12..0x13,
            ),
            (
                "active",
                Roamer {
                    active: !base.active,
                    ..base
                },
                0x13..0x14,
            ),
            (
                "filler",
                Roamer {
                    filler: base.filler.map(|b| !b),
                    ..base
                },
                0x14..0x1C,
            ),
        ];
        let before = base.to_bytes();
        for (name, changed, range) in cases {
            let after = changed.to_bytes();
            for (at, (old, new)) in before.iter().zip(after.iter()).enumerate() {
                assert_eq!(
                    old != new,
                    range.contains(&at),
                    "{name}: byte {at:#04x} changed unexpectedly"
                );
            }
        }
    }

    #[test]
    fn a_shorter_input_is_refused() {
        let bytes = fixture();
        for len in [0, 1, 0x13, 0x1B] {
            assert_eq!(
                Roamer::from_bytes(&bytes[..len]),
                Err(SaveError::Truncated {
                    expected: 0x1C,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = fixture().to_vec();
        bytes.extend_from_slice(&[0xEE; 8]);
        assert_eq!(
            Roamer::from_bytes(&bytes).unwrap(),
            Roamer::from_bytes(&fixture()).unwrap()
        );
    }

    #[test]
    fn a_zeroed_record_decodes_to_the_default() {
        assert_eq!(Roamer::from_bytes(&[0; 0x1C]).unwrap(), Roamer::default());
    }
}
