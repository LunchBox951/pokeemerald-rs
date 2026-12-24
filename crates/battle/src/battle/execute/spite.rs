//! Spite (`BattleScript_EffectSpite`, `data/battle_scripts_1.s:1349`-`:1359`)
//! with `Cmd_tryspiteppreduce` (`src/battle_script_commands.c:8318`-`:8368`).
//!
//! After the shared canceller, announcement and user PP steps the script runs
//! an ordinary accuracy check, then reads the target's last chosen move
//! ([`crate::battle::BattlerState::last_chosen_move`], `gLastMoves`), not the
//! move that last landed on it. The first of the target's slots holding that
//! move must have more than one PP left; otherwise the move fails without a
//! further draw. A success draws once, removes two to five PP capped by what
//! the slot holds, and releases the target's multi-turn lock when the slot
//! empties. No type effectiveness, damage or secondary effect applies.
//!
//! Protect, Magic Coat and Snatch, which `Cmd_attackcanceler` also consults,
//! and a transformed or mimicked target's PP persistence are outside this
//! battle model.

use assets::{MoveEffect, MoveId};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::accuracy_roll;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent, BattlerSide};

/// The least PP a slot must hold for Spite to reduce it: a slot with one PP
/// left fails the move (`battle_script_commands.c:8333`).
const MIN_REDUCIBLE_PP: u8 = 2;

/// Whether `effect` uses [`Battle::execute_spite_move`].
pub(super) fn is_spite_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::SPITE
}

/// Validates move lookup, the Spite effect and combat type; consumes no RNG.
/// Returns `Ok(())` for a Spite move and the first [`BattleError`] otherwise.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_spite_effect)
}

/// The PP Spite asks for: the low two bits of one draw plus two, so two to
/// five (`battle_script_commands.c:8335`).
fn requested_reduction(rng: &mut impl BattleRng) -> u8 {
    u8::try_from(rng.next_u16() & 3).expect("two bits fit u8") + 2
}

impl Battle {
    /// Runs the Spite script after the shared canceller and PP steps.
    ///
    /// The accuracy check draws first. A miss reports [`BattleEvent::Missed`]
    /// and stops. Otherwise the target's last chosen move picks its first
    /// matching slot; no history, no such slot or a slot with at most one PP
    /// reports [`BattleEvent::ButItFailed`] without a second draw. A usable
    /// slot loses `min(draw, PP)` PP, a second draw, and reports
    /// [`BattleEvent::PpReduced`] with the amount removed. A slot that
    /// reaches zero releases the target's multi-turn lock.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] for a move outside the table.
    pub(super) fn execute_spite_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let (attacker, defender) = self.battlers(attacker_is_player);
        if !accuracy_roll(&self.dex, move_id, attacker, defender, rng)? {
            events.push(BattleEvent::Missed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        }
        let target_is_player = !attacker_is_player;
        let target_state = self.battler_state(BattlerSide::from_is_player(target_is_player));
        let target_moves = self.battlers(attacker_is_player).1.moves();
        // Only the first slot holding the move counts, even when a later
        // duplicate has more PP.
        let reducible = target_state
            .last_chosen_move()
            .and_then(|chosen| {
                target_moves
                    .iter()
                    .position(|slot| slot.move_id == chosen)
                    .map(|index| (chosen, index))
            })
            .filter(|&(_, index)| target_moves[index].pp >= MIN_REDUCIBLE_PP);
        let Some((reduced_move, slot)) = reducible else {
            events.push(BattleEvent::ButItFailed {
                by_player: attacker_is_player,
                move_id,
            });
            return Ok(());
        };
        let target = self.battler_mut(target_is_player);
        let amount = requested_reduction(rng).min(target.moves()[slot].pp);
        target.deduct_pp_by(slot, amount)?;
        if target.moves()[slot].pp == 0 {
            self.cancel_multi_turn_moves(target_is_player);
        }
        events.push(BattleEvent::PpReduced {
            by_player: attacker_is_player,
            move_id,
            reduced_move,
            amount,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveEffect, MoveId, SpeciesId};

    use super::{ensure_resolvable, is_spite_effect};
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent, BattlerSide};
    use crate::damage::BattleRng;
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::BattlePokemon;

    /// Replays its script, panicking on a draw past the end, and counts draws.
    struct ScriptedRng {
        script: Vec<u16>,
        draws: usize,
    }
    impl BattleRng for ScriptedRng {
        fn next_u16(&mut self) -> u16 {
            let value = self
                .script
                .get(self.draws)
                .copied()
                .unwrap_or_else(|| panic!("draw {} is past the script", self.draws));
            self.draws += 1;
            value
        }
    }
    fn scripted(script: &[u16]) -> ScriptedRng {
        ScriptedRng {
            script: script.to_vec(),
            draws: 0,
        }
    }

    fn mon(dex: &Dex, species: SpeciesId, moves: &[MoveId]) -> BattlePokemon {
        BattlePokemon::new(dex, species, 50, fixed_ivs(255), 0, moves.to_vec())
            .expect("dex-resident")
    }

    /// A battle whose enemy knows `enemy_moves` and whose player knows Spite.
    fn battle(enemy_moves: &[MoveId]) -> Battle {
        let dex = Dex::new();
        let player = mon(&dex, SpeciesId::RATTATA, &[MoveId::SPITE]);
        let enemy = mon(&dex, SpeciesId::ZIGZAGOON, enemy_moves);
        Battle::new(dex, player, enemy, false, None, &mut scripted(&[0])).unwrap()
    }

    fn set_chosen(battle: &mut Battle, side: BattlerSide, chosen: Option<MoveId>) {
        battle.battler_states[side.index()].record_chosen_move(chosen);
    }

    fn failure() -> BattleEvent {
        BattleEvent::ButItFailed {
            by_player: true,
            move_id: MoveId::SPITE,
        }
    }

    #[test]
    fn only_the_spite_effect_is_claimed() {
        assert!(is_spite_effect(MoveEffect::SPITE));
        assert!(!is_spite_effect(MoveEffect::PSYCH_UP));
        let dex = Dex::new();
        assert_eq!(ensure_resolvable(&dex, MoveId::SPITE), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::PSYCH_UP),
            Err(BattleError::UnsupportedMoveEffect(MoveId::PSYCH_UP))
        );
    }

