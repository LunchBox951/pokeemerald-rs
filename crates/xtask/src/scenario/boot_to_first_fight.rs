use std::sync::OnceLock;

use pokeemerald_rs::main_menu::MainMenuItem;
use pokeemerald_rs::overworld::{TURN_IN_PLACE_FRAMES, WALK_FRAMES_PER_TILE};
use pokeemerald_rs::{AppButtons, AppState};

use super::{expand_segments, ScenarioFrame, Segment, FADE_WAIT_FRAMES, TITLE_INIT_FRAMES};

const INTRO_HANDOFF_FRAMES: usize = 1;
const BUTTON_EDGE_FRAMES: usize = 1;
/// The frames between the title fade's done frame, which begins the menu's
/// white fade-in, and the one the menu first honours A on: the fade-in's 22
/// updates, then F (the save check), the battery check, the window drawing and
/// the highlight, with the first input poll on the frame after
/// (`InitMainMenu(FALSE)`, `pokeemerald/src/main_menu.c:583-608`;
/// `pokeemerald_rs`'s `flow::boot_setup_frames_tests`).
const MENU_SETUP_FRAMES: usize = 22 + 4;
const WELCOME_FIRST_PROMPT_RUN_INDEX: usize = 0;
const MAIN_SPEECH_FIRST_SCROLL_PROMPT_RUN_INDEX: usize = 8;
const B_CONFIRM_RUN_INDICES: &[usize] = &[
    WELCOME_FIRST_PROMPT_RUN_INDEX,
    MAIN_SPEECH_FIRST_SCROLL_PROMPT_RUN_INDEX,
];

const STEP_OFF_BEDROOM_STAIR_WARP_TILES: usize = 1;
const REENTER_BEDROOM_STAIR_WARP_TILES: usize = 1;
const HOUSE_HALL_TO_FRONT_DOOR_TILES: usize = 6;
/// The frames the front door's exit task ignores input for, counted from the
/// frame after the doormat warp's own (`F1` to `F61` of
/// `pokeemerald_rs`'s `door_arrival` timeline): the fade's 22
/// updates and the two frames the weather task and the exit task take to
/// report it done (`F1`-`F23`), the sixteen frames of the held step south
/// (`F24`-`F39`), the door close's twenty updates, which the exit task starts
/// a frame after the step ends (`F40`-`F59`), and the frames its unfreeze and
/// its unlock each take (`F60`, `F61`). The step replaces the tile the script
/// used to walk off the door by hand.
const DOOR_EXIT_FRAMES: usize = (22 + 1) + WALK_FRAMES_PER_TILE as usize + 20 + 1 + 1;
/// The turn east the first direction pressed after the exit takes: the exit's
/// step is held movement, which leaves the player at rest, so a direction
/// other than the facing turns in place before it steps
/// (`field_player_avatar.c:353-379,587-595`).
const TURN_EAST_FRAMES: usize = TURN_IN_PLACE_FRAMES as usize;
const TOWN_EAST_TO_ROUTE_COLUMN_TILES: usize = 6;
const TOWN_NORTH_TO_ROUTE_EDGE_TILES: usize = 9;
const CROSS_ROUTE_EDGE_TO_RESCUE_TRIGGER_TILES: usize = 1;
/// The frame a completed step is *observed* on, one past the last frame of
/// its walk animation (issue #1039). `input->tookStep` and
/// `input->checkStandardWildEncounter` need `tileTransitionState ==
/// T_TILE_CENTER` (`pokeemerald/src/field_control_avatar.c:118-121`), which
/// `UpdatePlayerAvatarTransitionState` derives from a `heldMovementFinished`
/// the *previous* frame's CB2 `AnimateSprites` set
/// (`src/field_player_avatar.c:901-915`, `src/main.c:188-195`), so a
/// `WALK_FRAMES_PER_TILE` crossing is observed on the frame after its
/// sixteenth. An event fired from that landing makes
/// `ProcessPlayerFieldInput` return TRUE, and `DoCB1_Overworld` then skips
/// `PlayerStep` for the frame (`src/overworld.c:1447-1455`) -- so the script
/// spends one frame per landing event, holding the direction across it, and
/// the walk that follows starts on the next frame.
const STEP_LANDING_FRAMES: usize = 1;
/// The first battle plays its text, and each page prompt
/// waits for a fresh A press: one press opens every period, and the held-A
/// speed-up lasts only that frame.
const FIRST_BATTLE_TEXT_PERIOD_FRAMES: usize = 16;
/// The frames after the trigger landing that the fight takes with that input:
/// the opening, the turns and their holds, and the experience award, up to the
/// frame before the battle slot empties. The fight's rolls follow the field
/// `Random()` stream, which the walk's object events advance, so this count is
/// measured against that stream and moves with it.
///
/// Nine object-event draws precede the trigger landing on script frame 4551:
/// eight from Littleroot Town's two wanderers and one from the Birch's bag on
/// Route 101. The door's exit holds the town's object events frozen until
/// its sixtieth frame (`DOOR_EXIT_FRAMES`), which moves *when* each wanderer
/// draws and which of the two takes each draw, not how many precede the
/// landing: the fight's seed, and so its length, is the one it had before
/// the exit was modelled. The battle slot first empties on frame 5372, so
/// `5372 - 4551 - 1 = 820`.
const FIRST_BATTLE_TEXT_FRAMES: usize = 820;
const FIRST_BATTLE_CONCLUDING_FRAMES: usize = 1;
const FINAL_RELEASE_FRAMES: usize = 1;

