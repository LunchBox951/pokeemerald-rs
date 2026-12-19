//! The background player's fade controls and the effect players' pan: each
//! frame the session renders is compared with a bare [`MultiSequencer`]
//! driven by hand-written upstream step tables (`FadeOutBody`,
//! `m4a.c:692`-`:776`), so a step landing one frame early or a volume one
//! unit off fails.

use std::sync::Arc;

use audio::mixer::TrackOwner;
use audio::{
    Adsr, Event, FadeStep, Instrument, MultiSequencer, Song, ToneData, WaveData,
    DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES,
};
use platform::AudioOutput;

use super::super::{
    EffectPlayers, MusicContext, MusicSession, ResolvedCue, SessionSlot, SlotActivity, StartOutcome,
};
use super::shared::RING_CAPACITY_SAMPLES;

pub(super) const FRAME: usize = MultiSequencer::FRAME_SAMPLES;
pub(super) const BGM: TrackOwner = TrackOwner::new(0);
pub(super) const SE1: TrackOwner = TrackOwner::new(1);
pub(super) const SE2: TrackOwner = TrackOwner::new(2);

/// `volX` after each of an ordinary fade-out's steps 1..=15: `fadeOV` falls
/// 16 a step from `64 << 2` and `volX = fadeOV >> 2`.
const OUT_VOLUMES: [u8; 15] = [60, 56, 52, 48, 44, 40, 36, 32, 28, 24, 20, 16, 12, 8, 4];
/// A fade-in's steps 1..=16: `fadeOV` rises 16 a step from 2 and the last
/// clamps to `64 << 2`.
const IN_VOLUMES: [u8; 16] = [4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56, 60, 64];

/// An ordinary fade-out: fifteen volumes, then the terminal step on the
/// sixteenth (`fadeOV` reaches zero).
pub(super) fn ordinary_steps() -> Vec<FadeStep> {
    let mut steps: Vec<_> = OUT_VOLUMES.map(FadeStep::Volume).into();
    steps.push(FadeStep::Finish);
    steps
}

/// A temporary fade-out carries `TEMPORARY_FADE` in `fadeOV`, so the
/// sixteenth step leaves `volX` at zero and only the seventeenth is terminal.
pub(super) fn temporary_steps() -> Vec<FadeStep> {
    let mut steps: Vec<_> = OUT_VOLUMES.map(FadeStep::Volume).into();
    steps.push(FadeStep::Volume(0));
    steps.push(FadeStep::Suspend);
    steps
}

pub(super) fn fade_in_steps() -> Vec<FadeStep> {
    IN_VOLUMES.map(FadeStep::Volume).into()
}

pub(super) fn pcm(sample: i8) -> Instrument {
    Instrument::DirectSound(ToneData::new(
        Arc::new(WaveData::looping(1 << 20, 0, vec![sample; 16])),
        Adsr::flat(),
    ))
}

/// A tied note of `sample` held for `ticks` frames, then `Fine`.
pub(super) fn held(sample: i8, key: u8, ticks: usize) -> Song {
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key,
            velocity: 127,
            gate: 0,
        },
    ];
    track.extend(std::iter::repeat_n(Event::Wait(1), ticks));
    track.push(Event::Fine);
    Song::new(vec![pcm(sample)], vec![track], 150)
}

/// A fresh two-tick note of `sample` on every tick for `ticks` ticks, then
/// `Fine`: unlike [`held`], the song still starts notes after a suspend
/// stops every voice, so a resumed fade-in has something to scale.
fn retriggered(sample: i8, key: u8, ticks: usize) -> Song {
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    for _ in 0..ticks {
        track.push(Event::Note {
            key,
            velocity: 127,
            gate: 2,
        });
        track.push(Event::Wait(1));
    }
    track.push(Event::Fine);
    Song::new(vec![pcm(sample)], vec![track], 150)
}

