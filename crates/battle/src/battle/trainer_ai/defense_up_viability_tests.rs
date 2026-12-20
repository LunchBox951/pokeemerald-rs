//! `AI_CV_DefenseUp` (`data/battle_ai_scripts.s:915`-`:954`) scoring.
//!
//! Upstream compares the user's raw Defense stage (`0..=12`, neutral `6`); the
//! crate stores the signed offset, so raw `r` is offset `r - 6`. Every roll is
//! `Random() % 256 < threshold` (`if_random_less_than`), so only the low byte
//! counts.

use super::{choose_trainer_action, ensure_scoreable, score_viability, MoveScores, FIRST_TURN};
use crate::battle::opponent_ai::EnemyAction;
use crate::battle::trainer::{fixed_ivs, trainer_data, TrainerContext};
use crate::battle::{Battle, BattleKind, BattlerSide, LastLandedMove};
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs, Stats, MAX_MON_MOVES, MOVE_NONE};
use crate::script_rng::SequenceRng;
use crate::stat_change::{set_stage, ChangedStat};
use crate::stat_stage::StatStage;
use assets::trainers::{AiFlags, TrainerId};
use assets::{MoveEffect, MoveId, MoveType, SpeciesId, Type};

use crate::battle::ai_move_history::MOVE_UNAVAILABLE;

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
const TREECKO: SpeciesId = SpeciesId(277);
const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

/// One-stage Harden and Withdraw, two-stage Barrier, Acid Armor and Iron Defense.
const DEFENSE_UP_MOVES: [MoveId; 5] = [
    MoveId::HARDEN,
    MoveId::WITHDRAW,
    MoveId::BARRIER,
    MoveId::ACID_ARMOR,
    MoveId::IRON_DEFENSE,
];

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
const NON_PHYSICAL_MOVES: [(MoveId, Type); 8] = [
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

fn user_at(move_id: MoveId, defense_offset: i8, hp: u32) -> BattlePokemon {
    let mut user = with_hp(mon(MUDKIP, vec![move_id]), hp);
    set_stage(
        &mut user,
        ChangedStat::Defense,
        StatStage::new(defense_offset).unwrap(),
    );
    user
}

fn target_of(species: SpeciesId) -> BattlePokemon {
    mon(species, vec![MoveId::TACKLE])
}

/// Scores `move_id` through `AI_CheckViability` against a `target_species`
/// target whose last chosen move is `last_move`, feeding `rolls` after the
/// simulated-damage initialisation, and asserts the script drew all of them.
fn score_against(
    move_id: MoveId,
    defense_offset: i8,
    hp: u32,
    target_species: SpeciesId,
    last_move: MoveId,
    rolls: &[u16],
) -> i8 {
    let user = user_at(move_id, defense_offset, hp);
    assert_eq!(
        ensure_scoreable(&Dex::new(), move_id, AiFlags::CHECK_VIABILITY),
        Ok(()),
        "{move_id:?} must be admitted"
    );
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES].into_iter().chain(rolls.iter().copied()));
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        move_id,
        &user,
        &target_of(target_species),
        last_move,
        &mut rng,
    )
    .unwrap();
    assert_eq!(
        rng.draws(),
        MAX_MON_MOVES + rolls.len(),
        "{move_id:?} at offset {defense_offset}, {hp} HP, last move {last_move:?} must draw \
         exactly {} roll(s)",
        rolls.len()
    );
    rng.assert_exhausted();
    scores.values[0]
}

fn viability_score(
    move_id: MoveId,
    defense_offset: i8,
    hp: u32,
    last_move: MoveId,
    rolls: &[u16],
) -> i8 {
    score_against(move_id, defense_offset, hp, MUDKIP, last_move, rolls)
}

