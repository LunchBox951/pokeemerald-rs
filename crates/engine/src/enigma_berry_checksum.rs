//! The checksum over the saved Enigma Berry record.
//!
//! Re-expresses `GetEnigmaBerryChecksum` (`src/berry.c:955-967`). Comparing
//! the result with the stored checksum is the caller's job
//! (`src/berry.c:969-978`).

/// Size in bytes of the serialized record in `SaveBlock1`, `0x31F8..0x322C`
/// (`include/global.h:1065-1066`).
pub const ENIGMA_BERRY_RECORD_LEN: usize = 52;

/// Size of the stored checksum that ends the record
/// (`include/global.berry.h:46-53`).
const STORED_CHECKSUM_LEN: usize = 4;

/// Returns the sum of every byte of `record` before its stored checksum.
///
/// Padding bytes and the bytes of stored pointers count like any other. The sum
/// is at most `48 * 255`, so it cannot overflow.
#[must_use]
pub fn enigma_berry_checksum(record: &[u8; ENIGMA_BERRY_RECORD_LEN]) -> u32 {
    record[..ENIGMA_BERRY_RECORD_LEN - STORED_CHECKSUM_LEN]
        .iter()
        .map(|&byte| u32::from(byte))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMMED_LEN: usize = 48;
    /// `0 + 1 + ... + 47`.
    const RAMP_SUM: u32 = 1128;
    const STEP: u8 = 200;

    /// A record whose every byte equals its own offset.
    fn ramp() -> [u8; ENIGMA_BERRY_RECORD_LEN] {
        std::array::from_fn(|offset| u8::try_from(offset).unwrap())
    }

    #[test]
    fn an_all_zero_record_sums_to_zero() {
        assert_eq!(enigma_berry_checksum(&[0; ENIGMA_BERRY_RECORD_LEN]), 0);
    }

    #[test]
    fn an_all_ff_record_sums_to_the_largest_value_without_wrapping() {
        assert_eq!(
            enigma_berry_checksum(&[0xFF; ENIGMA_BERRY_RECORD_LEN]),
            12240
        );
    }

    #[test]
    fn every_byte_before_the_stored_checksum_moves_the_sum_by_its_value() {
        for offset in 0..SUMMED_LEN {
            let mut record = ramp();
            record[offset] += STEP;
            assert_eq!(
                enigma_berry_checksum(&record),
                RAMP_SUM + u32::from(STEP),
                "offset {offset}"
            );
        }
    }

    #[test]
    fn the_stored_checksum_bytes_do_not_move_the_sum() {
        for offset in SUMMED_LEN..ENIGMA_BERRY_RECORD_LEN {
            let mut record = ramp();
            record[offset] += STEP;
            assert_eq!(enigma_berry_checksum(&record), RAMP_SUM, "offset {offset}");
        }
    }
}
