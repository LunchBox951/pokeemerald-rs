//! Bulk Up, Calm Mind and Cosmic Power through real turns:
//! `BattleScript_EffectBulkUp`, `_EffectCalmMind` and `_EffectCosmicPower`
//! (`pokeemerald/data/battle_scripts_1.s:2716`-`:2739`, `:2741`-`:2771`,
//! `:2687`-`:2710`) over the shared `ChangeStatBuffs`
//! (`src/battle_script_commands.c:6937`-`:7098`).
//!
//! Each script raises two of the user's stats by one stage in a fixed order.
//! The move fails only when both stats already sit at +6; a single capped
//! stat is skipped silently while the other still rises. There is no accuracy
//! or effect-chance roll, so every RNG script is exact: [`SequenceRng`]
//! panics on an extra draw and `assert_exhausted` fails on a missing one.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{MoveId, SpeciesId};
use battle::{
    Battle, BattleError, BattleEvent, BattlePokemon, ChangedStat, Dex, PlayerAction, StatStage,
    StatStages,
};

const BULK_UP: MoveId = MoveId::BULK_UP;
const CALM_MIND: MoveId = MoveId::CALM_MIND;
const COSMIC_POWER: MoveId = MoveId::COSMIC_POWER;
const SPLASH: MoveId = MoveId::SPLASH;

const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const ZAPDOS: u16 = SpeciesId::ZAPDOS.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];

const MAX: i8 = 6;

/// Each move with its two stats in upstream script order.
const CASES: [(MoveId, ChangedStat, ChangedStat); 3] = [
    (BULK_UP, ChangedStat::Attack, ChangedStat::Defense),
    (CALM_MIND, ChangedStat::SpAttack, ChangedStat::SpDefense),
    (COSMIC_POWER, ChangedStat::Defense, ChangedStat::SpDefense),
];

fn stage(value: i8) -> StatStage {
    StatStage::new(value).unwrap()
}

fn set(stages: &mut StatStages, stat: ChangedStat, value: i8) {
    let value = stage(value);
    match stat {
        ChangedStat::Attack => stages.attack = value,
        ChangedStat::Defense => stages.defense = value,
        ChangedStat::Speed => stages.speed = value,
        ChangedStat::SpAttack => stages.sp_attack = value,
        ChangedStat::SpDefense => stages.sp_defense = value,
        ChangedStat::Accuracy => stages.accuracy = value,
        ChangedStat::Evasion => stages.evasion = value,
    }
}

/// Stages that differ from neutral only in the named stats.
fn stages_with(changes: &[(ChangedStat, i8)]) -> StatStages {
    let mut stages = StatStages::default();
    for &(stat, value) in changes {
        set(&mut stages, stat, value);
    }
    stages
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn rose(by_player: bool, move_id: MoveId, stat: ChangedStat, new_stage: i8) -> BattleEvent {
    BattleEvent::StatRose {
        by_player,
        move_id,
        stat,
        new_stage: stage(new_stage),
        magnitude: 1,
    }
}

fn failed(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::ButItFailed { by_player, move_id }
}

fn splash(by_player: bool) -> [BattleEvent; 2] {
    [
        used(by_player, SPLASH),
        BattleEvent::NothingHappened {
            by_player,
            move_id: SPLASH,
        },
    ]
}

fn booster(
    dex: &Dex,
    move_id: MoveId,
    first: i8,
    second: i8,
    stats: [ChangedStat; 2],
) -> BattlePokemon {
    let mut mon = max_iv_mon(dex, RATTATA, 50, vec![move_id]);
    set(mon.stages_mut(), stats[0], first);
    set(mon.stages_mut(), stats[1], second);
    mon
}

fn bystander(dex: &Dex, species: u16) -> BattlePokemon {
    max_iv_mon(dex, species, 5, vec![SPLASH])
}

/// One turn in which the booster (`user_is_player`) faces a slower Splasher.
struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    rng: SequenceRng,
    user_is_player: bool,
}

impl Turn {
    fn run(user_is_player: bool, user: BattlePokemon, target: BattlePokemon) -> Self {
        assert!(
            user.stats().speed > target.stats().speed,
            "the user must act first and break no Speed tie"
        );
        let (player, enemy) = if user_is_player {
            (user, target)
        } else {
            (target, user)
        };
        let mut rng = SequenceRng::new(script(&[&C, &W]));
        let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        Self {
            battle,
            events,
            rng,
            user_is_player,
        }
    }

