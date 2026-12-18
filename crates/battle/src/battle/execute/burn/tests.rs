//! Flame Body through the seams no public constructor reaches: a holder that
//! is not Fire-typed, which only a Trace copy produces.

use assets::{AbilityId, MoveId, SpeciesId, Type};

use crate::battle::trainer::fixed_ivs;
use crate::battle::{Battle, BattleEvent, PlayerAction};
use crate::dex::Dex;
use crate::pokemon::BattlePokemon;
use crate::script_rng::SequenceRng;
use crate::secondary::{
    flame_body_can_land, resolve_synchronize_burn_reflection, SynchronizeBurnReflectionOutcome,
};
use crate::status1::Status1;

const TACKLE: MoveId = MoveId::TACKLE;

fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
    BattlePokemon::new(dex, species, level, fixed_ivs(255), 0, vec![TACKLE]).expect("dex-resident")
}

#[test]
fn a_synchronize_attacker_passes_the_flame_body_burn_back_without_a_draw() {
    let dex = Dex::new();
    let player = mon(&dex, SpeciesId::RALTS, 50);
    assert_eq!(player.ability(), AbilityId::SYNCHRONIZE);
    let enemy = mon(&dex, SpeciesId::RALTS, 20);
    // Construction's turn number, the turn start and the enemy's move choice,
    // then the player's landed Tackle and its Flame Body roll, then the
    // enemy's landed Tackle: no draw is spent on the reflection.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    battle.enemy.trace_ability(AbilityId::FLAME_BODY);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    assert_eq!(battle.player().status1(), Status1::Burned, "{events:?}");
    assert_eq!(battle.enemy().status1(), Status1::Burned, "{events:?}");
    let burned = events
        .iter()
        .position(|event| {
            *event
                == BattleEvent::BurnedByFlameBody {
                    by_player: true,
                    move_id: TACKLE,
                }
        })
        .expect("Flame Body burned the attacker");
    assert_eq!(
        events[burned + 1],
        BattleEvent::BurnedByAttackerSynchronize {
            by_player: true,
            move_id: TACKLE,
        },
        "{events:?}"
    );
}

#[test]
fn the_flame_body_guards_are_the_ability_origin_set() {
    let dex = Dex::new();
    let healthy = mon(&dex, SpeciesId::RATTATA, 10);
    assert!(flame_body_can_land(&healthy));

    let mut statused = healthy.clone();
    statused.set_status1(Status1::Paralysed);
    assert!(!flame_body_can_land(&statused));

    assert!(!flame_body_can_land(&mon(&dex, SpeciesId::MAGMAR, 10)));
    let goldeen = BattlePokemon::new(
        &dex,
        SpeciesId::GOLDEEN,
        10,
        fixed_ivs(255),
        1,
        vec![TACKLE],
    )
    .unwrap();
    assert_eq!(goldeen.ability(), AbilityId::WATER_VEIL);
    assert!(!flame_body_can_land(&goldeen));
    let dustox = mon(&dex, SpeciesId::DUSTOX, 10);
    assert_eq!(dustox.ability(), AbilityId::SHIELD_DUST);
    assert!(flame_body_can_land(&dustox), "Shield Dust is bypassed");
}

#[test]
fn the_synchronize_burn_reflection_checks_fire_typing_before_the_existing_status() {
    let dex = Dex::new();
    let mut holder = mon(&dex, SpeciesId::RALTS, 10);
    assert_eq!(
        resolve_synchronize_burn_reflection(&holder),
        SynchronizeBurnReflectionOutcome::Applied
    );
    holder.set_status1(Status1::Poisoned);
    assert_eq!(
        resolve_synchronize_burn_reflection(&holder),
        SynchronizeBurnReflectionOutcome::AlreadyStatused
    );
    let mut magmar = mon(&dex, SpeciesId::MAGMAR, 10);
    magmar.set_status1(Status1::Poisoned);
    assert_eq!(
        resolve_synchronize_burn_reflection(&magmar),
        SynchronizeBurnReflectionOutcome::TypeProtected
    );
}

