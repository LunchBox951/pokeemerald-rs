//! The contest-winner record: a fixed-layout codec for upstream's
//! `struct ContestWinner` (`pokeemerald/include/global.h:752-762`).
//!
//! Upstream keeps `NUM_CONTEST_WINNERS` (13,
//! `pokeemerald/include/constants/global.h:62`) records in `SaveBlock1` from
//! offset `0x2E90` to `0x3030` (`pokeemerald/include/global.h:1058-1059`), a
//! stride of 0x20 bytes. The declared fields end one byte short of that, so the
//! record carries a trailing padding byte. This codec is not yet wired into the
//! save block: [`SaveBlock1`](super::SaveBlock1) neither holds a
//! [`ContestWinner`] nor reads or writes those bytes through it.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 4 | `personality` (little-endian) |
//! | `0x04` | 4 | `trainer_id` (little-endian) |
//! | `0x08` | 2 | `species` (little-endian) |
//! | `0x0A` | 1 | `contest_category` |
//! | `0x0B` | 11 | `mon_name` |
//! | `0x16` | 8 | `trainer_name` |
//! | `0x1E` | 1 | `contest_rank` |
//! | `0x1F` | 1 | `padding` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored: no value is validated, no name is decoded
//! or terminated, and no default is substituted.

use super::block::SaveError;

const PERSONALITY_OFFSET: usize = 0x00;
const TRAINER_ID_OFFSET: usize = 0x04;
const SPECIES_OFFSET: usize = 0x08;
const CONTEST_CATEGORY_OFFSET: usize = 0x0A;
const MON_NAME_OFFSET: usize = 0x0B;
const TRAINER_NAME_OFFSET: usize = 0x16;
const CONTEST_RANK_OFFSET: usize = 0x1E;
const PADDING_OFFSET: usize = 0x1F;

/// `POKEMON_NAME_LENGTH + 1` (`pokeemerald/include/constants/global.h:95`).
const MON_NAME_LEN: usize = 11;
/// `PLAYER_NAME_LENGTH + 1` (`pokeemerald/include/constants/global.h:97`).
const TRAINER_NAME_LEN: usize = 8;

/// One contest-winner record, every byte kept as stored. [`Default`] is the
/// all-zero record, not the winners upstream puts in a new game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContestWinner {
    /// The winning Pokémon's personality; any value decodes.
    pub personality: u32,
    /// The winning Pokémon's original trainer ID, which need not be the
    /// entering player's; any value decodes.
    pub trainer_id: u32,
    /// The winner's species. Upstream reads zero in a museum record as no
    /// painting (`pokeemerald/src/contest_util.c:2356-2359`); any value
    /// decodes.
    pub species: u16,
    /// A contest category in a Contest Hall record, but a painting caption ID,
    /// three per category, in a museum record
    /// (`pokeemerald/src/contest.c:5525-5575`); any value decodes.
    pub contest_category: u8,
    /// The winner's nickname as raw Gen 3 text; it may lack a terminator, and
    /// bytes after one are kept.
    pub mon_name: [u8; MON_NAME_LEN],
    /// The entering trainer's name as raw Gen 3 text; it may lack a
    /// terminator, and bytes after one are kept.
    pub trainer_name: [u8; TRAINER_NAME_LEN],
    /// Upstream stores a contest rank, 0 through 3, or 4 for a link contest
    /// (`pokeemerald/include/constants/contest.h:15-19`); any value decodes.
    pub contest_rank: u8,
    /// The byte upstream declares no field for; whole-record copies move it, so
    /// a save round-trips it.
    pub padding: u8,
}

