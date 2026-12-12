//! Fury Cutter counter states no public action reaches: a counter carried into
//! a no-effect attempt, a battler kept from acting by sleep or freeze, a
//! victim of an ordinary hit, and every way an occupant leaves the field.

use assets::trainers::TrainerId;
use assets::{MoveId, SpeciesId};

use super::trainer::fixed_ivs;
use super::{Battle, BattleEvent, BattlerSide, PlayerAction};
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::pokemon::BattlePokemon;
use crate::status1::Status1;

const RATTATA: SpeciesId = SpeciesId(19);
const SHEDINJA: SpeciesId = SpeciesId(303);
const WAILORD: SpeciesId = SpeciesId(314);
const MEOWTH: SpeciesId = SpeciesId(52);
const PICHU: SpeciesId = SpeciesId(172);
const TREECKO: SpeciesId = SpeciesId(277);
const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

const FURY_CUTTER_PP: u8 = 20;
const ACCURACY_HITS: u16 = 94;
const ACCURACY_MISSES: u16 = 95;

/// Replays a fixed script and fails on a draw past its end.
struct ScriptedRng {
    values: Vec<u16>,
    drawn: usize,
}

impl ScriptedRng {
    fn new(values: &[u16]) -> Self {
        Self {
            values: values.to_vec(),
            drawn: 0,
        }
    }

    fn assert_exhausted(&self) {
        assert_eq!(self.drawn, self.values.len(), "draws taken");
    }
}

impl BattleRng for ScriptedRng {
    fn next_u16(&mut self) -> u16 {
        let value = *self
            .values
            .get(self.drawn)
            .unwrap_or_else(|| panic!("script exhausted after {} draws", self.drawn));
        self.drawn += 1;
        value
    }
}

fn mon(species: SpeciesId, level: u8, moves: &[MoveId]) -> BattlePokemon {
    BattlePokemon::new(
        &Dex::new(),
        species,
        level,
        fixed_ivs(255),
        0,
        moves.to_vec(),
    )
    .expect("dex-resident")
}

/// A wild battle whose constructor draw comes from `script`'s first value.
fn wild(
    player: BattlePokemon,
    enemy: BattlePokemon,
    first_battle: bool,
    rng: &mut ScriptedRng,
) -> Battle {
    Battle::new(Dex::new(), player, enemy, first_battle, rng).expect("a valid wild battle")
}

fn seed(battle: &mut Battle, side: BattlerSide, counter: u8) {
    for _ in 0..counter {
        battle.battler_states[side.index()].advance_fury_cutter();
    }
    assert_eq!(battle.battler_state(side).fury_cutter_counter(), counter);
}

fn counter(battle: &Battle, side: BattlerSide) -> u8 {
    battle.battler_state(side).fury_cutter_counter()
}

fn fury_cutter_user() -> BattlePokemon {
    mon(RATTATA, 50, &[MoveId::FURY_CUTTER, MoveId::SPLASH])
}

/// Wonder Guard's block after accuracy: critical draw, then the script's
/// loop-back reset exits before variance and the effect-chance draw.
#[test]
fn a_landed_wonder_guard_block_clears_a_carried_counter_before_variance() {
    let mut rng = ScriptedRng::new(&[0, 0, 0, ACCURACY_HITS, 1]);
    let mut battle = wild(
        fury_cutter_user(),
        mon(SHEDINJA, 50, &[MoveId::SPLASH]),
        false,
        &mut rng,
    );
    seed(&mut battle, BattlerSide::Player, 3);
    let enemy_hp = battle.enemy().current_hp();

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect("a legal turn");

    assert!(events.contains(&BattleEvent::WonderGuardBlocked {
        by_player: true,
        move_id: MoveId::FURY_CUTTER,
    }));
    assert_eq!(counter(&battle, BattlerSide::Player), 0);
    assert_eq!(battle.enemy().current_hp(), enemy_hp);
    assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP - 1);
    rng.assert_exhausted();
}

