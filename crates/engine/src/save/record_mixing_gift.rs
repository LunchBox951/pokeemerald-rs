//! The record-mixing gift record: a fixed-layout codec for upstream's
//! `struct RecordMixingGift` and the `struct RecordMixingGiftData` nested in it
//! (`pokeemerald/include/global.h:738-750`), flattened into one type.
//!
//! The record is 0x10 bytes: `SaveBlock1` places it at offset `0x3B14` and the
//! next member at `0x3B24` (`pokeemerald/include/global.h:1070-1071`).
//! [`SaveBlock1`](super::SaveBlock1) neither holds a [`RecordMixingGift`] nor
//! reads or writes those bytes through it.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 4 | `checksum` (signed, little-endian) |
//! | `0x04` | 1 | `unk0` |
//! | `0x05` | 1 | `quantity` |
//! | `0x06` | 2 | `item_id` (little-endian) |
//! | `0x08` | 8 | `filler` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored. This codec neither computes nor checks the
//! checksum, which upstream sums over the twelve bytes after it
//! (`pokeemerald/src/mystery_event_script.c:103-113`); a record upstream would
//! reject and clear (`:115-133`, `:150-157`) decodes like any other.

use super::block::SaveError;

const CHECKSUM_OFFSET: usize = 0x00;
const UNK0_OFFSET: usize = 0x04;
const QUANTITY_OFFSET: usize = 0x05;
const ITEM_ID_OFFSET: usize = 0x06;
const FILLER_OFFSET: usize = 0x08;

/// Length of [`RecordMixingGift::filler`].
const FILLER_LEN: usize = 8;

/// One record-mixing gift record, every byte kept as stored. The default is the
/// all-zero record upstream clears to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecordMixingGift {
    /// The stored sum, never recomputed here.
    pub checksum: i32,
    /// Upstream gives this byte no name; it treats zero as no gift.
    pub unk0: u8,
    /// How many times the gift can still be handed out.
    pub quantity: u8,
    /// The gift's item ID; any value decodes.
    pub item_id: u16,
    /// Bytes upstream names filler, kept so a save round-trips.
    pub filler: [u8; FILLER_LEN],
}

impl RecordMixingGift {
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
        let mut checksum = [0u8; 4];
        checksum.copy_from_slice(&record[CHECKSUM_OFFSET..][..4]);
        let mut filler = [0u8; FILLER_LEN];
        filler.copy_from_slice(&record[FILLER_OFFSET..]);
        Ok(Self {
            checksum: i32::from_le_bytes(checksum),
            unk0: record[UNK0_OFFSET],
            quantity: record[QUANTITY_OFFSET],
            item_id: u16::from_le_bytes([record[ITEM_ID_OFFSET], record[ITEM_ID_OFFSET + 1]]),
            filler,
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[CHECKSUM_OFFSET..][..4].copy_from_slice(&self.checksum.to_le_bytes());
        out[UNK0_OFFSET] = self.unk0;
        out[QUANTITY_OFFSET] = self.quantity;
        out[ITEM_ID_OFFSET..][..2].copy_from_slice(&self.item_id.to_le_bytes());
        out[FILLER_OFFSET..].copy_from_slice(&self.filler);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with a distinct value in every byte and a negative checksum.
    const FIXTURE: [u8; 0x10] = [
        0x11, 0x22, 0x33, 0xC4, // checksum
        0x55, // unk0
        0x66, // quantity
        0x77, 0x88, // item_id
        0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, // filler
    ];

    /// The record [`FIXTURE`] holds.
    const DECODED: RecordMixingGift = RecordMixingGift {
        checksum: -1_003_281_903,
        unk0: 0x55,
        quantity: 0x66,
        item_id: 0x8877,
        filler: [0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7],
    };

    #[test]
    fn the_record_fills_its_save_block_span() {
        assert_eq!(RecordMixingGift::LEN, 0x3B24 - 0x3B14);
    }

    #[test]
    fn fields_decode_from_their_documented_offsets() {
        assert_eq!(RecordMixingGift::from_bytes(&FIXTURE), Ok(DECODED));
    }

    #[test]
    fn fields_encode_to_their_documented_offsets() {
        assert_eq!(DECODED.to_bytes(), FIXTURE);
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..FIXTURE.len() {
            for value in 0..=u8::MAX {
                let mut bytes = FIXTURE;
                bytes[at] = value;
                let gift = RecordMixingGift::from_bytes(&bytes).unwrap();
                assert_eq!(gift.to_bytes(), bytes, "byte {at:#04x} = {value:#04x}");
            }
        }
    }

    /// Changing one field changes exactly its documented bytes, so a data edit
    /// leaves the stored checksum alone.
    #[test]
    fn each_field_writes_only_its_own_bytes() {
        type Edit = fn(&mut RecordMixingGift);
        let cases: [(&str, Edit, std::ops::Range<usize>); 5] = [
            ("checksum", |g| g.checksum = !g.checksum, 0x00..0x04),
            ("unk0", |g| g.unk0 = !g.unk0, 0x04..0x05),
            ("quantity", |g| g.quantity = !g.quantity, 0x05..0x06),
            ("item_id", |g| g.item_id = !g.item_id, 0x06..0x08),
            ("filler", |g| g.filler = g.filler.map(|b| !b), 0x08..0x10),
        ];
        for (name, edit, range) in cases {
            let mut changed = DECODED;
            edit(&mut changed);
            let after = changed.to_bytes();
            for (at, (old, new)) in FIXTURE.iter().zip(after.iter()).enumerate() {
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
        for len in [0, 4, 15] {
            assert_eq!(
                RecordMixingGift::from_bytes(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 0x10,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xEE; 8]);
        assert_eq!(RecordMixingGift::from_bytes(&bytes), Ok(DECODED));
    }

    #[test]
    fn a_zeroed_record_decodes_to_the_default() {
        assert_eq!(
            RecordMixingGift::from_bytes(&[0; 0x10]),
            Ok(RecordMixingGift::default())
        );
    }
}
