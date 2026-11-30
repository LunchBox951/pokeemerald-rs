//! Pins packed-song conversion (`load_song_from_pack`): CGB fixed-rate
//! tags, `DirectSound` logical-length narrowing, header priority and reverb,
//! key-split eviction, and, against the real extracted pack, `mus_title`'s
//! reverb level, audible start, and finite length.

use assets::{
    AssetPack, DirectSoundMode, DirectSoundSample, DirectSoundVoice, KeySplitVoice, NoiseVoice,
    ProgrammableWave, ProgrammableWaveVoice, Sample, SampleId, Square1Voice, Square2Voice,
    VoiceEntry, VoiceGroup, VoiceGroupId,
};
use audio::{Adsr, Instrument, Sequencer, ToneData, WaveData, DEFAULT_MASTER_VOLUME};

use super::super::load_song_from_pack;
use super::shared::{
    evictor_track, flat_cgb_envelope, flat_envelope, occupant_track, pack_with_direct_sound_sample,
    pack_with_priority, pack_with_song, write_pack,
};

#[test]
fn cgb_fixed_rate_tags_survive_loading() {
    let (pack, _pack_guard) = pack_with_song("fixed-rate", None);
    let song = load_song_from_pack(&pack, "fixtest").expect("the synthetic song loads");

    match song.voice(0) {
        Some(Instrument::CgbSquare1(tone)) => {
            assert!(tone.fixed_rate, "square 1's FIX tag must survive loading");
        }
        other => panic!("slot 0 must convert to CgbSquare1, got {other:?}"),
    }
    match song.voice(1) {
        Some(Instrument::CgbSquare2(tone)) => {
            assert!(tone.fixed_rate, "square 2's FIX tag must survive loading");
        }
        other => panic!("slot 1 must convert to CgbSquare2, got {other:?}"),
    }
    match song.voice(2) {
        Some(Instrument::CgbWave(tone)) => {
            assert_eq!(
                &*tone.wave_id, "audio/sample/fixtest_wave",
                "the source wave asset ID must reach WaveTone unchanged"
            );
            assert!(
                tone.fixed_rate,
                "the programmable wave's FIX tag must survive loading"
            );
        }
        other => panic!("slot 2 must convert to CgbWave, got {other:?}"),
    }
    match song.voice(3) {
        Some(Instrument::CgbSquare1(tone)) => {
            assert!(
                !tone.fixed_rate,
                "a non-FIX instrument must not grow the tag in conversion"
            );
        }
        other => panic!("slot 3 must convert to CgbSquare1, got {other:?}"),
    }
}

#[test]
fn cgb_sound_lengths_survive_loading() {
    const WAVE_ID: &str = "audio/sample/lengthtest_wave";
    let vg_id = "audio/voicegroup/lengthtest";
    let voicegroup = VoiceGroup::new(vec![
        VoiceEntry::Square1(Square1Voice {
            base_key: 60,
            length: 33,
            sweep: 0,
            duty: 2,
            envelope: flat_cgb_envelope(),
            fixed_rate: false,
        }),
        VoiceEntry::Square2(Square2Voice {
            base_key: 60,
            length: 17,
            duty: 2,
            envelope: flat_cgb_envelope(),
            fixed_rate: false,
        }),
        VoiceEntry::Noise(NoiseVoice {
            base_key: 60,
            length: 5,
            period: 1,
            envelope: flat_cgb_envelope(),
            fixed_rate: false,
        }),
        VoiceEntry::ProgrammableWave(ProgrammableWaveVoice {
            base_key: 60,
            length: 240,
            wave: SampleId(WAVE_ID.to_owned()),
            envelope: flat_cgb_envelope(),
            fixed_rate: false,
        }),
    ])
    .expect("four slots is well under VOICE_SLOT_COUNT");
    let song = assets::Song::new(
        VoiceGroupId(vg_id.to_owned()),
        assets::MusicPlayerId(0),
        0,
        None,
        vec![vec![]],
    )
    .expect("a one-empty-track song is well-formed");
    let temp_pack = write_pack(
        "cgb-lengths",
        &[
            ("audio/song/lengthtest", song.encode()),
            (vg_id, voicegroup.encode()),
            (
                WAVE_ID,
                Sample::ProgrammableWave(ProgrammableWave { table: [0x88; 16] }).encode(),
            ),
        ],
    );
    let pack = AssetPack::load(temp_pack.path()).expect("the synthetic pack must parse");
    let song = load_song_from_pack(&pack, "lengthtest").expect("the synthetic song loads");

    let lengths = (0..4).map(|slot| match song.voice(slot) {
        Some(Instrument::CgbSquare1(tone) | Instrument::CgbSquare2(tone)) => tone.length,
        Some(Instrument::CgbNoise(tone)) => tone.length,
        Some(Instrument::CgbWave(tone)) => tone.length,
        other => panic!("slot {slot} must convert to a CGB tone, got {other:?}"),
    });
    assert_eq!(lengths.collect::<Vec<_>>(), [33, 17, 5, 240]);
}

