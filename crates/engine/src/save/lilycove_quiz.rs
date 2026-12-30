//! The Lilycove Quiz Lady record: a fixed-layout codec for upstream's
//! `struct LilycoveLadyQuiz` (`pokeemerald/include/global.h:797-811`, with the
//! array lengths from `pokeemerald/include/constants/global.h:81`, `:97`,
//! `:102`).
//!
//! The record is 0x30 bytes. Its declared members end at 0x2E; the last two
//! bytes are the padding that rounds the struct to a multiple of four.
//! [`SaveBlock1`](super::SaveBlock1) neither holds a [`LilycoveLadyQuiz`] nor
//! reads or writes those bytes through it, so this module only converts one
//! record to and from its bytes.
//!
//! # Layout
//!
//! | offset | size | field |
//! |--------|------|-------|
//! | `0x00` | 1 | `id` |
//! | `0x01` | 1 | `state` |
//! | `0x02` | 18 | `question` (nine little-endian halfwords) |
//! | `0x14` | 2 | `correct_answer` (little-endian) |
//! | `0x16` | 2 | `player_answer` (little-endian) |
//! | `0x18` | 8 | `player_name` |
//! | `0x20` | 8 | `player_trainer_id` (four little-endian halfwords) |
//! | `0x28` | 2 | `prize` (little-endian) |
//! | `0x2A` | 1 | `waiting_for_challenger` |
//! | `0x2B` | 1 | `question_id` |
//! | `0x2C` | 1 | `prev_question_id` |
//! | `0x2D` | 1 | `language` |
//! | `0x2E` | 2 | `padding` |
//!
//! # Byte preservation
//!
//! Every byte round-trips as stored: no ID, word, item or language is
//! validated, the waiting byte is not normalised, and the name bytes after a
//! terminator and the padding are kept.

use assets::lilycove_lady::QUIZ_QUESTION_LEN;

use super::block::{SaveError, PLAYER_NAME_BUF_LEN, TRAINER_ID_LENGTH};

const ID_OFFSET: usize = 0x00;
const STATE_OFFSET: usize = 0x01;
const QUESTION_OFFSET: usize = 0x02;
const CORRECT_ANSWER_OFFSET: usize = 0x14;
const PLAYER_ANSWER_OFFSET: usize = 0x16;
const PLAYER_NAME_OFFSET: usize = 0x18;
const PLAYER_TRAINER_ID_OFFSET: usize = 0x20;
const PRIZE_OFFSET: usize = 0x28;
const WAITING_FOR_CHALLENGER_OFFSET: usize = 0x2A;
const QUESTION_ID_OFFSET: usize = 0x2B;
const PREV_QUESTION_ID_OFFSET: usize = 0x2C;
const LANGUAGE_OFFSET: usize = 0x2D;
const PADDING_OFFSET: usize = 0x2E;

/// Length of [`LilycoveLadyQuiz::padding`].
const PADDING_LEN: usize = 2;

/// One Quiz Lady record, every byte kept as stored.
///
/// The default is all zero bytes, not the record upstream writes for a new
/// game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LilycoveLadyQuiz {
    /// Which Lilycove Lady the record belongs to.
    pub id: u8,
    /// How far the current quiz has progressed.
    pub state: u8,
    /// The Easy Chat words of the question.
    pub question: [u16; QUIZ_QUESTION_LEN],
    /// The Easy Chat word that answers the question.
    pub correct_answer: u16,
    /// The Easy Chat word the player answered with.
    pub player_answer: u16,
    /// The quiz author's name in the game's character encoding.
    pub player_name: [u8; PLAYER_NAME_BUF_LEN],
    /// The quiz author's trainer ID, one halfword per ID byte upstream copies
    /// into it.
    pub player_trainer_id: [u16; TRAINER_ID_LENGTH],
    /// The item ID of the prize.
    pub prize: u16,
    /// Upstream's `bool8`, kept as the stored byte.
    pub waiting_for_challenger: u8,
    /// Which question is being asked.
    pub question_id: u8,
    /// The question asked before this one.
    pub prev_question_id: u8,
    /// The language the quiz was written in.
    pub language: u8,
    /// Struct padding, kept so a save round-trips.
    pub padding: [u8; PADDING_LEN],
}

