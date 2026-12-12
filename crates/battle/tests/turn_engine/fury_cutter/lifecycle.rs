//! The reset sites outside the cancellers: a failed Run, Spite emptying the
//! move, and an obedience self-hit.

use super::*;
use battle::PlayerObedience;

const SPITE: MoveId = MoveId::SPITE;
const ZIGZAGOON: u16 = 288;
const SPITE_HITS: u16 = 99;

#[test]
fn a_failed_run_clears_the_counter_and_spends_no_pp() {
    let dex = Dex::new();
    // Personality 25 selects Guts: a Run Away holder escapes unconditionally.
    let runner = crate::common::max_iv_mon_with_personality(
        &dex,
        RATTATA,
        ATTACKER_LEVEL,
        vec![FURY_CUTTER, SPLASH],
        crate::common::SECONDARY_ABILITY_PERSONALITY,
    );
    assert_eq!(runner.ability(), assets::AbilityId::GUTS);
    let escape_roll_that_fails: u16 = 255;
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &[escape_roll_that_fails],
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(runner, target(WAILORD, &[SPLASH]), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 2);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 2);

    let events = take(&mut battle, PlayerAction::Run, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::RunAttempt {
            by_player: true,
            success: false,
        }
    );
    assert!(events.contains(&used(false, SPLASH)), "{events:?}");
    assert_eq!(battle.run_tries(), 1);
    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 2);
    assert_eq!(player_lock(&battle), (None, None));

    let next = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_hit_damage(&next), expected_damage(&battle, 10));
    assert_eq!(player_counter(&battle), 1);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 3);
    rng.assert_exhausted();
}

/// Rattata with Fury Cutter at `fury_cutter_pp` against a level-50 Zigzagoon
/// holding Spite in slot 0, which the faster Rattata lets act second.
fn fury_cutter_against_spite(fury_cutter_pp: u8, reduction_draw: u16) -> (Battle, SequenceRng) {
    let user = attacker(&[FURY_CUTTER, SPLASH])
        .with_saved_pp(0, fury_cutter_pp)
        .unwrap();
    let enemy = max_iv_mon(&Dex::new(), ZIGZAGOON, 50, vec![SPITE, SPLASH]);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &[SPITE_HITS, reduction_draw],
    ]));
    let battle = wild_battle(user, enemy, &mut rng);
    (battle, rng)
}

#[test]
fn spite_emptying_the_move_clears_the_counter() {
    let (mut battle, mut rng) = fury_cutter_against_spite(3, 0);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        events.contains(&BattleEvent::PpReduced {
            by_player: false,
            move_id: SPITE,
            reduced_move: FURY_CUTTER,
            amount: 2,
        }),
        "{events:?}"
    );
    assert_eq!(battle.player().moves()[0].pp, 0);
    assert_eq!(player_counter(&battle), 0);
    rng.assert_exhausted();
}

#[test]
fn spite_leaving_pp_keeps_the_counter() {
    let (mut battle, mut rng) = fury_cutter_against_spite(5, 0);

    take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert_eq!(battle.player().moves()[0].pp, 5 - 1 - 2);
    assert_eq!(player_counter(&battle), 1);
    rng.assert_exhausted();
}

fn traded_battle(rng: &mut SequenceRng) -> Battle {
    let player = attacker(&[FURY_CUTTER, SPLASH]).with_original_trainer_id(0x3333_4444);
    let obedience = PlayerObedience::new(
        0x1111_2222,
        [0xBB, 0xCD, 0xC2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
        [false; 4],
    );
    wild_battle(player, target(WAILORD, &[SPLASH]), rng).with_player_obedience(obedience)
}

#[test]
fn a_disobedient_self_hit_clears_the_counter_and_spends_no_pp() {
    // A traded level-50 Rattata with no badges has an obedience limit of 10.
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &[0],
        &LANDED,
        &WILD_TURN_OVERHEAD,
        // Disobeys twice, then the third draw lands in the self-hit band.
        &[255, 255, 40],
        &[FULL_VARIANCE],
        &WILD_TURN_OVERHEAD,
        &[0],
        &LANDED,
    ]));
    let mut battle = traded_battle(&mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 1);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        events
            .iter()
            .any(|event| matches!(event, BattleEvent::DisobedientSelfHit { .. })),
        "{events:?}"
    );
    assert!(!events.contains(&used(true, FURY_CUTTER)), "{events:?}");
    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 1);

    let next = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_hit_damage(&next), expected_damage(&battle, 10));
    rng.assert_exhausted();
}

#[test]
fn a_disobedient_loaf_keeps_the_counter() {
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &[0],
        &LANDED,
        &WILD_TURN_OVERHEAD,
        // Disobeys twice, the third draw is past the self-hit band, and the
        // last draw picks the loaf message.
        &[255, 255, 255, 0],
    ]));
    let mut battle = traded_battle(&mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        events
            .iter()
            .any(|event| matches!(event, BattleEvent::Disobeyed { .. })),
        "{events:?}"
    );
    assert_eq!(player_counter(&battle), 1);
    rng.assert_exhausted();
}

#[test]
fn a_disobedient_nap_clears_the_counter() {
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &[0],
        &LANDED,
        &WILD_TURN_OVERHEAD,
        // The third draw is under the excess, then the sleep duration.
        &[255, 255, 9, 1],
    ]));
    let mut battle = traded_battle(&mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(events.contains(&BattleEvent::DisobedientNap), "{events:?}");
    assert_eq!(player_counter(&battle), 0);
    rng.assert_exhausted();
}