#[test]
fn direct_sound_conversion_narrows_the_wave_to_its_logical_sample_count() {
    // `data`'s last value (99) is the retained interpolation guard past
    // `sample_count` (2); the pack-to-runtime conversion must narrow the
    // `WaveData` back to that logical length so the mixer's loop/one-shot
    // boundary (`crates/audio/src/voice.rs`) never treats the guard as a
    // genuine playable sample.
    let sample = DirectSoundSample::new(1 << 20, Some(0), 2, vec![10, -10, 99])
        .expect("a two-sample looping wave with a retained guard is well-formed");
    let (pack, _pack_guard) = pack_with_direct_sound_sample("direct-sound-logical-len", sample);
    let song = load_song_from_pack(&pack, "fixtest").expect("the synthetic song loads");
    match song.voice(0) {
        Some(Instrument::DirectSound(tone)) => {
            assert_eq!(
                tone.wave.len(),
                3,
                "the buffer must keep the retained guard"
            );
            assert_eq!(
                tone.wave.logical_len(),
                2,
                "the wave must be narrowed to the sample's logical count, not its buffer \
                 length"
            );
        }
        other => panic!("slot 0 must convert to DirectSound, got {other:?}"),
    }
}

#[test]
fn loading_carries_the_header_priority_into_the_runtime_song() {
    let (plain_pack, _plain_guard) = pack_with_priority("prio-zero", 0);
    let plain = load_song_from_pack(&plain_pack, "fixtest").expect("the synthetic song loads");
    assert_eq!(plain.priority(), 0);

    let (raised_pack, _raised_guard) = pack_with_priority("prio-200", 200);
    let raised = load_song_from_pack(&raised_pack, "fixtest").expect("the synthetic song loads");
    assert_eq!(raised.priority(), 200);
}

#[test]
fn loading_preserves_the_inherit_vs_explicit_zero_reverb_distinction() {
    let (unset_pack, _unset_guard) = pack_with_song("reverb-unset", None);
    let unset = load_song_from_pack(&unset_pack, "fixtest").expect("the synthetic song loads");
    assert_eq!(
        unset.reverb_override(),
        None,
        "a header with reverb unset must load as no-override, not as an explicit 0"
    );

    let (zero_pack, _zero_guard) = pack_with_song("reverb-zero", Some(0));
    let zero = load_song_from_pack(&zero_pack, "fixtest").expect("the synthetic song loads");
    assert_eq!(zero.reverb_override(), Some(0));

    let (level_pack, _level_guard) = pack_with_song("reverb-77", Some(77));
    let level = load_song_from_pack(&level_pack, "fixtest").expect("the synthetic song loads");
    assert_eq!(level.reverb_override(), Some(77));
}