#[derive(Debug, Clone, Copy)]
enum ScenarioBlock {
    Segment(Segment),
    IntroTraversal,
    FirstBattleText,
}

const fn segment(buttons: AppButtons, count: usize, expected: AppState) -> Segment {
    Segment {
        buttons,
        count,
        expected,
    }
}

const fn held(buttons: AppButtons, count: usize, expected: AppState) -> ScenarioBlock {
    ScenarioBlock::Segment(segment(buttons, count, expected))
}

const fn walk(direction: AppButtons, tiles: usize, expected: AppState) -> ScenarioBlock {
    held(direction, WALK_FRAMES_PER_TILE as usize * tiles, expected)
}

const SEGMENTS: &[ScenarioBlock] = &[
    // I-2: the title's setup frames and white fade-in ignore input
    // (`TITLE_INIT_FRAMES`).
    held(AppButtons::NONE, TITLE_INIT_FRAMES, AppState::Title),
    // I-3, issue #1329: Start lands in the white title fade-wait
    // (`AppState::Title` throughout), settling on the main menu only once
    // the fade reports done.
    held(AppButtons::START, BUTTON_EDGE_FRAMES, AppState::Title),
    held(AppButtons::NONE, FADE_WAIT_FRAMES, AppState::Title),
    held(
        AppButtons::NONE,
        BUTTON_EDGE_FRAMES,
        AppState::MainMenu(MainMenuItem::NewGame),
    ),
    // The menu's setup tasks run with input ignored (`MENU_SETUP_FRAMES`).
    held(
        AppButtons::NONE,
        MENU_SETUP_FRAMES,
        AppState::MainMenu(MainMenuItem::NewGame),
    ),
    // A on NEW GAME likewise lands in the black menu fade-wait (still
    // reporting the confirmed selection) before the intro loads.
    held(
        AppButtons::A,
        BUTTON_EDGE_FRAMES,
        AppState::MainMenu(MainMenuItem::NewGame),
    ),
    held(
        AppButtons::NONE,
        FADE_WAIT_FRAMES,
        AppState::MainMenu(MainMenuItem::NewGame),
    ),
    held(AppButtons::NONE, BUTTON_EDGE_FRAMES, AppState::Intro),
    ScenarioBlock::IntroTraversal,
    walk(
        AppButtons::DOWN,
        STEP_OFF_BEDROOM_STAIR_WARP_TILES,
        AppState::Overworld,
    ),
    walk(
        AppButtons::UP,
        REENTER_BEDROOM_STAIR_WARP_TILES,
        AppState::Overworld,
    ),
    // The stair tile's warp is a `tookStep` warp (`TryStartStepBasedScript`,
    // `field_control_avatar.c:155-161`): it fires from the landing above.
    held(AppButtons::UP, STEP_LANDING_FRAMES, AppState::Overworld),
    walk(
        AppButtons::DOWN,
        HOUSE_HALL_TO_FRONT_DOOR_TILES,
        AppState::Overworld,
    ),
    // The front door is the doormat's arrow warp (`TryArrowWarp`, `:164-168`),
    // which reads `input->heldDirection` on that same landing frame -- so the
    // direction stays held rather than released here.
    held(AppButtons::DOWN, STEP_LANDING_FRAMES, AppState::Overworld),
    held(AppButtons::NONE, DOOR_EXIT_FRAMES, AppState::Overworld),
    held(AppButtons::RIGHT, TURN_EAST_FRAMES, AppState::Overworld),
    walk(
        AppButtons::RIGHT,
        TOWN_EAST_TO_ROUTE_COLUMN_TILES,
        AppState::Overworld,
    ),
    walk(
        AppButtons::UP,
        TOWN_NORTH_TO_ROUTE_EDGE_TILES,
        AppState::Overworld,
    ),
    walk(
        AppButtons::UP,
        CROSS_ROUTE_EDGE_TO_RESCUE_TRIGGER_TILES,
        AppState::Overworld,
    ),
    // The rescue coord event is a `tookStep` script like the stair warp, so
    // the crossing above keeps its full sixteen animation frames and the
    // battle starts on the landing frame after them.
    held(AppButtons::UP, STEP_LANDING_FRAMES, AppState::FirstBattle),
    ScenarioBlock::FirstBattleText,
    held(
        AppButtons::NONE,
        FIRST_BATTLE_CONCLUDING_FRAMES,
        AppState::Overworld,
    ),
    held(AppButtons::NONE, FINAL_RELEASE_FRAMES, AppState::Overworld),
];

