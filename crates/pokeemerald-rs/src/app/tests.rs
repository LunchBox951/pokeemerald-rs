//! Unit tests for [`super::App`]: the headless boot/step/present paths and
//! the input-log formatter.
//!
//! The I-2 real-boot checks in here (and what each of them does and does not
//! cover) are described once, in [`super`]'s module docs under "The headless
//! real-boot check" -- each test's own comment says only what it adds
//! `(lean-docs)`. Tests needing an extracted asset pack are `#[ignore]`d and
//! run by CI's `real-pack` job.

use super::{describe_newly_pressed, App, AppError, AppState, SaveSlot};
use platform::{ButtonState, Buttons};

mod music_lifecycle;
mod subprocess_harness;

/// A headless `App` -- every scripted scenario and e2e lane -- keeps the fixed
/// seed, so its new games and continues replay exactly; only the real
/// window's [`WINDOWED_SEEDS`] draws a fresh one.
#[test]
fn headless_apps_pin_the_fixed_session_seed() {
    use crate::new_game::RngSeedSource;
    assert_eq!(App::new_headless().seeds, RngSeedSource::FIXED);
}

/// The real window's seed source, which [`App::new`] installs through
/// [`App::into_real_window`], varies; a boot that kept the fixed seed would
/// put every adventure back on one trainer ID.
#[test]
fn the_real_window_draws_its_session_seed_from_entropy() {
    use crate::new_game::RngSeedSource;
    let booted = App::new_headless();
    assert_eq!(
        booted.seeds,
        RngSeedSource::FIXED,
        "fixture precondition: the boot itself leaves the fixed seed"
    );
    assert_eq!(booted.into_real_window().seeds, RngSeedSource::Entropy);
}

/// `App::step` hands the App's own seed source to the scene dispatch: a
/// finished intro stepped through the App builds the new game from it.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn app_step_passes_its_seed_source_into_the_new_game() {
    use crate::flow::AppScene;
    use crate::new_game::RngSeedSource;
    const SEED: u32 = 0x1234;
    let mut app = App::new_headless();
    app.pack_source = crate::pack_source::PackSource::Repo;
    app.seeds = RngSeedSource::Fixed(SEED);
    app.scene = Some(AppScene::Intro(Box::new(
        crate::intro::synthetic_finished_scene(),
    )));
    app.step().expect("headless step");
    let Some(AppScene::Overworld(phase)) = app.scene.as_ref() else {
        panic!("a finished intro must hand off to the overworld");
    };
    let id = u32::from_le_bytes(phase.save2().player_trainer_id);
    assert_eq!(id & 0xFFFF, SEED, "trainer ID low half must be App's seed");
}

/// The animated path's `frame()` contract (I-2): after every step,
/// `frame()` is the frame that step actually presented — the first
/// step presents the initial tick-0 composition, the second tick 1's,
/// the third tick 2's, and so on. Ticks 0 and 1 compose pixel-identically
/// for the real title (the clouds scroll once every four ticks, "Press
/// Start" blinks every sixteen -- see `title`'s module docs), so a
/// tick-1 check alone would pass even for a frozen-tick `advance_scene`
/// regression; the tick-2 check below is what actually exercises the
/// tick counter, behind an `assert_ne!` non-vacuity guard exactly like
/// `real_pack_boots_to_the_title_screen_through_app_boot`'s tick checks,
/// so it cannot silently become vacuous again. Needs the real pack, like
/// `real_pack_boots_to_the_title_screen_through_app_boot`.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn animated_frame_returns_the_presented_tick() {
    let scene = crate::title::load_repo().expect("run `cargo xtask extract` first");
    let expected0 = super::to_platform_frame(&scene.compose(0));
    let expected1 = super::to_platform_frame(&scene.compose(1));
    let expected2 = super::to_platform_frame(&scene.compose(2));
    assert_ne!(
        expected2.to_vec(),
        expected0.to_vec(),
        "tick 2 must differ from tick 0, or the third-step check below proves nothing -- ticks \
         0 and 1 compose pixel-identically and so cannot guard it themselves"
    );
    let mut app = App::new_headless_animated(scene);

    assert!(
        app.frame().iter().all(|&pixel| pixel == WHITE),
        "construction alone shows the initializer's white frame"
    );
    run_title_init(&mut app);
    assert_eq!(
        app.frame().to_vec(),
        expected0.to_vec(),
        "the initializer's last frame is the unfaded title"
    );
    app.step().expect("headless step never errors");
    assert_eq!(
        app.frame().to_vec(),
        expected0.to_vec(),
        "the first MainCB2 step presents tick 0; frame() must still be tick 0's composition"
    );
    app.step().expect("headless step never errors");
    assert_eq!(
        app.frame().to_vec(),
        expected1.to_vec(),
        "the second step advances to and presents tick 1"
    );
    app.step().expect("headless step never errors");
    assert_eq!(
        app.frame().to_vec(),
        expected2.to_vec(),
        "the third step advances to and presents tick 2 -- pixel-distinguishable from tick 0 \
         (asserted above), so this step's tick tracking is not vacuous"
    );
}

