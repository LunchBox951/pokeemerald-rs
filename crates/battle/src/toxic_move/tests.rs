use super::{
    ensure_resolvable, is_toxic_effect, resolve_toxic_move, ToxicMoveOutcome, EFFECT_TOXIC,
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

/// `MOVE_TOXIC`: Poison, 85 accuracy, 10 PP.
const TOXIC: MoveId = MoveId::TOXIC;

const ZIGZAGOON: SpeciesId = SpeciesId(288);
const WURMPLE: SpeciesId = SpeciesId(290);
const ZANGOOSE: SpeciesId = SpeciesId(380);
/// `SPECIES_REMORAID`: Hustle.
const REMORAID: SpeciesId = SpeciesId(223);
/// `SPECIES_BUTTERFREE`: Compound Eyes.
const BUTTERFREE: SpeciesId = SpeciesId(12);
/// `SPECIES_BULBASAUR`: Grass/Poison.
const BULBASAUR: SpeciesId = SpeciesId(1);

fn mon(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    BattlePokemon::new(dex, species, 10, MAX_IVS, 0, vec![MoveId::TACKLE]).unwrap()
}

fn resolve(
    dex: &Dex,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    script: &[u16],
) -> (ToxicMoveOutcome, usize) {
    let mut rng = SequenceRng::new(script.iter().copied());
    let outcome = resolve_toxic_move(dex, TOXIC, attacker, defender, &mut rng).unwrap();
    (outcome, rng.draws())
}

#[test]
fn the_family_is_exactly_toxic() {
    let dex = Dex::new();
    assert!(is_toxic_effect(EFFECT_TOXIC));
    assert_eq!(ensure_resolvable(&dex, TOXIC), Ok(()));
    let data = dex.move_data(TOXIC).unwrap();
    assert_eq!(data.effect, EFFECT_TOXIC);
    assert_eq!(data.accuracy, 85);
    assert_eq!(data.pp, 10);
    assert_eq!(data.power, 0);
    assert_eq!(data.move_type.battle_type(), Some(Type::Poison));
    let members: Vec<_> = (0..=u16::MAX)
        .map(MoveId)
        .filter(|id| dex.move_data(*id).is_ok_and(|m| is_toxic_effect(m.effect)))
        .collect();
    assert_eq!(members, [TOXIC]);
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
            MoveId::POISON_POWDER,
            BattleError::UnsupportedMoveEffect(MoveId::POISON_POWDER),
        ),
        (
            MoveId::POISON_FANG,
            BattleError::UnsupportedMoveEffect(MoveId::POISON_FANG),
        ),
        (MoveId(60_000), BattleError::UnknownMove(MoveId(60_000))),
    ] {
        assert_eq!(ensure_resolvable(&dex, move_id), Err(error));
        let (a, d) = (mon(&dex, WURMPLE), mon(&dex, ZIGZAGOON));
        let mut rng = SequenceRng::new([]);
        assert_eq!(
            resolve_toxic_move(&dex, move_id, &a, &d, &mut rng),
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
        let mut defender = mon(&dex, ZANGOOSE);
        assert_eq!(defender.ability(), AbilityId::IMMUNITY);
        defender.set_temporary_type(Type::Steel);
        defender.set_status1(status);
        assert_eq!(
            resolve(&dex, &attacker, &defender, &[]),
            (ToxicMoveOutcome::ImmunityProtected, 0),
            "{status:?}"
        );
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
            let mut defender = mon(&dex, ZIGZAGOON);
            defender.set_temporary_type(ty);
            defender.set_status1(status);
            assert_eq!(
                resolve(&dex, &attacker, &defender, &[]),
                (ToxicMoveOutcome::AlreadyPoisoned, 0),
                "{ty:?} {status:?}"
            );
            assert_eq!(defender.status1(), status, "never rewritten");
        }
    }
}

