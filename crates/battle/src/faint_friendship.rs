//! Which friendship event a player's fainted Pokémon earns
//! (`AdjustFriendshipOnBattleFaint`, `pokeemerald/src/battle_util2.c:77`-`:107`,
//! called from `Cmd_tryfaintmon`, `src/battle_script_commands.c:3012`).
//!
//! Modelled: the selection alone. The faint is measured against the
//! opposing-left battler or, when the caller supplies a second opponent, the
//! higher-levelled of the two, whatever its HP. The write to the party's
//! friendship value and the faint flow that would ask for it are not ported.

use crate::pokemon::BattlePokemon;

/// How many levels above the fainted Pokémon the opponent must be for the
/// large event.
const LARGE_EVENT_LEVEL_GAP: u8 = 30;

/// The friendship event a battle faint selects
/// (`include/constants/pokemon.h:180`-`:182`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleFaintFriendshipEvent {
    /// `FRIENDSHIP_EVENT_FAINT_SMALL`.
    Small,
    /// `FRIENDSHIP_EVENT_FAINT_LARGE`.
    Large,
}

/// Selects the event for `fainted`, a player's battler. `opposing_right` is
/// the second opponent of a double battle and `None` in a single one. Draws
/// no RNG.
#[must_use]
pub fn battle_faint_friendship_event(
    fainted: &BattlePokemon,
    opposing_left: &BattlePokemon,
    opposing_right: Option<&BattlePokemon>,
) -> BattleFaintFriendshipEvent {
    let opposing_level = opposing_right.map_or(opposing_left.level(), |right| {
        opposing_left.level().max(right.level())
    });
    if opposing_level.saturating_sub(fainted.level()) >= LARGE_EVENT_LEVEL_GAP {
        BattleFaintFriendshipEvent::Large
    } else {
        BattleFaintFriendshipEvent::Small
    }
}

#[cfg(test)]
mod tests {
    use assets::{MoveId, SpeciesId};

    use super::battle_faint_friendship_event;
    use super::BattleFaintFriendshipEvent::{self, Large, Small};
    use crate::dex::Dex;
    use crate::pokemon::{BattlePokemon, Ivs, MAX_LEVEL, MIN_LEVEL};

    fn mon(level: u8) -> BattlePokemon {
        BattlePokemon::new(
            &Dex::new(),
            SpeciesId(4),
            level,
            Ivs::default(),
            0,
            vec![MoveId::TACKLE],
        )
        .unwrap()
    }

    fn knocked_out(level: u8) -> BattlePokemon {
        let mut pokemon = mon(level);
        pokemon.apply_damage(pokemon.current_hp());
        assert_eq!(pokemon.current_hp(), 0);
        pokemon
    }

    fn event(fainted: u8, left: u8, right: Option<u8>) -> BattleFaintFriendshipEvent {
        battle_faint_friendship_event(&knocked_out(fainted), &mon(left), right.map(mon).as_ref())
    }

    #[test]
    fn the_large_event_starts_at_a_thirty_level_gap() {
        assert_eq!(event(20, 49, None), Small);
        assert_eq!(event(20, 50, None), Large);
    }

    #[test]
    fn an_equal_or_lower_opponent_is_the_small_event() {
        assert_eq!(event(20, 20, None), Small);
        assert_eq!(event(20, 19, None), Small);
    }

    #[test]
    fn a_double_battle_measures_against_the_higher_opponent() {
        assert_eq!(event(20, 50, Some(49)), Large);
        assert_eq!(event(20, 49, Some(50)), Large);
        assert_eq!(event(20, 49, Some(49)), Small);
        assert_eq!(event(20, 50, Some(50)), Large);
    }

    #[test]
    fn a_higher_right_opponent_counts_even_at_zero_hp() {
        let selected =
            battle_faint_friendship_event(&knocked_out(20), &mon(49), Some(&knocked_out(50)));
        assert_eq!(selected, Large);
    }

    #[test]
    fn the_level_limits_select_without_underflow() {
        assert_eq!(event(MIN_LEVEL, MAX_LEVEL, None), Large);
        assert_eq!(event(MAX_LEVEL, MIN_LEVEL, None), Small);
        assert_eq!(event(MAX_LEVEL, MIN_LEVEL, Some(MIN_LEVEL)), Small);
        assert_eq!(event(MIN_LEVEL, MIN_LEVEL, None), Small);
        assert_eq!(event(MAX_LEVEL, MAX_LEVEL, None), Small);
        assert_eq!(event(70, MAX_LEVEL, None), Large);
        assert_eq!(event(71, MAX_LEVEL, None), Small);
    }
}
