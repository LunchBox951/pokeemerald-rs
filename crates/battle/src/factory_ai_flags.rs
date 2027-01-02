//! Battle Factory trainer-AI selection (upstream
//! `GetAiScriptsInBattleFactory`, `src/battle_factory.c`).
//!
//! Factory opponents gain AI scripts as the saved win streak grows. The
//! decision is pure and draws no random number; the caller decodes the save
//! data and the opponent's identity.

use assets::AiFlags;

/// Battles in one Factory challenge (`FRONTIER_STAGES_PER_CHALLENGE`).
const STAGES_PER_CHALLENGE: u16 = 7;

/// The trainer-AI flags for a Battle Factory opponent.
///
/// `is_tent` is whether the level mode is the Battle Tent, which enables no
/// flags, even against the Frontier Brain. Otherwise the Frontier Brain
/// always gets the bad-move, faint and viability checks, and any other
/// trainer gains them by challenge number, which is `saved_win_streak / 7`:
/// none below challenge 2, the bad-move check alone below challenge 4, then
/// all three.
///
/// The double-battle flag the upstream caller adds afterwards is not included.
#[must_use]
pub fn select_factory_ai_flags(
    is_tent: bool,
    saved_win_streak: u16,
    opponent_is_frontier_brain: bool,
) -> AiFlags {
    if is_tent {
        return AiFlags::NONE;
    }
    let all_three = AiFlags::CHECK_BAD_MOVE | AiFlags::TRY_TO_FAINT | AiFlags::CHECK_VIABILITY;
    if opponent_is_frontier_brain {
        return all_three;
    }
    match saved_win_streak / STAGES_PER_CHALLENGE {
        0 | 1 => AiFlags::NONE,
        2 | 3 => AiFlags::CHECK_BAD_MOVE,
        _ => all_three,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(first streak, last streak, flag bits)` for an ordinary trainer outside
    /// the Tent, written from the upstream thresholds rather than derived from
    /// the challenge division.
    const ORDINARY_INTERVALS: [(u16, u16, u32); 3] = [(0, 13, 0), (14, 27, 1), (28, 65535, 7)];

    /// The bad-move, faint and viability bits together.
    const ALL_THREE: u32 = 7;

    #[test]
    fn every_streak_matches_the_interval_table() {
        let mut next_streak: u32 = 0;
        for (first, last, ordinary) in ORDINARY_INTERVALS {
            assert_eq!(
                u32::from(first),
                next_streak,
                "the table must be contiguous"
            );
            for streak in first..=last {
                for (is_tent, is_brain, expected) in [
                    (false, false, ordinary),
                    (false, true, ALL_THREE),
                    (true, false, 0),
                    (true, true, 0),
                ] {
                    assert_eq!(
                        select_factory_ai_flags(is_tent, streak, is_brain),
                        AiFlags(expected),
                        "tent {is_tent}, streak {streak}, brain {is_brain}"
                    );
                }
            }
            next_streak = u32::from(last) + 1;
        }
        assert_eq!(next_streak, 1 << 16, "the table must cover every streak");
    }

    #[test]
    fn ordinary_trainers_change_flags_at_the_challenge_boundaries() {
        let all_three = AiFlags::CHECK_BAD_MOVE | AiFlags::TRY_TO_FAINT | AiFlags::CHECK_VIABILITY;
        for (streak, expected) in [
            (0, AiFlags::NONE),
            (13, AiFlags::NONE),
            (14, AiFlags::CHECK_BAD_MOVE),
            (27, AiFlags::CHECK_BAD_MOVE),
            (28, all_three),
            (65535, all_three),
        ] {
            assert_eq!(
                select_factory_ai_flags(false, streak, false),
                expected,
                "streak {streak}"
            );
            assert_eq!(
                select_factory_ai_flags(false, streak, true),
                all_three,
                "Frontier Brain, streak {streak}"
            );
        }
    }

    #[test]
    fn the_tent_overrides_the_frontier_brain() {
        for streak in [0, 13, 14, 27, 28, 65535] {
            assert_eq!(
                select_factory_ai_flags(true, streak, true),
                AiFlags::NONE,
                "streak {streak}"
            );
        }
    }
}
