//! Each `CancelMultiTurnMoves` caller clears the counter; a status that only
//! keeps the battler from acting does not.

use super::*;
use assets::{AbilityId, SpeciesId};
use battle::{BattleOutcome, Status1};

const FULL_PARALYSIS: u16 = 0;
const PARALYSIS_AVOIDED: u16 = 1;
/// `Random() & 1` odd lets a confused battler through, even self-hits.
const CONFUSION_LETS_MOVE_THROUGH: u16 = 1;
const CONFUSION_SELF_HIT: u16 = 0;
const SELF_HIT_VARIANCE: u16 = 0;
const SPORE_TRIGGERS: u16 = 0;
const SPORE_SELECTS_SLEEP: u16 = 1;
const SLEEP_FIVE_TURNS: u16 = 3;

/// A next landed attempt after a clear starts again at the base power.
fn assert_restarts_at_base_power(battle: &mut Battle, rng: &mut SequenceRng) {
    let events = take(battle, PlayerAction::UseMove(0), rng);
    assert_eq!(player_hit_damage(&events), expected_damage(battle, 10));
    assert_eq!(player_counter(battle), 1);
}

#[test]
fn full_paralysis_clears_the_counter_before_pp_or_any_move_draw() {
    let mut player = attacker(&[FURY_CUTTER, SPLASH]);
    player.set_status1(Status1::Paralysed);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &[PARALYSIS_AVOIDED],
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &[FULL_PARALYSIS],
        &WILD_TURN_OVERHEAD,
        &[PARALYSIS_AVOIDED],
        &LANDED,
    ]));
    let mut battle = wild_battle(player, target(WAILORD, &[SPLASH]), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 1);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(events.contains(&BattleEvent::FullyParalyzed {
        by_player: true,
        move_id: FURY_CUTTER,
    }));
    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 1);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 1);
    rng.assert_exhausted();
}

#[test]
fn a_confusion_self_hit_clears_the_counter_without_the_moves_draws() {
    let mut player = attacker(&[FURY_CUTTER, SPLASH]);
    player.volatiles_mut().set_confusion(5);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &[CONFUSION_LETS_MOVE_THROUGH],
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &[CONFUSION_SELF_HIT, SELF_HIT_VARIANCE],
        &WILD_TURN_OVERHEAD,
        &[CONFUSION_LETS_MOVE_THROUGH],
        &LANDED,
    ]));
    let mut battle = wild_battle(player, target(WAILORD, &[SPLASH]), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 1);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        events.iter().any(|event| matches!(
            event,
            BattleEvent::ConfusionSelfHit {
                by_player: true,
                ..
            }
        )),
        "{events:?}"
    );
    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 1);
    assert_restarts_at_base_power(&mut battle, &mut rng);
    rng.assert_exhausted();
}

#[test]
fn a_truant_loafing_turn_clears_the_counter_without_pp_or_draws() {
    let dex = Dex::new();
    let holder = max_iv_mon(
        &dex,
        SpeciesId::SLAKOTH.0,
        ATTACKER_LEVEL,
        vec![FURY_CUTTER, SPLASH],
    );
    assert_eq!(holder.ability(), AbilityId::TRUANT);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &WILD_TURN_OVERHEAD,
        &LANDED,
    ]));
    let mut battle = wild_battle(holder, target(WAILORD, &[SPLASH]), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 1);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(events.contains(&BattleEvent::LoafingAround {
        by_player: true,
        move_id: FURY_CUTTER,
    }));
    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 1);
    assert_restarts_at_base_power(&mut battle, &mut rng);
    rng.assert_exhausted();
}

fn effect_spore_battle(player: BattlePokemon, rng: &mut SequenceRng) -> (Battle, Vec<BattleEvent>) {
    let holder = target(SHROOMISH, &[SPLASH]);
    assert_eq!(holder.ability(), AbilityId::EFFECT_SPORE);
    let mut battle = wild_battle(player, holder, rng);
    let events = take(&mut battle, PlayerAction::UseMove(0), rng);
    (battle, events)
}

#[test]
fn sleep_accepted_by_effect_spore_clears_the_counter_the_hit_just_advanced() {
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &[SPORE_TRIGGERS, SPORE_SELECTS_SLEEP, SLEEP_FIVE_TURNS],
    ]));

    let (battle, events) = effect_spore_battle(attacker(&[FURY_CUTTER, SPLASH]), &mut rng);

    assert!(
        events
            .iter()
            .any(|event| matches!(event, BattleEvent::AsleepByEffectSpore { .. })),
        "{events:?}"
    );
    assert!(has_hit(&events, true));
    assert!(battle.player().status1().is_asleep());
    assert_eq!(player_counter(&battle), 0);
    rng.assert_exhausted();
}

#[test]
fn sleep_effect_spore_cannot_inflict_leaves_the_counter_alone() {
    let mut player = attacker(&[FURY_CUTTER, SPLASH]);
    player.set_status1(Status1::Poisoned);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &[SPORE_TRIGGERS, SPORE_SELECTS_SLEEP],
    ]));

    let (battle, _events) = effect_spore_battle(player, &mut rng);

    assert_eq!(battle.player().status1(), Status1::Poisoned);
    assert_eq!(player_counter(&battle), 1);
    rng.assert_exhausted();
}

