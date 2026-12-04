//! Facade (`BattleScript_EffectFacade`, `data/battle_scripts_1.s:2252`-
//! `:2258`).
//!
//! The script reads the user's primary status, sets `sDMG_MULTIPLIER` to two
//! for poison, toxic poison, burn or paralysis, and joins the ordinary hit
//! (`BattleScript_EffectHit`). `Cmd_damagecalc` applies that multiplier to the
//! calculated damage after the critical multiplier
//! (`src/battle_script_commands.c:1290`-`:1299`), never to the base power, so
//! the move's 70 power stays and the burn halving, or Guts' lift of it, runs
//! before the multiply. The rest of the hit, including its draws, is
//! unchanged.

use assets::{MoveEffect, MoveId};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{facade_damage_multiplier, resolve_hit_with_multiplier};
use crate::move_gate::ensure_resolvable_effect;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_facade_move`].
pub(super) fn is_facade_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::FACADE
}

/// Validates move lookup, the Facade effect, a damaging power and a combat
/// type; consumes no RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_facade_effect)?;
    if dex.move_data(move_id)?.power == 0 {
        return Err(BattleError::NonDamagingMove(move_id));
    }
    Ok(())
}

impl Battle {
    /// Runs the Facade script after the shared canceller and PP steps: the
    /// ordinary hit with the user's status multiplier on the calculated
    /// damage.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(in crate::battle) fn execute_facade_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let resolution = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            resolve_hit_with_multiplier(
                &self.dex,
                move_id,
                facade_damage_multiplier(attacker.status1()),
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
    use assets::{MoveId, SpeciesId};

    use super::ensure_resolvable;
    use crate::battle::trainer::fixed_ivs;
    use crate::battle::{Battle, BattleEvent};
    use crate::dex::Dex;
    use crate::error::BattleError;
    use crate::pokemon::BattlePokemon;
    use crate::script_rng::SequenceRng;
    use crate::status1::Status1;

    const LANDS: [u16; 4] = [0, 1, 0, 37];

    fn mon(dex: &Dex, species: SpeciesId, level: u8) -> BattlePokemon {
        BattlePokemon::new(dex, species, level, fixed_ivs(255), 0, vec![MoveId::FACADE])
            .expect("dex-resident")
    }

    /// An L10 Rattata (Attack 19) and an L20 Zigzagoon (Defense 27, 51 HP),
    /// each with its given status: Rattata's healthy Facade deals 10 and a
    /// doubled one 21.
    fn rattata(status: Status1) -> BattlePokemon {
        let mut mon = mon(&Dex::new(), SpeciesId::RATTATA, 10);
        mon.set_status1(status);
        mon
    }

    fn zigzagoon(status: Status1) -> BattlePokemon {
        let mut mon = mon(&Dex::new(), SpeciesId::ZIGZAGOON, 20);
        mon.set_status1(status);
        mon
    }

    fn battle(player: BattlePokemon, enemy: BattlePokemon) -> Battle {
        Battle::new(
            Dex::new(),
            player,
            enemy,
            false,
            &mut SequenceRng::new([0, 0]),
        )
        .unwrap()
    }

    fn damage(events: &[BattleEvent], by_player: bool) -> u32 {
        events
            .iter()
            .find_map(|event| match event {
                BattleEvent::Hit {
                    by_player: side,
                    damage,
                    ..
                } if *side == by_player => Some(*damage),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no hit in {events:?}"))
    }

    #[test]
    fn a_sleeping_or_frozen_user_gets_no_multiplier() {
        for status in [
            Status1::Asleep { turns: 2 },
            Status1::Frozen,
            Status1::Healthy,
        ] {
            let mut battle = battle(rattata(status), zigzagoon(Status1::Healthy));
            let mut rng = SequenceRng::new(LANDS);
            let mut events = Vec::new();

            battle
                .execute_facade_move(true, MoveId::FACADE, &mut rng, &mut events)
                .unwrap();

            assert_eq!(damage(&events, true), 10, "{status:?}");
            assert_eq!(rng.draws(), LANDS.len(), "{status:?}");
        }
    }

    #[test]
    fn the_multiplier_reads_the_user_never_the_target() {
        let mut battle = battle(rattata(Status1::Healthy), zigzagoon(Status1::Poisoned));
        let mut rng = SequenceRng::new(LANDS);
        let mut events = Vec::new();

        battle
            .execute_facade_move(true, MoveId::FACADE, &mut rng, &mut events)
            .unwrap();

        assert_eq!(damage(&events, true), 10);
    }

    #[test]
    fn the_enemy_as_user_doubles_on_its_own_status() {
        for (status, expected) in [
            (Status1::Burned, 12),
            (Status1::BadPoisoned { counter: 1 }, 21),
            (Status1::Healthy, 10),
        ] {
            let mut battle = battle(zigzagoon(Status1::Healthy), rattata(status));
            let mut rng = SequenceRng::new(LANDS);
            let mut events = Vec::new();

            battle
                .execute_facade_move(false, MoveId::FACADE, &mut rng, &mut events)
                .unwrap();

            assert_eq!(damage(&events, false), expected, "{status:?}");
            assert_eq!(rng.draws(), LANDS.len(), "{status:?}");
        }
    }

    #[test]
    fn only_the_facade_effect_is_resolvable() {
        let dex = Dex::new();

        assert_eq!(ensure_resolvable(&dex, MoveId::FACADE), Ok(()));
        assert_eq!(
            ensure_resolvable(&dex, MoveId::TACKLE),
            Err(BattleError::UnsupportedMoveEffect(MoveId::TACKLE))
        );
        assert_eq!(
            ensure_resolvable(&dex, MoveId::SMELLING_SALT),
            Err(BattleError::UnsupportedMoveEffect(MoveId::SMELLING_SALT))
        );
    }
}
