//! Struggle is typeless to the trainer AI's effectiveness read: `TypeCalc`
//! returns for it before STAB and the chart (`src/battle_script_commands.c:1542-1543`),
//! so `Cmd_if_type_effectiveness` leaves the neutral value in place
//! (`src/battle_ai_script_commands.c:1515-1548`).

use super::{
    ai_type_effectiveness, ai_wonder_guard_blocks, choose_trainer_action, has_no_effect,
    is_quadruple_effective, score_bad_move, score_bad_move_prologue, MoveScores,
    AI_EFFECTIVENESS_NEUTRAL,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const MAX_DAMAGE_DRAW: u16 = 0;
const FULL: i8 = 100;
const MINUS_10: i8 = 90;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const GASTLY: SpeciesId = SpeciesId(92);
const SHEDINJA: SpeciesId = SpeciesId(303);
/// Normal, so a Normal move gets STAB from it.
const DITTO: SpeciesId = SpeciesId(132);
/// Rock/Ground: resists Normal.
const ONIX: SpeciesId = SpeciesId(95);
/// Rock/Steel: resists Normal twice over.
const ARON: SpeciesId = SpeciesId(382);

fn mon(species: SpeciesId, moves: &[MoveId]) -> BattlePokemon {
    BattlePokemon::new(
        &Dex::new(),
        species,
        LEVEL,
        Ivs::default(),
        0,
        moves.to_vec(),
    )
    .expect("test Pokemon must be dex-resident")
}

fn effectiveness(
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
) -> Option<u32> {
    ai_type_effectiveness(&Dex::new(), move_id, attacker, defender).unwrap()
}

#[test]
fn struggle_reads_neutral_against_every_chart_class() {
    let treecko = mon(TREECKO, &[MoveId::STRUGGLE]);
    let ghost = mon(GASTLY, &[MoveId::POUND]);
    for defender in [
        ghost.clone(),
        mon(ONIX, &[MoveId::POUND]),
        mon(ARON, &[MoveId::POUND]),
        mon(MUDKIP, &[MoveId::POUND]),
        mon(SHEDINJA, &[MoveId::POUND]),
    ] {
        assert_eq!(
            effectiveness(MoveId::STRUGGLE, &treecko, &defender),
            Some(AI_EFFECTIVENESS_NEUTRAL),
            "{:?}",
            defender.species()
        );
        assert!(!has_no_effect(&Dex::new(), MoveId::STRUGGLE, &treecko, &defender).unwrap());
        assert!(
            !is_quadruple_effective(&Dex::new(), MoveId::STRUGGLE, &treecko, &defender).unwrap()
        );
    }
    // The immunity is still read for a real Normal move.
    assert_eq!(effectiveness(MoveId::POUND, &treecko, &ghost), Some(0));
}

/// A Normal-type user would get STAB on a Normal move; Struggle returns before
/// the STAB step too.
#[test]
fn struggle_gets_no_stab() {
    let ditto = mon(DITTO, &[MoveId::STRUGGLE, MoveId::POUND]);
    let mudkip = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(
        effectiveness(MoveId::STRUGGLE, &ditto, &mudkip),
        Some(AI_EFFECTIVENESS_NEUTRAL)
    );
    assert_ne!(
        effectiveness(MoveId::POUND, &ditto, &mudkip),
        Some(AI_EFFECTIVENESS_NEUTRAL),
        "fixture sanity: a real Normal move carries STAB for this user"
    );
}

/// An identified Ghost still reads neutral, and Struggle never reads as the
/// exactly-super hit Wonder Guard lets through, so it stays blocked.
#[test]
fn struggle_wonder_guard_check_stays_blocked_and_neutral() {
    let dex = Dex::new();
    let treecko = mon(TREECKO, &[MoveId::STRUGGLE]);
    let mut shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    assert_eq!(shedinja.ability(), AbilityId::WONDER_GUARD);
    for foresight in [false, true] {
        if foresight {
            shedinja.volatiles_mut().set_foresight();
        }
        assert_eq!(
            effectiveness(MoveId::STRUGGLE, &treecko, &shedinja),
            Some(AI_EFFECTIVENESS_NEUTRAL)
        );
        assert!(ai_wonder_guard_blocks(
            &dex,
            MoveId::STRUGGLE,
            &treecko,
            &shedinja,
            AbilityId::WONDER_GUARD
        )
        .unwrap());
    }
}

fn draws() -> SequenceRng {
    SequenceRng::new([MAX_DAMAGE_DRAW; MAX_MON_MOVES])
}

#[test]
fn struggle_prologue_is_not_penalised_against_a_ghost() {
    let dex = Dex::new();
    let user = mon(TREECKO, &[MoveId::STRUGGLE, MoveId::GROWL]);
    let ghost = mon(GASTLY, &[MoveId::POUND]);

    let mut rng = draws();
    let mut scores = MoveScores::initialize(&user, &mut rng);
    let ended =
        score_bad_move_prologue(&dex, &mut scores, 0, MoveId::STRUGGLE, &user, &ghost).unwrap();
    assert!(!ended, "the prologue must not end with a penalty");
    assert_eq!(scores.values[0], FULL);
    assert_eq!(rng.draws(), MAX_MON_MOVES, "only the initial damage draws");

    let mut rng = draws();
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&dex, &mut scores, 0, MoveId::STRUGGLE, &user, &ghost).unwrap();
    assert_eq!(scores.values[0], FULL);
    assert_eq!(rng.draws(), MAX_MON_MOVES);

    // A real Normal move keeps its penalty.
    let pound_user = mon(TREECKO, &[MoveId::POUND]);
    let mut rng = draws();
    let mut scores = MoveScores::initialize(&pound_user, &mut rng);
    let ended =
        score_bad_move_prologue(&dex, &mut scores, 0, MoveId::POUND, &pound_user, &ghost).unwrap();
    assert!(ended);
    assert_eq!(scores.values[0], MINUS_10);
}

/// With the penalty, Struggle (90) loses to Growl (100) and the tie-break
/// draw is taken from a one-slot pool. Without it the two tie at 100 and the
/// same draw picks between them: 0 selects Struggle's slot, 1 Growl's.
#[test]
fn check_bad_move_chooser_ties_struggle_with_growl_against_a_ghost() {
    let dex = Dex::new();
    let enemy = mon(TREECKO, &[MoveId::STRUGGLE, MoveId::GROWL]);
    let ghost = mon(GASTLY, &[MoveId::POUND]);
    for (tie_break, expected) in [(0, 0), (1, 1)] {
        let mut rng = SequenceRng::new([MAX_DAMAGE_DRAW, 0, 0, 0, tie_break]);
        let action = choose_trainer_action(
            &dex,
            &enemy,
            &ghost,
            AiFlags::CHECK_BAD_MOVE,
            0,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(expected), "draw {tie_break}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
    }
}