/// The I-2 headless real-boot check (issues #168, #175, #873): boots an
/// `App` through `App::boot` -- `App::new`'s own body -- and asserts the
/// frames it *presents* are the real title screen's, at exactly ticks 0,
/// 2, 13 and 14. See the module docs' "The headless real-boot check" for
/// what that does and does not cover, why the presented frames are read
/// back from the null backend rather than from `App::frame`, and why the
/// back-to-back tick 13/14 pair is what pins the counter. Needs the real
/// pack, like `animated_frame_returns_the_presented_tick`.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn real_pack_boots_to_the_title_screen_through_app_boot() {
    let reference = crate::title::load_repo().expect("run `cargo xtask extract` first");
    let expected0 = reference.compose_frame(0);
    let expected2 = reference.compose_frame(2);
    let expected13 = reference.compose_frame(13);
    let expected14 = reference.compose_frame(14);
    assert_ne!(
        expected0.to_vec(),
        expected2.to_vec(),
        "tick 2 must differ from tick 0, or the animation check below proves nothing"
    );
    assert_ne!(
        expected14.to_vec(),
        expected13.to_vec(),
        "tick 14 must differ from tick 13 (both the cloud scroll and the \"Press Start\" blink \
         advance on tick 14, issue #873), or the tick 13/14 checks below prove nothing"
    );

    let mut app = App::new_headless_real().expect("run `cargo xtask extract` first");

    assert!(
        app.frame().iter().all(|&pixel| pixel == WHITE),
        "App::boot -- App::new's own construction body -- starts CB2_InitTitleScreen on white"
    );
    assert!(
        app.platform.last_presented().is_none(),
        "construction alone must not present anything yet"
    );

    // S0..S34: the setup frames, then the white fade-in over the loaded title.
    for step in 0..TITLE_INIT_FRAMES {
        app.step().expect("headless step never errors");
        let shown = presented(&app);
        match step {
            0..=4 => assert!(shown.iter().all(|&pixel| pixel == WHITE), "S{step}"),
            29..=34 => assert_eq!(shown, expected0.to_vec(), "S{step}: unfaded"),
            _ => assert_ne!(shown, expected0.to_vec(), "S{step}: still fading"),
        }
    }

    app.step().expect("headless step never errors");
    assert_eq!(
        presented(&app),
        expected0.to_vec(),
        "the first MainCB2 step must present the tick-0 frame (flow's Title arm)"
    );
    for _ in 0..2 {
        app.step().expect("headless step never errors");
    }
    assert_eq!(
        presented(&app),
        expected2.to_vec(),
        "the booted App must keep animating: the third step presents tick 2"
    );
    for _ in 0..11 {
        app.step().expect("headless step never errors");
    }
    assert_eq!(
        presented(&app),
        expected13.to_vec(),
        "the fourteenth step must present tick 13 exactly -- an App running one tick ahead \
         would present tick 14 here instead (differs, asserted above)"
    );
    app.step().expect("headless step never errors");
    assert_eq!(
        presented(&app),
        expected14.to_vec(),
        "the fifteenth step must present tick 14 exactly -- an App running one tick behind \
         would still be presenting tick 13 here (differs, asserted above)"
    );
}

/// Frames `CB2_InitTitleScreen` runs before `MainCB2` (S0..S34).
const TITLE_INIT_FRAMES: usize = 35;
const WHITE: u32 = 0x00FF_FFFF;

/// Steps a fresh `app` through the whole initializer with nothing held.
fn run_title_init(app: &mut App) {
    run_title_init_from(app, 0);
}

/// [`run_title_init`] for an `app` that has already run `done` frames.
fn run_title_init_from(app: &mut App, done: usize) {
    for _ in done..TITLE_INIT_FRAMES {
        app.step().expect("headless step never errors");
    }
}

/// The frame `app`'s headless backend actually received from
/// `Platform::present` (module docs: not `App::frame`, which is set
/// before presenting and so cannot witness a dropped present).
fn presented(app: &App) -> Vec<u32> {
    app.platform
        .last_presented()
        .expect("step must have presented a frame")
        .to_vec()
}

/// Whether the two pack-less checks below can run here: they need
/// `title::load_default` to fail with exactly the "no pack extracted yet"
/// diagnostic they then assert on. An extracted pack (CI's `real-pack` job)
/// or a *malformed* one is a different situation entirely -- skip loudly,
/// naming `test`, rather than fail it and blame `App::new`.
fn no_pack_here(test: &str) -> bool {
    match crate::title::load_default() {
        Ok(_) => {
            eprintln!("skipped {test}: a local asset pack is extracted");
            false
        }
        Err(err) if err.is_pack_missing() => true,
        Err(err) => {
            eprintln!("skipped {test}: the local pack exists but does not load: {err}");
            false
        }
    }
}

