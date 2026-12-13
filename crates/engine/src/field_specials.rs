//! Field-script specials, as pure functions of the values they read.
//!
//! Thirteen pure functions and one read model are modelled here: the friendship
//! classifier, the
//! starter-in-party membership check, the current-map Pokemon Center check
//! ([`in_pokemon_center`]), the one-shot box-was-full message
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
//!
//! Also modelled, apart from those: the total and best-stat selection
//! inside the field-script special `BufferVarsForIVRater` ([`rate_ivs`]). The
//! special reads the party slot in `VAR_0x8004` and writes `VAR_0x8005` to
//! `VAR_0x8007`; reading the IVs and writing those variables belong to callers.
//!
//! The Pokemon Center check is not a field-script special. Upstream calls
//! `InPokemonCenter` directly from `DoTimeBasedEvents` (`src/clock.c:28`).
//! Reading the current map from the save and acting on the answer belong to
//! that caller.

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

use std::cmp::Ordering;

use assets::MapId;

use crate::rng::RandomSource;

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

/// A stat id as upstream numbers it for the IV rater, the `STAT_*` values of
/// `include/constants/pokemon.h:75-80`.
///
/// The discriminants are what `BufferVarsForIVRater` leaves in `VAR_0x8006` and
/// what `BattleFrontier_Lounge1`'s script compares it against, so they must not
/// be renumbered. The declaration order is the order the rater scans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum IvStat {
    /// `STAT_HP`.
    Hp = 0,
    /// `STAT_ATK`.
    Attack = 1,
    /// `STAT_DEF`.
    Defense = 2,
    /// `STAT_SPEED`.
    Speed = 3,
    /// `STAT_SPATK`.
    SpecialAttack = 4,
    /// `STAT_SPDEF`.
    SpecialDefense = 5,
}

/// What `BufferVarsForIVRater` buffers: the IV total and the chosen stat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IvRating {
    /// The sum of the six IVs (`VAR_0x8005`).
    pub total: u16,
    /// The chosen stat (`VAR_0x8006`).
    pub stat: IvStat,
    /// The chosen stat's IV (`VAR_0x8007`).
    pub iv: u8,
}

/// The total and best-stat selection inside upstream's `BufferVarsForIVRater`
/// (`src/field_specials.c:1969-2006`), a field-script special that
/// `BattleFrontier_Lounge1` runs with `special`.
///
/// `ivs` holds the six IVs in `STAT_*` order: HP, Attack, Defense, Speed,
/// Special Attack, Special Defense. The scan starts with HP and visits the other
/// five in that order. A strictly higher IV than the current pick's replaces it
/// without a draw. An IV equal to the pick's spends one draw from `rng` and
/// replaces the pick only when the draw's low bit is set. A lower IV is skipped
/// without a draw. So the call spends between zero and five draws, one per tie
/// with the pick as it stands at that point, in scan order.
///
/// Not modelled, left to callers: reading `gPlayerParty[VAR_0x8004]`'s IVs with
/// `GetMonData`, writing the three results to `VAR_0x8005` to `VAR_0x8007`, and
/// the script's branching on them and the dialogue bands.
#[must_use]
pub fn rate_ivs(ivs: [u8; 6], rng: &mut impl RandomSource) -> IvRating {
    const STATS: [IvStat; 6] = [
        IvStat::Hp,
        IvStat::Attack,
        IvStat::Defense,
        IvStat::Speed,
        IvStat::SpecialAttack,
        IvStat::SpecialDefense,
    ];
    let total = ivs.iter().map(|&iv| u16::from(iv)).sum();
    let mut pick = 0;
    for (index, &iv) in ivs.iter().enumerate().skip(1) {
        let replaces = match ivs[pick].cmp(&iv) {
            Ordering::Less => true,
            Ordering::Equal => rng.next_u16() & 1 != 0,
            Ordering::Greater => false,
        };
        if replaces {
            pick = index;
        }
    }
    IvRating {
        total,
        stat: STATS[pick],
        iv: ivs[pick],
    }
}

