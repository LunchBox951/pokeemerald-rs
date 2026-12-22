//! `EFFECT_BIDE` under the trainer AI: `AI_CBM_HighRiskForDamage`
//! (`data/battle_ai_scripts.s:123`, `:368`-`:376`) and `AI_CV_Bide`
//! (`:675`, `:1284`-`:1288`). Scoring admits Bide although no executor pipeline
//! runs it, so every battle admission path still refuses it.

use super::{
    choose_trainer_action, current_hp_percent, ensure_scoreable, score_bad_move,
    score_bad_move_prologue, score_first_turn_setup, score_try_to_faint, score_viability,
    MoveScores,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::{
    ensure_move_playable, ensure_trainer_party_startable, TrainerPartyMon,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES, MOVE_NONE};
use crate::script_rng::SequenceRng;
use assets::items::ItemId;
use assets::trainers::{AiFlags, TrainerId};
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const MINUS_2: i8 = 98;
const MINUS_10: i8 = 90;
const INIT_DRAWS: usize = MAX_MON_MOVES;
const CHOOSER_DRAWS: usize = INIT_DRAWS + 1;

/// `if_hp_more_than AI_USER, 90` spares 91% and above.
const PENALISED_USER_HP: u32 = 90;

const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const GASTLY: SpeciesId = SpeciesId(92);
const SHEDINJA: SpeciesId = SpeciesId(303);
const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

const SCORING_FLAGS: [AiFlags; 4] = [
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

fn with_hp(pokemon: BattlePokemon, current_hp: u32, max_hp: u32) -> BattlePokemon {
    let mut stats = pokemon.stats();
    stats.max_hp = max_hp;
    pokemon.with_cached_stats(stats, current_hp)
}

/// Every union of the four scoring scripts, the empty one first.
fn flag_combinations() -> impl Iterator<Item = AiFlags> {
    (0_u8..16).map(|mask| {
        SCORING_FLAGS
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .fold(AiFlags::NONE, |all, (_, script)| all.union(*script))
    })
}

/// Runs the enabled scripts over a Bide in slot 0, requiring them to draw
/// nothing beyond the simulated-damage initialisation.
fn scored(flags: AiFlags, user: &BattlePokemon, target: &BattlePokemon, turn: u8) -> i8 {
    let dex = Dex::new();
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let mut scores = MoveScores::initialize(user, &mut rng);
    if flags.contains(AiFlags::CHECK_BAD_MOVE) {
        score_bad_move(&dex, &mut scores, 0, MoveId::BIDE, user, target).unwrap();
    }
    if flags.contains(AiFlags::TRY_TO_FAINT) {
        score_try_to_faint(&dex, &mut scores, 0, MoveId::BIDE, user, target, &mut rng).unwrap();
    }
    if flags.contains(AiFlags::CHECK_VIABILITY) {
        score_viability(
            &dex,
            &mut scores,
            0,
            MoveId::BIDE,
            user,
            target,
            MOVE_NONE,
            &mut rng,
        )
        .unwrap();
    }
    if flags.contains(AiFlags::SETUP_FIRST_TURN) {
        score_first_turn_setup(&dex, &mut scores, 0, MoveId::BIDE, turn, &mut rng).unwrap();
    }
    assert_eq!(rng.draws(), INIT_DRAWS);
    scores.values[0]
}

#[test]
fn bide_is_a_normal_move_with_power_one() {
    let data = *Dex::new().move_data(MoveId::BIDE).unwrap();
    assert_eq!(data.effect, MoveEffect::BIDE);
    assert_eq!(data.power, 1);
    assert_eq!(data.move_type.battle_type(), Some(Type::Normal));
}

#[test]
fn every_scoring_flag_combination_admits_bide() {
    let dex = Dex::new();
    for flags in flag_combinations() {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::BIDE, flags),
            Ok(()),
            "{flags:?}"
        );
    }
}

#[test]
fn scoring_bide_does_not_let_a_battle_admit_it() {
    let dex = Dex::new();
    let refusal = Err(BattleError::UnsupportedMoveEffect(MoveId::BIDE));
    for flags in flag_combinations() {
        assert_eq!(
            ensure_move_playable(&dex, MoveId::BIDE, flags),
            refusal,
            "{flags:?}"
        );
    }
    let moves = [MoveId::BIDE];
    assert_eq!(
        ensure_trainer_party_startable(
            &dex,
            &mon(MUDKIP, &[MoveId::POUND]),
            MAY_ROUTE_103_MUDKIP,
            &[TrainerPartyMon {
                species: TREECKO,
                level: LEVEL,
                moves: &moves,
                personality: 0,
                held_item: ItemId::NONE,
            }],
        ),
        refusal
    );
}

