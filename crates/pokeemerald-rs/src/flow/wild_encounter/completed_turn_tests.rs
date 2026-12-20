//! A completed stationary turn is a tile-centre observation upstream's
//! `ProcessPlayerFieldInput` polls `checkStandardWildEncounter` on
//! (`field_control_avatar.c:116-122`, `:162-163`; turns are exempt from the
//! stationary-animation skip at `field_player_avatar.c:901-915`). These pin
//! the port: the observation lands when the turn's busy timer has drained,
//! once, on the encounter gate alone.

use super::test_support::{
    held, player_mon, quiet_field_frames, route_101_phase, seed_before_frames, state_after_frames,
    FrameDraws, ENCOUNTER_SEED, FRAME_DRAWS, ROUTE_101,
};
use crate::flow::overworld_phase::OverworldPhase;
use assets::MoveId;
use engine::overworld::metatile_behavior::{MB_CRACKED_FLOOR, MB_NORMAL, MB_TALL_GRASS};
use engine::overworld::{Direction, PlayerState, TURN_IN_PLACE_FRAMES};
use engine::rng::Rng;
use platform::{ButtonState, Buttons};

const TILE: (i32, i32) = (5, 5);
const TILE_CELL: (u16, u16) = (5, 5);

fn grass_phase() -> OverworldPhase {
    route_101_phase(PlayerState::new(TILE, 3, Direction::East), TILE_CELL)
}

/// The calls one [`start_and_drain_turn`] makes: the one that starts the turn and the neutral
/// ones that drain its timer.
const TURN_CALLS: usize = TURN_IN_PLACE_FRAMES as usize;

/// The calls before the observation that rolls in the five-turn scenarios: four turns, each
/// drained and then observed by a neutral call, and a fifth drained, leaving the call that
/// observes it.
const CALLS_BEFORE_THE_ROLLING_OBSERVATION: usize = 5 * TURN_CALLS + 4;

/// The stream after `calls` further field frames, none of whose callbacks drew, from `start`.
fn after_quiet_calls(start: u32, calls: usize) -> u32 {
    state_after_frames(start, FRAME_DRAWS, &quiet_field_frames(calls))
}

fn neutral(phase: &mut OverworldPhase) {
    phase.step(ButtonState::new());
}

/// Start a turn toward `button` and run the neutral calls that drain its
/// timer, leaving the phase one call short of the observation.
fn start_and_drain_turn(phase: &mut OverworldPhase, button: Buttons) {
    phase.step(held(button));
    for _ in 1..TURN_IN_PLACE_FRAMES {
        neutral(phase);
    }
    assert_eq!(phase.player.turn_frames_remaining(), 0);
}

#[test]
fn a_completed_turn_observes_the_tile_once_after_the_timer_drains() {
    let mut phase = grass_phase();
    phase.rng = Rng::new(ENCOUNTER_SEED);

    phase.step(held(Buttons::DOWN));
    for _ in 1..TURN_IN_PLACE_FRAMES {
        assert_eq!(phase.wild.immunity_steps(), 0);
        assert_eq!(phase.wild.prev_metatile_behavior(), MB_NORMAL);
        neutral(&mut phase);
    }
    assert_eq!(phase.player.turn_frames_remaining(), 0);
    assert_eq!(phase.wild.immunity_steps(), 0);
    assert_eq!(
        phase.rng.state(),
        after_quiet_calls(ENCOUNTER_SEED, TURN_CALLS),
        "only the frame draws moved the stream"
    );
    assert_eq!(phase.player.position(), TILE);
    assert!(!phase.player.in_transit());

    neutral(&mut phase);
    assert_eq!(phase.wild.immunity_steps(), 1);
    assert_eq!(phase.wild.prev_metatile_behavior(), MB_TALL_GRASS);

    for _ in 0..3 {
        neutral(&mut phase);
    }
    assert_eq!(phase.wild.immunity_steps(), 1, "one observation per turn");
    assert_eq!(
        phase.rng.state(),
        after_quiet_calls(ENCOUNTER_SEED, TURN_CALLS + 4),
        "the observations drew nothing beyond the frame draws"
    );
}

#[test]
fn a_completed_turn_on_ordinary_ground_remembers_its_behavior() {
    let mut phase = route_101_phase(PlayerState::new(TILE, 3, Direction::East), (1, 1));
    start_and_drain_turn(&mut phase, Buttons::DOWN);
    assert_eq!(phase.wild.immunity_steps(), 0);
    neutral(&mut phase);
    assert_eq!(phase.wild.immunity_steps(), 1);
    assert_eq!(phase.wild.prev_metatile_behavior(), MB_NORMAL);
}

