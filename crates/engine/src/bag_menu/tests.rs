use super::*;
use crate::save::bag::{ITEMS_COUNT, KEY_ITEMS_COUNT};
use BagAction::{Cancel, CheckTag, Give, Register, Toss, Use};

const KEY: u32 = 0xA5C3_1234;

fn slot(item: ItemId, quantity: u16) -> ItemSlot {
    ItemSlot {
        item_id: item.index(),
        quantity,
    }
}

fn sample_bag() -> Bag {
    let mut bag = Bag::default();
    assert!(bag.add_item(ItemId::POTION, 5));
    assert!(bag.add_item(ItemId::ANTIDOTE, 2));
    assert!(bag.add_item(ItemId::POKE_BALL, 7));
    assert!(bag.add_item(ItemId::TM_DRAGON_CLAW, 1));
    assert!(bag.add_item(ItemId::TM_FOCUS_PUNCH, 1));
    assert!(bag.add_item(ItemId::CHERI_BERRY, 12));
    assert!(bag.add_item(ItemId::MACH_BIKE, 1));
    bag
}

fn open(bag: &Bag, mode: BagMenuMode) -> BagMenu {
    BagMenu::open(bag, BagMenuRequest::new(mode)).unwrap()
}

fn press(menu: &mut BagMenu, inputs: &[BagMenuInput]) -> Option<BagMenuOutcome> {
    inputs
        .iter()
        .fold(None, |_, &input| menu.handle_input(input))
}

fn full_items_bag() -> Bag {
    let mut bag = Bag::default();
    for (index, slot_) in bag.items.iter_mut().enumerate() {
        *slot_ = slot(ItemId(13 + u16::try_from(index).unwrap()), 3);
    }
    bag
}

#[test]
fn browse_order_follows_upstream_not_save_layout() {
    let mut menu = open(&sample_bag(), BagMenuMode::Field);
    let mut seen = vec![menu.pocket()];
    for _ in 0..POCKET_COUNT {
        menu.handle_input(BagMenuInput::Right);
        seen.push(menu.pocket());
    }
    assert_eq!(seen[..5], BROWSE_ORDER);
    assert_eq!(seen[5], Pocket::Items);
}

#[test]
fn left_and_right_wrap_around_all_five_pockets() {
    let mut menu = open(&Bag::default(), BagMenuMode::Field);
    menu.handle_input(BagMenuInput::Left);
    assert_eq!(menu.pocket(), Pocket::KeyItems);
    menu.handle_input(BagMenuInput::Right);
    assert_eq!(menu.pocket(), Pocket::Items);
    menu.handle_input(BagMenuInput::Right);
    assert_eq!(menu.pocket(), Pocket::PokeBalls);
}

#[test]
fn fixed_pocket_refuses_to_switch_and_ignores_requested_pocket() {
    let mut request = BagMenuRequest::new(BagMenuMode::FixedPocket(Pocket::Berries));
    request.positions.pocket = Pocket::Items;
    let mut menu = BagMenu::open(&sample_bag(), request).unwrap();
    assert_eq!(menu.pocket(), Pocket::Berries);
    assert!(menu.pocket_switch_disabled());
    assert_eq!(
        press(&mut menu, &[BagMenuInput::Left, BagMenuInput::Right]),
        None
    );
    assert_eq!(menu.pocket(), Pocket::Berries);
}

#[test]
fn no_pocket_cannot_open() {
    let mut request = BagMenuRequest::new(BagMenuMode::Field);
    request.positions.pocket = Pocket::None;
    assert_eq!(
        BagMenu::open(&Bag::default(), request).unwrap_err(),
        BagMenuError::NoPocket
    );
    let fixed = BagMenuRequest::new(BagMenuMode::FixedPocket(Pocket::None));
    assert!(BagMenu::open(&Bag::default(), fixed).is_err());
}

