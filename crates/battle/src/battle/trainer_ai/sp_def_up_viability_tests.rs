//! `AI_CV_SpDefUp` (`data/battle_ai_scripts.s:986`-`:1025`) scoring for Amnesia
//! (`EFFECT_SPECIAL_DEFENSE_UP_2`).
//!
//! Upstream compares the user's raw Special Defense stage (`0..=12`, neutral
//! `6`); the crate stores the signed offset, so raw `r` is offset `r - 6`. Every
//! roll is `Random() % 256 < threshold` (`if_random_less_than`), so only the low
//! byte counts. Unlike the Defense row, a physical last move costs two points at
//! once and a special one takes the two rolls.
//!
//! The target is a Water-type Mudkip, so neither the off-type physical move
//! (Tackle, Normal) nor the off-type special move (Ember, Fire) can be
//! satisfied by the target's own typing.

use super::{
    choose_trainer_action, ensure_scoreable, score_viability, MoveScores, ScoreableEffect,
    FIRST_TURN,
};
use crate::battle::ai_move_history::MOVE_UNAVAILABLE;
use crate::battle::opponent_ai::EnemyAction;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, Stats, MAX_MON_MOVES, MOVE_NONE};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::AiFlags;
use assets::{MoveEffect, MoveId, MoveType, SpeciesId, Type};

const LEVEL: u8 = 5;
const MAX_HP: u32 = 100;
const UNCHANGED: i8 = 100;
const FULL_HP_BONUS: i8 = 102;
const ONE_PENALTY: i8 = 99;
const TWO_PENALTIES: i8 = 98;
const THREE_PENALTIES: i8 = 97;

/// Raw stage 8 is offset +2; raw stage 9 is offset +3.
const RAW_8_OFFSET: i8 = 2;
const RAW_9_OFFSET: i8 = 3;
const RAW_12_OFFSET: i8 = 6;
const RAW_0_OFFSET: i8 = -6;

/// `Random() % 256 < 128` skips the full-HP bonus.
const BELOW_BONUS: u16 = 127;
const AT_BONUS: u16 = 128;
/// `Random() % 256 < 100` skips the high-stage penalty.
const BELOW_STAGE: u16 = 99;
const AT_STAGE: u16 = 100;
/// `Random() % 256 < 200` ends the script at 70% HP or more.
const BELOW_GATE: u16 = 199;
const AT_GATE: u16 = 200;
/// `Random() % 256 < 60` ends the script on the last-move rolls.
const BELOW_LAST: u16 = 59;
const AT_LAST: u16 = 60;
/// Only the low byte counts.
const HIGH_BITS: u16 = 256;

const MUDKIP: SpeciesId = SpeciesId(283);
const TORCHIC: SpeciesId = SpeciesId(280);
const MEOWTH: SpeciesId = SpeciesId(52);

/// Off-type for the Water-type target: Normal, on the physical list.
const PHYSICAL_MOVE: MoveId = MoveId::TACKLE;
/// Off-type for the Water-type target: Fire, absent from the physical list.
const SPECIAL_MOVE: MoveId = MoveId::EMBER;

/// A damaging move of each type on the upstream physical list.
const PHYSICAL_MOVES: [(MoveId, Type); 9] = [
    (MoveId::TACKLE, Type::Normal),
    (MoveId::KARATE_CHOP, Type::Fighting),
    (MoveId::POISON_STING, Type::Poison),
    (MoveId::MUD_SLAP, Type::Ground),
    (MoveId::WING_ATTACK, Type::Flying),
    (MoveId::ROCK_THROW, Type::Rock),
    (MoveId::TWINEEDLE, Type::Bug),
    (MoveId::LICK, Type::Ghost),
    (MoveId::METAL_CLAW, Type::Steel),
];

