//! The total and best-stat selection inside the field-script special
//! `BufferVarsForIVRater` (`src/field_specials.c:1969-2006`). The special reads
//! the party slot in `VAR_0x8004` and writes `VAR_0x8005` to `VAR_0x8007`;
//! reading the IVs and writing those variables belong to callers.

use std::cmp::Ordering;

use crate::rng::RandomSource;

/// A stat id as upstream numbers it for the IV rater, the `STAT_*` values of
/// `include/constants/pokemon.h:75-80`.
///
/// The discriminants are what `BufferVarsForIVRater` leaves in `VAR_0x8006` and
/// what `BattleFrontier_Lounge1`'s script compares it against, so they must not
/// be renumbered. The declaration order is the order the rater scans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum IvStat {
    /// `STAT_HP`.
    Hp = 0,
    /// `STAT_ATK`.
    Attack = 1,
    /// `STAT_DEF`.
    Defense = 2,
    /// `STAT_SPEED`.
    Speed = 3,
    /// `STAT_SPATK`.
    SpecialAttack = 4,
    /// `STAT_SPDEF`.
    SpecialDefense = 5,
}

/// What `BufferVarsForIVRater` buffers: the IV total and the chosen stat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IvRating {
    /// The sum of the six IVs (`VAR_0x8005`).
    pub total: u16,
    /// The chosen stat (`VAR_0x8006`).
    pub stat: IvStat,
    /// The chosen stat's IV (`VAR_0x8007`).
    pub iv: u8,
}

