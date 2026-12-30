//! Battle Pike status-room type immunity.
//!
//! Re-expresses `DoesTypePreventStatus` (`src/battle_pike.c:841-869`), the
//! species type check a Pike status room makes against the status it chose. The
//! rule is the Pike's own, not move status immunity: Electric blocks paralysis
//! here.

use assets::Type;

const BURN: u32 = 0x10;
const FREEZE: u32 = 0x20;
const PARALYSIS: u32 = 0x40;
const TOXIC_POISON: u32 = 0x80;

/// Whether a species' types keep a Pike status room from giving it `status`.
///
/// `types` is the species' base pair ([`assets::BaseStats::types`]), and either
/// slot can block. `status` is the raw status word, matched whole: anything but
/// exactly burn, freeze, paralysis or toxic poison is never blocked, including
/// sleep, ordinary poison, zero and combined words.
///
/// Reads no battle state and draws no random number.
#[must_use]
pub fn does_type_prevent_status(types: [Type; 2], status: u32) -> bool {
    let blockers: &[Type] = match status {
        TOXIC_POISON => &[Type::Steel, Type::Poison],
        FREEZE => &[Type::Ice],
        PARALYSIS => &[Type::Ground, Type::Electric],
        BURN => &[Type::Fire],
        _ => &[],
    };
    types.iter().any(|slot| blockers.contains(slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_type_pair() -> impl Iterator<Item = [Type; 2]> {
        Type::ALL
            .into_iter()
            .flat_map(|first| Type::ALL.into_iter().map(move |second| [first, second]))
    }

    /// Walks every ordered pair, so each blocker is seen in both slots.
    fn assert_blocked_exactly_by(status: u32, blockers: &[Type]) {
        for types in every_type_pair() {
            let expected = blockers.contains(&types[0]) || blockers.contains(&types[1]);
            assert_eq!(
                does_type_prevent_status(types, status),
                expected,
                "types {types:?}, status {status:#x}"
            );
        }
    }

    #[test]
    fn toxic_poison_is_blocked_by_steel_or_poison() {
        assert_blocked_exactly_by(0x80, &[Type::Steel, Type::Poison]);
    }

    #[test]
    fn freeze_is_blocked_by_ice() {
        assert_blocked_exactly_by(0x20, &[Type::Ice]);
    }

    #[test]
    fn paralysis_is_blocked_by_ground_or_electric() {
        assert_blocked_exactly_by(0x40, &[Type::Ground, Type::Electric]);
    }

    #[test]
    fn burn_is_blocked_by_fire() {
        assert_blocked_exactly_by(0x10, &[Type::Fire]);
    }

    #[test]
    fn electric_and_ground_each_block_paralysis() {
        assert!(does_type_prevent_status(
            [Type::Electric, Type::Electric],
            0x40
        ));
        assert!(does_type_prevent_status([Type::Ground, Type::Ground], 0x40));
    }

    #[test]
    fn no_type_blocks_sleep() {
        assert_blocked_exactly_by(0x07, &[]);
    }

    #[test]
    fn steel_and_poison_do_not_block_ordinary_poison() {
        assert!(!does_type_prevent_status([Type::Steel, Type::Steel], 0x08));
        assert!(!does_type_prevent_status(
            [Type::Poison, Type::Poison],
            0x08
        ));
    }

    #[test]
    fn status_word_is_matched_whole() {
        for status in [0, 0x08, 0x90, 0x180, u32::MAX] {
            assert_blocked_exactly_by(status, &[]);
        }
    }
}