/// A damaging move of each remaining combat type.
const SPECIAL_MOVES: [(MoveId, Type); 8] = [
    (MoveId::EMBER, Type::Fire),
    (MoveId::WATER_GUN, Type::Water),
    (MoveId::VINE_WHIP, Type::Grass),
    (MoveId::THUNDER_SHOCK, Type::Electric),
    (MoveId::CONFUSION, Type::Psychic),
    (MoveId::ICE_BEAM, Type::Ice),
    (MoveId::DRAGON_CLAW, Type::Dragon),
    (MoveId::BITE, Type::Dark),
];

fn mon(species: SpeciesId, moves: Vec<MoveId>) -> BattlePokemon {
    BattlePokemon::new(&Dex::new(), species, LEVEL, Ivs::default(), 0, moves)
        .expect("test Pokemon must be dex-resident")
}

fn with_hp(pokemon: BattlePokemon, hp: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp: MAX_HP,
        ..pokemon.stats()
    };
    pokemon.with_cached_stats(stats, hp)
}

fn user_at(sp_defense_offset: i8, hp: u32) -> BattlePokemon {
    let mut user = with_hp(mon(MUDKIP, vec![MoveId::AMNESIA]), hp);
    set_stage(
        &mut user,
        ChangedStat::SpDefense,
        StatStage::new(sp_defense_offset).unwrap(),
    );
    user
}

fn target_of(species: SpeciesId) -> BattlePokemon {
    mon(species, vec![MoveId::TACKLE])
}

/// Scores Amnesia through `AI_CheckViability` against a `target_species` target
/// whose last chosen move is `last_move`, feeding `rolls` after the
/// simulated-damage initialisation, and asserts the script drew all of them.
fn score_against(
    sp_defense_offset: i8,
    hp: u32,
    target_species: SpeciesId,
    last_move: MoveId,
    rolls: &[u16],
) -> i8 {
    let user = user_at(sp_defense_offset, hp);
    assert_eq!(
        ensure_scoreable(&Dex::new(), MoveId::AMNESIA, AiFlags::CHECK_VIABILITY),
        Ok(()),
        "Amnesia must be admitted"
    );
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::AMNESIA,
        &user,
        &target_of(target_species),
        last_move,
        &mut rng,
    )
    .unwrap();
    assert_eq!(
        rng.draws(),
        MAX_MON_MOVES + rolls.len(),
        "offset {sp_defense_offset}, {hp} HP, last move {last_move:?} must draw exactly {} \
         roll(s)",
        rolls.len()
    );
    rng.assert_exhausted();
    scores.values[0]
}

fn viability_score(sp_defense_offset: i8, hp: u32, last_move: MoveId, rolls: &[u16]) -> i8 {
    score_against(sp_defense_offset, hp, MUDKIP, last_move, rolls)
}

/// Amnesia is the two-stage raise, and neither test last move shares a type
/// with the Water-type target.
fn assert_fixture_is_off_type() {
    let dex = Dex::new();
    assert_eq!(
        dex.move_data(MoveId::AMNESIA).unwrap().effect,
        MoveEffect::SPECIAL_DEFENSE_UP_2
    );
    let target_types = dex.species(MUDKIP).unwrap().types;
    for (move_id, on_physical_list) in [(PHYSICAL_MOVE, true), (SPECIAL_MOVE, false)] {
        let MoveType::Battle(move_type) = dex.move_data(move_id).unwrap().move_type else {
            panic!("{move_id:?} must have a combat type");
        };
        assert!(dex.move_data(move_id).unwrap().power > 0, "{move_id:?}");
        assert!(!target_types.contains(&move_type), "{move_id:?}");
        assert_eq!(
            PHYSICAL_MOVES.iter().any(|(_, t)| *t == move_type),
            on_physical_list,
            "{move_id:?}"
        );
    }
}