fn for_each_defense_up_move(check: impl Fn(MoveId)) {
    let dex = Dex::new();
    let mut effects = Vec::new();
    for move_id in DEFENSE_UP_MOVES {
        let effect = dex.move_data(move_id).unwrap().effect;
        assert!(
            matches!(effect, MoveEffect::DEFENSE_UP | MoveEffect::DEFENSE_UP_2),
            "{move_id:?}"
        );
        effects.push(effect);
        check(move_id);
    }
    assert!(effects.contains(&MoveEffect::DEFENSE_UP));
    assert!(effects.contains(&MoveEffect::DEFENSE_UP_2));
}

#[test]
fn check_viability_admits_defense_up_but_other_scripts_keep_their_admission() {
    let dex = Dex::new();
    for_each_defense_up_move(|move_id| {
        for flags in [
            AiFlags::CHECK_VIABILITY,
            AiFlags::CHECK_BAD_MOVE.union(AiFlags::CHECK_VIABILITY),
            AiFlags::CHECK_VIABILITY.union(AiFlags::TRY_TO_FAINT),
            AiFlags::CHECK_BAD_MOVE,
            AiFlags::TRY_TO_FAINT,
            AiFlags::NONE,
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Ok(()),
                "{move_id:?}"
            );
        }
        // Raw first-turn setup lists these effects and that row is not ported.
        for flags in [
            AiFlags::SETUP_FIRST_TURN,
            AiFlags::CHECK_VIABILITY.union(AiFlags::SETUP_FIRST_TURN),
        ] {
            assert_eq!(
                ensure_scoreable(&dex, move_id, flags),
                Err(BattleError::UnscoreableMoveEffect(move_id)),
                "{move_id:?} {flags:?}"
            );
        }
    });
}

#[test]
fn below_raw_9_at_full_hp_rolls_for_the_bonus_at_128() {
    for_each_defense_up_move(|move_id| {
        for offset in [RAW_0_OFFSET, 0, RAW_8_OFFSET] {
            assert_eq!(
                viability_score(
                    move_id,
                    offset,
                    MAX_HP,
                    MOVE_NONE,
                    &[BELOW_BONUS, BELOW_GATE]
                ),
                UNCHANGED,
                "{move_id:?} offset {offset}"
            );
            assert_eq!(
                viability_score(move_id, offset, MAX_HP, MOVE_NONE, &[AT_BONUS, BELOW_GATE]),
                FULL_HP_BONUS,
                "{move_id:?} offset {offset}"
            );
        }
    });
}

#[test]
fn a_roll_of_100_does_not_earn_the_full_hp_bonus() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(
                move_id,
                RAW_8_OFFSET,
                MAX_HP,
                MOVE_NONE,
                &[AT_STAGE, BELOW_GATE]
            ),
            UNCHANGED
        );
    });
}

#[test]
fn below_raw_9_one_hp_short_of_full_takes_no_bonus_roll() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(move_id, RAW_8_OFFSET, MAX_HP - 1, MOVE_NONE, &[BELOW_GATE]),
            UNCHANGED
        );
    });
}

#[test]
fn at_raw_9_and_above_a_roll_of_100_costs_one_point_at_full_hp() {
    for_each_defense_up_move(|move_id| {
        for offset in [RAW_9_OFFSET, RAW_12_OFFSET] {
            assert_eq!(
                viability_score(
                    move_id,
                    offset,
                    MAX_HP,
                    MOVE_NONE,
                    &[BELOW_STAGE, BELOW_GATE]
                ),
                UNCHANGED,
                "{move_id:?} offset {offset}"
            );
            assert_eq!(
                viability_score(move_id, offset, MAX_HP, MOVE_NONE, &[AT_STAGE, BELOW_GATE]),
                ONE_PENALTY,
                "{move_id:?} offset {offset}"
            );
        }
    });
}

#[test]
fn at_raw_9_the_stage_roll_does_not_wait_for_full_hp() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(
                move_id,
                RAW_9_OFFSET,
                71,
                MOVE_NONE,
                &[AT_STAGE, BELOW_GATE]
            ),
            ONE_PENALTY
        );
    });
}

