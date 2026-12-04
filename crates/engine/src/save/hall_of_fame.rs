//! `struct HallofFameMon` and `struct HallofFameTeam`
//! (`pokeemerald/src/hall_of_fame.c:41-53`).
//!
//! # Layout
//!
//! A record is twenty bytes, little-endian, with no header or transform
//! between the struct and the save buffer (`Task_Hof_InitTeamSaveData` and
//! `Task_HofPC_CopySaveData` move whole structs, `hall_of_fame.c:485-513,
//! 870-881`):
//!
//! | offset | size | field |
//! |-------:|-----:|-------|
//! | `0x00` | 4 | trainer id (`tid`) |
//! | `0x04` | 4 | `personality` |
//! | `0x08` | 2 | `species:9` in bits 0-8, `lvl:7` in bits 9-15 |
//! | `0x0A` | 10 | `nickname`, raw bytes, no terminator slot |
//!
//! A team is six records back to back (`PARTY_SIZE`,
//! `include/constants/global.h:33`), 120 bytes.
//!
//! The nickname is [`BOX_NICKNAME_LEN`] bytes, not the eleven-byte buffer
//! `Task_Hof_InitMonData` fills a temporary with (`:443-464`): the codec
//! appends and scans for no terminator, so `0xFF` bytes and whatever follows
//! them survive a round trip. The species field carries the species-or-Egg
//! value, so an Egg is `SPECIES_EGG` (412, `include/constants/species.h:418`).
//!
//! The layout is pinned from the source and a compiled host (`gcc`, x86-64)
//! probe of the two struct declarations. No agbcc or ARM cross compiler was
//! available to repeat the probe, and no real save was inspected.
//!
//! Not modelled: the fifty-team list, its insert and evict rule, and the
//! flash sectors that hold it.

use super::pokemon::BOX_NICKNAME_LEN;

/// `PARTY_SIZE` (`pokeemerald/include/constants/global.h:33`): records per team.
pub const HALL_OF_FAME_TEAM_SIZE: usize = 6;
/// Largest value the nine-bit `species` field holds.
pub const HALL_OF_FAME_MAX_SPECIES: u16 = 0x1FF;
/// Largest value the seven-bit `lvl` field holds.
pub const HALL_OF_FAME_MAX_LEVEL: u8 = 0x7F;

const TRAINER_ID_OFFSET: usize = 0x00;
const PERSONALITY_OFFSET: usize = 0x04;
const METADATA_OFFSET: usize = 0x08;
const NICKNAME_OFFSET: usize = 0x0A;
const SPECIES_BITS: u32 = 9;

/// A Hall of Fame codec error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HallOfFameError {
    /// The slice is shorter than the fixed record or team length.
    Truncated {
        /// Required byte length.
        expected: usize,
        /// Supplied byte length.
        got: usize,
    },
    /// The slice is longer than the fixed record or team length.
    TooLong {
        /// Required byte length.
        expected: usize,
        /// Supplied byte length.
        got: usize,
    },
    /// The species does not fit the nine-bit field.
    SpeciesOutOfRange(u16),
    /// The level does not fit the seven-bit field.
    LevelOutOfRange(u8),
}

impl std::fmt::Display for HallOfFameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated { expected, got } => {
                write!(f, "expected exactly {expected} bytes, got only {got}")
            }
            Self::TooLong { expected, got } => {
                write!(f, "expected exactly {expected} bytes, got {got}")
            }
            Self::SpeciesOutOfRange(species) => {
                write!(f, "species {species} does not fit nine bits")
            }
            Self::LevelOutOfRange(level) => write!(f, "level {level} does not fit seven bits"),
        }
    }
}

impl std::error::Error for HallOfFameError {}

/// Checks `bytes` is exactly `expected` long.
fn exact_len(bytes: &[u8], expected: usize) -> Result<(), HallOfFameError> {
    match bytes.len().cmp(&expected) {
        std::cmp::Ordering::Less => Err(HallOfFameError::Truncated {
            expected,
            got: bytes.len(),
        }),
        std::cmp::Ordering::Greater => Err(HallOfFameError::TooLong {
            expected,
            got: bytes.len(),
        }),
        std::cmp::Ordering::Equal => Ok(()),
    }
}

/// One `struct HallofFameMon`.
///
/// The fields are private so a value always fits the bit widths it encodes
/// to: build one with [`HallOfFameMon::new`], or decode it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HallOfFameMon {
    trainer_id: u32,
    personality: u32,
    species: u16,
    level: u8,
    nickname: [u8; BOX_NICKNAME_LEN],
}

impl HallOfFameMon {
    /// Serialized length of one record.
    pub const LEN: usize = 20;

