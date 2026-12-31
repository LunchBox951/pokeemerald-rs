//! Battle Palace opponent selection (`GetBattlePalaceTarget`,
//! `src/battle_gfx_sfx_util.c:320-358`).
//!
//! The caller resolves the opposing battlers and reads their HP, so selection
//! needs no battle state and runs no double battle.

use assets::{battle_palace_move_target, PalaceTarget};

use crate::damage::BattleRng;
use crate::nature::Nature;

const SIDE_BIT: u8 = 1;
const RANDOM_FLANK_BIT: u16 = 2;
const TARGET_SHIFT: u32 = 8;

/// One opposing battler in a double battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PalaceOpponent {
    /// The battler ID resolved for this opposing position.
    pub battler_id: u8,
    /// That battler's current HP; zero is a legal value.
    pub hp: u16,
}

/// Selects the battler a Palace battler targets, returning its ID in the high
/// byte and zero in the low byte.
///
/// `double_opponents` is `None` in a single battle. In a double battle it holds
/// the battlers at the opposing left and right positions, in that order, and
/// `personality` (the active battler's) picks the preference.
///
/// Exactly one `rng` draw is consumed in a double battle when the two HP values
/// are equal, whatever the nature, or when the nature prefers a random target.
/// Every other path consumes none.
///
/// A preference for the stronger or weaker opponent returns that opponent's
/// `battler_id`. A random choice ignores both IDs and builds one from the side
/// opposite `active_battler` and bit 1 of the draw.
///
/// # Panics
///
/// Never in practice: every [`Nature`] ID is a row of the Palace target table.
#[must_use]
pub fn select_palace_target(
    active_battler: u8,
    personality: u32,
    double_opponents: Option<[PalaceOpponent; 2]>,
    rng: &mut impl BattleRng,
) -> u16 {
    let Some([left, right]) = double_opponents else {
        return u16::from(active_battler ^ SIDE_BIT) << TARGET_SHIFT;
    };

    if left.hp == right.hp {
        return random_target(active_battler, rng);
    }

    let nature = Nature::from_personality(personality);
    let preference =
        battle_palace_move_target(nature.id()).expect("Nature IDs index the Palace target table");
    let (stronger, weaker) = if left.hp > right.hp {
        (left, right)
    } else {
        (right, left)
    };
    let chosen = match preference {
        PalaceTarget::Stronger => stronger,
        PalaceTarget::Weaker => weaker,
        PalaceTarget::Random => return random_target(active_battler, rng),
    };
    u16::from(chosen.battler_id) << TARGET_SHIFT
}

fn random_target(active_battler: u8, rng: &mut impl BattleRng) -> u16 {
    let opposing_side = u16::from((active_battler & SIDE_BIT) ^ SIDE_BIT);
    let flank = rng.next_u16() & RANDOM_FLANK_BIT;
    (opposing_side + flank) << TARGET_SHIFT
}

#[cfg(test)]
mod tests {
    use super::{select_palace_target, PalaceOpponent};
    use crate::script_rng::SequenceRng;

    const HARDY_PREFERS_STRONGER: u32 = 0;
    const BRAVE_PREFERS_WEAKER: u32 = 2;
    const DOCILE_PREFERS_RANDOM: u32 = 6;
    const PREFERENCES: [u32; 3] = [
        HARDY_PREFERS_STRONGER,
        BRAVE_PREFERS_WEAKER,
        DOCILE_PREFERS_RANDOM,
    ];

    /// Opposing IDs deliberately ordered unlike the usual left/right mapping.
    fn swapped_opponent_ids(active_battler: u8) -> [u8; 2] {
        match active_battler {
            0 | 2 => [3, 1],
            _ => [2, 0],
        }
    }

    fn opponents(active_battler: u8, hp: [u16; 2]) -> [PalaceOpponent; 2] {
        let [left, right] = swapped_opponent_ids(active_battler);
        [
            PalaceOpponent {
                battler_id: left,
                hp: hp[0],
            },
            PalaceOpponent {
                battler_id: right,
                hp: hp[1],
            },
        ]
    }

    fn select_without_draws(
        active_battler: u8,
        personality: u32,
        double_opponents: Option<[PalaceOpponent; 2]>,
    ) -> u16 {
        let mut rng = SequenceRng::new([]);
        let target = select_palace_target(active_battler, personality, double_opponents, &mut rng);
        assert_eq!(rng.draws(), 0);
        target
    }

