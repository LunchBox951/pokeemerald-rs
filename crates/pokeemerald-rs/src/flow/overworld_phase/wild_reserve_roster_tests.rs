//! Which reserves a wild battle's roster keeps when a trap could hold them: judged against
//! the opponent the roll actually produced, not every opponent the map's table can roll.
//! Mirage Tower 1F rolls Arena Trap Trapinch and trapless Sandshrew.

use super::ActiveBattle;
use super::OverworldPhase;
use assets::{MoveId, SpeciesId};
use battle::{BattlePokemon, Dex, Ivs, MAX_IV};
use engine::overworld::wild_encounter::WildEncounter;
use engine::overworld::{Direction, PlayerState};
use engine::rng::Rng;

fn player_mon(species: u16, level: u8, moves: Vec<MoveId>) -> BattlePokemon {
    let ivs = Ivs {
        hp: MAX_IV,
        attack: MAX_IV,
        defense: MAX_IV,
        speed: MAX_IV,
        sp_attack: MAX_IV,
        sp_defense: MAX_IV,
    };
    BattlePokemon::new(&Dex::new(), SpeciesId(species), level, ivs, 0, moves)
        .expect("the species and moves are in the dex")
}

const SANDSHREW: SpeciesId = SpeciesId(27);
const TRAPINCH: SpeciesId = SpeciesId(332);
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const PIDGEY: u16 = 16;

/// A party on Mirage Tower 1F led by `lead`, whose one reserve is `reserve`.
fn party_of(lead: BattlePokemon, reserve: &BattlePokemon) -> OverworldPhase {
    let mut phase = OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene_with_special_tiles(10, 10, &[]),
        assets::MapId("MAP_MIRAGE_TOWER_1F"),
        PlayerState::new((2, 5), 3, Direction::East),
        None,
    )
    .with_private_object_event_rng();
    let dex = Dex::new();
    phase.save1.player_party[0] = crate::party::to_save_pokemon(&dex, &lead);
    phase.save1.player_party[1] = crate::party::to_save_pokemon(&dex, reserve);
    phase.save1.player_party_count = 2;
    phase.set_backed_lead_for_test(0, phase.save1.player_party[0], lead);
    phase.rng = Rng::new(17);
    phase
}

/// A Pidgey-led party on Mirage Tower 1F whose one reserve is a grounded Zigzagoon knowing
/// only Bide, which the engine cannot execute.
fn party_with_a_bide_reserve() -> OverworldPhase {
    party_of(
        player_mon(PIDGEY, 50, vec![MoveId::POUND]),
        &player_mon(ZIGZAGOON, 50, vec![MoveId::BIDE]),
    )
}

fn roster_after(species: SpeciesId) -> usize {
    let mut phase = party_with_a_bide_reserve();
    phase.begin_wild_battle(Some(WildEncounter {
        species,
        level: 20,
        slot: 0,
    }));
    let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_ref() else {
        panic!("the encounter starts");
    };
    wild.battle.player_members().count()
}

/// A Sandshrew cannot trap, so the reserve's Run goes through and its Bide is never needed:
/// it stays in the roster. Against Trapinch's Arena Trap it has no lasting fallback and is
/// left out.
#[test]
fn a_reserve_is_judged_against_the_opponent_that_rolled_not_the_maps_whole_table() {
    assert_eq!(roster_after(SANDSHREW), 2, "no trap holds it");
    assert_eq!(
        roster_after(TRAPINCH),
        1,
        "Arena Trap holds it, Bide is next"
    );
}

/// A Trapinch that rolled Hyper Cutter cannot trap, so the grounded Bide reserve is kept;
/// one that rolled Arena Trap drops it. The roster follows the ability the battle's own
/// opponent ends up with, whichever the species could have.
#[test]
fn a_reserve_is_judged_against_the_rolled_ability_of_the_opponent() {
    let mut seen = (false, false);
    for seed in 0..64u32 {
        let mut phase = party_with_a_bide_reserve();
        phase.rng = Rng::new(seed);
        phase.begin_wild_battle(Some(WildEncounter {
            species: TRAPINCH,
            level: 20,
            slot: 0,
        }));
        let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_ref() else {
            panic!("the encounter starts");
        };
        match wild.battle.enemy().ability() {
            assets::AbilityId::HYPER_CUTTER => {
                assert_eq!(wild.battle.player_members().count(), 2, "seed {seed}");
                seen.0 = true;
            }
            assets::AbilityId::ARENA_TRAP => {
                assert_eq!(wild.battle.player_members().count(), 1, "seed {seed}");
                seen.1 = true;
            }
            other => panic!("seed {seed}: unexpected Trapinch ability {other:?}"),
        }
    }
    assert_eq!(seen, (true, true), "both ability slots rolled");
}

