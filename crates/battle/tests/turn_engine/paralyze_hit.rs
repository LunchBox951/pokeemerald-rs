//! `EFFECT_PARALYZE_HIT` through real turns: Thunder Punch, Body Slam,
//! Thunder Shock, Thunderbolt, Lick, Zap Cannon, Spark and Dragon Breath run
//! the ordinary damage script and then `seteffectwithchance`
//! (`pokeemerald/data/battle_scripts_1.s:236-291,370-372`;
//! `src/battle_script_commands.c:2395-2426,2908-2939`).
//!
//! Every script is exact: [`SequenceRng`] panics on an extra draw and
//! `assert_exhausted` fails on a missing one. The defender always uses Splash,
//! which draws nothing, and is faster than the attacker unless a test says
//! otherwise, so a paralysis never adds a canceller draw of its own.

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId};
use battle::{Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, Status1};

const SPLASH: MoveId = MoveId::SPLASH;
const REFRESH: MoveId = MoveId::REFRESH;
const THUNDER_SHOCK: MoveId = MoveId::THUNDER_SHOCK;
const ZAP_CANNON: MoveId = MoveId::ZAP_CANNON;
const BODY_SLAM: MoveId = MoveId::BODY_SLAM;
const DRAGON_BREATH: MoveId = MoveId::DRAGON_BREATH;

/// Base Speed 30: slower than every defender below.
const SNORLAX: u16 = 143;
const RATTATA: u16 = 19;
/// Mono Fighting: neutral to every type in the family, Lick's Ghost included.
const MACHOP: u16 = 66;
/// Mono Ground.
const SANDSHREW: u16 = 27;
/// Electric/Steel, base Speed 45. Not Voltorb: a paralysed level 30 Voltorb
/// would tie the level 15 Snorlax at Speed 18 and spend an end-of-turn draw.
const MAGNEMITE: u16 = 81;
/// Limber in its only ability slot.
const DITTO: u16 = 132;
/// Shield Dust in its only ability slot.
const WURMPLE: u16 = 290;
/// Synchronize in its primary ability slot, base Speed 90.
const ABRA: u16 = 63;
/// Synchronize in its primary ability slot, base Speed 40.
const RALTS: u16 = 392;
/// Serene Grace in its primary ability slot, base Speed 55.
const DUNSPARCE: u16 = 206;

const LEVEL: u8 = 30;
/// The attackers hit at a lower level so that no landed hit knocks a level
/// 30 defender out unless a test builds that on purpose.
const ATTACKER_LEVEL: u8 = 15;

/// Every move with its accuracy-landing draw and own chance.
const MOVES: [(MoveId, u16, u16); 8] = [
    (MoveId::THUNDER_PUNCH, 0, 10),
    (BODY_SLAM, 0, 30),
    (THUNDER_SHOCK, 0, 10),
    (MoveId::THUNDERBOLT, 0, 10),
    (MoveId::LICK, 0, 30),
    (ZAP_CANNON, 49, 100),
    (MoveId::SPARK, 0, 30),
    (DRAGON_BREATH, 0, 30),
];

/// The turn's three setup draws (battle start, turn start, enemy move
/// selection), then the hit's accuracy, critical (1 is no critical), damage
/// variance and effect-chance draws.
fn hit_script(accuracy: u16, chance: u16) -> Vec<u16> {
    vec![0, 0, 0, accuracy, 1, 0, chance]
}

fn attacker(dex: &Dex, species: u16, move_id: MoveId) -> BattlePokemon {
    max_iv_mon(dex, species, ATTACKER_LEVEL, vec![move_id])
}

fn defender(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, LEVEL, vec![SPLASH])
}