    #[test]
    fn a_chosen_move_the_target_does_not_know_fails_without_the_reduction_draw() {
        let mut battle = battle(&[MoveId::SPLASH]);
        set_chosen(&mut battle, BattlerSide::Enemy, Some(MoveId::TACKLE));
        let mut rng = scripted(&[0]);
        let mut events = Vec::new();

        battle
            .execute_spite_move(true, MoveId::SPITE, &mut rng, &mut events)
            .unwrap();

        assert_eq!(events, [failure()]);
        assert_eq!(rng.draws, 1);
        assert_eq!(battle.enemy().moves()[0].pp, 40);
    }

    #[test]
    fn empty_history_fails_without_the_reduction_draw() {
        let mut battle = battle(&[MoveId::SPLASH]);
        let mut rng = scripted(&[0]);
        let mut events = Vec::new();

        battle
            .execute_spite_move(true, MoveId::SPITE, &mut rng, &mut events)
            .unwrap();

        assert_eq!(events, [failure()]);
        assert_eq!(rng.draws, 1);
    }

    #[test]
    fn only_the_first_matching_slot_counts_even_when_a_later_copy_has_more_pp() {
        let dex = Dex::new();
        let player = mon(&dex, SpeciesId::RATTATA, &[MoveId::SPITE]);
        let enemy = mon(
            &dex,
            SpeciesId::ZIGZAGOON,
            &[MoveId::SPLASH, MoveId::SPLASH],
        )
        .with_saved_pp(0, 1)
        .unwrap();
        let mut battle = Battle::new(dex, player, enemy, false, None, &mut scripted(&[0])).unwrap();
        set_chosen(&mut battle, BattlerSide::Enemy, Some(MoveId::SPLASH));
        let mut rng = scripted(&[0]);
        let mut events = Vec::new();

        battle
            .execute_spite_move(true, MoveId::SPITE, &mut rng, &mut events)
            .unwrap();

        assert_eq!(events, [failure()]);
        assert_eq!(rng.draws, 1);
        assert_eq!(battle.enemy().moves()[1].pp, 40);
    }

    #[test]
    fn the_enemy_reads_the_players_history_and_names_its_own_side() {
        let mut battle = battle(&[MoveId::SPITE]);
        set_chosen(&mut battle, BattlerSide::Player, Some(MoveId::SPITE));
        let mut rng = scripted(&[0, 1]);
        let mut events = Vec::new();

        battle
            .execute_spite_move(false, MoveId::SPITE, &mut rng, &mut events)
            .unwrap();

        assert_eq!(
            events,
            [BattleEvent::PpReduced {
                by_player: false,
                move_id: MoveId::SPITE,
                reduced_move: MoveId::SPITE,
                amount: 3,
            }]
        );
        assert_eq!(battle.player().moves()[0].pp, 7);
        assert_eq!(rng.draws, 2);
    }
}
