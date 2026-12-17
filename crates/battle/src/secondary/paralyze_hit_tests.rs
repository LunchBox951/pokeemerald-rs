//! `EFFECT_PARALYZE_HIT`'s paralysis secondary: each move's chance, Serene
//! Grace's doubling, the silent and certain-effect guards, and the one chance
//! draw every path spends (`battle_script_commands.c:2395-2426,2908-2939`).

use super::{
    ensure_admissible, is_paralyze_hit_effect, spend_effect_chance_draw, SecondaryApplication,
    EFFECT_PARALYZE_HIT, SECONDARY_TRAMPOLINES,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId};

const ZIGZAGOON: u16 = 288;
/// Mono Ground: Electric damage is void, but paralysis has no type guard.
const SANDSHREW: u16 = 27;
/// Mono Electric.
const VOLTORB: u16 = 100;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Limber in its only ability slot.
const DITTO: u16 = 132;
const DUNSPARCE: u16 = 206;

/// Every `EFFECT_PARALYZE_HIT` move with its own `secondaryEffectChance`.
const MOVES: [(MoveId, u16); 8] = [
    (MoveId::THUNDER_PUNCH, 10),
    (MoveId::BODY_SLAM, 30),
    (MoveId::THUNDER_SHOCK, 10),
    (MoveId::THUNDERBOLT, 10),
    (MoveId::LICK, 30),
    (MoveId::ZAP_CANNON, 100),
    (MoveId::SPARK, 30),
    (MoveId::DRAGON_BREATH, 30),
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
fn the_eight_moves_share_the_paralysis_effect_and_its_trampoline() {
    let dex = Dex::new();
    for (move_id, chance) in MOVES {
        let data = dex.move_data(move_id).unwrap();
        assert_eq!(data.effect, EFFECT_PARALYZE_HIT, "{move_id:?}");
        assert!(is_paralyze_hit_effect(data.effect));
        assert_eq!(
            u16::from(data.secondary_effect_chance),
            chance,
            "{move_id:?}"
        );
    }
    let trampoline = SECONDARY_TRAMPOLINES
        .iter()
        .find(|row| row.effect == EFFECT_PARALYZE_HIT)
        .unwrap();
    assert_eq!(trampoline.move_effect, "MOVE_EFFECT_PARALYSIS");
    assert!(!trampoline.certain && !trampoline.affects_user);
    assert!(!is_paralyze_hit_effect(MoveEffect::THUNDER));
    assert_eq!(SECONDARY_TRAMPOLINES.len(), 33);
}

#[test]
fn each_moves_chance_splits_at_its_own_residue() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    for (move_id, chance) in MOVES {
        if chance == 100 {
            continue;
        }
        for (roll, expected) in [
            (0, true),
            (chance - 1, true),
            (chance, false),
            (99, false),
            // The draw is reduced modulo 100.
            (100 + chance - 1, true),
            (100 + chance, false),
        ] {
            let result = resolve(move_id, AbilityId::NONE, roll, true, &target);
            assert_eq!(
                result == SecondaryApplication::Paralyze,
                expected,
                "{move_id:?} roll {roll}"
            );
            if !expected {
                assert_eq!(result, SecondaryApplication::None);
            }
        }
    }
}

#[test]
fn serene_grace_doubles_every_chance() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    for (move_id, chance) in MOVES {
        if chance == 100 {
            continue;
        }
        let doubled = chance * 2;
        assert_eq!(
            resolve(move_id, AbilityId::SERENE_GRACE, doubled - 1, true, &target),
            SecondaryApplication::Paralyze,
            "{move_id:?}"
        );
        assert_eq!(
            resolve(move_id, AbilityId::SERENE_GRACE, doubled, true, &target),
            SecondaryApplication::None,
            "{move_id:?}"
        );
    }
}

#[test]
fn zap_cannon_paralyses_on_every_residue_and_still_draws_once() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    for ability in [AbilityId::NONE, AbilityId::SERENE_GRACE] {
        for roll in [0, 1, 50, 99, 100, 199] {
            assert_eq!(
                resolve(MoveId::ZAP_CANNON, ability, roll, true, &target),
                SecondaryApplication::Paralyze,
                "{ability:?} roll {roll}"
            );
        }
    }
}

#[test]
fn an_ineffective_hit_spends_the_draw_and_applies_nothing() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    for (move_id, _) in MOVES {
        assert_eq!(
            resolve(move_id, AbilityId::NONE, 0, false, &target),
            SecondaryApplication::None,
            "{move_id:?}"
        );
    }
}

