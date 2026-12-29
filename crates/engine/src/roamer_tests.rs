//! Scripted checks of the roamer location state against the draw order of
//! `src/roamer.c:70-82,115-184`.
//!
//! Every move runs on a [`ScriptedRng`] that panics when asked for a draw past
//! its script, and each test then asserts the whole script was consumed, so a
//! missing or extra draw fails.

use assets::{roamer_location_sets, MapHeaderTable};

use super::*;

/// A fixed list of draws that panics when exhausted.
struct ScriptedRng {
    values: Vec<u16>,
    index: usize,
}

impl ScriptedRng {
    fn new(values: &[u16]) -> Self {
        Self {
            values: values.to_vec(),
            index: 0,
        }
    }

    fn assert_exhausted(&self) {
        assert_eq!(
            self.index,
            self.values.len(),
            "the script holds {} draws but {} were consumed",
            self.values.len(),
            self.index
        );
    }
}

impl RandomSource for ScriptedRng {
    fn next_u16(&mut self) -> u16 {
        let value = self
            .values
            .get(self.index)
            .copied()
            .unwrap_or_else(|| panic!("ScriptedRng exhausted after {} draws", self.index));
        self.index += 1;
        value
    }
}

/// The map number of `MAP_ROUTE<route>` in group 0.
fn route(route: u16) -> u8 {
    let name = format!("MAP_ROUTE{route}");
    let header = MapHeaderTable::new()
        .iter()
        .find(|header| header.id.name() == name)
        .expect("the route has a map header");
    assert_eq!(header.group, ROAMER_MAP_GROUP);
    header.num
}

fn at_route(route_number: u16) -> RoamerMap {
    RoamerMap::new(ROAMER_MAP_GROUP, route(route_number))
}

fn state_at(map: RoamerMap) -> RoamerLocationState {
    let mut state = RoamerLocationState::new();
    state.set_location(map);
    state
}

#[test]
fn a_fresh_and_a_cleared_state_hold_three_zero_entries_and_location_zero() {
    let zero = RoamerMap::new(0, 0);
    let fresh = RoamerLocationState::new();
    assert_eq!(fresh.history(), &[zero; 3]);
    assert_eq!(fresh.location(), zero);

    let mut used = state_at(RoamerMap::new(3, 9));
    used.update_history(RoamerMap::new(4, 5));
    used.update_history(RoamerMap::new(6, 7));
    used.clear();
    assert_eq!(used.history(), &[zero; 3]);
    assert_eq!(used.location(), zero);
    assert_eq!(used, fresh);
}

#[test]
fn updating_history_shifts_entries_and_writes_the_current_map_at_entry_zero() {
    let (a, b, c, d) = (
        RoamerMap::new(1, 10),
        RoamerMap::new(0, 20),
        RoamerMap::new(2, 30),
        RoamerMap::new(0, 40),
    );
    let zero = RoamerMap::new(0, 0);
    let mut state = RoamerLocationState::new();

    state.update_history(a);
    assert_eq!(state.history(), &[a, zero, zero]);
    state.update_history(b);
    assert_eq!(state.history(), &[b, a, zero]);
    state.update_history(c);
    assert_eq!(state.history(), &[c, b, a]);
    state.update_history(d);
    assert_eq!(state.history(), &[d, c, b]);
    assert_eq!(state.location(), zero, "history never moves the roamer");
}

#[test]
fn moving_to_another_set_while_inactive_draws_nothing_and_changes_nothing() {
    let start = RoamerMap::new(7, route(110));
    let mut state = state_at(start);
    let mut rng = ScriptedRng::new(&[]);

    state.move_to_other_location_set(false, &mut rng).unwrap();

    assert_eq!(state.location(), start, "the group is not forced to 0");
    rng.assert_exhausted();
}

