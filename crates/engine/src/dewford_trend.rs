//! The numbers behind a Dewford trend.
//!
//! Re-expresses `SeedTrendRng` (`src/dewford_trend.c:369-383`). Its callers
//! choose the phrase and the gaining flag themselves
//! (`src/dewford_trend.c:71-87,173-177`); neither passes through here.

use crate::rng::RandomSource;

/// How many values a candidate draw is reduced to.
const CANDIDATE_COUNT: u16 = 98;

/// The limit of each redraw in turn: a candidate above it is replaced.
const REROLL_LIMITS: [u16; 2] = [50, 80];

/// The least trendiness a trend can have.
const TRENDINESS_FLOOR: u16 = 30;

/// The values upstream's `SeedTrendRng` stores in a trend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrendSeed {
    /// The most trendiness the trend can reach, `30..=127`.
    pub max_trendiness: u8,
    /// The trend's starting trendiness, `30..=max_trendiness`.
    pub trendiness: u8,
    /// A random word saved with the trend (upstream's `rand`).
    pub random_word: u16,
}

/// Draws the numeric state of a new trend.
///
/// A candidate draw is reduced modulo 98. It is replaced by a second one if it
/// is above 50, and the second by a third if that is above 80; the third stands
/// whatever it is. The maximum is 30 plus the kept candidate, the starting
/// trendiness is 30 plus a further draw reduced to `0..=candidate`, and the
/// random word is one last draw, unreduced. In all, 3, 4 or 5 draws are
/// consumed.
#[must_use]
pub fn seed_trend_rng(rng: &mut impl RandomSource) -> TrendSeed {
    let mut candidate = rng.next_u16() % CANDIDATE_COUNT;
    for limit in REROLL_LIMITS {
        if candidate <= limit {
            break;
        }
        candidate = rng.next_u16() % CANDIDATE_COUNT;
    }
    let above_floor = rng.next_u16() % (candidate + 1);
    TrendSeed {
        max_trendiness: with_floor(candidate),
        trendiness: with_floor(above_floor),
        random_word: rng.next_u16(),
    }
}

/// Raises a residue below [`CANDIDATE_COUNT`] to the trendiness scale.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the sum is at most 127 for a residue below 98"
)]
const fn with_floor(residue: u16) -> u8 {
    (TRENDINESS_FLOOR + residue) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    const SENTINEL: u16 = 0xCAFE;

    struct Scripted {
        draws: Vec<u16>,
        taken: usize,
    }

    impl RandomSource for Scripted {
        fn next_u16(&mut self) -> u16 {
            let draw = *self
                .draws
                .get(self.taken)
                .expect("seeding drew more than the script allows");
            self.taken += 1;
            draw
        }
    }

    /// Seeds from `draws` and checks that every one of them, and nothing after
    /// them, was consumed.
    fn seed_consuming(draws: &[u16]) -> TrendSeed {
        let mut script = draws.to_vec();
        script.push(SENTINEL);
        let mut rng = Scripted {
            draws: script,
            taken: 0,
        };
        let seed = seed_trend_rng(&mut rng);
        assert_eq!(rng.taken, draws.len(), "draw count for {draws:?}");
        assert_eq!(rng.next_u16(), SENTINEL);
        seed
    }

    const fn seed(max_trendiness: u8, trendiness: u8, random_word: u16) -> TrendSeed {
        TrendSeed {
            max_trendiness,
            trendiness,
            random_word,
        }
    }

    #[test]
    fn strict_reroll_boundaries_give_three_four_or_five_draws() {
        assert_eq!(seed_consuming(&[50, 50, 0xABCD]), seed(80, 80, 0xABCD));
        assert_eq!(
            seed_consuming(&[51, 80, 80, 0x2345]),
            seed(110, 110, 0x2345)
        );
        assert_eq!(
            seed_consuming(&[51, 81, 97, 97, 0xBEEF]),
            seed(127, 127, 0xBEEF)
        );
    }

    #[test]
    fn every_candidate_draw_reduces_modulo_98() {
        assert_eq!(seed_consuming(&[148, 101, 0xFFFF]), seed(80, 80, 0xFFFF));
        assert_eq!(
            seed_consuming(&[149, 178, 161, 0x8001]),
            seed(110, 110, 0x8001)
        );
        assert_eq!(
            seed_consuming(&[149, 179, 195, 196, 0xFEDC]),
            seed(127, 30, 0xFEDC)
        );
        // 65535 % 98 is 71, so it rerolls; the second residue is 0.
        assert_eq!(
            seed_consuming(&[65535, 98, 65535, 0x8000]),
            seed(30, 30, 0x8000)
        );
    }

    #[test]
    fn trendiness_is_reduced_by_one_more_than_the_kept_candidate() {
        assert_eq!(seed_consuming(&[50, 51, 0x1234]), seed(80, 30, 0x1234));
        assert_eq!(seed_consuming(&[51, 80, 81, 0x3456]), seed(110, 30, 0x3456));
        assert_eq!(seed_consuming(&[0, 65535, 0]), seed(30, 30, 0));
    }

    #[test]
    fn the_third_candidate_is_kept_whatever_its_value() {
        for candidate in 0..98 {
            for draw in [0, candidate, candidate + 1, u16::MAX] {
                let result = seed_consuming(&[97, 97, candidate, draw, 7]);
                assert_eq!(u16::from(result.max_trendiness), 30 + candidate);
                assert_eq!(u16::from(result.trendiness), 30 + draw % (candidate + 1));
                assert_eq!(result.random_word, 7);
            }
        }
    }

    #[test]
    fn the_real_generator_is_advanced_three_times_from_seed_zero() {
        let mut rng = Rng::new(0);
        assert_eq!(seed_trend_rng(&mut rng), seed(30, 30, 21105));
        assert_eq!(rng.next_u16(), 12720);
    }
}
