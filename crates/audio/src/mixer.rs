//! Owns active DirectSound and CGB voices and renders interleaved stereo frames.
//!
//! DirectSound admission preserves the fixed channel-array scan from
//! `ply_note` (`m4a_1.s:1669..1718`). The first free slot wins. If the pool is
//! full, a released voice outranks every sounding candidate; otherwise the
//! weakest voice that the incoming priority and track can displace wins. At
//! equal priority, the incoming note displaces its own or a later track; a full
//! tie displaces the last slot.
//! CGB voices apply the same priority and track test to their one fixed hardware
//! slot (`m4a_1.s:1647..1668`).
//!
//! Upstream compares `MusicPlayerTrack` addresses, so every music player shares
//! one channel pool and one track order. A track here is a [`TrackKey`]: its
//! [`TrackOwner`] (the player) and its index within that player. Track-keyed
//! operations reach only voices with the same key, and the allocation tie
//! orders by owner rank first, then index.
//!
//! Reverb seeds an `i32` accumulator before DirectSound voices render and
//! commits only that frame, wrapped to a signed byte per sample, to the delay
//! before CGB voices add their own signal (ring contract: `crate::reverb`).
//! Upstream sums packed 8-bit lanes; each voice term lands only in a lane's top
//! byte, so a lane wraps modulo 256 and never carries into its neighbour
//! (`m4a_1.s:308..339`, `395..416`). CGB output is still clipped, not wrapped.
//!
//! The clip acts on the unipolar PSG sum, as on hardware: mGBA builds each
//! channel unipolar (`mgba/src/gb/audio.c:543-574,641,916-918`), adds it to the
//! signed FIFO total and saturates that sum (`mgba/src/gba/audio.c:343-389`).
//! The port renders each channel about its midpoint, so CGB voices also report
//! that removed midpoint per sample; [`Mixer::mix_frame`] restores it for the
//! saturation and removes it again afterwards, which keeps unclipped output
//! free of a DC step. mGBA keeps the offset (it has no DC removal, and its
//! window after `_applyBias` is `[-128, 127.75]`); the port removes it only as
//! far as the s8 floor allows, so a sample never falls below `-128`, the level
//! the transport can carry. That floor binds only when PCM below about `-98`
//! meets a PSG whose unipolar low state sits at the floor, the same place the
//! centred clip bound before; the ceiling side needs no floor, since
//! removing a midpoint only lowers a saturated sample.

use crate::cgb_envelope::CgbEnvelopeCadence;
use crate::cgb_voice::{CgbChannelNumber, CgbVoice};
use crate::pitch::SAMPLES_PER_FRAME;
use crate::psg::{FrameClocks, FrameSequencer};
use crate::reverb::Reverb;
use crate::voice::{StereoAcc, Voice};

#[cfg(test)]
#[path = "mixer_priority.rs"]
mod priority_tests;

#[cfg(test)]
#[path = "mixer_cgb_envelope.rs"]
mod cgb_envelope_cadence_tests;

/// Emerald's default DirectSound mix level, on a scale from 0 to 15
/// ([`CgbVoice::begin_frame`](crate::cgb_voice::CgbVoice::begin_frame)'s doc
/// explains why this never reaches CGB voices).
pub const DEFAULT_MASTER_VOLUME: u8 = 12;

/// Emerald's default DirectSound voice cap.
pub const DEFAULT_MAX_VOICES: usize = 5;

const MAX_SWEEP_TICKS_PER_FRAME: usize =
    (SAMPLES_PER_FRAME * 128).div_ceil(crate::pitch::MIXER_RATE as usize);
const MAX_LENGTH_TICKS_PER_FRAME: usize =
    (SAMPLES_PER_FRAME * 256).div_ceil(crate::pitch::MIXER_RATE as usize);
const MAX_ENVELOPE_TICKS_PER_FRAME: usize =
    (SAMPLES_PER_FRAME * 64).div_ceil(crate::pitch::MIXER_RATE as usize);

