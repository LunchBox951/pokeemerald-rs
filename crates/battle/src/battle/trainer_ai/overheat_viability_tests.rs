//! `EFFECT_OVERHEAT` (Overheat, Psycho Boost) under the trainer AI:
//! `AI_CheckBadMove` has no row for it, so only its prologue applies
//! (`data/battle_ai_scripts.s:105`-`:214`), and `AI_CV_Overheat` (`:768`,
//! `:2572`-`:2584`) scores it. It is absent from the `AI_SetupFirstTurn` list.

use super::{
    ai_type_effectiveness, choose_trainer_action, current_hp_percent, ensure_scoreable,
    score_bad_move, score_first_turn_setup, score_viability, MoveScores, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 99;
const INIT_DRAWS: usize = MAX_MON_MOVES;

/// `if_hp_more_than AI_USER, 60` spares 61% and above; 60% is penalised.
const SLOWER_TARGET_PENALISED_HP: u32 = 60;
const SLOWER_TARGET_SPARED_HP: u32 = 61;
/// `if_hp_more_than AI_USER, 80` spares 81% and above; 80% is penalised.
const FASTER_TARGET_PENALISED_HP: u32 = 80;
const FASTER_TARGET_SPARED_HP: u32 = 81;

const BOTH_MOVES: [MoveId; 2] = [MoveId::OVERHEAT, MoveId::PSYCHO_BOOST];

/// Base Speed 70, Grass.
const TREECKO: SpeciesId = SpeciesId(277);
/// Base Speed 40, Water.
const MUDKIP: SpeciesId = SpeciesId(283);
/// Base Speed 60, Normal: neutral to both moves.
const ZIGZAGOON: SpeciesId = SpeciesId::ZIGZAGOON;
/// Fire, so Overheat takes STAB.
const TORCHIC: SpeciesId = SpeciesId::TORCHIC;
/// Rock/Water: Fire is quartered.
const OMANYTE: SpeciesId = SpeciesId::OMANYTE;
/// Psychic: Psychic is halved, and Psycho Boost takes STAB from it.
const RALTS: SpeciesId = SpeciesId::RALTS;
/// Steel/Psychic: Psychic is quartered.
const METANG: SpeciesId = SpeciesId::METANG;
/// Dark: immune to Psychic.
const POOCHYENA: SpeciesId = SpeciesId::POOCHYENA;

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

/// Leaves `pokemon` at the largest HP whose truncated percentage is `percent`
/// (`100 * hp / maxHP`, `src/battle_ai_script_commands.c:737`).
fn at_hp_percent(mut pokemon: BattlePokemon, percent: u32) -> BattlePokemon {
    let max = pokemon.stats().max_hp;
    let hp = (1..=max)
        .rev()
        .find(|hp| PERCENT_SCALE * hp / max == percent)
        .expect("some HP truncates to the percentage");
    pokemon.apply_damage(pokemon.current_hp() - hp);
    assert_eq!(current_hp_percent(&pokemon), percent);
    pokemon
}

fn effectiveness(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> u32 {
    ai_type_effectiveness(&Dex::new(), move_id, user, target)
        .unwrap()
        .expect("the move has a type")
}

/// A user that is outsped, facing a target neither move resists.
fn target_faster(move_id: MoveId) -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (mon(MUDKIP, &[move_id]), mon(TREECKO, &[MoveId::POUND]));
    assert!(user.speed_for_turn_order() < target.speed_for_turn_order());
    assert!(effectiveness(move_id, &user, &target) >= 40);
    (user, target)
}

/// A user that outspeeds its target, facing a target neither move resists.
fn target_slower(move_id: MoveId) -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (mon(TREECKO, &[move_id]), mon(ZIGZAGOON, &[MoveId::POUND]));
    assert!(user.speed_for_turn_order() > target.speed_for_turn_order());
    assert_eq!(effectiveness(move_id, &user, &target), 40);
    (user, target)
}

/// Equal Speed, facing a target neither move resists.
fn speed_tied(move_id: MoveId) -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (mon(TREECKO, &[move_id]), mon(TREECKO, &[MoveId::POUND]));
    assert_eq!(user.speed_for_turn_order(), target.speed_for_turn_order());
    assert!(effectiveness(move_id, &user, &target) >= 40);
    (user, target)
}

/// Scores slot 0 under `AI_CheckViability` after the simulated-damage
/// initialisation draws, feeding `tail` to the branch and requiring it to be
/// consumed exactly. Returns the score and the draws the branch alone spent.
fn viability(
    move_id: MoveId,
    user: &BattlePokemon,
    target: &BattlePokemon,
    tail: &[u16],
) -> (i8, usize) {
    let mut script = vec![0; INIT_DRAWS];
    script.extend_from_slice(tail);
    let mut rng = SequenceRng::new(script);
    let mut scores = MoveScores::initialize(user, &mut rng);
    assert_eq!(rng.draws(), INIT_DRAWS);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        move_id,
        user,
        target,
        crate::pokemon::MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    (scores.values[0], rng.draws() - INIT_DRAWS)
}

