//! `EFFECT_FREEZE_HIT` through real turns: Ice Punch, Ice Beam, Blizzard and
//! Powder Snow run the ordinary damage script and then `seteffectwithchance`
//! (`pokeemerald/data/battle_scripts_1.s:26,236-291,366-368`;
//! `src/battle_script_commands.c:2380-2394,2908-2939`), and a frozen battler
//! then goes through `CANCELER_FROZEN` (`src/battle_util.c:2059-2083`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. A freeze draws no duration, so
//! it adds nothing to the four draws of a landed hit. The defender always
//! uses Splash, which draws nothing, and is faster than the attacker unless a
//! test says otherwise.

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::BattlerSide;
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1};

const SPLASH: MoveId = MoveId::SPLASH;
const ICE_BEAM: MoveId = MoveId::ICE_BEAM;
const BLIZZARD: MoveId = MoveId::BLIZZARD;

/// Base Speed 30: slower than every defender below.
const SNORLAX: u16 = 143;
const RATTATA: u16 = 19;
/// Mono Fighting: neutral to Ice.
const MACHOP: u16 = 66;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Synchronize in its primary ability slot, base Speed 90.
const ABRA: u16 = 63;
/// Serene Grace in its primary ability slot, base Speed 55.
const DUNSPARCE: u16 = 206;
const GLALIE: u16 = SpeciesId::GLALIE.0;
/// Ice first, Psychic second.
const JYNX: u16 = SpeciesId::JYNX.0;
/// Dark first, Ice second.
const SNEASEL: u16 = SpeciesId::SNEASEL.0;
/// Fire, with Magma Armor in its first ability slot.
const SLUGMA: u16 = SpeciesId::SLUGMA.0;

const LEVEL: u8 = 30;
/// The attackers hit at a lower level so that no landed hit knocks a level
/// 30 defender out unless a test builds that on purpose.
const ATTACKER_LEVEL: u8 = 15;

/// The draws a turn spends before the hit: construction's turn-number draw,
/// the turn-start draw and the wild opponent's move selection.
const SETUP_DRAWS: usize = 3;
/// A landed hit's draws: accuracy, critical, damage variance and chance.
const HIT_DRAWS: usize = 4;

/// Every move with its accuracy-landing draw: Blizzard's 70 accuracy lands on
/// residue 69.
const MOVES: [(MoveId, u16); 4] = [
    (MoveId::ICE_PUNCH, 0),
    (ICE_BEAM, 0),
    (BLIZZARD, 69),
    (MoveId::POWDER_SNOW, 0),
];

/// The turn's setup draws, then the hit's accuracy, critical (1 is no
/// critical), damage variance and effect-chance draws.
fn hit_script(accuracy: u16, chance: u16) -> Vec<u16> {
    vec![0, 0, 0, accuracy, 1, 0, chance]
}

fn attacker(dex: &Dex, species: u16, move_id: MoveId) -> BattlePokemon {
    max_iv_mon(dex, species, ATTACKER_LEVEL, vec![move_id])
}

fn defender(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, LEVEL, vec![SPLASH])
}

fn start(
    attacker: BattlePokemon,
    defender: BattlePokemon,
    attacker_is_player: bool,
    rng: &mut SequenceRng,
) -> Battle {
    let (player, enemy) = if attacker_is_player {
        (attacker, defender)
    } else {
        (defender, attacker)
    };
    Battle::new(Dex::new(), player, enemy, false, rng).unwrap()
}

/// Runs one turn with `attacker` on the requested side.
fn duel(
    attacker: BattlePokemon,
    defender: BattlePokemon,
    attacker_is_player: bool,
    script: Vec<u16>,
) -> (Battle, Vec<BattleEvent>, SequenceRng) {
    let mut rng = SequenceRng::new(script);
    let mut battle = start(attacker, defender, attacker_is_player, &mut rng);
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    (battle, events, rng)
}