#[test]
fn empty_pocket_shows_only_the_close_row() {
    let mut menu = open(&Bag::default(), BagMenuMode::Field);
    assert_eq!(menu.visible_rows(), vec![BagMenuRow::Close]);
    press(&mut menu, &[BagMenuInput::Down, BagMenuInput::Up]);
    assert_eq!((menu.scroll(), menu.cursor()), (0, 0));
    assert_eq!(
        menu.handle_input(BagMenuInput::Confirm),
        Some(BagMenuOutcome::Cancelled)
    );
    assert!(!menu.is_open());
    assert_eq!(menu.handle_input(BagMenuInput::Down), None);
}

#[test]
fn full_pocket_scrolls_through_every_stack_and_the_close_row() {
    let bag = full_items_bag();
    let mut menu = open(&bag, BagMenuMode::Field);
    assert_eq!(menu.stacks().len(), ITEMS_COUNT);
    assert_eq!(menu.visible_rows().len(), MAX_ITEMS_SHOWN);
    let mut positions = vec![(menu.scroll(), menu.cursor())];
    for _ in 0..ITEMS_COUNT + 3 {
        menu.handle_input(BagMenuInput::Down);
        positions.push((menu.scroll(), menu.cursor()));
    }
    // Upstream keeps the cursor on row 4 until the window reaches the end.
    assert_eq!(positions[4], (0, 4));
    assert_eq!(positions[5], (1, 4));
    assert_eq!(*positions.last().unwrap(), (23, 7));
    assert_eq!(
        menu.visible_rows().last(),
        Some(&BagMenuRow::Close),
        "the last window ends on the close row"
    );
    for _ in 0..ITEMS_COUNT + 3 {
        menu.handle_input(BagMenuInput::Up);
    }
    assert_eq!((menu.scroll(), menu.cursor()), (0, 0));
}

#[test]
fn scrolling_up_rewinds_the_window_at_the_upstream_row() {
    let bag = full_items_bag();
    let mut menu = open(&bag, BagMenuMode::Field);
    for _ in 0..12 {
        menu.handle_input(BagMenuInput::Down);
    }
    assert_eq!((menu.scroll(), menu.cursor()), (8, 4));
    menu.handle_input(BagMenuInput::Up);
    assert_eq!((menu.scroll(), menu.cursor()), (8, 3));
    menu.handle_input(BagMenuInput::Up);
    assert_eq!((menu.scroll(), menu.cursor()), (7, 3));
    menu.handle_input(BagMenuInput::Up);
    assert_eq!((menu.scroll(), menu.cursor()), (6, 3));
}

#[test]
fn positions_are_retained_per_pocket_and_restored_on_reopen() {
    let mut bag = full_items_bag();
    bag.poke_balls[0] = slot(ItemId::POKE_BALL, 1);
    let mut menu = open(&bag, BagMenuMode::Field);
    for _ in 0..6 {
        menu.handle_input(BagMenuInput::Down);
    }
    let items_position = (menu.scroll(), menu.cursor());
    menu.handle_input(BagMenuInput::Right);
    assert_eq!((menu.scroll(), menu.cursor()), (0, 0));
    menu.handle_input(BagMenuInput::Down);
    menu.handle_input(BagMenuInput::Left);
    assert_eq!((menu.scroll(), menu.cursor()), items_position);

    let mut request = BagMenuRequest::new(BagMenuMode::Field);
    request.positions = menu.positions();
    let reopened = BagMenu::open(&bag, request).unwrap();
    assert_eq!(reopened.positions(), menu.positions());
    assert_eq!(reopened.positions().cursor[1], 1);
}

