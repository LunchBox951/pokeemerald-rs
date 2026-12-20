//! Two single trainers whose cones cover the player on the same frame. With two usable party
//! members upstream's slot scan keeps going past the first trainer and configures a
//! two-trainer battle (`CheckForTrainersWantingBattle`, `pokeemerald/src/trainer_see.c:
//! 191-245`, loop at `:197-217`); this port has no doubles, so that encounter is refused. With
//! one usable member the scan stops at the first trainer, who fights alone.
//!
//! Route 103's Rhett `(67, 5)` facing south and Marcos `(67, 9)` facing north, both sight range
//! 2, cover `(67, 7)`.

use engine::overworld::{Direction, PlayerState};
use platform::{ButtonState, Buttons};

use super::super::test_support::pressed;
use super::super::trainer_party_tests::{
    file_party, healthy_reserve, into_egg, saved, RIVAL_SEED,
};
use super::super::OverworldPhase;
use super::support::*;

const OVERLAP_TILE: (i32, i32) = (67, 7);
const FRAMES_STOOD_IN_THE_CONES: usize = 240;
const FRAMES_TO_REACH_THE_BATTLE: usize = 4000;

#[derive(Clone, Copy, Debug)]
enum FirstInScan {
    Rhett,
    Marcos,
}

fn local_id_of(script: &'static str) -> u8 {
    assets::MapEventsTable::new()
        .resolve(ROUTE_103)
        .expect("MAP_ROUTE103 is bundled map data")
        .object_events
        .iter()
        .find(|event| event.script == Some(assets::ScriptRef::new(script)))
        .expect("Route 103 declares the trainer's own object event")
        .local_id
}

fn slot_of(phase: &OverworldPhase, script: &'static str) -> usize {
    phase
        .object_events
        .get(local_id_of(script))
        .and_then(engine::overworld::object_event::LiveObjectEvent::object_slot)
        .expect("the trainer is admitted")
}

/// A phase one step short of the overlap tile with the trainers admitted so `first` holds the
/// lower object slot: Marcos is admitted before Rhett when the player approaches from the
/// south, Rhett before Marcos (declaration order) from the north.
fn phase_beside_the_overlap(
    first: FirstInScan,
    records: &[engine::save::Pokemon],
) -> OverworldPhase {
    let start = match first {
        FirstInScan::Marcos => (67, 15),
        FirstInScan::Rhett => (67, 3),
    };
    let mut phase = route_103_phase(PlayerState::new(start, 3, Direction::North));
    file_party(&mut phase, records, 0, overwhelming_lead());
    phase.step(ButtonState::new());
    if matches!(first, FirstInScan::Marcos) {
        phase.player = PlayerState::new((67, 12), 3, Direction::North);
        phase.step(ButtonState::new());
    }
    assert!(
        phase.sight_approach.is_none(),
        "setup: no cone at the start"
    );
    let rhett = slot_of(&phase, "Route103_EventScript_Rhett");
    let marcos = slot_of(&phase, "Route103_EventScript_Marcos");
    match first {
        FirstInScan::Rhett => assert!(rhett < marcos, "setup: Rhett holds the lower slot"),
        FirstInScan::Marcos => assert!(marcos < rhett, "setup: Marcos holds the lower slot"),
    }
    phase
}

fn two_usable() -> Vec<engine::save::Pokemon> {
    vec![saved(&overwhelming_lead()), saved(&healthy_reserve())]
}

fn fainted_reserve() -> engine::save::Pokemon {
    let mut member = healthy_reserve();
    member.apply_damage(u32::MAX);
    assert!(member.is_fainted(), "setup: the reserve is fainted");
    saved(&member)
}

/// The refusal for either scan order: nothing starts, nothing draws, and the player keeps the
/// frame, however long they stand in both cones.
#[test]
fn two_usable_members_refuse_two_overlapping_single_trainers_in_either_scan_order() {
    for first in [FirstInScan::Rhett, FirstInScan::Marcos] {
        let mut phase = phase_beside_the_overlap(first, &two_usable());
        phase.player = PlayerState::new(OVERLAP_TILE, 3, Direction::North);
        // The setup presented one field frame (Rhett first) or two (Marcos first) from the
        // filed party's seed.
        let setup_frames = match first {
            FirstInScan::Rhett => 1,
            FirstInScan::Marcos => 2,
        };
        let before = phase.rng.state();
        assert_eq!(
            before,
            state_after_quiet_frames(RIVAL_SEED, setup_frames),
            "{first:?} first: setup: the beside-the-overlap frames drew only their frame draw"
        );
        for frame in 0..FRAMES_STOOD_IN_THE_CONES {
            phase.step(ButtonState::new());
            assert!(
                phase.sight_approach.is_none() && !phase.is_sight_trainer_battle_active(),
                "{first:?} first: frame {frame} must start no approach and no battle"
            );
            assert_eq!(
                phase.rng.state(),
                state_after_quiet_frames(before, frame + 1),
                "{first:?} first: frame {frame} drew beyond its frame draw"
            );
        }
        assert_eq!(
            phase.rng.state(),
            state_after_quiet_frames(before, FRAMES_STOOD_IN_THE_CONES),
            "{first:?} first: no RNG draw but the per-frame cadence"
        );
        assert!(
            phase.lead_for_test().is_some(),
            "{first:?} first: lead stays"
        );
    }
}