fn target(battle: &Battle, attacker_is_player: bool) -> &BattlePokemon {
    if attacker_is_player {
        battle.enemy()
    } else {
        battle.player()
    }
}

fn user(battle: &Battle, attacker_is_player: bool) -> &BattlePokemon {
    target(battle, !attacker_is_player)
}

fn count(events: &[BattleEvent], predicate: impl Fn(&BattleEvent) -> bool) -> usize {
    events.iter().filter(|event| predicate(event)).count()
}

fn frozen(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::Frozen { by_player, move_id }
}

fn is_hit(event: &BattleEvent) -> bool {
    matches!(event, BattleEvent::Hit { .. })
}

fn is_frozen_event(event: &BattleEvent) -> bool {
    matches!(event, BattleEvent::Frozen { .. })
}

#[test]
fn all_four_moves_are_admitted_and_run_as_ordinary_damaging_moves() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        for (move_id, accuracy) in MOVES {
            let (battle, events, rng) = duel(
                attacker(&dex, SNORLAX, move_id),
                defender(&dex, MACHOP),
                attacker_is_player,
                hit_script(accuracy, 99),
            );
            rng.assert_exhausted();
            assert_eq!(rng.draws(), SETUP_DRAWS + HIT_DRAWS, "{move_id:?}");
            assert_eq!(count(&events, is_hit), 1, "{move_id:?}: {events:?}");
            assert!(
                target(&battle, attacker_is_player).current_hp()
                    < target(&battle, attacker_is_player).stats().max_hp,
                "{move_id:?}"
            );
        }
    }
}

#[test]
fn each_move_freezes_at_residue_nine_and_not_at_ten_without_a_duration_draw() {
    for attacker_is_player in [true, false] {
        for (move_id, accuracy) in MOVES {
            let dex = Dex::new();
            let (battle, events, rng) = duel(
                attacker(&dex, SNORLAX, move_id),
                defender(&dex, MACHOP),
                attacker_is_player,
                hit_script(accuracy, 9),
            );
            // Exactly the four hit draws: the freeze added none.
            rng.assert_exhausted();
            assert_eq!(rng.draws(), SETUP_DRAWS + HIT_DRAWS, "{move_id:?}");
            let hit = events.iter().position(is_hit).expect("the hit landed");
            let freeze = events[hit..]
                .iter()
                .position(is_frozen_event)
                .unwrap_or_else(|| panic!("{move_id:?} did not freeze: {events:?}"));
            assert_eq!(
                events[hit + freeze],
                frozen(attacker_is_player, move_id),
                "{events:?}"
            );
            assert_eq!(
                target(&battle, attacker_is_player).status1(),
                Status1::Frozen
            );
            assert_eq!(
                user(&battle, attacker_is_player).moves()[0].pp,
                dex.move_data(move_id).unwrap().pp - 1
            );

            let (battle, events, rng) = duel(
                attacker(&dex, SNORLAX, move_id),
                defender(&dex, MACHOP),
                attacker_is_player,
                hit_script(accuracy, 10),
            );
            rng.assert_exhausted();
            assert_eq!(rng.draws(), SETUP_DRAWS + HIT_DRAWS, "{move_id:?}");
            assert_eq!(count(&events, is_hit), 1, "{events:?}");
            assert_eq!(count(&events, is_frozen_event), 0, "{events:?}");
            assert_eq!(
                target(&battle, attacker_is_player).status1(),
                Status1::Healthy
            );
        }
    }
}

#[test]
fn the_chance_draw_is_reduced_modulo_one_hundred() {
    let dex = Dex::new();
    for (roll, freezes) in [(109, true), (110, false)] {
        let (battle, _, rng) = duel(
            attacker(&dex, SNORLAX, ICE_BEAM),
            defender(&dex, MACHOP),
            true,
            hit_script(0, roll),
        );
        rng.assert_exhausted();
        assert_eq!(
            battle.enemy().status1() == Status1::Frozen,
            freezes,
            "roll {roll}"
        );
    }
}

