//! `BattleScript_EffectWaterSport` (`data/battle_scripts_1.s:2629`-`:2638`,
//! shared with Mud Sport) with `Cmd_settypebasedhalvers`
//! (`src/battle_script_commands.c:9758`-`:9785`) and the Fire power halving
//! in `CalculateBaseDamage` (`src/pokemon.c:3217`-`:3218`), driven through
//! real turns with exact RNG.
//!
//! Every fixture is a level 50 pair with pinned stats: 80 HP and 100 in every
//! other stat except Speed (20 for the fast side, 10 for the slow side, so no
//! speed-tie draw). A turn draws the battle-start turn number, the
//! turn-start number and the wild enemy's slot selection, then the moves' own
//! draws: `[0, 0, 0, ..move draws]`; every further turn adds the last two.
//! Neutral level 50 damage at these stats is `22 * power / 50 + 2`, so
//! Flame Wheel's power 60 deals 28 and its halved power 30 deals 15.
//!
//! Water Sport itself draws nothing: the script has no accuracy check
//! (`data/battle_scripts_1.s:2629`-`:2638`). `Game::finish` asserts the whole
//! script was consumed.

use assets::{MoveId, SpeciesId};
use battle::{
    Battle, BattleEvent, BattleOutcome, BattlePokemon, Dex, PlayerAction, StatStage, Stats,
};

use crate::common::{max_iv_mon, SequenceRng};

const WATER_SPORT: MoveId = MoveId::WATER_SPORT;
const SPLASH: MoveId = MoveId::SPLASH;
const FLAME_WHEEL: MoveId = MoveId::FLAME_WHEEL;
const HP: u32 = 80;
const FAST: u32 = 20;
const SLOW: u32 = 10;
const SPLASH_PP: u8 = 40;
const WATER_SPORT_PP: u8 = 15;
const FLAME_WHEEL_PP: u8 = 25;

/// Flame Wheel's neutral damage at power 60 and at the halved power 30.
const FLAME_WHEEL_DAMAGE: u32 = 28;
const FLAME_WHEEL_HALVED_DAMAGE: u32 = 15;
/// Flame Wheel's accuracy roll (hits), crit roll (not critical), variance
/// roll (100%) and the secondary draw (no burn).
const FLAME_WHEEL_DRAWS: [u16; 4] = [0, 1, 0, 50];

fn fixture(dex: &Dex, species: SpeciesId, moves: Vec<MoveId>, speed: u32) -> BattlePokemon {
    let stats = Stats {
        max_hp: HP,
        attack: 100,
        defense: 100,
        speed,
        sp_attack: 100,
        sp_defense: 100,
    };
    max_iv_mon(dex, species.0, 50, moves).with_cached_stats(stats, HP)
}

fn rattata(dex: &Dex, moves: Vec<MoveId>, speed: u32) -> BattlePokemon {
    fixture(dex, SpeciesId::RATTATA, moves, speed)
}

fn zigzagoon(dex: &Dex, moves: Vec<MoveId>, speed: u32) -> BattlePokemon {
    fixture(dex, SpeciesId::ZIGZAGOON, moves, speed)
}

/// `actor` is the side under test; the rest of the pair is `other`.
fn sides(
    actor_is_player: bool,
    actor: BattlePokemon,
    other: BattlePokemon,
) -> (BattlePokemon, BattlePokemon) {
    if actor_is_player {
        (actor, other)
    } else {
        (other, actor)
    }
}

struct Game {
    battle: Battle,
    rng: SequenceRng,
}

impl Game {
    fn new(player: BattlePokemon, enemy: BattlePokemon, script: &[u16]) -> Self {
        let mut rng = SequenceRng::new(script.iter().copied());
        let battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
        Self { battle, rng }
    }

    fn turn(&mut self) -> Vec<BattleEvent> {
        self.battle
            .take_turn(PlayerAction::UseMove(0), &mut self.rng)
            .unwrap()
    }

    fn side(&self, is_player: bool) -> &BattlePokemon {
        if is_player {
            self.battle.player()
        } else {
            self.battle.enemy()
        }
    }

    fn flags(&self) -> (bool, bool) {
        (
            self.battle.player().volatiles().water_sport,
            self.battle.enemy().volatiles().water_sport,
        )
    }

    fn finish(&self) {
        self.rng.assert_exhausted();
    }
}

fn used(by_player: bool, move_id: MoveId) -> BattleEvent {
    BattleEvent::UsedMove { by_player, move_id }
}

