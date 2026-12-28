//! The Route 101 first battle against the real battle text (S-6):
//! frame and input regressions that a turn or the result cannot overtake the
//! text before it.
//!
//! Each test runs the rescue trigger through [`OverworldPhase::step`] with the
//! checkout's extracted pack and its battles playing their text. A turn is
//! observed through the text sequence's own count of engine advances
//! ([`OverworldPhase::battle_engine_advances_for_test`]), not through the
//! shared RNG, which frames outside a turn may draw from.

use super::live_battle_text::BattleText;
use super::test_support::*;
use super::{ActiveBattle, OverworldPhase};
use crate::app::App;
use crate::battle_narration::TemplateId;
use crate::flow::battle_sequence::BattleSequence;
use crate::flow::AppScene;
use crate::music::{MusicSession, SessionSlot, SlotActivity};
use crate::new_game;
use assets::{MapId, MoveId, SpeciesId};
use battle::{BattleOutcome, BattlePokemon, Dex, Ivs, MAX_IV};
use engine::overworld::{Direction, PlayerState};
use engine::rng::Rng;
use platform::{ButtonState, Buttons};

pub(super) const NEEDS_PACK: &str = "needs a local pack: run `cargo xtask extract` first";
/// The first Route 101 rescue coord event (`Route101/map.json`, elevation 3).
const ROUTE_101_TRIGGER_TILE: (i32, i32) = (10, 19);
/// `VAR_ROUTE101_STATE` (`include/constants/vars.h`): 1 arms the rescue, 2 marks it consumed.
const VAR_ROUTE101_STATE: u16 = 0x4060;
pub(super) const TREECKO: SpeciesId = SpeciesId(277);
pub(super) const FAST_TEXT_SPEED: u8 = 2;
pub(super) const IDLE_FRAMES: usize = 300;
pub(super) const FRAME_LIMIT: usize = 6_000;
/// The visible glyphs of "TREECKO used\nGROWL!". At the fastest text speed
/// each takes one printer tick.
const GROWL_ANNOUNCEMENT_GLYPHS: usize = 18;
/// `B_WAIT_TIME_LONG` (`include/constants/battle.h:324`). Every turn of the
/// Growl fights below ends a stat or miss message with `waitmessage
/// B_WAIT_TIME_LONG` (`data/battle_scripts_1.s:556-560`, `:273-281`) before the
/// next turn.
pub(super) const WAIT_TIME_LONG: usize = 64;
/// `STRINGID_PKMNGREWTOLV` (`include/constants/battle_string_ids.h`).
pub(super) const LEVEL_UP_MESSAGE: TemplateId = TemplateId::Table(14);

pub(super) fn treecko(level: u8, moves: Vec<MoveId>) -> BattlePokemon {
    let ivs = Ivs {
        hp: MAX_IV,
        attack: MAX_IV,
        defense: MAX_IV,
        speed: MAX_IV,
        sp_attack: MAX_IV,
        sp_defense: MAX_IV,
    };
    BattlePokemon::new(&Dex::new(), TREECKO, level, ivs, 0, moves).expect("Treecko is in the dex")
}

/// A Route 101 phase one tile short of the rescue trigger whose battle plays
/// its text, with `lead` as the party lead, stepped onto the trigger.
fn phase_in_battle(lead: BattlePokemon) -> OverworldPhase {
    let (tx, ty) = ROUTE_101_TRIGGER_TILE;
    let mut phase = OverworldPhase::for_test_with_source(
        crate::overworld::test_support::synthetic_scene(25, 25),
        MapId("MAP_ROUTE101"),
        PlayerState::new((tx - 1, ty), 3, Direction::East),
        None,
        crate::pack_source::PackSource::Repo,
    );
    phase.battle_text = BattleText::Played;
    phase.save2.options_text_speed = FAST_TEXT_SPEED;
    phase.rng = Rng::new(4242);
    phase.set_fresh_lead_for_test(lead);
    walk_one_tile_east(&mut phase);
    assert!(phase.is_first_battle_active(), "{NEEDS_PACK}");
    assert!(phase.battle_sequence.is_some(), "the battle plays its text");
    phase
}

