//! Score and draw-budget fixtures for the `AI_CheckBadMove` prologue, the
//! scoreable effects with no `if_effect` row, and the Paralyze, Confuse and
//! Focus Energy handlers.

use super::{
    ai_get_ability, choose_trainer_action, ensure_scoreable, ensure_target_ability_unambiguous,
    estimated_damage, fold_ai_type_effectiveness, score_bad_move, score_bad_move_prologue,
    MoveScores, ScoreableEffect, AI_EFFECTIVENESS_NEUTRAL, UNCHANGED_AFTER_PROLOGUE_EFFECTS,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use crate::stat_stage::StatStage;
use crate::status1::Status1;
use assets::trainers::AiFlags;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

const LEVEL: u8 = 5;
const MAX_DAMAGE_DRAW: u16 = 0;
const FULL: i8 = 100;
const MINUS_10: i8 = 90;
const MINUS_12: i8 = 88;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const VAPOREON: SpeciesId = SpeciesId(134);
const JOLTEON: SpeciesId = SpeciesId(135);
const FLAREON: SpeciesId = SpeciesId(136);
const SHEDINJA: SpeciesId = SpeciesId(303);
const GASTLY: SpeciesId = SpeciesId(92);
const MR_MIME: SpeciesId = SpeciesId(122);
const VOLTORB: SpeciesId = SpeciesId(100);
/// Ground, Sand Veil only: Electric is chart-immune.
const SANDSHREW: SpeciesId = SpeciesId(27);
/// Normal, Limber only.
const DITTO: SpeciesId = SpeciesId(132);
/// Normal, Own Tempo only.
const SPINDA: SpeciesId = SpeciesId(308);
/// Water/Flying, Intimidate only: Electric is quadruple-effective.
const GYARADOS: SpeciesId = SpeciesId(130);
/// Bug/Flying, Speed Boost only.
const NINJASK: SpeciesId = SpeciesId(302);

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

fn draws() -> SequenceRng {
    SequenceRng::new([MAX_DAMAGE_DRAW; MAX_MON_MOVES])
}

fn bad_move_score(move_id: MoveId, target: &BattlePokemon) -> i8 {
    let user = mon(TREECKO, &[move_id]);
    let mut rng = draws();
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_bad_move(&Dex::new(), &mut scores, 0, move_id, &user, target, false).unwrap();
    assert_eq!(
        rng.draws(),
        MAX_MON_MOVES,
        "only the simulated-damage draws are consumed"
    );
    scores.values[0]
}

fn prologue(move_id: MoveId, target: &BattlePokemon) -> (bool, i8) {
    let user = mon(TREECKO, &[move_id]);
    let mut rng = draws();
    let mut scores = MoveScores::initialize(&user, &mut rng);
    let ended =
        score_bad_move_prologue(&Dex::new(), &mut scores, 0, move_id, &user, target).unwrap();
    assert_eq!(rng.draws(), MAX_MON_MOVES);
    (ended, scores.values[0])
}

#[test]
fn chart_immunity_scores_minus_ten_and_ends() {
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(prologue(MoveId::POUND, &gastly), (true, MINUS_10));
    assert_eq!(bad_move_score(MoveId::POUND, &gastly), MINUS_10);
}

#[test]
fn power_gate_skips_chart_and_ability_checks_for_unranked_moves() {
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    let shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    let jolteon = mon(JOLTEON, &[MoveId::POUND]);
    assert_eq!(bad_move_score(MoveId::SPLASH, &gastly), FULL);
    assert_eq!(bad_move_score(MoveId::SPLASH, &shedinja), FULL);
    assert_eq!(bad_move_score(MoveId::CHARGE, &jolteon), FULL);
    assert_eq!(bad_move_score(MoveId::CHARGE, &shedinja), FULL);
    assert_eq!(bad_move_score(MoveId::DRAGON_RAGE, &shedinja), FULL);
}

/// `Cmd_get_ability` reads `abilities[0]` for an unrevealed single-ability
/// species whatever the battler's own ability is
/// (`src/battle_ai_script_commands.c:1361-1390`).
#[test]
fn restored_slot_one_jolteon_still_reads_as_volt_absorb_to_the_ai() {
    let jolteon = mon(JOLTEON, &[MoveId::POUND]).with_ability_slot(1);
    assert_eq!(jolteon.ability(), AbilityId(0));
    assert_eq!(ai_get_ability(&jolteon), Ok(AbilityId::VOLT_ABSORB));
    assert_eq!(bad_move_score(MoveId::SHOCK_WAVE, &jolteon), MINUS_12);
}

/// The stat-drop guard reads the same first-slot ability (`CheckIfAbilityBlocksStatChange`
/// and `AI_CBM_SpeedDown` both go through `Cmd_get_ability`), so a restored slot-1 Ninjask,
/// whose own ability is `ABILITY_NONE`, is still read as Speed Boost and a Speed drop is
/// discouraged exactly as it is for the slot-0 holder.
#[test]
fn restored_slot_one_ninjask_still_guards_speed_drops_for_the_ai() {
    let ninjask = mon(NINJASK, &[MoveId::POUND]);
    let restored = ninjask.clone().with_ability_slot(1);
    assert_eq!(ninjask.ability(), AbilityId::SPEED_BOOST);
    assert_eq!(restored.ability(), AbilityId::NONE);
    let guarded = bad_move_score(MoveId::STRING_SHOT, &ninjask);
    assert_ne!(guarded, FULL, "fixture sanity: Speed Boost guards the drop");
    assert_eq!(bad_move_score(MoveId::STRING_SHOT, &restored), guarded);
}

#[test]
fn volt_absorb_cancels_electric_with_minus_twelve() {
    let jolteon = mon(JOLTEON, &[MoveId::POUND]);
    assert_eq!(jolteon.ability(), AbilityId::VOLT_ABSORB);
    assert_eq!(prologue(MoveId::SHOCK_WAVE, &jolteon), (true, MINUS_12));
    assert_eq!(bad_move_score(MoveId::SHOCK_WAVE, &jolteon), MINUS_12);
    assert_eq!(prologue(MoveId::WATER_GUN, &jolteon), (false, FULL));
}

#[test]
fn water_absorb_cancels_water_with_minus_twelve() {
    let vaporeon = mon(VAPOREON, &[MoveId::POUND]);
    assert_eq!(vaporeon.ability(), AbilityId::WATER_ABSORB);
    assert_eq!(bad_move_score(MoveId::WATER_GUN, &vaporeon), MINUS_12);
    assert_eq!(prologue(MoveId::SHOCK_WAVE, &vaporeon), (false, FULL));
}

#[test]
fn flash_fire_cancels_fire_with_minus_twelve() {
    let flareon = mon(FLAREON, &[MoveId::POUND]);
    assert_eq!(flareon.ability(), AbilityId::FLASH_FIRE);
    assert_eq!(prologue(MoveId::EMBER, &flareon), (true, MINUS_12));
    assert_eq!(prologue(MoveId::WATER_GUN, &flareon), (false, FULL));
}

#[test]
fn wonder_guard_cancels_everything_but_an_exactly_super_effective_hit() {
    let shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    assert_eq!(prologue(MoveId::WATER_GUN, &shedinja), (true, MINUS_10));
    assert_eq!(prologue(MoveId::WING_ATTACK, &shedinja), (false, FULL));
    // Rollout shares Ice Ball's effect: Rock is super effective against
    // Shedinja's Bug typing, Ice is not.
    assert_eq!(prologue(MoveId::ROLLOUT, &shedinja), (false, FULL));
    assert_eq!(prologue(MoveId::ICE_BALL, &shedinja), (true, MINUS_10));
}

#[test]
fn levitate_cancels_ground_with_minus_ten() {
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(gastly.ability(), AbilityId::LEVITATE);
    assert_eq!(prologue(MoveId::MUD_SHOT, &gastly), (true, MINUS_10));
    assert_eq!(bad_move_score(MoveId::MUD_SHOT, &gastly), MINUS_10);
    assert_eq!(prologue(MoveId::WATER_GUN, &gastly), (false, FULL));
}

#[test]
fn soundproof_runs_after_the_checks_and_ignores_the_power_gate() {
    let mut mime = mon(MR_MIME, &[MoveId::POUND]);
    assert_eq!(bad_move_score(MoveId::GROWL, &mime), MINUS_10);
    mime.stages_mut().attack = StatStage::MIN;
    assert_eq!(
        bad_move_score(MoveId::GROWL, &mime),
        MINUS_10,
        "Soundproof ends the script before the stage-floor guard can penalise again"
    );
    assert_eq!(bad_move_score(MoveId::HYPER_VOICE, &mime), FULL);
}

#[test]
fn every_no_row_effect_is_unchanged_after_a_passing_prologue() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let moves = [
        MoveId::POUND,
        MoveId::ABSORB,
        MoveId::POISON_STING,
        MoveId::SWIFT,
        MoveId::FURY_SWIPES,
        MoveId::DRAGON_RAGE,
        MoveId::SLASH,
        MoveId::MUD_SHOT,
        MoveId::MUD_SLAP,
        MoveId::CONFUSION,
        MoveId::VITAL_THROW,
        MoveId::SPLASH,
        MoveId::QUICK_ATTACK,
        MoveId::CHARGE,
        MoveId::BITE,
        MoveId::HEADBUTT,
        MoveId::ASTONISH,
        MoveId::FLAME_WHEEL,
        MoveId::SACRED_FIRE,
        MoveId::ROLLOUT,
        MoveId::ICE_BALL,
        MoveId::SMELLING_SALT,
    ];
    for move_id in moves {
        let effect = Dex::new().move_data(move_id).unwrap().effect;
        assert!(ScoreableEffect::from_raw(effect).is_some(), "{move_id:?}");
        assert_eq!(bad_move_score(move_id, &target), FULL, "{move_id:?}");
    }
}

