//! The power steps, the cap, the draw order and the absence of any lock.

use super::*;
use assets::AbilityId;

const MEGA_PUNCH: MoveId = MoveId::MEGA_PUNCH;
/// `Random() % 100 + 1 > 85` misses Mega Punch.
const MEGA_PUNCH_MISSES: u16 = 85;

/// Plays `attempts` consecutive landed player Fury Cutters against a wild
/// Wailord that splashes.
fn play(player: BattlePokemon, attempts: usize) -> (Battle, Vec<BattleEvent>, SequenceRng) {
    let mut turns: Vec<&[u16]> = vec![&CONSTRUCTION];
    for _ in 0..attempts {
        turns.push(&WILD_TURN_OVERHEAD);
        turns.push(&LANDED);
    }
    let mut rng = SequenceRng::new(turn_script(&turns));
    let mut battle = wild_battle(player, target(WAILORD, &[SPLASH]), &mut rng);
    let mut all = Vec::new();
    for _ in 0..attempts {
        all.extend(take(&mut battle, PlayerAction::UseMove(0), &mut rng));
    }
    (battle, all, rng)
}

#[test]
fn landed_uses_step_through_five_powers_then_hold_the_cap() {
    let mut turns: Vec<&[u16]> = vec![&CONSTRUCTION];
    for _ in 0..7 {
        turns.push(&WILD_TURN_OVERHEAD);
        turns.push(&LANDED);
    }
    let mut rng = SequenceRng::new(turn_script(&turns));
    let mut battle = wild_battle(
        attacker(&[FURY_CUTTER, SPLASH]),
        target(WAILORD, &[SPLASH]),
        &mut rng,
    );
    let (mut damages, mut counters, mut pp) = (Vec::new(), Vec::new(), Vec::new());

    for _ in 0..7 {
        let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
        damages.push(player_hit_damage(&events));
        counters.push(player_counter(&battle));
        pp.push(battle.player().moves()[0].pp);
        assert_eq!(player_lock(&battle), (None, None), "never a selection lock");
    }

    let powers = [10, 20, 40, 80, 160, 160, 160];
    let expected: Vec<u32> = powers
        .iter()
        .map(|power| expected_damage(&battle, *power))
        .collect();
    assert_eq!(damages, expected);
    assert_eq!(damages, [4, 7, 12, 23, 44, 44, 44]);
    assert_eq!(counters, [1, 2, 3, 4, 5, 5, 5]);
    assert_eq!(pp, [19, 18, 17, 16, 15, 14, 13], "every attempt spends PP");
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 1 + 7 * 6);
}

#[test]
fn accuracy_critical_variance_and_chance_are_drawn_in_that_order() {
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        // Critical hit, then the weakest variance: raw 8, 85 percent of it.
        &[ACCURACY_HITS, CRIT, 15, DISCARDED_EFFECT_CHANCE],
        &WILD_TURN_OVERHEAD,
        // The same draws without the critical hit.
        &[ACCURACY_HITS, NO_CRIT, 15, DISCARDED_EFFECT_CHANCE],
    ]));
    let mut battle = wild_battle(
        attacker(&[FURY_CUTTER, SPLASH]),
        target(WAILORD, &[SPLASH]),
        &mut rng,
    );

    let critical = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    let ordinary = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        critical.iter().any(|event| matches!(
            event,
            BattleEvent::Hit {
                by_player: true,
                is_critical: true,
                damage: 6,
                ..
            }
        )),
        "{critical:?}"
    );
    // Counter two: base power 20 gives damage 7 at full variance; 85 percent
    // of it is 5.
    assert_eq!(player_hit_damage(&ordinary), 5);
    rng.assert_exhausted();
}

