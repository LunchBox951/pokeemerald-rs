//! Day Care parent compatibility.
//!
//! One pure decision models upstream's `GetDaycareCompatibilityScore`
//! (`src/daycare.c:1015-1075`) over two already-decoded parents. Reading the
//! save record, deriving a gender from a personality, egg generation,
//! inheritance, step processing, the relationship message and script binding
//! belong to callers.

use assets::species::{EggGroup, SpeciesId};

/// A Pokemon's gender as upstream's `GetGenderFromSpeciesAndPersonality`
/// reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gender {
    /// `MON_MALE`.
    Male,
    /// `MON_FEMALE`.
    Female,
    /// `MON_GENDERLESS`.
    Genderless,
}

/// A Day Care parent, decoded from the fields upstream reads in
/// `GetDaycareCompatibilityScore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DaycareParent {
    /// The parent's species.
    pub species: SpeciesId,
    /// The full 32-bit original-trainer id (`MON_DATA_OT_ID`).
    pub trainer_id: u32,
    /// The parent's gender.
    pub gender: Gender,
    /// The species' two egg-group slots, in table order.
    pub egg_groups: [EggGroup; 2],
}

/// The compatibility score of a Day Care pair, with the values of
/// `include/constants/daycare.h:5-8`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CompatibilityScore {
    /// `PARENTS_INCOMPATIBLE`.
    Incompatible = 0,
    /// `PARENTS_LOW_COMPATIBILITY`.
    Low = 20,
    /// `PARENTS_MED_COMPATIBILITY`.
    Medium = 50,
    /// `PARENTS_MAX_COMPATIBILITY`.
    Maximum = 70,
}

impl CompatibilityScore {
    /// Returns the numeric score upstream's scripts and egg production compare.
    #[must_use]
    pub const fn value(self) -> u8 {
        self as u8
    }
}

/// Reports whether any egg group of `a` equals any egg group of `b`, as
/// upstream's `EggGroupsOverlap` (`src/daycare.c:997-1013`) compares both
/// slots of each side.
#[must_use]
pub fn egg_groups_overlap(a: [EggGroup; 2], b: [EggGroup; 2]) -> bool {
    a.iter().any(|group| b.contains(group))
}

