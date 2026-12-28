//! Camouflage (`data/battle_scripts_1.s:2798`-`:2807`,
//! `src/battle_script_commands.c:9831`-`:9843`): the user takes the battle
//! environment's type, and fails when it already has that type.
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one, so a move that draws anything
//! fails its test. Damage figures are hand-derived from the planted 100-point
//! stats below at level 50: a 40-power hit deals 19 at the top roll
//! (`22 * 40 * 100 / 100 / 50 + 2`), STAB makes it 28, and resistance halves
//! it to 9.

use crate::common::{max_iv_mon, max_iv_mon_with_personality, SequenceRng};
use assets::trainers::TrainerId;
use assets::{AbilityId, BattleEnvironment, Effectiveness, MoveId, SpeciesId, Type};
use battle::{
    ensure_trainer_party_startable, Battle, BattleError, BattleEvent, BattlePokemon, Dex,
    PlayerAction, PlayerObedience, Stats, TrainerPartyMon,
};

const CAMOUFLAGE: MoveId = MoveId::CAMOUFLAGE;
const SPLASH: MoveId = MoveId::SPLASH;
const WATER_GUN: MoveId = MoveId::WATER_GUN;
const SLUDGE: MoveId = MoveId::SLUDGE;
const SPITE: MoveId = MoveId::SPITE;

/// `TRAINER_JANI`: no AI flags and an empty bag.
const FLAGLESS_TRAINER: TrainerId = TrainerId(418);
/// `TRAINER_MAY_ROUTE_103_MUDKIP`, which scores its moves.
const SCORING_TRAINER: TrainerId = TrainerId(529);

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A turn's seed draw plus the wild enemy's move choice.
const W: [u16; 2] = [0, 0];
/// A powered hit: passing accuracy, no critical, top damage roll, discarded
/// effect chance.
const H: [u16; 4] = [0, 1, 0, 0];

const HP: u32 = 1000;

fn planted(mon: BattlePokemon, speed: u32, hp: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp: HP,
        attack: 100,
        defense: 100,
        speed,
        sp_attack: 100,
        sp_defense: 100,
    };
    mon.with_cached_stats(stats, hp)
}

fn mon(species: SpeciesId, moves: &[MoveId], speed: u32) -> BattlePokemon {
    planted(
        max_iv_mon(&Dex::new(), species.0, 50, moves.to_vec()),
        speed,
        HP,
    )
}

fn start_in(
    environment: Option<BattleEnvironment>,
    player: BattlePokemon,
    enemy: BattlePokemon,
    script: &[u16],
) -> (Battle, SequenceRng) {
    let mut rng = SequenceRng::new(script.iter().copied());
    let battle = Battle::new(Dex::new(), player, enemy, false, environment, &mut rng).unwrap();
    (battle, rng)
}

fn pp(mon: &BattlePokemon, move_id: MoveId) -> u8 {
    mon.moves()
        .iter()
        .find(|slot| slot.move_id == move_id)
        .unwrap()
        .pp
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn changed(by_player: bool, new_type: Type) -> BattleEvent {
    BattleEvent::UserTypeChanged {
        by_player,
        move_id: CAMOUFLAGE,
        new_type,
    }
}

fn failed(by_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player,
        move_id: CAMOUFLAGE,
    }
}

fn splashed(by_player: bool) -> [BattleEvent; 2] {
    [
        used(by_player, SPLASH),
        BattleEvent::NothingHappened {
            by_player,
            move_id: SPLASH,
        },
    ]
}

/// One turn in which the faster side uses Camouflage and the other Splashes.
/// Returns the events, the battle and the user's side.
fn camouflage_turn(
    environment: BattleEnvironment,
    species: SpeciesId,
    user_is_player: bool,
) -> (Vec<BattleEvent>, Battle) {
    let user = mon(species, &[CAMOUFLAGE], 200);
    let other = mon(SpeciesId::RATTATA, &[SPLASH], 100);
    let (player, enemy) = if user_is_player {
        (user, other)
    } else {
        (other, user)
    };
    let script = [&C[..], &W].concat();
    let (mut battle, mut rng) = start_in(Some(environment), player, enemy, &script);
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (events, battle)
}

