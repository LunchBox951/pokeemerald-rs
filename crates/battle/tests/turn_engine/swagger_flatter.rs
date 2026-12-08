//! Swagger and Flatter through real turns: `BattleScript_EffectSwagger`
//! (`pokeemerald/data/battle_scripts_1.s:1608`-`:1629`) and
//! `BattleScript_EffectFlatter` (`:2151`-`:2172`), whose combined failure is
//! `Cmd_jumpifconfusedandstatmaxed` (`src/battle_script_commands.c:8571`-
//! `:8578`).
//!
//! The target is always the faster battler, so it acts before the user and
//! its Splash draws nothing; a confusion the move installs keeps its rolled
//! duration to the end of the turn. A pre-confused target adds one decrement
//! and one coin draw ahead of the move. Every RNG script is exact:
//! [`SequenceRng`] panics on an extra draw and `assert_exhausted` fails on a
//! missing one.

use crate::common::{max_iv_mon, script, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{Battle, BattleEvent, BattlePokemon, ChangedStat, Dex, PlayerAction, StatStage};

const SPLASH: MoveId = MoveId::SPLASH;
const RATTATA: u16 = SpeciesId::RATTATA.0;
const ZIGZAGOON: u16 = SpeciesId::ZIGZAGOON.0;
const SPINDA: u16 = SpeciesId::SPINDA.0;

/// The constructor's turn-number seed; no Speed tie, so no order draw.
const C: [u16; 1] = [0];
/// A public turn's seed draw plus the wild enemy's one-slot move choice.
const W: [u16; 2] = [0, 0];
/// The target's confusion coin: odd lets its Splash proceed.
const COIN_CONTINUES: u16 = 1;

/// Swagger's accuracy is 90: draw 89 rolls 90 and hits, draw 90 misses.
const SWAGGER_HIT: u16 = 89;
const SWAGGER_MISS: u16 = 90;
/// Flatter's accuracy 100 at stage -1 is 75: draw 74 hits, draw 75 misses.
const FLATTER_HIT_AT_75: u16 = 74;
const FLATTER_MISS_AT_75: u16 = 75;

const MOVES: [MoveId; 2] = [MoveId::SWAGGER, MoveId::FLATTER];
const BOTH_SIDES: [bool; 2] = [true, false];

/// The confusion turns a target starts with when the case is pre-confused.
const PRE_CONFUSION: u8 = 3;

fn stage(value: i8) -> StatStage {
    StatStage::new(value).unwrap()
}

fn raised_stat(move_id: MoveId) -> ChangedStat {
    if move_id == MoveId::SWAGGER {
        ChangedStat::Attack
    } else {
        ChangedStat::SpAttack
    }
}

fn magnitude(move_id: MoveId) -> u8 {
    if move_id == MoveId::SWAGGER {
        2
    } else {
        1
    }
}

fn stage_for(mon: &BattlePokemon, stat: ChangedStat) -> StatStage {
    match stat {
        ChangedStat::Attack => mon.stages().attack,
        ChangedStat::SpAttack => mon.stages().sp_attack,
        _ => unreachable!("Swagger and Flatter raise only Attack and Special Attack"),
    }
}

fn set_stage_for(mon: &mut BattlePokemon, stat: ChangedStat, value: i8) {
    match stat {
        ChangedStat::Attack => mon.stages_mut().attack = stage(value),
        ChangedStat::SpAttack => mon.stages_mut().sp_attack = stage(value),
        _ => unreachable!("Swagger and Flatter raise only Attack and Special Attack"),
    }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn rose(user_is_player: bool, move_id: MoveId, new_stage: i8) -> BattleEvent {
    BattleEvent::TargetStatRose {
        by_player: user_is_player,
        move_id,
        stat: raised_stat(move_id),
        new_stage: stage(new_stage),
        magnitude: magnitude(move_id),
    }
}

fn confused_by(user_is_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::ConfusionInflicted {
        by_player: user_is_player,
        move_id,
    }
}

fn own_tempo(user_is_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::OwnTempoProtected {
        by_player: user_is_player,
        move_id,
    }
}

fn failed(user_is_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player: user_is_player,
        move_id,
    }
}

fn missed(user_is_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::Missed {
        by_player: user_is_player,
        move_id,
    }
}

fn splash(is_player: bool) -> Vec<BattleEvent> {
    vec![
        used(is_player, SPLASH),
        BattleEvent::NothingHappened {
            by_player: is_player,
            move_id: SPLASH,
        },
    ]
}

/// What the target does before the user acts: a pre-confused target ticks its
/// confusion and passes the coin, then splashes.
fn target_action(target_is_player: bool, preconfused: bool) -> Vec<BattleEvent> {
    let mut events = Vec::new();
    if preconfused {
        events.push(BattleEvent::Confused {
            by_player: target_is_player,
        });
    }
    events.extend(splash(target_is_player));
    events
}

/// The target's starting condition and the user's accuracy stage.
#[derive(Clone, Copy)]
struct Setup {
    move_id: MoveId,
    user_is_player: bool,
    target_species: u16,
    /// The target's stage in the stat the move raises.
    target_stage: i8,
    confusion: Option<u8>,
    accuracy_stage: i8,
}

impl Setup {
    fn new(move_id: MoveId, user_is_player: bool) -> Self {
        Self {
            move_id,
            user_is_player,
            target_species: ZIGZAGOON,
            target_stage: 0,
            confusion: None,
            accuracy_stage: 0,
        }
    }

    fn preconfused(mut self) -> Self {
        self.confusion = Some(PRE_CONFUSION);
        self
    }

    fn own_tempo(mut self) -> Self {
        self.target_species = SPINDA;
        self
    }

    fn at_stage(mut self, value: i8) -> Self {
        self.target_stage = value;
        self
    }

    fn maxed(self) -> Self {
        self.at_stage(6)
    }

    fn accuracy(mut self, value: i8) -> Self {
        self.accuracy_stage = value;
        self
    }

    /// The draws a target with this setup takes before the user acts.
    fn target_prefix(self) -> &'static [u16] {
        if self.confusion.is_some() {
            &[COIN_CONTINUES]
        } else {
            &[]
        }
    }
}

