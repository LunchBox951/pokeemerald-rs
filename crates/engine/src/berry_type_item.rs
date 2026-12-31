//! The bag item a berry type turns into.
//!
//! Re-expresses `BerryTypeToItemId` (`src/berry.c:1161-1169`), which picking a
//! berry tree uses to choose what goes into the bag (`src/berry.c:1310`).

use assets::berries::{FIRST_BERRY_ITEM, LAST_BERRY_ITEM};
use assets::items::ItemId;

const LAST_BERRY_TYPE: u16 = LAST_BERRY_ITEM.index() - FIRST_BERRY_ITEM.index() + 1;

/// Returns the item for `berry_type`.
///
/// Types count up from 1 (Cheri Berry) to 43 (Enigma Berry) in item order.
/// Every other value, 0 included, gives the Cheri Berry. All 16 bits count, so
/// 258 is out of range rather than type 2.
#[must_use]
pub const fn berry_type_to_item(berry_type: u16) -> ItemId {
    match berry_type {
        1..=LAST_BERRY_TYPE => ItemId(FIRST_BERRY_ITEM.index() + berry_type - 1),
        _ => FIRST_BERRY_ITEM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_input_follows_the_interval_map() {
        for berry_type in 0..=u16::MAX {
            let item = match berry_type {
                1..=43 => 132 + berry_type,
                0 | 44..=u16::MAX => 133,
            };
            assert_eq!(
                berry_type_to_item(berry_type),
                ItemId(item),
                "berry type {berry_type}"
            );
        }
    }

    #[test]
    fn pinned_types_give_their_items() {
        for (berry_type, item) in [
            (0, 133),
            (1, 133),
            (2, 134),
            (42, 174),
            (43, 175),
            (44, 133),
            (255, 133),
            (256, 133),
            (258, 133),
            (65535, 133),
        ] {
            assert_eq!(
                berry_type_to_item(berry_type),
                ItemId(item),
                "berry type {berry_type}"
            );
        }
    }
}
