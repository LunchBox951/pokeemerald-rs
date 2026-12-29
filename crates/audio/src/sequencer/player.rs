//! One music player's song state, advanced against a mixer it does not own.
//!
//! A [`Player`] is upstream's `MusicPlayerInfo` and its tracks: tempo
//! accumulator, per-track state, fade latch and pause status. The mixer is the
//! shared sound engine every player allocates from and that mixes once per
//! frame (`m4a_1.s:20-62`), so every operation that touches voices takes it
//! as an argument. [`Sequencer`] pairs one player with its own mixer;
//! [`MultiSequencer`](super::MultiSequencer) pairs several with one.

use super::mem_acc::SharedMemAcc;
use super::{
    BurstProbe, FadeStep, Mixer, Sequencer, Song, TempoControl, TrackState, TEMPO_UNIT,
    TRACK_VOLUME_SCALE,
};
use crate::mixer::{TrackKey, TrackOwner};

/// The song status `MPlayStart`'s admission test reads (`m4a.c:622`..`:628`).
#[derive(Debug)]
pub(super) struct StatusLatch {
    /// `MPT_FLG_START` on the first track: the song was started and its first
    /// tick has not begun (`m4a.c:646`, cleared at `m4a_1.s:1185`).
    pub(super) start_pending: bool,
    /// The committed `MUSICPLAYER_STATUS_TRACK` mask, as a flag: whether any
    /// track existed when the last whole tick began. Upstream builds the mask
    /// during the tick and stores it after the last track, so the tick whose
    /// `Fine` ends the final track still leaves it set (`m4a_1.s:1179`,
    /// `:1341`).
    pub(super) live: bool,
    /// The mask the tick in progress is building; becomes [`Self::live`]
    /// when the tick completes, so a yielded tick commits nothing early.
    entry_live: bool,
}

/// Song and track state of one player.
///
/// Fields are visible to the `sequencer` module and its test modules only;
/// the type is never named outside this crate.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent latches over one player, not a state machine"
)]
pub struct Player {
    /// The key namespace this player's tracks use in a shared mixer.
    pub(super) owner: TrackOwner,
    pub(super) song: Song,
    pub(super) tracks: Vec<TrackState>,
    pub(super) bursts: Vec<BurstProbe>,
    /// Base tempo, player multiplier and the effective tempo that drives the
    /// tick accumulator.
    pub(super) tempo: TempoControl,
    /// The tick accumulator (`tempoC`). It is wider than upstream's 16 bits
    /// so a frame's addition of any 16-bit effective tempo cannot overflow.
    pub(super) tempo_c: u32,
    /// The engine's `MEMACC` area: shared with every other player of a
    /// [`MultiSequencer`](super::MultiSequencer), private to a lone
    /// [`Sequencer`].
    pub(super) mem_acc: SharedMemAcc,
    pub(super) paused: bool,
    /// The pause bit a tick that found no live track stores
    /// (`m4a_1.s:1345`..`:1349`): `MPlayMain` returns on it before
    /// `FadeOutBody`. It is not [`Self::paused`], which a stopped or faded
    /// song carries and which a finite-song restart reads as an explicit stop.
    no_tracks_left: bool,
    /// The track whose zero-wait run yielded mid-tick. That logical tick is
    /// unfinished: the next frame resumes it at this track before anything
    /// else (`MPlayMain` walks every track within one tick,
    /// `m4a_1.s:1173`-`:1355`).
    pub(super) suspended_tick: Option<usize>,
    /// A fade step handed to a frame whose tick was suspended. `FadeOutBody`
    /// runs only when the next `MPlayMain` begins (`m4a_1.s:1152`-`:1169`),
    /// after `SoundMain` has mixed the completed tick (`m4a_1.s:51`-`:62`),
    /// so the step waits for the yielded frame's ticks, propagation and mix
    /// to complete and `render_completed_frame` applies it then, through
    /// either render path; a later step replaces it.
    pub(super) pending_fade: Option<FadeStep>,
    /// A fade step a [`MultiSequencer`](super::MultiSequencer) frame handed
    /// to this player before its turn came. `FadeOutBody` runs inside this
    /// player's own `MPlayMain`, after the players ahead of it
    /// (`m4a_1.s:1140`..`:1144`, `:1163`), so the step applies when the group
    /// reaches this player, which may be in a later call if an earlier
    /// player's tick yields first; a later step replaces it.
    pub(super) turn_fade: Option<FadeStep>,
    /// A [`MultiSequencer`](super::MultiSequencer) frame yielded before it
    /// finished this player's turn, so a control written now belongs to the
    /// next frame. It outlasts a stop that ends the yielding player's hold.
    pub(super) awaits_held_frame: bool,
    /// A `panX` write that arrived while a frame was held. The upstream
    /// control runs between whole `MPlayMain` passes, so it waits for the
    /// completed frame's mix, like [`Self::pending_fade`]; a later write
    /// replaces it.
    pending_pan: Option<i8>,
    /// [`Self::pending_pan`]'s counterpart for `m4aMPlayPitchControl`.
    pending_pitch: Option<i16>,
    /// [`Self::pending_pan`]'s counterpart for `m4aMPlayVolumeControl`: a
    /// control written after [`Self::pending_fade`] was queued, which runs
    /// after it.
    pending_volume: Option<u16>,
    /// A control that was already waiting when [`Self::pending_fade`] was
    /// queued: it ran before that step, which overwrites it, but stays in
    /// force if the step is dropped.
    volume_before_fade: Option<u16>,
    /// What `MPlayStart`'s admission test reads of the song.
    /// No tick has begun since `MPlayStart` zeroed the status (`m4a.c:629`),
    /// trackless song or not. Until one does, nothing has stored the pause
    /// bit a tick without live tracks leaves (`m4a_1.s:1341`).
    pub(super) first_tick_pending: bool,
    pub(super) status: StatusLatch,
}