#[test]
fn moving_to_another_set_sets_group_zero_and_uses_draw_modulo_twenty() {
    let mut state = state_at(RoamerMap::new(7, route(110)));
    // 65535 % 20 == 15, the set for MAP_ROUTE130.
    let mut rng = ScriptedRng::new(&[u16::MAX]);

    state.move_to_other_location_set(true, &mut rng).unwrap();

    assert_eq!(state.location(), at_route(130));
    rng.assert_exhausted();
}

#[test]
fn every_set_is_reachable_by_its_draw_residue() {
    for (index, set) in roamer_location_sets().iter().enumerate() {
        let first = MapHeaderTable::new().get(set.map()).unwrap().num;
        // Start on a map that no set starts with, so nothing is rejected.
        let mut state = state_at(RoamerMap::new(0, 0));
        // 20 + index has residue `index`, so a wrong modulus would miss.
        let draw = u16::try_from(20 * 7 + index).unwrap();
        let mut rng = ScriptedRng::new(&[draw]);

        state.move_to_other_location_set(true, &mut rng).unwrap();

        assert_eq!(state.location(), RoamerMap::new(0, first), "set {index}");
        rng.assert_exhausted();
    }
}

#[test]
fn another_set_rejects_a_set_whose_first_map_is_the_current_map_and_draws_again() {
    // The group differs from 0 to show that only the number is compared.
    let mut state = state_at(RoamerMap::new(4, route(110)));
    // Residue 0 is MAP_ROUTE110 (rejected), 20 is the same set again
    // (rejected), then residue 1 is MAP_ROUTE111.
    let mut rng = ScriptedRng::new(&[0, 20, 1]);

    state.move_to_other_location_set(true, &mut rng).unwrap();

    assert_eq!(state.location(), at_route(111));
    rng.assert_exhausted();
}

#[test]
fn an_ordinary_advance_while_inactive_consumes_exactly_one_draw_on_either_path() {
    let start = at_route(110);
    for (draw, path) in [(16, "other set"), (5, "local")] {
        let mut state = state_at(start);
        let mut rng = ScriptedRng::new(&[draw]);

        state.roamer_move(false, &mut rng).unwrap();

        assert_eq!(state.location(), start, "{path}");
        rng.assert_exhausted();
    }
}

#[test]
fn residue_zero_modulo_sixteen_takes_the_other_set_path_and_the_rest_the_local_one() {
    // On MAP_ROUTE111 the second draw 2 is MAP_ROUTE117 as a set index and
    // MAP_ROUTE118 as a candidate slot, so the destination names the path.
    for first_draw in (0u16..64).chain([u16::MAX]) {
        let mut state = state_at(at_route(111));
        let mut rng = ScriptedRng::new(&[first_draw, 2]);

        state.roamer_move(true, &mut rng).unwrap();

        let expected = if first_draw.is_multiple_of(16) {
            117
        } else {
            118
        };
        assert_eq!(state.location(), at_route(expected), "draw {first_draw}");
        rng.assert_exhausted();
    }
}

#[test]
fn the_other_set_path_of_an_ordinary_advance_rejects_the_current_map_too() {
    let mut state = state_at(at_route(110));
    // 32 takes the other-set path; set 0 starts at the current map and is
    // rejected, then set 4 is MAP_ROUTE119.
    let mut rng = ScriptedRng::new(&[32, 0, 4]);

    state.roamer_move(true, &mut rng).unwrap();

    assert_eq!(state.location(), at_route(119));
    rng.assert_exhausted();
}

#[test]
fn local_selection_indexes_the_row_by_draw_modulo_five_without_compacting() {
    // MAP_ROUTE119's row is [118, 120, _, _, _]; slots 2 to 4 are empty.
    for (slot_draw, expected) in [(0u16, 118), (1, 120), (5, 118), (6, 120), (11, 120)] {
        let mut state = state_at(at_route(119));
        let mut rng = ScriptedRng::new(&[1, slot_draw]);

        state.roamer_move(true, &mut rng).unwrap();

        assert_eq!(
            state.location(),
            at_route(expected),
            "slot draw {slot_draw}"
        );
        rng.assert_exhausted();
    }
}

