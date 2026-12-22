//! Defaults, tempo, rendering, pan, and resolved reverb obey sequencer contracts.

use super::test_support::*;
use super::*;
use crate::sequence::{decode_track, MAX_TEMPO_BPM};

#[test]
fn new_uses_emerald_init_defaults() {
    // `m4aSoundInit` reconfigures the driver away from the generic
    // `SoundInit` placeholders (`m4a.c:78`..`:81`).
    assert_eq!(DEFAULT_MASTER_VOLUME, 12);
    assert_eq!(DEFAULT_MAX_VOICES, 5);
    let seq = Sequencer::new(test_song(vec![vec![Event::Fine]], 150));
    assert_eq!(seq.mixer.master_volume(), 12);
    assert_eq!(seq.mixer.max_voices(), 5);
}

#[test]
fn track_state_new_uses_the_documented_defaults() {
    let track = TrackState::new();
    assert_eq!(track.vol, 0, "upstream clears vol and restores none");
    assert_eq!(track.vol, DEFAULT_TRACK_VOLUME);
    assert_eq!(track.bend_range, DEFAULT_BEND_RANGE);
    assert_eq!(track.lfo_speed, DEFAULT_LFO_SPEED);
    assert_eq!(track.pan, 0);
    assert_eq!(track.priority, 0);
    assert!(!track.ended);
}

#[test]
fn silent_song_renders_zero() {
    let song = test_song(vec![vec![Event::Fine]], 150);
    let mut seq = Sequencer::new(song);
    let mut out = vec![7.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame(&mut out);
    assert!(out.iter().all(|&s| s == 0.0));
    assert!(seq.is_finished());
}

#[test]
fn a_track_is_silent_until_its_first_vol_command() {
    // Upstream clears the track and restores no `vol` (`m4a_1.s:1214`-`:1230`),
    // so `vol * volX` resolves to zero until `VOL` runs (`m4a.c:772`).
    let track = vec![
        Event::Voice(0),
        tied_note(60),
        Event::Wait(2),
        Event::Volume(127),
        Event::Wait(2),
        Event::Fine,
    ];
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];

    seq.render_frame(&mut out);
    assert_eq!(seq.voice_count(), 1, "the note still allocates a voice");
    assert_eq!(track_volume(&seq.tracks[0]), (0, 0));
    assert!(out.iter().all(|&s| s == 0.0), "no sound before the VOL");

    let mut audible = false;
    for _ in 0..4 {
        seq.render_frame(&mut out);
        audible |= out.iter().any(|&s| s.abs() > 0.0);
    }
    assert_eq!(seq.tracks[0].vol, 127);
    assert!(audible, "the held note becomes audible once VOL runs");
}

#[test]
fn a_note_produces_sound_then_the_track_ends() {
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 4,
        },
        Event::Wait(48),
        Event::Fine,
    ];
    let song = test_song(vec![track], 150);
    let mut seq = Sequencer::new(song);

    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame(&mut out);
    assert!(out.iter().any(|&s| s.abs() > 0.0));
    assert_eq!(seq.voice_count(), 1);

    for _ in 0..64 {
        seq.render_frame(&mut out);
    }
    assert!(
        seq.is_finished(),
        "the wait must drain and FINE must end the track"
    );
}

#[test]
fn finite_reverbed_song_finishes_only_after_tail_drains() {
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 1,
        },
        Event::Wait(2),
        Event::Fine,
    ];
    let song = test_song(vec![track], 150).with_reverb(100);
    let mut seq = Sequencer::new(song);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];

    for _ in 0..32 {
        seq.render_frame(&mut out);
        if seq.tracks.iter().all(|track| track.ended) && seq.mixer.is_idle() {
            break;
        }
    }

    assert!(seq.tracks.iter().all(|track| track.ended));
    assert!(seq.mixer.is_idle());
    assert!(
        seq.mixer.has_pending_reverb(),
        "the dry note must leave delayed samples in the reverb ring"
    );
    assert!(
        !seq.is_finished(),
        "ended tracks and inactive voices are not finished while reverb is pending"
    );

    let mut heard_wet_tail = false;
    for _ in 0..1000 {
        seq.render_frame(&mut out);
        heard_wet_tail |= out.iter().any(|&sample| sample != 0.0);
        if seq.is_finished() {
            break;
        }
    }

    assert!(heard_wet_tail, "the pending reverb must produce wet output");
    assert!(
        seq.is_finished(),
        "a finite reverb tail must eventually decay to silence"
    );
    assert!(!seq.mixer.has_pending_reverb());
}

#[test]
fn with_resolved_reverb_applies_its_explicit_level_over_the_songs_own_header() {
    // Carries a session's previously configured reverb across a header
    // that never set one (`Song::reverb` collapses that case to `0`).
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 1,
        },
        Event::Wait(2),
        Event::Fine,
    ];
    let song = test_song(vec![track], 150);
    assert_eq!(song.reverb_override(), None);
    let mut seq =
        Sequencer::with_resolved_reverb(song, DEFAULT_MASTER_VOLUME, DEFAULT_MAX_VOICES, 100);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];

    for _ in 0..32 {
        seq.render_frame(&mut out);
        if seq.tracks.iter().all(|track| track.ended) && seq.mixer.is_idle() {
            break;
        }
    }

    assert!(
        seq.mixer.has_pending_reverb(),
        "the resolved reverb level must be the one actually applied to the mixer"
    );
}

