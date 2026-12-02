//! `EFFECT_OVERHEAT` (Overheat, Psycho Boost) driven through complete turns:
//! ordinary damage, then a certain two-stage Special Attack drop on the *user*
//! (`BattleScript_EffectOverheat`, `pokeemerald/data/battle_scripts_1.s:2648-2650`,
//! `BattleScript_SAtkDown2`, `:3698-3707`).
//!
//! The effect is prepared with `MOVE_EFFECT_CERTAIN`, so `Cmd_seteffectwithchance`
//! takes its draw-free branch (`src/battle_script_commands.c:2917-2922`): a landed
//! hit spends the accuracy, critical and damage draws and no chance draw. The
//! drop passes `MOVE_EFFECT_CERTAIN` to `ChangeStatBuffs` too, which skips the
//! Clear Body and White Smoke guards (`:6987-7007`).

use crate::common::{max_iv_mon, SequenceRng};
use assets::{AbilityId, MoveId, SpeciesId};
use battle::battle::{BattlerSide, LastLandedMove};
use battle::{
    Battle, BattleError, BattleEvent, BattleOutcome, BattlePokemon, ChangedStat, Dex, PlayerAction,
    StatStage, StatStages, Status1,
};

const OVERHEAT: MoveId = MoveId::OVERHEAT;
const PSYCHO_BOOST: MoveId = MoveId::PSYCHO_BOOST;
const BOTH_MOVES: [MoveId; 2] = [OVERHEAT, PSYCHO_BOOST];

const RATTATA: u16 = 19;
const ZIGZAGOON: u16 = 288;
const POOCHYENA: u16 = 286;
const FLAREON: u16 = 136;
/// Rough Skin in its only ability slot.
const CARVANHA: u16 = 330;
/// Slow and bulky enough to survive a boosted hit from a level-10 Rattata.
const SNORLAX: u16 = SpeciesId::SNORLAX.0;
/// Clear Body in its only ability slot.
const BELDUM: u16 = SpeciesId::BELDUM.0;
/// White Smoke in its only ability slot.
const TORKOAL: u16 = SpeciesId::TORKOAL.0;
/// Serene Grace in its first ability slot.
const DUNSPARCE: u16 = 206;

/// The constructor, turn-start and enemy-selection draws.
const SETUP: [u16; 3] = [0, 0, 0];
/// A move's accuracy, no-crit and damage draws: all Overheat spends on a hit.
const LANDING: [u16; 3] = [0, 1, 0];
/// Tackle's landing draws and its discarded chance draw.
const TACKLE_TURN: [u16; 4] = [0, 1, 0, 0];

fn sp_attack_only(stage: i8) -> StatStages {
    StatStages {
        sp_attack: StatStage::new(stage).unwrap(),
        ..StatStages::default()
    }
}

fn user_with(move_id: MoveId) -> BattlePokemon {
    max_iv_mon(&Dex::new(), RATTATA, 10, vec![move_id])
}

fn plain(species: u16, level: u8) -> BattlePokemon {
    max_iv_mon(&Dex::new(), species, level, vec![MoveId::TACKLE])
}

fn no_stat_events(events: &[BattleEvent]) -> bool {
    !events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::StatRose { .. }
                | BattleEvent::StatWontGoHigher { .. }
                | BattleEvent::StatFell { .. }
                | BattleEvent::UserStatFell { .. }
                | BattleEvent::StatWontGoLower { .. }
                | BattleEvent::StatLossPrevented { .. }
        )
    })
}

fn user_and_other(battle: &Battle, by_player: bool) -> (&BattlePokemon, &BattlePokemon) {
    if by_player {
        (battle.player(), battle.enemy())
    } else {
        (battle.enemy(), battle.player())
    }
}

/// The faster Rattata uses the move first, then the other side Tackles. The
/// script holds no chance draw for the move, so `assert_exhausted` proves the
/// certain effect spent none.
fn turn(user: BattlePokemon, other: BattlePokemon, by_player: bool) -> (Battle, Vec<BattleEvent>) {
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain(TACKLE_TURN));
    let (player, enemy) = if by_player {
        (user, other)
    } else {
        (other, user)
    };
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    (battle, events)
}