/// Note A (sample 30) for `a_ticks` ticks, then note B (sample 90): which
/// sample sounds names the sequence position. 150 BPM is one tick per frame.
fn two_notes(a_ticks: u8) -> Song {
    let tied = |key| Event::Note {
        key,
        velocity: 127,
        gate: 0,
    };
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        tied(60),
        Event::Wait(a_ticks),
        Event::EndOfTie { key: Some(60) },
        Event::Voice(1),
        tied(64),
        Event::Wait(100),
        Event::Fine,
    ];
    Song::new(vec![pcm(30), pcm(90)], vec![track], 150)
}

pub(super) fn cue(slot: SessionSlot, song: Song) -> ResolvedCue {
    ResolvedCue::new(slot, song)
}

pub(super) fn silent(frame: &[f32]) -> bool {
    frame.iter().all(|&sample| sample == 0.0)
}

pub(super) fn peak(frame: &[f32]) -> f32 {
    frame.iter().fold(0.0, |peak: f32, &s| peak.max(s.abs()))
}

/// A session and a bare group fed the same songs, advanced one frame at a
/// time and compared frame by frame.
pub(super) struct Twin {
    pub(super) session: MusicSession,
    pub(super) context: MusicContext,
    pub(super) reference: MultiSequencer,
    pub(super) frames: usize,
    /// Game frames the session's prefill already ran, each a song tick.
    prefill: usize,
}

impl Twin {
    pub(super) fn new(bgm: Song) -> Self {
        let mut context = MusicContext::new();
        let output = AudioOutput::null(super::super::RING_CAPACITY_FRAMES);
        let mut session = MusicSession::start_with_context(
            &mut context,
            cue(SessionSlot::Bgm, bgm.clone()),
            output,
        )
        .expect("the null backend never errors");
        let mut reference =
            MultiSequencer::with_config(DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES, 0);
        reference.start(BGM, bgm);
        // The session prefilled its ring with unfaded frames.
        let queued = RING_CAPACITY_SAMPLES - session.ring_free_for_test();
        let prefill = queued / FRAME;
        let mut scratch = vec![0.0; FRAME];
        for _ in 0..prefill {
            reference.render_frame(&mut scratch);
        }
        let mut sink = vec![0.0; queued];
        session.drain_null_for_test(&mut sink);
        Self {
            session,
            context,
            reference,
            frames: 0,
            prefill,
        }
    }

    /// Starts `song` on `slot` in both, through `start_cue` and `start`.
    pub(super) fn start(&mut self, slot: SessionSlot, owner: TrackOwner, song: Song) {
        assert_eq!(
            self.session
                .start_cue(&mut self.context, cue(slot, song.clone())),
            StartOutcome::Started
        );
        self.reference.start(owner, song);
    }

    /// One session frame against one reference frame stepped by `step`;
    /// returns the frame.
    pub(super) fn frame(&mut self, step: Option<(TrackOwner, FadeStep)>) -> Vec<f32> {
        self.frames += 1;
        self.session.advance_frame();
        let mut live = vec![0.0; FRAME];
        self.session.drain_null_for_test(&mut live);
        let mut expected = vec![0.0; FRAME];
        self.reference.render_frame_with_fade(&mut expected, step);
        assert_eq!(
            live, expected,
            "frame {} differs from the reference",
            self.frames
        );
        live
    }

    /// `count` frames of a schedule begun on this frame boundary: step `k`
    /// of `steps` lands on frame `k * speed`, and the frames between and after
    /// carry no step.
    pub(super) fn run_schedule(
        &mut self,
        speed: usize,
        steps: &[FadeStep],
        count: usize,
    ) -> Vec<Vec<f32>> {
        (1..=count)
            .map(|frame| {
                let step = (frame % speed == 0)
                    .then(|| steps.get(frame / speed - 1))
                    .flatten()
                    .map(|&step| (BGM, step));
                self.frame(step)
            })
            .collect()
    }

    pub(super) fn bgm(&self) -> SlotActivity {
        self.session.slot_activity(SessionSlot::Bgm)
    }
}