#[test]
fn synthetic_pack_helpers_leave_no_scratch_file_behind_on_panic() {
    // Every synthetic pack these helpers write must be gone once the test
    // body exits, unwinding included, so the shared temp dir never
    // accumulates leftover fixtures across runs.
    const DELIBERATE: &str = "deliberate panic to exercise unwind cleanup";

    // Setup runs outside the unwind catch so a fixture failure fails the test
    // instead of being mistaken for the deliberate panic. The expected path
    // comes from the guard itself, so a naming change cannot pass vacuously.
    let (pack, guard) = pack_with_song("unwind-cleanup", None);
    let path = guard.path().to_path_buf();
    assert!(path.exists(), "the scratch pack must exist while in scope");

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let (_pack, _guard) = (pack, guard);
        panic!("deliberate panic to exercise unwind cleanup");
    }));

    let payload = result.expect_err("the deliberate panic must be observed");
    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some(DELIBERATE),
        "the unwind must come from the deliberate panic"
    );
    assert!(
        !path.exists(),
        "the guard must remove the scratch pack even when the test panics"
    );
}

#[test]
fn empty_and_nested_key_split_children_do_not_evict_an_occupied_voice() {
    const WAVE_ID: &str = "audio/sample/keysplit_wave";
    const TOP_VG_ID: &str = "audio/voicegroup/keysplit_top";
    const CHILD_VG_ID: &str = "audio/voicegroup/keysplit_children";

    let wave = Sample::DirectSound(
        DirectSoundSample::new(1 << 20, Some(0), 63, vec![100; 64])
            .expect("a looping 64-sample wave is well-formed"),
    );
    // `voice(1)` splits on the played key: 60 selects child 0 (`Empty`), 61 selects
    // child 1 (a nested key split) -- the two silent cases.
    let top_group = VoiceGroup::new(vec![
        VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 60,
            pan: None,
            sample: SampleId(WAVE_ID.to_owned()),
            envelope: flat_envelope(),
            mode: DirectSoundMode::Resampled,
        }),
        VoiceEntry::KeySplit(
            KeySplitVoice::new(60, vec![0, 1], VoiceGroupId(CHILD_VG_ID.to_owned()))
                .expect("a two-entry table is well under VOICE_SLOT_COUNT"),
        ),
    ])
    .expect("two slots is well under VOICE_SLOT_COUNT");
    let child_group = VoiceGroup::new(vec![
        VoiceEntry::Empty,
        VoiceEntry::KeySplit(
            // Never resolved: nested children map straight to `None`,
            // so this target id need not exist in the pack.
            KeySplitVoice::new(
                0,
                vec![0],
                VoiceGroupId("audio/voicegroup/unresolved".to_owned()),
            )
            .expect("a one-entry table is well under VOICE_SLOT_COUNT"),
        ),
    ])
    .expect("two slots is well under VOICE_SLOT_COUNT");

    let control = assets::Song::new(
        VoiceGroupId(TOP_VG_ID.to_owned()),
        assets::MusicPlayerId(0),
        0,
        None,
        vec![occupant_track()],
    )
    .expect("one track is well-formed");
    let empty_child = assets::Song::new(
        VoiceGroupId(TOP_VG_ID.to_owned()),
        assets::MusicPlayerId(0),
        0,
        None,
        vec![occupant_track(), evictor_track(60)],
    )
    .expect("two tracks is well-formed");
    let nested_child = assets::Song::new(
        VoiceGroupId(TOP_VG_ID.to_owned()),
        assets::MusicPlayerId(0),
        0,
        None,
        vec![occupant_track(), evictor_track(61)],
    )
    .expect("two tracks is well-formed");

    let temp_pack = write_pack(
        "keysplit-silent-children",
        &[
            ("audio/song/keysplit_control", control.encode()),
            ("audio/song/keysplit_empty_child", empty_child.encode()),
            ("audio/song/keysplit_nested_child", nested_child.encode()),
            (TOP_VG_ID, top_group.encode()),
            (CHILD_VG_ID, child_group.encode()),
            (WAVE_ID, wave.encode()),
        ],
    );
    let pack = AssetPack::load(temp_pack.path()).expect("the synthetic pack must parse");

    let render_first_frame = |name: &str| {
        let song = load_song_from_pack(&pack, name).expect("the synthetic song loads");
        // One DirectSound slot: any note reaching allocation evicts the occupant
        // (`mixer::select_direct_sound_slot`), which a silent child must never do.
        let mut seq = Sequencer::with_config(song, DEFAULT_MASTER_VOLUME, 1);
        let mut out = vec![0.0; Sequencer::FRAME_SAMPLES];
        seq.render_frame(&mut out);
        (seq.voice_count(), out)
    };

    let (control_voices, control_frame) = render_first_frame("keysplit_control");
    assert_eq!(
        control_voices, 1,
        "sanity: the occupant must claim the sole DirectSound slot"
    );
    assert!(
        control_frame.iter().any(|&s| s != 0.0),
        "sanity: the occupant note must be audible"
    );

    for (name, label) in [
        ("keysplit_empty_child", "an empty key-split child"),
        ("keysplit_nested_child", "a nested key-split child"),
    ] {
        let (voices, frame) = render_first_frame(name);
        assert_eq!(
            voices, 1,
            "{label} must not add a second voice to the full DirectSound pool"
        );
        assert_eq!(
            frame, control_frame,
            "{label} must leave the occupied DirectSound slot's output untouched"
        );
    }
}

