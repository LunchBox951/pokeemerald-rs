//! The pre-PP obedience gate (`IsMonDisobedient`,
//! `pokeemerald/src/battle_util.c:3923`-`:4038`, called from
//! `Cmd_attackcanceler`, `src/battle_script_commands.c:944`-`:957`), driven
//! through real turns: ownership, badge limit, RNG consumption, and PP on a
//! cancelled action.

use crate::common::{max_iv_mon, SequenceRng};
use assets::MoveId;
use battle::battle::BattlerSide;
use battle::{
    Battle, BattleError, BattleEvent, ChangedStat, Dex, LoafMessage, PlayerAction, PlayerObedience,
    Status1,
};

const TACKLE: MoveId = MoveId::TACKLE;
/// A second ordinary hit for the alternate-move branch to land on.
const SCRATCH: MoveId = MoveId::SCRATCH;
/// `SPECIES_GASTLY`: base Speed 80, so it outruns the Zigzagoon below and
/// acts first, putting the obedience draws ahead of the enemy's.
const GASTLY: u16 = 92;
/// `SPECIES_ZIGZAGOON`: base Speed 60.
const ZIGZAGOON: u16 = 288;

const PLAYER_ID: u32 = 0x1111_2222;
const OTHER_ID: u32 = 0x3333_4444;
/// "ASH" in game text, terminator-padded.
const PLAYER_NAME: [u8; 8] = [0xBB, 0xCD, 0xC2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

fn no_badges() -> PlayerObedience {
    PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [false; 4])
}

struct Run {
    events: Vec<BattleEvent>,
    draws: usize,
    /// PP left in each of the player's slots after the turn.
    player_pps: Vec<u8>,
    player_status: Status1,
    enemy_last_hitter: Option<BattlerSide>,
}

impl Run {
    /// PP left in the player's first slot.
    fn player_pp(&self) -> u8 {
        self.player_pps[0]
    }
}

/// A level-`level` Gastly owned by `ot_id` against a level-5 Zigzagoon;
/// `script` begins with the two turn-number draws and the enemy's
/// selection, then feeds the actions in speed order, padded with zeros.
fn run(level: u8, ot_id: u32, obedience: Option<PlayerObedience>, gate_draws: &[u16]) -> Run {
    run_with(vec![TACKLE], 0, level, ot_id, obedience, gate_draws)
}

/// [`run`] with the player's known `moves`, choosing `action_slot`.
fn run_with(
    moves: Vec<MoveId>,
    action_slot: usize,
    level: u8,
    ot_id: u32,
    obedience: Option<PlayerObedience>,
    gate_draws: &[u16],
) -> Run {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, level, moves).with_original_trainer_id(ot_id);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(gate_draws);
    values.extend([0; 32]);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    if let Some(obedience) = obedience {
        battle = battle.with_player_obedience(obedience);
    }
    let events = battle
        .take_turn(PlayerAction::UseMove(action_slot), &mut rng)
        .unwrap();
    Run {
        events,
        draws: rng.draws(),
        player_pps: battle.player().moves().iter().map(|slot| slot.pp).collect(),
        player_status: battle.player().status1(),
        enemy_last_hitter: battle.battler_state(BattlerSide::Enemy).last_hitter(),
    }
}

/// The same fixture with no obedience gate at all, fed the same script.
fn baseline(level: u8, script: &[u16]) -> Run {
    run(level, PLAYER_ID, None, script)
}

#[test]
fn a_domestic_pokemon_above_the_limit_draws_nothing() {
    let base = baseline(20, &[255, 255, 255]);
    let domestic = run(20, PLAYER_ID, Some(no_badges()), &[255, 255, 255]);
    assert_eq!(domestic.draws, base.draws);
    assert_eq!(domestic.events, base.events);
}

#[test]
fn a_traded_pokemon_at_or_below_the_limit_draws_nothing() {
    let base = baseline(10, &[255, 255, 255]);
    let traded = run(10, OTHER_ID, Some(no_badges()), &[255, 255, 255]);
    assert_eq!(traded.draws, base.draws);
    assert_eq!(traded.events, base.events);
}

#[test]
fn the_eighth_badge_ends_obedience_checks() {
    let base = baseline(20, &[255, 255, 255]);
    let badged = PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [true; 4]);
    let traded = run(20, OTHER_ID, Some(badged), &[255, 255, 255]);
    assert_eq!(traded.draws, base.draws);
}

#[test]
fn badge_two_raises_the_limit_past_the_pokemons_level() {
    let base = baseline(20, &[255, 255, 255]);
    let badged = PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [true, false, false, false]);
    let traded = run(20, OTHER_ID, Some(badged), &[255, 255, 255]);
    assert_eq!(traded.draws, base.draws);
}

#[test]
fn a_same_id_but_different_name_pokemon_is_traded() {
    let base = baseline(20, &[]);
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, 20, vec![TACKLE])
        .with_original_trainer_id(PLAYER_ID)
        .with_original_trainer_name([0xBB, 0xCD, 0xC3, 0xFF, 0xFF, 0xFF, 0xFF]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
    let mut rng = SequenceRng::new(vec![0; 40]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(rng.draws(), base.draws + 1, "one obedience draw, then obey");
}

#[test]
fn a_traded_pokemon_above_the_limit_draws_once_then_obeys_on_a_low_roll() {
    let base = baseline(20, &[0]);
    let traded = run(20, OTHER_ID, Some(no_badges()), &[0, 0]);
    assert_eq!(traded.draws, base.draws + 1);
    assert_eq!(traded.events, base.events);
    assert_eq!(traded.player_pp(), base.player_pp());
}

#[test]
fn a_loafing_pokemon_keeps_its_pp_and_draws_four_times() {
    let base = baseline(20, &[]);
    // 255 > limit on all three tests; the loaf roll 1 is "won't obey".
    let traded = run(20, OTHER_ID, Some(no_badges()), &[255, 255, 255, 1]);
    assert_eq!(
        traded.events[0],
        BattleEvent::Disobeyed {
            message: LoafMessage::WontObey,
        }
    );
    assert_eq!(
        traded.player_pp(),
        base.player_pp() + 1,
        "PP of the cancelled action is kept"
    );
    // Three setup draws, four gate draws (obey, branch, nap/self-hit, loaf
    // text), then the enemy's immune Tackle (4 draws); the player's own
    // move draws never happen.
    assert_eq!(traded.draws, 3 + 4 + 4);
}

#[test]
fn a_loafing_action_records_its_attacker_as_the_targets_last_hitter() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, 20, vec![TACKLE]).with_original_trainer_id(OTHER_ID);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
    let mut values = vec![0, 0, 0, 255, 255, 255, 1];
    values.extend([0; 32]);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert!(matches!(events[0], BattleEvent::Disobeyed { .. }));
    let state = battle.battler_state(BattlerSide::Enemy);
    assert_eq!(
        state.last_hitter(),
        Some(BattlerSide::Player),
        "`moveendto MOVEEND_NEXT_TARGET` runs MOVEEND_UPDATE_LAST_MOVES"
    );
}

/// The alternate-move branch (`battle_util.c:3975`-`:3998`) with another
/// usable slot: the drawn move runs as the action and spends its own PP.
#[test]
fn a_disobedient_pokemon_uses_another_move_and_spends_that_moves_pp() {
    // The ungated battler choosing Scratch directly, fed the same script
    // the alternate move will see.
    let base = run_with(vec![TACKLE, SCRATCH], 1, 20, PLAYER_ID, None, &[]);
    // A=255 disobeys; B=0 selects the alternate-move branch. Slot draws
    // (% 4): 0 is the chosen Tackle and is rejected, 1 is Scratch. Target
    // draws (% 2): 0 is the attacker itself and is rejected, 1 is the foe.
    let traded = run_with(
        vec![TACKLE, SCRATCH],
        0,
        20,
        OTHER_ID,
        Some(no_badges()),
        &[255, 0, 0, 1, 0, 1],
    );
    assert_eq!(traded.events[0], BattleEvent::IgnoredOrders);
    assert_eq!(
        traded.events[1],
        BattleEvent::UsedMove {
            by_player: true,
            move_id: SCRATCH,
        }
    );
    assert_eq!(traded.events[1..], base.events[..]);
    assert_eq!(
        traded.draws,
        base.draws + 2 + 2 + 2,
        "two gate, two slot, two target draws"
    );
    assert_eq!(
        traded.player_pps[0], base.player_pps[0],
        "the chosen Tackle keeps its PP"
    );
    assert_eq!(
        traded.player_pps[1], base.player_pps[1],
        "Scratch's PP is spent"
    );
    assert_eq!(traded.enemy_last_hitter, base.enemy_last_hitter);
}

/// The alternate-move branch when every other slot is unusable
/// (`battle_util.c:3978`-`:3984`): a lone known move loafs after one
/// message draw, with no slot or target draws.
#[test]
fn a_disobedient_pokemon_with_no_other_usable_move_loafs_instead() {
    let base = baseline(20, &[]);
    // A=255 disobeys; B=0 selects the alternate-move branch; the loaf roll 2
    // is "turned away".
    let traded = run(20, OTHER_ID, Some(no_badges()), &[255, 0, 2]);
    assert_eq!(
        traded.events[0],
        BattleEvent::Disobeyed {
            message: LoafMessage::TurnedAway,
        }
    );
    assert_eq!(traded.player_pp(), base.player_pp() + 1);
    // Three setup, three gate draws (obey, branch, loaf text), the enemy's
    // four.
    assert_eq!(traded.draws, 3 + 3 + 4);
    assert_eq!(traded.enemy_last_hitter, Some(BattlerSide::Player));
}

