//! Pain Split (`BattleScript_EffectPainSplit`,
//! `data/battle_scripts_1.s:1239`-`:1255`) with `Cmd_painsplitdmgcalc`
//! (`src/battle_script_commands.c:8049`-`:8071`).
//!
//! The script's accuracy operand skips the accuracy roll, so the move draws
//! nothing from the RNG once the shared canceller has passed, whatever the
//! move data's accuracy says. It reads no
//! type effectiveness, so a Ghost target does not stop it, and it makes no
//! critical, variance or effect-chance roll. Both HP values come from the
//! snapshot taken before either changes: the floored average is applied to
//! the user first, then to the target, and each side is capped only by its own
//! maximum HP, so a cap never hands the surplus to the other side.
//!
//! The command's Substitute failure, and the accuracy operand's Lock-On,
//! Protect and semi-invulnerable branches, need state this battle model does
//! not hold, so none can fail the move here.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::BattlePokemon;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_pain_split_move`].
pub(super) fn is_pain_split_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::PAIN_SPLIT
}

/// Validates move lookup, the Pain Split effect and combat type; consumes no
/// RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_pain_split_effect)
}

/// The floored average of two HP values, without overflowing their sum.
const fn shared_hp(user_hp: u32, target_hp: u32) -> u32 {
    user_hp.midpoint(target_hp)
}

/// Moves `battler` to `shared` HP the way `Cmd_datahpupdate` applies the
/// signed difference: a gain stops at maximum HP, a loss at zero.
fn set_to_shared(battler: &mut BattlePokemon, shared: u32) {
    let current = battler.current_hp();
    if shared > current {
        battler.heal_hp(shared - current);
    } else {
        battler.apply_damage(current - shared);
    }
}

