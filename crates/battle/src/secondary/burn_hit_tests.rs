//! `EFFECT_BURN_HIT` and `EFFECT_BLAZE_KICK`'s burn secondary: chance, silent
//! guards, and the admission screens. They share
//! `BattleScript_EffectBurnHit` (`data/battle_scripts_1.s:25,221,362-364`) and
//! `SetMoveEffect`'s `MOVE_EFFECT_BURN` arm
//! (`battle_script_commands.c:2341-2379,2912-2930`).

use super::{
    ensure_admissible, is_burn_hit_effect, is_thaw_hit_effect, spend_effect_chance_draw,
    trampoline_for_effect, SecondaryApplication,
};
use crate::critical::crit_stage_for_effect;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, Ivs};
use crate::script_rng::SequenceRng;
use crate::status1::Status1;
use assets::{AbilityId, MoveEffect, MoveId, SpeciesId};

/// Every move that runs `BattleScript_EffectBurnHit`, with its own chance.
const BURN_HITS: [(MoveId, u16); 6] = [
    (MoveId::EMBER, 10),
    (MoveId::FIRE_PUNCH, 10),
    (MoveId::FLAMETHROWER, 10),
    (MoveId::FIRE_BLAST, 10),
    (MoveId::HEAT_WAVE, 10),
    (MoveId::BLAZE_KICK, 10),
];

const ZIGZAGOON: u16 = 288;
/// Mono Fire-type with Blaze.
const CHARMANDER: u16 = 4;
/// Water Veil in its second ability slot.
const GOLDEEN: u16 = 118;
const WURMPLE: u16 = 290;
const DUNSPARCE: u16 = 206;
const RALTS: u16 = 392;
const WATER_VEIL_SLOT: u8 = 1;

const MAX_IVS: Ivs = Ivs {
    hp: 31,
    attack: 31,
    defense: 31,
    speed: 31,
    sp_attack: 31,
    sp_defense: 31,
};

fn mon(dex: &Dex, species: u16) -> BattlePokemon {
    BattlePokemon::new(
        dex,
        SpeciesId(species),
        10,
        MAX_IVS,
        0,
        vec![MoveId::TACKLE],
    )
    .unwrap()
}

fn water_veil_goldeen(dex: &Dex) -> BattlePokemon {
    let goldeen = mon(dex, GOLDEEN).with_ability_slot(WATER_VEIL_SLOT);
    assert_eq!(goldeen.ability(), AbilityId::WATER_VEIL);
    goldeen
}

fn resolve(
    move_id: MoveId,
    roll: u16,
    hit_had_effect: bool,
    defender: &BattlePokemon,
) -> Result<SecondaryApplication, BattleError> {
    let mut rng = SequenceRng::new([roll]);
    let result = spend_effect_chance_draw(
        &Dex::new(),
        move_id,
        AbilityId::NONE,
        hit_had_effect,
        defender,
        &mut rng,
    );
    assert_eq!(rng.draws(), 1, "exactly one chance draw");
    result
}

#[test]
fn burn_hit_and_blaze_kick_are_the_burn_hit_effects_and_thaw_hit_is_not() {
    let dex = Dex::new();
    for (move_id, _) in BURN_HITS {
        let effect = dex.move_data(move_id).unwrap().effect;
        assert!(is_burn_hit_effect(effect), "{move_id:?}");
        assert!(!is_thaw_hit_effect(effect), "{move_id:?}");
        assert!(trampoline_for_effect(effect).is_some_and(|row| !row.certain
            && !row.affects_user
            && row.move_effect == "MOVE_EFFECT_BURN"));
    }
    assert!(is_burn_hit_effect(MoveEffect::BURN_HIT));
    assert!(is_burn_hit_effect(MoveEffect::BLAZE_KICK));
    assert!(!is_burn_hit_effect(MoveEffect::THAW_HIT));
    assert!(!is_burn_hit_effect(MoveEffect::FREEZE_HIT));
}

#[test]
fn blaze_kick_keeps_its_own_effect_and_critical_stage() {
    let dex = Dex::new();
    assert_eq!(
        dex.move_data(MoveId::BLAZE_KICK).unwrap().effect,
        MoveEffect::BLAZE_KICK
    );
    assert_eq!(crit_stage_for_effect(MoveEffect::BLAZE_KICK), 1);
    assert_eq!(crit_stage_for_effect(MoveEffect::BURN_HIT), 0);
}