#[test]
fn gate_time_releases_the_note() {
    let track = vec![
        Event::Voice(0),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 2,
        },
        Event::Wait(64),
        Event::Fine,
    ];
    let song = test_song(vec![track], 150);
    let mut seq = Sequencer::new(song);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];

    seq.render_frame(&mut out);
    assert_eq!(
        seq.voice_count(),
        1,
        "the note must start before its gate can release it"
    );

    // Tempo 150 ticks once per frame, so gate 2 releases well within 7.
    for _ in 0..7 {
        seq.render_frame(&mut out);
    }
    assert_eq!(seq.voice_count(), 0);
}

#[test]
fn goto_loops_the_track_forever() {
    let track = vec![
        Event::Voice(0),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 1,
        },
        Event::Wait(24),
        Event::Goto(1),
    ];
    let song = test_song(vec![track], 150);
    let mut seq = Sequencer::new(song);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    for _ in 0..200 {
        seq.render_frame(&mut out);
    }
    assert!(!seq.is_finished());
}

#[test]
fn wait_goto_and_voice_commands_update_track_control_state() {
    let mut sequencer = Sequencer::new(test_song(vec![vec![Event::Fine]], 150));

    apply_test_event(&mut sequencer, 0, &Event::Wait(24));
    apply_test_event(&mut sequencer, 0, &Event::Goto(17));
    apply_test_event(&mut sequencer, 0, &Event::Voice(3));

    assert_eq!(sequencer.tracks[0].wait, 24);
    assert_eq!(sequencer.tracks[0].cursor, 17);
    assert_eq!(sequencer.tracks[0].voice, Some(3));
}

#[test]
fn decoded_only_port_leaves_track_state_unchanged() {
    let mut sequencer = Sequencer::new(test_song(vec![vec![Event::Fine]], 150));
    let original = sequencer.tracks[0].clone();

    apply_test_event(
        &mut sequencer,
        0,
        &Event::Port {
            control: 2,
            value: 127,
        },
    );

    assert_eq!(sequencer.tracks[0], original);
}

#[test]
fn reserved_xcmd_kinds_end_the_track() {
    // Upstream maps XCMD kinds 0 and 3 to `ply_xxx` (`m4a_tables.c:293`,
    // `:296`), which calls `ply_fine` (`m4a.c:1531`..`:1534`): the track ends
    // and its flags clear. They are not no-ops.
    for kind in [0, 3] {
        let mut sequencer = Sequencer::new(test_song(vec![vec![Event::Fine]], 150));
        sequencer.tracks[0].vol_dirty = true;
        sequencer.tracks[0].pitch_dirty = true;

        apply_test_event(&mut sequencer, 0, &Event::Xcmd { kind, value: 127 });

        assert!(sequencer.tracks[0].ended, "kind {kind}");
        assert!(!sequencer.tracks[0].vol_dirty, "kind {kind}");
        assert!(!sequencer.tracks[0].pitch_dirty, "kind {kind}");
    }
}

#[test]
fn faster_tempo_reaches_the_end_in_fewer_frames() {
    let track = || {
        vec![
            Event::Voice(0),
            Event::Note {
                key: 60,
                velocity: 127,
                gate: 8,
            },
            Event::Wait(12),
            Event::Fine,
        ]
    };
    let frames_to_finish = |tempo: u16| {
        let mut seq = Sequencer::new(test_song(vec![track()], tempo));
        let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
        let mut frames = 0;
        while !seq.is_finished() && frames < 1000 {
            seq.render_frame(&mut out);
            frames += 1;
        }
        frames
    };
    assert!(frames_to_finish(300) < frames_to_finish(150));
}

#[test]
fn advance_frame_ticks_only_on_the_frame_that_crosses_tempo_unit() {
    let track = vec![Event::Wait(5), Event::Fine];
    let mut seq = Sequencer::new(test_song(vec![track], 100));

    seq.advance_frame();
    assert_eq!(seq.tempo_c, 100, "one frame below TEMPO_UNIT must not tick");
    assert_eq!(
        seq.tracks[0].wait, 0,
        "no tick fired, so the track hasn't run yet"
    );

    seq.advance_frame();
    assert_eq!(
        seq.tempo_c, 50,
        "the crossing frame ticks once, dropping tempo_c by TEMPO_UNIT"
    );
    assert_eq!(
        seq.tracks[0].wait, 4,
        "the same tick decoded Wait(5) and consumed one unit"
    );
}

