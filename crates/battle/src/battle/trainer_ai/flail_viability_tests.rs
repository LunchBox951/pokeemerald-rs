//! `EFFECT_FLAIL` (Flail, Reversal) under the trainer AI: `AI_CBM_HighRiskForDamage`
//! (`data/battle_ai_scripts.s:160`, `:368`-`:376`) and `AI_CV_Flail` (`:720`,
//! `:1817`-`:1838`). Its power of 1 keeps it out of the simulated-damage reads
//! of `AI_TryToFaint`, and it is absent from the `AI_SetupFirstTurn` list.

use super::{
    choose_trainer_action, current_hp_percent, ensure_scoreable, score_bad_move,
    score_first_turn_setup, score_try_to_faint, score_viability, MoveScores, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 99;
const ONE_BONUS_SCORE: i8 = 101;
const TWO_BONUS_SCORE: i8 = 102;
const MINUS_10: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

/// `if_random_less_than 100` ends the script below 100; 100 is the first +1.
const ROLL_BELOW_THRESHOLD: u16 = 99;
const ROLL_AT_THRESHOLD: u16 = 100;
const LOW_BYTE_MAX: u16 = 255;
/// `if_random_less_than 80` ends the script below 80 (the x4 bonus roll).
const QUADRUPLE_BELOW_THRESHOLD: u16 = 79;
const QUADRUPLE_AT_THRESHOLD: u16 = 80;
/// A raw draw's high byte never reaches `Random() % 256`.
const HIGH_BYTE: u16 = 0x0100;

const EVEN_DRAW: u16 = 0;
const ODD_DRAW: u16 = 1;

/// The HP percentages either side of each `AI_CV_Flail` cutoff.
const NOT_FASTER_PENALTY_ABOVE: u32 = 34;
const NOT_FASTER_PENALTY_CUTOFF: u32 = 33;
const NOT_FASTER_NEUTRAL_FLOOR: u32 = 21;
const NOT_FASTER_ROLL_CEILING: u32 = 20;
const NOT_FASTER_ROLL_FLOOR: u32 = 8;
const NOT_FASTER_BONUS_CEILING: u32 = 7;
const FASTER_PENALTY_ABOVE: u32 = 61;
const FASTER_PENALTY_CUTOFF: u32 = 60;
const FASTER_NEUTRAL_FLOOR: u32 = 41;
const FASTER_ROLL_CEILING: u32 = 40;

const FLAIL_MOVES: [MoveId; 2] = [MoveId::FLAIL, MoveId::REVERSAL];

/// Base Speed 70.
const TREECKO: SpeciesId = SpeciesId(277);
/// Base Speed 40.
const MUDKIP: SpeciesId = SpeciesId(283);
const GASTLY: SpeciesId = SpeciesId(92);
const SHEDINJA: SpeciesId = SpeciesId(303);
/// Rock/Steel: Fighting is quadrupled.
const ARON: SpeciesId = SpeciesId::ARON;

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

fn target_faster(move_id: MoveId) -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (mon(MUDKIP, &[move_id]), mon(TREECKO, &[MoveId::POUND]));
    assert!(user.speed_for_turn_order() < target.speed_for_turn_order());
    (user, target)
}

fn target_slower(move_id: MoveId) -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (mon(TREECKO, &[move_id]), mon(MUDKIP, &[MoveId::POUND]));
    assert!(user.speed_for_turn_order() > target.speed_for_turn_order());
    (user, target)
}

fn speed_tied(move_id: MoveId) -> (BattlePokemon, BattlePokemon) {
    let (user, target) = (mon(TREECKO, &[move_id]), mon(TREECKO, &[MoveId::POUND]));
    assert_eq!(user.speed_for_turn_order(), target.speed_for_turn_order());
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

/// One `if_random_less_than 100` roll over every boundary draw.
fn assert_single_roll(
    move_id: MoveId,
    user: &BattlePokemon,
    target: &BattlePokemon,
    prefix: &[u16],
    below: i8,
    at_or_above: i8,
    label: &str,
) {
    let spent = prefix.len() + 1;
    for roll in [
        0,
        ROLL_BELOW_THRESHOLD,
        HIGH_BYTE | ROLL_BELOW_THRESHOLD,
        HIGH_BYTE,
    ] {
        let tail = [prefix, &[roll]].concat();
        assert_eq!(
            viability(move_id, user, target, &tail),
            (below, spent),
            "{label}: roll {roll:#x}"
        );
    }
    for roll in [
        ROLL_AT_THRESHOLD,
        LOW_BYTE_MAX,
        HIGH_BYTE | ROLL_AT_THRESHOLD,
    ] {
        let tail = [prefix, &[roll]].concat();
        assert_eq!(
            viability(move_id, user, target, &tail),
            (at_or_above, spent),
            "{label}: roll {roll:#x}"
        );
    }
}

#[test]
fn both_moves_carry_the_flail_effect() {
    let dex = Dex::new();
    for move_id in FLAIL_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            MoveEffect::FLAIL,
            "{move_id:?}"
        );
    }
}

