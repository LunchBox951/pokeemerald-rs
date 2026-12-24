//! The PP bytes of empty (`MOVE_NONE`) move slots: saved data an unchanged
//! round trip keeps, and a `HealPlayerParty` heal writes.

use super::super::{from_save_pokemon, merge_into_save_pokemon, to_save_pokemon, LoadedLead};
use super::common::*;
use battle::{BattlePokemon, Dex, Ivs};
use engine::save::Pokemon;

/// PP written into the three empty slots of [`one_move_record`].
const EMPTY_SLOT_PP: [u8; 3] = [7, 129, 255];
/// Three PP Ups on each empty slot, none on Pound.
const EMPTY_SLOT_PP_UPS: u8 = 0xFC;
/// `gBattleMoves[MOVE_POUND].pp` (`pokeemerald/src/data/battle_moves.h`).
const POUND_PP: u8 = 35;

fn attack_pp(record: &Pokemon) -> [u8; 4] {
    let attacks = record.box_data.substructures().unwrap().attacks;
    attacks[EXPECTED_ATTACK_PP_OFFSET..].try_into().unwrap()
}

fn set_attack_pp(record: &mut Pokemon, slot: usize, pp: u8) {
    let mut substructures = record.box_data.substructures().unwrap();
    substructures.attacks[EXPECTED_ATTACK_PP_OFFSET + slot] = pp;
    record.box_data.set_substructures(&substructures);
}

/// The retained-field record cut down to Pound alone, with [`EMPTY_SLOT_PP`]
/// in the three slots that leaves empty.
fn one_move_record(pound_pp: u8) -> Pokemon {
    let mut record = stored_record_with_retained_fields();
    let mut substructures = record.box_data.substructures().unwrap();
    assert_eq!(
        substructures.attacks[0..2],
        POUND.0.to_le_bytes(),
        "fixture sanity: the first move is Pound"
    );
    substructures.attacks[2..EXPECTED_ATTACK_PP_OFFSET].fill(0);
    substructures.attacks[EXPECTED_ATTACK_PP_OFFSET] = pound_pp;
    substructures.attacks[EXPECTED_ATTACK_PP_OFFSET + 1..].copy_from_slice(&EMPTY_SLOT_PP);
    substructures.growth[8] = EMPTY_SLOT_PP_UPS;
    record.box_data.set_substructures(&substructures);
    record
}

#[test]
fn an_unchanged_round_trip_keeps_every_byte_beside_empty_slot_pp() {
    let dex = Dex::new();
    for pound_pp in [0, 9, POUND_PP] {
        let saved = one_move_record(pound_pp);

        let decoded = from_save_pokemon(&dex, &saved).expect("a one-move record decodes");
        assert_eq!(decoded.moves().len(), 1);
        let merged = merge_into_save_pokemon(&dex, &decoded, &saved);
        assert_eq!(merged.to_bytes(), saved.to_bytes(), "Pound PP {pound_pp}");

        let reloaded = from_save_pokemon(&dex, &merged).expect("the merged record decodes");
        let merged_again = merge_into_save_pokemon(&dex, &reloaded, &merged);
        assert_eq!(merged_again.to_bytes(), saved.to_bytes());
    }
}

#[test]
fn spending_a_known_move_leaves_the_empty_slot_pp() {
    let dex = Dex::new();
    let saved = one_move_record(9);
    let mut decoded = from_save_pokemon(&dex, &saved).unwrap();
    decoded.deduct_pp(0).unwrap();

    let merged = merge_into_save_pokemon(&dex, &decoded, &saved);

    assert_eq!(attack_pp(&merged), [8, 7, 129, 255]);
}

#[test]
fn a_move_learned_into_an_empty_slot_replaces_its_saved_pp() {
    const PECK_SLOT: usize = 2;
    const PECK_PP: u8 = 35;

    let dex = Dex::new();
    let mut saved = to_save_pokemon(&dex, &torchic_before_learning_peck());
    set_attack_pp(&mut saved, PECK_SLOT, 7);
    set_attack_pp(&mut saved, PECK_SLOT + 1, 129);
    let mut mon = from_save_pokemon(&dex, &saved).unwrap();
    let torchic = dex.species(mon.species()).unwrap();
    let level_16 = assets::experience_for_level(torchic.growth_rate, 16).unwrap();
    assert!(mon
        .apply_experience(&dex, level_16 - mon.experience())
        .unwrap()
        .is_none());
    assert_eq!(mon.moves().len(), PECK_SLOT + 1, "fixture sanity: Peck");
    mon.deduct_pp(PECK_SLOT).unwrap();

    let merged = merge_into_save_pokemon(&dex, &mon, &saved);

    assert_eq!(attack_pp(&merged)[PECK_SLOT], PECK_PP - 1);
    assert_eq!(attack_pp(&merged)[PECK_SLOT + 1], 129);
}

#[test]
fn a_slot_that_stops_holding_a_move_is_written_empty() {
    let dex = Dex::new();
    let mut saved = to_save_pokemon(&dex, &torchic_before_learning_peck());
    set_attack_pp(&mut saved, 2, 7);
    set_attack_pp(&mut saved, 3, 129);
    // A codec-boundary case: no production path removes a move.
    let shorter = BattlePokemon::new(
        &dex,
        torchic_before_learning_peck().species(),
        15,
        Ivs::default(),
        FIXTURE_PERSONALITY,
        vec![SCRATCH],
    )
    .unwrap()
    .with_original_trainer_id(FIXTURE_ORIGINAL_TRAINER_ID);

    let merged = merge_into_save_pokemon(&dex, &shorter, &saved);

    let attacks = merged.box_data.substructures().unwrap().attacks;
    assert_eq!(attacks[2..4], [0, 0], "Growl's id is gone");
    assert_eq!(attack_pp(&merged)[1..], [0, 7, 129]);
}

/// `HealPlayerParty` writes `CalculatePPWithBonus` into all four slots
/// (`pokeemerald/src/script_pokemon_util.c:46-51`), which is zero for
/// `MOVE_NONE` whatever the PP Ups.
#[test]
fn healing_a_lead_writes_zero_pp_into_its_empty_slots() {
    let dex = Dex::new();
    // A zero stored count still heals slot 0.
    for (pound_pp, party_count) in [(9, 1), (POUND_PP, 1), (POUND_PP, 0)] {
        let saved = one_move_record(pound_pp);
        let mut lead = LoadedLead::load(&dex, std::slice::from_ref(&saved)).unwrap();

        lead.heal_whole_lead(&dex, party_count).unwrap();

        assert_eq!(attack_pp(lead.record()), [POUND_PP, 0, 0, 0]);
        let growth = lead.record().box_data.substructures().unwrap().growth;
        assert_eq!(growth[8], EMPTY_SLOT_PP_UPS, "a heal keeps the PP Ups");
    }
}

#[test]
fn a_lead_beyond_the_stored_count_keeps_its_empty_slot_pp() {
    let dex = Dex::new();
    let mut fainted = treecko_fixture();
    fainted.apply_damage(u32::MAX);
    let party = [to_save_pokemon(&dex, &fainted), one_move_record(9)];
    let mut lead = LoadedLead::load(&dex, &party).unwrap();
    assert_eq!(lead.slot(), 1);

    lead.heal_whole_lead(&dex, 1).unwrap();

    assert_eq!(attack_pp(lead.record()), [9, 7, 129, 255]);
}