/// Runs one turn with `attacker` on the requested side.
fn duel(
    attacker: BattlePokemon,
    defender: BattlePokemon,
    attacker_is_player: bool,
    script: Vec<u16>,
) -> (Battle, Vec<BattleEvent>, SequenceRng) {
    let (player, enemy) = if attacker_is_player {
        (attacker, defender)
    } else {
        (defender, attacker)
    };
    let mut rng = SequenceRng::new(script);
    let mut battle = Battle::new(Dex::new(), player, enemy, false, None, &mut rng).unwrap();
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

fn paralyzed(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::Paralyzed { by_player, move_id }
}

fn limber_protected(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::LimberProtected { by_player, move_id }
}

fn is_hit(event: &BattleEvent) -> bool {
    matches!(event, BattleEvent::Hit { .. })
}

#[test]
fn each_move_paralyses_one_residue_below_its_chance_and_not_at_it() {
    for attacker_is_player in [true, false] {
        for (move_id, accuracy, chance) in MOVES {
            let landing_rolls: &[u16] = if chance == 100 {
                &[0, 99]
            } else {
                &[chance - 1]
            };
            let dex = Dex::new();
            for &roll in landing_rolls {
                let (battle, events, rng) = duel(
                    attacker(&dex, SNORLAX, move_id),
                    defender(&dex, MACHOP),
                    attacker_is_player,
                    hit_script(accuracy, roll),
                );
                rng.assert_exhausted();
                assert_eq!(rng.draws(), 7, "{move_id:?} roll {roll}");
                let hit = events.iter().position(is_hit).expect("the hit landed");
                assert_eq!(
                    events[hit + 1],
                    paralyzed(attacker_is_player, move_id),
                    "{move_id:?} roll {roll}: {events:?}"
                );
                assert_eq!(
                    target(&battle, attacker_is_player).status1(),
                    Status1::Paralysed
                );
                assert_eq!(
                    user(&battle, attacker_is_player).moves()[0].pp,
                    dex.move_data(move_id).unwrap().pp - 1
                );
            }
            if chance == 100 {
                continue;
            }
            let (battle, events, rng) = duel(
                attacker(&dex, SNORLAX, move_id),
                defender(&dex, MACHOP),
                attacker_is_player,
                hit_script(accuracy, chance),
            );
            rng.assert_exhausted();
            assert_eq!(rng.draws(), 7, "{move_id:?} residue {chance}");
            assert_eq!(count(&events, is_hit), 1, "{events:?}");
            assert_eq!(
                count(&events, |e| matches!(e, BattleEvent::Paralyzed { .. })),
                0
            );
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
    for (roll, paralysed) in [(109, true), (110, false)] {
        let (battle, _, rng) = duel(
            attacker(&dex, SNORLAX, THUNDER_SHOCK),
            defender(&dex, RATTATA),
            true,
            hit_script(0, roll),
        );
        rng.assert_exhausted();
        assert_eq!(
            battle.enemy().status1() == Status1::Paralysed,
            paralysed,
            "roll {roll}"
        );
    }
}

#[test]
fn serene_grace_doubles_the_chance_at_each_boundary() {
    let dex = Dex::new();
    let cases = [
        (THUNDER_SHOCK, 0, 19, true),
        (THUNDER_SHOCK, 0, 20, false),
        (BODY_SLAM, 0, 59, true),
        (BODY_SLAM, 0, 60, false),
        (ZAP_CANNON, 49, 0, true),
        (ZAP_CANNON, 49, 99, true),
    ];
    for attacker_is_player in [true, false] {
        for (move_id, accuracy, roll, paralysed) in cases {
            let dunsparce = attacker(&dex, DUNSPARCE, move_id);
            assert_eq!(dunsparce.ability(), AbilityId::SERENE_GRACE);
            let (battle, _, rng) = duel(
                dunsparce,
                defender(&dex, RATTATA),
                attacker_is_player,
                hit_script(accuracy, roll),
            );
            rng.assert_exhausted();
            assert_eq!(rng.draws(), 7, "{move_id:?} roll {roll}");
            assert_eq!(
                target(&battle, attacker_is_player).status1() == Status1::Paralysed,
                paralysed,
                "{move_id:?} roll {roll}"
            );
        }
    }
}

#[test]
fn a_zap_cannon_miss_stops_after_the_accuracy_draw_and_still_spends_pp() {
    let dex = Dex::new();
    let (battle, events, rng) = duel(
        attacker(&dex, SNORLAX, ZAP_CANNON),
        defender(&dex, RATTATA),
        true,
        vec![0, 0, 0, 50],
    );
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 4);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BattleEvent::Missed { .. })),
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_eq!(
        battle.player().moves()[0].pp,
        dex.move_data(ZAP_CANNON).unwrap().pp - 1
    );
}

