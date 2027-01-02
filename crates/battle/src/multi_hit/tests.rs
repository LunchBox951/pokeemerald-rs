use super::{
    ensure_resolvable, is_multi_hit_effect, resolve_multi_hit, roll_hit_count,
    spend_multi_hit_effect_chance_draw, MultiHitAdmission, EFFECT_DOUBLE_HIT, EFFECT_MULTI_HIT,
    EFFECT_TWINEEDLE, FIXED_DOUBLE_HIT_COUNT, MAX_HITS, MIN_HITS,
};
use crate::ability::suppresses_critical_hits;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{damage_core, HitOutcome};
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::secondary::SecondaryApplication;
use assets::species::AbilityId;
use assets::{MoveId, SpeciesId};

const DOUBLE_SLAP: MoveId = MoveId::DOUBLE_SLAP;
const FURY_ATTACK: MoveId = MoveId::FURY_ATTACK;
const TACKLE: MoveId = MoveId::TACKLE;
const DOUBLE_KICK: MoveId = MoveId::DOUBLE_KICK;
const BONEMERANG: MoveId = MoveId::BONEMERANG;
const TWINEEDLE: MoveId = MoveId::TWINEEDLE;
const TRIPLE_KICK: MoveId = MoveId::TRIPLE_KICK;
const BONEMERANG_MISS_DRAW: u16 = 90;
/// `MOVE_BONE_RUSH`: `EFFECT_MULTI_HIT`, Ground, 80 accuracy.
const BONE_RUSH: MoveId = MoveId::BONE_RUSH;
const BULBASAUR: SpeciesId = SpeciesId(1);
const SQUIRTLE: SpeciesId = SpeciesId(7);
const ANORITH: SpeciesId = SpeciesId(390);
/// `SPECIES_GASTLY`: Levitate in its primary (and only) ability slot.
const GASTLY: SpeciesId = SpeciesId(92);
const TEST_LEVEL: u8 = 5;
const ACCURACY_HIT_DRAW: u16 = 0;
const DOUBLE_SLAP_MISS_DRAW: u16 = 85;
const BONE_RUSH_MISS_DRAW: u16 = 80;
const TWO_HIT_COUNT_DRAW: u16 = 0;
const NON_CRITICAL_DRAW: u16 = 1;
const FULL_DAMAGE_DRAW: u16 = 0;
const TEST_PERSONALITY: u32 = 0;
const ADMISSION_DRAWS_WITH_ONE_COUNT_ROLL: usize = 2;
const ORDINARY_DRAWS_PER_HIT: usize = 2;
const CRITICAL_SUPPRESSED_DRAWS_PER_HIT: usize = 1;

const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};

fn mon(dex: &Dex, species: SpeciesId, moves: Vec<MoveId>) -> BattlePokemon {
    BattlePokemon::new(dex, species, TEST_LEVEL, MAX_IVS, TEST_PERSONALITY, moves).unwrap()
}

#[test]
fn only_effect_multi_hit_is_accepted() {
    let dex = Dex::new();
    for move_id in [DOUBLE_SLAP, FURY_ATTACK] {
        assert_eq!(dex.move_data(move_id).unwrap().effect, EFFECT_MULTI_HIT);
        assert!(is_multi_hit_effect(dex.move_data(move_id).unwrap().effect));
        assert_eq!(ensure_resolvable(&dex, move_id), Ok(()));
    }
    assert_eq!(
        ensure_resolvable(&dex, TACKLE),
        Err(BattleError::UnsupportedMoveEffect(TACKLE))
    );
}

#[test]
fn hit_count_offsets_zero_and_one_settle_in_one_draw() {
    for (first_hit_offset, expected_hits) in [(0u16, 2u8), (1, 3)] {
        let mut rng = SequenceRng::new([first_hit_offset]);
        assert_eq!(roll_hit_count(&mut rng), expected_hits);
        assert_eq!(rng.draws(), 1, "offset {first_hit_offset} must settle");
    }
}

