//! The Route 103 trainer battles against the real battle text (S-6): frame and
//! input regressions that the prize, the white-out, a replacement and the
//! result cannot overtake the text before them.
//!
//! The rival is challenged with A and a sight trainer is walked into through
//! [`OverworldPhase::step`], with the checkout's extracted pack and battles
//! playing their text. The print on screen is told apart by the templates
//! still queued behind it.

use super::live_battle_text::BattleText;
use super::live_first_battle_tests::{
    composed_pixels, one_point_from_the_next_level, tapping, torchic_one_point_from_a_move_prompt,
    FAST_TEXT_SPEED, FRAME_LIMIT, IDLE_FRAMES, LEVEL_UP_MESSAGE, NEEDS_PACK, WAIT_TIME_LONG,
};
use super::route103_rival_test_support::{
    overmatched_treecko_lead, overwhelming_treecko_lead, FLAG_HIDE_ROUTE_103_RIVAL, RIVAL_TILE,
    ROUTE_103, TRAINER_FLAGS_START,
};
use super::sight_trainer_approach::SightApproach;
use super::test_support::{held, pressed};
use super::{ActiveBattle, OverworldPhase};
use crate::battle_narration::TemplateId;
use crate::flow::battle_sequence::BattleSequence;
use crate::pack_source::PackSource;
use assets::{SpeciesId, TrainerDefeatSpeechContext};
use battle::{BattleOutcome, BattlePokemon};
use engine::overworld::{Direction, PlayerState};
use engine::rng::Rng;
use platform::{ButtonState, Buttons};

/// `STRINGID_PLAYERGOTMONEY`, `_PLAYERWHITEOUT` and `_PLAYERWHITEOUT2`
/// (`include/constants/battle_string_ids.h`).
const PRIZE_MESSAGE: TemplateId = TemplateId::Table(30);
const FIRST_WHITEOUT: TemplateId = TemplateId::Table(31);
const SECOND_WHITEOUT: TemplateId = TemplateId::Table(32);
/// `STRINGID_SWITCHINMON`'s wording for a trainer's replacement
/// (`src/battle_message.c:2109`-`:2118`).
const TRAINER_SENDS_OUT: TemplateId = TemplateId::Special("sText_Trainer1SentOutPkmn2");

const RHETT: u16 = 703;
const DAISY: u16 = 36;
const SPECIES_ROSELIA: SpeciesId = SpeciesId(363);
/// Where a player is seen by Rhett (at `(67, 5)`, facing south) and by Daisy
/// (at `(71, 11)`, facing south first), one tile away (`Route103/map.json`).
const BELOW_RHETT: (i32, i32) = (67, 6);
const BELOW_DAISY: (i32, i32) = (71, 12);

/// `4 * last level * class value` (`GetTrainerMoneyToGive`): the rival's level
/// 5 at 15, Rhett's level 15 at 8 and Daisy's level 14 at 10
/// (`src/data/trainer_parties.h`, `src/battle_main.c` `gTrainerMoneyTable`).
const RIVAL_PRIZE: u32 = 4 * 5 * 15;
const RHETT_PRIZE: u32 = 4 * 15 * 8;
const DAISY_PRIZE: u32 = 4 * 14 * 10;
const WALLET: u32 = 3_000;

fn missing_pack() -> PackSource {
    PackSource::Test(Box::leak(
        std::path::PathBuf::from("/nonexistent/birch-verify-pack").into_boxed_path(),
    ))
}

/// A Route 103 phase playing battle text, over an open synthetic room holding
/// the map's real object events.
fn route_103(player: PlayerState, source: PackSource, lead: BattlePokemon) -> OverworldPhase {
    let mut phase = OverworldPhase::for_test_with_source(
        crate::overworld::test_support::synthetic_scene(80, 16),
        ROUTE_103,
        player,
        None,
        source,
    )
    .with_private_object_event_rng();
    phase.battle_text = BattleText::Played;
    phase.save2.options_text_speed = FAST_TEXT_SPEED;
    phase.save2.player_name = [0xFF; 8];
    let name = engine::text::encode_str("REPO").expect("the name is encodable");
    phase.save2.player_name[..name.len()].copy_from_slice(&name);
    phase.save1.money = WALLET;
    phase.rng = Rng::new(4242);
    phase.set_fresh_lead_for_test(lead);
    phase
}

