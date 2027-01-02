//! `EFFECT_LEVEL_DAMAGE` (Seismic Toss, Night Shade) scoring. Upstream routes it
//! to `AI_CBM_HighRiskForDamage` (`data/battle_ai_scripts.s:154,368-376`); the
//! viability dispatch (`:652-776`) and the first-turn setup list (`:2649-2705`)
//! have no row for it, and its power of 1 keeps it out of `if_can_faint` and the
//! power comparison (`src/battle_ai_script_commands.c:1174-1239,1720-1755`).

use super::{
    ai_wonder_guard_blocks, choose_trainer_action, ensure_scoreable, score_bad_move,
    score_try_to_faint, MoveScores, ENCOURAGE, FIRST_TURN, QUADRUPLE_EFFECTIVENESS_BONUS_THRESHOLD,
    STRONGLY_ENCOURAGE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveId, SpeciesId};

const LEVEL: u8 = 5;
const FULL: i8 = 100;
const MINUS_10: i8 = 90;
/// `PERCENT_SCALE - draw % 16`: a zero draw keeps the full damage roll.
const FULL_DAMAGE_DRAW: u16 = 0;
/// One tie-break draw follows the four simulated-damage draws.
const FLAGLESS_DRAWS: usize = MAX_MON_MOVES + 1;

const SEISMIC_TOSS: MoveId = MoveId::SEISMIC_TOSS;
const NIGHT_SHADE: MoveId = MoveId::NIGHT_SHADE;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
/// Fighting: Seismic Toss and Night Shade's user for the STAB rows.
const MAKUHITA: SpeciesId = SpeciesId(335);
const DUSKULL: SpeciesId = SpeciesId(361);
/// Ghost/Poison, Levitate only.
const GASTLY: SpeciesId = SpeciesId(92);
/// Bug/Ghost, Wonder Guard only.
const SHEDINJA: SpeciesId = SpeciesId(303);
/// Normal, Limber only: Ghost is chart-immune.
const DITTO: SpeciesId = SpeciesId(132);
/// Steel/Rock: Fighting hits for four times, Ghost for half.
const ARON: SpeciesId = SpeciesId(382);
/// Bug/Flying: Fighting hits for a quarter.
const NINJASK: SpeciesId = SpeciesId(302);

const SCORING_SCRIPTS: [AiFlags; 4] = [
    AiFlags::CHECK_BAD_MOVE,
    AiFlags::TRY_TO_FAINT,
    AiFlags::CHECK_VIABILITY,
    AiFlags::SETUP_FIRST_TURN,
];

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

fn at_hp(mut target: BattlePokemon, hp: u32) -> BattlePokemon {
    target.apply_damage(target.current_hp() - hp);
    assert_eq!(target.current_hp(), hp);
    target
}

/// Every non-empty subset of the four scripts, then the flagless trainer.
fn every_flag_combination() -> Vec<AiFlags> {
    let mut combinations = vec![AiFlags::NONE];
    for mask in 1_u8..16 {
        combinations.push(
            SCORING_SCRIPTS
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .fold(AiFlags::NONE, |all, (_, script)| all.union(*script)),
        );
    }
    assert_eq!(combinations.len(), 16);
    combinations
}

/// Runs `AI_CheckBadMove` on slot 0 and returns its score, asserting the row
/// drew nothing beyond the four simulated-damage draws.
fn bad_move_score(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, user, target).unwrap();
    assert_eq!(
        rng.draws(),
        MAX_MON_MOVES,
        "the high-risk row spends no RNG"
    );
    rng.assert_exhausted();
    scores.values[0]
}