/// Rank of one music player's track array in upstream's address order.
///
/// Upstream breaks an equal-priority allocation tie by comparing the
/// addresses of the two `MusicPlayerTrack` structs (`m4a_1.s:1665-1666`,
/// `:1703-1709`). Tracks of one player are consecutive and index-ordered, so
/// two players order exactly as their track arrays do, which is the order of
/// this rank. A caller must therefore number its players by the address order
/// of their track arrays, never by an arbitrary id. For the music player
/// table that is `BGM < SE1 < SE2 < SE3` (`sound/music_player_table.inc`
/// emits the four arrays consecutively into `.bss`, which `ld_script.ld`
/// places ahead of the `COMMON` data holding the cry tracks).
///
/// A mixer driven by one player never sees a second rank, so the default
/// owner reproduces single-player ordering exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackOwner(u32);

impl TrackOwner {
    /// The owner at address rank `rank`; a lower rank orders first.
    #[must_use]
    pub const fn new(rank: u32) -> Self {
        Self(rank)
    }

    /// This owner's address rank.
    #[must_use]
    pub const fn rank(self) -> u32 {
        self.0
    }
}

/// A track's identity across the whole mixer: its owning player and its index
/// within that player.
///
/// Ordering is owner rank first, then track index, matching upstream's
/// comparison of track addresses for a [`TrackOwner`] numbered as documented.
/// A bare `usize` converts to a key under the default owner, which is how a
/// single-player caller addresses its tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackKey {
    owner: TrackOwner,
    track: usize,
}

impl TrackKey {
    /// The track at index `track` of `owner`.
    #[must_use]
    pub const fn new(owner: TrackOwner, track: usize) -> Self {
        Self { owner, track }
    }

    /// The owning player.
    #[must_use]
    pub const fn owner(self) -> TrackOwner {
        self.owner
    }

    /// The track's index within its player.
    #[must_use]
    pub const fn track(self) -> usize {
        self.track
    }
}

impl From<usize> for TrackKey {
    fn from(track: usize) -> Self {
        Self::new(TrackOwner::default(), track)
    }
}

#[derive(Clone, Copy, Debug)]
enum VoiceSlot {
    DirectSound(usize),
    Cgb(usize),
}

/// Owns the playing voices and renders them to interleaved stereo `f32`.
#[derive(Debug)]
pub struct Mixer {
    direct_sound_slots: Vec<Option<Voice>>,
    /// The owner of each DirectSound slot's voice, meaningful only while the
    /// slot is occupied.
    direct_sound_owners: Vec<TrackOwner>,
    cgb_slots: [Option<CgbVoice>; 4],
    /// The owner of each CGB slot's voice, meaningful only while the slot is
    /// occupied.
    cgb_owners: [TrackOwner; 4],
    /// Each channel's committed hardware state once a voice has really
    /// triggered it (Square1/Square2's duty position, frequency, and sweep;
    /// Wave's RAM rotation and asset identity; Noise's output latch), retained across the slot emptying or a pending
    /// replacement that has not yet written anything, tracked apart from the
    /// `Option<CgbVoice>` occupant so a later note-on can continue it
    /// (`CgbVoice::advance_idle_duty`'s doc). Indices match
    /// `CgbChannelNumber::slot`.
    idle_cgb_hardware: [Option<CgbVoice>; 4],
    master_volume: u8,
    next_note_on_ordinal: u64,
    mix_buffer: Vec<StereoAcc>,
    /// The midpoint each CGB voice removed from `mix_buffer`, per sample and
    /// side, so the clip can act on the unipolar PSG sum.
    psg_offsets: Vec<StereoAcc>,
    reverb: Reverb,
    sequencer: FrameSequencer,
    clocks: FrameClocks,
    cgb_envelope_cadence: CgbEnvelopeCadence,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new(DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES)
    }
}

impl Mixer {
    /// A mixer with an explicit DirectSound master volume and voice cap.
    #[must_use]
    pub fn new(master_volume: u8, max_voices: usize) -> Self {
        Self {
            direct_sound_slots: std::iter::repeat_with(|| None).take(max_voices).collect(),
            direct_sound_owners: vec![TrackOwner::default(); max_voices],
            cgb_slots: [None, None, None, None],
            cgb_owners: [TrackOwner::default(); 4],
            // `MPlayExtender` triggers both squares at frequency 0 before any
            // note (`pokeemerald/src/m4a.c:268-273`), so their duty index
            // already free-runs when the first note arrives.
            idle_cgb_hardware: [
                Some(CgbVoice::initialized_square_hardware(
                    CgbChannelNumber::Square1,
                )),
                Some(CgbVoice::initialized_square_hardware(
                    CgbChannelNumber::Square2,
                )),
                None,
                None,
            ],
            master_volume,
            next_note_on_ordinal: 0,
            mix_buffer: vec![(0, 0); SAMPLES_PER_FRAME],
            psg_offsets: vec![(0, 0); SAMPLES_PER_FRAME],
            reverb: Reverb::new(0),
            sequencer: FrameSequencer::default(),
            clocks: FrameClocks::with_capacity(
                MAX_SWEEP_TICKS_PER_FRAME,
                MAX_LENGTH_TICKS_PER_FRAME,
                MAX_ENVELOPE_TICKS_PER_FRAME,
            ),
            cgb_envelope_cadence: CgbEnvelopeCadence::default(),
        }
    }

