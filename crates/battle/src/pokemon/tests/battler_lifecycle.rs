//! [`BattlePokemon`] construction, validation, derived accessors, turn-order
//! speed, and the damage/heal/faint/reset lifecycle.

use super::super::{
    compute_stats, BattlePokemon, Evs, Ivs, MoveSlot, StatStages, Stats, MAX_IV, MAX_LEVEL,
    MAX_MON_MOVES, MIN_LEVEL, MOVE_NONE, SPECIES_NONE, SPECIES_OLD_UNOWN_B, SPECIES_OLD_UNOWN_Z,
    SPECIES_SHEDINJA,
};
use super::shared::{
    sample_mon, BULBASAUR, FIRST_UNREPRESENTABLE_IV, HARDY_PERSONALITY, MAX_IVS, TACKLE,
};
use crate::ability::LIQUID_OOZE;
use crate::badge_boosts::BadgeBoosts;
use crate::damage::MoveCategory;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::nature::Nature;
use crate::stat_change::CLEAR_BODY;
use crate::stat_stage::StatStage;
use crate::status1::Status1;
use assets::{AbilityId, MoveId, SpeciesId, SpeciesTable, Type};

const TACKLE_BASE_PP: u8 = 35;
const SCRATCH: MoveId = MoveId::SCRATCH;
const TENTACOOL: SpeciesId = SpeciesId(72);
const ZIGZAGOON: SpeciesId = SpeciesId(288);
const PICKUP: AbilityId = AbilityId::PICKUP;
/// Old-Unown reserved range and its real neighbours (`include/constants/species.h:255-283`).
const PINNED_OLD_UNOWN_B: u16 = 252;
const PINNED_OLD_UNOWN_Z: u16 = 276;
const OLD_UNOWN_INTERIOR: SpeciesId = SpeciesId(260);
const CELEBI: SpeciesId = SpeciesId(251);
const TREECKO: SpeciesId = SpeciesId(277);
/// Upstream derives nature as `personality % 25` (`src/pokemon.c:5498`); Adamant is id 3.
const ADAMANT_NATURE_ID: u32 = 3;
const HARDY_NATURE_ID: u32 = 0;
const ADAMANT_PERSONALITY: u32 = ADAMANT_NATURE_ID;
const PERSONALITY_NATURE_CYCLE: u32 = 25;
const WRAPPED_ADAMANT_PERSONALITY: u32 = ADAMANT_PERSONALITY + PERSONALITY_NATURE_CYCLE;
/// Upstream level range (`include/constants/pokemon.h:145-146`) and move-slot
/// count (`include/constants/global.h:82`).
const PINNED_MIN_LEVEL: u8 = 1;
const PINNED_MAX_LEVEL: u8 = 100;
const PINNED_MAX_MON_MOVES: usize = 4;
/// `SPECIES_MACHOP`: Guts in its primary ability slot.
const MACHOP: SpeciesId = SpeciesId(66);
/// `SPECIES_MILOTIC`: Marvel Scale in its primary (and only) ability slot.
const MILOTIC: SpeciesId = SpeciesId(329);
/// `SPECIES_REMORAID`: Hustle in its primary (and only) ability slot.
const REMORAID: SpeciesId = SpeciesId(223);

#[test]
fn new_starts_at_full_hp_with_neutral_stages() {
    let dex = Dex::new();
    let mon = sample_mon(&dex);
    assert_eq!(mon.current_hp(), mon.stats().max_hp);
    assert!(!mon.is_fainted());
    assert_eq!(mon.stages(), StatStages::default());
    assert_eq!(
        mon.moves(),
        [MoveSlot {
            move_id: TACKLE,
            pp: TACKLE_BASE_PP,
        }]
    );
    assert_eq!(mon.move_at(0), Some(TACKLE));
    assert_eq!(mon.move_at(1), None);
}

#[test]
fn new_rejects_empty_and_overfull_movesets() {
    let dex = Dex::new();
    assert_eq!(
        BattlePokemon::new(&dex, BULBASAUR, 5, Ivs::default(), 0, vec![]),
        Err(BattleError::InvalidMoveCount(0))
    );
    assert_eq!(
        MAX_MON_MOVES, PINNED_MAX_MON_MOVES,
        "the overfull fixture must not shrink with production's capacity"
    );
    let overfull_count = PINNED_MAX_MON_MOVES + 1;
    assert_eq!(
        BattlePokemon::new(
            &dex,
            BULBASAUR,
            5,
            Ivs::default(),
            0,
            vec![TACKLE; overfull_count]
        ),
        Err(BattleError::InvalidMoveCount(overfull_count))
    );
    assert!(
        BattlePokemon::new(
            &dex,
            BULBASAUR,
            5,
            Ivs::default(),
            0,
            vec![TACKLE; PINNED_MAX_MON_MOVES]
        )
        .is_ok(),
        "a full four-slot moveset is legal"
    );
}

#[test]
fn new_rejects_move_none_placeholder_slots() {
    let dex = Dex::new();
    assert_eq!(
        BattlePokemon::new(
            &dex,
            BULBASAUR,
            5,
            Ivs::default(),
            0,
            vec![MOVE_NONE, TACKLE]
        ),
        Err(BattleError::PlaceholderMove(0))
    );
    assert_eq!(
        BattlePokemon::new(&dex, BULBASAUR, 5, Ivs::default(), 0, vec![MOVE_NONE]),
        Err(BattleError::PlaceholderMove(0))
    );
}