const RALTS: SpeciesId = SpeciesId::RALTS;
const ARON: u16 = 382;
const WOBBUFFET: u16 = 202;
const MAGNEMITE: u16 = 81;

/// A Steel-and-Rock Aron that knows only Bide: grounded and Steel, so each of the three traps
/// holds it, with no move the engine can execute.
fn bide_aron() -> BattlePokemon {
    player_mon(ARON, 50, vec![MoveId::BIDE])
}

/// A `species` lead on the ability slot that carries a trap, knowing one move that runs.
fn trapping_lead(species: u16, trap: assets::AbilityId) -> BattlePokemon {
    [0, 1]
        .into_iter()
        .map(|slot| player_mon(species, 50, vec![MoveId::POUND]).with_ability_slot(slot))
        .find(|lead| lead.ability() == trap)
        .expect("one ability slot carries the trap")
}

/// Each trap holds the Bide-only Aron reserve: it is left out against a Ralts that rolled
/// Trace and copied the lead's trap, and kept against one that rolled Synchronize.
fn assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(
    lead: &dyn Fn() -> BattlePokemon,
    trap: assets::AbilityId,
) {
    let mut seen = (false, false);
    for seed in 0..64u32 {
        let mut phase = party_of(lead(), &bide_aron());
        phase.rng = Rng::new(seed);
        phase.begin_wild_battle(Some(WildEncounter {
            species: RALTS,
            level: 5,
            slot: 0,
        }));
        let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_ref() else {
            panic!("seed {seed}: the encounter starts");
        };
        let enemy = wild.battle.enemy();
        match enemy.native_ability() {
            assets::AbilityId::TRACE => {
                assert_eq!(enemy.ability(), trap, "seed {seed}: it copied the lead's");
                assert_eq!(wild.battle.player_members().count(), 1, "seed {seed}");
                seen.0 = true;
            }
            assets::AbilityId::SYNCHRONIZE => {
                assert_eq!(wild.battle.player_members().count(), 2, "seed {seed}");
                seen.1 = true;
            }
            other => panic!("seed {seed}: unexpected Ralts ability {other:?}"),
        }
    }
    assert_eq!(seen, (true, true), "both ability slots rolled");
}

/// A Route 102 Ralts that rolled Trace copies a Trapinch lead's Arena Trap, so the reserve
/// that the trap holds is judged against it: Bide, its only move with PP, cannot be the
/// fallback.
#[test]
fn a_reserve_is_judged_against_an_arena_trap_the_opponent_traces() {
    assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(
        &|| trapping_lead(TRAPINCH.0, assets::AbilityId::ARENA_TRAP),
        assets::AbilityId::ARENA_TRAP,
    );
}

/// The same for the other two traps a lead can hand a Trace holder.
#[test]
fn a_reserve_is_judged_against_every_trap_the_opponent_traces() {
    assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(
        &|| trapping_lead(WOBBUFFET, assets::AbilityId::SHADOW_TAG),
        assets::AbilityId::SHADOW_TAG,
    );
    assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(
        &|| trapping_lead(MAGNEMITE, assets::AbilityId::MAGNET_PULL),
        assets::AbilityId::MAGNET_PULL,
    );
}

/// A lead whose ability is no trap hands a Trace holder nothing to hold with: the reserve
/// stays whichever Ralts rolled.
#[test]
fn a_reserve_is_kept_against_a_trace_that_copies_no_trap() {
    for seed in 0..64u32 {
        let mut phase = party_of(player_mon(PIDGEY, 50, vec![MoveId::POUND]), &bide_aron());
        phase.rng = Rng::new(seed);
        phase.begin_wild_battle(Some(WildEncounter {
            species: RALTS,
            level: 5,
            slot: 0,
        }));
        let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_ref() else {
            panic!("seed {seed}: the encounter starts");
        };
        assert_eq!(wild.battle.player_members().count(), 2, "seed {seed}");
    }
}
