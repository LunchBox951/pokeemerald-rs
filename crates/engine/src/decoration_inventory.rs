//! The order of one decoration category's inventory slots.
//!
//! Re-expresses `CondenseDecorationsInCategory`
//! (`src/decoration_inventory.c:114-132`). An empty slot holds
//! [`DecorationId::NONE`], and no random number is drawn.

use assets::decorations::DecorationId;

/// Sorts the owned decorations in `slots` by ascending [`DecorationId`] and
/// moves every empty slot after them.
///
/// `slots` is the whole of one category's inventory. Duplicates are kept.
pub fn condense_decorations_in_category(slots: &mut [DecorationId]) {
    slots.sort_unstable_by_key(|&id| (id == DecorationId::NONE, id));
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: DecorationId = DecorationId::NONE;
    const SMALL: DecorationId = DecorationId::SMALL_DESK;
    const HEAVY: DecorationId = DecorationId::HEAVY_DESK;
    const RAGGED: DecorationId = DecorationId::RAGGED_DESK;
    const BRICK: DecorationId = DecorationId::BRICK_DESK;

    fn assert_condenses<const N: usize>(
        mut slots: [DecorationId; N],
        expected: [DecorationId; N],
    ) {
        condense_decorations_in_category(&mut slots);
        assert_eq!(slots, expected);
        condense_decorations_in_category(&mut slots);
        assert_eq!(slots, expected);
    }

    #[test]
    fn an_empty_slice_stays_empty() {
        assert_condenses([], []);
    }

    #[test]
    fn all_empty_slots_stay_empty() {
        assert_condenses([NONE; 4], [NONE; 4]);
    }

    #[test]
    fn a_full_slice_is_sorted_by_ascending_id() {
        assert_condenses([RAGGED, SMALL, BRICK, HEAVY], [SMALL, HEAVY, RAGGED, BRICK]);
    }

    #[test]
    fn scattered_holes_move_to_the_end() {
        assert_condenses(
            [NONE, HEAVY, NONE, SMALL, NONE, BRICK],
            [SMALL, HEAVY, BRICK, NONE, NONE, NONE],
        );
    }

    #[test]
    fn a_single_owned_decoration_in_the_last_slot_moves_to_the_first() {
        assert_condenses([NONE, NONE, BRICK], [BRICK, NONE, NONE]);
    }

    #[test]
    fn descending_ids_are_reversed() {
        assert_condenses([BRICK, RAGGED, HEAVY, SMALL], [SMALL, HEAVY, RAGGED, BRICK]);
    }

    #[test]
    fn duplicates_are_all_kept() {
        assert_condenses(
            [HEAVY, NONE, SMALL, HEAVY, NONE, SMALL, HEAVY],
            [SMALL, SMALL, HEAVY, HEAVY, HEAVY, NONE, NONE],
        );
    }

    #[test]
    fn already_condensed_slots_are_unchanged() {
        let condensed = [SMALL, HEAVY, HEAVY, BRICK, NONE, NONE];
        assert_condenses(condensed, condensed);
    }
}