#[test]
fn serene_grace_doubles_the_chance_to_residue_nineteen_and_twenty() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        for (move_id, accuracy) in MOVES {
            for (roll, freezes) in [(19, true), (20, false)] {
                let serene = attacker(&dex, DUNSPARCE, move_id);
                assert_eq!(serene.ability(), AbilityId::SERENE_GRACE);
                let (battle, _, rng) = duel(
                    serene,
                    defender(&dex, MACHOP),
                    attacker_is_player,
                    hit_script(accuracy, roll),
                );
                rng.assert_exhausted();
                assert_eq!(rng.draws(), SETUP_DRAWS + HIT_DRAWS);
                assert_eq!(
                    target(&battle, attacker_is_player).status1() == Status1::Frozen,
                    freezes,
                    "{move_id:?} roll {roll}"
                );
            }
        }
    }
}

#[test]
fn a_blizzard_miss_stops_after_the_accuracy_draw_and_cannot_freeze() {
    let dex = Dex::new();
    assert_eq!(dex.move_data(BLIZZARD).unwrap().accuracy, 70);
    for attacker_is_player in [true, false] {
        let (battle, events, rng) = duel(
            attacker(&dex, SNORLAX, BLIZZARD),
            defender(&dex, MACHOP),
            attacker_is_player,
            // Residue 70 is the first accuracy draw that misses a 70% move.
            vec![0, 0, 0, 70],
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), SETUP_DRAWS + 1);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, BattleEvent::Missed { .. })),
            "{events:?}"
        );
        assert_eq!(count(&events, is_hit), 0, "{events:?}");
        assert_eq!(count(&events, is_frozen_event), 0, "{events:?}");
        assert_eq!(
            target(&battle, attacker_is_player).status1(),
            Status1::Healthy
        );
        assert_eq!(
            user(&battle, attacker_is_player).moves()[0].pp,
            dex.move_data(BLIZZARD).unwrap().pp - 1
        );
    }
}

#[test]
fn each_ice_type_slot_blocks_the_freeze_but_the_chance_draw_is_spent() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        for species in [GLALIE, JYNX, SNEASEL] {
            let (battle, events, rng) = duel(
                attacker(&dex, SNORLAX, ICE_BEAM),
                defender(&dex, species),
                attacker_is_player,
                hit_script(0, 0),
            );
            rng.assert_exhausted();
            assert_eq!(
                rng.draws(),
                SETUP_DRAWS + HIT_DRAWS,
                "species {species} attacker_is_player {attacker_is_player}"
            );
            assert_eq!(count(&events, is_hit), 1, "{events:?}");
            assert_eq!(count(&events, is_frozen_event), 0, "{events:?}");
            assert_eq!(
                target(&battle, attacker_is_player).status1(),
                Status1::Healthy,
                "species {species}"
            );
        }
    }
}

#[test]
fn magma_armor_and_shield_dust_block_the_freeze_but_the_chance_draw_is_spent() {
    let dex = Dex::new();
    for (species, ability) in [
        (SLUGMA, AbilityId::MAGMA_ARMOR),
        (WURMPLE, AbilityId::SHIELD_DUST),
    ] {
        for attacker_is_player in [true, false] {
            let blocker = defender(&dex, species);
            assert_eq!(blocker.ability(), ability);
            let (battle, events, rng) = duel(
                attacker(&dex, SNORLAX, ICE_BEAM),
                blocker,
                attacker_is_player,
                hit_script(0, 0),
            );
            rng.assert_exhausted();
            assert_eq!(rng.draws(), SETUP_DRAWS + HIT_DRAWS, "{ability:?}");
            assert_eq!(count(&events, is_hit), 1, "{events:?}");
            assert_eq!(count(&events, is_frozen_event), 0, "{events:?}");
            assert_eq!(
                target(&battle, attacker_is_player).status1(),
                Status1::Healthy,
                "{ability:?}"
            );
        }
    }
}

