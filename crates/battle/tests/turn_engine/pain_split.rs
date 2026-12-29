//! Pain Split (`EFFECT_PAIN_SPLIT`, `BattleScript_EffectPainSplit`,
//! `pokeemerald/data/battle_scripts_1.s:1239`-`:1255`) with
//! `Cmd_painsplitdmgcalc` (`src/battle_script_commands.c:8049`-`:8071`).
//!
//! The accuracy operand makes the script draw nothing, and it has no critical,
//! variance or effect-chance roll, so every script below holds only the turn's
//! own setup draws and, for a paralysed user, the shared canceller's. [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, StatStage};
use battle::{BattleError, Status1, TurnError};

const PAIN_SPLIT: MoveId = MoveId::PAIN_SPLIT;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const GASTLY: u16 = SpeciesId::GASTLY.0;
const PIKACHU: u16 = SpeciesId::PIKACHU.0;
const CARVANHA: u16 = SpeciesId::CARVANHA.0;
const KECLEON: u16 = SpeciesId::KECLEON.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;
const SHEDINJA: u16 = SpeciesId::SHEDINJA.0;

/// Battle construction, turn start and the wild enemy's one-slot selection.
const SETUP: [u16; 3] = [0, 0, 0];
/// A `Random() % 4` or `% 2` value that lets the canceller through.
const PASS: u16 = 1;
/// A value that makes paralysis fire.
const FIRE: u16 = 0;

/// A mon holding `moves` with its HP set exactly: `max_hp` replaces the
/// computed maximum and `hp` becomes the current value.
fn mon(species: u16, level: u8, moves: Vec<MoveId>, hp: u32, max_hp: u32) -> BattlePokemon {
    let base = max_iv_mon(&Dex::new(), species, level, moves);
    let mut stats = base.stats();
    stats.max_hp = max_hp;
    base.with_cached_stats(stats, hp)
}

/// A level 50 Rattata that outspeeds every level 5 target below, even
/// paralysed, so the target acts after it and no order draw is budgeted.
fn user(hp: u32, max_hp: u32) -> BattlePokemon {
    mon(RATTATA, 50, vec![PAIN_SPLIT], hp, max_hp)
}

fn target(species: u16, hp: u32, max_hp: u32) -> BattlePokemon {
    mon(species, 5, vec![SPLASH], hp, max_hp)
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    rng: SequenceRng,
    user_pp_before: u8,
}

fn turn_with(
    user_is_player: bool,
    user: BattlePokemon,
    target: BattlePokemon,
    draws: &[&[u16]],
) -> Turn {
    let user_pp_before = user.moves()[0].pp;
    let (player, enemy) = if user_is_player {
        (user, target)
    } else {
        (target, user)
    };
    let mut rng = SequenceRng::new(script(draws));
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    Turn {
        battle,
        events,
        rng,
        user_pp_before,
    }
}

fn turn(user_is_player: bool, user: BattlePokemon, target: BattlePokemon) -> Turn {
    let turn = turn_with(user_is_player, user, target, &[&SETUP]);
    turn.rng.assert_exhausted();
    turn
}

