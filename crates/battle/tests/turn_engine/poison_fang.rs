//! `MOVE_POISON_FANG` (`EFFECT_POISON_FANG`): a 30% bad-poison secondary
//! (`BattleScript_EffectPoisonFang`, `data/battle_scripts_1.s:2640-2642`;
//! the toxic arm of `SetMoveEffect`, `battle_script_commands.c:2427-2489`),
//! its silent no-effect result against a surviving Poison-type target, and
//! the Synchronize reflection that downgrades it to ordinary poison
//! (`battle_util.c:2971-2986`).

use crate::poison_support::*;
use assets::{AbilityId, MoveId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleError, BattleEvent, BattlePokemon, Dex, PlayerAction, Stats, Status1};

const POISON_FANG: MoveId = MoveId::POISON_FANG;
const POISON_TAIL: MoveId = MoveId::POISON_TAIL;
const SPLASH: MoveId = MoveId::SPLASH;
const TOXIC: MoveId = MoveId::TOXIC;

const NIDORAN_F: u16 = 29;
const DUSTOX: u16 = 294;
const ARON: u16 = 382;
const WURMPLE: u16 = 290;
const ZANGOOSE: u16 = 380;
const DUNSPARCE: u16 = 206;

/// Fang proc roll (`Random() % 100 < 30`).
const PROCS: u16 = 29;
const DOES_NOT_PROC: u16 = 30;

/// Battle start, turn start and the enemy's move selection.
const SETUP: [u16; 3] = [0, 0, 0];
/// Accuracy, no critical, damage roll; the chance draw follows.
const FANG_LANDS: [u16; 3] = [0, 1, 0];

fn fang_draws(roll: u16) -> [u16; 4] {
    [FANG_LANDS[0], FANG_LANDS[1], FANG_LANDS[2], roll]
}

/// Both movers attack, the player first: setup, Fang, then the enemy's Tackle.
fn both_attack(roll: u16) -> Vec<u16> {
    let mut script = SETUP.to_vec();
    script.extend(fang_draws(roll));
    script.extend([0, 1, 0, 0]);
    script
}

fn index_of(events: &[BattleEvent], wanted: &BattleEvent) -> usize {
    events
        .iter()
        .position(|event| event == wanted)
        .unwrap_or_else(|| panic!("{wanted:?} missing from {events:?}"))
}

fn badly_poisoned(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::BadlyPoisoned { by_player, move_id }
}

fn poison_damage(events: &[BattleEvent], by_player: bool) -> Option<u32> {
    events.iter().find_map(|event| match event {
        BattleEvent::HurtByPoison {
            by_player: side,
            damage,
        } if *side == by_player => Some(*damage),
        _ => None,
    })
}

fn with_max_hp(mon: BattlePokemon, max_hp: u32) -> BattlePokemon {
    let block = Stats {
        max_hp,
        ..mon.stats()
    };
    mon.with_cached_stats(block, max_hp)
}

#[test]
fn a_landed_fang_inflicts_bad_poison_on_roll_twenty_nine_with_a_zero_counter() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_FANG]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
    assert_eq!(player.moves()[0].pp, 15);

    let mut rng = SequenceRng::new(both_attack(PROCS));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    let hit = events
        .iter()
        .position(|event| {
            matches!(
                event,
                BattleEvent::Hit {
                    by_player: true,
                    move_id: POISON_FANG,
                    ..
                }
            )
        })
        .unwrap();
    assert!(
        hit < index_of(&events, &badly_poisoned(true, POISON_FANG)),
        "{events:?}"
    );
    assert_eq!(
        battle.enemy().status1(),
        Status1::BadPoisoned { counter: 0 }
    );
    assert_eq!(battle.player().moves()[0].pp, 14);
    assert_eq!(rng.draws(), 11, "no status-duration draw");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::Poisoned { .. })),
        "bad poison has its own event: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::PoisonedBySynchronize { .. })),
        "{events:?}"
    );
}