#[test]
fn an_ordinary_fade_out_steps_on_the_upstream_frames_and_ends_stopped() {
    for speed in [1, 3] {
        let mut twin = Twin::new(held(20, 60, 400));
        twin.frame(None);
        twin.session.fade_out_bgm(u16::try_from(speed).unwrap());
        let last = 16 * speed;
        twin.run_schedule(speed, &ordinary_steps(), last - 1);
        assert_eq!(twin.bgm(), SlotActivity::Playing, "speed {speed}");
        assert!(!twin.session.bgm_fade_finished());
        assert!(!twin.session.is_bgm_paused_or_stopped());

        twin.frame(Some((BGM, FadeStep::Finish)));
        assert!(twin.session.bgm_fade_finished(), "speed {speed}");
        assert_eq!(twin.bgm(), SlotActivity::Stopped);
        assert!(twin.session.is_bgm_paused_or_stopped());
        assert!(!twin.session.is_bgm_playing());
        for _ in 0..4 {
            twin.frame(None);
        }
        assert_eq!(twin.bgm(), SlotActivity::Stopped);
    }
}

/// An ordinary fade overwrites the status with the bare pause bit and zeroes
/// every track's flags (`m4a.c:724`-`:740`), so clearing the pause bit later
/// has nothing to play.
#[test]
fn a_fade_in_after_an_ordinary_fade_out_has_no_song_left_to_carry_on() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.frame(None);
    twin.session.fade_out_bgm(1);
    twin.run_schedule(1, &ordinary_steps(), 16);
    assert_eq!(twin.bgm(), SlotActivity::Stopped);

    twin.session.fade_in_bgm(1);
    twin.reference.begin_fade_in(BGM);
    let frames = twin.run_schedule(1, &fade_in_steps(), 20);
    assert!(frames.iter().all(|frame| silent(frame)));
    assert_ne!(twin.bgm(), SlotActivity::Playing);
}

/// The resumed player takes one turn, whose tick finds no live track and
/// stores the pause bit again (`m4a_1.s:1345`..`:1349`), so the fade-in does
/// not run to its end over a song with nothing left to play.
#[test]
fn a_fade_in_over_an_ended_song_stops_stepping_after_its_first_turn() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.frame(None);
    twin.session.fade_out_bgm(1);
    twin.run_schedule(1, &ordinary_steps(), 16);
    twin.session.fade_in_bgm(1);
    twin.reference.begin_fade_in(BGM);
    twin.run_schedule(1, &fade_in_steps(), 20);
    assert!(!twin.session.bgm_fade_finished());
}

#[test]
fn a_temporary_fade_out_takes_a_seventeenth_step_and_keeps_the_song() {
    for speed in [1, 2] {
        let mut twin = Twin::new(held(20, 60, 400));
        twin.frame(None);
        twin.session
            .fade_out_bgm_temporarily(u16::try_from(speed).unwrap());
        // The sixteenth step ends at volume zero but is not terminal.
        twin.run_schedule(speed, &temporary_steps(), 16 * speed);
        assert_eq!(twin.bgm(), SlotActivity::Playing, "speed {speed}");
        assert!(!twin.session.bgm_fade_finished());
        assert!(!twin.session.is_bgm_paused_or_stopped());

        for _ in 1..speed {
            twin.frame(None);
        }
        twin.frame(Some((BGM, FadeStep::Suspend)));
        assert!(twin.session.bgm_fade_finished(), "speed {speed}");
        assert_eq!(twin.bgm(), SlotActivity::Stopped);
        assert!(twin.session.is_bgm_paused_or_stopped());
    }
}