/// The total and best-stat selection inside upstream's `BufferVarsForIVRater`
/// (`src/field_specials.c:1969-2006`), a field-script special that
/// `BattleFrontier_Lounge1` runs with `special`.
///
/// `ivs` holds the six IVs in `STAT_*` order: HP, Attack, Defense, Speed,
/// Special Attack, Special Defense. The scan starts with HP and visits the other
/// five in that order. A strictly higher IV than the current pick's replaces it
/// without a draw. An IV equal to the pick's spends one draw from `rng` and
/// replaces the pick only when the draw's low bit is set. A lower IV is skipped
/// without a draw. So the call spends between zero and five draws, one per tie
/// with the pick as it stands at that point, in scan order.
///
/// Not modelled, left to callers: reading `gPlayerParty[VAR_0x8004]`'s IVs with
/// `GetMonData`, writing the three results to `VAR_0x8005` to `VAR_0x8007`, and
/// the script's branching on them and the dialogue bands.
#[must_use]
pub fn rate_ivs(ivs: [u8; 6], rng: &mut impl RandomSource) -> IvRating {
    const STATS: [IvStat; 6] = [
        IvStat::Hp,
        IvStat::Attack,
        IvStat::Defense,
        IvStat::Speed,
        IvStat::SpecialAttack,
        IvStat::SpecialDefense,
    ];
    let total = ivs.iter().map(|&iv| u16::from(iv)).sum();
    let mut pick = 0;
    for (index, &iv) in ivs.iter().enumerate().skip(1) {
        let replaces = match ivs[pick].cmp(&iv) {
            Ordering::Less => true,
            Ordering::Equal => rng.next_u16() & 1 != 0,
            Ordering::Greater => false,
        };
        if replaces {
            pick = index;
        }
    }
    IvRating {
        total,
        stat: STATS[pick],
        iv: ivs[pick],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    /// Replays fixed draws and counts how many were taken.
    struct Scripted {
        draws: Vec<u16>,
        taken: usize,
    }

    impl Scripted {
        fn new(draws: &[u16]) -> Self {
            Self {
                draws: draws.to_vec(),
                taken: 0,
            }
        }
    }

    impl RandomSource for Scripted {
        fn next_u16(&mut self) -> u16 {
            let draw = self.draws[self.taken];
            self.taken += 1;
            draw
        }
    }

    fn rate(ivs: [u8; 6], draws: &[u16]) -> (IvRating, usize) {
        let mut rng = Scripted::new(draws);
        let rating = rate_ivs(ivs, &mut rng);
        (rating, rng.taken)
    }

    #[test]
    fn stat_ids_match_the_upstream_constants() {
        let ids = [
            (IvStat::Hp, 0),
            (IvStat::Attack, 1),
            (IvStat::Defense, 2),
            (IvStat::Speed, 3),
            (IvStat::SpecialAttack, 4),
            (IvStat::SpecialDefense, 5),
        ];
        for (stat, id) in ids {
            assert_eq!(stat as u8, id, "{stat:?}");
        }
    }

    #[test]
    fn strictly_ascending_ivs_pick_the_last_stat_without_a_draw() {
        let (rating, taken) = rate([1, 2, 3, 4, 5, 6], &[]);
        assert_eq!(
            rating,
            IvRating {
                total: 21,
                stat: IvStat::SpecialDefense,
                iv: 6
            }
        );
        assert_eq!(taken, 0);
    }

    #[test]
    fn a_unique_leading_hp_iv_is_kept_without_a_draw() {
        let (rating, taken) = rate([31, 0, 0, 0, 0, 0], &[]);
        assert_eq!(
            rating,
            IvRating {
                total: 31,
                stat: IvStat::Hp,
                iv: 31
            }
        );
        assert_eq!(taken, 0);
    }

    #[test]
    fn six_perfect_ivs_spend_five_draws_and_even_draws_keep_hp() {
        let (rating, taken) = rate([31; 6], &[0, 2, 4, 6, 0xFFFE]);
        assert_eq!(
            rating,
            IvRating {
                total: 186,
                stat: IvStat::Hp,
                iv: 31
            }
        );
        assert_eq!(taken, 5);
    }

    #[test]
    fn six_perfect_ivs_with_odd_draws_end_on_special_defense() {
        let (rating, taken) = rate([31; 6], &[1, 3, 5, 7, 0xFFFF]);
        assert_eq!(
            rating,
            IvRating {
                total: 186,
                stat: IvStat::SpecialDefense,
                iv: 31
            }
        );
        assert_eq!(taken, 5);
    }

    #[test]
    fn a_tie_draw_decides_on_its_low_bit_alone() {
        // 0x0002 and 0xFFFE are even despite high bits; 0x8001 is odd.
        assert_eq!(rate([9, 9, 0, 0, 0, 0], &[0xFFFE]).0.stat, IvStat::Hp);
        assert_eq!(rate([9, 9, 0, 0, 0, 0], &[0x0002]).0.stat, IvStat::Hp);
        assert_eq!(rate([9, 9, 0, 0, 0, 0], &[0x8001]).0.stat, IvStat::Attack);
    }

    #[test]
    fn alternating_perfect_ivs_spend_two_draws() {
        let ivs = [31, 0, 31, 0, 31, 0];
        let cases = [
            ([0, 0], IvStat::Hp),
            ([1, 0], IvStat::Defense),
            ([0, 1], IvStat::SpecialAttack),
            ([1, 1], IvStat::SpecialAttack),
        ];
        for (draws, stat) in cases {
            let (rating, taken) = rate(ivs, &draws);
            assert_eq!(rating.total, 93, "{draws:?}");
            assert_eq!(rating.stat, stat, "{draws:?}");
            assert_eq!(rating.iv, 31, "{draws:?}");
            assert_eq!(taken, 2, "{draws:?}");
        }
    }

    #[test]
    fn ties_are_judged_against_the_current_pick_not_the_first_stat() {
        // Attack strictly beats HP with no draw; Defense then ties Attack.
        let (rating, taken) = rate([3, 5, 5, 0, 0, 0], &[0]);
        assert_eq!((rating.stat, rating.iv, taken), (IvStat::Attack, 5, 1));
        let (rating, taken) = rate([3, 5, 5, 0, 0, 0], &[1]);
        assert_eq!((rating.stat, rating.iv, taken), (IvStat::Defense, 5, 1));
    }

    #[test]
    fn a_lower_iv_never_draws_and_a_later_higher_iv_still_wins() {
        let (rating, taken) = rate([5, 4, 3, 2, 1, 6], &[]);
        assert_eq!(
            rating,
            IvRating {
                total: 21,
                stat: IvStat::SpecialDefense,
                iv: 6
            }
        );
        assert_eq!(taken, 0);
    }

    #[test]
    fn all_zero_ivs_still_tie_five_times() {
        let (rating, taken) = rate([0; 6], &[1, 0, 0, 0, 0]);
        assert_eq!(
            rating,
            IvRating {
                total: 0,
                stat: IvStat::Attack,
                iv: 0
            }
        );
        assert_eq!(taken, 5);
    }

    #[test]
    fn the_real_generator_advances_once_per_tie() {
        let mut rng = Rng::new(0x1234);
        let mut expected = Rng::new(0x1234);
        let _ = rate_ivs([31, 0, 31, 0, 31, 0], &mut rng);
        expected.next_u16();
        expected.next_u16();
        assert_eq!(rng.state(), expected.state());
    }
}
