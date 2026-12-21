//! The wild handoff and write-back of the whole saved party: every eligible member enters
//! the battle in its saved slot's order, each one that entered is merged back into its own
//! slot, and the loss only reaches white-out once the whole party is exhausted
//! (`SetBattlePartyIds`, `pokeemerald/src/battle_controllers.c:585-606`;
//! `CB2_EndWildBattle`, `pokeemerald/src/battle_setup.c:602-616`).

use super::test_support::{
    held, player_mon, quiet_field_frames, route_101_phase_with_grass, seed_before_frames,
    seed_reaching_the_encounter_seed_after, state_after_frames, walk_east_and_land,
    walk_east_and_land_calls, FrameDraws, ENCOUNTER_SEED, FRAMES_PER_STEP, FRAME_DRAWS, ROUTE_101,
};
use crate::flow::overworld_phase::{ActiveBattle, OverworldPhase};
use crate::flow::save_continue_support::dormant_party_member;
use crate::party;
use assets::MoveId;
use battle::{BattlePokemon, Dex};
use engine::overworld::{Direction, PlayerState};
use engine::rng::Rng;
use engine::save::Pokemon;
use platform::Buttons;

/// `SPECIES_SHUCKLE`: slower at level 2 than the level-2 Wurmple the seeded roll
/// produces, so the driver's run attempt can fail and the Wurmple's reply faints a 1 HP one.
const SHUCKLE: u16 = 213;
/// `SPECIES_TREECKO`: at level 50 it outruns that Wurmple, so its run succeeds.
const TREECKO: u16 = 277;
const IS_EGG_BIT: u32 = 1 << 30;

/// The five-tile walk every scenario below makes into the grass at `(7, 5)`: the roll is the
/// walk's last call, the landing, so the field frames before it are every other call of
/// [`walk_east_and_land`], all of whose callbacks draw nothing. This is 80 frames, and the
/// roll and its handoff to the battle are call 81.
const FRAMES_BEFORE_THE_ROLL: usize = walk_east_and_land_calls(5) - 1;

/// The shared stream's state that puts the landing call's roll on [`ENCOUNTER_SEED`]'s draws,
/// whatever [`FRAME_DRAWS`] is.
fn stream_reaching_the_seeded_roll() -> Rng {
    Rng::new(seed_reaching_the_encounter_seed_after(
        FRAMES_BEFORE_THE_ROLL,
    ))
}

fn base_pound_pp() -> u8 {
    Dex::new().move_data(MoveId::POUND).unwrap().pp
}

/// A level-2 Shuckle on its last hit point with one Pound PP spent.
fn frail_shuckle() -> BattlePokemon {
    let mut mon = player_mon(SHUCKLE, 2, vec![MoveId::POUND]);
    mon.apply_damage(mon.stats().max_hp - 1);
    mon.deduct_pp(0).unwrap();
    mon
}

/// A healthy level-50 Treecko with `spent` Pound PP used.
fn healthy_treecko(spent: u8) -> BattlePokemon {
    let mut mon = player_mon(TREECKO, 50, vec![MoveId::POUND]);
    for _ in 0..spent {
        mon.deduct_pp(0).unwrap();
    }
    mon
}

fn fainted(mut mon: BattlePokemon) -> BattlePokemon {
    mon.apply_damage(mon.stats().max_hp);
    mon
}

fn saved(mon: &BattlePokemon) -> Pokemon {
    party::to_save_pokemon(&Dex::new(), mon)
}

fn into_egg(mut record: Pokemon) -> Pokemon {
    let mut substructures = record.box_data.substructures().unwrap();
    let word = u32::from_le_bytes(substructures.misc[4..8].try_into().unwrap()) | IS_EGG_BIT;
    substructures.misc[4..8].copy_from_slice(&word.to_le_bytes());
    record.box_data.set_substructures(&substructures);
    record
}

fn decoded(record: &Pokemon) -> BattlePokemon {
    party::from_save_pokemon(&Dex::new(), record).expect("the record decodes")
}

/// A Route 101 room with the seeded grass at `(7, 5)` and money 2001, whose saved party
/// is `records` (count = their number) and whose lead is `lead` backed by `lead_slot`.
fn phase_with_party(records: &[Pokemon], lead_slot: usize, lead: BattlePokemon) -> OverworldPhase {
    phase_with_party_on_grass(records, lead_slot, lead, &[(7, 5)])
}

