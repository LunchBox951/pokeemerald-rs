//! `EFFECT_TRIPLE_KICK` through a real turn
//! (`BattleScript_EffectTripleKick` and `BattleScript_TripleKickLoop`,
//! `data/battle_scripts_1.s:1384`-`:1438`): up to three strikes, each with its
//! own accuracy draw, then a critical and a variance draw at a base power that
//! rises by ten per passed check, one trailing effect-chance draw and no
//! hit-count draw.
//!
//! Every script is exact: `SequenceRng` panics on a missing draw and each test
//! calls `assert_exhausted`, so a draw for a strike that must not run fails
//! here. Damage figures are hand-derived. A max-IV, zero-EV level 60 Rattata
//! has Attack 90 and level 40 Squirtle has Defense 69, so base damage at
//! power `P` is `floor(floor(floor(2 * 60 / 5 + 2) * P * 90 / 69) / 50) + 2`
//! = `floor(26 * P * 90 / 69 / 50) + 2`, which is 8, 15 and 22 at powers 10,
//! 20 and 30. Rattata has no Fighting STAB and Water is neutral to Fighting.

use crate::common::{
    max_iv_mon, max_iv_mon_with_personality, script, SequenceRng, SECONDARY_ABILITY_PERSONALITY,
};
use assets::{AbilityId, Effectiveness, MoveId, SpeciesId, Type};
use battle::{Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, Status1};

const TRIPLE_KICK: MoveId = MoveId::TRIPLE_KICK;
const TACKLE: MoveId = MoveId::TACKLE;

const RATTATA: u16 = 19;
const SQUIRTLE: u16 = 7;
const GASTLY: u16 = 92;
const SHROOMISH: u16 = 306;
const CARVANHA: u16 = 330;
const ANORITH: u16 = 390;
const KECLEON: u16 = 317;

/// The constructor's turn-number seed, the turn refresh and the enemy's move
/// choice; the attacker is faster, so no order draw.
const TURN_SETUP: [u16; 3] = [0, 0, 0];
/// A neutral-stage accuracy draw of 90 misses a 90-accuracy move.
const MISS: [u16; 1] = [90];
/// Accuracy passes, no critical hit, full variance.
const HIT: [u16; 3] = [0, 1, 0];
/// The trailing discarded effect-chance draw.
const EFFECT_CHANCE: [u16; 1] = [0];
/// The slower enemy's Tackle: accuracy, crit, variance, effect chance.
const ENEMY_TACKLE: [u16; 4] = [0, 1, 0, 0];
const ENEMY_TACKLE_DAMAGE: u32 = 12;

const SPORE_TRIGGERS: u16 = 0;
const SELECTS_SLEEP: u16 = 1;
const SLEEP_FIVE_TURNS: u16 = 3;
const SPORE_DOES_NOT_TRIGGER: u16 = 1;

fn kicker(dex: &Dex) -> BattlePokemon {
    max_iv_mon(dex, RATTATA, 60, vec![TRIPLE_KICK])
}

fn defender(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, 40, vec![TACKLE])
}

fn with_hp(mut mon: BattlePokemon, hp: u32) -> BattlePokemon {
    mon.apply_damage(mon.stats().max_hp - hp);
    mon
}