#[test]
fn reopen_clamps_stale_positions_and_recenters_the_cursor() {
    let mut request = BagMenuRequest::new(BagMenuMode::Field);
    request.positions.cursor = [40, 3, 0, 0, 7];
    request.positions.scroll = [0, 9, 0, 0, 0];
    let bag = sample_bag();
    let menu = BagMenu::open(&bag, request).unwrap();
    let positions = menu.positions();
    // Items holds two stacks plus the close row.
    assert_eq!((positions.scroll[0], positions.cursor[0]), (0, 2));
    // Balls hold one stack plus the close row.
    assert_eq!((positions.scroll[1], positions.cursor[1]), (0, 1));
    assert_eq!((positions.scroll[4], positions.cursor[4]), (0, 1));

    let full = full_items_bag();
    let mut request = BagMenuRequest::new(BagMenuMode::Field);
    request.positions.cursor[0] = 7;
    let menu = BagMenu::open(&full, request).unwrap();
    assert_eq!((menu.scroll(), menu.cursor()), (2, 5));
}

#[test]
fn display_order_compacts_plain_pockets_and_sorts_tms_and_berries() {
    let mut bag = Bag::default();
    bag.items[1] = slot(ItemId::POTION, 2);
    bag.items[4] = slot(ItemId::ANTIDOTE, 9);
    bag.items[5] = slot(ItemId::SUPER_REPEL, 0);
    bag.tms_hms[0] = slot(ItemId::TM_ROAR, 1);
    bag.tms_hms[3] = slot(ItemId::TM_DRAGON_CLAW, 1);
    bag.tms_hms[9] = slot(ItemId::HM_CUT, 1);
    let menu = open(&bag, BagMenuMode::Field);
    let items: Vec<_> = menu.stacks().iter().map(|s| (s.item, s.slot)).collect();
    assert_eq!(items, [(ItemId::POTION, 1), (ItemId::ANTIDOTE, 4)]);

    let mut menu = menu;
    menu.handle_input(BagMenuInput::Right);
    menu.handle_input(BagMenuInput::Right);
    let tms: Vec<_> = menu.stacks().iter().map(|s| (s.item, s.slot)).collect();
    assert_eq!(
        tms,
        [
            (ItemId::TM_DRAGON_CLAW, 3),
            (ItemId::TM_ROAR, 0),
            (ItemId::HM_CUT, 9)
        ]
    );
}

#[test]
fn rows_carry_display_names() {
    let menu = open(&sample_bag(), BagMenuMode::Field);
    let rows = menu.visible_rows();
    let BagMenuRow::Item { name, .. } = rows[0] else {
        panic!("first row is an item");
    };
    assert_eq!(name, Some("POTION"));
    assert_eq!(rows[2], BagMenuRow::Close);
}

#[test]
fn cancel_and_close_row_end_the_menu() {
    let mut menu = open(&sample_bag(), BagMenuMode::Field);
    assert_eq!(
        menu.handle_input(BagMenuInput::Cancel),
        Some(BagMenuOutcome::Cancelled)
    );
    let mut menu = open(&sample_bag(), BagMenuMode::Field);
    let outcome = press(
        &mut menu,
        &[
            BagMenuInput::Down,
            BagMenuInput::Down,
            BagMenuInput::Confirm,
        ],
    );
    assert_eq!(outcome, Some(BagMenuOutcome::Cancelled));
}

#[test]
fn field_selection_carries_exact_identity_through_a_context_action() {
    let bag = sample_bag();
    let mut menu = open(&bag, BagMenuMode::Field);
    menu.handle_input(BagMenuInput::Down);
    assert_eq!(menu.handle_input(BagMenuInput::Confirm), None);
    let (actions, highlighted) = menu.context_actions().unwrap();
    assert_eq!(
        actions,
        [
            BagAction::Use,
            BagAction::Give,
            BagAction::Toss,
            BagAction::Cancel
        ]
    );
    assert_eq!(highlighted, 0);
    let outcome = press(&mut menu, &[BagMenuInput::Down, BagMenuInput::Confirm]);
    let Some(BagMenuOutcome::Action { action, selection }) = outcome else {
        panic!("expected an action, got {outcome:?}");
    };
    assert_eq!(action, BagAction::Toss);
    assert_eq!(
        selection,
        BagSelection {
            item: ItemId::ANTIDOTE,
            pocket: Pocket::Items,
            slot: 1,
            list_position: 1,
            quantity: 2,
        }
    );
    assert!(menu.is_open());
    assert!(menu.context_actions().is_none());
}