fn hit_by(events: &[BattleEvent], by_player: bool, move_id: MoveId) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            BattleEvent::Hit { by_player: side, move_id: used, .. }
                if *side == by_player && *used == move_id
        )
    })
}

#[test]
fn a_landed_hit_drops_the_users_special_attack_by_two_and_spends_no_chance_draw() {
    for move_id in BOTH_MOVES {
        for by_player in [true, false] {
            let (battle, events) = turn(user_with(move_id), plain(ZIGZAGOON, 10), by_player);
            assert!(
                hit_by(&events, by_player, move_id),
                "{move_id:?}: {events:?}"
            );
            let (user, other) = user_and_other(&battle, by_player);
            assert_eq!(user.stages(), sp_attack_only(-2), "{move_id:?} {by_player}");
            assert_eq!(other.stages(), StatStages::default(), "{move_id:?}");
        }
    }
}

#[test]
fn minus_five_falls_to_minus_six_and_minus_six_stays() {
    for move_id in BOTH_MOVES {
        for (before, after) in [(0, -2), (-4, -6), (-5, -6), (-6, -6), (3, 1), (6, 4)] {
            let mut user = user_with(move_id);
            user.stages_mut().sp_attack = StatStage::new(before).unwrap();
            let (battle, _) = turn(user, plain(SNORLAX, 15), true);
            assert_eq!(
                battle.player().stages(),
                sp_attack_only(after),
                "{move_id:?} from {before}"
            );
            assert_eq!(battle.enemy().stages(), StatStages::default());
        }
    }
}

/// The user survives, so the drop lands even though the target faints in the
/// same hit: the effect battler is the user and `SetMoveEffect`'s `hp == 0`
/// guard reads it (`battle_script_commands.c:2240-2264`). Clear Body and White
/// Smoke would refuse an uncertain drop, but this one is certain.
#[test]
fn a_surviving_user_drops_when_the_hit_knocks_the_target_out_whatever_its_ability() {
    for move_id in BOTH_MOVES {
        for (species, ability) in [
            (RATTATA, None),
            (BELDUM, Some(AbilityId::CLEAR_BODY)),
            (TORKOAL, Some(AbilityId::WHITE_SMOKE)),
        ] {
            let dex = Dex::new();
            let player = max_iv_mon(&dex, species, 50, vec![move_id]);
            if let Some(ability) = ability {
                assert_eq!(player.ability(), ability);
            }
            let mut enemy = plain(ZIGZAGOON, 5);
            enemy.apply_damage(enemy.stats().max_hp - 1);
            let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING));
            let mut battle = Battle::new(dex, player, enemy, false, &mut rng).unwrap();
            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();

            rng.assert_exhausted();
            assert!(
                events.contains(&BattleEvent::Fainted { by_player: false }),
                "{events:?}"
            );
            assert_eq!(battle.outcome(), Some(BattleOutcome::PlayerWon));
            assert_eq!(
                battle.player().stages(),
                sp_attack_only(-2),
                "{move_id:?} {species}"
            );
            assert_eq!(battle.enemy().stages(), StatStages::default());
        }
    }
}

/// A forced accuracy miss ends the script before any effect.
#[test]
fn a_missed_hit_spends_one_draw_and_does_not_drop_the_user() {
    for move_id in BOTH_MOVES {
        for by_player in [true, false] {
            let mut user = user_with(move_id);
            user.stages_mut().accuracy = StatStage::MIN;
            let (player, enemy) = if by_player {
                (user, plain(ZIGZAGOON, 10))
            } else {
                (plain(ZIGZAGOON, 10), user)
            };
            let mut rng = SequenceRng::new(SETUP.into_iter().chain([99]).chain(TACKLE_TURN));
            let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
            let events = battle
                .take_turn(PlayerAction::UseMove(0), &mut rng)
                .unwrap();

            rng.assert_exhausted();
            assert!(
                events.contains(&BattleEvent::Missed { by_player, move_id }),
                "fixture sanity: {events:?}"
            );
            let (user_after, other_after) = user_and_other(&battle, by_player);
            assert_eq!(user_after.stages().sp_attack, StatStage::NEUTRAL);
            assert_eq!(other_after.stages(), StatStages::default());
        }
    }
}

