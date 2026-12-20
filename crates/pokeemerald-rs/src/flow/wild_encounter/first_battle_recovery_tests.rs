//! First-battle recovery: a lost Route 101 first battle heals the lead the same frame it
//! ends, so a fainted lead never reaches a later roll.

use super::test_support::{
    held, quiet_field_frames, route_101_phase_with_grass_from_source, seed_before_frames,
    walk_east_and_land, FRAMES_PER_STEP, FRAME_DRAWS,
};
use assets::{MoveId, SpeciesId};
use battle::{BattleOutcome, BattlePokemon, Dex, Ivs, MAX_IV};
use engine::overworld::{Direction, PlayerState};
use engine::rng::Rng;
use platform::Buttons;

/// The shared-stream state at the trigger's landing call that makes the crafted lead lose, at
/// both values of [`FRAME_DRAWS`]. Seed `1` loses with no per-frame draw but wins with one, so
/// this is the smallest state that loses in both modes, found by enumerating states `1..=600`
/// against the prototype draw and `1..=200` without it. It is a stream state, not a seed: the
/// fixture rewinds it over the crossing frames.
const LOSING_STREAM_STATE: u32 = 6;

/// A lost Route 101 first battle leaves no fainted lead: `conclude_first_battle`
/// (`overworld_phase::first_battle_conclusion`) heals the lead in the very frame the battle ends,
/// on every outcome (`CB2_EndFirstBattle` has no `IsPlayerDefeated` branch, so no white-out
/// runs), so no later roll can meet a fainted lead -- `super`'s module docs, "Lead-health
/// eligibility".
///
/// Drives a real loss through the real trigger and driver -- not a directly written fainted
/// lead -- so the heal under test is `conclude_first_battle`'s own. The lead is a deliberately
/// crafted level-1 Treecko (zero Defense IV, Pound only) whose 12 max HP a level-2 Zigzagoon's
/// Tackle can overkill from `25%` (`3/12`, above `AI_FirstBattle`'s `<=20%` flee threshold)
/// straight to `0` in one hit. [`LOSING_STREAM_STATE`] was chosen by enumeration over the LCG
/// (the technique `ENCOUNTER_SEED`'s own doc comment names) to produce exactly that within a
/// bounded number of turns, with and without the per-frame draw;
/// `crate::flow::first_battle::advance_first_battle` always picks move slot 0, so the sequence
/// is fully deterministic. It is picked against the shared stream's draw count --
/// `start_first_battle`'s discarded `SetWildMonHeldItem` draw included -- so a change to that
/// count needs a new state here.
#[test]
fn a_lost_route_101_first_battle_heals_the_lead_instead_of_leaving_it_fainted() {
    const TRIGGER_TILE: (i32, i32) = (10, 19);
    const TRIGGER_ELEVATION: u8 = 3;
    const VAR_ROUTE101_STATE: u16 = 0x4060;
    const VAR_BIRCH_LAB_STATE: u16 = 0x4084;
    const VAR_STARTER_MON: u16 = 0x4023;

    let (tx, ty) = TRIGGER_TILE;
    // The conclusion's lab warp must land, or it rolls the story writes back.
    let lab = crate::overworld::test_support::BirchsLabPack::new();
    let mut phase = route_101_phase_with_grass_from_source(
        lab.source(),
        25,
        25,
        PlayerState::new((tx - 1, ty), TRIGGER_ELEVATION, Direction::East),
        &[],
    );
    // The trigger fires on the walk's landing call, so the stream must stand at
    // `LOSING_STREAM_STATE` when that call's callbacks construct the battle: the 16 crossing
    // frames before it are field frames, each drawing `FRAME_DRAWS`.
    phase.rng = Rng::new(seed_before_frames(
        LOSING_STREAM_STATE,
        FRAME_DRAWS,
        &quiet_field_frames(FRAMES_PER_STEP),
    ));
    let ivs = Ivs {
        hp: MAX_IV,
        attack: MAX_IV,
        defense: 0,
        speed: MAX_IV,
        sp_attack: MAX_IV,
        sp_defense: MAX_IV,
    };
    let fragile_treecko =
        BattlePokemon::new(&Dex::new(), SpeciesId(277), 1, ivs, 0, vec![MoveId::POUND])
            .expect("Treecko/Pound must be in the dex");
    let max_hp = fragile_treecko.stats().max_hp;
    let base_pp = fragile_treecko.moves()[0].pp;
    phase.set_fresh_lead_for_test(fragile_treecko);

    walk_east_and_land(&mut phase, 1);
    assert_eq!(
        phase.player.position(),
        (tx, ty),
        "setup: landed on the rescue trigger"
    );
    assert!(
        phase.is_first_battle_active(),
        "setup: the trigger must fire"
    );

    let mut frames = 0;
    while phase.is_first_battle_active() {
        phase.step(held(Buttons::RIGHT));
        frames += 1;
        assert!(frames < 20, "the crafted loss must resolve quickly");
    }
    assert_eq!(
        phase.first_battle_outcome(),
        Some(BattleOutcome::PlayerLost),
        "setup: the seed/lead combination must really lose"
    );

    let lead = phase
        .lead_for_test()
        .expect("conclude_first_battle heals in place -- it does not clear the lead");
    assert!(
        !lead.is_fainted(),
        "a lost first battle must not leave a fainted lead standing in the overworld any more"
    );
    assert_eq!(
        lead.current_hp(),
        max_hp,
        "HealPlayerParty restores full HP"
    );
    assert_eq!(
        lead.moves()[0].pp,
        base_pp,
        "HealPlayerParty restores PP to its base value too"
    );
    assert_eq!(
        phase.save1.event_data.var_get(VAR_ROUTE101_STATE),
        Ok(3),
        "Route101_EventScript_BirchsBag's own setvar VAR_ROUTE101_STATE, 3 -- even on a loss"
    );
    assert_eq!(
        phase.save1.event_data.var_get(VAR_BIRCH_LAB_STATE),
        Ok(2),
        "setvar VAR_BIRCH_LAB_STATE, 2 -- even on a loss"
    );
    assert_eq!(
        phase.save1.event_data.var_get(VAR_STARTER_MON),
        Ok(0),
        "VAR_STARTER_MON reads Treecko's own encoding (0 is also the var's fresh default -- \
         the overwrite itself is pinned by first_battle_conclusion_tests' pre-poisoned run; \
         the two non-default vars above prove the conclusion ran here)"
    );
    assert_eq!(
        phase.map_id,
        assets::MapId("MAP_LITTLEROOT_TOWN_PROFESSOR_BIRCHS_LAB"),
        "the vars above only survive because the warp to the lab landed; a failed warp rolls \
         the conclusion back (`first_battle_conclusion_tests`' failed-lab-load test)"
    );
}
