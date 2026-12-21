//! Which Gym Leader's rematch becomes available after a battle.
//!
//! Re-expresses `UpdateGymLeaderRematch` and its helpers
//! (`src/gym_leader_rematch.c:10-105`) as a pure choice. The caller supplies
//! each leader's saved rematch byte and next unfought tier, and gets back the
//! leader to mark and the tier to store. The `trainerRematches` save array, the
//! rematch table behind the tier, and the callers that run the routine stay
//! outside this module.

use crate::rng::RandomSource;

/// How many Gym Leaders can have a rematch.
pub const LEADER_COUNT: usize = 8;

/// The highest next-rematch tier a leader can report: all five are fought.
pub const MAX_TIER: u8 = 5;

/// The draw is taken modulo this value (`Random() % 100`).
const GATE_MODULUS: u16 = 100;
/// The gate lets the choice proceed on a remainder up to and including this.
const GATE_LAST_PASSING: u16 = 30;
/// The highest tier that may become available once Wattson's rematch is open.
const LIMIT_WITH_WATTSON: u8 = 5;
/// The highest tier that may become available before then.
const LIMIT_WITHOUT_WATTSON: u8 = 1;

/// A Gym Leader with a rematch, in the order the game lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RematchLeader {
    /// Roxanne of Rustboro City.
    Roxanne,
    /// Brawly of Dewford Town.
    Brawly,
    /// Wattson of Mauville City, a candidate only once his rematch is available.
    Wattson,
    /// Flannery of Lavaridge Town.
    Flannery,
    /// Norman of Petalburg City.
    Norman,
    /// Winona of Fortree City.
    Winona,
    /// Tate and Liza of Mossdeep City.
    TateAndLiza,
    /// Juan of Sootopolis City.
    Juan,
}

impl RematchLeader {
    /// Every leader in the game's candidate order.
    pub const ALL: [Self; LEADER_COUNT] = [
        Self::Roxanne,
        Self::Brawly,
        Self::Wattson,
        Self::Flannery,
        Self::Norman,
        Self::Winona,
        Self::TateAndLiza,
        Self::Juan,
    ];

    /// This leader's position in [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// What the save holds about one leader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LeaderRematch {
    /// The leader's saved rematch byte. Zero means no rematch is marked yet.
    pub saved: u8,
    /// The first rematch tier not yet fought, from 0 to [`MAX_TIER`]. A larger
    /// value counts as [`MAX_TIER`].
    pub next_tier: u8,
}

/// Everything the choice reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RematchInputs {
    /// Whether the game has been cleared.
    pub game_clear: bool,
    /// Whether Wattson's rematch has become available.
    pub wattson_available: bool,
    /// Each leader's save state, indexed by [`RematchLeader::index`].
    pub leaders: [LeaderRematch; LEADER_COUNT],
}

/// The leader to mark and the tier to store in their rematch byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RematchMark {
    /// The leader whose rematch becomes available.
    pub leader: RematchLeader,
    /// The value to store in that leader's rematch byte: the tier, so 0 stores 0.
    pub tier: u8,
}

/// Chooses which leader's rematch becomes available, if any.
///
/// Nothing is drawn without the game clear flag. Otherwise one draw is taken,
/// and a remainder modulo 100 above 30 ends the choice. Candidates are every
/// leader, or all but Wattson until his rematch is available, and only those
/// whose saved byte is zero are eligible. The lowest next tier among them wins,
/// provided it is within the tier limit (5, or 1 without Wattson). When it
/// applies, a second draw modulo the number of eligible leaders at that tier
/// picks one in list order. No second draw is taken when no leader is eligible
/// or the lowest tier is over the limit.
#[must_use]
pub fn update_gym_leader_rematch(
    inputs: &RematchInputs,
    rng: &mut impl RandomSource,
) -> Option<RematchMark> {
    if !inputs.game_clear || rng.next_u16() % GATE_MODULUS > GATE_LAST_PASSING {
        return None;
    }

    let tier_limit = if inputs.wattson_available {
        LIMIT_WITH_WATTSON
    } else {
        LIMIT_WITHOUT_WATTSON
    };

    let eligible = || {
        RematchLeader::ALL
            .into_iter()
            .filter(|leader| inputs.wattson_available || *leader != RematchLeader::Wattson)
            .map(|leader| (leader, inputs.leaders[leader.index()]))
            .filter(|(_, state)| state.saved == 0)
            .map(|(leader, state)| (leader, state.next_tier.min(MAX_TIER)))
    };

    let lowest = eligible().map(|(_, tier)| tier).min()?;
    if lowest > tier_limit {
        return None;
    }

    let tied = eligible().filter(|&(_, tier)| tier == lowest).count();
    let pick = usize::from(rng.next_u16()) % tied;
    eligible()
        .filter(|&(_, tier)| tier == lowest)
        .nth(pick)
        .map(|(leader, tier)| RematchMark { leader, tier })
}

#[cfg(test)]
#[path = "gym_leader_rematch_tests.rs"]
mod tests;
