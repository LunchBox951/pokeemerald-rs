//! One planted-berry record: a fixed-layout codec for upstream's `struct BerryTree`
//! (`pokeemerald/include/global.berry.h:63-75`), and the watering of its current growth stage.
//!
//! `SaveBlock1::berryTrees` holds 128 of them (`BERRY_TREES_COUNT`,
//! `pokeemerald/include/constants/berry.h:130`), starting at offset `0x169C`; the next member,
//! `secretBases`, starts at `0x1A9C` (`pokeemerald/include/global.h:1023-1024`). That is `0x400`
//! bytes for 128 records, so each record occupies 8 bytes although its fields end at `0x06`: the
//! agbcc/APCS ABI upstream builds with rounds the struct up to a multiple of four, as it does
//! for [`Mail`](super::Mail). The two trailing bytes are kept in [`BerryTree::padding`].
//!
//! This codec is not yet wired into the save block: [`SaveBlock1`](super::SaveBlock1) holds no
//! array of [`BerryTree`] and neither reads nor writes `0x169C..0x1A9C` through this type.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 1 | `berry` |
//! | `0x01` | 1 | `stage` (bits 0-6), `stopGrowth` (bit 7) |
//! | `0x02` | 2 | `minutesUntilNextStage` (little-endian) |
//! | `0x04` | 1 | `berryYield` |
//! | `0x05` | 1 | `regrowthCount` (bits 0-3), `watered1`-`watered4` (bits 4-7) |
//! | `0x06` | 2 | padding |
//!
//! # Bit order
//!
//! The compiler fills a bitfield byte from its low bit in declaration order. The save codecs
//! already rely on this: `SaveBlock2`'s options word puts `optionsTextSpeed:3` in bits 0-2 and
//! `optionsWindowFrameType:5` above it (`block.rs`, the `OPTIONS_*` masks, with a test that
//! encodes text speed 2 and frame type 19 as `0x9A`), and `BoxPokemon`'s sanity byte puts
//! `isBadEgg:1`, `hasSpecies:1` and `isEgg:1` in bits 0, 1 and 2 (`pokemon.rs`, `BAD_EGG_BIT`
//! and its neighbours, against `pokeemerald/include/pokemon.h:202-204`). The same order places
//! `stage:7` below `stopGrowth:1`, and `regrowthCount:4` below `watered1`..`watered4`.
//!
//! # Byte preservation
//!
//! Decoding keeps every bit, including both padding bytes. Encoding truncates `stage` to 7 bits
//! and `regrowth_count` to 4 so an oversized value cannot spill into its neighbour. The values
//! the game itself keeps within range are visible in its use of the fields
//! (`pokeemerald/src/berry.c:999-1020`, `:1046-1076`, `:1116-1136`); this codec does not enforce
//! them.

use super::block::SaveError;

const BERRY_OFFSET: usize = 0x00;
const STAGE_BYTE_OFFSET: usize = 0x01;
const MINUTES_OFFSET: usize = 0x02;
const YIELD_OFFSET: usize = 0x04;
const COUNT_BYTE_OFFSET: usize = 0x05;
const PADDING_OFFSET: usize = 0x06;

const STAGE_MASK: u8 = 0x7F;
const STOP_GROWTH_BIT: u8 = 0x80;
const REGROWTH_MASK: u8 = 0x0F;
const WATERED_SHIFT: usize = 4;

const PADDING_LEN: usize = 2;

// The growth stages that can be watered (`pokeemerald/include/constants/berry.h:21-24`).
const STAGE_PLANTED: u8 = 1;
const STAGE_SPROUTED: u8 = 2;
const STAGE_TALLER: u8 = 3;
const STAGE_FLOWERING: u8 = 4;

