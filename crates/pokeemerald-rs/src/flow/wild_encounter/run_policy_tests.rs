//! The wild driver's answer to a trap that refuses its Run selection
//! ([`super::take_run_turn`]): upstream returns the player to its action choice and the
//! battle goes on (`pokeemerald/src/battle_main.c:4339-4346`), so the driver takes the
//! lead's first usable move for that turn, or Struggle when none has PP, and the battle
//! reaches an outcome instead of ending on `RunForbidden`.
//!
//! Every opponent here is built with a controlled moveset of Splash, which does nothing,
//! so a turn's draws and results do not depend on a species' natural learnset (the table
//! screen's natural-moveset gate is [`super::WildTableScreen`]'s and is tested apart).

use super::test_support::{player_mon, ENCOUNTER_SEED};
use super::{
    advance_wild_battle, ensure_wild_action_available, start_wild_battle, take_run_turn, SharedRng,
};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, Dex, Ivs, PlayerAction,
    Status1, MAX_IV,
};
use engine::rng::Rng;

const WOBBUFFET: SpeciesId = SpeciesId(202);
const TRAPINCH: SpeciesId = SpeciesId(332);
const MAGNEMITE: SpeciesId = SpeciesId(81);
const ARON: u16 = 382;
const SHUCKLE: u16 = 213;
const RATTATA: u16 = 19;

/// The turn RNG seed: its first four draws are `24107, 54858, 56010, 31`.
const TURN_SEED: u32 = ENCOUNTER_SEED;

/// A trapping opponent and the personality whose ability slot carries the trap.
const TRAPPERS: [(&str, SpeciesId, u32, AbilityId); 3] = [
    ("Shadow Tag", WOBBUFFET, 0, AbilityId::SHADOW_TAG),
    ("Arena Trap", TRAPINCH, 1, AbilityId::ARENA_TRAP),
    ("Magnet Pull", MAGNEMITE, 0, AbilityId::MAGNET_PULL),
];

fn max_ivs() -> Ivs {
    Ivs {
        hp: MAX_IV,
        attack: MAX_IV,
        defense: MAX_IV,
        speed: MAX_IV,
        sp_attack: MAX_IV,
        sp_defense: MAX_IV,
    }
}

/// A level-5 wild opponent whose four moves are all Splash.
fn splasher(species: SpeciesId, personality: u32) -> BattlePokemon {
    BattlePokemon::new(
        &Dex::new(),
        species,
        5,
        max_ivs(),
        personality,
        vec![MoveId::SPLASH; 4],
    )
    .expect("the opponent builds")
}

/// A level-100 Aron: grounded and Steel, so every trap holds it, and fast enough that no
/// speed tie exists with the opponents above. Dragon Rage's fixed 40 damage knocks them
/// out in one hit.
fn aron() -> BattlePokemon {
    player_mon(ARON, 100, vec![MoveId::DRAGON_RAGE])
}

fn battle_against(player: BattlePokemon, enemy: BattlePokemon) -> Battle {
    let mut rng = Rng::new(1);
    Battle::new(
        Dex::new(),
        player,
        enemy,
        false,
        &mut SharedRng::new(&mut rng),
    )
    .expect("a wild battle starts")
}

fn used_move_by_player(events: &[BattleEvent]) -> Vec<MoveId> {
    events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::UsedMove {
                by_player: true,
                move_id,
            } => Some(*move_id),
            _ => None,
        })
        .collect()
}

fn attempted_to_run(events: &[BattleEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, BattleEvent::RunAttempt { .. }))
}

/// The refusal itself: no event, no draw, no change to either side or the run counter.
#[test]
fn a_trap_refuses_the_run_selection_before_any_draw_or_state_change() {
    for (name, species, personality, ability) in TRAPPERS {
        let mut battle = battle_against(aron(), splasher(species, personality));
        assert_eq!(battle.enemy().ability(), ability, "{name}");
        let (player, enemy) = (battle.player().clone(), battle.enemy().clone());
        let mut rng = Rng::new(TURN_SEED);

        let refusal = battle
            .take_turn(PlayerAction::Run, &mut SharedRng::new(&mut rng))
            .expect_err(name);

        assert_eq!(refusal.error(), BattleError::RunForbidden, "{name}");
        assert!(refusal.events().is_empty(), "{name}");
        assert_eq!(rng.state(), Rng::new(TURN_SEED).state(), "{name}");
        assert!(
            battle.player() == &player && battle.enemy() == &enemy,
            "{name}"
        );
        assert_eq!(battle.run_tries(), 0, "{name}");
        assert_eq!(battle.outcome(), None, "{name}");
    }
}

