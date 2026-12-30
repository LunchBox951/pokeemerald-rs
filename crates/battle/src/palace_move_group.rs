//! Battle Palace move groups, upstream's `GetBattlePalaceMoveGroup`
//! (`pokeemerald/src/battle_gfx_sfx_util.c:296`-`:318`).

use assets::{MoveData, MoveTarget};

/// The group a move belongs to when a Battle Palace Pokémon picks its own move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PalaceMoveGroup {
    /// A [`MoveTarget::SELECTED`], [`MoveTarget::USER_OR_SELECTED`],
    /// [`MoveTarget::RANDOM`], [`MoveTarget::BOTH`] or
    /// [`MoveTarget::FOES_AND_ALLY`] move with base power, or a move of any
    /// power whose target is a combined or unnamed value.
    Attack,
    /// Exactly the [`MoveTarget::USER`] moves, damaging ones included.
    Defense,
    /// A [`MoveTarget::DEPENDS`] or [`MoveTarget::OPPONENTS_FIELD`] move of any
    /// power, or a zero-power move with one of the five targets that
    /// [`Self::Attack`] names.
    Support,
}

const GROUP_BY_TARGET_ALONE: [(MoveTarget, PalaceMoveGroup); 3] = [
    (MoveTarget::DEPENDS, PalaceMoveGroup::Support),
    (MoveTarget::USER, PalaceMoveGroup::Defense),
    (MoveTarget::OPPONENTS_FIELD, PalaceMoveGroup::Support),
];

const SUPPORT_WITHOUT_POWER: [MoveTarget; 5] = [
    MoveTarget::SELECTED,
    MoveTarget::USER_OR_SELECTED,
    MoveTarget::RANDOM,
    MoveTarget::BOTH,
    MoveTarget::FOES_AND_ALLY,
];

/// Classifies a move by its target and base power alone.
///
/// [`MoveData::target`] is compared as a whole value, never bit by bit.
#[must_use]
pub fn classify_palace_move(move_data: &MoveData) -> PalaceMoveGroup {
    let target = move_data.target;
    let powerless_support = move_data.power == 0 && SUPPORT_WITHOUT_POWER.contains(&target);
    GROUP_BY_TARGET_ALONE
        .iter()
        .find_map(|&(fixed, group)| (fixed == target).then_some(group))
        .unwrap_or(if powerless_support {
            PalaceMoveGroup::Support
        } else {
            PalaceMoveGroup::Attack
        })
}

#[cfg(test)]
mod tests {
    use super::PalaceMoveGroup::{Attack, Defense, Support};
    use super::*;
    use assets::{MoveEffect, MoveFlags, MoveId, MoveTable, MoveType};

    const POWERS: [u8; 3] = [0, 1, 255];

    /// Every named target with its expected group at each of [`POWERS`].
    const NAMED_TARGETS: [(MoveTarget, [PalaceMoveGroup; 3]); 8] = [
        (MoveTarget::SELECTED, [Support, Attack, Attack]),
        (MoveTarget::DEPENDS, [Support, Support, Support]),
        (MoveTarget::USER_OR_SELECTED, [Support, Attack, Attack]),
        (MoveTarget::RANDOM, [Support, Attack, Attack]),
        (MoveTarget::BOTH, [Support, Attack, Attack]),
        (MoveTarget::USER, [Defense, Defense, Defense]),
        (MoveTarget::FOES_AND_ALLY, [Support, Attack, Attack]),
        (MoveTarget::OPPONENTS_FIELD, [Support, Support, Support]),
    ];

    fn move_with(target: MoveTarget, power: u8) -> MoveData {
        let pound = *MoveTable::new()
            .get(MoveId::POUND)
            .expect("Pound is in the move table");
        MoveData {
            target,
            power,
            ..pound
        }
    }

    fn classify(target: MoveTarget, power: u8) -> PalaceMoveGroup {
        classify_palace_move(&move_with(target, power))
    }

    #[test]
    fn every_named_target_has_its_group_at_powers_0_1_and_255() {
        for (target, groups) in NAMED_TARGETS {
            for (power, group) in POWERS.into_iter().zip(groups) {
                assert_eq!(classify(target, power), group, "{target:?} power {power}");
            }
        }
    }

    #[test]
    fn a_damaging_user_target_move_is_defense() {
        assert_eq!(classify(MoveTarget::USER, 255), Defense);
    }

    #[test]
    fn a_damaging_depends_target_move_is_support() {
        assert_eq!(classify(MoveTarget::DEPENDS, 255), Support);
    }

    #[test]
    fn every_unnamed_or_combined_target_value_is_attack() {
        let unnamed = (0..=u8::MAX)
            .map(MoveTarget)
            .filter(|target| NAMED_TARGETS.iter().all(|(named, _)| named != target));
        for target in unnamed {
            for power in POWERS {
                assert_eq!(classify(target, power), Attack, "{target:?} power {power}");
            }
        }
    }

    #[test]
    fn only_target_and_power_decide_the_group() {
        for (target, _) in NAMED_TARGETS {
            for power in POWERS {
                let base = move_with(target, power);
                let altered = MoveData {
                    effect: MoveEffect(u8::MAX),
                    move_type: MoveType::Mystery,
                    accuracy: 0,
                    pp: 0,
                    secondary_effect_chance: u8::MAX,
                    priority: i8::MIN,
                    flags: MoveFlags(u8::MAX),
                    ..base
                };
                assert_eq!(
                    classify_palace_move(&altered),
                    classify_palace_move(&base),
                    "{target:?} power {power}"
                );
            }
        }
    }
}