fn wonder_guard_blocks(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> bool {
    ai_wonder_guard_blocks(&Dex::new(), move_id, user, target, AbilityId::WONDER_GUARD).unwrap()
}

#[test]
fn both_moves_score_minus_ten_on_a_chart_immune_target() {
    let seismic_user = mon(TREECKO, &[SEISMIC_TOSS]);
    let night_user = mon(TREECKO, &[NIGHT_SHADE]);
    assert_eq!(
        bad_move_score(SEISMIC_TOSS, &seismic_user, &mon(GASTLY, &[MoveId::POUND])),
        MINUS_10
    );
    assert_eq!(
        bad_move_score(NIGHT_SHADE, &night_user, &mon(DITTO, &[MoveId::POUND])),
        MINUS_10
    );
}

#[test]
fn an_ordinary_target_keeps_the_initial_score() {
    let mudkip = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(
        bad_move_score(SEISMIC_TOSS, &mon(TREECKO, &[SEISMIC_TOSS]), &mudkip),
        FULL
    );
    assert_eq!(
        bad_move_score(NIGHT_SHADE, &mon(TREECKO, &[NIGHT_SHADE]), &mudkip),
        FULL
    );
}

/// Shedinja (Bug/Ghost, Wonder Guard): Seismic Toss is chart-immune against the
/// Ghost half and Night Shade is exactly double, the one class that escapes.
#[test]
fn wonder_guard_penalises_seismic_toss_and_spares_an_exactly_double_night_shade() {
    let shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    assert_eq!(shedinja.ability(), AbilityId::WONDER_GUARD);
    assert_eq!(
        bad_move_score(SEISMIC_TOSS, &mon(TREECKO, &[SEISMIC_TOSS]), &shedinja),
        MINUS_10
    );
    assert_eq!(
        bad_move_score(NIGHT_SHADE, &mon(TREECKO, &[NIGHT_SHADE]), &shedinja),
        FULL
    );
}

/// The Wonder Guard comparison is pinned at exactly double across every
/// effectiveness class (`data/battle_ai_scripts.s:372-374`), with the chart's
/// STAB variants folded in as the AI folds them
/// (`src/battle_ai_script_commands.c:1528-1556`).
#[test]
fn the_wonder_guard_comparison_is_exactly_double() {
    let non_stab_user = mon(TREECKO, &[SEISMIC_TOSS, NIGHT_SHADE]);
    let fighting_user = mon(MAKUHITA, &[SEISMIC_TOSS]);
    let ghost_user = mon(DUSKULL, &[NIGHT_SHADE]);
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    let aron = mon(ARON, &[MoveId::POUND]);
    let ninjask = mon(NINJASK, &[MoveId::POUND]);
    let mudkip = mon(MUDKIP, &[MoveId::POUND]);
    let ditto = mon(DITTO, &[MoveId::POUND]);

    // Night Shade: x0, x0.5, x1 and x2 without STAB, x2 with STAB.
    assert!(wonder_guard_blocks(NIGHT_SHADE, &non_stab_user, &ditto));
    assert!(wonder_guard_blocks(NIGHT_SHADE, &non_stab_user, &aron));
    assert!(wonder_guard_blocks(NIGHT_SHADE, &non_stab_user, &mudkip));
    assert!(!wonder_guard_blocks(NIGHT_SHADE, &non_stab_user, &gastly));
    assert!(!wonder_guard_blocks(NIGHT_SHADE, &ghost_user, &gastly));
    // A STAB hit that is neutral or resisted is still not double.
    assert!(wonder_guard_blocks(NIGHT_SHADE, &ghost_user, &mudkip));
    assert!(wonder_guard_blocks(NIGHT_SHADE, &ghost_user, &aron));

    // Seismic Toss: x0.25, x1 and x4 without STAB, x4, x0.25 and x0 with STAB;
    // exactly double without STAB and with STAB are the two classes that escape.
    assert!(wonder_guard_blocks(SEISMIC_TOSS, &non_stab_user, &ninjask));
    assert!(wonder_guard_blocks(SEISMIC_TOSS, &non_stab_user, &mudkip));
    assert!(wonder_guard_blocks(SEISMIC_TOSS, &non_stab_user, &aron));
    assert!(wonder_guard_blocks(SEISMIC_TOSS, &fighting_user, &aron));
    assert!(wonder_guard_blocks(SEISMIC_TOSS, &fighting_user, &ninjask));
    assert!(wonder_guard_blocks(SEISMIC_TOSS, &fighting_user, &gastly));
    assert!(!wonder_guard_blocks(SEISMIC_TOSS, &non_stab_user, &ditto));
    assert!(!wonder_guard_blocks(SEISMIC_TOSS, &fighting_user, &ditto));
}

#[test]
fn the_moves_are_admitted_under_every_flag_combination() {
    let dex = Dex::new();
    for flags in every_flag_combination() {
        for move_id in [SEISMIC_TOSS, NIGHT_SHADE] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?} under {flags:?}"
            );
        }
    }
}

/// Admitting the level-damage effect admits no other fixed-damage effect:
/// Psywave has no audited row and stays refused, Sonic Boom keeps its own row,
/// and Super Fang's row is pinned in its own suite.
#[test]
fn unaudited_fixed_damage_effects_stay_refused_under_every_scoring_flag() {
    let dex = Dex::new();
    for flags in every_flag_combination() {
        if flags == AiFlags::NONE {
            continue;
        }
        assert_eq!(
            ensure_scoreable(&dex, MoveId::PSYWAVE, flags),
            Err(BattleError::UnscoreableMoveEffect(MoveId::PSYWAVE)),
            "Psywave under {flags:?}"
        );
        // Sonic Boom keeps its CHECK_BAD_MOVE-only admission.
        let admitted = flags == AiFlags::CHECK_BAD_MOVE;
        assert_eq!(
            ensure_scoreable(&dex, MoveId::SONIC_BOOM, flags).is_ok(),
            admitted,
            "Sonic Boom under {flags:?}"
        );
    }
}

fn faint_score(move_id: MoveId, user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    score_try_to_faint(&Dex::new(), &mut scores, 0, move_id, user, target, &mut rng).unwrap();
    assert_eq!(
        rng.draws(),
        MAX_MON_MOVES,
        "a non-quadruple target draws nothing"
    );
    rng.assert_exhausted();
    scores.values[0]
}

