//! The Lilycove Contest Lady record: a fixed-layout codec for upstream's
//! `struct LilycoveLadyContest` (`pokeemerald/include/global.h:828-838`).
//!
//! The record is 0x10 bytes although its fields end at 0x0F: the agbcc/APCS
//! ABI upstream builds with rounds a struct up to a multiple of four, byte-only
//! ones included, as it does for `struct Pokeblock`, whose 40 entries of seven
//! fields span `0x848..0x988` of `SaveBlock1`
//! (`pokeemerald/include/global.h:596-605`, `:1011-1012`). Upstream keeps the
//! record in the union it shares with the other two Lilycove Lady variants.
//! This codec is not yet wired into the save block:
//! [`SaveBlock1`](super::SaveBlock1) neither holds a [`LilycoveLadyContest`]
//! nor reads or writes those bytes through it.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 1 | `id` |
//! | `0x01` | 1 | `given_pokeblock` |
//! | `0x02` | 1 | `num_good_pokeblocks_given` |
//! | `0x03` | 1 | `num_other_pokeblocks_given` |
//! | `0x04` | 8 | `player_name` |
//! | `0x0C` | 1 | `max_sheen` |
//! | `0x0D` | 1 | `category` |
//! | `0x0E` | 1 | `language` |
//! | `0x0F` | 1 | `padding` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored: no value is validated or clamped, no name
//! is decoded or terminated, and no default is substituted. In particular
//! `given_pokeblock` is a plain `u8`, because upstream counts only the value 1
//! as given (`pokeemerald/src/lilycove_lady.c:739-744`), not any non-zero byte.

use super::block::{SaveError, PLAYER_NAME_BUF_LEN};

const ID_OFFSET: usize = 0x00;
const GIVEN_POKEBLOCK_OFFSET: usize = 0x01;
const NUM_GOOD_POKEBLOCKS_GIVEN_OFFSET: usize = 0x02;
const NUM_OTHER_POKEBLOCKS_GIVEN_OFFSET: usize = 0x03;
const PLAYER_NAME_OFFSET: usize = 0x04;
const MAX_SHEEN_OFFSET: usize = 0x0C;
const CATEGORY_OFFSET: usize = 0x0D;
const LANGUAGE_OFFSET: usize = 0x0E;
const PADDING_OFFSET: usize = 0x0F;

/// One Contest Lady record, every byte kept as stored. [`Default`] is the
/// all-zero record, not the record upstream puts in a new game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LilycoveLadyContest {
    /// Which Lilycove Lady variant the record holds; any value decodes.
    pub id: u8,
    /// Upstream's `bool8`: whether the player has given a Pokeblock.
    pub given_pokeblock: u8,
    /// Pokeblocks given that had the flavor of the lady's category.
    pub num_good_pokeblocks_given: u8,
    /// Pokeblocks given that lacked that flavor.
    pub num_other_pokeblocks_given: u8,
    /// The name of the player who set [`Self::max_sheen`], as raw Gen 3 text;
    /// it may lack a terminator, and bytes after one are kept.
    pub player_name: [u8; PLAYER_NAME_BUF_LEN],
    /// The highest strength of the category's flavor among the Pokeblocks
    /// given, which upstream calls sheen.
    pub max_sheen: u8,
    /// The contest category the lady favors; any value decodes.
    pub category: u8,
    /// The language of `player_name`'s game; any value decodes.
    pub language: u8,
    /// The byte upstream declares no field for, kept so a save round-trips.
    pub padding: u8,
}