fn take_turn(
    player: BattlePokemon,
    enemy: BattlePokemon,
    dex: Dex,
    draws: &[u16],
) -> (Battle, Vec<BattleEvent>) {
    let mut rng = SequenceRng::new(draws.iter().copied());
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn kick(damage: u32, is_critical: bool) -> BattleEvent {
    BattleEvent::Hit {
        by_player: true,
        move_id: TRIPLE_KICK,
        damage,
        is_critical,
    }
}

fn count(hits: u8) -> BattleEvent {
    BattleEvent::MultiHit {
        by_player: true,
        move_id: TRIPLE_KICK,
        hits,
    }
}

fn enemy_tackle() -> [BattleEvent; 2] {
    [
        used(false, TACKLE),
        BattleEvent::Hit {
            by_player: false,
            move_id: TACKLE,
            damage: ENEMY_TACKLE_DAMAGE,
            is_critical: false,
        },
    ]
}

fn events_of(head: &[BattleEvent], tail: &[BattleEvent]) -> Vec<BattleEvent> {
    [head, tail].concat()
}

/// Zero to three landed strikes: the series stops at the first miss, the miss
/// after a landed strike goes unreported, and the hit count follows the
/// strikes that landed. The draws never include a count draw.
#[test]
fn a_miss_ends_the_series_at_each_position() {
    struct Case {
        name: &'static str,
        draws: Vec<u16>,
        strikes: Vec<u32>,
        enemy_hp_lost: u32,
        report: Vec<BattleEvent>,
    }
    let cases = [
        Case {
            name: "miss on the first strike",
            draws: script(&[&TURN_SETUP, &MISS, &EFFECT_CHANCE, &ENEMY_TACKLE]),
            strikes: vec![],
            enemy_hp_lost: 0,
            report: vec![BattleEvent::Missed {
                by_player: true,
                move_id: TRIPLE_KICK,
            }],
        },
        Case {
            name: "miss on the second strike",
            draws: script(&[&TURN_SETUP, &HIT, &MISS, &EFFECT_CHANCE, &ENEMY_TACKLE]),
            strikes: vec![8],
            enemy_hp_lost: 8,
            report: vec![kick(8, false), count(1)],
        },
        Case {
            name: "miss on the third strike",
            draws: script(&[
                &TURN_SETUP,
                &HIT,
                &HIT,
                &MISS,
                &EFFECT_CHANCE,
                &ENEMY_TACKLE,
            ]),
            strikes: vec![8, 15],
            enemy_hp_lost: 23,
            report: vec![kick(8, false), kick(15, false), count(2)],
        },
        Case {
            name: "all three strikes land",
            draws: script(&[&TURN_SETUP, &HIT, &HIT, &HIT, &EFFECT_CHANCE, &ENEMY_TACKLE]),
            strikes: vec![8, 15, 22],
            enemy_hp_lost: 45,
            report: vec![kick(8, false), kick(15, false), kick(22, false), count(3)],
        },
    ];
    for case in cases {
        let dex = Dex::new();
        let enemy = defender(&dex, SQUIRTLE);
        let enemy_hp = enemy.current_hp();
        let player = kicker(&dex);
        let player_hp = player.current_hp();
        let (battle, events) = take_turn(player, enemy, dex, &case.draws);

        let expected = events_of(
            &events_of(&[used(true, TRIPLE_KICK)], &case.report),
            &enemy_tackle(),
        );
        assert_eq!(events, expected, "{}", case.name);
        assert_eq!(
            case.strikes.iter().sum::<u32>(),
            case.enemy_hp_lost,
            "{}",
            case.name
        );
        assert_eq!(
            battle.enemy().current_hp(),
            enemy_hp - case.enemy_hp_lost,
            "{}",
            case.name
        );
        assert_eq!(
            battle.player().current_hp(),
            player_hp - ENEMY_TACKLE_DAMAGE,
            "{}",
            case.name
        );
        assert_eq!(battle.player().moves()[0].pp, 9, "{}", case.name);
    }
}

/// A critical hit doubles that strike's base damage before its own variance
/// roll; the power still rises on every strike. Variance of 15 gives 85% and 7
/// gives 93%.
#[test]
fn each_strike_draws_its_own_critical_and_variance() {
    let dex = Dex::new();
    let draws = script(&[
        &TURN_SETUP,
        &[89, 1, 0],
        &[0, 0, 15],
        &[0, 1, 7],
        &EFFECT_CHANCE,
        &ENEMY_TACKLE,
    ]);
    let enemy = defender(&dex, SQUIRTLE);
    let enemy_hp = enemy.current_hp();
    let (battle, events) = take_turn(kicker(&dex), enemy, dex, &draws);

    // Power 20 deals 15, doubled to 30 and then 85% = 25; power 30 deals 22 at
    // 93% = 20.
    assert_eq!(
        events,
        events_of(
            &[
                used(true, TRIPLE_KICK),
                kick(8, false),
                kick(25, true),
                kick(20, false),
                count(3),
            ],
            &enemy_tackle(),
        )
    );
    assert_eq!(battle.enemy().current_hp(), enemy_hp - 53);
}

/// The target faints on strike one, two or three: the unused strikes spend no
/// draw, the count reports the landed strikes and the faint follows it.
#[test]
fn a_target_faint_stops_the_unused_strikes_and_their_draws() {
    for (target_hp, losses) in [(1, vec![1]), (9, vec![8, 1]), (24, vec![8, 15, 1])] {
        let dex = Dex::new();
        let enemy = with_hp(defender(&dex, SQUIRTLE), target_hp);
        let mut groups: Vec<&[u16]> = vec![&TURN_SETUP];
        for _ in &losses {
            groups.push(&HIT);
        }
        groups.push(&EFFECT_CHANCE);
        let (battle, events) = take_turn(kicker(&dex), enemy, dex, &script(&groups));

        let strikes: Vec<BattleEvent> = losses.iter().map(|&loss| kick(loss, false)).collect();
        let hits = u8::try_from(losses.len()).unwrap();
        let expected = events_of(
            &events_of(&[used(true, TRIPLE_KICK)], &strikes),
            &[
                count(hits),
                BattleEvent::Fainted { by_player: false },
                BattleEvent::Ended(BattleOutcome::PlayerWon),
            ],
        );
        let without_experience: Vec<BattleEvent> = events
            .into_iter()
            .filter(|event| !matches!(event, BattleEvent::ExpGained { .. }))
            .collect();
        assert_eq!(without_experience, expected, "target hp {target_hp}");
        assert!(battle.enemy().is_fainted());
    }
}

/// Fighting cannot hit a Ghost. The passed accuracy check still spends its
/// critical and variance draws before the script notices, then the single
/// effect-chance draw; no strike, count or contact draw follows.
#[test]
fn a_ghost_target_spends_accuracy_critical_variance_and_the_effect_chance() {
    let dex = Dex::new();
    let enemy = defender(&dex, GASTLY);
    let enemy_hp = enemy.current_hp();
    let draws = script(&[&TURN_SETUP, &HIT, &EFFECT_CHANCE, &ENEMY_TACKLE]);
    let (battle, events) = take_turn(kicker(&dex), enemy, dex, &draws);

    assert_eq!(events[0], used(true, TRIPLE_KICK));
    assert_eq!(
        events[1],
        BattleEvent::NoEffect {
            by_player: true,
            move_id: TRIPLE_KICK
        }
    );
    assert_eq!(events.len(), 4, "{events:?}");
    assert_eq!(battle.enemy().current_hp(), enemy_hp);
}

/// A failed first accuracy check against a Ghost reports the immunity, not a
/// plain miss, and spends only the accuracy and effect-chance draws.
#[test]
fn a_failed_accuracy_check_against_a_ghost_reports_no_effect() {
    let dex = Dex::new();
    let enemy = defender(&dex, GASTLY);
    let draws = script(&[&TURN_SETUP, &MISS, &EFFECT_CHANCE, &ENEMY_TACKLE]);
    let (_battle, events) = take_turn(kicker(&dex), enemy, dex, &draws);

    assert_eq!(
        events[1],
        BattleEvent::NoEffect {
            by_player: true,
            move_id: TRIPLE_KICK
        }
    );
    assert_eq!(events.len(), 4, "{events:?}");
}

/// Triple Kick makes contact: Effect Spore's sleep after the first strike
/// stops the series without a draw for the second strike, and the first
/// strike's count is reported.
#[test]
fn contact_induced_sleep_stops_the_series_after_one_strike() {
    let dex = Dex::new();
    let enemy = defender(&dex, SHROOMISH);
    assert_eq!(enemy.ability(), AbilityId::EFFECT_SPORE);
    let enemy_hp = enemy.current_hp();
    let draws = script(&[
        &TURN_SETUP,
        &HIT,
        &[SPORE_TRIGGERS, SELECTS_SLEEP, SLEEP_FIVE_TURNS],
        &EFFECT_CHANCE,
        &ENEMY_TACKLE,
    ]);
    let (battle, events) = take_turn(kicker(&dex), enemy, dex, &draws);

    assert_eq!(battle.player().status1(), Status1::Asleep { turns: 5 });
    assert_eq!(battle.enemy().current_hp(), enemy_hp - 9);
    assert_eq!(
        events[..4],
        [
            used(true, TRIPLE_KICK),
            kick(9, false),
            BattleEvent::AsleepByEffectSpore {
                by_player: true,
                move_id: TRIPLE_KICK
            },
            count(1),
        ]
    );
}

/// Contact abilities run once per landed strike and not again after the move:
/// three non-triggering Effect Spore rolls, one per strike.
#[test]
fn a_contact_ability_rolls_once_per_landed_strike() {
    let dex = Dex::new();
    let enemy = defender(&dex, SHROOMISH);
    let enemy_hp = enemy.current_hp();
    let draws = script(&[
        &TURN_SETUP,
        &HIT,
        &[SPORE_DOES_NOT_TRIGGER],
        &HIT,
        &[SPORE_DOES_NOT_TRIGGER],
        &HIT,
        &[SPORE_DOES_NOT_TRIGGER],
        &EFFECT_CHANCE,
        &ENEMY_TACKLE,
    ]);
    let (battle, events) = take_turn(kicker(&dex), enemy, dex, &draws);

    assert_eq!(battle.enemy().current_hp(), enemy_hp - (9 + 16 + 23));
    assert_eq!(battle.player().status1(), Status1::Healthy);
    assert_eq!(events[4], count(3));
}

/// Rough Skin's recoil knocks a one-HP attacker out after the first strike:
/// the next loop entry skips the count message, but the final effect-chance
/// draw is still spent.
#[test]
fn an_attacker_fainting_to_contact_ends_the_series_without_a_count() {
    let dex = Dex::new();
    let player = with_hp(kicker(&dex), 1);
    let enemy = defender(&dex, CARVANHA);
    assert_eq!(enemy.ability(), AbilityId::ROUGH_SKIN);
    let enemy_hp = enemy.current_hp();
    let draws = script(&[&TURN_SETUP, &HIT, &EFFECT_CHANCE]);
    let (battle, events) = take_turn(player, enemy, dex, &draws);

    assert_eq!(
        events[..5],
        [
            used(true, TRIPLE_KICK),
            kick(32, false),
            BattleEvent::RoughSkinDamage {
                by_player: true,
                move_id: TRIPLE_KICK,
                damage: 1
            },
            BattleEvent::Fainted { by_player: true },
            BattleEvent::Ended(BattleOutcome::PlayerLost),
        ]
    );
    assert_eq!(events.len(), 5, "{events:?}");
    assert_eq!(battle.enemy().current_hp(), enemy_hp - 32);
}

/// The attacker is checked only when the loop is re-entered: an attacker that
/// faints to the third strike's contact damage still reports its count, but
/// one that faints to the second strike does not run a third.
#[test]
fn an_attacker_fainting_on_the_last_strike_still_reports_the_count() {
    let dex = Dex::new();
    let player = with_hp(kicker(&dex), 14);
    let enemy = defender(&dex, CARVANHA);
    let draws = script(&[&TURN_SETUP, &HIT, &HIT, &EFFECT_CHANCE]);
    let (battle, events) = take_turn(player, enemy, dex, &draws);
    assert!(battle.player().is_fainted());
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::MultiHit { .. })),
        "{events:?}"
    );

    let dex = Dex::new();
    let player = with_hp(kicker(&dex), 21);
    let enemy = defender(&dex, CARVANHA);
    let draws = script(&[&TURN_SETUP, &HIT, &HIT, &HIT, &EFFECT_CHANCE]);
    let (battle, events) = take_turn(player, enemy, dex, &draws);
    assert!(battle.player().is_fainted());
    let faint = events
        .iter()
        .position(|event| *event == BattleEvent::Fainted { by_player: true })
        .unwrap();
    let report = events.iter().position(|event| *event == count(3)).unwrap();
    assert!(faint < report, "{events:?}");
}

