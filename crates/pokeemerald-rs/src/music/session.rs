//! The application-owned music session: every music player through one
//! output.
//!
//! One [`MusicSession`] holds the background-music player and the three
//! effect players (`gMPlayTable`, `sound/music_player_table.inc`) in one
//! [`MultiSequencer`] and one [`OutputPump`]: each game frame advances every
//! player and pushes one mixed frame into one ring. A song starts on the
//! player its packed assignment names (`m4aSongNumStart`, `m4a.c:107`-`:115`)
//! and replaces that player's song only when `MPlayStart`'s admission test
//! allows it (`m4a.c:611`-`:665`).
//!
//! Activity is read from player status ([`SlotActivity`]), never from the
//! ring: a finished song stays [`SlotActivity::Complete`] until it is started
//! again, and the session never restarts one on its own, so a finite effect
//! plays once. Draining the ring is a separate question,
//! [`MusicSession::drained`], asked only once nothing is [`busy`](
//! MusicSession::is_busy).
//!
//! A fanfare suspends the background player and counts game frames in one
//! task the session owns: [`MusicSession::play_fanfare`] stops the music and
//! starts the song, and the frame after the counter reaches zero continues
//! the music where it stopped (`sound.c:180`-`:255`). Task activity
//! ([`MusicSession::is_fanfare_task_inactive`]) is neither the fanfare
//! song's activity nor [`MusicSession::drained`].
//!
//! Fade is the title's single step schedule on the background player
//! ([`MusicSession::fade_out_bgm`]); general fade, pan and cry controls
//! belong to their own seams.

use assets::AssetPack;
use audio::{MultiSequencer, PlayerStatus, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES};
use platform::{AudioOutput, PlatformError};

use super::fanfare::FanfareId;
use super::output::OutputPump;
use super::player::FadeOut;
use super::routing::{load_cue_from_pack, ResolvedCue, SessionSlot};
use super::{MusicContext, MusicError};

/// Whether a start request replaced its player's song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum StartOutcome {
    /// The song is now the player's song.
    Started,
    /// `MPlayStart`'s admission test refused it: the player's song is
    /// guarded by priority and outranks the request. Nothing changed.
    Rejected,
}

/// What one music player is doing, from its status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotActivity {
    /// No song was ever started on the player.
    Vacant,
    /// A song is waiting for its first tick or has live tracks.
    Playing,
    /// Every track ended and the song stays complete until started again.
    Complete,
    /// The player was stopped, or its fade reached silence.
    Stopped,
}

/// A packed sound effect a screen asks the session to play, by its song
/// table name (`include/constants/songs.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundEffectCue(&'static str);

impl SoundEffectCue {
    /// `SE_SELECT`.
    pub const SELECT: Self = Self("se_select");
    /// `SE_FAILURE`.
    pub const FAILURE: Self = Self("se_failure");
    /// `SE_LEDGE`.
    pub const LEDGE: Self = Self("se_ledge");
    /// `SE_WIN_OPEN`.
    pub const WIN_OPEN: Self = Self("se_win_open");
    /// `SE_BALL`.
    pub const BALL: Self = Self("se_ball");

    /// The packed song name, as `audio/song/<name>` in the pack.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

/// Every music player of the application, advanced and mixed together into
/// one audio-output ring.
pub struct MusicSession {
    mixer: MultiSequencer,
    pump: OutputPump,
    /// The title's fade on the background player.
    bgm_fade: Option<FadeOut>,
    /// `Task_Fanfare` and `sFanfareCounter` in one value (`sound.c:24`,
    /// `:240`-`:262`): `None` is no task, `Some(n)` a task with `n` frames
    /// left. At `Some(0)` the task still exists and completes on its next
    /// call. The application's task list holds no other state of it, so the
    /// session owns the lifecycle.
    fanfare_task: Option<u16>,
}

impl MusicSession {
    /// Starts `cue` on its player, prefills the output ring and starts the
    /// output. Songs without a reverb override use zero; use
    /// [`Self::start_with_context`] to inherit session state.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] if the output refuses to start.
    pub fn start(cue: ResolvedCue, output: AudioOutput) -> Result<Self, PlatformError> {
        Self::start_with_context(&mut MusicContext::new(), cue, output)
    }

    /// Starts `cue` with its reverb override or the session's inherited
    /// level. The resolved level updates `context` after the output starts.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] if the output refuses to start.
    pub fn start_with_context(
        context: &mut MusicContext,
        cue: ResolvedCue,
        output: AudioOutput,
    ) -> Result<Self, PlatformError> {
        Self::start_with_context_and_starter(context, cue, output, AudioOutput::start)
    }