#[test]
fn new_rejects_levels_outside_the_upstream_range() {
    let dex = Dex::new();
    let build = |level| BattlePokemon::new(&dex, BULBASAUR, level, Ivs::default(), 0, vec![TACKLE]);
    assert_eq!(
        (MIN_LEVEL, MAX_LEVEL),
        (PINNED_MIN_LEVEL, PINNED_MAX_LEVEL),
        "the rejected and accepted levels must not move with production's range"
    );
    let below_minimum = 0;
    let above_maximum = 101;
    assert_eq!(
        build(below_minimum),
        Err(BattleError::InvalidLevel(below_minimum))
    );
    assert_eq!(
        build(above_maximum),
        Err(BattleError::InvalidLevel(above_maximum))
    );
    assert_eq!(build(u8::MAX), Err(BattleError::InvalidLevel(u8::MAX)));
    assert!(build(PINNED_MIN_LEVEL).is_ok());
    assert!(build(PINNED_MAX_LEVEL).is_ok());
}

#[test]
fn new_rejects_ivs_above_the_five_bit_maximum() {
    let dex = Dex::new();
    let build = |ivs| BattlePokemon::new(&dex, BULBASAUR, 5, ivs, 0, vec![TACKLE]);
    for over in [
        Ivs {
            hp: FIRST_UNREPRESENTABLE_IV,
            ..Ivs::default()
        },
        Ivs {
            sp_defense: u8::MAX,
            ..Ivs::default()
        },
    ] {
        assert!(matches!(build(over), Err(BattleError::InvalidIv(_))));
    }
    assert_eq!(
        build(Ivs {
            speed: FIRST_UNREPRESENTABLE_IV,
            ..Ivs::default()
        }),
        Err(BattleError::InvalidIv(FIRST_UNREPRESENTABLE_IV))
    );
    assert!(build(MAX_IVS).is_ok(), "31 across the board is legal");
}

#[test]
fn new_reports_unknown_species_and_moves() {
    let dex = Dex::new();
    let bad_species = SpeciesId(SpeciesTable::LEN_U16);
    assert_eq!(
        BattlePokemon::new(&dex, bad_species, 5, Ivs::default(), 0, vec![TACKLE]),
        Err(BattleError::UnknownSpecies(bad_species))
    );

    let bad_move = MoveId(60_000);
    assert_eq!(
        BattlePokemon::new(&dex, BULBASAUR, 5, Ivs::default(), 0, vec![bad_move]),
        Err(BattleError::UnknownMove(bad_move))
    );
}

#[test]
fn new_rejects_the_species_none_placeholder() {
    let dex = Dex::new();
    assert_eq!(
        BattlePokemon::new(&dex, SPECIES_NONE, 5, Ivs::default(), 0, vec![TACKLE]),
        Err(BattleError::PlaceholderSpecies)
    );
}

#[test]
fn new_rejects_the_old_unown_reserved_range_but_not_its_neighbours() {
    let dex = Dex::new();
    assert_eq!(
        (SPECIES_OLD_UNOWN_B.0, SPECIES_OLD_UNOWN_Z.0),
        (PINNED_OLD_UNOWN_B, PINNED_OLD_UNOWN_Z),
        "the neighbour fixtures must not move with production's reserved range"
    );
    for species in [
        SpeciesId(PINNED_OLD_UNOWN_B),
        OLD_UNOWN_INTERIOR,
        SpeciesId(PINNED_OLD_UNOWN_Z),
    ] {
        assert_eq!(
            BattlePokemon::new(&dex, species, 5, Ivs::default(), 0, vec![TACKLE]),
            Err(BattleError::PlaceholderSpecies),
            "reserved id {} must be refused",
            species.0
        );
    }
    for species in [CELEBI, TREECKO] {
        assert!(
            BattlePokemon::new(&dex, species, 5, Ivs::default(), 0, vec![TACKLE]).is_ok(),
            "real neighbour id {} must construct",
            species.0
        );
    }
}

#[test]
fn nature_is_derived_from_the_personality_value() {
    let dex = Dex::new();
    let build = |personality| {
        BattlePokemon::new(&dex, BULBASAUR, 5, MAX_IVS, personality, vec![TACKLE]).unwrap()
    };
    let adamant = build(ADAMANT_PERSONALITY);
    assert_eq!(adamant.nature(), Nature::Adamant);
    let bulbasaur = dex.species(BULBASAUR).unwrap();
    assert_eq!(
        adamant.stats(),
        compute_stats(BULBASAUR, bulbasaur, 5, Nature::Adamant, MAX_IVS)
    );
    assert_eq!(build(WRAPPED_ADAMANT_PERSONALITY).nature(), Nature::Adamant);
    assert_eq!(build(HARDY_NATURE_ID).nature(), Nature::Hardy);
}

