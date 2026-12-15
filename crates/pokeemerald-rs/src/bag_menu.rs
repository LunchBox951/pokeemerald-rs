//! The bag screen: composition over a supplied field or battle frame, input
//! hand-off to the engine's [`BagMenu`], and the typed result the host acts on
//! (`pokeemerald/src/item_menu.c`).
//!
//! One renderer serves both request modes. [`BagScreenMode`] only picks the
//! engine's selection mode (`GoToBagMenu` locations, `item_menu.c:560-571`)
//! and the close row's wording; it never selects different drawing, and the
//! screen drives no fade of its own: [`BagScreen::compose_over`] applies the
//! host's palette stage, and a closed screen keeps drawing, as the source of
//! the fade out, until the host drops it. A confirmed action, a selected item,
//! and a close all return to the caller as [`BagScreenTick`] data: using,
//! registering, consuming, suspending a battle, or routing back to the
//! field is the host's, as are the entries that open this screen.
//!
//! The screen never writes the caller's [`Bag`]: it reads it at [`open`], so
//! the rows show the quantities of that moment, and keeps its own copy. SELECT
//! picks an item up and the cursor puts it down elsewhere in its pocket, which
//! reorders that copy and returns the new bag as [`BagScreenTick::Reordered`]
//! for the host to keep. TOSS runs upstream's prompt on the screen itself
//! (`toss.rs`): the quantity window, the yes/no and the "Threw away" message,
//! after which the count leaves that copy and the new bag comes back as
//! [`BagScreenTick::Tossed`]. [`BagScreen::positions`] returns
//! the per-pocket cursor and scroll for the host to pass into the next
//! [`BagScreenRequest`], which is how a reopen keeps its place.
//!
//! A pocket switch plays upstream's transition (`Task_SwitchBagPocket`,
//! `item_menu.c:1352-1404`) over the ticks that follow it: the list is wiped
//! away, the bag bobs and the ball turns, and the engine changes pocket only
//! when the list returns. The list's scroll arrows show while the pocket has
//! rows past the window and bob as upstream's do, and the pocket-switch arrows
//! sit at the pocket name except during a switch, a context menu, or a swap,
//! and the bag picture shakes when the list cursor moves (`ShakeBagSprite`,
//! `item_menu_icons.c:477-494`). Only the Items, Poké Balls and Key Items
//! pockets swap (`CanSwapItems`, `item_menu.c:1416-1427`).

#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the battle caller (#1779) is the other production user"
    )
)]

use assets::items::{ItemId, Pocket};
use assets::pack::PackError;
use engine::bag_menu::{
    BagAction, BagMenu, BagMenuError, BagMenuInput, BagMenuMode, BagMenuOutcome, BagMenuRequest,
    BagPositions, BagSelection, BagStack, LinkRestriction, POCKET_COUNT,
};
use engine::save::bag::Bag;
use platform::{ButtonState, Buttons};

mod chrome;
mod draw;
mod labels;
mod scroll;
mod shake;
mod sprite;
mod swap;
mod toss;

use crate::key_repeat::{self, KeyRepeat};
use chrome::BagChrome;
use scroll::ArrowClock;
use shake::BagShake;
use swap::ItemSwap;
use toss::ItemToss;

pub(crate) use toss::pack_pockets;

/// Which caller opened the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BagScreenMode {
    /// The start menu's BAG: confirming an item opens its field choices.
    Field,
    /// The battle's item or ball choice: confirming opens USE or CANCEL.
    Battle,
}

/// Everything the host supplies to open the screen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BagScreenRequest {
    pub(crate) mode: BagScreenMode,
    /// Positions retained from the last close; fresh by default.
    pub(crate) positions: BagPositions,
    /// The registered key item, shown with its mark.
    pub(crate) registered_item: Option<ItemId>,
    pub(crate) bike_avatar: bool,
    pub(crate) link: Option<LinkRestriction>,
    /// The save's `optionsWindowFrameType`, which borders the choice window.
    pub(crate) window_frame: u8,
    /// Whether the player is the girl, which picks the bag picture and screen
    /// palette.
    pub(crate) female: bool,
    /// Whether the save's button mode is L/R, which makes the shoulder buttons
    /// switch pockets (`GetLRKeysPressed`, `menu_helpers.c:252-263`).
    pub(crate) lr_buttons: bool,
}

impl BagScreenRequest {
    /// A request with fresh positions, no registered item, frame 0, and the
    /// boy's graphics.
    #[must_use]
    pub(crate) fn new(mode: BagScreenMode) -> Self {
        Self {
            mode,
            positions: BagPositions::default(),
            registered_item: None,
            bike_avatar: false,
            link: None,
            window_frame: 0,
            female: false,
            lr_buttons: false,
        }
    }
}