fn user_of(battle: &Battle, user_is_player: bool) -> &BattlePokemon {
    if user_is_player {
        battle.player()
    } else {
        battle.enemy()
    }
}

#[test]
fn each_environment_gives_either_sides_user_its_type() {
    use BattleEnvironment::{
        Building, Cave, Grass, LongGrass, Mountain, Plain, Pond, Sand, Underwater, Water,
    };
    let table = [
        (Grass, Type::Grass),
        (LongGrass, Type::Grass),
        (Sand, Type::Ground),
        (Underwater, Type::Water),
        (Water, Type::Water),
        (Pond, Type::Water),
        (Mountain, Type::Rock),
        (Cave, Type::Rock),
        (Building, Type::Normal),
        (Plain, Type::Normal),
    ];
    for (environment, new_type) in table {
        for user_is_player in [true, false] {
            let (events, battle) = camouflage_turn(environment, SpeciesId::MACHOP, user_is_player);
            let context = format!("{environment:?}, by player: {user_is_player}");

            let mut expected = vec![
                used(user_is_player, CAMOUFLAGE),
                changed(user_is_player, new_type),
            ];
            expected.extend(splashed(!user_is_player));
            assert_eq!(events, expected, "{context}");
            let user = user_of(&battle, user_is_player);
            assert_eq!(user.types(), [new_type; 2], "{context}");
            assert_eq!(user.species_types(), [Type::Fighting; 2], "{context}");
            assert_eq!(pp(user, CAMOUFLAGE), 19, "{context}");
        }
    }
}

#[test]
fn a_user_already_of_the_type_in_either_slot_fails_and_keeps_its_typing() {
    use BattleEnvironment::{
        Building, Cave, Grass, LongGrass, Mountain, Plain, Pond, Sand, Underwater, Water,
    };
    let cases = [
        (Grass, SpeciesId::BULBASAUR),
        (LongGrass, SpeciesId::BULBASAUR),
        // Ground is Geodude's second type.
        (Sand, SpeciesId::GEODUDE),
        (Mountain, SpeciesId::GEODUDE),
        (Cave, SpeciesId::GEODUDE),
        (Underwater, SpeciesId::STARYU),
        (Water, SpeciesId::STARYU),
        (Pond, SpeciesId::STARYU),
        (Building, SpeciesId::RATTATA),
        (Plain, SpeciesId::RATTATA),
    ];
    for (environment, species) in cases {
        for user_is_player in [true, false] {
            let (events, battle) = camouflage_turn(environment, species, user_is_player);
            let context = format!("{environment:?}, by player: {user_is_player}");

            let mut expected = vec![used(user_is_player, CAMOUFLAGE), failed(user_is_player)];
            expected.extend(splashed(!user_is_player));
            assert_eq!(events, expected, "{context}");
            let user = user_of(&battle, user_is_player);
            assert_eq!(user.types(), user.species_types(), "{context}");
            assert_eq!(pp(user, CAMOUFLAGE), 19, "{context}");
        }
    }
}

#[test]
fn a_second_camouflage_fails_on_the_type_the_first_one_gave() {
    let script = [&C[..], &W, &W].concat();
    let (mut battle, mut rng) = start_in(
        Some(BattleEnvironment::Cave),
        mon(SpeciesId::MACHOP, &[CAMOUFLAGE], 200),
        mon(SpeciesId::RATTATA, &[SPLASH], 100),
        &script,
    );
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    let second = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(second[..2], [used(true, CAMOUFLAGE), failed(true)]);
    assert_eq!(battle.player().types(), [Type::Rock; 2]);
    assert_eq!(pp(battle.player(), CAMOUFLAGE), 18);
}

#[test]
fn later_damage_uses_the_new_type_for_resistance_and_stab() {
    // Turn one: Camouflage, then the enemy's Water Gun. Turn two: both fire
    // Water Gun.
    let script = [&C[..], &W, &H, &W, &H, &H].concat();
    let (mut battle, mut rng) = start_in(
        Some(BattleEnvironment::Water),
        mon(SpeciesId::MACHOP, &[CAMOUFLAGE, WATER_GUN], 200),
        mon(SpeciesId::RATTATA, &[WATER_GUN], 100),
        &script,
    );
    let resisted = |by_player| BattleEvent::TypeEffectiveness {
        by_player,
        effectiveness: Effectiveness::NotVeryEffective,
    };
    let hit = |by_player, damage| BattleEvent::Hit {
        by_player,
        move_id: WATER_GUN,
        damage,
        is_critical: false,
    };

    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(
        first,
        [
            used(true, CAMOUFLAGE),
            changed(true, Type::Water),
            used(false, WATER_GUN),
            hit(false, 9),
            resisted(false),
        ]
    );

    let second = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(
        second,
        [
            used(true, WATER_GUN),
            hit(true, 28),
            used(false, WATER_GUN),
            hit(false, 9),
            resisted(false),
        ]
    );
}

