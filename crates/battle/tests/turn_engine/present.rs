//! Present through real turns: `BattleScript_EffectPresent`
//! (`pokeemerald/data/battle_scripts_1.s:1664`-`:1670`) with
//! `Cmd_presentdamagecalculation` (`src/battle_script_commands.c:8613`-
//! `:8649`) and the heal script `BattleScript_PresentHealTarget`
//! (`data/battle_scripts_1.s:2032`-`:2040`).
//!
//! After the accuracy check, one `Random() & 0xFF` picks the branch: below 102
//! a power of 40, below 178 a power of 80, below 204 a power of 120, and
//! otherwise a heal of a quarter of the target's maximum HP. Every script is
//! exact: [`SequenceRng`] panics on an extra draw and `assert_exhausted` fails
//! on a missing one.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1};

const PRESENT: MoveId = MoveId::PRESENT;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const GASTLY: u16 = SpeciesId::GASTLY.0;
const SHEDINJA: u16 = SpeciesId::SHEDINJA.0;

/// The constructor's turn-number seed, then a public turn's seed draw and the
/// wild enemy's one-slot move choice.
const SETUP: [u16; 3] = [0, 0, 0];
/// Present's accuracy is 90: `roll % 100 + 1` must not exceed it.
const ACCURACY_HITS: u16 = 89;
const ACCURACY_MISSES: u16 = 90;
const NO_CRIT: u16 = 1;
const CRIT: u16 = 0;
const MAX_VARIANCE: u16 = 0;
const MIN_VARIANCE: u16 = 15;
/// Any value: the discarded effect-chance draw.
const CHANCE: u16 = 99;

/// Rattata level 50 deals 23, 45 and 67 before STAB at powers 40, 80 and 120
/// to a level 50 Zigzagoon (Attack 76 against Defense 61); STAB makes it 34,
/// 67 and 100.
const DAMAGE_AT_40: u32 = 34;
const DAMAGE_AT_80: u32 = 67;
const DAMAGE_AT_120: u32 = 100;
/// A level 50 Zigzagoon's maximum HP and its quarter.
const ZIGZAGOON_HP: u32 = 113;
const ZIGZAGOON_QUARTER: u32 = 28;

fn rattata(dex: &Dex, level: u8, moves: Vec<MoveId>) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, level, moves)
}

fn target(dex: &Dex, species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(dex, species, level, vec![SPLASH])
}

fn at_hp(mut mon: BattlePokemon, current_hp: u32) -> BattlePokemon {
    mon.apply_damage(mon.current_hp() - current_hp);
    mon
}

struct Run {
    battle: Battle,
    events: Vec<BattleEvent>,
}

/// Runs one turn in which the player's slot 0 is used, asserting the exact
/// draw script.
fn run(player: BattlePokemon, enemy: BattlePokemon, draws: &[u16]) -> Run {
    let mut rng = SequenceRng::new(draws.iter().copied());
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Run { battle, events }
}

/// A level 40 Rattata, slower than every target whose landed-move record a
/// test reads: the target's own Splash must come first, or it would record
/// over the result.
fn slow_rattata(dex: &Dex) -> BattlePokemon {
    rattata(dex, 40, vec![PRESENT])
}

/// The events from the player's announcement on, after any earlier Splash.
fn from_present(events: &[BattleEvent]) -> &[BattleEvent] {
    let start = events
        .iter()
        .position(|event| *event == used(true, PRESENT))
        .unwrap_or_else(|| panic!("no Present in {events:?}"));
    &events[start..]
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn hit(damage: u32, is_critical: bool) -> BattleEvent {
    BattleEvent::Hit {
        by_player: true,
        move_id: PRESENT,
        damage,
        is_critical,
    }
}

fn healed(by_player: bool, amount: u32) -> BattleEvent {
    BattleEvent::TargetRegainedHealth {
        by_player,
        move_id: PRESENT,
        healed: amount,
    }
}

fn already_full(by_player: bool) -> BattleEvent {
    BattleEvent::TargetHpAlreadyFull {
        by_player,
        move_id: PRESENT,
    }
}

fn effectiveness_events(events: &[BattleEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, BattleEvent::TypeEffectiveness { .. }))
        .count()
}