/// [`phase_with_party`] with the room's tall grass at `grass`.
fn phase_with_party_on_grass(
    records: &[Pokemon],
    lead_slot: usize,
    lead: BattlePokemon,
    grass: &[(u16, u16)],
) -> OverworldPhase {
    let mut phase =
        route_101_phase_with_grass(20, 10, PlayerState::new((2, 5), 3, Direction::East), grass);
    phase.rng = stream_reaching_the_seeded_roll();
    phase.save1.money = 2001;
    for (slot, record) in records.iter().enumerate() {
        phase.save1.player_party[slot] = *record;
    }
    phase.save1.player_party_count = u8::try_from(records.len()).unwrap();
    phase.set_backed_lead_for_test(lead_slot, records[lead_slot], lead);
    phase
}

fn walk_into_the_battle(phase: &mut OverworldPhase) {
    walk_east_and_land(phase, 5);
    assert_eq!(phase.player.position(), (7, 5));
    assert!(phase.is_wild_battle_active(), "the seeded roll fires");
}

fn finish_the_battle(phase: &mut OverworldPhase) {
    let mut frames = 0;
    while phase.is_wild_battle_active() {
        phase.step(held(Buttons::RIGHT));
        frames += 1;
        assert!(frames < 200, "the headless driver must terminate");
    }
}

/// The lead faints with a healthy saved reserve behind it. The
/// party is not defeated, so the battle goes on with the reserve and nothing whites out.
#[test]
fn a_lead_faint_with_a_healthy_reserve_neither_halves_money_nor_warps() {
    let base_pp = base_pound_pp();
    let lead = frail_shuckle();
    let reserve = healthy_treecko(2);
    let mut phase = phase_with_party(&[saved(&lead), saved(&reserve)], 0, lead);
    let reserve_experience = reserve.experience();

    walk_into_the_battle(&mut phase);
    finish_the_battle(&mut phase);

    assert_eq!(phase.save1.money, 2001, "no white-out halves the money");
    assert_eq!(
        phase.player.position(),
        (7, 5),
        "and no warp moves the player"
    );
    assert_eq!(phase.map_id, ROUTE_101);
    let first = decoded(&phase.save1.player_party[0]);
    assert_eq!(
        first.current_hp(),
        0,
        "slot 0 keeps the faint that sent the reserve out"
    );
    assert_eq!(first.moves()[0].pp, base_pp - 1, "and its spent PP");
    let second = decoded(&phase.save1.player_party[1]);
    assert_eq!(second.current_hp(), second.stats().max_hp);
    assert_eq!(second.moves()[0].pp, base_pp - 2);
    assert_eq!(second.experience(), reserve_experience);
    assert_eq!(
        phase.lead_slot_for_test(),
        Some(1),
        "the field lead is the first usable member"
    );
    assert_eq!(
        phase.lead_for_test().unwrap().personality(),
        reserve.personality()
    );
}

/// Upstream's loss is whole-party exhaustion: the first faint sends the second member out
/// with the money untouched, and once that one faints too the battle is `PlayerLost` and the
/// white-out halves the money and heals both stored members.
///
/// The second member's run attempt gets its own stream: `RESERVE_RUN_SEED` is one whose
/// attempt fails (`TryRunFromBattle`'s RNG branch), so the Wurmple's reply faints it.
#[test]
fn an_exhausted_party_still_whites_out() {
    const RESERVE_RUN_SEED: u32 = 1;
    let base_pp = base_pound_pp();
    let first = frail_shuckle();
    let mut second = player_mon(SHUCKLE, 2, vec![MoveId::POUND]);
    second.apply_damage(second.stats().max_hp - 1);
    let mut phase = phase_with_party(&[saved(&first), saved(&second)], 0, first);
    phase.save1.last_heal_location.map_group = -1;

    walk_into_the_battle(&mut phase);
    loop {
        phase.step(held(Buttons::RIGHT));
        let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_ref() else {
            panic!("the first faint must not end the battle");
        };
        if wild.battle.player().moves()[0].pp == base_pp {
            break;
        }
    }
    assert_eq!(
        phase.save1.money, 2001,
        "the second member is out, nothing whited out"
    );
    // Set mid-battle, whose frames take no frame draw (#4429 owns them), so the attempt's
    // stream is the seed itself at either constant.
    phase.rng = Rng::new(RESERVE_RUN_SEED);
    finish_the_battle(&mut phase);

    assert_eq!(phase.save1.money, 1000);
    for slot in 0..2 {
        let member = decoded(&phase.save1.player_party[slot]);
        assert_eq!(
            member.current_hp(),
            member.stats().max_hp,
            "slot {slot} is healed"
        );
    }
    assert_eq!(decoded(&phase.save1.player_party[0]).moves()[0].pp, base_pp);
}

