//! Spite through real turns: `BattleScript_EffectSpite`
//! (`pokeemerald/data/battle_scripts_1.s:1349`-`:1359`) with
//! `Cmd_tryspiteppreduce` (`src/battle_script_commands.c:8318`-`:8368`) and
//! the `gLastMoves` write of `MOVEEND_UPDATE_LAST_MOVES`
//! (`src/battle_script_commands.c:4389`-`:4414`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. Spite spends its accuracy draw
//! first and a reduction draw only when the target's last chosen move has a
//! slot with at least two PP.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::BattlerSide;
use battle::{
    Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, StatStages, Status1,
};

const SPITE: MoveId = MoveId::SPITE;
const SPLASH: MoveId = MoveId::SPLASH;
const REFRESH: MoveId = MoveId::REFRESH;
const ROLLOUT: MoveId = MoveId::ROLLOUT;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;
const SLAKING: u16 = SpeciesId::SLAKING.0;

/// Splash's and Refresh's PP (`src/data/battle_moves.h`).
const SPLASH_PP: u8 = 40;
const REFRESH_PP: u8 = 20;
const SPITE_PP: u8 = 10;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy picking slot 0.
const W: [u16; 2] = [0, 0];
/// A public turn's seed draw plus the wild enemy picking slot 1.
const W_SLOT_1: [u16; 2] = [0, 1];
/// An accuracy draw Spite's 100 accuracy hits, distinct from the reduction
/// draws below so swapped draws change the outcome.
const HITS: u16 = 99;
/// `Random() % 4 == 0` lets a paralysed battler through; the other values
/// fire.
const FULL_PARALYSIS: u16 = 0;
/// `Random() & 1` lets a confused battler move; even self-hits.
const CONFUSION_LETS_MOVE_THROUGH: u16 = 1;
const CONFUSION_SELF_HIT: u16 = 0;
const SELF_HIT_VARIANCE: u16 = 0;

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

/// A level 50 Rattata, which outspeeds every level 5 opponent here.
fn fast(moves: &[MoveId]) -> BattlePokemon {
    max_iv_mon(&Dex::new(), RATTATA, 50, moves.to_vec())
}

/// A level 5 Zigzagoon, slower than every level 50 battler here.
fn slow(moves: &[MoveId]) -> BattlePokemon {
    max_iv_mon(&Dex::new(), ZIGZAGOON, 5, moves.to_vec())
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    Battle::new(Dex::new(), player, enemy, false, None, rng).unwrap()
}

fn play(battle: &mut Battle, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(0), rng).unwrap()
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn nothing(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::NothingHappened { by_player, move_id }
}

fn failed(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::ButItFailed { by_player, move_id }
}

fn missed(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::Missed { by_player, move_id }
}

/// Spite's success event; the player is the user in every turn here unless
/// `by_player` says otherwise.
fn reduced(by_player: bool, reduced_move: MoveId, amount: u8) -> BattleEvent {
    BattleEvent::PpReduced {
        by_player,
        move_id: SPITE,
        reduced_move,
        amount,
    }
}

fn chosen(battle: &Battle, side: BattlerSide) -> Option<MoveId> {
    battle.battler_state(side).last_chosen_move()
}

fn accuracy_down_one() -> StatStages {
    StatStages {
        accuracy: StatStage::new(-1).unwrap(),
        ..StatStages::default()
    }
}

