//! I-3 front-end palette fade-wait states, kept apart from `flow.rs` to hold
//! that module within its line-budget convention (`crates/README.md`), the
//! same reason [`super::overworld_phase`] and this file's siblings are their
//! own modules `(oop-boundaries)`. See
//! `flow.rs`'s module docs, "Waiting for the front-end palette fade"
//! section, for the upstream citations and contract both states share.

use platform::{ButtonState, Buttons, Frame};
use rendering::PaletteColorTransform;
use rendering::{Framebuffer, NormalPaletteFade, PaletteFadeStatus, PaletteFadeTarget};

use super::{
    intro, log_game_continued, menu_action, new_game_options_for, title_advance_pressed,
    title_to_main_menu, AnimatedTitle, AppScene, MainMenuAction, MainMenuState, OverworldPhase,
    TitleInit,
};
use crate::frame::to_platform_frame;
use crate::main_menu::{MainMenuItem, MainMenuScene};
use crate::new_game::RngSeedSource;
use engine::save::ButtonMode;

/// [`AppScene::TitleFadeWait`]'s state: the title retained for its
/// unfaded-recovery frame ([`advance_title_fade_wait`]'s own doc comment)
/// alongside the fade whose palettes recompose its last tick toward white.
pub(crate) struct TitleFadeWait {
    title: Box<AnimatedTitle>,
    /// Where the fade leads, fixed by what began it.
    exit: TitleExit,
    /// The cloud-scroll clock, frozen at the last frame before the confirming press: upstream's
    /// confirm branch skips the background counter update (`title_screen.c:782-787, :805-814`),
    /// while [`AnimatedTitle::tick`] (the sprite clock) takes that frame's `AnimateSprites`
    /// step (`title_screen.c:675-681`) before freezing for the rest of the fade.
    background_tick: u32,
    fade: NormalPaletteFade,
}

/// How the title is being left, fixed by what began the white fade.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TitleExit {
    /// A fresh A/Start: `CB2_GoToMainMenu` (`title_screen.c:779-787, :824-828`).
    MainMenu,
    /// The title BGM finished: `CB2_GoToCopyrightScreen`
    /// (`title_screen.c:815-820, :830-834`), which this port answers with a
    /// fresh `CB2_InitTitleScreen`: it has no copyright screen or opening
    /// movie, which upstream runs before the title is installed again
    /// (`intro.c:1054-1057, :1118-1122, :1162-1165`).
    ReplayTitle,
}

impl TitleFadeWait {
    /// The retained title's button mode ([`AnimatedTitle::button_mode`]).
    pub(super) fn button_mode(&self) -> ButtonMode {
        self.title.button_mode()
    }

    /// Whether this wait is the natural-completion return rather than the
    /// main-menu hand-off.
    #[cfg(test)]
    pub(super) fn replays_title(&self) -> bool {
        self.exit == TitleExit::ReplayTitle
    }

    /// The cloud-scroll clock the retained title is composed at.
    #[cfg(test)]
    pub(super) const fn background_tick(&self) -> u32 {
        self.background_tick
    }
}

/// [`AppScene::MainMenuFadeWait`]'s state: the menu retained for its
/// unfaded-recovery frame ([`advance_main_menu_fade_wait`]'s own doc
/// comment), the [`MenuExit`] the press that started the fade chose, and the
/// fade whose palettes recompose the menu toward black (A) or white (B).
pub(crate) struct MainMenuFadeWait {
    pub(crate) state: Box<MainMenuState>,
    exit: MenuExit,
    fade: NormalPaletteFade,
}

/// How the menu is being left, fixed by the press that began the fade.
#[derive(Clone, Copy)]
enum MenuExit {
    /// A: the black fade, then the confirmed [`MainMenuAction`].
    Confirm(MainMenuAction),
    /// B: the white fade, then `CB2_InitTitleScreen`
    /// (`pokeemerald/src/main_menu.c:895-902,1109-1120`).
    Back,
}

