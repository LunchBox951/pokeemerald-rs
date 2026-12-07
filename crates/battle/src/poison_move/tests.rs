use super::{
    ensure_resolvable, is_poison_effect, resolve_poison_move, PoisonMoveOutcome, EFFECT_POISON,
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

/// `MOVE_POISON_POWDER`: Poison, 75 accuracy, 35 PP.
const POWDER: MoveId = MoveId::POISON_POWDER;
/// `MOVE_POISON_GAS`: Poison, 55 accuracy, 40 PP.
const GAS: MoveId = MoveId::POISON_GAS;
const BOTH: [(MoveId, u16, u16); 2] = [(POWDER, 74, 75), (GAS, 54, 55)];

const ZIGZAGOON: SpeciesId = SpeciesId(288);
const WURMPLE: SpeciesId = SpeciesId(290);
const SANDSHREW: SpeciesId = SpeciesId(27);
const TREECKO: SpeciesId = SpeciesId(277);
const ZANGOOSE: SpeciesId = SpeciesId(380);
/// `SPECIES_REMORAID`: Hustle.
const REMORAID: SpeciesId = SpeciesId(223);
/// `SPECIES_BUTTERFREE`: Compound Eyes.
const BUTTERFREE: SpeciesId = SpeciesId(12);

fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    BattlePokemon::new(dex, species, 10, MAX_IVS, 0, vec![MoveId::TACKLE]).unwrap()
}

fn resolve(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    script: &[u16],
) -> (PoisonMoveOutcome, usize) {
    let mut rng = SequenceRng::new(script.iter().copied());
    let outcome = resolve_poison_move(dex, move_id, attacker, defender, &mut rng).unwrap();
    (outcome, rng.draws())
}

#[test]
fn the_family_is_exactly_poison_powder_and_poison_gas() {
    let dex = Dex::new();
    assert!(is_poison_effect(EFFECT_POISON));
    for (move_id, accuracy, pp) in [(POWDER, 75, 35), (GAS, 55, 40)] {
        assert_eq!(ensure_resolvable(&dex, move_id), Ok(()), "{move_id:?}");
        let data = dex.move_data(move_id).unwrap();
        assert_eq!(data.effect, EFFECT_POISON);
        assert_eq!(data.accuracy, accuracy, "{move_id:?}");
        assert_eq!(data.pp, pp, "{move_id:?}");
        assert_eq!(data.power, 0, "{move_id:?}");
        assert_eq!(data.move_type.battle_type(), Some(Type::Poison));
    }
    let members: Vec<_> = (0..=u16::MAX)
        .map(MoveId)
        .filter(|id| dex.move_data(*id).is_ok_and(|m| is_poison_effect(m.effect)))
        .collect();
    assert_eq!(members, [POWDER, GAS]);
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
            MoveId::TOXIC,
            BattleError::UnsupportedMoveEffect(MoveId::TOXIC),
        ),
        (
            MoveId::POISON_STING,
            BattleError::UnsupportedMoveEffect(MoveId::POISON_STING),
        ),
        (MoveId(60_000), BattleError::UnknownMove(MoveId(60_000))),
    ] {
        assert_eq!(ensure_resolvable(&dex, move_id), Err(error));
        let (a, d) = (mon(&dex, WURMPLE), mon(&dex, ZIGZAGOON));
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            resolve_poison_move(&dex, move_id, &a, &d, &mut rng),
            Err(error)
        );
    }
}

#[test]
fn immunity_precedes_every_other_guard() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for status in [
        Status1::Healthy,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 0 },
        Status1::Burned,
    ] {
        for (move_id, _, _) in BOTH {
            let mut defender = mon(&dex, ZANGOOSE);
            assert_eq!(defender.ability(), AbilityId::IMMUNITY);
            defender.set_temporary_type(Type::Steel);
            defender.set_status1(status);
            assert_eq!(
                resolve(&dex, move_id, &attacker, &defender, &[]),
                (PoisonMoveOutcome::ImmunityProtected, 0),
                "{move_id:?} {status:?}"
            );
        }
    }
}