#[test]
fn color_change_replaces_a_camouflaged_holders_type() {
    let script = [&C[..], &W, &H].concat();
    let kecleon = mon(SpeciesId::KECLEON, &[CAMOUFLAGE], 200);
    assert_eq!(kecleon.ability(), AbilityId::COLOR_CHANGE);
    let (mut battle, mut rng) = start_in(
        Some(BattleEnvironment::Grass),
        kecleon,
        mon(SpeciesId::RATTATA, &[WATER_GUN], 100),
        &script,
    );

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(
        events[..2],
        [used(true, CAMOUFLAGE), changed(true, Type::Grass)]
    );
    assert_eq!(
        events.last(),
        Some(&BattleEvent::TypeChanged {
            by_player: false,
            move_id: WATER_GUN,
            new_type: Type::Water,
        })
    );
    assert_eq!(battle.player().types(), [Type::Water; 2]);
}

#[test]
fn a_fainted_user_returns_to_its_species_typing_on_the_bench() {
    let script = [&C[..], &W, &H].concat();
    let player = planted(
        max_iv_mon(&Dex::new(), SpeciesId::MACHOP.0, 50, vec![CAMOUFLAGE]),
        200,
        1,
    );
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new_with_player_reserves(
        Dex::new(),
        player,
        vec![mon(SpeciesId::RATTATA, &[SPLASH], 150)],
        mon(SpeciesId::RATTATA, &[WATER_GUN], 100),
        false,
        Some(BattleEnvironment::Grass),
        &mut rng,
    )
    .unwrap();

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert!(events.contains(&changed(true, Type::Grass)), "{events:?}");
    let fainted = battle.player_members().next().unwrap();
    assert!(fainted.is_fainted());
    assert_eq!(fainted.types(), [Type::Fighting; 2]);
}

#[test]
fn spite_reduces_a_camouflage_that_succeeded_or_failed() {
    for species in [SpeciesId::MACHOP, SpeciesId::RATTATA] {
        // Spite draws its accuracy check, then the reduction (0 asks for 2).
        let script = [&C[..], &W, &[0, 0]].concat();
        let (mut battle, mut rng) = start_in(
            Some(BattleEnvironment::Plain),
            mon(species, &[CAMOUFLAGE], 200),
            mon(SpeciesId::RATTATA, &[SPITE], 100),
            &script,
        );

        battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        rng.assert_exhausted();
        assert_eq!(pp(battle.player(), CAMOUFLAGE), 17, "{species:?}");
    }
}

#[test]
fn pressure_does_not_charge_the_self_targeted_move_twice() {
    let script = [&C[..], &W].concat();
    let dusclops = mon(SpeciesId::DUSCLOPS, &[SPLASH], 100);
    assert_eq!(dusclops.ability(), AbilityId::PRESSURE);
    let (mut battle, mut rng) = start_in(
        Some(BattleEnvironment::Grass),
        mon(SpeciesId::MACHOP, &[CAMOUFLAGE], 200),
        dusclops,
        &script,
    );

    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(pp(battle.player(), CAMOUFLAGE), 19);
}

#[test]
fn without_an_environment_the_players_camouflage_is_refused_before_any_draw() {
    let (mut battle, mut rng) = start_in(
        None,
        mon(SpeciesId::MACHOP, &[CAMOUFLAGE], 200),
        mon(SpeciesId::RATTATA, &[SPLASH], 100),
        &C,
    );

    let refused = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap_err();

    assert_eq!(
        refused.error(),
        BattleError::MissingBattleEnvironment(CAMOUFLAGE)
    );
    assert_eq!(refused.events(), []);
    rng.assert_exhausted();
    assert_eq!(pp(battle.player(), CAMOUFLAGE), 20);
    assert_eq!(battle.player().types(), [Type::Fighting; 2]);
}