#[test]
fn local_selection_rejects_empty_slots_and_draws_again() {
    // MAP_ROUTE110's row is [111, 117, 118, 134, _]. Slot draws 4 and 9 land
    // on the empty fifth slot; 3 is MAP_ROUTE134.
    let mut state = state_at(at_route(110));
    let mut rng = ScriptedRng::new(&[1, 4, 9, 3]);

    state.roamer_move(true, &mut rng).unwrap();

    assert_eq!(state.location(), at_route(134));
    rng.assert_exhausted();
}

#[test]
fn local_selection_rejects_the_map_two_moves_ago_only_in_group_zero() {
    let mut state = state_at(at_route(111));
    // History entry 2 becomes MAP_ROUTE117 in group 0.
    state.update_history(at_route(117));
    state.update_history(at_route(120));
    state.update_history(at_route(121));
    assert_eq!(state.history()[2], at_route(117));

    // MAP_ROUTE111's row is [110, 117, 118, _, _]; slot 1 is rejected.
    let mut rng = ScriptedRng::new(&[1, 1, 2]);
    state.roamer_move(true, &mut rng).unwrap();
    assert_eq!(state.location(), at_route(118));
    rng.assert_exhausted();
}

#[test]
fn local_selection_accepts_the_map_two_moves_ago_when_its_group_is_not_zero() {
    let mut state = state_at(at_route(111));
    state.update_history(RoamerMap::new(1, route(117)));
    state.update_history(at_route(120));
    state.update_history(at_route(121));
    assert_eq!(state.history()[2], RoamerMap::new(1, route(117)));

    let mut rng = ScriptedRng::new(&[1, 1]);
    state.roamer_move(true, &mut rng).unwrap();
    assert_eq!(state.location(), at_route(117));
    rng.assert_exhausted();
}

#[test]
fn local_selection_only_checks_history_entry_two() {
    let mut state = state_at(at_route(111));
    // MAP_ROUTE117 sits in entries 0 and 1 but not 2.
    state.update_history(at_route(120));
    state.update_history(at_route(117));
    state.update_history(at_route(117));
    assert_eq!(state.history()[2], at_route(120));

    let mut rng = ScriptedRng::new(&[1, 1]);
    state.roamer_move(true, &mut rng).unwrap();
    assert_eq!(state.location(), at_route(117));
    rng.assert_exhausted();
}

#[test]
fn local_selection_keeps_the_group_and_matches_the_set_by_number_alone() {
    let mut state = state_at(RoamerMap::new(9, route(110)));
    let mut rng = ScriptedRng::new(&[1, 0]);

    state.roamer_move(true, &mut rng).unwrap();

    assert_eq!(state.location(), RoamerMap::new(9, route(111)));
    rng.assert_exhausted();
}

#[test]
fn a_current_map_without_a_matching_set_stays_unchanged_after_one_draw() {
    // MAP_ROUTE112 and the cleared (0, 0) location start no set.
    for start in [at_route(112), RoamerMap::new(0, 0)] {
        let mut state = state_at(start);
        let mut rng = ScriptedRng::new(&[1]);

        state.roamer_move(true, &mut rng).unwrap();

        assert_eq!(state.location(), start);
        rng.assert_exhausted();
    }
}

#[test]
fn a_long_run_from_the_real_generator_only_visits_catalog_maps_in_group_zero() {
    let catalog: Vec<u8> = roamer_location_sets()
        .iter()
        .map(|set| MapHeaderTable::new().get(set.map()).unwrap().num)
        .collect();
    let mut rng = crate::rng::Rng::new(0x1234);
    let mut state = state_at(at_route(110));
    for _ in 0..500 {
        let before = state.location();
        state.roamer_move(true, &mut rng).unwrap();
        state.update_history(state.location());
        assert_eq!(state.location().group, ROAMER_MAP_GROUP);
        assert!(catalog.contains(&state.location().num));
        assert_ne!(state.location(), before, "a move always changes the map");
    }
}