fn facing_the_rival(source: PackSource, lead: BattlePokemon) -> OverworldPhase {
    let (x, y) = RIVAL_TILE;
    route_103(
        PlayerState::new((x - 1, y), 3, Direction::East),
        source,
        lead,
    )
}

/// The rival, challenged with A against the checkout pack.
fn challenged_rival(lead: BattlePokemon) -> OverworldPhase {
    let mut phase = facing_the_rival(PackSource::Repo, lead);
    phase.step(pressed(Buttons::A));
    assert!(phase.in_battle(), "{NEEDS_PACK}");
    assert!(phase.battle_sequence.is_some(), "the battle plays its text");
    phase
}

/// A sight trainer's scan, approach and intro speech, up to the frame that
/// hands off to the battle.
fn spotted_at((x, y): (i32, i32), lead: BattlePokemon) -> OverworldPhase {
    let mut phase = route_103(
        PlayerState::new((x, y), 3, Direction::North),
        PackSource::Repo,
        lead,
    );
    let mut frame = 0;
    while !phase.is_sight_trainer_battle_active() {
        phase.step(tapping(frame));
        frame += 1;
        assert!(frame < FRAME_LIMIT, "the approach hands off");
    }
    assert!(phase.battle_sequence.is_some(), "{NEEDS_PACK}");
    phase
}

fn engine_outcome(phase: &OverworldPhase) -> Option<BattleOutcome> {
    match &phase.active_battle {
        Some(ActiveBattle::Rival { battle, .. } | ActiveBattle::SightTrainer { battle, .. }) => {
            battle.outcome()
        }
        _ => None,
    }
}

fn move_prompt_pending(phase: &OverworldPhase) -> bool {
    matches!(
        &phase.active_battle,
        Some(ActiveBattle::Rival { battle, .. }) if battle.pending_move_learn().is_some()
    )
}

fn queued(phase: &OverworldPhase) -> Vec<TemplateId> {
    phase
        .battle_sequence
        .as_ref()
        .map_or_else(Vec::new, BattleSequence::queued_templates)
}

fn print_completed(phase: &OverworldPhase) -> bool {
    phase
        .battle_sequence
        .as_ref()
        .is_some_and(BattleSequence::print_completed_for_test)
}

fn defeated_flag(phase: &OverworldPhase, flag: u16) -> bool {
    phase.save1.event_data.flag_get(flag).unwrap()
}

/// Answers prompts until `done`.
fn tap_until(phase: &mut OverworldPhase, done: impl Fn(&OverworldPhase) -> bool) {
    let mut frame = 0;
    while !done(phase) {
        phase.step(tapping(frame));
        frame += 1;
        assert!(frame < FRAME_LIMIT, "the battle keeps moving");
    }
}