/// The real-pack counterpart to the synthetic conversion tests above: proves
/// `load_song_from_pack` also resolves the actual extracted `mus_title` song
/// with its real header reverb level, and that the converted song is audible
/// from the first frames. Song length is pinned by the test below.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn mus_title_resolves_with_its_real_reverb_level_and_sounds_at_the_start() {
    const TITLE_REVERB_LEVEL: u8 = 50;
    const AUDIBLE_PROBE_FRAMES: usize = 300;

    let pack = assets::AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let song = load_song_from_pack(&pack, "mus_title").expect("mus_title must resolve cleanly");

    assert_eq!(song.reverb(), TITLE_REVERB_LEVEL);

    let mut seq = Sequencer::new(song);
    let mut buffer = vec![0.0_f32; Sequencer::FRAME_SAMPLES];
    let mut any_audible = false;
    for _ in 0..AUDIBLE_PROBE_FRAMES {
        seq.render_frame(&mut buffer);
        if buffer.iter().any(|&s| s != 0.0) {
            any_audible = true;
            break;
        }
    }
    assert!(any_audible, "mus_title must actually produce sound");
}

/// A song truncated to a short prefix that ends on `Fine` would still pass the
/// completion test below, so the title song must still be playing after its
/// first 300 frames.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn mus_title_is_still_playing_after_its_first_300_frames() {
    const PLAYING_FRAMES: usize = 300;

    let pack = assets::AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let song = load_song_from_pack(&pack, "mus_title").expect("mus_title must resolve cleanly");

    let mut seq = Sequencer::new(song);
    let mut buffer = vec![0.0_f32; Sequencer::FRAME_SAMPLES];
    for frame in 0..PLAYING_FRAMES {
        seq.render_frame(&mut buffer);
        assert!(
            !seq.is_finished(),
            "mus_title must still be playing at frame {frame}"
        );
    }
}

