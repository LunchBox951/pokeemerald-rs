//! The Battle Dome's battle-style point thresholds.
//!
//! Source: `src/battle_dome.c` `sBattleStyleThresholds` (`:528-564`), with the
//! point-category and style IDs of `include/constants/battle_dome.h`
//! (`:109-160`). The table has [`DOME_STORED_STYLE_COUNT`] rows of
//! [`DOME_POINT_CATEGORY_COUNT`] thresholds. Upstream writes most cells
//! implicitly as zero, and here every row keeps all of its cells.
//!
//! Upstream's consumer (`:4492-4509`) walks the rows in ascending ID order and
//! stops at the first row whose nonzero thresholds are all met by the party's
//! category totals. A zero cell places no requirement, so the all-zero
//! [`DomeStyle::Balanced`] row matches any party that no earlier row matched.
//! Rows after it cannot be reached, and upstream marks two earlier rows as
//! unobtainable. The rows are stored as upstream has them, so
//! [`DomeStyle::Regal`], [`DomeStyle::EnfeebleHigh`],
//! [`DomeStyle::DefOverAtk`] and [`DomeStyle::PopularStrong`] are shadowed by
//! an earlier row with weaker or equal thresholds, and
//! [`DomeStyle::Unused1`] to [`DomeStyle::Unused3`] by the zero row at
//! [`DomeStyle::Balanced`]. Nothing here repairs or reorders them.
//!
//! The header also declares a 32nd ID, `UNUSED4`, which has no stored row, so
//! it is not a [`DomeStyle`].
//!
//! Only the data is modelled here. The per-move point table
//! (`sBattleStyleMovePoints`), the party scoring, the style selection and the
//! info-card text are not.

/// A Battle Dome move-point category. The values are the upstream
/// `MOVE_POINTS_*` indexes and the column order of every threshold row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DomePointCategory {
    /// `MOVE_POINTS_COMBO`.
    Combo = 0,
    /// `MOVE_POINTS_STAT_RAISE`.
    StatRaise = 1,
    /// `MOVE_POINTS_STAT_LOWER`.
    StatLower = 2,
    /// `MOVE_POINTS_RARE`.
    Rare = 3,
    /// `MOVE_POINTS_HEAL`.
    Heal = 4,
    /// `MOVE_POINTS_RISKY`.
    Risky = 5,
    /// `MOVE_POINTS_STATUS`.
    Status = 6,
    /// `MOVE_POINTS_DMG`.
    Damage = 7,
    /// `MOVE_POINTS_DEF`.
    Defense = 8,
    /// `MOVE_POINTS_ACCURATE`.
    Accurate = 9,
    /// `MOVE_POINTS_POWERFUL`.
    Powerful = 10,
    /// `MOVE_POINTS_POPULAR`.
    Popular = 11,
    /// `MOVE_POINTS_LUCK`.
    Luck = 12,
    /// `MOVE_POINTS_STRONG`.
    Strong = 13,
    /// `MOVE_POINTS_LOW_PP`.
    LowPp = 14,
    /// `MOVE_POINTS_EFFECT`.
    Effect = 15,
}

/// Number of point categories, and the length of every threshold row
/// (`NUM_MOVE_POINT_TYPES`).
pub const DOME_POINT_CATEGORY_COUNT: usize = 16;

/// Number of rows `sBattleStyleThresholds` stores: one fewer than the
/// declared style count, because `UNUSED4` has no row.
pub const DOME_STORED_STYLE_COUNT: usize = 31;

impl DomePointCategory {
    /// Every category in ascending ID order, which is the column order of a
    /// threshold row.
    pub const ALL: [DomePointCategory; DOME_POINT_CATEGORY_COUNT] = [
        Self::Combo,
        Self::StatRaise,
        Self::StatLower,
        Self::Rare,
        Self::Heal,
        Self::Risky,
        Self::Status,
        Self::Damage,
        Self::Defense,
        Self::Accurate,
        Self::Powerful,
        Self::Popular,
        Self::Luck,
        Self::Strong,
        Self::LowPp,
        Self::Effect,
    ];

