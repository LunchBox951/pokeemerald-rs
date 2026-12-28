//! The boot shell's top-level owned type (I-1; I-2):
//! wires `platform`'s window/input/pacing loop to a composed `rendering`
//! scene, converting and presenting each frame.
//!
//! [`App`] is intentionally the only thing `main` touches (`main` stays
//! thin, see the crate root docs) `(oop-boundaries)` -- this is the shell
//! the game-flow state machine and save medium plug into (the "Game flow"
//! section below) and that holds the audio session (the `music` field's
//! docs).
//!
//! [`App::new_headless`] plus [`App::step`] (F-3, V-1) are the seam `xtask`'s
//! `e2e --suite smoke` run drives in-process: the exact same per-frame loop
//! body as [`App::run`], just against `platform`'s null window backend
//! instead of a real one (see `platform::Platform::new_headless`).
//! [`App::new_headless`] always composes the I-1 synthetic [`BootScene`]
//! (never the real title screen) so that suite's no-local-pack CI behaviour
//! stays exactly as it was before I-2 -- see [`crate::title`]'s module docs
//! for the real title screen, which only [`App::new`] (the real windowed
//! entry point) and [`App::new_headless_real`] compose.
//!
//! [`App::set_headless_buttons`] and [`App::state`] complete the F-3
//! scenario seam: a runner supplies per-frame held buttons to the null
//! platform, calls the unchanged production [`App::step`] entry point, and
//! asserts stable high-level [`AppState`] milestones without gaining access
//! to the owned flow scenes.
//!
//! # Animating the real title screen (I-2)
//!
//! Before the animation, `CB2_InitTitleScreen`'s 35 callback frames run
//! (`crate::flow`'s `title_init` docs): setup frames on white, a white
//! fade-in, and `mus_title` starting on the fifth. The first [`App::step`]
//! is the first of them, and a press is read only from the 36th, where it
//! only skips the title's opening phases: the press that leaves the title is a
//! later fresh one (`crate::flow`'s `title_task` docs).
//!
//! [`crate::title::TitleScene::compose`] takes a `frame` counter (the same
//! deterministic, wall-clock-free counter [`crate::title`]'s module docs
//! describe): [`App::new`] keeps the loaded [`TitleScene`] alive alongside a
//! running tick count, and every [`App::step`] recomposes the *next* tick's
//! frame right after presenting the current one -- so the windowed title
//! screen animates (cloud scroll, "Press Start" blink) using exactly the
//! same [`TitleScene::compose`] calls this crate's
//! tests and `xtask`'s smoke suite exercise headlessly, just one call per
//! real frame instead of at two fixed indices.
//!
//! # Game flow: title -> main menu -> intro -> overworld (I-3)
//!
//! [`App::new`]'s real (windowed) path is a small state machine owned by
//! [`crate::flow`]: every [`App::step`] hands the current
//! [`crate::flow::AppScene`] to [`crate::flow::advance_scene`], which
//! advances it by one frame and returns the (possibly transitioned) next
//! scene plus its composed frame. See [`crate::flow`]'s module docs for
//! the full title -> main menu -> intro -> overworld transition diagram and
//! its "log-or-ignore is fine" failure policy for a transition's own pack
//! load.
//!
//! [`App`] also owns the session's save medium (I-6): the
//! [`SaveSlot`] it hands to every [`crate::flow::advance_scene`] call. This
//! shell never touches save state itself -- the boot read happens on the
//! `Title` -> `MainMenu` transition and the write behind the field start
//! menu's `SAVE` action, both inside [`crate::flow`] (see its module docs
//! for both ends). Closing the window writes nothing, exactly as closing a
//! GBA's lid does.
//!
//! # The headless real-boot check (I-2)
//!
//! The single home for this rationale: the items below cross-reference it
//! rather than restating it `(lean-docs)`.
//!
//! ## Which code the tests actually run
//!
//! [`App::new`]'s whole body lives in the private `App::boot` -- load and
//! compose the real title screen, open a platform backend (passed in as a
//! closure), `App::assemble` the two -- leaving [`App::new`] itself that
//! closure (`Platform::new`) and nothing else. What covers it, in this
//! module's `tests` submodule:
//!
//! - `tests::real_pack_boots_to_the_title_screen_through_app_boot` reaches
//!   `boot` via [`App::new_headless_real`], i.e. with
//!   `Platform::new_headless`, so every construction step [`App::new`]
//!   performs runs under test. The one line it cannot run is `Platform::new`
//!   itself: no CI job may open an OS window.
//! - `tests::without_a_pack_app_new_fails_the_load_before_opening_a_window`
//!   calls the real, production-compiled [`App::new`] -- the exact function
//!   `main` calls -- where there is no extracted pack, so it must fail in
//!   the load and never reach `Platform::new`. That is the wrapper's
//!   *delegation* coverage: an [`App::new`] that stopped handing off to
//!   `boot` fails it. Deliberately *not* a `#[cfg(test)]`-substituted
//!   opener, which would make the [`App::new`] under test a different
//!   compilation from the shipped one.
//! - `tests::boot_opens_no_platform_when_the_title_screen_fails_to_load`
//!   and `tests::real_pack_boot_propagates_a_platform_opener_error` are the
//!   deterministic proof of the "no window is flashed open when the pack is
//!   missing" ordering, passing `boot` openers that record whether they ran
//!   (never, when the load fails) and that fail (surfacing as
//!   [`AppError::Platform`], so the opener *is* reached once the load
//!   succeeds). Ordering is checked here, at the seam, rather than through
//!   [`App::new`], where a reordered open would only misbehave on a machine
//!   with no display -- and where a `cfg(test)` headless opener would hide
//!   it entirely, since such an opener cannot fail.
//!
//! ## What the boot check asserts
//!
//! It drives [`App::step`] (pump input, advance `flow::advance_scene`'s
//! title arm, pace, present) and compares against title frames composed
//! independently via [`title::load_repo`], so no assertion can pass by
//! comparing a value with itself. The presented-frame assertions read
//! `platform::Platform::last_presented` -- the frame the null backend
//! actually received -- rather than [`App::frame`], which `step` sets
//! *before* presenting and which would therefore stay convincing even if
//! `present` were never called at all.
//!
//! Before the animation, it checks the 35 initializer steps: the white
//! frames, and the title unfaded from the 30th step. Ticks are then counted
//! from the first `MainCB2` step (the 36th overall) and asserted at 0 (that
//! step), 2 (the third), 13 and 14 (the fourteenth and fifteenth, checked
//! back to back). [`crate::title`]'s
//! animation is coarse -- the clouds move once every four ticks, "Press
//! Start" blinks every sixteen -- so most adjacent ticks compose
//! bit-identical frames; tick 14 is where both change together (the clouds'
//! and the banner's frame-zero origins share the same upstream tick), which
//! is exactly why comparing only tick 14 against a single
//! neighbour cannot pin the counter both ways. Tick 13 differs from tick 14
//! (asserted below), so checking the fourteenth step against tick 13 and the
//! fifteenth against tick 14 pins the counter in both directions: an `App`
//! running one tick behind repeats tick 13's frame at the fifteenth step
//! (caught against tick 14); one tick ahead skips straight to tick 14's
//! frame at the fourteenth step (caught against tick 13).
//!
//! This is the evidence for I-2 "boots to the title screen". Before it, the
//! pack-backed title coverage (`animated_frame_returns_the_presented_tick`,
//! `xtask`'s `check_title_screen`, [`crate::title`]'s own tests) built the
//! scene directly, through [`title::load_repo`] or `TitleScene::from_pack`,
//! and called `compose` on it, going through neither construction nor
//! presentation.

