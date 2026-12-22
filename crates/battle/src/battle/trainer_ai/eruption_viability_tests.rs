//! `AI_CV_Eruption` (`data/battle_ai_scripts.s:761`, `:2492`-`:2504`), shared
//! by Eruption and Water Spout. `AI_CheckBadMove` has no row for the effect and
//! `AI_SetupFirstTurn` does not list it.
//!
//! The speed query runs only for a move that is not resisted, and a tie spends
//! its draw there. Base Speeds: Mudkip 40, Pidgey 56, Treecko 70, Meowth 90.

use super::{
    ai_type_effectiveness, choose_trainer_action, current_hp_percent, ensure_scoreable,
    is_ignored_powerful_move_effect, score_bad_move, score_first_turn_setup, score_viability,
    MoveScores, AI_EFFECTIVENESS_HALF, AI_EFFECTIVENESS_HALF_WITH_STAB, AI_EFFECTIVENESS_QUARTER,
    AI_EFFECTIVENESS_QUARTER_WITH_STAB, PERCENT_SCALE,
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

/// `if_hp_more_than AI_TARGET, 50` (target not faster) and `, 70` (target faster).
const NOT_FASTER_PENALISED_HP: u32 = 50;
const NOT_FASTER_SPARED_HP: u32 = 51;
const FASTER_PENALISED_HP: u32 = 70;
const FASTER_SPARED_HP: u32 = 71;

const TREECKO: SpeciesId = SpeciesId(277);
const TORCHIC: SpeciesId = SpeciesId(280);
const MUDKIP: SpeciesId = SpeciesId(283);
const LOTAD: SpeciesId = SpeciesId(295);
const PIDGEY: SpeciesId = SpeciesId(16);
const MEOWTH: SpeciesId = SpeciesId(52);
const OMANYTE: SpeciesId = SpeciesId(138);

const BOTH_MOVES: [MoveId; 2] = [MoveId::ERUPTION, MoveId::WATER_SPOUT];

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

fn viability(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> (i8, usize) {
    let mut rng = SequenceRng::new([0; INIT_DRAWS + 1]);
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
    (scores.values[0], rng.draws() - INIT_DRAWS)
}

fn drawless_viability(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let (score, draws) = viability(move_id, user, target);
    assert_eq!(draws, 0);
    score
}

fn faster_target() -> (BattlePokemon, BattlePokemon) {
    let user = mon(PIDGEY, &BOTH_MOVES);
    let target = mon(MEOWTH, &[MoveId::POUND]);
    assert!(user.speed_for_turn_order() < target.speed_for_turn_order());
    (user, target)
}

fn slower_target() -> (BattlePokemon, BattlePokemon) {
    let user = mon(TREECKO, &BOTH_MOVES);
    let target = mon(PIDGEY, &[MoveId::POUND]);
    assert!(user.speed_for_turn_order() > target.speed_for_turn_order());
    (user, target)
}

#[test]
fn both_moves_carry_the_eruption_effect() {
    for move_id in BOTH_MOVES {
        assert_eq!(
            Dex::new().move_data(move_id).unwrap().effect,
            MoveEffect::ERUPTION
        );
    }
}

#[test]
fn a_faster_target_spares_only_hp_above_seventy_percent_with_no_draw() {
    let (user, target) = faster_target();
    for move_id in BOTH_MOVES {
        for (hp, expected) in [
            (FASTER_PENALISED_HP, PENALISED_SCORE),
            (FASTER_SPARED_HP, UNCHANGED_SCORE),
            (NOT_FASTER_PENALISED_HP, PENALISED_SCORE),
            (NOT_FASTER_SPARED_HP, PENALISED_SCORE),
        ] {
            let wounded = at_hp_percent(target.clone(), hp);
            assert_eq!(
                drawless_viability(move_id, &user, &wounded),
                expected,
                "{move_id:?} at {hp}%"
            );
        }
        assert_eq!(drawless_viability(move_id, &user, &target), UNCHANGED_SCORE);
    }
}

#[test]
fn a_slower_target_spares_only_hp_above_fifty_percent_with_no_draw() {
    let (user, target) = slower_target();
    for move_id in BOTH_MOVES {
        for (hp, expected) in [
            (NOT_FASTER_PENALISED_HP, PENALISED_SCORE),
            (NOT_FASTER_SPARED_HP, UNCHANGED_SCORE),
            (FASTER_PENALISED_HP, UNCHANGED_SCORE),
            (FASTER_SPARED_HP, UNCHANGED_SCORE),
        ] {
            let wounded = at_hp_percent(target.clone(), hp);
            assert_eq!(
                drawless_viability(move_id, &user, &wounded),
                expected,
                "{move_id:?} at {hp}%"
            );
        }
        assert_eq!(drawless_viability(move_id, &user, &target), UNCHANGED_SCORE);
    }
}

#[test]
fn a_target_at_one_hp_is_penalised_on_both_speed_orders() {
    for (user, mut target) in [faster_target(), slower_target()] {
        target.apply_damage(target.current_hp() - 1);
        for move_id in BOTH_MOVES {
            assert_eq!(drawless_viability(move_id, &user, &target), PENALISED_SCORE);
        }
    }
}

#[test]
fn the_users_own_hp_does_not_change_the_score() {
    for (user, target) in [faster_target(), slower_target()] {
        for target_hp in [
            NOT_FASTER_PENALISED_HP,
            NOT_FASTER_SPARED_HP,
            FASTER_PENALISED_HP,
            FASTER_SPARED_HP,
        ] {
            let target = at_hp_percent(target.clone(), target_hp);
            for move_id in BOTH_MOVES {
                let healthy = drawless_viability(move_id, &user, &target);
                for user_hp in [1, 33, 50, 71, 99] {
                    let user = at_hp_percent(user.clone(), user_hp);
                    assert_eq!(
                        drawless_viability(move_id, &user, &target),
                        healthy,
                        "{move_id:?}, user {user_hp}%, target {target_hp}%"
                    );
                }
            }
        }
    }
}

#[test]
fn a_super_effective_hit_follows_the_same_thresholds() {
    // Mudkip (Speed 40) is outsped by Treecko (70), and Fire is super effective on Grass.
    let user = mon(MUDKIP, &[MoveId::ERUPTION]);
    let target = mon(TREECKO, &[MoveId::POUND]);
    assert!(user.speed_for_turn_order() < target.speed_for_turn_order());
    for (hp, expected) in [
        (FASTER_PENALISED_HP, PENALISED_SCORE),
        (FASTER_SPARED_HP, UNCHANGED_SCORE),
    ] {
        let wounded = at_hp_percent(target.clone(), hp);
        assert_eq!(
            drawless_viability(MoveId::ERUPTION, &user, &wounded),
            expected
        );
    }
}

#[test]
fn a_resisted_move_loses_a_point_at_any_hp_without_a_speed_query() {
    // Each pair is the same species, so the Speeds tie: a speed query would draw.
    let resisted = [
        (
            MoveId::ERUPTION,
            TORCHIC,
            TORCHIC,
            AI_EFFECTIVENESS_HALF_WITH_STAB,
        ),
        (MoveId::WATER_SPOUT, TREECKO, TREECKO, AI_EFFECTIVENESS_HALF),
        (
            MoveId::WATER_SPOUT,
            MUDKIP,
            MUDKIP,
            AI_EFFECTIVENESS_HALF_WITH_STAB,
        ),
        // Different Speeds: the slower and the faster order both stop at the resistance.
        (MoveId::ERUPTION, TREECKO, MUDKIP, AI_EFFECTIVENESS_HALF),
        (MoveId::ERUPTION, MUDKIP, TORCHIC, AI_EFFECTIVENESS_HALF),
        (MoveId::ERUPTION, TREECKO, OMANYTE, AI_EFFECTIVENESS_QUARTER),
        (
            MoveId::ERUPTION,
            TORCHIC,
            OMANYTE,
            AI_EFFECTIVENESS_QUARTER_WITH_STAB,
        ),
        (
            MoveId::WATER_SPOUT,
            TREECKO,
            LOTAD,
            AI_EFFECTIVENESS_QUARTER,
        ),
        (
            MoveId::WATER_SPOUT,
            MUDKIP,
            LOTAD,
            AI_EFFECTIVENESS_QUARTER_WITH_STAB,
        ),
    ];
    for (move_id, user_species, target_species, class) in resisted {
        let user = mon(user_species, &[move_id]);
        let target = mon(target_species, &[MoveId::POUND]);
        assert_eq!(
            ai_type_effectiveness(&Dex::new(), move_id, &user, &target).unwrap(),
            Some(class)
        );
        for hp in [1, NOT_FASTER_SPARED_HP, FASTER_SPARED_HP, PERCENT_SCALE] {
            let target = if hp == PERCENT_SCALE {
                target.clone()
            } else {
                at_hp_percent(target.clone(), hp)
            };
            assert_eq!(
                drawless_viability(move_id, &user, &target),
                PENALISED_SCORE,
                "{move_id:?} {user_species:?} on {target_species:?} at {hp}%"
            );
        }
    }
}

#[test]
fn a_speed_tie_spends_one_draw_and_counts_as_a_target_that_is_not_faster() {
    let user = mon(MEOWTH, &BOTH_MOVES);
    let target = mon(MEOWTH, &[MoveId::POUND]);
    assert_eq!(user.speed_for_turn_order(), target.speed_for_turn_order());
    for move_id in BOTH_MOVES {
        // 51% is spared by the not-faster cutoff and penalised by the faster one.
        let spared = at_hp_percent(target.clone(), NOT_FASTER_SPARED_HP);
        assert_eq!(
            viability(move_id, &user, &spared),
            (UNCHANGED_SCORE, 1),
            "{move_id:?}"
        );
        let penalised = at_hp_percent(target.clone(), NOT_FASTER_PENALISED_HP);
        assert_eq!(viability(move_id, &user, &penalised), (PENALISED_SCORE, 1));
    }
}

#[test]
fn the_tie_draw_value_does_not_change_the_score() {
    let user = mon(MEOWTH, &[MoveId::WATER_SPOUT]);
    let target = at_hp_percent(mon(MEOWTH, &[MoveId::POUND]), NOT_FASTER_SPARED_HP);
    for draw in [0, 1, 2, 3] {
        let mut rng = SequenceRng::new([0, 0, 0, 0, draw]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_viability(
            &Dex::new(),
            &mut scores,
            0,
            MoveId::WATER_SPOUT,
            &user,
            &target,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], UNCHANGED_SCORE, "draw {draw}");
    }
}

#[test]
fn check_bad_move_adds_nothing_for_a_neutral_target() {
    let (user, target) = faster_target();
    for move_id in BOTH_MOVES {
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_bad_move(&Dex::new(), &mut scores, 0, move_id, &user, &target).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], UNCHANGED_SCORE);
    }
}

