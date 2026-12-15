use super::{
    ensure_resolvable, is_burn_move_effect, resolve_burn_move, BurnMoveOutcome, EFFECT_WILL_O_WISP,
};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::stat_stage::StatStage;
use crate::status1::Status1;
use assets::{AbilityId, MoveId, SpeciesId, Type};

const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};

/// `MOVE_WILL_O_WISP`: Fire, 75 accuracy, 15 PP, no power.
const WISP: MoveId = MoveId::WILL_O_WISP;

const ZIGZAGOON: SpeciesId = SpeciesId(288);
const WURMPLE: SpeciesId = SpeciesId(290);
/// `SPECIES_VULPIX`: Fire, Flash Fire.
const VULPIX: SpeciesId = SpeciesId(37);
/// `SPECIES_GOLDEEN`: Water Veil in its secondary slot.
const GOLDEEN: SpeciesId = SpeciesId(118);
/// `SPECIES_REMORAID`: Hustle.
const REMORAID: SpeciesId = SpeciesId(223);
/// `SPECIES_BUTTERFREE`: Compound Eyes.
const BUTTERFREE: SpeciesId = SpeciesId(12);
/// `SPECIES_PORYGON`: Normal, Trace.
const PORYGON: SpeciesId = SpeciesId(137);

fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    BattlePokemon::new(dex, species, 10, MAX_IVS, 0, vec![MoveId::TACKLE]).unwrap()
}

fn water_veil(dex: &Dex) -> BattlePokemon {
    let holder = mon(dex, GOLDEEN).with_ability_slot(1);
    assert_eq!(holder.ability(), AbilityId::WATER_VEIL);
    holder
}

fn resolve(
    dex: &Dex,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    script: &[u16],
) -> (BurnMoveOutcome, usize) {
    let mut rng = SequenceRng::new(script.iter().copied());
    let outcome = resolve_burn_move(dex, WISP, attacker, defender, &mut rng).unwrap();
    (outcome, rng.draws())
}

#[test]
fn the_family_is_exactly_will_o_wisp() {
    let dex = Dex::new();
    assert!(is_burn_move_effect(EFFECT_WILL_O_WISP));
    assert_eq!(ensure_resolvable(&dex, WISP), Ok(()));
    let data = dex.move_data(WISP).unwrap();
    assert_eq!(data.effect, EFFECT_WILL_O_WISP);
    assert_eq!(data.accuracy, 75);
    assert_eq!(data.pp, 15);
    assert_eq!(data.power, 0);
    assert_eq!(data.move_type.battle_type(), Some(Type::Fire));
    let members: Vec<_> = (0..=u16::MAX)
        .map(MoveId)
        .filter(|id| {
            dex.move_data(*id)
                .is_ok_and(|m| is_burn_move_effect(m.effect))
        })
        .collect();
    assert_eq!(members, [WISP]);
}

#[test]
fn a_rejected_move_draws_nothing() {
    let dex = Dex::new();
    for (move_id, error) in [
        (
            MoveId::TACKLE,
            BattleError::UnsupportedMoveEffect(MoveId::TACKLE),
        ),
        (
            MoveId::EMBER,
            BattleError::UnsupportedMoveEffect(MoveId::EMBER),
        ),
        (
            MoveId::FLAMETHROWER,
            BattleError::UnsupportedMoveEffect(MoveId::FLAMETHROWER),
        ),
        (
            MoveId::BLAZE_KICK,
            BattleError::UnsupportedMoveEffect(MoveId::BLAZE_KICK),
        ),
        (
            MoveId::TRI_ATTACK,
            BattleError::UnsupportedMoveEffect(MoveId::TRI_ATTACK),
        ),
        (MoveId(60_000), BattleError::UnknownMove(MoveId(60_000))),
    ] {
        assert_eq!(ensure_resolvable(&dex, move_id), Err(error));
        let (a, d) = (mon(&dex, WURMPLE), mon(&dex, ZIGZAGOON));
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            resolve_burn_move(&dex, move_id, &a, &d, &mut rng),
            Err(error)
        );
    }
}

#[test]
fn already_burned_precedes_every_other_guard() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for fire in [false, true] {
        for veil in [false, true] {
            let mut defender = if veil {
                water_veil(&dex)
            } else {
                mon(&dex, ZIGZAGOON)
            };
            if fire {
                defender.set_temporary_type(Type::Fire);
            }
            defender.set_status1(Status1::Burned);
            assert_eq!(
                resolve(&dex, &attacker, &defender, &[]),
                (BurnMoveOutcome::AlreadyBurned, 0),
                "fire={fire} veil={veil}"
            );
            assert_eq!(defender.status1(), Status1::Burned, "never rewritten");
        }
    }
}

#[test]
fn fire_typing_precedes_water_veil_and_other_statuses() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for status in [Status1::Healthy, Status1::Poisoned, Status1::Paralysed] {
        let mut defender = water_veil(&dex);
        defender.set_temporary_type(Type::Fire);
        defender.set_status1(status);
        assert_eq!(
            resolve(&dex, &attacker, &defender, &[]),
            (BurnMoveOutcome::TypeProtected, 0),
            "{status:?}"
        );
        assert_eq!(defender.status1(), status);
    }
    let mut fire = mon(&dex, ZIGZAGOON);
    fire.set_temporary_type(Type::Fire);
    fire.set_status1(Status1::Frozen);
    assert_eq!(
        resolve(&dex, &attacker, &fire, &[]),
        (BurnMoveOutcome::TypeProtected, 0)
    );
}

