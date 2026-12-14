//! Drives one sequencer frame per game frame and feeds it to an audio-output ring.
//!
//! The ring's prefill, drain wait and counters live in [`OutputPump`], shared
//! with [`MusicSession`](super::MusicSession).
//!
//! Fade-out follows `m4aMPlayFadeOut`'s step schedule (`m4a.c:692`-`:756`),
//! handing the schedule to [`Sequencer::render_frame_with_schedule`], which runs it once
//! per `MPlayMain` the player takes.

use audio::{FadeStep, Sequencer, Song, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES};
use platform::{AudioOutput, PlatformError};

use super::output::OutputPump;
use super::MusicError;

const FADE_VOL_SHIFT: u32 = 2;
const FADE_VOL_MAX: u16 = 64;
/// `volX` at full scale (`m4a_1.s:1225`).
const FULL_VOL_X: u8 = 64;
const FADE_VOL_STEP: u16 = 4 << FADE_VOL_SHIFT;
/// `TEMPORARY_FADE` in the low bits of `fadeOV` (`m4a_internal.h:322`).
const TEMPORARY_FADE: u16 = 0x0001;
/// `FADE_IN` in the low bits of `fadeOV` (`m4a_internal.h:323`).
const FADE_IN: u16 = 0x0002;

/// Frames between title-music fade steps.
pub const TITLE_FADE_OUT_SPEED: u16 = 4;

/// Audio state inherited by songs started in the same session.
///
/// Songs without a reverb override inherit the most recently resolved level,
/// matching `m4aSoundMode` (`m4a.c:661`-`:662`).
#[derive(Debug, Clone, Copy)]
pub struct MusicContext {
    pub(super) master_reverb: u8,
}

impl MusicContext {
    /// Creates a session with the driver's initial zero reverb.
    #[must_use]
    pub fn new() -> Self {
        Self { master_reverb: 0 }
    }
}

impl Default for MusicContext {
    fn default() -> Self {
        Self::new()
    }
}

/// One music player's fade schedule: `fadeOC`, `fadeOI` and `fadeOV`
/// (`m4a_internal.h`), stepped once per game frame by `FadeOutBody`
/// (`m4a.c:692`-`:765`).
///
/// `fadeOV` holds the volume in `0..=64` shifted left by two and keeps the
/// [`TEMPORARY_FADE`] and [`FADE_IN`] kind bits below it, so a temporary
/// fade-out's value never reaches zero at the same step an ordinary one
/// does: it sits one unit above, takes a sixteenth step with `volX` zero,
/// and only the seventeenth ends it.
#[derive(Clone, Copy, Debug)]
pub(super) struct FadeOut {
    interval: u16,
    counter: u16,
    value: u16,
    /// The schedule has run its course: an ordinary or temporary fade-out
    /// took its terminal step, or a fade-in reached full volume
    /// (`fadeOI = 0`, `m4a.c:748`, `:775`).
    pub(super) finished: bool,
    ordinary_out: bool,
}

impl FadeOut {
    /// `m4aMPlayFadeOut`'s schedule (`m4a.c:202`-`:205`, `:58`-`:68`). A zero
    /// speed stores a zero interval, which `FadeOutBody` returns on before it
    /// counts (`m4a.c:698`-`:701`): the schedule is disabled, and neither
    /// finished nor stepping.
    pub(super) fn new(speed: u16) -> Self {
        Self::with_flags(speed, FADE_VOL_MAX << FADE_VOL_SHIFT)
    }

    /// `m4aMPlayFadeOutTemporarily`'s schedule (`m4a.c:207`-`:217`): the same
    /// ramp as [`Self::new`], whose terminal step keeps the tracks.
    pub(super) fn temporary(speed: u16) -> Self {
        Self::with_flags(speed, (FADE_VOL_MAX << FADE_VOL_SHIFT) | TEMPORARY_FADE)
    }

    /// `m4aMPlayFadeIn`'s schedule (`m4a.c:219`-`:229`): a ramp up from zero.
    /// A zero speed disables it, as for [`Self::new`].
    pub(super) fn fade_in(speed: u16) -> Self {
        Self::with_flags(speed, FADE_IN)
    }

    fn with_flags(speed: u16, value: u16) -> Self {
        Self {
            interval: speed,
            counter: speed,
            value,
            finished: false,
            ordinary_out: value == FADE_VOL_MAX << FADE_VOL_SHIFT,
        }
    }

    /// Whether this is an ordinary fade-out that is stepping or has finished:
    /// the title's idempotent request keeps it rather than restarting it. A
    /// zero-speed one is disabled, so a later request replaces it.
    pub(super) fn is_ordinary_out(self) -> bool {
        self.ordinary_out && self.interval != 0
    }