impl MainMenuFadeWait {
    /// Whether this wait is the B path back to the title screen.
    #[cfg(test)]
    pub(super) const fn returns_to_title(&self) -> bool {
        matches!(self.exit, MenuExit::Back)
    }
}

/// Upstream's press frame runs two fade updates: `BeginNormalPaletteFade`'s
/// own, then the scene callback's after `RunTasks`
/// (`pokeemerald/src/title_screen.c:675-681`, `main_menu.c:532-538`).
fn begin_on_press_frame(target: PaletteFadeTarget) -> NormalPaletteFade {
    let mut fade = NormalPaletteFade::begin(target);
    let status = fade.update();
    debug_assert_eq!(status, PaletteFadeStatus::Active);
    fade
}

/// The composed backdrop-only `source` frame with the fade's BG blend applied
/// uniformly to every pixel; the frame is a single colour, so this equals
/// fading its palette entry.
fn faded_frame(source: &Framebuffer, fade: &NormalPaletteFade) -> Box<Frame> {
    let blend = fade.bg_blend();
    let mut faded = source.clone();
    for y in 0..source.height() {
        for x in 0..source.width() {
            if let Some(pixel) = source.pixel(x, y) {
                faded.set_pixel(x, y, blend.transform(pixel));
            }
        }
    }
    to_platform_frame(&faded)
}

/// The background clock of the confirming press frame, given the sprite clock `tick` already
/// advanced for it: one step behind, because `Task_TitleScreenPhase3`'s confirm branch skips
/// the cloud counter update while `MainCB2` still animates the sprites
/// (`title_screen.c:675-681, :782-787, :805-814`). A press on the very first frame
/// (`tick == 0`, nothing presented yet) wraps to the pre-Phase3 clock, whose scroll is 0 --
/// the same offset as frame 0.
pub(super) const fn confirm_background_tick(tick: u32) -> u32 {
    tick.wrapping_sub(1)
}

/// The retained title recomposed from `fade`'s palettes: clouds at `background_tick`, sprites
/// at the title's own frozen tick.
fn faded_title_frame(
    title: &AnimatedTitle,
    background_tick: u32,
    fade: &NormalPaletteFade,
) -> Box<Frame> {
    to_platform_frame(&title.scene.compose_split_with_palette(
        background_tick,
        title.tick,
        fade.palette_stage(),
    ))
}

/// The retained menu recomposed from `fade`'s palettes. The B path's `WIN0`
/// covers the whole screen, so none of its windows are darkened
/// (`MainMenuScene::compose_with_open_window`).
fn faded_menu_frame(state: &MainMenuState, exit: MenuExit, fade: &NormalPaletteFade) -> Box<Frame> {
    let palette = fade.palette_stage();
    to_platform_frame(&match exit {
        MenuExit::Confirm(_) => state.scene.compose_with_palette(palette),
        MenuExit::Back => state.scene.compose_with_open_window(palette),
    })
}

/// The [`AppScene::Title`] arm of [`super::advance_scene`], in
/// `Task_TitleScreenPhase3`'s branch order (`title_screen.c:779-821`): a fresh
/// advance press begins the white fade over the just-composed frame and hands
/// off to [`AppScene::TitleFadeWait`] for the main menu; the held cheat combos
/// come next (their screens are not modelled, so they only keep the title);
/// and otherwise a finished title song (`title_song_complete`, the BGM
/// player's status reading zero, `:815`) begins the same white fade toward
/// [`TitleExit::ReplayTitle`]. That last branch runs after the cloud counter
/// update, so it keeps the current clock, unlike the confirm press.
pub(super) fn advance_title(
    mut title: Box<AnimatedTitle>,
    buttons: ButtonState,
    title_song_complete: bool,
) -> (AppScene, Box<Frame>) {
    if title.presented {
        title.tick = title.tick.wrapping_add(1);
    }
    title.presented = true;

    let exit = if title_advance_pressed(buttons) {
        // The sprite clock above has already taken this frame's `AnimateSprites` step; the
        // clouds keep the previous frame's offset (`confirm_background_tick`).
        Some((TitleExit::MainMenu, confirm_background_tick(title.tick)))
    } else if title_song_complete && !cheat_combo_held(buttons) {
        Some((TitleExit::ReplayTitle, title.tick))
    } else {
        None
    };
    if let Some((exit, background_tick)) = exit {
        let fade = begin_on_press_frame(PaletteFadeTarget::White);
        let frame = faded_title_frame(&title, background_tick, &fade);
        return (
            AppScene::TitleFadeWait(Box::new(TitleFadeWait {
                title,
                exit,
                background_tick,
                fade,
            })),
            frame,
        );
    }

    let frame = to_platform_frame(&title.scene.compose(title.tick));
    (AppScene::Title(title), frame)
}

