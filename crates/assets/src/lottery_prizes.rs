//! The Pokémon Lottery prize items: the item a prize tier pays out.
//!
//! Source: `src/lottery_corner.c:14-20` (`sLotteryPrizes`), read at `:106` as
//! `sLotteryPrizes[tier - 1]`, where the tier in `gSpecialVar_0x8004` is the
//! best matching-digit count minus one (`:72`, `:96`): two to five matching
//! digits give tiers `1` to `4`.
//!
//! Tiers run `1..=4`, in upstream order. Upstream treats `0` as no prize and
//! never reads the table for it, and it never produces a tier above `4`; this
//! lookup refuses both instead of clamping. Matching digits, the ticket draw,
//! the party and box scan and the script binding are not ported here.

use std::error::Error;
use std::fmt;

use crate::items::ItemId;

/// The number of prize tiers, the length of `sLotteryPrizes`; valid tiers are `1..=` this.
pub const LOTTERY_PRIZE_TIER_COUNT: usize = 4;

/// `sLotteryPrizes` (`src/lottery_corner.c:14-20`), indexed by tier minus one.
const PRIZES: [ItemId; LOTTERY_PRIZE_TIER_COUNT] = [
    ItemId::PP_UP,
    ItemId::EXP_SHARE,
    ItemId::MAX_REVIVE,
    ItemId::MASTER_BALL,
];

/// A lottery prize lookup rejected before reading the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LotteryPrizeError {
    /// The tier is `0` or above [`LOTTERY_PRIZE_TIER_COUNT`].
    InvalidTier(u8),
}

impl fmt::Display for LotteryPrizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTier(tier) => {
                write!(
                    f,
                    "lottery prize tier `{tier}` is outside 1..={LOTTERY_PRIZE_TIER_COUNT}"
                )
            }
        }
    }
}

impl Error for LotteryPrizeError {}

/// Returns the prize item for a tier in `1..=4`, refusing any other tier.
///
/// # Errors
///
/// Returns [`LotteryPrizeError::InvalidTier`] if `tier` is `0` or exceeds
/// [`LOTTERY_PRIZE_TIER_COUNT`].
pub const fn lottery_prize(tier: u8) -> Result<ItemId, LotteryPrizeError> {
    if tier == 0 || tier as usize > LOTTERY_PRIZE_TIER_COUNT {
        Err(LotteryPrizeError::InvalidTier(tier))
    } else {
        Ok(PRIZES[tier as usize - 1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::ItemTable;

    #[test]
    fn the_four_prizes_are_pinned_in_upstream_order() {
        assert_eq!(lottery_prize(1), Ok(ItemId::PP_UP));
        assert_eq!(lottery_prize(2), Ok(ItemId::EXP_SHARE));
        assert_eq!(lottery_prize(3), Ok(ItemId::MAX_REVIVE));
        assert_eq!(lottery_prize(4), Ok(ItemId::MASTER_BALL));
    }

    /// The `ITEM_*` numbers hand-copied from `include/constants/items.h`.
    #[test]
    fn the_prizes_carry_the_upstream_item_numbers() {
        let numbers: Vec<u16> = (1..=4)
            .map(|tier| lottery_prize(tier).unwrap().index())
            .collect();
        assert_eq!(numbers, [69, 182, 25, 1]);
    }

    #[test]
    fn tier_zero_is_refused() {
        assert_eq!(lottery_prize(0), Err(LotteryPrizeError::InvalidTier(0)));
    }

    #[test]
    fn tiers_above_four_are_refused_not_clamped() {
        for tier in [5, 6, 255] {
            assert_eq!(
                lottery_prize(tier),
                Err(LotteryPrizeError::InvalidTier(tier))
            );
        }
    }

    #[test]
    fn every_prize_exists_in_the_item_table() {
        let items = ItemTable::new();
        for tier in 1..=4 {
            let item = lottery_prize(tier).unwrap();
            assert!(items.get(item).is_ok(), "{item:?} missing from item table");
        }
    }

    #[test]
    fn the_error_names_the_tier_and_the_range() {
        assert_eq!(
            LotteryPrizeError::InvalidTier(5).to_string(),
            "lottery prize tier `5` is outside 1..=4"
        );
    }
}
