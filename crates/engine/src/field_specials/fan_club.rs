//! The Lilycove Trainer Fan Club word (`src/field_specials.c:3940-3966`), its
//! read side and the gain of new fans from the activity counter.
//!
//! Upstream keeps the club in one 16-bit script variable, `VAR_FANCLUB_FAN_COUNTER`.
//! These are pure functions over that value; the caller supplies it, along with
//! the value of `VAR_LILYCOVE_FAN_CLUB_STATE` and a [`RandomSource`] where a
//! draw is possible. The first fans a new Champion gets are modelled by
//! [`update_trainer_fan_club_game_clear`]. Losing fans, the play-time timer
//! beyond that, link-battle updates, name buffering, the activity callers and
//! the special's dispatch are not modelled.

use crate::rng::RandomSource;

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

/// `VAR_LILYCOVE_FAN_CLUB_STATE` once the player has met their initial fans;
/// the only state in which the counter moves (`src/field_specials.c:3950-3953`,
/// `:4013`).
const STATE_MET_INITIAL_FANS: u16 = 2;

/// The counter value at which a new fan is gained, and the value it is held at
/// once the player already has three fans (`src/field_specials.c:4015-4025`).
const COUNTER_THRESHOLD: u8 = 20;

/// Fewer fans than this and reaching the threshold gains a new one
/// (`src/field_specials.c:4017`).
const FAN_LIMIT: u32 = 3;

/// Member bits set for the first fans, members 6, 1 and 3
/// (`SetInitialFansOfPlayer`, `src/field_specials.c:4163-4168`).
const INITIAL_FAN_BITS: u16 = 1 << 13 | 1 << 8 | 1 << 10;

/// Flag ids of the Fan Club members and interviewer cleared when the first fans
/// arrive, in clearing order (`src/field_specials.c:3991-3995`).
///
/// Ids are from `include/constants/flags.h`: `FLAG_HIDE_FANCLUB_OLD_LADY`
/// (line 840), `FLAG_HIDE_FANCLUB_BOY` (841), `FLAG_HIDE_FANCLUB_LITTLE_BOY`
/// (842), `FLAG_HIDE_FANCLUB_LADY` (843) and
/// `FLAG_HIDE_LILYCOVE_FAN_CLUB_INTERVIEWER` (781).
const FIRST_FANS_FLAGS_TO_CLEAR: [u16; 5] = [0x315, 0x316, 0x317, 0x318, 0x2DA];

/// `VAR_LILYCOVE_FAN_CLUB_STATE` once the player is Champion and ready to meet
/// their initial fans (`src/field_specials.c:3996`, `:3953`).
const STATE_CHAMPION: u16 = 1;

/// A counter-raising activity, named by upstream's `FANCOUNTER_*` id
/// (`include/constants/field_specials.h:78-81`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FanCounterActivity {
    /// `FANCOUNTER_DEFEATED_DRAKE`: raises the counter by 2.
    DefeatedDrake = 0,
    /// `FANCOUNTER_BATTLED_AT_BASE`: a Secret Base battle, raises it by 1.
    BattledAtBase = 1,
    /// `FANCOUNTER_FINISHED_CONTEST`: raises it by 2.
    FinishedContest = 2,
    /// `FANCOUNTER_USED_BATTLE_TOWER`: raises it by 1.
    UsedBattleTower = 3,
}

impl FanCounterActivity {
    /// The activity whose `FANCOUNTER_*` id is `id`, or `None` for any other
    /// value (upstream indexes its increment table with the id unchecked).
    #[must_use]
    pub const fn new(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::DefeatedDrake),
            1 => Some(Self::BattledAtBase),
            2 => Some(Self::FinishedContest),
            3 => Some(Self::UsedBattleTower),
            _ => None,
        }
    }

    /// How much this activity adds to the counter (`sCounterIncrements`,
    /// `src/field_specials.c:4005-4011`).
    #[must_use]
    pub const fn increment(self) -> u8 {
        match self {
            Self::DefeatedDrake | Self::FinishedContest => 2,
            Self::BattledAtBase | Self::UsedBattleTower => 1,
        }
    }
}

/// Makes one absent member a fan, scanning members in ascending order
/// (`PlayerGainRandomTrainerFan`, `src/field_specials.c:4036-4072`).
///
/// Each absent member in turn costs one draw: an odd draw selects it and the
/// scan stops. If every draw is even the last absent member is selected. With
/// all eight already fans nothing is drawn and the first member is selected, a
/// redundant set. Returns the new word and the selected member.
#[must_use]
pub fn player_gain_random_trainer_fan(
    word: u16,
    rng: &mut impl RandomSource,
) -> (u16, FanClubMember) {
    let mut selected = 8;
    for id in 8..=15 {
        if word & (1 << id) == 0 {
            selected = id;
            if rng.next_u16() & 1 != 0 {
                break;
            }
        }
    }
    (word | (1 << selected), FanClubMember(selected))
}

