//! Psych Up through real turns: `BattleScript_EffectPsychUp`
//! (`pokeemerald/data/battle_scripts_1.s:1790`-`:1799`) with
//! `Cmd_copyfoestats` (`src/battle_script_commands.c:8809`-`:8819`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The script has no accuracy check
//! and the command no failure path, so the only values spent are the turn's
//! own and the shared cancellers'.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::{
    Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, StatStages, Status1,
};

const PSYCH_UP: MoveId = MoveId::PSYCH_UP;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;
const GASTLY: u16 = SpeciesId::GASTLY.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];
/// A `Random() % 4` or `% 2` value that lets the canceller through.
const PASS: u16 = 1;
/// A value that makes paralysis fire.
const FIRE: u16 = 0;

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

fn stage(offset: i8) -> StatStage {
    StatStage::new(offset).unwrap()
}

fn mixed_target() -> StatStages {
    StatStages {
        attack: stage(3),
        defense: stage(-2),
        speed: stage(0),
        sp_attack: stage(6),
        sp_defense: stage(-6),
        accuracy: stage(1),
        evasion: stage(-1),
    }
}

/// A different value in every slot, so a missed stat cannot hide.
fn mixed_user() -> StatStages {
    StatStages {
        attack: stage(-1),
        defense: stage(4),
        speed: stage(2),
        sp_attack: stage(0),
        sp_defense: stage(5),
        accuracy: stage(-3),
        evasion: stage(6),
    }
}

/// A level 50 Rattata that outspeeds the level 5 enemy even while paralysed,
/// so no turn-order draw is budgeted.
fn user(dex: &Dex, stages: StatStages) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, 50, vec![PSYCH_UP]);
    *mon.stages_mut() = stages;
    mon
}

fn slow(dex: &Dex, stages: StatStages) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, ZIGZAGOON, 5, vec![SPLASH]);
    *mon.stages_mut() = stages;
    mon
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    Battle::new(Dex::new(), player, enemy, false, None, rng).unwrap()
}

fn used(by_player: bool) -> BattleEvent {
    BattleEvent::UsedMove {
        by_player,
        move_id: PSYCH_UP,
    }
}

fn copied(by_player: bool) -> BattleEvent {
    BattleEvent::CopiedStatChanges {
        by_player,
        move_id: PSYCH_UP,
    }
}

fn play(battle: &mut Battle, rng: &mut SequenceRng) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(0), rng).unwrap()
}

fn copied_events(events: &[BattleEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, BattleEvent::CopiedStatChanges { .. }))
        .count()
}

fn stat_message_events(events: &[BattleEvent]) -> usize {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                BattleEvent::StatRose { .. }
                    | BattleEvent::StatFell { .. }
                    | BattleEvent::StatWontGoHigher { .. }
                    | BattleEvent::StatWontGoLower { .. }
                    | BattleEvent::UserStatFell { .. }
            )
        })
        .count()
}

#[test]
fn the_fixture_outspeeds_the_enemy_even_when_paralysed() {
    let dex = Dex::new();
    let mut rng = rng_for(&[&C]);
    let mut player = user(&dex, mixed_user());
    player.set_status1(Status1::Paralysed);
    let battle = start(player, slow(&dex, mixed_target()), &mut rng);

    assert!(battle.player().stats().speed / 4 > battle.enemy().stats().speed);
}

