//! Haze through real turns: `BattleScript_EffectHaze`
//! (`pokeemerald/data/battle_scripts_1.s:562`-`:571`) and
//! `Cmd_normalisebuffs` (`src/battle_script_commands.c:7108`-`:7119`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The script has no accuracy
//! check, so the move spends nothing beyond the turn's own draws.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, StatStages, Status1};

const HAZE: MoveId = MoveId::HAZE;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];
/// An odd confusion coin: the confused battler's move goes through.
const CONFUSION_PASSES: [u16; 1] = [1];

fn rng_for(groups: &[&[u16]]) -> SequenceRng {
    SequenceRng::new(script(groups))
}

/// A level 50 Rattata, which outspeeds every `slow` fixture.
fn fast(dex: &Dex, moves: Vec<MoveId>) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, 50, moves)
}

fn slow(dex: &Dex, moves: Vec<MoveId>) -> BattlePokemon {
    max_iv_mon(dex, ZIGZAGOON, 5, moves)
}

fn start(player: BattlePokemon, enemy: BattlePokemon, rng: &mut SequenceRng) -> Battle {
    assert!(
        player.stats().speed != enemy.stats().speed,
        "equal Speed would add tie draws this script does not budget"
    );
    Battle::new(Dex::new(), player, enemy, false, rng).unwrap()
}

fn stage(offset: i8) -> StatStage {
    StatStage::new(offset).unwrap()
}

/// Seven different non-default stages, covering both signs and both bounds.
fn scrambled(signs: i8) -> StatStages {
    StatStages {
        attack: stage(2 * signs),
        defense: stage(-3 * signs),
        speed: stage(6 * signs),
        sp_attack: stage(-6 * signs),
        sp_defense: stage(signs),
        accuracy: stage(-signs),
        evasion: stage(4 * signs),
    }
}

fn eliminated(by_player: bool) -> BattleEvent {
    BattleEvent::StatChangesEliminated {
        by_player,
        move_id: HAZE,
    }
}

#[test]
fn the_player_s_haze_resets_every_stage_of_both_sides() {
    let dex = Dex::new();
    let mut player = fast(&dex, vec![HAZE]);
    let mut enemy = slow(&dex, vec![SPLASH]);
    *player.stages_mut() = scrambled(1);
    *enemy.stages_mut() = scrambled(-1);
    let pp = player.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, enemy, &mut rng);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(
        events[..2],
        [
            BattleEvent::UsedMove {
                by_player: true,
                move_id: HAZE
            },
            eliminated(true)
        ]
    );
    assert_eq!(battle.player().stages(), StatStages::default());
    assert_eq!(battle.enemy().stages(), StatStages::default());
    assert_eq!(battle.player().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn the_enemy_s_haze_resets_every_stage_of_both_sides() {
    let dex = Dex::new();
    let mut player = slow(&dex, vec![SPLASH]);
    let mut enemy = fast(&dex, vec![HAZE]);
    *player.stages_mut() = scrambled(-1);
    *enemy.stages_mut() = scrambled(1);
    let pp = enemy.moves()[0].pp;
    let mut rng = rng_for(&[&C, &W]);
    let mut battle = start(player, enemy, &mut rng);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert_eq!(
        events[..2],
        [
            BattleEvent::UsedMove {
                by_player: false,
                move_id: HAZE
            },
            eliminated(false)
        ]
    );
    assert_eq!(battle.player().stages(), StatStages::default());
    assert_eq!(battle.enemy().stages(), StatStages::default());
    assert_eq!(battle.enemy().moves()[0].pp, pp - 1);
    rng.assert_exhausted();
}

#[test]
fn haze_with_every_stage_already_default_still_succeeds_and_spends_pp_only() {
    for player_uses_haze in [true, false] {
        let dex = Dex::new();
        let (player, enemy) = if player_uses_haze {
            (fast(&dex, vec![HAZE]), slow(&dex, vec![SPLASH]))
        } else {
            (slow(&dex, vec![SPLASH]), fast(&dex, vec![HAZE]))
        };
        let pp = if player_uses_haze {
            player.moves()[0].pp
        } else {
            enemy.moves()[0].pp
        };
        let mut rng = rng_for(&[&C, &W]);
        let mut battle = start(player, enemy, &mut rng);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert_eq!(events[1], eliminated(player_uses_haze), "{events:?}");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, BattleEvent::ButItFailed { .. })),
            "{events:?}"
        );
        let user = if player_uses_haze {
            battle.player()
        } else {
            battle.enemy()
        };
        assert_eq!(user.moves()[0].pp, pp - 1);
        assert_eq!(battle.player().stages(), StatStages::default());
        assert_eq!(battle.enemy().stages(), StatStages::default());
        rng.assert_exhausted();
    }
}

#[test]
fn haze_leaves_focus_energy_confusion_and_primary_status_alone() {
    for player_uses_haze in [true, false] {
        let dex = Dex::new();
        let (mut player, mut enemy) = if player_uses_haze {
            (fast(&dex, vec![HAZE]), slow(&dex, vec![SPLASH]))
        } else {
            (slow(&dex, vec![SPLASH]), fast(&dex, vec![HAZE]))
        };
        for mon in [&mut player, &mut enemy] {
            mon.volatiles_mut().set_focus_energy();
            mon.volatiles_mut().set_confusion(3);
            *mon.stages_mut() = scrambled(1);
        }
        player.set_status1(Status1::Burned);
        enemy.set_status1(Status1::Poisoned);
        let mut rng = rng_for(&[&C, &W, &CONFUSION_PASSES, &CONFUSION_PASSES]);
        let mut battle = start(player, enemy, &mut rng);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        assert!(
            events.contains(&eliminated(player_uses_haze)),
            "{events:?}"
        );
        for mon in [battle.player(), battle.enemy()] {
            assert!(mon.volatiles().focus_energy);
            assert!(mon.volatiles().confused());
            assert_eq!(mon.stages(), StatStages::default());
        }
        assert_eq!(battle.player().status1(), Status1::Burned);
        assert_eq!(battle.enemy().status1(), Status1::Poisoned);
        rng.assert_exhausted();
    }
}
