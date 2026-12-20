//! An active saved Repel through the production roll (`IsWildLevelAllowedByRepel`,
//! `pokeemerald/src/wild_encounter.c:874-895`): the seeded Route 101 landing selects a
//! level-2 Wurmple after four draws, and a party member above level 2 rejects it
//! before any construction draw.

use super::test_support::{
    held, player_mon, quiet_field_frames, route_101_phase, seed_before_frames,
    seed_reaching_the_encounter_seed_after, state_after_frames, walk_east_and_land,
    walk_east_and_land_calls, FrameDraws, ENCOUNTER_SEED, FRAMES_PER_STEP, FRAME_DRAWS, WURMPLE,
};
use crate::flow::overworld_phase::{ActiveBattle, OverworldPhase, WildBattle};
use assets::MoveId;
use battle::Dex;
use engine::event_data::VAR_REPEL_STEP_COUNT;
use engine::overworld::{Direction, PlayerState};
use engine::rng::Rng;
use platform::{ButtonState, Buttons};

const TREECKO: u16 = 277;
/// Permission, rate, slot and level: the draws the seeded landing spends selecting.
const SELECTION_DRAWS: usize = 4;

fn lead_at(phase: &mut OverworldPhase, slot: usize, level: u8) {
    let battler = player_mon(TREECKO, level, vec![MoveId::POUND]);
    phase.set_backed_lead_for_test(
        slot,
        crate::party::to_save_pokemon(&Dex::new(), &battler),
        battler,
    );
}

fn phase_with(repel_steps: u16, slot: usize, level: u8) -> OverworldPhase {
    let mut phase = route_101_phase(PlayerState::new((2, 5), 3, Direction::East), (7, 5));
    phase
        .save1
        .event_data
        .var_set(VAR_REPEL_STEP_COUNT, repel_steps)
        .unwrap();
    phase.save1.player_party_count = 1;
    lead_at(&mut phase, slot, level);
    phase
}

fn roll_on_seeded_grass(mut phase: OverworldPhase) -> OverworldPhase {
    // The stream stands at `ENCOUNTER_SEED` when the fifth landing call begins: the four tiles
    // held without a break, their one landing call, and the fifth crossing are 81 field frames
    // that draw only `FRAME_DRAWS`.
    phase.rng = Rng::new(seed_reaching_the_encounter_seed_after(
        walk_east_and_land_calls(4) + FRAMES_PER_STEP,
    ));
    walk_east_and_land(&mut phase, 4);
    for _ in 0..FRAMES_PER_STEP {
        phase.step(held(Buttons::RIGHT));
    }
    phase.step(ButtonState::new());
    phase
}

/// The stream after the landing call that rolls, a field frame whose callbacks drew `draws`: they
/// come first, then the frame's own `FRAME_DRAWS`.
fn rng_state_after(draws: usize) -> u32 {
    rng_state_after_trailing(draws, 0)
}

/// [`rng_state_after`] with `trailing` further quiet field frames presented after the landing
/// call, each drawing only `FRAME_DRAWS`.
fn rng_state_after_trailing(draws: usize, trailing: usize) -> u32 {
    let mut frames = vec![FrameDraws::field(draws)];
    frames.extend(quiet_field_frames(trailing));
    state_after_frames(ENCOUNTER_SEED, FRAME_DRAWS, &frames)
}

fn wild_level(phase: &OverworldPhase) -> Option<u8> {
    match phase.active_battle.as_ref() {
        Some(ActiveBattle::Wild(WildBattle { battle, .. })) => {
            assert_eq!(battle.enemy().species(), WURMPLE);
            Some(battle.enemy().level())
        }
        _ => None,
    }
}

/// Asserts the landing was rejected after exactly the selection draws.
fn assert_rejected(phase: &OverworldPhase) {
    assert_rejected_with_trailing(phase, 0);
}

/// [`assert_rejected`] for a walk that presented `trailing` more field frames after the landing.
fn assert_rejected_with_trailing(phase: &OverworldPhase, trailing: usize) {
    assert_eq!(
        wild_level(phase),
        None,
        "a rejected encounter starts no battle"
    );
    assert_eq!(
        phase.rng.state(),
        rng_state_after_trailing(SELECTION_DRAWS, trailing),
        "rate, slot and level are spent; nature, personality and IV draws are not"
    );
}

#[test]
fn a_higher_level_party_rejects_the_seeded_encounter_after_the_selection_draws() {
    assert_rejected(&roll_on_seeded_grass(phase_with(37, 0, 10)));
}

#[test]
fn a_zero_counter_accepts_the_same_landing() {
    let phase = roll_on_seeded_grass(phase_with(0, 0, 10));
    assert_eq!(wild_level(&phase), Some(2));
    assert_ne!(phase.rng.state(), rng_state_after(SELECTION_DRAWS));
}

#[test]
fn an_equal_level_party_accepts() {
    let phase = roll_on_seeded_grass(phase_with(37, 0, 2));
    assert_eq!(wild_level(&phase), Some(2));
}