#[test]
fn the_player_copies_all_seven_stages_and_the_target_is_unchanged() {
    let dex = Dex::new();
    let player = user(&dex, mixed_user());
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex, mixed_target()), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[..2], [used(true), copied(true)]);
    assert_eq!(copied_events(&events), 1, "{events:?}");
    assert_eq!(stat_message_events(&events), 0, "{events:?}");
    assert_eq!(battle.player().stages(), mixed_target());
    assert_eq!(battle.enemy().stages(), mixed_target());
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn the_enemy_copies_all_seven_stages_and_the_event_names_its_side() {
    let dex = Dex::new();
    let enemy = user(&dex, mixed_user());
    let pp = enemy.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(slow(&dex, mixed_target()), enemy, &mut rng);

    let events = play(&mut battle, &mut rng);

    assert!(events.contains(&used(false)), "{events:?}");
    assert!(events.contains(&copied(false)), "{events:?}");
    assert!(!events.contains(&copied(true)), "{events:?}");
    assert_eq!(copied_events(&events), 1, "{events:?}");
    assert_eq!(stat_message_events(&events), 0, "{events:?}");
    assert_eq!(battle.enemy().stages(), mixed_target());
    assert_eq!(battle.player().stages(), mixed_target());
    assert_eq!(battle.enemy().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn each_stat_copies_alone_so_no_slot_is_skipped_or_crossed() {
    type Slot = fn(&mut StatStages) -> &mut StatStage;
    let slots: [Slot; 7] = [
        |s| &mut s.attack,
        |s| &mut s.defense,
        |s| &mut s.speed,
        |s| &mut s.sp_attack,
        |s| &mut s.sp_defense,
        |s| &mut s.accuracy,
        |s| &mut s.evasion,
    ];
    for (index, slot) in slots.iter().enumerate() {
        for value in [-6, -1, 1, 6] {
            let dex = Dex::new();
            let mut target = StatStages::default();
            *slot(&mut target) = stage(value);
            let mut rng = rng_for(&[&C, &W]);
            let mut battle = start(user(&dex, mixed_user()), slow(&dex, target), &mut rng);

            play(&mut battle, &mut rng);

            assert_eq!(
                battle.player().stages(),
                target,
                "slot {index} value {value}"
            );
            assert_eq!(
                battle.enemy().stages(),
                target,
                "slot {index} value {value}"
            );
            rng.assert_exhausted();
        }
    }
}

#[test]
fn a_neutral_target_resets_the_user_to_neutral() {
    let dex = Dex::new();
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(
        user(&dex, mixed_user()),
        slow(&dex, StatStages::default()),
        &mut rng,
    );

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[..2], [used(true), copied(true)]);
    assert_eq!(battle.player().stages(), StatStages::default());
    assert_eq!(battle.enemy().stages(), StatStages::default());
    rng.assert_exhausted();
}

#[test]
fn equal_stages_still_succeed_and_spend_pp() {
    let dex = Dex::new();
    let player = user(&dex, mixed_target());
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex, mixed_target()), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[..2], [used(true), copied(true)]);
    assert!(!events.contains(&BattleEvent::ButItFailed {
        by_player: true,
        move_id: PSYCH_UP
    }));
    assert_eq!(battle.player().stages(), mixed_target());
    assert_eq!(battle.enemy().stages(), mixed_target());
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn two_all_neutral_battlers_still_succeed_and_spend_pp() {
    for player_uses in [true, false] {
        let dex = Dex::new();
        let (player, enemy) = if player_uses {
            (
                user(&dex, StatStages::default()),
                slow(&dex, StatStages::default()),
            )
        } else {
            (
                slow(&dex, StatStages::default()),
                user(&dex, StatStages::default()),
            )
        };
        let pp = if player_uses {
            player.moves()[0].pp
        } else {
            enemy.moves()[0].pp
        };
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, enemy, &mut rng);

        let events = play(&mut battle, &mut rng);

        assert!(events.contains(&used(player_uses)), "{events:?}");
        assert!(events.contains(&copied(player_uses)), "{events:?}");
        assert_eq!(copied_events(&events), 1, "{events:?}");
        assert_eq!(battle.player().stages(), StatStages::default());
        assert_eq!(battle.enemy().stages(), StatStages::default());
        let spent = if player_uses {
            battle.player().moves()[0].pp
        } else {
            battle.enemy().moves()[0].pp
        };
        assert_eq!(spent, pp - 1, "player_uses={player_uses}");
        rng.assert_exhausted();
    }
}

#[test]
fn a_target_at_the_stage_limits_copies_without_a_cap_message() {
    let dex = Dex::new();
    let target = StatStages {
        attack: StatStage::MAX,
        defense: StatStage::MIN,
        ..StatStages::default()
    };
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(
        user(&dex, StatStages::default()),
        slow(&dex, target),
        &mut rng,
    );

    let events = play(&mut battle, &mut rng);

    assert_eq!(copied_events(&events), 1, "{events:?}");
    assert_eq!(stat_message_events(&events), 0, "{events:?}");
    assert_eq!(battle.player().stages(), target);
    rng.assert_exhausted();
}

