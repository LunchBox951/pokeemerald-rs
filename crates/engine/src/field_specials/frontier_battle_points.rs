//! Battle Point balance arithmetic for the Battle Frontier.

/// The Battle Point balance cap (`MAX_BATTLE_FRONTIER_POINTS`,
/// `include/constants/battle_frontier.h:48`).
const MAX_BATTLE_POINTS: u16 = 9999;

/// Returns the balance after upstream's `TakeFrontierBattlePoints`
/// (`src/field_specials.c:2936-2942`) spends `amount`, which floors at zero.
///
/// Never fails. A balance already above the cap is only reduced, not clamped.
///
/// Not modelled: reading `VAR_0x8004`, the save write and the special binding.
#[must_use]
pub const fn take_frontier_battle_points(balance: u16, amount: u16) -> u16 {
    balance.saturating_sub(amount)
}

/// Returns the balance after upstream's `GiveFrontierBattlePoints`
/// (`src/field_specials.c:2944-2950`) awards `amount`, capped at 9999.
///
/// Never fails. A balance already above the cap is lowered to it, even when
/// `amount` is zero.
///
/// Not modelled: reading `VAR_0x8004`, the save write and the special binding.
#[must_use]
pub const fn give_frontier_battle_points(balance: u16, amount: u16) -> u16 {
    // A sum past `u16::MAX` is also past the cap, so overflow takes the cap arm.
    match balance.checked_add(amount) {
        Some(sum) if sum <= MAX_BATTLE_POINTS => sum,
        _ => MAX_BATTLE_POINTS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn giving_adds_below_the_cap() {
        assert_eq!(give_frontier_battle_points(0, 0), 0);
        assert_eq!(give_frontier_battle_points(9998, 1), 9999);
        assert_eq!(give_frontier_battle_points(100, 50), 150);
    }

    #[test]
    fn giving_caps_at_9999() {
        assert_eq!(give_frontier_battle_points(9999, 1), 9999);
        assert_eq!(give_frontier_battle_points(9999, 65535), 9999);
    }

    #[test]
    fn giving_does_not_wrap_the_sixteen_bit_field() {
        assert_eq!(give_frontier_battle_points(65535, 65535), 9999);
        assert_eq!(give_frontier_battle_points(1, 65535), 9999);
    }

    #[test]
    fn giving_zero_lowers_a_raw_balance_to_the_cap() {
        assert_eq!(give_frontier_battle_points(65535, 0), 9999);
    }

    #[test]
    fn taking_subtracts_down_to_the_balance() {
        assert_eq!(take_frontier_battle_points(100, 0), 100);
        assert_eq!(take_frontier_battle_points(100, 99), 1);
        assert_eq!(take_frontier_battle_points(100, 100), 0);
    }

    #[test]
    fn taking_more_than_the_balance_floors_at_zero() {
        assert_eq!(take_frontier_battle_points(100, 101), 0);
        assert_eq!(take_frontier_battle_points(0, 65535), 0);
    }

    #[test]
    fn taking_does_not_clamp_a_balance_above_the_cap() {
        assert_eq!(take_frontier_battle_points(65535, 0), 65535);
        assert_eq!(take_frontier_battle_points(65535, 1), 65534);
    }
}
