//! Several independent songs advanced into one shared mixer.
//!
//! Upstream runs every music player's `MPlayMain` and only then calls
//! `SoundMain` once, so one sound engine owns the DirectSound voice capacity,
//! the CGB hardware slots, the reverb ring and the frame clocks for all of
//! them (`m4a_1.s:20-62`). Allocation priority is global too: a note competes
//! against every sounding voice, whichever player started it
//! (`m4a_1.s:1628-1713`). [`MultiSequencer`] is that arrangement: each
//! started song keeps its own tracks, tempo and pause state, and a frame
//! renders them all through one [`Mixer`].
//!
//! # Execution order
//!
//! Players run in ascending [`TrackOwner`] rank. `MPlayOpen` links each new
//! player ahead of the previous head (`m4a.c:597`..`:606`) and `MPlayMain`
//! first runs the player linked behind it (`m4a_1.s:1140`..`:1146`), so the
//! first player opened runs first, then the next. The caller numbers its
//! players in that open order, which also orders their track arrays in memory
//! (see [`TrackOwner`]), so one rank serves both the run order and the
//! equal-priority tie.
//!
//! # A stopped player
//!
//! A stopped player is paused: its `MPlayMain` returns at once while the
//! pause bit is set (`m4a_1.s:1154`..`:1157`), so it adds no tempo, expires
//! no gate and runs no track, while the mixer keeps rendering whatever the
//! other players, and the stopped player's own already-released tails, still
//! sound.
//!
//! # Not modelled
//!
//! Every player keeps its own `MEMACC` cell array; upstream's four table
//! players share one (`m4a.c:88`). Fade, tempo-multiplier and the
//! `MPlayStart` admission test (`m4a.c:622`..`:628`) are policy over this
//! seam and left to the caller.

use std::collections::BTreeMap;

use super::{Player, MAX_REVERB_LEVEL};
use crate::mixer::TrackOwner;
use crate::pitch::SAMPLES_PER_FRAME;
use crate::song::Song;
use crate::{Mixer, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES};

/// Independent songs, one per [`TrackOwner`], rendered through one shared
/// [`Mixer`].
#[derive(Debug)]
pub struct MultiSequencer {
    mixer: Mixer,
    /// Keyed by rank, so iteration is upstream's execution order.
    players: BTreeMap<TrackOwner, Player>,
    /// Players that already ran the frame being rendered. A tick that yields
    /// holds the whole frame, exactly as it holds the later tracks of one
    /// player: the players behind it neither run nor mix until it completes,
    /// and the players ahead of it do not run again.
    ran_this_frame: Vec<TrackOwner>,
}

impl Default for MultiSequencer {
    fn default() -> Self {
        Self::new()
    }
}

impl MultiSequencer {
    /// Interleaved-stereo samples one [`Self::render_frame`] produces.
    pub const FRAME_SAMPLES: usize = SAMPLES_PER_FRAME * 2;