/// An immune target makes the hit ineffective: `Cmd_seteffectwithchance`
/// skips the certain branch and spends its one discarded `Random() % 100`
/// before the `MOVE_RESULT_NO_EFFECT` test (`:2917-2930`), and the user keeps
/// its stage.
#[test]
fn a_no_effect_hit_spends_the_discarded_chance_draw_and_does_not_drop_the_user() {
    let mut rng = SequenceRng::new(
        SETUP
            .into_iter()
            .chain(LANDING)
            .chain([0])
            .chain(TACKLE_TURN),
    );
    let player = user_with(PSYCHO_BOOST);
    let enemy = plain(POOCHYENA, 10);
    let mut battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::NoEffect {
            by_player: true,
            move_id: PSYCHO_BOOST
        }),
        "fixture sanity: {events:?}"
    );
    assert!(no_stat_events(&events), "{events:?}");
    assert_eq!(battle.player().stages(), StatStages::default());
}

/// Flash Fire absorbs Overheat before the script reaches `seteffectwithchance`.
#[test]
fn an_absorbed_overheat_does_not_drop_the_user() {
    let mut rng = SequenceRng::new(SETUP.into_iter().chain([0]).chain(TACKLE_TURN));
    let enemy = plain(FLAREON, 10);
    assert_eq!(enemy.ability(), AbilityId::FLASH_FIRE);
    let mut battle = Battle::new(Dex::new(), user_with(OVERHEAT), enemy, false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    rng.assert_exhausted();
    assert!(
        events.contains(&BattleEvent::FlashFireAbsorbed {
            by_player: true,
            move_id: OVERHEAT,
            boosted: true
        }),
        "fixture sanity: {events:?}"
    );
    assert_eq!(battle.player().stages(), StatStages::default());
}

/// A certain effect never reaches the chance branch Serene Grace doubles, so
/// no refusal is needed.
#[test]
fn a_serene_grace_user_is_admitted_and_still_drops_by_two() {
    let user = max_iv_mon(&Dex::new(), DUNSPARCE, 20, vec![OVERHEAT]);
    assert_eq!(user.ability(), AbilityId::SERENE_GRACE);
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain(TACKLE_TURN));
    let mut battle = Battle::new(Dex::new(), user, plain(ZIGZAGOON, 5), false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();

    assert!(hit_by(&events, true, OVERHEAT), "{events:?}");
    assert_eq!(battle.player().stages(), sp_attack_only(-2));
}

/// Superpower shares the certain self-drop shape but a different effect, still
/// refused at selection.
#[test]
fn the_unported_certain_self_drop_sibling_stays_refused() {
    let dex = Dex::new();
    let player = max_iv_mon(&dex, RATTATA, 10, vec![MoveId::SUPERPOWER]);
    let mut rng = SequenceRng::new([0]);
    let mut battle = Battle::new(dex, player, plain(ZIGZAGOON, 10), false, &mut rng).unwrap();
    let turn_error = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap_err();
    assert_eq!(
        turn_error.error(),
        BattleError::UnsupportedMoveEffect(MoveId::SUPERPOWER)
    );
}

/// With the user's Special Attack already at -6, `ChangeStatBuffs` marks the
/// move `MOVE_RESULT_MISSED` (`battle_script_commands.c:7091-7092`;
/// `B_MSG_STAT_WONT_DECREASE` equals `B_MSG_STAT_WONT_INCREASE`), and move end
/// then skips the target's defrost (`:4257-4262`).
#[test]
fn a_floored_drop_leaves_a_frozen_target_frozen_but_an_unfloored_one_thaws_it() {
    let frozen_snorlax = || {
        let mut target = plain(SNORLAX, 15);
        target.set_status1(Status1::Frozen);
        target
    };

    let mut floored = user_with(OVERHEAT);
    floored.stages_mut().sp_attack = StatStage::MIN;
    // The frozen target's own freeze draw (residue 1) cancels its move.
    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain([1]));
    let mut battle = Battle::new(Dex::new(), floored, frozen_snorlax(), false, &mut rng).unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert!(hit_by(&events, true, OVERHEAT), "{events:?}");
    assert!(!events
        .iter()
        .any(|event| matches!(event, BattleEvent::TargetDefrosted { .. })));
    assert_eq!(battle.enemy().status1(), Status1::Frozen);
    assert_eq!(battle.player().stages(), sp_attack_only(-6));

    let mut rng = SequenceRng::new(SETUP.into_iter().chain(LANDING).chain(TACKLE_TURN));
    let mut battle = Battle::new(
        Dex::new(),
        user_with(OVERHEAT),
        frozen_snorlax(),
        false,
        &mut rng,
    )
    .unwrap();
    let events = battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    assert!(events.contains(&BattleEvent::TargetDefrosted {
        by_player: true,
        move_id: OVERHEAT
    }));
    assert_eq!(battle.enemy().status1(), Status1::Healthy);
}