#[test]
fn both_moves_carry_the_overheat_effect() {
    let dex = Dex::new();
    for move_id in BOTH_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            MoveEffect::OVERHEAT,
            "{move_id:?}"
        );
    }
}

#[test]
fn a_faster_target_spares_only_a_user_above_eighty_percent() {
    for move_id in BOTH_MOVES {
        let (user, target) = target_faster(move_id);
        for (percent, score) in [
            (FASTER_TARGET_PENALISED_HP, PENALISED_SCORE),
            (FASTER_TARGET_SPARED_HP, UNCHANGED_SCORE),
            (SLOWER_TARGET_SPARED_HP, PENALISED_SCORE),
            (SLOWER_TARGET_PENALISED_HP, PENALISED_SCORE),
            (PERCENT_SCALE, UNCHANGED_SCORE),
            (1, PENALISED_SCORE),
        ] {
            let user = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(move_id, &user, &target, &[]),
                (score, 0),
                "{move_id:?} at {percent}%"
            );
        }
    }
}

#[test]
fn a_target_that_is_not_faster_spares_only_a_user_above_sixty_percent() {
    for move_id in BOTH_MOVES {
        let (user, target) = target_slower(move_id);
        for (percent, score) in [
            (SLOWER_TARGET_PENALISED_HP, PENALISED_SCORE),
            (SLOWER_TARGET_SPARED_HP, UNCHANGED_SCORE),
            (FASTER_TARGET_PENALISED_HP, UNCHANGED_SCORE),
            (FASTER_TARGET_SPARED_HP, UNCHANGED_SCORE),
            (PERCENT_SCALE, UNCHANGED_SCORE),
            (1, PENALISED_SCORE),
        ] {
            let user = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(move_id, &user, &target, &[]),
                (score, 0),
                "{move_id:?} at {percent}%"
            );
        }
    }
}

#[test]
fn a_speed_tie_draws_once_and_takes_the_sixty_percent_cutoff() {
    for move_id in BOTH_MOVES {
        let (user, target) = speed_tied(move_id);
        for (percent, score) in [
            (SLOWER_TARGET_PENALISED_HP, PENALISED_SCORE),
            (SLOWER_TARGET_SPARED_HP, UNCHANGED_SCORE),
            (FASTER_TARGET_PENALISED_HP, UNCHANGED_SCORE),
        ] {
            let user = at_hp_percent(user.clone(), percent);
            for tie_break in [0, 1] {
                assert_eq!(
                    viability(move_id, &user, &target, &[tie_break]),
                    (score, 1),
                    "{move_id:?} at {percent}%, tie-break {tie_break}"
                );
            }
        }
    }
}

#[test]
#[should_panic(expected = "SequenceRng exhausted after 4 draws")]
fn a_speed_tie_runs_out_of_draws_for_its_tie_break() {
    let (user, target) = speed_tied(MoveId::OVERHEAT);
    viability(MoveId::OVERHEAT, &user, &target, &[]);
}

/// The user, target and expected effectiveness class of each resisted pairing.
fn resisted_pairings() -> Vec<(MoveId, BattlePokemon, BattlePokemon, u32)> {
    let pairing = |move_id, user: SpeciesId, target: SpeciesId, class| {
        (
            move_id,
            mon(user, &[move_id]),
            mon(target, &[MoveId::POUND]),
            class,
        )
    };
    vec![
        pairing(MoveId::OVERHEAT, TREECKO, MUDKIP, 20),
        pairing(MoveId::OVERHEAT, TREECKO, OMANYTE, 10),
        pairing(MoveId::OVERHEAT, TORCHIC, MUDKIP, 30),
        pairing(MoveId::OVERHEAT, TORCHIC, OMANYTE, 15),
        pairing(MoveId::PSYCHO_BOOST, TREECKO, RALTS, 20),
        pairing(MoveId::PSYCHO_BOOST, TREECKO, METANG, 10),
        pairing(MoveId::PSYCHO_BOOST, RALTS, RALTS, 30),
        pairing(MoveId::PSYCHO_BOOST, RALTS, METANG, 15),
    ]
}

#[test]
fn a_resisted_move_loses_one_whatever_the_hp_with_no_draw() {
    let outspeeds = |user: &BattlePokemon, target: &BattlePokemon| {
        user.speed_for_turn_order()
            .cmp(&target.speed_for_turn_order())
    };
    let mut orders = Vec::new();
    for (move_id, user, target, class) in resisted_pairings() {
        assert_eq!(effectiveness(move_id, &user, &target), class);
        orders.push(outspeeds(&user, &target));
        for percent in [1, SLOWER_TARGET_PENALISED_HP, FASTER_TARGET_SPARED_HP, 100] {
            let user = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(move_id, &user, &target, &[]),
                (PENALISED_SCORE, 0),
                "{move_id:?} class {class} at {percent}%"
            );
        }
    }
    assert!(orders.iter().any(|order| order.is_gt()), "a slower target");
    assert!(orders.iter().any(|order| order.is_lt()), "a faster target");
}

