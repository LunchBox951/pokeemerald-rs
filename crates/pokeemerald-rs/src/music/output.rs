//! The audio-output ring one music object feeds: prefill, push, and the
//! drain wait before dropping it.
//!
//! Startup queues half the ring before starting the device. The free half
//! absorbs drift between the game loop and audio clock. Underrun and overrun
//! counters expose failure in either direction.

use platform::{AudioOutput, PlatformError, Producer};

use audio::{Sequencer, MIXER_RATE, SAMPLES_PER_FRAME};

/// Ring-buffer capacity in stereo frames.
pub const RING_CAPACITY_FRAMES: usize = 4096;

const RING_PREFILL_DIVISOR: usize = 2;

/// Bounds [`OutputPump::drained`]'s wait for a `ring_capacity`-sample ring
/// to empty, so a stalled consumer cannot hold the transition open forever:
/// twice the frames a full ring needs to drain at one rendered frame per game
/// frame, but never fewer than `device_tail_frames`.
///
/// The ring-only figure assumes the consumer drains about as often as the
/// game renders. A device whose callback period outlasts it leaves the ring
/// nonempty until its next callback -- a healthy stream waiting its turn, not
/// a stalled one -- so the same bound that decides how long that device's
/// buffers take to sound also floors the wait for them to be taken.
pub(super) fn max_drain_wait_frames(ring_capacity: usize, device_tail_frames: usize) -> usize {
    (2 * ring_capacity.div_ceil(Sequencer::FRAME_SAMPLES)).max(device_tail_frames)
}

/// Added to the device's advertised callback bound in [`device_tail_millis`]
/// for the queueing between a callback returning and its samples sounding,
/// which the advertisement does not describe.
pub(super) const DEVICE_TAIL_MARGIN_MILLIS: usize = 50;

/// Callback periods the host keeps queued behind the one being filled:
/// cpal's ALSA path holds two, and no supported host holds more.
const HOST_QUEUED_PERIODS: u64 = 2;

/// Floor for [`device_tail_millis`], and the whole wait for a device that
/// advertises no callback bound at all.
pub(super) const DEVICE_TAIL_FLOOR_MILLIS: usize = 200;

/// Ceiling for [`device_tail_millis`]: the advertised bound is an unvalidated
/// device-reported `u32`, so an outsized one must not hold the audio device
/// open for as long as it claims.
pub(super) const DEVICE_TAIL_MAX_MILLIS: usize = 1_000;

/// [`DEVICE_TAIL_FLOOR_MILLIS`] in game frames, the wait every device gets at
/// least.
pub const DEVICE_TAIL_FLOOR_FRAMES: usize = game_frames_in(DEVICE_TAIL_FLOOR_MILLIS);

/// How long a healthy stream stays open past its empty ring, for the samples
/// the callback already took to sound.
///
/// The transport reports no playback position and caps no latency --
/// `build_stream` opens the device's default buffer size -- so this is
/// derived, not measured: [`HOST_QUEUED_PERIODS`] of the largest callback
/// buffer the device advertises, at its own rate, plus
/// [`DEVICE_TAIL_MARGIN_MILLIS`], held between
/// [`DEVICE_TAIL_FLOOR_MILLIS`] and [`DEVICE_TAIL_MAX_MILLIS`]. A device
/// advertising no concrete range, or no rate, gets the floor.
pub(super) fn device_tail_millis(
    max_callback_frames: Option<usize>,
    device_sample_rate: u32,
) -> usize {
    let (Some(frames), rate @ 1..) = (max_callback_frames, u64::from(device_sample_rate)) else {
        return DEVICE_TAIL_FLOOR_MILLIS;
    };
    let buffered = u64::try_from(frames)
        .unwrap_or(u64::MAX)
        .saturating_mul(1000 * HOST_QUEUED_PERIODS)
        / rate;
    usize::try_from(buffered)
        .unwrap_or(usize::MAX)
        .saturating_add(DEVICE_TAIL_MARGIN_MILLIS)
        .clamp(DEVICE_TAIL_FLOOR_MILLIS, DEVICE_TAIL_MAX_MILLIS)
}

