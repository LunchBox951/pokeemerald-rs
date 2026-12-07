//! Minimize and the doubled-damage branch of the four
//! `EFFECT_FLINCH_MINIMIZE_HIT` moves, driven through complete turns with
//! exact scripted RNG.
//!
//! `BattleScript_EffectMinimize` (`pokeemerald/data/battle_scripts_1.s:1476`
//! -`:1480`) latches `STATUS3_MINIMIZED` (`Cmd_setminimize`,
//! `src/battle_script_commands.c:9047`-`:9053`, only for an obeying action)
//! and raises Evasion one stage through the shared tail (`:491`-`:505`).
//! `BattleScript_EffectStomp` (`:1898`-`:1901`) sets the script's calculated
//! damage multiplier to two against a minimized target; `Cmd_damagecalc`
//! applies it after `CalculateBaseDamage`'s final `+ 2` and the critical
//! multiplier, before STAB, the type chart and the damage roll
//! (`src/battle_script_commands.c:1290`-`:1303`, `:1354`-`:1386`).
//!
//! Every fixture is a level-5 Bulbasaur (Attack 11, Sp. Attack 13, Speed 11)
//! against a level-5 Squirtle (Defense 13, Sp. Defense 12, Speed 10), both
//! max-IV, zero-EV, neutral-nature, so the player acts first. The expected
//! damage figures below are worked by hand from the upstream formula
//! (level factor `2 * 5 / 5 + 2 = 4`), not computed by the engine.

use crate::common::{max_iv_mon, SequenceRng};
use assets::MoveId;
use battle::{
    Battle, BattleEvent, BattlePokemon, ChangedStat, Dex, LoafMessage, PlayerAction,
    PlayerObedience, StatStage,
};

const MINIMIZE: MoveId = MoveId::MINIMIZE;
const SPLASH: MoveId = MoveId::SPLASH;
const TACKLE: MoveId = MoveId::TACKLE;
const HEADBUTT: MoveId = MoveId::HEADBUTT;
const STOMP: MoveId = MoveId::STOMP;
const NEEDLE_ARM: MoveId = MoveId::NEEDLE_ARM;
const ASTONISH: MoveId = MoveId::ASTONISH;
const EXTRASENSORY: MoveId = MoveId::EXTRASENSORY;

const BULBASAUR: u16 = 1;
const SQUIRTLE: u16 = 7;
const GASTLY: u16 = 92;
const ZIGZAGOON: u16 = 288;

/// The enemy's HP: large enough that no case below is clamped.
const TARGET_HP: u32 = 100;
const PLAYER_ID: u32 = 0x1111_2222;
const OTHER_ID: u32 = 0x3333_4444;
const PLAYER_NAME: [u8; 8] = [0xBB, 0xCD, 0xC2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

fn evasion(stage: i8) -> StatStage {
    StatStage::new(stage).unwrap()
}

fn start(player: BattlePokemon, enemy: BattlePokemon, draws: &[u16]) -> (Battle, SequenceRng) {
    let mut rng = SequenceRng::new(draws.iter().copied());
    let battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    (battle, rng)
}

fn use_slot(battle: &mut Battle, rng: &mut SequenceRng, slot: usize) -> Vec<BattleEvent> {
    battle.take_turn(PlayerAction::UseMove(slot), rng).unwrap()
}

fn used_move(events: &[BattleEvent], by_player: bool, move_id: MoveId) -> bool {
    events
        .iter()
        .any(|event| *event == BattleEvent::UsedMove { by_player, move_id })
}

fn stat_events(events: &[BattleEvent]) -> Vec<&BattleEvent> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                BattleEvent::StatRose { .. } | BattleEvent::StatWontGoHigher { .. }
            )
        })
        .collect()
}

fn minimizer(side_is_player: bool) -> (BattlePokemon, BattlePokemon) {
    let dex = Dex::new();
    let user = max_iv_mon(&dex, BULBASAUR, 5, vec![MINIMIZE]);
    let other = max_iv_mon(&dex, SQUIRTLE, 5, vec![SPLASH]);
    if side_is_player {
        (user, other)
    } else {
        (other, user)
    }
}