#[test]
fn tempo_event_is_clamped_to_the_command_bound() {
    // A malformed asset pack's out-of-domain `Event::Tempo` must never
    // reach the base tempo un-clamped.
    let mut seq = Sequencer::new(test_song(vec![vec![Event::Fine]], 150));
    apply_test_event(&mut seq, 0, &Event::Tempo(u16::MAX));
    assert_eq!(
        seq.base_tempo(),
        MAX_TEMPO_BPM,
        "an out-of-domain Tempo event must clamp to the TEMPO command's real bound"
    );
    assert_eq!(seq.effective_tempo(), MAX_TEMPO_BPM);

    // Drive tempo_c to the highest value `advance_frame`'s drain loop
    // ever leaves behind and take one more frame.
    seq.tempo_c = u32::from(TEMPO_UNIT) - 1;
    seq.advance_frame();
    // The first tick reads `Fine` and costs one unit. The second finds no
    // live track, so it stores the pause bit and costs nothing
    // (`m4a_1.s:1345`-`:1352`): the rest of the accumulator stays.
    assert_eq!(
        seq.tempo_c,
        u32::from(TEMPO_UNIT) - 1 + u32::from(MAX_TEMPO_BPM) - u32::from(TEMPO_UNIT)
    );
}

/// [`Event::Pan`]'s range minimum.
const HARD_LEFT_PAN: i8 = -64;

#[expect(
    clippy::float_cmp,
    reason = "a hard-left pan must silence the right channel to exactly 0.0"
)]
#[test]
fn panned_note_is_louder_on_one_side() {
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Pan(HARD_LEFT_PAN),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 8,
        },
        Event::Wait(48),
        Event::Fine,
    ];
    let song = test_song(vec![track], 150);
    let mut seq = Sequencer::new(song);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame(&mut out);
    let left: f32 = out.iter().step_by(2).map(|s| s.abs()).sum();
    let right: f32 = out.iter().skip(1).step_by(2).map(|s| s.abs()).sum();
    assert!(left > right, "left {left} should exceed right {right}");
    assert_eq!(right, 0.0);
}

#[test]
fn decoded_bytes_drive_the_engine_end_to_end() {
    // Decode a real byte program and play it: VOICE 0; VOL 127; N04 key60
    // vel127; W48; FINE.
    let bytes = [0xBD, 0x00, 0xBE, 127, 0xD3, 60, 127, 0xB0, 0xB1];
    let events = decode_track(&bytes).unwrap();
    let song = test_song(vec![events], 150);
    let mut seq = Sequencer::new(song);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame(&mut out);
    assert!(out.iter().any(|&s| s.abs() > 0.0));
}

#[test]
fn mix_into_renders_multiple_frames() {
    let track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 90,
        },
        Event::Wait(96),
        Event::Fine,
    ];
    let song = test_song(vec![track], 150);
    let mut seq = Sequencer::new(song);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES * 3];
    seq.mix_into(&mut out);
    for (i, frame) in out.chunks(Sequencer::FRAME_SAMPLES).enumerate() {
        assert!(
            frame.iter().any(|&s| s.abs() > 0.0),
            "frame {i} of 3 must carry the held note's audio"
        );
    }
}

#[test]
#[should_panic(expected = "multiple of FRAME_SAMPLES")]
fn mix_into_rejects_partial_frames() {
    let song = test_song(vec![vec![Event::Fine]], 150);
    let mut seq = Sequencer::new(song);
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES + 1];
    seq.mix_into(&mut out);
}

#[test]
#[should_panic(expected = "multiple of FRAME_SAMPLES")]
fn mix_into_rejects_an_empty_buffer() {
    let song = test_song(vec![vec![Event::Fine]], 150);
    let mut seq = Sequencer::new(song);
    let mut out: Vec<f32> = vec![];
    seq.mix_into(&mut out);
}

/// [`Sequencer::with_resolved_reverb`] clamps its level to the
/// `SOUND_MODE_REVERB_VAL` domain (`0..=127`) exactly as
/// [`Song::with_reverb`] does at the header boundary: an out-of-range
/// `255` must behave as `127`, never as unclamped comb feedback.
#[test]
fn an_out_of_range_resolved_reverb_level_clamps_to_the_canonical_maximum() {
    let track = || {
        vec![
            Event::Voice(0),
            Event::Volume(127),
            Event::Note {
                key: 60,
                velocity: 127,
                gate: 8,
            },
            Event::Wait(48),
            Event::Fine,
        ]
    };
    let song = || test_song(vec![track()], 150);
    let mut clamped = Sequencer::with_resolved_reverb(song(), 15, 8, 255);
    let mut canonical = Sequencer::with_resolved_reverb(song(), 15, 8, 127);
    let mut a = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut b = vec![0.0; Sequencer::FRAME_SAMPLES];
    for _ in 0..8 {
        clamped.render_frame(&mut a);
        canonical.render_frame(&mut b);
        assert_eq!(a, b, "255 must render exactly as the clamped 127");
    }
}

#[test]
fn a_finite_zero_wait_burst_longer_than_the_old_cap_still_reaches_its_note() {
    // The former 4,096-command per-tick cap ended valid tracks; upstream's
    // command loop has no cap, so a long finite burst must play through.
    const BURST: usize = 10_000;
    let mut track = vec![Event::Voice(0)];
    track.extend(std::iter::repeat_n(Event::Volume(127), BURST));
    track.extend([tied_note(60), Event::Wait(48), Event::Fine]);
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    render_frames(&mut seq, 1);
    assert!(!seq.tracks[0].ended, "finite burst must not end the track");
    assert_eq!(seq.voice_count(), 1, "the note after the burst plays");
}

