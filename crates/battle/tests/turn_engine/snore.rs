//! Snore (`EFFECT_SNORE`, `BattleScript_EffectSnore`,
//! `data/battle_scripts_1.s:1257-1273`). `CANCELER_ASLEEP` decrements the
//! user's sleep and lets Snore through (`src/battle_util.c:2029-2053`); the
//! script then reads the sleep that is left. An awake or just-woken user spends
//! PP and fails without a draw. A user still asleep reports it, announces,
//! spends PP and hits, with a flinch prepared for the shared 30% chance step
//! (`Cmd_seteffectwithchance`, `battle_script_commands.c:2908-2930`). The
//! obedience gate ignores a sleeping Snore after its first draw
//! (`src/battle_util.c:3967-3971`).
//!
//! Every fixture is a wild battle whose first turn starts with three draws
//! (construction's turn number, the turn start, the enemy's move selection).

use crate::common::{max_iv_mon, max_iv_mon_with_personality, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction,
    PlayerObedience, StatStage, Status1,
};

const SNORE: MoveId = MoveId::SNORE;
const SPLASH: MoveId = MoveId::SPLASH;
const TACKLE: MoveId = MoveId::TACKLE;

const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
const KANGASKHAN: u16 = SpeciesId::KANGASKHAN.0;
const WURMPLE: u16 = 290;
const ZUBAT: u16 = 41;
const GASTLY: u16 = 92;
const VOLTORB: u16 = 100;
const ABSOL: u16 = SpeciesId::ABSOL.0;
const DUNSPARCE: u16 = 206;
/// `SPECIES_MEW` and `SPECIES_DEOXYS`, the two species whose fateful bit matters.
const MEW: u16 = 151;
const DEOXYS: u16 = 410;

/// Construction's turn number, the turn start and the enemy's move selection.
const SETUP: [u16; 3] = [0, 0, 0];
const ACCURACY_HITS: u16 = 0;
const NO_CRIT: u16 = 1;
const MAX_VARIANCE: u16 = 0;
const FLINCHES: u16 = 29;
const NO_FLINCH: u16 = 30;
/// Accuracy 100 at a -1 stage is a threshold of 75; `75 % 100 + 1` misses.
const MINUS_ONE_STAGE_MISS: u16 = 75;
/// Confusion's coin: an odd residue lets the action proceed, an even one
/// turns it into a self-hit.
const CONFUSION_PROCEEDS: u16 = 1;
const CONFUSION_SELF_HIT: u16 = 0;

const PLAYER_ID: u32 = 0x1111_2222;
const OTHER_ID: u32 = 0x3333_4444;
const PLAYER_NAME: [u8; 8] = [0xBB, 0xCD, 0xC2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

/// Snore's landed-hit draws: accuracy, no critical, variance, flinch chance.
fn hit_draws(chance: u16) -> [u16; 4] {
    [ACCURACY_HITS, NO_CRIT, MAX_VARIANCE, chance]
}

fn asleep(mut mon: BattlePokemon, turns: u8) -> BattlePokemon {
    mon.set_status1(Status1::Asleep { turns });
    mon
}

/// A level-20 Rattata knowing Snore; it outspeeds every level-20 target here.
fn snorer(dex: &Dex, turns: u8) -> BattlePokemon {
    asleep(max_iv_mon(dex, RATTATA, 20, vec![SNORE]), turns)
}

/// A level-30 Snorer, fast enough to act first against Gastly and Voltorb.
fn quick_snorer(dex: &Dex, turns: Option<u8>) -> BattlePokemon {
    let mon = max_iv_mon(dex, RATTATA, 30, vec![SNORE]);
    turns.map_or(mon.clone(), |turns| asleep(mon, turns))
}

fn splasher(dex: &Dex, species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(dex, species, level, vec![SPLASH])
}

struct Run {
    battle: Battle,
    events: Vec<BattleEvent>,
    draws: usize,
}

fn start(
    player: BattlePokemon,
    enemy: BattlePokemon,
    obedience: Option<PlayerObedience>,
    draws: &[u16],
) -> (Battle, SequenceRng) {
    let mut rng = SequenceRng::new(draws.iter().copied());
    let mut battle = Battle::new(Dex::new(), player, enemy, false, None, &mut rng).unwrap();
    if let Some(obedience) = obedience {
        battle = battle.with_player_obedience(obedience);
    }
    (battle, rng)
}

fn run_with(
    player: BattlePokemon,
    enemy: BattlePokemon,
    obedience: Option<PlayerObedience>,
    draws: &[u16],
) -> Run {
    let (mut battle, mut rng) = start(player, enemy, obedience, draws);
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    Run {
        battle,
        events,
        draws: rng.draws(),
    }
}

fn run(player: BattlePokemon, enemy: BattlePokemon, draws: &[u16]) -> Run {
    run_with(player, enemy, None, draws)
}

fn script(groups: &[&[u16]]) -> Vec<u16> {
    groups.concat()
}

fn fast_asleep(by_player: bool) -> BattleEvent {
    BattleEvent::FastAsleep {
        by_player,
        move_id: if by_player { SNORE } else { SPLASH },
    }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn snore_hit(damage: u32) -> BattleEvent {
    BattleEvent::Hit {
        by_player: true,
        move_id: SNORE,
        damage,
        is_critical: false,
    }
}

fn snore_damage(events: &[BattleEvent]) -> u32 {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                by_player: true,
                move_id: SNORE,
                damage,
                ..
            } => Some(*damage),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no Snore hit in {events:?}"))
}

fn flinched(events: &[BattleEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::Flinched {
                by_player: false,
                ..
            }
        )
    })
}