/// A landed damaging branch: accuracy, the branch roll, critical, variance and
/// the discarded effect-chance draw.
fn damaging_draws(branch_roll: u16) -> Vec<u16> {
    script(&[
        &SETUP,
        &[ACCURACY_HITS, branch_roll, NO_CRIT, MAX_VARIANCE, CHANCE],
    ])
}

#[test]
fn the_fixture_target_has_the_hp_the_quarters_assume() {
    let dex = Dex::new();
    assert_eq!(target(&dex, ZIGZAGOON, 50).stats().max_hp, ZIGZAGOON_HP);
    assert_eq!(ZIGZAGOON_HP / 4, ZIGZAGOON_QUARTER);
}

#[test]
fn each_side_of_each_damage_threshold_selects_its_power() {
    let dex = Dex::new();
    for (branch_roll, damage) in [
        (0, DAMAGE_AT_40),
        (101, DAMAGE_AT_40),
        (102, DAMAGE_AT_80),
        (177, DAMAGE_AT_80),
        (178, DAMAGE_AT_120),
        (203, DAMAGE_AT_120),
    ] {
        let run = run(
            rattata(&dex, 50, vec![PRESENT]),
            target(&dex, ZIGZAGOON, 50),
            &damaging_draws(branch_roll),
        );

        assert_eq!(run.events[0], used(true, PRESENT), "roll {branch_roll}");
        assert_eq!(run.events[1], hit(damage, false), "roll {branch_roll}");
        assert_eq!(
            run.battle.enemy().current_hp(),
            ZIGZAGOON_HP - damage,
            "roll {branch_roll}"
        );
        assert_eq!(run.battle.player().moves()[0].pp, 14, "roll {branch_roll}");
    }
}

#[test]
fn only_the_low_byte_of_the_roll_picks_the_branch() {
    let dex = Dex::new();
    for (branch_roll, damage) in [
        (0x100, DAMAGE_AT_40),
        (0x0165, DAMAGE_AT_40),
        (0xFF66, DAMAGE_AT_80),
        (0xABCB, DAMAGE_AT_120),
    ] {
        let run = run(
            rattata(&dex, 50, vec![PRESENT]),
            target(&dex, ZIGZAGOON, 50),
            &damaging_draws(branch_roll),
        );

        assert_eq!(run.events[1], hit(damage, false), "roll {branch_roll:#x}");
    }
}

#[test]
fn a_damage_branch_keeps_the_critical_then_variance_then_chance_order() {
    let dex = Dex::new();
    // A critical doubles the 23 before STAB (46, then 69) and the minimum
    // variance roll takes 85 percent of it.
    let run = run(
        rattata(&dex, 50, vec![PRESENT]),
        target(&dex, ZIGZAGOON, 50),
        &script(&[&SETUP, &[ACCURACY_HITS, 0, CRIT, MIN_VARIANCE, CHANCE]]),
    );

    assert_eq!(run.events[1], hit(58, true));
    assert_eq!(run.battle.enemy().current_hp(), ZIGZAGOON_HP - 58);
}

#[test]
fn a_damage_branch_reports_effectiveness_after_the_hit() {
    let dex = Dex::new();
    // Normal into Rock and Steel is not very effective.
    let run = run(
        rattata(&dex, 50, vec![PRESENT]),
        target(&dex, SpeciesId::GEODUDE.0, 50),
        &damaging_draws(0),
    );

    assert!(matches!(run.events[1], BattleEvent::Hit { .. }));
    assert!(matches!(
        run.events[2],
        BattleEvent::TypeEffectiveness { .. }
    ));
}