#[test]
fn a_resisted_move_against_an_equal_speed_target_spends_no_tie_break() {
    let user = mon(MUDKIP, &[MoveId::OVERHEAT]);
    let target = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(user.speed_for_turn_order(), target.speed_for_turn_order());
    assert_eq!(effectiveness(MoveId::OVERHEAT, &user, &target), 20);
    assert_eq!(
        viability(MoveId::OVERHEAT, &user, &target, &[]),
        (PENALISED_SCORE, 0)
    );
}

#[test]
fn an_immune_target_is_not_a_resisted_class() {
    let user = mon(TREECKO, &[MoveId::PSYCHO_BOOST]);
    let target = mon(POOCHYENA, &[MoveId::POUND]);
    assert_eq!(effectiveness(MoveId::PSYCHO_BOOST, &user, &target), 0);
    assert!(user.speed_for_turn_order() > target.speed_for_turn_order());
    for (percent, score) in [
        (SLOWER_TARGET_PENALISED_HP, PENALISED_SCORE),
        (SLOWER_TARGET_SPARED_HP, UNCHANGED_SCORE),
    ] {
        let user = at_hp_percent(user.clone(), percent);
        assert_eq!(
            viability(MoveId::PSYCHO_BOOST, &user, &target, &[]),
            (score, 0),
            "at {percent}%"
        );
    }
}

#[test]
fn the_targets_hp_does_not_change_the_score() {
    for move_id in BOTH_MOVES {
        let (user, target) = target_slower(move_id);
        let target = at_hp_percent(target, 1);
        assert_eq!(
            viability(move_id, &user, &target, &[]),
            (UNCHANGED_SCORE, 0),
            "{move_id:?}"
        );
    }
}

#[test]
fn check_bad_move_skips_the_immunity_penalty_for_an_unranked_power() {
    // `get_how_powerful_move_is` answers `MOVE_POWER_OTHER` for an ignored
    // effect, which jumps past the type-immunity checks (`:55`-`:56`).
    let dex = Dex::new();
    let user = at_hp_percent(mon(TREECKO, &BOTH_MOVES), 1);
    let target = mon(POOCHYENA, &[MoveId::POUND]);
    assert_eq!(effectiveness(MoveId::PSYCHO_BOOST, &user, &target), 0);
    for move_id in BOTH_MOVES {
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_bad_move(&dex, &mut scores, 0, move_id, &user, &target).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], UNCHANGED_SCORE, "{move_id:?}");
    }
}

#[test]
fn setup_first_turn_leaves_overheat_alone_without_a_draw() {
    let dex = Dex::new();
    for move_id in BOTH_MOVES {
        let user = mon(TREECKO, &[move_id]);
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_first_turn_setup(&dex, &mut scores, 0, move_id, 0, &mut rng).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], UNCHANGED_SCORE, "{move_id:?}");
    }
}

#[test]
fn every_scoring_flag_combination_admits_both_moves() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    for move_id in BOTH_MOVES {
        for mask in 0_u8..16 {
            let flags = scripts
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .fold(AiFlags::NONE, |all, (_, script)| all.union(*script));
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} mask {mask:#06b}"
            );
        }
    }
}

#[test]
fn the_chooser_spends_only_initialisation_and_the_tie_break() {
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    let player = mon(ZIGZAGOON, &[MoveId::POUND]);
    let choose = |enemy: &BattlePokemon, tie_break: u16| {
        let script = [0; INIT_DRAWS].into_iter().chain([tie_break]);
        let mut rng = SequenceRng::new(script);
        let action = choose_trainer_action(
            &Dex::new(),
            enemy,
            &player,
            flags,
            1,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        );
        rng.assert_exhausted();
        (action, rng.draws())
    };

    // Above 60% HP and not outsped Overheat ties Pound at 100, so the single
    // tie-break draw picks between them.
    let healthy = mon(TREECKO, &[MoveId::OVERHEAT, MoveId::POUND]);
    assert_eq!(
        choose(&healthy, 0),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 1)
    );
    assert_eq!(
        choose(&healthy, 1),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
    );

    // At 60% it loses one, so Pound wins whatever the tie-break says.
    let wounded = at_hp_percent(healthy, SLOWER_TARGET_PENALISED_HP);
    for tie_break in [0, 1] {
        assert_eq!(
            choose(&wounded, tie_break),
            (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1),
            "tie-break {tie_break}"
        );
    }
}