/// Whether a held cheat combo claims this frame ahead of the song-end branch:
/// all three contain B+SELECT (`title_screen.c:39-41`), and the RTC one falls
/// through to the Berry one when it is not eligible (`:793-805`).
fn cheat_combo_held(buttons: ButtonState) -> bool {
    buttons.is_held(Buttons::B) && buttons.is_held(Buttons::SELECT)
}

/// The [`AppScene::TitleFadeWait`] arm of [`super::advance_scene`]. The
/// main-menu exit's done frame hands off to [`AppScene::MainMenuFadeIn`] on a
/// white frame: upstream's `CB2_GoToMainMenu` only installs the next callback
/// (`pokeemerald/src/title_screen.c:824-828`), and `InitMainMenu(FALSE)`'s
/// white fade-in and setup tasks run from there
/// ([`MainMenuFadeIn::from_title`]). The replay exit hands off on the call
/// whose update reports done, because `CB2_GoToCopyrightScreen` installs the
/// next callback in that same call (`:830-834`): the fresh initializer's white
/// frame is presented there, and its state 0 runs on the next.
pub(super) fn advance_title_fade_wait(
    mut wait: Box<TitleFadeWait>,
    pack_source: &crate::pack_source::PackSource,
) -> (AppScene, Box<Frame>) {
    if wait.exit == TitleExit::MainMenu && wait.fade.is_done() {
        let background_tick = wait.background_tick;
        return match title_to_main_menu(pack_source, wait.title) {
            Ok(result) => result,
            Err(title) => {
                let frame = to_platform_frame(&title.scene.compose_split_with_palette(
                    background_tick,
                    title.tick,
                    rendering::PaletteStage::default(),
                ));
                (AppScene::Title(title), frame)
            }
        };
    }
    let status = wait.fade.update();
    if wait.exit == TitleExit::ReplayTitle && status == PaletteFadeStatus::Done {
        let AnimatedTitle { scene, saved, .. } = *wait.title;
        let (init, frame) = TitleInit::new(scene, saved);
        return (AppScene::TitleInit(Box::new(init)), frame);
    }
    let frame = faded_title_frame(&wait.title, wait.background_tick, &wait.fade);
    (AppScene::TitleFadeWait(wait), frame)
}

