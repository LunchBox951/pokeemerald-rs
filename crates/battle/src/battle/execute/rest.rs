//! Rest (`BattleScript_EffectRest`, `data/battle_scripts_1.s:735`-`:760`)
//! with `Cmd_trysetrest` (`src/battle_script_commands.c:6762`-`:6782`) and the
//! sleep-prevention slice of `Cmd_jumpifcantmakeasleep` (`:6823`-`:6847`).
//!
//! The script checks, in order, that the user is already asleep, that its
//! ability keeps it awake, and that its HP is already full, before it
//! replaces the user's whole primary status with a fixed three-turn sleep and
//! then heals it to maximum HP. Nothing in it draws from the RNG: the
//! duration is the constant `STATUS1_SLEEP_TURN(3)`, not the drawn two to five
//! turns of `SetMoveEffect`'s sleep, and the script has no accuracy check.
//! Uproar, which `UproarWakeUpCheck` scans first, is outside this battle
//! model, and so is Snatch.

use assets::{AbilityId, MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::BattlePokemon;
use crate::status1::Status1;

use super::{Battle, BattleEvent};

/// `STATUS1_SLEEP_TURN(3)` (`battle_script_commands.c:6777`).
const REST_SLEEP_TURNS: u8 = 3;

/// Whether `effect` uses [`Battle::execute_rest_move`].
pub(super) fn is_rest_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::REST
}

/// Validates move lookup, the Rest effect and combat type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_rest_effect)
}

/// What Rest does to its user, in the order the script decides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RestOutcome {
    /// `jumpifstatus BS_ATTACKER, STATUS1_SLEEP` (`battle_scripts_1.s:739`).
    AlreadyAsleep,
    /// Insomnia or Vital Spirit (`battle_script_commands.c:6837`-`:6841`).
    AbilityPrevented(AbilityId),
    /// Current HP equals maximum HP, whatever the status
    /// (`battle_script_commands.c:6767`-`:6770`).
    AlreadyFull,
    /// The user sleeps and heals; `replaced_status` records a status other
    /// than sleep that the sleep overwrote.
    Sleep { replaced_status: bool },
}

fn resolve_rest(user: &BattlePokemon) -> RestOutcome {
    let ability = user.ability();
    if user.status1().is_asleep() {
        RestOutcome::AlreadyAsleep
    } else if ability == AbilityId::INSOMNIA || ability == AbilityId::VITAL_SPIRIT {
        RestOutcome::AbilityPrevented(ability)
    } else if user.current_hp() == user.stats().max_hp {
        RestOutcome::AlreadyFull
    } else {
        RestOutcome::Sleep {
            replaced_status: !user.status1().is_healthy(),
        }
    }
}