#[test]
fn a_missed_attempt_against_wonder_guard_clears_the_counter_after_one_draw() {
    let mut rng = ScriptedRng::new(&[0, 0, 0, ACCURACY_MISSES]);
    let mut battle = wild(
        fury_cutter_user(),
        mon(SHEDINJA, 50, &[MoveId::SPLASH]),
        false,
        &mut rng,
    );
    seed(&mut battle, BattlerSide::Player, 3);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect("a legal turn");

    assert!(events.contains(&BattleEvent::WonderGuardBlocked {
        by_player: true,
        move_id: MoveId::FURY_CUTTER,
    }));
    assert_eq!(counter(&battle, BattlerSide::Player), 0);
    rng.assert_exhausted();
}

/// The first battle suppresses the critical draw on both exits. Its opponent
/// draws the turn start, four unused setup values and a slot pick first.
#[test]
fn the_first_battle_skips_the_critical_draw_on_a_hit_and_on_a_block() {
    let mut rng = ScriptedRng::new(&[0, 0, 0, 0, 0, 0, 0, ACCURACY_HITS, 0, 73]);
    let mut battle = wild(
        fury_cutter_user(),
        mon(WAILORD, 50, &[MoveId::SPLASH]),
        true,
        &mut rng,
    );
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect("a legal turn");
    assert_eq!(counter(&battle, BattlerSide::Player), 1);
    rng.assert_exhausted();

    let mut rng = ScriptedRng::new(&[0, 0, 0, 0, 0, 0, 0, ACCURACY_HITS]);
    let mut battle = wild(
        fury_cutter_user(),
        mon(SHEDINJA, 50, &[MoveId::SPLASH]),
        true,
        &mut rng,
    );
    seed(&mut battle, BattlerSide::Player, 2);
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect("a legal turn");
    assert_eq!(counter(&battle, BattlerSide::Player), 0);
    rng.assert_exhausted();
}

/// A sleeping or frozen action only skips the move; neither calls
/// `CancelMultiTurnMoves` (`data/battle_scripts_1.s:3717`-`:3721`,
/// `:3755`-`:3759`).
#[test]
fn staying_asleep_or_frozen_keeps_the_counter_and_spends_no_pp() {
    for (status, extra) in [
        (Status1::Asleep { turns: 3 }, &[][..]),
        (Status1::Frozen, &[1][..]),
    ] {
        let mut script = vec![0, 0, 0];
        script.extend_from_slice(extra);
        let mut rng = ScriptedRng::new(&script);
        let mut battle = wild(
            fury_cutter_user(),
            mon(WAILORD, 50, &[MoveId::SPLASH]),
            false,
            &mut rng,
        );
        seed(&mut battle, BattlerSide::Player, 3);
        battle.player.set_status1(status);

        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .expect("a legal turn");

        assert!(
            !events.iter().any(|event| matches!(
                event,
                BattleEvent::Hit {
                    by_player: true,
                    ..
                }
            )),
            "{status:?}: {events:?}"
        );
        assert_eq!(counter(&battle, BattlerSide::Player), 3, "{status:?}");
        assert_eq!(battle.player().moves()[0].pp, FURY_CUTTER_PP, "{status:?}");
        rng.assert_exhausted();
    }
}

#[test]
fn an_ordinary_hit_that_knocks_a_battler_out_clears_only_its_counter() {
    let mut rng = ScriptedRng::new(&[0, 0, 0, 0, 1, 0, 0]);
    let mut victim = mon(RATTATA, 5, &[MoveId::FURY_CUTTER]);
    victim.apply_damage(victim.current_hp() - 1);
    let mut battle = wild(
        mon(RATTATA, 50, &[MoveId::MEGA_PUNCH]),
        victim,
        false,
        &mut rng,
    );
    seed(&mut battle, BattlerSide::Enemy, 3);
    seed(&mut battle, BattlerSide::Player, 2);

    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .expect("a legal turn");

    assert!(events.contains(&BattleEvent::Fainted { by_player: false }));
    assert_eq!(counter(&battle, BattlerSide::Enemy), 0);
    assert_eq!(counter(&battle, BattlerSide::Player), 2);
    rng.assert_exhausted();
}

