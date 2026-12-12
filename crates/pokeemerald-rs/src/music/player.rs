//! Drives one sequencer frame per game frame and feeds it to an audio-output ring.
//!
//! The ring's prefill, drain wait and counters live in [`OutputPump`], shared
//! with [`MusicSession`](super::MusicSession).
//!
//! Fade-out follows `m4aMPlayFadeOut`'s step schedule (`m4a.c:692`-`:756`),
//! feeding each step's `volX` to [`Sequencer::render_frame_with_fade`].

use audio::{Sequencer, Song, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES};
use platform::{AudioOutput, PlatformError};

use super::output::OutputPump;
use super::MusicError;

const FADE_VOL_SHIFT: u32 = 2;
const FADE_VOL_MAX: i32 = 64;
const FADE_VOL_STEP: i32 = 4 << FADE_VOL_SHIFT;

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

#[derive(Clone, Copy, Debug)]
pub(super) struct FadeOut {
    interval: u16,
    counter: u16,
    volume: i32,
    pub(super) finished: bool,
}

impl FadeOut {
    pub(super) fn new(speed: u16) -> Self {
        let interval = speed.max(1);
        Self {
            interval,
            counter: interval,
            volume: FADE_VOL_MAX << FADE_VOL_SHIFT,
            finished: false,
        }
    }

    /// Advances the schedule one step and returns the current `volX` input
    /// to `TrkVolPitSet` (`m4a.c:756`, `:772`), in `0..=64`.
    pub(super) fn step(&mut self) -> u8 {
        if !self.finished {
            self.counter -= 1;
            if self.counter == 0 {
                self.counter = self.interval;
                self.volume -= FADE_VOL_STEP;
                if self.volume <= 0 {
                    self.volume = 0;
                    self.finished = true;
                }
            }
        }
        u8::try_from(self.volume >> FADE_VOL_SHIFT).unwrap_or(0)
    }
}

/// A song playing through an audio-output ring.
pub struct MusicPlayer {
    song: Song,
    pub(super) sequencer: Sequencer,
    pub(super) pump: OutputPump,
    fade: Option<FadeOut>,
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
        if self.sequencer.is_finished() && !self.sequencer.is_paused() {
            self.sequencer = Sequencer::with_resolved_reverb(
                self.song.clone(),
                DEFAULT_MASTER_VOLUME,
                DEFAULT_MAX_VOICES,
                self.resolved_reverb,
            );
        }
        // MPlayMain advances FadeOutBody before this frame's tick.
        let fade_vol_x = self.fade.as_mut().map(FadeOut::step);
        let mut buffer = [0.0_f32; Sequencer::FRAME_SAMPLES];
        self.sequencer
            .render_frame_with_fade(&mut buffer, fade_vol_x);
        self.pump.push(&buffer);
    }

    /// Starts an `m4aMPlayFadeOut`-scheduled fade with `speed` frames per step.
    ///
    /// A zero speed is treated as one. Calling this during a fade does not
    /// restart the fade.
    pub fn fade_out(&mut self, speed: u16) {
        if self.fade.is_none() {
            self.fade = Some(FadeOut::new(speed));
        }
    }

    /// Cancels an in-progress fade, so the next [`Self::advance_frame`]
    /// renders at full volume again. A no-op with no fade active.
    pub fn cancel_fade(&mut self) {
        if self.fade.take().is_some() {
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