/// A depleted second slot is `MOVE_LIMITATION_PP` and never drawn
/// (`battle_util.c:1100`-`:1101`).
#[test]
fn a_depleted_slot_is_not_an_alternate_move() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, 20, vec![TACKLE, SCRATCH])
        .with_original_trainer_id(OTHER_ID)
        .with_saved_pp(1, 0)
        .unwrap();
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
    // A=255, B=0, loaf roll 3: "pretended not to notice".
    let mut values = vec![0, 0, 0, 255, 0, 3];
    values.extend([0; 32]);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(
        events[0],
        BattleEvent::Disobeyed {
            message: LoafMessage::PretendedNotToNotice,
        }
    );
    assert_eq!(rng.draws(), 3 + 3 + 4);
}

/// The nap (`battle_util.c:4004`-`:4016`; `BattleScript_IgnoresAndFallsAsleep`):
/// the sleep lands with `SetMoveEffect`'s own duration draw and the chosen
/// move keeps its PP.
#[test]
fn a_napping_pokemon_falls_asleep_for_the_drawn_duration_and_keeps_its_pp() {
    let base = baseline(20, &[]);
    // A=255, B=255 disobey into the nap/self-hit branch; C=9 is below the
    // excess 10 on a healthy Gastly (Levitate), so it naps. The duration
    // draw 1 gives (1 & 3) + 2 = 3 turns.
    let traded = run(20, OTHER_ID, Some(no_badges()), &[255, 255, 9, 1]);
    assert_eq!(traded.events[0], BattleEvent::DisobedientNap);
    assert_eq!(traded.player_status, Status1::Asleep { turns: 3 });
    assert_eq!(traded.player_pp(), base.player_pp() + 1);
    // Three setup, three gate draws, the duration draw, the enemy's four.
    assert_eq!(traded.draws, 3 + 3 + 1 + 4);
    assert_eq!(traded.enemy_last_hitter, Some(BattlerSide::Player));
}

#[test]
fn a_self_hit_keeps_pp_and_draws_one_variance_roll() {
    let base = baseline(20, &[]);
    // A=255, B=255 disobey into the nap/self-hit branch; C=15 is not below
    // the excess 10 (no nap) and 15 - 10 < 10 (self-hit).
    let traded = run(20, OTHER_ID, Some(no_badges()), &[255, 255, 15]);
    assert!(matches!(
        traded.events[0],
        BattleEvent::DisobedientSelfHit {
            by_player: true,
            ..
        }
    ));
    assert_eq!(traded.player_pp(), base.player_pp() + 1);
    // Three setup, three gate, one variance draw, the enemy's four.
    assert_eq!(traded.draws, 3 + 3 + 1 + 4);
}

/// `SPECIES_RATTATA`: its second ability slot is Guts.
const RATTATA: u16 = 19;

struct SelfHitRun {
    damage: u32,
    player_hp: u32,
    max_hp: u32,
    pp: u8,
    draws: usize,
}

/// The scripted gate draws reach the self-hit branch of `IsMonDisobedient`
/// (`battle_util.c:3959`-`:4027`): A=255 disobeys, B=255 skips the
/// alternate-move branch, and C=15 is not below the excess 10 (no nap) with
/// `15 - 10 < 10` (self-hit). `variance` is then the one `Random() % 16` of
/// `adjustnormaldamage2` (`ApplyRandomDmgMultiplier`,
/// `battle_script_commands.c:1639`-`:1651`).
fn disobedient_self_hit(
    species: u16,
    ability_slot: u8,
    moves: Vec<MoveId>,
    variance: u16,
    prepare: impl FnOnce(&mut battle::BattlePokemon),
) -> SelfHitRun {
    let dex = Dex::new();
    let mut player = max_iv_mon(&dex, species, 20, moves)
        .with_original_trainer_id(OTHER_ID)
        .with_ability_slot(ability_slot);
    prepare(&mut player);
    let max_hp = player.stats().max_hp;
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
    let mut values = vec![0, 0, 0, 255, 255, 15, variance];
    values.extend([0; 32]);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    let damages: Vec<u32> = events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::DisobedientSelfHit {
                by_player: true,
                damage,
            } => Some(*damage),
            _ => None,
        })
        .collect();
    assert_eq!(damages.len(), 1, "exactly one self-hit: {events:?}");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, BattleEvent::ConfusionSelfHit { .. })),
        "the disobedience report is not the confusion one: {events:?}"
    );
    SelfHitRun {
        damage: damages[0],
        player_hp: battle.player().current_hp(),
        max_hp,
        pp: battle.player().moves()[0].pp,
        draws: rng.draws(),
    }
}

/// `BattleScript_IgnoresAndHitsItself` -> `BattleScript_DoSelfConfusionDmg`
/// (`data/battle_scripts_1.s:4252`, `:3801`-`:3803`): the confusion call's
/// `CalculateBaseDamage` shape (`battle_util.c:2173`, `:4020`) plus one
/// `Random() % 16` roll (`battle_script_commands.c:1639`-`:1651`).
#[test]
fn a_self_hit_deals_the_typeless_forty_power_pound_damage_to_itself() {
    let full = disobedient_self_hit(GASTLY, 0, vec![TACKLE], 0, |_| {});
    assert_eq!(full.damage, 10);
    assert_eq!(full.player_hp, full.max_hp - 10);
    assert_eq!(full.pp, 35, "a self-hit spends no PP");
    // Three setup, three gate, one variance draw, the enemy's four.
    assert_eq!(full.draws, 3 + 3 + 1 + 4);

    let low = disobedient_self_hit(GASTLY, 0, vec![TACKLE], 15, |_| {});
    assert_eq!(low.damage, 8, "10 * 85 / 100");
    assert_eq!(low.player_hp, low.max_hp - 8);
    assert_eq!(low.draws, 3 + 3 + 1 + 4);
}

/// The burn halving applies after the division by 50 (`pokemon.c:3262`-`:3264`),
/// with the disobedient battler as both attacker and defender.
#[test]
fn a_burned_battlers_self_hit_halves_its_damage() {
    let burned = |mon: &mut battle::BattlePokemon| mon.set_status1(Status1::Burned);
    let hit = disobedient_self_hit(GASTLY, 0, vec![TACKLE], 0, burned);
    assert_eq!(hit.damage, 6);
    assert_eq!(hit.draws, 3 + 3 + 1 + 4);
}

/// Guts is exempt from the burn halving and takes the 1.5x Attack of its
/// status (`pokemon.c:3211`-`:3212`, `:3262`).
#[test]
fn a_gutsy_burned_battlers_self_hit_is_neither_halved_nor_unboosted() {
    let burned = |mon: &mut battle::BattlePokemon| mon.set_status1(Status1::Burned);
    let plain = disobedient_self_hit(RATTATA, 0, vec![TACKLE], 0, |_| {});
    assert_eq!(plain.damage, 12);
    let run_away = disobedient_self_hit(RATTATA, 0, vec![TACKLE], 0, burned);
    assert_eq!(run_away.damage, 7, "a non-Guts burn halves");
    let guts_plain = disobedient_self_hit(RATTATA, 1, vec![TACKLE], 0, |_| {});
    assert_eq!(guts_plain.damage, 12, "Guts boosts only with a status");
    let guts = disobedient_self_hit(RATTATA, 1, vec![TACKLE], 0, burned);
    assert_eq!(guts.damage, 17, "Guts: boosted Attack, no burn halving");
    assert_eq!(guts.draws, 3 + 3 + 1 + 4);
}

/// Explosion and Selfdestruct have no pipeline, so the turn is refused before
/// the obedience gate draws (`pokemon.c:3228`-`:3230` halves the Defense).
#[test]
fn a_disobedient_explosion_is_unreachable_until_the_move_has_a_pipeline() {
    for move_id in [MoveId::SELF_DESTRUCT, MoveId::EXPLOSION] {
        let dex = Dex::new();
        let player = max_iv_mon(&dex, GASTLY, 20, vec![move_id]).with_original_trainer_id(OTHER_ID);
        let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
        let mut rng = SequenceRng::new(vec![0; 40]);
        let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
            .unwrap()
            .with_player_obedience(no_badges());
        let before = rng.draws();
        let refused = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap_err();
        assert_eq!(refused.error(), BattleError::UnsupportedMoveEffect(move_id));
        assert_eq!(rng.draws() - before, 0, "{move_id:?}");
    }
}

