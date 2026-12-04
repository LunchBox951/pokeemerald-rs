//! The Battle Palace prize-item pools: the two ordered item lists the
//! Palace's end-of-challenge prize is drawn from.
//!
//! Source: `sBattlePalaceEarlyPrizes` and `sBattlePalaceLatePrizes`
//! (`src/battle_palace.c:43-64`). `SetRandomPalacePrize` (`:189-197`) draws
//! from the late pool when the win streak is above 41 and from the early pool
//! otherwise.
//!
//! Data only: that streak test, the random draw, the award into the bag and
//! the saved prize are not ported here. The nature tables live in
//! [`crate::battle_palace`].

use crate::items::ItemId;

/// The number of items in the early-streak pool.
pub const BATTLE_PALACE_EARLY_PRIZE_COUNT: usize = 6;

/// The number of items in the late-streak pool.
pub const BATTLE_PALACE_LATE_PRIZE_COUNT: usize = 9;

/// `sBattlePalaceEarlyPrizes` (`src/battle_palace.c:43-51`), in upstream
/// order. The order is not sorted by item id: Calcium precedes Carbos.
pub const BATTLE_PALACE_EARLY_PRIZES: [ItemId; BATTLE_PALACE_EARLY_PRIZE_COUNT] = [
    ItemId::HP_UP,
    ItemId::PROTEIN,
    ItemId::IRON,
    ItemId::CALCIUM,
    ItemId::CARBOS,
    ItemId::ZINC,
];

/// `sBattlePalaceLatePrizes` (`src/battle_palace.c:53-64`), in upstream order.
/// The order is not sorted by item id: Leftovers precedes Mental Herb.
pub const BATTLE_PALACE_LATE_PRIZES: [ItemId; BATTLE_PALACE_LATE_PRIZE_COUNT] = [
    ItemId::BRIGHT_POWDER,
    ItemId::WHITE_HERB,
    ItemId::QUICK_CLAW,
    ItemId::LEFTOVERS,
    ItemId::MENTAL_HERB,
    ItemId::KINGS_ROCK,
    ItemId::FOCUS_BAND,
    ItemId::SCOPE_LENS,
    ItemId::CHOICE_BAND,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::ItemTable;

    /// The early pool as raw `ITEM_*` values from `include/constants/items.h`,
    /// read independently of the table: HP Up 63, Protein 64, Iron 65,
    /// Calcium 67, Carbos 66, Zinc 70.
    const EARLY_EXPECTED: [u16; 6] = [63, 64, 65, 67, 66, 70];

    /// The late pool as raw `ITEM_*` values: Bright Powder 179, White Herb
    /// 180, Quick Claw 183, Leftovers 200, Mental Herb 185, King's Rock 187,
    /// Focus Band 196, Scope Lens 198, Choice Band 186.
    const LATE_EXPECTED: [u16; 9] = [179, 180, 183, 200, 185, 187, 196, 198, 186];

    #[test]
    fn the_early_pool_is_pinned_slot_by_slot() {
        assert_eq!(BATTLE_PALACE_EARLY_PRIZES.len(), 6);
        assert_eq!(BATTLE_PALACE_EARLY_PRIZE_COUNT, 6);
        let raw = BATTLE_PALACE_EARLY_PRIZES.map(ItemId::index);
        assert_eq!(raw, EARLY_EXPECTED);
    }

    #[test]
    fn the_late_pool_is_pinned_slot_by_slot() {
        assert_eq!(BATTLE_PALACE_LATE_PRIZES.len(), 9);
        assert_eq!(BATTLE_PALACE_LATE_PRIZE_COUNT, 9);
        let raw = BATTLE_PALACE_LATE_PRIZES.map(ItemId::index);
        assert_eq!(raw, LATE_EXPECTED);
    }

    #[test]
    fn the_pools_keep_upstream_order_rather_than_id_order() {
        assert!(!BATTLE_PALACE_EARLY_PRIZES.is_sorted());
        assert!(!BATTLE_PALACE_LATE_PRIZES.is_sorted());
    }

    #[test]
    fn the_pools_share_no_item_and_repeat_none() {
        for (slot, item) in BATTLE_PALACE_EARLY_PRIZES.iter().enumerate() {
            assert!(!BATTLE_PALACE_LATE_PRIZES.contains(item), "{item:?}");
            assert!(
                !BATTLE_PALACE_EARLY_PRIZES[slot + 1..].contains(item),
                "{item:?} repeats in the early pool"
            );
        }
        for (slot, item) in BATTLE_PALACE_LATE_PRIZES.iter().enumerate() {
            assert!(
                !BATTLE_PALACE_LATE_PRIZES[slot + 1..].contains(item),
                "{item:?} repeats in the late pool"
            );
        }
    }

    #[test]
    fn every_prize_resolves_through_the_item_table() {
        let items = ItemTable::new();
        for &item in BATTLE_PALACE_EARLY_PRIZES
            .iter()
            .chain(&BATTLE_PALACE_LATE_PRIZES)
        {
            assert_ne!(item, ItemId::NONE);
            let data = items
                .get(item)
                .unwrap_or_else(|error| panic!("{item:?}: {error}"));
            assert_eq!(data.item_id, item, "{item:?} resolves to another row");
        }
    }

    #[test]
    fn the_pools_match_the_battle_arena_pools() {
        use crate::battle_arena_prizes::{prize_items, ArenaPrizePool};
        // Upstream spells the Arena and Palace lists with the same items.
        assert_eq!(
            BATTLE_PALACE_EARLY_PRIZES,
            prize_items(ArenaPrizePool::ShortStreak)
        );
        assert_eq!(
            BATTLE_PALACE_LATE_PRIZES,
            prize_items(ArenaPrizePool::LongStreak)
        );
    }
}