    /// Set the song-header reverb level. Zero disables reverb.
    #[must_use]
    pub(crate) fn with_reverb_level(mut self, level: u8) -> Self {
        self.reverb = Reverb::new(level);
        self
    }

    /// Sets the DirectSound reverb level of the one shared ring, keeping the
    /// samples it already holds. Zero disables reverb.
    pub(crate) fn set_reverb_level(&mut self, level: u8) {
        self.reverb.set_level(level);
    }

    fn take_note_on_ordinal(&mut self) -> u64 {
        let ordinal = self.next_note_on_ordinal;
        self.next_note_on_ordinal += 1;
        ordinal
    }

    /// Number of voices currently sounding, DirectSound and CGB combined.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.live_direct_sound_voices().count()
            + self.cgb_slots.iter().filter(|slot| slot.is_some()).count()
    }

    /// Whether no voice (DirectSound or CGB) is active and no vacated noise
    /// slot still holds an unsettled output latch that idle frames render
    /// (`CgbVoice::render_idle_hardware`'s doc).
    ///
    /// This is the finite-tail query behind playback completion, so it
    /// excludes a vacated wave slot's held sample: that level is permanent
    /// hardware state no idle frame settles, and counting it would keep a
    /// wave note's song from ever finishing. [`Self::has_held_wave_output`] and
    /// [`Self::is_silent`] report it instead.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.direct_sound_slots.iter().all(Option::is_none)
            && self.cgb_slots.iter().all(Option::is_none)
            && !self
                .idle_cgb_hardware
                .iter()
                .flatten()
                .any(CgbVoice::has_unsettled_noise_output)
    }

    /// Whether the vacated wave slot keeps mixing a nonzero held sample onto
    /// a routed side, as `NR30 = 0` clears neither the sample nor `NR51`
    /// (`mgba/src/gb/audio.c:246-253,768-774`; `pokeemerald/src/m4a.c:869-871`).
    ///
    /// The level never settles by idling. It reports `false` while a voice
    /// occupies the slot (the voice, not the held level, is what renders), and
    /// the stale hardware is dropped when that voice commits its initial
    /// trigger (`Self::mix_frame`); a voice stopped before that trigger leaves
    /// the old level held again. The mixer being discarded, as the player does
    /// on a restart, ends it too.
    #[must_use]
    pub fn has_held_wave_output(&self) -> bool {
        self.idle_cgb_hardware
            .iter()
            .zip(&self.cgb_slots)
            .any(|(idle, slot)| {
                slot.is_none() && idle.as_ref().is_some_and(CgbVoice::holds_wave_output)
            })
    }

    /// The conservative output query: whether mixing another frame with no
    /// voice added emits only zeros. False for any live voice (even one whose
    /// route is silent), unsettled noise latch, held wave sample, or pending
    /// reverb sample.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.is_idle() && !self.has_held_wave_output() && !self.has_pending_reverb()
    }

    /// Whether the master-mix reverb still holds delayed samples that can
    /// produce a wet tail after all voices have stopped.
    pub(crate) fn has_pending_reverb(&self) -> bool {
        self.reverb.has_pending_samples()
    }

    fn live_direct_sound_voices(&self) -> impl Iterator<Item = &Voice> {
        self.direct_sound_slots.iter().flatten()
    }

    #[cfg(test)]
    pub(crate) fn voices(&self) -> Vec<&Voice> {
        self.live_direct_sound_voices().collect()
    }

    #[cfg(test)]
    pub(crate) fn cgb_voices(&self) -> &[Option<CgbVoice>; 4] {
        &self.cgb_slots
    }

    /// The DirectSound mix level.
    #[must_use]
    pub fn master_volume(&self) -> u8 {
        self.master_volume
    }

    /// The DirectSound voice cap.
    #[must_use]
    pub fn max_voices(&self) -> usize {
        self.direct_sound_slots.len()
    }

    /// Start a DirectSound voice for the default owner if a free, released, or
    /// lower-ranked slot is available.
    pub fn add_voice(&mut self, voice: Voice) -> bool {
        self.add_voice_for(TrackOwner::default(), voice)
    }

    /// Start a DirectSound voice whose track belongs to `owner` if a free,
    /// released, or lower-ranked slot is available.
    pub fn add_voice_for(&mut self, owner: TrackOwner, mut voice: Voice) -> bool {
        let key = voice.track().map(|track| TrackKey::new(owner, track));
        let Some(slot) = self.select_direct_sound_slot(voice.priority(), key) else {
            return false;
        };
        voice.set_seq(self.take_note_on_ordinal());
        self.direct_sound_slots[slot] = Some(voice);
        self.direct_sound_owners[slot] = owner;
        true
    }

    fn direct_sound_key(&self, index: usize) -> Option<TrackKey> {
        let track = self.direct_sound_slots[index].as_ref()?.track()?;
        Some(TrackKey::new(self.direct_sound_owners[index], track))
    }

    fn select_direct_sound_slot(&self, priority: u8, track: Option<TrackKey>) -> Option<usize> {
        let mut candidate_priority = priority;
        let mut candidate_track = track;
        let mut candidate_slot = None;
        let mut only_released_voices_compete = false;

        for (index, slot) in self.direct_sound_slots.iter().enumerate() {
            let Some(voice) = slot else {
                return Some(index);
            };
            if voice.is_stopping() {
                if !only_released_voices_compete {
                    only_released_voices_compete = true;
                    candidate_priority = voice.priority();
                    candidate_track = self.direct_sound_key(index);
                    candidate_slot = Some(index);
                    continue;
                }
            } else if only_released_voices_compete {
                continue;
            }

            let voice_priority = voice.priority();
            let voice_track = self.direct_sound_key(index);
            if voice_priority < candidate_priority
                || (voice_priority == candidate_priority && voice_track >= candidate_track)
            {
                candidate_priority = voice_priority;
                candidate_track = voice_track;
                candidate_slot = Some(index);
            }
        }

        candidate_slot
    }

    /// Start a CGB voice for the default owner if its fixed hardware slot is
    /// reusable.
    pub fn add_cgb_voice(&mut self, voice: CgbVoice) -> bool {
        self.add_cgb_voice_for(TrackOwner::default(), voice)
    }

    /// Start a CGB voice whose track belongs to `owner` if its fixed hardware
    /// slot is reusable.
    pub fn add_cgb_voice_for(&mut self, owner: TrackOwner, mut voice: CgbVoice) -> bool {
        let slot = voice.channel().slot();
        if let Some(occupant) = &self.cgb_slots[slot] {
            let incoming = voice.track().map(|track| TrackKey::new(owner, track));
            let reusable = occupant.is_stopping()
                || occupant.priority() < voice.priority()
                || (occupant.priority() == voice.priority()
                    && Self::owned_key(self.cgb_owners[slot], occupant.track()) >= incoming);
            if !reusable {
                return false;
            }
        }
        let hardware = &mut self.idle_cgb_hardware[slot];
        if let Some(occupant) = self.cgb_slots[slot]
            .as_ref()
            .filter(|voice| voice.initial_trigger_committed())
        {
            *hardware = Some(occupant.clone());
        }
        if let Some(previous) = hardware.as_ref() {
            voice.carry_hardware_state_from(previous);
        }
        voice.set_seq(self.take_note_on_ordinal());
        self.cgb_slots[slot] = Some(voice);
        self.cgb_owners[slot] = owner;
        true
    }

    fn owned_key(owner: TrackOwner, track: Option<usize>) -> Option<TrackKey> {
        track.map(|track| TrackKey::new(owner, track))
    }

    fn direct_sound_voices_on(&mut self, key: TrackKey) -> impl Iterator<Item = &mut Voice> {
        self.direct_sound_slots
            .iter_mut()
            .zip(&self.direct_sound_owners)
            .filter_map(move |(slot, &owner)| {
                slot.as_mut()
                    .filter(|voice| Self::owned_key(owner, voice.track()) == Some(key))
            })
    }

    fn cgb_voices_on(&mut self, key: TrackKey) -> impl Iterator<Item = &mut CgbVoice> {
        self.cgb_slots
            .iter_mut()
            .zip(&self.cgb_owners)
            .filter_map(move |(slot, &owner)| {
                slot.as_mut()
                    .filter(|voice| Self::owned_key(owner, voice.track()) == Some(key))
            })
    }

    /// Tick the note-off gate of every voice currently owned by `track` down
    /// by one sequencer tick.
    ///
    /// Upstream `MPlayMain` walks each track's own channel chain at the top
    /// of that track's pass (`m4a_1.s:1191`-`:1212`), so a later track's gate
    /// cannot expire before an earlier track allocates. Ownership is the
    /// voice's current track: a voice stolen by an earlier track is no longer
    /// on this track's chain. A track of another [`TrackOwner`] is never on
    /// this chain, whatever its index.
    pub fn tick_gates(&mut self, track: impl Into<TrackKey>) {
        let key = track.into();
        for voice in self.direct_sound_voices_on(key) {
            voice.tick_gate();
        }
        for voice in self.cgb_voices_on(key) {
            voice.tick_gate();
        }
    }

    /// Release the newest voice on `track` with the given MIDI `key`.
    ///
    /// A CGB candidate must pass [`CgbVoice`]'s end-tie eligibility rather
    /// than merely be non-stopping; DirectSound has no such divergence and
    /// keeps the plain `!is_stopping()` test.
    pub fn note_off_track(&mut self, track: impl Into<TrackKey>, key: u8) {
        let track = track.into();
        let direct_sound_matches = self
            .direct_sound_slots
            .iter()
            .zip(&self.direct_sound_owners)
            .enumerate()
            .filter_map(|(index, (voice, &owner))| {
                voice.as_ref().map(|voice| (index, owner, voice))
            })
            .filter(|(_, owner, voice)| {
                Self::owned_key(*owner, voice.track()) == Some(track)
                    && !voice.is_stopping()
                    && voice.midi_key() == key
            })
            .map(|(index, _, voice)| (voice.seq(), VoiceSlot::DirectSound(index)));
        let cgb_matches = self
            .cgb_slots
            .iter()
            .zip(&self.cgb_owners)
            .enumerate()
            .filter_map(|(index, (voice, &owner))| {
                voice.as_ref().map(|voice| (index, owner, voice))
            })
            .filter(|(_, owner, voice)| {
                Self::owned_key(*owner, voice.track()) == Some(track)
                    && voice.is_end_tie_eligible()
                    && voice.midi_key() == key
            })
            .map(|(index, _, voice)| (voice.seq(), VoiceSlot::Cgb(index)));

        let newest_match = direct_sound_matches
            .chain(cgb_matches)
            .max_by_key(|(ordinal, _)| *ordinal)
            .map(|(_, slot)| slot);

        match newest_match {
            Some(VoiceSlot::DirectSound(index)) => {
                if let Some(voice) = &mut self.direct_sound_slots[index] {
                    voice.note_off();
                }
            }
            Some(VoiceSlot::Cgb(index)) => {
                if let Some(voice) = &mut self.cgb_slots[index] {
                    voice.note_off();
                }
            }
            None => {}
        }
    }

    /// Release every voice on `track` and give up its allocation ownership.
    pub fn release_track(&mut self, track: impl Into<TrackKey>) {
        let key = track.into();
        for voice in self.direct_sound_voices_on(key) {
            if !voice.is_stopping() {
                voice.note_off();
            }
            voice.detach_track();
        }
        for voice in self.cgb_voices_on(key) {
            if !voice.is_stopping() {
                voice.note_off();
            }
            voice.detach_track();
        }
    }

    /// Stop every voice on `track` and vacate its slot immediately, matching
    /// `TrackStop`'s channel clears (`m4a_1.s:1480`-`:1500`) rather than
    /// [`Self::release_track`]'s graceful note-off.
    pub fn stop_track(&mut self, track: impl Into<TrackKey>) {
        let key = track.into();
        for (slot, &owner) in self
            .direct_sound_slots
            .iter_mut()
            .zip(&self.direct_sound_owners)
        {
            if slot
                .as_ref()
                .is_some_and(|voice| Self::owned_key(owner, voice.track()) == Some(key))
            {
                *slot = None;
            }
        }
        for (index, (slot, &owner)) in self.cgb_slots.iter_mut().zip(&self.cgb_owners).enumerate() {
            if let Some(voice) = slot {
                if Self::owned_key(owner, voice.track()) == Some(key) {
                    Self::off_write_cgb_hardware(voice, &mut self.idle_cgb_hardware[index]);
                    *slot = None;
                }
            }
        }
    }

    /// Apply the retirement off-write to the hardware a slot really holds
    /// (a no-op for Wave). A voice that never reached its initial trigger (cancelled
    /// while pending) wrote nothing, so the retained committed state, not
    /// the cancelled note's own frequency/sweep, takes the off-write.
    fn off_write_cgb_hardware(voice: &CgbVoice, hardware: &mut Option<CgbVoice>) {
        if voice.initial_trigger_committed() {
            *hardware = Some(voice.clone());
        }
        if let Some(committed) = hardware {
            committed.apply_hardware_off_write();
        }
    }

    /// Apply updated track volume and panning to every live voice on `track`.
    pub fn set_track_volume(&mut self, track: impl Into<TrackKey>, vol_mr: u8, vol_ml: u8) {
        let key = track.into();
        for voice in self.direct_sound_voices_on(key) {
            voice.set_track_volume(vol_mr, vol_ml);
        }
        for voice in self.cgb_voices_on(key) {
            voice.set_track_volume(vol_mr, vol_ml);
        }
    }

    /// Apply updated track pitch to every live voice on `track`.
    pub fn set_track_pitch(&mut self, track: impl Into<TrackKey>, key_m: i32, pit_m: u8) {
        let key = track.into();
        for voice in self.direct_sound_voices_on(key) {
            voice.set_track_pitch(key_m, pit_m);
        }
        for voice in self.cgb_voices_on(key) {
            voice.set_track_pitch(key_m, pit_m);
        }
    }

    /// Render one frame of interleaved stereo samples and retire silent voices.
    ///
    /// # Panics
    ///
    /// Panics if `out.len() != SAMPLES_PER_FRAME * 2`.
    pub fn mix_frame(&mut self, out: &mut [f32]) {
        assert_eq!(
            out.len(),
            SAMPLES_PER_FRAME * 2,
            "mix_frame expects one frame of interleaved stereo",
        );

        self.reverb.seed_frame(&mut self.mix_buffer);

        for slot in &mut self.direct_sound_slots {
            if let Some(voice) = slot {
                voice.begin_frame(self.master_volume);
                voice.render(&mut self.mix_buffer);
                if !voice.is_active() {
                    *slot = None;
                }
            }
        }

        // Wrap and commit the DirectSound-only frame before CGB renders, so
        // CGB output never enters the DirectSound reverb ring (m4a_1.s:88..119).
        // Each output sample is one 8-bit lane that wraps modulo 256, never
        // saturating (m4a_1.s:308..339).
        for sample in &mut self.mix_buffer {
            *sample = (wrap_to_s8(sample.0), wrap_to_s8(sample.1));
        }
        self.reverb.commit_frame(&self.mix_buffer);

        self.sequencer
            .advance_clocks_into(self.mix_buffer.len(), &mut self.clocks);
        debug_assert!(
            self.clocks.sweep.len() <= MAX_SWEEP_TICKS_PER_FRAME
                && self.clocks.length.len() <= MAX_LENGTH_TICKS_PER_FRAME
                && self.clocks.envelope.len() <= MAX_ENVELOPE_TICKS_PER_FRAME,
            "a frame's tick buffers must never have to grow",
        );
        self.psg_offsets.fill((0, 0));
        let extra_envelope_iteration = self.cgb_envelope_cadence.advance_frame();
        for (index, slot) in self.cgb_slots.iter_mut().enumerate() {
            if let Some(voice) = slot {
                voice.set_sequencer_step(self.clocks.start_step);
                voice.begin_frame(extra_envelope_iteration);
                if voice.initial_trigger_committed() {
                    self.idle_cgb_hardware[index] = None;
                }
                // A voice retiring this frame renders nothing: the idle-duty
                // loop below accounts for the whole frame's silence, so a
                // hardware-muted voice's unconditional catch-up in `render`
                // must not also advance it (`CgbVoice::render`'s doc).
                if voice.is_active() {
                    voice.render_with_offsets(
                        &mut self.mix_buffer,
                        Some(&mut self.psg_offsets),
                        &self.clocks.sweep,
                        &self.clocks.length,
                        &self.clocks.envelope,
                    );
                }
                if !voice.is_active() {
                    Self::off_write_cgb_hardware(voice, &mut self.idle_cgb_hardware[index]);
                    *slot = None;
                }
            }
        }
        // A vacated square slot's hardware register keeps advancing while no
        // voice occupies it (`CgbVoice::advance_idle_duty`'s doc); a vacated
        // noise slot keeps clocking and emitting its latch until the restarted
        // LFSR settles it (`CgbVoice::render_idle_hardware`'s doc).
        for (index, idle) in self.idle_cgb_hardware.iter_mut().enumerate() {
            if self.cgb_slots[index].is_none() {
                if let Some(hardware) = idle {
                    hardware.render_idle_hardware(
                        &mut self.mix_buffer,
                        Some(&mut self.psg_offsets),
                        &self.clocks.sweep,
                        &self.clocks.length,
                    );
                }
            }
        }

        // Saturate the unipolar sum (`mgba/src/gba/audio.c:343-351`), then
        // remove the midpoints: native DC removal comes after the clip.
        for (sample, offset) in self.mix_buffer.iter_mut().zip(&self.psg_offsets) {
            *sample = (
                remove_midpoint(clip_to_s8(sample.0 + offset.0), offset.0),
                remove_midpoint(clip_to_s8(sample.1 + offset.1), offset.1),
            );
        }

        for (frame, &(left, right)) in self.mix_buffer.iter().enumerate() {
            out[frame * 2] = normalise_s8(left);
            out[frame * 2 + 1] = normalise_s8(right);
        }
    }
}