    /// Returns the upstream `MOVE_POINTS_*` ID.
    #[must_use]
    pub const fn id(self) -> u8 {
        self as u8
    }

    /// Decodes an upstream category ID, or `None` for a value outside `0..=15`.
    #[must_use]
    pub const fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Combo),
            1 => Some(Self::StatRaise),
            2 => Some(Self::StatLower),
            3 => Some(Self::Rare),
            4 => Some(Self::Heal),
            5 => Some(Self::Risky),
            6 => Some(Self::Status),
            7 => Some(Self::Damage),
            8 => Some(Self::Defense),
            9 => Some(Self::Accurate),
            10 => Some(Self::Powerful),
            11 => Some(Self::Popular),
            12 => Some(Self::Luck),
            13 => Some(Self::Strong),
            14 => Some(Self::LowPp),
            15 => Some(Self::Effect),
            _ => None,
        }
    }
}

/// A Battle Dome battle style that has a threshold row. The values are the
/// upstream `DOME_BATTLE_STYLE_*` IDs, which are also the row indexes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DomeStyle {
    /// `DOME_BATTLE_STYLE_RISKY`.
    Risky = 0,
    /// `DOME_BATTLE_STYLE_STALL`.
    Stall = 1,
    /// `DOME_BATTLE_STYLE_VARIED`.
    Varied = 2,
    /// `DOME_BATTLE_STYLE_COMBO_HIGH`.
    ComboHigh = 3,
    /// `DOME_BATTLE_STYLE_RARE_MOVES`.
    RareMoves = 4,
    /// `DOME_BATTLE_STYLE_RARE_MOVE`.
    RareMove = 5,
    /// `DOME_BATTLE_STYLE_HP`.
    Hp = 6,
    /// `DOME_BATTLE_STYLE_STORE_POWER`.
    StorePower = 7,
    /// `DOME_BATTLE_STYLE_ENFEEBLE_LOW`.
    EnfeebleLow = 8,
    /// `DOME_BATTLE_STYLE_LUCK`.
    Luck = 9,
    /// `DOME_BATTLE_STYLE_REGAL`. Shadowed by [`DomeStyle::StorePower`].
    Regal = 10,
    /// `DOME_BATTLE_STYLE_LOW_PP`.
    LowPp = 11,
    /// `DOME_BATTLE_STYLE_STATUS_ATK`.
    StatusAtk = 12,
    /// `DOME_BATTLE_STYLE_ENDURE`.
    Endure = 13,
    /// `DOME_BATTLE_STYLE_STATUS`.
    Status = 14,
    /// `DOME_BATTLE_STYLE_STRAIGHTFORWARD`.
    Straightforward = 15,
    /// `DOME_BATTLE_STYLE_AGGRESSIVE`.
    Aggressive = 16,
    /// `DOME_BATTLE_STYLE_DEF`.
    Defense = 17,
    /// `DOME_BATTLE_STYLE_ENFEEBLE_HIGH`. Shadowed by
    /// [`DomeStyle::EnfeebleLow`].
    EnfeebleHigh = 18,
    /// `DOME_BATTLE_STYLE_POPULAR_POWER`.
    PopularPower = 19,
    /// `DOME_BATTLE_STYLE_COMBO_LOW`.
    ComboLow = 20,
    /// `DOME_BATTLE_STYLE_ACCURATE`.
    Accurate = 21,
    /// `DOME_BATTLE_STYLE_POWERFUL`.
    Powerful = 22,
    /// `DOME_BATTLE_STYLE_ATK_OVER_DEF`.
    AtkOverDef = 23,
    /// `DOME_BATTLE_STYLE_DEF_OVER_ATK`. Shadowed by [`DomeStyle::Defense`].
    DefOverAtk = 24,
    /// `DOME_BATTLE_STYLE_POPULAR_STRONG`. Shadowed by
    /// [`DomeStyle::Aggressive`].
    PopularStrong = 25,
    /// `DOME_BATTLE_STYLE_EFFECTS`.
    Effects = 26,
    /// `DOME_BATTLE_STYLE_BALANCED`: the all-zero row that ends the walk.
    Balanced = 27,
    /// `DOME_BATTLE_STYLE_UNUSED1`: all zero, after [`DomeStyle::Balanced`].
    Unused1 = 28,
    /// `DOME_BATTLE_STYLE_UNUSED2`: all zero, after [`DomeStyle::Balanced`].
    Unused2 = 29,
    /// `DOME_BATTLE_STYLE_UNUSED3`: all zero, after [`DomeStyle::Balanced`].
    Unused3 = 30,
}