use platform::{ButtonState, Buttons, Frame, Platform, PlatformError};

use crate::flow::{self, AppScene, TitleInit};
use crate::frame::to_platform_frame;
use crate::game_save::SaveSlot;
use crate::main_menu::MainMenuItem;
use crate::music::{FanfareId, MusicContext, MusicError, MusicSession};
use crate::new_game::RngSeedSource;
use crate::scene::BootScene;
use crate::title::{self, TitleSceneError};
use battle::BattleOutcome;
use engine::save::SaveFileError;

/// Compose a fresh [`BootScene`] into a `platform`-ready frame.
///
/// The synthetic placeholder scene: only [`App::new_headless`] uses this
/// now (see the module docs) -- it exists purely so headless tests and
/// `xtask`'s smoke suite keep a scene to render when no asset pack has been
/// extracted, without depending on one.
fn compose_boot_frame() -> Box<Frame> {
    to_platform_frame(&BootScene::new().compose())
}

/// Why [`App::new`] failed to start.
///
/// Concrete per-crate enum `(oop-boundaries)` -- no `anyhow`. Wraps both
/// halves of startup: opening the platform window, and loading/decoding the
/// real title screen ([`crate::title::load_default`]). The latter is the
/// I-2 "missing pack" diagnostic: [`AppError::Title`] with
/// [`TitleSceneError::is_pack_missing`] true prints exactly what to run
/// (`--import-rom <rom>` for a player, `./init.sh` then `cargo xtask
/// extract` for a developer) and lets `main` exit cleanly --
/// no panic, no window ever opened.
#[derive(Debug)]
pub enum AppError {
    /// Opening the platform window/event loop failed.
    Platform(PlatformError),
    /// Loading or decoding the real title screen failed -- see
    /// [`TitleSceneError`], most commonly "no pack extracted yet".
    Title(TitleSceneError),
    /// The save medium a caller asked for could not be opened -- see
    /// [`App::new_headless_real_at`].
    Save(SaveFileError),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Platform(err) => write!(f, "{err}"),
            Self::Title(err) => write!(f, "{err}"),
            Self::Save(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<PlatformError> for AppError {
    fn from(err: PlatformError) -> Self {
        Self::Platform(err)
    }
}

impl From<SaveFileError> for AppError {
    fn from(err: SaveFileError) -> Self {
        Self::Save(err)
    }
}

impl From<TitleSceneError> for AppError {
    fn from(err: TitleSceneError) -> Self {
        Self::Title(err)
    }
}

/// A stable, read-only milestone in the running [`App`] flow.
///
/// Scenarios assert these states after driving the production
/// [`App::step`] loop; the owned scene objects remain private. Battle
/// variants distinguish the three modes that temporarily freeze overworld
/// movement, which lets I-7's `boot-to-first-fight` scenario prove it
/// reached the scripted fight rather than merely Route 101, and (issue
/// #248) a Route 103 rival-battle scenario prove the same for that fight.
///
/// The battle variants share one edge-frame timing a scenario script must
/// account for: the fight is scheduled at the end of the [`App::step`]
/// call whose movement triggered it (before any turn has run), so that
/// landing frame already reports [`AppState::WildBattle`] /
/// [`AppState::FirstBattle`] / [`AppState::TrainerBattle`] -- and the step
/// that finishes the battle clears the battle slot, so the concluding frame
/// reports [`AppState::Overworld`] again. A battle finishes only once its last
/// message is answered and its hold has elapsed. Assert battle states on the
/// triggering frame, not on the frame the fight finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    /// The pack-free synthetic scene built by [`App::new_headless`].
    SyntheticBoot,
    /// The real animated title screen, including its front-end fade-wait
    /// state (I-3, issue #1329: [`crate::flow::AppScene::TitleFadeWait`]) --
    /// this milestone does not distinguish a title still animating from one
    /// fading toward the main menu.
    Title,
    /// The main menu and its current selection, including its highlight-only
    /// step (I-3, issue #2223: [`crate::flow::AppScene::MainMenuHighlight`])
    /// and front-end fade-wait state (I-3, issue #1329:
    /// [`crate::flow::AppScene::MainMenuFadeWait`]) -- this milestone does
    /// not distinguish a menu awaiting input from one already fading toward
    /// its confirmed selection.
    MainMenu(MainMenuItem),
    /// The Options screen (I-6), including its fades.
    Options,
    /// Birch's new-game introduction.
    Intro,
    /// The introduction finished, but loading the overworld failed.
    OverworldLoadFailed,
    /// Ordinary overworld movement and interactions.
    Overworld,
    /// A random wild encounter is running inside the overworld phase
    /// (edge-frame timing: enum docs above).
    WildBattle,
    /// Route 101's scripted first battle is running inside the overworld
    /// phase (edge-frame timing: enum docs above).
    FirstBattle,
    /// A trainer battle -- the Route 103 rival or one of Route 103's own
    /// sight trainers -- is running inside the overworld phase (edge-frame timing: enum docs above). The two share
    /// one variant: both are `BATTLE_TYPE_TRAINER` fights indistinguishable
    /// from outside the overworld phase, and [`App::rival_battle_outcome`]/
    /// [`App::sight_trainer_battle_outcome`] are what tell a caller which one
    /// just concluded.
    TrainerBattle,
}

/// The GBA button names in [`Buttons`] bit order, used only to format a
/// human-readable input log line (see [`describe_newly_pressed`]).
const BUTTON_NAMES: [(Buttons, &str); 10] = [
    (Buttons::A, "A"),
    (Buttons::B, "B"),
    (Buttons::SELECT, "SELECT"),
    (Buttons::START, "START"),
    (Buttons::RIGHT, "RIGHT"),
    (Buttons::LEFT, "LEFT"),
    (Buttons::UP, "UP"),
    (Buttons::DOWN, "DOWN"),
    (Buttons::R, "R"),
    (Buttons::L, "L"),
];

/// The running game shell: an open window (or, headlessly, `platform`'s null
/// backend) and the current scene's already-composed frame, presented
/// unchanged every frame.
///
/// Game-flow state lives in the `scene` field below (`crate::flow`'s
/// `AppScene`, advanced by `advance_scene`); battle state sits inside
/// the overworld phase
/// (`crate::flow::overworld_phase`, which owns the overworld scene and
/// documents the battle dispatch). [`App::new`] composes
/// the real title screen and keeps it animating every frame (module docs'
/// "Animating the real title screen" section); [`App::new_headless`]'s
/// synthetic [`BootScene`] stays a fixed placeholder, unchanged from before
/// I-2.
pub struct App {
    platform: Platform,
    frame: Box<Frame>,
    /// The real game-flow state ([`crate::flow`], module docs' "Game flow"
    /// section) -- `None` for a headless `App` (module docs), whose
    /// [`BootScene`] frame never changes.
    scene: Option<AppScene>,
    /// This session's save medium (I-6, issues #214/#232): read once at
    /// boot by [`compose_title_scene`], before the title's first frame,
    /// into the [`crate::flow::AnimatedTitle`]'s retained `SavedGame` (as
    /// upstream's copyright screen reads it ahead of the title,
    /// `pokeemerald/src/intro.c:1147-1156`) -- the `Title` -> `MainMenu`
    /// transition hands that same `SavedGame` on rather than reading again
    /// -- and written by the field start menu's `SAVE` action. Owned here,
    /// at the one place with a whole-session
    /// lifetime, and passed down `(oop-boundaries)` -- upstream's
    /// equivalent is flash plus the `gSaveCounter`/`gLastWrittenSector`
    /// globals.
    save_slot: SaveSlot,
    /// The audio session. It holds the title-screen BGM (S-3)
    /// from the initializer's state-4 frame ([`Self::restart_title_music`])
    /// through [`AppScene::Title`] and its post-title fade/drain (see
    /// [`Self::advance_music`]), and after that is opened again only for a
    /// fanfare a scene asks for ([`Self::play_fanfare`]). `None` otherwise,
    /// and throughout for an `App` that plays no audio. Best-effort: a
    /// missing pack or audio device silences the sound rather than failing
    /// the whole boot (module docs' "log-or-ignore is fine" policy, issue
    /// #70).
    music: Option<MusicSession>,
    /// This session's carried-forward reverb level ([`MusicContext`]'s own
    /// docs), threaded through every [`Self::start_title_music`] call so a
    /// title BGM whose header leaves reverb unset inherits whatever the
    /// previous song in this session left configured, matching upstream's
    /// `gMPlayReverb` never resetting between `m4aSongNumStart` calls.
    music_context: MusicContext,
    /// Where every scene load [`crate::flow::advance_scene`] performs -- and
    /// [`Self::start_title_music`]'s own second pack load -- reads
    /// from (issue #412): [`crate::pack_source::PackSource::Runtime`] for
    /// [`Self::new`], [`crate::pack_source::PackSource::Repo`] for
    /// [`Self::new_headless_real`] -- resolved once here, at construction,
    /// and threaded down through every [`Self::step`] call rather than a
    /// process-wide `$POKEEMERALD_PACK` override (`crates/README.md`'s
    /// `no-global-mutable-state` convention). Unused by [`Self::new_headless`],
    /// whose synthetic [`BootScene`] frame never advances through `flow` at
    /// all.
    pack_source: crate::pack_source::PackSource,
    /// Where this `App`'s audio goes: the title BGM, started by
    /// [`Self::restart_title_music`] on `CB2_InitTitleScreen`'s state 4
    /// (`pokeemerald/src/title_screen.c:662`), and a later fanfare.
    session_audio: SessionAudio,
    /// Where each new game's and continue's RNG seed comes from
    /// ([`RngSeedSource`]): [`RngSeedSource::Entropy`] for [`Self::new`], the
    /// real window, so adventures do not share one trainer ID and field
    /// stream (upstream's `SeedRngAndSetTrainerId` timer read,
    /// `pokeemerald/src/main.c:208-214`); [`RngSeedSource::FIXED`] for every
    /// headless `App`, whose scripted scenarios promise fixed inputs.
    seeds: RngSeedSource,
}

/// The seed source of the real window ([`App::new`]), a fresh draw per new
/// game and continue; every headless `App` keeps [`RngSeedSource::FIXED`].
const WINDOWED_SEEDS: RngSeedSource = RngSeedSource::Entropy;

/// The audio output a session opens, mirroring how the `App` was
/// constructed: the real device ([`App::new`]), the null backend (the test
/// constructors that play audio), or none (every other headless constructor,
/// which never does).
#[derive(Clone, Copy)]
pub(crate) enum SessionAudio {
    Disabled,
    Device,
    #[cfg(test)]
    Null,
}

/// Wrap an already-loaded [`title::TitleScene`] in `CB2_InitTitleScreen`'s
/// initializer (I-2) as the `(frame, scene)` pair [`App::new`] (and its
/// headless test counterparts) store: a white frame, and the fresh
/// [`AppScene::TitleInit`] whose first [`App::step`] is state 0. The scene
/// settles into [`AppScene::Title`] 35 steps later (`flow`'s `title_init`
/// docs).
///
/// The one production spot that builds the boot title, so [`App::boot`]
/// (which also loads the scene) and [`App::new_headless_animated`] (which
/// takes an already-loaded scene, for tests that need their own reference
/// copy to compare ticks against) never hand-write this twice
/// `(oop-boundaries)`.
///
/// The boot load of `save_slot` runs here, before the title's first frame, as
/// upstream's copyright screen reads the save ahead of the title; the title
/// carries it ([`TitleInit::boot`]).
fn compose_title_scene(
    scene: title::TitleScene,
    save_slot: &mut SaveSlot,
) -> (Box<Frame>, AppScene) {
    let (init, frame) = TitleInit::boot(scene, save_slot);
    (frame, AppScene::TitleInit(Box::new(init)))
}

impl App {
    /// Move an already-loaded `(frame, scene)` pair (from [`App::boot`] or
    /// [`compose_title_scene`]) into a running `App` around `platform`.
    ///
    /// The *only* place a real-game-flow `App` is assembled, so [`App::new`]
    /// and its headless counterparts cannot drift apart in what they store
    /// `(oop-boundaries)` -- and so this struct literal is code the I-2
    /// real-boot check (module docs) runs.
    fn assemble(
        platform: Platform,
        (frame, scene): (Box<Frame>, AppScene),
        save_slot: SaveSlot,
        pack_source: crate::pack_source::PackSource,
    ) -> Self {
        Self {
            platform,
            frame,
            scene: Some(scene),
            save_slot,
            music: None,
            music_context: MusicContext::new(),
            pack_source,
            session_audio: SessionAudio::Disabled,
            seeds: RngSeedSource::FIXED,
        }
    }