struct Turn {
    battle: Battle,
    events: Vec<BattleEvent>,
    setup: Setup,
}

impl Turn {
    /// `draws` is the script the user's move takes after the target's own
    /// confusion coin, which [`Setup::target_prefix`] supplies.
    fn run(setup: Setup, draws: &[u16]) -> Self {
        let dex = Dex::new();
        let mut user = max_iv_mon(&dex, RATTATA, 5, vec![setup.move_id]);
        user.stages_mut().accuracy = stage(setup.accuracy_stage);
        let mut target = max_iv_mon(&dex, setup.target_species, 50, vec![SPLASH]);
        assert!(
            user.stats().speed < target.stats().speed,
            "the target must act first"
        );
        set_stage_for(&mut target, raised_stat(setup.move_id), setup.target_stage);
        if let Some(turns) = setup.confusion {
            target.volatiles_mut().set_confusion(turns);
        }
        let (player, enemy) = if setup.user_is_player {
            (user, target)
        } else {
            (target, user)
        };
        let mut rng = SequenceRng::new(script(&[&C, &W, setup.target_prefix(), draws]));
        let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();
        rng.assert_exhausted();
        Self {
            battle,
            events,
            setup,
        }
    }

    fn target(&self) -> &BattlePokemon {
        if self.setup.user_is_player {
            self.battle.enemy()
        } else {
            self.battle.player()
        }
    }