/// The [`AppScene::MainMenu`] arm of [`super::advance_scene`]: a fresh A
/// over `NEW GAME`/`CONTINUE` begins the black fade and hands off to
/// [`AppScene::MainMenuFadeWait`] instead of dispatching [`MainMenuAction`]
/// directly -- `OPTION` included, whose action opens the Options screen -- and a successful
/// Up/Down hands off to [`AppScene::MainMenuHighlight`].
pub(super) fn advance_main_menu(
    state: Box<MainMenuState>,
    buttons: ButtonState,
) -> (AppScene, Box<Frame>) {
    if buttons.is_newly_pressed(Buttons::A) {
        // A pure decision, not an inline match, so the item -> action
        // mapping is pinned by a pack-less test -- see `menu_action`'s own
        // doc comment.
        let action = menu_action(state.scene.selected());
        return begin_menu_exit(state, MenuExit::Confirm(action), PaletteFadeTarget::Black);
    } else if buttons.is_newly_pressed(Buttons::B) {
        // Checked after A and ahead of the D-pad (`main_menu.c:895-902`), so
        // B with a direction cancels rather than navigates. Upstream also
        // plays `SE_SELECT` here; the port models no sound effects yet.
        return begin_menu_exit(state, MenuExit::Back, PaletteFadeTarget::White);
    } else if buttons.is_newly_pressed(Buttons::UP) && state.scene.can_move_up() {
        // Upstream guards each arm (`main_menu.c:903`, `:915`), so a blocked
        // Up falls through to Down when both are newly pressed together.
        return navigate(state, MainMenuScene::move_up);
    } else if buttons.is_newly_pressed(Buttons::DOWN) && state.scene.can_move_down() {
        return navigate(state, MainMenuScene::move_down);
    }
    let frame = state.scene.compose_frame();
    (AppScene::MainMenu(state), frame)
}

/// The press frame of either exit: begins `target`'s fade and presents its
/// first update over the retained menu.
fn begin_menu_exit(
    state: Box<MainMenuState>,
    exit: MenuExit,
    target: PaletteFadeTarget,
) -> (AppScene, Box<Frame>) {
    let fade = begin_on_press_frame(target);
    let frame = faded_menu_frame(&state, exit, &fade);
    (
        AppScene::MainMenuFadeWait(Box::new(MainMenuFadeWait { state, exit, fade })),
        frame,
    )
}

/// Moves the selection but presents the prior highlight, then hands off to
/// [`AppScene::MainMenuHighlight`]: upstream's input task only schedules the
/// redraw callback (`main_menu.c:930-933`), so the new highlight appears a
/// frame later with input ignored.
fn navigate(
    mut state: Box<MainMenuState>,
    movement: fn(&mut MainMenuScene),
) -> (AppScene, Box<Frame>) {
    let frame = state.scene.compose_frame();
    movement(&mut state.scene);
    (AppScene::MainMenuHighlight(state), frame)
}

/// The [`AppScene::MainMenuFadeWait`] arm of [`super::advance_scene`]. The
/// done frame still presents the faded menu: upstream's task polls
/// `gPaletteFade.active` before that frame's update
/// (`pokeemerald/src/main_menu.c:532-538`, `:936-943`).
pub(super) fn advance_main_menu_fade_wait(
    mut wait: Box<MainMenuFadeWait>,
    pack_source: crate::pack_source::PackSource,
    seeds: RngSeedSource,
) -> (AppScene, Box<Frame>) {
    if wait.fade.is_done() {
        let action = match wait.exit {
            MenuExit::Back => return main_menu_to_title(wait.state, &pack_source),
            MenuExit::Confirm(action) => action,
        };
        if matches!(action, MainMenuAction::Options) {
            return match super::options::open(&pack_source, wait.state) {
                Ok(result) => result,
                Err(state) => {
                    let frame = state.scene.compose_frame();
                    (AppScene::MainMenu(state), frame)
                }
            };
        }
        if let Some(result) = dispatch_main_menu_action(action, pack_source, seeds, &wait.state) {
            return result;
        }
        let frame = wait.state.scene.compose_frame();
        return (AppScene::MainMenu(wait.state), frame);
    }
    wait.fade.update();
    let frame = faded_menu_frame(&wait.state, wait.exit, &wait.fade);
    (AppScene::MainMenuFadeWait(wait), frame)
}