/// Power 1 never reaches `if_can_faint`'s damage test
/// (`src/battle_ai_script_commands.c:1720-1755`), so a one-HP target earns no
/// bonus even though the user's level would finish it, while an ordinary hit
/// against the same target does.
#[test]
fn a_one_hp_target_earns_no_knockout_bonus() {
    let one_hp = at_hp(mon(MUDKIP, &[MoveId::POUND]), 1);
    for move_id in [SEISMIC_TOSS, NIGHT_SHADE] {
        let user = mon(TREECKO, &[move_id]);
        assert_eq!(faint_score(move_id, &user, &one_hp), FULL, "{move_id:?}");
    }
    let pound_user = mon(TREECKO, &[MoveId::POUND]);
    assert_eq!(
        faint_score(MoveId::POUND, &pound_user, &one_hp),
        FULL + STRONGLY_ENCOURAGE,
        "control: a power-40 hit finishes the same target"
    );
}

/// A power-1 move is `MOVE_POWER_OTHER`, so `AI_TryToFaint` falls through to its
/// ordinary quadruple-effectiveness roll: one draw, at or above 80 for +2.
#[test]
fn a_quadruple_effective_seismic_toss_spends_the_ordinary_roll() {
    let user = mon(TREECKO, &[SEISMIC_TOSS]);
    let aron = mon(ARON, &[MoveId::POUND]);
    for (roll, expected) in [
        (QUADRUPLE_EFFECTIVENESS_BONUS_THRESHOLD - 1, FULL),
        (QUADRUPLE_EFFECTIVENESS_BONUS_THRESHOLD, FULL + ENCOURAGE),
    ] {
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES].into_iter().chain([roll]));
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_try_to_faint(
            &Dex::new(),
            &mut scores,
            0,
            SEISMIC_TOSS,
            &user,
            &aron,
            &mut rng,
        )
        .unwrap();
        assert_eq!(scores.values[0], expected, "roll {roll}");
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
        rng.assert_exhausted();
    }
}

/// A Mudkip target is single-ability, so `CHECK_BAD_MOVE` reads it with no guess;
/// no script adds a draw for the move, leaving the four damage draws and the
/// tie-break.
#[test]
fn the_chooser_spends_exactly_the_flagless_draw_budget_under_every_combination() {
    let dex = Dex::new();
    let player = mon(MUDKIP, &[MoveId::POUND]);
    for flags in every_flag_combination() {
        for move_id in [SEISMIC_TOSS, NIGHT_SHADE] {
            let enemy = mon(TREECKO, &[move_id]);
            let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; FLAGLESS_DRAWS]);
            assert_eq!(
                choose_trainer_action(
                    &dex,
                    &enemy,
                    &player,
                    flags,
                    FIRST_TURN,
                    crate::pokemon::MOVE_NONE,
                    &mut rng
                ),
                Ok(EnemyAction::Move(0)),
                "{move_id:?} under {flags:?}"
            );
            assert_eq!(rng.draws(), FLAGLESS_DRAWS, "{move_id:?} under {flags:?}");
            rng.assert_exhausted();
        }
    }
}

/// The one flag-dependent draw is `AI_TryToFaint`'s quadruple roll, spent only
/// when that script is enabled; `CHECK_BAD_MOVE` is left out because Aron's two
/// abilities are refused by its ability read.
#[test]
fn the_chooser_adds_only_the_try_to_faint_roll_against_a_quadruple_target() {
    let dex = Dex::new();
    let enemy = mon(TREECKO, &[SEISMIC_TOSS]);
    let aron = mon(ARON, &[MoveId::POUND]);
    for flags in every_flag_combination() {
        if flags.contains(AiFlags::CHECK_BAD_MOVE) {
            continue;
        }
        let rolls = flags.contains(AiFlags::TRY_TO_FAINT);
        let expected = FLAGLESS_DRAWS + usize::from(rolls);
        let mut rng = SequenceRng::new([FULL_DAMAGE_DRAW; MAX_MON_MOVES + 2][..expected].to_vec());
        assert_eq!(
            choose_trainer_action(
                &dex,
                &enemy,
                &aron,
                flags,
                FIRST_TURN,
                crate::pokemon::MOVE_NONE,
                &mut rng
            ),
            Ok(EnemyAction::Move(0)),
            "under {flags:?}"
        );
        assert_eq!(rng.draws(), expected, "under {flags:?}");
        rng.assert_exhausted();
    }
}

/// Guards the species ids above: a wrong id would silently change the class a
/// row exercises.
#[test]
fn the_fixture_species_have_the_types_the_rows_assume() {
    use assets::Type;
    let types = |species| mon(species, &[MoveId::POUND]).types();
    assert_eq!(types(MAKUHITA), [Type::Fighting, Type::Fighting]);
    assert_eq!(types(DUSKULL), [Type::Ghost, Type::Ghost]);
    assert_eq!(types(GASTLY), [Type::Ghost, Type::Poison]);
    assert_eq!(types(SHEDINJA), [Type::Bug, Type::Ghost]);
    assert_eq!(types(DITTO), [Type::Normal, Type::Normal]);
    assert_eq!(types(ARON), [Type::Steel, Type::Rock]);
    assert_eq!(types(NINJASK), [Type::Bug, Type::Flying]);
}