#[test]
fn minimize_latches_the_flag_and_raises_evasion_with_no_move_draws() {
    let (player, enemy) = minimizer(true);
    // Construction, turn refresh, enemy selection; neither move draws.
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0]);

    let events = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert_eq!(
        stat_events(&events),
        vec![&BattleEvent::StatRose {
            by_player: true,
            move_id: MINIMIZE,
            stat: ChangedStat::Evasion,
            new_stage: evasion(1),
            magnitude: 1,
        }]
    );
    assert!(
        battle.player().volatiles().minimized,
        "the flag survives turn cleanup"
    );
    assert_eq!(battle.player().stages().evasion, evasion(1));
    assert_eq!(battle.player().moves()[0].pp, 19);
    assert!(!battle.enemy().volatiles().minimized);
    assert_eq!(battle.enemy().stages().evasion, StatStage::NEUTRAL);
}

#[test]
fn an_enemy_minimize_latches_the_enemy_not_the_player() {
    let (player, enemy) = minimizer(false);
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0]);

    let events = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert!(events.contains(&BattleEvent::StatRose {
        by_player: false,
        move_id: MINIMIZE,
        stat: ChangedStat::Evasion,
        new_stage: evasion(1),
        magnitude: 1,
    }));
    assert!(battle.enemy().volatiles().minimized);
    assert_eq!(battle.enemy().stages().evasion, evasion(1));
    assert_eq!(battle.enemy().moves()[0].pp, 19);
    assert!(!battle.player().volatiles().minimized);
    assert_eq!(battle.player().stages().evasion, StatStage::NEUTRAL);
}

#[test]
fn repeating_minimize_keeps_the_flag_and_stacks_evasion() {
    let (player, enemy) = minimizer(true);
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0, 0, 0]);

    use_slot(&mut battle, &mut rng, 0);
    let second = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert!(second.contains(&BattleEvent::StatRose {
        by_player: true,
        move_id: MINIMIZE,
        stat: ChangedStat::Evasion,
        new_stage: evasion(2),
        magnitude: 1,
    }));
    assert!(battle.player().volatiles().minimized);
    assert_eq!(battle.player().stages().evasion, evasion(2));
    assert_eq!(battle.player().moves()[0].pp, 18);
}

#[test]
fn minimize_at_plus_six_evasion_still_latches_and_reports_the_cap() {
    let (mut player, enemy) = minimizer(true);
    player.stages_mut().evasion = StatStage::MAX;
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0]);

    let events = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert_eq!(
        stat_events(&events),
        vec![&BattleEvent::StatWontGoHigher {
            by_player: true,
            move_id: MINIMIZE,
            stat: ChangedStat::Evasion,
        }]
    );
    assert!(battle.player().volatiles().minimized);
    assert_eq!(battle.player().stages().evasion, StatStage::MAX);
    assert_eq!(battle.player().moves()[0].pp, 19);
}

#[test]
fn a_flinched_minimize_spends_no_pp_and_latches_nothing() {
    let (mut player, enemy) = minimizer(true);
    player.volatiles_mut().set_flinched();
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0]);

    let events = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert_eq!(
        events[0],
        BattleEvent::Flinched {
            by_player: true,
            move_id: MINIMIZE,
        }
    );
    assert!(!used_move(&events, true, MINIMIZE), "{events:?}");
    assert!(stat_events(&events).is_empty(), "{events:?}");
    assert_eq!(battle.player().moves()[0].pp, 20);
    assert!(!battle.player().volatiles().minimized);
    assert_eq!(battle.player().stages().evasion, StatStage::NEUTRAL);
}

#[test]
fn a_sleeping_minimize_user_spends_no_pp_and_latches_nothing() {
    let (mut player, enemy) = minimizer(true);
    player.set_status1(battle::Status1::Asleep { turns: 2 });
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0]);

    let events = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert!(!used_move(&events, true, MINIMIZE), "{events:?}");
    assert!(stat_events(&events).is_empty(), "{events:?}");
    assert_eq!(battle.player().moves()[0].pp, 20);
    assert!(!battle.player().volatiles().minimized);
    assert_eq!(battle.player().stages().evasion, StatStage::NEUTRAL);
}

fn traded_gastly_minimize() -> (BattlePokemon, BattlePokemon) {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, 20, vec![MINIMIZE]).with_original_trainer_id(OTHER_ID);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![SPLASH]);
    (player, enemy)
}

fn no_badges() -> PlayerObedience {
    PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [false; 4])
}