#[test]
fn a_roll_of_128_does_not_change_the_high_stage_threshold() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(
                move_id,
                RAW_9_OFFSET,
                MAX_HP,
                MOVE_NONE,
                &[AT_BONUS, BELOW_GATE]
            ),
            ONE_PENALTY
        );
    });
}

#[test]
fn at_70_percent_hp_or_more_a_roll_below_200_ends_the_script() {
    for_each_defense_up_move(|move_id| {
        for hp in [70, 71, MAX_HP - 1] {
            // Stage 6 below 9 and HP short of full: no stage roll.
            assert_eq!(
                viability_score(move_id, 0, hp, MoveId::EMBER, &[BELOW_GATE]),
                UNCHANGED,
                "{move_id:?} {hp} HP"
            );
        }
        // A special damaging last move would cost 2, so the early end is visible.
        assert_eq!(
            viability_score(move_id, 0, 70, MoveId::EMBER, &[AT_GATE]),
            TWO_PENALTIES
        );
    });
}

#[test]
fn a_roll_of_200_at_70_percent_hp_falls_through_to_the_last_move() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(move_id, 0, 70, MOVE_NONE, &[AT_GATE, BELOW_LAST]),
            UNCHANGED
        );
        assert_eq!(
            viability_score(move_id, 0, 70, MOVE_NONE, &[AT_GATE, AT_LAST]),
            TWO_PENALTIES
        );
        assert_eq!(
            viability_score(
                move_id,
                0,
                MAX_HP - 1,
                MoveId::TACKLE,
                &[AT_GATE, BELOW_LAST]
            ),
            UNCHANGED
        );
    });
}

#[test]
fn below_70_percent_hp_skips_the_200_draw() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(move_id, 0, 69, MOVE_NONE, &[BELOW_LAST]),
            UNCHANGED
        );
        assert_eq!(
            viability_score(move_id, 0, 69, MOVE_NONE, &[AT_LAST]),
            TWO_PENALTIES
        );
        // A roll that would end the script at 70% would take the 40% branch here.
        assert_eq!(
            viability_score(move_id, 0, 69, MOVE_NONE, &[AT_GATE]),
            TWO_PENALTIES
        );
    });
}

#[test]
fn below_40_percent_hp_costs_two_points_without_reading_the_last_move() {
    for_each_defense_up_move(|move_id| {
        for hp in [39, 1, 0] {
            assert_eq!(
                viability_score(move_id, 0, hp, MoveId::TACKLE, &[]),
                TWO_PENALTIES,
                "{move_id:?} {hp} HP"
            );
        }
    });
}

#[test]
fn at_exactly_40_percent_hp_the_last_move_decides() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(move_id, 0, 40, MOVE_NONE, &[BELOW_LAST]),
            UNCHANGED
        );
        assert_eq!(
            viability_score(move_id, 0, 40, MOVE_NONE, &[AT_LAST]),
            TWO_PENALTIES
        );
    });
}

#[test]
fn a_high_stage_below_40_percent_hp_rolls_once_then_takes_the_low_hp_penalty() {
    for_each_defense_up_move(|move_id| {
        assert_eq!(
            viability_score(move_id, RAW_9_OFFSET, 39, MOVE_NONE, &[BELOW_STAGE]),
            TWO_PENALTIES
        );
        assert_eq!(
            viability_score(move_id, RAW_9_OFFSET, 39, MOVE_NONE, &[AT_STAGE]),
            THREE_PENALTIES
        );
    });
}