#[test]
fn already_poisoned_precedes_the_type_guard() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for status in [
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 0 },
        Status1::BadPoisoned { counter: 5 },
        Status1::BadPoisoned { counter: 15 },
    ] {
        for ty in [Type::Poison, Type::Steel, Type::Normal] {
            for (move_id, _, _) in BOTH {
                let mut defender = mon(&dex, ZIGZAGOON);
                defender.set_temporary_type(ty);
                defender.set_status1(status);
                assert_eq!(
                    resolve(&dex, move_id, &attacker, &defender, &[]),
                    (PoisonMoveOutcome::AlreadyPoisoned, 0),
                    "{move_id:?} {ty:?} {status:?}"
                );
                assert_eq!(defender.status1(), status, "never rewritten");
            }
        }
    }
}

#[test]
fn the_type_guard_precedes_another_primary_status() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for ty in [Type::Poison, Type::Steel] {
        for status in [Status1::Healthy, Status1::Burned, Status1::Paralysed] {
            for (move_id, _, _) in BOTH {
                let mut defender = mon(&dex, ZIGZAGOON);
                defender.set_temporary_type(ty);
                defender.set_status1(status);
                assert_eq!(
                    resolve(&dex, move_id, &attacker, &defender, &[]),
                    (PoisonMoveOutcome::TypeProtected, 0),
                    "{move_id:?} {ty:?} {status:?}"
                );
            }
        }
    }
}

#[test]
fn another_primary_status_fails_before_accuracy() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for status in [
        Status1::Burned,
        Status1::Paralysed,
        Status1::Frozen,
        Status1::Asleep { turns: 2 },
    ] {
        for (move_id, _, _) in BOTH {
            let mut defender = mon(&dex, ZIGZAGOON);
            defender.set_status1(status);
            assert_eq!(
                resolve(&dex, move_id, &attacker, &defender, &[]),
                (PoisonMoveOutcome::AlreadyStatused, 0),
                "{move_id:?} {status:?}"
            );
        }
    }
}

#[test]
fn accuracy_is_one_draw_pinned_at_75_and_55() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    let defender = mon(&dex, ZIGZAGOON);
    for (move_id, last_hit, first_miss) in BOTH {
        assert_eq!(
            resolve(&dex, move_id, &attacker, &defender, &[last_hit]),
            (PoisonMoveOutcome::Applied, 1),
            "{move_id:?}"
        );
        assert_eq!(
            resolve(&dex, move_id, &attacker, &defender, &[first_miss]),
            (PoisonMoveOutcome::Miss, 1),
            "{move_id:?}"
        );
        assert_eq!(defender.status1(), Status1::Healthy, "the resolver is pure");
    }
}

#[test]
fn shield_dust_ground_and_grass_targets_are_still_poisoned() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    for species in [WURMPLE, SANDSHREW, TREECKO] {
        for (move_id, _, _) in BOTH {
            let defender = mon(&dex, species);
            assert_eq!(
                resolve(&dex, move_id, &attacker, &defender, &[0]),
                (PoisonMoveOutcome::Applied, 1),
                "{move_id:?} {species:?}"
            );
        }
    }
    assert_eq!(mon(&dex, WURMPLE).ability(), AbilityId::SHIELD_DUST);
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
        resolve(&dex, POWDER, &lowered, &defender, &[55]),
        (PoisonMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, POWDER, &lowered, &defender, &[56]),
        (PoisonMoveOutcome::Miss, 1)
    );

    // Hustle scales a physical (Poison) move by 80/100: 75 -> 60, 55 -> 44.
    let hustle = mon(&dex, REMORAID);
    assert_eq!(hustle.ability(), AbilityId::HUSTLE);
    for (move_id, threshold) in [(POWDER, 60), (GAS, 44)] {
        assert_eq!(
            resolve(&dex, move_id, &hustle, &defender, &[threshold - 1]),
            (PoisonMoveOutcome::Applied, 1)
        );
        assert_eq!(
            resolve(&dex, move_id, &hustle, &defender, &[threshold]),
            (PoisonMoveOutcome::Miss, 1)
        );
    }

    // Compound Eyes scales by 130/100: 75 -> 97, 55 -> 71.
    let eyes = mon(&dex, BUTTERFREE);
    assert_eq!(eyes.ability(), AbilityId::COMPOUND_EYES);
    for (move_id, threshold) in [(POWDER, 97), (GAS, 71)] {
        assert_eq!(
            resolve(&dex, move_id, &eyes, &defender, &[threshold - 1]),
            (PoisonMoveOutcome::Applied, 1)
        );
        assert_eq!(
            resolve(&dex, move_id, &eyes, &defender, &[threshold]),
            (PoisonMoveOutcome::Miss, 1)
        );
    }
}