/// The same no-effect result suppresses `ABILITYEFFECT_ON_DAMAGE`, so a Rough
/// Skin target does not hurt a user whose drop is floored (`battle_util.c:2753`).
#[test]
fn a_floored_drop_suppresses_the_targets_contact_ability() {
    for (stage, expect_rough_skin) in [(StatStage::MIN, false), (StatStage::NEUTRAL, true)] {
        let dex = Dex::new();
        let mut user = max_iv_mon(&dex, RATTATA, 50, vec![OVERHEAT]);
        user.stages_mut().sp_attack = stage;
        let target = max_iv_mon(&dex, CARVANHA, 50, vec![MoveId::TACKLE]);
        assert_eq!(target.ability(), AbilityId::ROUGH_SKIN);
        let (_, events) = turn(user, target, true);
        let rough_skin = events
            .iter()
            .any(|event| matches!(event, BattleEvent::RoughSkinDamage { .. }));
        assert_eq!(rough_skin, expect_rough_skin, "{stage:?}: {events:?}");
    }
}

fn user_stat_fell(by_player: bool, move_id: MoveId, new_stage: i8) -> BattleEvent {
    BattleEvent::UserStatFell {
        by_player,
        move_id,
        stat: ChangedStat::SpAttack,
        new_stage: StatStage::new(new_stage).unwrap(),
        magnitude: 2,
    }
}

fn user_fall_events(events: &[BattleEvent]) -> Vec<&BattleEvent> {
    events
        .iter()
        .filter(|event| matches!(event, BattleEvent::UserStatFell { .. }))
        .collect()
}

/// `BattleScript_SAtkDown2` prints the user's drop after the hit
/// (`data/battle_scripts_1.s:3702-3705`), through the user-side event, never
/// the target-side `StatFell`.
#[test]
fn an_unfloored_drop_reports_one_user_side_event_after_the_hit() {
    for move_id in BOTH_MOVES {
        for by_player in [true, false] {
            for (before, after) in [(0, -2), (-4, -6), (-5, -6)] {
                let mut user = user_with(move_id);
                user.stages_mut().sp_attack = StatStage::new(before).unwrap();
                let (_, events) = turn(user, plain(SNORLAX, 15), by_player);
                assert_eq!(
                    user_fall_events(&events),
                    vec![&user_stat_fell(by_player, move_id, after)],
                    "{move_id:?} player user {by_player} from {before}"
                );
                assert!(
                    !events
                        .iter()
                        .any(|event| matches!(event, BattleEvent::StatFell { .. })),
                    "the target-side event stays unused: {events:?}"
                );
                let hit = events
                    .iter()
                    .position(|event| matches!(event, BattleEvent::Hit { .. }))
                    .unwrap();
                let fell = events
                    .iter()
                    .position(|event| matches!(event, BattleEvent::UserStatFell { .. }))
                    .unwrap();
                assert!(hit < fell, "{events:?}");
            }
        }
    }
}