/// Covers the public `App::new` itself -- the exact function `main`
/// calls, compiled exactly as it ships -- via its missing-pack path: it
/// must fail in the title load and so never reach `Platform::new`
/// (module docs' "Which code the tests actually run").
#[test]
fn without_a_pack_app_new_fails_the_load_before_opening_a_window() {
    if !no_pack_here("without_a_pack_app_new_fails_the_load_before_opening_a_window") {
        return;
    }
    let Err(err) = App::new("pokeemerald-rs (test)") else {
        panic!("with no pack extracted, App::new must fail");
    };
    assert!(
        matches!(&err, AppError::Title(title) if title.is_pack_missing()),
        "App::new must surface the missing pack as AppError::Title -- an AppError::Platform \
         here would mean it tried to open the window first: {err}"
    );
}

/// `App::boot`'s load-before-open ordering, pinned directly: the opener
/// it is handed must not run at all when the title load fails.
#[test]
fn boot_opens_no_platform_when_the_title_screen_fails_to_load() {
    if !no_pack_here("boot_opens_no_platform_when_the_title_screen_fails_to_load") {
        return;
    }
    let mut opened = false;
    let mut save_opened = false;
    let Err(err) = App::boot(
        crate::title::load_default,
        || {
            opened = true;
            Ok(platform::Platform::new_headless())
        },
        || {
            save_opened = true;
            Ok(SaveSlot::disabled())
        },
        crate::pack_source::PackSource::Runtime,
    ) else {
        panic!("with no pack extracted, boot must fail");
    };
    assert!(
        !opened,
        "boot must not open a platform when the title load failed"
    );
    assert!(
        !save_opened,
        "boot must not open a save medium when the title load failed"
    );
    assert!(matches!(err, AppError::Title(_)), "got: {err}");
}

/// The other half of that ordering: once the title screen *has* loaded,
/// `App::boot` does reach its opener, and a failure there surfaces as
/// `AppError::Platform`. The error variant is arbitrary -- any
/// `PlatformError` would do, and `NoAudioDevice` is simply the one that
/// can be constructed without a real winit/softbuffer failure.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn real_pack_boot_propagates_a_platform_opener_error() {
    let Err(err) = App::boot(
        crate::title::load_repo,
        || Err(platform::PlatformError::NoAudioDevice),
        || Ok(SaveSlot::disabled()),
        crate::pack_source::PackSource::Repo,
    ) else {
        panic!("the opener failed, so boot must fail");
    };
    assert!(matches!(err, AppError::Platform(_)), "got: {err}");
}

#[test]
fn headless_frame_is_non_blank() {
    let app = App::new_headless();
    assert_eq!(app.state(), AppState::SyntheticBoot);
    assert!(
        app.frame().iter().any(|&pixel| pixel != 0),
        "the composed boot scene must produce a non-blank frame"
    );
}

/// Generously above the 22-call fade trace `NormalPaletteFade`'s own tests
/// pin (`crates/rendering/src/palette_fade.rs`), so a regression that never
/// reaches `Done` fails [`real_headless_app_reports_title_then_selected_main_menu`]
/// loudly instead of looping forever.
const MAX_FADE_WAIT_STEPS: usize = 40;

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn real_headless_app_reports_title_then_selected_main_menu() {
    let mut app = App::new_headless_real().expect("run `cargo xtask extract` first");
    assert_eq!(app.state(), AppState::Title);

    // A press before `MainCB2` runs is ignored.
    app.set_headless_buttons(Buttons::START)
        .expect("headless input injection succeeds");
    assert!(app.step().expect("headless step never errors"));
    app.set_headless_buttons(Buttons::NONE)
        .expect("headless input injection succeeds");
    run_title_init_from(&mut app, 1);
    assert_eq!(app.state(), AppState::Title);

    app.set_headless_buttons(Buttons::START)
        .expect("headless input injection succeeds");
    assert!(app.step().expect("headless step never errors"));
    // I-3, issue #1329: the press frame enters the white fade-wait state,
    // still reported as `AppState::Title` -- not the main menu yet.
    assert_eq!(app.state(), AppState::Title);

    app.set_headless_buttons(Buttons::NONE)
        .expect("headless input injection succeeds");
    let mut left_title = false;
    for _ in 0..MAX_FADE_WAIT_STEPS {
        assert!(app.step().expect("headless step never errors"));
        if app.state() != AppState::Title {
            left_title = true;
            break;
        }
    }
    assert!(
        left_title,
        "the title fade did not complete within {MAX_FADE_WAIT_STEPS} steps"
    );
    assert_eq!(
        app.state(),
        AppState::MainMenu(crate::main_menu::MainMenuItem::NewGame)
    );
}