#[test]
fn the_live_lead_level_decides_not_its_stale_saved_record() {
    let mut phase = phase_with(37, 0, 2);
    let stale_record =
        crate::party::to_save_pokemon(&Dex::new(), &player_mon(TREECKO, 10, vec![MoveId::POUND]));
    phase.set_backed_lead_for_test(0, stale_record, player_mon(TREECKO, 2, vec![MoveId::POUND]));
    assert_eq!(wild_level(&roll_on_seeded_grass(phase)), Some(2));

    let mut phase = phase_with(37, 0, 10);
    let stale_record =
        crate::party::to_save_pokemon(&Dex::new(), &player_mon(TREECKO, 2, vec![MoveId::POUND]));
    phase.set_backed_lead_for_test(
        0,
        stale_record,
        player_mon(TREECKO, 10, vec![MoveId::POUND]),
    );
    assert_rejected(&roll_on_seeded_grass(phase));
}

#[test]
fn the_scan_reaches_slot_five_whatever_the_stored_party_count() {
    for stored_count in [0, 1, 5, 6, 7] {
        let mut rejecting = phase_with(37, 5, 10);
        rejecting.save1.player_party_count = stored_count;
        assert_rejected(&roll_on_seeded_grass(rejecting));

        let mut accepting = phase_with(37, 5, 2);
        accepting.save1.player_party_count = stored_count;
        assert_eq!(
            wild_level(&roll_on_seeded_grass(accepting)),
            Some(2),
            "stored count {stored_count}"
        );
    }
}

#[test]
fn a_member_ahead_of_the_lead_sets_the_comparison_level() {
    // Slot 0 is a saved level-10 member that the fainted-lead screen does not touch; the
    // lead behind it is level 2, yet the first usable member is the one compared.
    let mut phase = phase_with(37, 1, 2);
    phase.save1.player_party[0] =
        crate::party::to_save_pokemon(&Dex::new(), &player_mon(TREECKO, 10, vec![MoveId::POUND]));
    phase.save1.player_party_count = 2;
    assert_rejected(&roll_on_seeded_grass(phase));
}

/// The tile the countdown tests walk onto, six steps from the lane's start: the first four
/// rolls spend the encounter immunity (`sWildEncounterImmunitySteps`), the one that ends the
/// Repel rolls nothing, and so the grass is the sixth step.
const COUNTDOWN_GRASS: (u16, u16) = (8, 5);
const COUNTDOWN_STEPS: usize = 6;

/// The field frames a countdown walk presents around the landing call of its last step, which is
/// the call that rolls (or, on the expiry step, claims the frame instead).
struct CountdownFrames {
    /// Calls made before that landing call, the crossings, earlier landings and message
    /// dismissals included.
    before_landing: usize,
    /// Calls made after it: the dismissal presses of a message that landing opened.
    after_landing: usize,
}

/// A level-10 lead on the walking lane's start with `repel_steps` left, the countdown tile ahead.
/// The expiry message is a synthetic box, dismissed with A as a player does.
fn countdown_phase(repel_steps: u16) -> OverworldPhase {
    let mut phase = route_101_phase(
        PlayerState::new((2, 5), 3, Direction::East),
        COUNTDOWN_GRASS,
    );
    phase
        .save1
        .event_data
        .var_set(VAR_REPEL_STEP_COUNT, repel_steps)
        .unwrap();
    phase.save1.player_party_count = 1;
    lead_at(&mut phase, 0, 10);
    phase.synthetic_start_menu = crate::flow::overworld_phase::SyntheticStartMenu::Builds;
    phase.rng = Rng::new(ENCOUNTER_SEED);
    phase
}

/// Walks `steps` tiles east, the Repel counting down on the way, and reports where the calls
/// fell around the last landing.
fn drive_countdown(phase: &mut OverworldPhase, steps: usize) -> CountdownFrames {
    let (mut calls, mut before_landing) = (0, 0);
    for _ in 0..steps {
        for _ in 0..FRAMES_PER_STEP {
            phase.step(held(Buttons::RIGHT));
            calls += 1;
        }
        before_landing = calls;
        phase.step(ButtonState::new());
        calls += 1;
        for _ in 0..600 {
            if !phase.field_message_open_for_test() {
                break;
            }
            let mut press = ButtonState::new();
            press.update(Buttons::A);
            phase.step(press);
            calls += 1;
        }
    }
    CountdownFrames {
        before_landing,
        after_landing: calls - before_landing - 1,
    }
}

/// Steps from the walking lane's start with a level-10 lead, the Repel counting down on the way,
/// the stream standing at `ENCOUNTER_SEED` when the last landing call begins. Returns the phase
/// and the quiet field frames presented after that landing.
///
/// Every call is a field frame drawing `FRAME_DRAWS`, so the seed is rewound over the calls
/// before the landing. Their count does not depend on the stream (nothing before the last
/// landing rolls), so a first walk on a scratch phase counts them.
fn walk_counting_down(repel_steps: u16, steps: usize) -> (OverworldPhase, usize) {
    let counted = drive_countdown(&mut countdown_phase(repel_steps), steps);
    let mut phase = countdown_phase(repel_steps);
    phase.rng = Rng::new(seed_before_frames(
        ENCOUNTER_SEED,
        FRAME_DRAWS,
        &quiet_field_frames(counted.before_landing),
    ));
    let walked = drive_countdown(&mut phase, steps);
    assert_eq!(
        walked.before_landing, counted.before_landing,
        "the walk's shape must not depend on the stream"
    );
    (phase, walked.after_landing)
}

