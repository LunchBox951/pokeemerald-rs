//! The individual-size calculation behind the Sootopolis Seedot and Lotad
//! size records (`src/pokemon_size_record.c:21-39`, `:46-88`).

/// The six IVs the size hash reads, as `GetMonData` returns them.
///
/// Only each value's low four bits contribute, so a caller may pass the raw
/// 5-bit IV unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SizeIvs {
    pub hp: u8,
    pub attack: u8,
    pub defense: u8,
    pub speed: u8,
    pub sp_attack: u8,
    pub sp_defense: u8,
}

/// One row of upstream's `sBigMonSizeTable` (`:21-39`).
struct ScaleRow {
    base: u16,
    step: u8,
    start: u16,
}

/// Upstream stores the last seven `start` values as negative literals in a
/// `u16` field; the values here are what they wrap to.
const SCALE_TABLE: [ScaleRow; 16] = [
    ScaleRow {
        base: 290,
        step: 1,
        start: 0,
    },
    ScaleRow {
        base: 300,
        step: 1,
        start: 10,
    },
    ScaleRow {
        base: 400,
        step: 2,
        start: 110,
    },
    ScaleRow {
        base: 500,
        step: 4,
        start: 310,
    },
    ScaleRow {
        base: 600,
        step: 20,
        start: 710,
    },
    ScaleRow {
        base: 700,
        step: 50,
        start: 2710,
    },
    ScaleRow {
        base: 800,
        step: 100,
        start: 7710,
    },
    ScaleRow {
        base: 900,
        step: 150,
        start: 17710,
    },
    ScaleRow {
        base: 1000,
        step: 150,
        start: 32710,
    },
    ScaleRow {
        base: 1100,
        step: 100,
        start: 47710,
    },
    ScaleRow {
        base: 1200,
        step: 50,
        start: 57710,
    },
    ScaleRow {
        base: 1300,
        step: 20,
        start: 62710,
    },
    ScaleRow {
        base: 1400,
        step: 5,
        start: 64710,
    },
    ScaleRow {
        base: 1500,
        step: 2,
        start: 65210,
    },
    ScaleRow {
        base: 1600,
        step: 1,
        start: 65410,
    },
    ScaleRow {
        base: 1700,
        step: 1,
        start: 65510,
    },
];

/// Hashes a Pokemon's personality and IVs into the 16-bit size parameter, as
/// upstream's `GetMonSizeHash` (`:46-59`) does.
///
/// Only the low 16 bits of `personality` and the low nibble of each IV
/// contribute. Draws no random number.
#[must_use]
pub fn mon_size_hash(personality: u32, ivs: SizeIvs) -> u16 {
    let nibble = |iv: u8| iv & 0xF;
    let [personality_low, personality_high, ..] = personality.to_le_bytes();
    let high = ((nibble(ivs.attack) ^ nibble(ivs.defense)) * nibble(ivs.hp)) ^ personality_low;
    let low =
        ((nibble(ivs.sp_attack) ^ nibble(ivs.sp_defense)) * nibble(ivs.speed)) ^ personality_high;
    u16::from_be_bytes([high, low])
}

/// Picks the scale row, as upstream's `TranslateBigMonSizeTableIndex`
/// (`:61-71`) does.
///
/// The search compares rows 1 to 14 only. Row 15 is never compared, so it is
/// the answer for every `hash` from row 14's bound upward and row 14 is never
/// chosen.
fn scale_row_index(hash: u16) -> usize {
    (1..15)
        .find(|&i| hash < SCALE_TABLE[i].start)
        .map_or(15, |i| i - 1)
}