/// How many input-free frames pass before `done`.
fn frames_until(phase: &mut OverworldPhase, done: impl Fn(&OverworldPhase) -> bool) -> usize {
    (1..FRAME_LIMIT)
        .find(|_| {
            phase.step(ButtonState::new());
            done(phase)
        })
        .expect("the hold releases")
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

fn assert_the_opening_holds_the_first_turn(phase: &mut OverworldPhase) {
    assert_eq!(phase.battle_engine_advances_for_test(), Some(0));
    let with_text = composed_pixels(phase);
    let sequence = phase.battle_sequence.take();
    assert_ne!(composed_pixels(phase), with_text, "the textbox is drawn");
    phase.battle_sequence = sequence;

    idle_and_hold(phase);

    assert_eq!(
        phase.battle_engine_advances_for_test(),
        Some(0),
        "no turn ran"
    );
    assert!(phase.in_battle());
    tap_until(phase, |phase| {
        phase.battle_engine_advances_for_test() != Some(0)
    });
    assert_eq!(phase.battle_engine_advances_for_test(), Some(1));
}

/// A won battle from the engine's verdict to the field: the wallet is paid
/// after the defeat speech and before the prize message, and the battle ends
/// on the 64th frame after that message (`data/battle_scripts_1.s:2920`-`:2943`).
fn assert_the_prize_and_result_wait_for_their_text(
    phase: &mut OverworldPhase,
    prize: u32,
    flags: &[u16],
) {
    let unfinished = |phase: &OverworldPhase| {
        assert!(phase.in_battle(), "the battle still owns the frame");
        assert!(phase.lead_for_test().is_none(), "the lead is on loan");
        assert_eq!(phase.rival_battle_outcome(), None);
        assert_eq!(phase.sight_trainer_battle_outcome(), None);
        for &flag in flags {
            assert!(!defeated_flag(phase, flag), "flag {flag:#x} set early");
        }
    };
    tap_until(phase, |phase| engine_outcome(phase).is_some());
    idle_and_hold(phase);
    unfinished(phase);
    assert_eq!(
        phase.save1.money, WALLET,
        "the engine's verdict pays nothing"
    );

    // The defeat speech is on screen with only the prize message behind it.
    tap_until(phase, |phase| queued(phase) == [PRIZE_MESSAGE]);
    idle_and_hold(phase);
    assert_eq!(queued(phase), [PRIZE_MESSAGE], "the speech waits for A");
    assert_eq!(phase.save1.money, WALLET, "unpaid during the speech");

    tap_until(phase, |phase| queued(phase).is_empty());
    assert_eq!(
        phase.save1.money,
        WALLET + prize,
        "paid as the message starts"
    );
    idle_and_hold(phase);
    unfinished(phase);

    tap_until(phase, print_completed);
    let hold = frames_until(phase, |phase| !phase.in_battle());
    assert_eq!(hold, WAIT_TIME_LONG);
    assert!(phase.battle_sequence.is_none());
    assert!(phase.lead_for_test().is_some(), "the lead is handed back");
    assert_eq!(phase.save1.money, WALLET + prize, "paid once");
    for &flag in flags {
        assert!(defeated_flag(phase, flag), "flag {flag:#x}");
    }
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_rival_opening_text_holds_the_first_turn_until_its_prompt_is_answered() {
    let mut phase = challenged_rival(overwhelming_treecko_lead());
    assert_the_opening_holds_the_first_turn(&mut phase);
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn the_rival_prize_and_result_wait_for_the_defeat_speech_and_prize_message() {
    let mut phase = challenged_rival(overwhelming_treecko_lead());
    let trainer = match &phase.active_battle {
        Some(ActiveBattle::Rival { trainer_id, .. }) => *trainer_id,
        _ => panic!("the rival battle is active"),
    };
    assert_the_prize_and_result_wait_for_their_text(
        &mut phase,
        RIVAL_PRIZE,
        &[FLAG_HIDE_ROUTE_103_RIVAL, TRAINER_FLAGS_START + trainer.0],
    );
    assert_eq!(phase.rival_battle_outcome(), Some(BattleOutcome::PlayerWon));
}

/// Each white-out print is followed by `waitmessage B_WAIT_TIME_LONG`, and
/// the money, the heal and the warp follow both
/// (`data/battle_scripts_1.s:2951`-`:2957`).
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_rival_loss_holds_each_white_out_print_for_sixty_four_frames() {
    let mut phase = challenged_rival(overmatched_treecko_lead());
    phase.save1.money = 2_001;

    tap_until(&mut phase, |phase| queued(phase) == [SECOND_WHITEOUT]);
    tap_until(&mut phase, print_completed);
    assert_eq!(engine_outcome(&phase), Some(BattleOutcome::PlayerLost));
    assert_eq!(
        frames_until(&mut phase, |phase| queued(phase).is_empty()),
        WAIT_TIME_LONG
    );
    idle_and_hold(&mut phase);
    assert!(phase.in_battle(), "the second print waits for a press");
    tap_until(&mut phase, print_completed);
    assert!(phase.in_battle());
    assert_eq!(phase.save1.money, 2_001, "nothing is taken before the end");
    assert_eq!(phase.rival_battle_outcome(), None);
    assert_eq!(
        frames_until(&mut phase, |phase| !phase.in_battle()),
        WAIT_TIME_LONG
    );

    assert_eq!(
        phase.rival_battle_outcome(),
        Some(BattleOutcome::PlayerLost)
    );
    assert_eq!(phase.save1.money, 1_000, "half, rounded down");
    let lead = phase.lead_for_test().expect("the lead is handed back");
    assert_eq!(lead.current_hp(), lead.stats().max_hp, "healed");
    assert!(!defeated_flag(&phase, FLAG_HIDE_ROUTE_103_RIVAL));
    assert!(
        !queued(&phase).contains(&FIRST_WHITEOUT),
        "the text is gone with the battle"
    );
}

/// The move-learning decline releases the trainer's defeat, so the prize it
/// reports is paid at its message like any other.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_rival_prize_released_by_a_move_learning_decision_is_paid_after_its_text() {
    let mut phase = challenged_rival(torchic_one_point_from_a_move_prompt());

    tap_until(&mut phase, move_prompt_pending);
    for _ in 0..IDLE_FRAMES {
        phase.step(ButtonState::new());
    }
    assert!(move_prompt_pending(&phase), "declined ahead of its text");
    assert_eq!(phase.save1.money, WALLET);

    tap_until(&mut phase, |phase| !phase.in_battle());
    assert_eq!(phase.rival_battle_outcome(), Some(BattleOutcome::PlayerWon));
    assert_eq!(phase.save1.money, WALLET + RIVAL_PRIZE);
}

#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_sight_trainer_battle_waits_for_its_opening_prize_and_result_text() {
    let mut phase = spotted_at(BELOW_RHETT, overwhelming_treecko_lead());
    assert!(phase.dialog.is_none(), "the field intro closed");
    assert_the_opening_holds_the_first_turn(&mut phase);
    assert_the_prize_and_result_wait_for_their_text(
        &mut phase,
        RHETT_PRIZE,
        &[TRAINER_FLAGS_START + RHETT],
    );
    assert_eq!(
        phase.sight_trainer_battle_outcome(),
        Some(BattleOutcome::PlayerWon)
    );
}

/// A replacement's send-out has no `waitmessage`
/// (`data/battle_scripts_1.s:2883`-`:2893`): the next turn starts on the frame
/// its print completes, and no earlier.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_trainer_replacement_is_named_and_holds_the_next_turn_only_while_it_prints() {
    let mut phase = spotted_at(BELOW_DAISY, overwhelming_treecko_lead());

    tap_until(&mut phase, |phase| {
        queued(phase).contains(&TRAINER_SENDS_OUT)
    });
    tap_until(&mut phase, |phase| {
        !queued(phase).contains(&TRAINER_SENDS_OUT)
    });
    let advances = phase.battle_engine_advances_for_test();
    let Some(ActiveBattle::SightTrainer { battle, .. }) = &phase.active_battle else {
        panic!("Daisy's second party member is out");
    };
    assert_eq!(battle.enemy().species(), SPECIES_ROSELIA);
    let ability = battle.enemy().native_ability();
    let scene = phase
        .battle_sequence
        .as_ref()
        .expect("still playing")
        .scene();
    assert_eq!(scene.opponent.name, "ROSELIA");
    assert_eq!(scene.opponent.ability, Some(ability));

    let mut frames = 0;
    while phase.battle_engine_advances_for_test() == advances {
        assert!(
            !print_completed(&phase),
            "a finished send-out holds nothing"
        );
        phase.step(ButtonState::new());
        frames += 1;
        assert!(frames < FRAME_LIMIT, "the send-out needs no press");
    }
    assert!(frames > 1, "the send-out is printed before the next turn");

    tap_until(&mut phase, |phase| !phase.in_battle());
    assert_eq!(phase.save1.money, WALLET + DAISY_PRIZE);
    assert!(defeated_flag(&phase, TRAINER_FLAGS_START + DAISY));
}

