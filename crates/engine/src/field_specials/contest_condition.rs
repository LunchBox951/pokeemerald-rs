//! The shared threshold of upstream's five contest-condition specials.
//!
//! `CheckLeadMonCool`, `CheckLeadMonBeauty`, `CheckLeadMonCute`,
//! `CheckLeadMonSmart` and `CheckLeadMonTough` (`src/field_specials.c:1190-1228`)
//! differ only in which condition byte they read from the lead Pokemon; each
//! reports whether that byte has reached the one threshold below. The Slateport
//! Pokemon Fan Club scarf giver calls all five
//! (`data/maps/SlateportCity_PokemonFanClub/scripts.inc:128,137,146,155,164`).
//! Choosing the lead, choosing which condition to read and the special's
//! dispatch belong to callers.

/// Reports whether a contest-condition byte has reached upstream's threshold of 200.
#[must_use]
pub const fn is_condition_maxed(condition: u8) -> bool {
    condition >= 200
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn below_two_hundred_is_not_maxed() {
        assert!(!is_condition_maxed(0));
        assert!(!is_condition_maxed(199));
    }

    #[test]
    fn two_hundred_and_above_is_maxed() {
        assert!(is_condition_maxed(200));
        assert!(is_condition_maxed(201));
        assert!(is_condition_maxed(255));
    }
}