    /// A shared mixer with Emerald's default master volume and voice cap and
    /// no reverb, playing nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES, 0)
    }

    /// A shared mixer with an explicit master volume, DirectSound voice cap
    /// and starting reverb level (clamped to the driver's 7-bit field). A
    /// started song whose header sets reverb replaces the level.
    #[must_use]
    pub fn with_config(master_volume: u8, max_voices: usize, reverb_level: u8) -> Self {
        Self {
            mixer: Mixer::new(master_volume, max_voices)
                .with_reverb_level(reverb_level.min(MAX_REVERB_LEVEL)),
            players: BTreeMap::new(),
            ran_this_frame: Vec::new(),
        }
    }

    /// Starts `song` as `owner`'s song, replacing any song that player held.
    ///
    /// The previous song's tracks stop outright and vacate their voices
    /// (`MPlayStart`'s `TrackStop` loop, `m4a.c:640`..`:657`); voices of every
    /// other player are untouched. A header that sets reverb replaces the one
    /// shared level without clearing the ring (`m4a.c:661`..`:662`); a header
    /// that does not leaves the level alone.
    pub fn start(&mut self, owner: TrackOwner, song: Song) {
        if let Some(previous) = self.players.get_mut(&owner) {
            previous.pause(&mut self.mixer);
        }
        self.ran_this_frame.retain(|&ran| ran != owner);
        if let Some(level) = song.reverb_override() {
            self.mixer.set_reverb_level(level.min(MAX_REVERB_LEVEL));
        }
        self.players.insert(owner, Player::new(song, owner));
    }

    /// Stops `owner`'s song: its sounding tracks vacate their voices and the
    /// player stays paused until [`Self::start`] replaces it (`m4aMPlayStop`,
    /// `m4a.c:668`..`:688`). Other players keep playing. Returns whether
    /// `owner` held a song.
    pub fn stop(&mut self, owner: TrackOwner) -> bool {
        let Some(player) = self.players.get_mut(&owner) else {
            return false;
        };
        player.pause(&mut self.mixer);
        true
    }

    /// Whether `owner` holds a song that is neither stopped nor finished with
    /// every track.
    #[must_use]
    pub fn is_playing(&self, owner: TrackOwner) -> bool {
        self.players
            .get(&owner)
            .is_some_and(|player| !player.paused && !player.tracks_ended())
    }

    /// Number of voices currently sounding, across every player.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.mixer.voice_count()
    }

    /// Whether mixing another frame still produces a finite tail with no
    /// track ticking, as [`Sequencer::is_sounding`] defines it, for the one
    /// shared mixer.
    #[must_use]
    pub fn is_sounding(&self) -> bool {
        !self.mixer.is_idle() || self.mixer.has_pending_reverb()
    }

    /// Whether every player is stopped or has ended every track and the
    /// shared mixer's tails have drained; [`Sequencer::is_finished`] for the
    /// whole group.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.players
            .values()
            .all(|player| player.paused || player.tracks_ended())
            && !self.is_sounding()
    }

    /// A snapshot of the shared mixer: whether another frame would render
    /// only zeros without advancing any track ([`Sequencer::is_silent`]).
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.mixer.is_silent()
    }

    /// Advance every player by one V-blank frame in rank order, then mix once
    /// into `out`, which must hold exactly [`Self::FRAME_SAMPLES`]
    /// interleaved stereo `f32`s.
    ///
    /// A frame in which some player's tick yields mixes nothing and renders
    /// silence; the next frame resumes at that player, as one player resumes
    /// at its yielded track ([`Sequencer::render_frame`]).
    ///
    /// # Panics
    ///
    /// Panics if `out.len() != Self::FRAME_SAMPLES`.
    pub fn render_frame(&mut self, out: &mut [f32]) {
        assert_eq!(
            out.len(),
            Self::FRAME_SAMPLES,
            "render_frame expects one frame of interleaved stereo",
        );
        for (&owner, player) in &mut self.players {
            if self.ran_this_frame.contains(&owner) {
                continue;
            }
            player.advance_frame(&mut self.mixer);
            if player.holds_mix() {
                out.fill(0.0);
                return;
            }
            self.ran_this_frame.push(owner);
        }
        self.ran_this_frame.clear();
        self.mixer.mix_frame(out);
    }

    /// Render whole frames into `out`, whose length must be a multiple of
    /// [`Self::FRAME_SAMPLES`]. Deterministic and device-free.
    ///
    /// # Panics
    ///
    /// Panics if `out.len()` is not a positive multiple of
    /// [`Self::FRAME_SAMPLES`].
    pub fn mix_into(&mut self, out: &mut [f32]) {
        assert!(
            !out.is_empty() && out.len().is_multiple_of(Self::FRAME_SAMPLES),
            "mix_into length must be a multiple of FRAME_SAMPLES",
        );
        for frame in out.chunks_mut(Self::FRAME_SAMPLES) {
            self.render_frame(frame);
        }
    }
}

#[cfg(test)]
#[path = "multi_tests.rs"]
mod tests;