/// The enemy Splash that follows a Snore which did not flinch it. It announces
/// and draws nothing.
fn enemy_acts(events: &[BattleEvent]) -> bool {
    events.contains(&used(false, SPLASH))
}

#[test]
fn a_still_sleeping_user_hits_and_rolls_the_flinch() {
    let dex = Dex::new();
    let target = splasher(&dex, ZIGZAGOON, 20);
    let target_hp = target.stats().max_hp;
    let run = run(
        snorer(&dex, 3),
        target,
        &script(&[&SETUP, &hit_draws(FLINCHES)]),
    );

    let damage = snore_damage(&run.events);
    assert!(damage > 0);
    assert_eq!(
        run.events,
        vec![
            fast_asleep(true),
            used(true, SNORE),
            snore_hit(damage),
            BattleEvent::Flinched {
                by_player: false,
                move_id: SPLASH,
            },
        ]
    );
    assert_eq!(run.draws, 7);
    assert_eq!(
        run.battle.player().status1(),
        Status1::Asleep { turns: 2 },
        "the decrement is the only sleep change"
    );
    assert_eq!(run.battle.player().moves()[0].pp, 14);
    assert_eq!(run.battle.enemy().current_hp(), target_hp - damage);
    assert_eq!(
        run.battle.enemy().moves()[0].pp,
        40,
        "the flinched Splash spends no PP"
    );
}

#[test]
fn the_flinch_chance_is_a_strict_residue_below_thirty() {
    let dex = Dex::new();
    for (roll, flinches) in [
        (FLINCHES, true),
        (129, true),
        (NO_FLINCH, false),
        (130, false),
    ] {
        let run = run(
            snorer(&dex, 3),
            splasher(&dex, ZIGZAGOON, 20),
            &script(&[&SETUP, &hit_draws(roll)]),
        );
        assert_eq!(flinched(&run.events), flinches, "roll {roll}");
        assert_eq!(enemy_acts(&run.events), !flinches, "roll {roll}");
        assert_eq!(run.draws, 7, "roll {roll}");
        assert_eq!(
            run.battle.enemy().moves()[0].pp,
            if flinches { 40 } else { 39 },
            "roll {roll}"
        );
    }
}

#[test]
fn an_awake_user_spends_pp_and_fails_without_any_draw() {
    let dex = Dex::new();
    let target = splasher(&dex, ZIGZAGOON, 20);
    let target_hp = target.stats().max_hp;
    let run = run(
        max_iv_mon(&dex, RATTATA, 20, vec![SNORE]),
        target,
        &script(&[&SETUP]),
    );

    assert_eq!(
        run.events[..2],
        [
            used(true, SNORE),
            BattleEvent::ButItFailed {
                by_player: true,
                move_id: SNORE,
            }
        ]
    );
    assert!(enemy_acts(&run.events), "{:?}", run.events);
    assert!(!flinched(&run.events));
    assert_eq!(run.draws, 3);
    assert_eq!(run.battle.player().moves()[0].pp, 14);
    assert_eq!(run.battle.enemy().current_hp(), target_hp);
}