/// The experience loop, level-up line included, finishes before the fainted
/// Pokémon's trainer sends out the next one (`src/battle_util.c:1912`-`:1947`).
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_trainer_replacement_waits_for_the_level_up_message() {
    let lead = one_point_from_the_next_level(overwhelming_treecko_lead());
    let mut phase = spotted_at(BELOW_DAISY, lead);

    tap_until(&mut phase, |phase| {
        queued(phase) == [LEVEL_UP_MESSAGE, TRAINER_SENDS_OUT]
    });
    tap_until(&mut phase, |phase| queued(phase) == [TRAINER_SENDS_OUT]);
    let advances = phase.battle_engine_advances_for_test();
    idle_and_hold(&mut phase);
    assert_eq!(queued(&phase), [TRAINER_SENDS_OUT], "the line waits for A");
    assert_eq!(phase.battle_engine_advances_for_test(), advances);
    assert!(phase.in_battle());
    assert_eq!(phase.save1.money, WALLET);

    tap_until(&mut phase, |phase| !phase.in_battle());
    assert_eq!(phase.save1.money, WALLET + DAISY_PRIZE);
}

/// A trainer battle's messages print through the same
/// `BattlePutTextOnWindow` path as a wild battle's
/// (`pokeemerald/src/battle_message.c:3007-3014`).
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn a_rival_battles_text_repairs_only_an_out_of_range_saved_text_speed() {
    for (saved, expected) in (0..=7).zip([0, 1, 2, 1, 1, 1, 1, 1]) {
        let mut phase = facing_the_rival(PackSource::Repo, overwhelming_treecko_lead());
        phase.save2.options_text_speed = saved;

        phase.step(pressed(Buttons::A));

        assert!(phase.in_battle(), "{NEEDS_PACK}");
        assert!(phase.battle_sequence.is_some(), "the battle plays its text");
        assert_eq!(phase.save2.options_text_speed, expected, "saved {saved}");
    }
}

