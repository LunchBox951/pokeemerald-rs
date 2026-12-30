//! Battle Tower party size by battle mode.
//!
//! Re-expresses `GetMonCountForBattleMode` of `src/battle_tower.c`
//! (`:2752-2761`) and its `sBattleTowerPartySizes` table (`:882-888`).
//! Awarding Battle Tower ribbons, the upstream caller, is not ported.

use assets::FrontierMode;

/// How many Pokémon a Battle Tower party holds in `battle_mode`, a raw
/// [`FrontierMode`] value: 3 for singles, 4 for doubles and 2 for multis and
/// link multis. A value that names no mode takes the singles size.
///
/// The answer depends on `battle_mode` alone: no save state is read and no
/// random number is drawn.
#[must_use]
pub fn battle_tower_party_size(battle_mode: u8) -> u8 {
    match FrontierMode::try_from(usize::from(battle_mode)) {
        Ok(FrontierMode::Doubles) => 4,
        Ok(FrontierMode::Multis | FrontierMode::LinkMultis) => 2,
        Ok(FrontierMode::Singles) | Err(_) => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mode_has_its_own_party_size() {
        let size = |mode: FrontierMode| battle_tower_party_size(mode as u8);

        assert_eq!(size(FrontierMode::Singles), 3);
        assert_eq!(size(FrontierMode::Doubles), 4);
        assert_eq!(size(FrontierMode::Multis), 2);
        assert_eq!(size(FrontierMode::LinkMultis), 2);
    }

    #[test]
    fn a_value_naming_no_mode_takes_the_singles_size() {
        for battle_mode in 4..=u8::MAX {
            assert_eq!(
                battle_tower_party_size(battle_mode),
                3,
                "mode {battle_mode}"
            );
        }
    }
}
