//! Applying Leech Seed: accuracy, the Grass and reseed failures, and seeding
//! a Liquid Ooze holder.

use super::*;

#[test]
fn a_landed_seed_is_recorded_and_drains_in_the_same_turn() {
    let player = wounded(mon(RATTATA, &[LEECH_SEED]), 30);
    let enemy = mon(WURMPLE, &[SPLASH]);
    let tick = enemy.stats().max_hp / 8;

    let (battle, events, rng) = wild_turn(player, enemy, &seeding_draws(0));

    rng.assert_exhausted();
    assert_eq!(rng.draws(), 4, "construction, turn start, pick, accuracy");
    let seeded = position(
        &events,
        &BattleEvent::Seeded {
            by_player: true,
            move_id: LEECH_SEED,
        },
    );
    let sapped = position(
        &events,
        &BattleEvent::SappedByLeechSeed {
            by_player: false,
            damage: tick,
        },
    );
    let healed = position(
        &events,
        &BattleEvent::LeechSeedHealed {
            by_player: true,
            healed: tick,
        },
    );
    assert!(seeded < sapped && sapped + 1 == healed, "{events:?}");
    assert_eq!(
        battle.enemy().volatiles().leech_seed_source,
        Some(BattlerSide::Player)
    );
    assert_eq!(battle.player().moves()[0].pp, 9, "PP is spent");
    assert_eq!(
        battle.enemy().current_hp(),
        battle.enemy().stats().max_hp - tick
    );
    assert_eq!(
        battle.player().current_hp(),
        battle.player().stats().max_hp - 30 + tick
    );
}

#[test]
fn the_seed_connects_on_a_ninety_percent_roll_and_misses_on_the_next() {
    // Rolls are `Random() % 100 + 1`, so a raw 89 is 90 <= 90 and 90 is 91.
    let (hit, events, _) = wild_turn(
        mon(RATTATA, &[LEECH_SEED]),
        mon(WURMPLE, &[SPLASH]),
        &seeding_draws(89),
    );
    assert!(hit.enemy().volatiles().seeded(), "{events:?}");

    let (miss, events, rng) = wild_turn(
        mon(RATTATA, &[LEECH_SEED]),
        mon(WURMPLE, &[SPLASH]),
        &seeding_draws(90),
    );
    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::LeechSeedEvaded {
            by_player: true,
            move_id: LEECH_SEED,
        }),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::Missed { .. })),
        "`B_MSG_LEECH_SEED_MISS` replaces the generic miss: {events:?}"
    );
    assert!(!miss.enemy().volatiles().seeded());
    assert!(!has_sap(&events), "{events:?}");
    assert_eq!(miss.player().moves()[0].pp, 9);
}

#[test]
fn a_missed_seed_still_leaves_no_landed_move() {
    // The slower Wurmple seeds last, so Rattata's Splash cannot overwrite
    // the record; `Cmd_setseeded` keeps `MOVE_RESULT_MISSED` on a miss
    // (`src/battle_script_commands.c:6720`-`:6724`).
    let (battle, events, rng) = wild_turn(
        mon(WURMPLE, &[LEECH_SEED]),
        mon(RATTATA, &[SPLASH]),
        &seeding_draws(90),
    );

    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::LeechSeedEvaded {
            by_player: true,
            move_id: LEECH_SEED,
        }),
        "{events:?}"
    );
    assert_eq!(
        battle.battler_state(BattlerSide::Enemy).last_landed_move(),
        LastLandedMove::Unavailable
    );
}

#[test]
fn a_grass_type_in_either_slot_refuses_the_seed_after_the_accuracy_draw() {
    // The slower Wurmple seeds last, so the enemy's own Splash cannot
    // overwrite the landed-move record the failed seed leaves.
    for species in [SHROOMISH, LOTAD] {
        let (battle, events, rng) = wild_turn(
            mon(WURMPLE, &[LEECH_SEED]),
            mon(species, &[SPLASH]),
            &seeding_draws(0),
        );

        rng.assert_exhausted();
        assert!(
            events.contains(&BattleEvent::NoEffect {
                by_player: true,
                move_id: LEECH_SEED,
            }),
            "species {species}: {events:?}"
        );
        assert!(!battle.enemy().volatiles().seeded(), "species {species}");
        assert!(!has_sap(&events), "species {species}: {events:?}");
        assert_eq!(battle.player().moves()[0].pp, 9, "species {species}");
        assert_eq!(
            battle.battler_state(BattlerSide::Enemy).last_landed_move(),
            LastLandedMove::Unavailable,
            "`MOVE_RESULT_MISSED` marks the move as having no effect"
        );
    }
}