fn weakened(by_player: bool) -> BattleEvent {
    BattleEvent::FireWeakened {
        by_player,
        move_id: WATER_SPORT,
    }
}

fn failed(by_player: bool) -> BattleEvent {
    BattleEvent::ButItFailed {
        by_player,
        move_id: WATER_SPORT,
    }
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

fn hp_lost(game: &Game, is_player: bool) -> u32 {
    HP - game.side(is_player).current_hp()
}

fn pp_of(game: &Game, is_player: bool) -> u8 {
    game.side(is_player).moves()[0].pp
}

fn flagged(mut mon: BattlePokemon) -> BattlePokemon {
    mon.volatiles_mut().water_sport = true;
    mon
}

fn flagged_if(mon: BattlePokemon, flag: bool) -> BattlePokemon {
    if flag {
        flagged(mon)
    } else {
        mon
    }
}

#[test]
fn the_first_use_sets_only_the_users_flag_and_a_repeat_fails_after_spending_pp() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        let (player, enemy) = sides(
            user_is_player,
            rattata(&dex, vec![WATER_SPORT], FAST),
            zigzagoon(&dex, vec![SPLASH], SLOW),
        );
        // Construction, turn start, wild selection: nothing for the move.
        let mut game = Game::new(player, enemy, &[0, 0, 0, 0, 0]);

        let events = game.turn();
        assert_eq!(
            events,
            [
                &[used(user_is_player, WATER_SPORT), weakened(user_is_player)][..],
                &splash(!user_is_player)[..]
            ]
            .concat(),
            "user_is_player={user_is_player}"
        );
        assert_eq!(game.rng.draws(), 3, "activation draws no accuracy value");
        assert!(game.side(user_is_player).volatiles().water_sport);
        assert!(!game.side(!user_is_player).volatiles().water_sport);
        assert!(
            !game.side(user_is_player).volatiles().mud_sport,
            "Water Sport never sets Mud Sport's bit"
        );
        assert_eq!(pp_of(&game, user_is_player), WATER_SPORT_PP - 1);
        assert_eq!(pp_of(&game, !user_is_player), SPLASH_PP - 1);
        for is_player in [true, false] {
            assert_eq!(hp_lost(&game, is_player), 0);
        }

        let events = game.turn();
        assert_eq!(
            events,
            [
                &[used(user_is_player, WATER_SPORT), failed(user_is_player)][..],
                &splash(!user_is_player)[..]
            ]
            .concat(),
            "user_is_player={user_is_player}"
        );
        assert_eq!(game.rng.draws(), 5, "a repeat adds the two turn draws only");
        assert!(game.side(user_is_player).volatiles().water_sport);
        assert!(!game.side(!user_is_player).volatiles().water_sport);
        assert_eq!(pp_of(&game, user_is_player), WATER_SPORT_PP - 2);
        game.finish();
    }
}

#[test]
fn the_activation_ignores_accuracy_and_evasion_stages() {
    let dex = Dex::new();
    let mut user = rattata(&dex, vec![WATER_SPORT], FAST);
    user.stages_mut().accuracy = StatStage::new(-6).unwrap();
    let mut target = zigzagoon(&dex, vec![SPLASH], SLOW);
    target.stages_mut().evasion = StatStage::new(6).unwrap();
    let mut game = Game::new(user, target, &[0, 0, 0]);

    let events = game.turn();

    assert_eq!(events[1], weakened(true));
    assert_eq!(game.flags(), (true, false));
    game.finish();
}

#[test]
fn an_opponents_flag_does_not_stop_the_other_battler_setting_its_own() {
    let dex = Dex::new();
    let mut game = Game::new(
        rattata(&dex, vec![WATER_SPORT], FAST),
        zigzagoon(&dex, vec![WATER_SPORT], SLOW),
        &[0, 0, 0, 0, 0],
    );

    let events = game.turn();
    assert_eq!(
        events,
        [
            used(true, WATER_SPORT),
            weakened(true),
            used(false, WATER_SPORT),
            weakened(false)
        ]
    );
    assert_eq!(game.flags(), (true, true));
    assert_eq!(pp_of(&game, true), WATER_SPORT_PP - 1);
    assert_eq!(pp_of(&game, false), WATER_SPORT_PP - 1);

    let events = game.turn();
    assert_eq!(
        events,
        [
            used(true, WATER_SPORT),
            failed(true),
            used(false, WATER_SPORT),
            failed(false)
        ]
    );
    assert_eq!(game.flags(), (true, true));
    assert_eq!(pp_of(&game, true), WATER_SPORT_PP - 2);
    assert_eq!(pp_of(&game, false), WATER_SPORT_PP - 2);
    assert_eq!(game.rng.draws(), 5);
    game.finish();
}

