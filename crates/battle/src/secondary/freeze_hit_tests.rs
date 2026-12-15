//! `EFFECT_FREEZE_HIT`'s freeze secondary: each move's chance, Serene Grace's
//! doubling, the silent guards and the one chance draw every path spends
//! (`battle_script_commands.c:2380-2394,2908-2939`).

use super::{
    ensure_admissible, is_freeze_hit_effect, spend_effect_chance_draw, SecondaryApplication,
    EFFECT_FREEZE_HIT, SECONDARY_TRAMPOLINES,
};
use crate::dex::Dex;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId};

/// Mono Normal: no guard against any status.
const ZIGZAGOON: u16 = 288;
/// Mono Ice.
const GLALIE: u16 = SpeciesId::GLALIE.0;
/// Ice first, Psychic second.
const JYNX: u16 = SpeciesId::JYNX.0;
/// Dark first, Ice second.
const SNEASEL: u16 = SpeciesId::SNEASEL.0;
/// Fire, with Magma Armor in its first ability slot.
const SLUGMA: u16 = SpeciesId::SLUGMA.0;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Synchronize in its primary ability slot.
const ABRA: u16 = 63;
const DUNSPARCE: u16 = 206;

/// Every `EFFECT_FREEZE_HIT` move with its own `secondaryEffectChance`.
const MOVES: [MoveId; 4] = [
    MoveId::ICE_PUNCH,
    MoveId::ICE_BEAM,
    MoveId::BLIZZARD,
    MoveId::POWDER_SNOW,
];

fn mon(dex: &Dex, species: u16) -> BattlePokemon {
    BattlePokemon::new(
        dex,
        SpeciesId(species),
        10,
        Ivs {
            hp: 31,
            attack: 31,
            defense: 31,
            speed: 31,
            sp_attack: 31,
            sp_defense: 31,
        },
        0,
        vec![MoveId::TACKLE],
    )
    .unwrap()
}

/// Resolves one chance draw, asserting it spends exactly that draw.
fn resolve(
    move_id: MoveId,
    attacker_ability: AbilityId,
    roll: u16,
    hit_had_effect: bool,
    defender: &BattlePokemon,
) -> SecondaryApplication {
    let dex = Dex::new();
    let mut rng = SequenceRng::new([roll]);
    let result = spend_effect_chance_draw(
        &dex,
        move_id,
        attacker_ability,
        hit_had_effect,
        defender,
        &mut rng,
    )
    .unwrap();
    assert_eq!(rng.draws(), 1, "{move_id:?} roll {roll}");
    rng.assert_exhausted();
    result
}

#[test]
fn the_four_moves_share_the_freeze_effect_and_its_trampoline() {
    let dex = Dex::new();
    for move_id in MOVES {
        let data = dex.move_data(move_id).unwrap();
        assert_eq!(data.effect, EFFECT_FREEZE_HIT, "{move_id:?}");
        assert!(is_freeze_hit_effect(data.effect));
        assert_eq!(data.secondary_effect_chance, 10, "{move_id:?}");
    }
    assert_eq!(dex.move_data(MoveId::BLIZZARD).unwrap().accuracy, 70);
    let trampoline = SECONDARY_TRAMPOLINES
        .iter()
        .find(|row| row.effect == EFFECT_FREEZE_HIT)
        .unwrap();
    assert_eq!(trampoline.move_effect, "MOVE_EFFECT_FREEZE");
    assert!(!trampoline.certain && !trampoline.affects_user);
    assert!(!is_freeze_hit_effect(MoveEffect::BURN_HIT));
}

#[test]
fn the_chance_splits_at_residue_nine_and_ten() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    for move_id in MOVES {
        for (roll, expected) in [
            (0, true),
            (9, true),
            (10, false),
            (99, false),
            // The draw is reduced modulo 100.
            (109, true),
            (110, false),
        ] {
            let result = resolve(move_id, AbilityId::NONE, roll, true, &target);
            let expected = if expected {
                SecondaryApplication::Freeze
            } else {
                SecondaryApplication::None
            };
            assert_eq!(result, expected, "{move_id:?} roll {roll}");
        }
    }
}