#[test]
fn a_reseed_fails_after_the_accuracy_draw_and_keeps_the_original_drain() {
    let enemy = seeded_by(mon(WURMPLE, &[SPLASH]), BattlerSide::Player);
    let tick = enemy.stats().max_hp / 8;

    let (battle, events, rng) = wild_turn(mon(RATTATA, &[LEECH_SEED]), enemy, &seeding_draws(0));

    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::LeechSeedEvaded {
            by_player: true,
            move_id: LEECH_SEED,
        }),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::Missed { .. })),
        "{events:?}"
    );
    assert!(!events
        .iter()
        .any(|event| matches!(event, BattleEvent::Seeded { .. })));
    assert_eq!(battle.player().moves()[0].pp, 9);
    assert!(events.contains(&BattleEvent::SappedByLeechSeed {
        by_player: false,
        damage: tick,
    }));
    assert_eq!(
        battle.enemy().volatiles().leech_seed_source,
        Some(BattlerSide::Player)
    );
}

#[test]
fn the_enemy_can_seed_the_player_and_the_drain_heals_the_enemy() {
    let mut rng = SequenceRng::new(TURN_OVERHEAD.into_iter().chain([0]));
    let player = mon(WURMPLE, &[SPLASH]);
    let enemy = wounded(mon(RATTATA, &[LEECH_SEED]), 40);
    let tick = player.stats().max_hp / 8;
    let mut battle = Battle::new(Dex::new(), player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert!(events.contains(&BattleEvent::Seeded {
        by_player: false,
        move_id: LEECH_SEED,
    }));
    assert!(events.contains(&BattleEvent::SappedByLeechSeed {
        by_player: true,
        damage: tick,
    }));
    assert!(events.contains(&BattleEvent::LeechSeedHealed {
        by_player: false,
        healed: tick,
    }));
    assert_eq!(
        battle.player().volatiles().leech_seed_source,
        Some(BattlerSide::Enemy)
    );
}

#[test]
fn a_seed_landing_on_a_liquid_ooze_holder_damages_the_seeder_the_same_turn() {
    let ooze = || mon(TENTACOOL, &[SPLASH]).with_ability_slot(LIQUID_OOZE_SLOT);
    assert_eq!(ooze().ability(), AbilityId::LIQUID_OOZE);
    let tick = leech_seed_residual_damage(ooze().stats().max_hp);

    for seeder_is_player in [true, false] {
        let seeder = mon(RATTATA, &[LEECH_SEED]);
        let (player, enemy) = if seeder_is_player {
            (seeder, ooze())
        } else {
            (ooze(), seeder)
        };

        let (battle, events, rng) = wild_turn(player, enemy, &seeding_draws(0));

        rng.assert_exhausted();
        assert_eq!(rng.draws(), 4, "construction, turn start, pick, accuracy");
        let landed = position(
            &events,
            &BattleEvent::Seeded {
                by_player: seeder_is_player,
                move_id: LEECH_SEED,
            },
        );
        let sapped = position(
            &events,
            &BattleEvent::SappedByLeechSeed {
                by_player: !seeder_is_player,
                damage: tick,
            },
        );
        let oozed = position(
            &events,
            &BattleEvent::LiquidOoze {
                by_player: seeder_is_player,
                move_id: LEECH_SEED,
                damage: tick,
            },
        );
        assert!(landed < sapped && sapped + 1 == oozed, "{events:?}");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, BattleEvent::LeechSeedHealed { .. })),
            "{events:?}"
        );
        let (seeder, holder) = if seeder_is_player {
            (battle.player(), battle.enemy())
        } else {
            (battle.enemy(), battle.player())
        };
        assert_eq!(seeder.current_hp(), seeder.stats().max_hp - tick);
        assert_eq!(seeder.moves()[0].pp, 9);
        assert_eq!(holder.current_hp(), holder.stats().max_hp - tick);
        assert_eq!(
            holder.volatiles().leech_seed_source,
            Some(if seeder_is_player {
                BattlerSide::Player
            } else {
                BattlerSide::Enemy
            })
        );
    }
}