/// `mus_title.mid` has no loop markers and ends on `Fine`, so the song
/// finishes on its own; upstream leaves the title screen for the copyright
/// screen once the BGM player's status reads zero (`src/title_screen.c:816-819`).
/// Every converted track must end on `Fine` with no `Goto`, so completion
/// cannot come from a truncated track or the sequencer's stuck-loop cutoff.
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn mus_title_finishes_on_its_own_within_a_bounded_length() {
    const FRAMES_PER_SECOND: usize = 60;
    const BOUND_FRAMES: usize = 600 * FRAMES_PER_SECOND;

    let pack = assets::AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let song = load_song_from_pack(&pack, "mus_title").expect("mus_title must resolve cleanly");

    for (index, track) in song.tracks().iter().enumerate() {
        assert_eq!(
            track.last(),
            Some(&audio::Event::Fine),
            "mus_title track {index} must end on Fine"
        );
        assert!(
            !track
                .iter()
                .any(|event| matches!(event, audio::Event::Goto(_))),
            "mus_title track {index} must have no loop jump"
        );
    }

    let mut seq = Sequencer::new(song);
    let mut buffer = vec![0.0_f32; Sequencer::FRAME_SAMPLES];
    let mut frames = 0;
    while !seq.is_finished() && frames < BOUND_FRAMES {
        seq.render_frame(&mut buffer);
        frames += 1;
    }
    assert!(
        seq.is_finished(),
        "mus_title must reach Fine within {BOUND_FRAMES} frames, as upstream's copyright-screen handoff expects"
    );
}

/// `mus_title.mid` plays key 33 on program 48, the strings key split, with
/// velocity 112 and a gate of 8 ticks (channel 2, tick 2160). Upstream reads
/// the table 36 bytes back from its data, so key 33 lands on child 3: the
/// next linked record after strings' three, trumpet's first
/// (`asm/macros/m4a.inc:25-32`, `sound/keysplit_tables.inc:13-22`,
/// `sound/voicegroups/keysplits/strings.inc:1-4`, `sound/voice_groups.inc:11-12`).
#[test]
#[ignore = "needs a local pack: run `cargo xtask extract` first"]
fn mus_titles_key_33_strings_note_resolves_to_the_trumpet_voice() {
    const STRINGS_PROGRAM: u8 = 48;
    const PLAYED_KEY: u8 = 33;
    const PLAYED_VELOCITY: u8 = 112;
    const PLAYED_GATE: u8 = 8;
    const EXPECTED_CHILD: u8 = 3;

    let pack = AssetPack::load_repo().expect("run `cargo xtask extract` first");
    let song = load_song_from_pack(&pack, "mus_title").expect("mus_title must resolve cleanly");

    let played_by_strings = song.tracks().iter().any(|track| {
        let mut program = None;
        track.iter().any(|event| match *event {
            audio::Event::Voice(selected) => {
                program = Some(selected);
                false
            }
            audio::Event::Note {
                key,
                velocity,
                gate,
            } => {
                program == Some(STRINGS_PROGRAM)
                    && (key, velocity, gate) == (PLAYED_KEY, PLAYED_VELOCITY, PLAYED_GATE)
            }
            _ => false,
        })
    });
    assert!(
        played_by_strings,
        "mus_title must still play the key-33 strings note"
    );

    let Some(Instrument::KeySplit(split)) = song.voice(usize::from(STRINGS_PROGRAM)) else {
        panic!("program {STRINGS_PROGRAM} must convert to a key split");
    };
    assert_eq!(split.table[usize::from(PLAYED_KEY)], EXPECTED_CHILD);
    let child = split
        .children
        .get(usize::from(EXPECTED_CHILD))
        .and_then(Option::as_ref);
    let trumpet = pack
        .sample(&SampleId(TRUMPET_SAMPLE.to_owned()))
        .expect("the trumpet sample must be in the pack");
    if let Err(why) = check_trumpet_child(child, &trumpet) {
        panic!("key 33 must resolve to the trumpet voice: {why}");
    }
}

const TRUMPET_SAMPLE: &str = "audio/sample/direct-sound/sc88pro_trumpet_60";
const TRUMPET_ENVELOPE: Adsr = Adsr {
    attack: 255,
    decay: 0,
    sustain: 193,
    release: 127,
};