/// A fresh A press on every sixteenth frame, so each prompt is answered soon
/// and the held button speeds up at most one frame in sixteen.
pub(super) fn tapping(frame: usize) -> ButtonState {
    if frame.is_multiple_of(16) {
        pressed(Buttons::A)
    } else {
        ButtonState::new()
    }
}

fn engine_outcome(phase: &OverworldPhase) -> Option<BattleOutcome> {
    match &phase.active_battle {
        Some(ActiveBattle::First(battle)) => battle.outcome(),
        _ => None,
    }
}

pub(super) fn composed_pixels(phase: &OverworldPhase) -> Vec<u32> {
    phase.compose_frame().to_vec()
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_opening_text_holds_the_first_turn_until_its_prompt_is_answered() {
    let mut phase = phase_in_battle(new_game::provisional_starter());
    assert_eq!(phase.battle_engine_advances_for_test(), Some(0));

    // Nothing, then held buttons with no fresh press: neither answers the
    // wild-appearance page prompt.
    for _ in 0..IDLE_FRAMES {
        phase.step(ButtonState::new());
    }
    for button in [Buttons::A, Buttons::B] {
        for _ in 0..IDLE_FRAMES {
            phase.step(held(button));
        }
    }

    assert_eq!(
        phase.battle_engine_advances_for_test(),
        Some(0),
        "no turn has run"
    );
    assert!(phase.is_first_battle_active());
    assert_eq!(phase.first_battle_outcome, None);

    let mut frame = 0;
    while phase.battle_engine_advances_for_test() == Some(0) {
        phase.step(tapping(frame));
        frame += 1;
        assert!(frame < FRAME_LIMIT, "an answered prompt lets the turn run");
    }
    assert_eq!(
        phase.battle_engine_advances_for_test(),
        Some(1),
        "the first turn ran, not an aborted battle"
    );
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_battle_text_is_drawn_over_the_field_while_it_prints() {
    let mut phase = phase_in_battle(new_game::provisional_starter());
    let with_text = composed_pixels(&phase);
    let sequence = phase.battle_sequence.take();
    let field_only = composed_pixels(&phase);
    phase.battle_sequence = sequence;
    assert_ne!(
        with_text, field_only,
        "the textbox covers part of the field"
    );

    for _ in 0..IDLE_FRAMES {
        phase.step(ButtonState::new());
    }

    assert_ne!(
        composed_pixels(&phase),
        with_text,
        "the opening message has been revealed"
    );
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_result_waits_for_the_last_message_after_the_engine_has_decided_it() {
    let mut phase = phase_in_battle(treecko(50, vec![MoveId::POUND]));

    let mut frame = 0;
    while engine_outcome(&phase).is_none() {
        phase.step(tapping(frame));
        frame += 1;
        assert!(frame < FRAME_LIMIT, "a level-50 lead wins in a turn");
    }

    // The engine reports the win, yet the experience message's page prompt is
    // still to be answered: held buttons and idle frames publish nothing.
    for _ in 0..IDLE_FRAMES {
        phase.step(held(Buttons::A));
        phase.step(ButtonState::new());
    }
    assert!(phase.is_first_battle_active());
    assert_eq!(phase.first_battle_outcome, None);
    assert!(phase.lead_for_test().is_none(), "the lead is still on loan");

    let mut frame = 0;
    while phase.is_first_battle_active() {
        phase.step(tapping(frame));
        frame += 1;
        assert!(frame < FRAME_LIMIT, "the last prompt ends the battle");
    }
    assert_eq!(phase.first_battle_outcome, Some(BattleOutcome::PlayerWon));
    assert!(phase.battle_sequence.is_none());
    let lead = phase.lead_for_test().expect("the lead is handed back");
    assert!(lead.level() >= 50);
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn each_turn_of_a_longer_fight_starts_only_after_the_previous_turns_text() {
    // A level-2 Growl user never wins, so the fight runs several turns.
    let mut phase = phase_in_battle(treecko(2, vec![MoveId::GROWL]));

    let mut turn_starts = Vec::new();
    assert_eq!(phase.battle_engine_advances_for_test(), Some(0));
    let mut advances = 0;
    let mut frame = 0;
    while phase.is_first_battle_active() {
        phase.step(tapping(frame));
        // `None` is the sequence's disposal when the battle ends, not a count.
        if let Some(now) = phase.battle_engine_advances_for_test() {
            if now != advances {
                assert_eq!(now, advances + 1, "two turns started in one frame");
                advances = now;
                turn_starts.push(frame);
            }
        }
        frame += 1;
        assert!(frame < FRAME_LIMIT, "the fight ends");
    }

    assert!(turn_starts.len() >= 3, "{turn_starts:?}");
    for pair in turn_starts.windows(2) {
        assert!(
            pair[1] - pair[0] >= GROWL_ANNOUNCEMENT_GLYPHS + WAIT_TIME_LONG,
            "a turn started {} frames after the one before it, before its text and hold could finish: {turn_starts:?}",
            pair[1] - pair[0],
        );
    }
}

/// `mon` with its experience one point short of its next level, so any award
/// levels it.
pub(super) fn one_point_from_the_next_level(mut mon: BattlePokemon) -> BattlePokemon {
    let dex = Dex::new();
    let growth_rate = dex.species(mon.species()).unwrap().growth_rate;
    let next = assets::experience_for_level(growth_rate, mon.level() + 1).unwrap();
    let prompt = mon
        .apply_experience(&dex, next - 1 - mon.experience())
        .expect("the experience applies");
    assert_eq!(prompt, None, "short of the next level");
    mon
}

/// A level-15 Torchic with a full moveset, one experience point short of the
/// level-16 move it will be asked to learn.
pub(super) fn torchic_one_point_from_a_move_prompt() -> BattlePokemon {
    const TORCHIC: SpeciesId = SpeciesId(280);
    let mon = BattlePokemon::new(
        &Dex::new(),
        TORCHIC,
        15,
        Ivs::default(),
        0,
        vec![MoveId::SCRATCH, MoveId::GROWL, MoveId::TACKLE, MoveId::LEER],
    )
    .expect("a four-move Torchic is representable");
    one_point_from_the_next_level(mon)
}

fn queued(phase: &OverworldPhase) -> Vec<TemplateId> {
    phase
        .battle_sequence
        .as_ref()
        .map_or_else(Vec::new, BattleSequence::queued_templates)
}

/// Answers prompts until exactly `templates` are queued behind the print on
/// screen, failing if the battle ends first.
fn tap_until_queued(phase: &mut OverworldPhase, templates: &[TemplateId]) {
    let mut frame = 0;
    while queued(phase) != templates {
        phase.step(tapping(frame));
        frame += 1;
        assert!(
            phase.is_first_battle_active() && frame < FRAME_LIMIT,
            "the battle never queued exactly {templates:?}"
        );
    }
}

/// Nothing, then held buttons with no fresh press: neither answers a prompt.
fn idle_and_hold(phase: &mut OverworldPhase) {
    for _ in 0..IDLE_FRAMES {
        phase.step(ButtonState::new());
    }
    for button in [Buttons::A, Buttons::B] {
        for _ in 0..IDLE_FRAMES {
            phase.step(held(button));
        }
    }
}

/// `BattleScript_LevelUp` prints `STRINGID_PKMNGREWTOLV`
/// (`data/battle_scripts_1.s:3155`-`:3157`) after the experience line. Its page
/// prompt holds the decided battle, and no `waitmessage` follows it.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_level_up_message_waits_for_a_press_before_the_result() {
    let lead = one_point_from_the_next_level(treecko(50, vec![MoveId::POUND]));
    let mut phase = phase_in_battle(lead);

    // The experience line is on screen with only the level-up line behind it.
    tap_until_queued(&mut phase, &[LEVEL_UP_MESSAGE]);
    tap_until_queued(&mut phase, &[]);
    idle_and_hold(&mut phase);

    assert_eq!(engine_outcome(&phase), Some(BattleOutcome::PlayerWon));
    assert!(phase.is_first_battle_active(), "the line waits for a press");
    assert_eq!(phase.first_battle_outcome, None);
    assert!(phase.lead_for_test().is_none(), "the lead is still on loan");

    phase.step(pressed(Buttons::B));
    let mut frames = 0;
    while phase.is_first_battle_active() {
        phase.step(ButtonState::new());
        frames += 1;
        assert!(frames < WAIT_TIME_LONG, "the level-up line holds nothing");
    }

    assert_eq!(phase.first_battle_outcome, Some(BattleOutcome::PlayerWon));
    let lead = phase.lead_for_test().expect("the lead is handed back");
    assert_eq!(lead.level(), 51);
}

fn phase_of(app: &App) -> &OverworldPhase {
    match app.scene_for_test() {
        Some(AppScene::Overworld(phase)) => phase,
        _ => panic!("the app left the overworld"),
    }
}

fn app_step(app: &mut App, buttons: Buttons) {
    app.set_headless_buttons(buttons)
        .expect("a headless app takes buttons");
    assert!(app.step().expect("a headless frame runs"));
}

/// What the next frame samples: `IsSEPlaying` over the app's audio session.
fn effect_playing(app: &App) -> bool {
    app.music_for_test()
        .is_some_and(MusicSession::is_se_playing)
}

/// [`tap_until_queued`] through the app's own frames.
fn app_tap_until_queued(app: &mut App, templates: &[TemplateId]) {
    let mut frame = 0;
    while queued(phase_of(app)) != templates {
        let buttons = if frame % 16 == 0 {
            Buttons::A
        } else {
            Buttons::NONE
        };
        app_step(app, buttons);
        frame += 1;
        assert!(
            phase_of(app).is_first_battle_active() && frame < FRAME_LIMIT,
            "the battle never queued exactly {templates:?}"
        );
    }
}

/// The level-up fanfare starts when its line reaches the front
/// (`data/battle_scripts_1.s:3156`-`:3157`) on the second effect player
/// (`sound/song_table.inc:376`), and the line's `WAIT_SE` holds its page prompt
/// until that player stops.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_level_up_line_holds_while_its_fanfare_plays() {
    /// Comfortably more frames than the line's two dozen glyphs take.
    const FRAMES_THE_LINE_PRINTS_WITHIN: usize = 60;
    let lead = one_point_from_the_next_level(treecko(50, vec![MoveId::POUND]));
    let mut app = App::new_headless_in_scene(AppScene::Overworld(Box::new(phase_in_battle(lead))));

    app_tap_until_queued(&mut app, &[LEVEL_UP_MESSAGE]);
    app_tap_until_queued(&mut app, &[]);
    assert!(
        app.music_for_test().is_none(),
        "no fanfare before the line reaches the front"
    );

    app_step(&mut app, Buttons::NONE);
    let session = app
        .music_for_test()
        .expect("the level-up line starts its fanfare");
    assert_eq!(
        session.slot_activity(SessionSlot::Se2),
        SlotActivity::Playing
    );
    assert!(!session.is_fanfare_task_inactive());

    let mut held = Vec::new();
    while effect_playing(&app) {
        let buttons = if held.len() % 2 == 0 {
            Buttons::A
        } else {
            Buttons::NONE
        };
        app_step(&mut app, buttons);
        assert!(
            phase_of(&app).is_first_battle_active(),
            "a press ended the battle while the fanfare played"
        );
        held.push(composed_pixels(phase_of(&app)));
        assert!(held.len() < FRAME_LIMIT, "the fanfare ends");
    }
    assert!(
        held.len() > FRAMES_THE_LINE_PRINTS_WITHIN,
        "the fanfare outlasts the line's printing: {} frames",
        held.len()
    );
    let still = held.last().expect("the fanfare played").clone();
    assert!(
        held[FRAMES_THE_LINE_PRINTS_WITHIN..]
            .iter()
            .all(|frame| *frame == still),
        "the printed line holds still"
    );

    // The releasing frame reveals nothing, the next arms the page prompt, and
    // its arrow shows on the one after (`text.c:1023`, `:1211`).
    for _ in 0..2 {
        app_step(&mut app, Buttons::NONE);
        let unchanged = composed_pixels(phase_of(&app)) == still;
        assert!(unchanged, "no prompt yet");
    }
    app_step(&mut app, Buttons::NONE);
    assert!(
        composed_pixels(phase_of(&app)) != still,
        "the page prompt follows the fanfare"
    );
    for _ in 0..IDLE_FRAMES {
        app_step(&mut app, Buttons::NONE);
    }
    assert!(
        phase_of(&app).is_first_battle_active(),
        "the line waits for a fresh press"
    );

    app_step(&mut app, Buttons::B);
    let mut frames = 0;
    while phase_of(&app).is_first_battle_active() {
        app_step(&mut app, Buttons::NONE);
        frames += 1;
        assert!(frames < WAIT_TIME_LONG, "the level-up line holds nothing");
    }
    assert_eq!(
        phase_of(&app).first_battle_outcome,
        Some(BattleOutcome::PlayerWon)
    );
}

/// The level-up line comes before the move its level teaches is asked about
/// (`data/battle_scripts_1.s:3155`-`:3167`), and nothing behind it moves until
/// it is answered.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_level_up_message_precedes_the_move_question_of_its_level() {
    let mut phase = phase_in_battle(torchic_one_point_from_a_move_prompt());

    // `STRINGID_TRYTOLEARNMOVE1` through `3`.
    let question = [16, 17, 18].map(TemplateId::Table);
    let level_up_then_question = [&[LEVEL_UP_MESSAGE], &question[..]].concat();
    tap_until_queued(&mut phase, &level_up_then_question);
    tap_until_queued(&mut phase, &question);
    let advances = phase.battle_engine_advances_for_test();
    idle_and_hold(&mut phase);

    assert_eq!(queued(&phase), question, "the level-up line waits");
    assert_eq!(phase.battle_engine_advances_for_test(), advances);
    assert!(move_prompt_pending(&phase), "declined ahead of its text");

    tap_until_queued(&mut phase, &question[1..]);
}

fn move_prompt_pending(phase: &OverworldPhase) -> bool {
    match &phase.active_battle {
        Some(ActiveBattle::First(battle)) => battle.pending_move_learn().is_some(),
        _ => false,
    }
}

/// The turn engine asks the move-learning question as its turn resolves, but
/// the decline is made only once the turn's text, ending in the three
/// "trying to learn" prints (`battle_scripts_1.s:3164-3167`), has printed.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_move_learning_decision_is_made_only_after_the_text_that_asks_it() {
    /// The three prints ahead of the question hold well over this many
    /// glyphs, and the fastest text speed prints one per frame.
    const FRAMES_THE_QUESTION_TAKES: usize = 100;
    let lead = torchic_one_point_from_a_move_prompt();
    let moves_before: Vec<MoveId> = lead.moves().iter().map(|known| known.move_id).collect();
    let mut phase = phase_in_battle(lead);

    let mut frame = 0;
    while !move_prompt_pending(&phase) {
        phase.step(tapping(frame));
        frame += 1;
        assert!(frame < FRAME_LIMIT, "the award crosses level 16");
    }
    for _ in 0..FRAMES_THE_QUESTION_TAKES {
        phase.step(ButtonState::new());
        assert!(move_prompt_pending(&phase), "declined ahead of its text");
    }

    let mut frame = 0;
    while phase.is_first_battle_active() {
        phase.step(tapping(frame));
        frame += 1;
        assert!(
            frame < FRAME_LIMIT,
            "the declined prompt lets the fight end"
        );
    }
    assert_eq!(phase.first_battle_outcome, Some(BattleOutcome::PlayerWon));
    let lead = phase.lead_for_test().expect("the lead is handed back");
    assert!(lead.level() >= 16);
    let moves_after: Vec<MoveId> = lead.moves().iter().map(|known| known.move_id).collect();
    assert_eq!(moves_after, moves_before, "declining keeps the moveset");
}