#[test]
fn a_disobedient_minimize_spends_no_pp_and_latches_nothing() {
    let (player, enemy) = traded_gastly_minimize();
    // Three setup draws, then the obedience gate's four loafing draws.
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0, 255, 255, 255, 1]);
    battle = battle.with_player_obedience(no_badges());

    let events = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert_eq!(
        events[0],
        BattleEvent::Disobeyed {
            message: LoafMessage::WontObey,
        }
    );
    assert!(stat_events(&events).is_empty(), "{events:?}");
    assert_eq!(battle.player().moves()[0].pp, 20);
    assert!(!battle.player().volatiles().minimized);
    assert_eq!(battle.player().stages().evasion, StatStage::NEUTRAL);
}

#[test]
fn an_obedient_traded_minimize_latches_after_its_single_gate_draw() {
    let (player, enemy) = traded_gastly_minimize();
    let (mut battle, mut rng) = start(player, enemy, &[0, 0, 0, 0]);
    battle = battle.with_player_obedience(no_badges());

    let events = use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert!(events.contains(&BattleEvent::StatRose {
        by_player: true,
        move_id: MINIMIZE,
        stat: ChangedStat::Evasion,
        new_stage: evasion(1),
        magnitude: 1,
    }));
    assert_eq!(battle.player().moves()[0].pp, 19);
    assert!(battle.player().volatiles().minimized);
}

/// One wrapper move and the hand-worked damage figures at the best roll and
/// the worst (85%) roll, with a critical hit, plain and against a minimized
/// target. `doubled_power` is what doubling base power instead would give at
/// the best roll.
struct Case {
    move_id: MoveId,
    /// The move's secondary-effect chance, the residue just under which the
    /// flinch lands.
    chance: u16,
    plain: u32,
    minimized: u32,
    doubled_power: u32,
    plain_worst: u32,
    minimized_worst: u32,
    plain_crit: u32,
    minimized_crit: u32,
}

const CASES: [Case; 4] = [
    // Stomp: 4 * 65 * 11 / 13 / 50 + 2 = 6.
    Case {
        move_id: STOMP,
        chance: 30,
        plain: 6,
        minimized: 12,
        doubled_power: 10,
        plain_worst: 5,
        minimized_worst: 10,
        plain_crit: 12,
        minimized_crit: 24,
    },
    // Needle Arm: Grass STAB, 2x against Water: 7 * 3 / 2 = 10, * 2 = 20.
    Case {
        move_id: NEEDLE_ARM,
        chance: 30,
        plain: 20,
        minimized: 42,
        doubled_power: 36,
        plain_worst: 17,
        minimized_worst: 35,
        plain_crit: 42,
        minimized_crit: 84,
    },
    // Astonish: Ghost, physical in generation III, base 4.
    Case {
        move_id: ASTONISH,
        chance: 30,
        plain: 4,
        minimized: 8,
        doubled_power: 6,
        plain_worst: 3,
        minimized_worst: 6,
        plain_crit: 8,
        minimized_crit: 16,
    },
    // Extrasensory: Psychic, special, 10% chance, base 8.
    Case {
        move_id: EXTRASENSORY,
        chance: 10,
        plain: 8,
        minimized: 16,
        doubled_power: 15,
        plain_worst: 6,
        minimized_worst: 13,
        plain_crit: 16,
        minimized_crit: 32,
    },
];

/// Accuracy, critical and variance draws that hit, do not crit and roll the
/// best variance; the accuracy residue 74 lands against +1 Evasion's 75%.
const HIT_NO_CRIT_BEST: [u16; 3] = [74, 1, 0];

fn target() -> BattlePokemon {
    target_with(vec![SPLASH])
}

fn target_with(moves: Vec<MoveId>) -> BattlePokemon {
    let dex = Dex::new();
    let squirtle = max_iv_mon(&dex, SQUIRTLE, 5, moves);
    let stats = squirtle.stats();
    squirtle.with_cached_stats(
        battle::Stats {
            max_hp: u32::from(TARGET_HP),
            ..stats
        },
        TARGET_HP,
    )
}

fn attacker(move_id: MoveId) -> BattlePokemon {
    max_iv_mon(&Dex::new(), BULBASAUR, 5, vec![move_id])
}

