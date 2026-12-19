//! Mud Sport in the trainer AI's simulated damage: `AI_CalcDmg` calls
//! `CalculateBaseDamage`, which halves an Electric move's power while either
//! active battler carries the flag (`src/battle_script_commands.c:1306-1316`,
//! `src/pokemon.c:3215`-`:3216`). Only the damage arithmetic follows the flag:
//! scoring Mud Sport itself stays refused (`ensure_scoreable`).

use super::{ensure_scoreable, estimated_damage, PERCENT_SCALE};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs};
use assets::trainers::AiFlags;
use assets::{MoveId, SpeciesId};

const MUDKIP: SpeciesId = SpeciesId(283);
const TORCHIC: SpeciesId = SpeciesId(280);

fn pokemon(species: SpeciesId, mud_sport: bool) -> BattlePokemon {
    let mut mon = BattlePokemon::new(
        &Dex::new(),
        species,
        50,
        Ivs::default(),
        0,
        vec![MoveId::SHOCK_WAVE, MoveId::TACKLE],
    )
    .expect("dex-resident");
    mon.volatiles_mut().mud_sport = mud_sport;
    mon
}

fn estimate(move_id: MoveId, attacker: &BattlePokemon, defender: &BattlePokemon) -> u32 {
    estimated_damage(&Dex::new(), move_id, attacker, defender, PERCENT_SCALE).unwrap()
}

/// The live damage step's value at the best roll, the figure the estimate
/// must equal at a simulated 100 percent.
fn live(move_id: MoveId, attacker: &BattlePokemon, defender: &BattlePokemon) -> u32 {
    let mut no_draws = crate::script_rng::SequenceRng::new([]);
    let raw = crate::hit::damage_before_roll(
        &Dex::new(),
        move_id,
        attacker,
        defender,
        true,
        &mut no_draws,
    )
    .unwrap();
    crate::damage::apply_damage_roll(raw.damage, &mut crate::script_rng::SequenceRng::new([0]))
}

#[test]
fn an_electric_estimate_follows_either_flag_and_matches_the_live_damage_step() {
    let unflagged = estimate(
        MoveId::SHOCK_WAVE,
        &pokemon(MUDKIP, false),
        &pokemon(TORCHIC, false),
    );
    for (attacker_flag, defender_flag) in [(true, false), (false, true), (true, true)] {
        let attacker = pokemon(MUDKIP, attacker_flag);
        let defender = pokemon(TORCHIC, defender_flag);
        let estimate = estimate(MoveId::SHOCK_WAVE, &attacker, &defender);
        assert!(
            estimate < unflagged,
            "flags=({attacker_flag}, {defender_flag})"
        );
        assert_eq!(
            estimate,
            live(MoveId::SHOCK_WAVE, &attacker, &defender),
            "flags=({attacker_flag}, {defender_flag})"
        );
    }
}

#[test]
fn a_non_electric_estimate_ignores_the_flag() {
    assert_eq!(
        estimate(
            MoveId::TACKLE,
            &pokemon(MUDKIP, true),
            &pokemon(TORCHIC, true)
        ),
        estimate(
            MoveId::TACKLE,
            &pokemon(MUDKIP, false),
            &pokemon(TORCHIC, false)
        ),
    );
}

#[test]
fn scoring_mud_sport_itself_stays_refused() {
    let dex = Dex::new();
    assert_eq!(
        ensure_scoreable(&dex, MoveId::MUD_SPORT, AiFlags::CHECK_BAD_MOVE),
        Err(BattleError::UnscoreableMoveEffect(MoveId::MUD_SPORT))
    );
    assert_eq!(
        ensure_scoreable(&dex, MoveId::MUD_SPORT, AiFlags::NONE),
        Ok(())
    );
}
