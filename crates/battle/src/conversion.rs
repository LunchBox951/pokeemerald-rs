//! Conversion's type sampling (`Cmd_tryconversiontypechange`,
//! `src/battle_script_commands.c:7389`-`:7448`).
//!
//! The command reads the user's known moves in slot order, up to the first
//! empty slot; a [`crate::pokemon::BattlePokemon`] holds only real moves, so
//! that is its whole move list. A move's type is its stored type, except the
//! typeless one, which maps to Ghost when the user currently has Ghost in
//! either slot and to Normal otherwise. A slot whose mapped type matches
//! either of the user's current types is ineligible; PP plays no part, so a
//! slot at zero PP still supplies its type.
//!
//! With no eligible slot the command fails without a draw. Otherwise it
//! samples by slot, not by type: it draws `Random() % 4` until the result
//! names a known slot, then again whenever that slot's type is ineligible. A
//! type known through several slots is therefore proportionally likelier, and
//! the move that is running is an ordinary source like any other.

use assets::{MoveEffect, MoveType, Type};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::BattlePokemon;

/// `MAX_MON_MOVES` as the modulus of the slot draw.
const SLOT_DRAW_MODULUS: u16 = 4;

/// Whether `effect` is Conversion's.
pub(crate) fn is_conversion_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::CONVERSION
}

/// The mapped type of each of `user`'s known moves, in slot order.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] for a move outside the table.
fn slot_types(dex: &Dex, user: &BattlePokemon) -> Result<Vec<Type>, BattleError> {
    let user_is_ghost = user.types().contains(&Type::Ghost);
    user.moves()
        .iter()
        .map(|slot| {
            Ok(match dex.move_data(slot.move_id)?.move_type {
                MoveType::Battle(move_type) => move_type,
                MoveType::Mystery if user_is_ghost => Type::Ghost,
                MoveType::Mystery => Type::Normal,
            })
        })
        .collect()
}

/// Draws slot indices until one names a known slot whose type is not in
/// `current`, and returns that type. `slot_types` must hold at least one
/// eligible entry, or the loop would never end.
fn sample_eligible(slot_types: &[Type], current: [Type; 2], rng: &mut impl BattleRng) -> Type {
    loop {
        let slot = usize::from(rng.next_u16() % SLOT_DRAW_MODULUS);
        if let Some(&slot_type) = slot_types.get(slot) {
            if !current.contains(&slot_type) {
                return slot_type;
            }
        }
    }
}

/// The type Conversion gives `user`, or `None` when no known move has an
/// eligible type, in which case no draw is made.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] for a move outside the table.
pub(crate) fn sample_new_type(
    dex: &Dex,
    user: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> Result<Option<Type>, BattleError> {
    let current = user.types();
    let slot_types = slot_types(dex, user)?;
    if slot_types
        .iter()
        .all(|slot_type| current.contains(slot_type))
    {
        return Ok(None);
    }
    Ok(Some(sample_eligible(&slot_types, current, rng)))
}

/// Every type a Conversion by `user` could give it, empty when it knows no
/// Conversion. Admission screens read this, because the user's typing can
/// change on its own earlier action in a turn the screen has already passed.
///
/// # Errors
///
/// Returns [`BattleError::UnknownMove`] for a move outside the table.
pub(crate) fn reachable_types(dex: &Dex, user: &BattlePokemon) -> Result<Vec<Type>, BattleError> {
    let mut knows_conversion = false;
    for slot in user.moves() {
        knows_conversion |= is_conversion_effect(dex.move_data(slot.move_id)?.effect);
    }
    if !knows_conversion {
        return Ok(Vec::new());
    }
    let current = user.types();
    let mut reachable = slot_types(dex, user)?;
    reachable.retain(|slot_type| !current.contains(slot_type));
    reachable.dedup();
    Ok(reachable)
}

#[cfg(test)]
mod tests {
    use assets::{MoveId, SpeciesId, Type};

    use super::{reachable_types, sample_new_type};
    use crate::battle::trainer::fixed_ivs;
    use crate::dex::Dex;
    use crate::pokemon::BattlePokemon;
    use crate::script_rng::SequenceRng;

    fn mon(dex: &Dex, species: SpeciesId, moves: &[MoveId]) -> BattlePokemon {
        BattlePokemon::new(dex, species, 50, fixed_ivs(31), 0, moves.to_vec()).unwrap()
    }

    #[test]
    fn rejected_slots_draw_again_until_an_eligible_known_slot_answers() {
        let dex = Dex::new();
        let user = mon(
            &dex,
            SpeciesId::RATTATA,
            &[MoveId::CONVERSION, MoveId::WATER_GUN],
        );
        // 7 and 6 name empty slots, 4 wraps to slot 0 (Normal, the user's own
        // type), 5 names Water Gun.
        let mut rng = SequenceRng::new([7, 6, 4, 5]);

        assert_eq!(
            sample_new_type(&dex, &user, &mut rng),
            Ok(Some(Type::Water))
        );
        rng.assert_exhausted();
    }

    #[test]
    fn no_eligible_slot_fails_without_a_draw() {
        let dex = Dex::new();
        let user = mon(&dex, SpeciesId::PIDGEY, &[MoveId::CONVERSION, MoveId::GUST]);
        let mut rng = SequenceRng::new([]);

        assert_eq!(sample_new_type(&dex, &user, &mut rng), Ok(None));
        rng.assert_exhausted();
    }

    #[test]
    fn the_typeless_move_maps_by_the_current_not_the_species_typing() {
        let dex = Dex::new();
        let moves = [MoveId::CONVERSION, MoveId::CURSE];

        // Ghost/Poison: Curse maps to Ghost, which the user has; only
        // Conversion's own Normal is eligible.
        let ghost = mon(&dex, SpeciesId::GASTLY, &moves);
        assert_eq!(reachable_types(&dex, &ghost), Ok(vec![Type::Normal]));

        // Temporarily Normal, the species Ghost no longer counts: Curse maps
        // to Normal like Conversion, and nothing is left.
        let mut normal = mon(&dex, SpeciesId::GASTLY, &moves);
        normal.set_temporary_type(Type::Normal);
        assert_eq!(reachable_types(&dex, &normal), Ok(vec![]));

        // Temporarily Fire: Curse maps to Normal, not Ghost.
        let mut fire = mon(&dex, SpeciesId::GASTLY, &moves);
        fire.set_temporary_type(Type::Fire);
        assert_eq!(reachable_types(&dex, &fire), Ok(vec![Type::Normal]));
    }

    #[test]
    fn a_user_without_conversion_reaches_no_type() {
        let dex = Dex::new();
        let user = mon(&dex, SpeciesId::RATTATA, &[MoveId::WATER_GUN]);

        assert_eq!(reachable_types(&dex, &user), Ok(vec![]));
    }
}