#[test]
fn a_user_above_a_third_of_its_hp_loses_one_when_not_outsped_with_no_draw() {
    for move_id in FLAIL_MOVES {
        let (user, target) = target_slower(move_id);
        for percent in [PERCENT_SCALE, NOT_FASTER_PENALTY_ABOVE] {
            let user = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(move_id, &user, &target, &[]),
                (PENALISED_SCORE, 0),
                "{move_id:?} at {percent}%"
            );
        }
    }
}

#[test]
fn between_a_fifth_and_a_third_of_its_hp_the_script_ends_with_no_draw() {
    for move_id in FLAIL_MOVES {
        let (user, target) = target_slower(move_id);
        for percent in [NOT_FASTER_PENALTY_CUTOFF, 25, NOT_FASTER_NEUTRAL_FLOOR] {
            let user = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(move_id, &user, &target, &[]),
                (UNCHANGED_SCORE, 0),
                "{move_id:?} at {percent}%"
            );
        }
    }
}

#[test]
fn from_eight_to_twenty_percent_only_the_roll_decides() {
    for move_id in FLAIL_MOVES {
        let (user, target) = target_slower(move_id);
        for percent in [NOT_FASTER_ROLL_CEILING, 12, NOT_FASTER_ROLL_FLOOR] {
            let user = at_hp_percent(user.clone(), percent);
            assert_single_roll(
                move_id,
                &user,
                &target,
                &[],
                UNCHANGED_SCORE,
                ONE_BONUS_SCORE,
                &format!("{move_id:?} at {percent}%"),
            );
        }
    }
}

#[test]
fn below_eight_percent_the_user_gains_one_before_the_roll() {
    for move_id in FLAIL_MOVES {
        let (user, target) = target_slower(move_id);
        for percent in [NOT_FASTER_BONUS_CEILING, 1] {
            let user = at_hp_percent(user.clone(), percent);
            assert_single_roll(
                move_id,
                &user,
                &target,
                &[],
                ONE_BONUS_SCORE,
                TWO_BONUS_SCORE,
                &format!("{move_id:?} at {percent}%"),
            );
        }
    }
}

#[test]
fn a_faster_target_uses_the_sixty_and_forty_cutoffs() {
    for move_id in FLAIL_MOVES {
        let (user, target) = target_faster(move_id);
        for percent in [PERCENT_SCALE, FASTER_PENALTY_ABOVE] {
            let user = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(move_id, &user, &target, &[]),
                (PENALISED_SCORE, 0),
                "{move_id:?} at {percent}%"
            );
        }
        for percent in [FASTER_PENALTY_CUTOFF, 50, FASTER_NEUTRAL_FLOOR] {
            let user = at_hp_percent(user.clone(), percent);
            assert_eq!(
                viability(move_id, &user, &target, &[]),
                (UNCHANGED_SCORE, 0),
                "{move_id:?} at {percent}%"
            );
        }
    }
}

#[test]
fn a_faster_target_never_adds_the_near_faint_bonus() {
    for move_id in FLAIL_MOVES {
        let (user, target) = target_faster(move_id);
        for percent in [
            FASTER_ROLL_CEILING,
            NOT_FASTER_ROLL_CEILING,
            NOT_FASTER_BONUS_CEILING,
            1,
        ] {
            let user = at_hp_percent(user.clone(), percent);
            assert_single_roll(
                move_id,
                &user,
                &target,
                &[],
                UNCHANGED_SCORE,
                ONE_BONUS_SCORE,
                &format!("{move_id:?} at {percent}%"),
            );
        }
    }
}