/// Raises the fan counter for `activity` and gains a fan when it reaches 20
/// (`TryGainNewFanFromCounter`, `src/field_specials.c:4000-4033`).
///
/// `word` is `VAR_FANCLUB_FAN_COUNTER` and `club_state` is
/// `VAR_LILYCOVE_FAN_CLUB_STATE`. Only state 2 changes the word. There, a
/// counter that stays below 20 is stored with no draw. At 20 or more, with
/// fewer than three fans, one fan is gained (see
/// [`player_gain_random_trainer_fan`]) and the counter is cleared; with three
/// or more the counter is set to exactly 20 and nothing is drawn. Returns the
/// new word; its counter, which upstream returns, is [`fan_counter`] of it.
#[must_use]
pub fn try_gain_new_fan_from_counter(
    word: u16,
    club_state: u16,
    activity: FanCounterActivity,
    rng: &mut impl RandomSource,
) -> u16 {
    if club_state != STATE_MET_INITIAL_FANS {
        return word;
    }
    let raised = fan_counter(word) + activity.increment();
    if raised < COUNTER_THRESHOLD {
        return (word & !COUNTER_MASK) | u16::from(raised);
    }
    if num_fans_of_player(word) < FAN_LIMIT {
        let (gained, _) = player_gain_random_trainer_fan(word, rng);
        gained & !COUNTER_MASK
    } else {
        (word & !COUNTER_MASK) | u16::from(COUNTER_THRESHOLD)
    }
}

/// What [`update_trainer_fan_club_game_clear`] changes. The caller stores the
/// word and the timer, clears the flags and, when there is one, stores the club
/// state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanClubGameClear {
    /// The new `VAR_FANCLUB_FAN_COUNTER`.
    pub word: u16,
    /// The new `VAR_FANCLUB_LOSE_FAN_TIMER`.
    pub lose_fan_timer: u16,
    /// Flag ids to clear, empty when nothing changes.
    pub flags_to_clear: &'static [u16],
    /// The new `VAR_LILYCOVE_FAN_CLUB_STATE`, or `None` to leave it as it is.
    pub club_state: Option<u16>,
}