#[test]
fn a_user_that_wakes_this_action_spends_pp_and_fails() {
    let dex = Dex::new();
    let early_bird = |turns| {
        let mon = asleep(max_iv_mon(&dex, KANGASKHAN, 20, vec![SNORE]), turns);
        assert_eq!(mon.ability(), AbilityId::EARLY_BIRD);
        mon
    };
    for (user, label) in [
        (snorer(&dex, 1), "one turn left"),
        (early_bird(1), "Early Bird, one turn left"),
        (early_bird(2), "Early Bird, two turns left"),
    ] {
        let target = splasher(&dex, ZIGZAGOON, 20);
        let target_hp = target.stats().max_hp;
        let run = run(user, target, &script(&[&SETUP]));
        assert_eq!(
            run.events[..3],
            [
                BattleEvent::WokeUp { by_player: true },
                used(true, SNORE),
                BattleEvent::ButItFailed {
                    by_player: true,
                    move_id: SNORE,
                }
            ],
            "{label}"
        );
        assert_eq!(run.battle.player().status1(), Status1::Healthy, "{label}");
        assert_eq!(run.battle.player().moves()[0].pp, 14, "{label}");
        assert_eq!(run.battle.enemy().current_hp(), target_hp, "{label}");
        assert_eq!(run.draws, 3, "{label}");
    }
}

#[test]
fn early_bird_still_asleep_after_its_double_decrement_snores() {
    let dex = Dex::new();
    let user = asleep(max_iv_mon(&dex, KANGASKHAN, 20, vec![SNORE]), 3);
    assert_eq!(user.ability(), AbilityId::EARLY_BIRD);
    let run = run(
        user,
        splasher(&dex, ZIGZAGOON, 20),
        &script(&[&SETUP, &hit_draws(FLINCHES)]),
    );

    assert_eq!(run.events[0], fast_asleep(true));
    assert_eq!(run.battle.player().status1(), Status1::Asleep { turns: 1 });
    assert_eq!(run.battle.player().moves()[0].pp, 14);
    assert!(flinched(&run.events));
    assert_eq!(run.draws, 7);
}

#[test]
fn a_plain_sleeper_one_turn_above_expiry_still_snores() {
    let dex = Dex::new();
    let run = run(
        snorer(&dex, 2),
        splasher(&dex, ZIGZAGOON, 20),
        &script(&[&SETUP, &hit_draws(NO_FLINCH)]),
    );

    assert_eq!(run.events[0], fast_asleep(true));
    assert_eq!(run.battle.player().status1(), Status1::Asleep { turns: 1 });
}

#[test]
fn confusion_passes_before_the_asleep_report_and_both_counters_tick() {
    let dex = Dex::new();
    let mut user = snorer(&dex, 3);
    user.volatiles_mut().set_confusion(3);
    let run = run(
        user,
        splasher(&dex, ZIGZAGOON, 20),
        &script(&[&SETUP, &[CONFUSION_PROCEEDS], &hit_draws(FLINCHES)]),
    );

    let damage = snore_damage(&run.events);
    assert_eq!(
        run.events,
        vec![
            BattleEvent::Confused { by_player: true },
            fast_asleep(true),
            used(true, SNORE),
            snore_hit(damage),
            BattleEvent::Flinched {
                by_player: false,
                move_id: SPLASH,
            },
        ]
    );
    assert_eq!(run.draws, 8);
    assert_eq!(run.battle.player().status1(), Status1::Asleep { turns: 2 });
    assert_eq!(run.battle.player().volatiles().confusion_turns, 2);
}

#[test]
fn a_confusion_self_hit_cancels_snore_before_the_report_pp_and_accuracy() {
    let dex = Dex::new();
    let mut user = snorer(&dex, 3);
    user.volatiles_mut().set_confusion(3);
    let hp = user.stats().max_hp;
    let run = run(
        user,
        splasher(&dex, ZIGZAGOON, 20),
        &script(&[&SETUP, &[CONFUSION_SELF_HIT, MAX_VARIANCE]]),
    );

    let BattleEvent::ConfusionSelfHit { damage, .. } = run.events[1] else {
        panic!("{:?}", run.events);
    };
    assert_eq!(run.events[0], BattleEvent::Confused { by_player: true });
    assert!(!run.events.contains(&fast_asleep(true)));
    assert!(!run.events.contains(&used(true, SNORE)));
    assert_eq!(run.draws, 5);
    assert_eq!(run.battle.player().current_hp(), hp - damage);
    assert_eq!(run.battle.player().moves()[0].pp, 15);
    assert_eq!(run.battle.player().status1(), Status1::Asleep { turns: 2 });
    assert_eq!(run.battle.player().volatiles().confusion_turns, 2);
}