#[test]
fn a_speed_tie_draws_once_and_takes_the_not_faster_cutoffs() {
    for move_id in FLAIL_MOVES {
        let (user, target) = speed_tied(move_id);
        for tie_break in [EVEN_DRAW, ODD_DRAW, LOW_BYTE_MAX] {
            // 25% would roll against a faster target (at most 40%) but ends
            // against any other, so the tie takes the not-faster table.
            let middling = at_hp_percent(user.clone(), 25);
            assert_eq!(
                viability(move_id, &middling, &target, &[tie_break]),
                (UNCHANGED_SCORE, 1),
                "{move_id:?}: tie draw {tie_break}"
            );
            let healthy = at_hp_percent(user.clone(), NOT_FASTER_PENALTY_ABOVE);
            assert_eq!(
                viability(move_id, &healthy, &target, &[tie_break]),
                (PENALISED_SCORE, 1),
                "{move_id:?}: tie draw {tie_break}"
            );
            let critical = at_hp_percent(user.clone(), NOT_FASTER_BONUS_CEILING);
            assert_eq!(
                viability(move_id, &critical, &target, &[tie_break, ROLL_AT_THRESHOLD]),
                (TWO_BONUS_SCORE, 2),
                "{move_id:?}: tie draw {tie_break}"
            );
        }
    }
}

#[test]
#[should_panic(expected = "SequenceRng exhausted after 4 draws")]
fn the_roll_band_runs_out_of_draws() {
    let (user, target) = target_slower(MoveId::FLAIL);
    let user = at_hp_percent(user, NOT_FASTER_ROLL_CEILING);
    viability(MoveId::FLAIL, &user, &target, &[]);
}

#[test]
#[should_panic(expected = "SequenceRng exhausted after 4 draws")]
fn a_speed_tie_runs_out_of_draws_for_its_tie_break() {
    let (user, target) = speed_tied(MoveId::REVERSAL);
    viability(MoveId::REVERSAL, &user, &target, &[]);
}

#[test]
fn check_bad_move_scores_a_chart_immune_target_once_at_minus_ten() {
    let dex = Dex::new();
    let score = |move_id: MoveId, target: &BattlePokemon| {
        let user = mon(TREECKO, &[move_id]);
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_bad_move(&dex, &mut scores, 0, move_id, &user, target, false).unwrap();
        rng.assert_exhausted();
        scores.values[0]
    };
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    let shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    let mudkip = mon(MUDKIP, &[MoveId::POUND]);
    for move_id in FLAIL_MOVES {
        assert_eq!(score(move_id, &gastly), MINUS_10, "{move_id:?} vs Gastly");
        assert_eq!(
            score(move_id, &shedinja),
            MINUS_10,
            "{move_id:?} vs Shedinja"
        );
    }
    assert_eq!(score(MoveId::FLAIL, &mudkip), UNCHANGED_SCORE);
    assert_eq!(score(MoveId::REVERSAL, &mudkip), UNCHANGED_SCORE);
}

fn try_to_faint(
    move_id: MoveId,
    user: &BattlePokemon,
    target: &BattlePokemon,
    tail: &[u16],
) -> (i8, usize) {
    let mut script = vec![0; INIT_DRAWS];
    script.extend_from_slice(tail);
    let mut rng = SequenceRng::new(script);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_try_to_faint(&Dex::new(), &mut scores, 0, move_id, user, target, &mut rng).unwrap();
    rng.assert_exhausted();
    (scores.values[0], rng.draws() - INIT_DRAWS)
}

#[test]
fn try_to_faint_never_simulates_flail_damage() {
    // `Cmd_if_can_faint` returns at once for a move of power below 2
    // (`src/battle_ai_script_commands.c:1745`-`:1749`), so a target at 1 HP
    // earns no finisher bonus, whatever HP-scaled power execution would use.
    let mut target = mon(MUDKIP, &[MoveId::POUND]);
    target.apply_damage(target.current_hp() - 1);
    let mut user = mon(TREECKO, &[MoveId::FLAIL]);
    user.apply_damage(user.current_hp() - 1);
    for move_id in FLAIL_MOVES {
        assert_eq!(
            try_to_faint(move_id, &user, &target, &[]),
            (UNCHANGED_SCORE, 0),
            "{move_id:?}"
        );
    }
}

