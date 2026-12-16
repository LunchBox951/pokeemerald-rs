//! Nature-to-Pokéblock feeding animation settings.
//!
//! Transcribes `sNatureToMonPokeblockAnim` (`src/pokeblock_feed.c:144-171`):
//! for each nature, a start offset into the feeding scene's per-stage motion
//! data and the base affine-animation id of the Pokémon sprite. The offsets
//! resolve the `ANIM_*` macros (`src/pokeblock_feed.c:62-86`) and the ids the
//! `AFFINE_*` enum (`src/pokeblock_feed.c:43-54`).
//!
//! The first value is an offset into a multi-stage motion table, not a nature
//! index, so the offsets run from 0 to 53 and are not the ids 0 to 24.
//! The affine id is the unflipped base: the scene adds
//! [`NUM_MON_AFFINES`] to it when the sprite is flipped
//! (`src/pokeblock_feed.c:1040-1045`), and this table never stores that sum.
//! The motion-stage rows, the affine command programs, feeding execution and
//! the flip decision are not modelled here.
//!
//! Natures are addressed by their Gen III numeric discriminant, as in
//! [`crate::pokeblock_flavors`]; callers pass `Nature::id()`.

use crate::error::AssetError;
use crate::pokeblock_flavors::NATURE_COUNT;

/// Base affine id 0, which upstream's unflipped table maps to `sAffineAnim_Mon_None`;
/// a nature with this id starts no affine animation.
pub const AFFINE_NONE: u8 = 0;
/// Base affine id 1, which upstream's unflipped table maps to `sAffineAnim_Mon_TurnUp`
/// (`src/pokeblock_feed.c:405-415`).
pub const AFFINE_TURN_UP: u8 = 1;
/// Base affine id 2, which upstream's unflipped table maps to `sAffineAnim_Mon_TurnUpAndDown`
/// (`src/pokeblock_feed.c:405-415`).
pub const AFFINE_TURN_UP_AND_DOWN: u8 = 2;
/// Base affine id 3, which upstream's unflipped table maps to `sAffineAnim_Mon_TurnDown`
/// (`src/pokeblock_feed.c:405-415`).
pub const AFFINE_TURN_DOWN: u8 = 3;
/// Base affine id 4, which upstream's unflipped table maps to `sAffineAnim_Mon_TurnDownSlow`
/// (`src/pokeblock_feed.c:405-415`).
pub const AFFINE_TURN_DOWN_SLOW: u8 = 4;
/// Base affine id 5, which upstream's unflipped table maps to `sAffineAnim_Mon_TurnDownSlight`
/// (`src/pokeblock_feed.c:405-415`).
pub const AFFINE_TURN_DOWN_SLIGHT: u8 = 5;
/// Base affine id 6, which upstream's unflipped table maps to `sAffineAnim_Mon_TurnUpHigh`
/// (`src/pokeblock_feed.c:405-415`).
pub const AFFINE_TURN_UP_HIGH: u8 = 6;

/// `NUM_MON_AFFINES`: the offset the scene adds to an affine id to select the
/// flipped variant (`src/pokeblock_feed.c:54`, `:1040-1045`). Stored ids are
/// always below it.
pub const NUM_MON_AFFINES: u8 = 10;

/// One nature's row of `sNatureToMonPokeblockAnim`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NatureFeedAnim {
    /// Offset of the nature's first stage in the feeding motion data
    /// (`ANIM_*`); not a nature index.
    pub motion_offset: u8,
    /// Base (unflipped) affine-animation id (`AFFINE_*`).
    pub affine_id: u8,
}

const fn row(motion_offset: u8, affine_id: u8) -> NatureFeedAnim {
    NatureFeedAnim {
        motion_offset,
        affine_id,
    }
}

/// `sNatureToMonPokeblockAnim`, indexed by numeric nature id.
const TABLE: [NatureFeedAnim; NATURE_COUNT] = [
    row(0, AFFINE_NONE),              // Hardy
    row(3, AFFINE_NONE),              // Lonely
    row(4, AFFINE_TURN_UP),           // Brave
    row(5, AFFINE_NONE),              // Adamant
    row(10, AFFINE_NONE),             // Naughty
    row(13, AFFINE_NONE),             // Bold
    row(15, AFFINE_NONE),             // Docile
    row(16, AFFINE_TURN_UP_AND_DOWN), // Relaxed
    row(18, AFFINE_NONE),             // Impish
    row(19, AFFINE_NONE),             // Lax
    row(20, AFFINE_NONE),             // Timid
    row(25, AFFINE_NONE),             // Hasty
    row(27, AFFINE_TURN_DOWN),        // Serious
    row(28, AFFINE_NONE),             // Jolly
    row(29, AFFINE_NONE),             // Naive
    row(33, AFFINE_TURN_DOWN_SLOW),   // Modest
    row(36, AFFINE_NONE),             // Mild
    row(37, AFFINE_NONE),             // Quiet
    row(39, AFFINE_NONE),             // Bashful
    row(42, AFFINE_NONE),             // Rash
    row(45, AFFINE_NONE),             // Calm
    row(46, AFFINE_TURN_DOWN_SLIGHT), // Gentle
    row(47, AFFINE_TURN_UP_HIGH),     // Sassy
    row(48, AFFINE_NONE),             // Careful
    row(53, AFFINE_NONE),             // Quirky
];

