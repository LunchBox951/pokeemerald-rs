//! `SetWildMonHeldItem` (`pokeemerald/src/pokemon.c:6678-6731`) through wild battle
//! construction.

use super::held_item::select_wild_held_item;
use super::test_support::{player_mon, TEST_PLAYER_TRAINER_ID, WURMPLE};
use super::{start_wild_battle, start_wild_battle_with_lead_effects, SharedRng, WildLeadEffects};
use assets::items::ItemId;
use assets::{MoveId, SpeciesId};
use battle::{Battle, BattleEvent, PlayerAction};
use engine::overworld::wild_encounter::WildEncounter;
use engine::rng::Rng;

const TREECKO: u16 = 277;
const WILD_LEVEL: u8 = 3;
const COMMON: ItemId = ItemId::ORAN_BERRY;
const RARE: ItemId = ItemId::CLEANSE_TAG;

/// Seeds whose held-item draw sits on either side of a Zigzagoon threshold, with the draw
/// `% 100`.
const NORMAL_JUST_BELOW: (u32, u16) = (193, 94);
const NORMAL_AT_RARE: (u32, u16) = (60, 95);
const EYES_JUST_BELOW: (u32, u16) = (64, 79);
const EYES_AT_RARE: (u32, u16) = (9, 80);

fn zigzagoon() -> WildEncounter {
    WildEncounter {
        species: SpeciesId::ZIGZAGOON,
        level: WILD_LEVEL,
        slot: 0,
    }
}

fn start(seed: u32, compound_eyes: bool) -> (Battle, Rng) {
    let mut rng = Rng::new(seed);
    let lead = player_mon(TREECKO, 50, vec![MoveId::POUND]);
    let battle = start_wild_battle_with_lead_effects(
        lead,
        Vec::new(),
        WildLeadEffects {
            compound_eyes,
            ..WildLeadEffects::default()
        },
        zigzagoon(),
        TEST_PLAYER_TRAINER_ID,
        &mut rng,
    )
    .expect("a Zigzagoon starts against an admissible lead");
    (battle, rng)
}

/// The generator after construction's draws, and the draw `SetWildMonHeldItem` takes next.
fn reference_before_item_draw(seed: u32) -> Rng {
    let mut reference = Rng::new(seed);
    let nature = battle::wild::roll_nature(&mut SharedRng::new(&mut reference));
    let _personality =
        battle::wild::roll_personality_for_nature(nature, &mut SharedRng::new(&mut reference));
    let _ivs = battle::wild::roll_ivs(&mut SharedRng::new(&mut reference));
    reference
}

#[test]
fn the_fixture_seeds_put_the_held_item_draw_on_each_side_of_the_thresholds() {
    for (seed, roll) in [
        NORMAL_JUST_BELOW,
        NORMAL_AT_RARE,
        EYES_JUST_BELOW,
        EYES_AT_RARE,
    ] {
        assert_eq!(
            reference_before_item_draw(seed).next_u16() % 100,
            roll,
            "seed {seed}"
        );
    }
}

#[test]
fn the_rare_item_is_held_from_a_roll_of_95() {
    let (below, _) = start(NORMAL_JUST_BELOW.0, false);
    let (at, _) = start(NORMAL_AT_RARE.0, false);

    assert_eq!(below.enemy().held_item(), ItemId::NONE);
    assert_eq!(at.enemy().held_item(), ItemId::ORAN_BERRY);
}

#[test]
fn a_compound_eyes_slot_zero_holds_the_rare_item_from_a_roll_of_80() {
    let (below, _) = start(EYES_JUST_BELOW.0, true);
    let (at, _) = start(EYES_AT_RARE.0, true);

    assert_eq!(below.enemy().held_item(), ItemId::NONE);
    assert_eq!(at.enemy().held_item(), ItemId::ORAN_BERRY);
    assert_eq!(
        start(EYES_AT_RARE.0, false).0.enemy().held_item(),
        ItemId::NONE,
        "the same draw is below the ordinary rare threshold"
    );
}