/// A member that never leaves the party screen keeps its record byte for byte, however the
/// codec would normalise it -- like the egg, the undecodable record and the empty slots.
#[test]
fn members_that_never_enter_the_battle_keep_their_bytes() {
    let lead = healthy_treecko(0);
    let mut unused = saved(&frail_shuckle());
    let mut substructures = unused.box_data.substructures().unwrap();
    substructures.attacks[8] = u8::MAX;
    unused.box_data.set_substructures(&substructures);
    let egg = into_egg(saved(&healthy_treecko(0)));
    let undecodable = dormant_party_member(0x5a5a_1234);
    let records = [saved(&lead), unused, egg, undecodable];
    let mut phase = phase_with_party(&records, 0, lead);
    let before: Vec<_> = (1..6)
        .map(|slot| phase.save1.player_party[slot].to_bytes())
        .collect();

    walk_into_the_battle(&mut phase);
    finish_the_battle(&mut phase);

    let after: Vec<_> = (1..6)
        .map(|slot| phase.save1.player_party[slot].to_bytes())
        .collect();
    assert_eq!(after, before);
    assert_eq!(phase.save1.player_party_count, 4);
    assert_eq!(phase.lead_slot_for_test(), Some(0));
}

/// The battle's order is the active member first, then the reserves in slot order, so the
/// write-back follows the position, not the slot index: the active member is slot 1 here and
/// the reserve that enters is slot 3, with a fainted slot 0 and an egg at slot 2 between.
#[test]
fn an_entering_reserve_merges_into_its_own_slot() {
    let base_pp = base_pound_pp();
    let first = fainted(frail_shuckle());
    let lead = frail_shuckle();
    let egg = into_egg(saved(&healthy_treecko(0)));
    let reserve = healthy_treecko(1);
    let records = [saved(&first), saved(&lead), egg, saved(&reserve)];
    let mut phase = phase_with_party(&records, 1, lead);

    walk_into_the_battle(&mut phase);
    finish_the_battle(&mut phase);

    assert_eq!(
        phase.save1.player_party[0].to_bytes(),
        records[0].to_bytes()
    );
    assert_eq!(
        phase.save1.player_party[2].to_bytes(),
        records[2].to_bytes()
    );
    let entered_first = decoded(&phase.save1.player_party[1]);
    assert_eq!(entered_first.current_hp(), 0);
    let entered_reserve = decoded(&phase.save1.player_party[3]);
    assert_eq!(entered_reserve.moves()[0].pp, base_pp - 1);
    assert_eq!(phase.lead_slot_for_test(), Some(3));
    assert_eq!(phase.save1.money, 2001);
}

/// A healthy reserve the battle engine cannot play yet (an Intimidate Mightyena) counts
/// toward upstream's party HP total (`Cmd_checkteamslost`,
/// `pokeemerald/src/battle_script_commands.c:3534-3577`), so the encounter is refused: a
/// roster without it could be lost while the party is not, and upstream never ends a
/// battle that way. Both records and the lead are left as saved.
#[test]
fn an_unplayable_healthy_reserve_refuses_the_encounter() {
    let lead = healthy_treecko(0);
    let mightyena = player_mon(assets::SpeciesId::MIGHTYENA.0, 50, vec![MoveId::SCRATCH]);
    assert!(battle::ensure_participant_admissible(&mightyena).is_err());
    let records = [saved(&lead), saved(&mightyena)];
    let mut phase = phase_with_party(&records, 0, lead);

    walk_east_and_land(&mut phase, 5);

    assert_encounter_refused_with_party_untouched(&phase, &records);
}