#[test]
fn check_viability_admits_amnesia_but_other_scripts_keep_their_admission() {
    assert_fixture_is_off_type();
    let dex = Dex::new();
    for flags in [
        AiFlags::CHECK_VIABILITY,
        AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
        AiFlags::CHECK_VIABILITY.union(AiFlags::TRY_TO_FAINT),
        AiFlags::CHECK_BAD_MOVE,
        AiFlags::TRY_TO_FAINT,
        AiFlags::NONE,
    ] {
        assert_eq!(ensure_scoreable(&dex, MoveId::AMNESIA, flags), Ok(()));
    }
    // Raw first-turn setup lists this effect and that row is not ported.
    for flags in [
        AiFlags::SETUP_FIRST_TURN,
        AiFlags::CHECK_VIABILITY.union(AiFlags::SETUP_FIRST_TURN),
    ] {
        assert_eq!(
            ensure_scoreable(&dex, MoveId::AMNESIA, flags),
            Err(BattleError::UnscoreableMoveEffect(MoveId::AMNESIA)),
            "{flags:?}"
        );
    }
    // The unused one-stage effect shares the label upstream but has no ported row.
    let one_stage =
        ScoreableEffect::from_raw(MoveEffect::SPECIAL_DEFENSE_UP).expect("a stat label");
    assert!(!one_stage.supported_by(AiFlags::CHECK_VIABILITY));
    assert!(!one_stage.supported_by(AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY)));
    assert!(one_stage.supported_by(AiFlags::CHECK_BAD_MOVE));
}

#[test]
fn below_raw_9_at_full_hp_rolls_for_the_bonus_at_128() {
    for offset in [RAW_0_OFFSET, 0, RAW_8_OFFSET] {
        assert_eq!(
            viability_score(offset, MAX_HP, MOVE_NONE, &[BELOW_BONUS, BELOW_GATE]),
            UNCHANGED,
            "offset {offset}"
        );
        assert_eq!(
            viability_score(offset, MAX_HP, MOVE_NONE, &[AT_BONUS, BELOW_GATE]),
            FULL_HP_BONUS,
            "offset {offset}"
        );
    }
}

#[test]
fn a_roll_of_100_does_not_earn_the_full_hp_bonus() {
    assert_eq!(
        viability_score(RAW_8_OFFSET, MAX_HP, MOVE_NONE, &[AT_STAGE, BELOW_GATE]),
        UNCHANGED
    );
}

#[test]
fn below_raw_9_one_hp_short_of_full_takes_no_bonus_roll() {
    assert_eq!(
        viability_score(RAW_8_OFFSET, MAX_HP - 1, MOVE_NONE, &[BELOW_GATE]),
        UNCHANGED
    );
}

#[test]
fn at_raw_9_and_above_a_roll_of_100_costs_one_point_at_full_hp() {
    for offset in [RAW_9_OFFSET, RAW_12_OFFSET] {
        assert_eq!(
            viability_score(offset, MAX_HP, MOVE_NONE, &[BELOW_STAGE, BELOW_GATE]),
            UNCHANGED,
            "offset {offset}"
        );
        assert_eq!(
            viability_score(offset, MAX_HP, MOVE_NONE, &[AT_STAGE, BELOW_GATE]),
            ONE_PENALTY,
            "offset {offset}"
        );
    }
}

#[test]
fn at_raw_9_the_stage_roll_does_not_wait_for_full_hp() {
    assert_eq!(
        viability_score(RAW_9_OFFSET, 71, MOVE_NONE, &[AT_STAGE, BELOW_GATE]),
        ONE_PENALTY
    );
}

#[test]
fn a_roll_of_128_does_not_change_the_high_stage_threshold() {
    assert_eq!(
        viability_score(RAW_9_OFFSET, MAX_HP, MOVE_NONE, &[AT_BONUS, BELOW_GATE]),
        ONE_PENALTY
    );
}

#[test]
fn at_70_percent_hp_or_more_a_roll_below_200_ends_the_script() {
    for hp in [70, 71, MAX_HP - 1] {
        // Stage 6 below 9 and HP short of full: no stage roll.
        assert_eq!(
            viability_score(0, hp, PHYSICAL_MOVE, &[BELOW_GATE]),
            UNCHANGED,
            "{hp} HP"
        );
    }
    // A physical last move would cost 2 at once, so the early end is visible.
    assert_eq!(
        viability_score(0, 70, PHYSICAL_MOVE, &[AT_GATE]),
        TWO_PENALTIES
    );
}

