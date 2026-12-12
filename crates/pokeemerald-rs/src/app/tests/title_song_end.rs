//! The idle title leaves on its own once `mus_title` ends:
//! `Task_TitleScreenPhase3`'s last branch reads the BGM player's status and
//! begins a white fade to the copyright screen
//! (`pokeemerald/src/title_screen.c:815-820, :830-834`). The pure branch order
//! and fade arithmetic are in `crate::flow::title_song_end_tests`; this drives
//! the same frames through [`App::step`], where the completion signal
//! originates, with a short finite song instead of the real, minutes-long one.

use super::super::{App, SaveSlot};
use super::music_lifecycle::bgm_cue;
use crate::flow::AppScene;
use crate::music::{MusicSession, SessionSlot, SlotActivity};

/// Frames `CB2_InitTitleScreen` runs before `MainCB2` (S0..S34).
const TITLE_INIT_FRAMES: usize = 35;
/// T1..=T21: the frames after the trigger up to the initializer's install.
const WAIT_FRAMES_AFTER_TRIGGER: usize = 21;
/// Well past the song's end, far short of the issue's 10,000 frames.
const MAX_FRAMES_TO_COMPLETION: usize = 400;

/// One short note, a wait and `Fine`: no `Goto`, so it ends, as `mus_title`
/// does (`crates/xtask/src/extract/midi/mod.rs:331-338`).
fn finite_song() -> audio::Song {
    use audio::{Adsr, Event, Instrument, Song, ToneData, WaveData};
    use std::sync::Arc;

    let wave = Arc::new(WaveData::one_shot(1 << 20, vec![100; 64]));
    let voices = vec![Instrument::DirectSound(ToneData::new(wave, Adsr::flat()))];
    let events = vec![
        Event::Voice(0),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 0,
        },
        Event::Wait(48),
        Event::Fine,
    ];
    Song::new(voices, vec![events], 150)
}

/// A headless `App` on the synthetic title pack, settled on the title, with
/// the finite song attached as its BGM. The pack has no `mus_title`, so the
/// fifth initializer frame drops the real title music and the attached song is
/// the only one.
fn app_on_the_title_with_a_finite_song() -> (App, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-4268-title-song-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ));
    crate::pack_test_support::write_scratch_exclusive(
        &path,
        crate::pack_test_support::pack_bytes(crate::pack_test_support::synthetic_title_entries()),
    );
    let pack = assets::AssetPack::load(&path).expect("the synthetic pack loads");
    let title = crate::title::TitleScene::from_pack(&pack).expect("the synthetic title decodes");
    let leaked: &'static std::path::Path = Box::leak(path.clone().into_boxed_path());
    let mut save_slot = SaveSlot::disabled();
    let mut app = App::assemble(
        platform::Platform::new_headless(),
        crate::app::compose_title_scene(title, &mut save_slot),
        save_slot,
        crate::pack_source::PackSource::Test(leaked),
    );
    app.title_audio = crate::app::TitleAudio::Null;
    for _ in 0..TITLE_INIT_FRAMES {
        app.step().unwrap();
    }
    assert!(matches!(app.scene, Some(AppScene::Title(_))));
    let output = platform::AudioOutput::null(crate::music::RING_CAPACITY_FRAMES);
    app.attach_music_for_test(
        MusicSession::start(bgm_cue(finite_song()), output).expect("null backend never errors"),
    );
    (app, path)
}

fn bgm_activity(app: &App) -> Option<SlotActivity> {
    app.music
        .as_ref()
        .map(|music| music.slot_activity(SessionSlot::Bgm))
}

#[test]
fn an_idle_title_returns_through_the_white_fade_once_its_song_ends() {
    let (mut app, path) = app_on_the_title_with_a_finite_song();
    let mut drained = vec![0.0_f32; audio::Sequencer::FRAME_SAMPLES];
    let mut step = |app: &mut App| {
        app.step().unwrap();
        app.drain_music_for_test(&mut drained);
    };

    let mut completed_before_trigger = None;
    for frame in 0..MAX_FRAMES_TO_COMPLETION {
        let complete = bgm_activity(&app) == Some(SlotActivity::Complete);
        step(&mut app);
        if !matches!(app.scene, Some(AppScene::Title(_))) {
            completed_before_trigger = Some((frame, complete));
            break;
        }
        assert!(!complete, "frame {frame}: a finished song must not idle on");
    }
    let (frame, complete) = completed_before_trigger.expect("the idle title must leave");
    assert!(complete, "frame {frame}: left only because the song ended");
    assert!(
        matches!(app.scene, Some(AppScene::TitleFadeWait(_))),
        "the white fade, not the main menu"
    );

    for _ in 1..WAIT_FRAMES_AFTER_TRIGGER {
        step(&mut app);
        assert!(matches!(app.scene, Some(AppScene::TitleFadeWait(_))));
    }
    step(&mut app);
    let Some(AppScene::TitleInit(init)) = &app.scene else {
        panic!("the copyright return installs the title initializer");
    };
    assert_eq!(init.next_step(), 0);

    // The song stays finished (never restarted) until state 4 replaces it, and
    // the replayed title settles and idles.
    for _ in 0..TITLE_INIT_FRAMES {
        assert_ne!(bgm_activity(&app), Some(SlotActivity::Playing));
        step(&mut app);
    }
    assert!(matches!(app.scene, Some(AppScene::Title(_))));
    drop(std::fs::remove_file(&path));
}