#[test]
fn an_ot_name_that_is_a_prefix_of_the_players_name_is_not_traded() {
    // `IsOtherTrainer` walks only the Pokemon's name to its terminator
    // (`pokemon.c:6619`-`:6622`), so "A" matches the player "ASH".
    let base = baseline(20, &[]);
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, 20, vec![TACKLE])
        .with_original_trainer_id(PLAYER_ID)
        .with_original_trainer_name([0xBB, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
    let mut rng = SequenceRng::new(vec![0; 40]);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(rng.draws(), base.draws);
}

/// `SPECIES_MEW` and `SPECIES_DEOXYS`.
const MEW: u16 = 151;
const DEOXYS: u16 = 410;
/// Draws the level-5 Zigzagoon's Tackle consumes against a level-20 Mew or
/// Deoxys once the player's action is over.
const ENEMY_TACKLE_DRAWS: usize = 4;

struct LegendaryRun {
    events: Vec<BattleEvent>,
    draws: usize,
    player_status: Status1,
    player_pp: u8,
}

/// A level-20 `species` owned by `ot_id` whose fateful-encounter bit is
/// `fateful`, against a level-5 Zigzagoon; `obedience` of `None` runs the
/// ungated baseline. Both species outrun the Zigzagoon, so the obedience
/// draws follow the two turn-number draws and the enemy's selection directly.
fn legendary_run(
    species: u16,
    fateful: bool,
    ot_id: u32,
    obedience: Option<PlayerObedience>,
    gate_draws: &[u16],
) -> LegendaryRun {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, species, 20, vec![TACKLE])
        .with_original_trainer_id(ot_id)
        .with_modern_fateful_encounter(fateful);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 5, vec![TACKLE]);
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(gate_draws);
    values.extend([0; 32]);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    if let Some(obedience) = obedience {
        battle = battle.with_player_obedience(obedience);
    }
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    LegendaryRun {
        events,
        draws: rng.draws(),
        player_status: battle.player().status1(),
        player_pp: battle.player().moves()[0].pp,
    }
}

fn loafed(run: &LegendaryRun, message: LoafMessage) -> bool {
    run.events[0] == BattleEvent::Disobeyed { message }
}

/// A traded Mew or Deoxys carrying the fateful-encounter bit
/// (`IsBattlerModernFatefulEncounter`, `battle_util.c:3913`-`:3921`) is an
/// ordinary mon to the gate: one draw obeys on a low roll.
#[test]
fn a_traded_fateful_legendary_above_its_limit_obeys_on_a_low_first_roll() {
    for species in [MEW, DEOXYS] {
        let base = legendary_run(species, true, PLAYER_ID, None, &[0]);
        let traded = legendary_run(species, true, OTHER_ID, Some(no_badges()), &[0, 0]);
        assert_eq!(traded.draws, base.draws + 1, "species {species}");
        assert_eq!(traded.events, base.events, "species {species}");
        assert_eq!(traded.player_pp, base.player_pp, "species {species}");
    }
}

/// With the bit set the later draws are the ordinary ones too: three high
/// rolls and a loaf-text draw, four gate draws in all.
#[test]
fn a_traded_fateful_legendary_takes_the_full_ordinary_draw_chain() {
    for species in [MEW, DEOXYS] {
        let base = legendary_run(species, true, PLAYER_ID, None, &[]);
        let traded = legendary_run(
            species,
            true,
            OTHER_ID,
            Some(no_badges()),
            &[255, 255, 255, 1],
        );
        assert!(loafed(&traded, LoafMessage::WontObey), "species {species}");
        // Three setup draws, four gate draws, then the enemy's Tackle; the
        // player's own move draws never happen.
        assert_eq!(
            traded.draws,
            3 + 4 + ENEMY_TACKLE_DRAWS,
            "species {species}"
        );
        assert_eq!(traded.player_pp, base.player_pp + 1, "species {species}");
    }
}

/// A domestic fateful-encounter Mew above the limit obeys with no draw: the
/// ownership exemption applies once the bit is set.
#[test]
fn a_domestic_fateful_mew_above_its_limit_draws_nothing() {
    let base = legendary_run(MEW, true, PLAYER_ID, None, &[]);
    let domestic = legendary_run(MEW, true, PLAYER_ID, Some(no_badges()), &[]);
    assert_eq!(domestic.draws, base.draws);
    assert_eq!(domestic.events, base.events);
}

/// Without the bit upstream skips every exemption and runs the draws with a
/// limit of zero (`battle_util.c:3934`-`:3955`): `calc < 0` never holds, so
/// whatever the first roll the Mew goes on to the second draw, the third, and
/// the loaf text. Four gate draws, then the enemy's Tackle.
#[test]
fn a_traded_mew_without_the_bit_always_disobeys_with_four_gate_draws() {
    let base = legendary_run(MEW, false, PLAYER_ID, None, &[]);
    for first in [0, 255] {
        let bitless = legendary_run(MEW, false, OTHER_ID, Some(no_badges()), &[first, 0, 255, 1]);
        assert!(
            loafed(&bitless, LoafMessage::WontObey),
            "first roll {first}"
        );
        assert_eq!(bitless.draws, 3 + 4 + ENEMY_TACKLE_DRAWS);
        assert_eq!(bitless.player_pp, base.player_pp + 1);
    }
}

/// The bit is the only thing the guard reads: ownership and the eighth badge
/// do not save a Mew or Deoxys that lacks it, and the second draw never
/// picks the alternate-move branch because `calc < 0` cannot hold.
#[test]
fn a_domestic_mew_or_deoxys_without_the_bit_disobeys_even_with_every_badge() {
    let every_badge = PlayerObedience::new(PLAYER_ID, PLAYER_NAME, [true; 4]);
    for species in [MEW, DEOXYS] {
        let domestic = legendary_run(
            species,
            false,
            PLAYER_ID,
            Some(every_badge),
            &[0, 0, 255, 2],
        );
        assert!(
            loafed(&domestic, LoafMessage::TurnedAway),
            "species {species}"
        );
        assert_eq!(
            domestic.draws,
            3 + 4 + ENEMY_TACKLE_DRAWS,
            "species {species}"
        );
    }
}

/// The bitless third draw uses the whole level as the excess
/// (`obedienceLevel = level - 0`): a draw below it naps a healthy Mew, and
/// the nap's `SetMoveEffect` duration draw follows the three gate draws.
#[test]
fn a_mew_without_the_bit_can_nap_after_three_gate_draws() {
    let run = legendary_run(MEW, false, OTHER_ID, Some(no_badges()), &[0, 0, 19, 1]);
    assert_eq!(run.events[0], BattleEvent::DisobedientNap);
    assert_eq!(run.player_status, Status1::Asleep { turns: 3 });
    assert_eq!(run.draws, 3 + 3 + 1 + ENEMY_TACKLE_DRAWS);
}

/// A third draw at or above the excess but below twice it is the self-hit
/// (`calc -= obedienceLevel; calc < obedienceLevel`): three gate draws and
/// one variance draw, no PP spent.
#[test]
fn a_mew_without_the_bit_can_hit_itself_after_three_gate_draws() {
    let base = legendary_run(MEW, false, PLAYER_ID, None, &[]);
    let run = legendary_run(MEW, false, OTHER_ID, Some(no_badges()), &[0, 0, 25, 0]);
    assert!(matches!(
        run.events[0],
        BattleEvent::DisobedientSelfHit { .. }
    ));
    assert_eq!(run.draws, 3 + 3 + 1 + ENEMY_TACKLE_DRAWS);
    assert_eq!(run.player_pp, base.player_pp + 1);
}

/// A traded Gastly knowing Tackle and `alternate`, choosing Tackle against a
/// level-5 `enemy_species` whose first ability slot is active, fed the
/// alternate-move script: A=255 disobeys, B=0 picks the alternate branch,
/// slot draws 0 (the chosen Tackle, rejected) then 1, target draws 0 (the
/// attacker, rejected) then 1.
fn alternate_move_turn(
    alternate: MoveId,
    enemy_species: u16,
) -> (
    Battle,
    Result<Vec<BattleEvent>, battle::TurnError>,
    SequenceRng,
) {
    let dex = Dex::new();
    let player =
        max_iv_mon(&dex, GASTLY, 20, vec![TACKLE, alternate]).with_original_trainer_id(OTHER_ID);
    let enemy = max_iv_mon(&dex, enemy_species, 5, vec![TACKLE]).with_ability_slot(0);
    let mut values = vec![0, 0, 0, 255, 0, 0, 1, 0, 1];
    values.extend([0; 32]);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let result = battle.take_turn(PlayerAction::UseMove(0), &mut rng);
    (battle, result, rng)
}

