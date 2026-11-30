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

/// The constructor script for `player` against `enemy`: the order tiebreak is
/// drawn only when their turn-order Speeds tie.
fn admission_script_for(player: &BattlePokemon, enemy: &BattlePokemon) -> Vec<u16> {
    admission_script(player.speed_for_turn_order() == enemy.speed_for_turn_order())
}

#[derive(Clone, Copy, Debug)]
enum Path {
    WildPlayerLead,
    WildEnemy,
    WildPlayerReserve,
    TrainerPlayerLead,
    TrainerEnemy,
    TrainerEnemyBench,
    TrainerPlayerReserve,
}

impl Path {
    const ALL: [Path; 7] = [
        Path::WildPlayerLead,
        Path::WildEnemy,
        Path::WildPlayerReserve,
        Path::TrainerPlayerLead,
        Path::TrainerEnemy,
        Path::TrainerEnemyBench,
        Path::TrainerPlayerReserve,
    ];

    fn is_wild(self) -> bool {
        matches!(
            self,
            Path::WildPlayerLead | Path::WildEnemy | Path::WildPlayerReserve
        )
    }

    fn is_scored_by_trainer_ai(self) -> bool {
        matches!(self, Path::TrainerPlayerLead | Path::TrainerPlayerReserve)
    }
}

struct Holder {
    species: SpeciesId,
    slot: u8,
    two_ability: bool,
}

const fn holder(species: SpeciesId) -> Holder {
    Holder {
        species,
        slot: 0,
        two_ability: false,
    }
}

/// A species whose other ability slot the trainer AI cannot tell apart from
/// the selected one, so it is refused wherever the AI scores the player's
/// side, an unrelated refusal that stays.
const fn two_ability(species: SpeciesId, slot: u8) -> Holder {
    Holder {
        species,
        slot,
        two_ability: true,
    }
}

/// `support` stands beside a holder that is not the player lead, and
/// `bench_prefix` opponents precede a holder on the trainer's bench.
struct Admitted {
    ability: AbilityId,
    holders: &'static [Holder],
    support: SpeciesId,
    bench_prefix: usize,
}

const ADMITTED: [Admitted; 6] = [
    Admitted {
        ability: AbilityId::EFFECT_SPORE,
        holders: &[
            holder(SpeciesId::PARAS),
            holder(SpeciesId::PARASECT),
            holder(SpeciesId::SHROOMISH),
            holder(SpeciesId::BRELOOM),
        ],
        support: SpeciesId::MUDKIP,
        bench_prefix: 2,
    },
    // Cute Charm's whole species pool: its contact infatuation is modelled
    // (`battle_util.c:2851`-`:2870`).
    Admitted {
        ability: AbilityId::CUTE_CHARM,
        holders: &[
            holder(SpeciesId::CLEFAIRY),
            holder(SpeciesId::SKITTY),
            holder(SpeciesId::DELCATTY),
        ],
        support: SpeciesId::MUDKIP,
        bench_prefix: 2,
    },
    // Truant's whole species line: its loafing alternation is modelled.
    Admitted {
        ability: AbilityId::TRUANT,
        holders: &[holder(SpeciesId::SLAKOTH), holder(SpeciesId::SLAKING)],
        support: SpeciesId::MUDKIP,
        bench_prefix: 2,
    },
    // Its end-turn stage and first-turn counter live in `Battle`.
    Admitted {
        ability: AbilityId::SPEED_BOOST,
        holders: &[holder(SpeciesId::NINJASK), two_ability(SpeciesId::YANMA, 0)],
        support: SpeciesId::ZIGZAGOON,
        bench_prefix: 1,
    },
    // Its type change lives in the on-damage seam and the battle-only typing.
    Admitted {
        ability: AbilityId::COLOR_CHANGE,
        holders: &[holder(SpeciesId::KECLEON)],
        support: SpeciesId::ZIGZAGOON,
        bench_prefix: 1,
    },
    // Its contact burn lives in the on-damage seam.
    Admitted {
        ability: AbilityId::FLAME_BODY,
        holders: &[holder(SpeciesId::MAGMAR), two_ability(SpeciesId::SLUGMA, 1)],
        support: SpeciesId::ZIGZAGOON,
        bench_prefix: 1,
    },
];

/// Returns the player lead, the player's reserves, and the enemy side with its
/// active mon first.
fn participants(
    path: Path,
    holder: impl Fn() -> BattlePokemon,
    admitted: &Admitted,
) -> (BattlePokemon, Vec<BattlePokemon>, Vec<BattlePokemon>) {
    let opponent = || healthy(SpeciesId::ZIGZAGOON);
    let lead = || healthy(admitted.support);
    match path {
        Path::WildPlayerLead | Path::TrainerPlayerLead => (holder(), vec![], vec![opponent()]),
        Path::WildEnemy => (opponent(), vec![], vec![holder()]),
        Path::WildPlayerReserve | Path::TrainerPlayerReserve => {
            (lead(), vec![holder()], vec![opponent()])
        }
        Path::TrainerEnemy => (lead(), vec![], vec![holder()]),
        Path::TrainerEnemyBench => {
            let mut party: Vec<_> = (0..admitted.bench_prefix).map(|_| opponent()).collect();
            party.push(holder());
            (lead(), vec![], party)
        }
    }
}

#[test]
fn admitted_abilities_are_admitted_on_every_participant_path() {
    for admitted in &ADMITTED {
        for entry in admitted.holders {
            for status in [Status1::Healthy, Status1::Paralysed, Status1::Poisoned] {
                let make = || {
                    let holder = mon(entry.species, entry.slot, status);
                    assert_eq!(holder.ability(), admitted.ability);
                    holder
                };
                for path in Path::ALL {
                    let context = format!(
                        "{:?} holder {:?} slot {} {status:?} on {path:?}",
                        admitted.ability, entry.species, entry.slot
                    );
                    let (player, reserves, mut enemies) = participants(path, make, admitted);
                    let refused = entry.two_ability && path.is_scored_by_trainer_ai();
                    let script = if refused {
                        vec![]
                    } else {
                        admission_script_for(&player, &enemies[0])
                    };
                    let mut rng = SequenceRng::new(script);
                    let result = if path.is_wild() {
                        let enemy = enemies.remove(0);
                        wild(player, reserves, enemy, false, &mut rng)
                    } else {
                        trainer(player, reserves, enemies, &mut rng)
                    };
                    if refused {
                        assert!(
                            matches!(
                                result,
                                Err(BattleError::AmbiguousPlayerAbility(found))
                                    if found == entry.species
                            ),
                            "{context}"
                        );
                        assert_eq!(rng.draws(), 0, "{context}");
                    } else {
                        let _battle = result.unwrap_or_else(|error| panic!("{context}: {error:?}"));
                        rng.assert_exhausted();
                    }
                }
            }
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