/// The one place Toxic's order differs from `BattleScript_EffectPoison`: any
/// other primary status exits generically before the Poison/Steel check.
#[test]
fn another_primary_status_precedes_the_type_guard() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for ty in [Type::Poison, Type::Steel, Type::Normal] {
        for status in [
            Status1::Burned,
            Status1::Paralysed,
            Status1::Frozen,
            Status1::Asleep { turns: 2 },
        ] {
            let mut defender = mon(&dex, ZIGZAGOON);
            defender.set_temporary_type(ty);
            defender.set_status1(status);
            assert_eq!(
                resolve(&dex, &attacker, &defender, &[]),
                (ToxicMoveOutcome::AlreadyStatused, 0),
                "{ty:?} {status:?}"
            );
        }
    }
}

#[test]
fn poison_and_steel_types_exit_before_accuracy() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    for ty in [Type::Poison, Type::Steel] {
        let mut defender = mon(&dex, ZIGZAGOON);
        defender.set_temporary_type(ty);
        assert_eq!(
            resolve(&dex, &attacker, &defender, &[]),
            (ToxicMoveOutcome::TypeProtected, 0),
            "{ty:?}"
        );
    }
    let bulbasaur = mon(&dex, BULBASAUR);
    assert_eq!(
        resolve(&dex, &attacker, &bulbasaur, &[]),
        (ToxicMoveOutcome::TypeProtected, 0)
    );
}

#[test]
fn accuracy_is_one_draw_pinned_at_85() {
    let dex = Dex::new();
    let attacker = mon(&dex, WURMPLE);
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[84]),
        (ToxicMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[85]),
        (ToxicMoveOutcome::Miss, 1)
    );
    assert_eq!(defender.status1(), Status1::Healthy, "the resolver is pure");
}

#[test]
fn a_poison_type_user_gets_no_automatic_hit() {
    let dex = Dex::new();
    let user = mon(&dex, BULBASAUR);
    assert!(user.types().contains(&Type::Poison));
    let defender = mon(&dex, ZIGZAGOON);
    assert_eq!(
        resolve(&dex, &user, &defender, &[84]),
        (ToxicMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &user, &defender, &[85]),
        (ToxicMoveOutcome::Miss, 1),
        "a Poison-type user still rolls accuracy"
    );
}

#[test]
fn shield_dust_does_not_block_the_primary_application() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let defender = mon(&dex, WURMPLE);
    assert_eq!(defender.ability(), AbilityId::SHIELD_DUST);
    assert_eq!(
        resolve(&dex, &attacker, &defender, &[0]),
        (ToxicMoveOutcome::Applied, 1)
    );
}

#[test]
fn accuracy_modifiers_feed_the_single_draw() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);

    // Accuracy stage -1 scales by 75/100: 85 -> 63.
    let mut lowered = mon(&dex, WURMPLE);
    *lowered.stages_mut() = {
        let mut stages = lowered.stages();
        stages.accuracy = StatStage::new(-1).unwrap();
        stages
    };
    assert_eq!(
        resolve(&dex, &lowered, &defender, &[62]),
        (ToxicMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &lowered, &defender, &[63]),
        (ToxicMoveOutcome::Miss, 1)
    );

    // Hustle scales a physical (Poison) move by 80/100: 85 -> 68.
    let hustle = mon(&dex, REMORAID);
    assert_eq!(hustle.ability(), AbilityId::HUSTLE);
    assert_eq!(
        resolve(&dex, &hustle, &defender, &[67]),
        (ToxicMoveOutcome::Applied, 1)
    );
    assert_eq!(
        resolve(&dex, &hustle, &defender, &[68]),
        (ToxicMoveOutcome::Miss, 1)
    );

    // Compound Eyes scales by 130/100: 85 -> 110, so every draw hits.
    let eyes = mon(&dex, BUTTERFREE);
    assert_eq!(eyes.ability(), AbilityId::COMPOUND_EYES);
    for draw in [0, 99] {
        assert_eq!(
            resolve(&dex, &eyes, &defender, &[draw]),
            (ToxicMoveOutcome::Applied, 1)
        );
    }
}