#[test]
fn shield_dust_prevents_the_status_silently_but_the_chance_draw_is_spent() {
    let dex = Dex::new();
    let wurmple = defender(&dex, WURMPLE);
    assert_eq!(wurmple.ability(), AbilityId::SHIELD_DUST);
    for (move_id, accuracy, roll) in [(THUNDER_SHOCK, 0, 0), (ZAP_CANNON, 49, 0)] {
        let (battle, events, rng) = duel(
            attacker(&dex, SNORLAX, move_id),
            wurmple.clone(),
            true,
            hit_script(accuracy, roll),
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7, "{move_id:?}");
        assert_eq!(count(&events, is_hit), 1, "{events:?}");
        assert!(
            !events.iter().any(|event| matches!(
                event,
                BattleEvent::Paralyzed { .. } | BattleEvent::LimberProtected { .. }
            )),
            "{events:?}"
        );
        assert_eq!(battle.enemy().status1(), Status1::Healthy);
    }
}

#[test]
fn limber_is_silent_below_a_certain_chance_and_reports_at_zap_cannons() {
    let dex = Dex::new();
    let ditto = defender(&dex, DITTO);
    assert_eq!(ditto.ability(), AbilityId::LIMBER);

    let (battle, events, rng) = duel(
        attacker(&dex, SNORLAX, THUNDER_SHOCK),
        ditto.clone(),
        true,
        hit_script(0, 0),
    );
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 7);
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::Paralyzed { .. } | BattleEvent::LimberProtected { .. }
        )),
        "below 100% the prevention is silent: {events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Healthy);

    // Serene Grace doubling Body Slam to 60 is still below the certain line.
    let (_, events, rng) = duel(
        attacker(&dex, DUNSPARCE, BODY_SLAM),
        ditto.clone(),
        true,
        hit_script(0, 0),
    );
    rng.assert_exhausted();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::LimberProtected { .. })),
        "{events:?}"
    );

    for attacker_is_player in [true, false] {
        let (battle, events, rng) = duel(
            attacker(&dex, SNORLAX, ZAP_CANNON),
            ditto.clone(),
            attacker_is_player,
            hit_script(49, 99),
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7);
        let hit = events.iter().position(is_hit).expect("the hit landed");
        assert_eq!(
            events[hit + 1],
            limber_protected(attacker_is_player, ZAP_CANNON),
            "{events:?}"
        );
        assert_eq!(
            target(&battle, attacker_is_player).status1(),
            Status1::Healthy
        );
    }
}

#[test]
fn an_existing_status_is_kept_and_the_chance_draw_is_spent() {
    let dex = Dex::new();
    let mut burned = defender(&dex, RATTATA);
    burned.set_status1(Status1::Burned);
    let (battle, events, rng) = duel(
        attacker(&dex, SNORLAX, THUNDER_SHOCK),
        burned,
        true,
        hit_script(0, 0),
    );
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 7);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::Paralyzed { .. })),
        "{events:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Burned);
}