/// Scores a Day Care pair, as upstream's `GetDaycareCompatibilityScore` does.
///
/// Returns the pair's [`CompatibilityScore`]. The checks run in upstream's
/// order. A first egg group of [`EggGroup::NoEggsDiscovered`] on either
/// parent, or on both a first group of [`EggGroup::Ditto`], is incompatible.
/// Exactly one Ditto scores low for equal trainer ids and medium otherwise,
/// whatever the genders. Without a Ditto, equal genders, a genderless parent
/// or no overlapping egg group is incompatible. The rest score by species and
/// trainer: same species is medium or maximum, different species is low or
/// medium, the lower value being for equal trainer ids on different species
/// and the higher for different ids on the same species. Draws no random
/// number.
///
/// The unbreedable and Ditto checks read egg-group slot zero only; the overlap
/// check reads both slots.
#[must_use]
pub fn compatibility_score(a: &DaycareParent, b: &DaycareParent) -> CompatibilityScore {
    if a.egg_groups[0] == EggGroup::NoEggsDiscovered
        || b.egg_groups[0] == EggGroup::NoEggsDiscovered
    {
        return CompatibilityScore::Incompatible;
    }

    let a_ditto = a.egg_groups[0] == EggGroup::Ditto;
    let b_ditto = b.egg_groups[0] == EggGroup::Ditto;
    if a_ditto && b_ditto {
        return CompatibilityScore::Incompatible;
    }

    let same_trainer = a.trainer_id == b.trainer_id;
    if a_ditto || b_ditto {
        return if same_trainer {
            CompatibilityScore::Low
        } else {
            CompatibilityScore::Medium
        };
    }

    if a.gender == b.gender
        || a.gender == Gender::Genderless
        || b.gender == Gender::Genderless
        || !egg_groups_overlap(a.egg_groups, b.egg_groups)
    {
        return CompatibilityScore::Incompatible;
    }

    match (a.species == b.species, same_trainer) {
        (true, true) | (false, false) => CompatibilityScore::Medium,
        (true, false) => CompatibilityScore::Maximum,
        (false, true) => CompatibilityScore::Low,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPECIES_A: SpeciesId = SpeciesId(1);
    const SPECIES_B: SpeciesId = SpeciesId(2);

    fn parent(
        species: SpeciesId,
        trainer_id: u32,
        gender: Gender,
        egg_groups: [EggGroup; 2],
    ) -> DaycareParent {
        DaycareParent {
            species,
            trainer_id,
            gender,
            egg_groups,
        }
    }

    fn field(species: SpeciesId, trainer_id: u32, gender: Gender) -> DaycareParent {
        parent(
            species,
            trainer_id,
            gender,
            [EggGroup::Field, EggGroup::Field],
        )
    }

    fn ditto(trainer_id: u32, gender: Gender) -> DaycareParent {
        parent(
            SpeciesId(132),
            trainer_id,
            gender,
            [EggGroup::Ditto, EggGroup::Ditto],
        )
    }

    fn unbreedable(gender: Gender) -> DaycareParent {
        parent(
            SpeciesId(3),
            7,
            gender,
            [EggGroup::NoEggsDiscovered, EggGroup::NoEggsDiscovered],
        )
    }

    #[test]
    fn scores_carry_upstream_values() {
        assert_eq!(CompatibilityScore::Incompatible.value(), 0);
        assert_eq!(CompatibilityScore::Low.value(), 20);
        assert_eq!(CompatibilityScore::Medium.value(), 50);
        assert_eq!(CompatibilityScore::Maximum.value(), 70);
    }

    #[test]
    fn ordinary_pairs_score_by_species_and_trainer() {
        let score = |species_b, trainer_b| {
            compatibility_score(
                &field(SPECIES_A, 1, Gender::Male),
                &field(species_b, trainer_b, Gender::Female),
            )
        };
        assert_eq!(score(SPECIES_A, 1), CompatibilityScore::Medium);
        assert_eq!(score(SPECIES_A, 2), CompatibilityScore::Maximum);
        assert_eq!(score(SPECIES_B, 1), CompatibilityScore::Low);
        assert_eq!(score(SPECIES_B, 2), CompatibilityScore::Medium);
    }

    #[test]
    fn either_first_group_no_eggs_is_incompatible() {
        let partner = field(SPECIES_A, 1, Gender::Female);
        assert_eq!(
            compatibility_score(&unbreedable(Gender::Male), &partner),
            CompatibilityScore::Incompatible
        );
        assert_eq!(
            compatibility_score(&partner, &unbreedable(Gender::Male)),
            CompatibilityScore::Incompatible
        );
    }

    #[test]
    fn no_eggs_beats_ditto() {
        assert_eq!(
            compatibility_score(
                &unbreedable(Gender::Genderless),
                &ditto(7, Gender::Genderless)
            ),
            CompatibilityScore::Incompatible
        );
        assert_eq!(
            compatibility_score(
                &ditto(8, Gender::Genderless),
                &unbreedable(Gender::Genderless)
            ),
            CompatibilityScore::Incompatible
        );
    }

    #[test]
    fn no_eggs_only_counts_in_the_first_slot() {
        let second_slot = parent(
            SPECIES_B,
            1,
            Gender::Female,
            [EggGroup::Field, EggGroup::NoEggsDiscovered],
        );
        assert_eq!(
            compatibility_score(&field(SPECIES_A, 1, Gender::Male), &second_slot),
            CompatibilityScore::Low
        );
    }

    #[test]
    fn two_dittos_are_incompatible_even_with_different_trainers() {
        assert_eq!(
            compatibility_score(&ditto(1, Gender::Genderless), &ditto(2, Gender::Genderless)),
            CompatibilityScore::Incompatible
        );
        assert_eq!(
            compatibility_score(&ditto(1, Gender::Male), &ditto(1, Gender::Female)),
            CompatibilityScore::Incompatible
        );
    }

    #[test]
    fn ditto_only_counts_in_the_first_slot() {
        let second_slot = parent(
            SPECIES_B,
            1,
            Gender::Female,
            [EggGroup::Field, EggGroup::Ditto],
        );
        assert_eq!(
            compatibility_score(&ditto(1, Gender::Genderless), &second_slot),
            CompatibilityScore::Low
        );
        assert_eq!(
            compatibility_score(&field(SPECIES_A, 1, Gender::Female), &second_slot),
            CompatibilityScore::Incompatible
        );
    }

    #[test]
    fn one_ditto_scores_by_trainer_id_whatever_the_partner() {
        for partner_gender in [Gender::Male, Gender::Female, Gender::Genderless] {
            let partner = |trainer| field(SPECIES_A, trainer, partner_gender);
            assert_eq!(
                compatibility_score(&ditto(5, Gender::Genderless), &partner(5)),
                CompatibilityScore::Low
            );
            assert_eq!(
                compatibility_score(&partner(5), &ditto(5, Gender::Genderless)),
                CompatibilityScore::Low
            );
            assert_eq!(
                compatibility_score(&ditto(5, Gender::Genderless), &partner(6)),
                CompatibilityScore::Medium
            );
            assert_eq!(
                compatibility_score(&partner(6), &ditto(5, Gender::Genderless)),
                CompatibilityScore::Medium
            );
        }
    }

    #[test]
    fn ditto_pairs_ignore_egg_group_overlap_and_gender() {
        let partner = parent(
            SPECIES_A,
            1,
            Gender::Male,
            [EggGroup::Dragon, EggGroup::Mineral],
        );
        assert_eq!(
            compatibility_score(&ditto(1, Gender::Male), &partner),
            CompatibilityScore::Low
        );
    }

    #[test]
    fn same_gender_without_ditto_is_incompatible() {
        for gender in [Gender::Male, Gender::Female, Gender::Genderless] {
            assert_eq!(
                compatibility_score(&field(SPECIES_A, 1, gender), &field(SPECIES_B, 2, gender)),
                CompatibilityScore::Incompatible
            );
        }
    }

    #[test]
    fn either_genderless_parent_without_ditto_is_incompatible() {
        for other in [Gender::Male, Gender::Female] {
            assert_eq!(
                compatibility_score(
                    &field(SPECIES_A, 1, Gender::Genderless),
                    &field(SPECIES_B, 2, other)
                ),
                CompatibilityScore::Incompatible
            );
            assert_eq!(
                compatibility_score(
                    &field(SPECIES_A, 1, other),
                    &field(SPECIES_B, 2, Gender::Genderless)
                ),
                CompatibilityScore::Incompatible
            );
        }
    }

    #[test]
    fn disjoint_egg_groups_are_incompatible() {
        let a = parent(
            SPECIES_A,
            1,
            Gender::Male,
            [EggGroup::Field, EggGroup::Fairy],
        );
        let b = parent(
            SPECIES_B,
            2,
            Gender::Female,
            [EggGroup::Bug, EggGroup::Grass],
        );
        assert_eq!(
            compatibility_score(&a, &b),
            CompatibilityScore::Incompatible
        );
    }

    #[test]
    fn overlap_is_found_through_each_slot_pairing() {
        let shared = EggGroup::Water1;
        let others_a = [EggGroup::Monster, EggGroup::Bug];
        let others_b = [EggGroup::Dragon, EggGroup::Mineral];
        for slot_a in 0..2 {
            for slot_b in 0..2 {
                let mut groups_a = others_a;
                let mut groups_b = others_b;
                groups_a[slot_a] = shared;
                groups_b[slot_b] = shared;
                assert!(egg_groups_overlap(groups_a, groups_b), "{slot_a},{slot_b}");
                assert!(egg_groups_overlap(groups_b, groups_a), "{slot_b},{slot_a}");
                assert_eq!(
                    compatibility_score(
                        &parent(SPECIES_A, 1, Gender::Male, groups_a),
                        &parent(SPECIES_B, 1, Gender::Female, groups_b),
                    ),
                    CompatibilityScore::Low,
                    "{slot_a},{slot_b}"
                );
            }
        }
        assert!(!egg_groups_overlap(others_a, others_b));
    }

    #[test]
    fn a_repeated_group_in_both_slots_overlaps() {
        assert!(egg_groups_overlap(
            [EggGroup::Bug, EggGroup::Bug],
            [EggGroup::Fairy, EggGroup::Bug]
        ));
    }

    #[test]
    fn a_difference_in_any_trainer_id_bit_counts() {
        for bit in 0..32 {
            let other = 0x1234_5678_u32 ^ (1 << bit);
            assert_eq!(
                compatibility_score(
                    &field(SPECIES_A, 0x1234_5678, Gender::Male),
                    &field(SPECIES_A, other, Gender::Female),
                ),
                CompatibilityScore::Maximum,
                "bit {bit}"
            );
            assert_eq!(
                compatibility_score(
                    &ditto(0x1234_5678, Gender::Genderless),
                    &field(SPECIES_A, other, Gender::Male),
                ),
                CompatibilityScore::Medium,
                "bit {bit}"
            );
        }
    }

    #[test]
    fn the_decision_is_symmetric_for_ordinary_pairs() {
        let a = field(SPECIES_A, 1, Gender::Male);
        let b = field(SPECIES_B, 2, Gender::Female);
        assert_eq!(compatibility_score(&a, &b), compatibility_score(&b, &a));
    }
}