#[test]
fn context_cancel_returns_to_browsing() {
    let mut menu = open(&sample_bag(), BagMenuMode::Field);
    menu.handle_input(BagMenuInput::Confirm);
    assert!(menu.context_actions().is_some());
    assert_eq!(menu.handle_input(BagMenuInput::Cancel), None);
    assert!(menu.context_actions().is_none());
    menu.handle_input(BagMenuInput::Confirm);
    // Items grid: USE GIVE / TOSS CANCEL; walk to CANCEL and confirm it.
    let outcome = press(
        &mut menu,
        &[
            BagMenuInput::Down,
            BagMenuInput::Right,
            BagMenuInput::Confirm,
        ],
    );
    assert_eq!(outcome, None);
    assert!(menu.is_open() && menu.context_actions().is_none());
}

#[test]
fn grid_navigation_skips_blanks_and_stays_in_bounds() {
    let mut menu = open(&sample_bag(), BagMenuMode::Field);
    menu.handle_input(BagMenuInput::Right);
    menu.handle_input(BagMenuInput::Confirm);
    // Poke Balls: GIVE, blank / TOSS, CANCEL.
    let (actions, _) = menu.context_actions().unwrap();
    assert_eq!(
        actions,
        [BagAction::Give, BagAction::Toss, BagAction::Cancel]
    );
    menu.handle_input(BagMenuInput::Right);
    assert_eq!(
        menu.context_actions().unwrap().1,
        0,
        "blank is not a target"
    );
    menu.handle_input(BagMenuInput::Down);
    assert_eq!(menu.context_actions().unwrap().1, 1);
    menu.handle_input(BagMenuInput::Right);
    assert_eq!(menu.context_actions().unwrap().1, 2);
    menu.handle_input(BagMenuInput::Down);
    assert_eq!(menu.context_actions().unwrap().1, 2);
    menu.handle_input(BagMenuInput::Left);
    assert_eq!(menu.context_actions().unwrap().1, 1);
    menu.handle_input(BagMenuInput::Up);
    assert_eq!(menu.context_actions().unwrap().1, 0);
    menu.handle_input(BagMenuInput::Up);
    assert_eq!(menu.context_actions().unwrap().1, 0);
}

#[test]
fn context_grid_keeps_blank_cells_and_the_raw_cursor() {
    let mut menu = open(&sample_bag(), BagMenuMode::Field);
    menu.handle_input(BagMenuInput::Right);
    menu.handle_input(BagMenuInput::Confirm);
    menu.handle_input(BagMenuInput::Down);
    assert_eq!(
        menu.context_grid(),
        Some(BagContextGrid {
            slots: vec![Some(Give), None, Some(Toss), Some(Cancel)],
            columns: 2,
            cursor: 2,
        })
    );
    menu.handle_input(BagMenuInput::Cancel);
    assert_eq!(menu.context_grid(), None);

    let mut bag = Bag::default();
    bag.items[0] = slot(ItemId::SUPER_REPEL, 1);
    let mut menu = open(&bag, BagMenuMode::Battle);
    menu.handle_input(BagMenuInput::Confirm);
    let grid = menu.context_grid().unwrap();
    assert_eq!((grid.slots, grid.columns), (vec![Some(Cancel)], 1));
}