impl LilycoveLadyContest {
    /// Serialized length of the record.
    pub const LEN: usize = 0x10;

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
        let mut player_name = [0u8; PLAYER_NAME_BUF_LEN];
        player_name.copy_from_slice(&record[PLAYER_NAME_OFFSET..][..PLAYER_NAME_BUF_LEN]);
        Ok(Self {
            id: record[ID_OFFSET],
            given_pokeblock: record[GIVEN_POKEBLOCK_OFFSET],
            num_good_pokeblocks_given: record[NUM_GOOD_POKEBLOCKS_GIVEN_OFFSET],
            num_other_pokeblocks_given: record[NUM_OTHER_POKEBLOCKS_GIVEN_OFFSET],
            player_name,
            max_sheen: record[MAX_SHEEN_OFFSET],
            category: record[CATEGORY_OFFSET],
            language: record[LANGUAGE_OFFSET],
            padding: record[PADDING_OFFSET],
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[ID_OFFSET] = self.id;
        out[GIVEN_POKEBLOCK_OFFSET] = self.given_pokeblock;
        out[NUM_GOOD_POKEBLOCKS_GIVEN_OFFSET] = self.num_good_pokeblocks_given;
        out[NUM_OTHER_POKEBLOCKS_GIVEN_OFFSET] = self.num_other_pokeblocks_given;
        out[PLAYER_NAME_OFFSET..][..PLAYER_NAME_BUF_LEN].copy_from_slice(&self.player_name);
        out[MAX_SHEEN_OFFSET] = self.max_sheen;
        out[CATEGORY_OFFSET] = self.category;
        out[LANGUAGE_OFFSET] = self.language;
        out[PADDING_OFFSET] = self.padding;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with a distinct value in every byte: an unknown ID, a
    /// non-canonical flag, a name tail after its terminator and nonzero padding.
    const FIXTURE: [u8; 16] = [
        0xF0, // id
        0x7E, // given_pokeblock
        0xFE, // num_good_pokeblocks_given
        0xFD, // num_other_pokeblocks_given
        0x10, 0xFF, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, // player_name
        0xFC, // max_sheen
        0xFB, // category
        0xFA, // language
        0xA5, // padding
    ];

    const FIXTURE_RECORD: LilycoveLadyContest = LilycoveLadyContest {
        id: 0xF0,
        given_pokeblock: 0x7E,
        num_good_pokeblocks_given: 0xFE,
        num_other_pokeblocks_given: 0xFD,
        player_name: [0x10, 0xFF, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17],
        max_sheen: 0xFC,
        category: 0xFB,
        language: 0xFA,
        padding: 0xA5,
    };

    #[test]
    fn every_field_decodes_from_its_documented_offset() {
        assert_eq!(
            LilycoveLadyContest::from_bytes(&FIXTURE),
            Ok(FIXTURE_RECORD)
        );
    }

    #[test]
    fn every_field_encodes_to_its_documented_offset() {
        assert_eq!(FIXTURE_RECORD.to_bytes(), FIXTURE);
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..FIXTURE.len() {
            for value in 0..=u8::MAX {
                let mut bytes = FIXTURE;
                bytes[at] = value;
                let record = LilycoveLadyContest::from_bytes(&bytes).unwrap();
                assert_eq!(record.to_bytes(), bytes, "byte {at:#04x} = {value:#04x}");
            }
        }
    }

    /// Changing one field changes exactly its documented bytes.
    #[test]
    fn each_field_writes_only_its_own_bytes() {
        type Edit = fn(&mut LilycoveLadyContest);
        let cases: [(&str, Edit, std::ops::Range<usize>); 9] = [
            ("id", |r| r.id = !r.id, 0x00..0x01),
            (
                "given_pokeblock",
                |r| r.given_pokeblock = !r.given_pokeblock,
                0x01..0x02,
            ),
            (
                "num_good_pokeblocks_given",
                |r| r.num_good_pokeblocks_given = !r.num_good_pokeblocks_given,
                0x02..0x03,
            ),
            (
                "num_other_pokeblocks_given",
                |r| r.num_other_pokeblocks_given = !r.num_other_pokeblocks_given,
                0x03..0x04,
            ),
            (
                "player_name",
                |r| r.player_name = r.player_name.map(|b| !b),
                0x04..0x0C,
            ),
            ("max_sheen", |r| r.max_sheen = !r.max_sheen, 0x0C..0x0D),
            ("category", |r| r.category = !r.category, 0x0D..0x0E),
            ("language", |r| r.language = !r.language, 0x0E..0x0F),
            ("padding", |r| r.padding = !r.padding, 0x0F..0x10),
        ];
        for (name, edit, range) in cases {
            let mut changed = FIXTURE_RECORD;
            edit(&mut changed);
            let mut expected = FIXTURE;
            for byte in &mut expected[range] {
                *byte = !*byte;
            }
            assert_eq!(changed.to_bytes(), expected, "{name}");
        }
    }

    #[test]
    fn a_shorter_input_is_refused() {
        for len in 0..16 {
            assert_eq!(
                LilycoveLadyContest::from_bytes(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 16,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xEE, 0xDD]);
        assert_eq!(LilycoveLadyContest::from_bytes(&bytes), Ok(FIXTURE_RECORD));
    }
}