#[test]
fn every_existing_primary_status_is_kept_and_the_chance_draw_is_spent() {
    let dex = Dex::new();
    for status in [
        Status1::Paralysed,
        Status1::Poisoned,
        Status1::BadPoisoned { counter: 1 },
        Status1::Burned,
        Status1::Asleep { turns: 5 },
    ] {
        let mut statused = defender(&dex, MACHOP);
        statused.set_status1(status);
        let mut script = hit_script(0, 0);
        // A paralysed target's Speed is quartered, so the attacker acts first
        // and the target then draws its full-paralysis canceller (residue 1
        // lets it act) before its Splash.
        let canceller_draws = usize::from(status == Status1::Paralysed);
        if canceller_draws == 1 {
            script.push(1);
        }
        let (battle, events, rng) = duel(attacker(&dex, SNORLAX, ICE_BEAM), statused, true, script);
        rng.assert_exhausted();
        assert_eq!(
            rng.draws(),
            SETUP_DRAWS + HIT_DRAWS + canceller_draws,
            "{status:?}"
        );
        assert_eq!(count(&events, is_hit), 1, "{events:?}");
        assert_eq!(count(&events, is_frozen_event), 0, "{events:?}");
        // A sleeper's counter ticks on its own action, so only its kind is
        // compared.
        if status.is_asleep() {
            assert!(battle.enemy().status1().is_asleep(), "{status:?}");
        } else {
            assert_eq!(battle.enemy().status1(), status);
        }
    }
}

#[test]
fn a_knockout_leaves_the_target_unfrozen_without_skipping_the_chance_draw() {
    let dex = Dex::new();
    let doomed = max_iv_mon(&dex, RATTATA, 5, vec![SPLASH]);
    let strong = max_iv_mon(&dex, SNORLAX, 60, vec![ICE_BEAM]);
    let (battle, events, rng) = duel(strong, doomed, true, hit_script(0, 0));
    rng.assert_exhausted();
    assert_eq!(rng.draws(), SETUP_DRAWS + HIT_DRAWS);
    assert!(battle.enemy().is_fainted(), "{events:?}");
    assert_eq!(count(&events, is_frozen_event), 0, "{events:?}");
    assert_ne!(battle.enemy().status1(), Status1::Frozen);
}

#[test]
fn a_synchronize_holder_freezes_without_freezing_the_attacker() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        let abra = defender(&dex, ABRA);
        assert_eq!(abra.ability(), AbilityId::SYNCHRONIZE);
        let (battle, events, rng) = duel(
            attacker(&dex, SNORLAX, ICE_BEAM),
            abra,
            attacker_is_player,
            hit_script(0, 0),
        );
        // No reflection draw: only the hit's own four.
        rng.assert_exhausted();
        assert_eq!(rng.draws(), SETUP_DRAWS + HIT_DRAWS);
        assert_eq!(
            target(&battle, attacker_is_player).status1(),
            Status1::Frozen,
            "{events:?}"
        );
        assert_eq!(
            user(&battle, attacker_is_player).status1(),
            Status1::Healthy,
            "{events:?}"
        );
        assert_eq!(count(&events, is_frozen_event), 1, "{events:?}");
        assert_eq!(
            events.len(),
            events
                .iter()
                .filter(|event| !format!("{event:?}").contains("Synchronize"))
                .count(),
            "{events:?}"
        );
    }
}

