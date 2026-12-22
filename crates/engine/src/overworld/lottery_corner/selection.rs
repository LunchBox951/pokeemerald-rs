//! Winning-ticket selection (`PickLotteryCornerTicket`,
//! `src/lottery_corner.c:48-119`) over records the caller has decoded.

use assets::items::ItemId;
use assets::lottery_prize;

use super::matching_digits;
use crate::save::block::PARTY_SIZE;
use crate::save::storage::{IN_BOX_COUNT, TOTAL_BOXES_COUNT};
use crate::save::BoxSlot;

/// Fewest matching digits that win a prize (`src/lottery_corner.c:70`, `:94`).
const MIN_WINNING_DIGITS: u8 = 2;

/// One party or box slot, as the caller decoded it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LotteryEntry {
    /// `MON_DATA_SPECIES` reads `SPECIES_NONE`.
    Empty,
    /// `MON_DATA_IS_EGG` is set.
    Egg,
    /// A hatched Pokémon and its full original-trainer ID.
    Mon { trainer_id: u32 },
}

/// Where a winning ticket sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LotteryTicketLocation {
    /// The zero-based party slot, below [`PARTY_SIZE`].
    Party { slot: usize },
    /// A PC storage position.
    Box(BoxSlot),
}

/// The best ticket and what it pays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LotteryWinner {
    /// Where the winning ticket was read from.
    pub location: LotteryTicketLocation,
    /// Prize tier, `1..=4`: matching digits minus one.
    pub tier: u8,
    /// The prize the tier pays.
    pub item: ItemId,
}