#[test]
fn check_bad_move_costs_ten_once_for_immunity_or_wonder_guard() {
    let gastly = mon(GASTLY, &[MoveId::POUND]);
    let shedinja = mon(SHEDINJA, &[MoveId::POUND]);
    assert_eq!(gastly.ability(), AbilityId::LEVITATE);
    assert_eq!(shedinja.ability(), AbilityId::WONDER_GUARD);
    let identified = |mut target: BattlePokemon| {
        target.volatiles_mut().set_foresight();
        target
    };

    let user = mon(TREECKO, &[MoveId::BIDE]);
    for (case, target, expected) in [
        ("neutral", mon(MUDKIP, &[MoveId::POUND]), UNCHANGED_SCORE),
        ("immune", gastly.clone(), MINUS_10),
        ("immune and Wonder Guard", shedinja.clone(), MINUS_10),
        ("Wonder Guard alone", identified(shedinja), MINUS_10),
        ("identified Ghost", identified(gastly), UNCHANGED_SCORE),
    ] {
        // Bide's power skips the shared prologue's chart and ability checks,
        // so the high-risk row is the only source of the penalty.
        let mut rng = SequenceRng::new([0; INIT_DRAWS]);
        let mut scores = MoveScores::initialize(&user, &mut rng);
        assert_eq!(
            score_bad_move_prologue(&Dex::new(), &mut scores, 0, MoveId::BIDE, &user, &target),
            Ok(false),
            "{case}"
        );
        assert_eq!(scores.values[0], UNCHANGED_SCORE, "{case}");
        assert_eq!(
            scored(AiFlags::CHECK_BAD_MOVE, &user, &target, 0),
            expected,
            "{case}"
        );
    }
}

#[test]
fn check_viability_reads_the_users_truncated_hp_percentage() {
    let mut fainting = mon(MUDKIP, &[MoveId::POUND]);
    fainting.apply_damage(fainting.current_hp() - 1);
    let targets = [mon(MUDKIP, &[MoveId::POUND]), fainting];
    for (hp, max_hp, percent, expected) in [
        (100, 100, 100, UNCHANGED_SCORE),
        (91, 100, 91, UNCHANGED_SCORE),
        (90, 100, PENALISED_USER_HP, MINUS_2),
        // Above 90% as a fraction, but truncated to 90 before the comparison.
        (91, 101, PENALISED_USER_HP, MINUS_2),
        (92, 101, 91, UNCHANGED_SCORE),
        (1, 101, 0, MINUS_2),
    ] {
        let user = with_hp(mon(TREECKO, &[MoveId::BIDE]), hp, max_hp);
        assert_eq!(current_hp_percent(&user), percent, "{hp}/{max_hp}");
        for target in &targets {
            assert_eq!(
                scored(AiFlags::CHECK_VIABILITY, &user, target, 0),
                expected,
                "{hp}/{max_hp}"
            );
        }
    }
}

#[test]
fn each_scoring_script_alone_and_combined_adds_only_its_own_row() {
    let healthy = mon(TREECKO, &[MoveId::BIDE]);
    let wounded = with_hp(healthy.clone(), PENALISED_USER_HP, 100);
    let neutral = mon(MUDKIP, &[MoveId::POUND]);
    let blocking = mon(SHEDINJA, &[MoveId::POUND]);
    // A 1 HP target offers `AI_TryToFaint` no finisher at Bide's power.
    let mut fainting = neutral.clone();
    fainting.apply_damage(fainting.current_hp() - 1);

    for flags in flag_combinations() {
        for (user, user_is_wounded) in [(&healthy, false), (&wounded, true)] {
            for (target, is_blocked) in [(&neutral, false), (&fainting, false), (&blocking, true)] {
                let mut expected = UNCHANGED_SCORE;
                if is_blocked && flags.contains(AiFlags::CHECK_BAD_MOVE) {
                    expected -= UNCHANGED_SCORE - MINUS_10;
                }
                if user_is_wounded && flags.contains(AiFlags::CHECK_VIABILITY) {
                    expected -= UNCHANGED_SCORE - MINUS_2;
                }
                for turn in [0, 1, u8::MAX] {
                    assert_eq!(
                        scored(flags, user, target, turn),
                        expected,
                        "{flags:?} turn {turn}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_chooser_spends_one_tie_break_draw_after_initialisation() {
    let healthy = mon(TREECKO, &[MoveId::BIDE, MoveId::POUND]);
    let wounded = with_hp(healthy.clone(), PENALISED_USER_HP, 100);
    let player = mon(MUDKIP, &[MoveId::POUND]);
    for flags in flag_combinations() {
        for tie_break in [0, 1] {
            let choose = |enemy: &BattlePokemon| {
                let mut rng = SequenceRng::new([0, 0, 0, 0, tie_break]);
                let action = choose_trainer_action(
                    &Dex::new(),
                    enemy,
                    &player,
                    flags,
                    0,
                    MOVE_NONE,
                    &mut rng,
                );
                rng.assert_exhausted();
                assert_eq!(rng.draws(), CHOOSER_DRAWS);
                action
            };
            let tied = Ok(EnemyAction::Move(usize::from(tie_break)));
            assert_eq!(choose(&healthy), tied, "{flags:?}");
            let expected = if flags.contains(AiFlags::CHECK_VIABILITY) {
                Ok(EnemyAction::Move(1))
            } else {
                tied
            };
            assert_eq!(choose(&wounded), expected, "{flags:?}");
        }
    }
}

#[test]
fn flags_without_a_ported_script_are_still_refused_before_any_draw() {
    let enemy = mon(TREECKO, &[MoveId::BIDE]);
    let player = mon(MUDKIP, &[MoveId::POUND]);
    for unsupported in [AiFlags::HP_AWARE, AiFlags::RISKY] {
        for flags in [unsupported, unsupported.union(AiFlags::CHECK_BAD_MOVE)] {
            let mut rng = SequenceRng::new([]);
            assert_eq!(
                choose_trainer_action(&Dex::new(), &enemy, &player, flags, 0, MOVE_NONE, &mut rng),
                Err(BattleError::UnsupportedAiFlags(unsupported))
            );
            assert_eq!(rng.draws(), 0);
        }
    }
}