    /// Loads `song_name` from `pack`, opens the output, and starts it.
    ///
    /// # Errors
    ///
    /// Returns [`MusicError`] when the cue is missing or malformed or the
    /// audio output fails; the output is not opened for a cue that fails to
    /// load.
    pub fn start_from_pack_with_context(
        context: &mut MusicContext,
        pack: &AssetPack,
        song_name: &str,
        open_audio: impl FnOnce() -> Result<AudioOutput, PlatformError>,
    ) -> Result<Self, MusicError> {
        let cue = load_cue_from_pack(pack, song_name)?;
        let output = open_audio()?;
        Self::start_with_context(context, cue, output).map_err(MusicError::from)
    }

    pub(super) fn start_with_context_and_starter(
        context: &mut MusicContext,
        cue: ResolvedCue,
        output: AudioOutput,
        start_output: impl FnOnce(&mut AudioOutput) -> Result<(), PlatformError>,
    ) -> Result<Self, PlatformError> {
        let slot = cue.slot();
        let song = cue.into_song();
        let reverb_level = song.reverb_override().unwrap_or(context.master_reverb);
        let mut mixer =
            MultiSequencer::with_config(DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES, reverb_level);
        mixer.start(slot.owner(), song);
        let pump = OutputPump::start(output, |frame| mixer.render_frame(frame), start_output)?;
        context.master_reverb = reverb_level;
        Ok(Self {
            mixer,
            pump,
            bgm_fade: None,
            fanfare_task: None,
        })
    }

    /// Starts `cue` on the player its packed assignment names, if that player
    /// admits it. Renders nothing and opens no output.
    ///
    /// A song replaces the player's song when the player is not guarded by
    /// priority (background music and the special effect player), when it
    /// holds no running song, or when the held song's priority is not above
    /// the new one's; equal priority replaces (`MPlayStart`, `m4a.c:622`
    /// -`:628`). A refused request changes nothing, including `context`.
    pub fn start_cue(&mut self, context: &mut MusicContext, cue: ResolvedCue) -> StartOutcome {
        let slot = cue.slot();
        if !self.admits(slot, cue.song().priority()) {
            return StartOutcome::Rejected;
        }
        let song = cue.into_song();
        if let Some(level) = song.reverb_override() {
            context.master_reverb = level;
        }
        self.mixer.start(slot.owner(), song);
        if slot == SessionSlot::Bgm {
            self.bgm_fade = None;
        }
        self.pump.reset_drain_wait();
        StartOutcome::Started
    }

    /// Plays a packed sound effect: the typed seam screens call, through the
    /// same routing and admission as every cue (`PlaySE` is
    /// `m4aSongNumStart`, `sound.c:572`-`:575`).
    ///
    /// # Errors
    ///
    /// [`MusicError::MissingCue`] when the pack has no such effect, and the
    /// other [`MusicError`]s of [`load_cue_from_pack`]. The session is
    /// unchanged on error.
    pub fn play_sound_effect(
        &mut self,
        context: &mut MusicContext,
        pack: &AssetPack,
        effect: SoundEffectCue,
    ) -> Result<StartOutcome, MusicError> {
        let cue = load_cue_from_pack(pack, effect.name())?;
        Ok(self.start_cue(context, cue))
    }

    /// Plays `fanfare` over a suspended background player (`PlayFanfare`,
    /// `sound.c:180`-`:187`, `:213`-`:229`): stops the background music
    /// where it is, sets the task's count to the fanfare's duration, requests
    /// the song through the same routing and admission as every cue, and
    /// makes sure one task exists. A request while the task runs restarts
    /// the count on that task. Renders nothing and opens no output.
    ///
    /// A refused song still leaves the music suspended and the task running,
    /// as upstream stops the music before it asks for the song.
    ///
    /// # Errors
    ///
    /// [`MusicError::MissingCue`] when the pack lacks the fanfare's song, and
    /// the other [`MusicError`]s of [`load_cue_from_pack`]. The session is
    /// unchanged on error.
    pub fn play_fanfare(
        &mut self,
        context: &mut MusicContext,
        pack: &AssetPack,
        fanfare: FanfareId,
    ) -> Result<StartOutcome, MusicError> {
        let cue = load_cue_from_pack(pack, fanfare.name())?;
        Ok(self.start_fanfare_cue(context, cue, fanfare.frames()))
    }