/// A held lead takes its move instead, with exactly that turn's draws and no escape
/// attempt, and the battle reaches an outcome.
#[test]
fn a_held_lead_fights_and_each_trap_battle_reaches_its_outcome() {
    for (name, species, personality, _) in TRAPPERS {
        let mut battle = battle_against(aron(), splasher(species, personality));
        let mut rng = Rng::new(TURN_SEED);

        let events = take_run_turn(&mut battle, &mut rng).unwrap_or_else(|error| {
            panic!("{name}: the refused Run must not end the battle: {error:?}")
        });

        assert_eq!(
            used_move_by_player(&events),
            [MoveId::DRAGON_RAGE],
            "{name}"
        );
        assert!(!attempted_to_run(&events), "{name}");
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon), "{name}");
        assert_eq!(battle.run_tries(), 0, "{name}");
        assert_eq!(battle.enemy().current_hp(), 0, "{name}");
        assert_eq!(battle.player().current_hp(), battle.player().stats().max_hp);
        let pp = Dex::new().move_data(MoveId::DRAGON_RAGE).unwrap().pp;
        assert_eq!(battle.player().moves()[0].pp, pp - 1, "{name}");

        // The move turn's draws, and nothing else: the turn number, the opponent's move
        // slot, Dragon Rage's accuracy and the trailing effect-chance draw. A refused Run
        // drew none, and no escape formula or critical hit did either.
        let mut replay = Rng::new(TURN_SEED);
        for _ in 0..4 {
            replay.next_u16();
        }
        assert_eq!(rng.state(), replay.state(), "{name}");
    }
}

/// The same battle through the driver without text: it ends as a won battle, where a
/// failed turn would have left no outcome.
#[test]
fn the_headless_driver_finishes_a_trapped_battle_with_its_outcome() {
    for (name, species, personality, _) in TRAPPERS {
        let mut slot = Some(battle_against(aron(), splasher(species, personality)));
        let mut rng = Rng::new(TURN_SEED);

        let end = advance_wild_battle(&mut slot, &mut rng)
            .unwrap_or_else(|| panic!("{name}: the battle ends in one turn"));

        assert_eq!(end.outcome, Some(BattleOutcome::PlayerWon), "{name}");
        assert_eq!(end.entered, 1, "{name}");
        assert!(slot.is_none(), "{name}");
    }
}

/// The refusal is retried slot by slot: a spent first slot is passed over without a draw,
/// and the next executes.
#[test]
fn a_spent_first_slot_is_skipped_for_the_next_usable_move() {
    let lead = {
        let mut lead = player_mon(ARON, 100, vec![MoveId::TACKLE, MoveId::DRAGON_RAGE]);
        while lead.moves()[0].pp > 0 {
            lead.deduct_pp(0).unwrap();
        }
        lead
    };
    let mut battle = battle_against(lead, splasher(WOBBUFFET, 0));
    let mut rng = Rng::new(TURN_SEED);

    let events = take_run_turn(&mut battle, &mut rng).expect("the second slot executes");

    assert_eq!(used_move_by_player(&events), [MoveId::DRAGON_RAGE]);
    assert_eq!(battle.player().moves()[0].pp, 0);
    let mut replay = Rng::new(TURN_SEED);
    for _ in 0..4 {
        replay.next_u16();
    }
    assert_eq!(rng.state(), replay.state(), "the skipped slot drew nothing");
}