fn intro_confirm_button(run_index: usize) -> AppButtons {
    if B_CONFIRM_RUN_INDICES.contains(&run_index) {
        AppButtons::B
    } else {
        AppButtons::A
    }
}

fn append_intro_traversal(segments: &mut Vec<Segment>) {
    let (handoff_run, intro_runs) = pokeemerald_rs::intro::TRAVERSAL_RUNS
        .split_last()
        .expect("the intro traversal includes its overworld handoff");

    for (run_index, run) in intro_runs.iter().enumerate() {
        segments.push(segment(
            AppButtons::NONE,
            run.frames as usize,
            AppState::Intro,
        ));
        if run.confirm_after {
            segments.push(segment(
                intro_confirm_button(run_index),
                BUTTON_EDGE_FRAMES,
                AppState::Intro,
            ));
        }
    }

    assert!(
        !handoff_run.confirm_after,
        "the intro handoff needs no input"
    );
    let intro_frames = (handoff_run.frames as usize)
        .checked_sub(INTRO_HANDOFF_FRAMES)
        .expect("the intro handoff run includes its transition frame");
    segments.push(segment(AppButtons::NONE, intro_frames, AppState::Intro));
    segments.push(segment(
        AppButtons::NONE,
        INTRO_HANDOFF_FRAMES,
        AppState::Overworld,
    ));
}

fn append_first_battle_text(segments: &mut Vec<Segment>) {
    let mut remaining = FIRST_BATTLE_TEXT_FRAMES;
    while remaining > 0 {
        segments.push(segment(
            AppButtons::A,
            BUTTON_EDGE_FRAMES,
            AppState::FirstBattle,
        ));
        remaining -= BUTTON_EDGE_FRAMES;
        let idle = remaining.min(FIRST_BATTLE_TEXT_PERIOD_FRAMES - BUTTON_EDGE_FRAMES);
        if idle > 0 {
            segments.push(segment(AppButtons::NONE, idle, AppState::FirstBattle));
        }
        remaining -= idle;
    }
}

fn scenario_segments() -> Vec<Segment> {
    let mut segments = Vec::new();
    for block in SEGMENTS {
        match block {
            ScenarioBlock::Segment(segment) => segments.push(*segment),
            ScenarioBlock::IntroTraversal => append_intro_traversal(&mut segments),
            ScenarioBlock::FirstBattleText => append_first_battle_text(&mut segments),
        }
    }
    segments
}

pub(super) fn frames() -> &'static [ScenarioFrame] {
    static FRAMES: OnceLock<Vec<ScenarioFrame>> = OnceLock::new();
    FRAMES.get_or_init(|| expand_segments(&scenario_segments()))
}

#[cfg(test)]
mod tests {
    use crate::scenario::spec;
    use crate::ScenarioName;
    use pokeemerald_rs::main_menu::MainMenuItem;
    use pokeemerald_rs::overworld::WALK_FRAMES_PER_TILE;
    use pokeemerald_rs::{AppButtons, AppState};

