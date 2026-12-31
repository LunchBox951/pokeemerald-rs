//! Gender-symbol detection in a raw encoded nickname (`src/daycare.c:1101-1121`).

use crate::text::EOS;

/// The male symbol's byte (`include/constants/characters.h:106`).
const MALE_SYMBOL: u8 = 0xB5;
/// The female symbol's byte (`include/constants/characters.h:107`).
const FEMALE_SYMBOL: u8 = 0xB6;
/// The raw male gender value (`include/constants/pokemon.h:169`).
const MALE: u8 = 0x00;
/// The raw female gender value (`include/constants/pokemon.h:170`).
const FEMALE: u8 = 0xFE;
/// How many bytes upstream's byte-wide index can reach.
const SCAN_LIMIT: usize = 256;

/// Whether `name` already carries the symbol for `gender`, and not the other one.
///
/// `name` is an encoded nickname, scanned byte by byte up to its first
/// [`EOS`]. Control sequences are not parsed, so their argument bytes count.
/// A `gender` that is neither male nor female never matches.
///
/// Returns `None` when the first 256 bytes of `name` hold no [`EOS`].
#[must_use]
pub fn name_has_gender_symbol(name: &[u8], gender: u8) -> Option<bool> {
    let length = name.iter().take(SCAN_LIMIT).position(|&byte| byte == EOS)?;
    let text = &name[..length];
    let has_male = text.contains(&MALE_SYMBOL);
    let has_female = text.contains(&FEMALE_SYMBOL);
    Some(match gender {
        MALE => has_male && !has_female,
        FEMALE => has_female && !has_male,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts the answers for every gender byte: `male` for `0x00`, `female`
    /// for `0xFE`, and `false` for the rest.
    fn assert_every_gender(name: &[u8], male: bool, female: bool) {
        for gender in 0..=u8::MAX {
            let expected = match gender {
                0x00 => male,
                0xFE => female,
                _ => false,
            };
            assert_eq!(
                name_has_gender_symbol(name, gender),
                Some(expected),
                "name {name:02X?}, gender {gender:#04X}"
            );
        }
    }

    #[test]
    fn a_name_without_a_symbol_never_matches() {
        assert_every_gender(&[0xFF], false, false);
        assert_every_gender(&[0x00, 0xFF], false, false);
    }

    #[test]
    fn only_the_matching_symbol_matches() {
        assert_every_gender(&[0xB5, 0xFF], true, false);
        assert_every_gender(&[0xB6, 0xFF], false, true);
    }

    #[test]
    fn repeated_matching_symbols_still_match() {
        assert_every_gender(&[0xB5, 0xB5, 0xFF], true, false);
        assert_every_gender(&[0xB6, 0xB6, 0xFF], false, true);
    }

    #[test]
    fn mixed_symbols_never_match() {
        assert_every_gender(&[0xB5, 0xB6, 0xFF], false, false);
        assert_every_gender(&[0xB6, 0xB5, 0xFF], false, false);
    }

    #[test]
    fn every_one_byte_name_matches_only_as_a_symbol() {
        for byte in 0..=u8::MAX {
            assert_every_gender(&[byte, 0xFF], byte == 0xB5, byte == 0xB6);
        }
    }

    #[test]
    fn bytes_after_the_first_terminator_are_ignored() {
        assert_every_gender(&[0xB5, 0xFF, 0xB6], true, false);
        assert_every_gender(&[0xB6, 0xFF, 0xB5], false, true);
        assert_every_gender(&[0xFF, 0xB5, 0xB6], false, false);

        let mut long = vec![0xB5, 0xFF];
        long.resize(600, 0xB6);
        assert_every_gender(&long, true, false);
    }

    #[test]
    fn control_sequences_are_not_parsed() {
        assert_every_gender(&[0xFC, 0x01, 0xB5, 0xFF], true, false);
        assert_every_gender(&[0xFD, 0xB6, 0xFF], false, true);
        assert_every_gender(&[0xFC, 0x01, 0xFF, 0xB5, 0xFF], false, false);
    }

    #[test]
    fn a_terminator_at_index_255_is_reached() {
        let mut name = vec![0xB5; 255];
        name.push(0xFF);
        assert_every_gender(&name, true, false);

        let mut name = vec![0xB6; 255];
        name.push(0xFF);
        assert_every_gender(&name, false, true);
    }

    #[test]
    fn no_terminator_in_the_first_256_bytes_gives_no_answer() {
        let mut late = vec![0xB5; 256];
        late.push(0xFF);
        let names: [&[u8]; 5] = [&[], &[0xB5], &[0xB5; 255], &[0xB5; 256], &late];
        for name in names {
            for gender in 0..=u8::MAX {
                assert_eq!(
                    name_has_gender_symbol(name, gender),
                    None,
                    "{} bytes, gender {gender:#04X}",
                    name.len()
                );
            }
        }
    }
}