/// The shared-stream draws a refused roll makes from its seed ([`ENCOUNTER_SEED`], or a trapped
/// map's own): the four roll draws, after which the roster refuses the roll. Pinned so a
/// fixture whose stream miscounts its frames, and so never rolls, cannot pass as a refusal.
const REFUSED_ROLL_DRAWS: usize = 4;

/// The walk's last call was the roll that drew `seed`'s draws and then refused: the stream is
/// where those draws leave it, then the landing call's own frame draw, whatever [`FRAME_DRAWS`]
/// is.
fn assert_the_walk_ended_on_the_refusing_roll(phase: &OverworldPhase, seed: u32) {
    assert_eq!(
        phase.rng.state(),
        state_after_frames(seed, FRAME_DRAWS, &[FrameDraws::field(REFUSED_ROLL_DRAWS)]),
        "the walk's roll drew from the seeded stream"
    );
}

/// The encounter is refused, no battle runs, and the lead returns to slot 0 with the saved
/// party exactly as it was.
fn assert_encounter_refused_with_party_untouched(phase: &OverworldPhase, records: &[Pokemon]) {
    assert_the_walk_ended_on_the_refusing_roll(phase, ENCOUNTER_SEED);
    assert_eq!(phase.player.position(), (7, 5));
    assert!(!phase.is_wild_battle_active(), "the encounter is refused");
    assert!(phase.lead_for_test().is_some(), "the lead is not left lent");
    assert_eq!(phase.lead_slot_for_test(), Some(0));
    for (slot, record) in records.iter().enumerate() {
        assert_eq!(
            phase.save1.player_party[slot].to_bytes(),
            record.to_bytes(),
            "slot {slot} keeps its bytes"
        );
    }
    assert_eq!(phase.save1.money, 2001);
}

/// A saved member beyond the stored count is still inspected, as `SetBattlePartyIds`
/// scans all six slots, so a healthy record there is a reserve like any other.
#[test]
fn a_reserve_beyond_the_stored_count_enters() {
    let first = frail_shuckle();
    let beyond = healthy_treecko(0);
    let mut phase = phase_with_party(&[saved(&first)], 0, first);
    phase.save1.player_party[3] = saved(&beyond);

    walk_into_the_battle(&mut phase);
    finish_the_battle(&mut phase);

    assert_eq!(phase.save1.money, 2001);
    assert_eq!(phase.save1.player_party_count, 1);
    assert_eq!(phase.lead_slot_for_test(), Some(3));
}

/// A lead one hit from fainting beside a healthy member the battle cannot play: the battle
/// is never started, so it cannot end on the lead's faint with the party's HP total still
/// nonzero and send the player back to the field with nothing whited out.
#[test]
fn a_frail_lead_beside_an_unplayable_healthy_member_never_loses_a_battle_without_a_white_out() {
    let lead = frail_shuckle();
    let mightyena = player_mon(assets::SpeciesId::MIGHTYENA.0, 50, vec![MoveId::SCRATCH]);
    let records = [saved(&lead), saved(&mightyena)];
    let mut phase = phase_with_party(&records, 0, lead);

    walk_east_and_land(&mut phase, 5);

    assert_encounter_refused_with_party_untouched(&phase, &records);
    assert_eq!(decoded(&phase.save1.player_party[0]).current_hp(), 1);
}

/// A reserve whose secure checksum fails is a Bad Egg upstream (`GetBoxMonData`,
/// `pokeemerald/src/pokemon.c:3742-3747`), which `Cmd_checkteamslost` leaves out of its
/// HP total, so once the lead faints the party is defeated and whites out.
#[test]
fn a_checksum_corrupted_reserve_does_not_prevent_white_out() {
    let lead = frail_shuckle();
    let mut bytes = saved(&healthy_treecko(0)).to_bytes();
    bytes[28] ^= 0xff;
    let corrupt = Pokemon::from_bytes(bytes);
    assert!(corrupt.box_data.has_species() && corrupt.hp != 0);
    assert!(corrupt.box_data.substructures().is_err());
    let mut phase = phase_with_party(&[saved(&lead), corrupt], 0, lead);
    phase.save1.last_heal_location.map_group = -1;

    walk_into_the_battle(&mut phase);
    finish_the_battle(&mut phase);

    assert_eq!(phase.save1.money, 1000, "the defeated party whites out");
}