/// Temporary fade-out, a pause, then a fade-in: the song's sequence position
/// is the one the suspend saved, and the fade-in clears the pause at once.
///
/// Note B starts on song tick 61, after A's 60 waits. The pause costs no
/// ticks, so a resumed song sounds B at full volume exactly as a song that
/// never paused does, and only then.
#[test]
fn a_temporary_fade_continues_at_the_saved_sequence_position() {
    const A_TICKS: u8 = 60;
    let mut straight = Twin::new(two_notes(A_TICKS));
    let mut b_frame = Vec::new();
    for _ in 0..(usize::from(A_TICKS) + 40) {
        b_frame = straight.frame(None);
    }
    assert!(!silent(&b_frame));

    let mut twin = Twin::new(two_notes(A_TICKS));
    for _ in 0..3 {
        twin.frame(None);
    }
    twin.session.fade_out_bgm_temporarily(1);
    twin.run_schedule(1, &temporary_steps(), 17);
    assert_eq!(twin.bgm(), SlotActivity::Stopped);
    // The prefill and three frames ran ticks, and so did sixteen of the
    // fade's: the suspend landed before the seventeenth.
    let ticks_played = twin.prefill + 3 + 16;
    assert!(ticks_played < usize::from(A_TICKS), "still inside note A");
    for _ in 0..10 {
        assert!(silent(&twin.frame(None)), "a paused song is silent");
    }

    twin.session.fade_in_bgm(1);
    twin.reference.begin_fade_in(BGM);
    assert_eq!(
        twin.bgm(),
        SlotActivity::Playing,
        "the pause clears at once"
    );
    let mut frames = twin.run_schedule(1, &fade_in_steps(), 16);
    // Note A is not heard again: the suspend vacated it and its end of tie
    // never comes back.
    let remaining = usize::from(A_TICKS) + 1 - ticks_played;
    assert!(remaining > frames.len(), "B starts after the ramp is done");
    frames.extend((frames.len()..remaining + 10).map(|_| twin.frame(None)));
    for (index, frame) in frames.iter().enumerate() {
        let tick = ticks_played + index + 1;
        assert_eq!(
            !silent(frame),
            tick > usize::from(A_TICKS),
            "tick {tick}: only note B sounds, and from tick 61"
        );
    }
    assert_eq!(frames.last(), Some(&b_frame));
}

/// Slow-tempo twin of the test above: upstream stores the pause bit over an
/// empty track status before subtracting 150 (`m4a_1.s:1341`-`:1350`), so
/// `tempoC` stays at 150 or more and the resumed player's very next turn
/// pauses again.
#[test]
fn a_fade_in_over_a_naturally_ended_slow_song_stops_after_its_first_turn() {
    let song = Song::new(vec![pcm(20)], vec![vec![Event::Tempo(2), Event::Fine]], 150);
    let mut twin = Twin::new(song);
    // Tick 1 reads Tempo(2) and Fine; the empty-track tick follows 75
    // frames later at 2 tempo units a frame.
    for _ in 0..200 {
        twin.frame(None);
    }
    twin.session.fade_in_bgm(1);
    twin.reference.begin_fade_in(BGM);
    for _ in 0..20 {
        twin.session.advance_frame();
        let mut sink = vec![0.0; FRAME];
        twin.session.drain_null_for_test(&mut sink);
    }
    assert!(!twin.session.bgm_fade_finished());
}

#[test]
fn a_fade_in_ramps_in_sixteen_steps_and_a_finished_one_does_not_block_a_fade_out() {
    let mut twin = Twin::new(retriggered(100, 60, 400));
    twin.frame(None);
    twin.session.fade_out_bgm_temporarily(1);
    twin.run_schedule(1, &temporary_steps(), 17);
    twin.session.fade_in_bgm(2);
    twin.reference.begin_fade_in(BGM);
    let frames = twin.run_schedule(2, &fade_in_steps(), 33);
    let peaks: Vec<_> = frames.iter().map(|frame| peak(frame)).collect();
    assert!(
        peaks.windows(2).all(|pair| pair[0] <= pair[1]),
        "the ramp never falls: {peaks:?}"
    );
    // Each step is two frames, so the ramp is audible from the first step
    // and still rising at its end.
    assert!(
        peaks.iter().any(|&p| p > 0.0),
        "the resumed fade-in is audible: {peaks:?}"
    );
    assert!(
        peaks[2] > 0.0 && peaks[2] < peaks[16] && peaks[16] < peaks[31],
        "the peak rises through the ramp: {peaks:?}"
    );
    assert!(
        twin.session.bgm_fade_finished(),
        "full volume ends the fade-in"
    );

    // A fade-out replaces the finished fade-in.
    twin.session.fade_out_bgm(1);
    assert!(!twin.session.bgm_fade_finished());
    twin.run_schedule(1, &ordinary_steps(), 16);
    assert_eq!(twin.bgm(), SlotActivity::Stopped);
}