#[test]
fn a_mud_sport_flag_on_the_user_does_not_fail_water_sport() {
    let dex = Dex::new();
    let mut user = rattata(&dex, vec![WATER_SPORT], FAST);
    user.volatiles_mut().mud_sport = true;
    let mut game = Game::new(user, zigzagoon(&dex, vec![SPLASH], SLOW), &[0, 0, 0]);

    let events = game.turn();

    assert_eq!(events[1], weakened(true));
    assert_eq!(game.flags(), (true, false));
    assert!(game.battle.player().volatiles().mud_sport);
    game.finish();
}

/// One Flame Wheel from the fast side, with the given flags on
/// (attacker, defender); returns the damage dealt.
fn flame_wheel_damage(attacker_is_player: bool, attacker_flag: bool, defender_flag: bool) -> u32 {
    let dex = Dex::new();
    let attacker = flagged_if(rattata(&dex, vec![FLAME_WHEEL], FAST), attacker_flag);
    let defender = flagged_if(zigzagoon(&dex, vec![SPLASH], SLOW), defender_flag);
    let (player, enemy) = sides(attacker_is_player, attacker, defender);
    let script = [&[0, 0, 0][..], &FLAME_WHEEL_DRAWS].concat();
    let mut game = Game::new(player, enemy, &script);

    let events = game.turn();

    let damage = hp_lost(&game, !attacker_is_player);
    assert!(
        events.contains(&BattleEvent::Hit {
            by_player: attacker_is_player,
            move_id: FLAME_WHEEL,
            damage,
            is_critical: false,
        }),
        "{events:?}"
    );
    assert_eq!(game.rng.draws(), 7, "the modifier adds no draw");
    assert_eq!(pp_of(&game, attacker_is_player), FLAME_WHEEL_PP - 1);
    assert_eq!(
        game.flags(),
        if attacker_is_player {
            (attacker_flag, defender_flag)
        } else {
            (defender_flag, attacker_flag)
        }
    );
    game.finish();
    damage
}

#[test]
fn either_battlers_flag_halves_fire_power_in_both_attack_directions_without_stacking() {
    for attacker_is_player in [true, false] {
        assert_eq!(
            flame_wheel_damage(attacker_is_player, false, false),
            FLAME_WHEEL_DAMAGE
        );
        for (attacker_flag, defender_flag) in [(true, false), (false, true), (true, true)] {
            assert_eq!(
                flame_wheel_damage(attacker_is_player, attacker_flag, defender_flag),
                FLAME_WHEEL_HALVED_DAMAGE,
                "attacker_is_player={attacker_is_player} \
                 flags=({attacker_flag}, {defender_flag})"
            );
        }
    }
}

#[test]
fn a_fast_users_water_sport_weakens_a_slower_flame_wheel_the_same_turn() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        let (player, enemy) = sides(
            user_is_player,
            rattata(&dex, vec![WATER_SPORT], FAST),
            zigzagoon(&dex, vec![FLAME_WHEEL], SLOW),
        );
        let script = [&[0, 0, 0][..], &FLAME_WHEEL_DRAWS].concat();
        let mut game = Game::new(player, enemy, &script);

        game.turn();

        assert_eq!(hp_lost(&game, user_is_player), FLAME_WHEEL_HALVED_DAMAGE);
        assert_eq!(game.rng.draws(), 7);
        game.finish();
    }
}

#[test]
fn a_slower_users_water_sport_does_not_weaken_the_earlier_flame_wheel() {
    let dex = Dex::new();
    for user_is_player in [true, false] {
        let (player, enemy) = sides(
            user_is_player,
            rattata(&dex, vec![WATER_SPORT], SLOW),
            zigzagoon(&dex, vec![FLAME_WHEEL], FAST),
        );
        let script = [&[0, 0, 0][..], &FLAME_WHEEL_DRAWS].concat();
        let mut game = Game::new(player, enemy, &script);

        let events = game.turn();

        assert_eq!(hp_lost(&game, user_is_player), FLAME_WHEEL_DAMAGE);
        assert_eq!(events.last(), Some(&weakened(user_is_player)));
        game.finish();
    }
}

