//! Fixed-point arithmetic for battle animation coordinates.

/// `MathUtil_Mul16` (`src/math_util.c:3-11`): the signed Q8.8 product of `a`
/// and `b`. The 32-bit product is divided by 256 toward zero, so a negative
/// fraction is not floored as an arithmetic shift would floor it, then keeps
/// its low 16 bits without saturating.
#[must_use]
pub fn mul_q8_8(a: i16, b: i16) -> i16 {
    let quotient = i32::from(a) * i32::from(b) / 256;
    let [low, high, ..] = quotient.to_le_bytes();
    i16::from_le_bytes([low, high])
}

#[cfg(test)]
mod tests {
    use super::mul_q8_8;

    /// `1.0` in Q8.8.
    const ONE: i16 = 256;

    #[test]
    fn a_zero_operand_gives_zero() {
        for other in [i16::MIN, -257, -1, 0, 1, 257, i16::MAX] {
            assert_eq!(mul_q8_8(0, other), 0, "0 * {other}");
            assert_eq!(mul_q8_8(other, 0), 0, "{other} * 0");
        }
    }

    #[test]
    fn one_is_the_identity() {
        for value in [i16::MIN, -257, -255, -1, 0, 1, 255, 257, i16::MAX] {
            assert_eq!(mul_q8_8(value, ONE), value, "{value} * 1.0");
            assert_eq!(mul_q8_8(ONE, value), value, "1.0 * {value}");
        }
    }

    #[test]
    fn every_sign_combination_takes_the_sign_of_the_product() {
        // 2.0 * 3.0 = 6.0
        assert_eq!(mul_q8_8(512, 768), 1536);
        assert_eq!(mul_q8_8(-512, 768), -1536);
        assert_eq!(mul_q8_8(512, -768), -1536);
        assert_eq!(mul_q8_8(-512, -768), 1536);
    }

    #[test]
    fn negative_fractional_products_truncate_toward_zero() {
        assert_eq!(mul_q8_8(-1, 1), 0);
        assert_eq!(mul_q8_8(1, -1), 0);
        assert_eq!(mul_q8_8(-255, 1), 0);
        assert_eq!(mul_q8_8(-257, 1), -1);
        assert_eq!(mul_q8_8(1, -257), -1);
        assert_eq!(mul_q8_8(-511, 1), -1);
    }

    #[test]
    fn narrowing_keeps_the_low_sixteen_bits_without_saturating() {
        assert_eq!(mul_q8_8(32767, 512), -2);
        assert_eq!(mul_q8_8(-32768, 512), 0);
    }

    #[test]
    fn operand_extremes() {
        assert_eq!(mul_q8_8(i16::MIN, i16::MIN), 0);
        assert_eq!(mul_q8_8(i16::MAX, i16::MAX), -256);
        assert_eq!(mul_q8_8(i16::MIN, i16::MAX), 128);
        assert_eq!(mul_q8_8(i16::MAX, i16::MIN), 128);
        assert_eq!(mul_q8_8(i16::MAX, -1), -127);
    }

    #[test]
    fn a_bounded_cross_product_matches_a_wider_integer_reference() {
        const OPERANDS: [i16; 23] = [
            i16::MIN,
            i16::MIN + 1,
            -513,
            -512,
            -511,
            -257,
            -256,
            -255,
            -129,
            -128,
            -1,
            0,
            1,
            127,
            128,
            255,
            256,
            257,
            511,
            512,
            513,
            i16::MAX - 1,
            i16::MAX,
        ];
        for a in OPERANDS {
            for b in OPERANDS {
                let product = i64::from(a) * i64::from(b);
                let quotient = product.signum() * (product.abs() / 256);
                let wrapped = (quotient + 32_768).rem_euclid(65_536) - 32_768;
                assert_eq!(i64::from(mul_q8_8(a, b)), wrapped, "{a} * {b}");
            }
        }
    }
}