/// Marks `mon` drowsy with one end-of-turn tick left, so this turn's
/// `ENDTURN_YAWN` (`src/battle_util.c:1753`-`:1771`) expires it.
fn drowsy_one_tick_from_sleep(mon: &mut BattlePokemon) {
    mon.volatiles_mut().set_yawn();
    assert!(!mon.volatiles_mut().tick_yawn());
    assert_eq!(mon.volatiles().yawn_turns, 1);
}

#[test]
fn sleep_landed_by_yawn_expiry_clears_the_counter() {
    let mut player = attacker(&[FURY_CUTTER, SPLASH]);
    drowsy_one_tick_from_sleep(&mut player);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &LANDED,
        &[SLEEP_FIVE_TURNS],
    ]));
    let mut battle = wild_battle(player, target(WAILORD, &[SPLASH]), &mut rng);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        events.contains(&BattleEvent::FellAsleepFromYawn { by_player: true }),
        "{events:?}"
    );
    assert_eq!(player_counter(&battle), 0);
    rng.assert_exhausted();
}

#[test]
fn a_yawn_expiry_that_cannot_land_sleep_leaves_the_counter_alone() {
    let mut player = attacker(&[FURY_CUTTER, SPLASH]);
    player.set_status1(Status1::Poisoned);
    drowsy_one_tick_from_sleep(&mut player);
    let mut rng = SequenceRng::new(turn_script(&[&CONSTRUCTION, &WILD_TURN_OVERHEAD, &LANDED]));
    let mut battle = wild_battle(player, target(WAILORD, &[SPLASH]), &mut rng);

    take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert_eq!(battle.player().status1(), Status1::Poisoned);
    assert_eq!(player_counter(&battle), 1);
    rng.assert_exhausted();
}

#[test]
fn love_immobilization_clears_the_counter() {
    const LOVE_LETS_MOVE_THROUGH: u16 = 1;
    const LOVE_IMMOBILIZES: u16 = 0;
    let mut player = attacker(&[FURY_CUTTER, SPLASH]);
    player.volatiles_mut().set_infatuated_by(BattlerSide::Enemy);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &[LOVE_LETS_MOVE_THROUGH],
        &LANDED,
        &WILD_TURN_OVERHEAD,
        &[LOVE_IMMOBILIZES],
        &WILD_TURN_OVERHEAD,
        &[LOVE_LETS_MOVE_THROUGH],
        &LANDED,
    ]));
    let mut battle = wild_battle(player, target(WAILORD, &[SPLASH]), &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(player_counter(&battle), 1);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        events.contains(&BattleEvent::ImmobilizedByLove {
            by_player: true,
            move_id: FURY_CUTTER,
        }),
        "{events:?}"
    );
    assert_eq!(player_counter(&battle), 0);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 1);
    assert_restarts_at_base_power(&mut battle, &mut rng);
    rng.assert_exhausted();
}

/// `CANCELER_FLINCH` calls `CancelMultiTurnMoves` before its script
/// (`src/battle_util.c:2115`).
#[test]
fn a_flinch_clears_the_flinched_battlers_counter() {
    const HEADBUTT: MoveId = MoveId::HEADBUTT;
    const MAKUHITA: u16 = 335;
    const NO_FLINCH: u16 = 30;
    const FLINCHES: u16 = 29;
    // Level 9 survives both Headbutts and is still slower than the player.
    let enemy = max_iv_mon(&Dex::new(), MAKUHITA, 9, vec![FURY_CUTTER]);
    let mut rng = SequenceRng::new(turn_script(&[
        &CONSTRUCTION,
        &WILD_TURN_OVERHEAD,
        &[0, NO_CRIT, 0, NO_FLINCH],
        &LANDED,
        // The flinching Headbutt lands first; the enemy's action is cancelled.
        &WILD_TURN_OVERHEAD,
        &[0, NO_CRIT, 0, FLINCHES],
    ]));
    let player = max_iv_mon(&Dex::new(), RATTATA, 5, vec![HEADBUTT]);
    let mut battle = wild_battle(player, enemy, &mut rng);
    take(&mut battle, PlayerAction::UseMove(0), &mut rng);
    assert_eq!(enemy_counter(&battle), 1);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(
        events.contains(&BattleEvent::Flinched {
            by_player: false,
            move_id: FURY_CUTTER,
        }),
        "{events:?}"
    );
    assert_eq!(enemy_counter(&battle), 0);
    assert_eq!(battle.enemy().moves()[0].pp, FURY_CUTTER_PP - 1);
    rng.assert_exhausted();
}

#[test]
fn an_attacker_that_faints_to_rough_skin_keeps_no_counter() {
    let mut player = attacker(&[FURY_CUTTER, SPLASH]);
    player.apply_damage(player.current_hp() - 1);
    let holder = target(SHARPEDO, &[SPLASH]);
    assert_eq!(holder.ability(), AbilityId::ROUGH_SKIN);
    let mut rng = SequenceRng::new(turn_script(&[&CONSTRUCTION, &WILD_TURN_OVERHEAD, &LANDED]));
    let mut battle = wild_battle(player, holder, &mut rng);

    let events = take(&mut battle, PlayerAction::UseMove(0), &mut rng);

    assert!(events.contains(&BattleEvent::Fainted { by_player: true }));
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerLost));
    assert_eq!(player_counter(&battle), 0);
    rng.assert_exhausted();
}