/// A battle-text setup failure must not consume the rescue: the trigger stays
/// armed so a later step can retry once the pack is repaired.
#[test]
fn a_rejected_battle_text_setup_leaves_the_rescue_armed() {
    let (tx, ty) = ROUTE_101_TRIGGER_TILE;
    let missing: &'static std::path::Path =
        Box::leak(std::path::PathBuf::from("/nonexistent/birch-verify-pack").into_boxed_path());
    let mut phase = OverworldPhase::for_test_with_source(
        crate::overworld::test_support::synthetic_scene(25, 25),
        MapId("MAP_ROUTE101"),
        PlayerState::new((tx - 1, ty), 3, Direction::East),
        None,
        crate::pack_source::PackSource::Test(missing),
    );
    phase.battle_text = BattleText::Played;
    phase.rng = Rng::new(4242);
    phase.set_fresh_lead_for_test(new_game::provisional_starter());
    assert_eq!(phase.save1.event_data.var_get(VAR_ROUTE101_STATE), Ok(1));

    walk_one_tile_east(&mut phase);

    assert!(
        !phase.is_first_battle_active(),
        "setup failed, so no battle"
    );
    assert!(phase.lead.is_some(), "the lead was restored");
    assert_eq!(
        phase.save1.event_data.var_get(VAR_ROUTE101_STATE),
        Ok(1),
        "the rescue must stay armed after a setup rejection"
    );
}