fn repel_steps_left(phase: &OverworldPhase) -> u16 {
    phase
        .save1
        .event_data
        .var_get(VAR_REPEL_STEP_COUNT)
        .unwrap()
}

/// After the Repel ends on a plain tile, a later real step onto the grass accepts the encounter
/// a level-10 lead would have rejected; with Repel steps still left that same step is rejected
/// after the selection draws. Counting spends no draw either way.
#[test]
fn the_gate_accepts_lower_level_encounters_once_the_countdown_has_expired() {
    let (expired, trailing) = walk_counting_down(2, COUNTDOWN_STEPS);
    assert_eq!(repel_steps_left(&expired), 0);
    assert_eq!(wild_level(&expired), Some(2));
    assert_ne!(
        expired.rng.state(),
        rng_state_after_trailing(SELECTION_DRAWS, trailing)
    );

    let (still_active, trailing) = walk_counting_down(8, COUNTDOWN_STEPS);
    assert_eq!(repel_steps_left(&still_active), 2);
    assert_rejected_with_trailing(&still_active, trailing);
}

/// The step that ends the Repel is claimed ahead of the roll, so even a grass step draws nothing
/// and starts no battle (`TryStartStepBasedScript` before `CheckStandardWildEncounter`,
/// `field_control_avatar.c:155-162`).
#[test]
fn the_expiry_step_on_grass_rolls_no_encounter() {
    let (phase, trailing) = walk_counting_down(6, COUNTDOWN_STEPS);

    assert_eq!(repel_steps_left(&phase), 0);
    assert_eq!(wild_level(&phase), None);
    assert_eq!(
        phase.rng.state(),
        rng_state_after_trailing(0, trailing),
        "no callback drew: only the landing and message frames' own draws moved the stream"
    );
}

/// Save-and-continue: the saved counter, not a fresh one, decides the continued session's
/// first landing. The same seeded landing is rejected after a reload that preserved a
/// nonzero counter and accepted after one that saved zero.
mod save_continue {
    use super::*;
    use crate::flow::overworld_phase::saved_map_id;
    use crate::flow::save_continue_support::save_from_the_start_menu;
    use crate::flow::tests::TempSave;
    use engine::overworld::metatile_behavior::MB_TALL_GRASS;

    use super::super::test_support::ROUTE_101;

    fn route_101_scene() -> crate::overworld::OverworldScene {
        crate::overworld::test_support::synthetic_scene_with_special_tiles(
            10,
            10,
            &[((7, 5), MB_TALL_GRASS)],
        )
        .in_room_for_test(ROUTE_101)
    }

    /// Saves a level-`lead_level` lead standing at the walking lane's start with
    /// `repel_steps` left, reloads it from disk and continues from the loaded blocks.
    fn continued_phase(label: &str, repel_steps: u16, lead_level: u8) -> OverworldPhase {
        let temp = TempSave::new(label);
        let mut slot = temp.slot();
        let mut phase = OverworldPhase::for_test(
            route_101_scene(),
            ROUTE_101,
            PlayerState::new((2, 5), 3, Direction::East),
            None,
        );
        lead_at(&mut phase, 0, lead_level);
        phase.save1.player_party_count = 1;
        // `MAP_ROUTE101` is group 0, number 16 (`map_groups.h`); the assertion below checks it.
        phase.save1.pos = engine::save::Coords16 { x: 2, y: 5 };
        phase.save1.location = engine::save::WarpData {
            map_group: 0,
            map_num: 16,
            warp_id: -1,
            x: 2,
            y: 5,
        };
        phase
            .save1
            .event_data
            .var_set(VAR_REPEL_STEP_COUNT, repel_steps)
            .unwrap();
        save_from_the_start_menu(&mut phase, &mut slot);

        let saved = slot.load();
        assert_eq!(
            saved.block1.event_data.var_get(VAR_REPEL_STEP_COUNT),
            Ok(repel_steps),
            "the counter must reach the disk"
        );
        let map = saved_map_id(saved.block1.location).expect("the saved location resolves");
        assert_eq!(map, ROUTE_101);
        OverworldPhase::from_saved(route_101_scene(), map, saved.block1, saved.block2)
            .with_private_object_event_rng()
    }

    #[test]
    fn a_saved_nonzero_counter_rejects_the_continued_sessions_first_landing() {
        let resumed = continued_phase("repel-continue-active", 37, 10);
        assert_eq!(
            resumed.save1.event_data.var_get(VAR_REPEL_STEP_COUNT),
            Ok(37)
        );
        assert_rejected(&roll_on_seeded_grass(resumed));
    }

    #[test]
    fn a_saved_zero_counter_lets_the_same_landing_encounter() {
        let resumed = continued_phase("repel-continue-zero", 0, 10);
        assert_eq!(wild_level(&roll_on_seeded_grass(resumed)), Some(2));
    }
}