#[test]
fn hp_percent_is_floored_before_the_comparisons() {
    let base = user_at(MoveId::HARDEN, 0, MAX_HP);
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
            MoveId::HARDEN,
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
    for_each_defense_up_move(|move_id| {
        for last_move in [MOVE_NONE, MoveId::GROWL, MoveId::HARDEN] {
            assert_eq!(Dex::new().move_data(last_move).unwrap().power, 0);
            assert_eq!(
                viability_score(move_id, 0, 50, last_move, &[BELOW_LAST]),
                UNCHANGED,
                "{last_move:?}"
            );
            assert_eq!(
                viability_score(move_id, 0, 50, last_move, &[AT_LAST]),
                TWO_PENALTIES,
                "{last_move:?}"
            );
        }
    });
}

#[test]
fn a_non_physical_damaging_last_move_costs_two_points_without_a_roll() {
    let dex = Dex::new();
    for_each_defense_up_move(|move_id| {
        for (last_move, move_type) in NON_PHYSICAL_MOVES {
            let data = dex.move_data(last_move).unwrap();
            assert!(data.power > 0, "{last_move:?}");
            assert_eq!(data.move_type, MoveType::Battle(move_type), "{last_move:?}");
            assert_eq!(
                viability_score(move_id, 0, 50, last_move, &[]),
                TWO_PENALTIES,
                "{move_id:?} after {last_move:?}"
            );
        }
    });
}

#[test]
fn a_physical_damaging_last_move_takes_two_rolls_at_60() {
    let dex = Dex::new();
    for_each_defense_up_move(|move_id| {
        for (last_move, move_type) in PHYSICAL_MOVES {
            let data = dex.move_data(last_move).unwrap();
            assert!(data.power > 0, "{last_move:?}");
            assert_eq!(data.move_type, MoveType::Battle(move_type), "{last_move:?}");
            let score = |rolls: &[u16]| viability_score(move_id, 0, 50, last_move, rolls);
            assert_eq!(score(&[BELOW_LAST]), UNCHANGED, "{last_move:?}");
            assert_eq!(score(&[AT_LAST, BELOW_LAST]), UNCHANGED, "{last_move:?}");
            assert_eq!(score(&[AT_LAST, AT_LAST]), TWO_PENALTIES, "{last_move:?}");
        }
    });
}

#[test]
fn the_last_moves_type_decides_not_the_targets_typing() {
    // A Normal-type target that last used a Fire move scores as special.
    assert_eq!(
        score_against(MoveId::HARDEN, 0, 50, MEOWTH, MoveId::EMBER, &[]),
        TWO_PENALTIES
    );
    // A Fire-type target that last used a Normal move scores as physical.
    assert_eq!(
        score_against(
            MoveId::HARDEN,
            0,
            50,
            TORCHIC,
            MoveId::TACKLE,
            &[BELOW_LAST]
        ),
        UNCHANGED
    );
    assert_eq!(
        score_against(
            MoveId::HARDEN,
            0,
            50,
            TORCHIC,
            MoveId::TACKLE,
            &[AT_LAST, AT_LAST]
        ),
        TWO_PENALTIES
    );
}

