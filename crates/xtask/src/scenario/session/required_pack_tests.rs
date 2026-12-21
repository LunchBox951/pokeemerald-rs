//! Keeps the readiness inventory in step with what the game loads: a pack cut
//! down to [`pokeemerald_rs::required_pack_ids`] must still play every path a
//! player reaches. A scene that starts loading an entry readiness does not
//! require fails here, instead of passing readiness and failing mid-game.

use std::collections::BTreeSet;

use pack_format::{PackEntry, PackWriter};
use pokeemerald_rs::main_menu::MainMenuItem;
use pokeemerald_rs::{AppButtons, AppState, BattleOutcome};

use super::restart_tests::save_a_new_game_and_restart_to_continue;
use super::*;
use crate::ScenarioName;

const CONTINUE_FRAME_BUDGET: usize = 600;
const OVERWORLD_FRAMES_AFTER_CONTINUE: usize = 120;

/// The checkout pack holding only the required entries, removed on drop.
struct RequiredOnlyPack(PathBuf);

impl RequiredOnlyPack {
    fn from_checkout() -> Self {
        let source = std::fs::read(assets::AssetPack::repo_pack_path())
            .expect("the checkout pack must be extracted");
        let required: BTreeSet<String> = pokeemerald_rs::required_pack_ids().collect();
        let mut kept = BTreeSet::new();
        let mut writer = PackWriter::new();
        for entry in pack_format::parse_directory(&source).expect("the checkout pack parses") {
            if required.contains(&entry.id) {
                kept.insert(entry.id.clone());
                writer.push(PackEntry {
                    payload: source[entry.offset..entry.offset + entry.length].to_vec(),
                    id: entry.id,
                    kind: entry.kind,
                });
            }
        }
        let absent: Vec<_> = required.difference(&kept).collect();
        assert!(
            absent.is_empty(),
            "the checkout pack lacks required entries {absent:?}"
        );
        let path = std::env::temp_dir().join(format!(
            "pokeemerald-required-only-{}-{:x}.pack",
            std::process::id(),
            unpredictable()
        ));
        std::fs::write(&path, writer.finish().expect("the cut pack writes"))
            .expect("the cut pack is stored");
        Self(path)
    }

    fn selection(&self) -> PackSelection {
        PackSelection::Prepared(self.0.clone())
    }
}

impl Drop for RequiredOnlyPack {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
#[ignore = "needs a local pack produced by `cargo xtask extract`"]
fn the_required_entries_alone_play_new_game_through_the_first_battle() {
    let _pack = crate::extract::REAL_PACK_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let pack = RequiredOnlyPack::from_checkout();
    let report = crate::scenario::run_selected(ScenarioName::BootToFirstFight, &pack.selection())
        .unwrap_or_else(|error| panic!("a pack of the required entries must play: {error}"));
    assert_eq!(
        report.milestones,
        vec![
            AppState::Title,
            AppState::MainMenu(MainMenuItem::NewGame),
            AppState::Intro,
            AppState::Overworld,
            AppState::FirstBattle,
            AppState::Overworld,
        ]
    );
    assert_eq!(report.first_battle_outcome, Some(BattleOutcome::PlayerWon));
}

#[test]
#[ignore = "needs a local pack produced by `cargo xtask extract`"]
fn the_required_entries_alone_continue_a_saved_game_into_the_overworld() {
    let _pack = crate::extract::REAL_PACK_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let pack = RequiredOnlyPack::from_checkout();
    let session = Session::new(&pack.selection()).expect("owned session");
    let mut app = save_a_new_game_and_restart_to_continue(&session);
    // The menu takes a press only once its fade-in ends, so press until it
    // reacts.
    let mut frames = 0;
    while app.state() != AppState::Overworld {
        assert!(
            frames < CONTINUE_FRAME_BUDGET,
            "CONTINUE never reached the overworld, stopped at {:?}",
            app.state()
        );
        let buttons =
            if app.state() == AppState::MainMenu(MainMenuItem::Continue) && frames % 2 == 0 {
                AppButtons::A
            } else {
                AppButtons::NONE
            };
        app.set_headless_buttons(buttons).unwrap();
        assert!(app.step().unwrap());
        frames += 1;
    }
    app.set_headless_buttons(AppButtons::NONE).unwrap();
    for _ in 0..OVERWORLD_FRAMES_AFTER_CONTINUE {
        assert!(app.step().unwrap());
        assert_eq!(app.state(), AppState::Overworld);
    }
}