    /// Advances the schedule one frame (`FadeOutBody`, `m4a.c:692`-`:776`).
    ///
    /// A frame whose counter has not run down, every frame after the
    /// schedule ended, and every frame of a disabled (zero-interval) schedule
    /// is [`FadeStep::Idle`]: upstream writes `volX` only on a step.
    ///
    /// The caller runs this once per `MPlayMain` the player takes, not once
    /// per host call (`m4a_1.s:1154`..`:1169`).
    pub(super) fn step(&mut self) -> FadeStep {
        if self.finished || self.interval == 0 {
            return FadeStep::Idle;
        }
        self.counter -= 1;
        if self.counter != 0 {
            return FadeStep::Idle;
        }
        self.counter = self.interval;
        if self.value & FADE_IN != 0 {
            self.value = self.value.wrapping_add(FADE_VOL_STEP);
            if self.value >= FADE_VOL_MAX << FADE_VOL_SHIFT {
                self.value = FADE_VOL_MAX << FADE_VOL_SHIFT;
                self.finished = true;
            }
        } else {
            self.value = self.value.wrapping_sub(FADE_VOL_STEP);
            // `(s16)fadeOV <= 0` (`m4a.c:727`).
            if !i16::try_from(self.value).is_ok_and(|value| value > 0) {
                self.finished = true;
                return if self.value & TEMPORARY_FADE != 0 {
                    FadeStep::Suspend
                } else {
                    FadeStep::Finish
                };
            }
        }
        FadeStep::Volume(self.vol_x())
    }

    /// The `volX` a step writes to each track (`fadeOV >> FADE_VOL_SHIFT`,
    /// `m4a.c:769`).
    fn vol_x(self) -> u8 {
        u8::try_from(self.value >> FADE_VOL_SHIFT).unwrap_or(u8::MAX)
    }
}

/// A song playing through an audio-output ring.
pub struct MusicPlayer {
    song: Song,
    pub(super) sequencer: Sequencer,
    pub(super) pump: OutputPump,
    fade: Option<FadeOut>,
    /// The `volX` the last fade step wrote: a schedule a request replaces
    /// leaves the song at it, and a restart of a finished song keeps it.
    fade_vol_x: u8,
    resolved_reverb: u8,
}

impl MusicPlayer {
    /// Loads a packed song, opens an audio output, and starts playback.
    ///
    /// Songs without a reverb override use zero. Use
    /// [`Self::start_from_pack_with_context`] to inherit session state.
    ///
    /// # Errors
    ///
    /// Returns [`MusicError`] when song loading or audio startup fails.
    pub fn start_from_pack(
        pack: &assets::AssetPack,
        song_name: &str,
        open_audio: impl FnOnce() -> Result<AudioOutput, PlatformError>,
    ) -> Result<Self, MusicError> {
        Self::start_from_pack_with_context(&mut MusicContext::new(), pack, song_name, open_audio)
    }

    /// Loads and starts a packed song with session reverb inheritance.
    ///
    /// # Errors
    ///
    /// Returns [`MusicError`] when song loading or audio startup fails.
    pub fn start_from_pack_with_context(
        context: &mut MusicContext,
        pack: &assets::AssetPack,
        song_name: &str,
        open_audio: impl FnOnce() -> Result<AudioOutput, PlatformError>,
    ) -> Result<Self, MusicError> {
        let song = super::load_song_from_pack(pack, song_name)?;
        let output = open_audio()?;
        Self::start_with_context(context, song, output).map_err(MusicError::from)
    }

    /// Starts an already-resolved song after prefilling the output ring.
    ///
    /// Songs without a reverb override use zero. Use [`Self::start_with_context`]
    /// to inherit session state.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] if the output refuses to start.
    pub fn start(song: Song, output: AudioOutput) -> Result<Self, PlatformError> {
        Self::start_with_context(&mut MusicContext::new(), song, output)
    }

    /// Starts a song with its reverb override or the session's inherited level.
    /// The resolved level updates `context` after the output starts.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] if the output refuses to start.
    pub fn start_with_context(
        context: &mut MusicContext,
        song: Song,
        output: AudioOutput,
    ) -> Result<Self, PlatformError> {
        Self::start_with_context_and_starter(context, song, output, AudioOutput::start)
    }

    pub(super) fn start_with_context_and_starter(
        context: &mut MusicContext,
        song: Song,
        output: AudioOutput,
        start_output: impl FnOnce(&mut AudioOutput) -> Result<(), PlatformError>,
    ) -> Result<Self, PlatformError> {
        let reverb_level = song.reverb_override().unwrap_or(context.master_reverb);
        let mut sequencer = Sequencer::with_resolved_reverb(
            song.clone(),
            DEFAULT_MASTER_VOLUME,
            DEFAULT_MAX_VOICES,
            reverb_level,
        );
        let pump = OutputPump::start(output, |frame| sequencer.render_frame(frame), start_output)?;
        context.master_reverb = reverb_level;
        Ok(Self {
            song,
            sequencer,
            pump,
            fade: None,
            fade_vol_x: FULL_VOL_X,
            resolved_reverb: reverb_level,
        })
    }