    /// The whole of [`App::new`]'s body: load and compose the real title
    /// screen (I-2), open a platform backend via `open_platform`, and
    /// assemble the two around the save medium from `open_save_slot`.
    ///
    /// Loads *before* calling `open_platform`, so a missing pack (or any
    /// other title-screen error) is surfaced cleanly without ever flashing a
    /// window open first. Taking the opener as a parameter is what lets the
    /// headless tests run this body itself rather than a copy -- see the
    /// module docs' "The headless real-boot check".
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Title`] if there is no asset pack
    /// yet (check [`TitleSceneError::is_pack_missing`] -- its rendered
    /// message names the exact commands to run, `--import-rom <rom>` for a
    /// player and `./init.sh`/`cargo xtask extract` for a developer) or is otherwise malformed; [`AppError::Save`] if `open_save_slot` fails; whatever `open_platform` fails with
    /// (for [`App::new`], [`AppError::Platform`] if the platform's windowing
    /// event loop could not be created) otherwise.
    ///
    /// `pack_source` is stored on the assembled `App` (see [`Self::pack_source`]'s
    /// own field docs) and used only after this call returns: `load_title`
    /// is still the one thing that loads the title screen itself, so a
    /// caller picking a pinned `load_title` must pass the matching
    /// [`crate::pack_source::PackSource`] here too, or later scene loads
    /// would disagree with the one this boot already made.
    fn boot(
        load_title: impl FnOnce() -> Result<title::TitleScene, title::TitleSceneError>,
        open_platform: impl FnOnce() -> Result<Platform, PlatformError>,
        open_save_slot: impl FnOnce() -> Result<SaveSlot, SaveFileError>,
        pack_source: crate::pack_source::PackSource,
    ) -> Result<Self, AppError> {
        // Load first: no window or save medium is opened if the pack is
        // missing.
        let title = load_title()?;
        let platform = open_platform()?;
        let mut save_slot = open_save_slot()?;
        let loaded = compose_title_scene(title, &mut save_slot);
        Ok(Self::assemble(platform, loaded, save_slot, pack_source))
    }

    /// Load the real title screen (I-2) from the local asset pack, then open
    /// a window titled `title` to present it.
    ///
    /// Deliberately nothing but `Platform::new` handed to [`App::boot`],
    /// which holds the entire construction body -- see the module docs' "The
    /// headless real-boot check" for how both halves are covered.
    ///
    /// Also arms the title screen's BGM (S-3, issue #185) on the real audio
    /// device. It starts, via [`Self::start_title_music`], on the fifth
    /// [`App::step`], the initializer's state 4 -- best-effort, so a missing
    /// pack or audio device silences the BGM rather than failing the boot the
    /// title screen's own graphics already succeeded at (see
    /// [`Self::music`]'s field docs).
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Title`] if there is no asset pack
    /// yet (check [`TitleSceneError::is_pack_missing`] -- its rendered
    /// message names the exact commands to run, `--import-rom <rom>` for a
    /// player and `./init.sh`/`cargo xtask extract` for a developer) or is otherwise malformed; [`AppError::Platform`] if the
    /// platform's windowing event loop could not be created.
    pub fn new(title: impl Into<String>) -> Result<Self, AppError> {
        let app = Self::boot(
            title::load_default,
            || Platform::new(title),
            || Ok(SaveSlot::default_location()),
            crate::pack_source::PackSource::Runtime,
        )?;
        Ok(app.into_real_window())
    }