impl Player {
    pub(super) fn new(song: Song, owner: TrackOwner) -> Self {
        Self::with_mem_acc(song, owner, SharedMemAcc::default())
    }

    /// A player that reads and writes `mem_acc`, the area of the engine it
    /// joins.
    pub(super) fn with_mem_acc(song: Song, owner: TrackOwner, mem_acc: SharedMemAcc) -> Self {
        let tracks = (0..song.track_count()).map(|_| TrackState::new()).collect();
        let bursts = (0..song.track_count()).map(|_| BurstProbe::new()).collect();
        let tempo = TempoControl::new(song.initial_tempo());
        let start_pending = song.track_count() > 0;
        Self {
            owner,
            song,
            tracks,
            bursts,
            tempo,
            tempo_c: 0,
            mem_acc,
            paused: false,
            no_tracks_left: false,
            suspended_tick: None,
            pending_fade: None,
            turn_fade: None,
            awaits_held_frame: false,
            pending_pan: None,
            pending_pitch: None,
            pending_volume: None,
            volume_before_fade: None,
            first_tick_pending: true,
            status: StatusLatch {
                // `MPlayStart` writes `MPT_FLG_START` only on tracks the
                // song has (`m4a.c:643-656`), so a trackless song guards
                // nothing.
                start_pending,
                live: false,
                entry_live: false,
            },
        }
    }

    fn key(&self, track_id: usize) -> TrackKey {
        TrackKey::new(self.owner, track_id)
    }

    /// Whether every track has ended.
    pub(super) fn tracks_ended(&self) -> bool {
        self.tracks.iter().all(|track| track.ended)
    }

    /// Whether a frame ending now must not be mixed: a tick yielded and a
    /// running player has not yet completed it.
    pub(super) fn holds_mix(&self) -> bool {
        self.suspended_tick.is_some() && !self.paused
    }

    /// Whether a control must wait: the frame it would change has begun and
    /// not mixed.
    fn defers_controls(&self) -> bool {
        self.awaits_held_frame || self.holds_mix()
    }

    /// Stops every not-yet-ended track's voices outright and latches
    /// `paused`, matching `TrackStop` (`m4a_1.s:1469`-`:1506`) and
    /// `MUSICPLAYER_STATUS_PAUSE` (`m4a.c:720`-`:740`).
    pub(super) fn pause(&mut self, mixer: &mut Mixer) {
        if self.paused {
            return;
        }
        self.paused = true;
        for (track_id, track) in self.tracks.iter().enumerate() {
            if !track.ended {
                mixer.stop_track(TrackKey::new(self.owner, track_id));
            }
        }
    }