#[test]
fn refresh_applies_toss_and_register_before_more_input() {
    let mut bag = sample_bag();
    let mut menu = open(&bag, BagMenuMode::Field);
    // Toss the second (and last) Items stack.
    let outcome = press(
        &mut menu,
        &[
            BagMenuInput::Down,
            BagMenuInput::Confirm,
            BagMenuInput::Down,
            BagMenuInput::Confirm,
        ],
    );
    assert!(matches!(
        outcome,
        Some(BagMenuOutcome::Action {
            action: BagAction::Toss,
            ..
        })
    ));
    bag.items[1] = ItemSlot::default();
    menu.refresh(&bag, None, false);
    assert_eq!(menu.stacks().len(), 1);
    assert_eq!((menu.scroll(), menu.cursor()), (0, 1));
    assert_eq!(menu.visible_rows()[1], BagMenuRow::Close);

    // Register the bike, then reselect it: DESELECT replaces REGISTER.
    menu.handle_input(BagMenuInput::Left);
    let outcome = press(
        &mut menu,
        &[
            BagMenuInput::Confirm,
            BagMenuInput::Right,
            BagMenuInput::Confirm,
        ],
    );
    assert!(matches!(
        outcome,
        Some(BagMenuOutcome::Action {
            action: BagAction::Register,
            ..
        })
    ));
    menu.refresh(&bag, Some(ItemId::MACH_BIKE), false);
    menu.handle_input(BagMenuInput::Confirm);
    assert_eq!(
        menu.context_actions().unwrap().0,
        [Use, BagAction::Deselect, Cancel]
    );
    menu.refresh(&bag, Some(ItemId::MACH_BIKE), false);
    assert!(menu.is_open() && menu.context_grid().is_none());
}

#[test]
fn field_context_menus_follow_each_pocket() {
    let bag = sample_bag();
    let mut menu = open(&bag, BagMenuMode::Field);
    let mut menus = Vec::new();
    for _ in 0..POCKET_COUNT {
        menu.handle_input(BagMenuInput::Confirm);
        menus.push(menu.context_actions().unwrap().0);
        menu.handle_input(BagMenuInput::Cancel);
        menu.handle_input(BagMenuInput::Right);
    }
    assert_eq!(menus[0], [Use, Give, Toss, Cancel]);
    assert_eq!(menus[1], [Give, Toss, Cancel]);
    assert_eq!(menus[2], [Use, Give, Cancel]);
    assert_eq!(menus[3], [CheckTag, Use, Give, Toss, Cancel]);
    assert_eq!(menus[4], [Use, Register, Cancel]);
}

#[test]
fn mail_registered_item_and_bike_change_the_field_entries() {
    let mut bag = Bag::default();
    bag.items[0] = slot(ItemId::WOOD_MAIL, 1);
    bag.key_items[0] = slot(ItemId::MACH_BIKE, 1);
    let mut menu = open(&bag, BagMenuMode::Field);
    menu.handle_input(BagMenuInput::Confirm);
    assert_eq!(menu.context_actions().unwrap().0[0], BagAction::Check);

    let mut request = BagMenuRequest::new(BagMenuMode::Field);
    request.positions.pocket = Pocket::KeyItems;
    request.registered_item = Some(ItemId::MACH_BIKE);
    request.bike_avatar = true;
    let mut menu = BagMenu::open(&bag, request).unwrap();
    menu.handle_input(BagMenuInput::Confirm);
    assert_eq!(
        menu.context_actions().unwrap().0,
        [BagAction::Walk, BagAction::Deselect, BagAction::Cancel]
    );
}

#[test]
fn link_areas_narrow_field_menus_to_give_or_cancel() {
    let mut bag = Bag::default();
    bag.items[0] = slot(ItemId::POTION, 1);
    bag.berries[0] = slot(ItemId::ENIGMA_BERRY, 1);
    bag.key_items[0] = slot(ItemId::MACH_BIKE, 1);
    let actions = |pocket, holdable| {
        let mut request = BagMenuRequest::new(BagMenuMode::Field);
        request.positions.pocket = pocket;
        request.link = Some(LinkRestriction {
            enigma_berry_holdable: holdable,
        });
        let mut menu = BagMenu::open(&bag, request).unwrap();
        menu.handle_input(BagMenuInput::Confirm);
        menu.context_actions().unwrap().0
    };
    assert_eq!(
        actions(Pocket::Items, true),
        [BagAction::Give, BagAction::Cancel]
    );
    assert_eq!(actions(Pocket::KeyItems, true), [BagAction::Cancel]);
    assert_eq!(
        actions(Pocket::Berries, true),
        [BagAction::Give, BagAction::Cancel]
    );
    assert_eq!(actions(Pocket::Berries, false), [BagAction::Cancel]);
}

