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
//! song's activity nor [`MusicSession::drained`]. A caller that waits the
//! fanfare out itself starts it without the task
//! ([`MusicSession::play_fanfare_without_task`]) and counts the shared
//! counter down with [`MusicSession::wait_fanfare`], which continues the
//! suspended music or, with `stop`, replaces it with silence.
//!
//! The background player carries one fade schedule (`fadeOC`, `fadeOI` and
//! `fadeOV`, `m4a.c:692`-`:776`): an ordinary fade-out
//! ([`MusicSession::fade_out_bgm`]), a temporary fade-out that keeps the song
//! for a later continue ([`MusicSession::fade_out_bgm_temporarily`]) and a
//! fade-in ([`MusicSession::fade_in_bgm`], [`MusicSession::fade_in_new_bgm`]).
//! The effect players take a per-player pan ([`EffectPlayers`],
//! [`MusicSession::pan_effects`]) that the background player never sees.
//! The schedule does not step while a fanfare holds the player stopped and
//! carries on once the music continues. Cry controls belong to their own
//! seam.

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

/// The packed name of `MUS_DUMMY`, the silent song `WaitFanfare(TRUE)` starts
/// on the background player (`song_table.inc:9`).
const SILENCE_SONG: &str = "mus_dummy";

/// What one [`MusicSession::wait_fanfare`] call found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum FanfareWait {
    /// The counter was nonzero and dropped by one (`FALSE`).
    Waiting,
    /// The counter was zero, and the background music was continued or
    /// replaced (`TRUE`).
    Finished,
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

/// The effect players a pan addresses (`sound.c:577`-`:604`). Pan never
/// reaches the background player or the special effect player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectPlayers {
    /// `gMPlayInfo_SE1` alone (`PlaySE1WithPanning`).
    Se1,
    /// `gMPlayInfo_SE2` alone (`PlaySE2WithPanning`).
    Se2,
    /// Both ordinary effect players (`PlaySE12WithPanning`,
    /// `SE12PanpotControl`).
    Se1AndSe2,
}