impl Battle {
    /// Runs the Pain Split script after the shared canceller and PP steps.
    /// Reports the user's HP, then the target's, as two
    /// [`BattleEvent::PainSplitHpChanged`]; an unchanged HP still reports.
    pub(super) fn execute_pain_split_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let (user, target) = self.battlers(attacker_is_player);
        let shared = shared_hp(user.current_hp(), target.current_hp());
        for battler_is_player in [attacker_is_player, !attacker_is_player] {
            let battler = self.battler_mut(battler_is_player);
            let hp_before = battler.current_hp();
            set_to_shared(battler, shared);
            events.push(BattleEvent::PainSplitHpChanged {
                by_player: attacker_is_player,
                move_id,
                battler_is_player,
                hp_before,
                hp_after: battler.current_hp(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use assets::{AbilityId, MoveEffect, MoveId, SpeciesId, Type};

    use super::{ensure_resolvable, is_pain_split_effect, shared_hp};
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::BattlePokemon;

    /// Draws zero, which the constructor's single seed draw needs.
    struct ZeroRng;
    impl BattleRng for ZeroRng {
        fn next_u16(&mut self) -> u16 {
            0
        }
    }

    /// A level 50 Rattata whose HP is set exactly: `max_hp` is replaced and
    /// `hp` becomes the current value.
    fn mon(dex: &Dex, species: SpeciesId, hp: u32, max_hp: u32) -> BattlePokemon {
        let base = BattlePokemon::new(
            dex,
            species,
            50,
            fixed_ivs(255),
            0,
            vec![MoveId::PAIN_SPLIT],
        )
        .expect("dex-resident");
        let mut stats = base.stats();
        stats.max_hp = max_hp;
        base.with_cached_stats(stats, hp)
    }

    fn battle(player: BattlePokemon, enemy: BattlePokemon) -> Battle {
        Battle::new(Dex::new(), player, enemy, false, &mut ZeroRng).unwrap()
    }

    fn hp_event(
        by_player: bool,
        battler_is_player: bool,
        hp_before: u32,
        hp_after: u32,
    ) -> BattleEvent {
        BattleEvent::PainSplitHpChanged {
            by_player,
            move_id: MoveId::PAIN_SPLIT,
            battler_is_player,
            hp_before,
            hp_after,
        }
    }

    #[test]
    fn only_the_pain_split_effect_is_claimed() {
        assert!(is_pain_split_effect(MoveEffect::PAIN_SPLIT));
        assert!(!is_pain_split_effect(MoveEffect::PSYCH_UP));
        let dex = Dex::new();
        assert_eq!(ensure_resolvable(&dex, MoveId::PAIN_SPLIT), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::PSYCH_UP),
            Err(BattleError::UnsupportedMoveEffect(MoveId::PSYCH_UP))
        );
    }

    #[test]
    fn the_shared_value_is_the_floored_average_even_past_u32() {
        for (user, target, shared) in [
            (10, 90, 50),
            (10, 91, 50),
            (91, 10, 50),
            (1, 2, 1),
            (7, 7, 7),
            (0, 1, 0),
            (u32::MAX, u32::MAX, u32::MAX),
            (u32::MAX, u32::MAX - 1, u32::MAX - 1),
            (u32::MAX, 0, u32::MAX / 2),
        ] {
            assert_eq!(shared_hp(user, target), shared, "{user} and {target}");
        }
    }

    #[test]
    fn each_side_is_capped_by_its_own_maximum_in_script_order() {
        // (user hp/max, target hp/max) -> (user hp, target hp)
        let cases = [
            ((10, 100), (90, 90), (50, 50)),
            ((90, 100), (10, 100), (50, 50)),
            ((10, 100), (91, 100), (50, 50)),
            ((91, 100), (10, 100), (50, 50)),
            ((10, 20), (90, 100), (20, 50)),
            ((90, 100), (10, 20), (50, 20)),
            ((40, 100), (40, 90), (40, 40)),
            ((20, 20), (20, 20), (20, 20)),
            ((1, 1), (99, 100), (1, 50)),
            ((99, 100), (1, 1), (50, 1)),
        ];
        for by_player in [true, false] {
            for ((user_hp, user_max), (target_hp, target_max), (user_after, target_after)) in cases
            {
                let dex = Dex::new();
                let user = mon(&dex, SpeciesId::RATTATA, user_hp, user_max);
                let target = mon(&dex, SpeciesId::ZIGZAGOON, target_hp, target_max);
                let mut battle = if by_player {
                    battle(user, target)
                } else {
                    battle(target, user)
                };
                let mut events = Vec::new();

                battle.execute_pain_split_move(by_player, MoveId::PAIN_SPLIT, &mut events);

                assert_eq!(
                    events,
                    [
                        hp_event(by_player, by_player, user_hp, user_after),
                        hp_event(by_player, !by_player, target_hp, target_after),
                    ],
                    "by_player={by_player} {user_hp}/{user_max} vs {target_hp}/{target_max}"
                );
                let (final_user, final_target) = battle.battlers(by_player);
                assert_eq!(final_user.current_hp(), user_after);
                assert_eq!(final_target.current_hp(), target_after);
                assert_eq!(final_user.stats().max_hp, user_max);
                assert_eq!(final_target.stats().max_hp, target_max);
            }
        }
    }

    /// Fails on any draw, so a pipeline that rolls anything is caught.
    struct NoDraw;
    impl BattleRng for NoDraw {
        fn next_u16(&mut self) -> u16 {
            panic!("Pain Split draws nothing");
        }
    }

    #[test]
    fn the_loss_is_not_move_damage_for_a_color_change_holder() {
        let dex = Dex::new();
        let user = mon(&dex, SpeciesId::RATTATA, 10, 100);
        let holder = mon(&dex, SpeciesId::KECLEON, 90, 100);
        assert_eq!(holder.ability(), AbilityId::COLOR_CHANGE);
        let mut battle = battle(user, holder);
        // Construction resets temporary types, so the borrowed type is set now.
        battle.enemy.set_temporary_type(Type::Water);
        let mut events = Vec::new();

        battle
            .execute_move(true, MoveId::PAIN_SPLIT, &mut NoDraw, &mut events)
            .unwrap();

        assert_eq!(battle.enemy().current_hp(), 50);
        assert_eq!(battle.enemy().types(), [Type::Water, Type::Water]);
        assert!(
            events
                .iter()
                .all(|event| matches!(event, BattleEvent::PainSplitHpChanged { .. })),
            "{events:?}"
        );
    }
}
