//! The Lilycove Trainer Fan Club word (`src/field_specials.c:3940-3966`), its
//! read side, the gain of new fans from the activity counter and the loss of
//! fans as play time passes.
//!
//! Upstream keeps the club in one 16-bit script variable, `VAR_FANCLUB_FAN_COUNTER`.
//! These are pure functions over that value; the caller supplies it, along with
//! the value of `VAR_LILYCOVE_FAN_CLUB_STATE` and a [`RandomSource`] where a
//! draw is possible. Champion initialisation, link-battle updates, name
//! buffering, the activity callers and the special's dispatch are not modelled.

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

/// The order in which losing a fan scans the members: members 1, 6, 7, 4, 3, 5,
/// 8 and 2, as word bits (`sFanClubMemberIds` in `PlayerLoseRandomTrainerFan`,
/// `src/field_specials.c:4079-4088`).
const LOSE_SCAN_ORDER: [u8; 8] = [8, 13, 14, 11, 10, 12, 15, 9];

/// Fewer fans than this and the play-time loss stops and resets its timer
/// (`src/field_specials.c:4137`).
const LOSE_FAN_FLOOR: u32 = 5;

/// Play-time hours at or above which no fan is ever lost
/// (`src/field_specials.c:4134`).
const PLAY_TIME_HOURS_CAP: u16 = 999;

/// Hours of play time that cost one fan, and the amount the timer advances by
/// per loss (`src/field_specials.c:4145`, `:4150`).
const HOURS_PER_LOSS: u16 = 12;

/// Makes one fan stop being a fan, scanning members in the order 1, 6, 7, 4, 3,
/// 5, 8, 2 (`PlayerLoseRandomTrainerFan`, `src/field_specials.c:4075-4114`).
///
/// Each member who is a fan costs one draw: an odd draw clears that member and
/// the scan stops. If every draw is even the last fan scanned is cleared. With
/// exactly one fan nothing is drawn and nothing changes. Returns the new word
/// and the member cleared, or `None` when the word is unchanged (one fan, or
/// none, which upstream never reaches).
#[must_use]
pub fn player_lose_random_trainer_fan(
    word: u16,
    rng: &mut impl RandomSource,
) -> (u16, Option<FanClubMember>) {
    if num_fans_of_player(word) == 1 {
        return (word, None);
    }
    // The scan ends on the first odd draw, and the member it ended on is the
    // one cleared, whether it ended on that draw or ran out of fans.
    let mut cleared = None;
    let mut fans = LOSE_SCAN_ORDER
        .into_iter()
        .filter(|&id| word & (1 << id) != 0);
    let _ = fans.find(|&id| {
        cleared = Some(id);
        rng.next_u16() & 1 != 0
    });
    match cleared {
        Some(id) => (word & !(1 << id), Some(FanClubMember(id))),
        None => (word, None),
    }
}