    /// One press-frame, [`super::FADE_WAIT_FRAMES`] waiting frames, and one
    /// done-frame for each of the title and menu fade-waits (I-3, issue
    /// #1329), plus the menu's setup frames between them (I-6, issue #2763)
    /// and the title's own before the first press (I-2, issue #2799).
    const EXPECTED_TITLE_AND_MENU_FRAMES: usize =
        super::TITLE_INIT_FRAMES + 2 * (2 + super::FADE_WAIT_FRAMES) + super::MENU_SETUP_FRAMES;
    /// The manual tiles: the bedroom stair's two, the hall's six, the town's
    /// six east and nine north, and the route crossing's one. The tile below
    /// the front door is no longer walked by the script: the door's exit task
    /// walks it ([`EXPECTED_DOOR_EXIT_FRAMES`]), where the route used to count
    /// it as a 25th.
    const EXPECTED_ROUTE_WALK_TILES: usize = 2 + 6 + 6 + 9 + 1;
    /// Frames `F1` to `F61` of the front door's exit, written here as its
    /// upstream tasks rather than as `super::DOOR_EXIT_FRAMES` writes them:
    /// `F1` to `F23` for the fade-in and its two reporting frames, `F24` to
    /// `F59` for the held step and the door close, and `F60` and `F61` for
    /// state 3 and state 4 of `Task_ExitDoor`.
    const EXPECTED_DOOR_EXIT_FRAMES: usize = 23 + 36 + 2;
    /// The turn east that follows the exit, `TURN_IN_PLACE_FRAMES` of the
    /// engine's player.
    const EXPECTED_DOOR_EXIT_TURN_FRAMES: usize = 8;
    /// The three completed-step landings the route runs a field event on
    /// rather than a step, each costing the script a frame of its own
    /// (`super::STEP_LANDING_FRAMES`): the bedroom stair warp, the front
    /// door's arrow warp, and the Route 101 rescue trigger.
    const EXPECTED_STEP_LANDING_FRAMES: usize = 3;
    const EXPECTED_FRAMES_AFTER_TRIGGER_LANDING: usize = 820;
    const EXPECTED_BATTLE_CONCLUSION_FRAMES: usize = 1;
    const EXPECTED_FINAL_RELEASE_FRAMES: usize = 1;
    const EXPECTED_B_CONFIRM_COUNT: usize = 2;
    /// The trigger landing frame, then the fight's text frames.
    const EXPECTED_FIRST_BATTLE_STATE_FRAMES: usize = 1 + 820;

    #[test]
    fn script_has_the_expected_route_and_state_shape() {
        let frames = spec(ScenarioName::BootToFirstFight).frames;

        let expected_total = EXPECTED_TITLE_AND_MENU_FRAMES
            + pokeemerald_rs::intro::TRAVERSAL_FRAMES
            + WALK_FRAMES_PER_TILE as usize * EXPECTED_ROUTE_WALK_TILES
            + EXPECTED_DOOR_EXIT_FRAMES
            + EXPECTED_DOOR_EXIT_TURN_FRAMES
            + EXPECTED_STEP_LANDING_FRAMES
            + EXPECTED_FRAMES_AFTER_TRIGGER_LANDING
            + EXPECTED_BATTLE_CONCLUSION_FRAMES
            + EXPECTED_FINAL_RELEASE_FRAMES;
        assert_eq!(frames.len(), expected_total);

        // I-3, issue #1329: Start and A each land in a fade-wait first
        // (`AppState::Title`/`MainMenu` respectively, held for
        // `FADE_WAIT_FRAMES`), settling on the next milestone only on the
        // frame after. I-6, issue #2763: the A press comes
        // `MENU_SETUP_FRAMES` after the menu first appears.
        let title_press = super::TITLE_INIT_FRAMES;
        let title_wait_start = title_press + 1;
        let title_done = title_wait_start + super::FADE_WAIT_FRAMES;
        let menu_setup_start = title_done + 1;
        let menu_press = menu_setup_start + super::MENU_SETUP_FRAMES;
        let menu_wait_start = menu_press + 1;
        let menu_done = menu_wait_start + super::FADE_WAIT_FRAMES;
        assert_eq!(menu_done + 1, EXPECTED_TITLE_AND_MENU_FRAMES);

        for frame in &frames[..title_press] {
            assert_eq!(frame.buttons, AppButtons::NONE);
            assert_eq!(frame.expected, AppState::Title);
        }
        assert_eq!(frames[title_press].buttons, AppButtons::START);
        assert_eq!(frames[title_press].expected, AppState::Title);
        for frame in &frames[title_wait_start..title_done] {
            assert_eq!(frame.buttons, AppButtons::NONE);
            assert_eq!(frame.expected, AppState::Title);
        }
        assert_eq!(
            frames[title_done].expected,
            AppState::MainMenu(MainMenuItem::NewGame)
        );

        for frame in &frames[menu_setup_start..menu_press] {
            assert_eq!(frame.buttons, AppButtons::NONE);
            assert_eq!(frame.expected, AppState::MainMenu(MainMenuItem::NewGame));
        }
        assert_eq!(frames[menu_press].buttons, AppButtons::A);
        assert_eq!(
            frames[menu_press].expected,
            AppState::MainMenu(MainMenuItem::NewGame)
        );
        for frame in &frames[menu_wait_start..menu_done] {
            assert_eq!(frame.buttons, AppButtons::NONE);
            assert_eq!(frame.expected, AppState::MainMenu(MainMenuItem::NewGame));
        }
        assert_eq!(frames[menu_done].expected, AppState::Intro);

        let intro_start = EXPECTED_TITLE_AND_MENU_FRAMES;
        let intro_end = intro_start + pokeemerald_rs::intro::TRAVERSAL_FRAMES;
        for (offset, frame) in frames[intro_start..intro_end - 1].iter().enumerate() {
            assert_eq!(
                frame.expected,
                AppState::Intro,
                "intro frame {offset} (script index {}) must still be Intro",
                intro_start + offset
            );
        }
        assert_eq!(
            frames[intro_end - 1].expected,
            AppState::Overworld,
            "the intro handoff frame must enter the overworld"
        );
        let b_presses_in_intro = frames[intro_start..intro_end]
            .iter()
            .filter(|frame| frame.buttons == AppButtons::B)
            .count();
        assert_eq!(
            b_presses_in_intro, EXPECTED_B_CONFIRM_COUNT,
            "both B confirmations must reach the app"
        );

        let first_battle_frames = frames
            .iter()
            .filter(|frame| frame.expected == AppState::FirstBattle)
            .count();
        assert_eq!(first_battle_frames, EXPECTED_FIRST_BATTLE_STATE_FRAMES);

        let last = frames.last().expect("the script is non-empty");
        assert_eq!(last.expected, AppState::Overworld);
        assert_eq!(last.buttons, AppButtons::NONE);
    }