/// Returns the feeding animation settings of `nature`.
///
/// # Errors
///
/// Returns [`AssetError::UnknownNature`] if `nature` is not below [`NATURE_COUNT`].
pub fn nature_feed_anim(nature: u8) -> Result<NatureFeedAnim, AssetError> {
    TABLE
        .get(usize::from(nature))
        .copied()
        .ok_or(AssetError::UnknownNature(nature))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Upstream `ANIM_*` chain (`src/pokeblock_feed.c:62-86`): each nature's
    /// offset is the previous nature's offset plus this delta, starting at
    /// `ANIM_HARDY` = 0. Entry `n` is the delta from nature `n - 1` to `n`.
    const ANIM_DELTAS: [u8; NATURE_COUNT] = [
        0, 3, 1, 1, 5, 3, 2, 1, 2, 1, 1, 5, 2, 1, 1, 4, 3, 1, 2, 3, 3, 1, 1, 1, 5,
    ];

    /// Affine ids named by upstream's enum order (`src/pokeblock_feed.c:43-54`).
    const AFFINE_ENUM: [(&str, u8); 7] = [
        ("AFFINE_NONE", AFFINE_NONE),
        ("AFFINE_TURN_UP", AFFINE_TURN_UP),
        ("AFFINE_TURN_UP_AND_DOWN", AFFINE_TURN_UP_AND_DOWN),
        ("AFFINE_TURN_DOWN", AFFINE_TURN_DOWN),
        ("AFFINE_TURN_DOWN_SLOW", AFFINE_TURN_DOWN_SLOW),
        ("AFFINE_TURN_DOWN_SLIGHT", AFFINE_TURN_DOWN_SLIGHT),
        ("AFFINE_TURN_UP_HIGH", AFFINE_TURN_UP_HIGH),
    ];

    /// `(motion offset, affine id)` for nature ids 0 to 24, resolved by hand
    /// from `src/pokeblock_feed.c:62-86` and `:144-171`.
    const EXPECTED: [(u8, u8); NATURE_COUNT] = [
        (0, 0),
        (3, 0),
        (4, 1),
        (5, 0),
        (10, 0),
        (13, 0),
        (15, 0),
        (16, 2),
        (18, 0),
        (19, 0),
        (20, 0),
        (25, 0),
        (27, 3),
        (28, 0),
        (29, 0),
        (33, 4),
        (36, 0),
        (37, 0),
        (39, 0),
        (42, 0),
        (45, 0),
        (46, 5),
        (47, 6),
        (48, 0),
        (53, 0),
    ];

    #[test]
    fn every_nature_matches_the_upstream_pairs() {
        for (nature, (offset, affine)) in (0_u8..).zip(EXPECTED) {
            assert_eq!(
                nature_feed_anim(nature),
                Ok(NatureFeedAnim {
                    motion_offset: offset,
                    affine_id: affine,
                }),
                "nature {nature}"
            );
        }
    }

    #[test]
    fn motion_offsets_follow_the_anim_macro_chain() {
        let mut offset = 0_u8;
        for (nature, delta) in (0_u8..).zip(ANIM_DELTAS) {
            offset += delta;
            assert_eq!(
                nature_feed_anim(nature).unwrap().motion_offset,
                offset,
                "nature {nature}"
            );
        }
        assert_eq!(offset, 53);
    }

    #[test]
    fn affine_ids_follow_the_enum_order() {
        for (expected, (name, id)) in (0_u8..).zip(AFFINE_ENUM) {
            assert_eq!(id, expected, "{name}");
        }
        let used: Vec<u8> = (0..NATURE_COUNT)
            .map(|n| {
                nature_feed_anim(u8::try_from(n).unwrap())
                    .unwrap()
                    .affine_id
            })
            .filter(|id| *id != AFFINE_NONE)
            .collect();
        assert_eq!(used, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn stored_affine_ids_are_unflipped_bases() {
        assert_eq!(NUM_MON_AFFINES, 10);
        for nature in 0..NATURE_COUNT {
            let anim = nature_feed_anim(u8::try_from(nature).unwrap()).unwrap();
            assert!(anim.affine_id < NUM_MON_AFFINES, "nature {nature}");
        }
    }

    #[test]
    fn invalid_natures_are_rejected() {
        for bad in [25_u8, 26, 100, 255] {
            assert_eq!(nature_feed_anim(bad), Err(AssetError::UnknownNature(bad)));
        }
    }
}