#[test]
fn hit_count_offsets_two_and_three_redraw_before_setting_the_count() {
    for first_hit_offset in [2u16, 3] {
        for (second_hit_offset, expected_hits) in [(0u16, 2u8), (1, 3), (2, 4), (3, 5)] {
            let mut rng = SequenceRng::new([first_hit_offset, second_hit_offset]);
            assert_eq!(
                roll_hit_count(&mut rng),
                expected_hits,
                "offsets {first_hit_offset} then {second_hit_offset}"
            );
            assert_eq!(rng.draws(), 2);
        }
    }
}

#[test]
fn hit_count_uses_only_the_low_two_bits_of_each_draw() {
    let draw_with_zero_low_bits = !0b11;
    let mut rng = SequenceRng::new([draw_with_zero_low_bits]);
    assert_eq!(roll_hit_count(&mut rng), 2);
    assert_eq!(rng.draws(), 1);
}

#[test]
fn all_low_bit_pairs_produce_the_expected_hit_count_distribution() {
    let mut counts = [0u32; MAX_HITS as usize + 1];
    for first_hit_offset in 0u16..4 {
        for second_hit_offset in 0u16..4 {
            let mut rng = SequenceRng::new([first_hit_offset, second_hit_offset]);
            let hits = roll_hit_count(&mut rng);
            assert!((MIN_HITS..=MAX_HITS).contains(&hits));
            counts[hits as usize] += 1;
        }
    }
    let expected_counts = [(2usize, 6u32), (3, 6), (4, 2), (5, 2)];
    for (hits, expected_count) in expected_counts {
        assert_eq!(counts[hits], expected_count, "{hits} hits");
    }
}

#[test]
fn admission_draws_accuracy_once_then_draws_the_hit_count() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![DOUBLE_SLAP]);
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);

    let mut missed_move = SequenceRng::new([DOUBLE_SLAP_MISS_DRAW]);
    assert_eq!(
        resolve_multi_hit(&dex, DOUBLE_SLAP, &attacker, &defender, &mut missed_move).unwrap(),
        MultiHitAdmission::Failed(HitOutcome::Miss)
    );
    assert_eq!(missed_move.draws(), 1);

    let mut one_draw_hit_count = SequenceRng::new([ACCURACY_HIT_DRAW, TWO_HIT_COUNT_DRAW]);
    assert_eq!(
        resolve_multi_hit(
            &dex,
            DOUBLE_SLAP,
            &attacker,
            &defender,
            &mut one_draw_hit_count
        )
        .unwrap(),
        MultiHitAdmission::Admitted { hit_limit: 2 }
    );
    assert_eq!(one_draw_hit_count.draws(), 2);

    let mut two_draw_hit_count = SequenceRng::new([ACCURACY_HIT_DRAW, 3, 3]);
    assert_eq!(
        resolve_multi_hit(
            &dex,
            DOUBLE_SLAP,
            &attacker,
            &defender,
            &mut two_draw_hit_count
        )
        .unwrap(),
        MultiHitAdmission::Admitted { hit_limit: 5 }
    );
    assert_eq!(two_draw_hit_count.draws(), 3);
}

#[test]
fn epilogue_spends_exactly_one_effect_chance_draw_per_move_and_selects_nothing() {
    let dex = Dex::new();
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    assert_eq!(
        dex.move_data(DOUBLE_SLAP).unwrap().secondary_effect_chance,
        0
    );
    for had_effect in [true, false] {
        for value in [0u16, 99, u16::MAX] {
            let mut rng = SequenceRng::new([value]);
            assert_eq!(
                spend_multi_hit_effect_chance_draw(
                    &dex,
                    DOUBLE_SLAP,
                    AbilityId::NONE,
                    had_effect,
                    &defender,
                    &mut rng
                ),
                Ok(SecondaryApplication::None)
            );
            assert_eq!(rng.draws(), 1);
        }
    }
}

