use super::super::{token_width, TokenWidthError};

#[test]
fn single_byte_tokens_are_one_wide() {
    assert_eq!(token_width(&[0x01]), Ok(1));
    assert_eq!(token_width(&[0xFF]), Ok(1));
    assert_eq!(token_width(&[0xFA, 0xFF]), Ok(1));
}

#[test]
fn one_operand_leads_are_two_wide_and_may_carry_ff() {
    for lead in [0xFD, 0xF7, 0xF8, 0xF9] {
        assert_eq!(token_width(&[lead, 0xFF]), Ok(2));
        assert_eq!(token_width(&[lead, 0x01, 0xFF]), Ok(2));
    }
}

#[test]
fn extended_control_widths_follow_the_charmap_table() {
    let cases: [(u8, usize); 4] = [(0x00, 0), (0x08, 1), (0x0B, 2), (0x04, 3)];
    for (sub, operands) in cases {
        let mut token = vec![0xFC, sub];
        token.extend(std::iter::repeat(0xFF).take(operands));
        assert_eq!(token_width(&token), Ok(2 + operands), "sub {sub:#04x}");
    }
}

#[test]
fn every_subcode_is_assigned_or_unknown() {
    for sub in 0..=0x18_u8 {
        let token = [0xFC, sub, 0, 0, 0];
        assert!(token_width(&token).is_ok(), "sub {sub:#04x}");
    }
    assert_eq!(
        token_width(&[0xFC, 0x19, 0, 0, 0]),
        Err(TokenWidthError::UnknownExtended)
    );
    assert_eq!(
        token_width(&[0xFC, 0x7F]),
        Err(TokenWidthError::UnknownExtended)
    );
}

#[test]
fn truncated_sequences_are_incomplete() {
    for token in [
        &[][..],
        &[0xFD],
        &[0xF7],
        &[0xFC],
        &[0xFC, 0x08],
        &[0xFC, 0x04, 0xFF, 0xFF],
    ] {
        assert_eq!(
            token_width(token),
            Err(TokenWidthError::Incomplete),
            "{token:?}"
        );
    }
}

#[test]
fn an_unknown_subcode_is_reported_before_truncation() {
    // The walk cannot size a sequence it does not know, so it names that first.
    assert_eq!(
        token_width(&[0xFC, 0x7F]),
        Err(TokenWidthError::UnknownExtended)
    );
}