impl Turn {
    fn user(&self, user_is_player: bool) -> &BattlePokemon {
        if user_is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn target(&self, user_is_player: bool) -> &BattlePokemon {
        self.user(!user_is_player)
    }

    fn hp_events(&self) -> Vec<&BattleEvent> {
        self.events
            .iter()
            .filter(|event| matches!(event, BattleEvent::PainSplitHpChanged { .. }))
            .collect()
    }
}

fn used(by_player: bool) -> BattleEvent {
    BattleEvent::UsedMove {
        by_player,
        move_id: PAIN_SPLIT,
    }
}

fn hp_event(
    by_player: bool,
    battler_is_player: bool,
    hp_before: u32,
    hp_after: u32,
) -> BattleEvent {
    BattleEvent::PainSplitHpChanged {
        by_player,
        move_id: PAIN_SPLIT,
        battler_is_player,
        hp_before,
        hp_after,
    }
}

#[test]
fn the_fixture_outspeeds_the_target_even_when_paralysed() {
    let mut paralysed = user(1, 1);
    paralysed.set_status1(Status1::Paralysed);
    let mut rng = SequenceRng::new([0]);
    let battle = Battle::new(
        Dex::new(),
        paralysed,
        target(ZIGZAGOON, 1, 1),
        false,
        &mut rng,
    )
    .unwrap();

    assert!(battle.player().stats().speed / 4 > battle.enemy().stats().speed);
}

#[test]
fn a_gain_for_the_user_and_a_loss_for_the_target_report_in_that_order() {
    for user_is_player in [true, false] {
        let result = turn(user_is_player, user(10, 100), target(ZIGZAGOON, 90, 90));

        assert_eq!(result.events[0], used(user_is_player));
        assert_eq!(
            result.events[1..3],
            [
                hp_event(user_is_player, user_is_player, 10, 50),
                hp_event(user_is_player, !user_is_player, 90, 50),
            ],
            "user_is_player={user_is_player}"
        );
        assert_eq!(result.hp_events().len(), 2);
        assert_eq!(result.user(user_is_player).current_hp(), 50);
        assert_eq!(result.target(user_is_player).current_hp(), 50);
    }
}

#[test]
fn a_loss_for_the_user_and_a_gain_for_the_target_report_in_that_order() {
    for user_is_player in [true, false] {
        let result = turn(user_is_player, user(90, 100), target(ZIGZAGOON, 10, 100));

        assert_eq!(
            result.events[1..3],
            [
                hp_event(user_is_player, user_is_player, 90, 50),
                hp_event(user_is_player, !user_is_player, 10, 50),
            ],
            "user_is_player={user_is_player}"
        );
        assert_eq!(result.user(user_is_player).current_hp(), 50);
        assert_eq!(result.target(user_is_player).current_hp(), 50);
    }
}

#[test]
fn odd_totals_round_down_for_both_directions() {
    for (user_hp, target_hp, shared) in [(10, 91, 50), (91, 10, 50), (1, 2, 1), (2, 1, 1)] {
        let result = turn(true, user(user_hp, 100), target(ZIGZAGOON, target_hp, 100));

        assert_eq!(
            result.user(true).current_hp(),
            shared,
            "{user_hp} {target_hp}"
        );
        assert_eq!(
            result.target(true).current_hp(),
            shared,
            "{user_hp} {target_hp}"
        );
    }
}

#[test]
fn unequal_maxima_cap_each_result_without_passing_the_surplus_on() {
    // (user hp/max, target hp/max, user after, target after)
    let cases = [
        ((10, 20), (90, 100), (20, 50)),
        ((90, 100), (10, 20), (50, 20)),
        ((1, 1), (99, 100), (1, 50)),
        ((99, 100), (1, 1), (50, 1)),
    ];
    for user_is_player in [true, false] {
        for ((user_hp, user_max), (target_hp, target_max), (user_after, target_after)) in cases {
            let result = turn(
                user_is_player,
                user(user_hp, user_max),
                target(ZIGZAGOON, target_hp, target_max),
            );

            assert_eq!(
                result.events[1..3],
                [
                    hp_event(user_is_player, user_is_player, user_hp, user_after),
                    hp_event(user_is_player, !user_is_player, target_hp, target_after),
                ],
                "{user_hp}/{user_max} vs {target_hp}/{target_max}"
            );
            assert_eq!(result.user(user_is_player).current_hp(), user_after);
            assert_eq!(result.target(user_is_player).current_hp(), target_after);
        }
    }
}

#[test]
fn equal_hp_succeeds_with_two_unchanged_reports_and_spends_pp() {
    for (user_hp, target_hp, target_max) in [(40, 40, 90), (20, 20, 20)] {
        let result = turn(
            true,
            user(user_hp, user_hp.max(100)),
            target(ZIGZAGOON, target_hp, target_max),
        );

        assert_eq!(
            result.events[..3],
            [
                used(true),
                hp_event(true, true, user_hp, user_hp),
                hp_event(true, false, target_hp, target_hp),
            ]
        );
        assert!(!result.events[1..3].iter().any(|event| matches!(
            event,
            BattleEvent::ButItFailed { .. }
                | BattleEvent::HpAlreadyFull { .. }
                | BattleEvent::NothingHappened { .. }
        )));
        assert_eq!(result.user(true).moves()[0].pp, result.user_pp_before - 1);
    }
}

#[test]
fn the_landed_move_is_recorded_for_a_successful_split() {
    // The slow user acts after the fast target's Splash, so nothing clears the
    // record Pain Split writes on the target.
    let slow_user = mon(ZIGZAGOON, 5, vec![PAIN_SPLIT], 10, 50);
    let fast_target = mon(RATTATA, 50, vec![SPLASH], 90, 90);
    let result = turn(true, slow_user, fast_target);

    assert_eq!(
        result
            .battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Move(PAIN_SPLIT)
    );
}

#[test]
fn a_ghost_target_does_not_stop_the_exchange() {
    let result = turn(true, user(10, 100), target(GASTLY, 90, 100));

    assert_eq!(
        result.events[1..3],
        [hp_event(true, true, 10, 50), hp_event(true, false, 90, 50)]
    );
    assert!(!result.events.iter().any(|event| matches!(
        event,
        BattleEvent::NoEffect { .. } | BattleEvent::Missed { .. }
    )));
}

#[test]
fn a_shedinja_target_keeps_its_single_hit_point_without_a_wonder_guard_block() {
    let result = turn(true, user(99, 100), target(SHEDINJA, 1, 1));

    assert_eq!(
        result.events[1..3],
        [hp_event(true, true, 99, 50), hp_event(true, false, 1, 1)]
    );
    assert_eq!(result.target(true).current_hp(), 1);
}

#[test]
fn no_accuracy_roll_runs_even_at_the_worst_stages() {
    let mut worst = user(10, 100);
    worst.stages_mut().accuracy = StatStage::MIN;
    let mut evasive = target(ZIGZAGOON, 90, 90);
    evasive.stages_mut().evasion = StatStage::MAX;

    let result = turn(true, worst, evasive);

    assert_eq!(result.user(true).current_hp(), 50);
    assert_eq!(result.target(true).current_hp(), 50);
    assert_eq!(result.rng.draws(), SETUP.len());
}

#[test]
fn contact_abilities_and_color_change_stay_silent() {
    for (species, ability) in [
        (PIKACHU, AbilityId::STATIC),
        (CARVANHA, AbilityId::ROUGH_SKIN),
        (KECLEON, AbilityId::COLOR_CHANGE),
    ] {
        let defender = target(species, 90, 90);
        assert_eq!(defender.ability(), ability);
        let types_before = defender.types();
        let result = turn(true, user(10, 100), defender);

        assert_eq!(result.target(true).current_hp(), 50);
        assert_eq!(result.user(true).current_hp(), 50);
        assert_eq!(result.user(true).status1(), Status1::Healthy);
        assert_eq!(result.target(true).types(), types_before);
        assert!(
            !result.events.iter().any(|event| matches!(
                event,
                BattleEvent::ParalyzedByStatic { .. }
                    | BattleEvent::RoughSkinDamage { .. }
                    | BattleEvent::TypeChanged { .. }
            )),
            "{ability:?}: {:?}",
            result.events
        );
    }
}

#[test]
fn a_pressure_target_doubles_the_pp_cost() {
    let result = turn(true, user(10, 100), target(ZAPDOS, 90, 90));

    assert_eq!(result.user(true).moves()[0].pp, result.user_pp_before - 2);
}

#[test]
fn no_battler_faints_and_the_battle_goes_on() {
    let result = turn(true, user(1, 100), target(ZIGZAGOON, 2, 100));

    assert_eq!(result.user(true).current_hp(), 1);
    assert_eq!(result.target(true).current_hp(), 1);
    assert!(!result.events.iter().any(|event| matches!(
        event,
        BattleEvent::Fainted { .. } | BattleEvent::ExpGained { .. }
    )));
    assert_eq!(result.battle.outcome(), None::<BattleOutcome>);
}

#[test]
fn a_fully_paralysed_user_splits_nothing_and_spends_no_pp() {
    let mut paralysed = user(10, 100);
    paralysed.set_status1(Status1::Paralysed);
    let result = turn_with(
        true,
        paralysed,
        target(ZIGZAGOON, 90, 90),
        &[&SETUP, &[FIRE]],
    );

    result.rng.assert_exhausted();
    assert_eq!(
        result.events[0],
        BattleEvent::FullyParalyzed {
            by_player: true,
            move_id: PAIN_SPLIT
        }
    );
    assert!(result.hp_events().is_empty(), "{:?}", result.events);
    assert_eq!(result.user(true).current_hp(), 10);
    assert_eq!(result.target(true).current_hp(), 90);
    assert_eq!(result.user(true).moves()[0].pp, result.user_pp_before);
}

#[test]
fn a_user_that_passes_paralysis_still_splits_with_the_one_canceller_draw() {
    let mut paralysed = user(10, 100);
    paralysed.set_status1(Status1::Paralysed);
    let result = turn_with(
        true,
        paralysed,
        target(ZIGZAGOON, 90, 90),
        &[&SETUP, &[PASS]],
    );

    result.rng.assert_exhausted();
    assert_eq!(result.hp_events().len(), 2);
    assert_eq!(result.user(true).current_hp(), 50);
}

#[test]
fn a_flinch_cancels_the_split_before_it_spends_pp() {
    let mut flinched = user(10, 100);
    flinched.volatiles_mut().flinched = true;
    let result = turn(true, flinched, target(ZIGZAGOON, 90, 90));

    assert!(result.hp_events().is_empty(), "{:?}", result.events);
    assert_eq!(result.user(true).current_hp(), 10);
    assert_eq!(result.user(true).moves()[0].pp, result.user_pp_before);
}

#[test]
fn substitute_stays_refused_so_pain_split_never_meets_one() {
    let mut rng = SequenceRng::new([0]);
    let player = max_iv_mon(&Dex::new(), RATTATA, 50, vec![MoveId::SUBSTITUTE]);
    let mut battle =
        Battle::new(Dex::new(), player, target(ZIGZAGOON, 5, 5), false, &mut rng).unwrap();

    let result = battle.take_turn(PlayerAction::UseMove(0), &mut rng);

    assert_eq!(
        result,
        Err(TurnError::from(BattleError::NonDamagingMove(
            MoveId::SUBSTITUTE
        )))
    );
    assert_eq!(rng.draws(), 1);
}

/// Pain Split's gain is `average - hp` over the two original `u16` values
/// (`src/battle_script_commands.c:8053`-`:8063`), so the sum
/// `Cmd_datahpupdate` stores is the average and cannot leave the field. A loss
/// is not clamped to the maximum; a gain is.
#[test]
fn above_maximum_saved_hp_shares_without_wrapping() {
    let top = u32::from(u16::MAX);
    // (user hp, target hp, user after, target after), every maximum 105.
    let cases = [
        (top, 1, 32_768, 105),
        (1, top, 105, 32_768),
        (top - 2, top, 105, top - 1),
        (top, top, top, top),
    ];
    for user_is_player in [true, false] {
        for (user_hp, target_hp, user_after, target_after) in cases {
            let result = turn(
                user_is_player,
                user(user_hp, 105),
                target(ZIGZAGOON, target_hp, 105),
            );

            assert_eq!(
                result.events[1..3],
                [
                    hp_event(user_is_player, user_is_player, user_hp, user_after),
                    hp_event(user_is_player, !user_is_player, target_hp, target_after),
                ],
                "{user_hp} vs {target_hp}, player {user_is_player}"
            );
            assert_eq!(result.user(user_is_player).current_hp(), user_after);
            assert_eq!(result.target(user_is_player).current_hp(), target_after);
        }
    }
}