    /// What [`Self::new`] changes on a booted `App` because it owns a real
    /// window: the audio device for the title BGM and a fresh seed per new
    /// game and continue. Split from [`Self::new`] so a headless test can
    /// observe it without opening a window.
    fn into_real_window(mut self) -> Self {
        // `mus_title` starts on the initializer's state-4 frame
        // ([`Self::restart_title_music`]), not at construction.
        self.session_audio = SessionAudio::Device;
        self.seeds = WINDOWED_SEEDS;
        self
    }

    /// Load the real title screen and game-flow state through [`App::boot`]
    /// while substituting `platform`'s headless/null backend for a real
    /// window.
    ///
    /// This is the scripted-scenario counterpart to [`App::new`]: it runs
    /// the same scene construction, [`App::step`] transitions, and
    /// presentation calls without opening a display or pacing against wall
    /// time. The one deliberate divergence is the pack: every load reachable
    /// through this `App` -- the title screen [`App::boot`] loads eagerly
    /// ([`title::load_repo`]), and every scene `flow::advance_scene` and the
    /// [`crate::flow::OverworldPhase`] it builds load lazily afterwards
    /// (main menu, intro, overworld, warps, map-edge connections, NPC/
    /// sight-trainer dialog, the field start menu) -- reads the checkout's
    /// own extracted pack ([`crate::pack_source::PackSource::Repo`], issue
    /// #412), because the scenario and e2e gates that boot through here
    /// promise fixed inputs (`docs/scenarios.md`) and must never validate an
    /// installed user pack, or one an inherited `$POKEEMERALD_PACK` happens
    /// to name, that shadows the checkout's.
    ///
    /// Stored as plain owned data on the assembled `App`
    /// ([`Self::pack_source`]'s own field docs), not a process-wide
    /// override: `crates/README.md`'s `no-global-mutable-state` convention
    /// rules out mutating `$POKEEMERALD_PACK` itself, which would still
    /// leak into anything else this process loads afterwards.
    ///
    /// Persistence is deliberately disabled so a scenario always starts on
    /// the no-save menu and never reads or writes a player's save file --
    /// `SaveSlot::none`, not `SaveSlot::disabled`: this boots as a fresh
    /// `Empty` medium (nothing has ever been saved), not upstream's
    /// missing-flash-chip `NoFlash` verdict, so NEW GAME still gets the
    /// boot-defaulted options a real never-saved boot would (`SaveSlot::none`'s
    /// own doc comment). No BGM is started either -- a scenario asserts
    /// frames, not audio, and [`App::new`] alone owns the real device.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Title`] under the same conditions as
    /// [`App::new`] -- most commonly [`TitleSceneError::is_pack_missing`]
    /// when no local asset pack has been extracted yet.
    pub fn new_headless_real() -> Result<Self, AppError> {
        Self::boot(
            title::load_repo,
            || Ok(Platform::new_headless()),
            || Ok(SaveSlot::none()),
            crate::pack_source::PackSource::Repo,
        )
    }

