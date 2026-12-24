//! `SmellingSalt` (`EFFECT_SMELLINGSALT`) through complete turns: a paralysed
//! target takes doubled calculated damage, never doubled base power
//! (`Cmd_damagecalc`, `battle_script_commands.c:1290-1303`), and a connected
//! effective hit cures it as a certain effect that spends no draw
//! (`Cmd_seteffectwithchance`, `:2908-2930`), unless the target faints
//! (`SetMoveEffect`'s `hp == 0` guard, `:2261-2264`).

use crate::common::{max_iv_mon, SequenceRng};
use assets::{Effectiveness, MoveId};
use battle::{
    Battle, BattleEvent, BattlePokemon, Dex, PlayerAction, StatStage, StatStages, Status1,
};

const SMELLING_SALT: MoveId = MoveId::SMELLING_SALT;
const SPLASH: MoveId = MoveId::SPLASH;
const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
const GEODUDE: u16 = 74;
const GASTLY: u16 = 92;

const SETUP: [u16; 3] = [0, 0, 0];
const ACCURACY_HITS: u16 = 0;
const ACCURACY_MISSES_AT_MINUS_ONE: u16 = 99;
const CRIT: u16 = 0;
const NO_CRIT: u16 = 1;
const VARIANCE_MAX: u16 = 0;
const VARIANCE_85_PERCENT: u16 = 15;
const DISCARDED_CHANCE: u16 = 37;
const FULL_PARALYSIS_CANCELS: u16 = 0;

fn cured(by_player: bool) -> BattleEvent {
    BattleEvent::TargetParalysisCured {
        by_player,
        move_id: SMELLING_SALT,
    }
}

fn target(species: u16, level: u8, status: Status1) -> BattlePokemon {
    let mut mon = max_iv_mon(&Dex::new(), species, level, vec![SPLASH]);
    mon.set_status1(status);
    mon
}

fn salt_turn(
    enemy: BattlePokemon,
    player_accuracy: StatStage,
    landing: &[u16],
) -> (Battle, Vec<BattleEvent>, usize) {
    let dex = Dex::new();
    let mut player = max_iv_mon(&dex, RATTATA, 10, vec![SMELLING_SALT]);
    *player.stages_mut() = StatStages {
        accuracy: player_accuracy,
        ..StatStages::default()
    };
    let mut rng = SequenceRng::new([SETUP.as_slice(), landing].concat());
    let mut battle = Battle::new(dex, player, enemy, false, None, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events, rng.draws())
}

fn lands(enemy: BattlePokemon, landing: &[u16]) -> (Battle, Vec<BattleEvent>, usize) {
    salt_turn(enemy, StatStage::default(), landing)
}

fn hit(events: &[BattleEvent]) -> (u32, bool) {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::Hit {
                by_player: true,
                move_id: SMELLING_SALT,
                damage,
                is_critical,
            } => Some((*damage, *is_critical)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no SmellingSalt hit in {events:?}"))
}

fn cure_count(events: &[BattleEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, BattleEvent::TargetParalysisCured { .. }))
        .count()
}

#[test]
fn doubled_calculated_damage_differs_from_doubled_power() {
    let cases = [
        (
            ZIGZAGOON,
            20,
            [ACCURACY_HITS, NO_CRIT, VARIANCE_MAX],
            21,
            false,
            30,
        ),
        (
            ZIGZAGOON,
            20,
            [ACCURACY_HITS, CRIT, VARIANCE_MAX],
            42,
            true,
            9,
        ),
        (
            ZIGZAGOON,
            20,
            [ACCURACY_HITS, NO_CRIT, VARIANCE_85_PERCENT],
            17,
            false,
            34,
        ),
        (
            ZIGZAGOON,
            20,
            [ACCURACY_HITS, CRIT, VARIANCE_85_PERCENT],
            35,
            true,
            16,
        ),
        (
            GEODUDE,
            15,
            [ACCURACY_HITS, NO_CRIT, VARIANCE_MAX],
            7,
            false,
            34,
        ),
        (
            GEODUDE,
            15,
            [ACCURACY_HITS, CRIT, VARIANCE_MAX],
            15,
            true,
            26,
        ),
        (
            GEODUDE,
            15,
            [ACCURACY_HITS, NO_CRIT, VARIANCE_85_PERCENT],
            5,
            false,
            36,
        ),
        (
            GEODUDE,
            15,
            [ACCURACY_HITS, CRIT, VARIANCE_85_PERCENT],
            12,
            true,
            29,
        ),
    ];
    for (species, level, landing, damage, critical, remaining) in cases {
        let (battle, events, draws) = lands(target(species, level, Status1::Paralysed), &landing);

        assert_eq!(hit(&events), (damage, critical), "{species} {landing:?}");
        assert_eq!(
            battle.enemy().current_hp(),
            remaining,
            "{species} {landing:?}"
        );
        assert_eq!(battle.enemy().status1(), Status1::Healthy);
        assert_eq!(cure_count(&events), 1, "{events:?}");
        assert_eq!(draws, 6);
    }
}