/// How long a healthy stream may leave the ring nonempty between callbacks,
/// the floor [`max_drain_wait_frames`] takes: the derived device tail, or
/// [`DEVICE_TAIL_MAX_MILLIS`] for a device advertising no bound, whose
/// cadence is unknown rather than short.
pub(super) fn callback_cadence_frames(
    max_callback_frames: Option<usize>,
    device_sample_rate: u32,
) -> usize {
    match (max_callback_frames, device_sample_rate) {
        (Some(_), 1..) => {
            game_frames_in(device_tail_millis(max_callback_frames, device_sample_rate))
        }
        _ => game_frames_in(DEVICE_TAIL_MAX_MILLIS),
    }
}

/// `millis` as whole game frames, the unit [`OutputPump::drained`] polls in.
pub(super) const fn game_frames_in(millis: usize) -> usize {
    (millis * MIXER_RATE as usize).div_ceil(1000 * SAMPLES_PER_FRAME)
}

/// The measured-wait target [`OutputPump::drained`] latches: `submitted_frames`
/// plus `settle_margin_frames` (the output's own
/// [`AudioOutput::playback_settle_margin_frames`], read at the same poll).
///
/// A resampled output keeps buffered interpolation state, so its source ring
/// reading empty does not mean it is done producing real, audible content --
/// the deferred lookahead pull can still blend already-buffered real data
/// into the very next callback (see `platform::Resampler`'s module docs).
/// Latching the raw `submitted_frames` count alone would let `drained` end
/// the wait one callback before that real tail finishes sounding; adding the
/// margin covers it. Zero margin (the null backend, or an exact-rate device)
/// leaves the raw count unchanged. Saturates rather than overflowing --
/// `submitted_frames` is a real device's frame counter, nowhere near `u64::MAX`.
pub(super) fn measured_drain_target(submitted_frames: u64, settle_margin_frames: u64) -> u64 {
    submitted_frames.saturating_add(settle_margin_frames)
}

/// One audio output and the single producer feeding it, with the counters
/// and wait state [`Self::drained`] polls. Shared by every music object so a
/// session pushes exactly one mixed frame per game frame into one ring.
pub(super) struct OutputPump {
    pub(super) output: AudioOutput,
    producer: Producer,
    overruns: u64,
    /// The ring's fixed total size in samples, which [`Self::drained`]
    /// compares free space against to decide the ring is empty. Read from the
    /// ring itself, not from the free space at construction, so a caller that
    /// queued through [`AudioOutput::producer`] before starting cannot make a
    /// still-queued ring read as drained.
    pub(super) ring_capacity: usize,
    /// [`Self::drained`]'s poll bound, from [`max_drain_wait_frames`].
    pub(super) max_drain_wait_frames: usize,
    /// [`Self::drained`]'s poll count since the fade finished.
    drain_wait_frames: usize,
    /// [`Self::drained`]'s poll count since the ring first read empty.
    device_tail_frames: usize,
    /// [`Self::drained`]'s device-tail bound, from [`device_tail_millis`] for
    /// the output this instance was started with.
    pub(super) max_device_tail_frames: usize,
    /// The [`measured_drain_target`] [`Self::drained`] latched the first poll
    /// it saw the ring empty, from [`AudioOutput::playback_progress`] and
    /// [`AudioOutput::playback_settle_margin_frames`] -- `None` either before
    /// that first empty poll, or when the output had no measured signal to
    /// latch at that moment, in which case [`Self::max_device_tail_frames`]
    /// alone governs the wait exactly as before.
    measured_drain_target: Option<u64>,
}

impl OutputPump {
    /// Queues half the ring from `render`, then starts the output with
    /// `start_output`.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] if the output refuses to start.
    pub(super) fn start(
        mut output: AudioOutput,
        render: impl FnMut(&mut [f32]),
        start_output: impl FnOnce(&mut AudioOutput) -> Result<(), PlatformError>,
    ) -> Result<Self, PlatformError> {
        let producer = output.producer();
        let ring_capacity = producer.capacity();
        let advertised = output.max_callback_frames();
        let rate = output.device_sample_rate();
        let device_tail = game_frames_in(device_tail_millis(advertised, rate));
        let cadence = callback_cadence_frames(advertised, rate);
        let overruns = prefill(render, &producer);
        start_output(&mut output)?;
        Ok(Self {
            output,
            producer,
            overruns,
            ring_capacity,
            max_drain_wait_frames: max_drain_wait_frames(ring_capacity, cadence),
            drain_wait_frames: 0,
            device_tail_frames: 0,
            max_device_tail_frames: device_tail,
            measured_drain_target: None,
        })
    }