/// A checksum-valid reserve whose secure species is `SPECIES_NONE` fails decoding, and
/// `Cmd_checkteamslost` leaves it out of the HP total since `MON_DATA_SPECIES` reads zero
/// (`pokeemerald/src/battle_script_commands.c:3534-3564`), whatever the header's stale
/// `hasSpecies` bit says; the faint of the lead is then a defeat.
#[test]
fn a_species_none_reserve_with_a_stale_has_species_does_not_prevent_white_out() {
    let lead = frail_shuckle();
    let mut empty = saved(&healthy_treecko(0));
    let mut substructures = empty.box_data.substructures().unwrap();
    substructures.growth[..2].copy_from_slice(&0u16.to_le_bytes());
    empty.box_data.set_substructures(&substructures);
    assert!(empty.box_data.has_species() && empty.hp != 0);
    assert!(empty.box_data.substructures().is_ok());
    assert!(party::from_save_pokemon(&Dex::new(), &empty).is_err());
    let mut phase = phase_with_party(&[saved(&lead), empty], 0, lead);
    phase.save1.last_heal_location.map_group = -1;

    walk_into_the_battle(&mut phase);
    finish_the_battle(&mut phase);

    assert_eq!(phase.save1.money, 1000, "the defeated party whites out");
}

/// The save owner of [`traded_reserve_award`]'s phase.
const OWNER_ID: u32 = 0x1234_5678;
const OWNER_NAME: [u8; 7] = *b"RUSTY\xFF\xFF";
const OTHER_NAME: [u8; 7] = *b"OTHER\xFF\xFF";

/// The award a level-50 Treecko reserve, saved with `reserve_ot_name` under the owner's
/// OT id, earns for knocking out the seeded Wurmple after the domestic frail lead faints.
fn traded_reserve_award(reserve_ot_name: [u8; 7]) -> (bool, u32) {
    let lead = frail_shuckle().with_original_trainer_id(OWNER_ID);
    let reserve = healthy_treecko(0).with_original_trainer_id(OWNER_ID);
    let mut lead_record = saved(&lead);
    lead_record.box_data.set_ot_name(OWNER_NAME);
    let mut reserve_record = saved(&reserve);
    reserve_record.box_data.set_ot_name(reserve_ot_name);
    let mut phase = phase_with_party(&[lead_record, reserve_record], 0, lead);
    phase.save2.player_trainer_id = OWNER_ID.to_le_bytes();
    phase.save2.player_name = *b"RUSTY\xFF\0\0";
    // The eighth badge (`FLAG_BADGE08_GET`) exempts the level-50 reserve from the
    // obedience gate a traded name would otherwise trip (`IsMonDisobedient`,
    // `pokeemerald/src/battle_util.c:3944-3945`); the award, not obedience, is under test.
    phase.save1.event_data.flag_set(0x86E).unwrap();

    walk_into_the_battle(&mut phase);
    loop {
        phase.step(held(Buttons::RIGHT));
        let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_ref() else {
            panic!("the lead's faint must not end the battle");
        };
        if wild.battle.player().species() == assets::SpeciesId(TREECKO) {
            break;
        }
    }
    let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_mut() else {
        unreachable!("checked above");
    };
    let traded = wild.battle.player().is_traded_recipient();
    for _ in 0..20 {
        let events = wild
            .battle
            .take_turn(
                battle::PlayerAction::UseMove(0),
                &mut crate::flow::wild_encounter::SharedRng::new(&mut phase.rng),
            )
            .expect("turn");
        if let Some(exp) = events.iter().find_map(|event| match event {
            battle::BattleEvent::ExpGained { amount, .. } => Some(*amount),
            _ => None,
        }) {
            return (traded, exp);
        }
    }
    panic!("the Wurmple never fainted");
}

/// A saved reserve is classified against the save owner like the lead (`IsTradedMon`,
/// `pokeemerald/src/pokemon.c:6602-6626`), so one traded under the owner's id but another
/// OT name earns `Cmd_getexp`'s 150% award (`src/battle_script_commands.c:3381-3390`)
/// when it replaces the fainted lead.
#[test]
fn a_traded_reserve_that_replaces_the_fainted_lead_earns_the_traded_award() {
    let (domestic_flagged, domestic) = traded_reserve_award(OWNER_NAME);
    let (traded_flagged, traded) = traded_reserve_award(OTHER_NAME);
    assert!(domestic > 0);
    assert_eq!(traded, domestic * 150 / 100);
    assert!(!domestic_flagged, "the owner's own reserve is not traded");
    assert!(
        traded_flagged,
        "the other OT's reserve is a traded recipient"
    );
}