/// A lead with no PP left at all fights with Struggle, which recoils.
#[test]
fn a_lead_with_every_move_spent_struggles() {
    let mut lead = player_mon(ARON, 100, vec![MoveId::TACKLE]);
    while lead.moves()[0].pp > 0 {
        lead.deduct_pp(0).unwrap();
    }
    let mut enemy = splasher(WOBBUFFET, 0);
    enemy.apply_damage(enemy.stats().max_hp - 1);
    let mut battle = battle_against(lead, enemy);
    let hp_before = battle.player().current_hp();
    let mut rng = Rng::new(TURN_SEED);

    let events = take_run_turn(&mut battle, &mut rng).expect("Struggle is always legal");

    assert_eq!(used_move_by_player(&events), [battle::STRUGGLE]);
    assert!(!attempted_to_run(&events));
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
    assert_eq!(
        battle.player().moves()[0].pp,
        0,
        "the spent slot stays spent"
    );
    assert!(
        battle.player().current_hp() < hp_before,
        "Struggle's recoil"
    );
}

/// A lead that faints on the fallback turn hands over to a reserve the trap holds as well;
/// that reserve is refused its Run in turn and fights, and the battle runs to the end.
#[test]
fn a_held_reserve_sent_out_after_a_faint_fights_to_the_outcome() {
    let mut lead = player_mon(SHUCKLE, 2, vec![MoveId::SPLASH]);
    lead.apply_damage(lead.stats().max_hp - 1);
    lead.set_status1(Status1::Burned);
    let reserve = aron();
    let reserve_hp = reserve.stats().max_hp;
    let mut battle = {
        let mut rng = Rng::new(1);
        Battle::new_with_player_reserves(
            Dex::new(),
            lead,
            vec![reserve],
            splasher(WOBBUFFET, 0),
            false,
            &mut SharedRng::new(&mut rng),
        )
        .expect("a wild battle starts")
    };
    let mut rng = Rng::new(TURN_SEED);

    let first = take_run_turn(&mut battle, &mut rng).expect("the lead fights");
    assert!(!attempted_to_run(&first));
    assert!(
        first.iter().any(
            |event| matches!(event, BattleEvent::PlayerSentOut { species, .. } if species.0 == ARON)
        ),
        "the burn faints the lead and the reserve enters: {first:?}"
    );
    assert_eq!(battle.outcome(), None, "the party is not defeated");
    assert_eq!(battle.player().species(), SpeciesId(ARON));
    assert_eq!(battle.player().current_hp(), reserve_hp);

    let second = take_run_turn(&mut battle, &mut rng).expect("the held reserve fights");
    assert_eq!(used_move_by_player(&second), [MoveId::DRAGON_RAGE]);
    assert!(!attempted_to_run(&second));
    assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
}

/// The headless driver plays the same two turns: the first keeps the battle going, the
/// second ends it, and both members entered.
#[test]
fn the_headless_driver_keeps_a_trapped_battle_going_through_a_replacement() {
    let mut lead = player_mon(SHUCKLE, 2, vec![MoveId::SPLASH]);
    lead.apply_damage(lead.stats().max_hp - 1);
    lead.set_status1(Status1::Burned);
    let mut seed_rng = Rng::new(1);
    let battle = Battle::new_with_player_reserves(
        Dex::new(),
        lead,
        vec![aron()],
        splasher(WOBBUFFET, 0),
        false,
        &mut SharedRng::new(&mut seed_rng),
    )
    .expect("a wild battle starts");
    let mut slot = Some(battle);
    let mut rng = Rng::new(TURN_SEED);

    assert!(advance_wild_battle(&mut slot, &mut rng).is_none());
    assert!(slot.is_some(), "the replacement keeps the battle going");
    let end = advance_wild_battle(&mut slot, &mut rng).expect("the reserve ends it");

    assert_eq!(end.outcome, Some(BattleOutcome::PlayerWon));
    assert_eq!(end.entered, 2);
}