#[test]
fn ability_is_derived_from_the_personality_parity() {
    let dex = Dex::new();
    let build = |species: SpeciesId, personality: u32| {
        BattlePokemon::new(&dex, species, 5, MAX_IVS, personality, vec![TACKLE]).unwrap()
    };
    let even_personality = 0x88;
    let odd_personality = even_personality + 1;
    assert_eq!(build(TENTACOOL, even_personality).ability(), CLEAR_BODY);
    assert_eq!(build(TENTACOOL, odd_personality).ability(), LIQUID_OOZE);
    assert_eq!(build(ZIGZAGOON, even_personality).ability(), PICKUP);
    assert_eq!(build(ZIGZAGOON, odd_personality).ability(), PICKUP);
    assert_eq!(build(ZIGZAGOON, odd_personality).ability_slot(), 0);
    assert_eq!(build(TENTACOOL, odd_personality).ability_slot(), 1);
}

#[test]
fn apply_damage_saturates_at_zero_and_marks_fainted() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    let max_hp = mon.stats().max_hp;
    mon.apply_damage(max_hp + 1000);
    assert_eq!(mon.current_hp(), 0);
    assert!(mon.is_fainted());
}

#[test]
fn new_gives_shedinja_one_max_hp_regardless_of_level_or_ivs() {
    let dex = Dex::new();
    let mon = BattlePokemon::new(&dex, SPECIES_SHEDINJA, 20, MAX_IVS, 0, vec![SCRATCH])
        .expect("Shedinja at level 20 with Scratch is representable");
    assert_eq!(mon.stats().max_hp, 1);
    assert_eq!(mon.current_hp(), 1);
    assert!(!mon.is_fainted());
}

#[test]
fn reconciling_experience_keeps_shedinja_at_one_max_hp_across_a_level_up() {
    let dex = Dex::new();
    let mut mon = BattlePokemon::new(&dex, SPECIES_SHEDINJA, 20, MAX_IVS, 0, vec![SCRATCH])
        .expect("Shedinja at level 20 with Scratch is representable");
    let growth_rate = dex.species(SPECIES_SHEDINJA).unwrap().growth_rate;
    let level_25_experience = assets::experience_for_level(growth_rate, 25).unwrap();

    mon.reconcile_saved_experience(level_25_experience);

    assert_eq!(mon.level(), 25, "fixture sanity: the level moved");
    assert_eq!(
        mon.stats().max_hp,
        1,
        "max HP stays pinned across the level-up"
    );
    assert_eq!(mon.current_hp(), 1, "still alive at Shedinja's one point");
    assert!(!mon.is_fainted());
}

#[test]
fn attacking_and_defending_stat_select_by_category() {
    let dex = Dex::new();
    let mon = sample_mon(&dex);
    assert_eq!(
        mon.attacking_stat(MoveCategory::Physical),
        (mon.stats().attack, StatStage::NEUTRAL)
    );
    assert_eq!(
        mon.attacking_stat(MoveCategory::Special),
        (mon.stats().sp_attack, StatStage::NEUTRAL)
    );
    assert_eq!(
        mon.defending_stat(MoveCategory::Physical),
        (mon.stats().defense, StatStage::NEUTRAL)
    );
    assert_eq!(
        mon.defending_stat(MoveCategory::Special),
        (mon.stats().sp_defense, StatStage::NEUTRAL)
    );
}

#[test]
fn attacking_stat_raises_a_hustle_holders_physical_attack() {
    let dex = Dex::new();
    let mon = BattlePokemon::new(&dex, REMORAID, 5, MAX_IVS, 0, vec![TACKLE]).unwrap();
    assert_eq!(mon.ability(), AbilityId::HUSTLE);
    let raw_attack = mon.stats().attack;
    let boosted_attack = 150 * raw_attack / 100;

    assert_eq!(
        mon.attacking_stat(MoveCategory::Physical),
        (boosted_attack, StatStage::NEUTRAL),
        "a Hustle holder's physical Attack is raised 150%, unconditional on status"
    );
    assert_eq!(
        mon.attacking_stat(MoveCategory::Special),
        (mon.stats().sp_attack, StatStage::NEUTRAL),
        "Hustle never touches Special Attack"
    );
}

#[test]
fn attacking_stat_raises_only_a_statused_guts_holders_physical_attack() {
    let dex = Dex::new();
    let mut mon = BattlePokemon::new(&dex, MACHOP, 5, MAX_IVS, 0, vec![TACKLE]).unwrap();
    assert_eq!(mon.ability(), AbilityId::GUTS);
    let raw_attack = mon.stats().attack;
    let boosted_attack = 150 * raw_attack / 100;

    assert_eq!(
        mon.attacking_stat(MoveCategory::Physical),
        (raw_attack, StatStage::NEUTRAL),
        "a healthy Guts holder's physical Attack is unmodified"
    );
    assert_eq!(
        mon.attacking_stat(MoveCategory::Special),
        (mon.stats().sp_attack, StatStage::NEUTRAL),
        "Guts never touches Special Attack, healthy or not"
    );

    for status in [Status1::Paralysed, Status1::Poisoned] {
        mon.set_status1(status);
        assert_eq!(
            mon.attacking_stat(MoveCategory::Physical),
            (boosted_attack, StatStage::NEUTRAL),
            "{status:?}"
        );
        assert_eq!(
            mon.attacking_stat(MoveCategory::Special),
            (mon.stats().sp_attack, StatStage::NEUTRAL),
            "{status:?}: Special Attack still never changes"
        );
    }
}