    /// [`App::new_headless_real`] against caller-owned media instead of the
    /// checkout pack and no save: every load reachable through this `App`
    /// reads the pack at `pack` ([`crate::pack_source::PackSource::Explicit`]),
    /// and the save medium is the durable file at `save`, so dropping this
    /// `App` and calling this again with the same `save` restarts onto what
    /// the first session wrote (`main_menu.c:1067` continues from the
    /// saved game; `overworld.c:1705-1737`). `pack` may be a
    /// checkout-extracted or a supported-ROM-imported pack; the two share
    /// one format. Nothing falls back: a missing `pack` or an unusable `save`
    /// is an error.
    ///
    /// No BGM is started, as in [`App::new_headless_real`].
    ///
    /// # Errors
    ///
    /// [`AppError::Title`] if `pack` is missing or malformed;
    /// [`AppError::Save`] if `save` cannot be locked and read
    /// ([`SaveSlot::at_path`]).
    pub fn new_headless_real_at(
        pack: &std::path::Path,
        save: &std::path::Path,
    ) -> Result<Self, AppError> {
        Self::new_headless_real_at_shared(&pack.into(), save)
    }

    /// [`App::new_headless_real_at`] with the pack path already owned as an
    /// `Arc`, so the path's lifetime is observable: the boot holds clones
    /// only as long as the `App` (or the failed attempt) lives.
    pub(crate) fn new_headless_real_at_shared(
        pack: &std::sync::Arc<std::path::Path>,
        save: &std::path::Path,
    ) -> Result<Self, AppError> {
        let source = crate::pack_source::PackSource::Explicit(pack.clone());
        Self::boot(
            || {
                let pack = assets::AssetPack::load(pack).map_err(TitleSceneError::Pack)?;
                title::TitleScene::from_pack(&pack)
            },
            || Ok(Platform::new_headless()),
            || SaveSlot::at_path(save),
            source,
        )
    }

    /// Test-only: [`App::new_headless_real`] with the title BGM armed
    /// against `platform`'s null audio backend (mirroring [`App::new`]'s
    /// real path, minus the real device; it starts on the fifth step), so the I-2 real-boot check's
    /// music assertions run against exactly the same per-step body
    /// [`App::new`] does. The BGM is loaded through this `App`'s own
    /// [`crate::pack_source::PackSource::Repo`] pin, like every other load
    /// reachable from here, so the checkout gate hears the checkout's audio
    /// rather than whatever pack the runtime resolver would have picked.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Title`] under the same conditions as
    /// [`App::new`].
    #[cfg(test)]
    fn new_headless_real_title() -> Result<Self, AppError> {
        let mut app = Self::boot(
            title::load_repo,
            || Ok(Platform::new_headless()),
            || Ok(SaveSlot::none()),
            crate::pack_source::PackSource::Repo,
        )?;
        app.session_audio = SessionAudio::Null;
        Ok(app)
    }

    /// Best-effort: load the asset pack a second time (deliberately -- see
    /// [`Self::boot`]'s own load, which does not expose the [`assets::AssetPack`]
    /// it built) and start `mus_title` through `open_audio`, resolving reverb
    /// inheritance against `context` ([`Self::music_context`]'s field docs),
    /// logging and returning `None` on any failure instead of propagating it
    /// -- see [`Self::music`]'s field docs on why this stays best-effort.
    ///
    /// Reads through `pack_source` -- this session's own
    /// ([`Self::pack_source`]'s field docs) -- for the same reason every
    /// scene load does: a checkout gate booting through
    /// [`Self::new_headless_real_title`] must hear the checkout's own
    /// extracted audio, never an installed user pack or one an inherited
    /// `$POKEEMERALD_PACK` names. This second load resolving differently
    /// from [`Self::boot`]'s first is exactly the split issue #412 closed.
    fn start_title_music(
        pack_source: &crate::pack_source::PackSource,
        context: &mut MusicContext,
        open_audio: impl FnOnce() -> Result<platform::AudioOutput, PlatformError>,
    ) -> Option<MusicSession> {
        let pack = Self::load_title_music_pack(pack_source)?;
        match MusicSession::start_from_pack_with_context(context, &pack, "mus_title", open_audio) {
            Ok(session) => Some(session),
            Err(err) => {
                eprintln!("{}", title_music_start_failure_message(&err));
                None
            }
        }
    }

    /// [`Self::start_title_music`]'s pack load, logging and returning `None`
    /// on failure.
    fn load_title_music_pack(
        pack_source: &crate::pack_source::PackSource,
    ) -> Option<assets::AssetPack> {
        match pack_source.load() {
            Ok(pack) => Some(pack),
            // A bare `PackError` carries no subsystem prefix of its own, so
            // this log line needs one -- unlike the `MusicError` branch
            // ([`title_music_start_failure_message`]'s doc comment).
            Err(err) => {
                eprintln!("music: {err} -- the title screen will play without music");
                None
            }
        }
    }