/// The alternate move gets the same ability-interaction screen a directly
/// selected one does: Flame Wheel's burn against a healthy Synchronize
/// holder would be reflected by `MOVEEND_SYNCHRONIZE_TARGET`
/// (`battle_util.c:2971`-`:2986`), which is unmodelled, so the turn is
/// refused before the alternate move is announced or spends PP.
#[test]
fn an_alternate_move_with_an_unmodelled_ability_interaction_is_refused() {
    let ralts = assets::SpeciesId::RALTS.0;
    let dex = Dex::new();
    let enemy = max_iv_mon(&dex, ralts, 5, vec![TACKLE]).with_ability_slot(0);
    assert_eq!(enemy.ability(), assets::AbilityId::SYNCHRONIZE);
    // Selecting Flame Wheel directly is refused before any draw.
    let player = max_iv_mon(&dex, GASTLY, 20, vec![TACKLE, MoveId::FLAME_WHEEL]);
    let mut rng = SequenceRng::new(vec![0; 8]);
    let mut direct = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    let draws_before = rng.draws();
    let refused = direct
        .take_turn(PlayerAction::UseMove(1), &mut rng)
        .unwrap_err();
    assert_eq!(
        refused.error(),
        BattleError::UnportedAbilityInteraction(assets::AbilityId::SYNCHRONIZE)
    );
    assert_eq!(rng.draws(), draws_before);

    let (battle, result, rng) = alternate_move_turn(MoveId::FLAME_WHEEL, ralts);
    let refused = result.unwrap_err();
    assert_eq!(
        refused.error(),
        BattleError::UnportedAbilityInteraction(assets::AbilityId::SYNCHRONIZE)
    );
    assert_eq!(refused.events(), [BattleEvent::IgnoredOrders]);
    assert_eq!(
        rng.draws(),
        3 + 2 + 2 + 2,
        "setup, gate, slot and target draws"
    );
    let full_pp: Vec<u8> = max_iv_mon(&Dex::new(), GASTLY, 20, vec![TACKLE, MoveId::FLAME_WHEEL])
        .moves()
        .iter()
        .map(|slot| slot.pp)
        .collect();
    let pps: Vec<u8> = battle.player().moves().iter().map(|slot| slot.pp).collect();
    assert_eq!(pps, full_pp, "neither slot spends PP");
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

/// An alternate move with no executable pipeline is refused with the error a
/// direct selection gets, before it is announced or spends PP.
#[test]
fn an_alternate_move_without_an_executable_pipeline_is_refused() {
    let (battle, result, _) = alternate_move_turn(MoveId::HORN_DRILL, ZIGZAGOON);
    let refused = result.unwrap_err();
    assert_eq!(
        refused.error(),
        BattleError::UnsupportedMoveEffect(MoveId::HORN_DRILL)
    );
    assert_eq!(refused.events(), [BattleEvent::IgnoredOrders]);
    let full_pp = max_iv_mon(&Dex::new(), GASTLY, 20, vec![MoveId::HORN_DRILL]).moves()[0].pp;
    assert_eq!(battle.player().moves()[1].pp, full_pp);
}

/// The screen admits an alternate move whose interaction is modelled: the
/// same Flame Wheel against a non-Synchronize foe runs and spends its PP.
#[test]
fn an_admissible_alternate_move_still_runs() {
    let (battle, result, _) = alternate_move_turn(MoveId::FLAME_WHEEL, ZIGZAGOON);
    let events = result.unwrap();
    assert_eq!(events[0], BattleEvent::IgnoredOrders);
    assert_eq!(
        events[1],
        BattleEvent::UsedMove {
            by_player: true,
            move_id: MoveId::FLAME_WHEEL,
        }
    );
    let full_pp = max_iv_mon(&Dex::new(), GASTLY, 20, vec![MoveId::FLAME_WHEEL]).moves()[0].pp;
    assert_eq!(battle.player().moves()[1].pp, full_pp - 1);
}

/// Per-turn results of [`locked_rollout_turns`].
struct LockedRun {
    turns: Vec<Vec<BattleEvent>>,
    /// Draws consumed by each turn.
    turn_draws: Vec<usize>,
    /// PP in each slot after each turn.
    pps: Vec<Vec<u8>>,
}

/// A traded level-20 Gastly with Quick Attack and Rollout (Speed 43)
/// against a level-30 Zigzagoon (Speed 50) whose Tackle cannot touch it,
/// choosing `chosen_slot` for two turns: the Zigzagoon outruns a
/// priority-0 move but not Quick Attack's +1. `turn_one_gate` feeds the
/// player's first-turn obedience draws.
fn locked_rollout_turns(
    chosen_slot: usize,
    obedience: Option<PlayerObedience>,
    turn_one_gate: &[u16],
) -> LockedRun {
    let dex = Dex::new();
    let player = max_iv_mon(
        &dex,
        GASTLY,
        20,
        vec![MoveId::QUICK_ATTACK, MoveId::ROLLOUT],
    )
    .with_original_trainer_id(OTHER_ID);
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 30, vec![TACKLE]);
    assert!(enemy.speed_for_turn_order() > player.speed_for_turn_order());
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(turn_one_gate);
    values.extend([0; 64]);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
    if let Some(obedience) = obedience {
        battle = battle.with_player_obedience(obedience);
    }
    let mut run = LockedRun {
        turns: Vec::new(),
        turn_draws: Vec::new(),
        pps: Vec::new(),
    };
    for _ in 0..2 {
        let before = rng.draws();
        let events = battle
            .take_turn(PlayerAction::UseMove(chosen_slot), &mut rng)
            .unwrap();
        run.turns.push(events);
        run.turn_draws.push(rng.draws() - before);
        run.pps
            .push(battle.player().moves().iter().map(|slot| slot.pp).collect());
    }
    assert_eq!(
        battle.battler_state(BattlerSide::Player).locked_move(),
        Some(MoveId::ROLLOUT)
    );
    run
}

fn first_user(events: &[BattleEvent]) -> bool {
    events
        .iter()
        .find_map(|event| match event {
            BattleEvent::UsedMove { by_player, .. } => Some(*by_player),
            _ => None,
        })
        .unwrap()
}

/// `IsMonDisobedient` moves only `gCurrMovePos`/`gChosenMovePos` to the
/// drawn slot (`battle_util.c:3989`-`:3993`); the battler's
/// `chosenMovePositions` entry keeps the selected slot, a locked battler
/// skips selection (`battle_main.c:4160`-`:4165`), and `GetWhoStrikesFirst`
/// reads the move in that entry (`battle_main.c:4702`, `:4714`). So a
/// Rollout drawn in place of Quick Attack keeps Quick Attack's +1 on its
/// locked turns. The continuation skips the gate
/// (`battle_script_commands.c:944`) and `ppreduce`
/// (`data/battle_scripts_1.s:1599`), so only the first turn spends PP,
/// from Rollout's slot.
#[test]
fn a_disobedient_rollout_keeps_the_selected_slots_priority_while_locked() {
    // A=255 disobeys; B=0 picks the alternate branch; slot draws 0 (Quick
    // Attack, rejected) then 1; target draws 0 (the attacker) then 1.
    let traded = locked_rollout_turns(0, Some(no_badges()), &[255, 0, 0, 1, 0, 1]);
    assert_eq!(traded.turns[0][0], BattleEvent::IgnoredOrders);
    assert_eq!(
        traded.turns[0][1],
        BattleEvent::UsedMove {
            by_player: true,
            move_id: MoveId::ROLLOUT,
        }
    );
    assert_eq!(
        traded.turns[1][0],
        BattleEvent::UsedMove {
            by_player: true,
            move_id: MoveId::ROLLOUT,
        },
        "the locked Rollout still moves first on Quick Attack's slot"
    );
    // Quick Attack has 30 PP and Rollout 20.
    assert_eq!(traded.pps[0], vec![30, 19], "turn one spends Rollout's PP");
    assert_eq!(traded.pps[1], traded.pps[0], "the continuation spends none");

    // Rollout chosen directly is priority 0, so the faster foe moves first
    // on both turns.
    let direct = locked_rollout_turns(1, Some(no_badges()), &[]);
    assert!(!first_user(&direct.turns[0]));
    assert!(!first_user(&direct.turns[1]));
    // The locked turn draws no obedience roll: the gated battler's second
    // turn draws exactly what an ungated one's does.
    let ungated = locked_rollout_turns(1, None, &[]);
    assert_eq!(direct.turn_draws[1], ungated.turn_draws[1]);
    assert_eq!(
        direct.turn_draws[0],
        ungated.turn_draws[0] + 1,
        "one gate draw"
    );
}

/// `SPECIES_VOLTORB`, which carries Soundproof.
const VOLTORB: u16 = 100;

/// Everything the chosen-move history tests read back after one turn.
struct HistoryRun {
    events: Vec<BattleEvent>,
    player_alive: bool,
    player_chosen: Option<MoveId>,
    player_pps: Vec<u8>,
    draws: usize,
}

/// A level 20 traded Gastly with `moves`, choosing slot 0 against a level 5
/// `enemy` holding `enemy_moves`; `script` is fed after the constructor's
/// draw and the turn's two selection draws.
fn history_run(
    moves: Vec<MoveId>,
    enemy: u16,
    enemy_moves: Vec<MoveId>,
    script: &[u16],
) -> HistoryRun {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, 20, moves).with_original_trainer_id(OTHER_ID);
    let enemy = max_iv_mon(&dex, enemy, 5, enemy_moves);
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(script);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    HistoryRun {
        events,
        player_alive: !battle.player().is_fainted(),
        player_chosen: battle.battler_state(BattlerSide::Player).last_chosen_move(),
        player_pps: battle.player().moves().iter().map(|slot| slot.pp).collect(),
        draws: rng.draws(),
    }
}

/// `IsMonDisobedient` returns `DISOBEDIENCE_OTHER` for the self-hit
/// (`battle_util.c:4021`-`:4027`), so `Cmd_attackcanceler` has set
/// `HITMARKER_OBEYS` (`battle_script_commands.c:951`-`:953`) and
/// `MOVEEND_UPDATE_LAST_MOVES` records the chosen move (`:4405`-`:4407`) of a
/// battler that survived.
#[test]
fn a_surviving_disobedient_self_hit_keeps_its_chosen_move() {
    let run = history_run(
        vec![TACKLE],
        ZIGZAGOON,
        vec![TACKLE],
        &[255, 255, 15, 0, 0, 0, 0, 0],
    );

    assert!(run.events.iter().any(|event| matches!(
        event,
        BattleEvent::DisobedientSelfHit {
            by_player: true,
            ..
        }
    )));
    assert!(run.player_alive);
    assert_eq!(run.player_chosen, Some(TACKLE));
}

