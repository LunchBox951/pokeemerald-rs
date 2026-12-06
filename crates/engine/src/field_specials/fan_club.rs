//! The read side of the Lilycove Trainer Fan Club word (`src/field_specials.c:3940-3966`).
//!
//! Upstream keeps the club in one 16-bit script variable, `VAR_FANCLUB_FAN_COUNTER`.
//! These are pure functions over that value; the caller supplies it. Gaining or
//! losing fans, `VAR_LILYCOVE_FAN_CLUB_STATE`, name buffering and the special's
//! dispatch are not modelled.

/// Low seven bits: progress towards a new fan (`FANCLUB_COUNTER`, `src/field_specials.c:3958`).
const COUNTER_MASK: u16 = 0x007F;

/// Bit set once the player has met their first fans (`FANCLUB_GOT_FIRST_FANS`,
/// `include/constants/field_specials.h:68`).
const GOT_FIRST_FANS_BIT: u32 = 7;

/// One of the eight club members, named by the word bit that records whether
/// they are a fan (`FANCLUB_MEMBER1` to `FANCLUB_MEMBER8`,
/// `include/constants/field_specials.h:69-76`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FanClubMember(u8);

impl FanClubMember {
    /// The member whose bit is `id`, or `None` unless `id` is in 8 to 15.
    ///
    /// Upstream shifts by whatever script value it is given; here only the
    /// eight member bits are accepted.
    #[must_use]
    pub const fn new(id: u8) -> Option<Self> {
        match id {
            8..=15 => Some(Self(id)),
            _ => None,
        }
    }

    /// The bit position in the fan club word, in 8 to 15.
    #[must_use]
    pub const fn id(self) -> u8 {
        self.0
    }
}

/// How many of the eight members are fans of the player, from bits 8 to 15
/// of `word` (`GetNumFansOfPlayerInTrainerFanClub`, `src/field_specials.c:4116-4128`).
#[must_use]
pub const fn num_fans_of_player(word: u16) -> u32 {
    word.to_be_bytes()[0].count_ones()
}

/// Whether `member`'s bit is set in `word` (`IsFanClubMemberFanOfPlayer`,
/// `src/field_specials.c:4158-4161`).
#[must_use]
pub const fn is_fan_of_player(word: u16, member: FanClubMember) -> bool {
    word & (1 << member.id()) != 0
}

/// Whether bit 7 of `word` is set, meaning the player has met their first
/// fans (`DidPlayerGetFirstFans`, `src/field_specials.c:4256-4259`).
#[must_use]
pub const fn did_player_get_first_fans(word: u16) -> bool {
    word & (1 << GOT_FIRST_FANS_BIT) != 0
}

/// The low seven bits of `word`, upstream's counter towards a new fan
/// (`GET_TRAINER_FAN_CLUB_COUNTER`, `src/field_specials.c:3964`).
#[must_use]
pub const fn fan_counter(word: u16) -> u8 {
    word.to_le_bytes()[0] & COUNTER_MASK.to_le_bytes()[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: u8) -> FanClubMember {
        FanClubMember::new(id).expect("ids 8 to 15 are members")
    }

    #[test]
    fn an_empty_word_has_no_fans() {
        assert_eq!(num_fans_of_player(0x0000), 0);
    }

    #[test]
    fn every_member_bit_set_counts_eight_fans() {
        assert_eq!(num_fans_of_player(0xFF00), 8);
    }

    #[test]
    fn the_low_byte_is_not_a_fan() {
        let word = 0x00FF;
        assert_eq!(num_fans_of_player(word), 0);
        assert!(did_player_get_first_fans(word));
        assert_eq!(fan_counter(word), 127);
    }

    #[test]
    fn the_initial_fans_word_counts_three_fans() {
        assert_eq!(num_fans_of_player(0x2500), 3);
    }

    #[test]
    fn each_member_bit_is_reported_independently() {
        for id in 8..=15 {
            let only_this = 1u16 << id;
            for other in 8..=15 {
                assert_eq!(
                    is_fan_of_player(only_this, member(other)),
                    other == id,
                    "word with only bit {id}, member {other}"
                );
            }
            assert!(!is_fan_of_player(!only_this, member(id)));
            assert_eq!(num_fans_of_player(only_this), 1);
        }
    }

    #[test]
    fn the_initial_fans_are_members_one_three_and_six() {
        let fans: Vec<u8> = (8..=15)
            .filter(|&id| is_fan_of_player(0x2500, member(id)))
            .collect();
        assert_eq!(fans, [8, 10, 13]);
    }

    #[test]
    fn only_bits_eight_to_fifteen_name_a_member() {
        for id in 0..8 {
            assert_eq!(FanClubMember::new(id), None, "id {id}");
        }
        for id in 16..=u8::MAX {
            assert_eq!(FanClubMember::new(id), None, "id {id}");
        }
        for id in 8..=15 {
            assert_eq!(FanClubMember::new(id).map(FanClubMember::id), Some(id));
        }
    }

    #[test]
    fn first_fans_reads_bit_seven_alone() {
        assert!(did_player_get_first_fans(0x0080));
        assert!(!did_player_get_first_fans(0xFF7F));
        assert!(!did_player_get_first_fans(0x0000));
    }

    #[test]
    fn counter_ignores_the_first_fans_flag_and_member_bits() {
        assert_eq!(fan_counter(0xFF80), 0);
        assert_eq!(fan_counter(0x2503), 3);
        assert_eq!(fan_counter(0x007F), 127);
    }
}
