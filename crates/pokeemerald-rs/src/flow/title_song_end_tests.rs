//! The idle title's natural BGM completion: upstream's
//! `Task_TitleScreenPhase3` ends with `if ((gMPlayInfo_BGM.status & 0xFFFF) == 0)`
//! -> a white `BeginNormalPaletteFade` and `CB2_GoToCopyrightScreen`
//! (`pokeemerald/src/title_screen.c:815-820, :830-834`). That branch is the last
//! `else`, so a fresh A/Start and the three held combos outrank it
//! (`:782-805`).
//!
//! The trigger frame is T0; as for the confirm fade, T0 runs two fade updates
//! (`NormalPaletteFade::begin`'s own, then `MainCB2`'s after `RunTasks`,
//! `:675-680`), so T21 is the callback call whose `UpdatePaletteFade` reports
//! done -- and `CB2_GoToCopyrightScreen` installs the next callback in that
//! same call.

use super::tests::{held, pressed};
use super::{advance_scene_seeded, AnimatedTitle, AppScene};
use crate::game_save::SaveSlot;
use crate::new_game::RngSeedSource;
use crate::pack_source::PackSource;
use crate::title::TitleScene;
use platform::{ButtonState, Buttons, Frame};

const WHITE: u32 = 0x00ff_ffff;
/// T1..=T21: every frame after the trigger up to the one that hands off.
const WAIT_FRAMES_AFTER_TRIGGER: usize = 21;
/// The sprite clock the fixture title has presented before the trigger frame.
const TICK: u32 = 7;

fn title() -> AppScene {
    AppScene::Title(Box::new(AnimatedTitle {
        tick: TICK,
        presented: true,
        ..AnimatedTitle::new(TitleScene::blank(), SaveSlot::disabled().load())
    }))
}

fn step(scene: AppScene, buttons: ButtonState, song_complete: bool) -> (AppScene, Box<Frame>) {
    advance_scene_seeded(
        scene,
        buttons,
        &mut SaveSlot::disabled(),
        PackSource::Runtime,
        RngSeedSource::FIXED,
        song_complete,
    )
}

fn combo(keys: Buttons) -> ButtonState {
    held(keys)
}

#[test]
fn a_finished_song_on_an_idle_title_begins_the_white_fade_to_the_replay() {
    let (next, _) = step(title(), ButtonState::new(), true);
    let AppScene::TitleFadeWait(wait) = &next else {
        panic!("the completed song must leave the title");
    };
    assert!(wait.replays_title(), "not the main-menu hand-off");
    // The completion branch follows the cloud counter update, unlike the
    // confirm press (`title_screen.c:805-814` vs `:782-787`).
    assert_eq!(wait.background_tick(), TICK + 1);
}

#[test]
fn a_running_song_leaves_the_idle_title_alone() {
    let (next, _) = step(title(), ButtonState::new(), false);
    let AppScene::Title(title) = next else {
        panic!("an unfinished song keeps the title");
    };
    assert_eq!(title.tick, TICK + 1);
}

#[test]
fn a_fresh_a_or_start_wins_over_the_finished_song() {
    for key in [Buttons::A, Buttons::START] {
        let (next, _) = step(title(), pressed(key), true);
        let AppScene::TitleFadeWait(wait) = &next else {
            panic!("{key:?} must start a fade");
        };
        assert!(!wait.replays_title(), "{key:?} takes the main-menu exit");
        assert_eq!(wait.background_tick(), TICK, "{key:?}: confirm clock");
    }
}

#[test]
fn a_merely_held_confirm_key_does_not_outrank_the_finished_song() {
    for key in [Buttons::A, Buttons::START] {
        let (next, _) = step(title(), held(key), true);
        let AppScene::TitleFadeWait(wait) = &next else {
            panic!("{key:?}: the song ended");
        };
        assert!(wait.replays_title(), "{key:?}");
    }
}

/// `CLEAR_SAVE_BUTTON_COMBO`, `RESET_RTC_BUTTON_COMBO` and
/// `BERRY_UPDATE_BUTTON_COMBO` are checked before the completion branch
/// (`title_screen.c:788-805`); their screens are not modelled, but the song's
/// end must not pre-empt them.
#[test]
fn a_held_cheat_combo_outranks_the_finished_song() {
    for keys in [
        Buttons::B | Buttons::SELECT,
        Buttons::B | Buttons::SELECT | Buttons::UP,
        Buttons::B | Buttons::SELECT | Buttons::LEFT,
    ] {
        let (next, _) = step(title(), combo(keys), true);
        assert!(matches!(next, AppScene::Title(_)), "{keys:?}");
    }
    let (next, _) = step(title(), held(Buttons::B), true);
    assert!(
        matches!(&next, AppScene::TitleFadeWait(w) if w.replays_title()),
        "B alone is no combo"
    );
}

/// The exit is fixed on T0: input and the signal are ignored while waiting.
#[test]
fn the_replay_wait_ignores_input_and_hands_off_a_white_initializer_on_t21() {
    let (mut scene, trigger) = step(title(), ButtonState::new(), true);
    // T0 composes the first update's coefficient 0: the unfaded frame.
    assert_ne!(trigger[0], WHITE);

    let distraction = [
        pressed(Buttons::A),
        pressed(Buttons::START),
        combo(Buttons::B | Buttons::SELECT),
        ButtonState::new(),
    ];
    let mut frame = trigger;
    for (index, buttons) in distraction
        .into_iter()
        .cycle()
        .take(WAIT_FRAMES_AFTER_TRIGGER - 1)
        .enumerate()
    {
        let (next, shown) = step(scene, buttons, index % 2 == 0);
        let AppScene::TitleFadeWait(wait) = &next else {
            panic!("T{}: still waiting", index + 1);
        };
        assert!(wait.replays_title(), "T{}", index + 1);
        scene = next;
        frame = shown;
    }
    assert!(frame.iter().all(|&p| p == WHITE), "T20 is fully white");

    let (scene, frame) = step(scene, pressed(Buttons::A), false);
    let AppScene::TitleInit(init) = &scene else {
        panic!("T21 installs CB2_InitTitleScreen");
    };
    assert_eq!(init.next_step(), 0, "state 0 is still to run");
    assert!(frame.iter().all(|&p| p == WHITE));
    assert!(!scene.holds_title_music(), "state 4 has not run");

    let (scene, _) = step(scene, ButtonState::new(), false);
    let AppScene::TitleInit(init) = &scene else {
        panic!("T22 runs state 0");
    };
    assert_eq!(init.next_step(), 1);
}

#[test]
fn the_replayed_title_keeps_the_live_save_and_restarts_its_clock() {
    let mut saved = SaveSlot::disabled().load();
    saved.block2.options_window_frame_type = 5;
    let scene = AppScene::Title(Box::new(AnimatedTitle {
        tick: TICK,
        presented: true,
        ..AnimatedTitle::new(TitleScene::blank(), saved)
    }));
    let (mut scene, _) = step(scene, ButtonState::new(), true);
    for _ in 0..WAIT_FRAMES_AFTER_TRIGGER {
        scene = step(scene, ButtonState::new(), false).0;
    }
    // S0..S34 then the settled title.
    for _ in 0..35 {
        assert!(matches!(scene, AppScene::TitleInit(_)));
        scene = step(scene, ButtonState::new(), false).0;
    }
    let AppScene::Title(title) = scene else {
        panic!("the initializer settles into the title");
    };
    assert_eq!(title.saved.block2.options_window_frame_type, 5);
    assert_eq!(title.tick, 0);
    assert!(!title.presented);
}