impl DomeStyle {
    /// Every stored style in row order, which is the order upstream tests
    /// them.
    pub const STORED: [DomeStyle; DOME_STORED_STYLE_COUNT] = [
        Self::Risky,
        Self::Stall,
        Self::Varied,
        Self::ComboHigh,
        Self::RareMoves,
        Self::RareMove,
        Self::Hp,
        Self::StorePower,
        Self::EnfeebleLow,
        Self::Luck,
        Self::Regal,
        Self::LowPp,
        Self::StatusAtk,
        Self::Endure,
        Self::Status,
        Self::Straightforward,
        Self::Aggressive,
        Self::Defense,
        Self::EnfeebleHigh,
        Self::PopularPower,
        Self::ComboLow,
        Self::Accurate,
        Self::Powerful,
        Self::AtkOverDef,
        Self::DefOverAtk,
        Self::PopularStrong,
        Self::Effects,
        Self::Balanced,
        Self::Unused1,
        Self::Unused2,
        Self::Unused3,
    ];

    /// Returns the upstream `DOME_BATTLE_STYLE_*` ID.
    #[must_use]
    pub const fn id(self) -> u8 {
        self as u8
    }

    /// Decodes an upstream style ID, or `None` for a value outside `0..=30`.
    ///
    /// ID 31 (`UNUSED4`) is declared upstream but has no threshold row, so it
    /// is refused.
    #[must_use]
    pub const fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Risky),
            1 => Some(Self::Stall),
            2 => Some(Self::Varied),
            3 => Some(Self::ComboHigh),
            4 => Some(Self::RareMoves),
            5 => Some(Self::RareMove),
            6 => Some(Self::Hp),
            7 => Some(Self::StorePower),
            8 => Some(Self::EnfeebleLow),
            9 => Some(Self::Luck),
            10 => Some(Self::Regal),
            11 => Some(Self::LowPp),
            12 => Some(Self::StatusAtk),
            13 => Some(Self::Endure),
            14 => Some(Self::Status),
            15 => Some(Self::Straightforward),
            16 => Some(Self::Aggressive),
            17 => Some(Self::Defense),
            18 => Some(Self::EnfeebleHigh),
            19 => Some(Self::PopularPower),
            20 => Some(Self::ComboLow),
            21 => Some(Self::Accurate),
            22 => Some(Self::Powerful),
            23 => Some(Self::AtkOverDef),
            24 => Some(Self::DefOverAtk),
            25 => Some(Self::PopularStrong),
            26 => Some(Self::Effects),
            27 => Some(Self::Balanced),
            28 => Some(Self::Unused1),
            29 => Some(Self::Unused2),
            30 => Some(Self::Unused3),
            _ => None,
        }
    }

    /// Returns the style's thresholds, one per [`DomePointCategory`] in
    /// ascending ID order. A zero places no requirement.
    #[must_use]
    pub const fn thresholds(self) -> &'static [u8; DOME_POINT_CATEGORY_COUNT] {
        &THRESHOLDS[self as usize]
    }

    /// Returns the style's threshold for `category`.
    #[must_use]
    pub const fn threshold(self, category: DomePointCategory) -> u8 {
        self.thresholds()[category as usize]
    }
}