/// Whether `map` is one of the maps upstream's `InPokemonCenter`
/// (`src/field_specials.c:3887-3924`) accepts for the player's current
/// location: the fifteen town and city Pokemon Centers, the Ever Grande
/// Pokemon League lobby, the Battle Frontier Pokemon Center, and the four
/// link rooms (two-player and four-player Colosseum, Trade Center, Record
/// Corner). The link-room entries are only list members; no link play is
/// modelled.
///
/// This is not the list behind `UsedPokemonCenterWarp`
/// (`src/field_specials.c:2008-2043`). That one tests the last-used warp and
/// holds the Union Room instead of the four link rooms, so the Trade Center
/// is a member here and the Union Room is not.
///
/// Upstream stops its scan at a `MAP_UNDEFINED` terminator; the terminator is
/// not a member, so `MAP_UNDEFINED` and every other map are `false`. The
/// caller supplies the current map, which upstream reads from the save block.
#[must_use]
pub fn in_pokemon_center(map: MapId) -> bool {
    matches!(
        map.name(),
        "MAP_OLDALE_TOWN_POKEMON_CENTER_1F"
            | "MAP_DEWFORD_TOWN_POKEMON_CENTER_1F"
            | "MAP_LAVARIDGE_TOWN_POKEMON_CENTER_1F"
            | "MAP_FALLARBOR_TOWN_POKEMON_CENTER_1F"
            | "MAP_VERDANTURF_TOWN_POKEMON_CENTER_1F"
            | "MAP_PACIFIDLOG_TOWN_POKEMON_CENTER_1F"
            | "MAP_PETALBURG_CITY_POKEMON_CENTER_1F"
            | "MAP_SLATEPORT_CITY_POKEMON_CENTER_1F"
            | "MAP_MAUVILLE_CITY_POKEMON_CENTER_1F"
            | "MAP_RUSTBORO_CITY_POKEMON_CENTER_1F"
            | "MAP_FORTREE_CITY_POKEMON_CENTER_1F"
            | "MAP_LILYCOVE_CITY_POKEMON_CENTER_1F"
            | "MAP_MOSSDEEP_CITY_POKEMON_CENTER_1F"
            | "MAP_SOOTOPOLIS_CITY_POKEMON_CENTER_1F"
            | "MAP_EVER_GRANDE_CITY_POKEMON_CENTER_1F"
            | "MAP_EVER_GRANDE_CITY_POKEMON_LEAGUE_1F"
            | "MAP_BATTLE_FRONTIER_POKEMON_CENTER_1F"
            | "MAP_BATTLE_COLOSSEUM_2P"
            | "MAP_TRADE_CENTER"
            | "MAP_RECORD_CORNER"
            | "MAP_BATTLE_COLOSSEUM_4P"
    )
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
    use crate::rng::Rng;
    use assets::MapHeaderTable;

    /// `(MAP_GROUP, MAP_NUM)` of each map in upstream's `sPokemonCenters`
    /// list inside `InPokemonCenter`, in list order and without the
    /// `MAP_UNDEFINED` terminator. The positions come from
    /// `data/maps/map_groups.json`, not from the predicate's own names.
    const LISTED_POSITIONS: [(u8, u8); 21] = [
        (2, 2),   // MAP_OLDALE_TOWN_POKEMON_CENTER_1F
        (3, 1),   // MAP_DEWFORD_TOWN_POKEMON_CENTER_1F
        (4, 5),   // MAP_LAVARIDGE_TOWN_POKEMON_CENTER_1F
        (5, 4),   // MAP_FALLARBOR_TOWN_POKEMON_CENTER_1F
        (6, 4),   // MAP_VERDANTURF_TOWN_POKEMON_CENTER_1F
        (7, 0),   // MAP_PACIFIDLOG_TOWN_POKEMON_CENTER_1F
        (8, 4),   // MAP_PETALBURG_CITY_POKEMON_CENTER_1F
        (9, 11),  // MAP_SLATEPORT_CITY_POKEMON_CENTER_1F
        (10, 5),  // MAP_MAUVILLE_CITY_POKEMON_CENTER_1F
        (11, 5),  // MAP_RUSTBORO_CITY_POKEMON_CENTER_1F
        (12, 2),  // MAP_FORTREE_CITY_POKEMON_CENTER_1F
        (13, 6),  // MAP_LILYCOVE_CITY_POKEMON_CENTER_1F
        (14, 3),  // MAP_MOSSDEEP_CITY_POKEMON_CENTER_1F
        (15, 2),  // MAP_SOOTOPOLIS_CITY_POKEMON_CENTER_1F
        (16, 12), // MAP_EVER_GRANDE_CITY_POKEMON_CENTER_1F
        (16, 10), // MAP_EVER_GRANDE_CITY_POKEMON_LEAGUE_1F
        (26, 53), // MAP_BATTLE_FRONTIER_POKEMON_CENTER_1F
        (25, 24), // MAP_BATTLE_COLOSSEUM_2P
        (25, 25), // MAP_TRADE_CENTER
        (25, 26), // MAP_RECORD_CORNER
        (25, 27), // MAP_BATTLE_COLOSSEUM_4P
    ];

    #[test]
    fn every_listed_map_is_a_pokemon_center() {
        let table = MapHeaderTable::new();
        for (group, num) in LISTED_POSITIONS {
            let header = table
                .get_by_position(group, num)
                .unwrap_or_else(|| panic!("no map at ({group}, {num})"));
            assert!(in_pokemon_center(header.id), "{}", header.id.name());
        }
    }

    #[test]
    fn exactly_the_listed_maps_are_pokemon_centers() {
        let table = MapHeaderTable::new();
        let mut members = 0;
        for header in table.iter() {
            let listed = LISTED_POSITIONS.contains(&(header.group, header.num));
            assert_eq!(in_pokemon_center(header.id), listed, "{}", header.id.name());
            members += usize::from(listed);
        }
        assert_eq!(members, LISTED_POSITIONS.len());
    }

    #[test]
    fn oldale_towns_pokemon_center_is_one_and_oldale_town_is_not() {
        assert!(in_pokemon_center(MapId(
            "MAP_OLDALE_TOWN_POKEMON_CENTER_1F"
        )));
        assert!(!in_pokemon_center(MapId("MAP_OLDALE_TOWN")));
    }

    #[test]
    fn the_upper_floor_of_a_center_is_not_listed() {
        assert!(!in_pokemon_center(MapId(
            "MAP_OLDALE_TOWN_POKEMON_CENTER_2F"
        )));
        assert!(!in_pokemon_center(MapId(
            "MAP_BATTLE_FRONTIER_POKEMON_CENTER_2F"
        )));
    }

    #[test]
    fn the_undefined_terminator_is_not_a_member() {
        assert!(!in_pokemon_center(MapId("MAP_UNDEFINED")));
    }

    #[test]
    fn the_list_differs_from_the_used_pokemon_center_warp_list() {
        // UsedPokemonCenterWarp's list (field_specials.c:2010-2031) ends in
        // MAP_UNION_ROOM and has none of the four link rooms, so the two
        // lists disagree on both sides.
        let table = MapHeaderTable::new();
        for name in ["MAP_TRADE_CENTER", "MAP_UNION_ROOM"] {
            assert!(table.get(MapId(name)).is_some(), "{name} is a real map");
        }
        assert!(in_pokemon_center(MapId("MAP_TRADE_CENTER")));
        assert!(!in_pokemon_center(MapId("MAP_UNION_ROOM")));
    }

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

    /// Replays fixed draws and counts how many were taken.
    struct Scripted {
        draws: Vec<u16>,
        taken: usize,
    }

    impl Scripted {
        fn new(draws: &[u16]) -> Self {
            Self {
                draws: draws.to_vec(),
                taken: 0,
            }
        }
    }

    impl RandomSource for Scripted {
        fn next_u16(&mut self) -> u16 {
            let draw = self.draws[self.taken];
            self.taken += 1;
            draw
        }
    }

    fn rate(ivs: [u8; 6], draws: &[u16]) -> (IvRating, usize) {
        let mut rng = Scripted::new(draws);
        let rating = rate_ivs(ivs, &mut rng);
        (rating, rng.taken)
    }

    #[test]
    fn stat_ids_match_the_upstream_constants() {
        let ids = [
            (IvStat::Hp, 0),
            (IvStat::Attack, 1),
            (IvStat::Defense, 2),
            (IvStat::Speed, 3),
            (IvStat::SpecialAttack, 4),
            (IvStat::SpecialDefense, 5),
        ];
        for (stat, id) in ids {
            assert_eq!(stat as u8, id, "{stat:?}");
        }
    }

    #[test]
    fn strictly_ascending_ivs_pick_the_last_stat_without_a_draw() {
        let (rating, taken) = rate([1, 2, 3, 4, 5, 6], &[]);
        assert_eq!(
            rating,
            IvRating {
                total: 21,
                stat: IvStat::SpecialDefense,
                iv: 6
            }
        );
        assert_eq!(taken, 0);
    }

    #[test]
    fn a_unique_leading_hp_iv_is_kept_without_a_draw() {
        let (rating, taken) = rate([31, 0, 0, 0, 0, 0], &[]);
        assert_eq!(
            rating,
            IvRating {
                total: 31,
                stat: IvStat::Hp,
                iv: 31
            }
        );
        assert_eq!(taken, 0);
    }

    #[test]
    fn six_perfect_ivs_spend_five_draws_and_even_draws_keep_hp() {
        let (rating, taken) = rate([31; 6], &[0, 2, 4, 6, 0xFFFE]);
        assert_eq!(
            rating,
            IvRating {
                total: 186,
                stat: IvStat::Hp,
                iv: 31
            }
        );
        assert_eq!(taken, 5);
    }

    #[test]
    fn six_perfect_ivs_with_odd_draws_end_on_special_defense() {
        let (rating, taken) = rate([31; 6], &[1, 3, 5, 7, 0xFFFF]);
        assert_eq!(
            rating,
            IvRating {
                total: 186,
                stat: IvStat::SpecialDefense,
                iv: 31
            }
        );
        assert_eq!(taken, 5);
    }

    #[test]
    fn a_tie_draw_decides_on_its_low_bit_alone() {
        // 0x0002 and 0xFFFE are even despite high bits; 0x8001 is odd.
        assert_eq!(rate([9, 9, 0, 0, 0, 0], &[0xFFFE]).0.stat, IvStat::Hp);
        assert_eq!(rate([9, 9, 0, 0, 0, 0], &[0x0002]).0.stat, IvStat::Hp);
        assert_eq!(rate([9, 9, 0, 0, 0, 0], &[0x8001]).0.stat, IvStat::Attack);
    }

    #[test]
    fn alternating_perfect_ivs_spend_two_draws() {
        let ivs = [31, 0, 31, 0, 31, 0];
        let cases = [
            ([0, 0], IvStat::Hp),
            ([1, 0], IvStat::Defense),
            ([0, 1], IvStat::SpecialAttack),
            ([1, 1], IvStat::SpecialAttack),
        ];
        for (draws, stat) in cases {
            let (rating, taken) = rate(ivs, &draws);
            assert_eq!(rating.total, 93, "{draws:?}");
            assert_eq!(rating.stat, stat, "{draws:?}");
            assert_eq!(rating.iv, 31, "{draws:?}");
            assert_eq!(taken, 2, "{draws:?}");
        }
    }

    #[test]
    fn ties_are_judged_against_the_current_pick_not_the_first_stat() {
        // Attack strictly beats HP with no draw; Defense then ties Attack.
        let (rating, taken) = rate([3, 5, 5, 0, 0, 0], &[0]);
        assert_eq!((rating.stat, rating.iv, taken), (IvStat::Attack, 5, 1));
        let (rating, taken) = rate([3, 5, 5, 0, 0, 0], &[1]);
        assert_eq!((rating.stat, rating.iv, taken), (IvStat::Defense, 5, 1));
    }

    #[test]
    fn a_lower_iv_never_draws_and_a_later_higher_iv_still_wins() {
        let (rating, taken) = rate([5, 4, 3, 2, 1, 6], &[]);
        assert_eq!(
            rating,
            IvRating {
                total: 21,
                stat: IvStat::SpecialDefense,
                iv: 6
            }
        );
        assert_eq!(taken, 0);
    }

    #[test]
    fn all_zero_ivs_still_tie_five_times() {
        let (rating, taken) = rate([0; 6], &[1, 0, 0, 0, 0]);
        assert_eq!(
            rating,
            IvRating {
                total: 0,
                stat: IvStat::Attack,
                iv: 0
            }
        );
        assert_eq!(taken, 5);
    }

    #[test]
    fn the_real_generator_advances_once_per_tie() {
        let mut rng = Rng::new(0x1234);
        let mut expected = Rng::new(0x1234);
        let _ = rate_ivs([31, 0, 31, 0, 31, 0], &mut rng);
        expected.next_u16();
        expected.next_u16();
        assert_eq!(rng.state(), expected.state());
    }
}