    fn select_with_one_draw(active_battler: u8, personality: u32, hp: [u16; 2], draw: u16) -> u16 {
        let mut rng = SequenceRng::new([draw]);
        let double_opponents = Some(opponents(active_battler, hp));
        let target = select_palace_target(active_battler, personality, double_opponents, &mut rng);
        rng.assert_exhausted();
        target
    }

    #[test]
    fn single_battle_flips_the_active_battler_id_without_drawing() {
        for personality in [0, 2, 6, u32::MAX] {
            for (active, expected) in [(0, 0x0100), (1, 0x0000), (2, 0x0300), (3, 0x0200)] {
                assert_eq!(select_without_draws(active, personality, None), expected);
            }
        }
    }

    #[test]
    fn unequal_hp_follows_the_stronger_or_weaker_preference_without_drawing() {
        // Active ID, left and right HP, Stronger result, Weaker result.
        let cases = [
            (0, [200, 100], 0x0300, 0x0100),
            (0, [100, 200], 0x0100, 0x0300),
            (2, [200, 100], 0x0300, 0x0100),
            (2, [100, 200], 0x0100, 0x0300),
            (1, [200, 100], 0x0200, 0x0000),
            (1, [100, 200], 0x0000, 0x0200),
            (3, [200, 100], 0x0200, 0x0000),
            (3, [100, 200], 0x0000, 0x0200),
            (0, [u16::MAX, 0], 0x0300, 0x0100),
            (0, [0, u16::MAX], 0x0100, 0x0300),
        ];
        for (active, hp, stronger, weaker) in cases {
            for (personality, expected) in [
                (HARDY_PREFERS_STRONGER, stronger),
                (BRAVE_PREFERS_WEAKER, weaker),
            ] {
                let double_opponents = Some(opponents(active, hp));
                assert_eq!(
                    select_without_draws(active, personality, double_opponents),
                    expected,
                    "active {active}, personality {personality}, hp {hp:?}"
                );
            }
        }
    }

    /// Active ID, draw, expected packed target.
    const RANDOM_TARGETS: [(u8, u16, u16); 24] = [
        (0, 0, 0x0100),
        (0, 1, 0x0100),
        (0, 2, 0x0300),
        (0, 3, 0x0300),
        (1, 0, 0x0000),
        (1, 1, 0x0000),
        (1, 2, 0x0200),
        (1, 3, 0x0200),
        (2, 0, 0x0100),
        (2, 1, 0x0100),
        (2, 2, 0x0300),
        (2, 3, 0x0300),
        (3, 0, 0x0000),
        (3, 1, 0x0000),
        (3, 2, 0x0200),
        (3, 3, 0x0200),
        (0, 0xfffc, 0x0100),
        (0, 0xfffd, 0x0100),
        (0, 0xfffe, 0x0300),
        (0, 0xffff, 0x0300),
        (1, 0xfffc, 0x0000),
        (1, 0xfffd, 0x0000),
        (1, 0xfffe, 0x0200),
        (1, 0xffff, 0x0200),
    ];

    #[test]
    fn equal_hp_draws_once_under_every_preference() {
        for personality in PREFERENCES {
            for hp in [[99, 99], [0, 0]] {
                for (active, draw, expected) in RANDOM_TARGETS {
                    assert_eq!(
                        select_with_one_draw(active, personality, hp, draw),
                        expected,
                        "active {active}, personality {personality}, hp {hp:?}, draw {draw}"
                    );
                }
            }
        }
    }

    #[test]
    fn unequal_hp_with_the_random_preference_draws_once() {
        for hp in [[200, 100], [100, 200], [u16::MAX, 0], [0, u16::MAX]] {
            for (active, draw, expected) in RANDOM_TARGETS {
                assert_eq!(
                    select_with_one_draw(active, DOCILE_PREFERS_RANDOM, hp, draw),
                    expected,
                    "active {active}, hp {hp:?}, draw {draw}"
                );
            }
        }
    }

    #[test]
    fn preference_comes_from_the_personality_modulo_the_nature_count() {
        let double_opponents = Some(opponents(0, [200, 100]));
        assert_eq!(select_without_draws(0, 25, double_opponents), 0x0300);
        assert_eq!(select_without_draws(0, 27, double_opponents), 0x0100);
        assert_eq!(select_with_one_draw(0, 31, [200, 100], 2), 0x0300);
    }
}