#[test]
fn a_rejected_move_draws_nothing() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![DOUBLE_SLAP]);
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    let mut rng = SequenceRng::new([]);
    assert_eq!(
        resolve_multi_hit(&dex, TACKLE, &attacker, &defender, &mut rng),
        Err(BattleError::UnsupportedMoveEffect(TACKLE))
    );
    assert_eq!(rng.draws(), 0);
}

#[test]
fn a_battle_armor_defender_drops_every_processed_hit_by_one_draw() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![DOUBLE_SLAP]);

    let ordinary_defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    let admission_draws = [ACCURACY_HIT_DRAW, TWO_HIT_COUNT_DRAW];
    let ordinary_per_hit_draws = [
        NON_CRITICAL_DRAW,
        FULL_DAMAGE_DRAW,
        NON_CRITICAL_DRAW,
        FULL_DAMAGE_DRAW,
    ];
    let mut ordinary_rng =
        SequenceRng::new(admission_draws.into_iter().chain(ordinary_per_hit_draws));
    let hits = resolve_multi_hit(
        &dex,
        DOUBLE_SLAP,
        &attacker,
        &ordinary_defender,
        &mut ordinary_rng,
    )
    .unwrap();
    let MultiHitAdmission::Admitted { hit_limit: hits } = hits else {
        panic!("the scripted accuracy draw must land");
    };
    assert_eq!(hits, 2);
    for _ in 0..hits {
        damage_core(
            &dex,
            DOUBLE_SLAP,
            &attacker,
            &ordinary_defender,
            false,
            &mut ordinary_rng,
        )
        .unwrap();
    }
    assert_eq!(
        ordinary_rng.draws(),
        ADMISSION_DRAWS_WITH_ONE_COUNT_ROLL + ORDINARY_DRAWS_PER_HIT * usize::from(hits),
        "ordinary defender: critical and damage draw per hit"
    );

    let battle_armor_defender = mon(&dex, ANORITH, vec![TACKLE]);
    assert!(suppresses_critical_hits(battle_armor_defender.ability()));
    let damage_draws_without_critical_rolls = [FULL_DAMAGE_DRAW, FULL_DAMAGE_DRAW];
    let mut battle_armor_rng = SequenceRng::new(
        admission_draws
            .into_iter()
            .chain(damage_draws_without_critical_rolls),
    );
    let hits = resolve_multi_hit(
        &dex,
        DOUBLE_SLAP,
        &attacker,
        &battle_armor_defender,
        &mut battle_armor_rng,
    )
    .unwrap();
    let MultiHitAdmission::Admitted { hit_limit: hits } = hits else {
        panic!("the scripted accuracy draw must land");
    };
    assert_eq!(hits, 2);
    for _ in 0..hits {
        let outcome = damage_core(
            &dex,
            DOUBLE_SLAP,
            &attacker,
            &battle_armor_defender,
            false,
            &mut battle_armor_rng,
        )
        .unwrap();
        assert!(
            matches!(
                outcome,
                HitOutcome::Hit {
                    is_critical: false,
                    ..
                }
            ),
            "{outcome:?}"
        );
    }
    assert_eq!(
        battle_armor_rng.draws(),
        ADMISSION_DRAWS_WITH_ONE_COUNT_ROLL + CRITICAL_SUPPRESSED_DRAWS_PER_HIT * usize::from(hits),
        "Battle Armor defender: damage draw only per hit"
    );
}

/// A multi-hit move that fails its one accuracy check still runs
/// `CheckWonderGuardAndLevitate` (`battle_script_commands.c:1175-1186`), whose
/// Levitate branch returns the Ground-miss result before the type scan
/// (`:1435-1443`). The hit count is never rolled, so the failed roll remains a
/// single draw.
#[test]
fn a_missed_multi_hit_move_against_levitate_reports_levitate_without_a_count_draw() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![BONE_RUSH]);
    let levitate_defender = mon(&dex, GASTLY, vec![TACKLE]);
    assert_eq!(levitate_defender.ability(), AbilityId::LEVITATE);
    let mut rng = SequenceRng::new([BONE_RUSH_MISS_DRAW]);

    assert_eq!(
        resolve_multi_hit(&dex, BONE_RUSH, &attacker, &levitate_defender, &mut rng).unwrap(),
        MultiHitAdmission::Failed(HitOutcome::LevitateBlocked)
    );
    assert_eq!(rng.draws(), 1, "a failed roll never rolls the hit count");
}