#[test]
fn the_audited_row_set_is_exact() {
    let effects = [
        MoveEffect::ABSORB,
        MoveEffect::POISON_HIT,
        MoveEffect::THAW_HIT,
        MoveEffect::ALWAYS_HIT,
        MoveEffect::MULTI_HIT,
        MoveEffect::DRAGON_RAGE,
        MoveEffect::HIGH_CRITICAL,
        MoveEffect::SPEED_DOWN_HIT,
        MoveEffect::ACCURACY_DOWN_HIT,
        MoveEffect::EVASION_DOWN_HIT,
        MoveEffect::CONFUSE_HIT,
        MoveEffect::VITAL_THROW,
        MoveEffect::SPLASH,
        MoveEffect::QUICK_ATTACK,
        MoveEffect::CHARGE,
        MoveEffect::FLINCH_HIT,
        MoveEffect::FLINCH_MINIMIZE_HIT,
        MoveEffect::ROLLOUT,
        MoveEffect::RECOIL,
        MoveEffect::SMELLINGSALT,
    ];
    let raw: Vec<u8> = effects.iter().map(|effect| effect.0).collect();
    let mut expected: Vec<u8> = UNCHANGED_AFTER_PROLOGUE_EFFECTS
        .iter()
        .map(|effect| effect.0)
        .collect();
    expected.sort_unstable();
    let mut actual = raw.clone();
    actual.sort_unstable();
    assert_eq!(actual, expected);
    for effect in effects {
        assert_eq!(
            ScoreableEffect::from_raw(effect),
            Some(ScoreableEffect::UnchangedAfterPrologue(effect))
        );
    }
    assert_eq!(ScoreableEffect::from_raw(MoveEffect::SLEEP), None);
    assert_eq!(ScoreableEffect::from_raw(MoveEffect::BURN_HIT), None);
}