/// The script jumps past its message at the minimum stage
/// (`data/battle_scripts_1.s:3703`).
#[test]
fn a_floored_drop_reports_no_event() {
    let mut user = user_with(OVERHEAT);
    user.stages_mut().sp_attack = StatStage::MIN;
    let (_, events) = turn(user, plain(SNORLAX, 15), true);
    assert!(no_stat_events(&events), "{events:?}");
}

/// The faster level-15 Zigzagoon Tackles first, so the user's Overheat is the
/// last action of the turn and the target's landed-move record is what it
/// left.
fn overheat_last_in_turn(user: BattlePokemon, landing: &[u16]) -> Battle {
    let mut rng = SequenceRng::new(
        SETUP
            .into_iter()
            .chain(TACKLE_TURN)
            .chain(landing.iter().copied()),
    );
    let mut battle = Battle::new(Dex::new(), user, plain(ZIGZAGOON, 15), false, &mut rng).unwrap();
    battle
        .take_turn(PlayerAction::UseMove(0), &mut rng)
        .unwrap();
    rng.assert_exhausted();
    battle
}

fn enemy_landed(battle: &Battle) -> LastLandedMove {
    battle.battler_state(BattlerSide::Enemy).last_landed_move()
}

/// `MOVE_RESULT_MISSED` from the floored drop makes the target's landed-move
/// record unavailable (`battle_script_commands.c:4419-4433`).
#[test]
fn a_floored_drop_makes_the_targets_landed_move_unavailable() {
    for (stage, expected) in [
        (StatStage::MIN, LastLandedMove::Unavailable),
        (StatStage::NEUTRAL, LastLandedMove::Move(OVERHEAT)),
    ] {
        let mut user = user_with(OVERHEAT);
        user.stages_mut().sp_attack = stage;
        let battle = overheat_last_in_turn(user, &LANDING);
        assert_eq!(enemy_landed(&battle), expected, "{stage:?}");
    }
}

/// Flash Fire absorbs the move before the drop script runs, so the floored
/// override does not apply and the absorbed move still counts as landed
/// (`data/battle_scripts_1.s:4103-4108`; Flash Fire leaves `gMoveResultFlags`
/// alone, `battle_script_commands.c:4419-4433`).
#[test]
fn an_absorbed_overheat_keeps_the_targets_landed_move_even_with_a_floored_user() {
    for stage in [StatStage::MIN, StatStage::NEUTRAL] {
        let dex = Dex::new();
        let mut user = user_with(OVERHEAT);
        user.stages_mut().sp_attack = stage;
        // Faster than the level-10 Rattata, so it moves first.
        let flareon = max_iv_mon(&dex, FLAREON, 30, vec![MoveId::SWORDS_DANCE]);
        assert_eq!(flareon.ability(), AbilityId::FLASH_FIRE);
        let mut rng = SequenceRng::new(SETUP.into_iter().chain([0]));
        let mut battle = Battle::new(dex, user, flareon, false, &mut rng).unwrap();
        let events = battle
            .take_turn(PlayerAction::UseMove(0), &mut rng)
            .unwrap();

        rng.assert_exhausted();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, BattleEvent::FlashFireAbsorbed { .. })),
            "fixture sanity: {events:?}"
        );
        assert_eq!(
            enemy_landed(&battle),
            LastLandedMove::Move(OVERHEAT),
            "{stage:?}"
        );
    }
}

/// A miss and an immunity set their own result, so the landed record is
/// unavailable whether or not the user sat at the floor.
#[test]
fn a_missed_overheat_leaves_the_targets_landed_move_unavailable_at_any_stage() {
    for stage in [StatStage::MIN, StatStage::NEUTRAL] {
        let mut user = user_with(OVERHEAT);
        user.stages_mut().sp_attack = stage;
        user.stages_mut().accuracy = StatStage::MIN;
        let battle = overheat_last_in_turn(user, &[99]);
        assert_eq!(
            enemy_landed(&battle),
            LastLandedMove::Unavailable,
            "{stage:?}"
        );
    }
}