    /// Builds a record, rejecting a species over nine bits or a level over
    /// seven rather than masking either.
    ///
    /// # Errors
    ///
    /// [`HallOfFameError::SpeciesOutOfRange`] above [`HALL_OF_FAME_MAX_SPECIES`],
    /// [`HallOfFameError::LevelOutOfRange`] above [`HALL_OF_FAME_MAX_LEVEL`].
    pub fn new(
        trainer_id: u32,
        personality: u32,
        species: u16,
        level: u8,
        nickname: [u8; BOX_NICKNAME_LEN],
    ) -> Result<Self, HallOfFameError> {
        if species > HALL_OF_FAME_MAX_SPECIES {
            return Err(HallOfFameError::SpeciesOutOfRange(species));
        }
        if level > HALL_OF_FAME_MAX_LEVEL {
            return Err(HallOfFameError::LevelOutOfRange(level));
        }
        Ok(Self {
            trainer_id,
            personality,
            species,
            level,
            nickname,
        })
    }

    /// The trainer id.
    #[must_use]
    pub fn trainer_id(&self) -> u32 {
        self.trainer_id
    }

    /// The personality value.
    #[must_use]
    pub fn personality(&self) -> u32 {
        self.personality
    }

    /// The species, or `SPECIES_EGG` (412) for an Egg.
    #[must_use]
    pub fn species(&self) -> u16 {
        self.species
    }

    /// The level.
    #[must_use]
    pub fn level(&self) -> u8 {
        self.level
    }

    /// The ten raw nickname bytes, Gen 3 encoded, with no terminator implied.
    #[must_use]
    pub fn nickname(&self) -> [u8; BOX_NICKNAME_LEN] {
        self.nickname
    }

    /// Decodes one record, keeping every representable value.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::LEN]) -> Self {
        let metadata = u16::from_le_bytes([bytes[METADATA_OFFSET], bytes[METADATA_OFFSET + 1]]);
        let mut nickname = [0u8; BOX_NICKNAME_LEN];
        nickname.copy_from_slice(&bytes[NICKNAME_OFFSET..][..BOX_NICKNAME_LEN]);
        Self {
            trainer_id: u32_at(bytes, TRAINER_ID_OFFSET),
            personality: u32_at(bytes, PERSONALITY_OFFSET),
            species: metadata & HALL_OF_FAME_MAX_SPECIES,
            // The shift leaves seven bits, so the narrowing is exact.
            level: (metadata >> SPECIES_BITS) as u8,
            nickname,
        }
    }

    /// Decodes one record from a slice that must be exactly [`Self::LEN`] long.
    ///
    /// # Errors
    ///
    /// [`HallOfFameError::Truncated`] or [`HallOfFameError::TooLong`].
    pub fn from_slice(bytes: &[u8]) -> Result<Self, HallOfFameError> {
        exact_len(bytes, Self::LEN)?;
        let mut record = [0u8; Self::LEN];
        record.copy_from_slice(bytes);
        Ok(Self::from_bytes(&record))
    }

    /// Encodes one record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[TRAINER_ID_OFFSET..][..4].copy_from_slice(&self.trainer_id.to_le_bytes());
        out[PERSONALITY_OFFSET..][..4].copy_from_slice(&self.personality.to_le_bytes());
        let metadata = self.species | (u16::from(self.level) << SPECIES_BITS);
        out[METADATA_OFFSET..][..2].copy_from_slice(&metadata.to_le_bytes());
        out[NICKNAME_OFFSET..][..BOX_NICKNAME_LEN].copy_from_slice(&self.nickname);
        out
    }
}

fn u32_at(bytes: &[u8; HallOfFameMon::LEN], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// One `struct HallofFameTeam`: six records in party order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HallOfFameTeam {
    /// The six slots. Upstream fills an unused slot with species, ids and
    /// level zero and an `EOS` (`0xFF`) first nickname byte, leaving the other
    /// nickname bytes as they were (`hall_of_fame.c:456-463`); [`Default`] is
    /// all zero instead, and the codec keeps whatever bytes are stored.
    pub mons: [HallOfFameMon; HALL_OF_FAME_TEAM_SIZE],
}

impl HallOfFameTeam {
    /// Serialized length of one team.
    pub const LEN: usize = HallOfFameMon::LEN * HALL_OF_FAME_TEAM_SIZE;