/// The alternate move re-enters `Cmd_attackcanceler` with `HITMARKER_OBEYS`
/// already set, so a Soundproof block of it still ends in a move end that
/// records the alternate as the chosen move.
#[test]
fn a_soundproof_block_of_a_disobedient_alternate_move_records_it() {
    let run = history_run(
        vec![TACKLE, MoveId::GROWL],
        VOLTORB,
        vec![MoveId::SPLASH],
        &[255, 0, 0, 1],
    );

    assert!(run.events.contains(&BattleEvent::SoundproofProtected {
        by_player: true,
        move_id: MoveId::GROWL,
    }));
    assert_eq!(run.player_chosen, Some(MoveId::GROWL));
}

/// The record Soundproof's block leaves is the one Spite then reads.
#[test]
fn spite_after_a_soundproof_blocked_alternate_move_reduces_that_move() {
    let run = history_run(
        vec![TACKLE, MoveId::GROWL],
        VOLTORB,
        vec![MoveId::SPITE],
        &[255, 0, 0, 1, 0, 0],
    );

    assert!(run.events.contains(&BattleEvent::SoundproofProtected {
        by_player: true,
        move_id: MoveId::GROWL,
    }));
    assert!(
        run.events.contains(&BattleEvent::PpReduced {
            by_player: false,
            move_id: MoveId::SPITE,
            reduced_move: MoveId::GROWL,
            amount: 2,
        }),
        "{:?}",
        run.events
    );
    // Growl has 40 PP: one spent on the blocked use, two taken by Spite.
    assert_eq!(run.player_pps[1], 40 - 1 - 2);
    assert_eq!(run.draws, 3 + 4 + 2);
}

/// A normal (non-alternate) Soundproof block precedes the flag, so it clears
/// the chosen move.
#[test]
fn a_soundproof_block_of_the_selected_move_clears_the_chosen_move() {
    let run = history_run(vec![MoveId::GROWL], VOLTORB, vec![MoveId::SPLASH], &[]);

    assert!(run.events.contains(&BattleEvent::SoundproofProtected {
        by_player: true,
        move_id: MoveId::GROWL,
    }));
    assert_eq!(run.player_chosen, None);
}

/// A traded level-20 Gastly selects Splash (slot 0), disobeys into Rollout
/// (slot 1, saved at 4 PP) and locks; next turn the faster Zigzagoon's Spite
/// takes Rollout's last 3 PP and ends the lock before the Gastly's queued
/// action runs. `HandleAction_UseMove` reads the selected slot from
/// `chosenMovePositions` (`battle_util.c:97`), which the disobedient draw
/// never rewrote (`:3989`-`:3993`); with `STATUS2_MULTIPLETURNS` gone it skips
/// `gLockedMoves` (`:107`-`:110`) and takes the move in that slot
/// (`:130`-`:138`). So the Gastly uses Splash, through the obedience gate,
/// spending Splash's PP, and Rollout neither runs nor spends.
#[test]
fn a_lock_ended_mid_turn_runs_the_selected_slots_move_not_the_locked_one() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, GASTLY, 20, vec![MoveId::SPLASH, MoveId::ROLLOUT])
        .with_original_trainer_id(OTHER_ID)
        .with_saved_pp(1, 4)
        .unwrap();
    let enemy = max_iv_mon(&dex, ZIGZAGOON, 30, vec![MoveId::SPLASH, MoveId::SPITE]);
    assert!(enemy.speed_for_turn_order() > player.speed_for_turn_order());
    let mut values = vec![0];
    // Turn one: seed, the enemy picks Splash. The gate: A=255 disobeys, B=0
    // picks the alternate branch, slot draws 0 (Splash, rejected) then 1,
    // target draws 0 then 1. Rollout: hits, no critical, variance, chance.
    values.extend([0, 0, 255, 0, 0, 1, 0, 1, 89, 1, 0, 0]);
    // Turn two: seed, the enemy picks Spite; Spite hits and draws 1, so 3.
    values.extend([0, 1, 99, 1]);
    // The Gastly's gate obeys on A=0.
    values.push(0);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());

    let first = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert!(first.contains(&BattleEvent::IgnoredOrders), "{first:?}");
    assert_eq!(
        battle.battler_state(BattlerSide::Player).locked_move(),
        Some(MoveId::ROLLOUT)
    );
    let pps: Vec<u8> = battle.player().moves().iter().map(|s| s.pp).collect();
    assert_eq!(pps, vec![40, 3]);

    let second = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    assert_eq!(
        second,
        [
            BattleEvent::UsedMove {
                by_player: false,
                move_id: MoveId::SPITE,
            },
            BattleEvent::PpReduced {
                by_player: false,
                move_id: MoveId::SPITE,
                reduced_move: MoveId::ROLLOUT,
                amount: 3,
            },
            BattleEvent::UsedMove {
                by_player: true,
                move_id: MoveId::SPLASH,
            },
            BattleEvent::NothingHappened {
                by_player: true,
                move_id: MoveId::SPLASH,
            },
        ]
    );
    let pps: Vec<u8> = battle.player().moves().iter().map(|s| s.pp).collect();
    assert_eq!(pps, vec![39, 0], "Splash spends; Rollout stays empty");
    assert_eq!(
        battle.battler_state(BattlerSide::Player).last_chosen_move(),
        Some(MoveId::SPLASH)
    );
    rng.assert_exhausted();
}

/// One turn of a level-40 Gastly at 1 HP choosing `slot` of `moves` against a
/// Splash-only level-30 Snorlax, with `gate` between the opening draws and the
/// shared post-gate draws (accuracy, critical, variance, effect chance).
/// Returns the events, the player's PP and the draws consumed; the script must
/// be exhausted exactly.
fn flail_turn(
    moves: Vec<MoveId>,
    slot: usize,
    owner: u32,
    gate: &[u16],
    post_gate: &[u16],
) -> (Vec<BattleEvent>, Vec<u8>, usize) {
    let dex = Dex::new();
    let mut player = max_iv_mon(&dex, GASTLY, 40, moves).with_original_trainer_id(owner);
    let max = player.stats().max_hp;
    player.apply_damage(max - 1);
    let enemy = max_iv_mon(&dex, assets::SpeciesId::SNORLAX.0, 30, vec![MoveId::SPLASH]);
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(gate);
    values.extend_from_slice(post_gate);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let events = battle
        .take_turn(PlayerAction::UseMove(slot), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    let pps = battle.player().moves().iter().map(|s| s.pp).collect();
    (events, pps, rng.draws())
}

/// The damage of the player's `move_id` hit, summed over its strikes.
fn flail_hit_damage(events: &[BattleEvent], move_id: MoveId) -> u32 {
    events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::Hit {
                by_player: true,
                move_id: used,
                damage,
                ..
            } if *used == move_id => Some(*damage),
            _ => None,
        })
        .sum()
}

/// The gate draws of a traded level-40 Gastly that ignores orders and draws
/// slot 1: two obedience draws, the chosen slot rejected then slot 1, and the
/// attacker target rejected then the opponent.
const FLAIL_ALTERNATE_GATE: [u16; 6] = [255, 0, 0, 1, 0, 1];

/// `remaininghptopower` sets `gDynamicBasePower` before `attackcanceler`
/// (`data/battle_scripts_1.s:1345`-`:1347`); `jumptocalledmove` does not
/// clear it (`battle_script_commands.c:5743`-`:5751`), so a disobedient
/// Flail's substituted Tackle hits at Flail's power (`:1293`-`:1295`).
#[test]
fn a_disobedient_flails_alternate_move_inherits_flails_power() {
    let post_gate = [0, 1, 7, 2];
    let (flail, flail_pps, flail_draws) =
        flail_turn(vec![MoveId::FLAIL, TACKLE], 0, PLAYER_ID, &[], &post_gate);
    let (tackle, tackle_pps, tackle_draws) =
        flail_turn(vec![MoveId::FLAIL, TACKLE], 1, PLAYER_ID, &[], &post_gate);
    let (traded, traded_pps, traded_draws) = flail_turn(
        vec![MoveId::FLAIL, TACKLE],
        0,
        OTHER_ID,
        &FLAIL_ALTERNATE_GATE,
        &post_gate,
    );
    assert_eq!(flail_hit_damage(&flail, MoveId::FLAIL), 58);
    assert_eq!(flail_hit_damage(&tackle, TACKLE), 11);
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    assert_eq!(
        flail_hit_damage(&traded, TACKLE),
        58,
        "the alternate Tackle hits at Flail's 200 power"
    );
    assert_eq!(flail_pps, vec![14, 35]);
    assert_eq!(tackle_pps, vec![15, 34]);
    assert_eq!(traded_pps, vec![15, 34], "only the alternate spends PP");
    assert_eq!(flail_draws, 3 + 4);
    assert_eq!(tackle_draws, 3 + 4);
    assert_eq!(traded_draws, 3 + 6 + 4);
}

/// Rollout's script sets `gDynamicBasePower` itself after the substitution
/// (`battle_script_commands.c:8559`-`:8565`), so it overwrites Flail's power.
#[test]
fn a_disobedient_flails_rollout_alternate_keeps_rollouts_own_power() {
    let post_gate = [0, 1, 7, 2];
    let moves = vec![MoveId::FLAIL, MoveId::ROLLOUT];
    let (direct, direct_pps, direct_draws) =
        flail_turn(moves.clone(), 1, PLAYER_ID, &[], &post_gate);
    let (traded, traded_pps, traded_draws) =
        flail_turn(moves, 0, OTHER_ID, &FLAIL_ALTERNATE_GATE, &post_gate);
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    let rollout = flail_hit_damage(&direct, MoveId::ROLLOUT);
    assert!(
        rollout > 0 && rollout < 58,
        "Rollout's table power, not 200"
    );
    assert_eq!(flail_hit_damage(&traded, MoveId::ROLLOUT), rollout);
    assert_eq!(direct_pps, vec![15, 19]);
    assert_eq!(traded_pps, vec![15, 19]);
    assert_eq!(traded_draws, direct_draws + 6);
}