#[test]
fn defending_stat_raises_only_a_statused_marvel_scale_holders_physical_defense() {
    let dex = Dex::new();
    let mut mon = BattlePokemon::new(&dex, MILOTIC, 5, MAX_IVS, 0, vec![TACKLE]).unwrap();
    assert_eq!(mon.ability(), AbilityId::MARVEL_SCALE);
    let raw_defense = mon.stats().defense;
    let boosted_defense = 150 * raw_defense / 100;

    assert_eq!(
        mon.defending_stat(MoveCategory::Physical),
        (raw_defense, StatStage::NEUTRAL),
        "a healthy Marvel Scale holder's physical Defense is unmodified"
    );
    assert_eq!(
        mon.defending_stat(MoveCategory::Special),
        (mon.stats().sp_defense, StatStage::NEUTRAL),
        "Marvel Scale never touches Special Defense, healthy or not"
    );

    for status in [Status1::Paralysed, Status1::Poisoned] {
        mon.set_status1(status);
        assert_eq!(
            mon.defending_stat(MoveCategory::Physical),
            (boosted_defense, StatStage::NEUTRAL),
            "{status:?}"
        );
        assert_eq!(
            mon.defending_stat(MoveCategory::Special),
            (mon.stats().sp_defense, StatStage::NEUTRAL),
            "{status:?}: Special Defense still never changes"
        );
    }
}

#[test]
fn a_statused_but_unrelated_ability_leaves_both_accessors_unmodified() {
    let dex = Dex::new();
    let mut mon = BattlePokemon::new(&dex, BULBASAUR, 5, MAX_IVS, 0, vec![TACKLE]).unwrap();
    assert_ne!(mon.ability(), AbilityId::GUTS);
    assert_ne!(mon.ability(), AbilityId::MARVEL_SCALE);
    mon.set_status1(Status1::Paralysed);
    assert_eq!(
        mon.attacking_stat(MoveCategory::Physical),
        (mon.stats().attack, StatStage::NEUTRAL)
    );
    assert_eq!(
        mon.defending_stat(MoveCategory::Physical),
        (mon.stats().defense, StatStage::NEUTRAL)
    );
}

#[test]
fn effective_speed_applies_the_speed_stage() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    assert_eq!(mon.effective_speed(), mon.stats().speed);
    mon.stages_mut().speed = StatStage::new(2).unwrap();
    assert_eq!(mon.effective_speed(), mon.stats().speed * 2);
}

#[test]
fn a_fresh_mon_carries_no_primary_status() {
    let dex = Dex::new();
    let mon = sample_mon(&dex);
    assert_eq!(mon.status1(), Status1::Healthy);
}

#[test]
fn speed_for_turn_order_quarters_the_stage_scaled_speed_only_when_paralysed() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    mon.stages_mut().speed = StatStage::new(2).unwrap();
    let stage_scaled = mon.effective_speed();
    assert_eq!(
        mon.speed_for_turn_order(),
        stage_scaled,
        "a healthy mon's turn-order speed is unmodified"
    );

    mon.set_status1(Status1::Paralysed);
    assert_eq!(
        mon.speed_for_turn_order(),
        stage_scaled / 4,
        "the quarter divides the *stage-scaled* speed, truncating independently"
    );
    assert_eq!(
        mon.effective_speed(),
        stage_scaled,
        "effective_speed itself never carries the paralysis modifier"
    );
}

#[test]
fn speed_for_turn_order_scales_the_stage_before_quartering_not_after() {
    // With raw Speed 19 the two truncating divisions disagree by order:
    // quarter-first gives 19/4 = 4, then 4*10/15 = 2.
    const WRONG_QUARTER_FIRST_ORDER: u32 = 2;

    let dex = Dex::new();
    let mut ivs = MAX_IVS;
    ivs.speed = 0;
    let mut mon =
        BattlePokemon::new(&dex, BULBASAUR, 16, ivs, HARDY_PERSONALITY, vec![TACKLE]).unwrap();
    assert_eq!(mon.stats().speed, 19, "fixture sanity: raw Speed is 19");
    mon.stages_mut().speed = StatStage::new(-1).unwrap();
    mon.set_status1(Status1::Paralysed);

    assert_eq!(mon.effective_speed(), 12, "19 * 10 / 15 truncates to 12");
    assert_eq!(
        mon.speed_for_turn_order(),
        3,
        "quartering the *already stage-scaled* 12 gives 3"
    );

    assert_ne!(mon.speed_for_turn_order(), WRONG_QUARTER_FIRST_ORDER);
}