/// Expands a sparse requirement list into a full row of zero-filled cells.
const fn row(requirements: &[(DomePointCategory, u8)]) -> [u8; DOME_POINT_CATEGORY_COUNT] {
    let mut cells = [0; DOME_POINT_CATEGORY_COUNT];
    let mut i = 0;
    while i < requirements.len() {
        cells[requirements[i].0 as usize] = requirements[i].1;
        i += 1;
    }
    cells
}

use DomePointCategory as C;

/// `sBattleStyleThresholds`, indexed by [`DomeStyle`] ID.
static THRESHOLDS: [[u8; DOME_POINT_CATEGORY_COUNT]; DOME_STORED_STYLE_COUNT] = [
    row(&[(C::Risky, 1)]),
    row(&[(C::Heal, 2), (C::Status, 1), (C::Defense, 2)]),
    row(&[
        (C::Combo, 1),
        (C::StatRaise, 1),
        (C::StatLower, 1),
        (C::Heal, 1),
        (C::Status, 1),
        (C::Defense, 1),
    ]),
    row(&[(C::Combo, 3)]),
    row(&[(C::Rare, 2)]),
    row(&[(C::Rare, 1)]),
    row(&[(C::Heal, 3)]),
    row(&[(C::StatRaise, 1), (C::Heal, 1)]),
    row(&[(C::StatLower, 1), (C::Status, 1)]),
    row(&[(C::Luck, 2)]),
    row(&[
        (C::StatRaise, 1),
        (C::Heal, 1),
        (C::Defense, 1),
        (C::Popular, 1),
        (C::Strong, 1),
    ]),
    row(&[(C::LowPp, 3)]),
    row(&[(C::StatRaise, 1), (C::Status, 1)]),
    row(&[(C::Heal, 2), (C::Defense, 2)]),
    row(&[(C::Status, 2)]),
    row(&[(C::Accurate, 3), (C::Strong, 3)]),
    row(&[(C::Strong, 4)]),
    row(&[(C::Defense, 3)]),
    row(&[(C::StatLower, 2), (C::Status, 2)]),
    row(&[(C::Powerful, 3), (C::Popular, 3)]),
    row(&[(C::Combo, 2)]),
    row(&[(C::Heal, 1), (C::Accurate, 3)]),
    row(&[(C::Powerful, 4)]),
    row(&[(C::Damage, 7)]),
    row(&[(C::Defense, 4)]),
    row(&[(C::Popular, 2), (C::Strong, 4)]),
    row(&[(C::Effect, 4)]),
    row(&[]),
    row(&[]),
    row(&[]),
    row(&[]),
];

#[cfg(test)]
mod tests {
    use super::{DomePointCategory, DomeStyle, DOME_POINT_CATEGORY_COUNT, DOME_STORED_STYLE_COUNT};

    /// The expanded table: row = style ID, column = category ID.
    #[rustfmt::skip]
    const EXPECTED: [[u8; 16]; 31] = [
        [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 2, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0],
        [1, 1, 1, 0, 1, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0],
        [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0],
        [0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 1, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0],
        [0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 3, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 3, 0, 0, 0, 0],
        [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 1, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 4, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4],
        [0; 16],
        [0; 16],
        [0; 16],
        [0; 16],
    ];

    #[test]
    fn category_ids_are_pinned_and_checked() {
        let named = [
            (DomePointCategory::Combo, 0),
            (DomePointCategory::StatRaise, 1),
            (DomePointCategory::StatLower, 2),
            (DomePointCategory::Rare, 3),
            (DomePointCategory::Heal, 4),
            (DomePointCategory::Risky, 5),
            (DomePointCategory::Status, 6),
            (DomePointCategory::Damage, 7),
            (DomePointCategory::Defense, 8),
            (DomePointCategory::Accurate, 9),
            (DomePointCategory::Powerful, 10),
            (DomePointCategory::Popular, 11),
            (DomePointCategory::Luck, 12),
            (DomePointCategory::Strong, 13),
            (DomePointCategory::LowPp, 14),
            (DomePointCategory::Effect, 15),
        ];
        assert_eq!(named.len(), DOME_POINT_CATEGORY_COUNT);
        for (category, id) in named {
            assert_eq!(category.id(), id, "{category:?}");
            assert_eq!(DomePointCategory::from_id(id), Some(category));
        }
        assert_eq!(DomePointCategory::ALL, named.map(|(category, _)| category));
        for id in 16..=u8::MAX {
            assert_eq!(DomePointCategory::from_id(id), None, "{id}");
        }
    }