#[test]
fn a_miss_spends_no_branch_draw() {
    let dex = Dex::new();
    let run = run(
        slow_rattata(&dex),
        target(&dex, ZIGZAGOON, 50),
        &script(&[&SETUP, &[ACCURACY_MISSES]]),
    );

    assert_eq!(
        from_present(&run.events)[..2],
        [
            used(true, PRESENT),
            BattleEvent::Missed {
                by_player: true,
                move_id: PRESENT
            }
        ]
    );
    assert_eq!(run.battle.enemy().current_hp(), ZIGZAGOON_HP);
    assert_eq!(run.battle.player().moves()[0].pp, 14);
    assert_eq!(
        run.battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Unavailable
    );
}

#[test]
fn the_accuracy_threshold_is_ninety() {
    let dex = Dex::new();
    for (accuracy_roll, lands) in [(ACCURACY_HITS, true), (ACCURACY_MISSES, false)] {
        let mut draws = script(&[&SETUP, &[accuracy_roll]]);
        if lands {
            draws.extend([0, NO_CRIT, MAX_VARIANCE, CHANCE]);
        }
        let run = run(
            rattata(&dex, 50, vec![PRESENT]),
            target(&dex, ZIGZAGOON, 50),
            &draws,
        );

        assert_eq!(
            matches!(run.events[1], BattleEvent::Hit { .. }),
            lands,
            "roll {accuracy_roll}"
        );
    }
}

#[test]
fn both_sides_of_the_heal_threshold_pick_damage_or_the_heal() {
    let dex = Dex::new();
    let hurt = |hp| at_hp(target(&dex, ZIGZAGOON, 50), hp);

    let last_damage = run(
        rattata(&dex, 50, vec![PRESENT]),
        hurt(60),
        &damaging_draws(203),
    );
    assert!(matches!(last_damage.events[1], BattleEvent::Hit { .. }));

    for branch_roll in [204, 255, 256 + 204, 0xFFFF] {
        let heal = run(
            rattata(&dex, 50, vec![PRESENT]),
            hurt(60),
            &script(&[&SETUP, &[ACCURACY_HITS, branch_roll]]),
        );

        assert_eq!(heal.events[0], used(true, PRESENT), "roll {branch_roll}");
        assert_eq!(
            heal.events[1],
            healed(true, ZIGZAGOON_QUARTER),
            "roll {branch_roll}"
        );
        assert_eq!(heal.battle.enemy().current_hp(), 60 + ZIGZAGOON_QUARTER);
    }
}

#[test]
fn the_heal_draws_no_damage_stage_rng_and_reports_no_hit() {
    let dex = Dex::new();
    let run = run(
        slow_rattata(&dex),
        at_hp(target(&dex, ZIGZAGOON, 50), 1),
        &script(&[&SETUP, &[ACCURACY_HITS, 204]]),
    );

    assert_eq!(
        from_present(&run.events)[..2],
        [used(true, PRESENT), healed(true, 28)]
    );
    assert!(
        !run.events.iter().any(|event| matches!(
            event,
            BattleEvent::Hit { .. } | BattleEvent::NoEffect { .. }
        )),
        "{:?}",
        run.events
    );
    assert_eq!(effectiveness_events(&run.events), 0);
    assert_eq!(run.battle.enemy().current_hp(), 29);
    assert_eq!(run.battle.player().moves()[0].pp, 14);
    assert_eq!(
        run.battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Move(PRESENT)
    );
    assert_eq!(
        run.battle.battler_state(BattlerSide::Enemy).last_hitter(),
        Some(BattlerSide::Player)
    );
}

#[test]
fn the_heal_is_capped_by_the_hp_the_target_is_missing() {
    let dex = Dex::new();
    for (missing, gained) in [(1, 1), (27, 27), (28, 28), (29, 28), (60, 28)] {
        let run = run(
            rattata(&dex, 50, vec![PRESENT]),
            at_hp(target(&dex, ZIGZAGOON, 50), ZIGZAGOON_HP - missing),
            &script(&[&SETUP, &[ACCURACY_HITS, 204]]),
        );

        assert_eq!(run.events[1], healed(true, gained), "missing {missing}");
        assert_eq!(
            run.battle.enemy().current_hp(),
            (ZIGZAGOON_HP - missing + gained),
            "missing {missing}"
        );
    }
}