#[test]
fn a_zero_wait_loop_that_never_yields_still_ends_the_track() {
    let track = vec![Event::Voice(0), Event::Volume(100), Event::Goto(0)];
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    render_frames(&mut seq, 1);
    assert!(seq.tracks[0].ended, "a non-progressing loop must not hang");
}

/// Three carry-chained `MEMACC` counter cells (`ADD 1`, then `NE 0` back to
/// event 2). The state does not repeat for about 2^24 commands.
fn counter_burst_prelude() -> Vec<Event> {
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    for addr in 0..3 {
        track.push(Event::MemAcc {
            op: 1,
            addr,
            value: 1,
            target: None,
        });
        track.push(Event::MemAcc {
            op: 7,
            addr,
            value: 0,
            target: Some(2),
        });
    }
    track
}

#[test]
fn a_finite_memacc_counter_burst_past_one_tick_budget_still_reaches_its_note() {
    let mut track = counter_burst_prelude();
    track.extend([tied_note(60), Event::Wait(48), Event::Fine]);
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    let mut frames = 0;
    while seq.voice_count() == 0 {
        assert!(
            !seq.tracks[0].ended,
            "a finite counter burst must not end the track"
        );
        assert!(frames < 100_000, "the burst must finish in bounded frames");
        render_frames(&mut seq, 1);
        frames += 1;
    }
    assert!(frames > 1, "the burst spans more than one frame budget");
    assert!(!seq.tracks[0].ended);
}

#[test]
fn a_non_repeating_zero_wait_loop_keeps_render_frame_bounded_and_the_track_alive() {
    let mut track = counter_burst_prelude();
    track.push(Event::Goto(2));
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    // Each frame returns after a bounded command budget instead of hanging.
    render_frames(&mut seq, 3);
    assert!(
        !seq.tracks[0].ended,
        "the loop is not yet known to be stuck"
    );
}

#[test]
fn a_yielded_burst_is_not_ended_by_a_shared_memacc_change_from_another_track() {
    let mut a = vec![Event::Voice(0), Event::Volume(127), Event::Wait(1)];
    a.extend(std::iter::repeat_n(Event::Wait(0), 65_535));
    let add = a.len();
    a.push(Event::MemAcc {
        op: 1,
        addr: 0,
        value: 1,
        target: None,
    });
    a.push(Event::MemAcc {
        op: 6,
        addr: 0,
        value: 255,
        target: Some(add + 3),
    });
    a.push(Event::Goto(add));
    a.extend([tied_note(60), Event::Wait(48), Event::Fine]);
    let b = vec![
        Event::Wait(1),
        Event::MemAcc {
            op: 0,
            addr: 0,
            value: 0,
            target: None,
        },
        Event::Fine,
    ];
    let mut seq = Sequencer::new(test_song(vec![a, b], 150));
    render_frames(&mut seq, 5);
    assert!(
        !seq.tracks[0].ended,
        "a progressing counter loop must not end"
    );
    assert_eq!(seq.voice_count(), 1, "the note after the loop plays");
}

#[test]
fn a_stuck_loop_entered_after_the_snapshot_schedule_saturates_still_ends_the_track() {
    let track = vec![Event::Voice(0), Event::Volume(100), Event::Goto(2)];
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    seq.bursts[0].steps = (1 << 31) - 1;
    seq.bursts[0].next_snapshot = Some(1 << 31);
    let budget_frames = 3 * (1u64 << 31) / u64::from(TRACK_COMMANDS_PER_TICK);
    let mut frames = 0u64;
    while !seq.tracks[0].ended && frames < budget_frames {
        render_frames(&mut seq, 1);
        frames += 1;
    }
    assert!(
        seq.tracks[0].ended,
        "a stuck loop must end even after {frames} frames past schedule saturation"
    );
}

#[test]
fn a_yielded_burst_finishes_when_tempo_is_zero_at_the_yield() {
    let mut t = vec![Event::Voice(0), Event::Volume(127), Event::Tempo(0)];
    t.extend(std::iter::repeat_n(Event::Volume(127), 65_536));
    t.extend([
        Event::Tempo(150),
        tied_note(60),
        Event::Wait(48),
        Event::Fine,
    ]);
    let mut seq = Sequencer::new(test_song(vec![t], 150));
    render_frames(&mut seq, 5);
    assert_eq!(seq.voice_count(), 1, "the note after the burst plays");
}