#[test]
fn spite_removes_two_to_five_pp_from_the_last_chosen_move() {
    // `(Random() & 3) + 2`: only the low two bits count.
    for (draw, amount) in [(0, 2), (1, 3), (2, 4), (3, 5), (4, 2), (7, 5), (0xFFFE, 4)] {
        let mut rng = rng_for(&[&C, &W, &[HITS, draw]]);
        let mut battle = start(slow(&[SPITE]), fast(&[SPLASH]), &mut rng);

        let events = play(&mut battle, &mut rng);

        assert_eq!(
            events,
            [
                used(false, SPLASH),
                nothing(false, SPLASH),
                used(true, SPITE),
                reduced(true, SPLASH, amount),
            ],
            "draw {draw}"
        );
        assert_eq!(battle.enemy().moves()[0].pp, SPLASH_PP - 1 - amount);
        assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 1);
        assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
        assert_eq!(battle.player().current_hp(), battle.player().stats().max_hp);
        assert_eq!(chosen(&battle, BattlerSide::Enemy), Some(SPLASH));
        assert_eq!(chosen(&battle, BattlerSide::Player), Some(SPITE));
        rng.assert_exhausted();
    }
}

#[test]
fn the_enemy_spites_the_player_and_the_event_names_its_side() {
    let mut rng = rng_for(&[&C, &W, &[HITS, 1]]);
    // The enemy needs to be the slower side now, and acts second.
    let mut battle = start(fast(&[SPLASH]), slow(&[SPITE]), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events,
        [
            used(true, SPLASH),
            nothing(true, SPLASH),
            used(false, SPITE),
            reduced(false, SPLASH, 3),
        ]
    );
    assert_eq!(battle.player().moves()[0].pp, SPLASH_PP - 1 - 3);
    assert_eq!(battle.enemy().moves()[0].pp, SPITE_PP - 1);
    rng.assert_exhausted();
}

#[test]
fn spite_reads_the_previous_action_and_the_slot_it_sits_in_not_the_queued_move() {
    // Turn one: the faster Spite finds no history; the enemy's slot 1 is
    // Splash. Turn two: the enemy queues slot 0, Refresh, but Spite acts
    // first and reads Splash from turn one.
    let mut rng = rng_for(&[&C, &W_SLOT_1, &[HITS], &W, &[HITS, 1]]);
    let mut battle = start(fast(&[SPITE]), slow(&[REFRESH, SPLASH]), &mut rng);

    let first = play(&mut battle, &mut rng);

    assert_eq!(
        first,
        [
            used(true, SPITE),
            failed(true, SPITE),
            used(false, SPLASH),
            nothing(false, SPLASH),
        ]
    );
    assert_eq!(chosen(&battle, BattlerSide::Player), Some(SPITE));
    assert_eq!(chosen(&battle, BattlerSide::Enemy), Some(SPLASH));

    let second = play(&mut battle, &mut rng);

    assert_eq!(
        second,
        [
            used(true, SPITE),
            reduced(true, SPLASH, 3),
            used(false, REFRESH),
            failed(false, REFRESH),
        ]
    );
    assert_eq!(battle.enemy().moves()[0].pp, REFRESH_PP - 1);
    assert_eq!(battle.enemy().moves()[1].pp, SPLASH_PP - 1 - 3);
    assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 2);
    assert_eq!(chosen(&battle, BattlerSide::Enemy), Some(REFRESH));
    rng.assert_exhausted();
}

#[test]
fn spite_without_history_fails_after_its_accuracy_draw_and_spends_its_pp() {
    let mut rng = rng_for(&[&C, &W, &[HITS]]);
    let mut battle = start(fast(&[SPITE]), slow(&[SPLASH]), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events,
        [
            used(true, SPITE),
            failed(true, SPITE),
            used(false, SPLASH),
            nothing(false, SPLASH),
        ]
    );
    assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 1);
    assert_eq!(battle.enemy().moves()[0].pp, SPLASH_PP - 1);
    rng.assert_exhausted();
}

#[test]
fn a_slot_left_with_zero_or_one_pp_fails_without_the_reduction_draw() {
    for start_pp in [1_u8, 2] {
        let enemy = fast(&[SPLASH]).with_saved_pp(0, start_pp).unwrap();
        let mut rng = rng_for(&[&C, &W, &[HITS]]);
        let mut battle = start(slow(&[SPITE]), enemy, &mut rng);

        let events = play(&mut battle, &mut rng);

        assert_eq!(
            events,
            [
                used(false, SPLASH),
                nothing(false, SPLASH),
                used(true, SPITE),
                failed(true, SPITE),
            ],
            "start PP {start_pp}"
        );
        assert_eq!(battle.enemy().moves()[0].pp, start_pp - 1);
        assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 1);
        rng.assert_exhausted();
    }
}