    /// Decodes one team.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::LEN]) -> Self {
        let mut mons = [HallOfFameMon::default(); HALL_OF_FAME_TEAM_SIZE];
        for (mon, chunk) in mons.iter_mut().zip(bytes.chunks_exact(HallOfFameMon::LEN)) {
            let mut record = [0u8; HallOfFameMon::LEN];
            record.copy_from_slice(chunk);
            *mon = HallOfFameMon::from_bytes(&record);
        }
        Self { mons }
    }

    /// Decodes one team from a slice that must be exactly [`Self::LEN`] long.
    ///
    /// # Errors
    ///
    /// [`HallOfFameError::Truncated`] or [`HallOfFameError::TooLong`].
    pub fn from_slice(bytes: &[u8]) -> Result<Self, HallOfFameError> {
        exact_len(bytes, Self::LEN)?;
        let mut team = [0u8; Self::LEN];
        team.copy_from_slice(bytes);
        Ok(Self::from_bytes(&team))
    }

    /// Encodes one team.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        for (chunk, mon) in out.chunks_exact_mut(HallOfFameMon::LEN).zip(&self.mons) {
            chunk.copy_from_slice(&mon.to_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NICKNAME_0_TO_9: [u8; BOX_NICKNAME_LEN] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    const SPECIES_EGG: u16 = 412;

    fn mon(species: u16, level: u8) -> HallOfFameMon {
        HallOfFameMon::new(0, 0, species, level, [0; BOX_NICKNAME_LEN]).unwrap()
    }

    #[test]
    fn lengths_are_pinned() {
        assert_eq!(HallOfFameMon::LEN, 20);
        assert_eq!(HallOfFameTeam::LEN, 120);
        assert_eq!(BOX_NICKNAME_LEN, 10);
    }

    #[test]
    fn record_encodes_and_decodes_the_pinned_vector() {
        let expected: [u8; 20] = [
            0x78, 0x56, 0x34, 0x12, 0xEF, 0xCD, 0xAB, 0x89, 0x15, 0xC9, 0x00, 0x01, 0x02, 0x03,
            0x04, 0x05, 0x06, 0x07, 0x08, 0x09,
        ];
        let record =
            HallOfFameMon::new(0x1234_5678, 0x89AB_CDEF, 277, 100, NICKNAME_0_TO_9).unwrap();
        assert_eq!(record.to_bytes(), expected);

        let decoded = HallOfFameMon::from_bytes(&expected);
        assert_eq!(decoded, record);
        assert_eq!(decoded.trainer_id(), 0x1234_5678);
        assert_eq!(decoded.personality(), 0x89AB_CDEF);
        assert_eq!(decoded.species(), 277);
        assert_eq!(decoded.level(), 100);
        assert_eq!(decoded.nickname(), NICKNAME_0_TO_9);
        assert_eq!(HallOfFameMon::from_slice(&expected), Ok(record));
    }

    #[test]
    fn egg_at_level_five_has_metadata_9c_0b() {
        let bytes = mon(SPECIES_EGG, 5).to_bytes();
        assert_eq!(&bytes[8..10], &[0x9C, 0x0B]);
        let decoded = HallOfFameMon::from_bytes(&bytes);
        assert_eq!((decoded.species(), decoded.level()), (SPECIES_EGG, 5));
    }

    #[test]
    fn maximum_species_and_level_fill_the_word() {
        let bytes = mon(511, 127).to_bytes();
        assert_eq!(&bytes[8..10], &[0xFF, 0xFF]);
        let decoded = HallOfFameMon::from_bytes(&bytes);
        assert_eq!((decoded.species(), decoded.level()), (511, 127));
    }

    #[test]
    fn single_bits_land_where_the_bitfield_puts_them() {
        assert_eq!(&mon(1, 0).to_bytes()[8..10], &[0x01, 0x00]);
        assert_eq!(&mon(0x100, 0).to_bytes()[8..10], &[0x00, 0x01]);
        assert_eq!(&mon(0, 1).to_bytes()[8..10], &[0x00, 0x02]);
        assert_eq!(&mon(0, 64).to_bytes()[8..10], &[0x00, 0x80]);
    }

    #[test]
    fn checked_constructor_rejects_instead_of_masking() {
        let nickname = [0; BOX_NICKNAME_LEN];
        assert_eq!(
            HallOfFameMon::new(0, 0, 512, 5, nickname),
            Err(HallOfFameError::SpeciesOutOfRange(512))
        );
        assert_eq!(
            HallOfFameMon::new(0, 0, u16::MAX, 5, nickname),
            Err(HallOfFameError::SpeciesOutOfRange(u16::MAX))
        );
        assert_eq!(
            HallOfFameMon::new(0, 0, 5, 128, nickname),
            Err(HallOfFameError::LevelOutOfRange(128))
        );
        assert_eq!(
            HallOfFameMon::new(0, 0, 5, u8::MAX, nickname),
            Err(HallOfFameError::LevelOutOfRange(u8::MAX))
        );
        assert!(HallOfFameMon::new(0, 0, 511, 127, nickname).is_ok());
    }

    #[test]
    fn decode_keeps_every_metadata_word() {
        for word in 0..=u16::MAX {
            let mut bytes = [0u8; HallOfFameMon::LEN];
            bytes[8..10].copy_from_slice(&word.to_le_bytes());
            let record = HallOfFameMon::from_bytes(&bytes);
            assert_eq!(record.species(), word & 0x1FF, "word {word:#06X}");
            assert_eq!(u16::from(record.level()), word >> 9, "word {word:#06X}");
            assert_eq!(record.to_bytes(), bytes, "word {word:#06X}");
        }
    }

    #[test]
    fn nickname_terminator_and_trailing_bytes_round_trip() {
        let nickname = [0x01, 0xFF, 0x02, 0xFF, 0xFF, 0x00, 0xAA, 0xFF, 0x55, 0xFF];
        let record = HallOfFameMon::new(1, 2, 3, 4, nickname).unwrap();
        let bytes = record.to_bytes();
        assert_eq!(&bytes[10..], &nickname);
        let decoded = HallOfFameMon::from_bytes(&bytes);
        assert_eq!(decoded.nickname(), nickname);
        assert_eq!(decoded.to_bytes(), bytes);

        let all_ff = HallOfFameMon::new(0, 0, 0, 0, [0xFF; BOX_NICKNAME_LEN]).unwrap();
        assert_eq!(&all_ff.to_bytes()[10..], &[0xFF; BOX_NICKNAME_LEN]);
    }

    #[test]
    fn arbitrary_bytes_round_trip() {
        let mut bytes = [0u8; HallOfFameMon::LEN];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(37).wrapping_add(11);
        }
        assert_eq!(HallOfFameMon::from_bytes(&bytes).to_bytes(), bytes);
    }

    fn team() -> HallOfFameTeam {
        let mut team = HallOfFameTeam::default();
        for (slot, entry) in team.mons.iter_mut().enumerate() {
            let tag = slot as u8 + 1;
            *entry = HallOfFameMon::new(
                0x1111_1111 * u32::from(tag),
                0x0101_0101 * u32::from(tag),
                100 + u16::from(tag),
                10 * tag,
                [tag; BOX_NICKNAME_LEN],
            )
            .unwrap();
        }
        team
    }

    #[test]
    fn team_is_six_records_in_order() {
        let team = team();
        let bytes = team.to_bytes();
        assert_eq!(bytes.len(), 120);
        for (slot, chunk) in bytes.chunks_exact(20).enumerate() {
            assert_eq!(chunk, team.mons[slot].to_bytes(), "slot {slot}");
            let tag = slot as u8 + 1;
            assert_eq!(chunk[0], 0x11u8.wrapping_mul(tag), "slot {slot} tid");
            assert_eq!(chunk[10], tag, "slot {slot} nickname");
        }
        for first in 0..6 {
            for second in first + 1..6 {
                assert_ne!(team.mons[first], team.mons[second]);
            }
        }
        let decoded = HallOfFameTeam::from_bytes(&bytes);
        assert_eq!(decoded, team);
        for slot in 0..6 {
            assert_eq!(decoded.mons[slot].species(), 101 + slot as u16);
            assert_eq!(decoded.mons[slot].level(), 10 * (slot as u8 + 1));
        }
        assert_eq!(HallOfFameTeam::from_slice(&bytes), Ok(team));
    }

    #[test]
    fn short_and_long_slices_are_rejected() {
        let record = [0u8; HallOfFameMon::LEN];
        assert_eq!(
            HallOfFameMon::from_slice(&record[..19]),
            Err(HallOfFameError::Truncated {
                expected: 20,
                got: 19
            })
        );
        assert_eq!(
            HallOfFameMon::from_slice(&[]),
            Err(HallOfFameError::Truncated {
                expected: 20,
                got: 0
            })
        );
        let long_record = [0u8; HallOfFameMon::LEN + 1];
        assert_eq!(
            HallOfFameMon::from_slice(&long_record),
            Err(HallOfFameError::TooLong {
                expected: 20,
                got: 21
            })
        );

        let bytes = team().to_bytes();
        assert_eq!(
            HallOfFameTeam::from_slice(&bytes[..119]),
            Err(HallOfFameError::Truncated {
                expected: 120,
                got: 119
            })
        );
        assert_eq!(
            HallOfFameTeam::from_slice(&bytes[..20]),
            Err(HallOfFameError::Truncated {
                expected: 120,
                got: 20
            })
        );
        let mut long_team = bytes.to_vec();
        long_team.push(0);
        assert_eq!(
            HallOfFameTeam::from_slice(&long_team),
            Err(HallOfFameError::TooLong {
                expected: 120,
                got: 121
            })
        );
        assert!(HallOfFameTeam::from_slice(&bytes).is_ok());
    }
}