#[test]
fn a_yielded_burst_resumes_under_tempo_zero_when_the_schedule_restarts_on_the_yield() {
    // The schedule restart at step 2^31 lands on the last command of a
    // budget slice, so the run yields with `steps == 0`; with tempo zero no
    // tick fires, and only the yielded marker can resume it.
    let mut t = vec![Event::Voice(0), Event::Volume(127), Event::Tempo(0)];
    t.extend(std::iter::repeat_n(Event::Volume(127), 65_536));
    t.extend([
        Event::Tempo(150),
        tied_note(60),
        Event::Wait(48),
        Event::Fine,
    ]);
    let mut seq = Sequencer::new(test_song(vec![t], 150));
    seq.bursts[0].steps = (1 << 31) - TRACK_COMMANDS_PER_TICK;
    seq.bursts[0].next_snapshot = Some(1 << 31);
    render_frames(&mut seq, 1);
    assert_eq!(seq.bursts[0].steps, 0, "the restart falls on the yield");
    assert!(!seq.tracks[0].ended, "the yielded burst is still live");
    assert_eq!(seq.voice_count(), 0, "the burst has not reached its note");
    render_frames(&mut seq, 4);
    assert!(!seq.tracks[0].ended, "the resumed burst is not ended");
    assert_eq!(seq.voice_count(), 1, "the note after the burst plays");
}

/// One voice and a finite-gate note, a one-tick wait, then a zero-wait run
/// longer than one frame's command budget, a `Wait` and `Fine`.
fn gated_note_then_long_burst(burst: Vec<Event>) -> Vec<Event> {
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        Event::Note {
            key: 60,
            velocity: 127,
            gate: 2,
        },
        Event::Wait(1),
    ];
    track.extend(burst);
    track.extend([Event::Wait(2), Event::Fine]);
    track
}

#[test]
fn a_yielded_burst_does_not_expire_gates_again_within_its_tick() {
    // Tick 1 expires the gate once (2 -> 1) and runs the whole burst
    // (`m4a_1.s:1191`-`:1284`); the gate reaches zero only at tick 2.
    let burst = vec![Event::Volume(127); TRACK_COMMANDS_PER_TICK as usize + 10];
    let mut seq = Sequencer::new(test_song(vec![gated_note_then_long_burst(burst)], 150));
    render_frames(&mut seq, 1);
    assert_eq!(seq.voice_count(), 1, "the gated note starts on tick 0");
    while seq.tracks[0].wait == 0 && !seq.tracks[0].ended {
        render_frames(&mut seq, 1);
    }
    let voices = seq.mixer.voices();
    assert_eq!(voices.len(), 1);
    assert!(
        !voices[0].is_stopping(),
        "the gate must not expire before the tick that holds the burst ends"
    );
}

