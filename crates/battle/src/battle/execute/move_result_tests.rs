use assets::{MoveId, SpeciesId};

use super::{MovePipeline, MoveResult};
use crate::battle::trainer::fixed_ivs;
use crate::battle::{Battle, BattleEvent, BattlerSide, LastLandedMove};
use crate::dex::Dex;
use crate::pokemon::BattlePokemon;
use crate::script_rng::SequenceRng;
use crate::stat_stage::StatStage;

/// A player Rattata that knows `move_id` against a Zigzagoon.
fn battle(move_id: MoveId) -> Battle {
    let dex = Dex::new();
    let mon = |species| {
        BattlePokemon::new(&dex, species, 50, fixed_ivs(255), 0, vec![move_id])
            .expect("dex-resident")
    };
    let (player, enemy) = (mon(SpeciesId::RATTATA), mon(SpeciesId::ZIGZAGOON));
    Battle::new(dex, player, enemy, false, &mut SequenceRng::new([0])).unwrap()
}

#[test]
fn the_typed_and_legacy_routes_agree_on_mud_sport_success_and_failure() {
    let move_id = MoveId::MUD_SPORT;
    for by_player in [true, false] {
        for already_flagged in [false, true] {
            let (event, result, landed) = if already_flagged {
                (
                    BattleEvent::ButItFailed { by_player, move_id },
                    MoveResult::NoEffect,
                    LastLandedMove::Unavailable,
                )
            } else {
                (
                    BattleEvent::ElectricityWeakened { by_player, move_id },
                    MoveResult::Landed,
                    LastLandedMove::Move(move_id),
                )
            };
            let prepared = || {
                let mut battle = battle(move_id);
                if already_flagged {
                    battle
                        .battler_mut(by_player)
                        .volatiles_mut()
                        .activate_mud_sport();
                }
                battle
            };
            let (mut typed, mut legacy) = (prepared(), prepared());
            let (mut typed_events, mut legacy_events) = (Vec::new(), Vec::new());
            let mut no_draws = SequenceRng::new([]);

            let typed_result = typed
                .execute_move_pipeline(
                    MovePipeline::MudSport,
                    by_player,
                    move_id,
                    &mut no_draws,
                    &mut typed_events,
                )
                .unwrap();
            let legacy_result = legacy
                .execute_legacy_move_pipeline(
                    MovePipeline::MudSport,
                    by_player,
                    move_id,
                    &mut no_draws,
                    &mut legacy_events,
                )
                .unwrap();

            assert_eq!((typed_result, legacy_result), (result, result));
            assert_eq!(typed_events, [event]);
            assert_eq!(legacy_events, typed_events);
            for (battle, result) in [(&mut typed, typed_result), (&mut legacy, legacy_result)] {
                battle
                    .record_move_end(by_player, move_id, true, result.last_landed_move(move_id))
                    .unwrap();
                // Mud Sport targets its user, so one record holds both halves.
                let side = BattlerSide::from_is_player(by_player);
                let state = battle.battler_states[side.index()];
                assert_eq!(state.last_landed_move(), landed);
                assert_eq!(state.last_hitter(), Some(side));
                assert_eq!(state.last_chosen_move(), Some(move_id));
            }
            assert_eq!(legacy.battler_states, typed.battler_states);
        }
    }
}

#[test]
fn the_legacy_route_keeps_missed_after_hit_apart_from_no_effect() {
    // Overheat finds its user's Sp. Atk floored once the hit has landed.
    let mut overheat = battle(MoveId::OVERHEAT);
    overheat.player.stages_mut().sp_attack = StatStage::MIN;
    // Tickle's floored Attack reports nothing; its Defense drop still runs.
    let mut tickle = battle(MoveId::TICKLE);
    tickle.enemy.stages_mut().attack = StatStage::MIN;

    for (mut battle, pipeline, move_id, expected) in [
        (
            overheat,
            MovePipeline::OrdinaryHit,
            MoveId::OVERHEAT,
            MoveResult::MissedAfterHit,
        ),
        (
            tickle,
            MovePipeline::Tickle,
            MoveId::TICKLE,
            MoveResult::NoEffect,
        ),
    ] {
        let result = battle
            .execute_legacy_move_pipeline(
                pipeline,
                true,
                move_id,
                &mut SequenceRng::new([0; 8]),
                &mut Vec::new(),
            )
            .unwrap();

        assert_eq!(result, expected);
    }
}