/// A frozen Rollout or Ice Ball user loses the series with its action
/// (`CancelMultiTurnMoves`, `battle_script_commands.c:2391`).
#[test]
fn a_frozen_rollout_or_ice_ball_user_loses_its_lock() {
    let dex = Dex::new();
    for lock_move in [MoveId::ROLLOUT, MoveId::ICE_BALL] {
        // The player is faster, so its Ice Beam lands before the locked enemy
        // acts on turn two.
        let player = max_iv_mon(&dex, RATTATA, 50, vec![ICE_BEAM]);
        let enemy = max_iv_mon(&dex, SNORLAX, 20, vec![lock_move]);
        let enemy_pp = enemy.moves()[0].pp;
        let mut rng = SequenceRng::new([
            // Construction, then turn one: turn start, enemy selection, the
            // player's Ice Beam (no freeze at residue 99) and the enemy's
            // landing first attempt (accuracy, critical, variance, chance).
            0, 0, 0, 0, 1, 0, 99, 0, 1, 0, 0,
            // Turn two: only the turn-start draw (the locked enemy selects
            // nothing), the player's freezing Ice Beam, then the frozen
            // enemy's canceller draw, which keeps it frozen.
            0, 0, 1, 0, 0, 1,
        ]);
        let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
        let lock = |battle: &Battle| {
            let state = battle.battler_state(BattlerSide::Enemy);
            (state.locked_move(), state.lock_attempts_left())
        };

        battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        assert_eq!(lock(&battle).0, Some(lock_move), "{lock_move:?}");
        assert_eq!(battle.enemy().status1(), Status1::Healthy);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        rng.assert_exhausted();
        assert_eq!(battle.enemy().status1(), Status1::Frozen, "{events:?}");
        assert_eq!(lock(&battle), (None, None), "{lock_move:?}: {events:?}");
        assert!(
            events.contains(&BattleEvent::FrozenSolid {
                by_player: false,
                move_id: lock_move,
            }),
            "{events:?}"
        );
        assert_eq!(battle.enemy().moves()[0].pp, enemy_pp - 1);
    }
}

/// After a fresh freeze the target's next attempted action spends one
/// modulo-5 draw: residue 0 thaws and the move proceeds, any other residue
/// stops an ordinary move before PP is spent (`CANCELER_FROZEN`,
/// `battle_util.c:2059-2083`).
#[test]
fn a_fresh_freeze_thaws_on_residue_zero_and_holds_on_residue_one_on_both_sides() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        for (canceller, thaws) in [(0, true), (1, false), (5, true), (4, false)] {
            let mut rng = SequenceRng::new([
                // Construction, turn one (turn start, enemy selection) and a
                // freezing Ice Beam after the defender's Splash.
                0, 0, 0, 0, 1, 0, 0,
                // Turn two: turn start, enemy selection, the defender's
                // canceller draw, then the attacker's second Ice Beam, whose
                // chance draw lands on an already-statused or thawed target
                // without freezing it.
                0, 0, canceller, 0, 1, 0, 99,
            ]);
            let mut battle = start(
                attacker(&dex, SNORLAX, ICE_BEAM),
                defender(&dex, MACHOP),
                attacker_is_player,
                &mut rng,
            );
            let splash_pp = dex.move_data(SPLASH).unwrap().pp;

            battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();
            assert_eq!(
                target(&battle, attacker_is_player).status1(),
                Status1::Frozen
            );
            assert_eq!(
                target(&battle, attacker_is_player).moves()[0].pp,
                splash_pp - 1
            );

            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();
            rng.assert_exhausted();
            let defender_by_player = !attacker_is_player;
            let held = target(&battle, attacker_is_player);
            if thaws {
                assert!(
                    events.contains(&BattleEvent::Thawed {
                        by_player: defender_by_player
                    }),
                    "{events:?}"
                );
                assert_eq!(held.status1(), Status1::Healthy);
                assert_eq!(held.moves()[0].pp, splash_pp - 2, "the move went ahead");
            } else {
                assert!(
                    events.contains(&BattleEvent::FrozenSolid {
                        by_player: defender_by_player,
                        move_id: SPLASH,
                    }),
                    "{events:?}"
                );
                assert_eq!(held.status1(), Status1::Frozen);
                assert_eq!(held.moves()[0].pp, splash_pp - 1, "no PP was spent");
            }
        }
    }
}