/// Stage, then badge, then paralysis quarter (`battle_main.c:4639`-`:4651`).
#[test]
fn the_speed_badge_sits_between_the_stage_and_the_paralysis_quarter() {
    let dex = Dex::new();
    let planted = Stats {
        max_hp: 100,
        attack: 11,
        defense: 11,
        speed: 11,
        sp_attack: 11,
        sp_defense: 11,
    };
    let mut mon = sample_mon(&dex)
        .with_cached_stats(planted, 100)
        .with_stat_badges(BadgeBoosts::from_badges([false, true, false, false]));
    assert_eq!(mon.speed_for_turn_order(), 12, "11 * 110 / 100");
    assert_eq!(mon.effective_speed(), 11, "the badge is not a stat stage");

    mon.stages_mut().speed = StatStage::new(1).unwrap();
    assert_eq!(
        mon.speed_for_turn_order(),
        17,
        "11 -> 16 at +1, then 16 * 110 / 100; boosting first would give 18"
    );

    mon.stages_mut().speed = StatStage::new(0).unwrap();
    mon.set_status1(Status1::Paralysed);
    assert_eq!(
        mon.speed_for_turn_order(),
        3,
        "12 / 4; quartering first would give 2"
    );
    assert_eq!(mon.stats().speed, 11, "the stored Speed is untouched");
    assert_eq!(mon.cached_stats().speed, 11);
}

#[test]
fn the_damage_stat_reads_apply_the_badge_and_the_plain_accessors_do_not() {
    let dex = Dex::new();
    let planted = Stats {
        max_hp: 100,
        attack: 11,
        defense: 11,
        speed: 11,
        sp_attack: 11,
        sp_defense: 11,
    };
    let mon = sample_mon(&dex)
        .with_cached_stats(planted, 100)
        .with_stat_badges(BadgeBoosts::from_badges([true; 4]));
    for category in [MoveCategory::Physical, MoveCategory::Special] {
        assert_eq!(mon.damage_attacking_stat(category).0, 12, "{category:?}");
        assert_eq!(mon.damage_defending_stat(category).0, 12, "{category:?}");
        assert_eq!(mon.attacking_stat(category).0, 11, "{category:?}");
        assert_eq!(mon.defending_stat(category).0, 11, "{category:?}");
    }
    let unbadged = mon.with_stat_badges(BadgeBoosts::NONE);
    assert_eq!(unbadged.damage_attacking_stat(MoveCategory::Physical).0, 11);
    assert_eq!(unbadged.damage_defending_stat(MoveCategory::Special).0, 11);
}

#[test]
fn deduct_pp_decrements_and_reports_exhaustion() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    let starting_pp = mon.moves()[0].pp;
    mon.deduct_pp(0).unwrap();
    assert_eq!(mon.moves()[0].pp, starting_pp - 1);

    assert_eq!(mon.deduct_pp(5), Err(BattleError::InvalidMoveSlot(5)));

    for _ in 0..(starting_pp - 1) {
        mon.deduct_pp(0).unwrap();
    }
    assert_eq!(mon.moves()[0].pp, 0);
    assert_eq!(mon.deduct_pp(0), Err(BattleError::NoPpRemaining(0)));
}

#[test]
fn heal_restores_hp_and_all_move_pp() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    let max_hp = mon.stats().max_hp;
    let base_pp = dex.move_data(mon.moves()[0].move_id).unwrap().pp;

    mon.apply_damage(max_hp);
    mon.deduct_pp(0).unwrap();
    assert!(mon.is_fainted());
    assert!(mon.moves()[0].pp < base_pp);

    mon.heal(&dex).unwrap();
    assert_eq!(mon.current_hp(), max_hp);
    assert!(!mon.is_fainted());
    assert_eq!(mon.moves()[0].pp, base_pp);
}

#[test]
fn heal_is_a_no_op_on_an_already_full_mon() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    let before = mon.clone();
    mon.heal(&dex).unwrap();
    assert_eq!(mon, before);
}

#[test]
fn heal_cures_primary_status() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    mon.set_status1(Status1::Paralysed);
    mon.heal(&dex).unwrap();
    assert_eq!(
        mon.status1(),
        Status1::Healthy,
        "HealPlayerParty zeroes MON_DATA_STATUS in the same pass as HP and PP \
         (script_pokemon_util.c:30-58)"
    );
}

#[test]
fn clear_battle_scratch_resets_stages_and_volatiles_but_not_status1() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    mon.stages_mut().speed = StatStage::new(2).unwrap();
    mon.volatiles_mut().set_confusion(3);
    mon.volatiles_mut().set_yawn();
    mon.set_status1(Status1::Paralysed);
    mon.clear_battle_scratch();
    assert_eq!(mon.stages(), StatStages::default());
    assert!(
        !mon.volatiles().confused(),
        "confusion is battle-only scratch, cleared with every other volatile"
    );
    assert!(
        !mon.volatiles().drowsy(),
        "Yawn's drowsiness is STATUS3_YAWN, zeroed with the rest of status3"
    );
    assert_eq!(
        mon.status1(),
        Status1::Paralysed,
        "paralysis outlives an ordinary win -- only a faint's own cleanup or \
         a heal cures it, and this method is shared with the post-battle \
         return-to-overworld path where the battler did not faint"
    );
}

#[test]
fn a_temporary_type_is_battle_scratch_apart_from_species_typing() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    let species_types = mon.types();
    let untouched = mon.clone();
    mon.set_temporary_type(Type::Ghost);

    assert_eq!(mon.types(), [Type::Ghost, Type::Ghost]);
    assert_eq!(mon.species_types(), species_types);
    assert_eq!(mon.clone().types(), [Type::Ghost, Type::Ghost]);
    assert_ne!(
        mon, untouched,
        "a live type change is battle-state, not identity"
    );

    mon.clear_battle_scratch();
    assert_eq!(mon.types(), species_types);
    assert_eq!(mon, untouched);

    mon.set_temporary_type(Type::Ghost);
    mon.clear_fainted_scratch();
    assert_eq!(
        mon.types(),
        species_types,
        "FaintClearSetData restores the species types (battle_main.c:3350-3351)"
    );
}