/// Why opening the screen failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BagScreenError {
    /// The pack failed to load or lacks a well-formed bag entry.
    Pack(PackError),
    /// A font sheet did not decode.
    Font(assets::AssetError),
    /// The engine refused the request.
    Menu(BagMenuError),
}

impl std::fmt::Display for BagScreenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pack(err) => write!(f, "bag menu: {err}"),
            Self::Font(err) => write!(f, "bag menu: {err}"),
            Self::Menu(err) => write!(f, "bag menu: {err}"),
        }
    }
}

impl std::error::Error for BagScreenError {}

impl From<PackError> for BagScreenError {
    fn from(err: PackError) -> Self {
        Self::Pack(err)
    }
}

impl From<assets::AssetError> for BagScreenError {
    fn from(err: assets::AssetError) -> Self {
        Self::Font(err)
    }
}

impl From<BagMenuError> for BagScreenError {
    fn from(err: BagMenuError) -> Self {
        Self::Menu(err)
    }
}

/// How a closed screen ends, for the host to route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BagScreenResult {
    /// The field screen was left with B or the close row.
    ReturnToField,
    /// The battle screen was left without a choice.
    Cancelled,
    /// An item outside the ball pocket was chosen.
    Item(BagSelection),
    /// A Poké Ball was chosen.
    Ball(BagSelection),
}

/// What [`BagScreen::tick`] decided this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BagScreenTick {
    /// The screen still owns input.
    Open,
    /// A field choice other than TOSS, which the screen runs itself, was
    /// confirmed. The screen stays open; the host applies the action's effect
    /// and, for effects that change the bag, reopens.
    Action {
        action: BagAction,
        selection: BagSelection,
    },
    /// An item was moved to a new place in its pocket. The screen stays open
    /// and shows the new order; the host keeps `bag`, the bag as the screen
    /// now holds it, in place of the one it opened with.
    Reordered { bag: Box<Bag> },
    /// A count was tossed from a stack, after the player acknowledged the
    /// "Threw away" message. The screen stays open and shows the list without
    /// it; the host keeps `bag`, the bag as the screen now holds it, in place
    /// of the one it opened with.
    Tossed { bag: Box<Bag> },
    /// The screen is done; the host drops it and acts on the result.
    Closed(BagScreenResult),
}

/// Which way a pocket switch goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchDirection {
    Left,
    Right,
}

impl SwitchDirection {
    fn input(self) -> BagMenuInput {
        match self {
            Self::Left => BagMenuInput::Left,
            Self::Right => BagMenuInput::Right,
        }
    }
}

/// Ticks of the list wipe before the destination list returns
/// (`Task_SwitchBagPocket` state 0 runs 16 times, then state 1).
const SWITCH_WIPE_TICKS: u8 = 16;
const SWITCH_TICKS: u8 = SWITCH_WIPE_TICKS + 1;

/// A pocket switch under way. The engine stays on the pocket being left until
/// the switch ends, as `gBagPosition.pocket` does upstream.
#[derive(Debug, Clone, Copy)]
struct PocketSwitch {
    direction: SwitchDirection,
    /// Ticks since the press that started it.
    ticks: u8,
}

impl PocketSwitch {
    fn start(direction: SwitchDirection) -> Self {
        Self {
            direction,
            ticks: 0,
        }
    }
}

/// An open bag screen.
#[derive(Debug)]
pub(crate) struct BagScreen {
    chrome: BagChrome,
    menu: BagMenu,
    mode: BagScreenMode,
    registered_item: Option<ItemId>,
    lr_buttons: bool,
    /// Whether a link is active, which stops a press interrupting a switch.
    link_active: bool,
    switch: Option<PocketSwitch>,
    arrows: ArrowClock,
    /// The pocket-switch arrows' own clock: a swap takes only that pair down.
    switch_arrows: ArrowClock,
    /// The bag picture's shake, which the list cursor sets off.
    shake: BagShake,
    /// The bag as the screen has reordered it, which the engine menu lists.
    bag: Bag,
    /// What the engine menu was opened with. Only its bike flag is read
    /// again; the live positions are the engine menu's own.
    menu_request: BagMenuRequest,
    swap: Option<ItemSwap>,
    /// The TOSS prompt, once TOSS is chosen.
    toss: Option<ItemToss>,
    /// `ReadKeys`' per-frame repeat counter, which the item list's held Up
    /// and Down read, in the list and while swapping, and the TOSS count
    /// reads for all four directions. It opens at the boot delay of 40:
    /// upstream's session-global `gKeyRepeatStartDelay` is not
    /// modelled, so a naming screen's 16 does not carry over. A host that
    /// counts for the screen ([`BagScreen::tick_repeated`]) bypasses it.
    repeat: KeyRepeat,
    done: Option<BagScreenResult>,
    /// Whether the choice that closed the screen was confirmed in a context
    /// menu, whose "is selected" text then stays in the description window.
    closed_from_context: bool,
}

