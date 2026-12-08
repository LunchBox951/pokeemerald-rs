//! Belly Drum (`BattleScript_EffectBellyDrum`, `data/battle_scripts_1.s:1776`-
//! `:1788`) with `Cmd_maxattackhalvehp` (`src/battle_script_commands.c:8785`-
//! `:8806`).
//!
//! The script has no accuracy check, so neither outcome draws from the RNG,
//! whatever the move data's accuracy says. Snatch, which would redirect the
//! move at `Cmd_attackcanceler`, is outside this battle model.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::stat_stage::StatStage;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_belly_drum_move`].
pub(super) fn is_belly_drum_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::BELLY_DRUM
}

/// Validates move lookup, the Belly Drum effect and combat type; consumes no
/// RNG. Returns `Ok(())` for a Belly Drum move and the first [`BattleError`]
/// otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_belly_drum_effect)
}

/// The HP Belly Drum pays: half of maximum HP, never less than one.
const fn hp_cost(max_hp: u32) -> u32 {
    let half = max_hp / 2;
    if half == 0 {
        1
    } else {
        half
    }
}

impl Battle {
    /// Runs the Belly Drum script after the shared canceller and PP steps.
    /// When the user's Attack is below its maximum and its HP is strictly
    /// above the cost, pays the cost, sets Attack straight to
    /// [`StatStage::MAX`] and reports [`BattleEvent::CutHpMaxedAttack`];
    /// otherwise nothing changes and the move reports
    /// [`BattleEvent::ButItFailed`]. Draws nothing from the RNG and leaves
    /// every other stage, the target and the user's status alone.
    pub(super) fn execute_belly_drum_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let user = self.battlers(attacker_is_player).0;
        let cost = hp_cost(user.stats().max_hp);
        if user.stages().attack == StatStage::MAX || user.current_hp() <= cost {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return;
        }
        let user = self.battler_mut(attacker_is_player);
        user.apply_damage(cost);
        user.stages_mut().attack = StatStage::MAX;
        events.push(BattleEvent::CutHpMaxedAttack {
            by_player: attacker_is_player,
            move_id,
            hp_lost: cost,
        });
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveEffect, MoveId, SpeciesId};

    use super::super::last_landed_from;
    use super::{ensure_resolvable, hp_cost, is_belly_drum_effect};
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent, BattlerSide, LastLandedMove};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::{BattlePokemon, Stats};
    use crate::stat_stage::StatStage;
    use crate::status1::Status1;

    /// Draws zero, which the constructor's single seed draw needs.
    struct ZeroRng;
    impl BattleRng for ZeroRng {
        fn next_u16(&mut self) -> u16 {
            0
        }
    }

    /// Panics on any draw: the move alone must not touch the RNG.
    struct NoDrawRng;
    impl BattleRng for NoDrawRng {
        fn next_u16(&mut self) -> u16 {
            panic!("Belly Drum drew from the RNG");
        }
    }

    fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
        BattlePokemon::new(
            dex,
            species,
            level,
            fixed_ivs(255),
            0,
            vec![MoveId::BELLY_DRUM],
        )
        .expect("dex-resident")
    }

    /// A battle whose player has `max_hp` and `current_hp`.
    fn battle_with_user_hp(dex: &Dex, max_hp: u32, current_hp: u32) -> Battle {
        let base = mon(dex, SpeciesId::RATTATA, 50);
        let stats = Stats {
            max_hp,
            ..base.stats()
        };
        Battle::new(
            dex.clone(),
            base.with_cached_stats(stats, current_hp),
            mon(dex, SpeciesId::ZIGZAGOON, 5),
            false,
            &mut ZeroRng,
        )
        .unwrap()
    }

    fn stage(offset: i8) -> StatStage {
        StatStage::new(offset).unwrap()
    }

    #[test]
    fn only_the_belly_drum_effect_is_claimed() {
        assert!(is_belly_drum_effect(MoveEffect::BELLY_DRUM));
        assert!(!is_belly_drum_effect(MoveEffect::REFRESH));
        let dex = Dex::new();
        assert_eq!(ensure_resolvable(&dex, MoveId::BELLY_DRUM), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::REFRESH),
            Err(BattleError::UnsupportedMoveEffect(MoveId::REFRESH))
        );
    }

    #[test]
    fn the_cost_is_half_of_maximum_rounded_down_and_at_least_one() {
        for (max_hp, cost) in [
            (0, 1),
            (1, 1),
            (2, 1),
            (3, 1),
            (100, 50),
            (101, 50),
            (255, 127),
        ] {
            assert_eq!(hp_cost(max_hp), cost, "max HP {max_hp}");
        }
    }

    #[test]
    fn hp_one_above_the_cost_pays_it_and_hp_at_the_cost_fails() {
        for (max_hp, cost) in [(100_u32, 50_u32), (101, 50), (2, 1), (1, 1)] {
            for by_player in [true, false] {
                let dex = Dex::new();
                let mut battle = battle_with_user_hp(&dex, max_hp, cost + 1);
                if !by_player {
                    std::mem::swap(&mut battle.player, &mut battle.enemy);
                }
                let target = battle.battlers(!by_player).0.clone();
                let mut events = Vec::new();

                battle.execute_belly_drum_move(by_player, MoveId::BELLY_DRUM, &mut events);

                let user = battle.battlers(by_player).0;
                assert_eq!(user.current_hp(), 1, "max HP {max_hp}");
                assert_eq!(user.stages().attack, StatStage::MAX);
                assert_eq!(battle.battlers(!by_player).0, &target);
                assert_eq!(
                    events,
                    [BattleEvent::CutHpMaxedAttack {
                        by_player,
                        move_id: MoveId::BELLY_DRUM,
                        hp_lost: cost
                    }]
                );

                let mut at_cost = battle_with_user_hp(&dex, max_hp, cost);
                let before = at_cost.player.clone();
                let mut events = Vec::new();
                at_cost.execute_belly_drum_move(true, MoveId::BELLY_DRUM, &mut events);
                assert_eq!(at_cost.player, before, "max HP {max_hp}");
                assert_eq!(
                    events,
                    [BattleEvent::ButItFailed {
                        by_player: true,
                        move_id: MoveId::BELLY_DRUM
                    }]
                );
            }
        }
    }

    #[test]
    fn maximum_attack_fails_without_losing_hp() {
        let dex = Dex::new();
        let mut battle = battle_with_user_hp(&dex, 100, 100);
        battle.player.stages_mut().attack = StatStage::MAX;
        let before = battle.player.clone();
        let mut events = Vec::new();

        battle.execute_belly_drum_move(true, MoveId::BELLY_DRUM, &mut events);

        assert_eq!(battle.player, before);
        assert_eq!(
            events,
            [BattleEvent::ButItFailed {
                by_player: true,
                move_id: MoveId::BELLY_DRUM
            }]
        );
    }

    #[test]
    fn success_sets_attack_directly_and_keeps_every_other_field() {
        for start in [-6, -2, 0, 5] {
            let dex = Dex::new();
            let mut battle = battle_with_user_hp(&dex, 100, 100);
            battle.player.stages_mut().attack = stage(start);
            battle.player.stages_mut().speed = stage(-3);
            battle.player.set_status1(Status1::Burned);
            let mut expected = battle.player.clone();
            expected.apply_damage(50);
            expected.stages_mut().attack = StatStage::MAX;
            let enemy = battle.enemy.clone();
            let mut events = Vec::new();

            battle.execute_belly_drum_move(true, MoveId::BELLY_DRUM, &mut events);

            assert_eq!(battle.player, expected, "start {start}");
            assert_eq!(battle.enemy, enemy, "start {start}");
        }
    }

    #[test]
    fn success_lands_the_move_and_failure_does_not() {
        let landed = [BattleEvent::CutHpMaxedAttack {
            by_player: true,
            move_id: MoveId::BELLY_DRUM,
            hp_lost: 50,
        }];
        let failed = [BattleEvent::ButItFailed {
            by_player: true,
            move_id: MoveId::BELLY_DRUM,
        }];
        assert_eq!(
            last_landed_from(&landed, MoveId::BELLY_DRUM),
            LastLandedMove::Move(MoveId::BELLY_DRUM)
        );
        assert_eq!(
            last_landed_from(&failed, MoveId::BELLY_DRUM),
            LastLandedMove::Unavailable
        );
    }

    #[test]
    fn the_move_history_tells_the_cut_from_the_failure() {
        let dex = Dex::new();
        let mut battle = battle_with_user_hp(&dex, 100, 100);
        let history =
            |battle: &Battle| battle.battler_states[BattlerSide::Player.index()].last_landed_move();

        battle
            .execute_move(true, MoveId::BELLY_DRUM, &mut NoDrawRng, &mut Vec::new())
            .unwrap();
        assert_eq!(history(&battle), LastLandedMove::Move(MoveId::BELLY_DRUM));

        battle
            .execute_move(true, MoveId::BELLY_DRUM, &mut NoDrawRng, &mut Vec::new())
            .unwrap();
        assert_eq!(history(&battle), LastLandedMove::Unavailable);
    }

    #[test]
    fn the_registered_pipeline_executes_without_a_draw() {
        let dex = Dex::new();
        let mut battle = battle_with_user_hp(&dex, 100, 100);
        let mut events = Vec::new();

        battle
            .execute_move(true, MoveId::BELLY_DRUM, &mut NoDrawRng, &mut events)
            .unwrap();

        assert_eq!(battle.player.current_hp(), 50);
        assert_eq!(battle.player.stages().attack, StatStage::MAX);

        let mut events = Vec::new();
        battle
            .execute_move(true, MoveId::BELLY_DRUM, &mut NoDrawRng, &mut events)
            .unwrap();
        assert_eq!(battle.player.current_hp(), 50);
    }
}
