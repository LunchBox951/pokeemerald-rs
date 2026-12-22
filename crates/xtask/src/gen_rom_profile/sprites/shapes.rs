//! The sheet sizes the overworld loads object-event art at.
//!
//! The runtime refuses a sheet of any other size with
//! `SpriteSheetWrongDimensions`: `avatar::pack_people_sheet_frames` for the
//! player's walking and running sheets, `ObjectSheet::pack` for every NPC and
//! object sheet, and `grass::pack_cells` for tall grass. A pack entry of
//! another size whose tiles still match the ROM would otherwise be planned at
//! its own size. A sheet the overworld does not load has no entry here.

use crate::extract::scope::TALL_GRASS_IMAGE_ID;

/// `NUM_WALK_FRAMES * FRAME_W` by `FRAME_H` in `overworld/avatar.rs`: nine
/// 16x32 frames.
const PEOPLE_SHEET: (u32, u32) = (144, 32);

/// Sheets of [`PEOPLE_SHEET`]'s size: the player's walking and running
/// sheets, the other protagonist as an NPC, and the 26 `PEOPLE_SHEETS` rows of
/// `overworld/npc.rs`.
const PEOPLE_IDS: [&str; 30] = [
    "sprite/brendan/running",
    "sprite/brendan/walking",
    "sprite/may/running",
    "sprite/may/walking",
    "sprite/black_belt",
    "sprite/boy_1",
    "sprite/boy_2",
    "sprite/fat_man",
    "sprite/fisherman",
    "sprite/gentleman",
    "sprite/girl_3",
    "sprite/gym_leaders/norman",
    "sprite/man_3",
    "sprite/man_5",
    "sprite/maniac",
    "sprite/mart_employee",
    "sprite/mom",
    "sprite/pokefan_f",
    "sprite/pokefan_m",
    "sprite/prof_birch",
    "sprite/school_kid_m",
    "sprite/scientist_1",
    "sprite/swimmer_f",
    "sprite/swimmer_m",
    "sprite/teala",
    "sprite/twin",
    "sprite/woman_2",
    "sprite/woman_4",
    "sprite/woman_5",
    "sprite/youngster",
];

/// Every other sheet the overworld loads, with its whole-sheet width and
/// height (`overworld/npc/sheets.rs` `object_sheet` and `initial_berry_sheet`,
/// `overworld/grass.rs`).
const OTHER_SHEETS: [(&str, u32, u32); 15] = [
    ("sprite/ninja_boy", 144, 16),
    ("sprite/nurse", 64, 32),
    ("sprite/mystery_event_deliveryman", 48, 32),
    ("sprite/berry_trees/cheri", 96, 32),
    ("sprite/berry_trees/leppa", 96, 32),
    ("sprite/dolls/pichu_doll", 16, 16),
    ("sprite/dolls/swablu_doll", 16, 16),
    ("sprite/misc/birchs_bag", 16, 16),
    ("sprite/misc/cuttable_tree", 64, 16),
    ("sprite/misc/item_ball", 16, 16),
    ("sprite/misc/moving_box", 16, 16),
    ("sprite/misc/truck", 48, 48),
    ("sprite/pokemon/enemy_zigzagoon", 288, 32),
    ("sprite/pokemon/vigoroth", 160, 32),
    (TALL_GRASS_IMAGE_ID, 80, 16),
];

/// The `(width, height)` the overworld requires of `id`, or `None` for a
/// sheet it does not load.
pub(super) fn required(id: &str) -> Option<(u32, u32)> {
    if PEOPLE_IDS.contains(&id) {
        return Some(PEOPLE_SHEET);
    }
    OTHER_SHEETS
        .iter()
        .find(|(sheet, _, _)| *sheet == id)
        .map(|&(_, width, height)| (width, height))
}

#[cfg(test)]
mod tests {
    use rom_import::profiles::bpee_rev0::EMERALD_US_REV0_ROOTS;

    use super::{required, OTHER_SHEETS, PEOPLE_IDS};
    use crate::extract::scope::{sprite_sheet_ids, TALL_GRASS_IMAGE_ID};

    #[test]
    fn every_required_size_is_the_size_the_pinned_profile_records() {
        let profile = EMERALD_US_REV0_ROOTS.sprites.sheets;
        let ids = PEOPLE_IDS
            .iter()
            .copied()
            .chain(OTHER_SHEETS.iter().map(|&(id, _, _)| id));
        for id in ids {
            let (width, height) = required(id).expect("listed");
            let root = profile
                .iter()
                .find(|root| root.id == id)
                .unwrap_or_else(|| panic!("{id} is not a profile sheet"));
            assert_eq!(
                (width, height),
                (root.width, root.height),
                "{id}: the profile records the extracted size"
            );
        }
    }

    #[test]
    fn only_inventory_sheets_are_listed_and_none_twice() {
        let inventory = sprite_sheet_ids();
        let mut seen = std::collections::BTreeSet::new();
        let ids = PEOPLE_IDS
            .iter()
            .copied()
            .chain(OTHER_SHEETS.iter().map(|&(id, _, _)| id));
        for id in ids {
            assert!(seen.insert(id), "{id} listed twice");
            assert!(
                id == TALL_GRASS_IMAGE_ID || inventory.iter().any(|sheet| sheet == id),
                "{id} is not an inventory sheet"
            );
        }
        assert_eq!(seen.len(), 45);
    }

    #[test]
    fn a_sheet_the_overworld_does_not_load_has_no_required_size() {
        assert_eq!(required("sprite/brendan/acro_bike"), None);
        assert_eq!(required("sprite/berry_trees/sprout"), None);
        assert_eq!(required("sprite/unknown"), None);
    }
}