impl ContestWinner {
    /// Serialized length of the record.
    pub const LEN: usize = 0x20;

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
        let mut mon_name = [0u8; MON_NAME_LEN];
        mon_name.copy_from_slice(&record[MON_NAME_OFFSET..][..MON_NAME_LEN]);
        let mut trainer_name = [0u8; TRAINER_NAME_LEN];
        trainer_name.copy_from_slice(&record[TRAINER_NAME_OFFSET..][..TRAINER_NAME_LEN]);
        Ok(Self {
            personality: word(PERSONALITY_OFFSET),
            trainer_id: word(TRAINER_ID_OFFSET),
            species: u16::from_le_bytes([record[SPECIES_OFFSET], record[SPECIES_OFFSET + 1]]),
            contest_category: record[CONTEST_CATEGORY_OFFSET],
            mon_name,
            trainer_name,
            contest_rank: record[CONTEST_RANK_OFFSET],
            padding: record[PADDING_OFFSET],
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[PERSONALITY_OFFSET..][..4].copy_from_slice(&self.personality.to_le_bytes());
        out[TRAINER_ID_OFFSET..][..4].copy_from_slice(&self.trainer_id.to_le_bytes());
        out[SPECIES_OFFSET..][..2].copy_from_slice(&self.species.to_le_bytes());
        out[CONTEST_CATEGORY_OFFSET] = self.contest_category;
        out[MON_NAME_OFFSET..][..MON_NAME_LEN].copy_from_slice(&self.mon_name);
        out[TRAINER_NAME_OFFSET..][..TRAINER_NAME_LEN].copy_from_slice(&self.trainer_name);
        out[CONTEST_RANK_OFFSET] = self.contest_rank;
        out[PADDING_OFFSET] = self.padding;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with unknown IDs, unterminated names and nonzero padding.
    fn fixture() -> [u8; 32] {
        [
            0x11, 0x22, 0x33, 0x44, // personality
            0x55, 0x66, 0x77, 0x88, // trainer_id
            0x99, 0xAA, // species
            0xE5, // contest_category
            0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, // mon_name
            0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, // trainer_name
            0xFE, // contest_rank
            0xA7, // padding
        ]
    }

    fn fixture_record() -> ContestWinner {
        ContestWinner {
            personality: 0x4433_2211,
            trainer_id: 0x8877_6655,
            species: 0xAA99,
            contest_category: 0xE5,
            mon_name: [
                0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A,
            ],
            trainer_name: [0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27],
            contest_rank: 0xFE,
            padding: 0xA7,
        }
    }

    #[test]
    fn fields_decode_from_their_documented_offsets() {
        assert_eq!(ContestWinner::LEN, 32);
        assert_eq!(ContestWinner::from_bytes(&fixture()), Ok(fixture_record()));
    }

    #[test]
    fn fields_encode_to_their_documented_offsets() {
        assert_eq!(fixture_record().to_bytes(), fixture());
    }

    #[test]
    fn unknown_values_and_name_tails_survive() {
        let mut bytes = fixture();
        bytes[0x08..0x0B].fill(0xFF);
        bytes[0x1E] = 0xFF;
        bytes[0x0D] = 0xFF;
        bytes[0x18] = 0xFF;
        let record = ContestWinner::from_bytes(&bytes).unwrap();
        assert_eq!(record.to_bytes(), bytes);
    }

    #[test]
    fn each_field_writes_only_its_own_bytes() {
        type Edit = fn(&mut ContestWinner);
        let cases: [(&str, Edit, std::ops::Range<usize>); 8] = [
            ("personality", |r| r.personality = !r.personality, 0..4),
            ("trainer_id", |r| r.trainer_id = !r.trainer_id, 4..8),
            ("species", |r| r.species = !r.species, 8..10),
            (
                "contest_category",
                |r| r.contest_category = !r.contest_category,
                10..11,
            ),
            ("mon_name", |r| r.mon_name = r.mon_name.map(|b| !b), 11..22),
            (
                "trainer_name",
                |r| r.trainer_name = r.trainer_name.map(|b| !b),
                22..30,
            ),
            ("contest_rank", |r| r.contest_rank = !r.contest_rank, 30..31),
            ("padding", |r| r.padding = !r.padding, 31..32),
        ];
        let base = ContestWinner::from_bytes(&fixture()).unwrap();
        let before = fixture();
        for (name, edit, range) in cases {
            let mut changed = base;
            edit(&mut changed);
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
    fn a_zeroed_record_is_not_given_names_or_defaults() {
        let record = ContestWinner::from_bytes(&[0; 32]).unwrap();
        assert_eq!(record.mon_name, [0; 11]);
        assert_eq!(record.trainer_name, [0; 8]);
        assert_eq!(record, ContestWinner::default());
        assert_eq!(record.to_bytes(), [0; 32]);
    }

    #[test]
    fn a_shorter_input_is_refused() {
        let bytes = fixture();
        for len in 0..32 {
            assert_eq!(
                ContestWinner::from_bytes(&bytes[..len]),
                Err(SaveError::Truncated {
                    expected: 32,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = fixture().to_vec();
        bytes.extend_from_slice(&[0xEE; 8]);
        assert_eq!(ContestWinner::from_bytes(&bytes), Ok(fixture_record()));
    }
}