#[test]
fn roll_thirty_leaves_the_target_healthy_after_the_same_draws() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_FANG]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);

    let mut rng = SequenceRng::new(both_attack(DOES_NOT_PROC));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    assert!(
        events.iter().any(|event| matches!(
            event,
            BattleEvent::Hit {
                move_id: POISON_FANG,
                damage,
                ..
            } if *damage > 0
        )),
        "{events:?}"
    );
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::Poisoned { .. } | BattleEvent::BadlyPoisoned { .. }
        )),
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_eq!(rng.draws(), 11);
}

/// With 160 maximum HP the base is 10, multiplied by an incremented counter:
/// `max(1, maxHP / 16) * counter` (`battle_util.c:1536-1549`).
#[test]
fn the_first_two_bad_poison_residuals_after_a_fang_are_ten_and_twenty() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_FANG, SPLASH]);
    let enemy = with_max_hp(max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]), 160);

    let mut script = both_attack(PROCS);
    // Second turn: turn start, enemy selection, the player's Splash draws
    // nothing, then the enemy's Tackle.
    script.extend([0, 0, 0, 1, 0, 0]);
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();

    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(poison_damage(&first, false), Some(10), "{first:?}");
    let second = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(poison_damage(&second, false), Some(20), "{second:?}");
    assert_eq!(
        battle.enemy().status1(),
        Status1::BadPoisoned { counter: 0 },
        "the residual never writes the stored word"
    );
}

#[test]
fn a_knockout_applies_nothing_spends_the_chance_draw_and_skips_the_reflection() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, CHARMANDER, 50, vec![POISON_FANG]);
    let enemy = max_iv_mon(&dex, RALTS, 5, vec![TACKLE]);
    assert_eq!(enemy.ability(), AbilityId::SYNCHRONIZE);

    let mut script = SETUP.to_vec();
    script.extend(fang_draws(PROCS));
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    assert!(battle.enemy().is_fainted(), "{events:?}");
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::Poisoned { .. }
                | BattleEvent::BadlyPoisoned { .. }
                | BattleEvent::PoisonedBySynchronize { .. }
        )),
        "{events:?}"
    );
    assert_eq!(battle.player().status1(), Status1::Healthy);
}

#[test]
fn a_synchronize_target_keeps_bad_poison_and_reflects_ordinary_poison() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 5, vec![POISON_FANG]);
    let enemy = max_iv_mon(&dex, RALTS, 5, vec![TACKLE]);
    assert_eq!(enemy.ability(), AbilityId::SYNCHRONIZE);

    let mut rng = SequenceRng::new(both_attack(PROCS));
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    let inflicted = index_of(&events, &badly_poisoned(true, POISON_FANG));
    assert_eq!(
        events[inflicted + 1],
        BattleEvent::PoisonedBySynchronize {
            by_player: true,
            move_id: POISON_FANG,
        },
        "{events:?}"
    );
    assert_eq!(
        battle.enemy().status1(),
        Status1::BadPoisoned { counter: 0 }
    );
    assert_eq!(battle.player().status1(), Status1::Poisoned);
}

#[test]
fn a_synchronize_target_on_the_player_side_reflects_onto_the_enemy_attacker() {
    let dex = Dex::new();
    // The enemy is slower and uses Fang on the player's Ralts.
    let player = max_iv_mon(&dex, RALTS, 5, vec![SPLASH]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![POISON_FANG]);

    let mut script = SETUP.to_vec();
    script.extend(fang_draws(PROCS));
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    assert!(
        events.contains(&badly_poisoned(false, POISON_FANG)),
        "{events:?}"
    );
    assert!(
        events.contains(&BattleEvent::PoisonedBySynchronize {
            by_player: false,
            move_id: POISON_FANG,
        }),
        "{events:?}"
    );
    assert_eq!(
        battle.player().status1(),
        Status1::BadPoisoned { counter: 0 }
    );
    assert_eq!(battle.enemy().status1(), Status1::Poisoned);
}