/// `Task_HandleMainMenuBPressed`'s hand-off once the white fade is done:
/// `SetMainCallback2(CB2_InitTitleScreen)` (`pokeemerald/src/main_menu.c:1109-1120`).
/// The title is rebuilt from `pack_source` and the menu is dropped. This frame
/// only installs the initializer, so it presents the fully white fade;
/// [`AppScene::TitleInit`] runs the setup frames and the white fade-in from the
/// next one, starting `mus_title` on its state 4 (`App::step`).
///
/// A failed pack load is logged once and leaves the menu as it was, like
/// [`title_to_main_menu`].
fn main_menu_to_title(
    state: Box<MainMenuState>,
    pack_source: &crate::pack_source::PackSource,
) -> (AppScene, Box<Frame>) {
    let loaded = pack_source
        .load()
        .map_err(crate::title::TitleSceneError::from)
        .and_then(|pack| crate::title::TitleScene::from_pack(&pack));
    match loaded {
        Ok(scene) => {
            // The session save travels with the title (`AnimatedTitle`'s
            // field docs).
            let (init, frame) = TitleInit::new(scene, state.saved);
            (AppScene::TitleInit(Box::new(init)), frame)
        }
        Err(err) => {
            eprintln!("{err} -- staying on the main menu");
            let frame = state.scene.compose_frame();
            (AppScene::MainMenu(state), frame)
        }
    }
}

/// [`AppScene::MainMenuFadeIn`]'s state: the rebuilt menu, held back while
/// the fade-in reveals the bare backdrop and upstream's setup tasks run.
///
/// `InitMainMenu` clears VRAM and fades in with no window drawn: from black
/// after the Options screen (`InitMainMenu(TRUE)`) and from white after the
/// title (`InitMainMenu(FALSE)`). Once the fade ends, each task hands off to
/// the next one frame later: the save check, the battery check, then the
/// window drawing. The highlight and the first input poll follow in
/// [`AppScene::MainMenuHighlight`] and [`AppScene::MainMenu`]
/// (`pokeemerald/src/main_menu.c:556-650,583-588,619-711,740-888`). Only the
/// intact-save, no-RTC-error path is modelled.
pub(crate) struct MainMenuFadeIn {
    state: Box<MainMenuState>,
    source: Framebuffer,
    /// The colour the fade-in starts from.
    from: PaletteFadeTarget,
    phase: SetupPhase,
}

/// What the next [`advance_main_menu_fade_in`] call does.
enum SetupPhase {
    /// The Options return's handoff frame is over: the fade begins on this one.
    BeginFade,
    /// Advancing the fade; observing it done is `Task_MainMenuCheckSaveFile`.
    Fading(NormalPaletteFade),
    /// `Task_MainMenuCheckBattery`.
    CheckBattery,
    /// `Task_DisplayMainMenu`.
    DisplayMenu,
}

impl MainMenuFadeIn {
    /// The retained save's committed `optionsButtonMode`.
    pub(super) fn button_mode(&self) -> engine::save::ButtonMode {
        self.state.saved.block2.options_button_mode
    }

    /// The item the retained menu has selected.
    pub(crate) fn selected(&self) -> MainMenuItem {
        self.state.scene.selected()
    }

    /// Hands off from the Options screen: a black frame, with the fade to
    /// follow on the next one -- `Task_OptionMenuFadeOut` sees the fade done
    /// a frame after its last update (`pokeemerald/src/main_menu.c:583-586`,
    /// `option_menu.c:137-142,364-372`).
    pub(super) fn begin(state: Box<MainMenuState>) -> (Self, Box<Frame>) {
        let source = state.scene.compose_backdrop();
        let frame = faded_frame(
            &source,
            &NormalPaletteFade::begin_in(PaletteFadeTarget::Black),
        );
        (
            Self {
                state,
                source,
                from: PaletteFadeTarget::Black,
                phase: SetupPhase::BeginFade,
            },
            frame,
        )
    }

    /// Hands off from the title's white fade-out, on the frame that fade's
    /// last update reports done: that update installs `CB2_InitMainMenu`
    /// (`pokeemerald/src/title_screen.c:824-828`), so this frame is
    /// `InitMainMenu(FALSE)`, which begins the white fade-in
    /// (`pokeemerald/src/main_menu.c:587-588`). The frame is still white.
    pub(super) fn from_title(state: Box<MainMenuState>) -> (Self, Box<Frame>) {
        let source = state.scene.compose_backdrop();
        let fade = NormalPaletteFade::begin_in(PaletteFadeTarget::White);
        let frame = faded_frame(&source, &fade);
        (
            Self {
                state,
                source,
                from: PaletteFadeTarget::White,
                phase: SetupPhase::Fading(fade),
            },
            frame,
        )
    }
}