#[test]
fn status_focus_energy_confusion_and_hp_stay_unchanged() {
    let dex = Dex::new();
    let mut player = user(&dex, mixed_user());
    player.set_status1(Status1::Paralysed);
    player.volatiles_mut().focus_energy = true;
    player.volatiles_mut().confusion_turns = 3;
    let mut enemy = slow(&dex, mixed_target());
    enemy.set_status1(Status1::Paralysed);
    enemy.volatiles_mut().focus_energy = false;
    let player_before = player.clone();
    let enemy_before = enemy.clone();
    // Confusion's coin, then the user's paralysis check; the enemy's own
    // paralysis check follows when it acts.
    let mut rng = rng_for(&[&C, &W, &[PASS], &[PASS], &[PASS]]);
    let mut battle = start(player, enemy, &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[..3],
        [
            BattleEvent::Confused { by_player: true },
            used(true),
            copied(true)
        ]
    );
    let after = battle.player();
    assert_eq!(after.status1(), Status1::Paralysed);
    assert!(after.volatiles().focus_energy);
    // Only the shared confusion canceller ticked the counter.
    assert_eq!(after.volatiles().confusion_turns, 2);
    assert_eq!(after.current_hp(), player_before.current_hp());
    assert_eq!(after.stages(), mixed_target());

    let target = battle.enemy();
    assert_eq!(target.status1(), Status1::Paralysed);
    assert_eq!(target.volatiles(), enemy_before.volatiles());
    assert_eq!(target.current_hp(), enemy_before.current_hp());
    assert_eq!(target.stages(), mixed_target());
    rng.assert_exhausted();
}

#[test]
fn a_confused_focused_target_keeps_both_and_only_its_own_action_ticks_confusion() {
    let dex = Dex::new();
    let mut enemy = slow(&dex, mixed_target());
    enemy.volatiles_mut().focus_energy = true;
    enemy.volatiles_mut().confusion_turns = 4;
    let hp = enemy.current_hp();
    // The enemy acts second: its own confusion canceller draws one coin.
    let mut rng = rng_for(&[&C, &W, &[PASS]]);
    let mut battle = start(user(&dex, mixed_user()), enemy, &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[..2], [used(true), copied(true)]);
    assert!(battle.enemy().volatiles().focus_energy);
    assert_eq!(battle.enemy().volatiles().confusion_turns, 3);
    assert_eq!(battle.enemy().current_hp(), hp);
    assert_eq!(battle.enemy().stages(), mixed_target());
    assert!(!battle.player().volatiles().focus_energy);
    assert_eq!(battle.player().volatiles().confusion_turns, 0);
    rng.assert_exhausted();
}

#[test]
fn a_ghost_target_does_not_block_the_normal_type_move() {
    let dex = Dex::new();
    let ghost = {
        let mut mon = max_iv_mon(&dex, GASTLY, 5, vec![SPLASH]);
        *mon.stages_mut() = mixed_target();
        mon
    };
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(user(&dex, mixed_user()), ghost, &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(events[..2], [used(true), copied(true)]);
    assert_eq!(battle.player().stages(), mixed_target());
    rng.assert_exhausted();
}

#[test]
fn a_pressure_holder_doubles_the_pp_cost_of_the_selected_target_move() {
    let dex = Dex::new();
    let player = user(&dex, mixed_user());
    let pp = player.moves()[0].pp;
    let mut target = max_iv_mon(&dex, ZAPDOS, 5, vec![SPLASH]);
    *target.stages_mut() = mixed_target();
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, target, &mut rng);

    play(&mut battle, &mut rng);

    assert_eq!(battle.player().stages(), mixed_target());
    assert_eq!(battle.player().moves()[0].pp, pp - 2);
    rng.assert_exhausted();
}

#[test]
fn a_fully_paralysed_user_copies_nothing_and_spends_no_pp() {
    let dex = Dex::new();
    let mut player = user(&dex, mixed_user());
    player.set_status1(Status1::Paralysed);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W, &[FIRE]]);
    let mut battle = start(player, slow(&dex, mixed_target()), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::FullyParalyzed {
            by_player: true,
            move_id: PSYCH_UP
        }
    );
    assert!(!events.contains(&used(true)), "{events:?}");
    assert_eq!(copied_events(&events), 0, "{events:?}");
    assert_eq!(battle.player().stages(), mixed_user());
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}

#[test]
fn a_flinch_cancels_the_move_before_it_copies_or_spends_pp() {
    let dex = Dex::new();
    let mut player = user(&dex, mixed_user());
    player.volatiles_mut().flinched = true;
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, slow(&dex, mixed_target()), &mut rng);

    let events = play(&mut battle, &mut rng);

    assert_eq!(
        events[0],
        BattleEvent::Flinched {
            by_player: true,
            move_id: PSYCH_UP
        }
    );
    assert_eq!(copied_events(&events), 0, "{events:?}");
    assert_eq!(battle.player().stages(), mixed_user());
    assert_eq!(battle.player().moves()[0].pp, pp);
    rng.assert_exhausted();
}