#[test]
fn a_confusion_that_ends_this_action_draws_no_coin() {
    let dex = Dex::new();
    let mut user = snorer(&dex, 3);
    user.volatiles_mut().set_confusion(1);
    let run = run(
        user,
        splasher(&dex, ZIGZAGOON, 20),
        &script(&[&SETUP, &hit_draws(FLINCHES)]),
    );

    assert_eq!(
        run.events[..3],
        [
            BattleEvent::SnappedOutOfConfusion { by_player: true },
            fast_asleep(true),
            used(true, SNORE),
        ]
    );
    assert_eq!(run.draws, 7);
}

#[test]
fn shield_dust_and_inner_focus_targets_take_the_hit_but_keep_the_chance_draw() {
    let dex = Dex::new();
    for species in [WURMPLE, ZUBAT] {
        let target = splasher(&dex, species, 20);
        let target_hp = target.stats().max_hp;
        let run = run(snorer(&dex, 3), target, &script(&[&SETUP, &hit_draws(0)]));
        assert!(run.battle.enemy().current_hp() < target_hp, "{species}");
        assert!(!flinched(&run.events), "{species}: {:?}", run.events);
        assert!(enemy_acts(&run.events), "{species}: {:?}", run.events);
        assert_eq!(run.draws, 7, "{species}");
        assert_eq!(run.battle.player().moves()[0].pp, 14, "{species}");
    }
}

#[test]
fn a_target_that_already_acted_is_never_flinched_even_on_a_later_turn() {
    let dex = Dex::new();
    let user = asleep(max_iv_mon(&dex, RATTATA, 5, vec![SNORE]), 5);
    let target = splasher(&dex, ZIGZAGOON, 20);
    let (mut battle, mut rng) = start(
        user,
        target,
        None,
        &script(&[&SETUP, &hit_draws(FLINCHES), &[0, 0], &hit_draws(FLINCHES)]),
    );
    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert!(!flinched(&first), "{first:?}");
    assert!(first.contains(&used(false, SPLASH)), "{first:?}");
    assert!(first.iter().any(|e| matches!(
        e,
        BattleEvent::Hit {
            by_player: true,
            ..
        }
    )));

    let second = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert!(!flinched(&second), "{second:?}");
    assert!(second.contains(&used(false, SPLASH)), "{second:?}");
    rng.assert_exhausted();
}

#[test]
fn a_lethal_snore_spends_the_chance_draw_and_the_fainted_target_never_acts() {
    let dex = Dex::new();
    let mut target = splasher(&dex, ZIGZAGOON, 20);
    target.apply_damage(target.stats().max_hp - 1);
    let run = run(
        snorer(&dex, 3),
        target,
        &script(&[&SETUP, &hit_draws(FLINCHES)]),
    );

    assert_eq!(run.draws, 7);
    assert_eq!(run.battle.outcome(), Some(BattleOutcome::PlayerWon));
    assert!(!flinched(&run.events));
    assert!(!enemy_acts(&run.events));
}

#[test]
fn a_sleeping_target_keeps_the_flag_until_it_wakes() {
    let dex = Dex::new();
    for (turns, wakes) in [(3_u8, false), (1, true)] {
        let run = run(
            snorer(&dex, 3),
            asleep(splasher(&dex, ZIGZAGOON, 20), turns),
            &script(&[&SETUP, &hit_draws(FLINCHES)]),
        );
        assert_eq!(
            run.events
                .contains(&BattleEvent::WokeUp { by_player: false }),
            wakes,
            "{:?}",
            run.events
        );
        assert_eq!(flinched(&run.events), wakes, "{:?}", run.events);
        assert_eq!(
            run.events.contains(&fast_asleep(false)),
            !wakes,
            "{:?}",
            run.events
        );
        assert_eq!(run.battle.enemy().moves()[0].pp, 40);
        assert_eq!(run.draws, 7);
    }
}