#[test]
fn a_roll_of_200_at_70_percent_hp_falls_through_to_the_last_move() {
    assert_eq!(
        viability_score(0, 70, MOVE_NONE, &[AT_GATE, BELOW_LAST]),
        UNCHANGED
    );
    assert_eq!(
        viability_score(0, 70, MOVE_NONE, &[AT_GATE, AT_LAST]),
        TWO_PENALTIES
    );
    assert_eq!(
        viability_score(0, MAX_HP - 1, SPECIAL_MOVE, &[AT_GATE, BELOW_LAST]),
        UNCHANGED
    );
}

#[test]
fn below_70_percent_hp_skips_the_200_draw() {
    assert_eq!(viability_score(0, 69, MOVE_NONE, &[BELOW_LAST]), UNCHANGED);
    assert_eq!(viability_score(0, 69, MOVE_NONE, &[AT_LAST]), TWO_PENALTIES);
    // A roll that would end the script at 70% is the last-move roll here.
    assert_eq!(viability_score(0, 69, MOVE_NONE, &[AT_GATE]), TWO_PENALTIES);
}

#[test]
fn below_40_percent_hp_costs_two_points_without_reading_the_last_move() {
    for hp in [39, 1, 0] {
        for last_move in [PHYSICAL_MOVE, SPECIAL_MOVE, MOVE_UNAVAILABLE] {
            assert_eq!(
                viability_score(0, hp, last_move, &[]),
                TWO_PENALTIES,
                "{hp} HP after {last_move:?}"
            );
        }
    }
}

#[test]
fn at_exactly_40_percent_hp_the_last_move_decides() {
    assert_eq!(viability_score(0, 40, MOVE_NONE, &[BELOW_LAST]), UNCHANGED);
    assert_eq!(viability_score(0, 40, MOVE_NONE, &[AT_LAST]), TWO_PENALTIES);
    assert_eq!(viability_score(0, 40, PHYSICAL_MOVE, &[]), TWO_PENALTIES);
}

#[test]
fn a_high_stage_below_40_percent_hp_rolls_once_then_takes_the_low_hp_penalty() {
    assert_eq!(
        viability_score(RAW_9_OFFSET, 39, MOVE_NONE, &[BELOW_STAGE]),
        TWO_PENALTIES
    );
    assert_eq!(
        viability_score(RAW_9_OFFSET, 39, MOVE_NONE, &[AT_STAGE]),
        THREE_PENALTIES
    );
}