#[test]
fn the_removed_pp_is_capped_by_the_slot_and_zero_is_allowed() {
    // `(start PP, reduction draw, reported amount, PP left)`; the slot spends
    // one PP on its own use first.
    for (start_pp, draw, amount, left) in [(4_u8, 3_u16, 3_u8, 0_u8), (4, 0, 2, 1), (3, 3, 2, 0)] {
        let enemy = fast(&[SPLASH]).with_saved_pp(0, start_pp).unwrap();
        let mut rng = rng_for(&[&C, &W, &[HITS, draw]]);
        let mut battle = start(slow(&[SPITE]), enemy, &mut rng);

        let events = play(&mut battle, &mut rng);

        assert_eq!(
            events.last(),
            Some(&reduced(true, SPLASH, amount)),
            "start PP {start_pp}, draw {draw}"
        );
        assert_eq!(battle.enemy().moves()[0].pp, left);
        rng.assert_exhausted();
    }
}

#[test]
fn an_obeyed_move_that_failed_is_still_the_chosen_move() {
    let mut rng = rng_for(&[&C, &W, &[HITS, 3]]);
    let mut battle = start(slow(&[SPITE]), fast(&[REFRESH]), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events,
        [
            used(false, REFRESH),
            failed(false, REFRESH),
            used(true, SPITE),
            reduced(true, REFRESH, 5),
        ]
    );
    assert_eq!(battle.enemy().moves()[0].pp, REFRESH_PP - 1 - 5);
    rng.assert_exhausted();
}

#[test]
fn the_accuracy_draw_decides_before_any_history_check_or_reduction_draw() {
    // One stage of lost accuracy leaves a threshold of 75: a draw of 74
    // hits, 75 misses.
    let mut hit_user = slow(&[SPITE]);
    *hit_user.stages_mut() = accuracy_down_one();
    let mut rng = rng_for(&[&C, &W, &[74, 0]]);
    let mut battle = start(hit_user, fast(&[SPLASH]), &mut rng);
    let events = play(&mut battle, &mut rng);
    assert_eq!(events.last(), Some(&reduced(true, SPLASH, 2)));
    rng.assert_exhausted();

    // A miss with valid history stops after the accuracy draw.
    let mut miss_user = slow(&[SPITE]);
    *miss_user.stages_mut() = accuracy_down_one();
    let mut rng = rng_for(&[&C, &W, &[75]]);
    let mut battle = start(miss_user, fast(&[SPLASH]), &mut rng);
    let events = play(&mut battle, &mut rng);
    assert_eq!(
        events,
        [
            used(false, SPLASH),
            nothing(false, SPLASH),
            used(true, SPITE),
            missed(true, SPITE),
        ]
    );
    assert_eq!(battle.enemy().moves()[0].pp, SPLASH_PP - 1);
    assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 1);
    rng.assert_exhausted();

    // A miss without history reports the miss, not the failure.
    let mut first_user = fast(&[SPITE]);
    *first_user.stages_mut() = accuracy_down_one();
    let mut rng = rng_for(&[&C, &W, &[75]]);
    let mut battle = start(first_user, slow(&[SPLASH]), &mut rng);
    let events = play(&mut battle, &mut rng);
    assert_eq!(events[..2], [used(true, SPITE), missed(true, SPITE)]);
    rng.assert_exhausted();
}

#[test]
fn a_normal_type_target_is_not_immune_to_the_ghost_move() {
    let mut rng = rng_for(&[&C, &W, &[HITS, 0]]);
    let mut battle = start(slow(&[SPITE]), fast(&[SPLASH]), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events.last(), Some(&reduced(true, SPLASH, 2)));
    assert!(!events
        .iter()
        .any(|event| matches!(event, BattleEvent::NoEffect { .. })));
}