#[test]
fn a_knockout_prevents_the_status_and_the_limber_report_without_skipping_the_draw() {
    let dex = Dex::new();
    for (species, move_id, accuracy) in [
        (RATTATA, THUNDER_SHOCK, 0),
        (DITTO, ZAP_CANNON, 49),
        (RATTATA, ZAP_CANNON, 49),
    ] {
        let doomed = max_iv_mon(&dex, species, 5, vec![SPLASH]);
        let strong = max_iv_mon(&dex, SNORLAX, 60, vec![move_id]);
        let (battle, events, rng) = duel(strong, doomed, true, hit_script(accuracy, 0));
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7, "species {species} {move_id:?}");
        assert!(battle.enemy().is_fainted(), "{events:?}");
        assert!(
            !events.iter().any(|event| matches!(
                event,
                BattleEvent::Paralyzed { .. } | BattleEvent::LimberProtected { .. }
            )),
            "{events:?}"
        );
    }
}

#[test]
fn paralysis_ignores_ground_and_electric_typing_but_the_damage_gate_still_applies() {
    let dex = Dex::new();
    // Body Slam paralyses a Ground target.
    let (battle, _, rng) = duel(
        attacker(&dex, SNORLAX, BODY_SLAM),
        defender(&dex, SANDSHREW),
        true,
        hit_script(0, 0),
    );
    rng.assert_exhausted();
    assert_eq!(battle.enemy().status1(), Status1::Paralysed);

    // A non-Electric paralysis-hit move paralyses an Electric target.
    let (battle, _, rng) = duel(
        attacker(&dex, SNORLAX, DRAGON_BREATH),
        defender(&dex, MAGNEMITE),
        true,
        hit_script(0, 0),
    );
    rng.assert_exhausted();
    assert_eq!(battle.enemy().status1(), Status1::Paralysed);

    // An Electric move into an immune Ground target deals no damage and
    // applies nothing, yet the four hit draws are all spent.
    let (battle, events, rng) = duel(
        attacker(&dex, SNORLAX, THUNDER_SHOCK),
        defender(&dex, SANDSHREW),
        true,
        hit_script(0, 0),
    );
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 7);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BattleEvent::NoEffect { .. })),
        "{events:?}"
    );
    assert_eq!(count(&events, is_hit), 0, "{events:?}");
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
    assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
}

#[test]
fn a_slower_paralysed_target_draws_its_own_full_paralysis_canceller() {
    let dex = Dex::new();
    // Rattata hits Snorlax first, which then draws the canceller before its
    // Splash: residue 0 cancels, residue 1 lets it act.
    for (canceller, cancelled) in [(0, true), (1, false)] {
        let mut script = hit_script(0, 0);
        script.push(canceller);
        let (battle, events, rng) = duel(
            max_iv_mon(&dex, RATTATA, LEVEL, vec![THUNDER_SHOCK]),
            defender(&dex, SNORLAX),
            true,
            script,
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 8);
        assert_eq!(battle.enemy().status1(), Status1::Paralysed);
        assert_eq!(
            events.iter().any(|event| matches!(
                event,
                BattleEvent::FullyParalyzed {
                    by_player: false,
                    ..
                }
            )),
            cancelled,
            "{events:?}"
        );
    }
}

#[test]
fn synchronize_reflects_the_paralysis_once_without_a_draw_on_both_sides() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        let abra = defender(&dex, ABRA);
        assert_eq!(abra.ability(), AbilityId::SYNCHRONIZE);
        let (battle, events, rng) = duel(
            attacker(&dex, SNORLAX, THUNDER_SHOCK),
            abra,
            attacker_is_player,
            hit_script(0, 9),
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7, "the reflection draws nothing");
        let hit = events.iter().position(is_hit).expect("the hit landed");
        assert_eq!(
            events[hit + 1],
            paralyzed(attacker_is_player, THUNDER_SHOCK)
        );
        assert_eq!(
            events[hit + 2],
            BattleEvent::ParalyzedBySynchronize {
                by_player: attacker_is_player,
                move_id: THUNDER_SHOCK,
            },
            "{events:?}"
        );
        assert_eq!(
            count(&events, |e| matches!(
                e,
                BattleEvent::ParalyzedBySynchronize { .. }
            )),
            1
        );
        assert_eq!(
            target(&battle, attacker_is_player).status1(),
            Status1::Paralysed
        );
        assert_eq!(
            user(&battle, attacker_is_player).status1(),
            Status1::Paralysed
        );
    }
}