#[test]
fn a_miss_draws_accuracy_only_and_keeps_the_report_and_pp() {
    let dex = Dex::new();
    let mut user = snorer(&dex, 3);
    user.stages_mut().accuracy = StatStage::new(-1).unwrap();
    let run = run(
        user,
        splasher(&dex, ZIGZAGOON, 20),
        &script(&[&SETUP, &[MINUS_ONE_STAGE_MISS]]),
    );

    assert_eq!(
        run.events[..3],
        [
            fast_asleep(true),
            used(true, SNORE),
            BattleEvent::Missed {
                by_player: true,
                move_id: SNORE,
            }
        ]
    );
    assert!(enemy_acts(&run.events));
    assert_eq!(run.draws, 4);
    assert_eq!(run.battle.player().moves()[0].pp, 14);
}

#[test]
fn a_ghost_target_takes_no_effect_and_sets_no_flinch() {
    let dex = Dex::new();
    let run = run(
        quick_snorer(&dex, Some(3)),
        splasher(&dex, GASTLY, 20),
        &script(&[&SETUP, &hit_draws(FLINCHES)]),
    );

    assert_eq!(
        run.events[..3],
        [
            fast_asleep(true),
            used(true, SNORE),
            BattleEvent::NoEffect {
                by_player: true,
                move_id: SNORE,
            }
        ]
    );
    assert!(!flinched(&run.events));
    assert_eq!(run.draws, 7);
}

#[test]
fn a_sleeping_enemy_snores_through_the_same_pipeline() {
    let dex = Dex::new();
    let user = asleep(max_iv_mon(&dex, RATTATA, 30, vec![SNORE]), 3);
    let target = splasher(&dex, ZIGZAGOON, 20);
    let run = run(target, user, &script(&[&SETUP, &hit_draws(FLINCHES)]));

    let damage = run
        .events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit { damage, .. } => Some(*damage),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        run.events,
        vec![
            BattleEvent::FastAsleep {
                by_player: false,
                move_id: SNORE,
            },
            used(false, SNORE),
            BattleEvent::Hit {
                by_player: false,
                move_id: SNORE,
                damage,
                is_critical: false,
            },
            BattleEvent::Flinched {
                by_player: true,
                move_id: SPLASH,
            },
        ]
    );
    assert_eq!(run.battle.enemy().status1(), Status1::Asleep { turns: 2 });
    assert_eq!(run.battle.enemy().moves()[0].pp, 14);
    assert_eq!(run.draws, 7);
}

fn traded(mut mon: BattlePokemon) -> BattlePokemon {
    mon = mon.with_original_trainer_id(OTHER_ID);
    mon
}

fn no_badges() -> PlayerObedience {
    PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [false; 4])
}

#[test]
fn a_disobedient_sleeping_user_ignores_snore_after_one_draw_and_spends_no_pp() {
    let dex = Dex::new();
    // Faster than the user, so the move-end record is the last write.
    let target = splasher(&dex, ZIGZAGOON, 40);
    let target_hp = target.stats().max_hp;
    let run = run_with(
        traded(snorer(&dex, 3)),
        target,
        Some(no_badges()),
        &script(&[&SETUP, &[255]]),
    );

    assert_eq!(
        run.events,
        vec![
            used(false, SPLASH),
            BattleEvent::NothingHappened {
                by_player: false,
                move_id: SPLASH,
            },
            BattleEvent::IgnoredOrdersWhileAsleep,
        ]
    );
    assert_eq!(run.draws, 4, "the first obedience draw only");
    assert_eq!(run.battle.player().status1(), Status1::Asleep { turns: 2 });
    assert_eq!(run.battle.player().moves()[0].pp, 15);
    assert_eq!(run.battle.enemy().current_hp(), target_hp);
    assert_eq!(
        run.battle.battler_state(BattlerSide::Enemy).last_hitter(),
        Some(BattlerSide::Player)
    );
    assert_eq!(
        run.battle
            .battler_state(BattlerSide::Enemy)
            .last_landed_move(),
        LastLandedMove::Unavailable
    );
}