#[test]
fn the_synchronize_burn_reflection_checks_water_veil_then_fire_then_the_existing_status() {
    let dex = Dex::new();
    let mut veil = mon(&dex, SpeciesId::GOLDEEN, 10).with_ability_slot(1);
    assert_eq!(veil.ability(), AbilityId::WATER_VEIL);
    assert_eq!(
        resolve_synchronize_burn_reflection(&veil),
        SynchronizeBurnReflectionOutcome::WaterVeilProtected
    );
    veil.set_status1(Status1::Poisoned);
    assert_eq!(
        resolve_synchronize_burn_reflection(&veil),
        SynchronizeBurnReflectionOutcome::WaterVeilProtected,
        "Water Veil speaks even when the recipient already has a status"
    );
    veil.set_temporary_type(Type::Fire);
    assert_eq!(
        resolve_synchronize_burn_reflection(&veil),
        SynchronizeBurnReflectionOutcome::WaterVeilProtected,
        "Water Veil precedes the Fire-type guard"
    );
    let mut fire = mon(&dex, SpeciesId::MAGMAR, 10);
    fire.set_status1(Status1::Paralysed);
    assert_eq!(
        resolve_synchronize_burn_reflection(&fire),
        SynchronizeBurnReflectionOutcome::TypeProtected,
        "Fire typing precedes the silent existing-status no-op"
    );
}

/// Builds a battle between a faster statused `player` that knows only Refresh
/// and a slower `enemy` that knows only `enemy_move`.
fn refresh_battle(
    player_species: SpeciesId,
    player_status: Status1,
    enemy_species: SpeciesId,
    enemy_move: MoveId,
) -> Result<Battle, crate::error::BattleError> {
    let dex = Dex::new();
    let mut player = BattlePokemon::new(
        &dex,
        player_species,
        50,
        fixed_ivs(255),
        0,
        vec![MoveId::REFRESH],
    )
    .unwrap();
    player.set_status1(player_status);
    let enemy =
        BattlePokemon::new(&dex, enemy_species, 5, fixed_ivs(255), 0, vec![enemy_move]).unwrap();
    Battle::new(dex, player, enemy, false, &mut SequenceRng::new([0]))
}

#[test]
fn a_refresh_user_no_longer_makes_a_synchronize_burn_refused() {
    for status in [
        Status1::Burned,
        Status1::Paralysed,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 0 },
    ] {
        assert!(
            refresh_battle(
                SpeciesId::RALTS,
                status,
                SpeciesId::ZIGZAGOON,
                MoveId::FLAME_WHEEL
            )
            .is_ok(),
            "{status:?}"
        );
    }
}

#[test]
fn a_refresh_user_keeps_a_serene_grace_burn_or_poison_refused() {
    for (enemy_move, status) in [
        (MoveId::FLAME_WHEEL, Status1::Poisoned),
        (MoveId::FLAME_WHEEL, Status1::Paralysed),
        (MoveId::POISON_STING, Status1::Paralysed),
        (MoveId::POISON_STING, Status1::Burned),
    ] {
        let result = refresh_battle(
            SpeciesId::ZIGZAGOON,
            status,
            SpeciesId::DUNSPARCE,
            enemy_move,
        );
        assert_eq!(
            result.err(),
            Some(crate::error::BattleError::UnportedAbilityInteraction(
                AbilityId::SERENE_GRACE
            )),
            "{enemy_move:?} against {status:?}"
        );
    }
}

/// A level-50 battle between `player` (the attacker) and a Synchronize Ralts.
fn synchronize_battle(player: BattlePokemon) -> (Battle, SequenceRng) {
    let dex = Dex::new();
    let enemy = mon(&dex, SpeciesId::RALTS, 50);
    assert_eq!(enemy.ability(), AbilityId::SYNCHRONIZE);
    let mut rng = SequenceRng::new([0; 32]);
    let battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    (battle, rng)
}

/// Runs Flame Wheel's landed burn secondary and its move-end settlement for the
/// player as attacker, the order `execute_hit_move` uses.
fn flame_wheel_burn(battle: &mut Battle, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    let mut events = Vec::new();
    let reflection = battle.apply_hit_secondary_effect(
        true,
        MoveId::FLAME_WHEEL,
        crate::secondary::SecondaryApplication::Burn,
        rng,
        &mut events,
    );
    battle.settle_synchronize_reflection(reflection, true, MoveId::FLAME_WHEEL, &mut events);
    events
}