#[test]
fn the_rolls_read_only_the_low_byte() {
    let move_id = MoveId::HARDEN;
    assert_eq!(
        viability_score(
            move_id,
            0,
            MAX_HP,
            MOVE_NONE,
            &[HIGH_BITS + BELOW_BONUS, BELOW_GATE]
        ),
        UNCHANGED
    );
    assert_eq!(
        viability_score(
            move_id,
            0,
            MAX_HP,
            MOVE_NONE,
            &[HIGH_BITS + AT_BONUS, BELOW_GATE]
        ),
        FULL_HP_BONUS
    );
    assert_eq!(
        viability_score(
            move_id,
            RAW_9_OFFSET,
            MAX_HP,
            MOVE_NONE,
            &[HIGH_BITS + BELOW_STAGE, BELOW_GATE]
        ),
        UNCHANGED
    );
    assert_eq!(
        viability_score(
            move_id,
            RAW_9_OFFSET,
            MAX_HP,
            MOVE_NONE,
            &[HIGH_BITS + AT_STAGE, BELOW_GATE]
        ),
        ONE_PENALTY
    );
    assert_eq!(
        viability_score(move_id, 0, 70, MoveId::EMBER, &[HIGH_BITS + BELOW_GATE]),
        UNCHANGED
    );
    assert_eq!(
        viability_score(move_id, 0, 70, MoveId::EMBER, &[HIGH_BITS + AT_GATE]),
        TWO_PENALTIES
    );
    assert_eq!(
        viability_score(move_id, 0, 50, MOVE_NONE, &[HIGH_BITS + BELOW_LAST]),
        UNCHANGED
    );
    assert_eq!(
        viability_score(move_id, 0, 50, MOVE_NONE, &[HIGH_BITS + AT_LAST]),
        TWO_PENALTIES
    );
    assert_eq!(
        viability_score(
            move_id,
            0,
            50,
            MoveId::TACKLE,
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
            MoveId::HARDEN,
            RAW_9_OFFSET,
            MAX_HP,
            MoveId::TACKLE,
            &[AT_STAGE, AT_GATE, AT_LAST, AT_LAST]
        ),
        THREE_PENALTIES
    );
    // Full-HP bonus, then the gate falls through to the zero-power roll.
    assert_eq!(
        viability_score(
            MoveId::HARDEN,
            0,
            MAX_HP,
            MOVE_NONE,
            &[AT_BONUS, AT_GATE, AT_LAST]
        ),
        UNCHANGED
    );
}