#[test]
fn both_double_hit_moves_are_accepted() {
    let dex = Dex::new();
    for move_id in [DOUBLE_KICK, BONEMERANG] {
        assert_eq!(dex.move_data(move_id).unwrap().effect, EFFECT_DOUBLE_HIT);
        assert!(is_multi_hit_effect(dex.move_data(move_id).unwrap().effect));
        assert_eq!(ensure_resolvable(&dex, move_id), Ok(()));
    }
}

/// `setmultihitcounter 2` sets the limit with no `Random()` call, so a landed
/// fixed move spends exactly its accuracy draw.
#[test]
fn a_fixed_two_hit_move_is_admitted_on_one_draw_with_no_hit_count_roll() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![DOUBLE_KICK, BONEMERANG]);
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    for move_id in [DOUBLE_KICK, BONEMERANG] {
        // A single scripted draw: a second draw would exhaust the sequence.
        let mut rng = SequenceRng::new([ACCURACY_HIT_DRAW]);
        assert_eq!(
            resolve_multi_hit(&dex, move_id, &attacker, &defender, &mut rng).unwrap(),
            MultiHitAdmission::Admitted {
                hit_limit: FIXED_DOUBLE_HIT_COUNT
            }
        );
        assert_eq!(rng.draws(), 1, "{move_id:?}");
    }
    assert_eq!(FIXED_DOUBLE_HIT_COUNT, 2);
}

/// The hit limit is a constant even when the draw that would have been a
/// count roll is a value that selects five hits for a variable-count move.
#[test]
fn a_fixed_two_hit_limit_ignores_any_following_draws() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![DOUBLE_KICK]);
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    let mut rng = SequenceRng::new([ACCURACY_HIT_DRAW, 3, 3]);
    assert_eq!(
        resolve_multi_hit(&dex, DOUBLE_KICK, &attacker, &defender, &mut rng).unwrap(),
        MultiHitAdmission::Admitted { hit_limit: 2 }
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn a_missed_fixed_two_hit_move_draws_only_accuracy() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![BONEMERANG]);
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    let mut rng = SequenceRng::new([BONEMERANG_MISS_DRAW]);
    assert_eq!(
        resolve_multi_hit(&dex, BONEMERANG, &attacker, &defender, &mut rng).unwrap(),
        MultiHitAdmission::Failed(HitOutcome::Miss)
    );
    assert_eq!(rng.draws(), 1);
}

/// A missed Bonemerang into Levitate keeps the classified Levitate verdict,
/// still on the single accuracy draw.
#[test]
fn a_missed_bonemerang_against_levitate_reports_levitate_on_one_draw() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![BONEMERANG]);
    let levitate_defender = mon(&dex, GASTLY, vec![TACKLE]);
    let mut rng = SequenceRng::new([BONEMERANG_MISS_DRAW]);
    assert_eq!(
        resolve_multi_hit(&dex, BONEMERANG, &attacker, &levitate_defender, &mut rng).unwrap(),
        MultiHitAdmission::Failed(HitOutcome::LevitateBlocked)
    );
    assert_eq!(rng.draws(), 1);
}

#[test]
fn the_epilogue_spends_one_effect_chance_draw_for_a_fixed_two_hit_move() {
    let dex = Dex::new();
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    for move_id in [DOUBLE_KICK, BONEMERANG] {
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_multi_hit_effect_chance_draw(
                &dex,
                move_id,
                AbilityId::NONE,
                true,
                &defender,
                &mut rng
            ),
            Ok(SecondaryApplication::None)
        );
        assert_eq!(rng.draws(), 1, "{move_id:?}");
    }
}