/// A Mew or Deoxys without the fateful-encounter bit runs the gate with a zero
/// limit and skips the badge exemptions (`src/battle_util.c:3934`-`:3955`), so
/// its first test always fails and the asleep ignore follows after that draw.
#[test]
fn a_sleeping_bitless_mew_ignores_snore_after_one_gate_draw() {
    let dex = Dex::new();
    let all_badges = PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [true; 4]);
    for species in [MEW, DEOXYS] {
        let user = asleep(max_iv_mon(&dex, species, 20, vec![SNORE]), 3)
            .with_original_trainer_id(PLAYER_ID)
            .with_modern_fateful_encounter(false);
        let run = run_with(
            user,
            splasher(&dex, ZIGZAGOON, 5),
            Some(all_badges),
            &script(&[&SETUP, &[0]]),
        );

        assert_eq!(
            run.events[0],
            BattleEvent::IgnoredOrdersWhileAsleep,
            "species {species}: {:?}",
            run.events
        );
        assert!(
            !run.events
                .iter()
                .any(|event| matches!(event, BattleEvent::Disobeyed { .. })),
            "species {species}"
        );
        assert_eq!(run.draws, 4, "species {species}");
        assert_eq!(run.battle.player().moves()[0].pp, 15, "species {species}");
        assert_eq!(
            run.battle.player().status1(),
            Status1::Asleep { turns: 2 },
            "species {species}"
        );
    }
}

#[test]
fn an_obedient_sleeping_user_snores_after_one_draw() {
    let dex = Dex::new();
    let run = run_with(
        traded(snorer(&dex, 3)),
        splasher(&dex, ZIGZAGOON, 20),
        Some(no_badges()),
        &script(&[&SETUP, &[0], &hit_draws(FLINCHES)]),
    );

    assert_eq!(run.events[..2], [fast_asleep(true), used(true, SNORE)]);
    assert_eq!(run.draws, 8);
    assert_eq!(run.battle.player().moves()[0].pp, 14);
}

#[test]
fn confusion_ticks_before_the_ignored_snore_and_a_self_hit_skips_the_gate() {
    let dex = Dex::new();
    let mut proceeds = snorer(&dex, 3);
    proceeds.volatiles_mut().set_confusion(3);
    let run = run_with(
        traded(proceeds),
        splasher(&dex, ZIGZAGOON, 20),
        Some(no_badges()),
        &script(&[&SETUP, &[CONFUSION_PROCEEDS, 255]]),
    );
    assert_eq!(
        run.events[..2],
        [
            BattleEvent::Confused { by_player: true },
            BattleEvent::IgnoredOrdersWhileAsleep
        ]
    );
    assert_eq!(run.draws, 5);

    let mut hurts = snorer(&dex, 3);
    hurts.volatiles_mut().set_confusion(3);
    let run = run_with(
        traded(hurts),
        splasher(&dex, ZIGZAGOON, 20),
        Some(no_badges()),
        &script(&[&SETUP, &[CONFUSION_SELF_HIT, MAX_VARIANCE]]),
    );
    assert!(!run.events.contains(&BattleEvent::IgnoredOrdersWhileAsleep));
    assert_eq!(run.draws, 5);
}

#[test]
fn an_awake_disobedient_user_follows_the_ordinary_branches() {
    let dex = Dex::new();
    let run = run_with(
        traded(max_iv_mon(&dex, RATTATA, 20, vec![SNORE])),
        splasher(&dex, ZIGZAGOON, 20),
        Some(no_badges()),
        &script(&[&SETUP, &[255, 255, 255, 0]]),
    );

    assert!(
        matches!(run.events[0], BattleEvent::Disobeyed { .. }),
        "{:?}",
        run.events
    );
    assert_eq!(run.draws, 7, "three obedience draws and the loaf text");
}

fn soundproof_target(dex: &Dex) -> BattlePokemon {
    let mon = splasher(dex, VOLTORB, 20);
    assert_eq!(mon.ability(), AbilityId::SOUNDPROOF);
    mon
}

#[test]
fn soundproof_blocks_snore_after_the_pp_spend_without_an_asleep_report_or_failure() {
    let dex = Dex::new();
    for user in [quick_snorer(&dex, Some(3)), quick_snorer(&dex, None)] {
        let run = run(user, soundproof_target(&dex), &script(&[&SETUP]));
        assert_eq!(
            run.events[..2],
            [
                used(true, SNORE),
                BattleEvent::SoundproofProtected {
                    by_player: true,
                    move_id: SNORE,
                }
            ]
        );
        assert!(!run.events.contains(&fast_asleep(true)));
        assert_eq!(run.draws, 3);
        assert_eq!(run.battle.player().moves()[0].pp, 14);
    }
}