/// Loses one fan for every 12 hours of play time since the lose-fan timer was
/// last set (`TryLoseFansFromPlayTime`, `src/field_specials.c:4130-4156`).
///
/// `word` is `VAR_FANCLUB_FAN_COUNTER`, `timer` is `VAR_FANCLUB_LOSE_FAN_TIMER`
/// and `hours` is the save's `playTimeHours`. At 999 hours or more nothing
/// changes and nothing is drawn.
///
/// Otherwise the number of losses is settled first. Every full 12 hours that
/// `hours` is ahead of `timer` allows one (a timer at or ahead of `hours`
/// allows none), and the club cannot lose a fan that would leave it with fewer
/// than five, so a club of `n` fans loses at most `n - 4`. Each loss goes
/// through [`player_lose_random_trainer_fan`] and moves the timer on by 12.
/// A club left with fewer than five fans, including one that began there, has
/// the timer set to `hours` instead.
///
/// The upstream comment says "more than 5" fans; the code compares with fewer
/// than five, and this follows the code. Upstream also stops after eight
/// losses, which no club can reach, since at most eight fans and a floor of
/// five allow four.
#[must_use]
pub fn try_lose_fans_from_play_time(
    word: u16,
    timer: u16,
    hours: u16,
    rng: &mut impl RandomSource,
) -> (u16, u16) {
    if hours >= PLAY_TIME_HOURS_CAP {
        return (word, timer);
    }
    let by_time = hours.saturating_sub(timer) / HOURS_PER_LOSS;
    let by_fans = num_fans_of_player(word).saturating_sub(LOSE_FAN_FLOOR - 1);
    // At most eight fans, so the count always fits.
    let losses = by_time.min(u16::try_from(by_fans).unwrap_or(u16::MAX));
    let mut word = word;
    for _ in 0..losses {
        (word, _) = player_lose_random_trainer_fan(word, rng);
    }
    if num_fans_of_player(word) < LOSE_FAN_FLOOR {
        (word, hours)
    } else {
        // The losses are 12 hours each within `hours - timer`, so this stays
        // at or below `hours`.
        (word, timer + HOURS_PER_LOSS * losses)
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

    fn lose_one(word: u16, draws: &[u16]) -> (u16, Option<u8>) {
        let mut rng = Scripted::new(draws);
        let (out, member) = player_lose_random_trainer_fan(word, &mut rng);
        rng.finish();
        (out, member.map(FanClubMember::id))
    }

    fn lose_over_time(word: u16, timer: u16, hours: u16, draws: &[u16]) -> (u16, u16) {
        let mut rng = Scripted::new(draws);
        let out = try_lose_fans_from_play_time(word, timer, hours, &mut rng);
        rng.finish();
        out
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
    fn lose_scans_members_in_the_order_1_6_7_4_3_5_8_2() {
        // Every member is a fan, so each odd draw clears the member at its
        // position in the scan, which is bits 8, 13, 14, 11, 10, 12, 15, 9.
        let expected = [
            (0xFE00, 8),
            (0xDF00, 13),
            (0xBF00, 14),
            (0xF700, 11),
            (0xFB00, 10),
            (0xEF00, 12),
            (0x7F00, 15),
            (0xFD00, 9),
        ];
        for (position, (word, id)) in expected.into_iter().enumerate() {
            let mut draws = vec![0; position];
            draws.push(1);
            assert_eq!(
                lose_one(0xFF00, &draws),
                (word, Some(id)),
                "position {position}"
            );
        }
    }

    #[test]
    fn lose_with_every_draw_even_clears_the_last_fan_scanned() {
        assert_eq!(
            lose_one(0xFF00, &[0, 2, 4, 6, 8, 10, 12, 14]),
            (0xFD00, Some(9))
        );
        // Fans 8, 10 and 13: scanned as 8, 13, 10, so 10 is the last.
        assert_eq!(lose_one(0x2500, &[0, 0, 0]), (0x2100, Some(10)));
        // The last fan scanned is cleared even when its draw is odd.
        assert_eq!(lose_one(0x2500, &[0, 0, 1]), (0x2100, Some(10)));
        // Two fans, 8 and 9: 9 is scanned last.
        assert_eq!(lose_one(0x0300, &[2, 4]), (0x0100, Some(9)));
    }

    #[test]
    fn lose_draws_only_for_fans_and_stops_at_the_first_odd_draw() {
        assert_eq!(lose_one(0x2500, &[1]), (0x2400, Some(8)));
        assert_eq!(lose_one(0x2500, &[0, 1]), (0x0500, Some(13)));
        // Only bits 9 and 15 are fans: 15 is scanned before 9.
        assert_eq!(lose_one(0x8200, &[3]), (0x0200, Some(15)));
    }

    #[test]
    fn lose_with_one_fan_changes_nothing_and_draws_nothing() {
        for id in 8..=15 {
            for low in [0x00, 0x93, 0xFF] {
                let word = 1u16 << id | low;
                assert_eq!(lose_one(word, &[]), (word, None), "word {word:#06x}");
            }
        }
    }

    #[test]
    fn lose_with_no_fans_changes_nothing_and_draws_nothing() {
        assert_eq!(lose_one(0x0093, &[]), (0x0093, None));
    }

    #[test]
    fn lose_keeps_the_low_byte() {
        assert_eq!(lose_one(0x0393, &[1]), (0x0293, Some(8)));
    }

    #[test]
    fn play_time_at_999_hours_or_more_changes_nothing_and_draws_nothing() {
        for hours in [999, 1000, u16::MAX] {
            assert_eq!(lose_over_time(0xFF00, 0, hours, &[]), (0xFF00, 0));
            assert_eq!(lose_over_time(0x0100, 7, hours, &[]), (0x0100, 7));
        }
    }

    #[test]
    fn fewer_than_five_fans_set_the_timer_to_the_current_hours() {
        assert_eq!(lose_over_time(0x0F00, 3, 50, &[]), (0x0F00, 50));
        assert_eq!(lose_over_time(0x0000, 0, 998, &[]), (0x0000, 998));
        assert_eq!(lose_over_time(0x0100, 900, 20, &[]), (0x0100, 20));
    }

    #[test]
    fn five_fans_with_less_than_12_hours_elapsed_change_nothing() {
        assert_eq!(lose_over_time(0x1F00, 0, 11, &[]), (0x1F00, 0));
        assert_eq!(lose_over_time(0x1F93, 5, 16, &[]), (0x1F93, 5));
        assert_eq!(lose_over_time(0xFF00, 40, 40, &[]), (0xFF00, 40));
    }

    #[test]
    fn a_timer_ahead_of_the_hours_loses_nothing() {
        assert_eq!(lose_over_time(0xFF00, 100, 50, &[]), (0xFF00, 100));
    }

    #[test]
    fn exactly_12_hours_elapsed_loses_one_fan() {
        // Five fans; the loss leaves four, so the timer is then reset to 13.
        assert_eq!(lose_over_time(0x1F00, 0, 13, &[1]), (0x1E00, 13));
        // The 11 and 12 hour boundary at a nonzero timer.
        assert_eq!(lose_over_time(0x1F00, 5, 16, &[]), (0x1F00, 5));
        assert_eq!(lose_over_time(0x1F00, 5, 17, &[1]), (0x1E00, 17));
    }

    #[test]
    fn losses_stop_when_less_than_12_hours_remain() {
        // Eight fans, 36 hours: three losses of members 1, 6 and 7, then
        // five fans and no time left leave the timer at 36.
        assert_eq!(lose_over_time(0xFF00, 0, 36, &[1, 1, 1]), (0x9E00, 36));
        // 47 hours: the same three losses, then 11 hours remain.
        assert_eq!(lose_over_time(0xFF00, 0, 47, &[1, 1, 1]), (0x9E00, 36));
    }

    #[test]
    fn losses_stop_and_reset_the_timer_once_fewer_than_five_fans_remain() {
        // 48 hours: a fourth loss (member 4) leaves four fans, so the timer
        // becomes the hours rather than 48 from the additions.
        assert_eq!(lose_over_time(0xFF00, 0, 48, &[1, 1, 1, 1]), (0x9600, 48));
        // 998 hours would allow far more losses; fewer than five fans stops it.
        assert_eq!(lose_over_time(0xFF00, 0, 998, &[1, 1, 1, 1]), (0x9600, 998));
    }

    #[test]
    fn a_loss_with_every_draw_even_clears_the_last_fan_and_keeps_going() {
        // Five fans (8, 9, 10, 11, 12), scan 8, 11, 10, 12, 9: all even
        // clears member 2 (bit 9); four fans remain, so the timer resets.
        assert_eq!(
            lose_over_time(0x1F00, 0, 12, &[0, 0, 0, 0, 0]),
            (0x1D00, 12)
        );
    }

    #[test]
    fn a_loss_draws_once_per_fan_scanned_across_passes() {
        // Six fans (8 to 13), scan 8, 13, 11, 10, 12, 9. Pass 1: draws 0, 1
        // clear 13. Pass 2 (five fans, 12 hours left): draw 1 clears 8.
        assert_eq!(lose_over_time(0x3F00, 0, 24, &[0, 1, 1]), (0x1E00, 24));
    }
}