#[test]
fn an_immune_or_shielded_or_statused_target_is_not_bad_poisoned() {
    for (species, status) in [
        (ZANGOOSE, Status1::Healthy),
        (WURMPLE, Status1::Healthy),
        (ZIGZAGOON, Status1::Burned),
        (ZIGZAGOON, Status1::Poisoned),
        (ZIGZAGOON, Status1::BadPoisoned { counter: 2 }),
    ] {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, RATTATA, 10, vec![POISON_FANG]);
        let mut enemy = max_iv_mon(&dex, species, 10, vec![SPLASH]);
        enemy.set_status1(status);

        let mut script = SETUP.to_vec();
        script.extend(fang_draws(PROCS));
        let mut rng = SequenceRng::new(script);
        let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        rng.assert_exhausted();

        assert!(
            !events.iter().any(|event| matches!(
                event,
                BattleEvent::Poisoned { .. } | BattleEvent::BadlyPoisoned { .. }
            )),
            "{species} {status:?}: {events:?}"
        );
        let stored = battle.enemy().status1();
        assert!(
            stored == status || matches!(status, Status1::Healthy) && stored.is_healthy(),
            "{species} {status:?}: {stored:?}"
        );
    }
}

fn nidoran(dex: &Dex) -> BattlePokemon {
    let mon = max_iv_mon(dex, NIDORAN_F, 30, vec![SPLASH]);
    assert_eq!(mon.ability(), AbilityId::POISON_POINT);
    mon
}

/// The slower level-5 attacker acts last, so the faster target's landed-move
/// record is what Fang left.
fn fang_into(
    target: BattlePokemon,
    move_id: MoveId,
    roll: u16,
    extra: &[u16],
) -> (Battle, Vec<BattleEvent>) {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, ZIGZAGOON, 5, vec![move_id]);
    let mut script = SETUP.to_vec();
    script.extend(fang_draws(roll));
    script.extend_from_slice(extra);
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex, player, target, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

fn enemy_landed(battle: &Battle) -> LastLandedMove {
    battle.battler_state(BattlerSide::Enemy).last_landed_move()
}

fn hit_for_damage(events: &[BattleEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::Hit {
                by_player: true,
                move_id: POISON_FANG,
                damage,
                ..
            } if *damage > 0
        )
    })
}

fn failure_events(events: &[BattleEvent]) -> Vec<&BattleEvent> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                BattleEvent::NoEffect { .. }
                    | BattleEvent::ButItFailed { .. }
                    | BattleEvent::Missed { .. }
            )
        })
        .collect()
}

#[test]
fn a_surviving_poison_type_that_rolls_the_proc_gets_a_silent_no_effect_result() {
    let (battle, events) = fang_into(nidoran(&Dex::new()), POISON_FANG, PROCS, &[]);
    assert!(hit_for_damage(&events), "{events:?}");
    assert_eq!(enemy_landed(&battle), LastLandedMove::Unavailable);
    assert!(failure_events(&events).is_empty(), "{events:?}");
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::Poisoned { .. } | BattleEvent::BadlyPoisoned { .. }
        )),
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert!(!battle.enemy().is_fainted());
    // Poison Point's contact processing is suppressed: no activation draw
    // (the script ends at Fang's chance draw) and no status on the attacker.
    assert_eq!(battle.player().status1(), Status1::Healthy, "{events:?}");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::PoisonedByPoisonPoint { .. })),
        "{events:?}"
    );
}

#[test]
fn a_non_proc_poison_type_keeps_the_move_and_runs_poison_point() {
    let (battle, events) = fang_into(nidoran(&Dex::new()), POISON_FANG, DOES_NOT_PROC, &[0]);
    assert_eq!(enemy_landed(&battle), LastLandedMove::Move(POISON_FANG));
    assert_eq!(battle.player().status1(), Status1::Poisoned, "{events:?}");
}