    /// The terminal step of an ordinary fade: pauses like [`Self::pause`],
    /// and also ends every track and clears the track status and the pending
    /// `START` flag, which upstream overwrites with the bare pause bit and
    /// zeroed track flags (`m4a.c:725`..`:740`). A plain stop leaves all of
    /// them as they were, which is what lets a continue resume it.
    ///
    /// An already-paused player is left alone: its `MPlayMain` returns on
    /// the pause bit before `FadeOutBody` runs (`m4a_1.s:1154`..`:1157`,
    /// `:1163`), so a step reaching a stopped player keeps the status the
    /// stop left, a suspended tick's track bit included.
    pub(super) fn pause_after_fade(&mut self, mixer: &mut Mixer) {
        if self.paused {
            return;
        }
        self.pause(mixer);
        // Upstream zeroes every track's flags, so no track survives to be
        // continued (`m4a.c:724`..`:740`).
        for track in &mut self.tracks {
            track.ended = true;
        }
        self.status.live = false;
        self.status.start_pending = false;
        self.first_tick_pending = false;
    }

    /// Queues a fade step behind a suspended tick (or a finished turn). A
    /// later step replaces an earlier one, and a volume step also replaces an
    /// older `m4aMPlayVolumeControl` still waiting there, which ran before it
    /// (`FadeOutBody` belongs to the next `MPlayMain`, `m4a_1.s:1152`..`:1169`).
    /// A control written after the step is queued later and still wins.
    pub(super) fn defer_fade_step(&mut self, step: FadeStep) {
        if matches!(step, FadeStep::Volume(_)) {
            if let Some(volume) = self.pending_volume.take() {
                self.volume_before_fade = Some(volume);
            }
        }
        self.pending_fade = Some(step);
    }

    fn stage_fade_volume(&mut self, vol_x: u8) {
        // Every step raises `VOLCHG`, even one that stores the volume the
        // track already has (`m4a.c:753`..`:757`). A song still waiting for
        // its first tick has the step reset by the `START` branch
        // (`m4a_1.s:1214`..`:1225`), as a control is.
        for track in self.tracks.iter_mut().filter(|track| !track.ended) {
            track.vol_x = vol_x;
            track.vol_dirty = true;
        }
    }

    /// Returns every live track's `volX` to full scale; see
    /// [`Sequencer::restore_full_volume`]. The restoration is a volume control
    /// written after the fade it cancels, not a fade step: it drops the steps
    /// the fade has not taken, outranks any older queued control, and is not
    /// itself dropped when the caller later replaces its fade schedule.
    pub(super) fn restore_full_volume(&mut self) {
        self.discard_fade_steps();
        self.set_volume_x(u16::from(TRACK_VOLUME_SCALE) * 4);
    }

    /// Run the tempo accumulator for one frame, firing ticks as it crosses
    /// [`TEMPO_UNIT`] (`m4a_1.s:1169`..`:1359`).
    ///
    /// A paused player does nothing: `MPlayMain` returns at once while the
    /// pause bit of its status is set (`m4a_1.s:1154`-`:1157`), without
    /// advancing tempo, gates or tracks, and the mixer keeps rendering the
    /// voices it holds.
    ///
    /// A player whose last tick found no live track does nothing either: that
    /// tick stored the pause bit in place of the track status and left
    /// `tempoC` unreduced (`m4a_1.s:1345`-`:1350`). The accumulator therefore
    /// still holds a whole [`TEMPO_UNIT`] when `m4aMPlayFadeIn` clears the
    /// bit, so the resumed player ticks on its very next frame at any tempo.
    ///
    /// # Overflow
    ///
    /// A frame that ends on a tick with a live track leaves
    /// `tempo_c < TEMPO_UNIT`, and a frame that resumes a suspended tick adds
    /// no tempo. Only a fade-in over an ended song adds to an unreduced
    /// accumulator, once per fade-in, and both additions saturate. The effective tempo is a 16-bit value
    /// ([`TempoControl`]). A zero effective tempo adds nothing, so no tick
    /// fires and the accumulator keeps its value.
    pub(super) fn advance_frame(&mut self, mixer: &mut Mixer) {
        if self.paused || self.no_tracks_left {
            return;
        }
        if let Some(track_id) = self.suspended_tick {
            // This frame continues the frame whose tick yielded: its tempo
            // was already added, so only that frame's remaining ticks run.
            if !self.finish_tick(mixer, track_id, false) {
                return;
            }
            self.keep_unit_of_an_empty_tick();
        } else {
            self.tempo_c = self
                .tempo_c
                .saturating_add(u32::from(self.tempo.effective()));
        }
        while !self.no_tracks_left && self.tempo_c >= u32::from(TEMPO_UNIT) {
            self.tempo_c -= u32::from(TEMPO_UNIT);
            if !self.finish_tick(mixer, 0, true) {
                return;
            }
            self.keep_unit_of_an_empty_tick();
        }
        // Once per frame after every tick, matching `MPlayMain`'s single
        // pass after its tempo loop (`m4a_1.s:1169`-`:1175`, `:1341`-`:1360`).
        // A suspended tick returns above, so a half-run burst's volume or
        // pitch never reaches a voice.
        self.propagate_dirty_tracks(mixer);
    }