#[test]
fn headless_step_keeps_going_and_never_errors() {
    let mut app = App::new_headless();
    for _ in 0..10 {
        assert!(app.step().expect("headless step never errors"));
    }
}

#[test]
fn headless_frame_is_stable_across_steps() {
    // The scene is static for this slice (see the module docs), so the
    // composed frame must not change between steps.
    let mut app = App::new_headless();
    let before = app.frame().to_vec();
    for _ in 0..5 {
        app.step().expect("headless step never errors");
    }
    assert_eq!(app.frame().to_vec(), before);
}

#[test]
fn no_input_yields_no_log_line() {
    let state = ButtonState::new();
    assert_eq!(describe_newly_pressed(state), None);
}

#[test]
fn single_button_press_is_named() {
    let mut state = ButtonState::new();
    state.update(Buttons::A);
    assert_eq!(describe_newly_pressed(state).as_deref(), Some("input: A"));
}

#[test]
fn multiple_simultaneous_presses_are_all_named_in_bit_order() {
    let mut state = ButtonState::new();
    state.update(Buttons::UP | Buttons::A);
    assert_eq!(
        describe_newly_pressed(state).as_deref(),
        Some("input: A+UP")
    );
}

#[test]
fn holding_across_frames_is_not_logged_again() {
    let mut state = ButtonState::new();
    state.update(Buttons::A);
    state.update(Buttons::A); // still held, not newly pressed this frame.
    assert_eq!(describe_newly_pressed(state), None);
}

#[test]
fn release_then_repress_is_logged_again() {
    let mut state = ButtonState::new();
    state.update(Buttons::B);
    state.update(Buttons::NONE);
    state.update(Buttons::B);
    assert_eq!(describe_newly_pressed(state).as_deref(), Some("input: B"));
}

/// A missing pack fails the explicit-media constructor with the title
/// error and never opens (so never creates) the save medium.
#[test]
fn explicit_media_boot_with_a_missing_pack_fails_before_touching_the_save() {
    let dir =
        std::env::temp_dir().join(format!("pokeemerald-explicit-boot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let result = App::new_headless_real_at(&dir.join("no.pack"), &dir.join("save").join("a.sav"));
    let save_dir_created = dir.exists();
    let _ = std::fs::remove_dir_all(&dir);
    let Err(err) = result else {
        panic!("a missing pack must not boot");
    };
    assert!(matches!(err, AppError::Title(_)), "got: {err}");
    assert!(
        !save_dir_created,
        "a failed pack load must not open the save"
    );
}

/// A failed explicit-media boot releases the pack path it was handed. The
/// path is observed through a `Weak` on the shared `Arc`, which a leaked
/// `&'static Path` could not express at all.
#[test]
fn a_failed_explicit_media_boot_releases_the_pack_path() {
    let dir =
        std::env::temp_dir().join(format!("pokeemerald-explicit-free-{}", std::process::id()));
    let pack: std::sync::Arc<std::path::Path> = dir.join("no.pack").into();
    let weak = std::sync::Arc::downgrade(&pack);
    let result = App::new_headless_real_at_shared(&pack, &dir.join("save").join("a.sav"));
    assert!(result.is_err(), "a missing pack must not boot");
    drop(result);
    drop(pack);
    assert!(
        weak.upgrade().is_none(),
        "the failed boot retained the path"
    );
}

/// `$POKEEMERALD_PACK` is player-supplied, and `main` prints a failed Play
/// start as one terminal row. A configured path holding a newline, ESC, and a
/// bidi override must come out escaped, not steer the terminal.
#[test]
fn a_missing_pack_path_with_control_bytes_prints_as_one_escaped_row() {
    let path = std::path::Path::new("/definitely/not\nforged: ok\u{1b}[2J\u{202e}/exist.pack");
    let pack_err = assets::AssetPack::load(path).unwrap_err();
    assert!(matches!(pack_err, assets::PackError::NotFound(_)));
    let err = AppError::from(crate::title::TitleSceneError::from(pack_err));

    let row = err.terminal_row().to_string();

    assert!(
        !row.chars().any(char::is_control) && !row.contains('\u{202e}'),
        "the diagnostic must stay one printable row: {row:?}"
    );
    assert!(
        row.contains(r"/definitely/not\nforged: ok\u{1b}[2J\u{202e}/exist.pack"),
        "the path must survive, escaped: {row}"
    );
    assert!(
        row.contains("--import-rom"),
        "the remedy must still print: {row}"
    );
    // The typed error is untouched: the raw path is still in the variant.
    assert!(matches!(&err, AppError::Title(title) if title.is_pack_missing()));
}
