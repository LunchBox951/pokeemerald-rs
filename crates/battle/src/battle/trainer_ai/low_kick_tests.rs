//! `EFFECT_LOW_KICK` under the trainer AI: `AI_CBM_HighRiskForDamage`
//! (`data/battle_ai_scripts.s:206`, `:368`-`:376`). Its power of 1
//! (`src/data/battle_moves.h:874`-`:884`) skips the `AI_CheckBadMove` prologue's
//! chart and ability block and every simulated-damage read, and neither
//! `AI_CheckViability` nor `AI_SetupFirstTurn` lists it, so the target's weight
//! is never read. Battle execution still refuses the move.

use super::{
    ai_get_ability, choose_trainer_action, compare_move_power, ensure_scoreable, estimated_damage,
    score_bad_move, score_bad_move_prologue, score_first_turn_setup, score_try_to_faint,
    score_viability, MoveScores, PowerComparison, PERCENT_SCALE,
};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::{
    ensure_move_playable, ensure_trainer_party_startable, TrainerPartyMon,
};
use crate::battle::Battle;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, MAX_MON_MOVES};
use crate::script_rng::SequenceRng;
use assets::items::ItemId;
use assets::trainers::{AiFlags, TrainerId};
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

const LEVEL: u8 = 50;
const UNCHANGED_SCORE: i8 = 100;
const MINUS_10: i8 = 90;
const PLUS_2: i8 = 102;
const MINUS_10_PLUS_2: i8 = 92;
const INIT_DRAWS: usize = MAX_MON_MOVES;

const MACHOP: SpeciesId = SpeciesId(66);
const MR_MIME: SpeciesId = SpeciesId(122);
const PORYGON: SpeciesId = SpeciesId(137);
const TYRANITAR: SpeciesId = SpeciesId(248);
const TREECKO: SpeciesId = SpeciesId(277);
const MUDKIP: SpeciesId = SpeciesId(283);
const SHEDINJA: SpeciesId = SpeciesId(303);
const DUSKULL: SpeciesId = SpeciesId(361);
const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

const SCRIPTS: [AiFlags; 4] = [
    AiFlags::CHECK_BAD_MOVE,
    AiFlags::TRY_TO_FAINT,
    AiFlags::CHECK_VIABILITY,
    AiFlags::SETUP_FIRST_TURN,
];

fn flags_for(mask: u8) -> AiFlags {
    SCRIPTS
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .fold(AiFlags::NONE, |all, (_, script)| all.union(*script))
}

fn mon_at(species: SpeciesId, level: u8, moves: &[MoveId]) -> BattlePokemon {
    BattlePokemon::new(
        &Dex::new(),
        species,
        level,
        Ivs::default(),
        0,
        moves.to_vec(),
    )
    .expect("test Pokemon must be dex-resident")
}

fn mon(species: SpeciesId, moves: &[MoveId]) -> BattlePokemon {
    mon_at(species, LEVEL, moves)
}

fn target(species: SpeciesId) -> BattlePokemon {
    mon(species, &[MoveId::POUND])
}

/// A synthetic ability state, not necessarily reachable in a battle: it lets
/// the Wonder Guard predicate meet every effectiveness class.
fn with_wonder_guard(mut pokemon: BattlePokemon) -> BattlePokemon {
    pokemon.trace_ability(AbilityId::WONDER_GUARD);
    assert_eq!(ai_get_ability(&pokemon), Ok(AbilityId::WONDER_GUARD));
    pokemon
}

/// Fresh slot scores for `user`, spending only the four initialisation draws.
fn initialized(user: &BattlePokemon) -> (MoveScores, SequenceRng) {
    let mut rng = SequenceRng::new([0; INIT_DRAWS]);
    let scores = MoveScores::initialize(user, &mut rng);
    assert_eq!(rng.draws(), INIT_DRAWS);
    (scores, rng)
}