#[test]
fn flail_is_never_the_weaker_move_and_adds_no_power_for_the_others() {
    // `get_how_powerful_move_is` answers `MOVE_POWER_OTHER` for a power-1
    // move (`:1185`-`:1186`), and treats its slot as 0 damage in another
    // move's comparison (`:1196`-`:1217`).
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let user = mon(TREECKO, &[MoveId::FLAIL, MoveId::POUND]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    for (slot, move_id) in [(0, MoveId::FLAIL), (1, MoveId::POUND)] {
        score_try_to_faint(
            &Dex::new(),
            &mut scores,
            slot,
            move_id,
            &user,
            &target,
            &mut rng,
        )
        .unwrap();
    }
    assert_eq!(scores.values[..2], [UNCHANGED_SCORE, UNCHANGED_SCORE]);
    rng.assert_exhausted();
}

#[test]
fn a_quadruple_effective_reversal_rolls_for_the_double_super_effective_bonus() {
    let user = mon(TREECKO, &[MoveId::REVERSAL]);
    let target = mon(ARON, &[MoveId::POUND]);
    for roll in [
        0,
        QUADRUPLE_BELOW_THRESHOLD,
        HIGH_BYTE | QUADRUPLE_BELOW_THRESHOLD,
    ] {
        assert_eq!(
            try_to_faint(MoveId::REVERSAL, &user, &target, &[roll]),
            (UNCHANGED_SCORE, 1),
            "roll {roll:#x}"
        );
    }
    for roll in [
        QUADRUPLE_AT_THRESHOLD,
        LOW_BYTE_MAX,
        HIGH_BYTE | QUADRUPLE_AT_THRESHOLD,
    ] {
        assert_eq!(
            try_to_faint(MoveId::REVERSAL, &user, &target, &[roll]),
            (102, 1),
            "roll {roll:#x}"
        );
    }
    // A neutral target spends no draw.
    let neutral = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(
        try_to_faint(MoveId::REVERSAL, &user, &neutral, &[]),
        (UNCHANGED_SCORE, 0)
    );
}

#[test]
fn setup_first_turn_leaves_flail_alone_without_a_draw() {
    let dex = Dex::new();
    for move_id in FLAIL_MOVES {
        let user = mon(TREECKO, &[move_id]);
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_first_turn_setup(&dex, &mut scores, 0, move_id, 0, &mut rng).unwrap();
        rng.assert_exhausted();
        assert_eq!(scores.values[0], UNCHANGED_SCORE, "{move_id:?}");
    }
}

#[test]
fn every_scoring_flag_combination_admits_flail_and_reversal() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    for move_id in FLAIL_MOVES {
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
fn admitting_flail_leaves_sonic_boom_check_bad_move_only() {
    let dex = Dex::new();
    assert_eq!(
        ensure_scoreable(
            &dex,
            MoveId::SONIC_BOOM,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY)
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::SONIC_BOOM)),
    );
}

#[test]
fn the_chooser_spends_the_viability_draws_between_initialisation_and_the_tie_break() {
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    let player = mon(MUDKIP, &[MoveId::POUND]);
    let choose = |enemy: &BattlePokemon, rolls: &[u16], tie_break: u16| {
        let script = [0, 0, 0, 0]
            .into_iter()
            .chain(rolls.iter().copied())
            .chain([tie_break]);
        let mut rng = SequenceRng::new(script);
        let action = choose_trainer_action(
            &Dex::new(),
            enemy,
            &player,
            flags,
            1,
            crate::pokemon::MOVE_NONE,
            false,
            &mut rng,
        );
        rng.assert_exhausted();
        (action, rng.draws())
    };

    // At full HP and not outsped Flail loses one without a draw, so Pound
    // wins whatever the tie-break says.
    let healthy = mon(TREECKO, &[MoveId::FLAIL, MoveId::POUND]);
    assert_eq!(
        choose(&healthy, &[], 0),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 1)
    );

    // At 20% the roll is Flail's only draw: below 100 it ties Pound and the
    // tie-break picks, from 100 it wins outright.
    let wounded = at_hp_percent(
        mon(TREECKO, &[MoveId::FLAIL, MoveId::POUND]),
        NOT_FASTER_ROLL_CEILING,
    );
    assert_eq!(
        choose(&wounded, &[ROLL_BELOW_THRESHOLD], 1),
        (Ok(EnemyAction::Move(1)), INIT_DRAWS + 2)
    );
    assert_eq!(
        choose(&wounded, &[ROLL_BELOW_THRESHOLD], 0),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 2)
    );
    assert_eq!(
        choose(&wounded, &[ROLL_AT_THRESHOLD], 1),
        (Ok(EnemyAction::Move(0)), INIT_DRAWS + 2)
    );
}
