//! Field-script specials, as pure functions of the values they read.
//!
//! Twelve pure functions and one read model are modelled here: the friendship
//! classifier, the
//! starter-in-party membership check, the one-shot box-was-full message
//! decision, the effort-value maxed-out predicate, the contest-condition
//! threshold, the week count ([`week_count()`]), the Grass-type party check in
//! `party_types`, the Name Rater's original-trainer check in
//! `original_trainer`, the Day Care withdrawal fee ([`daycare_fee`]), the
//! capped Frontier Battle Point award and charge in `frontier_battle_points`,
//! the lead party slot selection ([`lead_mon_index()`]) and, in `fan_club`,
//! the read side of the Trainer Fan Club word.
//! Choosing the party
//! Pokemon, resolving the starter, decoding and counting the party, reading
//! the clock, dispatching the special and branching on its result belong to
//! callers.

mod contest_condition;
mod daycare_cost;
mod effort;
mod fan_club;
mod frontier_battle_points;
mod lead_mon_index;
mod original_trainer;
mod party_types;
mod week_count;

pub use contest_condition::is_condition_maxed;
pub use daycare_cost::daycare_fee;
pub use effort::evs_are_maxed_out;
pub use fan_club::{
    did_player_get_first_fans, fan_counter, is_fan_of_player, num_fans_of_player, FanClubMember,
};
pub use frontier_battle_points::{give_frontier_battle_points, take_frontier_battle_points};
pub use lead_mon_index::lead_mon_index;
pub use original_trainer::{mon_ot_name_not_player, GAME_LANGUAGE};
pub use party_types::{party_has_grass_type, PartySlot};
pub use week_count::{week_count, MAX_WEEK_COUNT};

/// Friendship category returned by upstream's `GetLeadMonFriendshipScore`
/// (`src/field_specials.c:949-966`).
///
/// The discriminants are the `FRIENDSHIP_*` ids of
/// `include/constants/pokemon.h:184-191`, which field scripts compare
/// `VAR_RESULT` against, so they must not be renumbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FriendshipScore {
    /// `FRIENDSHIP_NONE`: friendship 0.
    None = 0,
    /// `FRIENDSHIP_1_TO_49`.
    OneTo49 = 1,
    /// `FRIENDSHIP_50_TO_99`.
    FiftyTo99 = 2,
    /// `FRIENDSHIP_100_TO_149`.
    HundredTo149 = 3,
    /// `FRIENDSHIP_150_TO_199`.
    HundredFiftyTo199 = 4,
    /// `FRIENDSHIP_200_TO_254`.
    TwoHundredTo254 = 5,
    /// `FRIENDSHIP_MAX`: friendship 255 (`MAX_FRIENDSHIP`).
    Max = 6,
}

/// Classifies a friendship byte as upstream's `GetLeadMonFriendshipScore`
/// does after it has read the lead Pokemon's friendship.
#[must_use]
pub const fn friendship_score(friendship: u8) -> FriendshipScore {
    match friendship {
        255 => FriendshipScore::Max,
        200..=254 => FriendshipScore::TwoHundredTo254,
        150..=199 => FriendshipScore::HundredFiftyTo199,
        100..=149 => FriendshipScore::HundredTo149,
        50..=99 => FriendshipScore::FiftyTo99,
        1..=49 => FriendshipScore::OneTo49,
        0 => FriendshipScore::None,
    }
}

/// Whether any party entry equals `starter`, the membership check inside
/// upstream's `IsStarterInParty` (`src/field_specials.c:1437-1448`).
///
/// The caller resolves `starter` and decodes the party into one
/// `MON_DATA_SPECIES_OR_EGG` value per occupied slot, so counting is its job.
/// Matching is on that value alone: an Egg is `SPECIES_EGG`, never its species.
/// Returns `true` when an entry equals `starter`.
#[must_use]
pub fn is_starter_in_party(starter: u16, party_species_or_egg: &[u16]) -> bool {
    party_species_or_egg.contains(&starter)
}