#[test]
fn a_new_background_song_fades_in_from_silence_at_its_first_command() {
    let mut twin = Twin::new(held(20, 60, 400));
    for _ in 0..5 {
        twin.frame(None);
    }
    let song = held(50, 64, 400);
    assert_eq!(
        twin.session
            .fade_in_new_bgm(&mut twin.context, cue(SessionSlot::Bgm, song.clone()), 2),
        StartOutcome::Started
    );
    twin.reference.start(BGM, song);
    twin.reference.init_immediately(BGM);
    twin.reference.volume_control(BGM, 0);
    twin.reference.stop(BGM);
    twin.reference.begin_fade_in(BGM);

    let frames = twin.run_schedule(2, &fade_in_steps(), 36);
    assert_eq!(twin.bgm(), SlotActivity::Playing);
    assert!(silent(&frames[0]), "silent until the first step");
    let peaks: Vec<_> = frames.iter().map(|frame| peak(frame)).collect();
    assert!(
        peaks.windows(2).all(|pair| pair[0] <= pair[1]),
        "the ramp never falls: {peaks:?}"
    );
    assert!(peaks[35] > peaks[11], "and it keeps rising: {peaks:?}");
}

/// `FadeOutBody` runs ahead of the `START` branch's `volX = 0x40`
/// (`m4a_1.s:1163`, `:1214`..`:1225`), so a step taken before a new song's
/// first tick is spent and reset: the first tick plays at full volume and the
/// next step is the second one.
#[test]
fn a_fade_step_before_a_new_background_songs_first_tick_is_reset_by_start() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.frame(None);
    twin.start(SessionSlot::Bgm, BGM, held(50, 64, 400));
    twin.session.fade_out_bgm(1);
    twin.frame(Some((BGM, FadeStep::Volume(64))));
    twin.frame(Some((BGM, FadeStep::Volume(56))));
}

#[test]
fn a_pan_changes_the_addressed_effect_players_and_never_the_background_music() {
    for (players, panned) in [
        (EffectPlayers::Se1, vec![SE1]),
        (EffectPlayers::Se2, vec![SE2]),
        (EffectPlayers::Se1AndSe2, vec![SE1, SE2]),
    ] {
        let mut twin = Twin::new(held(20, 60, 400));
        twin.start(SessionSlot::Se1, SE1, held(6, 64, 400));
        twin.start(SessionSlot::Se2, SE2, held(9, 67, 400));
        let unpanned = twin.frame(None);
        let unpanned_next = {
            let mut control = Twin::new(held(20, 60, 400));
            control.start(SessionSlot::Se1, SE1, held(6, 64, 400));
            control.start(SessionSlot::Se2, SE2, held(9, 67, 400));
            control.frame(None);
            control.frame(None)
        };

        twin.session.pan_effects(players, -64);
        for owner in &panned {
            twin.reference.pan_control(*owner, -64);
        }
        let panned_frame = twin.frame(None);
        assert_ne!(panned_frame, unpanned_next, "{players:?} must move the mix");
        assert!(!silent(&unpanned));
    }
}