/// A rejected battle-text setup starts nothing and draws nothing, so the
/// repaired retry is a clean start.
#[test]
fn a_rival_whose_text_cannot_load_draws_nothing_and_can_be_challenged_again() {
    let started = |phase: &OverworldPhase| {
        let Some(ActiveBattle::Rival { battle, .. }) = &phase.active_battle else {
            panic!("the rival battle should be active");
        };
        (battle.enemy().personality(), phase.rng.state())
    };
    let mut phase = facing_the_rival(missing_pack(), overwhelming_treecko_lead());
    phase.save2.options_text_speed = 5;
    let rng_before = phase.rng.state();

    phase.step(pressed(Buttons::A));

    assert!(!phase.in_battle(), "setup failed, so no battle");
    assert!(phase.lead_for_test().is_some(), "the lead was restored");
    assert_eq!(phase.rng.state(), rng_before);
    assert_eq!(phase.save2.options_text_speed, 5, "no text opened");

    phase.step(ButtonState::new());
    phase.battle_text = BattleText::Skipped;
    phase.step(pressed(Buttons::A));
    let mut clean = facing_the_rival(missing_pack(), overwhelming_treecko_lead());
    clean.battle_text = BattleText::Skipped;
    clean.step(pressed(Buttons::A));
    assert_eq!(started(&phase), started(&clean));
}

/// A sight handoff whose battle text cannot load is abandoned with nothing
/// drawn, taken or flagged.
#[test]
fn a_sight_handoff_whose_text_cannot_load_is_abandoned() {
    let (x, y) = BELOW_RHETT;
    let mut phase = route_103(
        PlayerState::new((x, y), 3, Direction::North),
        missing_pack(),
        overwhelming_treecko_lead(),
    );
    let rhett = assets::MapEventsTable::new()
        .resolve(ROUTE_103)
        .expect("MAP_ROUTE103 is bundled map data")
        .object_events
        .iter()
        .find(|event| event.script == Some(assets::ScriptRef::new("Route103_EventScript_Rhett")))
        .expect("Route 103 declares Rhett");
    let mut approach = SightApproach::new(
        rhett.local_id,
        None,
        0,
        "",
        assets::trainers::TrainerId(RHETT),
        TrainerDefeatSpeechContext::Route103Rhett,
    );
    approach.skip_to_open_intro_message();
    phase.sight_approach = Some(approach);
    phase.dialog = Some(
        crate::overworld::dialog::synthetic_dialog(vec![
            engine::text::Token::Char('W'),
            engine::text::Token::End,
        ])
        .with_waitbuttonpress(),
    );
    for _ in 0..30 {
        phase.step(ButtonState::new());
    }
    let rng_before = phase.rng.state();

    phase.step(pressed(Buttons::A));
    phase.step(ButtonState::new());

    assert!(!phase.in_battle(), "setup failed, so no battle");
    assert!(phase.sight_approach.is_none(), "the approach is dropped");
    assert!(phase.dialog.is_none(), "its box closes with it");
    assert!(phase.lead_for_test().is_some(), "the lead was never lent");
    assert_eq!(phase.rng.state(), rng_before);
    assert!(!defeated_flag(&phase, TRAINER_FLAGS_START + RHETT));
}