    /// Returns the [`TEMPO_UNIT`] a tick took when that tick found no live
    /// track: upstream stores the pause bit and returns before
    /// `subs r0, 150` (`m4a_1.s:1345`-`:1352`), so such a tick costs nothing.
    fn keep_unit_of_an_empty_tick(&mut self) {
        if self.no_tracks_left {
            self.tempo_c = self.tempo_c.saturating_add(u32::from(TEMPO_UNIT));
        }
    }

    /// Stages the fade step that waited on a suspended tick, or pauses on its
    /// terminal step, along with the controls that waited for the frame. Runs
    /// after the completed frame's mix.
    ///
    /// A step still waiting when the player is stopped keeps waiting: a
    /// paused `MPlayMain` skips `FadeOutBody` and leaves the fade armed
    /// (`m4a_1.s:1154`..`:1163`, `m4a.c:698`), so it runs once the player
    /// continues. The controls queued around it wait with it and keep their
    /// order. With no step waiting, a stopped player takes its controls here.
    pub(super) fn apply_pending_fade(&mut self, mixer: &mut Mixer) {
        if self.pending_fade.is_some() && !self.takes_fade_step() {
            return;
        }
        if let Some(volume) = self.volume_before_fade.take() {
            self.write_volume_x(volume);
        }
        let step = self.pending_fade.take();
        self.apply_fade_step(mixer, step);
        if let Some(pan) = self.pending_pan.take() {
            self.set_pan_x(pan);
        }
        if let Some(pitch) = self.pending_pitch.take() {
            self.set_pitch_x(pitch);
        }
        if let Some(volume) = self.pending_volume.take() {
            self.write_volume_x(volume);
        }
    }

    /// Stages the fade step a group handed to this player before its turn,
    /// or pauses on its terminal step. Runs at the player's turn, before it
    /// advances. Like [`Self::apply_pending_fade`], it waits out a stop.
    pub(super) fn apply_turn_fade(&mut self, mixer: &mut Mixer) {
        if !self.takes_fade_step() {
            return;
        }
        let step = self.turn_fade.take();
        self.apply_fade_step(mixer, step);
    }

    /// Whether `FadeOutBody` can run for this player: neither the explicit
    /// stop latch nor the pause bit a tick without live tracks stores is set.
    /// `MPlayMain` returns on either before `FadeOutBody`
    /// (`m4a_1.s:1154`..`:1163`, `:1345`..`:1349`). The two stay distinct
    /// fields: a natural end is not a stop, so the paused status and a
    /// finite-song restart never see it as one.
    pub(super) fn takes_fade_step(&self) -> bool {
        !self.paused && !self.no_tracks_left
    }

    /// `FadeOutBody` runs inside `MPlayMain` after its pause-bit return
    /// (`m4a_1.s:1154`..`:1163`), so a paused player, or one whose song ended
    /// on its own, takes no step at all.
    pub(super) fn apply_fade_step(&mut self, mixer: &mut Mixer, step: Option<FadeStep>) {
        if !self.takes_fade_step() {
            return;
        }
        match step {
            Some(FadeStep::Finish) => self.pause_after_fade(mixer),
            Some(FadeStep::Suspend) => self.pause(mixer),
            Some(FadeStep::Volume(vol_x)) => self.stage_fade_volume(vol_x),
            Some(FadeStep::Idle) | None => {}
        }
    }

