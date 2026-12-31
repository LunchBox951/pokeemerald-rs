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
//! # Status and fade
//!
//! [`MultiSequencer::player_status`] exposes the state `MPlayStart`'s
//! admission test reads (`m4a.c:622`..`:628`) so the caller can apply it.
//! [`MultiSequencer::render_frame_with_fade`] stages one player's fade step
//! the way [`Sequencer::render_frame_with_fade`] does, without touching any
//! other player.
//!
//! # The MEMACC area
//!
//! Upstream has one `gMPlayMemAccArea` that every table player reads and
//! writes (`m4a.c:20`, `:83`..`:89`), and `MPlayStart` never clears it
//! (`m4a.c:611`..`:666`). A [`MultiSequencer`] owns one area, zeroed when it
//! is built, shared by all its players and kept across [`MultiSequencer::start`]
//! replacing a song; two separate `MultiSequencer` values never share cells.
//!
//! # Not modelled
//!
//! Tempo multipliers and the admission decision itself are policy over this
//! seam and left to the caller.

use std::collections::BTreeMap;

use super::mem_acc::SharedMemAcc;
use super::{FadeStep, Player, MAX_REVERB_LEVEL};
use crate::mixer::TrackOwner;
use crate::pitch::SAMPLES_PER_FRAME;
use crate::song::Song;
use crate::{Mixer, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES};

/// What `MPlayStart` reads from a music player to decide whether a new song
/// may replace the one it holds (`m4a.c:622`..`:628`), taken from
/// [`MultiSequencer::player_status`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a snapshot of independent upstream status bits, not a state machine"
)]
pub struct PlayerStatus {
    /// The held song's header priority, which `MPlayStart` stores
    /// (`m4a.c:632`). Not the per-track `Priority` command, which only ranks
    /// that track's notes.
    pub priority: u8,
    /// The song was started and its first tick has not begun, which
    /// upstream protects with the first track's `START` flag
    /// (`m4a.c:646`).
    pub start_pending: bool,
    /// No tick has begun since the song was started, so the status
    /// `MPlayStart` zeroed (`m4a.c:629`) still stands: no pause bit, even
    /// for a song with no track to flag.
    pub first_tick_pending: bool,
    /// The committed track-status mask is nonzero. It lags the tracks by one
    /// tick: the tick whose `Fine` ends the last track still leaves it set,
    /// and the next whole tick clears it.
    pub tracks_live: bool,
    /// A tick yielded part-way and resumes next frame. Upstream's tick never
    /// yields, so the song is mid-tick: still running, with nothing yet
    /// committed.
    pub tick_suspended: bool,
    /// The player is stopped or its fade reached silence
    /// (`MUSICPLAYER_STATUS_PAUSE`).
    pub paused: bool,
}

impl PlayerStatus {
    /// Whether the song has track status: waiting for its first tick, midway
    /// through a tick, or holding a nonzero committed mask. A stopped player
    /// keeps what it had.
    #[must_use]
    pub fn has_track_status(self) -> bool {
        self.start_pending || self.tick_suspended || self.tracks_live
    }

    /// Whether the song is running: not paused, and either waiting for its
    /// first tick or holding track status ([`Self::has_track_status`]). A song
    /// whose first tick `m4aMPlayImmInit` already ran for is still waiting,
    /// though it no longer has track status for `MPlayStart` to guard.
    #[must_use]
    pub fn is_running(self) -> bool {
        !self.paused && (self.first_tick_pending || self.has_track_status())
    }

    /// Whether the status word a query reads has its track bit: the song's
    /// first tick has begun and the tick left tracks. `MPlayStart` zeroes the
    /// word, so a song waiting for its first tick reads clear here, though
    /// [`Self::has_track_status`] protects it from replacement.
    #[must_use]
    pub fn reads_track_bit(self) -> bool {
        self.tick_suspended || self.tracks_live
    }

    /// Whether `IsBGMPlaying`'s test holds for this player: not paused and
    /// [`Self::reads_track_bit`] (`sound.c:615`-`:631`).
    #[must_use]
    pub fn reads_as_playing(self) -> bool {
        !self.paused && self.reads_track_bit()
    }
}