#[test]
fn synchronize_is_blocked_by_the_attackers_limber_or_existing_status() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        // Limber blocks and says so.
        let ditto = attacker(&dex, DITTO, THUNDER_SHOCK);
        assert_eq!(ditto.ability(), AbilityId::LIMBER);
        let (battle, events, rng) = duel(
            ditto,
            defender(&dex, ABRA),
            attacker_is_player,
            hit_script(0, 9),
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7);
        let hit = events.iter().position(is_hit).expect("the hit landed");
        assert_eq!(
            events[hit + 1],
            paralyzed(attacker_is_player, THUNDER_SHOCK)
        );
        assert_eq!(
            events[hit + 2],
            BattleEvent::SynchronizeLimberProtected {
                by_player: attacker_is_player,
                move_id: THUNDER_SHOCK,
            },
            "{events:?}"
        );
        assert_eq!(
            user(&battle, attacker_is_player).status1(),
            Status1::Healthy
        );

        // An existing status stays and the reflection is silent.
        let mut burned = attacker(&dex, SNORLAX, THUNDER_SHOCK);
        burned.set_status1(Status1::Burned);
        let (battle, events, rng) = duel(
            burned,
            defender(&dex, ABRA),
            attacker_is_player,
            hit_script(0, 9),
        );
        rng.assert_exhausted();
        assert_eq!(rng.draws(), 7);
        assert_eq!(
            count(&events, |e| matches!(
                e,
                BattleEvent::ParalyzedBySynchronize { .. }
                    | BattleEvent::SynchronizeLimberProtected { .. }
            )),
            0,
            "{events:?}"
        );
        assert_eq!(user(&battle, attacker_is_player).status1(), Status1::Burned);
    }
}

#[test]
fn two_synchronize_holders_reflect_once_and_never_recurse() {
    let dex = Dex::new();
    let ralts = attacker(&dex, RALTS, THUNDER_SHOCK);
    assert_eq!(ralts.ability(), AbilityId::SYNCHRONIZE);
    let (battle, events, rng) = duel(ralts, defender(&dex, ABRA), true, hit_script(0, 9));
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 7);
    assert_eq!(
        count(&events, |e| matches!(
            e,
            BattleEvent::ParalyzedBySynchronize { .. }
        )),
        1,
        "{events:?}"
    );
    assert_eq!(battle.player().status1(), Status1::Paralysed);
    assert_eq!(battle.enemy().status1(), Status1::Paralysed);
}

#[test]
fn a_serene_grace_hit_after_a_faster_refresh_reads_the_cured_status_at_execution() {
    let dex = Dex::new();
    let mut refresher = max_iv_mon(&dex, RATTATA, LEVEL, vec![REFRESH]);
    refresher.set_status1(Status1::Burned);
    let (battle, events, rng) = duel(
        attacker(&dex, DUNSPARCE, THUNDER_SHOCK),
        refresher,
        false,
        hit_script(0, 19),
    );
    rng.assert_exhausted();
    assert_eq!(rng.draws(), 7);
    let cure = events
        .iter()
        .position(|event| matches!(event, BattleEvent::StatusNormal { .. }))
        .expect("Refresh cured the burn first");
    let hit = events.iter().position(is_hit).expect("the hit landed");
    assert!(cure < hit, "{events:?}");
    assert_eq!(events[hit + 1], paralyzed(false, THUNDER_SHOCK));
    assert_eq!(battle.player().status1(), Status1::Paralysed);
}