/// One berry tree record, every bit kept as stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BerryTree {
    /// The berry item index at `0x00`; zero marks an empty slot upstream.
    pub berry: u8,
    /// The growth stage, bits 0-6 of `0x01`. Bits above the seventh are dropped on encode.
    pub stage: u8,
    /// `stopGrowth`, bit 7 of `0x01`.
    pub stop_growth: bool,
    /// Minutes left before the next stage, little-endian at `0x02`.
    pub minutes_until_next_stage: u16,
    /// The berry count the tree will give, at `0x04`.
    pub berry_yield: u8,
    /// Times the tree has regrown, bits 0-3 of `0x05`. Bits above the fourth are dropped on
    /// encode.
    pub regrowth_count: u8,
    /// `watered1` to `watered4`, bits 4 to 7 of `0x05`, in that order.
    pub watered: [bool; 4],
    /// The two bytes at `0x06` and `0x07` that the struct's alignment adds, kept as stored.
    pub padding: [u8; PADDING_LEN],
}

impl BerryTree {
    /// Serialized length of the record, `(0x1A9C - 0x169C) / 128`.
    pub const LEN: usize = 8;

    /// Decodes the record from the first [`Self::LEN`] bytes of `bytes`, keeping every bit as
    /// stored. Bytes past [`Self::LEN`] are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::Truncated`] when `bytes` is shorter than [`Self::LEN`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        let Some(record) = bytes.first_chunk::<{ Self::LEN }>() else {
            return Err(SaveError::Truncated {
                expected: Self::LEN,
                got: bytes.len(),
            });
        };
        let stage_byte = record[STAGE_BYTE_OFFSET];
        let count_byte = record[COUNT_BYTE_OFFSET];
        Ok(Self {
            berry: record[BERRY_OFFSET],
            stage: stage_byte & STAGE_MASK,
            stop_growth: stage_byte & STOP_GROWTH_BIT != 0,
            minutes_until_next_stage: u16::from_le_bytes([
                record[MINUTES_OFFSET],
                record[MINUTES_OFFSET + 1],
            ]),
            berry_yield: record[YIELD_OFFSET],
            regrowth_count: count_byte & REGROWTH_MASK,
            watered: std::array::from_fn(|i| (count_byte >> (WATERED_SHIFT + i)) & 1 != 0),
            padding: [record[PADDING_OFFSET], record[PADDING_OFFSET + 1]],
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let watered_bits = self
            .watered
            .iter()
            .enumerate()
            .fold(0u8, |bits, (i, &set)| {
                bits | (u8::from(set) << (WATERED_SHIFT + i))
            });
        let mut out = [0u8; Self::LEN];
        out[BERRY_OFFSET] = self.berry;
        out[STAGE_BYTE_OFFSET] =
            (self.stage & STAGE_MASK) | if self.stop_growth { STOP_GROWTH_BIT } else { 0 };
        out[MINUTES_OFFSET..][..2].copy_from_slice(&self.minutes_until_next_stage.to_le_bytes());
        out[YIELD_OFFSET] = self.berry_yield;
        out[COUNT_BYTE_OFFSET] = (self.regrowth_count & REGROWTH_MASK) | watered_bits;
        out[PADDING_OFFSET..].copy_from_slice(&self.padding);
        out
    }

    /// Records watering for the current growth stage, as upstream's
    /// `ObjectEventInteractionWaterBerryTree` does once it has found the tree
    /// (`pokeemerald/src/berry.c:999-1021`).
    ///
    /// Planted, sprouted, taller and flowering trees set their own [`Self::watered`] flag and
    /// return `true`, also when the flag is already set or [`Self::stop_growth`] is. Every
    /// other stage returns `false` and leaves the record unchanged.
    pub fn water_current_stage(&mut self) -> bool {
        let flag = match self.stage {
            STAGE_PLANTED => 0,
            STAGE_SPROUTED => 1,
            STAGE_TALLER => 2,
            STAGE_FLOWERING => 3,
            _ => return false,
        };
        self.watered[flag] = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> [u8; BerryTree::LEN] {
        [
            0x2A, 0x85, // stage 5, stopGrowth set
            0x34, 0x12, 0x07, 0xA3, // regrowthCount 3, watered2 and watered4
            0xC1, 0x7E,
        ]
    }

    #[test]
    fn the_record_spans_the_gap_between_the_array_and_the_next_member() {
        assert_eq!(BerryTree::LEN, (0x1A9C - 0x169C) / 128);
        assert_eq!(BerryTree::default().to_bytes().len(), BerryTree::LEN);
    }

    #[test]
    fn fields_decode_from_their_documented_bits() {
        let tree = BerryTree::from_bytes(&fixture()).unwrap();
        assert_eq!(tree.berry, 0x2A);
        assert_eq!(tree.stage, 5);
        assert!(tree.stop_growth);
        assert_eq!(tree.minutes_until_next_stage, 0x1234);
        assert_eq!(tree.berry_yield, 7);
        assert_eq!(tree.regrowth_count, 3);
        assert_eq!(tree.watered, [false, true, false, true]);
        assert_eq!(tree.padding, [0xC1, 0x7E]);
    }

    #[test]
    fn a_fixture_round_trips_exactly() {
        let bytes = fixture();
        assert_eq!(BerryTree::from_bytes(&bytes).unwrap().to_bytes(), bytes);
    }

    #[test]
    fn the_extreme_stage_and_counts_round_trip() {
        let mut bytes = fixture();
        bytes[0x01] = 0x7F;
        bytes[0x05] = 0xFF;
        let tree = BerryTree::from_bytes(&bytes).unwrap();
        assert_eq!(tree.stage, 127);
        assert!(!tree.stop_growth);
        assert_eq!(tree.regrowth_count, 15);
        assert_eq!(tree.watered, [true; 4]);
        assert_eq!(tree.to_bytes(), bytes);
    }

    #[test]
    fn each_field_writes_only_its_own_bits() {
        type Edit = fn(&mut BerryTree);
        let cases: [(&str, Edit, [u8; BerryTree::LEN]); 13] = [
            ("berry", |t| t.berry = !t.berry, [0xFF, 0, 0, 0, 0, 0, 0, 0]),
            (
                "stage",
                |t| t.stage = !t.stage & 0x7F,
                [0, 0x7F, 0, 0, 0, 0, 0, 0],
            ),
            (
                "stop_growth",
                |t| t.stop_growth = !t.stop_growth,
                [0, 0x80, 0, 0, 0, 0, 0, 0],
            ),
            (
                "minutes_until_next_stage",
                |t| t.minutes_until_next_stage = !t.minutes_until_next_stage,
                [0, 0, 0xFF, 0xFF, 0, 0, 0, 0],
            ),
            (
                "berry_yield",
                |t| t.berry_yield = !t.berry_yield,
                [0, 0, 0, 0, 0xFF, 0, 0, 0],
            ),
            (
                "regrowth_count",
                |t| t.regrowth_count = !t.regrowth_count & 0x0F,
                [0, 0, 0, 0, 0, 0x0F, 0, 0],
            ),
            (
                "watered1",
                |t| t.watered[0] = !t.watered[0],
                [0, 0, 0, 0, 0, 0x10, 0, 0],
            ),
            (
                "watered2",
                |t| t.watered[1] = !t.watered[1],
                [0, 0, 0, 0, 0, 0x20, 0, 0],
            ),
            (
                "watered3",
                |t| t.watered[2] = !t.watered[2],
                [0, 0, 0, 0, 0, 0x40, 0, 0],
            ),
            (
                "watered4",
                |t| t.watered[3] = !t.watered[3],
                [0, 0, 0, 0, 0, 0x80, 0, 0],
            ),
            (
                "padding[0]",
                |t| t.padding[0] = !t.padding[0],
                [0, 0, 0, 0, 0, 0, 0xFF, 0],
            ),
            (
                "padding[1]",
                |t| t.padding[1] = !t.padding[1],
                [0, 0, 0, 0, 0, 0, 0, 0xFF],
            ),
            (
                "padding",
                |t| t.padding = t.padding.map(|b| !b),
                [0, 0, 0, 0, 0, 0, 0xFF, 0xFF],
            ),
        ];
        let base = BerryTree::from_bytes(&[0; BerryTree::LEN]).unwrap();
        for (name, edit, expected) in cases {
            let mut changed = base;
            edit(&mut changed);
            assert_eq!(changed.to_bytes(), expected, "{name}");
        }
    }

    #[test]
    fn each_field_changes_only_its_bits_in_a_populated_record() {
        let base = BerryTree::from_bytes(&fixture()).unwrap();
        let before = base.to_bytes();
        let mut tree = base;
        tree.stage = 0x7F;
        let after = tree.to_bytes();
        assert_eq!(after[0x01], 0xFF, "stopGrowth stays set beside a new stage");
        assert_eq!(after[..1], before[..1]);
        assert_eq!(after[2..], before[2..]);

        let mut tree = base;
        tree.stop_growth = false;
        assert_eq!(
            tree.to_bytes()[0x01],
            0x05,
            "the stage survives a cleared stopGrowth"
        );

        let mut tree = base;
        tree.regrowth_count = 0x0C;
        assert_eq!(
            tree.to_bytes()[0x05],
            0xAC,
            "the watered flags survive a new count"
        );

        let mut tree = base;
        tree.watered = [true, false, true, false];
        assert_eq!(
            tree.to_bytes()[0x05],
            0x53,
            "the count survives new watered flags"
        );
    }

    #[test]
    fn oversized_values_are_truncated_without_touching_their_neighbours() {
        let mut tree = BerryTree::from_bytes(&[0; BerryTree::LEN]).unwrap();
        tree.stage = 0xFF;
        tree.regrowth_count = 0xFF;
        let bytes = tree.to_bytes();
        assert_eq!(bytes[0x01], 0x7F);
        assert_eq!(bytes[0x05], 0x0F);
    }

    #[test]
    fn a_shorter_input_is_refused() {
        let bytes = fixture();
        for len in [0, 1, 5, 7] {
            assert_eq!(
                BerryTree::from_bytes(&bytes[..len]),
                Err(SaveError::Truncated {
                    expected: 8,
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
            BerryTree::from_bytes(&bytes).unwrap(),
            BerryTree::from_bytes(&fixture()).unwrap()
        );
    }

    #[test]
    fn a_zeroed_record_decodes_to_the_default() {
        assert_eq!(
            BerryTree::from_bytes(&[0; BerryTree::LEN]).unwrap(),
            BerryTree::default()
        );
    }

    /// The bit of byte `0x05` that watering sets at each stage, `None` where watering is
    /// refused, written out from `pokeemerald/src/berry.c:1003-1020`.
    fn bit_set_by_watering(stage: u8) -> Option<u8> {
        match stage {
            1 => Some(0x10),
            2 => Some(0x20),
            3 => Some(0x40),
            4 => Some(0x80),
            _ => None,
        }
    }

    #[test]
    fn watering_sets_only_the_current_stages_flag_however_often_it_is_repeated() {
        for stage in 0..=0x7F {
            for stop_growth_bit in [0x00, 0x80] {
                for watered_bits in (0x00..=0xF0).step_by(0x10) {
                    let mut bytes = fixture();
                    bytes[0x01] = stage | stop_growth_bit;
                    bytes[0x05] = 0x03 | watered_bits;
                    let bit = bit_set_by_watering(stage);
                    let mut expected = bytes;
                    expected[0x05] |= bit.unwrap_or(0);

                    let mut tree = BerryTree::from_bytes(&bytes).unwrap();
                    for attempt in 1..=2 {
                        assert_eq!(
                            tree.water_current_stage(),
                            bit.is_some(),
                            "attempt {attempt} on {bytes:02X?}"
                        );
                        assert_eq!(
                            tree,
                            BerryTree::from_bytes(&expected).unwrap(),
                            "attempt {attempt} on {bytes:02X?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn watering_refuses_a_stage_too_wide_to_store_without_masking_it() {
        for stage in 0x80..=u8::MAX {
            let mut tree = BerryTree::from_bytes(&fixture()).unwrap();
            tree.stage = stage;
            let before = tree;
            assert!(!tree.water_current_stage(), "stage {stage}");
            assert_eq!(tree, before, "stage {stage}");
        }
    }

    #[test]
    fn watering_does_not_depend_on_the_berry() {
        let planted = BerryTree {
            stage: 1,
            ..BerryTree::default()
        };
        let mut tree = planted;
        assert!(tree.water_current_stage());
        assert_eq!(
            tree,
            BerryTree {
                watered: [true, false, false, false],
                ..planted
            }
        );
    }
}