#[test]
fn an_existing_primary_status_is_never_overwritten_but_the_draw_is_spent() {
    let dex = Dex::new();
    for status in [
        Status1::Paralysed,
        Status1::Poisoned,
        Status1::Burned,
        Status1::Frozen,
    ] {
        let mut target = mon(&dex, ZIGZAGOON);
        target.set_status1(status);
        for (move_id, _) in MOVES {
            assert_eq!(
                resolve(move_id, AbilityId::NONE, 0, true, &target),
                SecondaryApplication::None,
                "{move_id:?} on {status:?}"
            );
        }
    }
}

#[test]
fn shield_dust_stops_the_secondary_silently_even_when_certain() {
    let dex = Dex::new();
    let target = mon(&dex, WURMPLE);
    assert_eq!(target.ability(), AbilityId::SHIELD_DUST);
    for (move_id, _) in MOVES {
        assert_eq!(
            resolve(move_id, AbilityId::NONE, 0, true, &target),
            SecondaryApplication::None,
            "{move_id:?}"
        );
        assert_eq!(
            resolve(move_id, AbilityId::SERENE_GRACE, 0, true, &target),
            SecondaryApplication::None,
            "{move_id:?}"
        );
    }
}

#[test]
fn limber_is_silent_below_a_certain_chance_and_reports_at_one_hundred() {
    let dex = Dex::new();
    let target = mon(&dex, DITTO);
    assert_eq!(target.ability(), AbilityId::LIMBER);
    for (move_id, chance) in MOVES {
        let expected = if chance == 100 {
            SecondaryApplication::ParalysisPrevented
        } else {
            SecondaryApplication::None
        };
        assert_eq!(
            resolve(move_id, AbilityId::NONE, 0, true, &target),
            expected,
            "{move_id:?}"
        );
    }
    // Serene Grace doubles Body Slam's 30 to 60: still below the certain line.
    assert_eq!(
        resolve(
            MoveId::BODY_SLAM,
            AbilityId::SERENE_GRACE,
            59,
            true,
            &target
        ),
        SecondaryApplication::None
    );
    // A failed chance reports nothing, even at Zap Cannon's certain chance.
    assert_eq!(
        resolve(MoveId::ZAP_CANNON, AbilityId::NONE, 0, false, &target),
        SecondaryApplication::None
    );
}

#[test]
fn limber_outranks_an_existing_status_for_the_certain_report() {
    let dex = Dex::new();
    let mut target = mon(&dex, DITTO);
    target.set_status1(Status1::Burned);
    assert_eq!(
        resolve(MoveId::ZAP_CANNON, AbilityId::NONE, 0, true, &target),
        SecondaryApplication::ParalysisPrevented
    );
    assert_eq!(
        resolve(MoveId::THUNDER_SHOCK, AbilityId::NONE, 0, true, &target),
        SecondaryApplication::None
    );
}

#[test]
fn paralysis_has_no_ground_or_electric_guard() {
    let dex = Dex::new();
    for species in [SANDSHREW, VOLTORB] {
        let target = mon(&dex, species);
        for (move_id, _) in MOVES {
            assert_eq!(
                resolve(move_id, AbilityId::NONE, 0, true, &target),
                SecondaryApplication::Paralyze,
                "{move_id:?} into species {species}"
            );
        }
    }
}

#[test]
fn a_serene_grace_attacker_is_admitted_for_every_paralysis_hit_move() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for species in [ZIGZAGOON, DITTO, WURMPLE, SANDSHREW, VOLTORB] {
        let target = mon(&dex, species);
        for (move_id, _) in MOVES {
            assert_eq!(
                ensure_admissible(&dex, move_id, &attacker, &target),
                Ok(()),
                "{move_id:?} into species {species}"
            );
        }
    }
}

#[test]
fn other_families_ignore_serene_grace_in_the_chance_resolution() {
    let dex = Dex::new();
    let target = mon(&dex, ZIGZAGOON);
    // Poison Sting's 30% is not doubled here: admission refuses the
    // combination instead (`ensure_admissible`).
    let mut rng = SequenceRng::new([30]);
    assert_eq!(
        spend_effect_chance_draw(
            &dex,
            MoveId::POISON_STING,
            AbilityId::SERENE_GRACE,
            true,
            &target,
            &mut rng,
        ),
        Ok(SecondaryApplication::None)
    );
    rng.assert_exhausted();
    assert_eq!(
        ensure_admissible(&dex, MoveId::POISON_STING, &mon(&dex, DUNSPARCE), &target),
        Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
}