#[test]
fn without_an_environment_an_enemy_camouflage_is_refused_at_every_constructor() {
    let player = || mon(SpeciesId::MACHOP, &[SPLASH], 200);
    let enemy = || mon(SpeciesId::MACHOP, &[CAMOUFLAGE], 100);
    let rng = || SequenceRng::new([]);
    let dex = Dex::new;
    let refusals = [
        Battle::new(dex(), player(), enemy(), false, None, &mut rng()),
        Battle::new_with_player_reserves(
            dex(),
            player(),
            Vec::new(),
            enemy(),
            false,
            None,
            &mut rng(),
        ),
        Battle::new_trainer(
            dex(),
            player(),
            FLAGLESS_TRAINER,
            vec![enemy()],
            None,
            &mut rng(),
        ),
        Battle::new_trainer_with_player_reserves(
            dex(),
            player(),
            Vec::new(),
            FLAGLESS_TRAINER,
            vec![enemy()],
            None,
            &mut rng(),
        ),
    ];

    for refused in refusals {
        assert_eq!(
            refused.unwrap_err(),
            BattleError::MissingBattleEnvironment(CAMOUFLAGE)
        );
    }
    let party = [TrainerPartyMon {
        species: SpeciesId::MACHOP,
        level: 50,
        moves: &[CAMOUFLAGE],
        personality: 0,
        held_item: assets::items::ItemId::NONE,
    }];
    assert_eq!(
        ensure_trainer_party_startable(&dex(), &player(), FLAGLESS_TRAINER, &party),
        Err(BattleError::MissingBattleEnvironment(CAMOUFLAGE))
    );
}

#[test]
fn a_flagless_trainer_executes_camouflage_and_a_scoring_one_refuses_it() {
    let player = || mon(SpeciesId::MACHOP, &[SPLASH], 100);
    let enemy = || mon(SpeciesId::MACHOP, &[CAMOUFLAGE], 200);
    // The constructor seed, the turn seed, the AI's four variance draws and
    // its final selection.
    let mut rng = SequenceRng::new([0; 7]);
    let mut battle = Battle::new_trainer(
        Dex::new(),
        player(),
        FLAGLESS_TRAINER,
        vec![enemy()],
        Some(BattleEnvironment::Sand),
        &mut rng,
    )
    .unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(
        events[..2],
        [used(false, CAMOUFLAGE), changed(false, Type::Ground)]
    );

    let refused = Battle::new_trainer(
        Dex::new(),
        player(),
        SCORING_TRAINER,
        vec![enemy()],
        Some(BattleEnvironment::Sand),
        &mut SequenceRng::new([]),
    );
    assert_eq!(
        refused.unwrap_err(),
        BattleError::UnscoreableMoveEffect(CAMOUFLAGE)
    );
}

#[test]
fn a_forecast_castforms_camouflage_is_refused_before_any_draw() {
    let castform = |speed| mon(SpeciesId::CASTFORM, &[CAMOUFLAGE], speed);
    assert_eq!(castform(200).ability(), AbilityId::FORECAST);
    let refusal = BattleError::UnportedAbilityInteraction(AbilityId::FORECAST);
    for environment in BattleEnvironment::ALL {
        let (mut battle, mut rng) = start_in(
            Some(environment),
            castform(200),
            mon(SpeciesId::RATTATA, &[SPLASH], 100),
            &C,
        );
        let refused = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();
        assert_eq!(refused.error(), refusal, "{environment:?}");
        rng.assert_exhausted();

        let enemy = Battle::new(
            Dex::new(),
            mon(SpeciesId::RATTATA, &[SPLASH], 200),
            castform(100),
            false,
            Some(environment),
            &mut SequenceRng::new([]),
        );
        assert_eq!(enemy.unwrap_err(), refusal, "{environment:?}");
    }
}

/// Personality 0 selects Serene Grace.
fn dunsparce(moves: &[MoveId], speed: u32) -> BattlePokemon {
    let mon = mon(SpeciesId::DUNSPARCE, moves, speed);
    assert_eq!(mon.ability(), AbilityId::SERENE_GRACE);
    mon
}

