//! `MOVE_POISON_TAIL` (`EFFECT_POISON_TAIL`): the poison secondary of
//! `BattleScript_EffectPoisonHit` with its 10% chance, plus the extra critical
//! stage that keeps its own effect identity.

use crate::poison_support::*;
use assets::{AbilityId, MoveId};
use battle::{Battle, BattleEvent, Dex, PlayerAction, Status1};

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

/// The enemy Serene Grace user's Poison Tail is admitted and rolls against the
/// doubled 20% (`battle_script_commands.c:2912-2930`): draw 19 poisons the
/// player and draw 20 does not, with the same eleven draws as an ordinary user.
/// The player is faster, so the enemy's chance draw is the script's last
/// element but one (index 10).
#[test]
fn a_serene_grace_poison_tail_user_rolls_the_doubled_chance() {
    for (roll, poisoned) in [(19, true), (20, false), (9, true), (10, true)] {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
        let enemy = max_iv_mon(&dex, DUNSPARCE, 10, vec![POISON_TAIL]);
        assert_eq!(enemy.ability(), AbilityId::SERENE_GRACE);

        let mut script = both_attack(0);
        script[10] = roll;
        let mut rng = SequenceRng::new(script);
        let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        rng.assert_exhausted();

        let expected = if poisoned {
            Status1::Poisoned
        } else {
            Status1::Healthy
        };
        assert_eq!(battle.player().status1(), expected, "roll {roll}");
        assert_eq!(
            events.iter().any(|event| matches!(
                event,
                BattleEvent::Poisoned {
                    by_player: false,
                    ..
                }
            )),
            poisoned,
            "roll {roll}: {events:?}"
        );
        assert_eq!(rng.draws(), 11, "roll {roll}");
    }
}

/// A burned target that knows Refresh cures itself on its faster earlier
/// action (`Cmd_cureifburnedparalyzedorpoisoned`,
/// `battle_script_commands.c:9119-9133`); the Serene Grace user's poison then
/// rolls against the doubled chance on the healthy target. Both poison-hit
/// moves are admitted at selection, and Refresh spends no draw.
#[test]
fn a_serene_grace_poison_hit_after_a_refresh_cure_rolls_the_doubled_chance() {
    for (move_id, boundary) in [(POISON_TAIL, 20), (POISON_STING, 60)] {
        for (roll, poisoned) in [(boundary - 1, true), (boundary, false)] {
            let dex = Dex::new();
            let player = max_iv_mon(&dex, DUNSPARCE, 5, vec![move_id]);
            assert_eq!(player.ability(), AbilityId::SERENE_GRACE);
            let mut enemy = max_iv_mon(&dex, ZIGZAGOON, 50, vec![MoveId::REFRESH]);
            enemy.set_status1(Status1::Burned);

            // Construction, the turn's two setup draws, then the player's
            // accuracy, critical, damage and effect-chance draws.
            let mut rng = SequenceRng::new([0, 0, 0, 0, 1, 0, roll]);
            let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap_or_else(|failure| panic!("{move_id:?} roll {roll}: {failure:?}"));

            let expected = if poisoned {
                Status1::Poisoned
            } else {
                Status1::Healthy
            };
            assert_eq!(
                battle.enemy().status1(),
                expected,
                "{move_id:?} roll {roll}: {events:?}"
            );
            assert_eq!(rng.draws(), 7, "{move_id:?} roll {roll}");
        }
    }
}

/// The enemy-side selection no longer reads the player's moveset: a Serene
/// Grace enemy's Poison Tail is admitted at construction against a burned
/// player whether or not it knows Refresh.
#[test]
fn a_serene_grace_enemy_poison_tail_is_admitted_against_a_burned_player() {
    for player_move in [MoveId::REFRESH, TACKLE] {
        let dex = Dex::new();
        let enemy = max_iv_mon(&dex, DUNSPARCE, 10, vec![POISON_TAIL]);
        let mut player = max_iv_mon(&dex, ZIGZAGOON, 10, vec![player_move]);
        player.set_status1(Status1::Burned);
        let mut rng = SequenceRng::new([0]);
        let battle = Battle::new(dex, player, enemy, false, &mut rng)
            .unwrap_or_else(|error| panic!("{player_move:?}: {error:?}"));
        assert_eq!(battle.player().status1(), Status1::Burned);
        assert_eq!(rng.draws(), 1);
    }
}