    #[test]
    fn intro_segments_follow_the_engine_traversal_runs() {
        let frames = spec(ScenarioName::BootToFirstFight).frames;
        let mut frame_index = EXPECTED_TITLE_AND_MENU_FRAMES;

        for (run_index, run) in pokeemerald_rs::intro::TRAVERSAL_RUNS.iter().enumerate() {
            for frame_in_run in 0..run.frames as usize {
                assert_eq!(
                    frames[frame_index + frame_in_run].buttons,
                    AppButtons::NONE,
                    "run {run_index}: frame {frame_in_run} of {} must be released",
                    run.frames
                );
            }
            frame_index += run.frames as usize;

            if run.confirm_after {
                let buttons = frames[frame_index].buttons;
                let expected = if [0, 8].contains(&run_index) {
                    AppButtons::B
                } else {
                    AppButtons::A
                };
                assert_eq!(
                    buttons, expected,
                    "run {run_index} ends on a wait: script index {frame_index} must press \
                     {expected:?}"
                );
                frame_index += 1;
            } else {
                let buttons = frames.get(frame_index).map(|frame| frame.buttons);
                let confirm = AppButtons::A | AppButtons::B;
                assert!(
                    !buttons.is_some_and(|buttons| buttons.intersects(confirm)),
                    "run {run_index} needs no confirmation: script index {frame_index} must press \
                     no confirm button, not {buttons:?}"
                );
            }
        }

        assert_eq!(
            frame_index,
            EXPECTED_TITLE_AND_MENU_FRAMES + pokeemerald_rs::intro::TRAVERSAL_FRAMES
        );
    }

    #[test]
    #[cfg(feature = "scenario")]
    #[ignore = "needs a local pack produced by `cargo xtask extract`"]
    fn real_pack_boot_to_first_fight_passes_and_reaches_every_milestone_in_order() {
        let _pack = crate::extract::REAL_PACK_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let report = crate::scenario::run_with(ScenarioName::BootToFirstFight, None)
            .expect("boot-to-first-fight should pass against the real pack");
        assert_eq!(
            report.frames_run,
            spec(ScenarioName::BootToFirstFight).frames.len()
        );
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
        assert_eq!(
            report.first_battle_outcome,
            Some(pokeemerald_rs::BattleOutcome::PlayerWon),
            "the scenario must prove a terminal win, not only an emptied battle slot"
        );
    }
}
