//! Both constructors refuse move-end-cured status/ability pairs
//! (`battle_util.c:2873-2951`) and always-refused abilities (Intimidate,
//! Drizzle, Drought, Sand Stream), before any RNG draw.

use crate::common::{admission_script, max_iv_mon, SequenceRng};
use assets::trainers::TrainerId;
use assets::{AbilityId, MoveId, SpeciesId};
use battle::{Battle, BattleError, BattlePokemon, Dex, Status1};

const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

fn mon(species: SpeciesId, slot: u8, status: Status1) -> BattlePokemon {
    let dex = Dex::new();
    let mut mon = max_iv_mon(&dex, species.0, 20, vec![MoveId::TACKLE]).with_ability_slot(slot);
    mon.set_status1(status);
    mon
}

fn healthy(species: SpeciesId) -> BattlePokemon {
    mon(species, 0, Status1::Healthy)
}

fn refused() -> [(BattlePokemon, AbilityId); 16] {
    [
        (healthy(SpeciesId::MIGHTYENA), AbilityId::INTIMIDATE),
        (healthy(SpeciesId::EKANS), AbilityId::INTIMIDATE),
        (
            mon(SpeciesId::MAWILE, 1, Status1::Healthy),
            AbilityId::INTIMIDATE,
        ),
        (healthy(SpeciesId::KYOGRE), AbilityId::DRIZZLE),
        (healthy(SpeciesId::GROUDON), AbilityId::DROUGHT),
        (healthy(SpeciesId::TYRANITAR), AbilityId::SAND_STREAM),
        (
            mon(SpeciesId::PERSIAN, 0, Status1::Paralysed),
            AbilityId::LIMBER,
        ),
        (
            mon(SpeciesId::SNORLAX, 0, Status1::Poisoned),
            AbilityId::IMMUNITY,
        ),
        // Immunity cures bad poison too, whatever its stored counter
        // (`battle_util.c:2878`-`:2883`).
        (
            mon(SpeciesId::SNORLAX, 0, Status1::BadPoisoned { counter: 0 }),
            AbilityId::IMMUNITY,
        ),
        (
            mon(SpeciesId::SNORLAX, 0, Status1::BadPoisoned { counter: 5 }),
            AbilityId::IMMUNITY,
        ),
        (
            mon(SpeciesId::SNORLAX, 0, Status1::BadPoisoned { counter: 15 }),
            AbilityId::IMMUNITY,
        ),
        (
            mon(SpeciesId::GOLDEEN, 1, Status1::Burned),
            AbilityId::WATER_VEIL,
        ),
        (
            mon(SpeciesId::SLUGMA, 0, Status1::Frozen),
            AbilityId::MAGMA_ARMOR,
        ),
        (
            mon(SpeciesId::HOOTHOOT, 0, Status1::Asleep { turns: 3 }),
            AbilityId::INSOMNIA,
        ),
        (
            mon(SpeciesId::MANKEY, 0, Status1::Asleep { turns: 3 }),
            AbilityId::VITAL_SPIRIT,
        ),
        {
            let mut spinda = healthy(SpeciesId::SPINDA);
            assert_eq!(spinda.ability(), AbilityId::OWN_TEMPO);
            spinda.volatiles_mut().set_confusion(3);
            (spinda, AbilityId::OWN_TEMPO)
        },
    ]
}

fn assert_refused_without_draws(
    result: &Result<Battle, BattleError>,
    ability: AbilityId,
    rng: &SequenceRng,
) {
    assert!(matches!(
        result,
        Err(BattleError::UnportedAbilityInteraction(found)) if *found == ability
    ));
    assert_eq!(rng.draws(), 0, "refusal precedes every constructor draw");
}

fn wild(
    player: BattlePokemon,
    reserves: Vec<BattlePokemon>,
    enemy: BattlePokemon,
    first_battle: bool,
    rng: &mut SequenceRng,
) -> Result<Battle, BattleError> {
    Battle::new_with_player_reserves(Dex::new(), player, reserves, enemy, first_battle, rng)
}

