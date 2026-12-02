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

/// A Pidgey-led party on Mirage Tower 1F whose one reserve is a grounded Zigzagoon knowing
/// only Bide, which the engine cannot execute.
fn party_with_a_bide_reserve() -> OverworldPhase {
    let lead = player_mon(PIDGEY, 50, vec![MoveId::POUND]);
    let reserve = player_mon(ZIGZAGOON, 50, vec![MoveId::BIDE]);
    let mut phase = OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene_with_special_tiles(10, 10, &[]),
        assets::MapId("MAP_MIRAGE_TOWER_1F"),
        PlayerState::new((2, 5), 3, Direction::East),
        None,
    )
    .with_private_object_event_rng();
    let dex = Dex::new();
    phase.save1.player_party[0] = crate::party::to_save_pokemon(&dex, &lead);
    phase.save1.player_party[1] = crate::party::to_save_pokemon(&dex, &reserve);
    phase.save1.player_party_count = 2;
    phase.set_backed_lead_for_test(0, phase.save1.player_party[0], lead);
    phase.rng = Rng::new(17);
    phase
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