/// Independent songs, one per [`TrackOwner`], rendered through one shared
/// [`Mixer`].
#[derive(Debug)]
pub struct MultiSequencer {
    mixer: Mixer,
    /// Keyed by rank, so iteration is upstream's execution order.
    players: BTreeMap<TrackOwner, Player>,
    /// The one `MEMACC` area every player shares; outlives each song.
    mem_acc: SharedMemAcc,
    /// Players that already ran the frame being rendered. A tick that yields
    /// holds the whole frame, exactly as it holds the later tracks of one
    /// player: the players behind it neither run nor mix until it completes,
    /// and the players ahead of it do not run again.
    ran_this_frame: Vec<TrackOwner>,
    /// Players started while the frame is held. They sit that frame out like
    /// the players that ran, but have not taken their first turn, so a fade
    /// step aimed at one waits for that turn instead of the held frame's
    /// commit.
    deferred_this_frame: Vec<TrackOwner>,
    /// A frame began, a tick yielded, and the mix has not committed. Kept
    /// apart from the players, since stopping the yielded player ends its hold
    /// on the mix without ending the frame.
    frame_held: bool,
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
            mem_acc: SharedMemAcc::default(),
            ran_this_frame: Vec::new(),
            deferred_this_frame: Vec::new(),
            frame_held: false,
        }
    }

    /// Starts `song` as `owner`'s song, replacing any song that player held.
    ///
    /// The previous song's tracks stop outright and vacate their voices
    /// (`MPlayStart`'s `TrackStop` loop, `m4a.c:640`..`:657`); voices of every
    /// other player are untouched. A header that sets reverb replaces the one
    /// shared level without clearing the ring (`m4a.c:661`..`:662`); a header
    /// that does not leaves the level alone. Started while a yielded tick
    /// holds a group frame, the new player takes its first turn in the next
    /// frame, after the held one commits its mix.
    pub fn start(&mut self, owner: TrackOwner, song: Song) {
        let frame_held = self.frame_held;
        if let Some(previous) = self.players.get_mut(&owner) {
            previous.pause(&mut self.mixer);
        }
        // Upstream's tick never yields, so a start made after a frame began
        // belongs to the next frame.
        self.ran_this_frame.retain(|&ran| ran != owner);
        if frame_held && !self.deferred_this_frame.contains(&owner) {
            self.deferred_this_frame.push(owner);
        }
        if let Some(level) = song.reverb_override() {
            self.mixer.set_reverb_level(level.min(MAX_REVERB_LEVEL));
        }
        self.players.insert(
            owner,
            Player::with_mem_acc(song, owner, self.mem_acc.clone()),
        );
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

    /// Clears `owner`'s pause bit, so its song carries on from the position
    /// [`Self::stop`] left it at (`m4aMPlayContinue`, `m4a.c:48`..`:55`,
    /// `:186`..`:189`). Nothing else changes: no track restarts, no tempo,
    /// wait or volume resets, and the voices the stop vacated stay vacant
    /// until later notes allocate new ones. A running or finished player is
    /// unaffected, and a song a terminal fade ended stays ended. Returns
    /// whether `owner` held a song.
    pub fn resume(&mut self, owner: TrackOwner) -> bool {
        let Some(player) = self.players.get_mut(&owner) else {
            return false;
        };
        player.resume();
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

    /// The admission state of `owner`'s player, or `None` if no song was ever
    /// started on it.
    #[must_use]
    pub fn player_status(&self, owner: TrackOwner) -> Option<PlayerStatus> {
        self.players.get(&owner).map(|player| PlayerStatus {
            priority: player.song.priority(),
            start_pending: player.status.start_pending,
            first_tick_pending: player.first_tick_pending,
            tracks_live: player.status.live,
            tick_suspended: player.suspended_tick.is_some(),
            paused: player.paused,
        })
    }

    /// Returns every live track of `owner`'s song to full volume, so a fade
    /// abandoned before its terminal step stops attenuating it; see
    /// [`Sequencer::restore_full_volume`]. A paused player stays paused, and
    /// an unknown `owner` is ignored.
    pub fn restore_full_volume(&mut self, owner: TrackOwner) {
        if let Some(player) = self.players.get_mut(&owner) {
            player.restore_full_volume();
        }
    }

    /// Drops `owner`'s fade steps that have not yet been taken: the one
    /// waiting on a suspended tick and the one waiting for the player's turn.
    /// A caller that replaces `owner`'s fade schedule calls this, since the
    /// replacement overwrites what the next `FadeOutBody` reads
    /// (`m4a.c:58`..`:68`, `:207`..`:229`) and upstream keeps no queue of
    /// older steps. A step already applied stays applied. An unknown `owner`
    /// is ignored.
    pub fn discard_fade_steps(&mut self, owner: TrackOwner) {
        if let Some(player) = self.players.get_mut(&owner) {
            player.discard_fade_steps();
        }
    }

    /// `m4aMPlayFadeIn`'s effect on the player itself: clears `owner`'s pause
    /// bit so its song carries on from where a stop or temporary fade left
    /// it (`m4a.c:219`..`:229`). The caller then steps the ramp from silence
    /// with [`FadeStep::Volume`]. A song an ordinary fade ended has no track
    /// left to carry on. Returns whether `owner` held a song.
    pub fn begin_fade_in(&mut self, owner: TrackOwner) -> bool {
        let Some(player) = self.players.get_mut(&owner) else {
            return false;
        };
        player.begin_fade_in();
        true
    }

    /// `m4aMPlayPanpotControl` with every track selected
    /// (`m4a.c:1314`..`:1343`): every live track of `owner`'s song takes
    /// `pan` as its `panX`, added to the track's own pan before the
    /// left/right split (`m4a.c:775`), and the next frame's post-tick pass
    /// applies it to the sounding voices. No other player changes. An unknown
    /// `owner` is ignored.
    pub fn pan_control(&mut self, owner: TrackOwner, pan: i8) {
        if let Some(player) = self.players.get_mut(&owner) {
            player.set_pan_x(pan);
        }
    }

    /// `m4aMPlayPitchControl` with every track selected
    /// (`m4a.c:1279`..`:1312`): every live track of `owner`'s song takes the
    /// signed high byte of `pitch` as its coarse `keyShiftX` and the low byte
    /// as its fine `pitX`, so the track pitch gains `pitch` in 1/256-key
    /// units on top of its tune, bend, key shift and pitch modulation
    /// (`m4a.c:791`..`:805`). The next frame's post-tick pass retunes the
    /// sounding voices without retriggering them. A song still waiting for
    /// its first tick loses the value to that tick unless
    /// [`Self::init_immediately`] ran first (`m4a_1.s:1214`..`:1227`). No
    /// other player changes. An unknown `owner` is ignored.
    pub fn pitch_control(&mut self, owner: TrackOwner, pitch: i16) {
        if let Some(player) = self.players.get_mut(&owner) {
            player.set_pitch_x(pitch);
        }
    }

    /// `m4aMPlayVolumeControl` with every track selected
    /// (`m4a.c:1245`..`:1277`): every live track of `owner`'s song takes
    /// `volume / 4` as its `volX`. A fade step overwrites it. An unknown
    /// `owner` is ignored.
    pub fn volume_control(&mut self, owner: TrackOwner, volume: u16) {
        if let Some(player) = self.players.get_mut(&owner) {
            player.set_volume_x(volume);
        }
    }

    /// `m4aMPlayImmInit` (`m4a.c:232`..`:255`): initialises the tracks of
    /// `owner`'s song that have not yet had their first tick, ahead of that
    /// tick, so a control written next survives it. Clearing their `START`
    /// flag also ends the song's protection from replacement
    /// (`m4a.c:622`..`:628`). A song already ticking and an unknown `owner`
    /// are ignored.
    pub fn init_immediately(&mut self, owner: TrackOwner) {
        if let Some(player) = self.players.get_mut(&owner) {
            player.init_pending_tracks();
        }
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
        self.render_frame_with_fade(out, None::<(TrackOwner, FadeStep)>);
    }

    /// [`Self::render_frame`] with one player's fade step: `fade` names the
    /// player and the [`FadeStep`] it takes before this frame's tick
    /// (`m4a_1.s:1152`..`:1169`). A bare `u8` is the single-player
    /// convention: the `volX` its tracks take, where `0` is the terminal step
    /// of an ordinary fade and pauses that player outright. No other
    /// player's volume or tick changes, and a paused player takes no step.
    ///
    /// Any other step applies at that player's turn, just before it advances
    /// (`FadeOutBody` runs inside the player's own `MPlayMain`, after the
    /// players ahead of it, `m4a_1.s:1140`..`:1144`, `:1163`), so a terminal
    /// step still holds its voices while earlier players allocate. If an
    /// earlier player's tick yields first, the step waits for the resumed
    /// frame to reach that player (the latest step wins).
    ///
    /// A step for a player whose tick is suspended, or that already ran in
    /// the frame being resumed, waits (the latest step wins) and applies
    /// after the group commits its mix, so a terminal step cannot silence a
    /// tick whose first mix has not happened yet; see
    /// [`Sequencer::render_frame_with_fade`]. A player started while a yielded
    /// tick held the frame sits that frame out without having run, so its step
    /// waits for its first turn in the next frame. A step for an owner with no
    /// song is ignored.
    ///
    /// A step handed to a stopped player is ignored, as its `MPlayMain`
    /// returns before `FadeOutBody` (`m4a_1.s:1154`..`:1157`). A step that
    /// was already waiting when [`Self::stop`] paused the player is kept, and
    /// applies once [`Self::resume`] lets the player run again.
    ///
    /// # Panics
    ///
    /// Panics if `out.len() != Self::FRAME_SAMPLES`.
    pub fn render_frame_with_fade(
        &mut self,
        out: &mut [f32],
        fade: Option<(TrackOwner, impl Into<FadeStep>)>,
    ) {
        if let Some((owner, step)) = fade {
            let step = step.into();
            let ran = self.ran_this_frame.contains(&owner);
            if let Some(player) = self.players.get_mut(&owner).filter(|p| p.takes_fade_step()) {
                if step == FadeStep::Idle {
                    // Nothing to apply, and no earlier step to replace.
                } else if ran || player.holds_mix() {
                    player.defer_fade_step(step);
                } else {
                    player.turn_fade = Some(step);
                }
            }
        }
        self.render_group_frame(out, None);
    }

    /// [`Self::render_frame`] with `owner`'s fade schedule: `schedule` is the
    /// caller's `FadeOutBody` counter, and it runs once, only when `owner`
    /// begins a new `MPlayMain` this frame: not paused, no suspended tick to
    /// resume, and not already run in the frame being resumed
    /// (`m4a_1.s:1154`..`:1169`). It runs at the player's turn, after the
    /// players ahead of it, and its step applies there before the tick. A
    /// call that resumes an earlier player's yielded tick, or `owner`'s own,
    /// does not run it, so the schedule counts game frames in which the player
    /// took its turn and never host calls.
    ///
    /// # Panics
    ///
    /// Panics if `out.len() != Self::FRAME_SAMPLES`.
    pub fn render_frame_with_schedule(
        &mut self,
        out: &mut [f32],
        owner: TrackOwner,
        mut schedule: impl FnMut() -> FadeStep,
    ) {
        self.render_group_frame(out, Some((owner, &mut schedule)));
    }

    fn render_group_frame(
        &mut self,
        out: &mut [f32],
        mut schedule: Option<(TrackOwner, &mut dyn FnMut() -> FadeStep)>,
    ) {
        assert_eq!(
            out.len(),
            Self::FRAME_SAMPLES,
            "render_frame expects one frame of interleaved stereo",
        );
        for (&owner, player) in &mut self.players {
            if self.ran_this_frame.contains(&owner) || self.deferred_this_frame.contains(&owner) {
                continue;
            }
            if let Some((scheduled, step)) = schedule.as_mut() {
                if *scheduled == owner && player.takes_new_turn() {
                    let step = step();
                    if step != FadeStep::Idle {
                        player.turn_fade = Some(step);
                    }
                }
            }
            player.apply_turn_fade(&mut self.mixer);
            player.advance_frame(&mut self.mixer);
            if player.holds_mix() {
                self.frame_held = true;
                out.fill(0.0);
                return;
            }
            self.ran_this_frame.push(owner);
        }
        self.ran_this_frame.clear();
        self.deferred_this_frame.clear();
        self.frame_held = false;
        self.mixer.mix_frame(out);
        for player in self.players.values_mut() {
            player.apply_pending_fade(&mut self.mixer);
        }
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

#[cfg(test)]
#[path = "multi_status_tests.rs"]
mod status_tests;

#[cfg(test)]
#[path = "fade_tests.rs"]
mod fade_tests;

#[cfg(test)]
#[path = "fade_turn_tests.rs"]
mod fade_turn_tests;

#[cfg(test)]
#[path = "pitch_control_tests.rs"]
mod pitch_control_tests;