/// `FaintClearSetData` zeroes `status2` (`battle_main.c:3272`), so the faint
/// itself drops `STATUS2_FORESIGHT`, before any battle-end cleanup runs.
#[test]
fn a_faint_clears_the_foresight_flag_before_battle_end() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    mon.volatiles_mut().set_foresight();
    assert!(mon.volatiles().foresight);

    mon.clear_fainted_scratch();
    assert!(!mon.volatiles().foresight);
}

#[test]
fn ivs_validate_zero_through_max_iv() {
    assert!(Ivs::default().is_valid());
    assert!(MAX_IVS.is_valid());
    assert_eq!(
        MAX_IVS.as_array(),
        [MAX_IV; 6],
        "MAX_IV must stay the pinned five-bit maximum"
    );
    assert!(!Ivs {
        attack: FIRST_UNREPRESENTABLE_IV,
        ..Ivs::default()
    }
    .is_valid());
}

const SPECIES_DEOXYS: SpeciesId = SpeciesId(410);

#[test]
fn deoxys_is_built_from_emeralds_speed_forme_base_stats_with_the_dex_row_left_raw() {
    let dex = Dex::new();
    let mon = BattlePokemon::new(&dex, SPECIES_DEOXYS, 50, MAX_IVS, 0, vec![SCRATCH])
        .expect("Deoxys at level 50 with Scratch is representable");
    let stats = mon.stats();
    // Level 50, IV 31, zero EVs, neutral nature, against Speed Forme base
    // 50/95/90/180/95/90 (upstream `GetDeoxysStat`, `pokemon.c:2698-2712`, read via
    // `GetMonData`, `pokemon.c:3660-3684`).
    assert_eq!(stats.max_hp, 125);
    assert_eq!(stats.attack, 115);
    assert_eq!(stats.defense, 110);
    assert_eq!(stats.speed, 200);
    assert_eq!(stats.sp_attack, 115);
    assert_eq!(stats.sp_defense, 110);
    let row = dex.species(SPECIES_DEOXYS).unwrap();
    assert_eq!(
        (
            row.attack,
            row.defense,
            row.speed,
            row.sp_attack,
            row.sp_defense
        ),
        (150, 50, 150, 150, 50),
        "the dex row keeps the raw Normal Forme data"
    );
}

#[test]
fn deoxys_keeps_speed_forme_stats_across_a_level_up() {
    let dex = Dex::new();
    let mut mon = BattlePokemon::new(&dex, SPECIES_DEOXYS, 50, MAX_IVS, 0, vec![SCRATCH])
        .expect("Deoxys at level 50 with Scratch is representable");
    let growth_rate = dex.species(SPECIES_DEOXYS).unwrap().growth_rate;
    mon.reconcile_saved_experience(assets::experience_for_level(growth_rate, 55).unwrap());

    assert_eq!(mon.level(), 55, "fixture sanity: the level moved");
    let stats = mon.stats();
    assert_eq!(stats.max_hp, 137);
    assert_eq!(stats.attack, 126);
    assert_eq!(stats.defense, 121);
    assert_eq!(stats.speed, 220);
    assert_eq!(stats.sp_attack, 126);
    assert_eq!(stats.sp_defense, 121);
}

const DEOXYS_ATTACK_TRAINED: Evs = Evs {
    hp: 252,
    attack: 252,
    defense: 0,
    speed: 0,
    sp_attack: 0,
    sp_defense: 0,
};

#[test]
fn deoxys_speed_forme_stats_read_its_adopted_evs() {
    let dex = Dex::new();
    let mon = BattlePokemon::new(&dex, SPECIES_DEOXYS, 50, MAX_IVS, 0, vec![SCRATCH])
        .expect("Deoxys at level 50 with Scratch is representable")
        .with_evs(DEOXYS_ATTACK_TRAINED);
    let stats = mon.stats();
    // `GetDeoxysStat` (`pokemon.c:2707-2711`): ((95*2 + 31 + 252/4) * 50) / 100 + 5.
    assert_eq!(stats.attack, 147);
    assert_eq!(stats.defense, 110);
    assert_eq!(stats.speed, 200);
    // Max HP is never a `GetDeoxysStat` read, and `with_evs` only adopts the
    // EVs: it does not recalculate the stored block.
    assert_eq!(stats.max_hp, 125);
}