    /// Build the I-1 synthetic placeholder scene against `platform`'s
    /// explicit headless/null backend (F-3, V-1) instead of a real window --
    /// deliberately *not* the real title screen (see the module docs), so
    /// this constructor's behaviour (and `xtask`'s smoke suite, which drives
    /// it) stays exactly as it was before I-2 regardless of whether a local
    /// asset pack happens to be present.
    ///
    /// Always succeeds (mirrors `platform::Platform::new_headless`, which
    /// opens no OS resources), unlike [`App::new`]. This is the constructor
    /// `xtask`'s `e2e --suite smoke` run uses to drive the boot shell
    /// in-process without a display server.
    #[must_use]
    pub fn new_headless() -> Self {
        Self {
            platform: Platform::new_headless(),
            frame: compose_boot_frame(),
            scene: None,
            save_slot: SaveSlot::disabled(),
            music: None,
            music_context: MusicContext::new(),
            // Never consulted: `scene` is `None`, so `Self::step` never
            // reaches `flow::advance_scene` (`Self::pack_source`'s own field
            // docs).
            pack_source: crate::pack_source::PackSource::Runtime,
            session_audio: SessionAudio::Disabled,
            seeds: RngSeedSource::FIXED,
        }
    }

    /// Test-only: pair the headless/null platform backend with a real
    /// animated title scene, so the animated [`App::step`]/[`App::frame`]
    /// path is drivable without a window or display server (the public
    /// [`App::new`] always opens one).
    /// A headless `App` already in `scene`, playing audio to the null
    /// backend and loading from the checkout's pack.
    #[cfg(test)]
    pub(crate) fn new_headless_in_scene(scene: AppScene) -> Self {
        let mut app = Self::new_headless();
        app.scene = Some(scene);
        app.pack_source = crate::pack_source::PackSource::Repo;
        app.session_audio = SessionAudio::Null;
        app
    }

    #[cfg(test)]
    pub(crate) const fn scene_for_test(&self) -> Option<&AppScene> {
        self.scene.as_ref()
    }

    #[cfg(test)]
    pub(crate) const fn music_for_test(&self) -> Option<&MusicSession> {
        self.music.as_ref()
    }

    #[cfg(test)]
    fn new_headless_animated(scene: title::TitleScene) -> Self {
        let mut save_slot = SaveSlot::disabled();
        Self::assemble(
            Platform::new_headless(),
            compose_title_scene(scene, &mut save_slot),
            save_slot,
            crate::pack_source::PackSource::Runtime,
        )
    }

    /// Run the frame loop until the window is closed or Escape is pressed
    /// (see `platform::window`'s docs), or (for a headless `App`, which
    /// never signals a close) forever -- callers that need a bounded run
    /// (e.g. `xtask`'s smoke suite) should call [`App::step`] directly
    /// instead of `run`.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Platform`] if window/surface creation or
    /// presentation fails.
    pub fn run(&mut self) -> Result<(), AppError> {
        while self.step()? {}
        Ok(())
    }

    /// Run exactly one iteration of the frame loop body: pump input, log
    /// any newly-pressed buttons, then -- for a real game-flow `App`
    /// ([`App::new`]) -- advance [`crate::flow::AppScene`] by one frame via
    /// [`crate::flow::advance_scene`] (module docs' "Game flow" section;
    /// for the settled title specifically this is "whose current frame has
    /// already been presented, advance to and compose the next tick's
    /// frame," exactly as before I-3, after the 35 initializer steps), pace to the next GBA vblank (a
    /// no-op for a headless `App`, see
    /// `platform::Platform::wait_for_next_frame`), and present the
    /// composed scene. Composing *before* presenting keeps [`App::frame`]'s
    /// "most recently presented" contract true after every step, and
    /// pacing *before* presenting spaces consecutive presents one GBA
    /// frame apart -- including the first-to-second gap, which a
    /// present-then-pace order would collapse to zero on backends whose
    /// `present` doesn't block for vsync (the pacer's first tick
    /// establishes the deadline and returns immediately).
    ///
    /// Returns whether the loop should keep going -- `false` once
    /// `platform::Platform::pump` reports a close request, at which point
    /// the frame is *not* presented (mirroring the `while` loop this method
    /// replaces in [`App::run`]). Always `true` for a headless `App`, which
    /// has no window to close.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Platform`] if input pumping or presentation
    /// fails.
    pub fn step(&mut self) -> Result<bool, AppError> {
        if !self.platform.pump()? {
            // Nothing is written on the way out (module docs): upstream's
            // only save is the player's own `START` -> `SAVE`, and a
            // closed window is a powered-off GBA. Issue #214's
            // save-on-exit stand-in is gone with issue #232's start menu.
            return Ok(false);
        }
        let buttons = *self.platform.buttons();
        if let Some(line) = describe_newly_pressed(buttons) {
            eprintln!("{line}");
        }
        if let Some(mut scene) = self.scene.take() {
            let starts_title_music = scene.starts_title_music();
            scene.hear_sound_effect(self.music.as_ref().is_some_and(MusicSession::is_se_playing));
            let (mut next, frame) = flow::advance_scene_seeded(
                scene,
                buttons,
                &mut self.save_slot,
                self.pack_source.clone(),
                self.seeds,
            );
            if starts_title_music {
                self.restart_title_music();
            }
            // Ahead of this frame's audio, so the song takes its first tick
            // before the next frame reads `IsSEPlaying`.
            if let Some((fanfare, pack)) = next.take_fanfare() {
                self.play_fanfare(pack, fanfare);
            }
            self.scene = Some(next);
            self.frame = frame;
        }
        self.advance_music();
        self.platform.wait_for_next_frame();
        self.platform.present(&self.frame)?;
        Ok(true)
    }

    /// `CB2_InitTitleScreen`'s state 4 has run, on the boot and after the main
    /// menu's B alike: start `mus_title` afresh (`m4aSongNumStart(MUS_TITLE)`,
    /// `pokeemerald/src/title_screen.c:662`). The old
    /// song, if the fade-out has not dropped the session yet, is replaced
    /// rather than resumed -- a faded sequencer cannot be rewound. A no-op for an `App`
    /// built without title audio ([`SessionAudio::Disabled`]).
    fn restart_title_music(&mut self) {
        let Some(open) = self.audio_opener() else {
            return;
        };
        if self.music.is_some() {
            self.restart_title_music_in_session();
        } else {
            self.music = Self::start_title_music(&self.pack_source, &mut self.music_context, open);
        }
    }