/// Result of [`should_show_box_was_full_message`]: the decision and the
/// `FLAG_SHOWN_BOX_WAS_FULL_MESSAGE` value the caller must store afterwards.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoxWasFullMessage {
    /// What upstream returns: `true` when the message should be shown now.
    pub show: bool,
    /// The flag after the call. Set whenever `show` is `true`, and otherwise
    /// the flag as it came in.
    pub flag_set: bool,
}

/// The one-shot decision inside upstream's `ShouldShowBoxWasFullMessage`
/// (`src/field_specials.c:3405-3416`).
///
/// The message is due only while `FLAG_SHOWN_BOX_WAS_FULL_MESSAGE` is clear
/// and the current storage box differs from the box in
/// `VAR_PC_BOX_TO_SEND_MON`; the call then sets the flag, so later calls
/// return `false`. Any other input changes nothing. The caller reads the flag,
/// the current box (`StorageGetCurrentBox`) and the variable, and writes back
/// [`BoxWasFullMessage::flag_set`]. Searching boxes, `IsDestinationBoxFull`,
/// the special dispatch and showing the message are not modelled.
#[must_use]
pub const fn should_show_box_was_full_message(
    flag_set: bool,
    current_box: u8,
    box_to_send_mon: u16,
) -> BoxWasFullMessage {
    // The upstream comparison is `u8 != u16`, both promoted, so widen.
    let show = !flag_set && current_box as u16 != box_to_send_mon;
    BoxWasFullMessage {
        show,
        flag_set: flag_set || show,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TREECKO: u16 = 277;
    const GROVYLE: u16 = 278;
    const SCEPTILE: u16 = 279;
    const TORCHIC: u16 = 280;
    const COMBUSKEN: u16 = 281;
    const BLAZIKEN: u16 = 282;
    const MUDKIP: u16 = 283;
    const MARSHTOMP: u16 = 284;
    const SWAMPERT: u16 = 285;
    const WURMPLE: u16 = 290;
    const SPECIES_NONE: u16 = 0;
    const SPECIES_EGG: u16 = 412;
    const STARTERS: [u16; 3] = [TREECKO, TORCHIC, MUDKIP];
    const PARTY_SIZE: usize = 6;

    #[test]
    fn each_starter_matches_a_party_holding_it() {
        for starter in STARTERS {
            assert!(is_starter_in_party(starter, &[starter]), "{starter}");
        }
    }

    #[test]
    fn an_empty_party_never_matches() {
        for starter in STARTERS {
            assert!(!is_starter_in_party(starter, &[]), "{starter}");
        }
    }

    #[test]
    fn a_match_is_found_at_every_party_position() {
        for starter in STARTERS {
            for position in 0..PARTY_SIZE {
                let mut party = [WURMPLE; PARTY_SIZE];
                party[position] = starter;
                assert!(
                    is_starter_in_party(starter, &party),
                    "starter {starter} at position {position}"
                );
            }
        }
    }

    #[test]
    fn duplicates_of_the_starter_still_match() {
        assert!(is_starter_in_party(MUDKIP, &[MUDKIP, MUDKIP]));
        assert!(is_starter_in_party(
            TORCHIC,
            &[WURMPLE, TORCHIC, WURMPLE, TORCHIC]
        ));
    }

    #[test]
    fn a_full_party_without_the_starter_does_not_match() {
        let party = [WURMPLE, TORCHIC, MUDKIP, GROVYLE, WURMPLE, SPECIES_EGG];
        assert!(!is_starter_in_party(TREECKO, &party));
    }

    #[test]
    fn only_the_chosen_starter_matches_among_the_three() {
        let party = [MUDKIP];
        assert!(is_starter_in_party(MUDKIP, &party));
        assert!(!is_starter_in_party(TREECKO, &party));
        assert!(!is_starter_in_party(TORCHIC, &party));
    }

    #[test]
    fn evolved_forms_do_not_match_their_starter() {
        let evolutions = [
            (TREECKO, [GROVYLE, SCEPTILE]),
            (TORCHIC, [COMBUSKEN, BLAZIKEN]),
            (MUDKIP, [MARSHTOMP, SWAMPERT]),
        ];
        for (starter, forms) in evolutions {
            assert!(!is_starter_in_party(starter, &forms), "{starter}");
        }
    }

    #[test]
    fn a_starters_own_evolution_does_not_match_another_starter() {
        assert!(!is_starter_in_party(TREECKO, &[BLAZIKEN, SWAMPERT]));
    }

    #[test]
    fn empty_slot_and_egg_values_do_not_match_a_starter() {
        for starter in STARTERS {
            assert!(
                !is_starter_in_party(starter, &[SPECIES_NONE, SPECIES_EGG]),
                "{starter}"
            );
        }
    }

    #[test]
    fn category_ids_match_the_upstream_constants() {
        assert_eq!(FriendshipScore::None as u8, 0);
        assert_eq!(FriendshipScore::OneTo49 as u8, 1);
        assert_eq!(FriendshipScore::FiftyTo99 as u8, 2);
        assert_eq!(FriendshipScore::HundredTo149 as u8, 3);
        assert_eq!(FriendshipScore::HundredFiftyTo199 as u8, 4);
        assert_eq!(FriendshipScore::TwoHundredTo254 as u8, 5);
        assert_eq!(FriendshipScore::Max as u8, 6);
    }

    #[test]
    fn every_friendship_byte_maps_to_its_range_id() {
        // (lowest friendship in the category, category id), as written in
        // GetLeadMonFriendshipScore's thresholds.
        let lower_bounds: [(u8, u8); 7] = [
            (0, 0),
            (1, 1),
            (50, 2),
            (100, 3),
            (150, 4),
            (200, 5),
            (255, 6),
        ];
        for friendship in 0..=u8::MAX {
            let expected = lower_bounds
                .iter()
                .rev()
                .find(|(lowest, _)| friendship >= *lowest)
                .map(|(_, id)| *id);
            assert_eq!(
                Some(friendship_score(friendship) as u8),
                expected,
                "friendship {friendship}"
            );
        }
    }

    #[test]
    fn message_is_due_only_for_a_clear_flag_and_different_boxes() {
        for flag_set in [false, true] {
            for boxes_differ in [false, true] {
                let current = 4;
                let target = if boxes_differ { 9 } else { 4 };
                let due = !flag_set && boxes_differ;
                assert_eq!(
                    should_show_box_was_full_message(flag_set, current, target),
                    BoxWasFullMessage {
                        show: due,
                        flag_set: flag_set || due,
                    },
                    "flag {flag_set}, boxes differ {boxes_differ}"
                );
            }
        }
    }

    #[test]
    fn pinned_box_pairs_with_a_clear_flag() {
        // (current box, VAR_PC_BOX_TO_SEND_MON, show)
        for (current, target, show) in [(0, 0, false), (0, 1, true), (13, 0, true)] {
            let got = should_show_box_was_full_message(false, current, target);
            assert_eq!(got.show, show, "boxes ({current}, {target})");
            assert_eq!(got.flag_set, show, "boxes ({current}, {target})");
        }
    }

    #[test]
    fn a_second_call_after_a_show_stays_quiet_and_keeps_the_flag() {
        let first = should_show_box_was_full_message(false, 13, 0);
        assert!(first.show && first.flag_set);
        let second = should_show_box_was_full_message(first.flag_set, 13, 0);
        assert_eq!(
            second,
            BoxWasFullMessage {
                show: false,
                flag_set: true,
            }
        );
    }

    #[test]
    fn a_target_beyond_the_box_range_still_differs() {
        // The variable is a u16 and the current box a u8, so 256 never wraps
        // onto box 0.
        let got = should_show_box_was_full_message(false, 0, 256);
        assert!(got.show && got.flag_set);
    }
}