/// A trap does not touch a Run Away lead: admission lets its Run through, so it escapes
/// without ever taking a move, and the escape draws nothing beyond the turn's own two.
#[test]
fn a_run_away_lead_still_runs_from_every_trap() {
    for (name, species, personality, _) in TRAPPERS {
        let lead = player_mon(RATTATA, 100, vec![MoveId::DRAGON_RAGE]);
        assert_eq!(lead.ability(), AbilityId::RUN_AWAY);
        let mut battle = battle_against(lead, splasher(species, personality));
        let mut rng = Rng::new(TURN_SEED);

        let events = take_run_turn(&mut battle, &mut rng).expect(name);

        assert!(used_move_by_player(&events).is_empty(), "{name}");
        assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerRan), "{name}");
        assert_eq!(battle.run_tries(), 0, "{name}");
        let mut replay = Rng::new(TURN_SEED);
        for _ in 0..2 {
            replay.next_u16();
        }
        assert_eq!(rng.state(), replay.state(), "{name}");
    }
}

/// A lead with `moves`, every slot of `spent` drained of PP.
fn aron_with(moves: Vec<MoveId>, spent: &[usize]) -> BattlePokemon {
    let mut lead = player_mon(ARON, 100, moves);
    for &slot in spent {
        while lead.moves()[slot].pp > 0 {
            lead.deduct_pp(slot).unwrap();
        }
    }
    lead
}

/// Bide, which the turn engine cannot execute yet.
const BIDE: MoveId = MoveId::BIDE;

/// A trapper that holds [`aron`] and refuses none of the moves below.
fn arena_trap() -> Vec<BattlePokemon> {
    vec![splasher(TRAPINCH, 1)]
}

/// A member a trap holds needs every move with PP to be one the engine can execute, since
/// the fallback takes them in turn as PP runs out; a member with none of that PP on an
/// unsupported move, or with every move spent (Struggle), has a fallback for the whole battle.
#[test]
fn a_held_member_needs_every_move_with_pp_executable_to_have_a_fallback_action() {
    let trappers = arena_trap();
    assert_eq!(
        ensure_wild_action_available(&aron_with(vec![MoveId::TACKLE, BIDE], &[0]), &trappers),
        Err(BattleError::UnsupportedMoveEffect(BIDE)),
        "Tackle is spent and Bide cannot run"
    );
    assert_eq!(
        ensure_wild_action_available(&aron_with(vec![BIDE], &[]), &trappers),
        Err(BattleError::UnsupportedMoveEffect(BIDE))
    );
    assert_eq!(
        ensure_wild_action_available(&aron_with(vec![MoveId::TACKLE, BIDE], &[]), &trappers),
        Err(BattleError::UnsupportedMoveEffect(BIDE)),
        "Tackle executes now, but its PP runs out and Bide is next"
    );
    assert_eq!(
        ensure_wild_action_available(&aron_with(vec![BIDE, MoveId::TACKLE], &[0]), &trappers),
        Ok(()),
        "the only move with PP is Tackle: it, then Struggle"
    );
    assert_eq!(
        ensure_wild_action_available(&aron_with(vec![BIDE], &[0]), &trappers),
        Ok(()),
        "every move spent: Struggle"
    );
    assert_eq!(
        ensure_wild_action_available(&aron_with(vec![MoveId::TACKLE], &[]), &trappers),
        Ok(())
    );
    let run_away = player_mon(RATTATA, 100, vec![BIDE]);
    assert_eq!(run_away.ability(), AbilityId::RUN_AWAY);
    assert_eq!(
        ensure_wild_action_available(&run_away, &trappers),
        Ok(()),
        "a Run Away holder is never refused its Run"
    );
    assert_eq!(
        ensure_wild_action_available(&aron_with(vec![BIDE], &[]), &[]),
        Ok(()),
        "no trapper to hold it"
    );
}

/// The refusal comes before any draw: no opponent is built, nothing is consumed, and the
/// encounter never starts, instead of starting and ending with no outcome.
#[test]
fn a_lead_without_a_fallback_action_is_refused_before_any_draw() {
    let encounter = engine::overworld::wild_encounter::WildEncounter {
        species: TRAPINCH,
        level: 5,
        slot: 0,
    };
    let mut rng = Rng::new(TURN_SEED);

    let refusal = start_wild_battle(
        aron_with(vec![BIDE], &[]),
        encounter,
        super::test_support::TEST_PLAYER_TRAINER_ID,
        &mut rng,
    );

    assert_eq!(
        refusal.err(),
        Some(BattleError::UnsupportedMoveEffect(BIDE))
    );
    assert_eq!(rng.state(), Rng::new(TURN_SEED).state());
}