#[test]
fn pressure_doubles_only_the_users_own_pp_cost() {
    let pressure = || {
        let mon = max_iv_mon(&Dex::new(), ZAPDOS, 50, vec![SPLASH]);
        assert_eq!(mon.ability(), AbilityId::PRESSURE);
        mon
    };

    // Success: Splash is self-targeted, so Pressure charges it nothing extra,
    // and the reduction itself is not doubled.
    let mut rng = rng_for(&[&C, &W, &[HITS, 0]]);
    let mut battle = start(slow(&[SPITE]), pressure(), &mut rng);
    let events = play(&mut battle, &mut rng);
    assert_eq!(events.last(), Some(&reduced(true, SPLASH, 2)));
    assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 2);
    assert_eq!(battle.enemy().moves()[0].pp, SPLASH_PP - 1 - 2);
    rng.assert_exhausted();

    // Failure: the Pressure cost stands and no reduction draw follows.
    let first = max_iv_mon(&Dex::new(), RATTATA, 50, vec![SPITE]);
    let slow_pressure = max_iv_mon(&Dex::new(), ZAPDOS, 5, vec![SPLASH]);
    let mut rng = rng_for(&[&C, &W, &[HITS]]);
    let mut battle = start(first, slow_pressure, &mut rng);
    let events = play(&mut battle, &mut rng);
    assert_eq!(events[..2], [used(true, SPITE), failed(true, SPITE)]);
    assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 2);
    rng.assert_exhausted();
}

#[test]
fn a_canceller_stops_spite_before_either_draw_and_before_its_pp() {
    let mut user = slow(&[SPITE]);
    user.set_status1(Status1::Paralysed);
    let mut rng = rng_for(&[&C, &W, &[FULL_PARALYSIS]]);
    let mut battle = start(user, fast(&[SPLASH]), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events,
        [
            used(false, SPLASH),
            nothing(false, SPLASH),
            BattleEvent::FullyParalyzed {
                by_player: true,
                move_id: SPITE
            },
        ]
    );
    assert_eq!(battle.player().moves()[0].pp, SPITE_PP);
    assert_eq!(battle.enemy().moves()[0].pp, SPLASH_PP - 1);
    assert_eq!(chosen(&battle, BattlerSide::Player), None);
    rng.assert_exhausted();
}

#[test]
fn a_loafing_action_replaces_the_old_chosen_move_so_spite_then_finds_none() {
    let slaking = max_iv_mon(&Dex::new(), SLAKING, 50, vec![SPLASH]);
    assert_eq!(slaking.ability(), AbilityId::TRUANT);
    // Turn one: Slaking acts and is Spited. Turn two: it loafs.
    let mut rng = rng_for(&[&C, &W, &[HITS, 0], &W, &[HITS]]);
    let mut battle = start(slow(&[SPITE]), slaking, &mut rng);

    let first = play(&mut battle, &mut rng);

    assert_eq!(first.last(), Some(&reduced(true, SPLASH, 2)));
    assert_eq!(chosen(&battle, BattlerSide::Enemy), Some(SPLASH));

    let second = play(&mut battle, &mut rng);

    assert_eq!(
        second,
        [
            BattleEvent::LoafingAround {
                by_player: false,
                move_id: SPLASH
            },
            used(true, SPITE),
            failed(true, SPITE),
        ]
    );
    assert_eq!(chosen(&battle, BattlerSide::Enemy), None);
    assert_eq!(battle.enemy().moves()[0].pp, SPLASH_PP - 1 - 2);
    assert_eq!(battle.player().moves()[0].pp, SPITE_PP - 2);
    rng.assert_exhausted();
}