#[test]
fn flash_fires_latch_multiplies_after_the_halved_power() {
    let dex = Dex::new();
    for attacker_is_player in [true, false] {
        // Unhalved: 26 * 15 / 10 = 39, +2. Halved: 13 * 15 / 10 = 19, +2.
        for (flag, expected) in [(false, 41), (true, 21)] {
            let mut attacker = rattata(&dex, vec![FLAME_WHEEL], FAST);
            attacker.volatiles_mut().activate_flash_fire();
            let defender = flagged_if(zigzagoon(&dex, vec![SPLASH], SLOW), flag);
            let (player, enemy) = sides(attacker_is_player, attacker, defender);
            let script = [&[0, 0, 0][..], &FLAME_WHEEL_DRAWS].concat();
            let mut game = Game::new(player, enemy, &script);

            game.turn();

            assert_eq!(
                hp_lost(&game, !attacker_is_player),
                expected,
                "attacker_is_player={attacker_is_player} flag={flag}"
            );
            assert_eq!(game.side(!attacker_is_player).volatiles().water_sport, flag);
            assert!(game.side(attacker_is_player).volatiles().flash_fire);
            game.finish();
        }
    }
}

#[test]
fn the_flag_has_no_countdown() {
    let dex = Dex::new();
    let mut game = Game::new(
        rattata(&dex, vec![WATER_SPORT], FAST),
        zigzagoon(&dex, vec![SPLASH], SLOW),
        &[0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    game.turn();
    for _ in 0..3 {
        let events = game.turn();
        assert_eq!(events[1], failed(true));
        assert_eq!(game.flags(), (true, false));
    }
    assert_eq!(game.rng.draws(), 9);
    game.finish();
}

#[test]
fn other_types_and_fixed_damage_are_unchanged() {
    let dex = Dex::new();
    // Shock Wave (Electric): crit roll (none), variance, trailing effect
    // draw. 22 * 60 / 50 + 2 = 28 whatever the Water Sport flags.
    for attacker_is_player in [true, false] {
        for flags in [(false, false), (true, false), (false, true), (true, true)] {
            let attacker = flagged_if(rattata(&dex, vec![MoveId::SHOCK_WAVE], FAST), flags.0);
            let defender = flagged_if(zigzagoon(&dex, vec![SPLASH], SLOW), flags.1);
            let (player, enemy) = sides(attacker_is_player, attacker, defender);
            let mut game = Game::new(player, enemy, &[0, 0, 0, 1, 0, 0]);
            game.turn();
            assert_eq!(hp_lost(&game, !attacker_is_player), 28, "{flags:?}");
            game.finish();

            let attacker = flagged_if(rattata(&dex, vec![MoveId::DRAGON_RAGE], FAST), flags.0);
            let defender = flagged_if(zigzagoon(&dex, vec![SPLASH], SLOW), flags.1);
            let (player, enemy) = sides(attacker_is_player, attacker, defender);
            let mut game = Game::new(player, enemy, &[0, 0, 0, 0, 0]);
            game.turn();
            assert_eq!(hp_lost(&game, !attacker_is_player), 40, "{flags:?}");
            game.finish();
        }
    }
}

#[test]
fn admission_accepts_water_sport_for_a_wild_opponent_with_only_the_seed_draw() {
    let dex = Dex::new();
    let mut rng = SequenceRng::new([0]);
    Battle::new(
        dex.clone(),
        rattata(&dex, vec![SPLASH], FAST),
        zigzagoon(&dex, vec![WATER_SPORT], SLOW),
        false,
        &mut rng,
    )
    .expect("Water Sport is admitted");
    assert_eq!(rng.draws(), 1, "only the construction seed draw");
}

#[test]
fn a_knocked_out_flag_owner_keeps_no_flag() {
    // The switch seams are pinned in the crate's own tests.
    let dex = Dex::new();
    let mut weak = flagged(zigzagoon(&dex, vec![SPLASH], SLOW));
    weak = weak.with_cached_stats(
        Stats {
            max_hp: 1,
            attack: 100,
            defense: 100,
            speed: SLOW,
            sp_attack: 100,
            sp_defense: 100,
        },
        1,
    );
    let mut game = Game::new(
        rattata(&dex, vec![MoveId::TACKLE], FAST),
        weak,
        &[0, 0, 0, 0, 1, 0, 0],
    );
    let events = game.turn();
    assert!(events.contains(&BattleEvent::Ended(BattleOutcome::PlayerWon)));
    assert!(!game.battle.enemy().volatiles().water_sport);
}