#[test]
fn a_secondary_effect_screen_reads_the_type_the_target_could_camouflage_into() {
    let refusal = BattleError::UnportedAbilityInteraction(AbilityId::SERENE_GRACE);
    // Magnemite's Steel and Torchic's Fire stop the status now; Grass would not.
    let cases = [
        (SLUDGE, SpeciesId::MAGNEMITE),
        (MoveId::FLAME_WHEEL, SpeciesId::TORCHIC),
    ];
    for (move_id, target) in cases {
        let target = |speed| mon(target, &[CAMOUFLAGE], speed);
        let as_enemy = Battle::new(
            Dex::new(),
            target(200),
            dunsparce(&[move_id], 100),
            false,
            Some(BattleEnvironment::Grass),
            &mut SequenceRng::new([]),
        );
        assert_eq!(as_enemy.unwrap_err(), refusal, "{move_id:?}");

        let (mut battle, mut rng) = start_in(
            Some(BattleEnvironment::Grass),
            dunsparce(&[move_id], 100),
            target(200),
            &C,
        );
        let refused = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();
        assert_eq!(refused.error(), refusal, "{move_id:?}");
        rng.assert_exhausted();
    }
}

#[test]
fn a_camouflage_that_would_fail_leaves_the_secondary_effect_screen_alone() {
    // Grass/Poison Bulbasaur cannot become Grass, so it stays unpoisonable.
    start_in(
        Some(BattleEnvironment::Grass),
        mon(SpeciesId::BULBASAUR, &[CAMOUFLAGE], 200),
        dunsparce(&[SLUDGE], 100),
        &C,
    );
    // With no environment the move cannot run, so Steel stays Steel.
    start_in(
        None,
        mon(SpeciesId::MAGNEMITE, &[CAMOUFLAGE], 200),
        dunsparce(&[SLUDGE], 100),
        &C,
    );
}

#[test]
fn a_traced_attackers_screen_reads_a_reserves_camouflage_type() {
    // Personality 25 is Ralts's Trace. It copies Serene Grace from the Steel
    // lead, which Sludge cannot poison; only the Magnemite reserve can become
    // poisonable.
    let ralts = max_iv_mon_with_personality(&Dex::new(), SpeciesId::RALTS.0, 50, vec![SLUDGE], 25);
    assert_eq!(ralts.ability(), AbilityId::TRACE);
    let jirachi = mon(SpeciesId::JIRACHI, &[SPLASH], 200);
    assert_eq!(jirachi.ability(), AbilityId::SERENE_GRACE);
    let build = |environment, rng: &mut SequenceRng| {
        Battle::new_with_player_reserves(
            Dex::new(),
            jirachi.clone(),
            vec![mon(SpeciesId::MAGNEMITE, &[CAMOUFLAGE], 200)],
            planted(ralts.clone(), 100, HP),
            false,
            environment,
            rng,
        )
    };

    assert_eq!(
        build(Some(BattleEnvironment::Grass), &mut SequenceRng::new([])).unwrap_err(),
        BattleError::UnportedAbilityInteraction(AbilityId::SERENE_GRACE)
    );
    build(None, &mut SequenceRng::new(C)).unwrap();
}

const PLAYER_ID: u32 = 0x0123_4567;
const OTHER_ID: u32 = 0x89AB_CDEF;
/// "ASH" in game text, terminator-padded.
const PLAYER_NAME: [u8; 8] = [0xBB, 0xCD, 0xC2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

/// A traded level-20 battler with no badges, facing a Splash, whose gate draws
/// follow the constructor and turn draws.
fn traded_battle(
    environment: Option<BattleEnvironment>,
    species: SpeciesId,
    moves: &[MoveId],
    enemy: BattlePokemon,
    script: &[u16],
) -> (Battle, SequenceRng) {
    let player = planted(
        max_iv_mon(&Dex::new(), species.0, 20, moves.to_vec()).with_original_trainer_id(OTHER_ID),
        200,
        HP,
    );
    let (battle, rng) = start_in(environment, player, enemy, script);
    let obedience = PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [false; 4]);
    (battle.with_player_obedience(obedience), rng)
}