impl LilycoveLadyQuiz {
    /// Serialized length of the record.
    pub const LEN: usize = 0x30;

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
        let mut padding = [0u8; PADDING_LEN];
        padding.copy_from_slice(&record[PADDING_OFFSET..]);
        Ok(Self {
            id: record[ID_OFFSET],
            state: record[STATE_OFFSET],
            question: std::array::from_fn(|i| half(QUESTION_OFFSET + 2 * i)),
            correct_answer: half(CORRECT_ANSWER_OFFSET),
            player_answer: half(PLAYER_ANSWER_OFFSET),
            player_name,
            player_trainer_id: std::array::from_fn(|i| half(PLAYER_TRAINER_ID_OFFSET + 2 * i)),
            prize: half(PRIZE_OFFSET),
            waiting_for_challenger: record[WAITING_FOR_CHALLENGER_OFFSET],
            question_id: record[QUESTION_ID_OFFSET],
            prev_question_id: record[PREV_QUESTION_ID_OFFSET],
            language: record[LANGUAGE_OFFSET],
            padding,
        })
    }

    /// Encodes the record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[ID_OFFSET] = self.id;
        out[STATE_OFFSET] = self.state;
        for (i, word) in self.question.iter().enumerate() {
            out[QUESTION_OFFSET + 2 * i..][..2].copy_from_slice(&word.to_le_bytes());
        }
        out[CORRECT_ANSWER_OFFSET..][..2].copy_from_slice(&self.correct_answer.to_le_bytes());
        out[PLAYER_ANSWER_OFFSET..][..2].copy_from_slice(&self.player_answer.to_le_bytes());
        out[PLAYER_NAME_OFFSET..][..PLAYER_NAME_BUF_LEN].copy_from_slice(&self.player_name);
        for (i, half) in self.player_trainer_id.iter().enumerate() {
            out[PLAYER_TRAINER_ID_OFFSET + 2 * i..][..2].copy_from_slice(&half.to_le_bytes());
        }
        out[PRIZE_OFFSET..][..2].copy_from_slice(&self.prize.to_le_bytes());
        out[WAITING_FOR_CHALLENGER_OFFSET] = self.waiting_for_challenger;
        out[QUESTION_ID_OFFSET] = self.question_id;
        out[PREV_QUESTION_ID_OFFSET] = self.prev_question_id;
        out[LANGUAGE_OFFSET] = self.language;
        out[PADDING_OFFSET..].copy_from_slice(&self.padding);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record with a distinct value in every byte.
    const FIXTURE: [u8; 48] = [
        0x00, // id
        0x01, // state
        0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, // question
        0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, // question
        0x14, 0x15, // correct_answer
        0x16, 0x17, // player_answer
        0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, // player_name
        0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, // player_trainer_id
        0x28, 0x29, // prize
        0x2A, // waiting_for_challenger
        0x2B, // question_id
        0x2C, // prev_question_id
        0x2D, // language
        0x2E, 0x2F, // padding
    ];

    /// [`FIXTURE`], decoded by hand.
    const RECORD: LilycoveLadyQuiz = LilycoveLadyQuiz {
        id: 0x00,
        state: 0x01,
        question: [
            0x0302, 0x0504, 0x0706, 0x0908, 0x0B0A, 0x0D0C, 0x0F0E, 0x1110, 0x1312,
        ],
        correct_answer: 0x1514,
        player_answer: 0x1716,
        player_name: [0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F],
        player_trainer_id: [0x2120, 0x2322, 0x2524, 0x2726],
        prize: 0x2928,
        waiting_for_challenger: 0x2A,
        question_id: 0x2B,
        prev_question_id: 0x2C,
        language: 0x2D,
        padding: [0x2E, 0x2F],
    };

    #[test]
    fn the_record_is_48_bytes() {
        assert_eq!(LilycoveLadyQuiz::LEN, 48);
    }

    #[test]
    fn fields_decode_from_their_documented_offsets() {
        assert_eq!(LilycoveLadyQuiz::from_bytes(&FIXTURE), Ok(RECORD));
    }

    #[test]
    fn fields_encode_to_their_documented_offsets() {
        assert_eq!(RECORD.to_bytes(), FIXTURE);
    }

    #[test]
    fn every_value_of_every_byte_round_trips() {
        for at in 0..FIXTURE.len() {
            for value in 0..=u8::MAX {
                let mut bytes = FIXTURE;
                bytes[at] = value;
                let record = LilycoveLadyQuiz::from_bytes(&bytes).unwrap();
                assert_eq!(record.to_bytes(), bytes, "byte {at:#04x} = {value:#04x}");
            }
        }
    }

    /// Asserts that `edit`, which complements part of [`RECORD`], complements
    /// exactly the bytes in `range` of [`FIXTURE`].
    fn assert_complements_only(
        edit: impl FnOnce(&mut LilycoveLadyQuiz),
        range: std::ops::Range<usize>,
    ) {
        let mut record = RECORD;
        edit(&mut record);
        let mut expected = FIXTURE;
        for byte in &mut expected[range.clone()] {
            *byte = !*byte;
        }
        assert_eq!(record.to_bytes(), expected, "edit of bytes {range:?}");
    }

    #[test]
    fn each_field_writes_only_its_own_bytes() {
        assert_complements_only(|r| r.id = !r.id, 0x00..0x01);
        assert_complements_only(|r| r.state = !r.state, 0x01..0x02);
        assert_complements_only(|r| r.question = r.question.map(|w| !w), 0x02..0x14);
        assert_complements_only(|r| r.correct_answer = !r.correct_answer, 0x14..0x16);
        assert_complements_only(|r| r.player_answer = !r.player_answer, 0x16..0x18);
        assert_complements_only(|r| r.player_name = r.player_name.map(|b| !b), 0x18..0x20);
        assert_complements_only(
            |r| r.player_trainer_id = r.player_trainer_id.map(|h| !h),
            0x20..0x28,
        );
        assert_complements_only(|r| r.prize = !r.prize, 0x28..0x2A);
        assert_complements_only(
            |r| r.waiting_for_challenger = !r.waiting_for_challenger,
            0x2A..0x2B,
        );
        assert_complements_only(|r| r.question_id = !r.question_id, 0x2B..0x2C);
        assert_complements_only(|r| r.prev_question_id = !r.prev_question_id, 0x2C..0x2D);
        assert_complements_only(|r| r.language = !r.language, 0x2D..0x2E);
        assert_complements_only(|r| r.padding = r.padding.map(|b| !b), 0x2E..0x30);
    }

    #[test]
    fn each_array_element_writes_only_its_own_bytes() {
        for i in 0..RECORD.question.len() {
            let at = 0x02 + 2 * i;
            assert_complements_only(|r| r.question[i] = !r.question[i], at..at + 2);
        }
        for i in 0..RECORD.player_name.len() {
            let at = 0x18 + i;
            assert_complements_only(|r| r.player_name[i] = !r.player_name[i], at..at + 1);
        }
        for i in 0..RECORD.player_trainer_id.len() {
            let at = 0x20 + 2 * i;
            assert_complements_only(
                |r| r.player_trainer_id[i] = !r.player_trainer_id[i],
                at..at + 2,
            );
        }
        for i in 0..RECORD.padding.len() {
            let at = 0x2E + i;
            assert_complements_only(|r| r.padding[i] = !r.padding[i], at..at + 1);
        }
    }

    #[test]
    fn a_shorter_input_is_refused() {
        for len in 0..FIXTURE.len() {
            assert_eq!(
                LilycoveLadyQuiz::from_bytes(&FIXTURE[..len]),
                Err(SaveError::Truncated {
                    expected: 48,
                    got: len
                })
            );
        }
    }

    #[test]
    fn bytes_past_the_record_are_ignored() {
        let mut bytes = FIXTURE.to_vec();
        bytes.extend_from_slice(&[0xEE; 4]);
        assert_eq!(LilycoveLadyQuiz::from_bytes(&bytes), Ok(RECORD));
    }

    #[test]
    fn a_zeroed_record_decodes_to_the_default() {
        assert_eq!(
            LilycoveLadyQuiz::from_bytes(&[0; 48]),
            Ok(LilycoveLadyQuiz::default())
        );
    }
}
