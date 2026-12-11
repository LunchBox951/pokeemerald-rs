//! Revenge (`BattleScript_EffectRevenge`, `data/battle_scripts_1.s:2414`-
//! `:2416`) with `Cmd_doubledamagedealtifdamaged`
//! (`src/battle_script_commands.c:9339`-`:9350`).
//!
//! The script asks whether the user took move damage from the current target
//! earlier this turn, hands `Cmd_damagecalc` a calculated-damage multiplier of
//! two when it did, and then runs the ordinary hit. The check reads the
//! per-battler damage receipts [`BattlerState`] keeps and draws no RNG. The
//! multiplier doubles the calculated damage after the critical multiplier and
//! before STAB, type effectiveness and variance; it never changes the base
//! power. Revenge keeps its own priority and a landed hit spends the ordinary
//! hit's discarded effect-chance draw, so only the multiplier differs from the
//! shared hit.

use assets::{MoveEffect, MoveId};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::resolve_hit_with_multiplier;
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent, BattlerSide};

/// `gBattleScripting.dmgMultiplier` when the user was damaged by the target
/// this turn (`battle_script_commands.c:9346`).
const DAMAGED_DAMAGE_MULTIPLIER: u32 = 2;

/// Whether `effect` uses [`Battle::execute_revenge_move`].
pub(super) fn is_revenge_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::REVENGE
}

/// Validates move lookup, the Revenge effect, a damaging power and a combat
/// type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_revenge_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

impl Battle {
    /// Runs the Revenge script after the shared canceller and PP steps.
    ///
    /// Qualification reads the user's receipts and draws nothing; the hit then
    /// spends the ordinary accuracy, critical, variance and chance draws.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_revenge_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let user = self.battler_states[BattlerSide::from_is_player(attacker_is_player).index()];
        let multiplier = if user.was_damaged_by(BattlerSide::from_is_player(!attacker_is_player)) {
            DAMAGED_DAMAGE_MULTIPLIER
        } else {
            1
        };
        let resolution = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_hit_with_multiplier(
                &self.dex,
                move_id,
                multiplier,
                attacker,
                defender,
                self.is_first_battle(),
                rng,
            )?
        };
        self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events)
    }
}

#[cfg(test)]
mod tests {
    use assets::{AbilityId, SpeciesId};

    use super::*;
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::BattlerState;
    use crate::damage::MoveCategory;
    use crate::pokemon::{BattlePokemon, Stats};
    use crate::script_rng::SequenceRng;
    use crate::status1::Status1;
    use assets::trainers::TrainerId;