/// On Mirage Tower 1F, where a held lead meets Arena Trap, a lead with no fallback action
/// rolls nothing: no draw, and no battle that could only end as a failed turn.
#[test]
fn a_lead_without_a_fallback_action_rolls_no_encounter() {
    let mut phase = crate::flow::overworld_phase::OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene_with_special_tiles(
            10,
            10,
            &[
                ((3, 5), engine::overworld::metatile_behavior::MB_TALL_GRASS),
                ((7, 5), engine::overworld::metatile_behavior::MB_TALL_GRASS),
            ],
        ),
        assets::MapId("MAP_MIRAGE_TOWER_1F"),
        engine::overworld::PlayerState::new((2, 5), 3, engine::overworld::Direction::East),
        None,
    )
    .with_private_object_event_rng();
    phase.rng = Rng::new(TURN_SEED);
    phase.set_fresh_lead_for_test(aron_with(vec![BIDE], &[]));
    assert!(!phase.wild_lead_admissible());

    super::test_support::walk_east_and_land(&mut phase, 5);

    assert_eq!(phase.player.position(), (7, 5));
    assert!(!phase.is_wild_battle_active());
    assert_eq!(phase.rng.state(), Rng::new(TURN_SEED).state());
}

/// A phase on `map`, five tiles west of a grass tile the seeded roll fires on, led by
/// `lead`.
fn phase_on(
    map: &'static str,
    lead: BattlePokemon,
) -> crate::flow::overworld_phase::OverworldPhase {
    let mut phase = crate::flow::overworld_phase::OverworldPhase::for_test(
        crate::overworld::test_support::synthetic_scene_with_special_tiles(
            10,
            10,
            &[((7, 5), engine::overworld::metatile_behavior::MB_TALL_GRASS)],
        ),
        assets::MapId(map),
        engine::overworld::PlayerState::new((2, 5), 3, engine::overworld::Direction::East),
        None,
    )
    .with_private_object_event_rng();
    phase.rng = Rng::new(TURN_SEED);
    phase.set_fresh_lead_for_test(lead);
    phase
}

/// Route 101's land table rolls no trapping opponent, so no trap can refuse a Run there and
/// no member needs a fallback move: a lead with PP only on a move the engine cannot execute
/// still rolls encounters, and the encounter starts.
#[test]
fn a_map_no_trap_can_roll_on_keeps_a_lead_with_only_unsupported_moves() {
    let mut phase = phase_on("MAP_ROUTE101", aron_with(vec![BIDE], &[]));
    assert!(phase.wild_lead_admissible());
    assert_eq!(phase.wild_lead_refusal, None);

    super::test_support::walk_east_and_land(&mut phase, 5);

    assert!(phase.is_wild_battle_active(), "the encounter rolls");
}

/// A trap in the table that cannot hold the member needs no fallback for it either: Arena
/// Trap lets a Flying lead run, so on Mirage Tower 1F a Flying lead with only Bide rolls.
#[test]
fn a_trap_that_cannot_hold_the_lead_does_not_screen_it() {
    let pidgey = player_mon(16, 100, vec![BIDE]);
    assert!(pidgey.types().contains(&assets::Type::Flying));
    let mut phase = phase_on("MAP_MIRAGE_TOWER_1F", pidgey);
    assert!(phase.wild_lead_admissible());
}

/// The fallback must last the battle, not one turn: Tackle with a single PP left and Bide
/// with PP would admit the lead, spend Tackle on the first trapped turn, and fail the
/// second on Bide with no outcome. The member is refused on a map whose trap holds it
/// whenever any move with PP is one the engine cannot execute.
#[test]
fn a_held_lead_needs_every_move_with_pp_to_be_executable() {
    let mut lead = aron_with(vec![MoveId::TACKLE, BIDE], &[]);
    while lead.moves()[0].pp > 1 {
        lead.deduct_pp(0).unwrap();
    }
    let mut phase = phase_on("MAP_MIRAGE_TOWER_1F", lead);

    assert!(!phase.wild_lead_admissible());
    assert_eq!(
        phase.wild_lead_refusal,
        Some(BattleError::UnsupportedMoveEffect(BIDE))
    );
}