/// Runs one wrapper hit against a Squirtle with +1 Evasion, minimized or not,
/// and reports the events, the target's HP and the draws spent.
fn wrapper_turn(
    move_id: MoveId,
    minimized: bool,
    variance: u16,
    crit: u16,
    chance_draw: u16,
) -> (Battle, Vec<BattleEvent>, SequenceRng) {
    let mut enemy = target();
    enemy.stages_mut().evasion = evasion(1);
    if minimized {
        enemy.volatiles_mut().set_minimized();
    }
    let draws = [0, 0, 0, HIT_NO_CRIT_BEST[0], crit, variance, chance_draw];
    let (mut battle, mut rng) = start(attacker(move_id), enemy, &draws);
    let events = use_slot(&mut battle, &mut rng, 0);
    (battle, events, rng)
}

fn assert_damage(
    case: &Case,
    minimized: bool,
    variance: u16,
    crit: u16,
    expected: u32,
    expect_crit: bool,
) {
    let (battle, events, rng) = wrapper_turn(case.move_id, minimized, variance, crit, case.chance);
    let label = format!(
        "{:?} minimized={minimized} variance={variance} crit={crit}",
        case.move_id
    );
    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::Hit {
            by_player: true,
            move_id: case.move_id,
            damage: expected,
            is_critical: expect_crit,
        }),
        "{label}: {events:?}"
    );
    assert_eq!(battle.enemy().current_hp(), TARGET_HP - expected, "{label}");
    assert_eq!(
        battle.enemy().volatiles().minimized,
        minimized,
        "{label}: cleanup keeps the flag"
    );
}

#[test]
fn the_multiplier_doubles_damage_for_every_wrapper_move_and_only_when_minimized() {
    for case in &CASES {
        assert_damage(case, false, 0, 1, case.plain, false);
        assert_damage(case, true, 0, 1, case.minimized, false);
        assert_ne!(
            case.minimized, case.doubled_power,
            "{:?}: the literal must separate a doubled multiplier from doubled power",
            case.move_id
        );
    }
}

#[test]
fn the_multiplier_lands_before_the_damage_roll() {
    for case in &CASES {
        assert_damage(case, false, 15, 1, case.plain_worst, false);
        assert_damage(case, true, 15, 1, case.minimized_worst, false);
    }
}

#[test]
fn the_multiplier_stacks_with_the_critical_multiplier() {
    for case in &CASES {
        assert_damage(case, false, 0, 0, case.plain_crit, true);
        assert_damage(case, true, 0, 0, case.minimized_crit, true);
    }
}

#[test]
fn minimized_and_plain_targets_spend_identical_draw_sequences_and_flinch_thresholds() {
    for case in &CASES {
        for minimized in [false, true] {
            // Just under the chance flinches the slower target; at it, no.
            let (battle, events, rng) =
                wrapper_turn(case.move_id, minimized, 0, 1, case.chance - 1);
            rng.assert_exhausted();
            assert!(
                events.contains(&BattleEvent::Flinched {
                    by_player: false,
                    move_id: SPLASH,
                }),
                "{:?} minimized={minimized}: {events:?}",
                case.move_id
            );
            assert_eq!(battle.enemy().moves()[0].pp, 40);
            assert!(!battle.enemy().volatiles().flinched);
            assert_eq!(battle.enemy().volatiles().minimized, minimized);

            let (battle, events, rng) = wrapper_turn(case.move_id, minimized, 0, 1, case.chance);
            rng.assert_exhausted();
            assert!(
                used_move(&events, false, SPLASH),
                "{:?} minimized={minimized}: {events:?}",
                case.move_id
            );
            assert_eq!(battle.enemy().moves()[0].pp, 39);
        }
    }
}

#[test]
fn a_minimized_target_is_not_auto_hit() {
    for case in &CASES {
        for minimized in [false, true] {
            let mut enemy = target();
            enemy.stages_mut().evasion = evasion(1);
            if minimized {
                enemy.volatiles_mut().set_minimized();
            }
            // +1 Evasion makes 100 accuracy 75; residue 75 is 76 and misses,
            // after which no critical, variance or chance draw follows.
            let (mut battle, mut rng) = start(attacker(case.move_id), enemy, &[0, 0, 0, 75]);
            let starting_pp = battle.player().moves()[0].pp;
            let events = use_slot(&mut battle, &mut rng, 0);
            rng.assert_exhausted();
            assert!(
                events.contains(&BattleEvent::Missed {
                    by_player: true,
                    move_id: case.move_id,
                }),
                "{:?} minimized={minimized}: {events:?}",
                case.move_id
            );
            assert_eq!(battle.enemy().current_hp(), TARGET_HP);
            assert_eq!(
                battle.player().moves()[0].pp,
                starting_pp - 1,
                "a miss still spends PP"
            );
            assert!(used_move(&events, false, SPLASH), "{events:?}");
        }
    }
}