/// Every strike of a replacement multi-hit move reads the carried power
/// (`gDynamicBasePower` survives `Cmd_damagecalc`).
#[test]
fn a_disobedient_flails_multi_hit_alternate_carries_flails_power_on_each_strike() {
    let post_gate = [0, 1, 7, 1, 7, 2];
    let moves = vec![MoveId::FLAIL, MoveId::DOUBLE_KICK];
    let (direct, _, _) = flail_turn(moves.clone(), 1, PLAYER_ID, &[], &post_gate);
    let (traded, _, _) = flail_turn(moves, 0, OTHER_ID, &FLAIL_ALTERNATE_GATE, &post_gate);
    let strikes = |events: &[BattleEvent]| {
        events
            .iter()
            .filter(|event| {
                matches!(event, BattleEvent::Hit { move_id, .. } if *move_id == MoveId::DOUBLE_KICK)
            })
            .count()
    };
    assert_eq!(strikes(&direct), 2);
    assert_eq!(strikes(&traded), 2);
    assert!(
        flail_hit_damage(&traded, MoveId::DOUBLE_KICK)
            > 3 * flail_hit_damage(&direct, MoveId::DOUBLE_KICK),
        "each strike hits at Flail's 200 power, not Double Kick's 30"
    );
}

/// One turn of a level-20 Gastly, owned by `owner` and holding `moves`, that
/// chooses `slot` against a Splash-only level-20 Zigzagoon carrying `target`.
/// `tail` follows the three opening draws, and the script must be exhausted
/// exactly. Returns the events, the target's status, the player's PP and the
/// draws consumed.
fn salt_turn(
    moves: Vec<MoveId>,
    slot: usize,
    owner: u32,
    target: Status1,
    tail: &[u16],
) -> (Vec<BattleEvent>, Status1, Vec<u8>, usize) {
    hurt_salt_turn(moves, slot, owner, 0, target, tail)
}

/// [`salt_turn`] for a Gastly that has already lost `damage` HP.
fn hurt_salt_turn(
    moves: Vec<MoveId>,
    slot: usize,
    owner: u32,
    damage: u32,
    target: Status1,
    tail: &[u16],
) -> (Vec<BattleEvent>, Status1, Vec<u8>, usize) {
    let dex = Dex::new();
    let mut player = max_iv_mon(&dex, GASTLY, 20, moves).with_original_trainer_id(owner);
    player.apply_damage(damage);
    let mut enemy = max_iv_mon(&dex, ZIGZAGOON, 20, vec![MoveId::SPLASH]);
    enemy.set_status1(target);
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(tail);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let events = battle
        .take_turn(PlayerAction::UseMove(slot), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    let pps = battle.player().moves().iter().map(|s| s.pp).collect();
    (events, battle.enemy().status1(), pps, rng.draws())
}

/// The gate draws that make a traded level-20 Gastly with no badges ignore
/// its orders and draw slot 1: two obedience draws, the chosen slot rejected
/// then slot 1, and the attacker target rejected then the opponent.
const SALT_ALTERNATE_GATE: [u16; 6] = [255, 0, 0, 1, 0, 1];

/// The tail of a traded Gastly's turn: the gate draws, then `rest`.
fn after_gate(rest: &[u16]) -> Vec<u16> {
    let mut tail = SALT_ALTERNATE_GATE.to_vec();
    tail.extend_from_slice(rest);
    tail
}

fn salt_cure(move_id: MoveId) -> BattleEvent {
    BattleEvent::TargetParalysisCured {
        by_player: true,
        move_id,
    }
}

/// `BattleScript_EffectSmellingsalt` (`battle_scripts_1.s:2268`-`:2275`)
/// sets the certain paralysis cure and `sDMG_MULTIPLIER` before
/// `attackcanceler`; `jumptocalledmove` (`battle_script_commands.c:5743`)
/// clears neither, so the alternate Tackle inherits both: its `damagecalc`
/// doubles (`:1296`) and its `seteffectwithchance` cures without a draw
/// (`:2917`-`:2921`).
#[test]
fn an_alternate_move_after_smellingsalt_inherits_its_multiplier_and_cure() {
    let moves = vec![MoveId::SMELLING_SALT, TACKLE];
    let (base, base_status, base_pps, base_draws) = salt_turn(
        moves.clone(),
        1,
        PLAYER_ID,
        Status1::Paralysed,
        &[0, 0, 0, 0, 0],
    );
    let (traded, status, pps, draws) = salt_turn(
        moves,
        0,
        OTHER_ID,
        Status1::Paralysed,
        &after_gate(&[0, 0, 0]),
    );
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    let tackle = flail_hit_damage(&base, TACKLE);
    assert_eq!(tackle, 16);
    assert_eq!(
        base_status,
        Status1::Paralysed,
        "a plain Tackle cures nothing"
    );
    assert_eq!(flail_hit_damage(&traded, TACKLE), 2 * tackle);
    assert_eq!(status, Status1::Healthy);
    assert!(traded.contains(&salt_cure(TACKLE)), "{traded:?}");
    assert_eq!(base_pps, vec![10, 34]);
    assert_eq!(pps, vec![10, 34], "only the alternate spends PP");
    // The cure spends no chance draw and the cured target loses its
    // full-paralysis draw; the gate adds six.
    assert_eq!(base_draws, 3 + 5);
    assert_eq!(draws, 3 + 6 + 3);
}

/// Against a target that is not paralysed the script sets the cure byte but
/// no multiplier: the replacement hits at x1, nothing is cured, and the
/// certain byte still skips the chance draw.
#[test]
fn an_alternate_move_after_smellingsalt_gets_no_multiplier_on_a_healthy_target() {
    let moves = vec![MoveId::SMELLING_SALT, TACKLE];
    let (base, _, _, _) = salt_turn(moves.clone(), 1, PLAYER_ID, Status1::Healthy, &[0, 0, 0, 0]);
    let (traded, status, pps, draws) = salt_turn(
        moves,
        0,
        OTHER_ID,
        Status1::Healthy,
        &after_gate(&[0, 0, 0]),
    );
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    assert_eq!(
        flail_hit_damage(&traded, TACKLE),
        flail_hit_damage(&base, TACKLE)
    );
    assert_eq!(status, Status1::Healthy);
    assert!(!traded.contains(&salt_cure(TACKLE)), "{traded:?}");
    assert_eq!(pps, vec![10, 34]);
    assert_eq!(draws, 3 + 6 + 3);
}

/// A missed replacement never reaches `seteffectwithchance`, so the target
/// stays paralysed and the enemy's full-paralysis draw still follows.
#[test]
fn a_missed_alternate_move_after_smellingsalt_cures_nothing() {
    let (events, status, pps, draws) = salt_turn(
        vec![MoveId::SMELLING_SALT, TACKLE],
        0,
        OTHER_ID,
        Status1::Paralysed,
        &after_gate(&[99, 0]),
    );
    assert_eq!(events[0], BattleEvent::IgnoredOrders);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, BattleEvent::Missed { .. })),
        "{events:?}"
    );
    assert_eq!(status, Status1::Paralysed);
    assert_eq!(pps, vec![10, 34]);
    assert_eq!(draws, 3 + 6 + 2);
}

/// Mud-Slap's script prepares its own accuracy-drop effect, overwriting the
/// carried cure, so it keeps the doubled hit but leaves the paralysis and
/// still spends its own chance draw.
#[test]
fn an_alternate_move_with_its_own_secondary_overwrites_the_carried_cure() {
    let moves = vec![MoveId::SMELLING_SALT, MoveId::MUD_SLAP];
    let (direct, _, _, _) = salt_turn(
        moves.clone(),
        1,
        PLAYER_ID,
        Status1::Paralysed,
        &[0, 0, 0, 0, 0],
    );
    let (traded, status, pps, draws) = salt_turn(
        moves,
        0,
        OTHER_ID,
        Status1::Paralysed,
        &after_gate(&[0, 0, 0, 0, 0]),
    );
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    assert_eq!(
        flail_hit_damage(&traded, MoveId::MUD_SLAP),
        2 * flail_hit_damage(&direct, MoveId::MUD_SLAP)
    );
    assert_eq!(status, Status1::Paralysed);
    assert!(!traded.contains(&salt_cure(MoveId::MUD_SLAP)), "{traded:?}");
    assert!(
        traded.iter().any(|event| matches!(
            event,
            BattleEvent::StatFell {
                by_player: true,
                move_id: MoveId::MUD_SLAP,
                stat: ChangedStat::Accuracy,
                magnitude: 1,
                ..
            }
        )),
        "Mud-Slap's own accuracy drop still applies: {traded:?}"
    );
    assert_eq!(pps, vec![10, 9]);
    assert_eq!(draws, 3 + 6 + 5);
}