impl BagScreen {
    /// Advances the screen by one frame.
    ///
    /// One input is handled per frame, in the order pocket switch, SELECT, A,
    /// B, direction -- upstream's handler runs one branch per frame
    /// (`Task_BagMenu_HandleInput`, `item_menu.c:1209-1259`, with the list
    /// menu's own A, B, then D-pad order, `list_menu.c:398-415`). L and R
    /// switch pockets only in the L/R button mode. While the item list has
    /// the input, a held Up or Down repeats as `JOY_REPEAT` does: the first
    /// repeat 40 frames after the press, then every 5 frames
    /// (`ReadKeys`, `main.c:251-275`). The TOSS count repeats all four
    /// directions on the same clock. Every other input, and the choice
    /// windows' directions, read only fresh presses.
    ///
    /// A pocket switch runs for the next 17 ticks. Only a fresh switch
    /// press is heard meanwhile and restarts it, unless the request has a
    /// link; every other input is dropped, not queued (`item_menu.c:1356-1370`).
    pub(crate) fn tick(&mut self, buttons: ButtonState) -> BagScreenTick {
        let repeated = self.repeat.advance(buttons);
        self.tick_repeated(buttons, repeated)
    }

    /// [`Self::tick`] for a host that counts the held-button repeat itself:
    /// `repeated` is this frame's `gMain.newAndRepeatedKeys`, and the
    /// screen's own counter is left alone. `ReadKeys` counts on every frame
    /// of the session, the ones before the bag exists and the ones it does
    /// not listen on included (`main.c:133,251-275`), so a host whose bag
    /// opens with a button already held has to carry the count in.
    pub(crate) fn tick_repeated(
        &mut self,
        buttons: ButtonState,
        repeated: Buttons,
    ) -> BagScreenTick {
        let pairs_before = self.arrow_pairs();
        let outcome = self.handle_buttons(buttons, repeated);
        self.age_arrows(pairs_before, self.arrow_pairs());
        self.shake.update();
        outcome
    }

    /// The animations' clocks: the bag picture's angle and the list's and
    /// pocket-switch arrow pairs' samples, for tests that watch the screen
    /// animate.
    #[cfg(test)]
    pub(crate) fn animation_clocks(&self) -> (u8, Option<u8>, Option<u8>) {
        (
            self.shake.angle(),
            self.arrows.samples(),
            self.switch_arrows.samples(),
        )
    }

    fn handle_buttons(&mut self, buttons: ButtonState, repeated: Buttons) -> BagScreenTick {
        if let Some(result) = self.done {
            return BagScreenTick::Closed(result);
        }
        if let Some(switch) = self.switch {
            self.advance_switch(switch, buttons);
            return BagScreenTick::Open;
        }
        if let Some(swap) = self.swap {
            return self.advance_swap(swap, buttons, repeated);
        }
        if let Some(toss) = self.toss {
            return self.advance_toss(toss, buttons, repeated);
        }
        if self.can_switch_pocket() {
            if let Some(direction) = switch_direction(buttons, self.lr_buttons) {
                self.switch = Some(PocketSwitch::start(direction));
                return BagScreenTick::Open;
            }
        }
        if self.menu.context_grid().is_none() && buttons.is_newly_pressed(Buttons::SELECT) {
            // A press that cannot start a swap is still this frame's input
            // (`item_menu.c:1228-1241`).
            self.start_swap();
            return BagScreenTick::Open;
        }
        let Some(input) = input_of(
            buttons,
            repeated,
            self.lr_buttons,
            self.menu.context_grid().map(|grid| grid.columns),
        ) else {
            return BagScreenTick::Open;
        };
        let in_context = self.menu.context_grid().is_some();
        match self.apply(input) {
            None => BagScreenTick::Open,
            Some(BagMenuOutcome::Action {
                action: BagAction::Toss,
                selection,
            }) => {
                self.start_toss(selection);
                BagScreenTick::Open
            }
            Some(BagMenuOutcome::Action { action, selection }) => {
                BagScreenTick::Action { action, selection }
            }
            Some(outcome) => {
                let result = self.result_of(outcome);
                self.done = Some(result);
                self.closed_from_context = in_context;
                BagScreenTick::Closed(result)
            }
        }
    }