/// A Route 101 phase on the rescue tile whose battle text has no pack to load.
fn phase_with_missing_pack() -> OverworldPhase {
    let (tx, ty) = ROUTE_101_TRIGGER_TILE;
    let missing: &'static std::path::Path =
        Box::leak(std::path::PathBuf::from("/nonexistent/birch-verify-pack").into_boxed_path());
    let mut phase = OverworldPhase::for_test_with_source(
        crate::overworld::test_support::synthetic_scene(25, 25),
        MapId("MAP_ROUTE101"),
        PlayerState::new((tx, ty), 3, Direction::East),
        None,
        crate::pack_source::PackSource::Test(missing),
    );
    phase.battle_text = BattleText::Played;
    phase.rng = Rng::new(4242);
    phase.set_fresh_lead_for_test(new_game::provisional_starter());
    phase
}

/// The scripted opponent's personality and IVs, and the RNG state after the start.
fn started_opponent(phase: &OverworldPhase) -> (u32, Ivs, u32) {
    let Some(ActiveBattle::First(battle)) = &phase.active_battle else {
        panic!("the first battle should be active");
    };
    let enemy = battle.enemy();
    (enemy.personality(), enemy.ivs(), phase.rng.state())
}

/// A rejected battle-text setup draws nothing: the repaired retry starts the
/// same opponent from the same stream as a clean start (`begin_first_battle`).
#[test]
fn a_rejected_battle_text_setup_leaves_the_rng_untouched() {
    let mut phase = phase_with_missing_pack();
    let rng_before = phase.rng.state();

    phase.begin_first_battle();

    assert!(
        !phase.is_first_battle_active(),
        "setup failed, so no battle"
    );
    assert!(phase.lead.is_some(), "the lead was restored");
    assert_eq!(
        phase.save1.event_data.var_get(VAR_ROUTE101_STATE),
        Ok(1),
        "the rescue stays armed"
    );
    assert_eq!(
        phase.rng.state(),
        rng_before,
        "a rejected setup must not consume RNG"
    );

    phase.battle_text = BattleText::Skipped;
    phase.begin_first_battle();
    let retried = started_opponent(&phase);

    let mut clean = phase_with_missing_pack();
    clean.battle_text = BattleText::Skipped;
    clean.begin_first_battle();
    assert_eq!(
        retried,
        started_opponent(&clean),
        "the repaired retry matches a clean start"
    );
}