#[test]
fn selection_spends_exactly_the_one_draw_the_battle_start_already_took() {
    for (seed, _) in [NORMAL_JUST_BELOW, NORMAL_AT_RARE] {
        let (battle, rng) = start(seed, false);
        let mut reference = reference_before_item_draw(seed);
        let _held_item = reference.next_u16();
        let turn_number = reference.next_u16();

        assert_ne!(
            battle.player().effective_speed(),
            battle.enemy().effective_speed(),
            "speeds must differ so battle start draws only the turn number"
        );
        assert_eq!(battle.random_turn_number(), turn_number, "seed {seed}");
        assert_eq!(rng.state(), reference.state(), "seed {seed}");
    }
}

#[test]
fn the_selected_oran_berry_heals_its_holder_at_half_hp_and_is_consumed() {
    let mut rng = Rng::new(NORMAL_AT_RARE.0);
    let lead = player_mon(TREECKO, 8, vec![MoveId::SEISMIC_TOSS]);
    let mut battle = start_wild_battle(lead, zigzagoon(), TEST_PLAYER_TRAINER_ID, &mut rng)
        .expect("a level-8 Treecko is admitted");
    let max_hp = battle.enemy().stats().max_hp;
    assert_eq!(battle.enemy().held_item(), ItemId::ORAN_BERRY);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut SharedRng::new(&mut rng))
        .expect("the turn plays");

    let restores: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::ItemRestoredHealth {
                by_player: false,
                item,
                healed,
            } => Some((*item, *healed)),
            _ => None,
        })
        .collect();
    assert_eq!(restores, vec![(ItemId::ORAN_BERRY, 8)]);
    assert_eq!(battle.enemy().current_hp(), max_hp);
    assert_eq!(battle.enemy().held_item(), ItemId::NONE);
}

#[test]
fn the_bands_are_45_95_normally_and_20_80_with_compound_eyes() {
    for (compound_eyes, none_below, rare_from) in [(false, 45, 95), (true, 20, 80)] {
        for roll in 0..100 {
            let expected = if roll < none_below {
                ItemId::NONE
            } else if roll < rare_from {
                COMMON
            } else {
                RARE
            };
            assert_eq!(
                select_wild_held_item(roll, COMMON, RARE, compound_eyes),
                expected,
                "roll {roll}, compound eyes {compound_eyes}"
            );
        }
    }
}

#[test]
fn the_draw_is_taken_modulo_100() {
    assert_eq!(
        select_wild_held_item(144, COMMON, RARE, false),
        ItemId::NONE
    );
    assert_eq!(select_wild_held_item(145, COMMON, RARE, false), COMMON);
    assert_eq!(select_wild_held_item(60_095, COMMON, RARE, false), RARE);
}

#[test]
fn two_equal_items_are_always_held_but_two_empty_slots_never() {
    for roll in [0, 44, 45, 94, 95, 99] {
        assert_eq!(
            select_wild_held_item(roll, COMMON, COMMON, false),
            COMMON,
            "roll {roll}"
        );
        assert_eq!(
            select_wild_held_item(roll, ItemId::NONE, ItemId::NONE, false),
            ItemId::NONE,
            "roll {roll}"
        );
    }
}

#[test]
fn an_item_the_battle_cannot_play_is_left_off_without_changing_the_draw() {
    assert!(battle::ensure_held_item_playable(ItemId::LIGHT_BALL).is_err());

    assert_eq!(
        select_wild_held_item(99, ItemId::ORAN_BERRY, ItemId::LIGHT_BALL, false),
        ItemId::NONE
    );
    assert_eq!(
        select_wild_held_item(50, ItemId::ORAN_BERRY, ItemId::LIGHT_BALL, false),
        ItemId::ORAN_BERRY
    );
}

#[test]
fn a_species_without_items_never_holds_one() {
    for seed in 0..200 {
        let mut rng = Rng::new(seed);
        let encounter = WildEncounter {
            species: WURMPLE,
            level: 2,
            slot: 0,
        };
        let lead = player_mon(TREECKO, 50, vec![MoveId::POUND]);
        let battle = start_wild_battle(lead, encounter, TEST_PLAYER_TRAINER_ID, &mut rng)
            .expect("a Wurmple starts");
        assert_eq!(battle.enemy().held_item(), ItemId::NONE, "seed {seed}");
    }
}