/// `AI_CheckBadMove` and `AI_CheckViability` carry real `EFFECT_FORESIGHT`
/// branches (`data/battle_ai_scripts.s:166`, `:443`-`:444`, `:727`,
/// `:1938`-`:1962`) that are not ported, so a scoring trainer refuses the
/// identifying moves while a flagless trainer's gate only looks the move up.
#[test]
fn a_scoring_trainer_refuses_the_identifying_moves() {
    let dex = Dex::new();
    for move_id in [MoveId::FORESIGHT, MoveId::ODOR_SLEUTH] {
        assert_eq!(ensure_scoreable(&dex, move_id, AiFlags::NONE), Ok(()));
        for flags in [
            AiFlags::CHECK_BAD_MOVE,
            AiFlags::CHECK_VIABILITY,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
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
fn admission_is_flag_aware() {
    let dex = Dex::new();
    let only_cbm = AiFlags::CHECK_BAD_MOVE;
    for move_id in [
        MoveId::ABSORB,
        MoveId::SWIFT,
        MoveId::SLASH,
        MoveId::MUD_SHOT,
        MoveId::MUD_SLAP,
        MoveId::VITAL_THROW,
        MoveId::QUICK_ATTACK,
        MoveId::SPLASH,
    ] {
        assert_eq!(
            ensure_scoreable(&dex, move_id, only_cbm),
            Ok(()),
            "{move_id:?}"
        );
    }
    // `AI_CV_HighCrit`, `AI_CV_SpeedDownFromChance` and `AI_CV_VitalThrow` are ported too.
    for move_id in [MoveId::SLASH, MoveId::MUD_SHOT, MoveId::VITAL_THROW] {
        assert_eq!(
            ensure_scoreable(&dex, move_id, only_cbm.union(AiFlags::CHECK_VIABILITY)),
            Ok(()),
            "{move_id:?}"
        );
    }
    // `AI_CV_Absorb` is ported, so a draining move passes `CHECK_VIABILITY`.
    assert_eq!(
        ensure_scoreable(
            &dex,
            MoveId::ABSORB,
            only_cbm.union(AiFlags::CHECK_VIABILITY)
        ),
        Ok(())
    );
    // `AI_CheckViability` has no `EFFECT_ACCURACY_DOWN_HIT` branch
    // (`data/battle_ai_scripts.s:655-743`), unlike Speed Down Hit's at `:706`.
    assert_eq!(
        ensure_scoreable(
            &dex,
            MoveId::MUD_SLAP,
            only_cbm.union(AiFlags::CHECK_VIABILITY)
        ),
        Ok(())
    );
    assert_eq!(
        ensure_scoreable(
            &dex,
            MoveId::QUICK_ATTACK,
            only_cbm.union(AiFlags::TRY_TO_FAINT)
        ),
        Ok(())
    );
    for move_id in [
        MoveId::SPLASH,
        MoveId::POISON_STING,
        MoveId::FLAME_WHEEL,
        MoveId::SACRED_FIRE,
    ] {
        assert_eq!(
            ensure_scoreable(
                &dex,
                move_id,
                only_cbm
                    .union(AiFlags::TRY_TO_FAINT)
                    .union(AiFlags::CHECK_VIABILITY)
                    .union(AiFlags::SETUP_FIRST_TURN)
            ),
            Ok(()),
            "{move_id:?}"
        );
    }
    for flags in [
        only_cbm,
        only_cbm.union(AiFlags::CHECK_VIABILITY),
        only_cbm.union(AiFlags::TRY_TO_FAINT),
    ] {
        assert_eq!(ensure_scoreable(&dex, MoveId::CHARGE, flags), Ok(()));
    }
    assert_eq!(
        ensure_scoreable(&dex, MoveId::EMBER, only_cbm),
        Err(BattleError::UnscoreableMoveEffect(MoveId::EMBER))
    );
}

#[test]
fn chooser_refuses_an_unported_branch_before_any_draw() {
    // Minimize's `AI_CV_EvasionUp` dispatch (`data/battle_ai_scripts.s:724`) is not ported.
    let enemy = mon(TREECKO, &[MoveId::MINIMIZE, MoveId::POUND]);
    let player = mon(MUDKIP, &[MoveId::POUND]);
    let mut rng = draws();
    let refused = choose_trainer_action(
        &Dex::new(),
        &enemy,
        &player,
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
        0,
        crate::pokemon::MOVE_NONE,
        false,
        &mut rng,
    );
    assert_eq!(
        refused,
        Err(BattleError::UnscoreableMoveEffect(MoveId::MINIMIZE))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn confuse_hit_keeps_the_bad_move_score_and_draw_budget() {
    let dex = Dex::new();
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let all_scripts = AiFlags::CHECK_BAD_MOVE
        .union(AiFlags::TRY_TO_FAINT)
        .union(AiFlags::CHECK_VIABILITY)
        .union(AiFlags::SETUP_FIRST_TURN);
    for move_id in [
        MoveId::CONFUSION,
        MoveId::PSYBEAM,
        MoveId::DIZZY_PUNCH,
        MoveId::DYNAMIC_PUNCH,
        MoveId::SIGNAL_BEAM,
        MoveId::WATER_PULSE,
    ] {
        assert_eq!(
            dex.move_data(move_id).unwrap().effect,
            MoveEffect::CONFUSE_HIT
        );
        assert_eq!(bad_move_score(move_id, &target), FULL, "{move_id:?}");
        let enemy = mon(TREECKO, &[move_id]);
        for flags in [AiFlags::CHECK_BAD_MOVE, all_scripts] {
            assert_eq!(ensure_scoreable(&dex, move_id, flags), Ok(()));
            let mut rng = SequenceRng::new([MAX_DAMAGE_DRAW, 0, 0, 0, 1]);
            let action = choose_trainer_action(
                &dex,
                &enemy,
                &target,
                flags,
                0,
                crate::pokemon::MOVE_NONE,
                false,
                &mut rng,
            )
            .unwrap();
            assert_eq!(action, EnemyAction::Move(0));
            assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
        }
    }
}

#[test]
fn chooser_draws_four_damage_rolls_and_the_tie_break_only() {
    let enemy = mon(TREECKO, &[MoveId::SPLASH, MoveId::SLASH]);
    let player = mon(GASTLY, &[MoveId::POUND]);
    let mut rng = SequenceRng::new([MAX_DAMAGE_DRAW, 0, 0, 0, 1]);
    let action = choose_trainer_action(
        &Dex::new(),
        &enemy,
        &player,
        AiFlags::CHECK_BAD_MOVE,
        0,
        crate::pokemon::MOVE_NONE,
        false,
        &mut rng,
    )
    .unwrap();
    assert_eq!(action, EnemyAction::Move(0));
    assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
}

#[test]
fn a_two_ability_target_is_refused_without_a_guess_draw() {
    let enemy = mon(TREECKO, &[MoveId::SLASH]);
    let player = mon(VOLTORB, &[MoveId::POUND]);
    let mut rng = draws();
    assert_eq!(
        choose_trainer_action(
            &Dex::new(),
            &enemy,
            &player,
            AiFlags::CHECK_BAD_MOVE,
            0,
            crate::pokemon::MOVE_NONE,
            false,
            &mut rng
        ),
        Err(BattleError::AmbiguousPlayerAbility(VOLTORB))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn a_traced_trapping_ability_does_not_make_a_two_ability_target_readable() {
    let mut player = mon(SpeciesId::RALTS, &[MoveId::POUND]);
    player.trace_ability(AbilityId::SHADOW_TAG);
    assert_eq!(
        ensure_target_ability_unambiguous(&player),
        Err(BattleError::AmbiguousPlayerAbility(SpeciesId::RALTS))
    );
}

#[test]
fn a_single_ability_trace_holder_reads_as_the_ability_it_copied() {
    let mut player = mon(SpeciesId::PORYGON2, &[MoveId::POUND]);
    assert_eq!(ai_get_ability(&player), Ok(AbilityId::TRACE));
    player.trace_ability(AbilityId::FLASH_FIRE);
    assert_eq!(ai_get_ability(&player), Ok(AbilityId::FLASH_FIRE));
}

#[test]
fn dual_type_folding_follows_chart_order_not_defender_slot_order() {
    let electric = |defender_types| {
        fold_ai_type_effectiveness(
            AI_EFFECTIVENESS_NEUTRAL,
            Type::Electric,
            defender_types,
            false,
        )
    };
    assert_eq!(
        electric([Type::Ground, Type::Flying]),
        electric([Type::Flying, Type::Ground])
    );
    assert_eq!(electric([Type::Ground, Type::Flying]), 1);
    let ground_first = fold_ai_type_effectiveness(
        AI_EFFECTIVENESS_NEUTRAL,
        Type::Ground,
        [Type::Flying, Type::Water],
        false,
    );
    assert_eq!(ground_first, 0);
    assert_eq!(
        fold_ai_type_effectiveness(
            AI_EFFECTIVENESS_NEUTRAL,
            Type::Normal,
            [Type::Ghost, Type::Ghost],
            false
        ),
        0
    );
}

/// Trainer AI's `TypeCalc` stops at the chart's Foresight sentinel when the
/// live defender is identified (`battle_script_commands.c:1562`-`:1567`), so
/// its Normal and Fighting Ghost immunities drop while every other row stays.
#[test]
fn an_identified_defender_folds_over_the_chart_prefix() {
    let fold = |move_type, defender_types, foresight| {
        fold_ai_type_effectiveness(
            AI_EFFECTIVENESS_NEUTRAL,
            move_type,
            defender_types,
            foresight,
        )
    };
    let neutral = AI_EFFECTIVENESS_NEUTRAL;
    assert_eq!(fold(Type::Normal, [Type::Ghost, Type::Ghost], false), 0);
    assert_eq!(
        fold(Type::Normal, [Type::Ghost, Type::Ghost], true),
        neutral
    );
    assert_eq!(fold(Type::Fighting, [Type::Ghost, Type::Dark], false), 0);
    assert_eq!(
        fold(Type::Fighting, [Type::Ghost, Type::Dark], true),
        neutral * 2
    );
    // Ghost against Normal and Psychic against Dark are not bypassed.
    assert_eq!(fold(Type::Ghost, [Type::Normal, Type::Normal], true), 0);
    assert_eq!(fold(Type::Psychic, [Type::Dark, Type::Dark], true), 0);
}

#[test]
fn identification_lifts_the_ai_chart_immunity_for_a_normal_move() {
    let mut gastly = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(prologue(MoveId::POUND, &gastly), (true, MINUS_10));
    gastly.volatiles_mut().set_foresight();
    assert_eq!(prologue(MoveId::POUND, &gastly), (false, FULL));
    // The simulated damage reads the same flag: an immune estimate floors at
    // one and an identified one is a real hit.
    let user = mon(TREECKO, &[MoveId::POUND]);
    let dex = Dex::new();
    let unflagged = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(
        estimated_damage(&dex, MoveId::POUND, &user, &unflagged, 100),
        Ok(1)
    );
    assert!(estimated_damage(&dex, MoveId::POUND, &user, &gastly, 100).unwrap() > 1);
}

const MINUS_5: i8 = 95;

fn with_status(species: SpeciesId, status: Status1) -> BattlePokemon {
    let mut target = mon(species, &[MoveId::POUND]);
    target.set_status1(status);
    target
}

fn confused(species: SpeciesId) -> BattlePokemon {
    let mut target = mon(species, &[MoveId::POUND]);
    target.volatiles_mut().set_confusion(3);
    target
}

#[test]
fn paralysis_type_immunity_ends_at_one_minus_ten() {
    let sandshrew = mon(SANDSHREW, &[MoveId::POUND]);
    assert_eq!(bad_move_score(MoveId::THUNDER_WAVE, &sandshrew), MINUS_10);
    let paralysed = with_status(SANDSHREW, Status1::Paralysed);
    assert_eq!(
        bad_move_score(MoveId::THUNDER_WAVE, &paralysed),
        MINUS_10,
        "an already-paralysed immune target is penalised once"
    );
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    assert_eq!(bad_move_score(MoveId::GLARE, &gastly), MINUS_10);
}

#[test]
fn paralysis_is_discouraged_for_any_existing_primary_status() {
    let moves = [MoveId::THUNDER_WAVE, MoveId::STUN_SPORE, MoveId::GLARE];
    for move_id in moves {
        let healthy = mon(MUDKIP, &[MoveId::POUND]);
        assert_eq!(bad_move_score(move_id, &healthy), FULL, "{move_id:?}");
        for status in [Status1::Paralysed, Status1::Poisoned] {
            let target = with_status(MUDKIP, status);
            assert_eq!(bad_move_score(move_id, &target), MINUS_10, "{move_id:?}");
        }
    }
}

#[test]
fn limber_discourages_paralysis_once() {
    let ditto = mon(DITTO, &[MoveId::POUND]);
    assert_eq!(ditto.ability(), AbilityId::LIMBER);
    assert_eq!(bad_move_score(MoveId::THUNDER_WAVE, &ditto), MINUS_10);
    let paralysed = with_status(DITTO, Status1::Paralysed);
    assert_eq!(bad_move_score(MoveId::THUNDER_WAVE, &paralysed), MINUS_10);
}

#[test]
fn confusion_scores_minus_five_distinct_from_own_tempo_minus_ten() {
    for move_id in [MoveId::CONFUSE_RAY, MoveId::SWEET_KISS] {
        assert_eq!(
            bad_move_score(move_id, &mon(MUDKIP, &[MoveId::POUND])),
            FULL
        );
        assert_eq!(bad_move_score(move_id, &confused(MUDKIP)), MINUS_5);
        assert_eq!(
            bad_move_score(move_id, &mon(DITTO, &[MoveId::POUND])),
            FULL,
            "Confuse has no type check, so a Ghost move still scores against a Normal target"
        );
    }
}

#[test]
fn own_tempo_discourages_confusion_unless_already_confused() {
    let spinda = mon(SPINDA, &[MoveId::POUND]);
    assert_eq!(spinda.ability(), AbilityId::OWN_TEMPO);
    assert_eq!(bad_move_score(MoveId::CONFUSE_RAY, &spinda), MINUS_10);
    assert_eq!(
        bad_move_score(MoveId::CONFUSE_RAY, &confused(SPINDA)),
        MINUS_5
    );
}

#[test]
fn soundproof_ends_supersonic_before_the_confuse_handler() {
    assert_eq!(
        bad_move_score(MoveId::SUPERSONIC, &confused(MR_MIME)),
        MINUS_10
    );
    assert_eq!(
        bad_move_score(MoveId::CONFUSE_RAY, &confused(MR_MIME)),
        MINUS_5
    );
}

#[test]
fn active_focus_energy_on_the_user_scores_minus_ten() {
    let target = mon(MUDKIP, &[MoveId::POUND]);
    let score = |user: &BattlePokemon| {
        let mut rng = draws();
        let mut scores = MoveScores::initialize(user, &mut rng);
        score_bad_move(
            &Dex::new(),
            &mut scores,
            0,
            MoveId::FOCUS_ENERGY,
            user,
            &target,
            false,
        )
        .unwrap();
        assert_eq!(rng.draws(), MAX_MON_MOVES);
        scores.values[0]
    };
    let mut user = mon(TREECKO, &[MoveId::FOCUS_ENERGY]);
    assert_eq!(score(&user), FULL);
    user.volatiles_mut().set_focus_energy();
    assert_eq!(score(&user), MINUS_10);
    let mut latched_target = mon(MUDKIP, &[MoveId::POUND]);
    latched_target.volatiles_mut().set_focus_energy();
    assert_eq!(
        bad_move_score(MoveId::FOCUS_ENERGY, &latched_target),
        FULL,
        "only the user's Focus Energy latch is read"
    );
}

#[test]
fn status_handlers_pick_the_action_and_draw_budget() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE;
    let enemy = mon(TREECKO, &[MoveId::THUNDER_WAVE, MoveId::POUND]);
    let mut rng = SequenceRng::new([MAX_DAMAGE_DRAW, 0, 0, 0, 0]);
    let sandshrew = mon(SANDSHREW, &[MoveId::POUND]);
    let action = choose_trainer_action(
        &dex,
        &enemy,
        &sandshrew,
        flags,
        0,
        crate::pokemon::MOVE_NONE,
        false,
        &mut rng,
    )
    .unwrap();
    assert_eq!(action, EnemyAction::Move(1));
    assert_eq!(rng.draws(), MAX_MON_MOVES + 1);

    let enemy = mon(TREECKO, &[MoveId::CONFUSE_RAY, MoveId::POUND]);
    let mut rng = SequenceRng::new([MAX_DAMAGE_DRAW, 0, 0, 0, 0]);
    let action = choose_trainer_action(
        &dex,
        &enemy,
        &confused(MUDKIP),
        flags,
        0,
        crate::pokemon::MOVE_NONE,
        false,
        &mut rng,
    )
    .unwrap();
    assert_eq!(action, EnemyAction::Move(1));
    assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
}

#[test]
fn try_to_faint_still_rolls_for_a_quadruple_effective_status_move() {
    let dex = Dex::new();
    let flags = AiFlags::CHECK_BAD_MOVE.union(AiFlags::TRY_TO_FAINT);
    let enemy = mon(TREECKO, &[MoveId::THUNDER_WAVE]);
    let gyarados = mon(GYARADOS, &[MoveId::POUND]);
    for (roll, score_delta) in [(79, 0), (80, 2)] {
        let mut rng = SequenceRng::new([MAX_DAMAGE_DRAW, 0, 0, 0, roll, 0]);
        let mut scores = MoveScores::initialize(&enemy, &mut rng);
        score_bad_move(
            &dex,
            &mut scores,
            0,
            MoveId::THUNDER_WAVE,
            &enemy,
            &gyarados,
            false,
        )
        .unwrap();
        super::score_try_to_faint(
            &dex,
            &mut scores,
            0,
            MoveId::THUNDER_WAVE,
            &enemy,
            &gyarados,
            &mut rng,
        )
        .unwrap();
        assert_eq!(scores.values[0], FULL + score_delta);
        assert_eq!(rng.draws(), MAX_MON_MOVES + 1);
        let mut chooser_rng = SequenceRng::new([MAX_DAMAGE_DRAW, 0, 0, 0, roll, 0]);
        let action = choose_trainer_action(
            &dex,
            &enemy,
            &gyarados,
            flags,
            0,
            crate::pokemon::MOVE_NONE,
            false,
            &mut chooser_rng,
        )
        .unwrap();
        assert_eq!(action, EnemyAction::Move(0));
        assert_eq!(chooser_rng.draws(), MAX_MON_MOVES + 2);
    }
}

#[test]
fn status_handler_admission_is_flag_aware_and_exact() {
    let dex = Dex::new();
    let cbm = AiFlags::CHECK_BAD_MOVE;
    for move_id in [
        MoveId::THUNDER_WAVE,
        MoveId::STUN_SPORE,
        MoveId::GLARE,
        MoveId::SUPERSONIC,
        MoveId::CONFUSE_RAY,
        MoveId::SWEET_KISS,
        MoveId::FOCUS_ENERGY,
    ] {
        assert_eq!(ensure_scoreable(&dex, move_id, cbm), Ok(()), "{move_id:?}");
        assert_eq!(
            ensure_scoreable(&dex, move_id, cbm.union(AiFlags::TRY_TO_FAINT)),
            Ok(()),
            "{move_id:?}"
        );
        assert_eq!(
            ensure_scoreable(&dex, move_id, cbm.union(AiFlags::SETUP_FIRST_TURN)),
            if move_id == MoveId::FOCUS_ENERGY {
                Ok(())
            } else {
                Err(BattleError::UnscoreableMoveEffect(move_id))
            },
            "{move_id:?}"
        );
    }
    let viability = cbm.union(AiFlags::CHECK_VIABILITY);
    assert_eq!(
        ensure_scoreable(&dex, MoveId::FOCUS_ENERGY, viability),
        Ok(())
    );
    assert_eq!(
        ensure_scoreable(&dex, MoveId::CONFUSE_RAY, viability),
        Ok(()),
        "AI_CV_Confuse is ported"
    );
    for move_id in [MoveId::THUNDER_WAVE, MoveId::STUN_SPORE, MoveId::GLARE] {
        assert_eq!(
            ensure_scoreable(&dex, move_id, viability),
            Ok(()),
            "AI_CV_Paralyze is ported: {move_id:?}"
        );
    }
    for move_id in [
        MoveId::SAFEGUARD,
        MoveId::TOXIC,
        MoveId::POISON_POWDER,
        MoveId::SWAGGER,
        MoveId::FLATTER,
        MoveId::TEETER_DANCE,
        MoveId::HYPNOSIS,
        MoveId::WILL_O_WISP,
        MoveId::SUBSTITUTE,
    ] {
        assert_eq!(
            ensure_scoreable(&dex, move_id, cbm),
            Err(BattleError::UnscoreableMoveEffect(move_id)),
            "{move_id:?}"
        );
    }
}

#[test]
fn sonic_boom_runs_the_high_risk_handler_even_though_its_power_skips_the_prologue_checks() {
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    let shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    let mudkip = mon(MUDKIP, &[MoveId::POUND]);
    assert_eq!(
        prologue(MoveId::SONIC_BOOM, &gastly),
        (false, FULL),
        "power 1 skips the prologue's chart check"
    );
    assert_eq!(bad_move_score(MoveId::SONIC_BOOM, &gastly), MINUS_10);
    assert_eq!(bad_move_score(MoveId::SONIC_BOOM, &shedinja), MINUS_10);
    assert_eq!(bad_move_score(MoveId::SONIC_BOOM, &mudkip), FULL);
}

#[test]
fn sonic_boom_is_admitted_for_check_bad_move_alone() {
    let dex = Dex::new();
    assert_eq!(
        ensure_scoreable(&dex, MoveId::SONIC_BOOM, AiFlags::CHECK_BAD_MOVE),
        Ok(())
    );
    for extra in [
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ] {
        assert_eq!(
            ensure_scoreable(
                &dex,
                MoveId::SONIC_BOOM,
                AiFlags::CHECK_BAD_MOVE.union(extra)
            ),
            Err(BattleError::UnscoreableMoveEffect(MoveId::SONIC_BOOM)),
        );
    }
}

/// False Swipe executes through the ordinary hit script, but no trainer AI
/// script scores `EFFECT_FALSE_SWIPE`, so a scoring trainer holding it stays
/// refused under every flag combination; a flagless trainer runs no script.
#[test]
fn false_swipe_stays_unscoreable_under_every_scoring_flag() {
    let dex = Dex::new();
    let scripts = [
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::CHECK_VIABILITY,
        AiFlags::SETUP_FIRST_TURN,
    ];
    assert_eq!(
        ensure_scoreable(&dex, MoveId::FALSE_SWIPE, AiFlags::NONE),
        Ok(())
    );
    for mask in 1_u8..16 {
        let flags = scripts
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script));
        assert_eq!(
            ensure_scoreable(&dex, MoveId::FALSE_SWIPE, flags),
            Err(BattleError::UnscoreableMoveEffect(MoveId::FALSE_SWIPE)),
            "mask {mask:#06b}"
        );
    }
}
