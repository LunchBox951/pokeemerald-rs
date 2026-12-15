//! `AI_CBM_Sleep` (`data/battle_ai_scripts.s:105`, `:216`-`:222`) for the six
//! direct-sleep moves. `AI_CV_Sleep` (`:654`, `:778`-`:787`) reads the
//! target's observed move history through `if_has_move_with_effect AI_TARGET`
//! (`src/battle_ai_script_commands.c:1901`-`:1938`), which the port does not
//! track, so every flag set containing `CHECK_VIABILITY` stays refused.

use super::{choose_trainer_action, ensure_scoreable, score_bad_move, MoveScores, ScoreableEffect};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const PENALISED_SCORE: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;

const SLEEP_MOVES: [MoveId; 6] = [
    MoveId::HYPNOSIS,
    MoveId::SING,
    MoveId::SLEEP_POWDER,
    MoveId::LOVELY_KISS,
    MoveId::SPORE,
    MoveId::GRASS_WHISTLE,
];

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const GASTLY: SpeciesId = SpeciesId(92);
const MR_MIME: SpeciesId = SpeciesId(122);
const SHEDINJA: SpeciesId = SpeciesId(303);
/// Water/Ground: Grass is quadruple-effective.
const SWAMPERT: SpeciesId = SpeciesId(285);
/// Psychic, Insomnia only.
const DROWZEE: SpeciesId = SpeciesId(96);
/// Fighting, Vital Spirit only.
const MANKEY: SpeciesId = SpeciesId(56);
/// Dark, Synchronize only.
const UMBREON: SpeciesId = SpeciesId(197);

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

fn with_status(species: SpeciesId, status: Status1) -> BattlePokemon {
    let mut target = mon(species, &[MoveId::POUND]);
    target.set_status1(status);
    target
}

/// Scores slot 0 under `AI_CheckBadMove` and returns the score; the handler
/// must spend no draw beyond the four simulated-damage ones.
fn bad_move_score(move_id: MoveId, target: &BattlePokemon) -> i8 {
    let user = mon(TREECKO, &[move_id]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, &user, target).unwrap();
    assert_eq!(rng.draws(), INIT_DRAWS, "{move_id:?}: no handler draw");
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn every_direct_sleep_move_classifies_as_the_sleep_row() {
    let dex = Dex::new();
    for move_id in SLEEP_MOVES {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            MoveEffect::SLEEP,
            "{move_id:?}"
        );
    }
    assert_eq!(
        ScoreableEffect::from_raw(MoveEffect::SLEEP),
        Some(ScoreableEffect::Sleep)
    );
}

#[test]
fn a_healthy_target_leaves_the_score_alone() {
    for move_id in SLEEP_MOVES {
        assert_eq!(
            bad_move_score(move_id, &mon(MUDKIP, &[MoveId::POUND])),
            UNCHANGED_SCORE,
            "{move_id:?}"
        );
    }
}

#[test]
fn insomnia_and_vital_spirit_each_score_one_minus_ten() {
    let drowzee = mon(DROWZEE, &[MoveId::POUND]);
    assert_eq!(drowzee.ability(), AbilityId::INSOMNIA);
    let mankey = mon(MANKEY, &[MoveId::POUND]);
    assert_eq!(mankey.ability(), AbilityId::VITAL_SPIRIT);
    for move_id in SLEEP_MOVES {
        assert_eq!(bad_move_score(move_id, &drowzee), PENALISED_SCORE);
        assert_eq!(bad_move_score(move_id, &mankey), PENALISED_SCORE);
        // The ability guard ends the script: a status on top never stacks.
        for species in [DROWZEE, MANKEY] {
            let statused = with_status(species, Status1::Burned);
            assert_eq!(
                bad_move_score(move_id, &statused),
                PENALISED_SCORE,
                "{move_id:?}"
            );
        }
    }
}

#[test]
fn any_primary_status_scores_one_minus_ten() {
    for move_id in SLEEP_MOVES {
        for status in [
            Status1::Paralysed,
            Status1::Poisoned,
            Status1::Burned,
            Status1::BadPoisoned { counter: 0 },
            Status1::BadPoisoned { counter: 3 },
            Status1::Frozen,
            Status1::Asleep { turns: 2 },
        ] {
            assert_eq!(
                bad_move_score(move_id, &with_status(MUDKIP, status)),
                PENALISED_SCORE,
                "{move_id:?} vs {status:?}"
            );
        }
    }
}

#[test]
fn the_handler_has_no_type_immunity_guard() {
    // Upstream's sleep row, unlike Paralyze's, never reads type effectiveness
    // (`AI_CBM_Sleep` vs `AI_CBM_Paralyze`, `data/battle_ai_scripts.s:216-222`,
    // `:397-403`), and the prologue skips its chart check for power-0 moves.
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(bad_move_score(MoveId::SING, &gastly), UNCHANGED_SCORE);
    assert_eq!(bad_move_score(MoveId::SPORE, &gastly), UNCHANGED_SCORE);
    let umbreon = mon(UMBREON, &[MoveId::POUND]);
    assert_eq!(bad_move_score(MoveId::HYPNOSIS, &umbreon), UNCHANGED_SCORE);
    let shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    assert_eq!(
        bad_move_score(MoveId::SLEEP_POWDER, &shedinja),
        UNCHANGED_SCORE
    );
}

