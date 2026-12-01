//! Pure predicates from upstream's `src/field_specials.c`.
//!
//! Two of them back field-script specials that read party state: the
//! friendship classifier and the starter-in-party membership check. Choosing
//! the lead Pokemon, resolving the starter, decoding and counting the party,
//! dispatching the special and branching on its result belong to callers.
//!
//! The third, the current-map Pokemon Center check, is not a field-script
//! special. Upstream calls `InPokemonCenter` directly from
//! `DoTimeBasedEvents` (`src/clock.c:28`). Reading the current map from the
//! save and acting on the answer belong to that caller.

use assets::MapId;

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

#[cfg(test)]
mod tests {
    use super::*;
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
}