    /// The body of [`Self::play_fanfare`] for an already resolved song.
    pub(super) fn start_fanfare_cue(
        &mut self,
        context: &mut MusicContext,
        cue: ResolvedCue,
        frames: u16,
    ) -> StartOutcome {
        let _ = self.mixer.stop(SessionSlot::Bgm.owner());
        self.fanfare_task = Some(frames);
        self.start_cue(context, cue)
    }

    /// `IsFanfareTaskInactive` (`sound.c:231`-`:236`): whether no fanfare
    /// task is waiting to continue the background music.
    #[must_use]
    pub fn is_fanfare_task_inactive(&self) -> bool {
        self.fanfare_task.is_none()
    }

    /// One call of `Task_Fanfare` (`sound.c:238`-`:252`): a nonzero count
    /// drops by one; at zero the background music continues and the task
    /// ends.
    fn run_fanfare_task(&mut self) {
        match self.fanfare_task {
            None => {}
            Some(0) => {
                let _ = self.mixer.resume(SessionSlot::Bgm.owner());
                self.fanfare_task = None;
            }
            Some(left) => self.fanfare_task = Some(left - 1),
        }
    }

    /// `MPlayStart`'s admission test for a song of `priority` on `slot`
    /// (`m4a.c:622`-`:628`).
    fn admits(&self, slot: SessionSlot, priority: u8) -> bool {
        if !slot.priority_guarded() {
            return true;
        }
        let Some(held) = self.mixer.player_status(slot.owner()) else {
            return true;
        };
        let settled = !held.start_pending && (!held.has_track_status() || held.paused);
        settled || held.priority <= priority
    }

    /// Renders every player's frame, mixes them, and queues the one mixed
    /// frame.
    ///
    /// A player whose song finished is left finished: nothing restarts it. A
    /// song the title fade's terminal step paused stays stopped, and the
    /// shared mixer keeps rendering its reverb tail.
    pub fn advance_frame(&mut self) {
        // The frame's tasks run before its audio is mixed (`main.c:153`
        // -`:167`), so a fanfare's completion lets the music tick this frame.
        self.run_fanfare_task();
        // MPlayMain advances FadeOutBody before this frame's tick, but only
        // for a player that is not paused (`m4a_1.s:1154`-`:1167`), and a
        // finished fade is disabled (`m4a.c:698`-`:701`, `:742`).
        let bgm_paused = self.status(SessionSlot::Bgm).is_some_and(|s| s.paused);
        let fade = self
            .bgm_fade
            .as_mut()
            .filter(|fade| !bgm_paused && !fade.finished)
            .map(|fade| (SessionSlot::Bgm.owner(), fade.step()));
        let mut buffer = [0.0_f32; MultiSequencer::FRAME_SAMPLES];
        self.mixer.render_frame_with_fade(&mut buffer, fade);
        self.pump.push(&buffer);
    }

    /// Starts an `m4aMPlayFadeOut`-scheduled fade of the background player
    /// with `speed` frames per step (`m4a.c:692`-`:756`). A zero speed is
    /// treated as one; calling this during a fade does not restart it.
    pub fn fade_out_bgm(&mut self, speed: u16) {
        if self.bgm_fade.is_none() {
            self.bgm_fade = Some(FadeOut::new(speed));
        }
    }

    /// Cancels an in-progress background fade, so the next
    /// [`Self::advance_frame`] renders it at full volume again. A no-op with
    /// no fade active.
    pub fn cancel_bgm_fade(&mut self) {
        if self.bgm_fade.take().is_some() {
            self.mixer.restore_full_volume(SessionSlot::Bgm.owner());
        }
    }

    /// Whether the background fade has reached silence.
    #[must_use]
    pub fn bgm_fade_finished(&self) -> bool {
        self.bgm_fade.is_some_and(|fade| fade.finished)
    }

    /// What `slot`'s player is doing, read from its status and not from the
    /// output ring.
    #[must_use]
    pub fn slot_activity(&self, slot: SessionSlot) -> SlotActivity {
        let Some(status) = self.mixer.player_status(slot.owner()) else {
            return SlotActivity::Vacant;
        };
        if status.paused {
            SlotActivity::Stopped
        } else if status.is_running() {
            SlotActivity::Playing
        } else {
            SlotActivity::Complete
        }
    }