#[test]
fn a_target_at_full_hp_reports_the_distinct_full_result() {
    let dex = Dex::new();
    let run = run(
        slow_rattata(&dex),
        target(&dex, ZIGZAGOON, 50),
        &script(&[&SETUP, &[ACCURACY_HITS, 204]]),
    );

    assert_eq!(
        from_present(&run.events)[..2],
        [used(true, PRESENT), already_full(true)]
    );
    assert_eq!(run.battle.enemy().current_hp(), ZIGZAGOON_HP);
    assert_eq!(run.battle.player().moves()[0].pp, 14, "PP is spent");
    assert_eq!(
        run.battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Move(PRESENT)
    );
}

#[test]
fn the_heal_leaves_the_targets_status_alone() {
    let dex = Dex::new();
    let mut burned = at_hp(target(&dex, ZIGZAGOON, 50), 50);
    burned.set_status1(Status1::Burned);
    let run = run(
        rattata(&dex, 50, vec![PRESENT]),
        burned,
        &script(&[&SETUP, &[ACCURACY_HITS, 204]]),
    );

    assert_eq!(run.events[1], healed(true, 28));
    assert_eq!(run.battle.enemy().status1(), Status1::Burned);
}

#[test]
fn the_enemys_present_heals_the_player() {
    let dex = Dex::new();
    // The player's level 5 Splash is slower than the level 50 enemy, whose
    // move choice draws once before the actions.
    let player = at_hp(target(&dex, ZIGZAGOON, 5), 3);
    let enemy = rattata(&dex, 50, vec![PRESENT]);
    let mut rng = SequenceRng::new(script(&[&SETUP, &[ACCURACY_HITS, 204]]));
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();

    assert_eq!(events[..2], [used(false, PRESENT), healed(false, 5)]);
    assert_eq!(battle.player().current_hp(), 8);
    assert_eq!(battle.enemy().moves()[0].pp, 14);
}

#[test]
fn a_ghost_target_is_healed_through_its_immunity() {
    let dex = Dex::new();
    let ghost = || at_hp(target(&dex, GASTLY, 50), 10);
    let run = run(
        slow_rattata(&dex),
        ghost(),
        &script(&[&SETUP, &[ACCURACY_HITS, 204]]),
    );

    let quarter = ghost().stats().max_hp / 4;
    assert_eq!(
        from_present(&run.events)[..2],
        [used(true, PRESENT), healed(true, quarter)]
    );
    assert_eq!(run.battle.enemy().current_hp(), 10 + quarter);
    assert_eq!(
        run.battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Move(PRESENT),
        "the heal clears the immunity's no-effect result"
    );
}

#[test]
fn a_full_ghost_target_keeps_the_immunity_result() {
    let dex = Dex::new();
    let run = run(
        slow_rattata(&dex),
        target(&dex, GASTLY, 50),
        &script(&[&SETUP, &[ACCURACY_HITS, 204]]),
    );

    assert_eq!(
        from_present(&run.events)[..2],
        [used(true, PRESENT), already_full(true)]
    );
    assert_eq!(
        run.battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Unavailable,
        "the full-HP script leaves the type check's no-effect flag set"
    );
}

#[test]
fn a_ghost_target_takes_a_damage_branch_as_an_immunity_after_every_draw() {
    let dex = Dex::new();
    let run = run(
        rattata(&dex, 60, vec![PRESENT]),
        target(&dex, GASTLY, 50),
        &damaging_draws(0),
    );

    assert_eq!(
        run.events[..2],
        [
            used(true, PRESENT),
            BattleEvent::NoEffect {
                by_player: true,
                move_id: PRESENT
            }
        ]
    );
}

#[test]
fn a_wonder_guard_target_at_full_hp_keeps_the_blocked_result() {
    let dex = Dex::new();
    let run = run(
        slow_rattata(&dex),
        target(&dex, SHEDINJA, 70),
        &script(&[&SETUP, &[ACCURACY_HITS, 204]]),
    );

    assert_eq!(
        from_present(&run.events)[..2],
        [used(true, PRESENT), already_full(true)]
    );
    assert_eq!(
        run.battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Unavailable
    );
}