fn trainer(
    player: BattlePokemon,
    reserves: Vec<BattlePokemon>,
    party: Vec<BattlePokemon>,
    rng: &mut SequenceRng,
) -> Result<Battle, BattleError> {
    Battle::new_trainer_with_player_reserves(
        Dex::new(),
        player,
        reserves,
        MAY_ROUTE_103_MUDKIP,
        party,
        rng,
    )
}

#[test]
fn wild_constructor_refuses_an_active_player_before_drawing() {
    for first_battle in [false, true] {
        for (bad, ability) in refused() {
            let mut rng = SequenceRng::new([]);
            let result = wild(
                bad,
                vec![],
                healthy(SpeciesId::ZIGZAGOON),
                first_battle,
                &mut rng,
            );
            assert_refused_without_draws(&result, ability, &rng);
        }
    }
}

#[test]
fn wild_constructor_refuses_an_active_enemy_before_drawing() {
    for (bad, ability) in refused() {
        let mut rng = SequenceRng::new([]);
        let result = wild(healthy(SpeciesId::ZIGZAGOON), vec![], bad, false, &mut rng);
        assert_refused_without_draws(&result, ability, &rng);
    }
}

#[test]
fn wild_constructor_refuses_a_later_player_reserve_before_drawing() {
    for (bad, ability) in refused() {
        let mut rng = SequenceRng::new([]);
        let reserves = vec![healthy(SpeciesId::TREECKO), bad];
        let result = wild(
            healthy(SpeciesId::MUDKIP),
            reserves,
            healthy(SpeciesId::ZIGZAGOON),
            false,
            &mut rng,
        );
        assert_refused_without_draws(&result, ability, &rng);
    }
}

#[test]
fn trainer_constructor_refuses_an_active_player_before_drawing() {
    for (bad, ability) in refused() {
        let mut rng = SequenceRng::new([]);
        let result = trainer(bad, vec![], vec![healthy(SpeciesId::TREECKO)], &mut rng);
        assert_refused_without_draws(&result, ability, &rng);
    }
}

#[test]
fn trainer_constructor_refuses_the_active_enemy_before_drawing() {
    for (bad, ability) in refused() {
        let mut rng = SequenceRng::new([]);
        let result = trainer(healthy(SpeciesId::MUDKIP), vec![], vec![bad], &mut rng);
        assert_refused_without_draws(&result, ability, &rng);
    }
}

#[test]
fn trainer_constructor_refuses_a_later_bench_member_before_drawing() {
    for (bad, ability) in refused() {
        let mut rng = SequenceRng::new([]);
        let party = vec![
            healthy(SpeciesId::TREECKO),
            healthy(SpeciesId::TREECKO),
            bad,
        ];
        let result = trainer(healthy(SpeciesId::MUDKIP), vec![], party, &mut rng);
        assert_refused_without_draws(&result, ability, &rng);
    }
}

#[test]
fn trainer_constructor_refuses_a_later_player_reserve_before_drawing() {
    for (bad, ability) in refused() {
        let mut rng = SequenceRng::new([]);
        let reserves = vec![healthy(SpeciesId::TORCHIC), bad];
        let result = trainer(
            healthy(SpeciesId::MUDKIP),
            reserves,
            vec![healthy(SpeciesId::TREECKO)],
            &mut rng,
        );
        assert_refused_without_draws(&result, ability, &rng);
    }
}

const EFFECT_SPORE_HOLDERS: [SpeciesId; 4] = [
    SpeciesId::PARAS,
    SpeciesId::PARASECT,
    SpeciesId::SHROOMISH,
    SpeciesId::BRELOOM,
];

/// Truant's whole species line: its loafing alternation is modelled, so both
/// are admitted wherever they stand.
const TRUANT_HOLDERS: [SpeciesId; 2] = [SpeciesId::SLAKOTH, SpeciesId::SLAKING];

