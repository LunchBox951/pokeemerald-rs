//! The Mauville decoration trader's record: a fixed-layout codec for upstream's
//! `struct MauvilleOldManTrader` (`pokeemerald/include/global.h:700-707`).
//!
//! The record is one variant of the old-man union `SaveBlock1` holds. This
//! codec is not yet wired into the save block: it only converts one record to
//! and from its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 1 | `id` |
//! | `0x01` | 4 | `decorations` (one byte per slot) |
//! | `0x05` | 44 | `player_names` (11 bytes per slot) |
//! | `0x31` | 1 | `already_traded` |
//! | `0x32` | 4 | `language` (one byte per slot) |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored: no value is validated, no name is decoded
//! or terminated, and no default is substituted.

use super::block::SaveError;

const ID_OFFSET: usize = 0x00;
const DECORATIONS_OFFSET: usize = 0x01;
const PLAYER_NAMES_OFFSET: usize = 0x05;
const ALREADY_TRADED_OFFSET: usize = 0x31;
const LANGUAGE_OFFSET: usize = 0x32;

/// `NUM_TRADER_ITEMS` (`pokeemerald/include/constants/global.h:119`).
const ITEM_COUNT: usize = 4;
/// The width upstream declares for each name buffer
/// (`pokeemerald/include/global.h:704`).
const PLAYER_NAME_LEN: usize = 11;
const PLAYER_NAMES_LEN: usize = ITEM_COUNT * PLAYER_NAME_LEN;

/// One decoration trader record, every byte kept as stored. [`Default`] is the
/// all-zero record, not the trader upstream sets up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MauvilleOldManTrader {
    /// Which old man this is, not a trainer ID. Upstream writes the trader's
    /// value when it sets one up (`pokeemerald/src/trader.c:39`); any value
    /// decodes.
    pub id: u8,
    /// The decoration on offer in each slot. A trade replaces it with the one
    /// the player gave (`pokeemerald/src/trader.c:199-208`); any value decodes.
    pub decorations: [u8; ITEM_COUNT],
    /// The name shown with each slot's decoration, as raw Gen 3 text; a trade
    /// writes the player's. A buffer may lack a terminator, and bytes after one
    /// are kept.
    pub player_names: [[u8; PLAYER_NAME_LEN]; ITEM_COUNT],
    /// Zero until a trade is made. Upstream hands scripts the stored byte
    /// (`pokeemerald/src/trader.c:139-143`), so nonzero values are not
    /// normalized.
    pub already_traded: u8,
    /// The language of each slot's name, which upstream uses to display it
    /// (`pokeemerald/src/trader.c:132-133`); any value decodes.
    pub language: [u8; ITEM_COUNT],
}

impl MauvilleOldManTrader {
    /// Serialized length of the record.
    pub const LEN: usize = 54;

    /// Decodes the record from the first [`Self::LEN`] bytes of `bytes`,
    /// keeping every byte as stored. Bytes past [`Self::LEN`] are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::Truncated`] when `bytes` is shorter than
    /// [`Self::LEN`].
    pub fn decode(bytes: &[u8]) -> Result<Self, SaveError> {
        let Some(record) = bytes.first_chunk::<{ Self::LEN }>() else {
            return Err(SaveError::Truncated {
                expected: Self::LEN,
                got: bytes.len(),
            });
        };
        let mut decorations = [0u8; ITEM_COUNT];
        decorations.copy_from_slice(&record[DECORATIONS_OFFSET..][..ITEM_COUNT]);
        let mut player_names = [[0u8; PLAYER_NAME_LEN]; ITEM_COUNT];
        player_names
            .as_flattened_mut()
            .copy_from_slice(&record[PLAYER_NAMES_OFFSET..][..PLAYER_NAMES_LEN]);
        let mut language = [0u8; ITEM_COUNT];
        language.copy_from_slice(&record[LANGUAGE_OFFSET..][..ITEM_COUNT]);
        Ok(Self {
            id: record[ID_OFFSET],
            decorations,
            player_names,
            already_traded: record[ALREADY_TRADED_OFFSET],
            language,
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[ID_OFFSET] = self.id;
        out[DECORATIONS_OFFSET..][..ITEM_COUNT].copy_from_slice(&self.decorations);
        out[PLAYER_NAMES_OFFSET..][..PLAYER_NAMES_LEN]
            .copy_from_slice(self.player_names.as_flattened());
        out[ALREADY_TRADED_OFFSET] = self.already_traded;
        out[LANGUAGE_OFFSET..][..ITEM_COUNT].copy_from_slice(&self.language);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record of 54 distinct bytes, with unknown IDs and languages,
    /// unterminated names and a non-canonical traded flag.
    const FIXTURE: [u8; 54] = [
        0xE7, // id
        0x91, 0xA2, 0xB3, 0xC4, // decorations
        0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, // player_names[0]
        0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, // player_names[1]
        0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, // player_names[2]
        0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, // player_names[3]
        0xA5, // already_traded
        0xD1, 0xE2, 0xF3, 0xFE, // language
    ];

    fn fixture_record() -> MauvilleOldManTrader {
        MauvilleOldManTrader {
            id: 0xE7,
            decorations: [0x91, 0xA2, 0xB3, 0xC4],
            player_names: [
                [
                    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A,
                ],
                [
                    0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A,
                ],
                [
                    0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A,
                ],
                [
                    0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A,
                ],
            ],
            already_traded: 0xA5,
            language: [0xD1, 0xE2, 0xF3, 0xFE],
        }
    }

    #[test]
    fn fields_decode_from_their_documented_offsets() {
        assert_eq!(MauvilleOldManTrader::LEN, 54);
        assert_eq!(MauvilleOldManTrader::decode(&FIXTURE), Ok(fixture_record()));
    }

    #[test]
    fn fields_encode_to_their_documented_offsets() {
        assert_eq!(fixture_record().encode(), FIXTURE);
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..54 {
            for value in 0..=u8::MAX {
                let mut bytes = FIXTURE;
                bytes[at] = value;
                let record = MauvilleOldManTrader::decode(&bytes).unwrap();
                assert_eq!(record.encode(), bytes, "byte {at:#04x} = {value:#04x}");
            }
        }
    }

    #[test]
    fn bytes_after_a_name_terminator_survive() {
        let mut bytes = FIXTURE;
        for terminator_at in [5, 18, 31, 44] {
            bytes[terminator_at] = 0xFF;
        }
        let record = MauvilleOldManTrader::decode(&bytes).unwrap();
        assert_eq!(record.player_names.as_flattened(), &bytes[5..49]);
        assert_eq!(record.encode(), bytes);
    }

    #[test]
    fn a_zeroed_record_is_not_given_names_or_defaults() {
        let record = MauvilleOldManTrader::decode(&[0; 54]).unwrap();
        assert_eq!(record.player_names, [[0; 11]; 4]);
        assert_eq!(record, MauvilleOldManTrader::default());
        assert_eq!(record.encode(), [0; 54]);
    }

    #[test]
    fn a_shorter_input_is_refused() {
        for len in 0..54 {
            assert_eq!(
                MauvilleOldManTrader::decode(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 54,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(MauvilleOldManTrader::decode(&bytes), Ok(fixture_record()));
    }
}