#[test]
fn deoxys_speed_forme_stats_keep_their_evs_across_a_level_up() {
    let dex = Dex::new();
    let mut mon = BattlePokemon::new(&dex, SPECIES_DEOXYS, 50, MAX_IVS, 0, vec![SCRATCH])
        .expect("Deoxys at level 50 with Scratch is representable")
        .with_evs(DEOXYS_ATTACK_TRAINED);
    let growth_rate = dex.species(SPECIES_DEOXYS).unwrap().growth_rate;
    mon.reconcile_saved_experience(assets::experience_for_level(growth_rate, 55).unwrap());

    assert_eq!(mon.level(), 55, "fixture sanity: the level moved");
    let stats = mon.stats();
    // ((95*2 + 31 + 63) * 55) / 100 + 5.
    assert_eq!(stats.attack, 161);
    assert_eq!(stats.defense, 121);
    // The level-up is a full `CalculateMonStats`, so the HP EVs count too:
    // ((2*50 + 31 + 252/4) * 55) / 100 + 55 + 10.
    assert_eq!(stats.max_hp, 171);
    // The stored block stays Normal Forme (base 150 Attack / 150 Speed):
    // ((2*150 + 31 + 63) * 55) / 100 + 5 and ((2*150 + 31) * 55) / 100 + 5.
    let stored = mon.cached_stats();
    assert_eq!(
        (stored.attack, stored.speed, stored.max_hp),
        (221, 187, 171)
    );
}

#[test]
fn deoxys_stored_block_is_normal_forme_at_construction_and_after_adopting_evs() {
    let dex = Dex::new();
    let fresh = BattlePokemon::new(&dex, SPECIES_DEOXYS, 50, MAX_IVS, 0, vec![SCRATCH]).unwrap();
    let stored = fresh.cached_stats();
    assert_eq!(
        (
            stored.max_hp,
            stored.attack,
            stored.defense,
            stored.speed,
            stored.sp_attack,
            stored.sp_defense
        ),
        (125, 170, 70, 170, 170, 70),
        "`CalculateMonStats` writes the raw Normal Forme block"
    );
    assert_eq!(fresh.stats().speed, 200, "the live view reads Speed Forme");

    let trained = fresh.with_evs(DEOXYS_ATTACK_TRAINED);
    assert_eq!(
        trained.cached_stats(),
        stored,
        "adopting EVs never rewrites the stored block"
    );
    assert_eq!(trained.stats().attack, 147);
}

#[test]
fn deoxys_adopted_cache_is_stored_verbatim_while_the_live_view_reads_its_evs() {
    let dex = Dex::new();
    let fresh = BattlePokemon::new(&dex, SPECIES_DEOXYS, 50, MAX_IVS, 0, vec![SCRATCH]).unwrap();
    let stale = Stats {
        attack: 99,
        ..fresh.cached_stats()
    };
    let mon = fresh
        .with_cached_stats(stale, 100)
        .with_evs(DEOXYS_ATTACK_TRAINED);
    assert_eq!(mon.cached_stats(), stale);
    assert_eq!(mon.current_hp(), 100);
    assert_eq!(
        mon.stats().attack,
        147,
        "the live view still derives from the EVs"
    );
    assert_eq!(mon.stats().max_hp, stale.max_hp);
}

#[test]
fn adopting_evs_and_a_cache_in_either_order_gives_the_same_battler() {
    let dex = Dex::new();
    let loaded = Stats {
        max_hp: 222,
        attack: 99,
        defense: 12,
        speed: 13,
        sp_attack: 14,
        sp_defense: 15,
    };
    // `GetDeoxysStat` (`pokemon.c:2707-2711`) replaces the five non-HP stats;
    // Attack is ((95*2 + 31 + 252/4) * 50) / 100 + 5, and max HP is the
    // loaded block's own.
    let speed_forme = Stats {
        max_hp: 222,
        attack: 147,
        defense: 110,
        speed: 200,
        sp_attack: 115,
        sp_defense: 110,
    };
    let deoxys = BattlePokemon::new(&dex, SPECIES_DEOXYS, 50, MAX_IVS, 0, vec![SCRATCH]).unwrap();

    for (fresh, live) in [(deoxys, speed_forme), (sample_mon(&dex), loaded)] {
        let evs_first = fresh
            .clone()
            .with_evs(DEOXYS_ATTACK_TRAINED)
            .with_cached_stats(loaded, 223);
        let cache_first = fresh
            .with_cached_stats(loaded, 223)
            .with_evs(DEOXYS_ATTACK_TRAINED);
        for mon in [evs_first, cache_first] {
            assert_eq!(mon.stats(), live);
            assert_eq!(mon.cached_stats(), loaded);
            assert_eq!(mon.current_hp(), 223);
            assert_eq!(mon.evs(), DEOXYS_ATTACK_TRAINED);
        }
    }
}

#[test]
fn other_species_live_stats_stay_zero_ev_after_adopting_evs() {
    let dex = Dex::new();
    let untrained = sample_mon(&dex);
    let trained = sample_mon(&dex).with_evs(DEOXYS_ATTACK_TRAINED);
    assert_eq!(trained.stats(), untrained.stats());
}

/// `ENDTURN_BAD_POISON` advances only the battle copy's counter; the party's
/// stored word is what a switch-in reloads and a save writes
/// (`pokeemerald/src/battle_util.c:1536`-`:1549`,
/// `pokeemerald/src/battle_script_commands.c:4606`-`:4657`).
#[test]
fn the_toxic_residual_advances_a_battle_counter_the_stored_word_never_sees() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    mon.set_status1(Status1::BadPoisoned { counter: 5 });

    assert_eq!(mon.advance_toxic_turns(), Some(6));
    assert_eq!(mon.advance_toxic_turns(), Some(7));
    assert_eq!(
        mon.status1(),
        Status1::BadPoisoned { counter: 5 },
        "no status write-back"
    );

    mon.clear_battle_scratch();
    assert_eq!(
        mon.status1(),
        Status1::BadPoisoned { counter: 5 },
        "the stored word survives the scratch clear"
    );
    assert_eq!(mon.advance_toxic_turns(), Some(6), "re-entry reloads five");
}