    #[test]
    fn style_ids_are_pinned_and_checked() {
        let named = [
            (DomeStyle::Risky, 0),
            (DomeStyle::Stall, 1),
            (DomeStyle::Varied, 2),
            (DomeStyle::ComboHigh, 3),
            (DomeStyle::RareMoves, 4),
            (DomeStyle::RareMove, 5),
            (DomeStyle::Hp, 6),
            (DomeStyle::StorePower, 7),
            (DomeStyle::EnfeebleLow, 8),
            (DomeStyle::Luck, 9),
            (DomeStyle::Regal, 10),
            (DomeStyle::LowPp, 11),
            (DomeStyle::StatusAtk, 12),
            (DomeStyle::Endure, 13),
            (DomeStyle::Status, 14),
            (DomeStyle::Straightforward, 15),
            (DomeStyle::Aggressive, 16),
            (DomeStyle::Defense, 17),
            (DomeStyle::EnfeebleHigh, 18),
            (DomeStyle::PopularPower, 19),
            (DomeStyle::ComboLow, 20),
            (DomeStyle::Accurate, 21),
            (DomeStyle::Powerful, 22),
            (DomeStyle::AtkOverDef, 23),
            (DomeStyle::DefOverAtk, 24),
            (DomeStyle::PopularStrong, 25),
            (DomeStyle::Effects, 26),
            (DomeStyle::Balanced, 27),
            (DomeStyle::Unused1, 28),
            (DomeStyle::Unused2, 29),
            (DomeStyle::Unused3, 30),
        ];
        assert_eq!(named.len(), DOME_STORED_STYLE_COUNT);
        for (style, id) in named {
            assert_eq!(style.id(), id, "{style:?}");
            assert_eq!(DomeStyle::from_id(id), Some(style));
        }
        assert_eq!(DomeStyle::STORED, named.map(|(style, _)| style));
    }

    #[test]
    fn id_31_has_no_row_and_is_refused() {
        assert_eq!(DomeStyle::from_id(31), None);
        for id in 31..=u8::MAX {
            assert_eq!(DomeStyle::from_id(id), None, "{id}");
        }
    }

    #[test]
    fn every_cell_matches_upstream() {
        for (style, want) in DomeStyle::STORED.into_iter().zip(EXPECTED) {
            assert_eq!(*style.thresholds(), want, "{style:?}");
            for (category, cell) in DomePointCategory::ALL.into_iter().zip(want) {
                assert_eq!(style.threshold(category), cell, "{style:?} {category:?}");
            }
        }
    }