    const MACHOP: SpeciesId = SpeciesId::MACHOP;
    const ZIGZAGOON: SpeciesId = SpeciesId::ZIGZAGOON;
    const RATTATA: SpeciesId = SpeciesId::RATTATA;
    const CARVANHA: SpeciesId = SpeciesId::CARVANHA;
    const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);

    const CONSTRUCT: [u16; 1] = [0];
    /// Accuracy lands, no critical hit, 85 percent variance, discarded chance.
    const REVENGE_HIT: [u16; 4] = [0, 1, 15, 37];
    /// Accuracy lands, no critical hit, maximum variance, discarded chance.
    const ORDINARY_HIT: [u16; 4] = [0, 1, 0, 37];

    /// Every cached stat 50, 500 HP, so Revenge's base damage is 9.
    fn mon(species: SpeciesId, moves: &[MoveId], speed: u32) -> BattlePokemon {
        mon_at(species, moves, speed, 500)
    }

    fn mon_at(species: SpeciesId, moves: &[MoveId], speed: u32, hp: u32) -> BattlePokemon {
        BattlePokemon::new(&Dex::new(), species, 10, fixed_ivs(255), 0, moves.to_vec())
            .expect("dex-resident")
            .with_cached_stats(
                Stats {
                    max_hp: 500,
                    attack: 50,
                    defense: 50,
                    speed,
                    sp_attack: 50,
                    sp_defense: 50,
                },
                hp,
            )
    }

    fn battle(player: BattlePokemon, enemy: BattlePokemon) -> Battle {
        let mut rng = SequenceRng::new(CONSTRUCT);
        let battle = Battle::new(Dex::new(), player, enemy, false, &mut rng).expect("admitted");
        rng.assert_exhausted();
        battle
    }

    fn damaged_by(battle: &Battle, user: BattlerSide, source: BattlerSide) -> bool {
        battle.battler_state(user).was_damaged_by(source)
    }

    /// Runs the player's Revenge directly, bypassing the announcement and PP
    /// steps, with exactly `draws`, returning the target's HP loss.
    fn player_revenge_loss(battle: &mut Battle, draws: &[u16]) -> u32 {
        let before = battle.enemy().current_hp();
        let mut rng = SequenceRng::new(draws.iter().copied());
        let mut events = Vec::new();
        battle
            .execute_move(true, MoveId::REVENGE, &mut rng, &mut events)
            .expect("Revenge executes");
        rng.assert_exhausted();
        before - battle.enemy().current_hp()
    }

    #[test]
    fn receipts_are_independent_by_category_and_source() {
        let mut state = BattlerState::default();
        assert!(!state.was_damaged_by(BattlerSide::Enemy));
        assert!(!state.was_damaged_by(BattlerSide::Player));

        state.record_damage_taken(MoveCategory::Physical, 9, BattlerSide::Enemy);
        assert!(state.was_damaged_by(BattlerSide::Enemy));
        assert!(!state.was_damaged_by(BattlerSide::Player));

        // A special receipt from another source does not disturb the physical
        // one, and the test is an OR of the two.
        state.record_damage_taken(MoveCategory::Special, 4, BattlerSide::Player);
        assert!(state.was_damaged_by(BattlerSide::Enemy));
        assert!(state.was_damaged_by(BattlerSide::Player));

        // A zero-loss write replaces its own category only.
        state.record_damage_taken(MoveCategory::Physical, 0, BattlerSide::Enemy);
        assert!(!state.was_damaged_by(BattlerSide::Enemy));
        assert!(state.was_damaged_by(BattlerSide::Player));

        // Writes are assignments: a later source replaces the earlier one.
        state.record_damage_taken(MoveCategory::Special, 3, BattlerSide::Enemy);
        assert!(state.was_damaged_by(BattlerSide::Enemy));
        assert!(!state.was_damaged_by(BattlerSide::Player));

        state.clear_damage_receipts();
        assert!(!state.was_damaged_by(BattlerSide::Enemy));
        assert!(!state.was_damaged_by(BattlerSide::Player));
    }

    #[test]
    fn the_receipt_records_actual_hp_lost_not_requested_damage() {
        let mut battle = battle(
            mon(MACHOP, &[MoveId::REVENGE], 100),
            mon_at(ZIGZAGOON, &[MoveId::POUND], 10, 7),
        );
        let lost = battle
            .apply_move_damage_to_target(true, MoveId::POUND, 9)
            .expect("known move");
        assert_eq!(lost, 7);
        assert!(damaged_by(&battle, BattlerSide::Enemy, BattlerSide::Player));
    }

    #[test]
    fn a_zero_hp_loss_does_not_qualify() {
        let mut battle = battle(
            mon(MACHOP, &[MoveId::REVENGE], 100),
            mon_at(ZIGZAGOON, &[MoveId::POUND], 10, 500),
        );
        let lost = battle
            .apply_move_damage_to_target(true, MoveId::POUND, 0)
            .expect("known move");
        assert_eq!(lost, 0);
        assert!(!damaged_by(
            &battle,
            BattlerSide::Enemy,
            BattlerSide::Player
        ));
    }

    #[test]
    fn leech_seed_and_poison_residuals_are_not_receipts() {
        let mut battle = battle(
            mon(RATTATA, &[MoveId::REVENGE], 100),
            mon(ZIGZAGOON, &[MoveId::SPLASH], 10),
        );
        let mut events = Vec::new();
        battle.player.volatiles_mut().leech_seed_source = Some(BattlerSide::Enemy);
        battle.enemy.apply_damage(100);
        assert!(!battle.apply_leech_seed_residual(true, &mut events));
        assert_eq!(battle.player().current_hp(), 438, "the seed took 62 HP");
        assert!(!damaged_by(
            &battle,
            BattlerSide::Player,
            BattlerSide::Enemy
        ));

        battle.player.set_status1(Status1::Poisoned);
        battle.apply_poison_residual(true, &mut events);
        assert_eq!(battle.player().current_hp(), 376, "poison took 62 more HP");
        assert!(!damaged_by(
            &battle,
            BattlerSide::Player,
            BattlerSide::Enemy
        ));

        // Not doubled: Rattata has no STAB, so 9 -> 18 -> 15 (not 30).
        assert_eq!(player_revenge_loss(&mut battle, &REVENGE_HIT), 15);
    }

    #[test]
    fn rough_skin_damage_is_not_a_receipt() {
        let mut battle = battle(
            mon(RATTATA, &[MoveId::REVENGE], 100),
            mon(CARVANHA, &[MoveId::SPLASH], 10),
        );
        assert_eq!(battle.enemy().ability(), AbilityId::ROUGH_SKIN);
        let mut events = Vec::new();
        battle
            .apply_rough_skin_contact(true, MoveId::REVENGE, &mut events)
            .expect("known move");
        assert_eq!(battle.player().current_hp(), 469);
        assert!(!damaged_by(
            &battle,
            BattlerSide::Player,
            BattlerSide::Enemy
        ));

        // Carvanha's Dark typing doubles it once: 9 -> 18 -> 15, never 30.
        assert_eq!(player_revenge_loss(&mut battle, &REVENGE_HIT), 15);
        assert_eq!(
            battle.player().current_hp(),
            438,
            "its own contact hit costs 31"
        );
    }

    #[test]
    fn a_switch_discards_the_receipt_and_it_never_returns() {
        let dex = Dex::new();
        let player = mon(ZIGZAGOON, &[MoveId::POUND], 10);
        // Trainer AI scoring has no Revenge row (a separate, refused
        // interaction), so the party knows Pound and the test drives Revenge
        // through the private executor.
        let party = vec![
            mon(MACHOP, &[MoveId::POUND], 100),
            mon(MACHOP, &[MoveId::POUND], 100),
        ];
        let mut construct = SequenceRng::new([0, 0, 0, 0, 0, 0, 0, 0]);
        let mut battle =
            Battle::new_trainer(dex, player, MAY_ROUTE_103_MUDKIP, party, &mut construct)
                .expect("a valid battle");
        let mut events = Vec::new();

        battle
            .apply_move_damage_to_target(true, MoveId::POUND, 9)
            .expect("known move");
        assert!(damaged_by(&battle, BattlerSide::Enemy, BattlerSide::Player));

        battle
            .switch_enemy_to(1, &mut events)
            .expect("healthy slot");
        assert!(!damaged_by(
            &battle,
            BattlerSide::Enemy,
            BattlerSide::Player
        ));
        battle
            .switch_enemy_to(0, &mut events)
            .expect("back to the lead");
        assert!(!damaged_by(
            &battle,
            BattlerSide::Enemy,
            BattlerSide::Player
        ));

        // The returning lead's Revenge is unqualified: 9 -> STAB 13 -> 26 -> 22.
        let before = battle.player().current_hp();
        let mut rng = SequenceRng::new(REVENGE_HIT);
        battle
            .execute_move(false, MoveId::REVENGE, &mut rng, &mut events)
            .expect("Revenge executes");
        rng.assert_exhausted();
        assert_eq!(before - battle.player().current_hp(), 22);
    }

    #[test]
    fn a_replacement_starts_without_the_fainted_battlers_receipt() {
        let mut construct = SequenceRng::new(CONSTRUCT);
        let mut battle = Battle::new_with_player_reserves(
            Dex::new(),
            mon_at(MACHOP, &[MoveId::REVENGE], 100, 1),
            vec![mon(MACHOP, &[MoveId::REVENGE], 100)],
            mon(ZIGZAGOON, &[MoveId::POUND], 10),
            false,
            &mut construct,
        )
        .expect("a valid battle");
        let mut events = Vec::new();

        // The old occupant takes a landed hit (1 HP) and faints.
        let mut rng = SequenceRng::new(ORDINARY_HIT);
        battle
            .execute_move(false, MoveId::POUND, &mut rng, &mut events)
            .expect("Pound executes");
        rng.assert_exhausted();
        assert_eq!(
            events,
            vec![
                BattleEvent::Hit {
                    by_player: false,
                    move_id: MoveId::POUND,
                    damage: 1,
                    is_critical: false,
                },
                BattleEvent::Fainted { by_player: true },
            ]
        );
        assert!(!damaged_by(
            &battle,
            BattlerSide::Player,
            BattlerSide::Enemy
        ));

        assert!(battle.send_out_next_player_reserve(&mut events));
        assert!(!damaged_by(
            &battle,
            BattlerSide::Player,
            BattlerSide::Enemy
        ));
        // Unqualified 22, not 45.
        assert_eq!(player_revenge_loss(&mut battle, &REVENGE_HIT), 22);
    }

    #[test]
    fn qualification_draws_no_rng() {
        let mut battle = battle(
            mon(MACHOP, &[MoveId::REVENGE], 100),
            mon(ZIGZAGOON, &[MoveId::POUND], 10),
        );
        battle
            .apply_move_damage_to_target(false, MoveId::POUND, 9)
            .expect("known move");
        // Exactly the four ordinary-hit draws; qualification adds none.
        assert_eq!(player_revenge_loss(&mut battle, &REVENGE_HIT), 45);
    }

    #[test]
    fn the_end_of_turn_cleanup_clears_the_receipts() {
        let mut battle = battle(
            mon(MACHOP, &[MoveId::REVENGE], 100),
            mon(ZIGZAGOON, &[MoveId::POUND], 10),
        );
        battle
            .apply_move_damage_to_target(false, MoveId::POUND, 9)
            .expect("known move");
        assert!(damaged_by(&battle, BattlerSide::Player, BattlerSide::Enemy));
        battle.end_turn_cleanup_pending = true;
        battle.finish_end_turn_cleanup();
        assert!(!damaged_by(
            &battle,
            BattlerSide::Player,
            BattlerSide::Enemy
        ));
    }

    #[test]
    fn a_trainer_moveset_with_revenge_stays_refused_at_construction() {
        let mut construct = SequenceRng::new([0, 0, 0, 0, 0, 0, 0, 0]);
        let error = Battle::new_trainer(
            Dex::new(),
            mon(ZIGZAGOON, &[MoveId::POUND], 10),
            MAY_ROUTE_103_MUDKIP,
            vec![mon(MACHOP, &[MoveId::REVENGE], 100)],
            &mut construct,
        )
        .expect_err("trainer AI scoring does not cover Revenge");
        assert_eq!(error, BattleError::UnscoreableMoveEffect(MoveId::REVENGE));
    }
}