#[test]
fn a_pan_on_one_effect_player_leaves_the_other_and_the_music_centred() {
    // Only SE1 sounds: a hard-right pan silences one whole channel. The same
    // pan addressed to SE2 or to nothing it holds leaves the mix alone.
    let silent_channel = |frame: &[f32]| {
        let left_silent = frame.iter().step_by(2).all(|&s| s == 0.0);
        let right_silent = frame.iter().skip(1).step_by(2).all(|&s| s == 0.0);
        (left_silent, right_silent)
    };
    let mut hit = Twin::new(Song::new(vec![pcm(0)], vec![vec![Event::Fine]], 150));
    hit.start(SessionSlot::Se1, SE1, held(60, 64, 400));
    hit.frame(None);
    hit.session.pan_effects(EffectPlayers::Se1, 127);
    hit.reference.pan_control(SE1, 127);
    let hit_frame = hit.frame(None);
    assert_eq!(
        silent_channel(&hit_frame),
        (true, false),
        "a hard-right pan silences the left channel and only it"
    );

    let mut miss = Twin::new(Song::new(vec![pcm(0)], vec![vec![Event::Fine]], 150));
    miss.start(SessionSlot::Se1, SE1, held(60, 64, 400));
    miss.frame(None);
    miss.session.pan_effects(EffectPlayers::Se2, 127);
    assert_eq!(silent_channel(&miss.frame(None)), (false, false));
}

/// `m4aMPlayImmInit` runs before the pan, so the first tick does not clear
/// it (`m4a_1.s:1214`-`:1230`); a pan written to an effect started this
/// frame without it is lost, as upstream loses it.
#[test]
fn a_cue_started_with_a_pan_is_panned_from_its_first_tick() {
    let mut with_pan = Twin::new(held(20, 60, 400));
    assert_eq!(
        with_pan.session.start_cue_with_pan(
            &mut with_pan.context,
            cue(SessionSlot::Se1, held(6, 64, 400)),
            EffectPlayers::Se1,
            127
        ),
        StartOutcome::Started
    );
    with_pan.reference.start(SE1, held(6, 64, 400));
    with_pan.reference.init_immediately(SE1);
    with_pan.reference.pan_control(SE1, 127);
    let first = with_pan.frame(None);

    let mut late_pan = Twin::new(held(20, 60, 400));
    late_pan.start(SessionSlot::Se1, SE1, held(6, 64, 400));
    late_pan.session.pan_effects(EffectPlayers::Se1, 127);
    late_pan.reference.pan_control(SE1, 127);
    let late = late_pan.frame(None);
    assert_ne!(first, late, "the first tick cleared the late pan");

    let mut centred = Twin::new(held(20, 60, 400));
    centred.start(SessionSlot::Se1, SE1, held(6, 64, 400));
    assert_eq!(late, centred.frame(None));
}

/// Clearing `START` ends the new song's protection (`m4a.c:622`-`:628`), so
/// a lower-priority request replaces it before its first tick.
#[test]
fn an_initialised_effect_loses_the_start_guard() {
    for (pan, expected) in [
        (false, StartOutcome::Rejected),
        (true, StartOutcome::Started),
    ] {
        let mut twin = Twin::new(held(20, 60, 400));
        let incumbent = held(6, 64, 400).with_priority(50);
        let request = cue(SessionSlot::Se1, held(9, 67, 400).with_priority(49));
        if pan {
            let _ = twin.session.start_cue_with_pan(
                &mut twin.context,
                cue(SessionSlot::Se1, incumbent),
                EffectPlayers::Se1,
                0,
            );
        } else {
            let _ = twin
                .session
                .start_cue(&mut twin.context, cue(SessionSlot::Se1, incumbent));
        }
        assert_eq!(
            twin.session.start_cue(&mut twin.context, request),
            expected,
            "pan: {pan}"
        );
    }
}