#[test]
fn a_resisted_paralysed_hit_reports_effectiveness_before_the_cure() {
    let (_, events, _) = lands(
        target(GEODUDE, 15, Status1::Paralysed),
        &[ACCURACY_HITS, NO_CRIT, VARIANCE_MAX],
    );

    let hit_at = events
        .iter()
        .position(|event| matches!(event, BattleEvent::Hit { .. }))
        .unwrap();
    assert_eq!(
        events[hit_at + 1],
        BattleEvent::TypeEffectiveness {
            by_player: true,
            effectiveness: Effectiveness::NotVeryEffective,
        }
    );
    assert_eq!(events[hit_at + 2], cured(true));
}

#[test]
fn a_healthy_target_takes_ordinary_damage_and_no_cure() {
    let cases = [(ZIGZAGOON, 20, 10, 41), (GEODUDE, 15, 3, 38)];
    for (species, level, damage, remaining) in cases {
        let (battle, events, draws) = lands(
            target(species, level, Status1::Healthy),
            &[ACCURACY_HITS, NO_CRIT, VARIANCE_MAX],
        );

        assert_eq!(hit(&events), (damage, false), "{species}");
        assert_eq!(battle.enemy().current_hp(), remaining, "{species}");
        assert_eq!(cure_count(&events), 0, "{events:?}");
        assert_eq!(draws, 6);
    }
}

#[test]
fn another_primary_status_is_neither_doubled_nor_cured() {
    for status in [Status1::Poisoned, Status1::Burned] {
        let (battle, events, _) = lands(
            target(ZIGZAGOON, 20, status),
            &[ACCURACY_HITS, NO_CRIT, VARIANCE_MAX],
        );

        assert_eq!(hit(&events).0, 10, "{status:?}");
        assert_eq!(battle.enemy().status1(), status);
        assert_eq!(cure_count(&events), 0, "{events:?}");
    }
}

#[test]
fn a_miss_leaves_the_target_paralysed_after_one_move_draw() {
    let (battle, events, draws) = salt_turn(
        target(ZIGZAGOON, 20, Status1::Paralysed),
        StatStage::new(-1).unwrap(),
        &[ACCURACY_MISSES_AT_MINUS_ONE, FULL_PARALYSIS_CANCELS],
    );

    assert!(
        events.contains(&BattleEvent::Missed {
            by_player: true,
            move_id: SMELLING_SALT,
        }),
        "{events:?}"
    );
    assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
    assert_eq!(battle.enemy().status1(), Status1::Paralysed);
    assert_eq!(cure_count(&events), 0);
    assert_eq!(draws, 5);
}

#[test]
fn an_immune_target_spends_the_discarded_chance_draw_and_stays_paralysed() {
    let (battle, events, draws) = lands(
        target(GASTLY, 20, Status1::Paralysed),
        &[
            ACCURACY_HITS,
            NO_CRIT,
            VARIANCE_MAX,
            DISCARDED_CHANCE,
            FULL_PARALYSIS_CANCELS,
        ],
    );

    assert!(
        events.contains(&BattleEvent::NoEffect {
            by_player: true,
            move_id: SMELLING_SALT,
        }),
        "{events:?}"
    );
    assert_eq!(battle.enemy().current_hp(), battle.enemy().stats().max_hp);
    assert_eq!(battle.enemy().status1(), Status1::Paralysed);
    assert_eq!(cure_count(&events), 0);
    assert_eq!(draws, 8);
}

#[test]
fn a_lethal_hit_reports_the_faint_and_no_cure() {
    let mut enemy = target(ZIGZAGOON, 20, Status1::Paralysed);
    enemy.apply_damage(enemy.stats().max_hp - 20);

    let (battle, events, draws) = lands(enemy, &[ACCURACY_HITS, NO_CRIT, VARIANCE_MAX]);

    assert_eq!(hit(&events).0, 20, "{events:?}");
    assert!(events.contains(&BattleEvent::Fainted { by_player: false }));
    assert_eq!(cure_count(&events), 0, "{events:?}");
    assert_eq!(battle.enemy().current_hp(), 0);
    assert_eq!(draws, 6);
}