impl Battle {
    /// Runs the Rest script after the shared canceller and PP steps. Draws
    /// nothing from the RNG and spends no extra PP, whatever the opponent's
    /// Pressure: the move targets its own user.
    pub(super) fn execute_rest_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        match resolve_rest(self.battlers(attacker_is_player).0) {
            RestOutcome::AlreadyAsleep => events.push(BattleEvent::RestAlreadyAsleep {
                by_player: attacker_is_player,
                move_id,
            }),
            RestOutcome::AbilityPrevented(ability) => events.push(BattleEvent::RestStayedAwake {
                by_player: attacker_is_player,
                move_id,
                ability,
            }),
            RestOutcome::AlreadyFull => events.push(BattleEvent::HpAlreadyFull {
                by_player: attacker_is_player,
                move_id,
            }),
            RestOutcome::Sleep { replaced_status } => {
                let user = self.battler_mut(attacker_is_player);
                user.set_status1(Status1::Asleep {
                    turns: REST_SLEEP_TURNS,
                });
                events.push(BattleEvent::FellAsleepFromRest {
                    by_player: attacker_is_player,
                    move_id,
                    replaced_status,
                });
                let before = user.current_hp();
                user.heal_hp(user.stats().max_hp);
                events.push(BattleEvent::RegainedHealth {
                    by_player: attacker_is_player,
                    move_id,
                    healed: user.current_hp().saturating_sub(before),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use assets::{AbilityId, MoveId, SpeciesId};

    use super::{resolve_rest, RestOutcome};
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::pokemon::BattlePokemon;
    use crate::status1::Status1;
    use crate::volatile::Volatiles;

    /// Draws zero, which the constructor's single seed draw needs.
    struct ZeroRng;
    impl BattleRng for ZeroRng {
        fn next_u16(&mut self) -> u16 {
            0
        }
    }

    fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
        BattlePokemon::new(dex, species, level, fixed_ivs(255), 0, vec![MoveId::REST])
            .expect("dex-resident")
    }

    fn battle(dex: &Dex, player: BattlePokemon) -> Battle {
        Battle::new(
            dex.clone(),
            player,
            mon(dex, SpeciesId::ZIGZAGOON, 5),
            false,
            &mut ZeroRng,
        )
        .unwrap()
    }

    #[test]
    fn sleep_prevention_follows_already_asleep_and_precedes_full_hp() {
        let dex = Dex::new();
        let mut user = mon(&dex, SpeciesId::HOOTHOOT, 30);
        assert_eq!(user.ability(), AbilityId::INSOMNIA);
        assert_eq!(
            resolve_rest(&user),
            RestOutcome::AbilityPrevented(AbilityId::INSOMNIA),
            "at full HP the ability still wins"
        );
        user.apply_damage(1);
        assert_eq!(
            resolve_rest(&user),
            RestOutcome::AbilityPrevented(AbilityId::INSOMNIA)
        );
        user.set_status1(Status1::Asleep { turns: 2 });
        assert_eq!(resolve_rest(&user), RestOutcome::AlreadyAsleep);
    }

    #[test]
    fn full_hp_fails_even_with_a_replaceable_status() {
        let dex = Dex::new();
        let mut user = mon(&dex, SpeciesId::RATTATA, 50);
        for status in [
            Status1::Healthy,
            Status1::Poisoned,
            Status1::BadPoisoned { counter: 3 },
            Status1::Burned,
            Status1::Paralysed,
            Status1::Frozen,
        ] {
            user.set_status1(status);
            assert_eq!(resolve_rest(&user), RestOutcome::AlreadyFull, "{status:?}");
        }
    }

    #[test]
    fn an_injured_user_replaces_whatever_status_it_has() {
        let dex = Dex::new();
        let mut user = mon(&dex, SpeciesId::RATTATA, 50);
        user.apply_damage(1);
        assert_eq!(
            resolve_rest(&user),
            RestOutcome::Sleep {
                replaced_status: false
            }
        );
        user.set_status1(Status1::Burned);
        assert_eq!(
            resolve_rest(&user),
            RestOutcome::Sleep {
                replaced_status: true
            }
        );
    }

    #[test]
    fn the_move_alone_sleeps_then_heals_with_no_draw_or_volatile_change() {
        let dex = Dex::new();
        let mut player = mon(&dex, SpeciesId::RATTATA, 50);
        player.apply_damage(100);
        player.set_status1(Status1::BadPoisoned { counter: 4 });
        player.volatiles_mut().set_focus_energy();
        let mut battle = battle(&dex, player);
        let enemy = battle.enemy.clone();
        let mut expected_volatiles = Volatiles::default();
        expected_volatiles.set_focus_energy();
        let mut events = Vec::new();

        battle.execute_rest_move(true, MoveId::REST, &mut events);

        assert_eq!(battle.player.current_hp(), 105);
        assert_eq!(battle.player.status1(), Status1::Asleep { turns: 3 });
        assert_eq!(battle.player.volatiles(), expected_volatiles);
        assert_eq!(battle.enemy, enemy);
        assert_eq!(
            events,
            [
                BattleEvent::FellAsleepFromRest {
                    by_player: true,
                    move_id: MoveId::REST,
                    replaced_status: true
                },
                BattleEvent::RegainedHealth {
                    by_player: true,
                    move_id: MoveId::REST,
                    healed: 100
                },
            ]
        );
    }

    #[test]
    fn the_live_toxic_count_clears_through_the_status_setter() {
        let dex = Dex::new();
        let mut player = mon(&dex, SpeciesId::RATTATA, 50);
        player.apply_damage(20);
        player.set_status1(Status1::BadPoisoned { counter: 2 });
        player.advance_toxic_turns();
        player.advance_toxic_turns();
        let mut expected = player.clone();
        expected.set_status1(Status1::Asleep { turns: 3 });
        expected.heal_hp(expected.stats().max_hp);
        let mut battle = battle(&dex, player);

        battle.execute_rest_move(true, MoveId::REST, &mut Vec::new());

        assert_eq!(battle.player, expected);
    }

    #[test]
    fn the_enemy_side_rests_through_the_same_script() {
        let dex = Dex::new();
        let mut battle = battle(&dex, mon(&dex, SpeciesId::ZIGZAGOON, 5));
        battle.enemy.apply_damage(5);
        let mut events = Vec::new();

        battle.execute_rest_move(false, MoveId::REST, &mut events);

        assert_eq!(battle.enemy.status1(), Status1::Asleep { turns: 3 });
        assert_eq!(battle.enemy.current_hp(), battle.enemy.stats().max_hp);
        assert_eq!(battle.player.status1(), Status1::Healthy);
        assert!(matches!(
            events[0],
            BattleEvent::FellAsleepFromRest {
                by_player: false,
                replaced_status: false,
                ..
            }
        ));
    }

    #[test]
    fn each_failure_changes_neither_hp_nor_status() {
        let dex = Dex::new();
        let mut asleep = mon(&dex, SpeciesId::RATTATA, 50);
        asleep.apply_damage(7);
        asleep.set_status1(Status1::Asleep { turns: 2 });
        let mut awake_ability = mon(&dex, SpeciesId::HOOTHOOT, 30);
        awake_ability.apply_damage(7);
        awake_ability.set_status1(Status1::Burned);
        let mut full = mon(&dex, SpeciesId::RATTATA, 50);
        full.set_status1(Status1::Poisoned);
        for (user, expected) in [
            (
                asleep,
                BattleEvent::RestAlreadyAsleep {
                    by_player: true,
                    move_id: MoveId::REST,
                },
            ),
            (
                awake_ability,
                BattleEvent::RestStayedAwake {
                    by_player: true,
                    move_id: MoveId::REST,
                    ability: AbilityId::INSOMNIA,
                },
            ),
            (
                full,
                BattleEvent::HpAlreadyFull {
                    by_player: true,
                    move_id: MoveId::REST,
                },
            ),
        ] {
            let mut battle = battle(&dex, user.clone());
            let mut events = Vec::new();

            battle.execute_rest_move(true, MoveId::REST, &mut events);

            assert_eq!(events, [expected]);
            assert_eq!(battle.player, user);
        }
    }
}