#[test]
fn setup_first_turn_leaves_the_moves_alone_without_a_draw() {
    let user = mon(TREECKO, &BOTH_MOVES);
    for move_id in BOTH_MOVES {
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_first_turn_setup(&Dex::new(), &mut scores, 0, move_id, 0, &mut rng).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], UNCHANGED_SCORE);
    }
}

#[test]
fn the_effect_stays_on_the_ignored_powerful_list() {
    assert!(is_ignored_powerful_move_effect(MoveEffect::ERUPTION));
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
        assert_eq!(ensure_scoreable(&dex, move_id, AiFlags::NONE), Ok(()));
        for mask in 1_u8..16 {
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
fn the_chooser_drops_a_penalised_move_below_a_plain_hit() {
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    let enemy = mon(TREECKO, &[MoveId::WATER_SPOUT, MoveId::POUND]);
    let choose = |player: &BattlePokemon, tie_break: u16| {
        let mut rng = SequenceRng::new([0, 0, 0, 0, tie_break]);
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            player,
            flags,
            1,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        );
        rng.assert_exhausted();
        (action, rng.draws())
    };

    // Pidgey is slower than Treecko, so 51% spares the move and the tie-break decides.
    let spared = at_hp_percent(mon(PIDGEY, &[MoveId::POUND]), NOT_FASTER_SPARED_HP);
    assert_eq!(
        choose(&spared, 0),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 1)
    );
    assert_eq!(
        choose(&spared, 1),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
    );

    let wounded = at_hp_percent(mon(PIDGEY, &[MoveId::POUND]), NOT_FASTER_PENALISED_HP);
    for tie_break in [0, 1] {
        assert_eq!(
            choose(&wounded, tie_break),
            (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
        );
    }
}