/// Gives the new Champion their first fans
/// (`UpdateTrainerFanClubGameClear`, `src/field_specials.c:3984-3998`).
///
/// `word` is `VAR_FANCLUB_FAN_COUNTER`, `lose_fan_timer` is
/// `VAR_FANCLUB_LOSE_FAN_TIMER` and `play_time_hours` is the save's play time in
/// hours. With the first-fans bit already set nothing changes. Otherwise the
/// word gains that bit and the bits of members 1, 3 and 6 (keeping the counter
/// and any other member bits), the timer becomes `play_time_hours`, the five
/// Fan Club hide flags are to be cleared and the club state becomes 1.
#[must_use]
pub const fn update_trainer_fan_club_game_clear(
    word: u16,
    lose_fan_timer: u16,
    play_time_hours: u16,
) -> FanClubGameClear {
    if did_player_get_first_fans(word) {
        return FanClubGameClear {
            word,
            lose_fan_timer,
            flags_to_clear: &[],
            club_state: None,
        };
    }
    FanClubGameClear {
        word: word | 1 << GOT_FIRST_FANS_BIT | INITIAL_FAN_BITS,
        lose_fan_timer: play_time_hours,
        flags_to_clear: &FIRST_FANS_FLAGS_TO_CLEAR,
        club_state: Some(STATE_CHAMPION),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Replays fixed draws and fails on a draw past the end; `finish` fails on
    /// a draw never taken, so each test pins the exact draw count.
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

        fn finish(&self) {
            assert_eq!(self.taken, self.draws.len(), "draws left unconsumed");
        }
    }

    impl RandomSource for Scripted {
        fn next_u16(&mut self) -> u16 {
            let draw = *self
                .draws
                .get(self.taken)
                .expect("the gain drew more than the script allows");
            self.taken += 1;
            draw
        }
    }

    fn gain(word: u16, state: u16, activity: FanCounterActivity, draws: &[u16]) -> u16 {
        let mut rng = Scripted::new(draws);
        let out = try_gain_new_fan_from_counter(word, state, activity, &mut rng);
        rng.finish();
        out
    }

    fn pick(word: u16, draws: &[u16]) -> (u16, u8) {
        let mut rng = Scripted::new(draws);
        let (out, member) = player_gain_random_trainer_fan(word, &mut rng);
        rng.finish();
        (out, member.id())
    }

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

    #[test]
    fn activity_ids_and_increments_match_upstream() {
        let expected = [
            (0, FanCounterActivity::DefeatedDrake, 2),
            (1, FanCounterActivity::BattledAtBase, 1),
            (2, FanCounterActivity::FinishedContest, 2),
            (3, FanCounterActivity::UsedBattleTower, 1),
        ];
        for (id, activity, increment) in expected {
            assert_eq!(FanCounterActivity::new(id), Some(activity));
            assert_eq!(activity as u8, id);
            assert_eq!(activity.increment(), increment);
        }
        for id in 4..=u8::MAX {
            assert_eq!(FanCounterActivity::new(id), None, "id {id}");
        }
    }

    #[test]
    fn battle_tower_at_counter_19_gains_the_first_absent_member_on_an_odd_draw() {
        // Counter 19, no fans, +1 reaches 20: one draw, odd, selects member 8.
        let out = gain(0x0093, 2, FanCounterActivity::UsedBattleTower, &[1]);
        assert_eq!(out, 0x0180);
        assert_eq!(fan_counter(out), 0);
        assert!(did_player_get_first_fans(out));
    }

    #[test]
    fn battle_tower_at_counter_19_with_three_fans_holds_at_20_without_a_draw() {
        let out = gain(0x2593, 2, FanCounterActivity::UsedBattleTower, &[]);
        assert_eq!(out, 0x2594);
    }

    #[test]
    fn other_club_states_change_nothing_and_draw_nothing() {
        for state in [0, 1, 3, 4, 0x00FF, u16::MAX] {
            for word in [0x0000, 0x0093, 0x2593, 0xFFFF] {
                let out = gain(word, state, FanCounterActivity::DefeatedDrake, &[]);
                assert_eq!(out, word, "state {state}, word {word:#06x}");
            }
        }
    }

    #[test]
    fn a_counter_that_stays_below_20_is_stored_without_a_draw() {
        let cases = [
            (0x2500, FanCounterActivity::DefeatedDrake, 0x2502),
            (0x2511, FanCounterActivity::DefeatedDrake, 0x2513),
            (0x2512, FanCounterActivity::BattledAtBase, 0x2513),
            (0x2512, FanCounterActivity::UsedBattleTower, 0x2513),
            (0x2593, FanCounterActivity::BattledAtBase, 0x2594),
        ];
        for (word, activity, expected) in cases {
            // The last case reaches 20 with three fans and holds there.
            assert_eq!(gain(word, 2, activity, &[]), expected, "{word:#06x}");
        }
    }

    #[test]
    fn the_counter_19_boundary_depends_on_the_increment() {
        // Counter 18: a 1-point activity stores 19, a 2-point one reaches 20.
        assert_eq!(
            gain(0x0012, 2, FanCounterActivity::BattledAtBase, &[]),
            0x0013
        );
        assert_eq!(
            gain(0x0012, 2, FanCounterActivity::UsedBattleTower, &[]),
            0x0013
        );
        assert_eq!(
            gain(0x0012, 2, FanCounterActivity::DefeatedDrake, &[1]),
            0x0100
        );
        assert_eq!(
            gain(0x0012, 2, FanCounterActivity::FinishedContest, &[1]),
            0x0100
        );
        // Counter 17 and a 2-point activity stores 19.
        assert_eq!(
            gain(0x0011, 2, FanCounterActivity::DefeatedDrake, &[]),
            0x0013
        );
        // Counter 19 reaches 20 or 21 with every activity.
        for activity in [
            FanCounterActivity::DefeatedDrake,
            FanCounterActivity::BattledAtBase,
            FanCounterActivity::FinishedContest,
            FanCounterActivity::UsedBattleTower,
        ] {
            assert_eq!(gain(0x0013, 2, activity, &[1]), 0x0100, "{activity:?}");
        }
    }

    #[test]
    fn with_fewer_than_three_fans_the_counter_is_cleared_and_one_fan_gained() {
        // Two fans (members 9 and 10), counter 127 and the first-fans flag.
        let out = gain(0x06FF, 2, FanCounterActivity::BattledAtBase, &[1]);
        assert_eq!(out, 0x07 << 8 | 0x80);
        assert_eq!(num_fans_of_player(out), 3);
        assert_eq!(fan_counter(out), 0);
    }

    #[test]
    fn three_or_more_fans_set_the_counter_to_exactly_20_from_any_counter() {
        for counter in [0x14, 0x15, 0x40, 0x7F] {
            for fans in [0x07_00_u16, 0x2500, 0xFF00] {
                let word = fans | 0x80 | counter;
                let out = gain(word, 2, FanCounterActivity::FinishedContest, &[]);
                assert_eq!(out, fans | 0x80 | 0x14, "word {word:#06x}");
            }
        }
    }

    #[test]
    fn a_counter_already_past_20_with_few_fans_still_gains_one_fan() {
        assert_eq!(
            gain(0x007F, 2, FanCounterActivity::UsedBattleTower, &[3]),
            0x0100
        );
    }

    #[test]
    fn gain_stops_at_the_first_odd_draw_among_absent_members() {
        // Members 8, 10 and 13 are fans; the absent ones are 9, 11, 12, 14, 15.
        assert_eq!(pick(0x2500, &[1]), (0x2700, 9));
        assert_eq!(pick(0x2500, &[2, 3]), (0x2D00, 11));
        assert_eq!(pick(0x2500, &[0, 0, 7]), (0x3500, 12));
        assert_eq!(pick(0x2500, &[2, 4, 6, 9]), (0x6500, 14));
    }

    #[test]
    fn gain_with_every_draw_even_selects_the_last_absent_member() {
        assert_eq!(pick(0x0000, &[0, 2, 4, 6, 8, 10, 12, 14]), (0x8000, 15));
        assert_eq!(pick(0x2500, &[0, 0, 0, 0, 0]), (0xA500, 15));
        // Only member 8 is absent: it is selected after its one even draw.
        assert_eq!(pick(0xFE00, &[2]), (0xFF00, 8));
        // Only member 15 is absent.
        assert_eq!(pick(0x7F00, &[4]), (0xFF00, 15));
        assert_eq!(pick(0x7F00, &[5]), (0xFF00, 15));
    }

    #[test]
    fn gain_draws_only_for_absent_members_and_keeps_the_low_byte() {
        assert_eq!(pick(0x00FF, &[1]), (0x01FF, 8));
        assert_eq!(pick(0xFD93, &[1]), (0xFF93, 9));
    }

    #[test]
    fn gain_with_all_eight_fans_draws_nothing_and_changes_nothing() {
        for low in [0x00, 0x13, 0x93, 0xFF] {
            let word = 0xFF00 | low;
            assert_eq!(pick(word, &[]), (word, 8));
        }
    }

    #[test]
    fn the_first_fans_arrive_from_an_empty_word() {
        let out = update_trainer_fan_club_game_clear(0x0000, 0, 37);
        assert_eq!(out.word, 0x2580);
        assert_eq!(out.lose_fan_timer, 37);
        assert_eq!(out.club_state, Some(1));
        assert_eq!(num_fans_of_player(out.word), 3);
        assert!(did_player_get_first_fans(out.word));
    }

    #[test]
    fn the_first_fans_clear_exactly_the_five_hide_flags() {
        let out = update_trainer_fan_club_game_clear(0x0000, 0, 0);
        // FLAG_HIDE_FANCLUB_OLD_LADY, _BOY, _LITTLE_BOY, _LADY and
        // FLAG_HIDE_LILYCOVE_FAN_CLUB_INTERVIEWER, include/constants/flags.h.
        assert_eq!(out.flags_to_clear, [0x315, 0x316, 0x317, 0x318, 0x2DA]);
    }

    #[test]
    fn the_first_fans_keep_the_counter_and_other_member_bits() {
        // Counter 5, members 2 and 3 (bits 9 and 10) already fans, bit 7 clear.
        let out = update_trainer_fan_club_game_clear(0x0605, 0x1234, 9);
        assert_eq!(out.word, 0x2605 | 0x0080 | 0x0100);
        assert_eq!(fan_counter(out.word), 5);
        assert_eq!(out.lose_fan_timer, 9);
        // Every bit but bit 7 set: only bit 7 is gained.
        let out = update_trainer_fan_club_game_clear(0xFF7F, 0, 1);
        assert_eq!(out.word, 0xFFFF);
    }

    #[test]
    fn the_timer_takes_the_play_time_hours_whatever_it_held() {
        for (timer, hours) in [(0, 0), (500, 0), (0, u16::MAX), (u16::MAX, 12)] {
            let out = update_trainer_fan_club_game_clear(0x0013, timer, hours);
            assert_eq!(out.lose_fan_timer, hours, "timer {timer}");
        }
    }

    #[test]
    fn once_the_first_fans_bit_is_set_nothing_changes() {
        for word in [0x0080, 0x2580, 0xFFFF, 0x00FF, 0x0193] {
            let out = update_trainer_fan_club_game_clear(word, 0x0321, 99);
            assert_eq!(
                out,
                FanClubGameClear {
                    word,
                    lose_fan_timer: 0x0321,
                    flags_to_clear: &[],
                    club_state: None,
                },
                "word {word:#06x}"
            );
        }
    }

    #[test]
    fn applying_the_update_twice_changes_nothing_the_second_time() {
        let first = update_trainer_fan_club_game_clear(0x0000, 0, 40);
        let second = update_trainer_fan_club_game_clear(first.word, first.lose_fan_timer, 55);
        assert_eq!(second.word, first.word);
        assert_eq!(second.lose_fan_timer, 40);
        assert!(second.flags_to_clear.is_empty());
        assert_eq!(second.club_state, None);
    }
}