/// The refusal is judged against the opponents the map can roll, not a neutral probe: a
/// Serene Grace Jirachi with Confusion passes against a Shield Dust Wurmple but its turn is
/// refused against Mirage Tower 1F's Arena Trap Trapinch, so it is screened there and
/// admitted on Route 101, where nothing traps it.
#[test]
fn a_move_a_trapping_opponent_refuses_screens_the_lead_on_its_map() {
    let jirachi = || player_mon(409, 100, vec![MoveId::CONFUSION]);
    let mut battle = battle_against(jirachi(), splasher(TRAPINCH, 1));
    let mut rng = Rng::new(TURN_SEED);
    assert_eq!(
        battle
            .take_turn(PlayerAction::UseMove(0), &mut SharedRng::new(&mut rng))
            .map_err(|error| error.error()),
        Err(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        )),
        "setup: the trapper refuses the move"
    );

    let mut trap_map = phase_on("MAP_MIRAGE_TOWER_1F", jirachi());
    assert!(!trap_map.wild_lead_admissible());
    assert_eq!(
        trap_map.wild_lead_refusal,
        Some(BattleError::UnportedAbilityInteraction(
            AbilityId::SERENE_GRACE
        ))
    );
    assert!(phase_on("MAP_ROUTE101", jirachi()).wild_lead_admissible());
}

/// The start judges the lead against the opponent its own draws will build: a Trapinch that
/// rolls Hyper Cutter cannot trap, so a Bide-only lead starts the battle, while one that
/// rolls Arena Trap is refused before any draw.
#[test]
fn the_start_judges_the_lead_against_the_rolled_trapinchs_ability() {
    let mut seen = (false, false);
    for seed in 0..64u32 {
        let encounter = engine::overworld::wild_encounter::WildEncounter {
            species: TRAPINCH,
            level: 20,
            slot: 0,
        };
        let mut rng = Rng::new(seed);
        let ability = battle::build_wild_pokemon(
            &Dex::new(),
            TRAPINCH,
            20,
            battle::initial_moveset(TRAPINCH, 20),
            None,
            None,
            &mut SharedRng::new(&mut Rng::new(seed)),
        )
        .expect("Trapinch builds")
        .ability();
        let start = start_wild_battle(
            aron_with(vec![BIDE], &[]),
            encounter,
            super::test_support::TEST_PLAYER_TRAINER_ID,
            &mut rng,
        );
        match ability {
            AbilityId::HYPER_CUTTER => {
                assert!(start.is_ok(), "seed {seed}");
                seen.0 = true;
            }
            AbilityId::ARENA_TRAP => {
                assert_eq!(
                    start.err(),
                    Some(BattleError::UnsupportedMoveEffect(BIDE)),
                    "seed {seed}"
                );
                assert_eq!(rng.state(), Rng::new(seed).state(), "seed {seed}");
                seen.1 = true;
            }
            other => panic!("seed {seed}: unexpected ability {other:?}"),
        }
    }
    assert_eq!(seen, (true, true), "both ability slots rolled");
}

/// A Trapinch lead on the ability slot that carries Arena Trap, knowing only Bide.
fn arena_trap_trapinch_with_only_bide() -> BattlePokemon {
    [0, 1]
        .into_iter()
        .map(|slot| player_mon(TRAPINCH.0, 100, vec![BIDE]).with_ability_slot(slot))
        .find(|lead| lead.ability() == AbilityId::ARENA_TRAP)
        .expect("Trapinch's second slot is Arena Trap")
}

/// A screen of `map` whose table, like Route 102's, can roll a Ralts that carries Trace. The
/// real Route 102 is not fightable yet, so no roll reaches its screen: this one is built
/// by hand to prove the lead judgment the screen owns.
fn screen_rolling_a_tracing_ralts(map: assets::MapId) -> super::WildTableScreen {
    let tracer = [0, 1]
        .into_iter()
        .map(|slot| splasher(SpeciesId::RALTS, slot))
        .find(|ralts| ralts.native_ability() == AbilityId::TRACE)
        .expect("Ralts's second slot is Trace");
    super::WildTableScreen {
        tracers: vec![tracer],
        ..super::WildTableScreen::with_verdict(map, true)
    }
}