/// A checksum-valid, healthy record that does not decode into a battler: an interior empty
/// move slot, [`party::PartyError::InteriorEmptyMove`].
fn undecodable_healthy_reserve() -> Pokemon {
    let mut odd = saved(&healthy_treecko(0));
    let mut substructures = odd.box_data.substructures().unwrap();
    let pound = substructures.attacks[0..2].to_vec();
    substructures.attacks[0..2].copy_from_slice(&0u16.to_le_bytes());
    substructures.attacks[2..4].copy_from_slice(&pound);
    odd.box_data.set_substructures(&substructures);
    assert!(odd.box_data.substructures().is_ok() && odd.hp != 0);
    assert!(matches!(
        party::from_save_pokemon(&Dex::new(), &odd),
        Err(party::PartyError::InteriorEmptyMove)
    ));
    odd
}

/// Such a reserve still counts toward `Cmd_checkteamslost`'s HP total, and the port cannot
/// send it out, so the encounter is refused rather than played to a loss the party has not
/// suffered; the reserve keeps its bytes.
#[test]
fn an_undecodable_healthy_reserve_refuses_the_encounter() {
    let lead = frail_shuckle();
    let records = [saved(&lead), undecodable_healthy_reserve()];
    let mut phase = phase_with_party(&records, 0, lead);
    phase.save1.last_heal_location.map_group = -1;

    walk_east_and_land(&mut phase, 5);

    assert_encounter_refused_with_party_untouched(&phase, &records);
}

/// The same with the lead in slot 1 behind an already-fainted slot 0: the lead goes back to
/// its own slot, alive.
#[test]
fn an_undecodable_healthy_reserve_refuses_the_encounter_of_a_nonzero_slot_lead() {
    let lead = frail_shuckle();
    let records = [
        saved(&fainted(healthy_treecko(0))),
        saved(&lead),
        undecodable_healthy_reserve(),
    ];
    let mut phase = phase_with_party(&records, 1, lead);
    phase.save1.last_heal_location.map_group = -1;

    walk_east_and_land(&mut phase, 5);

    assert_the_walk_ended_on_the_refusing_roll(&phase, ENCOUNTER_SEED);
    assert!(!phase.is_wild_battle_active(), "the encounter is refused");
    assert_eq!(phase.lead_slot_for_test(), Some(1));
    assert_eq!(phase.save1.money, 2001);
    for (slot, record) in records.iter().enumerate() {
        assert_eq!(
            phase.save1.player_party[slot].to_bytes(),
            record.to_bytes(),
            "slot {slot} keeps its bytes"
        );
    }
}

/// Every encounter later grass rolls is refused while the reserve stays, and the saved
/// party keeps its bytes.
#[test]
fn later_grass_steps_refuse_every_encounter_while_an_undecodable_healthy_reserve_remains() {
    let lead = frail_shuckle();
    let records = [saved(&lead), undecodable_healthy_reserve()];
    let mut phase = phase_with_party_on_grass(
        &records,
        0,
        lead,
        &[
            (7, 5),
            (8, 5),
            (9, 5),
            (10, 5),
            (11, 5),
            (12, 5),
            (13, 5),
            (14, 5),
            (15, 5),
            (16, 5),
        ],
    );
    phase.save1.last_heal_location.map_group = -1;
    let rng_at_start = phase.rng.state();

    walk_east_and_land(&mut phase, 14);

    assert_eq!(phase.player.position(), (16, 5), "the walk is not blocked");
    // Every call of the walk is a field frame, so the frame draws alone would move the stream;
    // the rolls' own draws are what the walk's end must differ from the frames-only state by.
    let frames_only = state_after_frames(
        rng_at_start,
        FRAME_DRAWS,
        &quiet_field_frames(14 * FRAMES_PER_STEP + 1),
    );
    assert_ne!(phase.rng.state(), rng_at_start, "encounters did roll");
    assert_ne!(
        phase.rng.state(),
        frames_only,
        "encounters did roll beyond the frame draws"
    );
    assert!(!phase.is_wild_battle_active());
    assert_eq!(phase.lead_slot_for_test(), Some(0));
    assert_eq!(phase.save1.money, 2001);
    for (slot, record) in records.iter().enumerate() {
        assert_eq!(phase.save1.player_party[slot].to_bytes(), record.to_bytes());
    }
}