fn bad_move(user: &BattlePokemon, target: &BattlePokemon) -> i8 {
    let (mut scores, rng) = initialized(user);
    score_bad_move(&Dex::new(), &mut scores, 0, MoveId::LOW_KICK, user, target).unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn the_move_carries_the_low_kick_effect_with_power_one() {
    let data = *Dex::new().move_data(MoveId::LOW_KICK).unwrap();
    assert_eq!(data.effect, MoveEffect::LOW_KICK);
    assert_eq!(data.power, 1);
    assert_eq!(data.move_type.battle_type(), Some(Type::Fighting));
}

#[test]
fn check_bad_move_penalises_immunity_and_non_double_damage_into_wonder_guard_once() {
    // (target, its types, natural score, Wonder Guard score)
    let matrix = [
        (DUSKULL, [Type::Ghost, Type::Ghost], MINUS_10, MINUS_10),
        (
            MUDKIP,
            [Type::Water, Type::Water],
            UNCHANGED_SCORE,
            MINUS_10,
        ),
        (
            MR_MIME,
            [Type::Psychic, Type::Psychic],
            UNCHANGED_SCORE,
            MINUS_10,
        ),
        (
            PORYGON,
            [Type::Normal, Type::Normal],
            UNCHANGED_SCORE,
            UNCHANGED_SCORE,
        ),
        (
            TYRANITAR,
            [Type::Rock, Type::Dark],
            UNCHANGED_SCORE,
            MINUS_10,
        ),
    ];
    // Machop's same-type bonus moves the exactly-double total the predicate
    // compares against.
    for user_species in [TREECKO, MACHOP] {
        let user = mon(user_species, &[MoveId::LOW_KICK]);
        for (species, types, natural, guarded) in matrix {
            let defender = target(species);
            assert_eq!(defender.types(), types, "{species:?}");
            assert_ne!(ai_get_ability(&defender), Ok(AbilityId::WONDER_GUARD));
            assert_eq!(
                bad_move(&user, &defender),
                natural,
                "{user_species:?} into {species:?}"
            );
            assert_eq!(
                bad_move(&user, &with_wonder_guard(defender)),
                guarded,
                "{user_species:?} into Wonder Guard {species:?}"
            );
        }
    }
}

#[test]
fn an_immune_wonder_guard_target_costs_ten_only_from_the_effect_row() {
    let dex = Dex::new();
    let user = mon(TREECKO, &[MoveId::LOW_KICK]);
    let shedinja = target(SHEDINJA);
    assert_eq!(ai_get_ability(&shedinja), Ok(AbilityId::WONDER_GUARD));

    // Power 1 jumps the prologue's chart and ability block, so only the effect
    // row penalises, and only once.
    let (mut scores, rng) = initialized(&user);
    assert_eq!(
        score_bad_move_prologue(&dex, &mut scores, 0, MoveId::LOW_KICK, &user, &shedinja),
        Ok(false)
    );
    rng.assert_exhausted();
    assert_eq!(scores.values[0], UNCHANGED_SCORE);
    assert_eq!(bad_move(&user, &shedinja), MINUS_10);
}

#[test]
fn check_viability_has_no_low_kick_branch() {
    let user = mon(TREECKO, &[MoveId::LOW_KICK]);
    // A neutral target and a mirror at equal Speed.
    for defender in [target(MUDKIP), target(TREECKO)] {
        for start in [UNCHANGED_SCORE, MINUS_10] {
            let (mut scores, mut rng) = initialized(&user);
            scores.values[0] = start;
            score_viability(
                &Dex::new(),
                &mut scores,
                0,
                MoveId::LOW_KICK,
                &user,
                &defender,
                crate::pokemon::MOVE_NONE,
                &mut rng,
            )
            .unwrap();
            rng.assert_exhausted();
            assert_eq!(scores.values[0], start);
        }
    }
}

#[test]
fn setup_first_turn_leaves_low_kick_alone_without_a_draw() {
    let user = mon(TREECKO, &[MoveId::LOW_KICK]);
    for turn in [0, 1, u8::MAX] {
        for start in [UNCHANGED_SCORE, MINUS_10] {
            let (mut scores, mut rng) = initialized(&user);
            scores.values[0] = start;
            score_first_turn_setup(
                &Dex::new(),
                &mut scores,
                0,
                MoveId::LOW_KICK,
                turn,
                &mut rng,
            )
            .unwrap();
            rng.assert_exhausted();
            assert_eq!(scores.values[0], start, "turn {turn}");
        }
    }
}

#[test]
fn low_kick_is_never_compared_by_power_and_adds_none_for_other_moves() {
    // `get_how_powerful_move_is` answers `MOVE_POWER_OTHER` for a power-1 move
    // and treats its slot as 0 damage in another move's comparison
    // (`src/battle_ai_script_commands.c:1185`-`:1236`).
    let dex = Dex::new();
    let user = mon_at(TREECKO, 1, &[MoveId::LOW_KICK, MoveId::POUND]);
    let defender = mon_at(TYRANITAR, 100, &[MoveId::POUND]);
    let damage =
        |move_id| estimated_damage(&dex, move_id, &user, &defender, PERCENT_SCALE).unwrap();
    // Were its slot simulated, Low Kick would outdamage Pound here.
    assert!(damage(MoveId::LOW_KICK) > damage(MoveId::POUND));

    let (scores, rng) = initialized(&user);
    let compare =
        |slot, move_id| compare_move_power(&dex, &scores, slot, move_id, &user, &defender).unwrap();
    assert_eq!(compare(0, MoveId::LOW_KICK), PowerComparison::NotComparable);
    assert_eq!(compare(1, MoveId::POUND), PowerComparison::Strongest);
    rng.assert_exhausted();
}

/// Scores slot 0 under `AI_TryToFaint` from `start`, requiring exactly the
/// scripted `rolls` to be drawn.
fn try_to_faint(defender: &BattlePokemon, start: i8, rolls: &[u16]) -> i8 {
    let user = mon(TREECKO, &[MoveId::LOW_KICK]);
    let mut rng = SequenceRng::new([0; INIT_DRAWS].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    scores.values[0] = start;
    score_try_to_faint(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::LOW_KICK,
        &user,
        defender,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    scores.values[0]
}

#[test]
fn try_to_faint_never_simulates_low_kick_damage() {
    let mut one_hp = target(MUDKIP);
    one_hp.apply_damage(one_hp.current_hp() - 1);
    assert_eq!(try_to_faint(&one_hp, UNCHANGED_SCORE, &[]), UNCHANGED_SCORE);
}

#[test]
fn try_to_faint_takes_the_quadruple_effective_roll_despite_power_one() {
    let defender = target(TYRANITAR);
    assert_eq!(
        try_to_faint(&defender, UNCHANGED_SCORE, &[79]),
        UNCHANGED_SCORE
    );
    assert_eq!(try_to_faint(&defender, UNCHANGED_SCORE, &[80]), PLUS_2);
    // The script reads the draw's low byte: 0x0150 is 80.
    assert_eq!(try_to_faint(&defender, UNCHANGED_SCORE, &[0x0150]), PLUS_2);

    let guarded = with_wonder_guard(target(TYRANITAR));
    let after_bad_move = bad_move(&mon(TREECKO, &[MoveId::LOW_KICK]), &guarded);
    assert_eq!(after_bad_move, MINUS_10);
    assert_eq!(try_to_faint(&guarded, after_bad_move, &[79]), MINUS_10);
    assert_eq!(
        try_to_faint(&guarded, after_bad_move, &[80]),
        MINUS_10_PLUS_2
    );
}

#[test]
fn every_scoring_flag_combination_admits_low_kick_scoring() {
    let dex = Dex::new();
    for mask in 0_u8..16 {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::LOW_KICK, flags_for(mask)),
            Ok(()),
            "mask {mask:#06b}"
        );
    }
}

#[test]
fn admitting_low_kick_leaves_sonic_boom_check_bad_move_only() {
    assert_eq!(
        ensure_scoreable(
            &Dex::new(),
            MoveId::SONIC_BOOM,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY)
        ),
        Err(BattleError::UnscoreableMoveEffect(MoveId::SONIC_BOOM)),
    );
}