#[test]
fn soundproof_ends_the_prologue_for_the_two_sound_moves_only() {
    let mr_mime = mon(MR_MIME, &[MoveId::POUND]);
    for move_id in [MoveId::SING, MoveId::GRASS_WHISTLE] {
        assert_eq!(bad_move_score(move_id, &mr_mime), PENALISED_SCORE);
        // The prologue ends the script, so the handler's status guard
        // cannot penalise the same move a second time.
        let statused = with_status(MR_MIME, Status1::Paralysed);
        assert_eq!(bad_move_score(move_id, &statused), PENALISED_SCORE);
    }
    for move_id in [
        MoveId::HYPNOSIS,
        MoveId::SLEEP_POWDER,
        MoveId::LOVELY_KISS,
        MoveId::SPORE,
    ] {
        assert_eq!(bad_move_score(move_id, &mr_mime), UNCHANGED_SCORE);
    }
}

#[test]
fn admission_follows_the_ported_scripts() {
    let dex = Dex::new();
    let cbm = AiFlags::CHECK_BAD_MOVE;
    for move_id in SLEEP_MOVES {
        for flags in [
            cbm,
            cbm.union(AiFlags::TRY_TO_FAINT),
            // `EFFECT_SLEEP` is absent from `AI_SetupFirstTurn`'s lists.
            cbm.union(AiFlags::SETUP_FIRST_TURN),
            cbm.union(AiFlags::TRY_TO_FAINT)
                .union(AiFlags::SETUP_FIRST_TURN),
            AiFlags::NONE,
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?}"
            );
        }
        // `AI_CV_Sleep` reads the target's observed move history, which the
        // port does not track.
        for flags in [
            AiFlags::CHECK_VIABILITY,
            cbm.union(AiFlags::CHECK_VIABILITY),
            cbm.union(AiFlags::TRY_TO_FAINT)
                .union(AiFlags::CHECK_VIABILITY)
                .union(AiFlags::SETUP_FIRST_TURN),
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Err(BattleError::UnscoreableMoveEffect(move_id)),
                "{move_id:?}"
            );
        }
    }
}

#[test]
fn the_chooser_spends_four_damage_draws_and_the_tie_break_only() {
    let dex = Dex::new();
    let enemy = mon(TREECKO, &[MoveId::SING, MoveId::SPLASH]);
    let player = mon(MUDKIP, &[MoveId::POUND]);
    let flags = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::SETUP_FIRST_TURN);
    for (tie, expected) in [(0, 0), (1, 1)] {
        let mut rng = SequenceRng::new([0, 0, 0, 0, tie]);
        assert_eq!(
            choose_trainer_action(&dex, &enemy, &player, flags, 0, &mut rng),
            Ok(EnemyAction::Move(expected))
        );
        assert_eq!(rng.draws(), INIT_DRAWS + 1);
        rng.assert_exhausted();
    }
}

#[test]
fn a_penalised_sleep_move_loses_to_an_unpenalised_move() {
    let dex = Dex::new();
    let enemy = mon(TREECKO, &[MoveId::SING, MoveId::SPLASH]);
    let player = mon(MR_MIME, &[MoveId::POUND]);
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0]);
    assert_eq!(
        choose_trainer_action(&dex, &enemy, &player, AiFlags::CHECK_BAD_MOVE, 0, &mut rng),
        Ok(EnemyAction::Move(1))
    );
    assert_eq!(rng.draws(), INIT_DRAWS + 1);
    rng.assert_exhausted();
}

#[test]
fn a_viability_trainer_is_refused_before_any_draw() {
    let enemy = mon(TREECKO, &[MoveId::SING, MoveId::POUND]);
    let player = mon(MUDKIP, &[MoveId::POUND]);
    let mut rng = SequenceRng::new([]);
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY);
    assert_eq!(
        choose_trainer_action(&Dex::new(), &enemy, &player, flags, 0, &mut rng),
        Err(BattleError::UnscoreableMoveEffect(MoveId::SING))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn try_to_faint_adds_no_sleep_specific_draw_but_keeps_the_generic_quadruple_roll() {
    // `AI_TryToFaint` ends with a roll for any x4 hit, not gated on power
    // (`data/battle_ai_scripts.s:2616-2636`); a Grass sleep move against a
    // Water/Ground target reaches it, a Normal one never does.
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::TRY_TO_FAINT);
    let swampert = mon(SWAMPERT, &[MoveId::POUND]);

    let enemy = mon(TREECKO, &[MoveId::SPORE, MoveId::SPLASH]);
    // Roll 79 misses the 80 threshold: both score 100, so the tie draw picks.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 79, 1]);
    assert_eq!(
        choose_trainer_action(&dex, &enemy, &swampert, flags, 0, &mut rng),
        Ok(EnemyAction::Move(1))
    );
    assert_eq!(rng.draws(), INIT_DRAWS + 2);
    rng.assert_exhausted();
    // Roll 80 gives Spore +2, so it wins outright; the pick still draws once.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 80, 0]);
    assert_eq!(
        choose_trainer_action(&dex, &enemy, &swampert, flags, 0, &mut rng),
        Ok(EnemyAction::Move(0))
    );
    assert_eq!(rng.draws(), INIT_DRAWS + 2);
    rng.assert_exhausted();

    // Sing is Normal-typed: no x4 roll, so only the tie-break draw follows.
    let enemy = mon(TREECKO, &[MoveId::SING, MoveId::SPLASH]);
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0]);
    assert_eq!(
        choose_trainer_action(&dex, &enemy, &swampert, flags, 0, &mut rng),
        Ok(EnemyAction::Move(0))
    );
    assert_eq!(rng.draws(), INIT_DRAWS + 1);
    rng.assert_exhausted();
}
