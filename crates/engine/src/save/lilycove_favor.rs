//! The Lilycove Favor Lady's record: a fixed-layout codec for upstream's
//! `struct LilycoveLadyFavor` (`pokeemerald/include/global.h:813-826`).
//!
//! Upstream keeps this record in `SaveBlock1`, in a union with the Quiz and
//! Contest Ladies' records. This codec is not yet wired into
//! [`SaveBlock1`](super::SaveBlock1) and models neither the union nor the other
//! two records, so it only converts one record to and from its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 1 | `id` |
//! | `0x01` | 1 | `state` |
//! | `0x02` | 1 | `liked_item` |
//! | `0x03` | 1 | `num_items_given` |
//! | `0x04` | 8 | `player_name` |
//! | `0x0C` | 1 | `favor_id` |
//! | `0x0D` | 1 | `padding_before_item` |
//! | `0x0E` | 2 | `item_id` (little-endian) |
//! | `0x10` | 2 | `best_item` (little-endian) |
//! | `0x12` | 1 | `language` |
//! | `0x13` | 1 | `padding_after_language` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored, padding and name bytes past a terminator
//! included. No value is validated.

use super::block::{SaveError, PLAYER_NAME_BUF_LEN};

const ID_OFFSET: usize = 0x00;
const STATE_OFFSET: usize = 0x01;
const LIKED_ITEM_OFFSET: usize = 0x02;
const NUM_ITEMS_GIVEN_OFFSET: usize = 0x03;
const PLAYER_NAME_OFFSET: usize = 0x04;
const FAVOR_ID_OFFSET: usize = 0x0C;
const PADDING_BEFORE_ITEM_OFFSET: usize = 0x0D;
const ITEM_ID_OFFSET: usize = 0x0E;
const BEST_ITEM_OFFSET: usize = 0x10;
const LANGUAGE_OFFSET: usize = 0x12;
const PADDING_AFTER_LANGUAGE_OFFSET: usize = 0x13;

/// The Favor Lady's record, every byte kept as stored. The default is all zero
/// bytes, not the record upstream starts a new game with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LilycoveLadyFavor {
    /// Which Lady the union holds. Upstream writes 1 for the Favor Lady
    /// (`pokeemerald/include/constants/lilycove_lady.h:4-6`); any value decodes.
    pub id: u8,
    /// Upstream writes 0 (ready), 1 (completed) or 2 (prize)
    /// (`pokeemerald/include/constants/lilycove_lady.h:9-11`); any value
    /// decodes.
    pub state: u8,
    /// Upstream's `bool8` for whether she liked the last item offered, read as
    /// "non-zero".
    pub liked_item: u8,
    /// Upstream's progress towards the prize: it counts liked items only, and
    /// offering the best item raises it straight to the threshold.
    pub num_items_given: u8,
    /// The name of whoever last offered an item, as raw Gen 3 text; it may lack
    /// a terminator, and bytes after one are kept.
    pub player_name: [u8; PLAYER_NAME_BUF_LEN],
    /// Upstream's index of the requested favor; any value decodes.
    pub favor_id: u8,
    /// A byte upstream declares no field for.
    pub padding_before_item: u8,
    /// The last item offered, liked or not, as a raw item ID.
    pub item_id: u16,
    /// The liked item that meets the threshold at once, as a raw item ID.
    pub best_item: u16,
    /// The game language [`Self::player_name`] is written in; any value
    /// decodes.
    pub language: u8,
    /// A byte upstream declares no field for.
    pub padding_after_language: u8,
}