#[test]
fn extreme_restored_positions_normalize_into_the_window() {
    let full = full_items_bag();
    for bag in [Bag::default(), full] {
        for (scroll, cursor) in [(u16::MAX, 0), (1, u16::MAX), (u16::MAX, u16::MAX), (0, 40)] {
            let mut request = BagMenuRequest::new(BagMenuMode::Field);
            request.positions.scroll = [scroll; POCKET_COUNT];
            request.positions.cursor = [cursor; POCKET_COUNT];
            let menu = BagMenu::open(&bag, request).unwrap();
            let total = menu.stacks().len() + 1;
            let shown = total.min(MAX_ITEMS_SHOWN);
            assert!(usize::from(menu.cursor()) < shown);
            assert!(usize::from(menu.scroll() + menu.cursor()) < total);
            assert!(usize::from(menu.scroll()) + shown <= total);
        }
    }
}

#[test]
fn setting_a_position_never_recenters_and_leaves_other_pockets_alone() {
    let mut bag = Bag::default();
    for index in 0..16 {
        bag.items[index] = ItemSlot {
            item_id: ItemId::POTION.0,
            quantity: 1,
        };
        bag.poke_balls[index] = ItemSlot {
            item_id: ItemId::POKE_BALL.0,
            quantity: 1,
        };
    }
    let mut request = BagMenuRequest::new(BagMenuMode::Field);
    request.positions.cursor[1] = 7;
    let mut menu = BagMenu::open(&bag, request).unwrap();
    let balls = menu.positions();
    assert_eq!((balls.scroll[1], balls.cursor[1]), (2, 5));
    for _ in 0..2 {
        menu.set_position(2, 5);
        assert_eq!((menu.scroll(), menu.cursor()), (2, 5));
    }
    assert_eq!(menu.positions().scroll[1], 2);
    assert_eq!(menu.positions().cursor[1], 5);
    menu.set_position(u16::MAX, u16::MAX);
    assert_eq!((menu.scroll(), menu.cursor()), (9, 7));
}

#[test]
fn setting_a_position_on_a_short_or_empty_pocket_stays_in_its_list() {
    let mut bag = Bag::default();
    for index in 0..4 {
        bag.items[index] = ItemSlot {
            item_id: ItemId::POTION.0,
            quantity: 1,
        };
    }
    let mut menu = BagMenu::open(&bag, BagMenuRequest::new(BagMenuMode::Field)).unwrap();
    menu.set_position(u16::MAX, u16::MAX);
    assert_eq!((menu.scroll(), menu.cursor()), (0, 4));
    let mut empty =
        BagMenu::open(&Bag::default(), BagMenuRequest::new(BagMenuMode::Field)).unwrap();
    empty.set_position(u16::MAX, u16::MAX);
    assert_eq!((empty.scroll(), empty.cursor()), (0, 0));
}

#[test]
fn battle_use_selects_only_battle_usable_items() {
    let mut bag = Bag::default();
    bag.items[0] = slot(ItemId::POTION, 4);
    bag.items[1] = slot(ItemId::SUPER_REPEL, 1);
    let mut menu = open(&bag, BagMenuMode::Battle);
    menu.handle_input(BagMenuInput::Down);
    menu.handle_input(BagMenuInput::Confirm);
    assert_eq!(menu.context_actions().unwrap().0, [BagAction::Cancel]);
    menu.handle_input(BagMenuInput::Confirm);
    assert!(menu.context_actions().is_none() && menu.is_open());

    menu.handle_input(BagMenuInput::Up);
    menu.handle_input(BagMenuInput::Confirm);
    assert_eq!(
        menu.context_actions().unwrap().0,
        [BagAction::BattleUse, BagAction::Cancel]
    );
    assert_eq!(
        menu.handle_input(BagMenuInput::Confirm),
        Some(BagMenuOutcome::Selected(BagSelection {
            item: ItemId::POTION,
            pocket: Pocket::Items,
            slot: 0,
            list_position: 0,
            quantity: 4,
        }))
    );
    assert!(!menu.is_open());
}