#[test]
fn hp_percent_is_floored_before_the_comparisons() {
    let base = user_at(0, MAX_HP);
    let stats = Stats {
        max_hp: 200,
        ..base.stats()
    };
    // 139 / 200 floors to 69, which skips the 70% draw; 141 floors to 70.
    for (hp, rolls) in [(139, vec![AT_LAST]), (141, vec![BELOW_GATE])] {
        let user = base.clone().with_cached_stats(stats, hp);
        let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
        let mut scores = MoveScores::initialize(&user, &mut rng);
        score_viability(
            &Dex::new(),
            &mut scores,
            0,
            MoveId::AMNESIA,
            &user,
            &target_of(MUDKIP),
            MOVE_NONE,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        assert_eq!(
            scores.values[0],
            if hp == 139 { TWO_PENALTIES } else { UNCHANGED },
            "{hp} HP"
        );
    }
}

#[test]
fn a_zero_power_last_move_takes_one_roll_at_60() {
    for last_move in [MOVE_NONE, MoveId::GROWL, MoveId::HARDEN] {
        assert_eq!(Dex::new().move_data(last_move).unwrap().power, 0);
        assert_eq!(
            viability_score(0, 50, last_move, &[BELOW_LAST]),
            UNCHANGED,
            "{last_move:?}"
        );
        assert_eq!(
            viability_score(0, 50, last_move, &[AT_LAST]),
            TWO_PENALTIES,
            "{last_move:?}"
        );
    }
}

#[test]
fn a_physical_damaging_last_move_costs_two_points_without_a_roll() {
    let dex = Dex::new();
    for (last_move, move_type) in PHYSICAL_MOVES {
        let data = dex.move_data(last_move).unwrap();
        assert!(data.power > 0, "{last_move:?}");
        assert_eq!(data.move_type, MoveType::Battle(move_type), "{last_move:?}");
        assert_eq!(
            viability_score(0, 50, last_move, &[]),
            TWO_PENALTIES,
            "after {last_move:?}"
        );
    }
}

#[test]
fn a_special_damaging_last_move_takes_two_rolls_at_60() {
    let dex = Dex::new();
    for (last_move, move_type) in SPECIAL_MOVES {
        let data = dex.move_data(last_move).unwrap();
        assert!(data.power > 0, "{last_move:?}");
        assert_eq!(data.move_type, MoveType::Battle(move_type), "{last_move:?}");
        let score = |rolls: &[u16]| viability_score(0, 50, last_move, rolls);
        assert_eq!(score(&[BELOW_LAST]), UNCHANGED, "{last_move:?}");
        assert_eq!(score(&[AT_LAST, BELOW_LAST]), UNCHANGED, "{last_move:?}");
        assert_eq!(score(&[AT_LAST, AT_LAST]), TWO_PENALTIES, "{last_move:?}");
    }
}

#[test]
fn the_last_moves_type_decides_not_the_targets_typing() {
    // A Normal-type target that last used a Fire move scores as special.
    assert_eq!(
        score_against(0, 50, MEOWTH, SPECIAL_MOVE, &[BELOW_LAST]),
        UNCHANGED
    );
    assert_eq!(
        score_against(0, 50, MEOWTH, SPECIAL_MOVE, &[AT_LAST, AT_LAST]),
        TWO_PENALTIES
    );
    // A Fire-type target that last used a Normal move scores as physical.
    assert_eq!(
        score_against(0, 50, TORCHIC, PHYSICAL_MOVE, &[]),
        TWO_PENALTIES
    );
}

#[test]
fn the_rolls_read_only_the_low_byte() {
    assert_eq!(
        viability_score(0, MAX_HP, MOVE_NONE, &[HIGH_BITS + BELOW_BONUS, BELOW_GATE]),
        UNCHANGED
    );
    assert_eq!(
        viability_score(0, MAX_HP, MOVE_NONE, &[HIGH_BITS + AT_BONUS, BELOW_GATE]),
        FULL_HP_BONUS
    );
    assert_eq!(
        viability_score(
            RAW_9_OFFSET,
            MAX_HP,
            MOVE_NONE,
            &[HIGH_BITS + BELOW_STAGE, BELOW_GATE]
        ),
        UNCHANGED
    );
    assert_eq!(
        viability_score(
            RAW_9_OFFSET,
            MAX_HP,
            MOVE_NONE,
            &[HIGH_BITS + AT_STAGE, BELOW_GATE]
        ),
        ONE_PENALTY
    );
    assert_eq!(
        viability_score(0, 70, PHYSICAL_MOVE, &[HIGH_BITS + BELOW_GATE]),
        UNCHANGED
    );
    assert_eq!(
        viability_score(0, 70, PHYSICAL_MOVE, &[HIGH_BITS + AT_GATE]),
        TWO_PENALTIES
    );
    assert_eq!(
        viability_score(0, 50, MOVE_NONE, &[HIGH_BITS + BELOW_LAST]),
        UNCHANGED
    );
    assert_eq!(
        viability_score(0, 50, MOVE_NONE, &[HIGH_BITS + AT_LAST]),
        TWO_PENALTIES
    );
    assert_eq!(
        viability_score(
            0,
            50,
            SPECIAL_MOVE,
            &[HIGH_BITS + AT_LAST, HIGH_BITS + BELOW_LAST]
        ),
        UNCHANGED
    );
}

#[test]
fn scoring_continues_in_script_order_after_the_stage_roll() {
    // Stage penalty, then the 70% gate falls through, then both last-move rolls fail.
    assert_eq!(
        viability_score(
            RAW_9_OFFSET,
            MAX_HP,
            SPECIAL_MOVE,
            &[AT_STAGE, AT_GATE, AT_LAST, AT_LAST]
        ),
        THREE_PENALTIES
    );
    // Stage penalty, then the gate falls through to a physical last move.
    assert_eq!(
        viability_score(RAW_9_OFFSET, MAX_HP, PHYSICAL_MOVE, &[AT_STAGE, AT_GATE]),
        THREE_PENALTIES
    );
    // Full-HP bonus, then the gate falls through to the zero-power roll.
    assert_eq!(
        viability_score(0, MAX_HP, MOVE_NONE, &[AT_BONUS, AT_GATE, AT_LAST]),
        UNCHANGED
    );
}

#[test]
fn an_invalid_history_id_keeps_the_checked_dex_error_only_when_read() {
    let user = user_at(0, 50);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    assert_eq!(
        score_viability(
            &Dex::new(),
            &mut scores,
            0,
            MoveId::AMNESIA,
            &user,
            &target_of(MUDKIP),
            MOVE_UNAVAILABLE,
            &mut rng,
        ),
        Err(BattleError::UnknownMove(MOVE_UNAVAILABLE))
    );
    // The low-HP penalty and the 70% early end never read the last move.
    assert_eq!(
        viability_score(0, 70, MOVE_UNAVAILABLE, &[BELOW_GATE]),
        UNCHANGED
    );
}

#[test]
fn only_the_users_special_defense_stage_is_read() {
    let mut user = user_at(0, MAX_HP);
    set_stage(&mut user, ChangedStat::Defense, StatStage::MAX);
    set_stage(&mut user, ChangedStat::Attack, StatStage::MAX);
    let mut foe = target_of(MUDKIP);
    set_stage(&mut foe, ChangedStat::SpDefense, StatStage::MAX);
    let mut rng = SequenceRng::new([0, 0, 0, 0, AT_BONUS, BELOW_GATE]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::AMNESIA,
        &user,
        &foe,
        MOVE_NONE,
        &mut rng,
    )
    .unwrap();
    rng.assert_exhausted();
    assert_eq!(scores.values[0], FULL_HP_BONUS);
}

#[test]
fn the_chooser_spends_the_amnesia_draws_before_the_tie_break() {
    let enemy = with_hp(mon(MUDKIP, vec![MoveId::AMNESIA, MoveId::TACKLE]), 50);
    let choose = |last_move: MoveId, rolls: &[u16], tie_break: u16| {
        let mut rng = SequenceRng::new(
            [0; MAX_MON_MOVES]
                .into_iter()
                .chain(rolls.iter().copied())
                .chain([tie_break]),
        );
        let action = choose_trainer_action(
            &Dex::new(),
            &enemy,
            &target_of(MUDKIP),
            AiFlags::CHECK_VIABILITY,
            FIRST_TURN,
            last_move,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        action
    };
    // Amnesia keeps 100 and ties Tackle, so the tie-break picks either slot.
    assert_eq!(choose(MOVE_NONE, &[BELOW_LAST], 0), EnemyAction::Move(0));
    assert_eq!(choose(MOVE_NONE, &[BELOW_LAST], 1), EnemyAction::Move(1));
    // Amnesia drops to 98, so Tackle wins whatever the tie-break says.
    assert_eq!(choose(MOVE_NONE, &[AT_LAST], 0), EnemyAction::Move(1));
    assert_eq!(choose(PHYSICAL_MOVE, &[], 0), EnemyAction::Move(1));
}