    #[test]
    fn sparse_requirements_are_pinned_by_name() {
        use DomePointCategory as C;
        let sparse: [(DomeStyle, &[(C, u8)]); 27] = [
            (DomeStyle::Risky, &[(C::Risky, 1)]),
            (
                DomeStyle::Stall,
                &[(C::Heal, 2), (C::Status, 1), (C::Defense, 2)],
            ),
            (
                DomeStyle::Varied,
                &[
                    (C::Combo, 1),
                    (C::StatRaise, 1),
                    (C::StatLower, 1),
                    (C::Heal, 1),
                    (C::Status, 1),
                    (C::Defense, 1),
                ],
            ),
            (DomeStyle::ComboHigh, &[(C::Combo, 3)]),
            (DomeStyle::RareMoves, &[(C::Rare, 2)]),
            (DomeStyle::RareMove, &[(C::Rare, 1)]),
            (DomeStyle::Hp, &[(C::Heal, 3)]),
            (DomeStyle::StorePower, &[(C::StatRaise, 1), (C::Heal, 1)]),
            (DomeStyle::EnfeebleLow, &[(C::StatLower, 1), (C::Status, 1)]),
            (DomeStyle::Luck, &[(C::Luck, 2)]),
            (
                DomeStyle::Regal,
                &[
                    (C::StatRaise, 1),
                    (C::Heal, 1),
                    (C::Defense, 1),
                    (C::Popular, 1),
                    (C::Strong, 1),
                ],
            ),
            (DomeStyle::LowPp, &[(C::LowPp, 3)]),
            (DomeStyle::StatusAtk, &[(C::StatRaise, 1), (C::Status, 1)]),
            (DomeStyle::Endure, &[(C::Heal, 2), (C::Defense, 2)]),
            (DomeStyle::Status, &[(C::Status, 2)]),
            (
                DomeStyle::Straightforward,
                &[(C::Accurate, 3), (C::Strong, 3)],
            ),
            (DomeStyle::Aggressive, &[(C::Strong, 4)]),
            (DomeStyle::Defense, &[(C::Defense, 3)]),
            (
                DomeStyle::EnfeebleHigh,
                &[(C::StatLower, 2), (C::Status, 2)],
            ),
            (
                DomeStyle::PopularPower,
                &[(C::Powerful, 3), (C::Popular, 3)],
            ),
            (DomeStyle::ComboLow, &[(C::Combo, 2)]),
            (DomeStyle::Accurate, &[(C::Heal, 1), (C::Accurate, 3)]),
            (DomeStyle::Powerful, &[(C::Powerful, 4)]),
            (DomeStyle::AtkOverDef, &[(C::Damage, 7)]),
            (DomeStyle::DefOverAtk, &[(C::Defense, 4)]),
            (DomeStyle::PopularStrong, &[(C::Popular, 2), (C::Strong, 4)]),
            (DomeStyle::Effects, &[(C::Effect, 4)]),
        ];
        for (style, requirements) in sparse {
            for category in C::ALL {
                let want = requirements
                    .iter()
                    .find(|(c, _)| *c == category)
                    .map_or(0, |(_, v)| *v);
                assert_eq!(style.threshold(category), want, "{style:?} {category:?}");
            }
        }
    }

    #[test]
    fn balanced_and_the_rows_after_it_are_stored_zero_rows() {
        assert_eq!(DomeStyle::Balanced.id(), 27);
        for style in [
            DomeStyle::Balanced,
            DomeStyle::Unused1,
            DomeStyle::Unused2,
            DomeStyle::Unused3,
        ] {
            assert_eq!(*style.thresholds(), [0; 16], "{style:?}");
        }
        assert_eq!(DomeStyle::STORED[27..].len(), 4);
    }

    #[test]
    fn invalid_categories_are_refused_without_panicking() {
        for style in DomeStyle::STORED {
            for id in 16..=u8::MAX {
                assert_eq!(
                    DomePointCategory::from_id(id).map(|c| style.threshold(c)),
                    None,
                    "{style:?} {id}"
                );
            }
        }
    }

    #[test]
    fn exactly_the_documented_rows_are_shadowed() {
        let mut shadowed = Vec::new();
        for (j, later) in DomeStyle::STORED.iter().enumerate() {
            let witnesses: Vec<u8> = DomeStyle::STORED[..j]
                .iter()
                .filter(|earlier| {
                    earlier
                        .thresholds()
                        .iter()
                        .zip(later.thresholds())
                        .all(|(e, l)| e <= l)
                })
                .map(|earlier| earlier.id())
                .collect();
            if !witnesses.is_empty() {
                shadowed.push((later.id(), witnesses));
            }
        }
        assert_eq!(
            shadowed,
            [
                (10, vec![7]),
                (18, vec![8, 14]),
                (24, vec![17]),
                (25, vec![16]),
                (28, vec![27]),
                (29, vec![27, 28]),
                (30, vec![27, 28, 29]),
            ]
        );
    }
}