fn trainer_battle(rng: &mut ScriptedRng) -> Battle {
    let dex = Dex::new();
    let player = mon(MEOWTH, 5, &[MoveId::TACKLE]);
    let party = vec![
        mon(TREECKO, 50, &[MoveId::TACKLE]),
        mon(TREECKO, 50, &[MoveId::TACKLE]),
    ];
    Battle::new_trainer(dex, player, MAY_ROUTE_103_MUDKIP, party, rng).expect("a valid battle")
}

#[test]
fn a_switch_gives_the_new_occupant_a_clear_counter_and_keeps_the_other_sides() {
    let mut rng = ScriptedRng::new(&[0]);
    let mut battle = trainer_battle(&mut rng);
    seed(&mut battle, BattlerSide::Enemy, 4);
    seed(&mut battle, BattlerSide::Player, 2);

    let mut events = Vec::new();
    battle
        .switch_enemy_to(1, &mut events)
        .expect("a healthy non-active slot");

    assert_eq!(counter(&battle, BattlerSide::Enemy), 0);
    assert_eq!(counter(&battle, BattlerSide::Player), 2);

    // The same party member re-entering starts clear again.
    seed(&mut battle, BattlerSide::Enemy, 3);
    battle
        .switch_enemy_to(0, &mut events)
        .expect("the original lead is a healthy bench slot");
    assert_eq!(counter(&battle, BattlerSide::Enemy), 0);
    rng.assert_exhausted();
}

#[test]
fn a_forced_enemy_replacement_enters_with_a_clear_counter() {
    let mut rng = ScriptedRng::new(&[0]);
    let mut battle = trainer_battle(&mut rng);
    seed(&mut battle, BattlerSide::Enemy, 5);
    battle.enemy.apply_damage(battle.enemy.stats().max_hp);

    battle.clear_fainted_battler_state(false);
    assert_eq!(
        counter(&battle, BattlerSide::Enemy),
        0,
        "the faint clears it"
    );

    seed(&mut battle, BattlerSide::Enemy, 5);
    let mut events = Vec::new();
    battle.settle_fainted_enemy(&mut events).expect("replaced");
    assert_eq!(counter(&battle, BattlerSide::Enemy), 0);
}

#[test]
fn a_player_reserve_enters_with_a_clear_counter() {
    let dex = Dex::new();
    let player = mon(MEOWTH, 5, &[MoveId::TACKLE]);
    let reserve = mon(PICHU, 5, &[MoveId::TACKLE]);
    let party = vec![mon(TREECKO, 50, &[MoveId::TACKLE])];
    let mut rng = ScriptedRng::new(&[0]);
    let mut battle = Battle::new_trainer_with_player_reserves(
        dex,
        player,
        vec![reserve],
        MAY_ROUTE_103_MUDKIP,
        party,
        &mut rng,
    )
    .expect("a valid battle");
    seed(&mut battle, BattlerSide::Player, 4);
    seed(&mut battle, BattlerSide::Enemy, 2);
    battle.player.apply_damage(battle.player.stats().max_hp);

    assert!(battle.send_out_next_player_reserve(&mut Vec::new()));

    assert_eq!(counter(&battle, BattlerSide::Player), 0);
    assert_eq!(counter(&battle, BattlerSide::Enemy), 2);
}

/// Trainer AI scoring has no Fury Cutter rule, so a scored party that knows
/// it is still refused before any draw.
#[test]
fn a_scored_trainer_party_with_fury_cutter_is_still_refused() {
    let mut rng = ScriptedRng::new(&[]);
    let result = Battle::new_trainer(
        Dex::new(),
        mon(MEOWTH, 5, &[MoveId::TACKLE]),
        MAY_ROUTE_103_MUDKIP,
        vec![mon(TREECKO, 50, &[MoveId::FURY_CUTTER])],
        &mut rng,
    );

    assert_eq!(
        result.err(),
        Some(crate::error::BattleError::UnscoreableMoveEffect(
            MoveId::FURY_CUTTER
        ))
    );
    rng.assert_exhausted();
}
