//! Direct sleep moves: Hypnosis, Sing, Sleep Powder, Lovely Kiss, Spore and
//! `GrassWhistle` (`EFFECT_SLEEP`, `BattleScript_EffectSleep`,
//! `data/battle_scripts_1.s:284`-`:298`). Guards precede accuracy
//! (`Cmd_jumpifcantmakeasleep`, `src/battle_script_commands.c:6828`-`:6847`);
//! the write is a primary application, so Shield Dust and Synchronize do not
//! apply (`:2503`-`:2510`) and the target's multi-turn lock is released
//! (`:2296`). Substitute, Safeguard and Uproar are outside this battle model.

use assets::{AbilityId, MoveEffect, MoveId};

use crate::accuracy::accuracy_check;
use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::defender_evasion_stage;
use crate::move_gate::ensure_resolvable_effect;
use crate::pokemon::BattlePokemon;
use crate::status1::{draw_sleep_duration, Status1};

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_sleep_move`].
pub(super) fn is_sleep_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::SLEEP
}

/// Validates move lookup, the sleep effect and combat type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_sleep_effect)
}

/// What a direct sleep move does to its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SleepOutcome {
    /// `BattleScript_AlreadyAsleep`.
    AlreadyAsleep,
    /// Insomnia or Vital Spirit (`Cmd_jumpifcantmakeasleep`).
    AbilityPrevented(AbilityId),
    /// Another primary status (`BattleScript_ButItFailed`).
    AlreadyStatused,
    /// The accuracy check missed.
    Missed,
    /// The target sleeps for the status's duration.
    Applied(Status1),
}

/// Resolves one sleep move without mutating either battler. Only the
/// accuracy check and, after it hits, the duration draw consume RNG.
fn resolve_sleep_move(
    dex: &Dex,
    move_id: MoveId,
    attacker: &BattlePokemon,
    defender: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<SleepOutcome, BattleError> {
    ensure_resolvable(dex, move_id)?;
    let status = defender.status1();
    if status.is_asleep() {
        return Ok(SleepOutcome::AlreadyAsleep);
    }
    let ability = defender.ability();
    if ability == AbilityId::INSOMNIA || ability == AbilityId::VITAL_SPIRIT {
        return Ok(SleepOutcome::AbilityPrevented(ability));
    }
    if !status.is_healthy() {
        return Ok(SleepOutcome::AlreadyStatused);
    }
    let move_data = dex.move_data(move_id)?;
    if !accuracy_check(
        move_data.accuracy,
        move_data.effect,
        move_data.move_type,
        attacker.ability(),
        attacker.stages().accuracy,
        defender_evasion_stage(defender),
        rng,
    ) {
        return Ok(SleepOutcome::Missed);
    }
    Ok(SleepOutcome::Applied(Status1::Asleep {
        turns: draw_sleep_duration(rng),
    }))
}

impl Battle {
    /// Runs the sleep script after the shared canceller and PP steps.
    pub(super) fn execute_sleep_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let by_player = attacker_is_player;
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_sleep_move(&self.dex, move_id, attacker, defender, rng)?
        };
        match outcome {
            SleepOutcome::AlreadyAsleep => {
                events.push(BattleEvent::AlreadyAsleep { by_player, move_id });
            }
            SleepOutcome::AbilityPrevented(ability) => {
                events.push(BattleEvent::SleepAbilityProtected {
                    by_player,
                    move_id,
                    ability,
                });
            }
            SleepOutcome::AlreadyStatused => {
                events.push(BattleEvent::ButItFailed { by_player, move_id });
            }
            SleepOutcome::Missed => {
                events.push(BattleEvent::Missed { by_player, move_id });
            }
            SleepOutcome::Applied(status) => {
                self.battler_mut(!attacker_is_player).set_status1(status);
                self.cancel_multi_turn_moves(!attacker_is_player);
                events.push(BattleEvent::SleepInflicted { by_player, move_id });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use assets::{AbilityId, MoveId, SpeciesId};

    use super::{is_sleep_effect, resolve_sleep_move, SleepOutcome};
    use crate::battle::battler_state::MoveLock;
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent, BattlerSide};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::BattlePokemon;
    use crate::stat_stage::StatStage;
    use crate::status1::Status1;

    /// Replays a fixed stream and panics when over-drawn.
    struct Stream {
        values: Vec<u16>,
        next: usize,
    }
    impl Stream {
        fn new(values: &[u16]) -> Self {
            Self {
                values: values.to_vec(),
                next: 0,
            }
        }
        fn assert_exhausted(&self) {
            assert_eq!(self.next, self.values.len(), "unspent draws");
        }
    }
    impl BattleRng for Stream {
        fn next_u16(&mut self) -> u16 {
            let value = *self.values.get(self.next).expect("over-drawn stream");
            self.next += 1;
            value
        }
    }

    fn mon(dex: &Dex, species: SpeciesId, moves: Vec<MoveId>) -> BattlePokemon {
        BattlePokemon::new(dex, species, 30, fixed_ivs(255), 0, moves).expect("dex-resident")
    }

    fn battle(dex: &Dex, target: BattlePokemon) -> Battle {
        let player = mon(dex, SpeciesId::RATTATA, vec![MoveId::HYPNOSIS]);
        Battle::new(
            dex.clone(),
            player,
            target,
            false,
            None,
            &mut Stream::new(&[0]),
        )
        .unwrap()
    }

    fn set_lock(battle: &mut Battle, is_player: bool, attempts_left: u8) {
        battle.battler_states[BattlerSide::from_is_player(is_player).index()].set_move_lock(Some(
            MoveLock {
                move_id: MoveId::ROLLOUT,
                attempts_left,
            },
        ));
    }

    fn lock(battle: &Battle, is_player: bool) -> Option<(MoveId, u8)> {
        let state = battle.battler_state(BattlerSide::from_is_player(is_player));
        state.locked_move().zip(state.lock_attempts_left())
    }

    const SLEEP_MOVES: [(MoveId, u16); 6] = [
        (MoveId::HYPNOSIS, 60),
        (MoveId::SING, 55),
        (MoveId::SLEEP_POWDER, 75),
        (MoveId::LOVELY_KISS, 75),
        (MoveId::SPORE, 100),
        (MoveId::GRASS_WHISTLE, 55),
    ];

    #[test]
    fn exactly_the_sleep_effect_is_classified() {
        let dex = Dex::new();
        for (move_id, _) in SLEEP_MOVES {
            assert!(is_sleep_effect(dex.move_data(move_id).unwrap().effect));
        }
        for move_id in [MoveId::YAWN, MoveId::TACKLE, MoveId::REST, MoveId::SNORE] {
            assert!(!is_sleep_effect(dex.move_data(move_id).unwrap().effect));
        }
        assert_eq!(
            super::ensure_resolvable(&dex, MoveId::TACKLE),
            Err(BattleError::UnsupportedMoveEffect(MoveId::TACKLE))
        );
    }

    #[test]
    fn each_move_hits_on_its_last_accuracy_roll_and_misses_on_the_next() {
        let dex = Dex::new();
        let user = mon(&dex, SpeciesId::RATTATA, vec![MoveId::HYPNOSIS]);
        let target = mon(&dex, SpeciesId::ZIGZAGOON, vec![MoveId::SPLASH]);
        for (move_id, accuracy) in SLEEP_MOVES {
            let last_hit = accuracy - 1;
            let mut rng = Stream::new(&[last_hit, 0]);
            assert_eq!(
                resolve_sleep_move(&dex, move_id, &user, &target, &mut rng),
                Ok(SleepOutcome::Applied(Status1::Asleep { turns: 2 })),
                "{move_id:?}"
            );
            rng.assert_exhausted();
            if accuracy < 100 {
                let mut rng = Stream::new(&[accuracy]);
                assert_eq!(
                    resolve_sleep_move(&dex, move_id, &user, &target, &mut rng),
                    Ok(SleepOutcome::Missed),
                    "{move_id:?}"
                );
                rng.assert_exhausted();
            }
        }
    }

    #[test]
    fn spore_still_draws_accuracy_and_misses_with_a_lowered_user_stage() {
        let dex = Dex::new();
        let mut user = mon(&dex, SpeciesId::RATTATA, vec![MoveId::SPORE]);
        user.stages_mut().accuracy = StatStage::new(-1).unwrap();
        let target = mon(&dex, SpeciesId::ZIGZAGOON, vec![MoveId::SPLASH]);
        let mut rng = Stream::new(&[75]);
        assert_eq!(
            resolve_sleep_move(&dex, MoveId::SPORE, &user, &target, &mut rng),
            Ok(SleepOutcome::Missed)
        );
        rng.assert_exhausted();
        let mut rng = Stream::new(&[74, 1]);
        assert_eq!(
            resolve_sleep_move(&dex, MoveId::SPORE, &user, &target, &mut rng),
            Ok(SleepOutcome::Applied(Status1::Asleep { turns: 3 }))
        );
        rng.assert_exhausted();
    }

    #[test]
    fn the_duration_is_two_plus_the_low_two_bits_of_one_draw() {
        let dex = Dex::new();
        let user = mon(&dex, SpeciesId::RATTATA, vec![MoveId::HYPNOSIS]);
        let target = mon(&dex, SpeciesId::ZIGZAGOON, vec![MoveId::SPLASH]);
        for (raw, turns) in [(0u16, 2u8), (1, 3), (2, 4), (3, 5), (4, 2), (65535, 5)] {
            let mut rng = Stream::new(&[0, raw]);
            assert_eq!(
                resolve_sleep_move(&dex, MoveId::HYPNOSIS, &user, &target, &mut rng),
                Ok(SleepOutcome::Applied(Status1::Asleep { turns }))
            );
            rng.assert_exhausted();
        }
    }

    #[test]
    fn guards_run_in_script_order_and_draw_nothing() {
        let dex = Dex::new();
        let user = mon(&dex, SpeciesId::RATTATA, vec![MoveId::HYPNOSIS]);
        let target = |species, status| {
            let mut mon = mon(&dex, species, vec![MoveId::SPLASH]);
            mon.set_status1(status);
            mon
        };
        let asleep = Status1::Asleep { turns: 3 };
        let cases = [
            // An existing sleep wins over the ability that would also stop it.
            (SpeciesId::HOOTHOOT, asleep, SleepOutcome::AlreadyAsleep),
            (SpeciesId::MANKEY, asleep, SleepOutcome::AlreadyAsleep),
            (SpeciesId::ZIGZAGOON, asleep, SleepOutcome::AlreadyAsleep),
            // The ability wins over another primary status.
            (
                SpeciesId::HOOTHOOT,
                Status1::Burned,
                SleepOutcome::AbilityPrevented(AbilityId::INSOMNIA),
            ),
            (
                SpeciesId::MANKEY,
                Status1::Paralysed,
                SleepOutcome::AbilityPrevented(AbilityId::VITAL_SPIRIT),
            ),
            (
                SpeciesId::HOOTHOOT,
                Status1::Healthy,
                SleepOutcome::AbilityPrevented(AbilityId::INSOMNIA),
            ),
        ];
        for (species, status, expected) in cases {
            let mut rng = Stream::new(&[]);
            assert_eq!(
                resolve_sleep_move(
                    &dex,
                    MoveId::HYPNOSIS,
                    &user,
                    &target(species, status),
                    &mut rng
                ),
                Ok(expected),
                "{species:?} {status:?}"
            );
        }
        for status in [
            Status1::Paralysed,
            Status1::Poisoned,
            Status1::Burned,
            Status1::BadPoisoned { counter: 0 },
            Status1::Frozen,
        ] {
            let mut rng = Stream::new(&[]);
            assert_eq!(
                resolve_sleep_move(
                    &dex,
                    MoveId::HYPNOSIS,
                    &user,
                    &target(SpeciesId::ZIGZAGOON, status),
                    &mut rng
                ),
                Ok(SleepOutcome::AlreadyStatused),
                "{status:?}"
            );
        }
    }

    #[test]
    fn success_writes_the_target_status_cancels_its_lock_and_spares_the_user() {
        let dex = Dex::new();
        for attacker_is_player in [true, false] {
            let mut battle = battle(&dex, mon(&dex, SpeciesId::ZIGZAGOON, vec![MoveId::SPLASH]));
            let defender_is_player = !attacker_is_player;
            set_lock(&mut battle, defender_is_player, 3);
            set_lock(&mut battle, attacker_is_player, 2);
            let mut events = Vec::new();
            let mut rng = Stream::new(&[0, 3]);

            battle
                .execute_move(attacker_is_player, MoveId::HYPNOSIS, &mut rng, &mut events)
                .unwrap();

            rng.assert_exhausted();
            let (attacker, defender) = battle.battlers(attacker_is_player);
            assert_eq!(attacker.status1(), Status1::Healthy);
            assert_eq!(defender.status1(), Status1::Asleep { turns: 5 });
            assert_eq!(
                events,
                [BattleEvent::SleepInflicted {
                    by_player: attacker_is_player,
                    move_id: MoveId::HYPNOSIS
                }]
            );
            assert_eq!(lock(&battle, defender_is_player), None);
            assert_eq!(
                lock(&battle, attacker_is_player),
                Some((MoveId::ROLLOUT, 2))
            );
        }
    }

    #[test]
    fn a_miss_or_a_prevention_keeps_the_targets_lock() {
        let dex = Dex::new();
        let run = |target: BattlePokemon, draws: &[u16]| {
            let mut battle = battle(&dex, target);
            set_lock(&mut battle, false, 3);
            let mut events = Vec::new();
            let mut rng = Stream::new(draws);
            battle
                .execute_move(true, MoveId::HYPNOSIS, &mut rng, &mut events)
                .unwrap();
            rng.assert_exhausted();
            (lock(&battle, false), events)
        };
        let zig = || mon(&dex, SpeciesId::ZIGZAGOON, vec![MoveId::SPLASH]);
        let (lock, events) = run(zig(), &[60]);
        assert_eq!(lock, Some((MoveId::ROLLOUT, 3)));
        assert_eq!(
            events,
            [BattleEvent::Missed {
                by_player: true,
                move_id: MoveId::HYPNOSIS
            }]
        );
        let mut burned = zig();
        burned.set_status1(Status1::Burned);
        let (lock, _) = run(burned, &[]);
        assert_eq!(lock, Some((MoveId::ROLLOUT, 3)));
        let (lock, _) = run(mon(&dex, SpeciesId::HOOTHOOT, vec![MoveId::SPLASH]), &[]);
        assert_eq!(lock, Some((MoveId::ROLLOUT, 3)));
    }
}