#[test]
fn a_later_track_does_not_run_while_an_earlier_tracks_tick_is_suspended() {
    // `MPlayMain` runs tracks in order within a tick (`m4a_1.s:1178`-`:1334`),
    // so track 1 runs tick 0 only after track 0's burst reaches its `Wait`.
    let mut a = vec![Event::Voice(0)];
    a.extend(std::iter::repeat_n(
        Event::Volume(127),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    a.extend([Event::Wait(1), Event::Fine]);
    let b = vec![Event::Wait(1), Event::Wait(1), Event::Wait(1), Event::Fine];
    let mut seq = Sequencer::new(test_song(vec![a, b], 150));
    render_frames(&mut seq, 1);
    assert_eq!(seq.tracks[0].wait, 0, "track 0's burst yielded");
    assert_eq!(
        seq.tracks[1].cursor, 0,
        "track 1 waits for the suspended tick"
    );
    render_frames(&mut seq, 1);
    assert_eq!(
        seq.tracks[1].cursor, 1,
        "the resumed tick runs track 1 once"
    );
    render_frames(&mut seq, 1);
    assert_eq!(seq.tracks[1].cursor, 2, "then one tick per frame resumes");
}

#[test]
fn a_yielded_burst_holds_its_pitch_change_until_the_run_ends() {
    // The post-tick dirty pass runs after the tempo loop (`m4a_1.s:1360`), so
    // a bend undone within the same zero-wait run never reaches a voice.
    let mut burst = vec![Event::Bend(63)];
    burst.extend(std::iter::repeat_n(
        Event::Volume(127),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    burst.push(Event::Bend(0));
    let mut track = vec![
        Event::Voice(0),
        Event::Volume(127),
        tied_note(60),
        Event::Wait(1),
    ];
    track.extend(burst);
    track.extend([Event::Wait(4), Event::Fine]);
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    render_frames(&mut seq, 1);
    let before = seq.mixer.voices()[0].frequency();
    render_frames(&mut seq, 1);
    assert_eq!(
        seq.tracks[0].wait, 0,
        "the burst yielded with the bend applied"
    );
    assert_eq!(
        seq.mixer.voices()[0].frequency(),
        before,
        "a half-run burst's pitch must not reach the voice"
    );
}

/// Peak magnitude of the first rendered frame of a track that starts a note
/// and then ends it with `Fine` after `burst` zero-wait commands.
fn first_frame_peak_of_note_then_fine_after(burst: usize) -> f32 {
    let mut track = vec![Event::Voice(0), Event::Volume(127), tied_note(60)];
    track.extend(std::iter::repeat_n(Event::Volume(127), burst));
    track.push(Event::Fine);
    let mut seq = Sequencer::new(test_song(vec![track], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame(&mut out);
    out.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

#[test]
fn yielded_tick_does_not_sound_a_note_its_fine_would_stop() {
    // `SoundMain` mixes only after `MPlayMainHead` returns (`m4a_1.s:51`-
    // `:62`), and a channel that `ply_fine` stops before its first mix never
    // sounds (`m4a_1.s:762`, `:176`-`:182`). So the note's own tick, however
    // long its zero-wait run, is never heard part-way through.
    let short = first_frame_peak_of_note_then_fine_after(10);
    let long = first_frame_peak_of_note_then_fine_after(TRACK_COMMANDS_PER_TICK as usize + 10);
    assert_eq!(
        short.to_bits(),
        0.0_f32.to_bits(),
        "a note its own tick's Fine stops never sounds"
    );
    assert_eq!(
        long.to_bits(),
        short.to_bits(),
        "a suspended tick's note must not reach the mix before its Fine"
    );
}

#[test]
fn a_suspended_tick_freezes_the_mixer_until_the_tick_completes() {
    // A note already sounding before the long tick resumes exactly where it
    // stopped once the tick completes: the stall frame neither renders nor
    // advances it.
    let mut burst_track = vec![
        Event::Voice(0),
        Event::Volume(127),
        tied_note(60),
        Event::Wait(1),
    ];
    burst_track.extend(std::iter::repeat_n(
        Event::Volume(127),
        TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    burst_track.extend([Event::Wait(48), Event::Fine]);
    let mut plain_track = vec![
        Event::Voice(0),
        Event::Volume(127),
        tied_note(60),
        Event::Wait(1),
    ];
    plain_track.extend(std::iter::repeat_n(Event::Volume(127), 10));
    plain_track.extend([Event::Wait(48), Event::Fine]);
    let mut stalled = Sequencer::new(test_song(vec![burst_track], 150));
    let mut plain = Sequencer::new(test_song(vec![plain_track], 150));
    let mut stalled_out = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut plain_out = vec![0.0; Sequencer::FRAME_SAMPLES];
    // Frame 1: the note's tick; frame 2: the burst's tick yields.
    for _ in 0..2 {
        stalled.render_frame(&mut stalled_out);
        plain.render_frame(&mut plain_out);
    }
    assert!(stalled.suspended_tick.is_some(), "the burst's tick yielded");
    assert!(
        stalled_out.iter().all(|&s| s == 0.0),
        "a stall frame mixes nothing"
    );
    // Frame 3 completes the stalled tick; it then renders what the plain
    // song rendered on its second frame.
    stalled.render_frame(&mut stalled_out);
    assert!(stalled.suspended_tick.is_none());
    assert_eq!(stalled_out, plain_out);
}

fn burst_then_second_note(first_note: bool, yields: usize) -> Vec<Event> {
    let mut track = vec![Event::Voice(0), Event::Volume(127)];
    if first_note {
        track.push(tied_note(60));
    }
    track.extend(std::iter::repeat_n(
        Event::Pan(0),
        yields * TRACK_COMMANDS_PER_TICK as usize + 10,
    ));
    track.extend([tied_note(64), Event::Wait(48), Event::Fine]);
    track
}

/// Upstream finishes the whole tick inside one `MPlayMain` before the next
/// frame's `FadeOutBody` (`m4a_1.s:1152`-`:1169`), so both notes of one tick
/// share one `volX`.
#[test]
fn a_fade_step_does_not_split_a_suspended_tick() {
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(true, 1)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, Some(64));
    assert!(seq.suspended_tick.is_some(), "tick yielded");
    seq.render_frame_with_fade(&mut out, Some(32));
    assert!(seq.suspended_tick.is_none(), "tick completed");
    seq.render_frame_with_fade(&mut out, Some(32));
    let volumes: Vec<_> = seq.mixer.voices().iter().map(|v| v.base_volume()).collect();
    assert_eq!(volumes.len(), 2);
    assert_eq!(
        volumes[0], volumes[1],
        "both notes of one tick share the fade step"
    );
}

#[test]
fn a_resumed_tick_shares_one_fade_step_before_any_later_step() {
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(true, 1)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, Some(64));
    assert!(seq.suspended_tick.is_some(), "tick yielded");
    seq.render_frame_with_fade(&mut out, Some(32));
    assert!(seq.suspended_tick.is_none(), "tick completed");
    let volumes: Vec<_> = seq.mixer.voices().iter().map(|v| v.base_volume()).collect();
    assert_eq!(volumes.len(), 2);
    assert_eq!(
        volumes[0], volumes[1],
        "both notes of the resumed tick share one fade step, checked before any later step"
    );
}

#[test]
fn a_terminal_fade_during_a_suspended_tick_still_completes_it() {
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(false, 1)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, Some(64));
    assert!(seq.suspended_tick.is_some(), "tick yielded");
    seq.render_frame_with_fade(&mut out, Some(0));
    assert!(
        seq.suspended_tick.is_none(),
        "suspended tick must complete before the fade pauses"
    );
    assert!(
        seq.is_paused(),
        "the terminal step pauses once the tick completes"
    );
}

/// Every sample of the frame that mixes `burst_then_second_note`'s completed
/// tick.
const SECOND_NOTE_SAMPLE: f32 = 0.304_687_5;

/// Upstream mixes the completed tick (`m4a_1.s:51`-`:62`) before the next
/// `MPlayMain`'s `FadeOutBody` can pause it, so a terminal step that waited
/// on a suspended tick must not silence that tick's first mix.
#[test]
fn a_waiting_terminal_fade_follows_the_completed_ticks_mix() {
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(false, 1)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, None);
    assert!(seq.suspended_tick.is_some(), "tick yielded");
    seq.render_frame_with_fade(&mut out, Some(0));
    assert!(seq.suspended_tick.is_none(), "tick completed");
    assert!(
        out.iter().all(|&s| s == SECOND_NOTE_SAMPLE),
        "the completed tick sounds"
    );
    assert!(seq.is_paused(), "the terminal step pauses after the mix");
    seq.render_frame_with_fade(&mut out, None);
    assert!(out.iter().all(|&s| s == 0.0), "the pause stopped the voice");
}

/// The same ordering through plain `render_frame`, which completes a tick
/// whose terminal step arrived while it was still suspended.
#[test]
fn a_waiting_terminal_fade_follows_the_completed_ticks_mix_through_render_frame() {
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(false, 2)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, None);
    seq.render_frame_with_fade(&mut out, Some(0));
    assert!(seq.suspended_tick.is_some(), "tick still suspended");
    assert!(!seq.is_paused(), "the step waits for the tick");
    seq.render_frame(&mut out);
    assert!(seq.suspended_tick.is_none(), "tick completed");
    assert!(
        out.iter().all(|&s| s == SECOND_NOTE_SAMPLE),
        "the completed tick sounds"
    );
    assert!(seq.is_paused(), "the terminal step pauses after the mix");
    seq.render_frame(&mut out);
    assert!(out.iter().all(|&s| s == 0.0), "the pause stopped the voice");
}

/// A fade cancelled while its latest step waits on a suspended tick takes
/// that step with it: the completed tick plays at full volume and unpaused.
#[test]
fn cancelling_a_fade_drops_the_step_waiting_on_a_suspended_tick() {
    // Two yields: the terminal step arrives while the tick is still
    // suspended, then the fade is cancelled before the tick completes.
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(false, 2)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, Some(64));
    seq.render_frame_with_fade(&mut out, Some(0));
    assert!(seq.suspended_tick.is_some(), "tick still suspended");
    seq.restore_full_volume();
    seq.render_frame_with_fade(&mut out, None);
    assert!(seq.suspended_tick.is_none(), "tick completed");
    assert!(
        !seq.is_paused(),
        "the cancelled terminal step must not pause"
    );
    seq.render_frame_with_fade(&mut out, None);
    let volumes: Vec<_> = seq.mixer.voices().iter().map(|v| v.base_volume()).collect();
    let mut unfaded = Sequencer::new(test_song(vec![burst_then_second_note(false, 2)], 150));
    for _ in 0..4 {
        unfaded.render_frame(&mut out);
    }
    let full: Vec<_> = unfaded
        .mixer
        .voices()
        .iter()
        .map(|v| v.base_volume())
        .collect();
    assert_eq!(volumes.len(), 1);
    assert_eq!(volumes, full, "the note plays at the restored full volume");
}

/// A restore while a tick is suspended waits for the tick: staged mid-tick,
/// the `Note` ahead in the run would consume the dirty flag and leave the
/// first note at the cancelled fade's volume.
#[test]
fn cancelling_a_fade_mid_tick_restores_every_note_of_that_tick() {
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(true, 1)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, Some(32));
    assert!(seq.suspended_tick.is_some(), "tick yielded");
    seq.restore_full_volume();
    seq.render_frame_with_fade(&mut out, None);
    assert!(seq.suspended_tick.is_none(), "tick completed");
    seq.render_frame_with_fade(&mut out, None);
    let volumes: Vec<_> = seq.mixer.voices().iter().map(|v| v.base_volume()).collect();
    let mut unfaded = Sequencer::new(test_song(vec![burst_then_second_note(true, 1)], 150));
    for _ in 0..3 {
        unfaded.render_frame(&mut out);
    }
    let full: Vec<_> = unfaded
        .mixer
        .voices()
        .iter()
        .map(|v| v.base_volume())
        .collect();
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes, full, "both notes play at the restored full volume");
}

/// The waiting restore drains at the tick boundary itself, so a caller that
/// cancels a fade and goes back to plain `render_frame` still gets it.
#[test]
fn a_waiting_restore_drains_through_plain_render_frame() {
    let mut seq = Sequencer::new(test_song(vec![burst_then_second_note(true, 1)], 150));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, Some(32));
    assert!(seq.suspended_tick.is_some(), "tick yielded");
    seq.restore_full_volume();
    seq.render_frame(&mut out);
    assert!(seq.suspended_tick.is_none(), "tick completed");
    seq.render_frame(&mut out);
    let volumes: Vec<_> = seq.mixer.voices().iter().map(|v| v.base_volume()).collect();
    let mut unfaded = Sequencer::new(test_song(vec![burst_then_second_note(true, 1)], 150));
    for _ in 0..3 {
        unfaded.render_frame(&mut out);
    }
    let full: Vec<_> = unfaded
        .mixer
        .voices()
        .iter()
        .map(|v| v.base_volume())
        .collect();
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes, full, "plain rendering applies the waiting restore");
}