/// Returns a Pokemon's size in tenths of a centimetre, as upstream's
/// `GetMonSize` (`:73-88`) computes it from the size hash.
///
/// `height` is the species height in decimetres (`PokedexEntry::height`),
/// which upstream reads through `GetPokedexHeightWeight`. The scale is
/// computed in 64-bit unsigned arithmetic and the product is divided by ten
/// with truncation. Draws no random number.
///
/// Not modelled: choosing the Pokemon, the egg and species checks, comparing
/// against the stored record, and formatting the size as text.
#[must_use]
pub fn mon_size(height: u16, hash: u16) -> u32 {
    let row = &SCALE_TABLE[scale_row_index(hash)];
    // A hash between row 14's bound and row 15's start selects row 15 and
    // wraps here, as upstream's 64-bit subtraction does.
    let offset = u64::from(hash).wrapping_sub(u64::from(row.start)) / u64::from(row.step);
    let scale = u64::from(row.base).wrapping_add(offset);
    let size = u64::from(height).wrapping_mul(scale) / 10;
    let [b0, b1, b2, b3, ..] = size.to_le_bytes();
    u32::from_le_bytes([b0, b1, b2, b3])
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZERO_IVS: SizeIvs = SizeIvs {
        hp: 0,
        attack: 0,
        defense: 0,
        speed: 0,
        sp_attack: 0,
        sp_defense: 0,
    };

    /// Distinct nibbles, so a swapped pair of positions changes the hash.
    const MIXED_IVS: SizeIvs = SizeIvs {
        hp: 1,
        attack: 2,
        defense: 4,
        speed: 8,
        sp_attack: 3,
        sp_defense: 5,
    };

    /// Row lower bounds as signed values, listed apart from `SCALE_TABLE` so
    /// the oracle shares no data with the code under test.
    const ORACLE_BOUNDS: [i64; 15] = [
        10, 110, 310, 710, 2710, 7710, 17710, 32710, -17826, -7826, -2826, -826, -326, -126, -26,
    ];
    const ORACLE_BASES: [i64; 16] = [
        290, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200, 1300, 1400, 1500, 1600, 1700,
    ];
    const ORACLE_STEPS: [i64; 16] = [1, 1, 2, 4, 20, 50, 100, 150, 150, 100, 50, 20, 5, 2, 1, 1];

    /// Signed arithmetic on the row containing `hash`, with no wrapping and no
    /// search loop.
    fn oracle_size(height: i64, hash: i64) -> i64 {
        let mut starts = vec![0_i64];
        starts.extend(ORACLE_BOUNDS.iter().map(|&bound| bound.rem_euclid(65536)));
        let row = starts.iter().rposition(|&start| start <= hash).unwrap();
        let scale = ORACLE_BASES[row] + (hash - starts[row]) / ORACLE_STEPS[row];
        height * scale / 10
    }

    #[test]
    fn zero_inputs_hash_to_zero() {
        assert_eq!(mon_size_hash(0, ZERO_IVS), 0);
    }

    #[test]
    fn personality_bytes_land_in_opposite_halves() {
        assert_eq!(mon_size_hash(0x1234, ZERO_IVS), 0x3412);
    }

    #[test]
    fn mixed_ivs_hash_to_a_hand_computed_value() {
        assert_eq!(mon_size_hash(0, MIXED_IVS), 1584);
    }

    #[test]
    fn each_iv_position_changes_the_hash_its_own_way() {
        let variants = [
            (SizeIvs { hp: 2, ..MIXED_IVS }, 3120),
            (
                SizeIvs {
                    attack: 1,
                    ..MIXED_IVS
                },
                1328,
            ),
            (
                SizeIvs {
                    defense: 8,
                    ..MIXED_IVS
                },
                2608,
            ),
            (
                SizeIvs {
                    speed: 2,
                    ..MIXED_IVS
                },
                1548,
            ),
            (
                SizeIvs {
                    sp_attack: 6,
                    ..MIXED_IVS
                },
                1560,
            ),
            (
                SizeIvs {
                    sp_defense: 6,
                    ..MIXED_IVS
                },
                1576,
            ),
        ];
        for (ivs, expected) in variants {
            assert_eq!(mon_size_hash(0, ivs), expected, "{ivs:?}");
        }
    }

    #[test]
    fn only_each_ivs_low_nibble_contributes() {
        let high_bits = SizeIvs {
            hp: 0x11,
            attack: 0x12,
            defense: 0x14,
            speed: 0x18,
            sp_attack: 0x13,
            sp_defense: 0x15,
        };
        assert_eq!(mon_size_hash(0, high_bits), 1584);
        assert_eq!(
            mon_size_hash(
                0,
                SizeIvs {
                    hp: 0xF1,
                    ..MIXED_IVS
                }
            ),
            1584
        );
    }

    #[test]
    fn only_the_low_sixteen_personality_bits_contribute() {
        for bit in 16..32 {
            assert_eq!(
                mon_size_hash(1 << bit, MIXED_IVS),
                mon_size_hash(0, MIXED_IVS),
                "bit {bit}"
            );
        }
        assert_eq!(
            mon_size_hash(0xDEAD_1234, MIXED_IVS),
            mon_size_hash(0x1234, MIXED_IVS)
        );
        for bit in 0..16 {
            assert_ne!(
                mon_size_hash(1 << bit, ZERO_IVS),
                mon_size_hash(0, ZERO_IVS),
                "bit {bit}"
            );
        }
    }

    #[test]
    fn the_hash_reaches_its_extremes() {
        let all_max = SizeIvs {
            hp: 15,
            attack: 15,
            defense: 15,
            speed: 15,
            sp_attack: 15,
            sp_defense: 15,
        };
        assert_eq!(mon_size_hash(0xFFFF, all_max), 0xFFFF);
        let widest = SizeIvs {
            defense: 0,
            sp_defense: 0,
            ..all_max
        };
        assert_eq!(mon_size_hash(0, widest), 225 * 256 + 225);
    }

    #[test]
    fn each_row_starts_where_the_table_says() {
        let starts = [
            0_u16, 10, 110, 310, 710, 2710, 7710, 17710, 32710, 47710, 57710, 62710, 64710, 65210,
        ];
        for (row, start) in starts.into_iter().enumerate() {
            assert_eq!(scale_row_index(start), row, "start {start}");
            if let Some(before) = start.checked_sub(1) {
                assert_eq!(scale_row_index(before), row - 1, "before {start}");
            }
        }
    }

    #[test]
    fn rows_fourteen_and_fifteen_are_never_searched() {
        assert_eq!(scale_row_index(65409), 13);
        assert_eq!(scale_row_index(65410), 15);
        assert_eq!(scale_row_index(65509), 15);
        assert_eq!(scale_row_index(65510), 15);
        assert_eq!(scale_row_index(u16::MAX), 15);
    }

    #[test]
    fn scales_match_hand_computed_values_at_every_boundary() {
        let cases = [
            (0, 290),
            (9, 299),
            (10, 300),
            (109, 399),
            (110, 400),
            (111, 400),
            (112, 401),
            (309, 499),
            (310, 500),
            (313, 500),
            (314, 501),
            (709, 599),
            (710, 600),
            (729, 600),
            (730, 601),
            (2709, 699),
            (2710, 700),
            (2759, 700),
            (2760, 701),
            (7709, 799),
            (7710, 800),
            (7809, 800),
            (7810, 801),
            (17709, 899),
            (17710, 900),
            (17859, 900),
            (17860, 901),
            (32709, 999),
            (32710, 1000),
            (32859, 1000),
            (32860, 1001),
            (47709, 1099),
            (47710, 1100),
            (47810, 1101),
            (57709, 1199),
            (57710, 1200),
            (57760, 1201),
            (62709, 1299),
            (62710, 1300),
            (62730, 1301),
            (64709, 1399),
            (64710, 1400),
            (64715, 1401),
            (65209, 1499),
            (65210, 1500),
            (65212, 1501),
            (65409, 1599),
            (65410, 1600),
            (65411, 1601),
            (65509, 1699),
            (65510, 1700),
            (65535, 1725),
        ];
        for (hash, scale) in cases {
            assert_eq!(mon_size(10, hash), scale, "hash {hash}");
        }
    }

    #[test]
    fn heights_truncate_when_divided_by_ten() {
        assert_eq!(mon_size(1, 0), 29);
        assert_eq!(mon_size(7, 0), 203);
        assert_eq!(mon_size(7, 9), 209);
        assert_eq!(mon_size(3, 1), 87);
        assert_eq!(mon_size(5, 112), 200);
        assert_eq!(mon_size(0, 40000), 0);
    }

    #[test]
    fn the_largest_inputs_stay_exact() {
        assert_eq!(mon_size(u16::MAX, u16::MAX), 11_304_787);
    }

    #[test]
    fn every_hash_matches_the_oracle() {
        for height in [0_u16, 1, 3, 5, 7, 17, 100, 4321, u16::MAX] {
            for hash in 0..=u16::MAX {
                assert_eq!(
                    i64::from(mon_size(height, hash)),
                    oracle_size(i64::from(height), i64::from(hash)),
                    "height {height} hash {hash}"
                );
            }
        }
    }

    #[test]
    fn size_is_deterministic() {
        let hash = mon_size_hash(0xCAFE_BABE, MIXED_IVS);
        assert_eq!(mon_size(17, hash), mon_size(17, hash));
        assert_eq!(hash, mon_size_hash(0xCAFE_BABE, MIXED_IVS));
    }
}