#[test]
fn the_toxic_battle_counter_saturates_at_fifteen() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    mon.set_status1(Status1::BadPoisoned { counter: 13 });

    assert_eq!(mon.advance_toxic_turns(), Some(14));
    assert_eq!(mon.advance_toxic_turns(), Some(15));
    assert_eq!(mon.advance_toxic_turns(), Some(15), "not 16, not zero");
    assert_eq!(mon.advance_toxic_turns(), Some(15));
}

#[test]
fn a_battler_without_bad_poison_has_no_toxic_counter_to_advance() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    for status in [Status1::Healthy, Status1::Poisoned, Status1::Burned] {
        mon.set_status1(status);
        assert_eq!(mon.advance_toxic_turns(), None, "{status:?}");
    }
}

#[test]
fn a_cure_or_a_fresh_toxic_drops_the_battle_counter() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex);
    mon.set_status1(Status1::BadPoisoned { counter: 5 });
    mon.advance_toxic_turns();

    mon.set_status1(Status1::Healthy);
    mon.set_status1(Status1::BadPoisoned { counter: 0 });
    assert_eq!(
        mon.advance_toxic_turns(),
        Some(1),
        "a fresh toxic starts over"
    );

    mon.set_status1(Status1::BadPoisoned { counter: 9 });
    mon.advance_toxic_turns();
    mon.heal(&dex).unwrap();
    assert_eq!(mon.status1(), Status1::Healthy);
    mon.set_status1(Status1::BadPoisoned { counter: 0 });
    assert_eq!(
        mon.advance_toxic_turns(),
        Some(1),
        "a heal leaves no scratch"
    );
}

#[test]
fn the_battle_counter_is_part_of_a_battlers_identity() {
    let dex = Dex::new();
    let mut ticked = sample_mon(&dex);
    ticked.set_status1(Status1::BadPoisoned { counter: 0 });
    let fresh = ticked.clone();
    assert_eq!(ticked, fresh);

    ticked.advance_toxic_turns();
    assert_ne!(ticked, fresh, "the next tick would deal different damage");

    ticked.clear_battle_scratch();
    assert_eq!(ticked, fresh);
}

#[test]
#[should_panic(expected = "four bits")]
fn a_toxic_counter_beyond_four_bits_is_refused() {
    let mut mon = sample_mon(&Dex::new());
    mon.set_status1(Status1::BadPoisoned { counter: 16 });
}

/// Upstream `GetAbilityBySpecies` (`pokeemerald/src/pokemon.c:4546-4553`)
/// reads `abilities[1]` verbatim for `abilityNum == 1`, so a slot-1
/// single-ability Bulbasaur has `ABILITY_NONE`, not Overgrow.
#[test]
fn slot_one_single_ability_species_has_no_ability() {
    let dex = Dex::new();
    let mon = sample_mon(&dex).with_ability_slot(1);
    assert_eq!(mon.ability_slot(), 1);
    assert_eq!(mon.ability(), assets::AbilityId(0));
    assert_eq!(mon.native_ability(), assets::AbilityId(0));
}

/// The construction-time rule still generates slot 0 for a single-ability
/// species whatever the personality parity (`pokemon.c:2296-2300`).
#[test]
fn construction_keeps_a_single_ability_species_on_slot_zero() {
    let dex = Dex::new();
    let odd = BattlePokemon::new(&dex, BULBASAUR, 5, Ivs::default(), 1, vec![TACKLE]).unwrap();
    assert_eq!(odd.ability_slot(), 0);
    assert_eq!(odd.ability(), crate::ability::OVERGROW);
}

#[test]
fn the_getexp_clear_hides_the_battle_copy_but_never_the_party_record() {
    let dex = Dex::new();
    let mut mon = sample_mon(&dex).with_held_item(assets::items::ItemId::NUGGET);
    let native = mon.native_ability();
    mon.trace_ability(AbilityId::TRACE);
    let untouched = mon.clone();

    mon.clear_fainted_scratch();
    assert_eq!(
        mon.ability(),
        AbilityId::TRACE,
        "FaintClearSetData leaves gBattleMons[].ability (battle_main.c:3269-3289)"
    );

    mon.clear_reward_identity();
    mon.clear_reward_identity();
    assert_eq!(mon.ability(), AbilityId::NONE);
    assert_eq!(mon.battle_held_item(), assets::items::ItemId::NONE);
    assert_eq!(mon.native_ability(), native);
    assert_eq!(mon.held_item(), assets::items::ItemId::NUGGET);
    assert_ne!(mon, untouched, "the clear is battle state");

    mon.clear_battle_scratch();
    assert_eq!(mon.ability(), native);
    assert_eq!(mon.battle_held_item(), assets::items::ItemId::NUGGET);

    mon.clear_reward_identity();
    mon.reload_battle_identity();
    assert_eq!(mon.ability(), native);
    assert_eq!(mon.battle_held_item(), assets::items::ItemId::NUGGET);
}