    /// `MPlayContinue` (`m4a.c:48`..`:55`): clears the pause bit and nothing
    /// else, whether a stop, a fade or a tick without live tracks stored it.
    /// A fade step still waiting stays armed.
    pub(super) fn resume(&mut self) {
        self.paused = false;
        self.no_tracks_left = false;
    }

    /// `m4aMPlayFadeIn`'s side effect on the player: clears the pause bit so
    /// the tracks carry on from where they stopped (`m4a.c:219`..`:229`).
    /// A step still waiting on a suspended tick belongs to the fade this
    /// replaces and is dropped with it.
    pub(super) fn begin_fade_in(&mut self) {
        self.paused = false;
        self.no_tracks_left = false;
        self.discard_fade_steps();
    }

    /// Drops the fade steps this player has not yet taken: the one waiting on
    /// a suspended tick and the one waiting for its turn. A caller replacing
    /// its fade schedule calls this, because upstream's replacement
    /// overwrites the counter, interval and volume the next `FadeOutBody`
    /// reads (`m4a.c:58`..`:68`, `:207`..`:229`) and keeps no queue of older
    /// steps. A step already applied stays applied, and so does a volume
    /// control queued before the dropped step.
    pub(super) fn discard_fade_steps(&mut self) {
        self.pending_fade = None;
        self.turn_fade = None;
    }

    /// Whether this player is about to begin a new `MPlayMain`: it is not
    /// paused, has not stored the pause bit over an empty track status, and
    /// holds no suspended tick to resume, so its `FadeOutBody` runs now
    /// (`m4a_1.s:1154`..`:1169`).
    pub(super) fn takes_new_turn(&self) -> bool {
        !self.paused && !self.no_tracks_left && self.suspended_tick.is_none()
    }

    /// `m4aMPlayPanpotControl` over every track (`m4a.c:1314`..`:1343`): each
    /// live track's `panX` becomes `pan` and its volume is recomputed by the
    /// next whole frame's propagation pass.
    pub(super) fn set_pan_x(&mut self, pan: i8) {
        if self.defers_controls() {
            self.pending_pan = Some(pan);
            return;
        }
        // The newest write wins over one still waiting on a tick.
        self.pending_pan = None;
        for track in self.tracks.iter_mut().filter(|track| !track.ended) {
            track.pan_x = pan;
            track.vol_dirty = true;
        }
    }

    /// `m4aMPlayPitchControl` over every track (`m4a.c:1279`..`:1312`): each
    /// live track's `keyShiftX` becomes the signed high byte of `pitch` and
    /// its `pitX` the low byte, and its pitch is recomputed by the next whole
    /// frame's propagation pass.
    pub(super) fn set_pitch_x(&mut self, pitch: i16) {
        if self.defers_controls() {
            self.pending_pitch = Some(pitch);
            return;
        }
        // The newest write wins over one still waiting on a tick.
        self.pending_pitch = None;
        let [coarse, fine] = pitch.to_be_bytes();
        let coarse = i8::from_be_bytes([coarse]);
        for track in self.tracks.iter_mut().filter(|track| !track.ended) {
            track.key_shift_x = coarse;
            track.pit_x = fine;
            track.pitch_dirty = true;
        }
    }

    /// `m4aMPlayVolumeControl` over every track (`m4a.c:1245`..`:1277`): each
    /// live track's `volX` becomes `volume / 4` (a byte field).
    pub(super) fn set_volume_x(&mut self, volume: u16) {
        if self.defers_controls() {
            self.pending_volume = Some(volume);
            return;
        }
        // The newest write wins over one still waiting on a tick or queued
        // behind it, but an unreached player's own turn step still follows.
        self.pending_volume = None;
        self.volume_before_fade = None;
        if matches!(self.pending_fade, Some(FadeStep::Volume(_))) {
            self.pending_fade = None;
        }
        self.write_volume_x(volume);
    }

    fn write_volume_x(&mut self, volume: u16) {
        let vol_x = u8::try_from((volume / 4) & u16::from(u8::MAX)).unwrap_or(0);
        for track in self.tracks.iter_mut().filter(|track| !track.ended) {
            track.vol_x = vol_x;
            track.vol_dirty = true;
        }
    }