    fn user(&self) -> &BattlePokemon {
        if self.user_is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn target(&self) -> &BattlePokemon {
        if self.user_is_player {
            self.battle.enemy()
        } else {
            self.battle.player()
        }
    }
}

/// The move's events followed by the slower target's Splash.
fn expected(user_is_player: bool, move_id: MoveId, outcome: Vec<BattleEvent>) -> Vec<BattleEvent> {
    let mut events = vec![used(user_is_player, move_id)];
    events.extend(outcome);
    events.extend(splash(!user_is_player));
    events
}

#[test]
fn the_fixtures_outspeed_the_bystanders() {
    let dex = Dex::new();
    for species in [ZIGZAGOON, ZAPDOS] {
        assert!(
            max_iv_mon(&dex, RATTATA, 50, vec![SPLASH]).stats().speed
                > bystander(&dex, species).stats().speed
        );
    }
}

#[test]
fn each_move_from_neutral_raises_its_two_stats_by_one_in_upstream_order() {
    for (move_id, first, second) in CASES {
        let dex = Dex::new();
        let turn = Turn::run(
            true,
            booster(&dex, move_id, 0, 0, [first, second]),
            bystander(&dex, ZIGZAGOON),
        );

        assert_eq!(
            turn.events,
            expected(
                true,
                move_id,
                vec![
                    rose(true, move_id, first, 1),
                    rose(true, move_id, second, 1)
                ]
            ),
            "{move_id:?}"
        );
        assert_eq!(
            turn.user().stages(),
            stages_with(&[(first, 1), (second, 1)]),
            "{move_id:?}"
        );
        turn.rng.assert_exhausted();
    }
}

#[test]
fn only_a_pair_of_capped_stats_fails_and_one_capped_stat_is_skipped_silently() {
    for (move_id, first, second) in CASES {
        // (initial first, initial second, events after UsedMove, final first, final second)
        let cases: [(i8, i8, Vec<BattleEvent>, i8, i8); 4] = [
            (MAX, 0, vec![rose(true, move_id, second, 1)], MAX, 1),
            (0, MAX, vec![rose(true, move_id, first, 1)], 1, MAX),
            (MAX, MAX, vec![failed(true, move_id)], MAX, MAX),
            (
                MAX - 1,
                MAX - 1,
                vec![
                    rose(true, move_id, first, MAX),
                    rose(true, move_id, second, MAX),
                ],
                MAX,
                MAX,
            ),
        ];
        for (initial_first, initial_second, outcome, final_first, final_second) in cases {
            let dex = Dex::new();
            let user = booster(
                &dex,
                move_id,
                initial_first,
                initial_second,
                [first, second],
            );
            let pp = user.moves()[0].pp;
            let turn = Turn::run(true, user, bystander(&dex, ZIGZAGOON));
            let label = format!("{move_id:?} from ({initial_first}, {initial_second})");

            assert_eq!(turn.events, expected(true, move_id, outcome), "{label}");
            assert_eq!(
                turn.user().stages(),
                stages_with(&[(first, final_first), (second, final_second)]),
                "{label}"
            );
            assert_eq!(turn.user().moves()[0].pp, pp - 1, "{label}");
            turn.rng.assert_exhausted();
        }
    }
}

#[test]
fn the_move_spends_one_pp_draws_like_a_status_move_and_leaves_the_opponent_alone() {
    for (move_id, first, second) in CASES {
        let dex = Dex::new();
        let user = booster(&dex, move_id, 0, 0, [first, second]);
        let pp = user.moves()[0].pp;
        let target = bystander(&dex, ZIGZAGOON);
        let target_stages = target.stages();
        let target_hp = target.current_hp();

        let turn = Turn::run(true, user, target);

        let baseline = Turn::run(
            true,
            max_iv_mon(&dex, RATTATA, 50, vec![SPLASH]),
            bystander(&dex, ZIGZAGOON),
        );
        assert_eq!(turn.user().moves()[0].pp, pp - 1, "{move_id:?}");
        assert_eq!(turn.rng.draws(), baseline.rng.draws(), "{move_id:?}");
        assert_eq!(turn.target().stages(), target_stages, "{move_id:?}");
        assert_eq!(turn.target().current_hp(), target_hp, "{move_id:?}");
        assert_eq!(turn.user().current_hp(), turn.user().stats().max_hp);
        turn.rng.assert_exhausted();
    }
}

#[test]
fn a_pressure_holder_does_not_double_the_self_targeted_pp_cost() {
    for (move_id, first, second) in CASES {
        let dex = Dex::new();
        let user = booster(&dex, move_id, 0, 0, [first, second]);
        let pp = user.moves()[0].pp;

        let turn = Turn::run(true, user, bystander(&dex, ZAPDOS));

        assert_eq!(turn.user().moves()[0].pp, pp - 1, "{move_id:?}");
        turn.rng.assert_exhausted();
    }
}

#[test]
fn the_enemy_raises_its_own_stats_and_the_events_name_its_side() {
    for (move_id, first, second) in CASES {
        for (initial_first, initial_second, outcome, final_first, final_second) in [
            (
                0,
                0,
                vec![
                    rose(false, move_id, first, 1),
                    rose(false, move_id, second, 1),
                ],
                1,
                1,
            ),
            (MAX, 0, vec![rose(false, move_id, second, 1)], MAX, 1),
            (MAX, MAX, vec![failed(false, move_id)], MAX, MAX),
        ] {
            let dex = Dex::new();
            let enemy = booster(
                &dex,
                move_id,
                initial_first,
                initial_second,
                [first, second],
            );
            let pp = enemy.moves()[0].pp;

            let turn = Turn::run(false, enemy, bystander(&dex, ZIGZAGOON));

            let mut want = vec![used(false, move_id)];
            want.extend(outcome);
            want.extend(splash(true));
            let label = format!("{move_id:?} from ({initial_first}, {initial_second})");
            assert_eq!(
                turn.events[turn.events.len() - want.len()..],
                want,
                "{label}"
            );
            assert_eq!(
                turn.battle.enemy().stages(),
                stages_with(&[(first, final_first), (second, final_second)]),
                "{label}"
            );
            assert_eq!(
                turn.battle.player().stages(),
                StatStages::default(),
                "{label}"
            );
            assert_eq!(turn.battle.enemy().moves()[0].pp, pp - 1, "{label}");
            turn.rng.assert_exhausted();
        }
    }
}

/// Dragon Dance pairs two different stats too, but is a different effect and
/// stays refused with the ordinary-hit error every unported status move gets.
#[test]
fn an_unported_compound_sibling_stays_refused() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![MoveId::DRAGON_DANCE]);
    let mut rng = SequenceRng::new([0]);
    let mut battle = Battle::new(
        dex,
        player,
        bystander(&Dex::new(), ZIGZAGOON),
        false,
        &mut rng,
    )
    .unwrap();
    let turn_error = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap_err();
    assert_eq!(
        turn_error.error(),
        BattleError::NonDamagingMove(MoveId::DRAGON_DANCE)
    );
}