#[test]
fn an_already_statused_poison_type_keeps_the_move_and_runs_poison_point() {
    let mut target = nidoran(&Dex::new());
    target.set_status1(Status1::Burned);
    let (battle, events) = fang_into(target, POISON_FANG, PROCS, &[0]);
    assert_eq!(enemy_landed(&battle), LastLandedMove::Move(POISON_FANG));
    assert_eq!(battle.player().status1(), Status1::Poisoned, "{events:?}");
    assert_eq!(battle.enemy().status1(), Status1::Burned);
}

#[test]
fn a_shield_dust_poison_type_returns_before_the_type_rejection() {
    let dex = Dex::new();
    let target = max_iv_mon(&dex, DUSTOX, 30, vec![SPLASH]);
    assert_eq!(target.ability(), AbilityId::SHIELD_DUST);
    let (battle, events) = fang_into(target, POISON_FANG, PROCS, &[]);
    assert!(hit_for_damage(&events), "{events:?}");
    assert_eq!(enemy_landed(&battle), LastLandedMove::Move(POISON_FANG));
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

#[test]
fn a_steel_target_is_damage_immune_whatever_the_roll() {
    let dex = Dex::new();
    for roll in [PROCS, DOES_NOT_PROC] {
        let target = max_iv_mon(&dex, ARON, 30, vec![SPLASH]);
        let (battle, events) = fang_into(target, POISON_FANG, roll, &[]);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, BattleEvent::NoEffect { .. })),
            "{events:?}"
        );
        assert_eq!(enemy_landed(&battle), LastLandedMove::Unavailable);
        assert_eq!(battle.enemy().status1(), Status1::Healthy);
    }
}

/// Ordinary poison's silent type guard stays silent: it neither sets the
/// result nor suppresses Poison Point.
#[test]
fn poison_tail_into_a_poison_type_does_not_suppress_poison_point() {
    let (battle, events) = fang_into(nidoran(&Dex::new()), POISON_TAIL, 9, &[0]);
    assert_eq!(enemy_landed(&battle), LastLandedMove::Move(POISON_TAIL));
    assert_eq!(battle.player().status1(), Status1::Poisoned, "{events:?}");
}

/// The knocked-out target never reaches the toxic arm, so the generic
/// `hp == 0` guard keeps Poison Point's activation.
#[test]
fn a_fainted_poison_type_does_not_get_the_flag_and_poison_point_still_rolls() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, CHARMANDER, 50, vec![POISON_FANG]);
    let enemy = max_iv_mon(&dex, NIDORAN_F, 5, vec![SPLASH]);
    let mut script = SETUP.to_vec();
    script.extend(fang_draws(PROCS));
    script.push(0);
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert!(battle.enemy().is_fainted(), "{events:?}");
    assert_eq!(battle.player().status1(), Status1::Poisoned, "{events:?}");
}

#[test]
fn a_normal_type_target_still_counts_the_hit_as_landed() {
    let dex = Dex::new();
    let target = max_iv_mon(&dex, ZIGZAGOON, 30, vec![SPLASH]);
    let (battle, events) = fang_into(target, POISON_FANG, PROCS, &[]);
    assert_eq!(enemy_landed(&battle), LastLandedMove::Move(POISON_FANG));
    assert_eq!(
        battle.enemy().status1(),
        Status1::BadPoisoned { counter: 0 },
        "{events:?}"
    );
}

#[test]
fn a_serene_grace_fang_user_is_refused_before_any_draw() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
    // Even a Poison-type target does not admit it: the doubled chance changes
    // whether the toxic arm sets its result flag.
    let enemy = max_iv_mon(&dex, DUNSPARCE, 10, vec![POISON_FANG]);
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

#[test]
fn primary_toxic_stays_refused() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, ZIGZAGOON, 10, vec![TACKLE]);
    let enemy = max_iv_mon(&dex, RATTATA, 10, vec![TOXIC]);
    let mut rng = SequenceRng::new([]);
    let refused = Battle::new(dex, player, enemy, false, &mut rng).err();
    assert_eq!(refused, Some(BattleError::NonDamagingMove(TOXIC)));
    assert_eq!(rng.draws(), 0);
}
