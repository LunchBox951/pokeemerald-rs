//! The Game Corner slot machine's reel stop-shake magnitudes.
//!
//! Source: `src/slot_machine.c` (`sReelStopShocks`).
//!
//! A reel that reaches its chosen symbol shakes before settling. The initial
//! magnitude of that shake is picked by the number of extra turns decided for
//! the reel, as saved before the reel moves them off. The argument is neither a
//! reel number, a frame number nor the count of turns still left, and every
//! count the table does not hold is refused instead of wrapping or clamping it.
//! The stopping decisions, spinning, shake itself, timing, graphics, odds,
//! payouts and coins are not ported here.

use std::error::Error;
use std::fmt;

/// The number of extra-turn counts that have a magnitude: `0` to `4`.
pub const REEL_STOP_SHOCK_COUNT: usize = 5;

/// Why an extra-turn count was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReelStopShockError {
    /// The extra-turn count is not below [`REEL_STOP_SHOCK_COUNT`].
    InvalidExtraTurns(usize),
}

impl fmt::Display for ReelStopShockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidExtraTurns(extra_turns) => write!(
                f,
                "extra-turn count `{extra_turns}` is out of range (a reel stops after at most \
                 {} extra turns)",
                REEL_STOP_SHOCK_COUNT - 1
            ),
        }
    }
}

impl Error for ReelStopShockError {}

/// `sReelStopShocks`.
const REEL_STOP_SHOCKS: [u16; REEL_STOP_SHOCK_COUNT] = [2, 4, 4, 4, 8];

/// The initial shake magnitude of a reel stopping after `extra_turns` extra
/// turns: the extra-turn count saved for the reel, not a reel number, a frame
/// number or the count of turns still left.
///
/// # Errors
///
/// Returns [`ReelStopShockError::InvalidExtraTurns`] when `extra_turns` is not
/// below [`REEL_STOP_SHOCK_COUNT`].
pub fn reel_stop_shock(extra_turns: usize) -> Result<u16, ReelStopShockError> {
    REEL_STOP_SHOCKS
        .get(extra_turns)
        .copied()
        .ok_or(ReelStopShockError::InvalidExtraTurns(extra_turns))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_extra_turn_count_is_pinned() {
        assert_eq!(reel_stop_shock(0), Ok(2));
        assert_eq!(reel_stop_shock(1), Ok(4));
        assert_eq!(reel_stop_shock(2), Ok(4));
        assert_eq!(reel_stop_shock(3), Ok(4));
        assert_eq!(reel_stop_shock(4), Ok(8));
    }

    #[test]
    fn a_count_outside_the_table_is_refused() {
        assert_eq!(
            reel_stop_shock(5),
            Err(ReelStopShockError::InvalidExtraTurns(5))
        );
        assert_eq!(
            reel_stop_shock(usize::MAX),
            Err(ReelStopShockError::InvalidExtraTurns(usize::MAX))
        );
    }

    #[test]
    fn the_error_names_the_offending_count() {
        assert!(ReelStopShockError::InvalidExtraTurns(30)
            .to_string()
            .contains("30"));
    }

    /// Reads a file of the pinned upstream checkout.
    fn upstream_file(relative: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("crate sits two levels below the workspace root")
            .join("pokeemerald");
        std::fs::read_to_string(root.join(relative)).unwrap_or_else(|error| {
            panic!("cannot read pokeemerald/{relative}: {error}; run ./init.sh")
        })
    }

    /// The text between `start` and the next `end` after it.
    fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source
            .find(start)
            .unwrap_or_else(|| panic!("`{start}` not found"))
            + start.len();
        let length = source[from..]
            .find(end)
            .unwrap_or_else(|| panic!("`{end}` not found after `{start}`"));
        &source[from..from + length]
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_table() {
        let source = upstream_file("src/slot_machine.c");

        let parsed: Vec<u16> = between(&source, "static const u16 sReelStopShocks[] = {", "};")
            .split(',')
            .map(str::trim)
            .filter(|number| !number.is_empty())
            .map(|number| number.parse().unwrap())
            .collect();
        assert_eq!(parsed.len(), REEL_STOP_SHOCK_COUNT);
        for (extra_turns, &magnitude) in parsed.iter().enumerate() {
            assert_eq!(
                reel_stop_shock(extra_turns),
                Ok(magnitude),
                "extra turns {extra_turns}"
            );
        }
    }
}