#[test]
fn serene_grace_doubles_the_chance_to_residue_nineteen_and_twenty() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    for move_id in MOVES {
        for (roll, expected) in [
            (0, true),
            (10, true),
            (19, true),
            (20, false),
            (99, false),
            (119, true),
            (120, false),
        ] {
            let result = resolve(move_id, AbilityId::SERENE_GRACE, roll, true, &target);
            let expected = if expected {
                SecondaryApplication::Freeze
            } else {
                SecondaryApplication::None
            };
            assert_eq!(result, expected, "{move_id:?} roll {roll}");
        }
    }
}

#[test]
fn an_ineffective_hit_spends_the_draw_and_applies_nothing() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    for move_id in MOVES {
        assert_eq!(
            resolve(move_id, AbilityId::NONE, 0, false, &target),
            SecondaryApplication::None,
            "{move_id:?}"
        );
    }
}

#[test]
fn each_ice_type_slot_blocks_the_freeze_on_its_own_and_spends_the_draw() {
    let dex = Dex::new();
    for species in [GLALIE, JYNX, SNEASEL] {
        let target = mon(&dex, species);
        for move_id in MOVES {
            assert_eq!(
                resolve(move_id, AbilityId::NONE, 0, true, &target),
                SecondaryApplication::None,
                "{move_id:?} into species {species}"
            );
        }
    }
}

#[test]
fn magma_armor_and_shield_dust_block_the_freeze_and_spend_the_draw() {
    let dex = Dex::new();
    for (species, ability) in [
        (SLUGMA, AbilityId::MAGMA_ARMOR),
        (WURMPLE, AbilityId::SHIELD_DUST),
    ] {
        let target = mon(&dex, species);
        assert_eq!(target.ability(), ability);
        for move_id in MOVES {
            for attacker in [AbilityId::NONE, AbilityId::SERENE_GRACE] {
                assert_eq!(
                    resolve(move_id, attacker, 0, true, &target),
                    SecondaryApplication::None,
                    "{move_id:?} into {ability:?}"
                );
            }
        }
    }
}

#[test]
fn an_existing_primary_status_is_never_overwritten_but_the_draw_is_spent() {
    let dex = Dex::new();
    for status in [
        Status1::Paralysed,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 1 },
        Status1::Burned,
        Status1::Frozen,
        Status1::Asleep { turns: 2 },
    ] {
        let mut target = mon(&dex, ZIGZAGOON);
        target.set_status1(status);
        for move_id in MOVES {
            assert_eq!(
                resolve(move_id, AbilityId::NONE, 0, true, &target),
                SecondaryApplication::None,
                "{move_id:?} on {status:?}"
            );
        }
    }
}

#[test]
fn a_synchronize_target_is_freezable_and_every_attacker_is_admitted() {
    let dex = Dex::new();
    let target = mon(&dex, ABRA);
    assert_eq!(target.ability(), AbilityId::SYNCHRONIZE);
    assert_eq!(
        resolve(MoveId::ICE_BEAM, AbilityId::NONE, 0, true, &target),
        SecondaryApplication::Freeze
    );
    let serene = mon(&dex, DUNSPARCE);
    assert_eq!(serene.ability(), AbilityId::SERENE_GRACE);
    let plain = mon(&dex, ZIGZAGOON);
    for attacker in [&serene, &plain] {
        for species in [ZIGZAGOON, ABRA, WURMPLE, SLUGMA, GLALIE] {
            let target = mon(&dex, species);
            for move_id in MOVES {
                assert_eq!(
                    ensure_admissible(&dex, move_id, attacker, &target),
                    Ok(()),
                    "{move_id:?} into species {species}"
                );
            }
        }
    }
}