    fn user(&self) -> &BattlePokemon {
        if self.setup.user_is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn target_stage(&self) -> StatStage {
        stage_for(self.target(), raised_stat(self.setup.move_id))
    }

    fn target_landed(&self) -> LastLandedMove {
        let side = if self.setup.user_is_player {
            BattlerSide::Enemy
        } else {
            BattlerSide::Player
        };
        self.battle.battler_state(side).last_landed_move()
    }

    fn expected(&self, move_events: Vec<BattleEvent>) -> Vec<BattleEvent> {
        let mut events = target_action(!self.setup.user_is_player, self.setup.confusion.is_some());
        events.push(used(self.setup.user_is_player, self.setup.move_id));
        events.extend(move_events);
        events
    }

    fn assert_user_untouched_but_for_pp(&self) {
        let user = self.user();
        assert_eq!(user.moves()[0].pp, 14, "{:?}", self.events);
        assert_eq!(user.current_hp(), user.stats().max_hp);
        assert_eq!(user.stages().attack, stage(0));
        assert_eq!(user.stages().sp_attack, stage(0));
        assert!(!user.volatiles().confused());
        assert_eq!(self.target().current_hp(), self.target().stats().max_hp);
    }
}

#[test]
fn the_fixtures_are_ordered_and_carry_the_abilities_the_cases_name() {
    let dex = Dex::new();
    let user = max_iv_mon(&dex, RATTATA, 5, vec![MoveId::SWAGGER]);
    for species in [ZIGZAGOON, SPINDA] {
        assert!(user.stats().speed < max_iv_mon(&dex, species, 50, vec![SPLASH]).stats().speed);
    }
    assert_eq!(
        max_iv_mon(&dex, SPINDA, 50, vec![SPLASH]).ability(),
        AbilityId::OWN_TEMPO
    );
    assert_ne!(
        max_iv_mon(&dex, ZIGZAGOON, 50, vec![SPLASH]).ability(),
        AbilityId::OWN_TEMPO
    );
}

#[test]
fn a_fresh_target_is_raised_then_confused_with_each_duration_draw() {
    for move_id in MOVES {
        for user_is_player in BOTH_SIDES {
            for draw in 0..4 {
                let turn = Turn::run(Setup::new(move_id, user_is_player), &[0, draw]);

                assert_eq!(
                    turn.events,
                    turn.expected(vec![
                        rose(
                            user_is_player,
                            move_id,
                            i8::try_from(magnitude(move_id)).unwrap()
                        ),
                        confused_by(user_is_player, move_id),
                    ]),
                    "{move_id:?} user_is_player={user_is_player} draw={draw}"
                );
                assert_eq!(
                    turn.target().volatiles().confusion_turns,
                    u8::try_from(draw).unwrap() + 2
                );
                assert_eq!(
                    turn.target_landed(),
                    LastLandedMove::Move(move_id),
                    "a raise that lands leaves the move recorded"
                );
                turn.assert_user_untouched_but_for_pp();
            }
        }
    }
}

#[test]
fn the_duration_draw_follows_the_accuracy_draw_not_the_other_way_round() {
    let turn = Turn::run(Setup::new(MoveId::SWAGGER, true), &[SWAGGER_HIT, 2]);

    assert_eq!(turn.target().volatiles().confusion_turns, 4);
}

#[test]
fn a_raise_that_overshoots_saturates_at_plus_six_and_still_reports_the_requested_size() {
    for move_id in MOVES {
        for user_is_player in BOTH_SIDES {
            let turn = Turn::run(Setup::new(move_id, user_is_player).at_stage(5), &[0, 3]);

            assert_eq!(
                turn.events,
                turn.expected(vec![
                    rose(user_is_player, move_id, 6),
                    confused_by(user_is_player, move_id),
                ]),
                "{move_id:?} user_is_player={user_is_player}"
            );
            assert_eq!(turn.target_stage(), stage(6));
            assert_eq!(turn.target().volatiles().confusion_turns, 5);
            assert_eq!(turn.target_landed(), LastLandedMove::Move(move_id));
            turn.assert_user_untouched_but_for_pp();
        }
    }
}

#[test]
fn a_maxed_stat_alone_stays_silent_while_confusion_still_lands() {
    for move_id in MOVES {
        for user_is_player in BOTH_SIDES {
            let turn = Turn::run(Setup::new(move_id, user_is_player).maxed(), &[0, 2]);

            assert_eq!(
                turn.events,
                turn.expected(vec![confused_by(user_is_player, move_id)]),
                "{move_id:?} user_is_player={user_is_player}"
            );
            assert_eq!(turn.target_stage(), stage(6));
            assert_eq!(turn.target().volatiles().confusion_turns, 4);
            assert_eq!(
                turn.target_landed(),
                LastLandedMove::Unavailable,
                "the silent cap sets the no-effect flag even though confusion landed"
            );
            turn.assert_user_untouched_but_for_pp();
        }
    }
}

#[test]
fn an_already_confused_target_gets_the_raise_alone_without_a_duration_draw() {
    for move_id in MOVES {
        for user_is_player in BOTH_SIDES {
            let turn = Turn::run(Setup::new(move_id, user_is_player).preconfused(), &[0]);

            assert_eq!(
                turn.events,
                turn.expected(vec![rose(
                    user_is_player,
                    move_id,
                    i8::try_from(magnitude(move_id)).unwrap()
                )]),
                "{move_id:?} user_is_player={user_is_player}"
            );
            assert_eq!(
                turn.target().volatiles().confusion_turns,
                PRE_CONFUSION - 1,
                "only the target's own tick changed the duration"
            );
            assert_eq!(turn.target_landed(), LastLandedMove::Move(move_id));
            turn.assert_user_untouched_but_for_pp();
        }
    }
}

#[test]
fn confusion_and_a_maxed_stat_together_fail_the_move() {
    for move_id in MOVES {
        for user_is_player in BOTH_SIDES {
            let turn = Turn::run(
                Setup::new(move_id, user_is_player).maxed().preconfused(),
                &[0],
            );

            assert_eq!(
                turn.events,
                turn.expected(vec![failed(user_is_player, move_id)]),
                "{move_id:?} user_is_player={user_is_player}"
            );
            assert_eq!(turn.target_stage(), stage(6));
            assert_eq!(turn.target().volatiles().confusion_turns, PRE_CONFUSION - 1);
            assert_eq!(turn.target_landed(), LastLandedMove::Unavailable);
            turn.assert_user_untouched_but_for_pp();
        }
    }
}

#[test]
fn own_tempo_keeps_the_raise_and_blocks_the_confusion() {
    for move_id in MOVES {
        for user_is_player in BOTH_SIDES {
            let turn = Turn::run(Setup::new(move_id, user_is_player).own_tempo(), &[0]);

            assert_eq!(
                turn.events,
                turn.expected(vec![
                    rose(
                        user_is_player,
                        move_id,
                        i8::try_from(magnitude(move_id)).unwrap()
                    ),
                    own_tempo(user_is_player, move_id),
                ]),
                "{move_id:?} user_is_player={user_is_player}"
            );
            assert!(!turn.target().volatiles().confused());
            assert_eq!(
                turn.target_landed(),
                LastLandedMove::Move(move_id),
                "Own Tempo's block leaves the result flags alone"
            );
            turn.assert_user_untouched_but_for_pp();
        }
    }
}

#[test]
fn own_tempo_with_a_maxed_stat_announces_only_the_ability() {
    for move_id in MOVES {
        for user_is_player in BOTH_SIDES {
            let turn = Turn::run(
                Setup::new(move_id, user_is_player).own_tempo().maxed(),
                &[0],
            );

            assert_eq!(
                turn.events,
                turn.expected(vec![own_tempo(user_is_player, move_id)]),
                "{move_id:?} user_is_player={user_is_player}"
            );
            assert!(!turn.target().volatiles().confused());
            assert_eq!(turn.target_landed(), LastLandedMove::Unavailable);
            turn.assert_user_untouched_but_for_pp();
        }
    }
}

/// One accuracy-threshold pair: the move, the user's accuracy stage, and the
/// draws that hit and miss.
struct Threshold {
    move_id: MoveId,
    accuracy_stage: i8,
    hit: u16,
    miss: u16,
}

const THRESHOLDS: [Threshold; 2] = [
    Threshold {
        move_id: MoveId::SWAGGER,
        accuracy_stage: 0,
        hit: SWAGGER_HIT,
        miss: SWAGGER_MISS,
    },
    Threshold {
        move_id: MoveId::FLATTER,
        accuracy_stage: -1,
        hit: FLATTER_HIT_AT_75,
        miss: FLATTER_MISS_AT_75,
    },
];

#[test]
fn accuracy_decides_hit_and_miss_at_each_moves_threshold() {
    for threshold in &THRESHOLDS {
        for user_is_player in BOTH_SIDES {
            let setup =
                Setup::new(threshold.move_id, user_is_player).accuracy(threshold.accuracy_stage);

            let hit = Turn::run(setup, &[threshold.hit, 0]);
            assert!(
                hit.events
                    .contains(&confused_by(user_is_player, threshold.move_id)),
                "{:?}: {:?}",
                threshold.move_id,
                hit.events
            );

            let miss = Turn::run(setup, &[threshold.miss]);
            assert_eq!(
                miss.events,
                miss.expected(vec![missed(user_is_player, threshold.move_id)]),
                "{:?}",
                threshold.move_id
            );
        }
    }
}

#[test]
fn a_miss_stops_before_the_raise_the_ability_and_the_combined_failure() {
    for threshold in &THRESHOLDS {
        let move_id = threshold.move_id;
        for user_is_player in BOTH_SIDES {
            let base = Setup::new(move_id, user_is_player).accuracy(threshold.accuracy_stage);
            for setup in [
                base,
                base.own_tempo(),
                base.maxed().preconfused(),
                base.preconfused(),
            ] {
                let turn = Turn::run(setup, &[threshold.miss]);

                assert_eq!(
                    turn.events,
                    turn.expected(vec![missed(user_is_player, move_id)]),
                    "{move_id:?} user_is_player={user_is_player}"
                );
                assert_eq!(turn.target_stage(), stage(setup.target_stage));
                assert_eq!(turn.target_landed(), LastLandedMove::Unavailable);
                turn.assert_user_untouched_but_for_pp();
            }
        }
    }
}

#[test]
fn a_faster_user_installs_confusion_that_the_target_then_ticks_through() {
    let dex = Dex::new();
    let user = max_iv_mon(&dex, RATTATA, 50, vec![MoveId::SWAGGER]);
    let target = max_iv_mon(&dex, ZIGZAGOON, 5, vec![SPLASH]);
    assert!(user.stats().speed > target.stats().speed);
    // Accuracy, duration residue 0 -> 2 turns, then the target's tick
    // (2 -> 1) and an odd coin before its Splash.
    let mut rng = SequenceRng::new(script(&[&C, &W, &[0, 0], &[COIN_CONTINUES]]));
    let mut battle = Battle::new(dex, user, target, false, &mut rng).unwrap();

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    let mut expected = vec![
        used(true, MoveId::SWAGGER),
        rose(true, MoveId::SWAGGER, 2),
        confused_by(true, MoveId::SWAGGER),
        BattleEvent::Confused { by_player: false },
    ];
    expected.extend(splash(false));
    assert_eq!(events, expected);
    assert_eq!(battle.enemy().volatiles().confusion_turns, 1);
    assert_eq!(battle.enemy().stages().attack, stage(2));
    rng.assert_exhausted();
}