#[test]
fn a_confusion_self_hit_replaces_the_old_chosen_move() {
    let mut enemy = fast(&[SPLASH]);
    enemy.volatiles_mut().set_confusion(3);
    let mut rng = rng_for(&[
        &C,
        &W,
        &[CONFUSION_LETS_MOVE_THROUGH],
        &[HITS, 0],
        &W,
        &[CONFUSION_SELF_HIT, SELF_HIT_VARIANCE],
        &[HITS],
    ]);
    let mut battle = start(slow(&[SPITE]), enemy, &mut rng);

    let first = play(&mut battle, &mut rng);

    assert_eq!(first.last(), Some(&reduced(true, SPLASH, 2)));
    assert_eq!(chosen(&battle, BattlerSide::Enemy), Some(SPLASH));

    let second = play(&mut battle, &mut rng);

    assert!(
        second.iter().any(|event| matches!(
            event,
            BattleEvent::ConfusionSelfHit {
                by_player: false,
                ..
            }
        )),
        "{second:?}"
    );
    assert_eq!(second.last(), Some(&failed(true, SPITE)));
    assert_eq!(chosen(&battle, BattlerSide::Enemy), None);
    rng.assert_exhausted();
}

/// Rattata with Rollout at `rollout_pp` against a Zigzagoon holding Spite in
/// slot 0 and Splash in slot 1, both level 50 so the Rattata acts first.
fn rollout_against_spite(rollout_pp: u8, reduction_draw: u16) -> (Battle, SequenceRng) {
    let user = fast(&[ROLLOUT, SPLASH])
        .with_saved_pp(0, rollout_pp)
        .unwrap();
    let enemy = max_iv_mon(&Dex::new(), ZIGZAGOON, 50, vec![SPITE, SPLASH]);
    // Rollout: accuracy 89 (hits 90), no critical, full variance, and the
    // unused effect-chance draw. Then Spite's accuracy and reduction draws.
    let mut rng = rng_for(&[&C, &W, &[89, 1, 0, 0], &[HITS, reduction_draw]]);
    let battle = start(user, enemy, &mut rng);
    (battle, rng)
}

#[test]
fn spite_reducing_a_locked_move_to_zero_pp_ends_the_lock() {
    let (mut battle, mut rng) = rollout_against_spite(3, 0);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events.len(), 4, "{events:?}");
    assert_eq!(events[0], used(true, ROLLOUT));
    assert!(
        matches!(
            events[1],
            BattleEvent::Hit {
                by_player: true,
                move_id: ROLLOUT,
                ..
            }
        ),
        "{events:?}"
    );
    assert_eq!(events[2], used(false, SPITE));
    assert_eq!(events[3], reduced(false, ROLLOUT, 2));
    assert_eq!(battle.player().moves()[0].pp, 0);
    let state = battle.battler_state(BattlerSide::Player);
    assert_eq!(
        (state.locked_move(), state.lock_attempts_left()),
        (None, None)
    );
    rng.assert_exhausted();

    // The next selection is free: Splash is not overridden by Rollout.
    let mut rng = SequenceRng::new(script(&[&[0, 1]]));
    let events = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();
    assert_eq!(
        events,
        [
            used(true, SPLASH),
            nothing(true, SPLASH),
            used(false, SPLASH),
            nothing(false, SPLASH),
        ]
    );
    assert_eq!(battle.player().moves()[1].pp, SPLASH_PP - 1);
    rng.assert_exhausted();
}

#[test]
fn spite_leaving_a_locked_move_with_pp_keeps_the_lock() {
    let (mut battle, mut rng) = rollout_against_spite(5, 0);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[3], reduced(false, ROLLOUT, 2));
    assert_eq!(battle.player().moves()[0].pp, 5 - 1 - 2);
    let state = battle.battler_state(BattlerSide::Player);
    assert_eq!(state.locked_move(), Some(ROLLOUT));
    assert_eq!(state.lock_attempts_left(), Some(4));
    rng.assert_exhausted();
}