    /// Queues one rendered frame, counting what the full ring refused.
    pub(super) fn push(&mut self, frame: &[f32]) {
        let pushed = self.producer.push(frame);
        self.overruns += (frame.len() - pushed) as u64;
    }

    /// Whether it is now safe to drop this player, which closes the output
    /// stream where it stands rather than playing out what it holds.
    ///
    /// An empty ring only proves the output callback took the last samples,
    /// so a healthy stream is held further frames for them to sound. The
    /// first poll that sees the ring empty latches
    /// [`measured_drain_target`] of [`AudioOutput::playback_progress`]'s
    /// submitted-frame count -- widened by [`AudioOutput::playback_settle_margin_frames`]
    /// so a resampled output's buffered interpolation tail is not cut off --
    /// then every later poll returns `true` as soon as the output's measured
    /// sounded-frame count reaches it: waiting on the device's own measured
    /// playback position, not a poll count. If the output has no measured
    /// signal at that first empty poll (a host that reports no usable
    /// timestamp, including an unmodified null backend), this falls back to
    /// [`device_tail_millis`] for this output's own device exactly as
    /// before. Either way [`Self::max_device_tail_frames`] remains an
    /// absolute cap: a stalled device, or a measured signal that stalls,
    /// still cannot hold the transition open past it.
    ///
    /// An elapsed [`max_drain_wait_frames`] bound answers `true` while the
    /// ring stays nonempty, so a consumer that never takes the fade cannot
    /// hold the device open; a stream error is not read, since cpal's ALSA
    /// worker reports a recoverable XRUN through the same counter and keeps
    /// running. Counts one poll per call. A ring seen empty clears the
    /// stall count, and a ring that refills restarts the device tail (and
    /// the latched measured target); meaningful only once the
    /// caller has stopped rendering.
    #[must_use]
    pub(super) fn drained(&mut self) -> bool {
        if self.producer.available_space() >= self.ring_capacity {
            self.drain_wait_frames = 0;
            if self.device_tail_frames == 0 {
                let margin = self.output.playback_settle_margin_frames();
                self.measured_drain_target = self
                    .output
                    .playback_progress()
                    .map(|p| measured_drain_target(p.submitted_frames, margin));
            }
            self.device_tail_frames += 1;
            if let Some(target) = self.measured_drain_target {
                if let Some(progress) = self.output.playback_progress() {
                    if progress.sounded_frames >= target {
                        return true;
                    }
                }
            }
            return self.device_tail_frames > self.max_device_tail_frames;
        }
        self.device_tail_frames = 0;
        self.measured_drain_target = None;
        self.drain_wait_frames += 1;
        self.drain_wait_frames >= self.max_drain_wait_frames
    }

    /// Restarts the drain wait, for an owner that resumed rendering after
    /// polling [`Self::drained`].
    pub(super) fn reset_drain_wait(&mut self) {
        self.drain_wait_frames = 0;
        self.device_tail_frames = 0;
        self.measured_drain_target = None;
    }

    /// Returns the number of samples replaced with silence after an underrun.
    pub(super) fn underruns(&self) -> u64 {
        self.output.underruns()
    }

    /// Returns the number of rendered samples dropped because the ring was full.
    pub(super) fn overruns(&self) -> u64 {
        self.overruns
    }

    /// Returns whether the audio output is running.
    pub(super) fn is_running(&self) -> bool {
        self.output.is_running()
    }
}

fn prefill(mut render: impl FnMut(&mut [f32]), producer: &Producer) -> u64 {
    let target = producer.available_space() / RING_PREFILL_DIVISOR;
    let mut buffer = [0.0_f32; Sequencer::FRAME_SAMPLES];
    let mut queued = 0;
    let mut dropped = 0;
    while queued + Sequencer::FRAME_SAMPLES <= target {
        render(&mut buffer);
        let pushed = producer.push(&buffer);
        dropped += (buffer.len() - pushed) as u64;
        queued += Sequencer::FRAME_SAMPLES;
    }
    dropped
}

#[cfg(test)]
impl OutputPump {
    pub(crate) fn drain_null_for_test(&mut self, out: &mut [f32]) {
        self.output.pull_null(out);
    }

    pub(crate) fn ring_free_for_test(&self) -> usize {
        self.producer.available_space()
    }
}
