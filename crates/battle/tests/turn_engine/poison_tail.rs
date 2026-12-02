//! `MOVE_POISON_TAIL` (`EFFECT_POISON_TAIL`): the poison secondary of
//! `BattleScript_EffectPoisonHit` with its 10% chance, plus the extra critical
//! stage that keeps its own effect identity.

use crate::poison_support::*;
use assets::{AbilityId, MoveId};
use battle::{Battle, BattleError, BattleEvent, Dex, PlayerAction, Status1};

const POISON_TAIL: MoveId = MoveId::POISON_TAIL;
/// `SPECIES_DUNSPARCE`: Serene Grace in its primary ability slot.
const DUNSPARCE: u16 = 206;
/// `SPECIES_CHARMANDER`: at level 50 it one-shots a level-5 Ralts.
const CHARMANDER: u16 = 4;

/// Three turn-setup draws, then per mover accuracy, critical, damage and
/// effect chance. Poison Tail rolls its critical against a denominator of 8,
/// so draw 1 is no critical for either mover.
const fn both_attack(poison_chance_draw: u16) -> [u16; 11] {
    [0, 0, 0, 0, 1, 0, poison_chance_draw, 0, 1, 0, 0]
}

fn hit_index(events: &[BattleEvent]) -> usize {
    events
        .iter()
        .position(|event| {
            matches!(
                event,
                BattleEvent::Hit {
                    by_player: true,
                    move_id: POISON_TAIL,
                    ..
                }
            )
        })
        .unwrap_or_else(|| panic!("Poison Tail never hit: {events:?}"))
}

#[test]
fn a_landed_poison_tail_poisons_on_roll_nine_after_one_pp() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_TAIL]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
    assert_eq!(player.moves()[0].pp, 25);

    let mut rng = SequenceRng::new(both_attack(9));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    let index = hit_index(&events);
    assert_eq!(
        events[index + 1],
        BattleEvent::Poisoned {
            by_player: true,
            move_id: POISON_TAIL,
        },
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Poisoned);
    assert_eq!(battle.player().moves()[0].pp, 24);
    assert_eq!(rng.draws(), 11);
}

#[test]
fn poison_tail_does_not_poison_on_roll_ten() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_TAIL]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);

    let mut rng = SequenceRng::new(both_attack(10));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::Poisoned { .. })),
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_eq!(rng.draws(), 11);
}

#[test]
fn poison_tail_crits_on_critical_draw_eight_and_still_poisons() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_TAIL]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
    let mut script = both_attack(9);
    script[4] = 8;

    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    let index = hit_index(&events);
    assert!(
        matches!(
            events[index],
            BattleEvent::Hit {
                is_critical: true,
                ..
            }
        ),
        "{events:?}"
    );
    assert_eq!(
        events[index + 1],
        BattleEvent::Poisoned {
            by_player: true,
            move_id: POISON_TAIL,
        }
    );
    assert_eq!(rng.draws(), 11);
}

#[test]
fn poison_tail_never_poisons_a_poison_type_or_overwrites_a_status() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_TAIL]);
    let enemy = max_iv_mon(&dex, EKANS, 10, vec![TACKLE]).with_ability_slot(1);
    let mut rng = SequenceRng::new(both_attack(9));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::Poisoned { .. })),
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);

    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_TAIL]);
    let mut enemy = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
    enemy.set_status1(Status1::Paralysed);
    let mut rng = SequenceRng::new(both_attack(9));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let _ = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(
        battle.enemy().status1(),
        Status1::Paralysed,
        "the existing status is kept"
    );
}

#[test]
fn a_knockout_with_poison_tail_poisons_nobody() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, CHARMANDER, 50, vec![POISON_TAIL]);
    let enemy = max_iv_mon(&dex, RALTS, 5, vec![TACKLE]);
    assert_eq!(enemy.ability(), AbilityId::SYNCHRONIZE);

    let mut rng = SequenceRng::new([0, 0, 0, 0, 1, 0, 9]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    assert!(
        events.iter().any(|event| matches!(
            event,
            BattleEvent::Fainted {
                by_player: false,
                ..
            }
        )),
        "{events:?}"
    );
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::Poisoned { .. } | BattleEvent::PoisonedBySynchronize { .. }
        )),
        "{events:?}"
    );
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(rng.draws(), 7);
}

#[test]
fn a_poison_tail_user_is_poisoned_back_by_synchronize_without_a_draw() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 5, vec![POISON_TAIL]);
    let enemy = max_iv_mon(&dex, RALTS, 5, vec![TACKLE]);

    let mut rng = SequenceRng::new(both_attack(9));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    let index = hit_index(&events);
    assert_eq!(
        events[index + 1],
        BattleEvent::Poisoned {
            by_player: true,
            move_id: POISON_TAIL,
        }
    );
    assert_eq!(
        events[index + 2],
        BattleEvent::PoisonedBySynchronize {
            by_player: true,
            move_id: POISON_TAIL,
        }
    );
    assert_eq!(battle.enemy().status1(), Status1::Poisoned);
    assert_eq!(battle.player().status1(), Status1::Poisoned);
    assert_eq!(rng.draws(), 11, "the reflection consumes no RNG");
}

#[test]
fn a_serene_grace_poison_tail_user_is_refused_before_any_draw() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
    let enemy = max_iv_mon(&dex, DUNSPARCE, 10, vec![POISON_TAIL]);
    assert_eq!(enemy.ability(), AbilityId::SERENE_GRACE);

    let mut rng = SequenceRng::new([]);
    let refused = Battle::new(dex, player, enemy, false, &mut rng).err();

    assert_eq!(
        refused,
        Some(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
    assert_eq!(rng.draws(), 0);
}