/// Sonic Boom runs no `damagecalc`, so the carried multiplier cannot touch
/// its fixed 20; its hit still reaches `seteffectwithchance` and cures.
#[test]
fn a_fixed_damage_alternate_after_smellingsalt_cures_without_doubling() {
    let (events, status, pps, draws) = salt_turn(
        vec![MoveId::SMELLING_SALT, MoveId::SONIC_BOOM],
        0,
        OTHER_ID,
        Status1::Paralysed,
        &after_gate(&[0]),
    );
    assert_eq!(events[0], BattleEvent::IgnoredOrders);
    assert_eq!(flail_hit_damage(&events, MoveId::SONIC_BOOM), 20);
    assert_eq!(status, Status1::Healthy);
    assert!(
        events.contains(&salt_cure(MoveId::SONIC_BOOM)),
        "{events:?}"
    );
    assert_eq!(pps[0], 10);
    assert_eq!(draws, 3 + 6 + 1);
}

/// Endeavor runs its own HP check and resolver: a disobedient replacement
/// Endeavor still deals the unscaled HP difference, cures from the carried
/// certain byte without a chance draw, and a failed HP check cures nothing.
#[test]
fn an_endeavor_alternate_after_smellingsalt_cures_without_doubling() {
    let moves = vec![MoveId::SMELLING_SALT, MoveId::ENDEAVOR];
    let dex = Dex::new();
    let max_hp = max_iv_mon(&dex, GASTLY, 20, moves.clone()).stats().max_hp;
    let target_hp = max_iv_mon(&dex, ZIGZAGOON, 20, vec![MoveId::SPLASH])
        .stats()
        .max_hp;
    let lost = max_hp - 5;
    let (direct, direct_status, _, direct_draws) = hurt_salt_turn(
        moves.clone(),
        1,
        PLAYER_ID,
        lost,
        Status1::Paralysed,
        &[0, 0, 0],
    );
    let (traded, status, pps, draws) = hurt_salt_turn(
        moves.clone(),
        0,
        OTHER_ID,
        lost,
        Status1::Paralysed,
        &after_gate(&[0]),
    );
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    assert_eq!(direct_status, Status1::Paralysed);
    assert_eq!(flail_hit_damage(&direct, MoveId::ENDEAVOR), target_hp - 5);
    assert_eq!(flail_hit_damage(&traded, MoveId::ENDEAVOR), target_hp - 5);
    assert_eq!(status, Status1::Healthy);
    assert!(traded.contains(&salt_cure(MoveId::ENDEAVOR)), "{traded:?}");
    assert_eq!(pps[0], 10);
    assert_eq!(direct_draws, 3 + 3);
    assert_eq!(draws, 3 + 6 + 1);

    // A target hurt down to the Gastly's HP fails Endeavor's HP check before
    // `seteffectwithchance`, so the paralysis and its draw remain.
    let player = max_iv_mon(&dex, GASTLY, 20, moves).with_original_trainer_id(OTHER_ID);
    let mut enemy = max_iv_mon(&dex, ZIGZAGOON, 20, vec![MoveId::SPLASH]);
    enemy.apply_damage(target_hp - max_hp);
    enemy.set_status1(Status1::Paralysed);
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(&after_gate(&[0]));
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let failed = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert_eq!(failed[0], BattleEvent::IgnoredOrders);
    assert!(
        failed
            .iter()
            .any(|event| matches!(event, BattleEvent::ButItFailed { .. })),
        "{failed:?}"
    );
    assert_eq!(battle.enemy().status1(), Status1::Paralysed);
    assert!(!failed.contains(&salt_cure(MoveId::ENDEAVOR)));
    assert_eq!(rng.draws(), 3 + 6 + 1);
}

/// A drain move reads the carried multiplier in `damagecalc` but its script
/// exits before `seteffectwithchance`, so the paralysis stays.
#[test]
fn a_drain_alternate_after_smellingsalt_doubles_but_does_not_cure() {
    let moves = vec![MoveId::SMELLING_SALT, MoveId::ABSORB];
    let (direct, _, _, _) = salt_turn(
        moves.clone(),
        1,
        PLAYER_ID,
        Status1::Paralysed,
        &[0, 0, 0, 0],
    );
    let (traded, status, _, draws) = salt_turn(
        moves,
        0,
        OTHER_ID,
        Status1::Paralysed,
        &after_gate(&[0, 0, 0, 0]),
    );
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    assert_eq!(
        flail_hit_damage(&traded, MoveId::ABSORB),
        2 * flail_hit_damage(&direct, MoveId::ABSORB)
    );
    assert_eq!(status, Status1::Paralysed);
    assert!(!traded.contains(&salt_cure(MoveId::ABSORB)), "{traded:?}");
    assert_eq!(draws, 3 + 6 + 4);
}

/// Rollout runs its own damage path; the carried `SmellingSalt` multiplier and
/// certain cure must still reach it.
#[test]
fn a_rollout_alternate_after_smellingsalt_inherits_its_multiplier_and_cure() {
    let moves = vec![MoveId::SMELLING_SALT, MoveId::ROLLOUT];
    let (direct, direct_status, _, _) = salt_turn(
        moves.clone(),
        1,
        PLAYER_ID,
        Status1::Paralysed,
        &[0, 0, 0, 0, 0],
    );
    let (traded, status, pps, _) = salt_turn(
        moves,
        0,
        OTHER_ID,
        Status1::Paralysed,
        &after_gate(&[0, 0, 0]),
    );
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    assert_eq!(direct_status, Status1::Paralysed);
    let rollout = flail_hit_damage(&direct, MoveId::ROLLOUT);
    assert!(rollout > 0);
    assert_eq!(flail_hit_damage(&traded, MoveId::ROLLOUT), 2 * rollout);
    assert_eq!(status, Status1::Healthy);
    assert!(traded.contains(&salt_cure(MoveId::ROLLOUT)), "{traded:?}");
    assert_eq!(pps, vec![10, 19]);
}

/// Eruption stores its own base power but reads the same `damagecalc` and
/// `seteffectwithchance`, so the carried `SmellingSalt` multiplier and certain
/// cure must reach it too. The Gastly is hurt so that Eruption's HP-scaled
/// power leaves the target standing.
#[test]
fn an_eruption_alternate_after_smellingsalt_inherits_its_multiplier_and_cure() {
    let moves = vec![MoveId::SMELLING_SALT, MoveId::ERUPTION];
    let dex = Dex::new();
    let max_hp = max_iv_mon(&dex, GASTLY, 20, moves.clone()).stats().max_hp;
    let lost = max_hp - 5;
    let (direct, direct_status, _, _) = hurt_salt_turn(
        moves.clone(),
        1,
        PLAYER_ID,
        lost,
        Status1::Paralysed,
        &[0, 0, 0, 0, 0],
    );
    let (traded, status, pps, draws) = hurt_salt_turn(
        moves,
        0,
        OTHER_ID,
        lost,
        Status1::Paralysed,
        // Eruption targets both foes, so the gate draws no target: two
        // obedience draws, the chosen slot rejected, then slot 1.
        &[255, 0, 0, 1, 0, 0, 0],
    );
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    assert_eq!(direct_status, Status1::Paralysed);
    let eruption = flail_hit_damage(&direct, MoveId::ERUPTION);
    assert!(eruption > 0);
    assert_eq!(flail_hit_damage(&traded, MoveId::ERUPTION), 2 * eruption);
    assert_eq!(status, Status1::Healthy);
    assert!(traded.contains(&salt_cure(MoveId::ERUPTION)), "{traded:?}");
    assert_eq!(pps, vec![10, 4]);
    assert_eq!(draws, 3 + 4 + 3);
}

