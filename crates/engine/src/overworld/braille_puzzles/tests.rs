use super::*;

const OUTER: MapId = MapId("MAP_SEALED_CHAMBER_OUTER_ROOM");
const RUINS: MapId = MapId("MAP_DESERT_RUINS");
const TOMB: MapId = MapId("MAP_ANCIENT_TOMB");
const OTHER: MapId = MapId("MAP_ISLAND_CAVE");
/// `SPECIES_EGG`, which `MON_DATA_SPECIES_OR_EGG` returns for an Egg.
const EGG: SpeciesId = SpeciesId(412);
const NONE: SpeciesId = SpeciesId::NONE;
const OTHER_SPECIES: SpeciesId = SpeciesId(1);

fn party(slots: &[SpeciesId]) -> [SpeciesId; PARTY_SIZE] {
    let mut out = [NONE; PARTY_SIZE];
    out[..slots.len()].copy_from_slice(slots);
    out
}

/// Every tile in a window around the targets, so neighbours are covered.
fn window() -> impl Iterator<Item = TilePos> {
    (0..=14).flat_map(|x| (0..=30).map(move |y| (x, y)))
}

#[test]
fn dig_accepts_only_three_outer_chamber_tiles() {
    for pos in window() {
        let expected = pos.1 == 3 && matches!(pos.0, 9..=11);
        assert_eq!(
            should_do_braille_dig_effect(OUTER, pos, false),
            expected,
            "{pos:?}"
        );
    }
}

#[test]
fn dig_rejects_wrong_map_and_completed_flag() {
    for pos in DIG_TILES {
        assert!(!should_do_braille_dig_effect(OTHER, pos, false));
        assert!(!should_do_braille_dig_effect(RUINS, pos, false));
        assert!(!should_do_braille_dig_effect(OUTER, pos, true));
    }
}

#[test]
fn regirock_accepts_only_three_desert_ruins_tiles() {
    for pos in window() {
        let expected = pos.1 == 23 && matches!(pos.0, 5..=7);
        let mut tomb = TombKind::Registeel;
        assert_eq!(
            should_do_braille_regirock_effect(RUINS, pos, false, &mut tomb),
            expected,
            "{pos:?}"
        );
        let selected = if expected {
            TombKind::Regirock
        } else {
            TombKind::Registeel
        };
        assert_eq!(tomb, selected, "{pos:?}");
    }
}

#[test]
fn regirock_rejects_wrong_map_and_completed_flag_leaving_tomb() {
    for pos in REGIROCK_TILES {
        for (map, completed) in [(OTHER, false), (TOMB, false), (RUINS, true)] {
            let mut tomb = TombKind::Registeel;
            assert!(!should_do_braille_regirock_effect(
                map, pos, completed, &mut tomb
            ));
            assert_eq!(tomb, TombKind::Registeel);
        }
    }
}

#[test]
fn registeel_accepts_only_the_ancient_tomb_tile() {
    for pos in window() {
        let expected = pos == (8, 25);
        let mut tomb = TombKind::Regirock;
        assert_eq!(
            should_do_braille_registeel_effect(TOMB, pos, false, &mut tomb),
            expected,
            "{pos:?}"
        );
        let selected = if expected {
            TombKind::Registeel
        } else {
            TombKind::Regirock
        };
        assert_eq!(tomb, selected, "{pos:?}");
    }
}

#[test]
fn registeel_rejects_wrong_map_and_completed_flag_leaving_tomb() {
    for (map, completed) in [(OTHER, false), (RUINS, false), (TOMB, true)] {
        let mut tomb = TombKind::Regirock;
        assert!(!should_do_braille_registeel_effect(
            map,
            (8, 25),
            completed,
            &mut tomb
        ));
        assert_eq!(tomb, TombKind::Regirock);
    }
}

#[test]
fn passing_check_overwrites_the_other_selection() {
    let mut tomb = TombKind::default();
    assert_eq!(tomb, TombKind::Regirock);
    assert!(should_do_braille_registeel_effect(
        TOMB,
        (8, 25),
        false,
        &mut tomb
    ));
    assert_eq!(tomb, TombKind::Registeel);
    assert!(should_do_braille_regirock_effect(
        RUINS,
        (6, 23),
        false,
        &mut tomb
    ));
    assert_eq!(tomb, TombKind::Regirock);
}

#[test]
fn party_accepts_wailord_first_and_relicanth_last() {
    let (w, r) = (SpeciesId::WAILORD, SpeciesId::RELICANTH);
    assert!(check_relicanth_wailord(&party(&[w, r])));
    assert!(check_relicanth_wailord(&party(&[w, OTHER_SPECIES, r])));
    assert!(check_relicanth_wailord(&party(&[
        w,
        OTHER_SPECIES,
        OTHER_SPECIES,
        OTHER_SPECIES,
        OTHER_SPECIES,
        r
    ])));
}

#[test]
fn party_rejects_empty_reversed_and_misplaced() {
    let (w, r) = (SpeciesId::WAILORD, SpeciesId::RELICANTH);
    assert!(!check_relicanth_wailord(&party(&[])));
    assert!(!check_relicanth_wailord(&party(&[r, w])));
    assert!(!check_relicanth_wailord(&party(&[w])));
    assert!(!check_relicanth_wailord(&party(&[r])));
    assert!(!check_relicanth_wailord(&party(&[w, r, OTHER_SPECIES])));
    assert!(!check_relicanth_wailord(&party(&[OTHER_SPECIES, w, r])));
    assert!(!check_relicanth_wailord(&party(&[w, OTHER_SPECIES])));
}

#[test]
fn party_eggs_do_not_count_as_their_species() {
    let (w, r) = (SpeciesId::WAILORD, SpeciesId::RELICANTH);
    assert!(!check_relicanth_wailord(&party(&[EGG, r])));
    assert!(!check_relicanth_wailord(&party(&[w, EGG])));
    assert!(!check_relicanth_wailord(&party(&[EGG, EGG])));
    // An Egg in the middle is still a party member, so the last slot stays Relicanth.
    assert!(check_relicanth_wailord(&party(&[w, EGG, r])));
}

#[test]
fn party_ends_at_first_empty_slot() {
    let (w, r) = (SpeciesId::WAILORD, SpeciesId::RELICANTH);
    let mut slots = party(&[w, OTHER_SPECIES]);
    slots[3] = r;
    assert!(!check_relicanth_wailord(&slots));
}
