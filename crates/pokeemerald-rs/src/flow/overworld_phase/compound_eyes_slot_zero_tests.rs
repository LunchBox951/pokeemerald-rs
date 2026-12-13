//! Party slot 0's Compound Eyes through the production wild-battle entry, where slot 0
//! need not be the battle lead (`SetWildMonHeldItem` reads `gPlayerParty[0]`,
//! `pokeemerald/src/pokemon.c:6686-6691`).

use assets::items::ItemId;
use assets::{MoveId, SpeciesId};
use battle::{BattlePokemon, Dex, Ivs};
use engine::overworld::wild_encounter::WildEncounter;
use engine::rng::Rng;

use crate::flow::save_continue_support::new_game_phase;
use crate::new_game;

use super::{ActiveBattle, OverworldPhase, WildBattle};

const BUTTERFREE: SpeciesId = SpeciesId(12);
const HEADER_FLAGS_BYTE: usize = 19;
const HEADER_EGG_BIT: u8 = 1 << 2;

/// A seed whose held-item draw `% 100` is 80: the rare item for a Compound Eyes slot 0 only.
const RARE_ONLY_WITH_COMPOUND_EYES: u32 = 9;

fn butterfree(is_fainted: bool) -> BattlePokemon {
    let mut butterfree = BattlePokemon::new(
        &Dex::new(),
        BUTTERFREE,
        50,
        Ivs::default(),
        0,
        vec![MoveId::POUND],
    )
    .expect("Butterfree is in the dex");
    assert_eq!(butterfree.ability(), assets::AbilityId::COMPOUND_EYES);
    if is_fainted {
        butterfree.apply_damage(u32::MAX);
    }
    butterfree
}

fn egg_record(battler: &BattlePokemon) -> engine::save::Pokemon {
    let mut bytes = crate::party::to_save_pokemon(&Dex::new(), battler).to_bytes();
    bytes[HEADER_FLAGS_BYTE] |= HEADER_EGG_BIT;
    engine::save::Pokemon::from_bytes(bytes)
}

fn wild_zigzagoon_item(phase: &mut OverworldPhase) -> ItemId {
    phase.rng = Rng::new(RARE_ONLY_WITH_COMPOUND_EYES);
    phase.begin_wild_battle(Some(WildEncounter {
        species: SpeciesId::ZIGZAGOON,
        level: 3,
        slot: 0,
    }));
    let Some(ActiveBattle::Wild(WildBattle { battle, .. })) = phase.active_battle.as_ref() else {
        panic!("a healthy lead must fight");
    };
    battle.enemy().held_item()
}

/// The held item of the wild Zigzagoon a saved two-member `party` meets.
fn wild_item_for_saved_party(party: [engine::save::Pokemon; 2]) -> ItemId {
    let mut seed = new_game_phase();
    seed.save1.player_party_count = 2;
    seed.save1.player_party[..2].copy_from_slice(&party);
    let mut phase = OverworldPhase::from_saved(
        crate::overworld::test_support::synthetic_scene(10, 10).in_room_for_test(seed.map_id),
        seed.map_id,
        seed.save1,
        seed.save2,
    );
    wild_zigzagoon_item(&mut phase)
}

fn saved(battler: &BattlePokemon) -> engine::save::Pokemon {
    crate::party::to_save_pokemon(&Dex::new(), battler)
}

#[test]
fn a_fainted_compound_eyes_slot_zero_behind_a_healthy_lead_widens_the_bands() {
    let starter = new_game::provisional_starter();

    let item = wild_item_for_saved_party([saved(&butterfree(true)), saved(&starter)]);

    assert_eq!(item, ItemId::ORAN_BERRY);
}

#[test]
fn a_compound_eyes_holder_behind_slot_zero_widens_nothing() {
    let starter = new_game::provisional_starter();

    let item = wild_item_for_saved_party([saved(&starter), saved(&butterfree(false))]);

    assert_eq!(item, ItemId::NONE);
}

#[test]
fn a_compound_eyes_egg_in_slot_zero_widens_nothing() {
    let starter = new_game::provisional_starter();

    let item = wild_item_for_saved_party([egg_record(&butterfree(false)), saved(&starter)]);

    assert_eq!(item, ItemId::NONE);
}

#[test]
fn an_unsaved_party_uses_its_live_lead_as_slot_zero() {
    let mut phase = new_game_phase();
    phase.save1.player_party_count = 0;
    phase.set_fresh_lead_for_test(butterfree(false));

    assert_eq!(wild_zigzagoon_item(&mut phase), ItemId::ORAN_BERRY);
}