/// One turn of a level-40 Gastly that has lost `damage` HP, choosing `slot` of
/// `moves`, against the Splash-only Snorlax of [`flail_turn`].
fn hp_power_turn(
    moves: Vec<MoveId>,
    slot: usize,
    owner: u32,
    damage: u32,
    gate: &[u16],
    post_gate: &[u16],
) -> (Vec<BattleEvent>, Vec<u8>, usize) {
    let dex = Dex::new();
    let mut player = max_iv_mon(&dex, GASTLY, 40, moves).with_original_trainer_id(owner);
    player.apply_damage(damage);
    let enemy = max_iv_mon(&dex, assets::SpeciesId::SNORLAX.0, 30, vec![MoveId::SPLASH]);
    let mut values = vec![0, 0, 0];
    values.extend_from_slice(gate);
    values.extend_from_slice(post_gate);
    let mut rng = SequenceRng::new(values);
    let mut battle = Battle::new(dex, player, enemy, false, &mut rng)
        .unwrap()
        .with_player_obedience(no_badges());
    let events = battle
        .take_turn(PlayerAction::UseMove(slot), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    let pps = battle.player().moves().iter().map(|s| s.pp).collect();
    (events, pps, rng.draws())
}

/// `scaledamagebyhealthratio` stores a power only while `gDynamicBasePower`
/// is still zero (`battle_script_commands.c:9379`-`:9389`), and a
/// disobedient Flail's `remaininghptopower` already set it before
/// `jumptocalledmove` entered Eruption's script, so the replacement Eruption
/// hits at Flail's 200, not at the 1 HP Gastly's own Eruption power.
#[test]
fn a_disobedient_flails_eruption_alternate_keeps_flails_power() {
    let post_gate = [0, 1, 7, 2];
    let moves = vec![MoveId::FLAIL, MoveId::ERUPTION];
    let (direct, _, _) = flail_turn(moves.clone(), 1, PLAYER_ID, &[], &post_gate);
    // Eruption targets both foes, so the gate draws no target after the slot.
    let gate = &FLAIL_ALTERNATE_GATE[..4];
    let (traded, traded_pps, traded_draws) = flail_turn(moves, 0, OTHER_ID, gate, &post_gate);
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    let own_power = flail_hit_damage(&direct, MoveId::ERUPTION);
    let carried = flail_hit_damage(&traded, MoveId::ERUPTION);
    assert_eq!(own_power, 1, "the 1 HP Gastly's own Eruption is power 1");
    assert_eq!(
        carried, 82,
        "the alternate Eruption hits at Flail's 200 power"
    );
    assert_eq!(traded_pps, vec![15, 4], "only the alternate spends PP");
    assert_eq!(traded_draws, 3 + 4 + 4);
}

/// Eruption's `scaledamagebyhealthratio` runs ahead of `attackcanceler`
/// (`data/battle_scripts_1.s:2493`-`:2495`), so a disobedient battler that
/// selected it at full HP carries its 150 power into the replacement Tackle
/// (`battle_script_commands.c:1293`-`:1295`).
#[test]
fn a_disobedient_eruptions_alternate_move_inherits_eruptions_power() {
    let post_gate = [0, 1, 7, 2];
    let moves = vec![MoveId::ERUPTION, TACKLE];
    let (direct, _, _) = hp_power_turn(moves.clone(), 1, PLAYER_ID, 0, &[], &post_gate);
    let (traded, traded_pps, traded_draws) =
        hp_power_turn(moves, 0, OTHER_ID, 0, &FLAIL_ALTERNATE_GATE, &post_gate);
    assert_eq!(traded[0], BattleEvent::IgnoredOrders);
    let own_power = flail_hit_damage(&direct, TACKLE);
    let carried = flail_hit_damage(&traded, TACKLE);
    assert_eq!(own_power, 11, "Tackle's own 35 power");
    assert_eq!(
        carried, 43,
        "the alternate Tackle hits at Eruption's 150 power"
    );
    assert_eq!(traded_pps, vec![5, 34], "only the alternate spends PP");
    assert_eq!(traded_draws, 3 + 6 + 4);
}

/// `BattleScript_EffectDoubleEdge` (`battle_scripts_1.s:2567`-`:2569`) sets
/// the certain `MOVE_EFFECT_RECOIL_33` before `attackcanceler`, and
/// `jumptocalledmove` (`battle_script_commands.c:5743`) keeps it: the
/// alternate Tackle deals a third of its damage back without a chance draw.
#[test]
fn an_alternate_move_after_double_edge_inherits_its_recoil() {
    let (events, _, pps, draws) = salt_turn(
        vec![MoveId::DOUBLE_EDGE, TACKLE],
        0,
        OTHER_ID,
        Status1::Healthy,
        &after_gate(&[0, 0, 0]),
    );
    assert_eq!(events[0], BattleEvent::IgnoredOrders);
    assert_eq!(pps, vec![15, 34], "only the alternate spends PP");
    let tackle = flail_hit_damage(&events, TACKLE);
    let recoil = events.iter().find_map(|event| match event {
        BattleEvent::Recoil { damage, .. } => Some(*damage),
        _ => None,
    });
    assert_eq!(recoil, Some(tackle / 3), "{events:?}");
    assert_eq!(draws, 3 + 6 + 3, "the certain effect spends no chance draw");
}

/// A fixed-damage alternate consumes the carried recoil byte as well: Sonic
/// Boom's 20 damage returns a third, and its trailing chance draw is not
/// spent.
#[test]
fn a_fixed_damage_alternate_after_double_edge_inherits_its_recoil() {
    let (events, _, pps, draws) = salt_turn(
        vec![MoveId::DOUBLE_EDGE, MoveId::SONIC_BOOM],
        0,
        OTHER_ID,
        Status1::Healthy,
        &after_gate(&[0]),
    );
    assert_eq!(events[0], BattleEvent::IgnoredOrders);
    assert_eq!(pps, vec![15, 19], "only the alternate spends PP");
    assert_eq!(flail_hit_damage(&events, MoveId::SONIC_BOOM), 20);
    let recoil = events.iter().find_map(|event| match event {
        BattleEvent::Recoil { damage, .. } => Some(*damage),
        _ => None,
    });
    assert_eq!(recoil, Some(6), "{events:?}");
    assert_eq!(draws, 3 + 6 + 1, "the certain effect spends no chance draw");
}

/// The damage of each strike the player's `move_id` landed.
fn strikes(events: &[BattleEvent], move_id: MoveId) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::Hit {
                by_player: true,
                move_id: used,
                damage,
                ..
            } if *used == move_id => Some(*damage),
            _ => None,
        })
        .collect()
}

/// Two-strike replacements as `(move, hit-count draws, PP left)`. Fury
/// Attack's draw of 0 picks two hits; Double Kick draws no count.
const TWO_STRIKE_ALTERNATES: [(MoveId, &[u16], u8); 2] = [
    (MoveId::DOUBLE_KICK, &[], 29),
    (MoveId::FURY_ATTACK, &[0], 19),
];

/// An accuracy pass and the hit-count draws, then a non-critical strike at
/// full variance, a second at minimum variance, and the trailing chance draw.
fn two_strike_draws(count_draws: &[u16], chance: u16) -> Vec<u16> {
    [&[0], count_draws, &[1, 0, 1, 15, chance]].concat()
}

/// `BattleScript_DoMultiHit` runs `movevaluescleanup`
/// (`data/battle_scripts_1.s:618`) before each strike, which clears the effect
/// byte and `sDMG_MULTIPLIER` (`battle_script_commands.c:3621`-`:3630`). A
/// replacement multi-hit move therefore strikes at x1, cures nothing and
/// spends its own chance draw (`:2923`).
#[test]
fn a_multi_hit_alternate_after_smellingsalt_loses_its_multiplier_and_cure() {
    for (alternate, count_draws, pp) in TWO_STRIKE_ALTERNATES {
        let moves = vec![MoveId::SMELLING_SALT, alternate];
        // The trailing 0 is the paralysed target's full-paralysis draw.
        let mut rest = two_strike_draws(count_draws, 87);
        rest.push(0);
        let (direct, _, _, _) = salt_turn(moves.clone(), 1, PLAYER_ID, Status1::Paralysed, &rest);
        let (traded, status, pps, draws) =
            salt_turn(moves, 0, OTHER_ID, Status1::Paralysed, &after_gate(&rest));
        assert_eq!(traded[0], BattleEvent::IgnoredOrders);
        assert_eq!(strikes(&traded, alternate).len(), 2, "{traded:?}");
        assert_eq!(strikes(&traded, alternate), strikes(&direct, alternate));
        assert_eq!(status, Status1::Paralysed);
        assert!(!traded.contains(&salt_cure(alternate)), "{traded:?}");
        assert_eq!(pps, vec![10, pp]);
        assert_eq!(draws, 3 + 6 + rest.len());
    }
}

/// The same per-strike `movevaluescleanup` drops a recoil script's certain
/// byte, so a replacement multi-hit move deals no recoil.
#[test]
fn a_multi_hit_alternate_after_a_recoil_move_deals_no_recoil() {
    for (selected, selected_pp) in [
        (MoveId::TAKE_DOWN, 20),
        (MoveId::SUBMISSION, 25),
        (MoveId::DOUBLE_EDGE, 15),
        (MoveId::VOLT_TACKLE, 15),
    ] {
        for (alternate, count_draws, pp) in TWO_STRIKE_ALTERNATES {
            let rest = two_strike_draws(count_draws, 87);
            let (events, _, pps, draws) = salt_turn(
                vec![selected, alternate],
                0,
                OTHER_ID,
                Status1::Healthy,
                &after_gate(&rest),
            );
            assert_eq!(events[0], BattleEvent::IgnoredOrders);
            assert_eq!(strikes(&events, alternate).len(), 2, "{events:?}");
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, BattleEvent::Recoil { .. })),
                "{events:?}"
            );
            assert_eq!(pps, vec![selected_pp, pp]);
            assert_eq!(draws, 3 + 6 + rest.len());
        }
    }
}

/// Twineedle's `sMULTIHIT_EFFECT` is copied over the cleared byte on each
/// strike (`data/battle_scripts_1.s:619`, `:1078`), so as a replacement it
/// keeps its own 20% poison chance.
#[test]
fn a_twineedle_alternate_keeps_its_own_poison_chance() {
    for selected in [MoveId::SMELLING_SALT, MoveId::DOUBLE_EDGE] {
        for (chance, expected) in [(19, Status1::Poisoned), (20, Status1::Healthy)] {
            let (events, status, _, draws) = salt_turn(
                vec![selected, MoveId::TWINEEDLE],
                0,
                OTHER_ID,
                Status1::Healthy,
                &after_gate(&two_strike_draws(&[], chance)),
            );
            assert_eq!(events[0], BattleEvent::IgnoredOrders);
            assert_eq!(strikes(&events, MoveId::TWINEEDLE).len(), 2, "{events:?}");
            assert_eq!(status, expected, "chance draw {chance}: {events:?}");
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, BattleEvent::Recoil { .. })),
                "{events:?}"
            );
            assert_eq!(draws, 3 + 6 + 6);
        }
    }
}