    /// What opens this `App`'s audio output, or `None` when it plays none.
    fn audio_opener(&self) -> Option<fn() -> Result<platform::AudioOutput, PlatformError>> {
        match self.session_audio {
            SessionAudio::Disabled => None,
            SessionAudio::Device => {
                Some(|| platform::AudioOutput::open(crate::music::RING_CAPACITY_FRAMES))
            }
            #[cfg(test)]
            SessionAudio::Null => Some(|| {
                Ok(platform::AudioOutput::null(
                    crate::music::RING_CAPACITY_FRAMES,
                ))
            }),
        }
    }

    /// Plays the fanfare a scene asked for. No session is live once the
    /// title's music has drained, so one is opened for it. Best-effort, as
    /// the title's music is: a failure is logged and nothing waits on a song
    /// that never started.
    fn play_fanfare(&mut self, pack: &assets::AssetPack, fanfare: FanfareId) {
        if self.music.is_none() {
            let Some(open) = self.audio_opener() else {
                return;
            };
            let session = open()
                .and_then(|output| MusicSession::open_with_context(&self.music_context, output));
            match session {
                Ok(session) => self.music = Some(session),
                Err(err) => eprintln!("music: {err} -- the fanfare will not play"),
            }
        }
        if let Some(session) = &mut self.music {
            if let Err(err) = session.play_fanfare(&mut self.music_context, pack, fanfare) {
                eprintln!("music: {err} -- the fanfare will not play");
            }
        }
    }

    /// Starts `mus_title` on the live session's background player, so the
    /// output and any effect still sounding stay as they are. A cue that
    /// fails to load drops the session: the title plays without music, as
    /// when no session existed.
    fn restart_title_music_in_session(&mut self) {
        let cue = Self::load_title_music_pack(&self.pack_source).and_then(|pack| {
            crate::music::load_cue_from_pack(&pack, "mus_title")
                .map_err(|err| eprintln!("{}", title_music_start_failure_message(&err)))
                .ok()
        });
        match (self.music.as_mut(), cue) {
            (Some(session), Some(cue)) => {
                // The background player is not priority-guarded, so the
                // title cue always starts.
                let _started = session.start_cue(&mut self.music_context, cue);
            }
            _ => self.music = None,
        }
    }

    /// The title flow's own "play/fade out" cue for its BGM (Discussion
    /// #227's owner decision): render and push one more frame of `mus_title`
    /// every frame, and -- once neither [`AppScene::Title`] nor the
    /// initializer past its state 4 ([`AppScene::holds_title_music`]) is the
    /// active scene -- fade it out instead of cutting it dead. A player
    /// still fading from the menu keeps fading through the returning
    /// initializer's states 0 to 3, until state 4 replaces it.
    ///
    /// Upstream's title screen does exactly this: `Task_TitleScreenPhase3`
    /// calls `FadeOutBGM(4)` on the A/START press
    /// (`pokeemerald/src/title_screen.c:784`) *before* handing off with
    /// `SetMainCallback2(CB2_GoToMainMenu)` (`:786`), so the BGM keeps
    /// playing, quieter each step, across the palette fade into the main
    /// menu. [`MusicSession::fade_out_bgm`] models `m4aMPlayFadeOut`'s schedule
    /// (see its own docs for the arithmetic and the one divergence).
    ///
    /// The fade's terminal step stops every track but leaves the master-mix
    /// reverb ring holding the frames it delayed, and upstream keeps mixing
    /// through the paused player (`m4a_1.s:20`-`:119`), so rendering
    /// continues while [`MusicSession::is_busy`] rather than stopping
    /// on [`MusicSession::bgm_fade_finished`] and cutting the wet tail short
    /// (issue #1281). Only once that tail is silent does this keep the
    /// player alive until [`MusicSession::drained`] reports the queued audio
    /// out of the ring and the device's own advertised buffering waited out,
    /// then drop it (issue #458).
    ///
    /// [`MusicSession::fade_out_bgm`] restarts the ramp on every call, as
    /// upstream's does, and upstream calls it once. This runs on every
    /// post-title frame, so it asks only while the session holds no ordinary
    /// fade-out, which keeps the one running fade running.
    ///
    /// A fresh advance press leaves `AppScene::Title` for its fade-wait
    /// state on the press frame itself (I-3, issue #1329), so this fade
    /// already starts before the deferred menu load is even attempted; if
    /// that load then fails and the fade-wait restores `AppScene::Title`,
    /// [`MusicSession::cancel_bgm_fade`] cancels the now-stale fade so the
    /// recovered, interactive title keeps its music instead of running
    /// down to silence for a screen the player never left.
    ///
    /// A session opened for a fanfare after the title goes through the same
    /// steps: its background player holds no song, so the fade does nothing,
    /// and it is dropped once the fanfare has played out and drained.
    ///
    /// A no-op throughout when [`Self::music`] is `None`.
    fn advance_music(&mut self) {
        let Some(music) = &mut self.music else {
            return;
        };
        let holds_title_music = self.scene.as_ref().is_some_and(AppScene::holds_title_music);
        if holds_title_music {
            music.cancel_bgm_fade();
        } else if !music.has_ordinary_bgm_fade_out() {
            music.fade_out_bgm(crate::music::TITLE_FADE_OUT_SPEED);
        }
        // The title keeps rendering whatever its song does, a song that
        // ended included; afterwards the session lives only while a player
        // still plays or the mixer still rings down.
        if holds_title_music || music.is_busy() {
            music.advance_frame();
        } else if music.drained() {
            self.music = None;
        }
    }

    /// Set the buttons the headless backend will report as held on its next
    /// and subsequent [`step`](Self::step) calls.
    ///
    /// Supply [`Buttons::NONE`] for a release frame. Input still flows
    /// through `Platform::pump` and its normal held/newly-pressed edge
    /// calculation; this method does not call the flow state machine
    /// directly.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Platform`] wrapping
    /// [`PlatformError::ScriptedInputRequiresHeadless`] for an app created
    /// with [`App::new`].
    pub fn set_headless_buttons(&mut self, buttons: Buttons) -> Result<(), AppError> {
        self.platform.set_headless_buttons(buttons)?;
        Ok(())
    }