fn clip_to_s8(sample: i32) -> i32 {
    sample.clamp(-128, 127)
}

/// Removes `offset` from a saturated sample without leaving the s8 range the
/// output transport carries: the clip already bounds the top, so only the floor
/// can bind (see the module docs).
fn remove_midpoint(saturated: i32, offset: i32) -> i32 {
    (saturated - offset).max(-128)
}

/// Reduce a DirectSound sum to the signed byte lane upstream stores it in:
/// `mul`/`bic 0xFF0000`/`add ... ror 8` leaves only bits 24..=31 of each voice
/// term, so the lane wraps modulo 256 with no carry into its neighbour.
fn wrap_to_s8(sample: i32) -> i32 {
    (sample.wrapping_add(128) & 0xFF) - 128
}

fn normalise_s8(sample: i32) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "bounded to [-128, 127] by clip_to_s8 and remove_midpoint, every \
                  value is exactly representable in f32"
    )]
    let value = sample as f32;
    value / 128.0
}

#[cfg(test)]
#[path = "mixer_test_support.rs"]
mod test_support;

#[cfg(test)]
#[expect(
    clippy::cast_precision_loss,
    reason = "expected values are computed from small integer terms whose casts \
              are exact at these magnitudes"
)]
#[path = "mixer_mixing.rs"]
mod tests;

#[cfg(test)]
#[expect(
    clippy::float_cmp,
    reason = "silence checks compare exactly-representable zero on purpose"
)]
#[path = "mixer_tie.rs"]
mod tie_tests;

#[cfg(test)]
#[path = "mixer_sweep.rs"]
mod sweep_tests;

#[cfg(test)]
#[expect(
    clippy::cast_precision_loss,
    reason = "expected values are computed from small integer terms whose casts \
              are exact at these magnitudes"
)]
#[path = "mixer_reverb.rs"]
mod reverb_tests;

#[cfg(test)]
#[path = "mixer_idle_duty.rs"]
mod idle_duty_tests;

#[cfg(test)]
#[path = "mixer_wave_rotation.rs"]
mod wave_rotation_tests;

#[cfg(test)]
#[path = "mixer_psg_balance.rs"]
mod psg_balance_tests;

#[cfg(test)]
#[path = "mixer_length.rs"]
mod length_tests;

#[cfg(test)]
#[path = "mixer_hardware_envelope.rs"]
mod hardware_envelope_tests;

#[cfg(test)]
#[path = "mixer_owners.rs"]
mod owner_tests;