/// Mirage Tower 1F's Trapinch (Arena Trap) holds a grounded runner without Run Away. The
/// party's make-up does not decide whether the trap map rolls: the battle answers a refused
/// Run itself ([`super::super::take_run_turn`]), including for a reserve sent out after a
/// faint.
mod trapped_party {
    use super::*;
    use crate::flow::wild_encounter::test_support::player_mon;
    use engine::overworld::metatile_behavior::MB_TALL_GRASS;

    /// `VAR_POISON_STEP_COUNTER` (`pokeemerald/include/constants/vars.h:61`).
    const VAR_POISON_STEP_COUNTER: u16 = 0x402B;
    const TAILLOW: u16 = assets::SpeciesId::TAILLOW.0;
    const RATTATA: u16 = 19;
    const ZIGZAGOON: u16 = assets::SpeciesId::ZIGZAGOON.0;
    /// A seed whose fifth-step roll on Mirage Tower 1F is Trapinch.
    const TRAPINCH_ROLL_SEED: u32 = 54;

    fn party_of(lead: BattlePokemon, reserves: &[BattlePokemon]) -> OverworldPhase {
        party_on("MAP_MIRAGE_TOWER_1F", lead, reserves)
    }

    fn party_on(
        map: &'static str,
        lead: BattlePokemon,
        reserves: &[BattlePokemon],
    ) -> OverworldPhase {
        let mut phase = OverworldPhase::for_test(
            crate::overworld::test_support::synthetic_scene_with_special_tiles(
                10,
                10,
                &[((7, 5), MB_TALL_GRASS)],
            ),
            assets::MapId(map),
            PlayerState::new((2, 5), 3, Direction::East),
            None,
        )
        .with_private_object_event_rng();
        phase.save1.player_party[0] = saved(&lead);
        for (index, reserve) in reserves.iter().enumerate() {
            phase.save1.player_party[index + 1] = saved(reserve);
        }
        phase.save1.player_party_count = u8::try_from(reserves.len()).unwrap() + 1;
        phase.set_backed_lead_for_test(0, phase.save1.player_party[0], lead);
        phase.rng = stream_reaching_the_seeded_roll();
        phase
    }

    fn mon(species: u16) -> BattlePokemon {
        player_mon(species, 50, vec![MoveId::POUND])
    }

    fn rolls_an_encounter(mut phase: OverworldPhase) -> bool {
        walk_east_and_land(&mut phase, 5);
        assert_eq!(phase.player.position(), (7, 5));
        phase.is_wild_battle_active()
    }

    /// The party shapes the old screen refused or approved on, every one of which now rolls:
    /// a held lead, a held reserve behind a flying lead, a Run Away reserve with a held
    /// member behind it or ahead of it, and status-doomed or berried Run Away reserves.
    #[test]
    fn a_trap_withholds_no_party_shape_from_its_maps_encounters() {
        let mut berried = player_mon(RATTATA, 5, vec![MoveId::POUND])
            .with_held_item(assets::items::ItemId::ORAN_BERRY);
        berried.apply_damage(berried.stats().max_hp - 1);
        berried.set_status1(battle::Status1::Burned);
        let mut doomed = mon(RATTATA);
        doomed.apply_damage(doomed.stats().max_hp - 1);
        doomed.set_status1(battle::Status1::Burned);

        let parties: [(&str, BattlePokemon, Vec<BattlePokemon>); 7] = [
            ("held lead", mon(ZIGZAGOON), vec![]),
            (
                "held reserve behind a flyer",
                mon(TAILLOW),
                vec![mon(ZIGZAGOON)],
            ),
            (
                "Run Away reserve",
                mon(TAILLOW),
                vec![mon(RATTATA), mon(ZIGZAGOON)],
            ),
            (
                "held member ahead of Run Away",
                mon(TAILLOW),
                vec![mon(ZIGZAGOON), mon(RATTATA)],
            ),
            (
                "doomed Run Away reserve",
                mon(TAILLOW),
                vec![doomed, mon(ZIGZAGOON)],
            ),
            (
                "berried Run Away reserve",
                mon(TAILLOW),
                vec![berried, mon(ZIGZAGOON)],
            ),
            ("Run Away lead", mon(RATTATA), vec![mon(ZIGZAGOON)]),
        ];
        for (name, lead, reserves) in parties {
            assert!(rolls_an_encounter(party_of(lead, &reserves)), "{name}");
        }
    }