    fn can_switch_pocket(&self) -> bool {
        !self.menu.pocket_switch_disabled() && self.menu.context_grid().is_none()
    }

    /// One tick of a switch: a fresh press commits the pocket being switched
    /// to and starts the next switch from it; otherwise time passes, and the
    /// engine changes pocket once the list is back.
    fn advance_switch(&mut self, switch: PocketSwitch, buttons: ButtonState) {
        let restart = switch_direction(buttons, self.lr_buttons).filter(|_| !self.link_active);
        if let Some(direction) = restart {
            self.menu.handle_input(switch.direction.input());
            self.switch = Some(PocketSwitch::start(direction));
            return;
        }
        let ticks = switch.ticks + 1;
        if ticks < SWITCH_TICKS {
            self.switch = Some(PocketSwitch { ticks, ..switch });
        } else {
            self.menu.handle_input(switch.direction.input());
            self.switch = None;
        }
    }

    fn result_of(&self, outcome: BagMenuOutcome) -> BagScreenResult {
        match outcome {
            BagMenuOutcome::Selected(selection) if selection.pocket == Pocket::PokeBalls => {
                BagScreenResult::Ball(selection)
            }
            BagMenuOutcome::Selected(selection) => BagScreenResult::Item(selection),
            BagMenuOutcome::Cancelled | BagMenuOutcome::Action { .. } => match self.mode {
                BagScreenMode::Field => BagScreenResult::ReturnToField,
                BagScreenMode::Battle => BagScreenResult::Cancelled,
            },
        }
    }

    /// The retained pocket, cursor, and scroll, for the next request.
    #[must_use]
    pub(crate) fn positions(&self) -> BagPositions {
        self.menu.positions()
    }
}

/// The fresh pocket press, if any: Left or Right, plus L and R in the L/R
/// button mode (`GetSwitchBagPocketDirection`, `item_menu.c:1284-1300`).
fn switch_direction(buttons: ButtonState, lr_buttons: bool) -> Option<SwitchDirection> {
    let pressed = |button| buttons.is_newly_pressed(button);
    if pressed(Buttons::LEFT) || (lr_buttons && pressed(Buttons::L)) {
        Some(SwitchDirection::Left)
    } else if pressed(Buttons::RIGHT) || (lr_buttons && pressed(Buttons::R)) {
        Some(SwitchDirection::Right)
    } else {
        None
    }
}

/// `repeated` is `gMain.newAndRepeatedKeys`; only the item list reads it
/// (`ListMenu_ProcessInput` tests `JOY_REPEAT` for Up and Down,
/// `list_menu.c:406-413`). The choice windows test `JOY_NEW`.
fn input_of(
    buttons: ButtonState,
    repeated: Buttons,
    lr_buttons: bool,
    context_columns: Option<usize>,
) -> Option<BagMenuInput> {
    let pressed = |button| buttons.is_newly_pressed(button);
    let left = pressed(Buttons::LEFT) || (lr_buttons && pressed(Buttons::L));
    let right = pressed(Buttons::RIGHT) || (lr_buttons && pressed(Buttons::R));
    match context_columns {
        // `Task_ItemContext_SingleRow` runs `Menu_ProcessInputNoWrap`: A, B,
        // then Up and Down; Left and Right do nothing.
        Some(1) => {
            return if pressed(Buttons::A) {
                Some(BagMenuInput::Confirm)
            } else if pressed(Buttons::B) {
                Some(BagMenuInput::Cancel)
            } else if pressed(Buttons::UP) {
                Some(BagMenuInput::Up)
            } else if pressed(Buttons::DOWN) {
                Some(BagMenuInput::Down)
            } else {
                None
            };
        }
        // `Task_ItemContext_MultipleRows` tests the D-pad (L and R alias Left
        // and Right in L/R mode) before A and B.
        Some(_) => {
            return if pressed(Buttons::UP) {
                Some(BagMenuInput::Up)
            } else if pressed(Buttons::DOWN) {
                Some(BagMenuInput::Down)
            } else if left {
                Some(BagMenuInput::Left)
            } else if right {
                Some(BagMenuInput::Right)
            } else if pressed(Buttons::A) {
                Some(BagMenuInput::Confirm)
            } else if pressed(Buttons::B) {
                Some(BagMenuInput::Cancel)
            } else {
                None
            };
        }
        None => {}
    }
    if left {
        Some(BagMenuInput::Left)
    } else if right {
        Some(BagMenuInput::Right)
    } else if pressed(Buttons::A) {
        Some(BagMenuInput::Confirm)
    } else if pressed(Buttons::B) {
        Some(BagMenuInput::Cancel)
    } else if repeated.intersects(Buttons::UP) {
        Some(BagMenuInput::Up)
    } else if repeated.intersects(Buttons::DOWN) {
        Some(BagMenuInput::Down)
    } else {
        None
    }
}