#[test]
fn ordinary_hits_and_other_flinch_moves_ignore_the_minimized_flag() {
    for (move_id, plain) in [(TACKLE, 4), (HEADBUTT, 6)] {
        for minimized in [false, true] {
            let mut enemy = target();
            if minimized {
                enemy.volatiles_mut().set_minimized();
            }
            // Accuracy, no critical, best variance, discarded/flinch chance.
            let (mut battle, mut rng) = start(attacker(move_id), enemy, &[0, 0, 0, 0, 1, 0, 99]);
            let events = use_slot(&mut battle, &mut rng, 0);
            assert!(
                events.contains(&BattleEvent::Hit {
                    by_player: true,
                    move_id,
                    damage: plain,
                    is_critical: false,
                }),
                "{move_id:?} minimized={minimized}: {events:?}"
            );
        }
    }
}

#[test]
fn a_minimized_type_immune_target_still_takes_nothing() {
    let dex = Dex::new();
    for (move_id, species) in [(ASTONISH, 19u16), (EXTRASENSORY, 197u16)] {
        // Rattata is Normal (immune to Ghost); Umbreon is Dark (immune to
        // Psychic).
        let mut enemy = max_iv_mon(&dex, species, 5, vec![SPLASH]);
        enemy.volatiles_mut().set_minimized();
        let hp = enemy.current_hp();
        let (mut battle, mut rng) = start(attacker(move_id), enemy, &[0, 0, 0, 0, 1, 0, 0]);
        let events = use_slot(&mut battle, &mut rng, 0);
        assert!(
            events.contains(&BattleEvent::NoEffect {
                by_player: true,
                move_id,
            }),
            "{move_id:?}: {events:?}"
        );
        assert_eq!(battle.enemy().current_hp(), hp);
    }
}

/// Real turns: the enemy Minimizes, then the player's wrapper move hits the
/// now-minimized foe, through admission, dispatch, the persistent latch and the
/// hit. Turn one: the player Splashes and the enemy draws slot 0 (Minimize).
/// Turn two: the enemy's selection draw picks slot 1 (Splash).
#[test]
fn a_real_minimize_turn_then_a_wrapper_hit_deals_the_doubled_damage() {
    for case in &CASES {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, BULBASAUR, 5, vec![SPLASH, case.move_id]);
        let enemy = target_with(vec![MINIMIZE, SPLASH]);
        let draws = [
            // Construction, turn refresh, enemy selection (Minimize).
            0,
            0,
            0,
            // Turn refresh, enemy selection (Splash).
            0,
            1,
            // Accuracy against +1 Evasion, no critical, best roll, flinch
            // chance one past the threshold.
            74,
            1,
            0,
            case.chance,
        ];
        let (mut battle, mut rng) = start(player, enemy, &draws);

        use_slot(&mut battle, &mut rng, 0);
        assert!(battle.enemy().volatiles().minimized, "{:?}", case.move_id);
        assert_eq!(battle.enemy().stages().evasion, evasion(1));
        assert_eq!(battle.enemy().moves()[0].pp, 19);

        let events = use_slot(&mut battle, &mut rng, 1);

        rng.assert_exhausted();
        assert!(
            events.contains(&BattleEvent::Hit {
                by_player: true,
                move_id: case.move_id,
                damage: case.minimized,
                is_critical: false,
            }),
            "{:?}: {events:?}",
            case.move_id
        );
        assert_eq!(battle.enemy().current_hp(), TARGET_HP - case.minimized);
        assert!(battle.enemy().volatiles().minimized);
    }
}

#[test]
fn a_lethal_wrapper_hit_clears_the_targets_minimized_flag() {
    let mut enemy = target();
    enemy.volatiles_mut().set_minimized();
    let one_hp = enemy.current_hp() - 1;
    enemy.apply_damage(one_hp);
    let (mut battle, mut rng) = start(attacker(STOMP), enemy, &[0, 0, 0, 0, 1, 0, 99]);

    use_slot(&mut battle, &mut rng, 0);

    rng.assert_exhausted();
    assert_eq!(battle.enemy().current_hp(), 0);
    assert!(!battle.enemy().volatiles().minimized);
}