/// The fifth observation is the first to roll, and a same-behavior grass
/// check draws no new-metatile permission first, so `Rng::new(0)` (first draw
/// 0) passes the rate check immediately.
#[test]
fn the_fifth_completed_turn_on_grass_rolls_after_immunity() {
    let mut phase = grass_phase();
    // The stream stands at state 0, whose first draw is 0, when the observation that rolls begins.
    let seed = seed_before_frames(
        0,
        FRAME_DRAWS,
        &quiet_field_frames(CALLS_BEFORE_THE_ROLLING_OBSERVATION),
    );
    phase.rng = Rng::new(seed);
    phase.set_fresh_lead_for_test(player_mon(277, 50, vec![MoveId::POUND]));
    let directions = [Buttons::DOWN, Buttons::UP, Buttons::DOWN, Buttons::UP];
    let mut calls = 0;

    for (turns, button) in directions.into_iter().enumerate() {
        start_and_drain_turn(&mut phase, button);
        neutral(&mut phase);
        calls += TURN_CALLS + 1;
        assert_eq!(usize::from(phase.wild.immunity_steps()), turns + 1);
        assert_eq!(
            phase.rng.state(),
            after_quiet_calls(seed, calls),
            "immunity turns draw nothing"
        );
        assert!(!phase.is_wild_battle_active());
    }

    start_and_drain_turn(&mut phase, Buttons::DOWN);
    calls += TURN_CALLS;
    assert_eq!(calls, CALLS_BEFORE_THE_ROLLING_OBSERVATION);
    assert!(!phase.is_wild_battle_active(), "not before completion");
    assert_eq!(phase.rng.state(), after_quiet_calls(seed, calls));
    neutral(&mut phase);
    assert!(phase.is_wild_battle_active());
    assert_eq!(phase.wild.immunity_steps(), 0, "a roll resets immunity");
    assert_ne!(
        phase.rng.state(),
        after_quiet_calls(seed, calls + 1),
        "the roll's own draws moved the stream beyond the frame draws"
    );
}

#[test]
fn a_failed_turn_roll_keeps_immunity_exhausted() {
    let mut phase = grass_phase();
    // The stream stands at `ENCOUNTER_SEED` when the observation that rolls begins.
    phase.rng = Rng::new(seed_before_frames(
        ENCOUNTER_SEED,
        FRAME_DRAWS,
        &quiet_field_frames(CALLS_BEFORE_THE_ROLLING_OBSERVATION),
    ));
    phase.set_fresh_lead_for_test(player_mon(277, 50, vec![MoveId::POUND]));
    // Seed 17's first draw (24107) fails the same-behavior rate check.
    let mut expected = Rng::new(ENCOUNTER_SEED);
    assert!(u32::from(expected.next_u16()) % 2880 >= 320);

    for button in [Buttons::DOWN, Buttons::UP, Buttons::DOWN, Buttons::UP] {
        start_and_drain_turn(&mut phase, button);
        neutral(&mut phase);
    }
    start_and_drain_turn(&mut phase, Buttons::DOWN);
    neutral(&mut phase);
    assert!(!phase.is_wild_battle_active());
    assert_eq!(
        phase.rng.state(),
        state_after_frames(ENCOUNTER_SEED, FRAME_DRAWS, &[FrameDraws::field(1)]),
        "exactly one draw, then the observing frame's own"
    );
    assert_eq!(phase.wild.immunity_steps(), 4);
}

#[test]
fn a_completed_turn_has_no_positional_side_effects() {
    let mut phase = grass_phase();
    start_and_drain_turn(&mut phase, Buttons::DOWN);
    neutral(&mut phase);
    assert!(!phase.mid_step());
    assert_eq!(phase.player.position(), TILE);
}

#[test]
fn a_completed_turn_on_a_forced_tile_never_observes() {
    let mut phase = OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene_with_special_tiles(
            10,
            10,
            &[(TILE_CELL, MB_CRACKED_FLOOR)],
        ),
        ROUTE_101,
        PlayerState::new(TILE, 3, Direction::East),
        None,
    )
    .with_private_object_event_rng();
    phase.rng = Rng::new(ENCOUNTER_SEED);
    start_and_drain_turn(&mut phase, Buttons::DOWN);
    for _ in 0..3 {
        neutral(&mut phase);
    }
    assert_eq!(phase.wild.immunity_steps(), 0);
    assert_eq!(phase.wild.prev_metatile_behavior(), MB_NORMAL);
    assert_eq!(
        phase.rng.state(),
        after_quiet_calls(ENCOUNTER_SEED, TURN_CALLS + 3)
    );
}