    /// A reserve whose only move with PP is one the engine cannot execute would have no
    /// action when the trap refuses its Run. It cannot be left out of the roster, since
    /// the party's HP total would still count it, so the rolled encounter is refused.
    #[test]
    fn a_reserve_without_a_fallback_action_refuses_the_encounter() {
        let unable = player_mon(ZIGZAGOON, 50, vec![MoveId::BIDE]);
        let mut phase = party_of(mon(TAILLOW), &[unable, mon(ZIGZAGOON)]);
        // A seed whose roll is one of the table's Trapinch (Arena Trap); the reserve is
        // judged against the rolled opponent, so a Sandshrew roll would keep it.
        phase.rng = Rng::new(seed_before_frames(
            TRAPINCH_ROLL_SEED,
            FRAME_DRAWS,
            &quiet_field_frames(FRAMES_BEFORE_THE_ROLL),
        ));
        walk_east_and_land(&mut phase, 5);
        assert_the_walk_ended_on_the_refusing_roll(&phase, TRAPINCH_ROLL_SEED);

        assert!(!phase.is_wild_battle_active(), "the encounter is refused");
        assert!(phase.lead_for_test().is_some(), "the lead is not left lent");
    }

    /// Where no trap can roll, a reserve needs no fallback move: Route 101's table has no
    /// trapping opponent, so the reserve whose only move is one the engine cannot execute
    /// stays in the roster.
    #[test]
    fn a_reserve_without_a_fallback_action_stays_where_no_trap_can_roll() {
        let unable = player_mon(ZIGZAGOON, 50, vec![MoveId::BIDE]);
        let mut phase = party_on("MAP_ROUTE101", mon(TAILLOW), &[unable, mon(ZIGZAGOON)]);
        walk_east_and_land(&mut phase, 5);

        let Some(ActiveBattle::Wild(wild)) = phase.active_battle.as_ref() else {
            panic!("the encounter starts");
        };
        assert_eq!(
            wild.battle.player_members().count(),
            3,
            "the Bide reserve is not left out"
        );
    }

    /// The fifth step, the first the encounter immunity lets roll, is also a field poison
    /// tick (`DoPoisonFieldEffect`, `pokeemerald/src/field_poison.c:120-154`), which a
    /// faint-free tick leaves to the roll (`UpdatePoisonStepCounter`,
    /// `pokeemerald/src/field_control_avatar.c:637-659`). The tick still drains the poisoned
    /// reserve before the roll, and the roll no longer depends on what is left of it: a
    /// reserve the poison leaves one hit point above or exactly at the damage of an end of
    /// turn rolls alike.
    #[test]
    fn the_field_poison_tick_of_the_landing_still_precedes_a_roll_that_ignores_it() {
        for hp_above_damage in [3, 2] {
            let mut reserve = mon(RATTATA);
            let max_hp = reserve.stats().max_hp;
            let damage = battle::status1::poison_residual_damage(max_hp);
            reserve.apply_damage(max_hp - (damage + hp_above_damage));
            reserve.set_status1(battle::Status1::Poisoned);
            let mut phase = party_of(mon(TAILLOW), &[reserve, mon(ZIGZAGOON)]);
            phase
                .save1
                .event_data
                .var_set(VAR_POISON_STEP_COUNTER, 3)
                .unwrap();
            let hp_before = phase.save1.player_party[1].hp;

            assert!(rolls_an_encounter_from(&mut phase), "{hp_above_damage}");
            assert!(
                phase.save1.player_party[1].hp < hp_before,
                "the tick drained the poisoned reserve"
            );
        }
    }

    fn rolls_an_encounter_from(phase: &mut OverworldPhase) -> bool {
        walk_east_and_land(phase, 5);
        assert_eq!(phase.player.position(), (7, 5));
        phase.is_wild_battle_active()
    }
}