    /// Renders and queues one game frame of audio.
    ///
    /// Restarts a finished song with its resolved reverb instead of leaving
    /// the stream silent. Looping BGM normally never reaches this path. A
    /// song the terminal fade step paused is never restarted: upstream
    /// leaves it stopped in `MUSICPLAYER_STATUS_PAUSE` (`m4a.c:740`) and
    /// only keeps mixing, which is what the frames after that step render.
    pub fn advance_frame(&mut self) {
        let restarted = self.sequencer.is_finished() && !self.sequencer.is_paused();
        if restarted {
            self.sequencer = Sequencer::with_resolved_reverb(
                self.song.clone(),
                DEFAULT_MASTER_VOLUME,
                DEFAULT_MAX_VOICES,
                self.resolved_reverb,
            );
            // Upstream never restarts a song, so the restart has no `START`
            // reset to take: initialise the tracks now, and the fade step
            // below survives the first tick.
            self.sequencer.init_immediately();
        }
        // MPlayMain advances FadeOutBody before this frame's tick, in a
        // frame that begins a new `MPlayMain` and not one that resumes a
        // yielded tick.
        let mut buffer = [0.0_f32; Sequencer::FRAME_SAMPLES];
        match self.fade.as_mut() {
            Some(fade) => self.sequencer.render_frame_with_schedule(&mut buffer, || {
                let step = fade.step();
                if let FadeStep::Volume(vol_x) = step {
                    self.fade_vol_x = vol_x;
                }
                // The new sequencer's tracks start at full `volX`, while
                // upstream never restarts a song: a restart between two
                // steps keeps the volume the fade had reached.
                if restarted && step == FadeStep::Idle {
                    FadeStep::Volume(self.fade_vol_x)
                } else {
                    step
                }
            }),
            None => self.sequencer.render_frame(&mut buffer),
        }
        self.pump.push(&buffer);
    }

    /// Starts an `m4aMPlayFadeOut`-scheduled fade with `speed` frames per step.
    ///
    /// A zero speed disables the fade, replacing one that is stepping. A
    /// nonzero speed during a fade that is stepping does not restart it.
    pub fn fade_out(&mut self, speed: u16) {
        if speed == 0 || !self.fade.is_some_and(FadeOut::is_ordinary_out) {
            self.fade = Some(FadeOut::new(speed));
        }
    }

    /// Cancels an in-progress fade, so the next [`Self::advance_frame`]
    /// renders at full volume again. A no-op with no fade active.
    pub fn cancel_fade(&mut self) {
        if self.fade.take().is_some() {
            self.fade_vol_x = FULL_VOL_X;
            self.sequencer.restore_full_volume();
        }
    }

    /// Returns whether the active fade has reached silence.
    ///
    /// The terminal step stops every track, so no voice sounds after it --
    /// but the master-mix reverb ring still holds the frames it delayed, and
    /// upstream's mixer keeps running through the pause (`SoundMain` and
    /// `SoundMainRAM_Reverb`, `m4a_1.s:20`-`:119`). Callers that stop
    /// rendering here must keep [`Self::advance_frame`] going while
    /// [`Self::tail_sounding`].
    #[must_use]
    pub fn fade_finished(&self) -> bool {
        self.fade.is_some_and(|fade| fade.finished)
    }

    /// Whether another [`Self::advance_frame`] would still render sound
    /// after the fade's terminal step: the master-mix reverb ring's delayed
    /// samples ring down over the frames that follow it, as does any voice
    /// an already-ended track left in release, and cutting either short
    /// truncates the song's tail.
    #[must_use]
    pub fn tail_sounding(&self) -> bool {
        self.sequencer.is_sounding()
    }

    /// Whether it is now safe to drop this player, which closes the output
    /// stream where it stands rather than playing out what it holds; see
    /// [`OutputPump::drained`] for the wait this polls.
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
}

#[cfg(test)]
impl MusicPlayer {
    pub(crate) fn drain_null_for_test(&mut self, out: &mut [f32]) {
        self.pump.drain_null_for_test(out);
    }

    pub(crate) fn ring_free_for_test(&self) -> usize {
        self.pump.ring_free_for_test()
    }

    pub(crate) fn ring_capacity_for_test(&self) -> usize {
        self.pump.ring_capacity
    }
}
