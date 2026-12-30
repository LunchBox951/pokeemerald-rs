//! Stat-stage move effects and their downstream battle behavior.

use crate::common::{max_iv_mon, SequenceRng};
use assets::MoveId;
use battle::{
    Battle, BattleEvent, BattleOutcome, ChangedStat, Dex, PlayerAction, StatStage, StatStages,
    Volatiles,
};

#[test]
fn wild_zigzagoon_growl_executes_when_the_rejection_loop_lands_on_it() {
    let dex = Dex::new();
    // The enemy knows two moves so the rejection loop can land on either
    // slot; this run pins it landing on Growl. Rattata is faster than
    // Zigzagoon, so Rattata's Tackle resolves first every turn.
    let player = max_iv_mon(&dex, 19, 5, vec![MoveId::TACKLE]); // Rattata/Tackle
    let enemy = max_iv_mon(&dex, 288, 3, vec![MoveId::TACKLE, MoveId::GROWL]); // Zigzagoon: Tackle, Growl
    let enemy_hp_before = enemy.current_hp();
    // Pins the level-3 fixture's HP construction independently of the
    // damage arithmetic below.
    assert_eq!(enemy_hp_before, 16);

    // battle start (no tie, speeds differ), turn number, the rejection
    // loop landing on slot 1 (Growl: draw 1 % 4 == 1), the player's
    // 4-draw Tackle, then Growl's 1-draw accuracy check (100 accuracy:
    // cannot miss).
    let mut rng = SequenceRng::new([0, 0, 1, 0, 1, 0, 0, 0]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    assert_eq!(rng.draws(), 1);
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(
        events,
        vec![
            BattleEvent::UsedMove {
                by_player: true,
                move_id: MoveId::TACKLE
            },
            BattleEvent::Hit {
                by_player: true,
                move_id: MoveId::TACKLE,
                damage: 9,
                is_critical: false,
            },
            BattleEvent::UsedMove {
                by_player: false,
                move_id: MoveId::GROWL
            },
            BattleEvent::StatFell {
                by_player: false,
                move_id: MoveId::GROWL,
                stat: ChangedStat::Attack,
                new_stage: StatStage::new(-1).unwrap(),
                magnitude: 1,
            }
        ]
    );
    assert_eq!(battle.player().stages().attack, StatStage::new(-1).unwrap());
    assert_eq!(battle.enemy().current_hp(), enemy_hp_before - 9);
    assert_eq!(
        rng.draws(),
        8,
        "1 (battle start) + 1 (turn number) + 1 (rejection loop) + 4 (Tackle) + 1 (Growl)"
    );
}

#[test]
fn wild_wurmple_string_shot_misses_when_the_rejection_loop_lands_on_it() {
    let dex = Dex::new();
    // The enemy knows two moves so the rejection loop can land on either
    // slot; this run pins it landing on String Shot. Rattata is faster
    // than Wurmple, so Rattata's Tackle resolves first.
    let player = max_iv_mon(&dex, 19, 5, vec![MoveId::TACKLE]); // Rattata/Tackle
    let enemy = max_iv_mon(&dex, 290, 3, vec![MoveId::TACKLE, MoveId::STRING_SHOT]); // Wurmple: Tackle, String Shot
    let enemy_hp_before = enemy.current_hp();
    // Pins the level-3 fixture's HP construction independently of the
    // damage arithmetic below.
    assert_eq!(enemy_hp_before, 16);

    // battle start, turn number, the rejection loop landing on slot 1
    // (String Shot: draw 1 % 4 == 1), the player's 4-draw Tackle, then
    // String Shot's accuracy roll: draw 95 -> roll 96 > 95 (95
    // accuracy) -> miss.
    let mut rng = SequenceRng::new([0, 0, 1, 0, 1, 0, 0, 95]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(
        events,
        vec![
            BattleEvent::UsedMove {
                by_player: true,
                move_id: MoveId::TACKLE
            },
            BattleEvent::Hit {
                by_player: true,
                move_id: MoveId::TACKLE,
                damage: 9,
                is_critical: false,
            },
            BattleEvent::UsedMove {
                by_player: false,
                move_id: MoveId::STRING_SHOT
            },
            BattleEvent::Missed {
                by_player: false,
                move_id: MoveId::STRING_SHOT,
            }
        ]
    );
    assert_eq!(
        battle.player().stages().speed,
        StatStage::NEUTRAL,
        "a miss must not change any stage"
    );
    assert_eq!(battle.enemy().current_hp(), enemy_hp_before - 9);
    assert_eq!(
        rng.draws(),
        8,
        "1 (battle start) + 1 (turn number) + 1 (rejection loop) + 4 (Tackle) + 1 (String Shot)"
    );
}

#[test]
fn a_stat_already_at_the_floor_reports_wont_go_lower_and_stays_put() {
    let dex = Dex::new();
    // Rattata is faster, so its Growl reaches a Bulbasaur whose Attack
    // stage is already at the floor. Upstream's ChangeStatBuffs checks the
    // floor after the accuracy check passes, so the move still connects
    // even though the stage cannot move (battle_script_commands.c:7056).
    let player = max_iv_mon(&dex, 19, 5, vec![MoveId::GROWL]); // Rattata/Growl
    let mut enemy = max_iv_mon(&dex, 1, 5, vec![MoveId::TACKLE]); // Bulbasaur/Tackle
    enemy.stages_mut().attack = StatStage::MIN;

    // battle start, turn number, enemy pick (its only move), Growl's
    // 1-draw accuracy check (100 accuracy: cannot miss), then the
    // enemy's ordinary 4-draw Tackle.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0, 1, 0, 0]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    // Bulbasaur's own Tackle reads its already-floored Attack stage, since
    // it is the same mon and stat Growl just found at the floor.
    assert_eq!(
        events,
        vec![
            BattleEvent::UsedMove {
                by_player: true,
                move_id: MoveId::GROWL
            },
            BattleEvent::StatWontGoLower {
                by_player: true,
                move_id: MoveId::GROWL,
                stat: ChangedStat::Attack,
            },
            BattleEvent::UsedMove {
                by_player: false,
                move_id: MoveId::TACKLE
            },
            BattleEvent::Hit {
                by_player: false,
                move_id: MoveId::TACKLE,
                damage: 3,
                is_critical: false,
            }
        ]
    );
    assert_eq!(
        battle.enemy().stages().attack,
        StatStage::MIN,
        "already at the floor: the stage must not move"
    );
    assert_eq!(
        rng.draws(),
        8,
        "1 (battle start) + 1 (turn number) + 1 (pick) + 1 (Growl) + 4 (Tackle)"
    );
}

#[test]
fn growl_lowers_the_players_subsequent_tackle_damage() {
    let dex = Dex::new();
    // The faster enemy's Growl resolves before the player's own Tackle in
    // the same turn, so the Tackle's damage must read the already-lowered
    // Attack stage rather than the player's neutral baseline.
    let enemy = max_iv_mon(&dex, 19, 5, vec![MoveId::GROWL]); // Rattata/Growl
    let player = max_iv_mon(&dex, 1, 5, vec![MoveId::TACKLE]); // Bulbasaur/Tackle

    // battle start, turn number, enemy pick (its only move), Growl's
    // 1-draw accuracy check (100 accuracy: cannot miss), then the
    // player's ordinary 4-draw Tackle.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 0, 1, 0, 0]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(
        events,
        vec![
            BattleEvent::UsedMove {
                by_player: false,
                move_id: MoveId::GROWL
            },
            BattleEvent::StatFell {
                by_player: false,
                move_id: MoveId::GROWL,
                stat: ChangedStat::Attack,
                new_stage: StatStage::new(-1).unwrap(),
                magnitude: 1,
            },
            BattleEvent::UsedMove {
                by_player: true,
                move_id: MoveId::TACKLE
            },
            BattleEvent::Hit {
                by_player: true,
                move_id: MoveId::TACKLE,
                damage: 3,
                is_critical: false,
            }
        ],
        "the player's Tackle must reflect the -1 Attack stage Growl \
         just applied, not the neutral baseline of 5"
    );
    assert_eq!(battle.player().stages().attack, StatStage::new(-1).unwrap());
}

#[test]
fn string_shot_flips_turn_order_once_the_targets_effective_speed_drops_below_the_threshold() {
    let dex = Dex::new();
    // Poochyena is faster than Wurmple, so Poochyena moves first in turn
    // 1. Wurmple's String Shot that same turn lowers Poochyena's Speed
    // stage to -1. Upstream's turn-order speed check multiplies before it
    // divides (`GetWhoStrikesFirst`, `battle_main.c:4624`-`:4626`), so
    // Poochyena's effective Speed truncates down to a value below
    // Wurmple's untouched Speed from turn 2 on, flipping who moves first
    // despite Wurmple being the raw-slower mon.
    let player = max_iv_mon(&dex, 290, 5, vec![MoveId::STRING_SHOT, MoveId::TACKLE]); // Wurmple: String Shot, Tackle
    let enemy = max_iv_mon(&dex, 286, 5, vec![MoveId::TACKLE]); // Poochyena: Tackle
    let player_hp_before = player.current_hp();
    let enemy_hp_before = enemy.current_hp();
    // Pin both level-5 fixtures' HP construction independently of the
    // damage arithmetic below.
    assert_eq!(player_hp_before, 21);
    assert_eq!(enemy_hp_before, 20);

    // battle start (no tie, 8 vs 10), then:
    // turn 1: turn number, enemy pick (its only move), Poochyena's
    //   4-draw Tackle (it is still faster this turn), Wurmple's 1-draw
    //   String Shot accuracy check (draw 0 -> roll 1 <= 95 -> hit) --
    //   7 draws in all.
    // turn 2: turn number, enemy pick, Wurmple's 4-draw Tackle (now
    //   first -- the flip), Poochyena's 4-draw Tackle -- 10 draws.
    let mut rng = SequenceRng::new([
        0, // battle start
        0, 0, // turn 1: turn number, enemy pick
        0, 1, 0, 0, // turn 1: Poochyena's Tackle
        0, // turn 1: Wurmple's String Shot (hits)
        0, 0, // turn 2: turn number, enemy pick
        0, 1, 0, 0, // turn 2: Wurmple's Tackle (now first)
        0, 1, 0, 0, // turn 2: Poochyena's Tackle
    ]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    assert_eq!(rng.draws(), 1, "no speed-tie draw: 8 and 10 differ");

    // Turn 1: Poochyena moves first (its raw Speed is still higher).
    let turn1 = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(
        turn1,
        vec![
            BattleEvent::UsedMove {
                by_player: false,
                move_id: MoveId::TACKLE
            },
            BattleEvent::Hit {
                by_player: false,
                move_id: MoveId::TACKLE,
                damage: 5,
                is_critical: false,
            },
            BattleEvent::UsedMove {
                by_player: true,
                move_id: MoveId::STRING_SHOT
            },
            BattleEvent::StatFell {
                by_player: true,
                move_id: MoveId::STRING_SHOT,
                stat: ChangedStat::Speed,
                new_stage: StatStage::new(-1).unwrap(),
                magnitude: 1,
            }
        ],
        "turn 1: Poochyena (faster) moves first"
    );
    assert_eq!(battle.enemy().stages().speed, StatStage::new(-1).unwrap());
    assert_eq!(rng.draws(), 8);

    // Turn 2: Wurmple's untouched Speed now beats Poochyena's debuffed
    // effective Speed -- the order has flipped from turn 1, purely from
    // the stage change String Shot committed.
    let turn2 = battle
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap();
    assert_eq!(
        turn2,
        vec![
            BattleEvent::UsedMove {
                by_player: true,
                move_id: MoveId::TACKLE
            },
            BattleEvent::Hit {
                by_player: true,
                move_id: MoveId::TACKLE,
                damage: 5,
                is_critical: false,
            },
            BattleEvent::UsedMove {
                by_player: false,
                move_id: MoveId::TACKLE
            },
            BattleEvent::Hit {
                by_player: false,
                move_id: MoveId::TACKLE,
                damage: 5,
                is_critical: false,
            }
        ],
        "turn 2: the player now moves FIRST despite being the \
         raw-slower mon -- only explicable by the Speed debuff \
         turn 1 committed"
    );
    assert_eq!(battle.player().current_hp(), player_hp_before - 5 - 5);
    assert_eq!(battle.enemy().current_hp(), enemy_hp_before - 5);
    assert_eq!(rng.draws(), 18);
}

/// Upstream `FaintClearSetData` clears a fainted battler's accumulated
/// stages and volatiles (`src/battle_main.c:3264`-`:3273`).
#[test]
fn a_fainting_battler_drops_its_accumulated_stages() {
    let dex = Dex::new();
    // The enemy Hardens on itself first, then the player finishes it off
    // in the same turn: Harden does not damage or delay the enemy's own
    // faint.
    let mut enemy = max_iv_mon(&dex, 19, 50, vec![MoveId::HARDEN]); // Rattata/Harden
    enemy.apply_damage(enemy.current_hp() - 1);
    enemy.volatiles_mut().set_focus_energy();
    enemy.volatiles_mut().set_charge();
    let player = max_iv_mon(&dex, 1, 5, vec![MoveId::TACKLE]); // Bulbasaur/Tackle

    // battle start, turn number, the enemy's 1-draw rejection-loop pick
    // (only slot 0 is known, so draw 0 -> 0 % 4 == 0 lands immediately),
    // Harden (0 draws -- BattleScript_EffectStatUp has no accuracycheck),
    // then Tackle's ordinary 4-draw hit (accuracy, no crit, worst damage
    // roll, discarded effect chance) -- any positive damage faints a 1-HP
    // target, so the exact roll does not matter here.
    let mut rng = SequenceRng::new([0, 0, 0, 0, 1, 0, 0]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    let rose = events.iter().any(|e| {
        matches!(
            e,
            BattleEvent::StatRose {
                by_player: false,
                stat: ChangedStat::Defense,
                new_stage,
                ..
            } if *new_stage == StatStage::new(1).unwrap()
        )
    });
    assert!(
        rose,
        "Harden must have raised the enemy's Defense to +1 before it fainted: {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, BattleEvent::Fainted { by_player: false })),
        "the enemy must faint to Tackle: {events:?}"
    );
    assert_eq!(battle.enemy().stages(), StatStages::default());
    assert_eq!(battle.enemy().volatiles(), Volatiles::default());
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
}

/// Deoxys (410) reads Emerald's Speed Forme base stats outside link battles
/// (`GetDeoxysStat`, `pokemon.c:2698-2712`, read via `GetMonData`,
/// `pokemon.c:3660-3684`).
#[test]
fn deoxys_speed_forme_attack_and_defense_drive_both_directions_of_damage() {
    let dex = Dex::new();
    let deoxys = max_iv_mon(&dex, 410, 50, vec![MoveId::TACKLE]);
    let jolteon = max_iv_mon(&dex, 135, 60, vec![MoveId::TACKLE]);
    let mut rng = SequenceRng::new([
        0, // battle start
        0, 0, // turn number, enemy pick
        0, 1, 0, 0, // Deoxys's Tackle (no crit)
        0, 1, 0, 0, // Jolteon's Tackle (no crit)
    ]);
    let mut battle = Battle::new(dex, deoxys, jolteon, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    let damage_by = |by_player: bool| {
        events
            .iter()
            .find_map(|event| match event {
                BattleEvent::Hit {
                    by_player: who,
                    damage,
                    ..
                } if *who == by_player => Some(*damage),
                _ => None,
            })
            .expect("both Tackles land")
    };
    // Speed Forme Attack 115 against Jolteon's Defense 95 deals 20 (Normal
    // Forme Attack 170 would deal 29); Jolteon's Attack 101 against Speed
    // Forme Defense 110 deals 18 (Normal Forme Defense 70 would deal 28).
    assert_eq!(battle.player().stats().attack, 115);
    assert_eq!(battle.player().stats().defense, 110);
    assert_eq!(damage_by(true), 20);
    assert_eq!(damage_by(false), 18);
}

#[test]
fn deoxys_speed_forme_speed_outruns_a_target_the_normal_forme_would_lose_to() {
    let dex = Dex::new();
    // Level-50 Deoxys: Speed Forme 200, Normal Forme 170. Level-60 Jolteon
    // sits between at 179, so only the corrected Speed moves Deoxys first.
    let deoxys = max_iv_mon(&dex, 410, 50, vec![MoveId::TACKLE]);
    let jolteon = max_iv_mon(&dex, 135, 60, vec![MoveId::TACKLE]);
    assert_eq!(deoxys.stats().speed, 200);
    assert_eq!(jolteon.stats().speed, 179);
    let mut rng = SequenceRng::new(vec![0; 64]);
    let mut battle = Battle::new(dex, deoxys, jolteon, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(
        events[0],
        BattleEvent::UsedMove {
            by_player: true,
            move_id: MoveId::TACKLE,
        },
        "Deoxys announces first: {events:?}"
    );
    assert!(
        matches!(
            events.get(1),
            Some(BattleEvent::Hit {
                by_player: true,
                ..
            })
        ),
        "Deoxys moves first: {events:?}"
    );
}

/// EVs earned in one battle reach Deoxys's Speed Forme stats at the next
/// battle's start, the way upstream's battle-start copy re-reads the party
/// member through `GetMonData` (`battle_controller_player.c:1641`) and so
/// re-runs `GetDeoxysStat` (`pokemon.c:2707-2711`).
#[test]
fn deoxys_speed_forme_stats_pick_up_earned_evs_at_the_next_battle() {
    let dex = Dex::new();
    let mut deoxys = max_iv_mon(&dex, 410, 50, vec![MoveId::TACKLE]);
    assert_eq!(deoxys.stats().attack, 115);
    // Four Attack EVs cross one `EV / 4` step without a level-up; the
    // earning battle's stats stay as they were.
    deoxys.gain_evs(assets::EvYield {
        hp: 0,
        attack: 4,
        defense: 0,
        speed: 0,
        sp_attack: 0,
        sp_defense: 0,
    });
    assert_eq!(deoxys.stats().attack, 115);

    let jolteon = max_iv_mon(&dex, 135, 60, vec![MoveId::TACKLE]);
    let mut rng = SequenceRng::new(vec![0; 64]);
    let battle = Battle::new(dex, deoxys, jolteon, false, &mut rng).unwrap();
    // ((95*2 + 31 + 4/4) * 50) / 100 + 5.
    assert_eq!(battle.player().stats().attack, 116);
}

/// Upstream's opponent copy reads through `GetMonData` too
/// (`battle_controller_opponent.c:599`-`:606`), and no enemy-side refresh
/// runs at [`Battle::new`], so the adopted battler must already be in Speed
/// Forme.
#[test]
fn deoxys_enemy_with_only_an_adopted_cache_battles_in_speed_forme() {
    let dex = Dex::new();
    let fresh = max_iv_mon(&dex, 410, 50, vec![MoveId::TACKLE]);
    let cache = fresh.cached_stats();
    let enemy = fresh.with_cached_stats(cache, cache.max_hp);
    let jolteon = max_iv_mon(&dex, 135, 60, vec![MoveId::TACKLE]);
    let mut rng = SequenceRng::new([0]);
    let battle = Battle::new(dex, jolteon, enemy, false, &mut rng).unwrap();

    let live = battle.enemy().stats();
    assert_eq!(
        (live.attack, live.defense, live.speed),
        (115, 110, 200),
        "Speed Forme"
    );
    assert_eq!((live.sp_attack, live.sp_defense), (115, 110));
    assert_eq!(battle.enemy().cached_stats(), cache);
    rng.assert_exhausted();
}