#[test]
fn a_disobedient_alternate_camouflage_changes_the_users_type() {
    // Disobey, take the alternate branch, draw slot one; a self-targeted move
    // draws no target.
    let script = [&C[..], &W, &[255, 0, 1]].concat();
    let (mut battle, mut rng) = traded_battle(
        Some(BattleEnvironment::Grass),
        SpeciesId::MACHOP,
        &[SPLASH, CAMOUFLAGE],
        mon(SpeciesId::RATTATA, &[SPLASH], 100),
        &script,
    );

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert_eq!(
        events[..3],
        [
            BattleEvent::IgnoredOrders,
            used(true, CAMOUFLAGE),
            changed(true, Type::Grass),
        ]
    );
    assert_eq!(pp(battle.player(), CAMOUFLAGE), 19);
    assert_eq!(pp(battle.player(), SPLASH), 40);
}

#[test]
fn a_camouflage_the_gate_could_draw_is_refused_before_the_turns_first_draw() {
    let cases = [
        (
            None,
            SpeciesId::MACHOP,
            BattleError::MissingBattleEnvironment(CAMOUFLAGE),
        ),
        (
            Some(BattleEnvironment::Grass),
            SpeciesId::CASTFORM,
            BattleError::UnportedAbilityInteraction(AbilityId::FORECAST),
        ),
    ];
    for (environment, species, expected) in cases {
        let (mut battle, mut rng) = traded_battle(
            environment,
            species,
            &[SPLASH, CAMOUFLAGE],
            mon(SpeciesId::RATTATA, &[SPLASH], 100),
            &C,
        );

        let refused = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();

        assert_eq!(refused.error(), expected);
        assert_eq!(refused.events(), []);
        rng.assert_exhausted();
    }
}

#[test]
fn a_drawable_move_is_screened_against_the_type_the_enemy_could_camouflage_into() {
    let player = dunsparce(&[SPLASH, SLUDGE], 200).with_original_trainer_id(OTHER_ID);
    let (battle, mut rng) = start_in(
        Some(BattleEnvironment::Grass),
        player,
        mon(SpeciesId::MAGNEMITE, &[CAMOUFLAGE], 100),
        &C,
    );
    let mut battle =
        battle.with_player_obedience(PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [false; 4]));

    let refused = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap_err();

    assert_eq!(
        refused.error(),
        BattleError::UnportedAbilityInteraction(AbilityId::SERENE_GRACE)
    );
    rng.assert_exhausted();
}

/// The second turn of a Rollout lock that began before the obedience gate
/// applied, in a battle with no environment and a Camouflage in the other slot.
fn locked_rollout_turn(enemy_move: MoveId) -> Result<Vec<BattleEvent>, BattleError> {
    let player = planted(
        max_iv_mon(
            &Dex::new(),
            SpeciesId::MACHOP.0,
            20,
            vec![MoveId::ROLLOUT, CAMOUFLAGE],
        )
        .with_original_trainer_id(OTHER_ID),
        200,
        HP,
    );
    let (mut battle, mut rng) = start_in(
        None,
        player,
        mon(SpeciesId::RATTATA, &[enemy_move], 100),
        &[0; 32],
    );
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    let mut battle =
        battle.with_player_obedience(PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [false; 4]));
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .map_err(|refused| refused.error())
}

#[test]
fn a_locked_continuation_draws_no_alternate_so_none_is_screened() {
    let events = locked_rollout_turn(SPLASH).unwrap();

    assert_eq!(events[0], used(true, MoveId::ROLLOUT));
}

#[test]
fn a_lock_an_enemy_spite_could_release_still_screens_the_alternates() {
    assert_eq!(
        locked_rollout_turn(SPITE),
        Err(BattleError::MissingBattleEnvironment(CAMOUFLAGE))
    );
}

#[test]
fn an_obedient_holder_of_an_unselected_camouflage_takes_its_turn() {
    let script = [&C[..], &W].concat();
    let (mut battle, mut rng) = start_in(
        None,
        mon(SpeciesId::MACHOP, &[SPLASH, CAMOUFLAGE], 200).with_original_trainer_id(PLAYER_ID),
        mon(SpeciesId::RATTATA, &[SPLASH], 100),
        &script,
    );
    battle = battle.with_player_obedience(PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [false; 4]));

    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
}