/// Battle Armor suppresses the critical draw of every strike.
#[test]
fn battle_armor_removes_the_critical_draw_from_every_strike() {
    let dex = Dex::new();
    let enemy = defender(&dex, ANORITH);
    assert_eq!(enemy.ability(), AbilityId::BATTLE_ARMOR);
    let draws = script(&[
        &TURN_SETUP,
        &[0, 0],
        &[0, 0],
        &[0, 0],
        &EFFECT_CHANCE,
        &ENEMY_TACKLE,
    ]);
    let (_battle, events) = take_turn(kicker(&dex), enemy, dex, &draws);

    let strikes: Vec<&BattleEvent> = events
        .iter()
        .filter(|event| {
            matches!(
                event,
                BattleEvent::Hit {
                    by_player: true,
                    is_critical: false,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(strikes.len(), 3, "{events:?}");
}

/// Color Change retypes the target after the first strike, but a later miss
/// leaves the first strike's super effective result to be reported.
#[test]
fn a_later_miss_keeps_the_last_strikes_type_matchup() {
    let dex = Dex::new();
    let enemy = defender(&dex, KECLEON);
    assert_eq!(enemy.ability(), AbilityId::COLOR_CHANGE);
    let draws = script(&[&TURN_SETUP, &HIT, &MISS, &EFFECT_CHANCE, &ENEMY_TACKLE]);
    let (battle, events) = take_turn(kicker(&dex), enemy, dex, &draws);

    // Fighting is strictly super effective against the Normal Kecleon, and it
    // has taken the Fighting type by the time the second check misses.
    assert_eq!(battle.enemy().types(), [Type::Fighting, Type::Fighting]);
    assert_eq!(
        events[..5],
        [
            used(true, TRIPLE_KICK),
            kick(16, false),
            BattleEvent::TypeChanged {
                by_player: true,
                move_id: TRIPLE_KICK,
                new_type: Type::Fighting
            },
            BattleEvent::TypeEffectiveness {
                by_player: true,
                effectiveness: Effectiveness::SuperEffective
            },
            count(1),
        ]
    );
}

/// A Trace-copied Wonder Guard blocks a strike that is not super effective
/// after its accuracy check passed. The script counts every passed check, so
/// the blocked attempt is still reported as one strike with no HP lost.
#[test]
fn wonder_guard_after_a_passed_check_counts_one_strike_and_deals_nothing() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, SpeciesId::SHEDINJA.0, 60, vec![TRIPLE_KICK]);
    let ralts = max_iv_mon_with_personality(
        &dex,
        SpeciesId::RALTS.0,
        40,
        vec![MoveId::SPLASH],
        SECONDARY_ABILITY_PERSONALITY,
    );
    assert_eq!(ralts.ability(), AbilityId::TRACE);
    assert!(player.stats().speed > ralts.stats().speed);
    let draws = script(&[&TURN_SETUP, &HIT, &EFFECT_CHANCE]);
    let (battle, events) = take_turn(player, ralts, dex, &draws);

    assert_eq!(battle.enemy().ability(), AbilityId::WONDER_GUARD);
    assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
    assert!(
        !events.iter().any(|event| matches!(
            event,
            BattleEvent::Hit {
                by_player: true,
                ..
            }
        )),
        "{events:?}"
    );
    assert!(
        events.contains(&BattleEvent::TypeEffectiveness {
            by_player: true,
            effectiveness: Effectiveness::NotVeryEffective
        }),
        "{events:?}"
    );
    assert!(events.contains(&count(1)), "{events:?}");
}
