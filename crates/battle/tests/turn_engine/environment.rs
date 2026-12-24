//! Every constructor takes the battle environment (`gBattleEnvironment`,
//! `src/battle_main.c:672`-`:674`) from its caller and keeps it for the whole
//! battle, without spending an RNG draw on it.

use crate::common::{admission_script, max_iv_mon, SequenceRng};
use assets::trainers::TrainerId;
use assets::{BattleEnvironment, MoveId, SpeciesId};
use battle::{Battle, BattlePokemon, Dex, PlayerAction};

/// `TRAINER_MAY_ROUTE_103_MUDKIP` (`include/constants/opponents.h:533`).
const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

/// `SPECIES_TREECKO`: one ability, so a scoring trainer AI reads it without a
/// guess.
const TREECKO: u16 = 277;

fn treecko() -> BattlePokemon {
    max_iv_mon(&Dex::new(), TREECKO, 50, vec![MoveId::SPLASH])
}

/// Slower than [`treecko`], so construction draws only the turn-number seed.
fn kecleon() -> BattlePokemon {
    max_iv_mon(&Dex::new(), SpeciesId::KECLEON.0, 50, vec![MoveId::SPLASH])
}

fn supplied_environments() -> impl Iterator<Item = Option<BattleEnvironment>> {
    std::iter::once(None).chain(BattleEnvironment::ALL.map(Some))
}

fn every_constructor(environment: Option<BattleEnvironment>) -> [Battle; 4] {
    let start = |build: fn(Option<BattleEnvironment>, &mut SequenceRng) -> Battle| {
        let mut rng = SequenceRng::new(admission_script(false));
        let battle = build(environment, &mut rng);
        rng.assert_exhausted();
        battle
    };
    [
        start(|environment, rng| {
            Battle::new(Dex::new(), treecko(), kecleon(), false, environment, rng).unwrap()
        }),
        start(|environment, rng| {
            Battle::new_with_player_reserves(
                Dex::new(),
                treecko(),
                vec![kecleon()],
                kecleon(),
                false,
                environment,
                rng,
            )
            .unwrap()
        }),
        start(|environment, rng| {
            Battle::new_trainer(
                Dex::new(),
                treecko(),
                MAY_ROUTE_103_MUDKIP,
                vec![kecleon()],
                environment,
                rng,
            )
            .unwrap()
        }),
        start(|environment, rng| {
            Battle::new_trainer_with_player_reserves(
                Dex::new(),
                treecko(),
                vec![kecleon()],
                MAY_ROUTE_103_MUDKIP,
                vec![kecleon()],
                environment,
                rng,
            )
            .unwrap()
        }),
    ]
}

#[test]
fn every_constructor_keeps_exactly_the_environment_its_caller_supplied() {
    for environment in supplied_environments() {
        for battle in every_constructor(environment) {
            assert_eq!(battle.environment(), environment);
        }
    }
}

#[test]
fn a_turn_leaves_the_supplied_environment_in_place() {
    let environment = Some(BattleEnvironment::Cave);
    // Construction seed, then the turn seed and the wild move-slot pick.
    let mut rng = SequenceRng::new([0, 0, 0]);
    let mut battle = Battle::new(
        Dex::new(),
        treecko(),
        kecleon(),
        false,
        environment,
        &mut rng,
    )
    .unwrap();

    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(battle.environment(), environment);
}