/// `FadeOutBody`'s counter and `fadeOV` arithmetic on their own: a step on
/// every `speed`-th call, nothing between and nothing after the last.
#[test]
fn each_schedule_steps_on_its_own_frames_and_then_goes_idle() {
    use super::super::player::FadeOut;

    let run = |mut fade: FadeOut, calls: usize| -> Vec<FadeStep> {
        (0..calls).map(|_| fade.step()).collect()
    };
    let expected = |speed: usize, steps: &[FadeStep], calls: usize| -> Vec<FadeStep> {
        (1..=calls)
            .map(|call| {
                (call % speed == 0)
                    .then(|| steps.get(call / speed - 1).copied())
                    .flatten()
                    .unwrap_or(FadeStep::Idle)
            })
            .collect()
    };
    for speed in [1_u16, 2, 5] {
        let every = usize::from(speed);
        let calls = 18 * every;
        assert_eq!(
            run(FadeOut::new(speed), calls),
            expected(every, &ordinary_steps(), calls),
            "ordinary, speed {speed}"
        );
        assert_eq!(
            run(FadeOut::temporary(speed), calls),
            expected(every, &temporary_steps(), calls),
            "temporary, speed {speed}"
        );
        assert_eq!(
            run(FadeOut::fade_in(speed), calls),
            expected(every, &fade_in_steps(), calls),
            "fade-in, speed {speed}"
        );
    }
    // A zero speed stores a zero interval, which `FadeOutBody` returns on
    // before it counts (`m4a.c:58`-`:65`, `:698`-`:701`): disabled, neither
    // stepping nor finished.
    for mut fade in [FadeOut::new(0), FadeOut::temporary(0), FadeOut::fade_in(0)] {
        for _ in 0..100 {
            assert_eq!(fade.step(), FadeStep::Idle);
            assert!(!fade.finished);
        }
    }
}

/// `MPlayMain` returns on the pause bit before `FadeOutBody` runs
/// (`m4a_1.s:1154`-`:1167`), so a stopped player's schedule waits: its
/// counter does not run down until the pause clears.
#[test]
fn a_stopped_background_player_holds_its_fade_schedule() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.frame(None);
    assert!(twin.session.stop_slot(SessionSlot::Bgm));
    twin.reference.stop(BGM);
    twin.session.fade_out_bgm_temporarily(1);
    for _ in 0..20 {
        twin.frame(None);
    }
    assert!(
        !twin.session.bgm_fade_finished(),
        "no step ran while paused"
    );
    assert_eq!(twin.bgm(), SlotActivity::Stopped);
}

#[test]
fn a_song_started_with_immediate_init_reads_as_playing_before_its_first_tick() {
    let mut twin = Twin::new(held(30, 60, 200));
    let outcome = twin.session.start_cue_with_pan(
        &mut twin.context,
        cue(SessionSlot::Se1, held(40, 62, 200)),
        EffectPlayers::Se1,
        32,
    );
    assert_eq!(outcome, StartOutcome::Started);
    assert_eq!(
        twin.session.slot_activity(SessionSlot::Se1),
        SlotActivity::Playing,
        "a panned effect started this frame must read as playing"
    );
    assert!(twin.session.is_any_effect_playing());

    let outcome = twin.session.fade_in_new_bgm(
        &mut twin.context,
        cue(SessionSlot::Bgm, held(50, 64, 200)),
        2,
    );
    assert_eq!(outcome, StartOutcome::Started);
    assert_eq!(
        twin.bgm(),
        SlotActivity::Playing,
        "a background song faded in this frame must read as playing"
    );
}

#[test]
fn a_background_song_faded_in_reads_as_playing_before_its_first_tick() {
    let mut twin = Twin::new(held(30, 60, 200));
    let outcome = twin.session.fade_in_new_bgm(
        &mut twin.context,
        cue(SessionSlot::Bgm, held(50, 64, 200)),
        2,
    );
    assert_eq!(outcome, StartOutcome::Started);
    assert_eq!(twin.bgm(), SlotActivity::Playing);
    assert!(twin.session.is_busy());
}

/// `MPlayFadeOut` reseeds `fadeOC`, `fadeOI` and `fadeOV` unconditionally
/// (`m4a.c:58`-`:68`): the credits' speed-4 request over a running speed-8
/// fade (`credits.c:674`-`:683`) restarts the ramp at the new speed.
#[test]
fn a_second_ordinary_fade_reseeds_the_ramp_and_speed() {
    let mut twin = Twin::new(held(20, 60, 400));
    twin.frame(None);
    twin.session.fade_out_bgm(8);
    twin.run_schedule(8, &ordinary_steps(), 16);
    assert!(twin.session.has_ordinary_bgm_fade_out());
    twin.session.fade_out_bgm(4);
    twin.run_schedule(4, &ordinary_steps(), 64);
    assert!(twin.session.bgm_fade_finished());
}
