//! One saved wireless trainer-name record: a fixed-layout codec for upstream's
//! `struct TrainerNameRecord` (`pokeemerald/include/global.h:859-863`).
//!
//! The record is 12 bytes with no padding: a 32-bit ID, then a name buffer of
//! `PLAYER_NAME_LENGTH + 1` bytes
//! (`pokeemerald/include/constants/global.h:97`). `SaveBlock1` holds 20 records
//! from offset `0x3B98` up to `0x3C88` (`pokeemerald/include/global.h:1073-1074`),
//! 0xF0 bytes, which confirms 12 bytes each. This codec is not wired into
//! [`SaveBlock1`](super::SaveBlock1), so it only converts one record to and from
//! its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 4 | `trainer_id` (little-endian) |
//! | `0x04` | 8 | `trainer_name` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored. Upstream matches and saves a connected
//! player by the low 16 bits of the ID
//! (`pokeemerald/src/link_rfu_3.c:923`, `:934`, `:961`), but the stored member
//! is 32 bits wide, so all of them are kept. The name is kept as raw game-encoded
//! bytes, with or without a terminator.

use super::block::{SaveError, PLAYER_NAME_BUF_LEN};

const TRAINER_ID_OFFSET: usize = 0x00;
const TRAINER_NAME_OFFSET: usize = 0x04;

/// One saved wireless trainer-name record, every byte kept as stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrainerNameRecord {
    /// The stored ID word. Any value decodes.
    pub trainer_id: u32,
    /// The stored name buffer, neither decoded nor validated.
    pub trainer_name: [u8; PLAYER_NAME_BUF_LEN],
}

impl TrainerNameRecord {
    /// Serialized length of the record.
    pub const LEN: usize = 0x0C;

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
        let mut trainer_id = [0u8; 4];
        trainer_id.copy_from_slice(&record[TRAINER_ID_OFFSET..][..4]);
        let mut trainer_name = [0u8; PLAYER_NAME_BUF_LEN];
        trainer_name.copy_from_slice(&record[TRAINER_NAME_OFFSET..]);
        Ok(Self {
            trainer_id: u32::from_le_bytes(trainer_id),
            trainer_name,
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[TRAINER_ID_OFFSET..][..4].copy_from_slice(&self.trainer_id.to_le_bytes());
        out[TRAINER_NAME_OFFSET..].copy_from_slice(&self.trainer_name);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with a distinct value in every byte, non-zero upper ID bits
    /// and no name terminator.
    const FIXTURE: [u8; TrainerNameRecord::LEN] = [
        0x11, 0x22, 0x33, 0x44, // trainer_id
        0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, // trainer_name
    ];

    const FIXTURE_RECORD: TrainerNameRecord = TrainerNameRecord {
        trainer_id: 0x4433_2211,
        trainer_name: [0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8],
    };

    /// The offsets at which `edited` encodes differently from the fixture.
    fn changed_offsets(edited: TrainerNameRecord) -> Vec<usize> {
        let after = edited.to_bytes();
        (0..TrainerNameRecord::LEN)
            .filter(|&at| after[at] != FIXTURE[at])
            .collect()
    }

    #[test]
    fn the_fixture_decodes_to_its_id_and_name() {
        assert_eq!(TrainerNameRecord::from_bytes(&FIXTURE), Ok(FIXTURE_RECORD));
    }

    #[test]
    fn the_id_and_name_encode_to_the_fixture() {
        assert_eq!(FIXTURE_RECORD.to_bytes(), FIXTURE);
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..TrainerNameRecord::LEN {
            for value in 0..=u8::MAX {
                let mut bytes = FIXTURE;
                bytes[at] = value;
                let record = TrainerNameRecord::from_bytes(&bytes).unwrap();
                assert_eq!(record.to_bytes(), bytes, "byte {at:#04x} = {value:#04x}");
            }
        }
    }

    #[test]
    fn an_id_edit_changes_only_the_id_bytes() {
        let edited = TrainerNameRecord {
            trainer_id: !FIXTURE_RECORD.trainer_id,
            ..FIXTURE_RECORD
        };
        assert_eq!(changed_offsets(edited), [0, 1, 2, 3]);
    }

    #[test]
    fn a_name_byte_edit_changes_only_that_byte() {
        for index in 0..PLAYER_NAME_BUF_LEN {
            let mut edited = FIXTURE_RECORD;
            edited.trainer_name[index] = !edited.trainer_name[index];
            assert_eq!(changed_offsets(edited), [0x04 + index]);
        }
    }

    #[test]
    fn an_eleven_byte_input_is_truncated() {
        assert_eq!(
            TrainerNameRecord::from_bytes(&FIXTURE[..11]),
            Err(SaveError::Truncated {
                expected: 12,
                got: 11
            })
        );
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xEE; 12]);
        assert_eq!(TrainerNameRecord::from_bytes(&bytes), Ok(FIXTURE_RECORD));
    }
}
