//! Generation of the abnormal-weather location.

use crate::rng::RandomSource;

/// First Terra Cave (Groudon) location id (`TERRA_CAVE_LOCATIONS_START`,
/// `include/constants/weather.h:44`).
pub const TERRA_CAVE_LOCATIONS_START: u16 = 1;

/// How many Terra Cave locations there are (`TERRA_CAVE_LOCATIONS`,
/// `include/constants/weather.h:53`).
pub const TERRA_CAVE_LOCATIONS: u16 = 8;

/// First Marine Cave (Kyogre) location id (`MARINE_CAVE_LOCATIONS_START`,
/// `include/constants/weather.h:56`): the id after the last Terra Cave one.
pub const MARINE_CAVE_LOCATIONS_START: u16 = TERRA_CAVE_LOCATIONS_START + TERRA_CAVE_LOCATIONS;

/// How many Marine Cave locations there are (`MARINE_CAVE_LOCATIONS`,
/// `include/constants/weather.h:65`).
pub const MARINE_CAVE_LOCATIONS: u16 = 8;

/// The "no abnormal weather" location id (`ABNORMAL_WEATHER_NONE`,
/// `include/constants/weather.h:68`); generation never returns it.
pub const ABNORMAL_WEATHER_NONE: u16 = 0;

/// The values upstream's `CreateAbnormalWeatherEvent` stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AbnormalWeatherEvent {
    /// Value for `VAR_ABNORMAL_WEATHER_LOCATION`: a Terra Cave id
    /// (`1..=8`) or a Marine Cave id (`9..=16`).
    pub location: u16,
    /// Value for `VAR_ABNORMAL_WEATHER_STEP_COUNTER`, always 0.
    pub step_counter: u16,
}

/// Picks the abnormal-weather location the way upstream's
/// `CreateAbnormalWeatherEvent` (`src/field_specials.c:3443-3466`) does.
///
/// One draw is taken before either flag is read. A defeated Kyogre selects a
/// Terra Cave location from it, so Kyogre wins when both flags are set;
/// otherwise a defeated Groudon selects a Marine Cave location from it. With
/// neither defeated the first draw's low bit picks the family (even Terra, odd
/// Marine) and a second, fresh draw picks the location, so exactly two draws
/// are consumed.
///
/// Not modelled: reading the flags, writing the two variables, and the script
/// that calls the special.
pub fn create_abnormal_weather_event(
    kyogre_defeated: bool,
    groudon_defeated: bool,
    rng: &mut impl RandomSource,
) -> AbnormalWeatherEvent {
    let first = rng.next_u16();
    let location = if kyogre_defeated {
        terra_cave_location(first)
    } else if groudon_defeated {
        marine_cave_location(first)
    } else if first & 1 == 0 {
        terra_cave_location(rng.next_u16())
    } else {
        marine_cave_location(rng.next_u16())
    };
    AbnormalWeatherEvent {
        location,
        step_counter: 0,
    }
}

const fn terra_cave_location(draw: u16) -> u16 {
    draw % TERRA_CAVE_LOCATIONS + TERRA_CAVE_LOCATIONS_START
}

const fn marine_cave_location(draw: u16) -> u16 {
    draw % MARINE_CAVE_LOCATIONS + MARINE_CAVE_LOCATIONS_START
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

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
            let draw = *self
                .draws
                .get(self.taken)
                .expect("generation drew more than the script allows");
            self.taken += 1;
            draw
        }
    }

    fn run(kyogre: bool, groudon: bool, draws: &[u16]) -> (AbnormalWeatherEvent, usize) {
        let mut rng = Scripted::new(draws);
        let event = create_abnormal_weather_event(kyogre, groudon, &mut rng);
        (event, rng.taken)
    }

    #[test]
    fn header_constants_match_upstream() {
        assert_eq!(ABNORMAL_WEATHER_NONE, 0);
        assert_eq!(TERRA_CAVE_LOCATIONS_START, 1);
        assert_eq!(TERRA_CAVE_LOCATIONS, 8);
        assert_eq!(MARINE_CAVE_LOCATIONS_START, 9);
        assert_eq!(MARINE_CAVE_LOCATIONS, 8);
        assert_eq!(TERRA_CAVE_LOCATIONS + MARINE_CAVE_LOCATIONS, 16);
    }

    #[test]
    fn both_flags_set_takes_kyogres_branch_with_one_draw() {
        let (event, taken) = run(true, true, &[7]);
        assert_eq!(event.location, 8);
        assert_eq!(taken, 1);
    }

    #[test]
    fn kyogre_only_selects_a_terra_cave_location_from_the_first_draw() {
        for draw in 0..=u16::MAX {
            let (event, taken) = run(true, false, &[draw]);
            assert_eq!(event.location, 1 + draw % 8);
            assert_eq!(taken, 1);
        }
    }

    #[test]
    fn groudon_only_selects_a_marine_cave_location_from_the_first_draw() {
        let (event, taken) = run(false, true, &[7]);
        assert_eq!(event.location, 16);
        assert_eq!(taken, 1);
        for draw in 0..=u16::MAX {
            let (event, taken) = run(false, true, &[draw]);
            assert_eq!(event.location, 9 + draw % 8);
            assert_eq!(taken, 1);
        }
    }

    #[test]
    fn neither_defeated_uses_the_second_draw_for_the_location() {
        let (event, taken) = run(false, false, &[0, 7]);
        assert_eq!(event.location, 8);
        assert_eq!(taken, 2);
        let (event, taken) = run(false, false, &[1, 0]);
        assert_eq!(event.location, 9);
        assert_eq!(taken, 2);
    }

    #[test]
    fn the_first_draw_only_picks_the_family() {
        assert_eq!(run(false, false, &[2, 3]).0.location, 4);
        assert_eq!(run(false, false, &[3, 3]).0.location, 12);
        assert_eq!(run(false, false, &[0xFFFE, 3]).0.location, 4);
        assert_eq!(run(false, false, &[0xFFFF, 3]).0.location, 12);
    }

    #[test]
    fn a_second_draw_of_65535_selects_the_last_location_of_either_family() {
        assert_eq!(run(false, false, &[0, 65535]).0.location, 8);
        assert_eq!(run(false, false, &[1, 65535]).0.location, 16);
    }

    #[test]
    fn every_result_resets_the_step_counter() {
        for (kyogre, groudon, draws) in [
            (true, true, &[5][..]),
            (true, false, &[5][..]),
            (false, true, &[5][..]),
            (false, false, &[0, 5][..]),
            (false, false, &[1, 5][..]),
        ] {
            assert_eq!(run(kyogre, groudon, draws).0.step_counter, 0);
        }
    }

    #[test]
    fn locations_stay_within_the_two_families() {
        for draw in 0..=u16::MAX {
            for (kyogre, groudon) in [(true, false), (false, true)] {
                let (event, _) = run(kyogre, groudon, &[draw]);
                assert_ne!(event.location, ABNORMAL_WEATHER_NONE);
                assert!((1..=16).contains(&event.location));
            }
        }
    }

    #[test]
    fn the_stream_advances_by_exactly_the_draws_taken() {
        for (kyogre, groudon, advanced) in [
            (true, true, 1),
            (true, false, 1),
            (false, true, 1),
            (false, false, 2),
        ] {
            let mut used = Rng::new(0x1234_5678);
            let mut reference = Rng::new(0x1234_5678);
            create_abnormal_weather_event(kyogre, groudon, &mut used);
            for _ in 0..advanced {
                reference.next_u16();
            }
            assert_eq!(used.next_u16(), reference.next_u16());
        }
    }
}