#[test]
fn water_veil_precedes_another_primary_status() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for status in [
        Status1::Healthy,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 3 },
        Status1::Paralysed,
        Status1::Frozen,
        Status1::Asleep { turns: 2 },
    ] {
        let mut defender = water_veil(&dex);
        defender.set_status1(status);
        assert_eq!(
            resolve(&dex, &attacker, &defender, &[]),
            (BurnMoveOutcome::WaterVeilProtected, 0),
            "{status:?}"
        );
        assert_eq!(defender.status1(), status);
    }
}

#[test]
fn another_primary_status_fails_before_accuracy() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for status in [
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 0 },
        Status1::Paralysed,
        Status1::Frozen,
        Status1::Asleep { turns: 2 },
    ] {
        let mut defender = mon(&dex, ZIGZAGOON);
        defender.set_status1(status);
        assert_eq!(
            resolve(&dex, &attacker, &defender, &[]),
            (BurnMoveOutcome::AlreadyStatused, 0),
            "{status:?}"
        );
        assert_eq!(defender.status1(), status);
    }
}

#[test]
fn accuracy_is_one_draw_pinned_at_75() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[74]),
        (BurnMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[75]),
        (BurnMoveOutcome::Miss, 1)
    );
    assert_eq!(defender.status1(), Status1::Healthy, "the resolver is pure");
}

#[test]
fn shield_dust_does_not_stop_the_primary_burn() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, WURMPLE);
    assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[0]),
        (BurnMoveOutcome::Applied, 1)
    );
}

#[test]
fn accuracy_modifiers_feed_the_single_draw() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);

    // Accuracy stage -1 scales by 75/100: 75 -> 56.
    let mut lowered = mon(&dex, WURMPLE);
    *lowered.stages_mut() = {
        let mut stages = lowered.stages();
        stages.accuracy = StatStage::new(-1).unwrap();
        stages
    };
    assert_eq!(
        resolve(&dex, &lowered, &defender, &[55]),
        (BurnMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &lowered, &defender, &[56]),
        (BurnMoveOutcome::Miss, 1)
    );

    // Hustle only scales a physical move; Will-O-Wisp is Fire, so it stays 75.
    let hustle = mon(&dex, REMORAID);
    assert_eq!(hustle.ability(), AbilityId::HUSTLE);
    assert_eq!(
        resolve(&dex, &hustle, &defender, &[74]),
        (BurnMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &hustle, &defender, &[75]),
        (BurnMoveOutcome::Miss, 1)
    );

    // Compound Eyes scales by 130/100: 75 -> 97.
    let eyes = mon(&dex, BUTTERFREE);
    assert_eq!(eyes.ability(), AbilityId::COMPOUND_EYES);
    assert_eq!(
        resolve(&dex, &eyes, &defender, &[96]),
        (BurnMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &eyes, &defender, &[97]),
        (BurnMoveOutcome::Miss, 1)
    );
}

/// `Cmd_accuracycheck` ignores the Evasion stage of a target carrying
/// `STATUS2_FORESIGHT` (`battle_script_commands.c:1128-1142`), so a raised
/// Evasion that makes roll 74 miss no longer does once the target is
/// identified.
#[test]
fn an_identified_target_s_evasion_is_ignored() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    let mut defender = mon(&dex, ZIGZAGOON);
    *defender.stages_mut() = {
        let mut stages = defender.stages();
        stages.evasion = StatStage::new(6).unwrap();
        stages
    };
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[74]),
        (BurnMoveOutcome::Miss, 1)
    );

    defender.volatiles_mut().set_foresight();
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[74]),
        (BurnMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[75]),
        (BurnMoveOutcome::Miss, 1)
    );
}

#[test]
fn a_non_fire_flash_fire_holder_absorbs_a_landed_attempt() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    // A Trace holder that copied Flash Fire is Normal-typed.
    let mut holder = mon(&dex, PORYGON);
    holder.trace_ability(AbilityId::FLASH_FIRE);
    assert_eq!(
        resolve(&dex, &attacker, &holder, &[74]),
        (
            BurnMoveOutcome::FlashFireBlocked {
                first_activation: true
            },
            1
        )
    );
    // A miss never reaches the absorption step.
    assert_eq!(
        resolve(&dex, &attacker, &holder, &[75]),
        (BurnMoveOutcome::Miss, 1)
    );
    holder.volatiles_mut().activate_flash_fire();
    assert_eq!(
        resolve(&dex, &attacker, &holder, &[0]),
        (
            BurnMoveOutcome::FlashFireBlocked {
                first_activation: false
            },
            1
        )
    );
    // A frozen holder takes the move like any other target (`battle_util.c:2704`)
    // but the frozen status is itself an earlier guard exit.
    holder.set_status1(Status1::Frozen);
    assert_eq!(
        resolve(&dex, &attacker, &holder, &[]),
        (BurnMoveOutcome::AlreadyStatused, 0)
    );
}

#[test]
fn a_native_fire_typed_flash_fire_holder_exits_at_the_type_guard() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    let holder = mon(&dex, VULPIX);
    assert_eq!(holder.ability(), AbilityId::FLASH_FIRE);
    assert_eq!(
        resolve(&dex, &attacker, &holder, &[]),
        (BurnMoveOutcome::TypeProtected, 0)
    );
}
