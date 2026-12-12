//! Contact abilities and faint settlement around a Fury Cutter hit.

use super::*;
use assets::AbilityId;
use battle::BattleOutcome;

#[test]
fn rough_skin_damage_keeps_a_surviving_attackers_counter_for_the_next_attempt() {
    let holder = target(SHARPEDO, &[SPLASH]);
    assert_eq!(holder.ability(), AbilityId::ROUGH_SKIN);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(attacker(&[FURY_CUTTER, SPLASH]), holder, &mut rng);
    let full_hp = battle.player().current_hp();

    let first = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    let hit = first
        .iter()
        .position(|event| {
            matches!(
                event,
                BattleEvent::Hit {
                    by_player: true,
                    ..
                }
            )
        })
        .expect("hit");
    let skin = first
        .iter()
        .position(|event| matches!(event, BattleEvent::RoughSkinDamage { .. }))
        .expect("rough skin");
    assert!(hit < skin, "{first:?}");
    assert!(battle.player().current_hp() < full_hp);
    assert_eq!(player_counter(&battle), 1);

    let second = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(
        player_hit_damage(&second),
        expected_damage_vs_sharpedo(&battle, 20)
    );
    assert_eq!(player_counter(&battle), 2);
    rng.assert_exhausted();
}

/// Bug is super effective on Sharpedo's Dark half and neutral on Water.
fn expected_damage_vs_sharpedo(battle: &Battle, power: u32) -> u32 {
    expected_damage(battle, power) * 2
}

#[test]
fn a_fainted_victim_loses_its_counter_to_an_ordinary_hit() {
    // The enemy's Fury Cutter steps its own counter on the first turn; the
    // player's Mega Punch then knocks it out and settlement resets it.
    let mut enemy = max_iv_mon(&Dex::new(), RATTATA, 5, vec![FURY_CUTTER]);
    enemy.apply_damage(enemy.current_hp() - 1);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &[0, NO_CRIT, 0, 0],
    ]));
    let mut battle = wild_battle(
        max_iv_mon(
            &Dex::new(),
            RATTATA,
            ATTACKER_LEVEL,
            vec![SPLASH, MoveId::MEGA_PUNCH],
        ),
        enemy,
        &mut rng,
    );

    let first = take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert!(has_hit(&first, false), "{first:?}");
    assert_eq!(enemy_counter(&battle), 1);

    let events = take(&mut battle, PlayerAction::UseMove(1), &mut rng);

    assert!(events.contains(&BattleEvent::Fainted { by_player: false }));
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
    assert_eq!(enemy_counter(&battle), 0);
    assert_eq!(player_counter(&battle), 0);
    rng.assert_exhausted();
}