#[test]
fn an_invalid_history_id_keeps_the_checked_dex_error_only_when_read() {
    let user = user_at(MoveId::HARDEN, 0, 50);
    let mut rng = SequenceRng::new([0; MAX_MON_MOVES]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    assert_eq!(
        score_viability(
            &Dex::new(),
            &mut scores,
            0,
            MoveId::HARDEN,
            &user,
            &target_of(MUDKIP),
            MOVE_UNAVAILABLE,
            &mut rng,
        ),
        Err(BattleError::UnknownMove(MOVE_UNAVAILABLE))
    );
    // The low-HP penalty and the 70% early end never read the last move.
    assert_eq!(
        viability_score(MoveId::HARDEN, 0, 39, MOVE_UNAVAILABLE, &[]),
        TWO_PENALTIES
    );
    assert_eq!(
        viability_score(MoveId::HARDEN, 0, 70, MOVE_UNAVAILABLE, &[BELOW_GATE]),
        UNCHANGED
    );
}

#[test]
fn only_the_users_defense_stage_is_read() {
    let mut user = user_at(MoveId::HARDEN, 0, MAX_HP);
    set_stage(&mut user, ChangedStat::SpDefense, StatStage::MAX);
    set_stage(&mut user, ChangedStat::Attack, StatStage::MAX);
    let mut foe = target_of(MUDKIP);
    set_stage(&mut foe, ChangedStat::Defense, StatStage::MAX);
    let mut rng = SequenceRng::new([0, 0, 0, 0, AT_BONUS, BELOW_GATE]);
    let mut scores = MoveScores::initialize(&user, &mut rng);
    score_viability(
        &Dex::new(),
        &mut scores,
        0,
        MoveId::HARDEN,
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
fn the_chooser_spends_the_defense_up_draws_before_the_tie_break() {
    let enemy = with_hp(mon(MUDKIP, vec![MoveId::HARDEN, MoveId::TACKLE]), 50);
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
    // Harden keeps 100 and ties Tackle, so the tie-break picks either slot.
    assert_eq!(choose(MOVE_NONE, &[BELOW_LAST], 0), EnemyAction::Move(0));
    assert_eq!(choose(MOVE_NONE, &[BELOW_LAST], 1), EnemyAction::Move(1));
    // Harden drops to 98, so Tackle wins whatever the tie-break says.
    assert_eq!(choose(MOVE_NONE, &[AT_LAST], 0), EnemyAction::Move(1));
    assert_eq!(choose(MoveId::EMBER, &[], 0), EnemyAction::Move(1));
}

/// A trainer battle whose enemy runs `CHECK_VIABILITY` with Harden and Tackle at
/// 69% HP, against a Meowth player.
fn battle_with_harden() -> Battle {
    let dex = Dex::new();
    let player = BattlePokemon::new(
        &dex,
        MEOWTH,
        50,
        fixed_ivs(255),
        0,
        vec![MoveId::TACKLE, MoveId::FOCUS_ENERGY],
    )
    .expect("dex-resident");
    let opener = BattlePokemon::new(&dex, TREECKO, 50, fixed_ivs(255), 0, vec![MoveId::TACKLE])
        .expect("dex-resident");
    let mut data = *trainer_data(MAY_ROUTE_103_MUDKIP).expect("known trainer");
    data.ai_flags = AiFlags::CHECK_VIABILITY;
    struct ZeroRng;
    impl BattleRng for ZeroRng {
        fn next_u16(&mut self) -> u16 {
            0
        }
    }
    let mut battle = Battle::new_trainer(
        dex,
        player,
        MAY_ROUTE_103_MUDKIP,
        vec![opener],
        &mut ZeroRng,
    )
    .expect("a valid battle");
    battle.kind = BattleKind::Trainer(TrainerContext::new(MAY_ROUTE_103_MUDKIP, &data, Vec::new()));
    battle.enemy = with_hp(mon(TREECKO, vec![MoveId::HARDEN, MoveId::TACKLE]), 69);
    battle
}

fn choose_in_battle(
    battle: &mut Battle,
    rolls: &[u16],
    tie_break: u16,
) -> Result<EnemyAction, BattleError> {
    let mut rng = SequenceRng::new(
        [0; MAX_MON_MOVES]
            .into_iter()
            .chain(rolls.iter().copied())
            .chain([tie_break]),
    );
    let action = battle.choose_enemy_action(&mut rng);
    if action.is_ok() {
        rng.assert_exhausted();
    }
    action
}

#[test]
fn the_chooser_call_site_passes_the_targets_last_chosen_move_not_its_landed_move() {
    let player = BattlerSide::Player.index();

    // Chose Tackle (physical), last hit by Ember: one physical roll pair, Harden survives.
    let mut battle = battle_with_harden();
    battle.battler_states[player].record_chosen_move(Some(MoveId::TACKLE));
    battle.battler_states[player].record_move_end(
        BattlerSide::Enemy,
        true,
        LastLandedMove::Move(MoveId::EMBER),
    );
    assert_eq!(
        choose_in_battle(&mut battle, &[BELOW_LAST], 0),
        Ok(EnemyAction::Move(0))
    );

    // Chose Ember (special), last hit by Tackle: Harden loses two points with no roll.
    let mut battle = battle_with_harden();
    battle.battler_states[player].record_chosen_move(Some(MoveId::EMBER));
    battle.battler_states[player].record_move_end(
        BattlerSide::Enemy,
        true,
        LastLandedMove::Move(MoveId::TACKLE),
    );
    assert_eq!(
        choose_in_battle(&mut battle, &[], 0),
        Ok(EnemyAction::Move(1))
    );

    // Never acted: MOVE_NONE has zero power, whatever landed on the player.
    let mut battle = battle_with_harden();
    battle.battler_states[player].record_move_end(
        BattlerSide::Enemy,
        true,
        LastLandedMove::Move(MoveId::EMBER),
    );
    assert_eq!(
        choose_in_battle(&mut battle, &[BELOW_LAST], 0),
        Ok(EnemyAction::Move(0))
    );

    // A stopped action leaves MOVE_UNAVAILABLE, which the checked Dex refuses.
    let mut battle = battle_with_harden();
    battle.battler_states[player].record_chosen_move(None);
    assert_eq!(
        choose_in_battle(&mut battle, &[], 0),
        Err(BattleError::UnknownMove(MOVE_UNAVAILABLE))
    );
}