/// Returns the ticket sharing the most digits with `win_number`, or `None` if
/// none shares at least two.
///
/// The party is read up to its first empty slot, then every box slot. Of equally
/// strong tickets, the last one read wins.
///
/// # Panics
///
/// Never: two to five matching digits are exactly the prize table's four tiers.
#[must_use]
pub fn pick_lottery_corner_ticket(
    win_number: u16,
    party: &[LotteryEntry; PARTY_SIZE],
    boxes: &[[LotteryEntry; IN_BOX_COUNT]; TOTAL_BOXES_COUNT],
) -> Option<LotteryWinner> {
    let party_entries = party
        .iter()
        .take_while(|&&entry| entry != LotteryEntry::Empty)
        .enumerate()
        .map(|(slot, &entry)| (LotteryTicketLocation::Party { slot }, entry));
    let box_entries = boxes.iter().enumerate().flat_map(|(box_id, stored)| {
        stored.iter().enumerate().map(move |(slot, &entry)| {
            (LotteryTicketLocation::Box(BoxSlot { box_id, slot }), entry)
        })
    });

    let (matched, location) = party_entries
        .chain(box_entries)
        .filter_map(|(location, entry)| match entry {
            LotteryEntry::Mon { trainer_id } => {
                let [low, high, ..] = trainer_id.to_le_bytes();
                let low_half = u16::from_le_bytes([low, high]);
                Some((matching_digits(win_number, low_half), location))
            }
            LotteryEntry::Empty | LotteryEntry::Egg => None,
        })
        .filter(|&(matched, _)| matched >= MIN_WINNING_DIGITS)
        // `max_by_key` keeps the last of equal maxima.
        .max_by_key(|&(matched, _)| matched)?;

    let tier = matched - 1;
    let item = lottery_prize(tier).expect("two to five matching digits give tiers one to four");
    Some(LotteryWinner {
        location,
        tier,
        item,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The winning number. Its digit matches with the ids below are: `12344`
    /// none, `22225` one, `12945` two, `19345` three, `62345` four.
    const DRAW: u16 = 12345;

    type Party = [LotteryEntry; PARTY_SIZE];
    type Boxes = [[LotteryEntry; IN_BOX_COUNT]; TOTAL_BOXES_COUNT];

    const fn mon(trainer_id: u32) -> LotteryEntry {
        LotteryEntry::Mon { trainer_id }
    }

    fn party(leading: &[LotteryEntry]) -> Party {
        let mut party = [LotteryEntry::Empty; PARTY_SIZE];
        party[..leading.len()].copy_from_slice(leading);
        party
    }

    fn boxes(filled: &[(usize, usize, LotteryEntry)]) -> Boxes {
        let mut boxes = [[LotteryEntry::Empty; IN_BOX_COUNT]; TOTAL_BOXES_COUNT];
        for &(box_id, slot, entry) in filled {
            boxes[box_id][slot] = entry;
        }
        boxes
    }

    fn pick(party: &Party, boxes: &Boxes) -> Option<LotteryWinner> {
        pick_lottery_corner_ticket(DRAW, party, boxes)
    }

    fn in_party(slot: usize, tier: u8, item: ItemId) -> LotteryWinner {
        LotteryWinner {
            location: LotteryTicketLocation::Party { slot },
            tier,
            item,
        }
    }

    fn in_box(box_id: usize, slot: usize, tier: u8, item: ItemId) -> LotteryWinner {
        LotteryWinner {
            location: LotteryTicketLocation::Box(BoxSlot { box_id, slot }),
            tier,
            item,
        }
    }

    #[test]
    fn fewer_than_two_matching_digits_win_nothing() {
        assert_eq!(pick(&party(&[]), &boxes(&[])), None);
        for id in [12344, 22225] {
            assert_eq!(pick(&party(&[mon(id)]), &boxes(&[])), None);
            assert_eq!(pick(&party(&[]), &boxes(&[(13, 29, mon(id))])), None);
        }
    }

    #[test]
    fn two_to_five_matching_digits_pay_the_four_tiers() {
        for (id, tier, item) in [
            (12945, 1, ItemId::PP_UP),
            (19345, 2, ItemId::EXP_SHARE),
            (62345, 3, ItemId::MAX_REVIVE),
            (12345, 4, ItemId::MASTER_BALL),
        ] {
            assert_eq!(
                pick(&party(&[mon(id)]), &boxes(&[])),
                Some(in_party(0, tier, item))
            );
            assert_eq!(
                pick(&party(&[]), &boxes(&[(13, 29, mon(id))])),
                Some(in_box(13, 29, tier, item))
            );
        }
    }

    #[test]
    fn the_party_scan_reaches_its_last_slot() {
        let full = [
            mon(12344),
            mon(12344),
            mon(12344),
            mon(12344),
            mon(12344),
            mon(12945),
        ];
        assert_eq!(
            pick(&full, &boxes(&[])),
            Some(in_party(5, 1, ItemId::PP_UP))
        );
    }

    #[test]
    fn the_party_scan_stops_at_the_first_empty_slot() {
        let holed = party(&[mon(12945), LotteryEntry::Empty, mon(12345)]);
        assert_eq!(
            pick(&holed, &boxes(&[])),
            Some(in_party(0, 1, ItemId::PP_UP))
        );
        // The hole ends the party only; the boxes are still read.
        assert_eq!(
            pick(&holed, &boxes(&[(13, 29, mon(19345))])),
            Some(in_box(13, 29, 2, ItemId::EXP_SHARE))
        );
    }

    #[test]
    fn eggs_are_skipped_without_ending_either_scan() {
        assert_eq!(
            pick(&party(&[LotteryEntry::Egg, mon(12945)]), &boxes(&[])),
            Some(in_party(1, 1, ItemId::PP_UP))
        );
        assert_eq!(
            pick(
                &party(&[]),
                &boxes(&[(0, 0, LotteryEntry::Egg), (0, 1, mon(12945))])
            ),
            Some(in_box(0, 1, 1, ItemId::PP_UP))
        );
        let eggs: Boxes = [[LotteryEntry::Egg; IN_BOX_COUNT]; TOTAL_BOXES_COUNT];
        assert_eq!(pick(&[LotteryEntry::Egg; PARTY_SIZE], &eggs), None);
    }

    #[test]
    fn the_box_scan_continues_past_empty_slots() {
        let gapped = boxes(&[(0, 1, mon(12945)), (13, 29, mon(19345))]);
        assert_eq!(
            pick(&party(&[]), &gapped),
            Some(in_box(13, 29, 2, ItemId::EXP_SHARE))
        );
    }

    #[test]
    fn a_later_equal_ticket_replaces_an_earlier_one() {
        for id in [12945, 12345] {
            let (tier, item) = if id == 12345 {
                (4, ItemId::MASTER_BALL)
            } else {
                (1, ItemId::PP_UP)
            };
            // Within the party.
            assert_eq!(
                pick(&party(&[mon(id), mon(id)]), &boxes(&[])),
                Some(in_party(1, tier, item))
            );
            // From party to box.
            assert_eq!(
                pick(&party(&[mon(id)]), &boxes(&[(0, 0, mon(id))])),
                Some(in_box(0, 0, tier, item))
            );
            // Within a box.
            assert_eq!(
                pick(&party(&[]), &boxes(&[(3, 0, mon(id)), (3, 29, mon(id))])),
                Some(in_box(3, 29, tier, item))
            );
            // Across boxes: a lower slot in a later box is the later ticket.
            assert_eq!(
                pick(&party(&[]), &boxes(&[(0, 29, mon(id)), (13, 0, mon(id))])),
                Some(in_box(13, 0, tier, item))
            );
        }
    }

    #[test]
    fn a_weaker_later_ticket_does_not_replace_a_stronger_one() {
        assert_eq!(
            pick(&party(&[mon(12345), mon(62345)]), &boxes(&[])),
            Some(in_party(0, 4, ItemId::MASTER_BALL))
        );
        assert_eq!(
            pick(&party(&[mon(62345)]), &boxes(&[(0, 0, mon(19345))])),
            Some(in_party(0, 3, ItemId::MAX_REVIVE))
        );
        assert_eq!(
            pick(
                &party(&[]),
                &boxes(&[(0, 0, mon(19345)), (13, 29, mon(12945))])
            ),
            Some(in_box(0, 0, 2, ItemId::EXP_SHARE))
        );
    }

    #[test]
    fn only_the_low_half_of_the_trainer_id_is_compared() {
        // 0x3039 is 12345.
        for id in [0xABCD_3039, 0xFFFF_3039] {
            assert_eq!(
                pick(&party(&[mon(id)]), &boxes(&[])),
                Some(in_party(0, 4, ItemId::MASTER_BALL))
            );
            assert_eq!(
                pick(&party(&[]), &boxes(&[(0, 0, mon(id))])),
                Some(in_box(0, 0, 4, ItemId::MASTER_BALL))
            );
        }
        assert_eq!(pick(&party(&[mon(0x3039_0000)]), &boxes(&[])), None);
        assert_eq!(pick(&party(&[]), &boxes(&[(0, 0, mon(0x3039_0000))])), None);
    }
}
