//! `EFFECT_POISON_FANG` through [`spend_effect_chance_draw`],
//! [`ensure_admissible`] and [`crate::hit::ensure_resolvable`]: the toxic arm
//! of `SetMoveEffect` (`pokeemerald/src/battle_script_commands.c:2427-2489`)
//! behind `Cmd_seteffectwithchance`'s 30% roll (`:2908-2939`).

use super::{
    ensure_admissible, is_poison_fang_effect, is_poison_hit_effect, spend_effect_chance_draw,
    trampoline_for_effect, SecondaryApplication,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{ensure_resolvable, resolve_hit, HitOutcome};
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

const FANG: MoveId = MoveId::POISON_FANG;
const TOXIC: MoveId = MoveId::TOXIC;
const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};

const ZIGZAGOON: u16 = 288;
const EKANS: u16 = 23;
/// Electric/Steel.
const MAGNEMITE: u16 = 81;
const ZANGOOSE: u16 = 380;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Bug/Poison with Shield Dust.
const DUSTOX: u16 = 294;
const DUNSPARCE: u16 = 206;
const RALTS: u16 = 392;

fn mon(dex: &Dex, species: u16) -> BattlePokemon {
    BattlePokemon::new(dex, SpeciesId(species), 10, MAX_IVS, 0, vec![FANG]).unwrap()
}

fn draw(defender: &BattlePokemon, hit_had_effect: bool, roll: u16) -> SecondaryApplication {
    let dex = Dex::new();
    let mut rng = SequenceRng::new([roll]);
    let result = spend_effect_chance_draw(&dex, FANG, hit_had_effect, defender, &mut rng).unwrap();
    assert_eq!(rng.draws(), 1, "exactly the chance draw is spent");
    result
}

#[test]
fn poison_fang_is_the_toxic_trampoline_with_its_own_effect_identity() {
    let dex = Dex::new();
    let data = dex.move_data(FANG).unwrap();
    assert_eq!(data.effect, MoveEffect::POISON_FANG);
    assert_eq!(data.effect, MoveEffect(202));
    assert_eq!(data.power, 50);
    assert_eq!(data.secondary_effect_chance, 30);
    assert!(is_poison_fang_effect(data.effect));
    assert!(!is_poison_hit_effect(data.effect));
    let row = trampoline_for_effect(data.effect).unwrap();
    assert_eq!(row.move_effect, "MOVE_EFFECT_TOXIC");
    assert!(!row.certain && !row.affects_user);
    assert!(!is_poison_fang_effect(
        dex.move_data(MoveId::POISON_STING).unwrap().effect
    ));
}

#[test]
fn roll_twenty_nine_inflicts_bad_poison_and_thirty_does_not() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(draw(&defender, true, 29), SecondaryApplication::BadPoison);
    assert_eq!(draw(&defender, true, 30), SecondaryApplication::None);
    // The draw is taken modulo one hundred.
    assert_eq!(draw(&defender, true, 129), SecondaryApplication::BadPoison);
    assert_eq!(draw(&defender, true, 130), SecondaryApplication::None);
}

#[test]
fn an_ineffective_hit_still_spends_the_draw_and_applies_nothing() {
    let dex = Dex::new();
    for species in [ZIGZAGOON, EKANS, MAGNEMITE] {
        assert_eq!(
            draw(&mon(&dex, species), false, 0),
            SecondaryApplication::None,
            "{species}"
        );
    }
}

#[test]
fn every_existing_primary_status_blocks_bad_poison_but_still_draws() {
    let dex = Dex::new();
    for status in [
        Status1::Paralysed,
        Status1::Burned,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 0 },
        Status1::BadPoisoned { counter: 3 },
        Status1::Asleep { turns: 2 },
        Status1::Frozen,
    ] {
        let mut defender = mon(&dex, ZIGZAGOON);
        defender.set_status1(status);
        assert_eq!(draw(&defender, true, 29), SecondaryApplication::None);
        assert_eq!(defender.status1(), status);
    }
}

#[test]
fn a_status_blocked_non_proc_and_a_healthy_non_proc_are_both_none_but_a_proc_differs() {
    let dex = Dex::new();
    let healthy = mon(&dex, ZIGZAGOON);
    let mut statused = mon(&dex, ZIGZAGOON);
    statused.set_status1(Status1::Paralysed);
    assert_eq!(draw(&healthy, true, 30), draw(&statused, true, 29));
    assert_ne!(draw(&healthy, true, 29), draw(&statused, true, 29));
}