/// Loads `source`'s pack and opens the screen over `bag`.
///
/// # Errors
///
/// [`BagScreenError`] when the pack fails to load, an entry is missing or
/// malformed, or the engine refuses the request.
pub(crate) fn open(
    source: &crate::pack_source::PackSource,
    bag: &Bag,
    request: BagScreenRequest,
) -> Result<BagScreen, BagScreenError> {
    let pack = source.load()?;
    open_from_pack(&pack, bag, request)
}

fn open_from_pack(
    pack: &assets::AssetPack,
    bag: &Bag,
    request: BagScreenRequest,
) -> Result<BagScreen, BagScreenError> {
    let engine_request = BagMenuRequest {
        mode: match request.mode {
            BagScreenMode::Field => BagMenuMode::Field,
            BagScreenMode::Battle => BagMenuMode::Battle,
        },
        positions: request.positions,
        registered_item: request.registered_item,
        bike_avatar: request.bike_avatar,
        link: request.link,
    };
    let menu = BagMenu::open(bag, engine_request)?;
    let stacks = all_stacks(&menu);
    let chrome = BagChrome::from_pack(
        pack,
        request.window_frame,
        request.female,
        stacks.into_iter(),
    )?;
    Ok(BagScreen {
        chrome,
        menu,
        mode: request.mode,
        registered_item: request.registered_item,
        lr_buttons: request.lr_buttons,
        link_active: request.link.is_some(),
        switch: None,
        arrows: ArrowClock::default(),
        switch_arrows: ArrowClock::default(),
        shake: BagShake::default(),
        bag: bag.clone(),
        menu_request: engine_request,
        swap: None,
        toss: None,
        repeat: KeyRepeat::new(key_repeat::START_DELAY),
        done: None,
        closed_from_context: false,
    })
}

/// Every stack of every pocket, found by walking a copy of the menu through
/// the pockets so the screen decodes exactly the icons it can show.
fn all_stacks(menu: &BagMenu) -> Vec<BagStack> {
    let mut walker = menu.clone();
    let mut stacks = Vec::new();
    for _ in 0..POCKET_COUNT {
        stacks.extend_from_slice(walker.stacks());
        walker.handle_input(BagMenuInput::Right);
    }
    stacks
}

#[cfg(test)]
mod glyph_tests;
#[cfg(test)]
mod pack_fixture;
#[cfg(test)]
mod tests;

/// The synthetic bag pack, for host tests that open the screen through a
/// real pack file.
#[cfg(test)]
pub(crate) mod host_fixture {
    use rendering::Rgb888;

    /// Where the bag picture shows in the Items pocket, in
    /// [`bag_picture_color`].
    pub(crate) const BAG_PICTURE_AT: (usize, usize) = (68, 66);

    /// Ticks a pocket switch runs for.
    pub(crate) const SWITCH_TICKS: u8 = super::SWITCH_TICKS;

    /// The pack bytes with every entry the screen reads, which also carries
    /// the start menu's window frames, message box, normal font and message
    /// inventory.
    pub(crate) fn pack_bytes() -> Vec<u8> {
        let mut entries = super::pack_fixture::entries();
        entries.push(crate::pack_test_support::invented_start_menu_message_entry());
        crate::pack_test_support::pack_bytes_with_fonts(entries)
    }

    /// [`pack_bytes`] without any bag-screen entry, so the start menu opens
    /// and the bag does not.
    pub(crate) fn pack_bytes_without_the_bag_screen() -> Vec<u8> {
        let mut kept: Vec<_> = super::pack_fixture::entries()
            .into_iter()
            .filter(|entry| !entry.id.starts_with("bag/"))
            .collect();
        kept.push(crate::pack_test_support::invented_start_menu_message_entry());
        crate::pack_test_support::pack_bytes_with_fonts(kept)
    }

    /// The colour of the Items pocket's bag picture, a sprite.
    pub(crate) fn bag_picture_color() -> Rgb888 {
        super::pack_fixture::bag_frame_color(1)
    }

    /// The colour of the screen's background tilemap, a background layer.
    pub(crate) const BACKGROUND: Rgb888 = super::pack_fixture::BACKGROUND;
}