#[test]
fn battle_ball_selection_comes_from_the_balls_pocket() {
    let mut menu = open(&sample_bag(), BagMenuMode::Battle);
    menu.handle_input(BagMenuInput::Right);
    let outcome = press(&mut menu, &[BagMenuInput::Confirm, BagMenuInput::Confirm]);
    let Some(BagMenuOutcome::Selected(selection)) = outcome else {
        panic!("expected a ball selection, got {outcome:?}");
    };
    assert_eq!(
        (selection.item, selection.pocket, selection.quantity),
        (ItemId::POKE_BALL, Pocket::PokeBalls, 7)
    );
}

#[test]
fn fixed_pocket_confirm_selects_without_a_context_menu() {
    let mut menu = open(&sample_bag(), BagMenuMode::FixedPocket(Pocket::Berries));
    let outcome = menu.handle_input(BagMenuInput::Confirm);
    assert_eq!(
        outcome,
        Some(BagMenuOutcome::Selected(BagSelection {
            item: ItemId::CHERI_BERRY,
            pocket: Pocket::Berries,
            slot: 0,
            list_position: 0,
            quantity: 12,
        }))
    );
    let mut menu = open(&sample_bag(), BagMenuMode::FixedPocket(Pocket::Berries));
    assert_eq!(
        menu.handle_input(BagMenuInput::Cancel),
        Some(BagMenuOutcome::Cancelled)
    );
}

#[test]
fn every_pocket_selects_its_own_first_stack() {
    let bag = sample_bag();
    let expected = [
        ItemId::POTION,
        ItemId::POKE_BALL,
        ItemId::TM_FOCUS_PUNCH,
        ItemId::CHERI_BERRY,
        ItemId::MACH_BIKE,
    ];
    for (pocket, item) in BROWSE_ORDER.into_iter().zip(expected) {
        let mut menu = open(&bag, BagMenuMode::FixedPocket(pocket));
        let Some(BagMenuOutcome::Selected(selection)) = menu.handle_input(BagMenuInput::Confirm)
        else {
            panic!("{pocket:?} selects");
        };
        assert_eq!((selection.item, selection.pocket), (item, pocket));
    }
}

#[test]
fn full_key_item_pocket_reaches_its_last_stack() {
    let mut bag = Bag::default();
    for (index, slot_) in bag.key_items.iter_mut().enumerate() {
        *slot_ = slot(ItemId(259 + u16::try_from(index % 8).unwrap()), 1);
    }
    let mut menu = open(&bag, BagMenuMode::FixedPocket(Pocket::KeyItems));
    for _ in 0..KEY_ITEMS_COUNT - 1 {
        menu.handle_input(BagMenuInput::Down);
    }
    let Some(BagMenuOutcome::Selected(selection)) = menu.handle_input(BagMenuInput::Confirm) else {
        panic!("last stack selects");
    };
    assert_eq!(selection.list_position, KEY_ITEMS_COUNT - 1);
    assert_eq!(selection.slot, KEY_ITEMS_COUNT - 1);
}

#[test]
fn browsing_and_choosing_change_no_bag_bytes() {
    let bag = sample_bag();
    let before = bag.to_bytes(KEY);
    let mut menu = open(&bag, BagMenuMode::Field);
    press(
        &mut menu,
        &[
            BagMenuInput::Down,
            BagMenuInput::Right,
            BagMenuInput::Right,
            BagMenuInput::Confirm,
            BagMenuInput::Down,
            BagMenuInput::Confirm,
        ],
    );
    assert_eq!(bag.to_bytes(KEY), before);
    assert_eq!(Bag::from_bytes(before, KEY), bag);
    assert_eq!(
        Bag::from_bytes(bag.to_bytes(KEY), KEY).to_bytes(KEY),
        before
    );
}