#[test]
fn the_chooser_adds_no_draw_for_low_kicks_row() {
    let enemy = mon(TREECKO, &[MoveId::LOW_KICK]);
    let choose = |player: &BattlePokemon, flags, turn, rolls: &[u16]| {
        let mut rng = SequenceRng::new(
            [0; INIT_DRAWS]
                .into_iter()
                .chain(rolls.iter().copied())
                .chain([0]),
        );
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            player,
            flags,
            turn,
            crate::pokemon::MOVE_NONE,
            &mut rng,
        );
        rng.assert_exhausted();
        action
    };
    for turn in [0, 1] {
        assert_eq!(
            choose(&target(MUDKIP), flags_for(0b1111), turn, &[]),
            Ok(EnemyAction::Move(0))
        );
    }
    // Into a quadruple weakness `AI_TryToFaint` spends its one generic roll.
    assert_eq!(
        choose(&target(TYRANITAR), flags_for(0b1111), 1, &[0]),
        Ok(EnemyAction::Move(0))
    );
}

#[test]
fn the_chooser_passes_over_a_low_kick_that_cannot_touch_the_target() {
    let enemy = mon(TREECKO, &[MoveId::LOW_KICK, MoveId::ROCK_THROW]);
    for tie_break in [0, 1] {
        let mut rng = SequenceRng::new([0, 0, 0, 0, tie_break]);
        assert_eq!(
            choose_trainer_action(
                &Dex::new(),
                &enemy,
                &target(SHEDINJA),
                AiFlags::CHECK_BAD_MOVE,
                1,
                crate::pokemon::MOVE_NONE,
                &mut rng,
            ),
            Ok(EnemyAction::Move(1))
        );
        rng.assert_exhausted();
    }
}

#[test]
fn battle_admission_still_refuses_low_kick_before_any_draw() {
    let dex = Dex::new();
    let refusal = Err(BattleError::UnsupportedMoveEffect(MoveId::LOW_KICK));
    for mask in 0_u8..16 {
        assert_eq!(
            ensure_move_playable(&dex, MoveId::LOW_KICK, flags_for(mask)),
            refusal,
            "mask {mask:#06b}"
        );
    }

    // On the lead, then on a reserve.
    for moves in [
        &[MoveId::LOW_KICK][..],
        &[MoveId::POUND, MoveId::LOW_KICK][..],
    ] {
        let party: Vec<_> = moves
            .iter()
            .map(std::slice::from_ref)
            .map(|moves| TrainerPartyMon {
                species: TREECKO,
                level: LEVEL,
                moves,
                personality: 0,
                held_item: ItemId::NONE,
            })
            .collect();
        assert_eq!(
            ensure_trainer_party_startable(&dex, &target(MUDKIP), MAY_ROUTE_103_MUDKIP, &party),
            refusal
        );

        let enemies = moves
            .iter()
            .map(|&move_id| mon(TREECKO, &[move_id]))
            .collect();
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            Battle::new_trainer(
                Dex::new(),
                target(MUDKIP),
                MAY_ROUTE_103_MUDKIP,
                enemies,
                &mut rng,
            )
            .map(|_| ()),
            refusal
        );
        assert_eq!(rng.draws(), 0);
    }
}