/// The [`AppScene::MainMenuFadeIn`] arm of [`super::advance_scene`]: input
/// is ignored through the fade and the setup tasks, and the windows are drawn
/// on the second frame after the fade ends.
pub(super) fn advance_main_menu_fade_in(mut wait: Box<MainMenuFadeIn>) -> (AppScene, Box<Frame>) {
    match &mut wait.phase {
        SetupPhase::BeginFade => {
            let fade = NormalPaletteFade::begin_in(wait.from);
            let frame = faded_frame(&wait.source, &fade);
            wait.phase = SetupPhase::Fading(fade);
            (AppScene::MainMenuFadeIn(wait), frame)
        }
        SetupPhase::Fading(fade) if fade.is_done() => {
            wait.phase = SetupPhase::CheckBattery;
            let frame = to_platform_frame(&wait.source);
            (AppScene::MainMenuFadeIn(wait), frame)
        }
        SetupPhase::Fading(fade) => {
            fade.update();
            let frame = faded_frame(&wait.source, fade);
            (AppScene::MainMenuFadeIn(wait), frame)
        }
        SetupPhase::CheckBattery => {
            wait.phase = SetupPhase::DisplayMenu;
            let frame = to_platform_frame(&wait.source);
            (AppScene::MainMenuFadeIn(wait), frame)
        }
        SetupPhase::DisplayMenu => {
            let frame = to_platform_frame(&wait.state.scene.compose_before_highlight());
            (AppScene::MainMenuHighlight(wait.state), frame)
        }
    }
}

/// Dispatches the [`MainMenuAction`] a press confirmed before the fade
/// began, once [`advance_main_menu_fade_wait`] observes it done. `state` is
/// borrowed, not consumed, so a failed dispatch leaves the caller free to
/// restore the menu from it unchanged, mirroring [`title_to_main_menu`]'s
/// `None`-on-failure contract.
///
/// Returns `None`, after logging, for a failed load/resume, and for
/// [`MainMenuAction::None`] (unreachable here -- only `NewGame`/`Continue`
/// ever enter [`AppScene::MainMenuFadeWait`]).
fn dispatch_main_menu_action(
    action: MainMenuAction,
    pack_source: crate::pack_source::PackSource,
    seeds: RngSeedSource,
    state: &MainMenuState,
) -> Option<(AppScene, Box<Frame>)> {
    match action {
        MainMenuAction::NewGame => {
            match intro::load(&pack_source, new_game_options_for(&state.saved)) {
                Ok(intro_scene) => {
                    let frame = intro_scene.compose_frame();
                    Some((AppScene::Intro(Box::new(intro_scene)), frame))
                }
                Err(err) => {
                    eprintln!("intro: {err} -- staying on the main menu");
                    None
                }
            }
        }
        // `ACTION_CONTINUE` (`main_menu.c:1064-1069`) ->
        // `CB2_ContinueSavedGame`. The blocks are cloned out of `state`
        // rather than moved, because a failed continue must leave the menu
        // exactly as it was -- still offering `CONTINUE`, still holding the
        // save it could not resume.
        MainMenuAction::Continue => {
            let (block1, block2) = (state.saved.block1.clone(), state.saved.block2.clone());
            match OverworldPhase::continue_saved_game_seeded(
                pack_source,
                block1,
                block2,
                seeds.draw(),
            ) {
                Ok(phase) => {
                    log_game_continued(&phase);
                    let frame = phase.compose_frame();
                    Some((AppScene::Overworld(Box::new(phase)), frame))
                }
                Err(err) => {
                    eprintln!("{err} -- staying on the main menu");
                    None
                }
            }
        }
        MainMenuAction::Options => None,
    }
}
