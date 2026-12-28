//! Foresight and Odor Sleuth (`BattleScript_EffectForesight`,
//! `data/battle_scripts_1.s:1555`-`:1565`; `Cmd_setforesight`,
//! `src/battle_script_commands.c:8502`-`:8505`) and the target flag's
//! consumers (`Cmd_accuracycheck`, `:1099`-`:1188`; `Cmd_typecalc`,
//! `:1355`-`:1423`; `CheckWonderGuardAndLevitate`, `:1426`-`:1498`), driven
//! through real turns with exact RNG.
//!
//! Every fixture pins stats: level 5, 80 HP, 100 in every other stat, Speed 20
//! for the user and Speed 10 for the target, and the target uses Splash, which
//! draws nothing. The battle start draws one number and each turn draws the
//! turn-start number and the wild enemy's slot selection, so a script is
//! `[0]` followed by `[0, 0, ..move draws]` per turn. `play` asserts the
//! stream is spent. A landing hit draws accuracy, the critical roll (`1` is
//! not critical), the damage variance (`0` keeps 100%) and the trailing
//! effect-chance number.
//!
//! Damage at level 5 with Attack and Defense equal is
//! `(4 * power / 50) + 2` (`CalculateBaseDamage`, `src/pokemon.c:3245`-`:3260`),
//! plus the 1.5 STAB multiplier for a Normal move from the Normal-type user.

use assets::{AbilityId, MoveId, SpeciesId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, Stats};

use crate::common::{max_iv_mon, SequenceRng};

const SPLASH: MoveId = MoveId::SPLASH;
const HP: u32 = 80;
const USER_SPEED: u32 = 20;
const TARGET_SPEED: u32 = 10;
const SPLASH_PP: u8 = 40;
const NOT_CRITICAL: u16 = 1;
const FULL_VARIANCE: u16 = 0;
/// A neutral target and the Normal-type user.
const ZIGZAGOON: SpeciesId = SpeciesId::ZIGZAGOON;
const RATTATA: SpeciesId = SpeciesId::RATTATA;
/// A pure Ghost, Ghost/Poison, Ghost/Dark, Wonder Guard and Levitate holder.
const SHUPPET: SpeciesId = SpeciesId::SHUPPET;
const GASTLY: SpeciesId = SpeciesId::GASTLY;
const SABLEYE: SpeciesId = SpeciesId::SABLEYE;
const SHEDINJA: SpeciesId = SpeciesId::SHEDINJA;

fn fixture(
    dex: &Dex,
    species: SpeciesId,
    moves: Vec<MoveId>,
    speed: u32,
    hp: u32,
) -> BattlePokemon {
    let stats = Stats {
        max_hp: hp,
        attack: 100,
        defense: 100,
        speed,
        sp_attack: 100,
        sp_defense: 100,
    };
    max_iv_mon(dex, species.0, 5, moves).with_cached_stats(stats, hp)
}

/// The user, knowing `moves`; the first is the identifying move.
fn user(dex: &Dex, moves: &[MoveId]) -> BattlePokemon {
    fixture(dex, RATTATA, moves.to_vec(), USER_SPEED, HP)
}

fn target(dex: &Dex, species: SpeciesId) -> BattlePokemon {
    fixture(dex, species, vec![SPLASH], TARGET_SPEED, HP)
}

struct Played {
    battle: Battle,
    turns: Vec<Vec<BattleEvent>>,
}