#[test]
fn a_thaw_hit_secondary_burn_on_a_synchronize_holder_is_reflected_onto_the_attacker() {
    let dex = Dex::new();
    let player = mon(&dex, SpeciesId::ZIGZAGOON, 50);
    let (mut battle, mut rng) = synchronize_battle(player);
    let draws_before = rng.draws();
    let events = flame_wheel_burn(&mut battle, &mut rng);
    assert_eq!(battle.enemy().status1(), Status1::Burned, "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Burned, "{events:?}");
    assert_eq!(
        events,
        [
            BattleEvent::Burned {
                by_player: true,
                move_id: MoveId::FLAME_WHEEL,
            },
            BattleEvent::BurnedBySynchronize {
                by_player: true,
                move_id: MoveId::FLAME_WHEEL,
            },
        ],
        "the holder's burn is announced before the reflection"
    );
    assert_eq!(rng.draws(), draws_before, "the reflection draws nothing");
}

#[test]
fn a_fire_type_attacker_gets_the_synchronize_prevention_event_instead_of_a_burn() {
    let dex = Dex::new();
    let (mut battle, mut rng) = synchronize_battle(mon(&dex, SpeciesId::CHARMANDER, 50));
    let events = flame_wheel_burn(&mut battle, &mut rng);
    assert_eq!(battle.enemy().status1(), Status1::Burned, "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Healthy, "{events:?}");
    assert_eq!(
        events[1],
        BattleEvent::SynchronizeFireTypeProtected {
            by_player: true,
            move_id: MoveId::FLAME_WHEEL,
        },
        "{events:?}"
    );
    assert_eq!(events.len(), 2, "{events:?}");
}

#[test]
fn a_water_veil_attacker_gets_the_synchronize_water_veil_event_instead_of_a_burn() {
    let dex = Dex::new();
    let veil = mon(&dex, SpeciesId::GOLDEEN, 50).with_ability_slot(1);
    assert_eq!(veil.ability(), AbilityId::WATER_VEIL);
    let (mut battle, mut rng) = synchronize_battle(veil);
    let events = flame_wheel_burn(&mut battle, &mut rng);
    assert_eq!(battle.player().status1(), Status1::Healthy, "{events:?}");
    assert_eq!(
        events[1],
        BattleEvent::SynchronizeWaterVeilProtected {
            by_player: true,
            move_id: MoveId::FLAME_WHEEL,
        },
        "{events:?}"
    );
}

#[test]
fn an_already_statused_attacker_keeps_its_status_and_the_reflection_is_silent() {
    let dex = Dex::new();
    let mut player = mon(&dex, SpeciesId::ZIGZAGOON, 50);
    player.set_status1(Status1::Poisoned);
    let (mut battle, mut rng) = synchronize_battle(player);
    let events = flame_wheel_burn(&mut battle, &mut rng);
    assert_eq!(battle.enemy().status1(), Status1::Burned, "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Poisoned, "{events:?}");
    assert_eq!(
        events,
        [BattleEvent::Burned {
            by_player: true,
            move_id: MoveId::FLAME_WHEEL,
        }],
        "an existing primary status is a silent no-op"
    );
}

#[test]
fn a_fainted_attacker_is_not_burned_by_the_reflection() {
    let dex = Dex::new();
    let (mut battle, mut rng) = synchronize_battle(mon(&dex, SpeciesId::ZIGZAGOON, 50));
    let mut events = Vec::new();
    let reflection = battle.apply_hit_secondary_effect(
        true,
        MoveId::FLAME_WHEEL,
        crate::secondary::SecondaryApplication::Burn,
        &mut rng,
        &mut events,
    );
    battle.player.apply_damage(u32::MAX);
    battle.settle_synchronize_reflection(reflection, true, MoveId::FLAME_WHEEL, &mut events);
    assert_eq!(battle.player().status1(), Status1::Healthy, "{events:?}");
    assert_eq!(events.len(), 1, "{events:?}");
}

#[test]
fn a_knocked_out_synchronize_holder_is_neither_burned_nor_reflects() {
    let dex = Dex::new();
    let (mut battle, mut rng) = synchronize_battle(mon(&dex, SpeciesId::ZIGZAGOON, 50));
    battle.enemy.apply_damage(u32::MAX);
    let events = flame_wheel_burn(&mut battle, &mut rng);
    assert_eq!(battle.enemy().status1(), Status1::Healthy, "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Healthy, "{events:?}");
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn a_non_synchronize_defender_reflects_nothing() {
    let dex = Dex::new();
    let player = mon(&dex, SpeciesId::ZIGZAGOON, 50);
    let enemy = mon(&dex, SpeciesId::RATTATA, 50);
    assert_ne!(enemy.ability(), AbilityId::SYNCHRONIZE);
    let mut rng = SequenceRng::new([0; 32]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = flame_wheel_burn(&mut battle, &mut rng);
    assert_eq!(battle.enemy().status1(), Status1::Burned, "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Healthy, "{events:?}");
    assert_eq!(events.len(), 1, "{events:?}");
}
