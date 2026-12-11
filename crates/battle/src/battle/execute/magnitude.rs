//! Magnitude (`BattleScript_EffectMagnitude`,
//! `data/battle_scripts_1.s:1683`-`:1692`) with `Cmd_magnitudedamagecalculation`
//! (`src/battle_script_commands.c:8670`-`:8721`).
//!
//! One draw, taken modulo 100 before the accuracy roll, picks the magnitude
//! level and with it the base power. The hit then follows the hit-all
//! script's ordering (`data/battle_scripts_1.s:1839`-`:1879`): accuracy,
//! critical, damage, variance, with no trailing effect-chance step. A target
//! that avoids the hit, or is immune, still sees the level announced first.
//!
//! The underground state of Dig and every extra target are not modelled; Dig
//! stays refused at admission.

use assets::{MoveEffect, MoveId};

use crate::damage::BattleRng;
use crate::dex::Dex;
use crate::error::BattleError;
use crate::hit::{accuracy_roll, classify_accuracy_failure, damage_core_with_power, HitResolution};
use crate::move_gate::ensure_resolvable_effect;
use crate::secondary::SecondaryApplication;

use super::{Battle, BattleEvent};

/// Whether `effect` uses [`Battle::execute_magnitude_move`].
pub(super) fn is_magnitude_effect(effect: MoveEffect) -> bool {
    effect == MoveEffect::MAGNITUDE
}

/// Validates move lookup, the Magnitude effect and combat type; consumes no
/// RNG.
pub(super) fn ensure_resolvable(dex: &Dex, move_id: MoveId) -> Result<(), BattleError> {
    ensure_resolvable_effect(dex, move_id, is_magnitude_effect)
}

/// The draw modulus: the draw is zero-based, unlike the accuracy roll.
const DRAW_MODULUS: u16 = 100;

/// One band of the draw: the draws below `end` (and at or above the previous
/// band's `end`) give `level` and `power`.
struct Band {
    end: u16,
    level: u8,
    power: u32,
}

/// The seven bands, in ascending order of their exclusive upper bound.
const BANDS: [Band; 7] = [
    Band {
        end: 5,
        level: 4,
        power: 10,
    },
    Band {
        end: 15,
        level: 5,
        power: 30,
    },
    Band {
        end: 35,
        level: 6,
        power: 50,
    },
    Band {
        end: 65,
        level: 7,
        power: 70,
    },
    Band {
        end: 85,
        level: 8,
        power: 90,
    },
    Band {
        end: 95,
        level: 9,
        power: 110,
    },
    Band {
        end: DRAW_MODULUS,
        level: 10,
        power: 150,
    },
];

/// The magnitude level and base power a raw draw selects.
fn magnitude_band(draw: u16) -> (u8, u32) {
    let value = draw % DRAW_MODULUS;
    let band = BANDS
        .iter()
        .find(|band| value < band.end)
        .expect("the last band ends at the modulus");
    (band.level, band.power)
}

impl Battle {
    /// Runs the Magnitude script after the shared canceller and PP steps:
    /// the level draw and its event, then accuracy, critical and variance
    /// draws as the hit-all script orders them, and no effect-chance draw.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::UnknownMove`] or
    /// [`BattleError::UnsupportedMoveType`] for a move outside the table.
    pub(super) fn execute_magnitude_move(
        &mut self,
        attacker_is_player: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let (level, power) = magnitude_band(rng.next_u16());
        events.push(BattleEvent::MagnitudeSelected {
            by_player: attacker_is_player,
            move_id,
            level,
        });
        let outcome = {
            let (attacker, defender) = self.battlers(attacker_is_player);
            if accuracy_roll(&self.dex, move_id, attacker, defender, rng)? {
                damage_core_with_power(
                    &self.dex,
                    move_id,
                    power,
                    attacker,
                    defender,
                    self.is_first_battle(),
                    rng,
                )?
            } else {
                classify_accuracy_failure(&self.dex, move_id, defender)?
            }
        };
        let resolution = HitResolution {
            outcome,
            secondary_effect: SecondaryApplication::None,
        };
        self.apply_hit_resolution(attacker_is_player, move_id, resolution, rng, events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every draw of 0 through 99 with the band it must select: the lower
    /// and upper edge of each band, so both sides of each threshold.
    const EDGES: [(u16, u8, u32); 14] = [
        (0, 4, 10),
        (4, 4, 10),
        (5, 5, 30),
        (14, 5, 30),
        (15, 6, 50),
        (34, 6, 50),
        (35, 7, 70),
        (64, 7, 70),
        (65, 8, 90),
        (84, 8, 90),
        (85, 9, 110),
        (94, 9, 110),
        (95, 10, 150),
        (99, 10, 150),
    ];

    #[test]
    fn both_sides_of_every_threshold_select_their_band() {
        for (draw, level, power) in EDGES {
            assert_eq!(magnitude_band(draw), (level, power), "draw {draw}");
        }
    }

    #[test]
    fn each_draw_belongs_to_exactly_the_band_whose_edges_bound_it() {
        for draw in 0..100 {
            let expected = EDGES
                .iter()
                .rev()
                .find(|(edge, _, _)| *edge <= draw)
                .map(|(_, level, power)| (*level, *power))
                .unwrap();
            assert_eq!(magnitude_band(draw), expected, "draw {draw}");
        }
    }

    #[test]
    fn the_draw_is_reduced_modulo_100_not_offset_like_accuracy() {
        assert_eq!(magnitude_band(100), (4, 10));
        assert_eq!(magnitude_band(104), (4, 10));
        assert_eq!(magnitude_band(105), (5, 30));
        assert_eq!(magnitude_band(199), (10, 150));
        assert_eq!(magnitude_band(65_535), (7, 70));
    }

    #[test]
    fn only_the_magnitude_effect_is_admitted() {
        let dex = Dex::new();
        assert_eq!(ensure_resolvable(&dex, MoveId::MAGNITUDE), Ok(()));
        for refused in [MoveId::EARTHQUAKE, MoveId::DIG, MoveId::TACKLE] {
            assert!(ensure_resolvable(&dex, refused).is_err(), "{refused:?}");
        }
    }
}