/// The constructor script for `player` against `enemy`: the order tiebreak is
/// drawn only when their turn-order Speeds tie.
fn admission_script_for(player: &BattlePokemon, enemy: &BattlePokemon) -> Vec<u16> {
    admission_script(player.speed_for_turn_order() == enemy.speed_for_turn_order())
}

#[test]
fn effect_spore_holders_are_admitted_on_every_participant_path() {
    for species in EFFECT_SPORE_HOLDERS {
        for status in [Status1::Healthy, Status1::Paralysed, Status1::Poisoned] {
            let holder = || {
                let holder = mon(species, 0, status);
                assert_eq!(holder.ability(), AbilityId::EFFECT_SPORE);
                holder
            };
            let opponent = || healthy(SpeciesId::ZIGZAGOON);
            let lead = || healthy(SpeciesId::MUDKIP);

            let mut rng = SequenceRng::new(admission_script_for(&holder(), &opponent()));
            wild(holder(), vec![], opponent(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&opponent(), &holder()));
            wild(opponent(), vec![], holder(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            wild(lead(), vec![holder()], opponent(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&holder(), &opponent()));
            trainer(holder(), vec![], vec![opponent()], &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &holder()));
            trainer(lead(), vec![], vec![holder()], &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            trainer(
                lead(),
                vec![],
                vec![opponent(), opponent(), holder()],
                &mut rng,
            )
            .unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            trainer(lead(), vec![holder()], vec![opponent()], &mut rng).unwrap();
            rng.assert_exhausted();
        }
    }
}

/// Cute Charm's whole species pool: its contact infatuation is modelled
/// (`battle_util.c:2851`-`:2870`), so every holder is admitted wherever it stands.
const CUTE_CHARM_HOLDERS: [SpeciesId; 3] =
    [SpeciesId::CLEFAIRY, SpeciesId::SKITTY, SpeciesId::DELCATTY];

#[test]
fn cute_charm_holders_are_admitted_on_every_participant_path() {
    for species in CUTE_CHARM_HOLDERS {
        for status in [Status1::Healthy, Status1::Paralysed, Status1::Poisoned] {
            let holder = || {
                let holder = mon(species, 0, status);
                assert_eq!(holder.ability(), AbilityId::CUTE_CHARM);
                holder
            };
            let opponent = || healthy(SpeciesId::ZIGZAGOON);
            let lead = || healthy(SpeciesId::MUDKIP);

            let mut rng = SequenceRng::new(admission_script_for(&holder(), &opponent()));
            wild(holder(), vec![], opponent(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&opponent(), &holder()));
            wild(opponent(), vec![], holder(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            wild(lead(), vec![holder()], opponent(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&holder(), &opponent()));
            trainer(holder(), vec![], vec![opponent()], &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &holder()));
            trainer(lead(), vec![], vec![holder()], &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            trainer(
                lead(),
                vec![],
                vec![opponent(), opponent(), holder()],
                &mut rng,
            )
            .unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            trainer(lead(), vec![holder()], vec![opponent()], &mut rng).unwrap();
            rng.assert_exhausted();
        }
    }
}

#[test]
fn truant_holders_are_admitted_on_every_participant_path() {
    for species in TRUANT_HOLDERS {
        for status in [Status1::Healthy, Status1::Paralysed, Status1::Poisoned] {
            let holder = || {
                let holder = mon(species, 0, status);
                assert_eq!(holder.ability(), AbilityId::TRUANT);
                holder
            };
            let opponent = || healthy(SpeciesId::ZIGZAGOON);
            let lead = || healthy(SpeciesId::MUDKIP);

            let mut rng = SequenceRng::new(admission_script_for(&holder(), &opponent()));
            wild(holder(), vec![], opponent(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&opponent(), &holder()));
            wild(opponent(), vec![], holder(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            wild(lead(), vec![holder()], opponent(), false, &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&holder(), &opponent()));
            trainer(holder(), vec![], vec![opponent()], &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &holder()));
            trainer(lead(), vec![], vec![holder()], &mut rng).unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            trainer(
                lead(),
                vec![],
                vec![opponent(), opponent(), holder()],
                &mut rng,
            )
            .unwrap();
            rng.assert_exhausted();

            let mut rng = SequenceRng::new(admission_script_for(&lead(), &opponent()));
            trainer(lead(), vec![holder()], vec![opponent()], &mut rng).unwrap();
            rng.assert_exhausted();
        }
    }
}

#[test]
fn a_fainted_reserve_is_admitted_because_it_can_never_enter() {
    assert_ne!(
        healthy(SpeciesId::MUDKIP).speed_for_turn_order(),
        healthy(SpeciesId::ZIGZAGOON).speed_for_turn_order(),
        "the active pair must not tie on Speed, so construction draws no tiebreak and admission_script(false) fits"
    );
    for (index, (mut bad, _)) in refused().into_iter().enumerate() {
        bad.apply_damage(u32::MAX);
        assert!(bad.is_fainted());
        let mut rng = SequenceRng::new(admission_script(false));
        wild(
            healthy(SpeciesId::MUDKIP),
            vec![bad],
            healthy(SpeciesId::ZIGZAGOON),
            false,
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
        let (mut bad, _) = refused().into_iter().nth(index).unwrap();
        bad.apply_damage(u32::MAX);
        let mut rng = SequenceRng::new(admission_script(false));
        trainer(
            healthy(SpeciesId::MUDKIP),
            vec![],
            vec![healthy(SpeciesId::ZIGZAGOON), bad],
            &mut rng,
        )
        .unwrap();
        rng.assert_exhausted();
    }
}

#[test]
fn confusion_is_refused_only_for_own_tempo() {
    let mut zigzagoon = healthy(SpeciesId::ZIGZAGOON);
    zigzagoon.volatiles_mut().set_confusion(3);
    let enemy = healthy(SpeciesId::ZIGZAGOON);
    assert_eq!(
        zigzagoon.speed_for_turn_order(),
        enemy.speed_for_turn_order(),
        "the mirror fixture ties on Speed, so construction draws the seed and the order tiebreak"
    );
    let mut rng = SequenceRng::new(admission_script(true));
    let battle = wild(zigzagoon, vec![], enemy, false, &mut rng).unwrap();
    assert!(battle.player().volatiles().confused());
    rng.assert_exhausted();

    let spinda = healthy(SpeciesId::SPINDA);
    let enemy = healthy(SpeciesId::ZIGZAGOON);
    assert_eq!(
        spinda.speed_for_turn_order(),
        enemy.speed_for_turn_order(),
        "Spinda ties Zigzagoon on Speed, so construction draws the seed and the order tiebreak"
    );
    let mut rng = SequenceRng::new(admission_script(true));
    wild(spinda, vec![], enemy, false, &mut rng).unwrap();
    rng.assert_exhausted();
}

#[test]
fn an_always_refused_ability_is_refused_whatever_the_status() {
    for (species, ability) in [
        (SpeciesId::MIGHTYENA, AbilityId::INTIMIDATE),
        (SpeciesId::KYOGRE, AbilityId::DRIZZLE),
        (SpeciesId::GROUDON, AbilityId::DROUGHT),
        (SpeciesId::TYRANITAR, AbilityId::SAND_STREAM),
    ] {
        for status in [Status1::Healthy, Status1::Paralysed, Status1::Poisoned] {
            always_refused_whatever(species, ability, status);
        }
    }
}

fn always_refused_whatever(species: SpeciesId, ability: AbilityId, status: Status1) {
    let mut rng = SequenceRng::new([]);
    let result = wild(
        mon(species, 0, status),
        vec![],
        healthy(SpeciesId::ZIGZAGOON),
        false,
        &mut rng,
    );
    assert_refused_without_draws(&result, ability, &rng);
    let mut rng = SequenceRng::new([]);
    let result = trainer(
        mon(species, 0, status),
        vec![],
        vec![healthy(SpeciesId::ZIGZAGOON)],
        &mut rng,
    );
    assert_refused_without_draws(&result, ability, &rng);
}

#[test]
fn the_selected_ability_slot_decides_not_the_species_pool() {
    for (species, slot, ability) in [
        (SpeciesId::EKANS, 1, AbilityId::SHED_SKIN),
        (SpeciesId::MAWILE, 0, AbilityId::HYPER_CUTTER),
        (SpeciesId::YANMA, 1, AbilityId::COMPOUND_EYES),
        (SpeciesId::RALTS, 0, AbilityId::SYNCHRONIZE),
        (SpeciesId::KIRLIA, 0, AbilityId::SYNCHRONIZE),
        (SpeciesId::GARDEVOIR, 0, AbilityId::SYNCHRONIZE),
    ] {
        let holder = mon(species, slot, Status1::Healthy);
        assert_eq!(holder.ability(), ability);
        let enemy = healthy(SpeciesId::ZIGZAGOON);
        assert_ne!(holder.speed_for_turn_order(), enemy.speed_for_turn_order());
        let mut rng = SequenceRng::new(admission_script(false));
        wild(holder, vec![], enemy, false, &mut rng).unwrap();
        rng.assert_exhausted();
    }

    let snorlax = mon(SpeciesId::SNORLAX, 1, Status1::Poisoned);
    assert_eq!(snorlax.ability(), AbilityId::THICK_FAT);
    let enemy = healthy(SpeciesId::ZIGZAGOON);
    assert_ne!(snorlax.speed_for_turn_order(), enemy.speed_for_turn_order());
    let mut rng = SequenceRng::new(admission_script(false));
    wild(snorlax, vec![], enemy, false, &mut rng).unwrap();
    rng.assert_exhausted();
}

/// Speed Boost is modelled: its end-turn stage and first-turn counter live in
/// `Battle`, so every side and bench slot admits it while unrelated refusals stay.
#[test]
fn speed_boost_holders_are_admitted_on_every_side_and_slot() {
    let tie_script = |player: &BattlePokemon, enemy: &BattlePokemon| {
        SequenceRng::new(admission_script(
            player.speed_for_turn_order() == enemy.speed_for_turn_order(),
        ))
    };
    for species in [SpeciesId::NINJASK, SpeciesId::YANMA] {
        let holder = || healthy(species);
        assert_eq!(holder().ability(), AbilityId::SPEED_BOOST);
        let foe = || healthy(SpeciesId::ZIGZAGOON);

        let mut rng = tie_script(&holder(), &foe());
        wild(holder(), vec![], foe(), false, &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &holder());
        wild(foe(), vec![], holder(), false, &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &foe());
        wild(foe(), vec![holder()], foe(), false, &mut rng).unwrap();
        rng.assert_exhausted();
        // The trainer AI cannot score against a two-ability player (Yanma) it
        // cannot tell apart, an unrelated refusal that stays.
        if species == SpeciesId::NINJASK {
            let mut rng = tie_script(&foe(), &foe());
            trainer(foe(), vec![holder()], vec![foe()], &mut rng).unwrap();
            rng.assert_exhausted();
        }
        let mut rng = tie_script(&foe(), &foe());
        trainer(foe(), vec![], vec![foe(), holder()], &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &holder());
        trainer(foe(), vec![], vec![holder()], &mut rng).unwrap();
        rng.assert_exhausted();
    }
}

#[test]
fn a_speed_boost_holder_does_not_excuse_an_unrelated_refusal() {
    let holder = || healthy(SpeciesId::NINJASK);
    let mut rng = SequenceRng::new([]);
    let result = wild(
        holder(),
        vec![healthy(SpeciesId::MIGHTYENA)],
        healthy(SpeciesId::ZIGZAGOON),
        false,
        &mut rng,
    );
    assert_refused_without_draws(&result, AbilityId::INTIMIDATE, &rng);
    let mut rng = SequenceRng::new([]);
    let result = trainer(
        healthy(SpeciesId::ZIGZAGOON),
        vec![],
        vec![holder(), healthy(SpeciesId::KYOGRE)],
        &mut rng,
    );
    assert_refused_without_draws(&result, AbilityId::DRIZZLE, &rng);
}

/// Color Change is modelled: its type change lives in the on-damage seam and the
/// battle-only typing, so every side and bench slot admits it, whatever the
/// holder's status, while unrelated refusals stay.
#[test]
fn color_change_holders_are_admitted_on_every_side_and_slot() {
    let tie_script = |player: &BattlePokemon, enemy: &BattlePokemon| {
        SequenceRng::new(admission_script(
            player.speed_for_turn_order() == enemy.speed_for_turn_order(),
        ))
    };
    for status in [Status1::Healthy, Status1::Paralysed, Status1::Poisoned] {
        let holder = || mon(SpeciesId::KECLEON, 0, status);
        assert_eq!(holder().ability(), AbilityId::COLOR_CHANGE);
        let foe = || healthy(SpeciesId::ZIGZAGOON);

        let mut rng = tie_script(&holder(), &foe());
        wild(holder(), vec![], foe(), false, &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &holder());
        wild(foe(), vec![], holder(), false, &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &foe());
        wild(foe(), vec![holder()], foe(), false, &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &foe());
        trainer(foe(), vec![holder()], vec![foe()], &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &foe());
        trainer(foe(), vec![], vec![foe(), holder()], &mut rng).unwrap();
        rng.assert_exhausted();
        let mut rng = tie_script(&foe(), &holder());
        trainer(foe(), vec![], vec![holder()], &mut rng).unwrap();
        rng.assert_exhausted();
    }
}

/// Flame Body is modelled: its contact burn lives in the on-damage seam, so
/// every side and bench slot admits it, whatever the holder's status, while
/// unrelated refusals stay.
#[test]
fn flame_body_holders_are_admitted_on_every_side_and_slot() {
    let tie_script = |player: &BattlePokemon, enemy: &BattlePokemon| {
        SequenceRng::new(admission_script(
            player.speed_for_turn_order() == enemy.speed_for_turn_order(),
        ))
    };
    for (species, slot) in [(SpeciesId::MAGMAR, 0), (SpeciesId::SLUGMA, 1)] {
        for status in [Status1::Healthy, Status1::Paralysed, Status1::Poisoned] {
            let holder = || mon(species, slot, status);
            assert_eq!(holder().ability(), AbilityId::FLAME_BODY);
            let foe = || healthy(SpeciesId::ZIGZAGOON);

            let mut rng = tie_script(&holder(), &foe());
            wild(holder(), vec![], foe(), false, &mut rng).unwrap();
            rng.assert_exhausted();
            let mut rng = tie_script(&foe(), &holder());
            wild(foe(), vec![], holder(), false, &mut rng).unwrap();
            rng.assert_exhausted();
            let mut rng = tie_script(&foe(), &foe());
            wild(foe(), vec![holder()], foe(), false, &mut rng).unwrap();
            rng.assert_exhausted();
            // The trainer AI cannot score against a two-ability player
            // (Slugma) it cannot tell apart, an unrelated refusal that stays.
            if species == SpeciesId::MAGMAR {
                let mut rng = tie_script(&foe(), &foe());
                trainer(foe(), vec![holder()], vec![foe()], &mut rng).unwrap();
                rng.assert_exhausted();
            }
            let mut rng = tie_script(&foe(), &foe());
            trainer(foe(), vec![], vec![foe(), holder()], &mut rng).unwrap();
            rng.assert_exhausted();
            let mut rng = tie_script(&foe(), &holder());
            trainer(foe(), vec![], vec![holder()], &mut rng).unwrap();
            rng.assert_exhausted();
        }
    }
}

/// Admitting Flame Body weakens no other refusal: a Flame Body holder beside
/// an Intimidate holder is still refused for Intimidate.
#[test]
fn a_flame_body_holder_does_not_excuse_an_unrelated_refusal() {
    let mut rng = SequenceRng::new([]);
    let result = wild(
        healthy(SpeciesId::MAGMAR),
        vec![healthy(SpeciesId::MIGHTYENA)],
        healthy(SpeciesId::ZIGZAGOON),
        false,
        &mut rng,
    );
    assert_refused_without_draws(&result, AbilityId::INTIMIDATE, &rng);
}

fn fainted(mut mon: BattlePokemon) -> BattlePokemon {
    mon.apply_damage(u32::MAX);
    assert!(mon.is_fainted());
    mon
}

fn bide_user() -> BattlePokemon {
    let mon = max_iv_mon(&Dex::new(), SpeciesId::ZIGZAGOON.0, 20, vec![MoveId::BIDE]);
    assert!(mon.moves()[0].pp > 0);
    mon
}

#[test]
fn a_fainted_trainer_bench_member_with_an_unsupported_move_does_not_refuse_construction() {
    let mut rng = SequenceRng::new(admission_script(false));
    trainer(
        healthy(SpeciesId::MUDKIP),
        vec![],
        vec![healthy(SpeciesId::ZIGZAGOON), fainted(bide_user())],
        &mut rng,
    )
    .expect("a fainted bench member can never enter, so its moves are never screened");
    rng.assert_exhausted();
}

#[test]
fn a_non_fainted_trainer_bench_member_with_an_unsupported_move_still_refuses_construction() {
    let mut rng = SequenceRng::new([]);
    let result = trainer(
        healthy(SpeciesId::MUDKIP),
        vec![],
        vec![healthy(SpeciesId::ZIGZAGOON), bide_user()],
        &mut rng,
    );
    assert!(matches!(
        result,
        Err(BattleError::UnsupportedMoveEffect(MoveId::BIDE))
    ));
    assert_eq!(rng.draws(), 0);
}

#[test]
fn a_fainted_active_trainer_member_is_still_refused_whatever_its_moves() {
    let mut rng = SequenceRng::new([]);
    let result = trainer(
        healthy(SpeciesId::MUDKIP),
        vec![],
        vec![fainted(bide_user()), healthy(SpeciesId::ZIGZAGOON)],
        &mut rng,
    );
    assert!(matches!(result, Err(BattleError::FaintedBattler(false))));
}

/// A Serene Grace confusion move is refused only against a defender it could
/// confuse, so an Own Tempo lead alone does not trip it. (Poison hits are
/// exempt: Serene Grace only doubles their chance.)
fn serene_grace_confuser() -> BattlePokemon {
    let mon = max_iv_mon(
        &Dex::new(),
        SpeciesId::DUNSPARCE.0,
        20,
        vec![MoveId::PSYBEAM],
    );
    assert_eq!(mon.ability(), AbilityId::SERENE_GRACE);
    mon
}

fn confusion_immune_lead() -> BattlePokemon {
    let lead = healthy(SpeciesId::SPINDA);
    assert_eq!(lead.ability(), AbilityId::OWN_TEMPO);
    lead
}

/// Pins the player-side half of the same rule, which already held.
#[test]
fn a_fainted_player_reserve_is_not_a_defender_for_a_trainer_move() {
    let mut rng = SequenceRng::new(admission_script(false));
    trainer(
        confusion_immune_lead(),
        vec![fainted(healthy(SpeciesId::ZIGZAGOON))],
        vec![serene_grace_confuser()],
        &mut rng,
    )
    .expect("a fainted reserve can never be sent out, so no trainer move is screened against it");
    rng.assert_exhausted();
}

#[test]
fn a_non_fainted_player_reserve_is_still_a_defender_for_a_trainer_move() {
    let mut rng = SequenceRng::new([]);
    let result = trainer(
        confusion_immune_lead(),
        vec![healthy(SpeciesId::ZIGZAGOON)],
        vec![serene_grace_confuser()],
        &mut rng,
    );
    assert!(matches!(
        result,
        Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    ));
    assert_eq!(rng.draws(), 0);
}