#[test]
fn soundproof_outranks_obedience_for_a_sleeping_user() {
    let dex = Dex::new();
    let run = run_with(
        traded(quick_snorer(&dex, Some(3))),
        soundproof_target(&dex),
        Some(no_badges()),
        &script(&[&SETUP]),
    );

    assert_eq!(run.events[0], used(true, SNORE));
    assert_eq!(run.draws, 3);
    assert_eq!(run.battle.player().moves()[0].pp, 14);
}

#[test]
fn pressure_doubles_the_pp_cost_on_success_and_on_failure() {
    let dex = Dex::new();
    let pressured = || {
        let mon = splasher(&dex, ABSOL, 20);
        assert_eq!(mon.ability(), AbilityId::PRESSURE);
        mon
    };
    let user = |turns: Option<u8>| quick_snorer(&dex, turns);

    let success = run(
        user(Some(3)),
        pressured(),
        &script(&[&SETUP, &hit_draws(FLINCHES)]),
    );
    assert_eq!(success.battle.player().moves()[0].pp, 13);
    assert_eq!(success.draws, 7);

    let failure = run(user(None), pressured(), &script(&[&SETUP]));
    assert_eq!(failure.battle.player().moves()[0].pp, 13);
    assert_eq!(failure.draws, 3);

    let last_pp = snorer_with_pp(&dex, 3, 1);
    let saturated = run(
        last_pp,
        pressured(),
        &script(&[&SETUP, &hit_draws(FLINCHES)]),
    );
    assert_eq!(saturated.battle.player().moves()[0].pp, 0);
}

fn snorer_with_pp(dex: &Dex, turns: u8, pp: u8) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, 30, vec![SNORE]);
    while mon.moves()[0].pp > pp {
        mon.deduct_pp(0).unwrap();
    }
    asleep(mon, turns)
}

#[test]
fn serene_grace_snore_is_refused_before_any_draw_unless_the_target_blocks_flinches() {
    let dex = Dex::new();
    let serene = |moves| {
        let mon = max_iv_mon(&dex, DUNSPARCE, 20, moves);
        assert_eq!(mon.ability(), AbilityId::SERENE_GRACE);
        mon
    };

    let mut rng = SequenceRng::new([]);
    let refused = Battle::new(
        Dex::new(),
        max_iv_mon(&dex, ZIGZAGOON, 20, vec![TACKLE]),
        serene(vec![SNORE]),
        false,
        None,
        &mut rng,
    )
    .err();
    assert_eq!(
        refused,
        Some(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
    assert_eq!(rng.draws(), 0);

    for species in [WURMPLE, ZUBAT] {
        let mut rng = SequenceRng::new(SETUP);
        let battle = Battle::new(
            Dex::new(),
            splasher(&dex, species, 20),
            serene(vec![SNORE]),
            false,
            None,
            &mut rng,
        );
        assert!(battle.is_ok(), "species {species}");
    }
}

#[test]
fn a_serene_grace_player_snore_is_refused_at_selection_before_any_draw() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, DUNSPARCE, 20, vec![SNORE]);
    assert_eq!(player.ability(), AbilityId::SERENE_GRACE);
    let (mut battle, mut rng) = start(player, splasher(&dex, ZIGZAGOON, 20), None, &SETUP);
    let construction_draws = rng.draws();

    let refused = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect_err("the doubled flinch chance is unmodelled");

    assert_eq!(
        refused.error(),
        BattleError::UnportedAbilityInteraction(AbilityId::SERENE_GRACE)
    );
    assert!(refused.events().is_empty());
    assert_eq!(rng.draws(), construction_draws);
}

#[test]
fn snore_is_not_an_ordinary_hit_and_sleep_talk_stays_refused() {
    let dex = Dex::new();
    assert_eq!(
        battle::hit::ensure_resolvable(&dex, SNORE),
        Err(BattleError::UnsupportedMoveEffect(SNORE))
    );
    assert_eq!(battle::hit::ensure_resolvable(&dex, MoveId::TACKLE), Ok(()));
    let (mut battle, mut rng) = start(
        max_iv_mon_with_personality(&dex, RATTATA, 20, vec![MoveId::SLEEP_TALK], 0),
        splasher(&dex, ZIGZAGOON, 20),
        None,
        &SETUP,
    );
    let refused = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect_err("Sleep Talk has no pipeline");
    assert_eq!(
        refused.error(),
        BattleError::NonDamagingMove(MoveId::SLEEP_TALK)
    );
    assert!(refused.events().is_empty());
}
