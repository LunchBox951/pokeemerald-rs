//! Whether a wild encounter starts when a trap could hold a reserve with no move the engine
//! can execute: judged against the opponent the roll actually produced, not every opponent
//! the map's table can roll. A held reserve of that kind refuses the encounter, since the
//! party's HP total counts it and a roster without it could be lost while the party is not.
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

/// The player's roster size once `phase` has begun its battle, or `None` when the encounter
/// was refused and no battle started.
fn roster_after_begin(phase: &mut OverworldPhase, encounter: WildEncounter) -> Option<usize> {
    phase.begin_wild_battle(Some(encounter));
    let refused = !phase.is_wild_battle_active();
    assert_eq!(
        refused,
        phase.lead_for_test().is_some(),
        "a refused encounter hands the lead back, a started one lends it"
    );
    match phase.active_battle.as_ref() {
        Some(ActiveBattle::Wild(wild)) => Some(wild.battle.player_members().count()),
        _ => None,
    }
}

fn roster_after(species: SpeciesId) -> Option<usize> {
    roster_after_begin(
        &mut party_with_a_bide_reserve(),
        WildEncounter {
            species,
            level: 20,
            slot: 0,
        },
    )
}

/// The ability the wild `species` is built with from `seed`'s stream, which is the draw the
/// start itself makes first.
fn native_ability_rolled_from(seed: u32, species: SpeciesId, level: u8) -> assets::AbilityId {
    let mut rng = Rng::new(seed);
    battle::build_wild_pokemon(
        &Dex::new(),
        species,
        level,
        battle::initial_moveset(species, level),
        None,
        None,
        &mut crate::flow::wild_encounter::SharedRng::new(&mut rng),
    )
    .expect("the species builds")
    .native_ability()
}

/// A Sandshrew cannot trap, so the reserve's Run goes through and its Bide is never needed:
/// the battle starts with it. Against Trapinch's Arena Trap it has no lasting fallback, and
/// the encounter is refused.
#[test]
fn a_reserve_is_judged_against_the_opponent_that_rolled_not_the_maps_whole_table() {
    assert_eq!(roster_after(SANDSHREW), Some(2), "no trap holds it");
    assert_eq!(
        roster_after(TRAPINCH),
        None,
        "Arena Trap holds it, Bide is next"
    );
}

/// A Trapinch that rolled Hyper Cutter cannot trap, so the grounded Bide reserve fights; one
/// that rolled Arena Trap refuses the encounter. The outcome follows the ability the
/// opponent is built with, whichever the species could have.
#[test]
fn a_reserve_is_judged_against_the_rolled_ability_of_the_opponent() {
    let mut seen = (false, false);
    for seed in 0..64u32 {
        let mut phase = party_with_a_bide_reserve();
        phase.rng = Rng::new(seed);
        let roster = roster_after_begin(
            &mut phase,
            WildEncounter {
                species: TRAPINCH,
                level: 20,
                slot: 0,
            },
        );
        match native_ability_rolled_from(seed, TRAPINCH, 20) {
            assets::AbilityId::HYPER_CUTTER => {
                assert_eq!(roster, Some(2), "seed {seed}");
                seen.0 = true;
            }
            assets::AbilityId::ARENA_TRAP => {
                assert_eq!(roster, None, "seed {seed}");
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

/// Each trap holds the Bide-only Aron reserve: the encounter is refused against a Ralts
/// that rolled Trace and copied the lead's trap, and starts against one that rolled
/// Synchronize.
fn assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(lead: &dyn Fn() -> BattlePokemon) {
    let mut seen = (false, false);
    for seed in 0..64u32 {
        let mut phase = party_of(lead(), &bide_aron());
        phase.rng = Rng::new(seed);
        let roster = roster_after_begin(
            &mut phase,
            WildEncounter {
                species: RALTS,
                level: 5,
                slot: 0,
            },
        );
        match native_ability_rolled_from(seed, RALTS, 5) {
            assets::AbilityId::TRACE => {
                assert_eq!(roster, None, "seed {seed}: the copied trap holds it");
                seen.0 = true;
            }
            assets::AbilityId::SYNCHRONIZE => {
                assert_eq!(roster, Some(2), "seed {seed}");
                seen.1 = true;
            }
            other => panic!("seed {seed}: unexpected Ralts ability {other:?}"),
        }
    }
    assert_eq!(seen, (true, true), "both ability slots rolled");
}

/// A Route 102 Ralts that rolled Trace copies a Trapinch lead's Arena Trap, so the reserve
/// that the trap holds is judged against it: Bide, its only move with PP, cannot be the
/// fallback, so the encounter is refused.
#[test]
fn a_reserve_is_judged_against_an_arena_trap_the_opponent_traces() {
    assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(&|| {
        trapping_lead(TRAPINCH.0, assets::AbilityId::ARENA_TRAP)
    });
}

/// The same for the other two traps a lead can hand a Trace holder.
#[test]
fn a_reserve_is_judged_against_every_trap_the_opponent_traces() {
    assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(&|| {
        trapping_lead(WOBBUFFET, assets::AbilityId::SHADOW_TAG)
    });
    assert_a_tracing_ralts_judges_the_reserve_by_the_copied_trap(&|| {
        trapping_lead(MAGNEMITE, assets::AbilityId::MAGNET_PULL)
    });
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