#[test]
fn a_refused_two_trainer_encounter_leaves_the_player_free_to_walk_away() {
    let mut phase = phase_beside_the_overlap(FirstInScan::Rhett, &two_usable());
    phase.player = PlayerState::new(OVERLAP_TILE, 3, Direction::South);
    phase.step(ButtonState::new());
    assert!(phase.sight_approach.is_none());
    let mut held = ButtonState::new();
    for _ in 0..FRAMES_STOOD_IN_THE_CONES {
        held.update(Buttons::DOWN);
        phase.step(held);
        if phase.player.position() != OVERLAP_TILE {
            return;
        }
    }
    panic!("the player never left the overlap tile: the refusal froze the frame");
}

/// One usable member leaves the first trainer in the scan to fight alone, as upstream's loop
/// breaks after the first trainer when `GetMonsStateToDoubles_2` is not two usable
/// (`trainer_see.c:216`): a lone lead, a lead beside an egg, and a lead beside a fainted member.
#[test]
fn one_usable_member_fights_the_first_trainer_in_the_scan_alone() {
    let lone = vec![saved(&overwhelming_lead())];
    let beside_egg = vec![
        saved(&overwhelming_lead()),
        into_egg(saved(&healthy_reserve())),
    ];
    let beside_fainted = vec![saved(&overwhelming_lead()), fainted_reserve()];
    for (name, records) in [
        ("a lone lead", lone),
        ("a lead beside an egg", beside_egg),
        ("a lead beside a fainted member", beside_fainted),
    ] {
        for first in [FirstInScan::Rhett, FirstInScan::Marcos] {
            let mut phase = phase_beside_the_overlap(first, &records);
            phase.player = PlayerState::new(OVERLAP_TILE, 3, Direction::North);
            phase.step(ButtonState::new());
            let approach = phase
                .sight_approach
                .as_ref()
                .unwrap_or_else(|| panic!("{name}, {first:?} first: the first trainer approaches"));
            let (expected, stopped_at) = match first {
                FirstInScan::Rhett => (local_id_of("Route103_EventScript_Rhett"), (67, 6)),
                FirstInScan::Marcos => (local_id_of("Route103_EventScript_Marcos"), (67, 8)),
            };
            assert_eq!(approach.local_id(), expected, "{name}, {first:?} first");
            for _ in 0..FRAMES_TO_REACH_THE_BATTLE {
                if phase.is_sight_trainer_battle_active() {
                    break;
                }
                let buttons = if phase.dialog.is_some() {
                    pressed(Buttons::A)
                } else {
                    ButtonState::new()
                };
                phase.step(buttons);
                if phase.dialog.is_some() {
                    phase.step(ButtonState::new());
                }
            }
            assert!(
                phase.is_sight_trainer_battle_active(),
                "{name}, {first:?} first: the battle starts"
            );
            assert_eq!(
                live_trainer(&phase, expected).position(),
                stopped_at,
                "{name}, {first:?} first: the first trainer walked up beside the player"
            );
            let other = if expected == local_id_of("Route103_EventScript_Rhett") {
                (67, 9)
            } else {
                (67, 5)
            };
            let other_id = if expected == local_id_of("Route103_EventScript_Rhett") {
                local_id_of("Route103_EventScript_Marcos")
            } else {
                local_id_of("Route103_EventScript_Rhett")
            };
            assert_eq!(
                live_trainer(&phase, other_id).position(),
                other,
                "{name}, {first:?} first: the other trainer never moved"
            );
        }
    }
}

#[test]
fn two_usable_members_with_one_cone_on_the_player_still_start_the_single_approach() {
    let mut phase = phase_beside_the_overlap(FirstInScan::Rhett, &two_usable());
    phase.player = PlayerState::new((67, 6), 3, Direction::North);
    phase.step(ButtonState::new());
    let approach = phase
        .sight_approach
        .as_ref()
        .expect("Rhett alone sees (67, 6)");
    assert_eq!(
        approach.local_id(),
        local_id_of("Route103_EventScript_Rhett")
    );
}

#[test]
fn a_defeated_second_trainer_does_not_make_the_encounter_a_pair() {
    for (first, defeated) in [(FirstInScan::Rhett, 702), (FirstInScan::Marcos, 703)] {
        let mut phase = phase_beside_the_overlap(first, &two_usable());
        phase
            .save1
            .event_data
            .flag_set(TRAINER_FLAGS_START + defeated)
            .unwrap();
        phase.player = PlayerState::new(OVERLAP_TILE, 3, Direction::North);
        phase.step(ButtonState::new());
        assert!(
            phase.sight_approach.is_some(),
            "{first:?} first: the undefeated trainer approaches alone"
        );
    }
}