/// At two ticks a frame, the restore that waited on the yielded first tick
/// follows the frame's second tick and propagation pass, so the second
/// tick's `Note` cannot consume its dirty flag ahead of the first voice.
#[test]
fn a_waiting_restore_follows_the_frames_remaining_ticks() {
    let track = || {
        let mut t = vec![Event::Voice(0), Event::Volume(127), tied_note(60)];
        t.extend(std::iter::repeat_n(
            Event::Pan(0),
            TRACK_COMMANDS_PER_TICK as usize + 10,
        ));
        t.extend([Event::Wait(1), tied_note(64), Event::Wait(48), Event::Fine]);
        t
    };
    let mut seq = Sequencer::new(test_song(vec![track()], 300));
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    seq.render_frame_with_fade(&mut out, Some(32));
    assert!(seq.suspended_tick.is_some(), "first tick yielded");
    seq.restore_full_volume();
    seq.render_frame(&mut out);
    assert!(seq.suspended_tick.is_none(), "frame completed");
    seq.render_frame(&mut out);
    let volumes: Vec<_> = seq.mixer.voices().iter().map(|v| v.base_volume()).collect();
    let mut unfaded = Sequencer::new(test_song(vec![track()], 300));
    for _ in 0..3 {
        unfaded.render_frame(&mut out);
    }
    let full: Vec<_> = unfaded
        .mixer
        .voices()
        .iter()
        .map(|v| v.base_volume())
        .collect();
    assert_eq!(volumes.len(), 2);
    assert_eq!(
        volumes, full,
        "both ticks' notes play at the restored volume"
    );
}