/// A table that can roll a Ralts holds a lead whose ability is a trap through Trace, which
/// copies it when the battle opens: against an Arena Trap lead whose only move with PP cannot
/// run, the roll is refused before any draw. A Trapinch lead on its Hyper Cutter slot hands a
/// Ralts no trap.
#[test]
fn a_lead_is_judged_against_a_trap_a_rollable_trace_holder_copies() {
    let map = assets::MapId("MAP_ROUTE101");
    let mut phase = phase_on("MAP_ROUTE101", arena_trap_trapinch_with_only_bide());
    phase.wild_table_screen = Some(screen_rolling_a_tracing_ralts(map));
    assert!(!phase.wild_lead_admissible());
    assert_eq!(
        phase.wild_lead_refusal,
        Some(BattleError::UnsupportedMoveEffect(BIDE))
    );

    let hyper_cutter = player_mon(TRAPINCH.0, 100, vec![BIDE]).with_ability_slot(0);
    assert_eq!(hyper_cutter.ability(), AbilityId::HYPER_CUTTER);
    let mut phase = phase_on("MAP_ROUTE101", hyper_cutter);
    phase.wild_table_screen = Some(screen_rolling_a_tracing_ralts(map));
    assert!(phase.wild_lead_admissible());
}

/// The start judges the lead against the opponent its own draws will build: a Ralts that
/// rolls Trace copies the Arena Trap lead's trap and the start is refused before any draw,
/// while one that rolls Synchronize traps nothing and the Bide-only lead starts.
#[test]
fn the_start_judges_the_lead_against_an_arena_trap_the_rolled_ralts_traces() {
    let mut seen = (false, false);
    for seed in 0..64u32 {
        let rolled = battle::build_wild_pokemon(
            &Dex::new(),
            SpeciesId::RALTS,
            5,
            battle::initial_moveset(SpeciesId::RALTS, 5),
            None,
            None,
            &mut SharedRng::new(&mut Rng::new(seed)),
        )
        .expect("Ralts builds");
        let mut rng = Rng::new(seed);
        let start = start_wild_battle(
            arena_trap_trapinch_with_only_bide(),
            engine::overworld::wild_encounter::WildEncounter {
                species: SpeciesId::RALTS,
                level: 5,
                slot: 0,
            },
            super::test_support::TEST_PLAYER_TRAINER_ID,
            &mut rng,
        );
        match rolled.native_ability() {
            AbilityId::SYNCHRONIZE => {
                assert!(start.is_ok(), "seed {seed}");
                seen.0 = true;
            }
            AbilityId::TRACE => {
                assert_eq!(
                    start.err(),
                    Some(BattleError::UnsupportedMoveEffect(BIDE)),
                    "seed {seed}"
                );
                assert_eq!(rng.state(), Rng::new(seed).state(), "seed {seed}");
                seen.1 = true;
            }
            other => panic!("seed {seed}: unexpected ability {other:?}"),
        }
    }
    assert_eq!(seen, (true, true), "both ability slots rolled");
}

/// Standing still lands on no tile, so no encounter can roll; the lead screen (which builds
/// and simulates a throwaway battle against each trapper) has nothing to gate and should not
/// run on such a frame.
#[test]
fn an_idle_frame_with_no_landing_does_not_run_the_lead_screen() {
    let mut phase = phase_on("MAP_MIRAGE_TOWER_1F", aron_with(vec![BIDE], &[]));
    assert_eq!(
        phase.wild_lead_refusal, None,
        "setup: no screen has run yet"
    );

    phase.step(platform::ButtonState::new());

    assert_eq!(phase.player.position(), (2, 5), "no step was taken");
    assert_eq!(
        phase.wild_lead_refusal, None,
        "the lead screen ran on a frame no landing could roll on"
    );
}
