//! Battle Frontier opponent level (`GetFrontierEnemyMonLevel`,
//! `src/battle_tower.c:3247-3265`).
//!
//! Only the level pick is modelled. The caller supplies the level-mode byte and
//! the highest level in the player's party, so nothing here reads save state,
//! scans a party (`GetHighestLevelInPlayerParty`), builds opponent parties or
//! draws from an RNG. No caller is wired yet.

/// `FRONTIER_LVL_OPEN` (`include/constants/global.h:77`).
const OPEN_LEVEL_MODE: u8 = 1;
/// `FRONTIER_MAX_LEVEL_50` (`include/constants/battle_frontier.h:51`).
const LEVEL_50: u8 = 50;
/// `FRONTIER_MIN_LEVEL_OPEN` (`include/constants/battle_frontier.h:52`).
const OPEN_LEVEL_FLOOR: u8 = 60;

/// Returns the level Frontier opponents are built at.
///
/// `level_mode` is the raw level-mode byte. Only 1, Open Level, reads
/// `highest_party_level`: the result is that level raised to at least 60, with
/// no upper clamp. Every other byte returns 50, including 0 (Level 50), 2
/// (Battle Tent) and values upstream does not define.
#[must_use]
pub fn frontier_enemy_level(level_mode: u8, highest_party_level: u8) -> u8 {
    if level_mode == OPEN_LEVEL_MODE {
        highest_party_level.max(OPEN_LEVEL_FLOOR)
    } else {
        LEVEL_50
    }
}

#[cfg(test)]
mod tests {
    use super::frontier_enemy_level;

    #[test]
    fn every_mode_and_party_level_follows_the_open_level_split() {
        for mode in 0..=u8::MAX {
            for highest in 0..=u8::MAX {
                let expected = match (mode, highest) {
                    (1, 0..=59) => 60,
                    (1, _) => highest,
                    _ => 50,
                };
                assert_eq!(
                    frontier_enemy_level(mode, highest),
                    expected,
                    "mode {mode}, highest {highest}"
                );
            }
        }
    }

    #[test]
    fn open_level_raises_to_sixty_and_never_clamps_above() {
        let cases = [
            (0, 60),
            (59, 60),
            (60, 60),
            (61, 61),
            (100, 100),
            (255, 255),
        ];
        for (highest, expected) in cases {
            assert_eq!(
                frontier_enemy_level(1, highest),
                expected,
                "highest {highest}"
            );
        }
    }

    #[test]
    fn tent_mode_returns_fifty() {
        for highest in [0, 60, 100, 255] {
            assert_eq!(frontier_enemy_level(2, highest), 50, "highest {highest}");
        }
    }
}