    /// Stops `slot`'s player (`m4aMPlayStop`); returns whether it held a
    /// song. Its status stays [`SlotActivity::Stopped`] until it is started
    /// again.
    pub fn stop_slot(&mut self, slot: SessionSlot) -> bool {
        self.mixer.stop(slot.owner())
    }

    /// `IsBGMPlaying` (`sound.c:615`-`:622`).
    #[must_use]
    pub fn is_bgm_playing(&self) -> bool {
        self.track_running(SessionSlot::Bgm)
    }

    /// `IsSEPlaying` (`sound.c:606`-`:613`): whether the first two effect
    /// players are not both paused and either has track status. The
    /// special effect player is not read; see [`Self::is_special_se_playing`].
    ///
    /// A player's pause bit is also set while it holds no song (`MPlayOpen`,
    /// `m4a.c:586`) and once a tick finds no live track (`m4a_1.s:1345`
    /// -`:1349`), not only after a stop or fade.
    #[must_use]
    pub fn is_se_playing(&self) -> bool {
        let live = |slot| self.status(slot).is_some_and(PlayerStatus::reads_track_bit);
        !(self.pause_bit(SessionSlot::Se1) && self.pause_bit(SessionSlot::Se2))
            && (live(SessionSlot::Se1) || live(SessionSlot::Se2))
    }

    /// `IsSpecialSEPlaying` (`sound.c:624`-`:631`): the third effect player.
    #[must_use]
    pub fn is_special_se_playing(&self) -> bool {
        self.track_running(SessionSlot::Se3)
    }

    /// Whether any of the three effect players is playing, for a caller that
    /// waits on every effect it started whichever player its cue routed to.
    #[must_use]
    pub fn is_any_effect_playing(&self) -> bool {
        [SessionSlot::Se1, SessionSlot::Se2, SessionSlot::Se3]
            .into_iter()
            .any(|slot| self.slot_activity(slot) == SlotActivity::Playing)
    }

    /// Whether another [`Self::advance_frame`] would still do audible work:
    /// a player is playing, a fanfare task still holds the background music
    /// suspended, or the shared mixer's tails (a voice in release, the reverb
    /// ring's delayed samples) still ring down. Cutting rendering
    /// short while this holds truncates what the player is still saying.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.fanfare_task.is_some()
            || SessionSlot::ALL
                .into_iter()
                .any(|slot| self.slot_activity(slot) == SlotActivity::Playing)
            || self.mixer.is_sounding()
    }

    /// Whether the shared mixer still renders a finite tail with no track
    /// ticking.
    #[must_use]
    pub fn tail_sounding(&self) -> bool {
        self.mixer.is_sounding()
    }

    /// Whether it is now safe to drop this session, which closes the output
    /// stream where it stands; see [`OutputPump::drained`] for the wait.
    #[must_use]
    pub fn drained(&mut self) -> bool {
        self.pump.drained()
    }

    /// Returns the number of samples replaced with silence after an underrun.
    #[must_use]
    pub fn underruns(&self) -> u64 {
        self.pump.underruns()
    }

    /// Returns the number of rendered samples dropped because the ring was full.
    #[must_use]
    pub fn overruns(&self) -> u64 {
        self.pump.overruns()
    }

    /// Returns whether the audio output is running.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.pump.is_running()
    }

    fn status(&self, slot: SessionSlot) -> Option<PlayerStatus> {
        self.mixer.player_status(slot.owner())
    }

    /// `MUSICPLAYER_STATUS_PAUSE`: stopped or faded out, never given a song,
    /// or finished with every track (the status a tick without live tracks
    /// stores). A song still waiting for its first tick has status zero,
    /// tracks or none.
    fn pause_bit(&self, slot: SessionSlot) -> bool {
        self.status(slot).is_none_or(|status| {
            status.paused || !(status.first_tick_pending || status.has_track_status())
        })
    }

    fn track_running(&self, slot: SessionSlot) -> bool {
        self.status(slot)
            .is_some_and(PlayerStatus::reads_as_playing)
    }
}

#[cfg(test)]
impl SessionSlot {
    pub(crate) fn owner_for_test(self) -> audio::mixer::TrackOwner {
        self.owner()
    }
}

#[cfg(test)]
impl MusicSession {
    pub(crate) fn drain_null_for_test(&mut self, out: &mut [f32]) {
        self.pump.drain_null_for_test(out);
    }

    pub(crate) fn ring_free_for_test(&self) -> usize {
        self.pump.ring_free_for_test()
    }
}
