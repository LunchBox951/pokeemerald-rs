//! One step of a music player's fade schedule (`FadeOutBody`,
//! `m4a.c:692`-`:765`), as the caller's schedule hands it to the group.

/// What one step of a fade does to a player's tracks.
///
/// The caller owns the schedule (`fadeOC`, `fadeOI` and `fadeOV`,
/// `m4a.c:202`-`:229`); the sequencer applies each step at the point of the
/// frame upstream's `FadeOutBody` runs, ahead of that frame's tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FadeStep {
    /// Every live track takes this `volX` (`m4a.c:758`-`:769`). A zero is a
    /// volume like any other here: a temporary fade reaches it one step
    /// before its terminal step.
    Volume(u8),
    /// The terminal step of an ordinary fade-out: every track stops and no
    /// track survives, and the player's status becomes the bare pause bit
    /// (`m4a.c:724`-`:740`).
    Finish,
    /// The terminal step of a temporary fade-out: every track stops but keeps
    /// its position and its flags, and the pause bit is set on top of the
    /// status (`m4a.c:724`-`:738`), so a later continue or fade-in carries on.
    Suspend,
    /// A frame on which the schedule does not step (`fadeOC` has not reached
    /// zero, or the fade has ended): nothing changes.
    Idle,
}

impl From<u8> for FadeStep {
    /// The single-player convention: `volX == 0` is the terminal step of an
    /// ordinary fade, anything else a volume.
    fn from(vol_x: u8) -> Self {
        if vol_x == 0 {
            Self::Finish
        } else {
            Self::Volume(vol_x)
        }
    }
}