    /// Return the current high-level game-flow milestone without exposing
    /// the mutable scene objects that own it.
    #[must_use]
    pub fn state(&self) -> AppState {
        match self.scene.as_ref() {
            None => AppState::SyntheticBoot,
            Some(AppScene::TitleInit(_) | AppScene::Title(_) | AppScene::TitleFadeWait(_)) => {
                AppState::Title
            }
            Some(AppScene::MainMenu(menu) | AppScene::MainMenuHighlight(menu)) => {
                AppState::MainMenu(menu.scene.selected())
            }
            Some(AppScene::MainMenuFadeWait(wait)) => {
                AppState::MainMenu(wait.state.scene.selected())
            }
            Some(AppScene::MainMenuFadeIn(fade)) => AppState::MainMenu(fade.selected()),
            Some(AppScene::Options(_)) => AppState::Options,
            Some(AppScene::Intro(_)) => AppState::Intro,
            Some(AppScene::OverworldLoadFailed(_)) => AppState::OverworldLoadFailed,
            Some(AppScene::Overworld(phase)) if phase.is_first_battle_active() => {
                AppState::FirstBattle
            }
            Some(AppScene::Overworld(phase)) if phase.is_wild_battle_active() => {
                AppState::WildBattle
            }
            Some(AppScene::Overworld(phase)) if phase.is_rival_battle_active() => {
                AppState::TrainerBattle
            }
            Some(AppScene::Overworld(phase)) if phase.is_sight_trainer_battle_active() => {
                AppState::TrainerBattle
            }
            Some(AppScene::Overworld(_)) => AppState::Overworld,
        }
    }

    /// Return the retained terminal outcome of Route 101's scripted first
    /// battle, if the current game flow has completed one successfully.
    /// An empty result distinguishes an abort from the identical
    /// [`AppState::FirstBattle`] to [`AppState::Overworld`] transition.
    #[must_use]
    pub fn first_battle_outcome(&self) -> Option<BattleOutcome> {
        match self.scene.as_ref() {
            Some(AppScene::Overworld(phase)) => phase.first_battle_outcome(),
            _ => None,
        }
    }

    /// Return the retained terminal outcome of the Route 103 rival battle
    /// (issue #248), if the current game flow has completed one
    /// successfully. See [`Self::first_battle_outcome`] for what an empty
    /// result distinguishes.
    #[must_use]
    pub fn rival_battle_outcome(&self) -> Option<BattleOutcome> {
        match self.scene.as_ref() {
            Some(AppScene::Overworld(phase)) => phase.rival_battle_outcome(),
            _ => None,
        }
    }

    /// Return the retained terminal outcome of a Route 103 sight-trainer
    /// battle (issue #264), if the current game flow has completed one
    /// successfully. See [`Self::first_battle_outcome`] for what an empty
    /// result distinguishes.
    #[must_use]
    pub fn sight_trainer_battle_outcome(&self) -> Option<BattleOutcome> {
        match self.scene.as_ref() {
            Some(AppScene::Overworld(phase)) => phase.sight_trainer_battle_outcome(),
            _ => None,
        }
    }

    /// The composed placeholder scene's frame, as most recently handed to
    /// `platform::Platform::present` (or about to be, on the first
    /// [`App::step`]).
    ///
    /// Exposed for e2e assertions (`xtask`'s `e2e --suite smoke` checks it
    /// is non-blank as proof the boot scene actually rendered something,
    /// not just that the loop ran) -- not needed by [`App::run`]/`step`
    /// themselves, which read the cached `frame` field directly.
    #[must_use]
    pub fn frame(&self) -> &Frame {
        &self.frame
    }
}

#[cfg(test)]
impl App {
    /// Test-only: attach an already-started [`MusicSession`] directly (bypassing
    /// [`Self::start_title_music`]'s pack load), for tests that want to drive
    /// [`Self::advance_music`] without a real asset pack.
    fn attach_music_for_test(&mut self, music: MusicSession) {
        self.music = Some(music);
    }

    /// Test-only: whether [`Self::music`] is currently playing.
    fn has_music_for_test(&self) -> bool {
        self.music.is_some()
    }

    /// Test-only: drain this session's music ring by hand (mirrors
    /// `platform::AudioOutput::pull_null`/`MusicSession::drain_null_for_test`),
    /// so a test can prove the frame-driven push [`Self::step`] performs
    /// never underruns when paired with a steady drain -- exactly what a
    /// real device callback provides. A no-op if no music is playing.
    fn drain_music_for_test(&mut self, out: &mut [f32]) {
        if let Some(music) = &mut self.music {
            music.drain_null_for_test(out);
        }
    }

    /// Test-only: this session's music underrun count, or `None` if no
    /// music is playing.
    fn music_underruns_for_test(&self) -> Option<u64> {
        self.music.as_ref().map(MusicSession::underruns)
    }

    /// Test-only: this session's ring free-space in samples, or `None` if no
    /// music is playing.
    fn music_ring_free_for_test(&self) -> Option<usize> {
        self.music.as_ref().map(MusicSession::ring_free_for_test)
    }
}

/// Format a log line naming every button that transitioned to held this
/// frame, or `None` if nothing changed.
///
/// The same [`ButtonState`] also drives the game when a scene is present
/// ([`App::step`] hands it to `crate::flow`'s `advance_scene` every frame
/// on the real-flow constructors, [`App::new`] and `new_headless_real`;
/// the smoke suite's `new_headless` has no scene, so there input is
/// logged but drives nothing). This log line is the human-readable trace
/// of that pipeline, emitted on the windowed and headless paths alike.
/// Kept pure (no I/O) so it is unit-testable; [`App::step`] is the only
/// caller.
fn describe_newly_pressed(state: ButtonState) -> Option<String> {
    let pressed = state.newly_pressed();
    if pressed == Buttons::NONE {
        return None;
    }
    let mut names = Vec::new();
    for &(button, name) in &BUTTON_NAMES {
        if pressed.intersects(button) {
            names.push(name);
        }
    }
    Some(format!("input: {}", names.join("+")))
}

/// Format the recovery log line [`App::start_title_music`]'s song-start
/// branch emits for `err`, without re-adding [`MusicError`]'s own `music: `
/// prefix (its `Display` impl, `music.rs`, already writes it).
///
/// Kept pure (no I/O) so it is unit-testable; [`App::start_title_music`] is
/// the only caller.
fn title_music_start_failure_message(err: &MusicError) -> String {
    format!("{err} -- the title screen will play without music")
}

#[cfg(test)]
mod tests;