impl LilycoveLadyFavor {
    /// Serialized length of the record.
    pub const LEN: usize = 0x14;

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
        let mut player_name = [0u8; PLAYER_NAME_BUF_LEN];
        player_name.copy_from_slice(&record[PLAYER_NAME_OFFSET..][..PLAYER_NAME_BUF_LEN]);
        Ok(Self {
            id: record[ID_OFFSET],
            state: record[STATE_OFFSET],
            liked_item: record[LIKED_ITEM_OFFSET],
            num_items_given: record[NUM_ITEMS_GIVEN_OFFSET],
            player_name,
            favor_id: record[FAVOR_ID_OFFSET],
            padding_before_item: record[PADDING_BEFORE_ITEM_OFFSET],
            item_id: half(ITEM_ID_OFFSET),
            best_item: half(BEST_ITEM_OFFSET),
            language: record[LANGUAGE_OFFSET],
            padding_after_language: record[PADDING_AFTER_LANGUAGE_OFFSET],
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[ID_OFFSET] = self.id;
        out[STATE_OFFSET] = self.state;
        out[LIKED_ITEM_OFFSET] = self.liked_item;
        out[NUM_ITEMS_GIVEN_OFFSET] = self.num_items_given;
        out[PLAYER_NAME_OFFSET..][..PLAYER_NAME_BUF_LEN].copy_from_slice(&self.player_name);
        out[FAVOR_ID_OFFSET] = self.favor_id;
        out[PADDING_BEFORE_ITEM_OFFSET] = self.padding_before_item;
        out[ITEM_ID_OFFSET..][..2].copy_from_slice(&self.item_id.to_le_bytes());
        out[BEST_ITEM_OFFSET..][..2].copy_from_slice(&self.best_item.to_le_bytes());
        out[LANGUAGE_OFFSET] = self.language;
        out[PADDING_AFTER_LANGUAGE_OFFSET] = self.padding_after_language;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with a distinct value in every byte: an unknown ID and state, a
    /// non-canonical liked-item byte, a name that ends early with a tail, and
    /// non-zero padding.
    const FIXTURE: [u8; LilycoveLadyFavor::LEN] = [
        0xE0, 0xE1, 0x7E, 0xFE, // id, state, liked_item, num_items_given
        0x10, 0xFF, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, // player_name
        0xE2, 0xA5, // favor_id, padding
        0x34, 0x92, // item_id
        0x78, 0xD6, // best_item
        0xFD, 0x5A, // language, padding
    ];

    const FIXTURE_RECORD: LilycoveLadyFavor = LilycoveLadyFavor {
        id: 0xE0,
        state: 0xE1,
        liked_item: 0x7E,
        num_items_given: 0xFE,
        player_name: [0x10, 0xFF, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17],
        favor_id: 0xE2,
        padding_before_item: 0xA5,
        item_id: 0x9234,
        best_item: 0xD678,
        language: 0xFD,
        padding_after_language: 0x5A,
    };

    fn decode(bytes: &[u8]) -> LilycoveLadyFavor {
        LilycoveLadyFavor::from_bytes(bytes).unwrap()
    }

    #[test]
    fn fields_decode_from_their_documented_offsets() {
        assert_eq!(LilycoveLadyFavor::LEN, 20);
        assert_eq!(decode(&FIXTURE), FIXTURE_RECORD);
    }

    #[test]
    fn fields_encode_to_their_documented_offsets() {
        assert_eq!(FIXTURE_RECORD.to_bytes(), FIXTURE);
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..LilycoveLadyFavor::LEN {
            for value in 0..=u8::MAX {
                let mut bytes = FIXTURE;
                bytes[at] = value;
                assert_eq!(
                    decode(&bytes).to_bytes(),
                    bytes,
                    "byte {at:#04x} holding {value:#04x}"
                );
            }
        }
    }

    #[test]
    fn a_name_without_a_terminator_round_trips() {
        let mut bytes = FIXTURE;
        bytes[0x05] = 0x11;
        let record = decode(&bytes);
        assert_eq!(
            record.player_name,
            [0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17]
        );
        assert_eq!(record.to_bytes(), bytes);
    }

    #[test]
    fn each_field_writes_only_its_own_bytes() {
        type Edit = fn(&mut LilycoveLadyFavor);
        let cases: [(&str, Edit, std::ops::Range<usize>); 11] = [
            ("id", |r| r.id = !r.id, 0x00..0x01),
            ("state", |r| r.state = !r.state, 0x01..0x02),
            ("liked_item", |r| r.liked_item = !r.liked_item, 0x02..0x03),
            (
                "num_items_given",
                |r| r.num_items_given = !r.num_items_given,
                0x03..0x04,
            ),
            (
                "player_name",
                |r| r.player_name = r.player_name.map(|b| !b),
                0x04..0x0C,
            ),
            ("favor_id", |r| r.favor_id = !r.favor_id, 0x0C..0x0D),
            (
                "padding_before_item",
                |r| r.padding_before_item = !r.padding_before_item,
                0x0D..0x0E,
            ),
            ("item_id", |r| r.item_id = !r.item_id, 0x0E..0x10),
            ("best_item", |r| r.best_item = !r.best_item, 0x10..0x12),
            ("language", |r| r.language = !r.language, 0x12..0x13),
            (
                "padding_after_language",
                |r| r.padding_after_language = !r.padding_after_language,
                0x13..0x14,
            ),
        ];
        for (name, edit, range) in cases {
            let mut record = decode(&FIXTURE);
            edit(&mut record);
            for (at, (old, new)) in FIXTURE.iter().zip(record.to_bytes()).enumerate() {
                assert_eq!(
                    *old != new,
                    range.contains(&at),
                    "{name}: byte {at:#04x} changed unexpectedly"
                );
            }
        }
    }

    #[test]
    fn a_shorter_input_is_refused() {
        for len in 0..LilycoveLadyFavor::LEN {
            assert_eq!(
                LilycoveLadyFavor::from_bytes(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 20,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xEE; 8]);
        assert_eq!(decode(&bytes), FIXTURE_RECORD);
    }
}