/// Twineedle's `setmultihitcounter 2` is a literal: it admits after the one
/// accuracy draw with a limit of two and no hit-count draw
/// (`data/battle_scripts_1.s:1075`-`:1083`, `src/battle_script_commands.c:7139`-`:7143`).
#[test]
fn twineedle_admits_with_a_fixed_limit_of_two_and_no_count_draw() {
    let dex = Dex::new();
    let attacker = mon(&dex, BULBASAUR, vec![TWINEEDLE]);
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    assert_eq!(dex.move_data(TWINEEDLE).unwrap().effect, EFFECT_TWINEEDLE);
    assert!(is_multi_hit_effect(EFFECT_TWINEEDLE));
    assert_eq!(ensure_resolvable(&dex, TWINEEDLE), Ok(()));

    let mut rng = SequenceRng::new([ACCURACY_HIT_DRAW]);
    assert_eq!(
        resolve_multi_hit(&dex, TWINEEDLE, &attacker, &defender, &mut rng).unwrap(),
        MultiHitAdmission::Admitted {
            hit_limit: FIXED_DOUBLE_HIT_COUNT
        }
    );
    assert_eq!(rng.draws(), 1);
}

/// The ordinary-hit resolver cannot run Twineedle as a single strike: its
/// script is the multi-hit loop, not `BattleScript_EffectHit`.
#[test]
fn twineedle_is_not_admitted_by_the_ordinary_hit_resolver() {
    let dex = Dex::new();
    assert_eq!(
        crate::hit::ensure_resolvable(&dex, TWINEEDLE),
        Err(BattleError::UnsupportedMoveEffect(TWINEEDLE))
    );
}

#[test]
fn triple_kick_is_not_a_multi_hit_effect() {
    let dex = Dex::new();
    assert!(!is_multi_hit_effect(
        dex.move_data(TRIPLE_KICK).unwrap().effect
    ));
    assert_eq!(
        ensure_resolvable(&dex, TRIPLE_KICK),
        Err(BattleError::UnsupportedMoveEffect(TRIPLE_KICK))
    );
}

/// `Cmd_seteffectwithchance` compares `Random() % 100` with the move's 20%
/// chance (`src/battle_script_commands.c:2923`-`:2930`).
#[test]
fn the_twineedle_epilogue_poisons_on_a_passing_draw_and_a_landed_strike() {
    let dex = Dex::new();
    let defender = mon(&dex, SQUIRTLE, vec![TACKLE]);
    for (draw, had_effect, expected) in [
        (19, true, SecondaryApplication::Poison),
        (119, true, SecondaryApplication::Poison),
        (20, true, SecondaryApplication::None),
        (120, true, SecondaryApplication::None),
        (19, false, SecondaryApplication::None),
    ] {
        let mut rng = SequenceRng::new([draw]);
        assert_eq!(
            spend_multi_hit_effect_chance_draw(
                &dex,
                TWINEEDLE,
                AbilityId::NONE,
                had_effect,
                &defender,
                &mut rng
            ),
            Ok(expected),
            "draw {draw}, had_effect {had_effect}"
        );
        assert_eq!(rng.draws(), 1);
    }
}

#[test]
fn the_twineedle_epilogue_reports_no_poison_for_a_guarded_target() {
    let dex = Dex::new();
    let ekans = mon(&dex, SpeciesId(23), vec![TACKLE]);
    let mut poisoned = mon(&dex, SQUIRTLE, vec![TACKLE]);
    poisoned.set_status1(crate::status1::Status1::Burned);
    for defender in [ekans, poisoned] {
        let mut rng = SequenceRng::new([0]);
        assert_eq!(
            spend_multi_hit_effect_chance_draw(
                &dex,
                TWINEEDLE,
                AbilityId::NONE,
                true,
                &defender,
                &mut rng
            ),
            Ok(SecondaryApplication::None)
        );
        assert_eq!(rng.draws(), 1);
    }
}