impl EffectPlayers {
    fn slots(self) -> &'static [SessionSlot] {
        match self {
            Self::Se1 => &[SessionSlot::Se1],
            Self::Se2 => &[SessionSlot::Se2],
            Self::Se1AndSe2 => &[SessionSlot::Se1, SessionSlot::Se2],
        }
    }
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
    /// The fade schedule of the background player.
    bgm_fade: Option<FadeOut>,
    /// `sFanfareCounter` (`sound.c:24`): the one count both `Task_Fanfare`
    /// and [`MusicSession::wait_fanfare`] decrement. At zero the next call
    /// completes instead of counting.
    fanfare_counter: u16,
    /// Whether `Task_Fanfare` exists (`sound.c:238`-`:262`). The application's
    /// task list holds no other state of it, so the session owns the
    /// lifecycle. A fanfare started without the task leaves it `false`.
    fanfare_task: bool,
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
            fanfare_counter: 0,
            fanfare_task: false,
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
        let outcome = self.start_fanfare_cue_without_task(context, cue, frames);
        self.fanfare_task = true;
        outcome
    }

    /// Starts `fanfare` the way `PlayFanfareByFanfareNum` does and creates no
    /// task (`sound.c:180`-`:187`): stops the background music where it is,
    /// sets the counter to the fanfare's duration and requests the song
    /// through the same routing and admission as every cue. The caller then
    /// counts the wait out with [`Self::wait_fanfare`]; no frame does it.
    /// Renders nothing and opens no output.
    ///
    /// A request while a task runs restarts the count the task reads too, as
    /// both use one counter. A refused song still leaves the music suspended
    /// and the counter set.
    ///
    /// # Errors
    ///
    /// [`MusicError::MissingCue`] when the pack lacks the fanfare's song, and
    /// the other [`MusicError`]s of [`load_cue_from_pack`]. The session is
    /// unchanged on error.
    pub fn play_fanfare_without_task(
        &mut self,
        context: &mut MusicContext,
        pack: &AssetPack,
        fanfare: FanfareId,
    ) -> Result<StartOutcome, MusicError> {
        let cue = load_cue_from_pack(pack, fanfare.name())?;
        Ok(self.start_fanfare_cue_without_task(context, cue, fanfare.frames()))
    }

    /// The body of [`Self::play_fanfare_without_task`] for an already resolved
    /// song.
    pub(super) fn start_fanfare_cue_without_task(
        &mut self,
        context: &mut MusicContext,
        cue: ResolvedCue,
        frames: u16,
    ) -> StartOutcome {
        let _ = self.mixer.stop(SessionSlot::Bgm.owner());
        self.fanfare_counter = frames;
        self.start_cue(context, cue)
    }

    /// One call of `WaitFanfare` (`sound.c:189`-`:205`), for a caller that
    /// started its fanfare with [`Self::play_fanfare_without_task`]. A nonzero
    /// counter drops by one and the call reports [`FanfareWait::Waiting`].
    /// At zero the call reports [`FanfareWait::Finished`] and settles the
    /// suspended background music: without `stop` it continues from where the
    /// fanfare stopped it; with `stop` it starts the silent `MUS_DUMMY` on the
    /// background player instead, which replaces the song, so the old one
    /// never plays again.
    ///
    /// Past the end every call finishes again and repeats its effect. The
    /// counter is shared with the fanfare task, if one runs. Renders nothing
    /// and opens no output; the silent song is looked up only when a call
    /// with `stop` finishes.
    ///
    /// # Errors
    ///
    /// [`MusicError::MissingCue`] when a finishing call with `stop` finds no
    /// `mus_dummy` in the pack, and the other [`MusicError`]s of
    /// [`load_cue_from_pack`]. The session is unchanged on error.
    pub fn wait_fanfare(
        &mut self,
        context: &mut MusicContext,
        pack: &AssetPack,
        stop: bool,
    ) -> Result<FanfareWait, MusicError> {
        self.wait_fanfare_with(context, stop, || load_cue_from_pack(pack, SILENCE_SONG))
    }

    /// The body of [`Self::wait_fanfare`] for a silent song resolved on
    /// demand.
    pub(super) fn wait_fanfare_with(
        &mut self,
        context: &mut MusicContext,
        stop: bool,
        silence: impl FnOnce() -> Result<ResolvedCue, MusicError>,
    ) -> Result<FanfareWait, MusicError> {
        if self.fanfare_counter > 0 {
            self.fanfare_counter -= 1;
            return Ok(FanfareWait::Waiting);
        }
        if stop {
            // The background player is not guarded by priority, so the
            // silent song always replaces the suspended one; the request
            // outcome carries nothing the caller can act on.
            let _ = self.start_cue(context, silence()?);
        } else {
            let _ = self.mixer.resume(SessionSlot::Bgm.owner());
        }
        Ok(FanfareWait::Finished)
    }

    /// `IsFanfareTaskInactive` (`sound.c:231`-`:236`): whether no fanfare
    /// task is waiting to continue the background music.
    #[must_use]
    pub fn is_fanfare_task_inactive(&self) -> bool {
        !self.fanfare_task
    }

    /// One call of `Task_Fanfare` (`sound.c:238`-`:252`): a nonzero count
    /// drops by one; at zero the background music continues and the task
    /// ends.
    fn run_fanfare_task(&mut self) {
        if !self.fanfare_task {
            return;
        }
        if self.fanfare_counter > 0 {
            self.fanfare_counter -= 1;
        } else {
            let _ = self.mixer.resume(SessionSlot::Bgm.owner());
            self.fanfare_task = false;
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
        // for a player that is not paused and is not resuming a yielded
        // tick (`m4a_1.s:1154`-`:1169`): the group runs the schedule at that
        // turn, so a frame spent finishing an earlier tick takes no step.
        let mut buffer = [0.0_f32; MultiSequencer::FRAME_SAMPLES];
        match self.bgm_fade.as_mut() {
            Some(fade) => {
                self.mixer.render_frame_with_schedule(
                    &mut buffer,
                    SessionSlot::Bgm.owner(),
                    || fade.step(),
                );
            }
            None => self.mixer.render_frame(&mut buffer),
        }
        self.pump.push(&buffer);
    }

    /// Starts an `m4aMPlayFadeOut`-scheduled fade of the background player
    /// with `speed` frames per step (`m4a.c:692`-`:756`). A zero speed is
    /// disabled: `FadeOutBody` returns on a zero interval (`m4a.c:698`-`:701`),
    /// so nothing steps and nothing finishes.
    ///
    /// Replaces any fade the background player is running, an ordinary
    /// fade-out included: `MPlayFadeOut` reseeds `fadeOC`, `fadeOI` and
    /// `fadeOV` on every call (`m4a.c:58`-`:68`), so the ramp restarts from
    /// full volume at the new speed. The credits rely on it: a key press
    /// asks for speed 4 over a running speed-8 fade (`credits.c:674`-`:683`).
    /// A caller that repeats one request every frame guards it with
    /// [`Self::has_ordinary_bgm_fade_out`].
    pub fn fade_out_bgm(&mut self, speed: u16) {
        self.replace_bgm_fade(FadeOut::new(speed));
    }

    /// Whether the background player holds an ordinary fade-out with a
    /// nonzero speed, stepping or finished. A disabled (zero-speed) one, a
    /// temporary fade-out and a fade-in are all `false`.
    #[must_use]
    pub fn has_ordinary_bgm_fade_out(&self) -> bool {
        self.bgm_fade.is_some_and(FadeOut::is_ordinary_out)
    }

    /// `FadeOutBGMTemporarily` (`sound.c:271`-`:274`, `m4aMPlayFadeOutTemporarily`
    /// `m4a.c:207`-`:217`): the same ramp as [`Self::fade_out_bgm`], but its
    /// terminal step only stops the tracks and sets the pause bit, so the
    /// song keeps its position and [`Self::fade_in_bgm`] carries on from it.
    /// It takes one more step than an ordinary fade: `fadeOV` keeps a
    /// kind bit, so the sixteenth step leaves `volX` at zero and the
    /// seventeenth is the terminal one.
    ///
    /// Replaces any fade the background player is running, as upstream
    /// overwrites `fadeOC`, `fadeOI` and `fadeOV`. A zero speed disables the
    /// fade (`m4a.c:698`-`:701`).
    pub fn fade_out_bgm_temporarily(&mut self, speed: u16) {
        self.replace_bgm_fade(FadeOut::temporary(speed));
    }

    /// Installs `fade` in place of the background player's schedule. The old
    /// schedule's steps the player has not yet taken go with it: upstream's
    /// replacement overwrites the counter, interval and volume the next
    /// `FadeOutBody` reads (`m4a.c:58`-`:68`, `:207`-`:229`) and keeps no queue
    /// of older steps. A step already applied stays applied.
    fn replace_bgm_fade(&mut self, fade: FadeOut) {
        self.mixer.discard_fade_steps(SessionSlot::Bgm.owner());
        self.bgm_fade = Some(fade);
    }

    /// `FadeInBGM` (`sound.c:285`-`:288`, `m4aMPlayFadeIn` `m4a.c:219`-`:229`):
    /// clears the background player's pause bit at once and ramps `volX` up
    /// from zero to full in sixteen steps of `speed` frames. A song stopped by
    /// a temporary fade carries on from where it stopped; a song an ordinary
    /// fade ended has no track left to carry on. Until the first step the
    /// tracks keep the `volX` they had.
    ///
    /// Replaces any fade the background player is running. A zero speed still
    /// clears the pause bit but leaves the ramp disabled, so the tracks keep
    /// their `volX` (`m4a.c:224`-`:227`, `:698`-`:701`).
    pub fn fade_in_bgm(&mut self, speed: u16) {
        let _ = self.mixer.begin_fade_in(SessionSlot::Bgm.owner());
        self.bgm_fade = Some(FadeOut::fade_in(speed));
        // The resumed song queues new audio, so an earlier drain no longer
        // holds.
        self.pump.reset_drain_wait();
    }

    /// `FadeInNewBGM` (`sound.c:258`-`:269`): starts `cue` through the same
    /// routing and admission as every cue, initialises its tracks ahead of
    /// their first tick, silences the background player's `volX`, stops the
    /// song it just started and fades the background player in. The song
    /// therefore begins at its first command, silent, and rises to full
    /// volume over sixteen steps of `speed` frames.
    ///
    /// Renders nothing and opens no output. A zero speed leaves the song
    /// running silent with no ramp.
    pub fn fade_in_new_bgm(
        &mut self,
        context: &mut MusicContext,
        cue: ResolvedCue,
        speed: u16,
    ) -> StartOutcome {
        let slot = cue.slot();
        let outcome = self.start_cue(context, cue);
        let bgm = SessionSlot::Bgm.owner();
        self.mixer.init_immediately(bgm);
        self.mixer.volume_control(bgm, 0);
        if outcome == StartOutcome::Started {
            // `m4aSongNumStop` stops a player only while it still holds
            // that song.
            let _ = self.mixer.stop(slot.owner());
        }
        self.fade_in_bgm(speed);
        outcome
    }

    /// `IsBGMPausedOrStopped` (`sound.c:276`-`:283`): the background player's
    /// pause bit is set, or it has no track status. What the `fadeoutbgm`
    /// script command waits on after a temporary fade-out.
    #[must_use]
    pub fn is_bgm_paused_or_stopped(&self) -> bool {
        self.pause_bit(SessionSlot::Bgm)
            || !self
                .status(SessionSlot::Bgm)
                .is_some_and(PlayerStatus::reads_track_bit)
    }

    /// `SE12PanpotControl` and its single-player forms
    /// (`m4aMPlayPanpotControl`, `m4a.c:1314`-`:1343`; `sound.c:600`-`:604`):
    /// every live track of the addressed effect players takes `pan` as its
    /// `panX`, added to the track's own pan before the left/right split
    /// (`m4a.c:775`), and the sounding voices follow on the next
    /// [`Self::advance_frame`]. The background player and the effect players
    /// not addressed are untouched. The pan lasts as long as the addressed
    /// song: the next song a player starts begins centred.
    ///
    /// A song that has not yet had its first tick is initialised by that
    /// tick, which discards the pan; use [`Self::start_cue_with_pan`] for a
    /// song started this frame.
    pub fn pan_effects(&mut self, players: EffectPlayers, pan: i8) {
        for slot in players.slots() {
            self.mixer.pan_control(slot.owner(), pan);
        }
    }

    /// `PlaySE12WithPanning`, `PlaySE1WithPanning` and `PlaySE2WithPanning`
    /// (`sound.c:577`-`:598`) for an already resolved cue: starts it as
    /// [`Self::start_cue`] does, then initialises and pans the addressed
    /// effect players. Those players are the caller's choice and not the
    /// cue's routing, and a refused start still pans whatever they hold, as
    /// upstream does.
    pub fn start_cue_with_pan(
        &mut self,
        context: &mut MusicContext,
        cue: ResolvedCue,
        players: EffectPlayers,
        pan: i8,
    ) -> StartOutcome {
        let outcome = self.start_cue(context, cue);
        for slot in players.slots() {
            self.mixer.init_immediately(slot.owner());
            self.mixer.pan_control(slot.owner(), pan);
        }
        outcome
    }

    /// [`Self::start_cue_with_pan`] for a packed sound effect, as
    /// [`Self::play_sound_effect`] is for [`Self::start_cue`].
    ///
    /// # Errors
    ///
    /// [`MusicError::MissingCue`] when the pack has no such effect, and the
    /// other [`MusicError`]s of [`load_cue_from_pack`]. The session is
    /// unchanged on error.
    pub fn play_sound_effect_with_pan(
        &mut self,
        context: &mut MusicContext,
        pack: &AssetPack,
        effect: SoundEffectCue,
        players: EffectPlayers,
        pan: i8,
    ) -> Result<StartOutcome, MusicError> {
        let cue = load_cue_from_pack(pack, effect.name())?;
        Ok(self.start_cue_with_pan(context, cue, players, pan))
    }

    /// Cancels an in-progress background fade, so the next
    /// [`Self::advance_frame`] renders it at full volume again. A no-op with
    /// no fade active.
    pub fn cancel_bgm_fade(&mut self) {
        if self.bgm_fade.take().is_some() {
            self.mixer.restore_full_volume(SessionSlot::Bgm.owner());
        }
    }

    /// Whether the background fade has run its course: a fade-out took its
    /// terminal step, which leaves the player paused and silent, or a fade-in
    /// reached full volume. No fade, or a fade still stepping, is `false`.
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
        self.fanfare_task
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