fn first_note_track() -> Vec<Event> {
    vec![
        Event::Voice(0),
        Event::Volume(127),
        tied_note(60),
        Event::Wait(48),
        Event::Fine,
    ]
}

fn base_volumes(seq: &Sequencer) -> Vec<(u8, u8)> {
    seq.mixer.voices().iter().map(|v| v.base_volume()).collect()
}

/// Upstream's first `MPlayMain` runs `FadeOutBody` (`m4a_1.s:1163`) and then
/// the first tick resets every `START` track's `volX` to 64
/// (`m4a_1.s:1214`-`:1225`), so a fade step staged before the first tick
/// does not attenuate the first note.
#[test]
fn a_fade_step_before_the_first_tick_is_reset_by_the_start_tick() {
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut faded = Sequencer::new(test_song(vec![first_note_track()], 150));
    faded.render_frame_with_fade(&mut out, Some(32));
    let mut unfaded = Sequencer::new(test_song(vec![first_note_track()], 150));
    unfaded.render_frame(&mut out);
    let (f, u) = (base_volumes(&faded), base_volumes(&unfaded));
    assert_eq!(u.len(), 1);
    assert_eq!(
        f, u,
        "the START tick resets volX to 64 before the first note"
    );
}

/// The reset belongs to the first tick, not the first frame: at 30 BPM the
/// tempo accumulator crosses a tick only on the fifth frame, so the fade
/// steps of the four frames before it are all discarded by the `START` tick.
#[test]
fn fade_steps_before_a_delayed_first_tick_are_reset_by_the_start_tick() {
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut faded = Sequencer::new(test_song(vec![first_note_track()], 30));
    let mut unfaded = Sequencer::new(test_song(vec![first_note_track()], 30));
    for step in [32, 16, 24, 8] {
        faded.render_frame_with_fade(&mut out, Some(step));
        unfaded.render_frame(&mut out);
        assert!(faded.mixer.voices().is_empty(), "no tick has fired yet");
        assert!(faded.first_tick_pending, "the START tick is still ahead");
    }
    faded.render_frame_with_fade(&mut out, Some(32));
    unfaded.render_frame(&mut out);
    let (f, u) = (base_volumes(&faded), base_volumes(&unfaded));
    assert_eq!(u.len(), 1, "the first tick started the note");
    assert_eq!(f, u, "the first note plays at the unfaded base volume");
    assert_eq!(faded.tracks[0].vol_x, TRACK_VOLUME_SCALE);
}

/// The reset is a one-time `START` branch: a fade step taken on a frame after
/// the first tick still attenuates the voice that tick started.
#[test]
fn a_fade_step_after_the_first_tick_still_attenuates() {
    let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
    let mut faded = Sequencer::new(test_song(vec![first_note_track()], 150));
    let mut unfaded = Sequencer::new(test_song(vec![first_note_track()], 150));
    faded.render_frame_with_fade(&mut out, None);
    unfaded.render_frame(&mut out);
    assert_eq!(base_volumes(&faded), base_volumes(&unfaded));
    faded.render_frame_with_fade(&mut out, Some(32));
    unfaded.render_frame(&mut out);
    assert_eq!(faded.tracks[0].vol_x, 32, "the later step is kept");
    let (f, u) = (base_volumes(&faded), base_volumes(&unfaded));
    assert_eq!((f.len(), u.len()), (1, 1));
    assert!(f[0].0 < u[0].0 && f[0].1 < u[0].1, "{f:?} below {u:?}");
}