#[test]
fn immunity_and_shield_dust_block_a_normal_type_silently() {
    let dex = Dex::new();
    let immunity = mon(&dex, ZANGOOSE);
    assert_eq!(immunity.ability(), AbilityId::IMMUNITY);
    assert_eq!(draw(&immunity, true, 29), SecondaryApplication::None);
    let shield_dust = mon(&dex, WURMPLE);
    assert_eq!(shield_dust.ability(), AbilityId::SHIELD_DUST);
    assert_eq!(draw(&shield_dust, true, 29), SecondaryApplication::None);
}

#[test]
fn a_healthy_poison_target_records_the_type_rejection_only_on_a_proc() {
    let dex = Dex::new();
    let defender = mon(&dex, EKANS);
    assert_eq!(
        draw(&defender, true, 29),
        SecondaryApplication::ToxicTypeRejected
    );
    assert_eq!(draw(&defender, true, 30), SecondaryApplication::None);
}

#[test]
fn a_statused_poison_target_does_not_record_the_type_rejection() {
    let dex = Dex::new();
    let mut defender = mon(&dex, EKANS);
    defender.set_status1(Status1::Burned);
    assert_eq!(draw(&defender, true, 29), SecondaryApplication::None);
}

#[test]
fn shield_dust_returns_before_the_poison_type_rejection() {
    let dex = Dex::new();
    let defender = mon(&dex, DUSTOX);
    assert!(defender.types().contains(&Type::Poison));
    assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
    assert_eq!(draw(&defender, true, 29), SecondaryApplication::None);
}

/// The silent Immunity test sits inside the non-Poison/Steel branch, so a
/// Poison-type Immunity holder still reaches the rejection flag.
#[test]
fn a_poison_type_immunity_holder_still_records_the_type_rejection() {
    let dex = Dex::new();
    let mut defender = mon(&dex, ZANGOOSE);
    defender.set_temporary_type(Type::Poison);
    assert_eq!(defender.ability(), AbilityId::IMMUNITY);
    assert_eq!(
        draw(&defender, true, 29),
        SecondaryApplication::ToxicTypeRejected
    );
}

/// A healthy Steel type that somehow took an effective hit reaches the same
/// arm; real Poison Fang never does, because Steel is damage-immune.
#[test]
fn the_toxic_guard_treats_steel_like_poison() {
    let dex = Dex::new();
    assert_eq!(
        draw(&mon(&dex, MAGNEMITE), true, 29),
        SecondaryApplication::ToxicTypeRejected
    );
}

#[test]
fn a_steel_target_takes_no_damage_and_never_reaches_the_toxic_arm() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, MAGNEMITE);
    for roll in [29, 30] {
        let mut rng = SequenceRng::new([0, 1, 0, roll]);
        let resolution = resolve_hit(&dex, FANG, &attacker, &defender, false, &mut rng).unwrap();
        assert_eq!(resolution.outcome, HitOutcome::NoEffect);
        assert_eq!(resolution.secondary_effect, SecondaryApplication::None);
        rng.assert_exhausted();
    }
}

#[test]
fn a_landed_hit_spends_accuracy_crit_variance_and_the_chance_with_no_duration_draw() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, ZIGZAGOON);
    for (roll, expected) in [
        (29, SecondaryApplication::BadPoison),
        (30, SecondaryApplication::None),
    ] {
        let mut rng = SequenceRng::new([0, 1, 0, roll]);
        let resolution = resolve_hit(&dex, FANG, &attacker, &defender, false, &mut rng).unwrap();
        assert!(matches!(resolution.outcome, HitOutcome::Hit { .. }));
        assert_eq!(resolution.secondary_effect, expected);
        rng.assert_exhausted();
    }
}

#[test]
fn a_serene_grace_attacker_is_refused_whatever_the_defender() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    for species in [ZIGZAGOON, EKANS, MAGNEMITE, WURMPLE, ZANGOOSE] {
        assert_eq!(
            ensure_admissible(&dex, FANG, &attacker, &mon(&dex, species)),
            Err(BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE
            )),
            "{species}"
        );
    }
}

#[test]
fn poison_fang_is_admitted_against_synchronize_and_primary_toxic_stays_refused() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    assert_eq!(
        ensure_admissible(&dex, FANG, &attacker, &mon(&dex, RALTS)),
        Ok(())
    );
    assert_eq!(ensure_resolvable(&dex, FANG), Ok(()));
    assert_eq!(
        ensure_resolvable(&dex, TOXIC),
        Err(BattleError::NonDamagingMove(TOXIC))
    );
}