/// Plays one turn per `(move slot, move draws)` with the user as the player
/// and asserts the stream is spent.
fn play(
    dex: &Dex,
    user: BattlePokemon,
    target: BattlePokemon,
    turns: &[(usize, &[u16])],
) -> Played {
    let mut script = vec![0];
    for (_, draws) in turns {
        script.extend([0, 0]);
        script.extend_from_slice(draws);
    }
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(dex.clone(), user, target, false, None, &mut rng).unwrap();
    let turns = turns
        .iter()
        .map(|&(slot, _)| {
            battle
                .take_turn(PlayerAction::UseMove(slot), &mut rng)
                .unwrap()
        })
        .collect();
    rng.assert_exhausted();
    Played { battle, turns }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn splash_turn(by_player: bool) -> [BattleEvent; 2] {
    [
        used(by_player, SPLASH),
        BattleEvent::NothingHappened {
            by_player,
            move_id: SPLASH,
        },
    ]
}

fn identified(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::Identified { by_player, move_id }
}

fn missed(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::Missed { by_player, move_id }
}

fn hit(move_id: MoveId, damage: u32) -> BattleEvent {
    BattleEvent::Hit {
        by_player: true,
        move_id,
        damage,
        is_critical: false,
    }
}

/// The user's events with the target's Splash turn appended.
fn with_splash(mut events: Vec<BattleEvent>) -> Vec<BattleEvent> {
    events.extend(splash_turn(false));
    events
}

fn stage(offset: i8) -> StatStage {
    StatStage::new(offset).unwrap()
}

/// The hit's draws: accuracy, critical roll, variance, effect chance.
const fn hit_draws(accuracy: u16) -> [u16; 4] {
    [accuracy, NOT_CRITICAL, FULL_VARIANCE, 0]
}

#[test]
fn both_moves_identify_on_a_landed_check_from_either_side() {
    let dex = Dex::new();
    for move_id in [MoveId::FORESIGHT, MoveId::ODOR_SLEUTH] {
        // The player is the user; the highest draw still lands a 100% move.
        let played = play(
            &dex,
            user(&dex, &[move_id]),
            target(&dex, SHUPPET),
            &[(0, &[99])],
        );
        assert_eq!(
            played.turns[0],
            with_splash(vec![used(true, move_id), identified(true, move_id)]),
            "{move_id:?}"
        );
        assert!(played.battle.enemy().volatiles().foresight);
        assert!(!played.battle.player().volatiles().foresight);
        assert_eq!(played.battle.player().moves()[0].pp, 39);
        assert_eq!(played.battle.enemy().moves()[0].pp, SPLASH_PP - 1);
        assert_eq!(played.battle.enemy().current_hp(), HP);
        assert_eq!(played.battle.enemy().stages().evasion, StatStage::NEUTRAL);

        // The opponent is the user; the player's Splash goes second.
        let mut rng = SequenceRng::new([0, 0, 0, 99]);
        let mut battle = Battle::new(
            dex.clone(),
            fixture(&dex, ZIGZAGOON, vec![SPLASH], TARGET_SPEED, HP),
            fixture(&dex, RATTATA, vec![move_id], USER_SPEED, HP),
            false,
            None,
            &mut rng,
        )
        .unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        rng.assert_exhausted();
        let mut expected = vec![used(false, move_id), identified(false, move_id)];
        expected.extend(splash_turn(true));
        assert_eq!(events, expected, "{move_id:?}");
        assert!(battle.player().volatiles().foresight);
        assert!(!battle.enemy().volatiles().foresight);
    }
}

#[test]
fn a_miss_leaves_the_flag_clear_and_still_spends_pp_and_one_draw() {
    let dex = Dex::new();
    let mut evasive = target(&dex, SHUPPET);
    evasive.stages_mut().evasion = stage(1);
    // Evasion +1 is 75/100 of the 100% base: 74 lands, 75 misses
    // (`Random() % 100 + 1 <= threshold`, `:1175`-`:1187`).
    let played = play(
        &dex,
        user(&dex, &[MoveId::FORESIGHT]),
        evasive.clone(),
        &[(0, &[75])],
    );
    assert_eq!(
        played.turns[0],
        with_splash(vec![
            used(true, MoveId::FORESIGHT),
            missed(true, MoveId::FORESIGHT)
        ])
    );
    assert!(!played.battle.enemy().volatiles().foresight);
    assert_eq!(played.battle.player().moves()[0].pp, 39);

    let played = play(
        &dex,
        user(&dex, &[MoveId::FORESIGHT]),
        evasive,
        &[(0, &[74])],
    );
    assert_eq!(
        played.turns[0],
        with_splash(vec![
            used(true, MoveId::FORESIGHT),
            identified(true, MoveId::FORESIGHT)
        ])
    );
    assert!(played.battle.enemy().volatiles().foresight);
}

#[test]
fn a_repeat_succeeds_and_a_later_miss_keeps_the_flag() {
    let dex = Dex::new();
    let mut evasive = target(&dex, SHUPPET);
    evasive.volatiles_mut().set_foresight();
    // The flag already ignores Evasion +6, so 99 still lands and the message
    // repeats; there is no already-identified guard.
    evasive.stages_mut().evasion = stage(6);
    let played = play(
        &dex,
        user(&dex, &[MoveId::ODOR_SLEUTH]),
        evasive,
        &[(0, &[99])],
    );
    assert_eq!(
        played.turns[0],
        with_splash(vec![
            used(true, MoveId::ODOR_SLEUTH),
            identified(true, MoveId::ODOR_SLEUTH)
        ])
    );
    assert!(played.battle.enemy().volatiles().foresight);
    assert_eq!(played.battle.enemy().stages().evasion, stage(6));

    // A user Accuracy -1 gives 75/100: 75 misses, and the miss does not clear
    // the flag.
    let mut flagged = target(&dex, ZIGZAGOON);
    flagged.volatiles_mut().set_foresight();
    let mut inaccurate = user(&dex, &[MoveId::FORESIGHT]);
    inaccurate.stages_mut().accuracy = stage(-1);
    let played = play(&dex, inaccurate, flagged, &[(0, &[75])]);
    assert_eq!(
        played.turns[0],
        with_splash(vec![
            used(true, MoveId::FORESIGHT),
            missed(true, MoveId::FORESIGHT)
        ])
    );
    assert!(played.battle.enemy().volatiles().foresight);
}

#[test]
fn identification_ignores_raised_and_lowered_evasion_for_a_damaging_move() {
    let dex = Dex::new();
    for evasion in [6, -6] {
        let mut evasive = target(&dex, ZIGZAGOON);
        evasive.stages_mut().evasion = stage(evasion);
        let mut inaccurate = user(&dex, &[MoveId::FORESIGHT, MoveId::POUND]);
        inaccurate.stages_mut().accuracy = stage(-1);

        // Identification's own check (Accuracy -1 and Evasion `evasion`)
        // is not what is pinned here: force it to land, then pound.
        // Accuracy -1 alone is 75/100: 74 hits and 75 misses.
        let landed = hit_draws(74);
        let played = play(
            &dex,
            inaccurate.clone(),
            evasive.clone(),
            &[(0, &[0]), (1, &landed)],
        );
        // The first Foresight draw of 0 lands at any stage (a 100% move needs
        // raw 0 even at Evasion +6's 50/100 threshold: 0 + 1 <= 50).
        assert!(played.battle.enemy().volatiles().foresight, "{evasion}");
        assert_eq!(played.battle.enemy().stages().evasion, stage(evasion));
        assert_eq!(played.turns[1][0], used(true, MoveId::POUND));
        assert!(
            matches!(played.turns[1][1], BattleEvent::Hit { .. }),
            "evasion {evasion}: {:?}",
            played.turns[1]
        );

        let played = play(&dex, inaccurate, evasive, &[(0, &[0]), (1, &[75])]);
        assert_eq!(
            played.turns[1],
            with_splash(vec![used(true, MoveId::POUND), missed(true, MoveId::POUND)]),
            "evasion {evasion}"
        );
    }
}

#[test]
fn the_unidentified_threshold_still_follows_evasion() {
    let dex = Dex::new();
    // Contrast: without the flag Evasion -6 raises Accuracy -1's 75/100, so
    // 75 lands, and Evasion +6 lowers it, so 74 misses.
    let mut lowered = target(&dex, ZIGZAGOON);
    lowered.stages_mut().evasion = stage(-6);
    let mut inaccurate = user(&dex, &[MoveId::POUND]);
    inaccurate.stages_mut().accuracy = stage(-1);
    let played = play(&dex, inaccurate.clone(), lowered, &[(0, &hit_draws(75))]);
    assert!(matches!(played.turns[0][1], BattleEvent::Hit { .. }));

    let mut raised = target(&dex, ZIGZAGOON);
    raised.stages_mut().evasion = stage(6);
    let played = play(&dex, inaccurate, raised, &[(0, &[74])]);
    assert_eq!(played.turns[0][1], missed(true, MoveId::POUND));
}

#[test]
fn identification_ignores_evasion_for_a_direct_status_move() {
    let dex = Dex::new();
    for evasion in [6, -6] {
        let mut flagged = target(&dex, ZIGZAGOON);
        flagged.volatiles_mut().set_foresight();
        flagged.stages_mut().evasion = stage(evasion);
        let mut inaccurate = user(&dex, &[MoveId::TAIL_WHIP]);
        inaccurate.stages_mut().accuracy = stage(-1);

        // Tail Whip's single accuracy draw: 74 lowers Defense, 75 misses.
        let played = play(&dex, inaccurate.clone(), flagged.clone(), &[(0, &[74])]);
        assert_eq!(
            played.battle.enemy().stages().defense,
            stage(-1),
            "{evasion}"
        );
        assert_eq!(played.battle.enemy().stages().evasion, stage(evasion));
        let played = play(&dex, inaccurate, flagged, &[(0, &[75])]);
        assert_eq!(
            played.turns[0],
            with_splash(vec![
                used(true, MoveId::TAIL_WHIP),
                missed(true, MoveId::TAIL_WHIP)
            ]),
            "{evasion}"
        );
        assert_eq!(played.battle.enemy().stages().defense, StatStage::NEUTRAL);
    }
}

/// Level 5 Pound at 40 power from a Normal user: `4 * 40 / 50 + 2 = 5`, then
/// STAB `* 15 / 10 = 7`.
const POUND_DAMAGE: u32 = 7;

#[test]
fn a_normal_move_hits_a_ghost_only_after_identification() {
    let dex = Dex::new();
    // Unidentified: the hit lands (accuracy, critical, variance and the
    // trailing chance are drawn) and reports no effect.
    let played = play(
        &dex,
        user(&dex, &[MoveId::POUND]),
        target(&dex, SHUPPET),
        &[(0, &hit_draws(0))],
    );
    assert_eq!(
        played.turns[0],
        with_splash(vec![
            used(true, MoveId::POUND),
            BattleEvent::NoEffect {
                by_player: true,
                move_id: MoveId::POUND
            }
        ])
    );
    assert_eq!(played.battle.enemy().current_hp(), HP);

    let mut identified = target(&dex, SHUPPET);
    identified.volatiles_mut().set_foresight();
    let played = play(
        &dex,
        user(&dex, &[MoveId::POUND]),
        identified,
        &[(0, &hit_draws(0))],
    );
    assert_eq!(
        played.turns[0],
        with_splash(vec![
            used(true, MoveId::POUND),
            hit(MoveId::POUND, POUND_DAMAGE)
        ])
    );
    assert_eq!(played.battle.enemy().current_hp(), HP - POUND_DAMAGE);
}

#[test]
fn identification_through_a_real_turn_unlocks_the_next_turns_hit() {
    let dex = Dex::new();
    let played = play(
        &dex,
        user(&dex, &[MoveId::FORESIGHT, MoveId::POUND]),
        target(&dex, SHUPPET),
        &[(0, &[0]), (1, &hit_draws(0))],
    );
    assert_eq!(
        played.turns[1],
        with_splash(vec![
            used(true, MoveId::POUND),
            hit(MoveId::POUND, POUND_DAMAGE)
        ])
    );
    assert!(played.battle.enemy().volatiles().foresight);
}

#[test]
fn a_fighting_move_keeps_the_resistance_rows_after_identification() {
    let dex = Dex::new();
    // Double Kick (Fighting, 30 power, no STAB): `4 * 30 / 50 + 2 = 4` a
    // strike. Against Ghost/Dark the Ghost row is bypassed and Dark doubles it.
    let mut identified = target(&dex, SABLEYE);
    identified.volatiles_mut().set_foresight();
    let played = play(
        &dex,
        user(&dex, &[MoveId::DOUBLE_KICK]),
        identified,
        &[(
            0,
            &[
                0,
                NOT_CRITICAL,
                FULL_VARIANCE,
                NOT_CRITICAL,
                FULL_VARIANCE,
                0,
            ],
        )],
    );
    assert_eq!(
        played.turns[0],
        with_splash(vec![
            used(true, MoveId::DOUBLE_KICK),
            hit(MoveId::DOUBLE_KICK, 8),
            hit(MoveId::DOUBLE_KICK, 8),
            BattleEvent::TypeEffectiveness {
                by_player: true,
                effectiveness: assets::Effectiveness::SuperEffective
            },
            BattleEvent::MultiHit {
                by_player: true,
                move_id: MoveId::DOUBLE_KICK,
                hits: 2
            },
        ])
    );
}

#[test]
fn a_double_hit_move_strikes_a_ghost_twice_only_after_identification() {
    let dex = Dex::new();
    // Unidentified: the first strike is immune and the loop stops before its
    // variance draw: accuracy, critical roll, trailing chance.
    let played = play(
        &dex,
        user(&dex, &[MoveId::DOUBLE_KICK]),
        target(&dex, SHUPPET),
        &[(0, &[0, NOT_CRITICAL, 0])],
    );
    assert_eq!(played.battle.enemy().current_hp(), HP);
    assert_eq!(
        played.turns[0][1],
        BattleEvent::NoEffect {
            by_player: true,
            move_id: MoveId::DOUBLE_KICK
        }
    );

    let mut identified = target(&dex, SHUPPET);
    identified.volatiles_mut().set_foresight();
    let played = play(
        &dex,
        user(&dex, &[MoveId::DOUBLE_KICK]),
        identified,
        &[(
            0,
            &[
                0,
                NOT_CRITICAL,
                FULL_VARIANCE,
                NOT_CRITICAL,
                FULL_VARIANCE,
                0,
            ],
        )],
    );
    assert_eq!(played.battle.enemy().current_hp(), HP - 8);
    assert_eq!(
        played.turns[0][1..4],
        [
            hit(MoveId::DOUBLE_KICK, 4),
            hit(MoveId::DOUBLE_KICK, 4),
            BattleEvent::MultiHit {
                by_player: true,
                move_id: MoveId::DOUBLE_KICK,
                hits: 2
            }
        ]
    );
}

#[test]
fn a_count_drawn_multi_hit_move_strikes_a_ghost_after_identification() {
    let dex = Dex::new();
    // Fury Swipes (18 power): `4 * 18 / 50 + 2 = 3`, STAB 4. Count draw 0
    // selects two strikes (`Cmd_setmultihit`, `:7139`-`:7151`).
    let mut identified = target(&dex, SHUPPET);
    identified.volatiles_mut().set_foresight();
    let played = play(
        &dex,
        user(&dex, &[MoveId::FURY_SWIPES]),
        identified,
        &[(
            0,
            &[
                0,
                0,
                NOT_CRITICAL,
                FULL_VARIANCE,
                NOT_CRITICAL,
                FULL_VARIANCE,
                0,
            ],
        )],
    );
    assert_eq!(played.battle.enemy().current_hp(), HP - 8);

    let played = play(
        &dex,
        user(&dex, &[MoveId::FURY_SWIPES]),
        target(&dex, SHUPPET),
        &[(0, &[0, 0, NOT_CRITICAL, 0])],
    );
    assert_eq!(played.battle.enemy().current_hp(), HP);
    assert_eq!(
        played.turns[0][1],
        BattleEvent::NoEffect {
            by_player: true,
            move_id: MoveId::FURY_SWIPES
        }
    );
}

#[test]
fn fixed_damage_follows_the_same_chart_prefix() {
    let dex = Dex::new();
    let level = 5;
    // Each landed fixed-damage move draws accuracy and the trailing chance.
    let cases = [
        // Seismic Toss is Fighting: immune against Ghost until identified.
        (MoveId::SEISMIC_TOSS, SHUPPET, false, 0),
        (MoveId::SEISMIC_TOSS, SHUPPET, true, level),
        // Sonic Boom is Normal and fixed at 20.
        (MoveId::SONIC_BOOM, SHUPPET, false, 0),
        (MoveId::SONIC_BOOM, SHUPPET, true, 20),
        // Night Shade is Ghost: it hits a Ghost either way and is immune
        // against a Normal target either way.
        (MoveId::NIGHT_SHADE, SHUPPET, false, level),
        (MoveId::NIGHT_SHADE, SHUPPET, true, level),
        (MoveId::NIGHT_SHADE, ZIGZAGOON, false, 0),
        (MoveId::NIGHT_SHADE, ZIGZAGOON, true, 0),
        // Dragon Rage has no Ghost row at all.
        (MoveId::DRAGON_RAGE, SHUPPET, false, 40),
        (MoveId::DRAGON_RAGE, SHUPPET, true, 40),
    ];
    for (move_id, species, flagged, expected) in cases {
        let mut defender = target(&dex, species);
        if flagged {
            defender.volatiles_mut().set_foresight();
        }
        let played = play(&dex, user(&dex, &[move_id]), defender, &[(0, &[0, 0])]);
        let lost = HP - played.battle.enemy().current_hp();
        assert_eq!(
            lost, expected,
            "{move_id:?} vs {species:?} flagged={flagged}: {:?}",
            played.turns[0]
        );
        if expected == 0 {
            assert!(
                played.turns[0].contains(&BattleEvent::NoEffect {
                    by_player: true,
                    move_id
                }),
                "{move_id:?}: {:?}",
                played.turns[0]
            );
        }
    }
}

#[test]
fn a_failed_check_against_a_ghost_is_a_miss_only_after_identification() {
    let dex = Dex::new();
    let mut inaccurate = user(&dex, &[MoveId::POUND]);
    inaccurate.stages_mut().accuracy = stage(-1);
    // Accuracy -1 is 75/100, so 75 fails. `CheckWonderGuardAndLevitate`
    // reads the same chart prefix as the hit.
    let played = play(
        &dex,
        inaccurate.clone(),
        target(&dex, SHUPPET),
        &[(0, &[75])],
    );
    assert_eq!(
        played.turns[0][1],
        BattleEvent::NoEffect {
            by_player: true,
            move_id: MoveId::POUND
        }
    );

    let mut identified = target(&dex, SHUPPET);
    identified.volatiles_mut().set_foresight();
    let played = play(&dex, inaccurate, identified, &[(0, &[75])]);
    assert_eq!(played.turns[0][1], missed(true, MoveId::POUND));
}

#[test]
fn the_flag_does_not_lift_wonder_guard_or_levitate() {
    let dex = Dex::new();
    // Wonder Guard still blocks a Normal hit and a failed check classifies
    // as Wonder Guard (`:1409`-`:1418`, `:1490`-`:1497`).
    let shedinja = || {
        let mut shedinja = target(&dex, SHEDINJA);
        shedinja.volatiles_mut().set_foresight();
        assert_eq!(shedinja.ability(), AbilityId::WONDER_GUARD);
        shedinja
    };
    let played = play(
        &dex,
        user(&dex, &[MoveId::POUND]),
        shedinja(),
        &[(0, &hit_draws(0))],
    );
    assert_eq!(
        played.turns[0][1],
        BattleEvent::WonderGuardBlocked {
            by_player: true,
            move_id: MoveId::POUND
        }
    );
    let mut inaccurate = user(&dex, &[MoveId::POUND]);
    inaccurate.stages_mut().accuracy = stage(-1);
    let played = play(&dex, inaccurate, shedinja(), &[(0, &[75])]);
    assert_eq!(
        played.turns[0][1],
        BattleEvent::WonderGuardBlocked {
            by_player: true,
            move_id: MoveId::POUND
        }
    );

    // Levitate still blocks a Ground move.
    let mut gastly = target(&dex, GASTLY);
    gastly.volatiles_mut().set_foresight();
    assert_eq!(gastly.ability(), AbilityId::LEVITATE);
    let played = play(
        &dex,
        user(&dex, &[MoveId::MUD_SLAP]),
        gastly,
        &[(0, &hit_draws(0))],
    );
    assert_eq!(
        played.turns[0][1],
        BattleEvent::LevitateBlocked {
            by_player: true,
            move_id: MoveId::MUD_SLAP
        }
    );
}

#[test]
fn a_faint_clears_the_flag() {
    let dex = Dex::new();
    let mut identified = fixture(&dex, SHUPPET, vec![SPLASH], TARGET_SPEED, 1);
    identified.volatiles_mut().set_foresight();
    let played = play(
        &dex,
        user(&dex, &[MoveId::POUND]),
        identified,
        &[(0, &hit_draws(0))],
    );
    assert_eq!(played.battle.enemy().current_hp(), 0);
    assert!(!played.battle.enemy().volatiles().foresight);
}

#[test]
fn identification_is_not_an_always_hit_effect() {
    let dex = Dex::new();
    // Foresight's accuracy check is real: a draw above the user's Accuracy -1
    // threshold misses, so the move is not an always-hit effect.
    let mut inaccurate = user(&dex, &[MoveId::FORESIGHT]);
    inaccurate.stages_mut().accuracy = stage(-1);
    let played = play(&dex, inaccurate, target(&dex, ZIGZAGOON), &[(0, &[75])]);
    assert_eq!(played.turns[0][1], missed(true, MoveId::FORESIGHT));
}

/// `Battle::finish` clears the flag on a battler that is still standing, the
/// one case the faint reset cannot cover.
#[test]
fn battle_end_clears_a_surviving_battlers_flag() {
    let dex = Dex::new();
    let mut identified_user = user(&dex, &[MoveId::POUND]);
    identified_user.volatiles_mut().set_foresight();
    let played = play(
        &dex,
        identified_user,
        fixture(&dex, ZIGZAGOON, vec![SPLASH], TARGET_SPEED, 1),
        &[(0, &hit_draws(0))],
    );
    assert!(played.battle.outcome().is_some());
    assert!(played.battle.player().current_hp() > 0);
    assert!(!played.battle.player().volatiles().foresight);
}