#[test]
fn the_burn_chance_is_strict_and_spends_one_draw_either_way() {
    let dex = Dex::new();
    let defender = mon(&dex, ZIGZAGOON);
    for (move_id, chance) in BURN_HITS {
        assert_eq!(
            dex.move_data(move_id).unwrap().secondary_effect_chance,
            u8::try_from(chance).unwrap()
        );
        for (roll, expected) in [
            (0, SecondaryApplication::Burn),
            (chance - 1, SecondaryApplication::Burn),
            (chance, SecondaryApplication::None),
            (99, SecondaryApplication::None),
            (100 + chance - 1, SecondaryApplication::Burn),
            (100 + chance, SecondaryApplication::None),
        ] {
            assert_eq!(
                resolve(move_id, roll, true, &defender),
                Ok(expected),
                "{move_id:?} roll {roll}"
            );
        }
        assert_eq!(
            resolve(move_id, 0, false, &defender),
            Ok(SecondaryApplication::None),
            "{move_id:?}: an ineffective hit never carries the secondary"
        );
    }
}

#[test]
fn fire_water_veil_shield_dust_and_an_existing_status_silently_block_the_burn() {
    let dex = Dex::new();
    let shield_dust = mon(&dex, WURMPLE);
    assert_eq!(shield_dust.ability(), AbilityId::SHIELD_DUST);
    let mut statused = mon(&dex, ZIGZAGOON);
    statused.set_status1(Status1::Paralysed);
    for (name, defender) in [
        ("Fire type", mon(&dex, CHARMANDER)),
        ("Water Veil", water_veil_goldeen(&dex)),
        ("Shield Dust", shield_dust),
        ("existing status", statused),
    ] {
        for (move_id, _) in BURN_HITS {
            assert_eq!(
                resolve(move_id, 0, true, &defender),
                Ok(SecondaryApplication::None),
                "{name} {move_id:?}"
            );
        }
    }
}

#[test]
fn a_burn_that_could_land_on_a_synchronize_holder_is_refused() {
    let dex = Dex::new();
    let attacker = mon(&dex, ZIGZAGOON);
    let ralts = mon(&dex, RALTS);
    assert_eq!(ralts.ability(), AbilityId::SYNCHRONIZE);
    let refused = Err(BattleError::UnportedAbilityInteraction(
        AbilityId::SYNCHRONIZE,
    ));
    for (move_id, _) in BURN_HITS {
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &ralts),
            refused,
            "{move_id:?}"
        );
        let mut frozen = ralts.clone();
        frozen.set_status1(Status1::Frozen);
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &frozen),
            refused,
            "{move_id:?}: a frozen holder can thaw before the move executes"
        );
        let mut paralysed = ralts.clone();
        paralysed.set_status1(Status1::Paralysed);
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &paralysed),
            Ok(()),
            "{move_id:?}: a permanent status already blocks the burn"
        );
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &mon(&dex, CHARMANDER)),
            Ok(()),
            "{move_id:?}: a Fire type never burns"
        );
    }
}

#[test]
fn serene_grace_is_refused_only_where_its_doubled_chance_is_observable() {
    let dex = Dex::new();
    let attacker = mon(&dex, DUNSPARCE);
    assert_eq!(attacker.ability(), AbilityId::SERENE_GRACE);
    let refused = Err(BattleError::UnportedAbilityInteraction(
        AbilityId::SERENE_GRACE,
    ));
    for (move_id, _) in BURN_HITS {
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &mon(&dex, ZIGZAGOON)),
            refused,
            "{move_id:?} could burn"
        );
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &mon(&dex, CHARMANDER)),
            Ok(()),
            "{move_id:?} against a Fire type is silent at any chance"
        );
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &mon(&dex, WURMPLE)),
            Ok(()),
            "{move_id:?} against Shield Dust is silent at any chance"
        );
        assert_eq!(
            ensure_admissible(&dex, move_id, &attacker, &water_veil_goldeen(&dex)),
            Ok(()),
            "{move_id:?}: a doubled 20% is still a silent discard against Water Veil"
        );
    }
}