/// Checks `child` is `sc88pro_trumpet_60` with trumpet's 255/0/193/127
/// envelope (`sound/voicegroups/keysplits/trumpet.inc:1-4`), not merely some
/// `DirectSound` voice.
fn check_trumpet_child(child: Option<&Instrument>, trumpet: &Sample) -> Result<(), String> {
    let Some(Instrument::DirectSound(tone)) = child else {
        return Err(format!("expected a DirectSound voice, got {child:?}"));
    };
    let Sample::DirectSound(ds) = trumpet else {
        return Err("the trumpet sample must be DirectSound".to_owned());
    };
    if tone.adsr != TRUMPET_ENVELOPE {
        return Err(format!("envelope {:?} is not the trumpet's", tone.adsr));
    }
    if tone.wave.samples() != ds.data() {
        return Err("sample data is not sc88pro_trumpet_60's".to_owned());
    }
    if tone.is_fixed_rate() {
        return Err("a resampled trumpet voice must not be fixed-rate".to_owned());
    }
    if tone.wave.is_looping() != ds.loop_start().is_some() {
        return Err("loop mode differs from the source sample".to_owned());
    }
    if ds
        .loop_start()
        .is_some_and(|start| usize::try_from(start).ok() != Some(tone.wave.loop_start()))
    {
        return Err(format!("loop start {} differs", tone.wave.loop_start()));
    }
    if tone.wave.freq() != ds.base_frequency {
        return Err(format!("base frequency {} differs", tone.wave.freq()));
    }
    if tone.wave.logical_len() != usize::try_from(ds.sample_count()).expect("small") {
        return Err(format!(
            "logical length {} differs",
            tone.wave.logical_len()
        ));
    }
    Ok(())
}

fn trumpet_sample_and_voice(data: Vec<i8>, adsr: Adsr) -> (Sample, Instrument) {
    let ds = DirectSoundSample::new(
        22_050,
        None,
        u32::try_from(data.len() - 1).expect("small"),
        data.clone(),
    )
    .expect("the synthetic trumpet sample is valid");
    let wave = std::sync::Arc::new(
        WaveData::one_shot(22_050, data)
            .with_logical_len(usize::try_from(ds.sample_count()).expect("small")),
    );
    (
        Sample::DirectSound(ds),
        Instrument::DirectSound(ToneData::new(wave, adsr)),
    )
}

#[test]
fn trumpet_child_check_accepts_the_matching_voice() {
    let (sample, voice) = trumpet_sample_and_voice(vec![1, 2, 3, 4], TRUMPET_ENVELOPE);
    assert_eq!(check_trumpet_child(Some(&voice), &sample), Ok(()));
}

#[test]
fn trumpet_child_check_rejects_a_different_directsound_voice() {
    let (sample, _) = trumpet_sample_and_voice(vec![1, 2, 3, 4], TRUMPET_ENVELOPE);
    let (_, other_sample) = trumpet_sample_and_voice(vec![9, 9, 9, 9], TRUMPET_ENVELOPE);
    assert!(check_trumpet_child(Some(&other_sample), &sample).is_err());

    let wrong_envelope = Adsr {
        sustain: 192,
        ..TRUMPET_ENVELOPE
    };
    let (_, wrong_adsr) = trumpet_sample_and_voice(vec![1, 2, 3, 4], wrong_envelope);
    assert!(check_trumpet_child(Some(&wrong_adsr), &sample).is_err());
    assert!(check_trumpet_child(None, &sample).is_err());

    let fixed = match trumpet_sample_and_voice(vec![1, 2, 3, 4], TRUMPET_ENVELOPE).1 {
        Instrument::DirectSound(tone) => Instrument::DirectSound(tone.fixed()),
        other => other,
    };
    assert!(check_trumpet_child(Some(&fixed), &sample).is_err());

    let looped = DirectSoundSample::new(22_050, Some(1), 3, vec![1, 2, 3, 4])
        .map(Sample::DirectSound)
        .expect("the looping sample is valid");
    let (_, one_shot) = trumpet_sample_and_voice(vec![1, 2, 3, 4], TRUMPET_ENVELOPE);
    assert!(
        check_trumpet_child(Some(&one_shot), &looped).is_err(),
        "a one-shot voice must not pass for a looping source"
    );
}