#[test]
fn a_miss_clears_the_counter_and_stops_before_the_critical_draw() {
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &MISSED,
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(
        attacker(&[FURY_CUTTER, SPLASH]),
        target(WAILORD, &[SPLASH]),
        &mut rng,
    );
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 2);

    let missed = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 3);
    let used_at = missed
        .iter()
        .position(|event| *event == used(true, FURY_CUTTER))
        .expect("announced");
    assert_eq!(
        missed[used_at + 1],
        BattleEvent::Missed {
            by_player: true,
            move_id: FURY_CUTTER,
        }
    );
    assert!(!has_hit(&missed, true), "{missed:?}");

    let restarted = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_hit_damage(&restarted), expected_damage(&battle, 10));
    assert_eq!(player_counter(&battle), 1);
    rng.assert_exhausted();
    assert_eq!(
        rng.draws(),
        1 + 6 + 6 + 3 + 6,
        "a miss draws accuracy alone"
    );
}

#[test]
fn an_intervening_splash_neither_clears_nor_forces_the_selection() {
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(
        attacker(&[FURY_CUTTER, SPLASH]),
        target(WAILORD, &[SPLASH]),
        &mut rng,
    );
    let first = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    let splash = take(&mut battle, PlayerAction::UseMove(1), &mut rng);
    assert!(splash.contains(&used(true, SPLASH)), "{splash:?}");
    assert!(!has_hit(&splash, true), "{splash:?}");
    assert_eq!(
        player_counter(&battle),
        1,
        "an ordinary move alone keeps it"
    );
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 1);

    let second = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_hit_damage(&first), expected_damage(&battle, 10));
    assert_eq!(player_hit_damage(&second), expected_damage(&battle, 20));
    assert_eq!(player_counter(&battle), 2);
    rng.assert_exhausted();
}

#[test]
fn another_moves_miss_leaves_the_counter_alone() {
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &[MEGA_PUNCH_MISSES],
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(
        attacker(&[FURY_CUTTER, MEGA_PUNCH]),
        target(WAILORD, &[SPLASH]),
        &mut rng,
    );
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    let missed = take(&mut battle, PlayerAction::UseMove(1), &mut rng);
    assert!(
        missed.contains(&BattleEvent::Missed {
            by_player: true,
            move_id: MEGA_PUNCH,
        }),
        "{missed:?}"
    );
    assert_eq!(player_counter(&battle), 1);

    let second = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_hit_damage(&second), expected_damage(&battle, 20));
    rng.assert_exhausted();
}

#[test]
fn defense_curl_does_not_multiply_fury_cutter() {
    let mut curled = attacker(&[FURY_CUTTER, SPLASH]);
    curled.volatiles_mut().set_defense_curl();
    let (battle, events, rng) = play(curled, 3);

    let damages: Vec<u32> = events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::Hit {
                by_player: true,
                damage,
                ..
            } => Some(*damage),
            _ => None,
        })
        .collect();
    assert_eq!(
        damages,
        [10, 20, 40].map(|power| expected_damage(&battle, power))
    );
    assert!(battle.player().volatiles().defense_curl, "the bit stays");
    rng.assert_exhausted();
}

#[test]
fn pressure_charges_two_pp_on_every_attempt() {
    let holder = target(DUSCLOPS, &[SPLASH]);
    assert_eq!(holder.ability(), AbilityId::PRESSURE);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(attacker(&[FURY_CUTTER, SPLASH]), holder, &mut rng);

    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 4);
    assert_eq!(player_counter(&battle), 2);
    rng.assert_exhausted();
}

#[test]
fn the_opponent_keeps_its_own_counter() {
    let enemy = max_iv_mon(&Dex::new(), RATTATA, ATTACKER_LEVEL, vec![FURY_CUTTER]);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(target(WAILORD, &[SPLASH]), enemy, &mut rng);

    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    let second = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert_eq!(enemy_counter(&battle), 2);
    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.enemy().moves()[0].pp, FURY_CUTTER_PP - 2);
    assert!(has_hit(&second, false));
    rng.assert_exhausted();
}