    /// `m4aMPlayImmInit` (`m4a.c:232`..`:255`): runs the first tick's track
    /// initialisation now, on a song still waiting for its first tick, and
    /// clears the `START` flag that guards it. Songs already ticking have no
    /// `START` track and are left alone.
    pub(super) fn init_pending_tracks(&mut self) {
        if !self.status.start_pending {
            return;
        }
        self.status.start_pending = false;
        for track in &mut self.tracks {
            track.pan_x = 0;
            track.key_shift_x = 0;
            track.pit_x = 0;
            track.vol_x = TRACK_VOLUME_SCALE;
            track.vol_dirty = false;
            track.pitch_dirty = false;
        }
    }

    /// The `MPT_FLG_START` branch of `MPlayMain` zeroes a track's `panX` along
    /// with the rest of its first 64 bytes and stores `volX = 0x40`
    /// (`m4a_1.s:1214`..`:1230`), so a pan or volume written ahead of the
    /// first tick without [`Self::init_pending_tracks`] is lost, a fade step
    /// included: `FadeOutBody` runs ahead of the branch (`m4a_1.s:1163`).
    fn reset_start_tracks(&mut self) {
        for track in &mut self.tracks {
            track.pan_x = 0;
            track.key_shift_x = 0;
            track.pit_x = 0;
            track.vol_x = TRACK_VOLUME_SCALE;
        }
    }

    /// Runs the tick from `first` onward. `first_ticks_gates` is `false`
    /// when `first` resumes a yielded run whose gates already expired this
    /// tick. Returns `false` if a run yielded, recording where the tick
    /// resumes.
    pub(super) fn finish_tick(
        &mut self,
        mixer: &mut Mixer,
        first: usize,
        first_ticks_gates: bool,
    ) -> bool {
        self.suspended_tick = None;
        if first == 0 && first_ticks_gates {
            if self.status.start_pending {
                self.reset_start_tracks();
            }
            self.status.start_pending = false;
            self.first_tick_pending = false;
            self.status.entry_live = self.tracks.iter().any(|track| !track.ended);
        }
        for track_id in first..self.tracks.len() {
            self.step_track(mixer, track_id, first_ticks_gates || track_id != first);
            if self.bursts[track_id].yielded {
                self.suspended_tick = Some(track_id);
                return false;
            }
        }
        self.status.live = self.status.entry_live;
        self.no_tracks_left = !self.status.entry_live;
        true
    }

    fn step_track(&mut self, mixer: &mut Mixer, track_id: usize, tick_gates: bool) {
        let key = self.key(track_id);
        let Self {
            song,
            tracks,
            bursts,
            tempo,
            mem_acc,
            ..
        } = self;
        // Per-track gate expiry precedes that track's commands, as in
        // `MPlayMain`'s per-track chain walk (`m4a_1.s:1191`-`:1212`).
        if tick_gates && !tracks[track_id].ended {
            mixer.tick_gates(key);
        }
        let mut cells = mem_acc.lock();
        // The accumulator is shared by every track of every player on the
        // engine. A snapshot taken before another track's write compared
        // against older contents, so it is retaken on this track's next
        // command.
        let probe = &mut bursts[track_id];
        if probe.seen_writes != cells.writes && probe.snapshot.is_some() {
            probe.snapshot = None;
            probe.next_snapshot = Some(probe.steps.saturating_add(1));
        }
        let before = cells.area.clone();
        Sequencer::process_track(
            song,
            &mut tracks[track_id],
            probe,
            mixer,
            key,
            tempo,
            &mut cells.area,
        );
        if cells.area != before {
            cells.writes += 1;
        }
        probe.seen_writes = cells.writes;
    }

    /// The deferred recompute behind `MPT_FLG_VOLCHG`/`MPT_FLG_PITCHG`:
    /// pushes each dirty, live track's volume and pitch into its voices and
    /// clears both flags (`m4a_1.s:1361`-`:1441`). A track ended by `Fine`
    /// this frame has no flags left to apply.
    fn propagate_dirty_tracks(&mut self, mixer: &mut Mixer) {
        let owner = self.owner;
        for (track_id, track) in self.tracks.iter_mut().enumerate() {
            if track.ended {
                continue;
            }
            let key = TrackKey::new(owner, track_id);
            if track.vol_dirty {
                Sequencer::apply_track_volume(track, mixer, key);
                track.vol_dirty = false;
            }
            if track.pitch_dirty {
                Sequencer::apply_track_pitch(track, mixer, key);
                track.pitch_dirty = false;
            }
        }
    }
}
