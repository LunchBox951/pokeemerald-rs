//! Audio reader tests over a synthetic ROM.
//!
//! The fixture plants two `WaveData` samples, one programmable wave, one
//! key-split table, and two voicegroups: a child with a `starting_note`
//! bias and a song-selected parent whose slots cover every `ToneData` kind.
//! Each entry is decoded back through `assets` and compared to the value
//! the reader should have built, so the tests pin the field mapping rather
//! than the wire bytes.

use assets::{
    DirectSoundMode, DirectSoundVoice, Envelope, KeySplitVoice, NoiseVoice, ProgrammableWaveVoice,
    RhythmVoice, Sample, SampleId, Square1Voice, Square2Voice, VoiceEntry, VoiceGroup,
    VoiceGroupId,
};
use pack_format::PackWriter;

mod borrowed;

use super::{direct_sound, programmable_wave, voicegroup, write};
use crate::error::ImportError;
use crate::fixture::RomFixture;
use crate::reader::{GbaPtr, RomReader, ROM_BASE};
use crate::rom::Rom;
use crate::roots::{AudioRoots, KeysplitRoot, Roots, SampleRoot, SongRoot, VoicegroupRoot};

const fn at(off: u32) -> GbaPtr {
    GbaPtr::at(ROM_BASE + off)
}

/// A looping `DirectSound` sample.
const LOOPED: u32 = 0x1000;
/// A one-shot `DirectSound` sample.
const ONE_SHOT: u32 = 0x1100;
/// A DPCM-compressed sample.
const DPCM: u32 = 0x1200;
/// A programmable wave table.
const WAVE: u32 = 0x1300;
/// A key-split table, addressed before its first note.
const KEYSPLIT: u32 = 0x1400;
/// The child voicegroup, addressed 2 slots before its first declared one.
const CHILD: u32 = 0x2000;
/// The parent voicegroup a song selects.
const PARENT: u32 = 0x3000;
/// A song header pointing at the parent.
const SONG: u32 = 0x4000;
/// A voicegroup whose first slot has an unmodelled type.
const ODD_TYPE: u32 = 0x5000;
/// A voicegroup whose first slot points at an unrecorded sample.
const DANGLING: u32 = 0x5100;
/// An address four bytes before the end of a 16 MiB image: no header and
/// no slot fits.
const PAST_THE_ROM: u32 = 0x00FF_FFFC;

const LOOPED_PCM: [u8; 6] = [0x00, 0x7F, 0x80, 0xFF, 0x01, 0xFE];
const ONE_SHOT_PCM: [u8; 3] = [1, 2, 3];
/// The byte wav2agb's binary payload writer would retain past `LOOPED_PCM`'s
/// declared `WaveData.size`: a real ROM always has one, since it always has
/// more image after a sample (module docs above).
const LOOPED_GUARD: u8 = 0x2A;
/// Same as [`LOOPED_GUARD`], for `ONE_SHOT_PCM`. A different, negative value
/// so the two guards are not confusable in a failing assertion.
const ONE_SHOT_GUARD: u8 = 0xF6;
const WAVE_TABLE: [u8; 16] = [
    0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF,
];
/// Three notes starting at note 2.
const KEYSPLIT_TABLE: [u8; 3] = [0, 0, 1];

fn wave_data(kind: u16, status: u16, freq: u32, loop_start: u32, pcm: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(kind.to_le_bytes());
    out.extend(status.to_le_bytes());
    out.extend(freq.to_le_bytes());
    out.extend(loop_start.to_le_bytes());
    out.extend(u32::try_from(pcm.len()).unwrap().to_le_bytes());
    out.extend(pcm);
    out
}

/// One `ToneData` slot.
fn slot(kind: u8, key: u8, length: u8, pan_sweep: u8, word: u32, env: [u8; 4]) -> [u8; 12] {
    let w = word.to_le_bytes();
    [
        kind, key, length, pan_sweep, w[0], w[1], w[2], w[3], env[0], env[1], env[2], env[3],
    ]
}

/// A `voice_keysplit` slot: child pointer in `wav`, table pointer in the
/// envelope bytes.
fn keysplit_slot(child: GbaPtr, table: GbaPtr) -> [u8; 12] {
    slot(0x40, 0, 0, 0, child.raw(), table.raw().to_le_bytes())
}

fn rom() -> Rom {
    // The two ToneData records the linker placed before the child's declared
    // ones: the child's alias address points at them.
    let preceding: Vec<u8> = [
        slot(0x00, 61, 0, 0, at(ONE_SHOT).raw(), [255, 0, 255, 10]),
        slot(0x08, 63, 0, 0xA0, at(LOOPED).raw(), [255, 0, 255, 20]),
    ]
    .concat();
    let child: Vec<u8> = [
        slot(0x00, 60, 0, 0, at(LOOPED).raw(), [255, 0, 255, 165]),
        slot(0x08, 62, 0, 0xC0, at(ONE_SHOT).raw(), [255, 0, 255, 242]),
    ]
    .concat();
    let parent: Vec<u8> = [
        slot(0x80, 0, 0, 0, at(CHILD).raw(), [0; 4]),
        keysplit_slot(at(CHILD), at(KEYSPLIT)),
        slot(0x01, 60, 0, 0, 0x0000_0002, [0, 0, 15, 0]),
        slot(0x0A, 60, 1, 0, 0x0000_0001, [1, 1, 6, 2]),
        slot(0x0B, 60, 0, 0, at(WAVE).raw(), [0, 7, 15, 0]),
        slot(0x04, 60, 0, 0, 0x0000_0001, [0, 0, 15, 0]),
        slot(0x10, 60, 0, 0x90, at(LOOPED).raw(), [255, 0, 255, 0]),
        // Past the seven declared slots: what the linker placed next.
        slot(0x01, 60, 0, 0, 0x0000_0002, [0, 0, 15, 0]),
    ]
    .concat();
    // `SongHeader`: trackCount, blockCount, priority, reverb, tone.
    let mut song = vec![1, 0, 0, 0];
    song.extend(at(PARENT).raw().to_le_bytes());
    let bytes = RomFixture::new()
        .emerald_header()
        .write(
            LOOPED as usize,
            &wave_data(0, 0x4000, 3_425_024, 2, &LOOPED_PCM),
        )
        .write(LOOPED as usize + 16 + LOOPED_PCM.len(), &[LOOPED_GUARD])
        .write(
            ONE_SHOT as usize,
            &wave_data(0, 0, 13_700_096, 0, &ONE_SHOT_PCM),
        )
        .write(
            ONE_SHOT as usize + 16 + ONE_SHOT_PCM.len(),
            &[ONE_SHOT_GUARD],
        )
        .write(DPCM as usize, &wave_data(1, 0, 8, 0, &ONE_SHOT_PCM))
        .write(WAVE as usize, &WAVE_TABLE)
        .write(KEYSPLIT as usize + 2, &KEYSPLIT_TABLE)
        .write(CHILD as usize, &preceding)
        .write(CHILD as usize + 2 * 12, &child)
        .write(PARENT as usize, &parent)
        .write(SONG as usize, &song)
        .write(
            ODD_TYPE as usize,
            &slot(0x20, 60, 0, 0, at(LOOPED).raw(), [0; 4]),
        )
        .write(
            DANGLING as usize,
            &slot(0x00, 60, 0, 0, at(0x9000).raw(), [0; 4]),
        )
        .finish();
    Rom::from_bytes(bytes).expect("the fixture header is valid")
}

const fn sample(id: &'static str, addr: u32, data_len: u32) -> SampleRoot {
    SampleRoot {
        id,
        addr: at(addr),
        header_len: 16,
        data_len,
    }
}

static DIRECT_SOUND: [SampleRoot; 2] = [
    sample("audio/sample/direct-sound/looped", LOOPED, 6),
    sample("audio/sample/direct-sound/one_shot", ONE_SHOT, 3),
];
static PROGRAMMABLE_WAVE: [SampleRoot; 1] = [SampleRoot {
    id: "audio/sample/programmable-wave/01",
    addr: at(WAVE),
    header_len: 0,
    data_len: 16,
}];
static KEYSPLITS: [KeysplitRoot; 1] = [KeysplitRoot {
    label: "k",
    addr: at(KEYSPLIT),
    starting_note: 2,
    len: 3,
}];
static SONGS: [SongRoot; 1] = [SongRoot {
    id: "audio/song/s",
    index: 0,
    header: at(SONG),
    track_count: 1,
    voicegroup: at(PARENT),
}];

const fn group(id: &'static str, addr: u32, starting_note: u8, declared: u16) -> VoicegroupRoot {
    VoicegroupRoot {
        id,
        label: "g",
        addr: at(addr),
        starting_note,
        declared_slots: declared,
        linked_slots: starting_note as u16 + declared,
        addressable_slots: 8,
    }
}

/// `root` with its source-proven linked coverage set to `linked` slots.
const fn with_linked(root: VoicegroupRoot, linked: u16) -> VoicegroupRoot {
    VoicegroupRoot {
        linked_slots: linked,
        ..root
    }
}

static CHILD_ROOT: VoicegroupRoot = group("audio/voicegroup/child", CHILD, 2, 2);
static PARENT_ROOT: VoicegroupRoot = group("audio/voicegroup/parent", PARENT, 0, 7);
static VOICEGROUPS: [VoicegroupRoot; 2] = [CHILD_ROOT, PARENT_ROOT];

fn audio() -> AudioRoots {
    AudioRoots {
        song_table: GbaPtr::AT_BASE,
        songs: &SONGS,
        voicegroups: &VOICEGROUPS,
        keysplits: &KEYSPLITS,
        direct_sound: &DIRECT_SOUND,
        programmable_wave: &PROGRAMMABLE_WAVE,
        cry: None,
    }
}

fn env(attack: u8, decay: u8, sustain: u8, release: u8) -> Envelope {
    Envelope {
        attack,
        decay,
        sustain,
        release,
    }
}

fn square1() -> VoiceEntry {
    VoiceEntry::Square1(Square1Voice {
        base_key: 60,
        length: 0,
        sweep: 0,
        duty: 2,
        envelope: env(0, 0, 15, 0),
        fixed_rate: false,
    })
}

#[test]
fn a_looping_sample_keeps_its_loop_and_pitch() {
    let rom = rom();
    let entry = direct_sound(&rom.reader(), &DIRECT_SOUND[0]).expect("a plain PCM sample");
    let Sample::DirectSound(sample) = Sample::decode(&entry.payload).unwrap() else {
        panic!("a DirectSound entry")
    };
    assert_eq!(sample.base_frequency, 3_425_024);
    assert_eq!(sample.loop_start(), Some(2));
    assert_eq!(sample.sample_count(), 6);
    // The guard byte planted right after `LOOPED_PCM` (42) is retained, not
    // dropped or substituted with `data[loop_start]`.
    assert_eq!(sample.data(), [0, 127, -128, -1, 1, -2, 42]);
}

#[test]
fn a_one_shot_sample_has_no_loop() {
    let rom = rom();
    let entry = direct_sound(&rom.reader(), &DIRECT_SOUND[1]).expect("a plain PCM sample");
    let Sample::DirectSound(sample) = Sample::decode(&entry.payload).unwrap() else {
        panic!("a DirectSound entry")
    };
    assert_eq!(sample.loop_start(), None);
    assert_eq!(sample.sample_count(), 3);
    // 0xF6 as a signed byte is -10.
    assert_eq!(sample.data(), [1, 2, 3, -10]);
}

#[test]
fn a_guard_byte_past_the_image_synthesizes_zero() {
    // A hand-built image with nothing after its PCM: the guard read runs
    // off the end, so this falls back to the same `0` the WAV extractor
    // documents for a sample with no natural retained byte.
    let bytes = wave_data(0, 0, 1 << 20, 0, &[9, 8, 7]);
    let reader = RomReader::new(&bytes);
    let root = sample("audio/sample/direct-sound/at-the-edge", 0, 3);
    let entry = direct_sound(&reader, &root).expect("a sample with no bytes past its data");
    let Sample::DirectSound(decoded) = Sample::decode(&entry.payload).unwrap() else {
        panic!("a DirectSound entry")
    };
    assert_eq!(decoded.sample_count(), 3);
    assert_eq!(decoded.data(), [9, 8, 7, 0]);
}

#[test]
fn a_compressed_sample_is_refused() {
    let rom = rom();
    let root = sample("audio/sample/direct-sound/dpcm", DPCM, 3);
    let err = direct_sound(&rom.reader(), &root).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::CompressedSample {
                id: "audio/sample/direct-sound/dpcm"
            }
        ),
        "{err}"
    );
}

#[test]
fn a_header_whose_size_disagrees_is_refused() {
    let rom = rom();
    let root = sample("audio/sample/direct-sound/looped", LOOPED, 7);
    let err = direct_sound(&rom.reader(), &root).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::StructMismatch {
                field: "WaveData.size",
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn a_sample_past_the_image_is_truncated() {
    let rom = rom();
    let root = sample("audio/sample/direct-sound/far", PAST_THE_ROM, 3);
    let err = direct_sound(&rom.reader(), &root).unwrap_err();
    assert!(matches!(err, ImportError::Truncated { .. }), "{err}");
}

#[test]
fn a_programmable_wave_copies_its_table() {
    let rom = rom();
    let entry = programmable_wave(&rom.reader(), &PROGRAMMABLE_WAVE[0]).expect("a table");
    assert_eq!(
        Sample::decode(&entry.payload).unwrap(),
        Sample::ProgrammableWave(assets::ProgrammableWave { table: WAVE_TABLE })
    );
}

#[test]
fn a_child_group_aliases_the_records_before_its_declared_slots() {
    let rom = rom();
    let entry = voicegroup(&rom.reader(), &audio(), &CHILD_ROOT).expect("a child group");
    let group = VoiceGroup::decode(&entry.payload).unwrap();
    assert_eq!(group.slots().len(), 8);
    assert_eq!(
        group.slot(0),
        Some(&VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 61,
            pan: None,
            sample: SampleId("audio/sample/direct-sound/one_shot".into()),
            envelope: env(255, 0, 255, 10),
            mode: DirectSoundMode::Resampled,
        }))
    );
    assert_eq!(
        group.slot(1),
        Some(&VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 63,
            pan: Some(32),
            sample: SampleId("audio/sample/direct-sound/looped".into()),
            envelope: env(255, 0, 255, 20),
            mode: DirectSoundMode::Fixed,
        }))
    );
    assert_eq!(
        group.slot(2),
        Some(&VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 60,
            pan: None,
            sample: SampleId("audio/sample/direct-sound/looped".into()),
            envelope: env(255, 0, 255, 165),
            mode: DirectSoundMode::Resampled,
        }))
    );
    assert_eq!(
        group.slot(3),
        Some(&VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 62,
            pan: Some(64),
            sample: SampleId("audio/sample/direct-sound/one_shot".into()),
            envelope: env(255, 0, 255, 242),
            mode: DirectSoundMode::Fixed,
        }))
    );
    assert!(group.slots()[4..].iter().all(|s| *s == VoiceEntry::Empty));
}

#[test]
fn a_song_selected_group_reads_every_addressable_slot() {
    let rom = rom();
    let entry = voicegroup(&rom.reader(), &audio(), &PARENT_ROOT).expect("the parent group");
    let group = VoiceGroup::decode(&entry.payload).unwrap();
    assert_eq!(group.slots().len(), 8);
    let child = VoiceGroupId("audio/voicegroup/child".into());
    assert_eq!(
        group.slot(0),
        Some(&VoiceEntry::Rhythm(RhythmVoice {
            children: child.clone()
        }))
    );
    assert_eq!(
        group.slot(1),
        Some(&VoiceEntry::KeySplit(
            KeySplitVoice::new(2, KEYSPLIT_TABLE.to_vec(), child).unwrap()
        ))
    );
    assert_eq!(group.slot(2), Some(&square1()));
    assert_eq!(
        group.slot(3),
        Some(&VoiceEntry::Square2(Square2Voice {
            base_key: 60,
            length: 1,
            duty: 1,
            envelope: env(1, 1, 6, 2),
            fixed_rate: true,
        }))
    );
    assert_eq!(
        group.slot(4),
        Some(&VoiceEntry::ProgrammableWave(ProgrammableWaveVoice {
            base_key: 60,
            length: 0,
            wave: SampleId("audio/sample/programmable-wave/01".into()),
            envelope: env(0, 7, 15, 0),
            fixed_rate: true,
        }))
    );
    assert_eq!(
        group.slot(5),
        Some(&VoiceEntry::Noise(NoiseVoice {
            base_key: 60,
            length: 0,
            period: 1,
            envelope: env(0, 0, 15, 0),
            fixed_rate: false,
        }))
    );
    assert_eq!(
        group.slot(6),
        Some(&VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 60,
            pan: Some(16),
            sample: SampleId("audio/sample/direct-sound/looped".into()),
            envelope: env(255, 0, 255, 0),
            mode: DirectSoundMode::Reverse,
        }))
    );
    // Slot 7 is past the declared seven: the song can still select it, and
    // gets whatever the linker placed next.
    assert_eq!(group.slot(7), Some(&square1()));
}

#[test]
fn a_slot_of_an_unmodelled_type_is_refused() {
    let rom = rom();
    let root = group("audio/voicegroup/odd", ODD_TYPE, 0, 1);
    let err = voicegroup(&rom.reader(), &audio(), &root).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::VoiceType {
                root: "audio/voicegroup/odd",
                slot: 0,
                kind: 0x20,
            }
        ),
        "{err}"
    );
}

#[test]
fn a_pointer_the_profile_does_not_record_is_refused() {
    let rom = rom();
    let root = group("audio/voicegroup/dangling", DANGLING, 0, 1);
    let err = voicegroup(&rom.reader(), &audio(), &root).unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::UnresolvedPointer {
                root: "audio/voicegroup/dangling",
                slot: 0,
                what: "a DirectSound sample",
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn a_group_declaring_more_slots_than_it_can_address_is_refused() {
    let rom = rom();
    let root = group("audio/voicegroup/child", CHILD, 7, 2);
    let err = voicegroup(&rom.reader(), &audio(), &root).unwrap_err();
    assert!(matches!(err, ImportError::Length { .. }), "{err}");
}

#[test]
fn a_group_past_the_image_is_truncated() {
    let rom = rom();
    let root = group("audio/voicegroup/far", PAST_THE_ROM, 0, 2);
    let err = voicegroup(&rom.reader(), &audio(), &root).unwrap_err();
    assert!(matches!(err, ImportError::Truncated { .. }), "{err}");
}

#[test]
fn the_domain_writes_every_root() {
    let rom = rom();
    let roots = Roots {
        audio: audio(),
        ..Roots::NONE
    };
    let mut writer = PackWriter::new();
    write(&rom, &roots, &mut writer).expect("a well-formed table");
    assert_eq!(writer.len(), 5);
}

/// Two adjacent key-split tables: `a`'s data is `[0, 0]` at `ADJ_TABLES + 2`
/// and `b`'s is `[1, 2]` right after it, `b`'s label one byte before its data.
const ADJ_TABLES: u32 = 0x6000;
const ADJ_B_LABEL: u32 = ADJ_TABLES + 3;
/// A voicegroup with one key-split slot, naming `a`.
const ADJ_TOP: u32 = 0x6100;
/// The key-split child: one declared record.
const ADJ_KID: u32 = 0x6200;
/// Linked right after the child: a leaf, then a rhythm record.
const ADJ_NEXT: u32 = ADJ_KID + 12;

static ADJ_KEYSPLITS: [KeysplitRoot; 2] = [
    KeysplitRoot {
        label: "a",
        addr: at(ADJ_TABLES),
        starting_note: 2,
        len: 2,
    },
    KeysplitRoot {
        label: "b",
        addr: at(ADJ_B_LABEL),
        starting_note: 1,
        len: 2,
    },
];
static ADJ_GROUPS: [VoicegroupRoot; 3] = [
    group("audio/voicegroup/top", ADJ_TOP, 0, 1),
    with_linked(group("audio/voicegroup/kid", ADJ_KID, 0, 1), 3),
    group("audio/voicegroup/next", ADJ_NEXT, 0, 2),
];

fn adjacency_rom() -> Rom {
    let leaf = |sample: u32| slot(0x00, 60, 0, 0, at(sample).raw(), [255, 0, 255, 0]);
    let bytes = RomFixture::new()
        .emerald_header()
        .write(
            LOOPED as usize,
            &wave_data(0, 0x4000, 3_425_024, 2, &LOOPED_PCM),
        )
        .write(
            ONE_SHOT as usize,
            &wave_data(0, 0, 13_700_096, 0, &ONE_SHOT_PCM),
        )
        .write(ADJ_TABLES as usize + 2, &[0, 0, 1, 2])
        .write(
            ADJ_TOP as usize,
            &keysplit_slot(at(ADJ_KID), at(ADJ_TABLES)),
        )
        .write(ADJ_KID as usize, &leaf(LOOPED))
        .write(ADJ_NEXT as usize, &leaf(ONE_SHOT))
        .write(
            ADJ_NEXT as usize + 12,
            &slot(0x80, 0, 0, 0, at(ADJ_KID).raw(), [0; 4]),
        )
        .finish();
    Rom::from_bytes(bytes).expect("the fixture header is valid")
}

fn adjacency_audio() -> AudioRoots {
    AudioRoots {
        song_table: GbaPtr::AT_BASE,
        songs: &[],
        voicegroups: &ADJ_GROUPS,
        keysplits: &ADJ_KEYSPLITS,
        direct_sound: &DIRECT_SOUND,
        programmable_wave: &PROGRAMMABLE_WAVE,
        cry: None,
    }
}

fn adjacency_group(root: &VoicegroupRoot) -> VoiceGroup {
    let entry = voicegroup(&adjacency_rom().reader(), &adjacency_audio(), root).unwrap();
    VoiceGroup::decode(&entry.payload).unwrap()
}

#[test]
fn a_key_split_table_reads_the_neighbouring_tables_bytes_its_label_reaches() {
    let top = adjacency_group(&ADJ_GROUPS[0]);
    let Some(VoiceEntry::KeySplit(split)) = top.slot(0) else {
        panic!("slot 0 should be a key split");
    };
    assert_eq!(split.starting_note, 2);
    assert_eq!(split.table(), [0, 0, 1, 2]);

    // `b`'s label is `a`'s data offset by one, so note 0 reads `a`'s second byte.
    let narrow = ADJ_KEYSPLITS[1];
    let reader_rom = adjacency_rom();
    let (first, entries) =
        super::key_split_entries(&reader_rom.reader(), &adjacency_audio(), &narrow).unwrap();
    assert_eq!((first, entries), (0, vec![0, 1, 2]));
}

#[test]
fn a_selected_child_tail_index_reads_the_linked_leaf_and_silences_a_borrowed_indirection() {
    let kid = adjacency_group(&ADJ_GROUPS[1]);
    assert!(matches!(kid.slot(0), Some(VoiceEntry::DirectSound(_))));
    // `a` now selects child index 2 as well: index 1 is the next group's leaf.
    assert_eq!(
        kid.slot(1),
        Some(&VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 60,
            pan: None,
            sample: SampleId("audio/sample/direct-sound/one_shot".into()),
            envelope: env(255, 0, 255, 0),
            mode: DirectSoundMode::Resampled,
        }))
    );
    // Index 2 is a rhythm record: upstream takes one level of indirection.
    assert_eq!(kid.slot(2), Some(&VoiceEntry::Empty));
    // Nothing selects index 3, so the unknown byte past it is never read.
    assert!(kid.slots()[3..].iter().all(|s| *s == VoiceEntry::Empty));
}

#[test]
fn an_unreferenced_group_still_reads_only_its_declared_slots() {
    let next = adjacency_group(&ADJ_GROUPS[2]);
    assert!(next.slots()[2..].iter().all(|s| *s == VoiceEntry::Empty));
}

/// A key-split table selecting child indices 0 and 2 only: index 1 is never
/// selected, so (as in extraction) it stays empty.
const SPARSE_TABLE: u32 = 0x7000;
const SPARSE_TOP: u32 = 0x7100;
const SPARSE_KID: u32 = 0x7200;
const SPARSE_NEXT: u32 = SPARSE_KID + 12;
static SPARSE_KEYSPLITS: [KeysplitRoot; 1] = [KeysplitRoot {
    label: "sparse",
    addr: at(SPARSE_TABLE),
    starting_note: 0,
    len: 2,
}];
static SPARSE_GROUPS: [VoicegroupRoot; 3] = [
    group("audio/voicegroup/stop", SPARSE_TOP, 0, 1),
    with_linked(group("audio/voicegroup/skid", SPARSE_KID, 0, 1), 3),
    group("audio/voicegroup/snext", SPARSE_NEXT, 0, 2),
];

#[test]
fn a_sparse_selected_child_tail_leaves_unselected_indices_empty() {
    let leaf = |sample: u32| slot(0x00, 60, 0, 0, at(sample).raw(), [255, 0, 255, 0]);
    let bytes = RomFixture::new()
        .emerald_header()
        .write(
            LOOPED as usize,
            &wave_data(0, 0x4000, 3_425_024, 2, &LOOPED_PCM),
        )
        .write(
            ONE_SHOT as usize,
            &wave_data(0, 0, 13_700_096, 0, &ONE_SHOT_PCM),
        )
        .write(SPARSE_TABLE as usize, &[0, 2])
        .write(
            SPARSE_TOP as usize,
            &keysplit_slot(at(SPARSE_KID), at(SPARSE_TABLE)),
        )
        .write(SPARSE_KID as usize, &leaf(LOOPED))
        .write(SPARSE_NEXT as usize, &leaf(ONE_SHOT))
        .write(SPARSE_NEXT as usize + 12, &leaf(LOOPED))
        .finish();
    let rom = Rom::from_bytes(bytes).unwrap();
    let audio = AudioRoots {
        song_table: GbaPtr::AT_BASE,
        songs: &[],
        voicegroups: &SPARSE_GROUPS,
        keysplits: &SPARSE_KEYSPLITS,
        direct_sound: &DIRECT_SOUND,
        programmable_wave: &PROGRAMMABLE_WAVE,
        cry: None,
    };
    let entry = voicegroup(&rom.reader(), &audio, &SPARSE_GROUPS[1]).unwrap();
    let kid = VoiceGroup::decode(&entry.payload).unwrap();
    assert!(matches!(kid.slot(2), Some(VoiceEntry::DirectSound(_))));
    assert_eq!(
        kid.slot(1),
        Some(&VoiceEntry::Empty),
        "unselected index 1 populated"
    );
}

/// Decode the sparse fixture's child with only `roots` recorded, so the linked
/// successor (`SPARSE_NEXT`) is not a root, as for a profile whose planner
/// reached only the pointer-referenced groups.
fn sparse_kid_without_a_recorded_successor(kid_root: VoicegroupRoot) -> VoiceGroup {
    let leaf = |sample: u32| slot(0x00, 60, 0, 0, at(sample).raw(), [255, 0, 255, 0]);
    let bytes = RomFixture::new()
        .emerald_header()
        .write(
            LOOPED as usize,
            &wave_data(0, 0x4000, 3_425_024, 2, &LOOPED_PCM),
        )
        .write(
            ONE_SHOT as usize,
            &wave_data(0, 0, 13_700_096, 0, &ONE_SHOT_PCM),
        )
        .write(SPARSE_TABLE as usize, &[0, 2])
        .write(
            SPARSE_TOP as usize,
            &keysplit_slot(at(SPARSE_KID), at(SPARSE_TABLE)),
        )
        .write(SPARSE_KID as usize, &leaf(LOOPED))
        .write(SPARSE_NEXT as usize, &leaf(ONE_SHOT))
        .write(SPARSE_NEXT as usize + 12, &leaf(LOOPED))
        .finish();
    let rom = Rom::from_bytes(bytes).unwrap();
    let roots: &'static [VoicegroupRoot] = Box::leak(Box::new([SPARSE_GROUPS[0], kid_root]));
    let audio = AudioRoots {
        song_table: GbaPtr::AT_BASE,
        songs: &[],
        voicegroups: roots,
        keysplits: &SPARSE_KEYSPLITS,
        direct_sound: &DIRECT_SOUND,
        programmable_wave: &PROGRAMMABLE_WAVE,
        cry: None,
    };
    let entry = voicegroup(&rom.reader(), &audio, &kid_root).unwrap();
    VoiceGroup::decode(&entry.payload).unwrap()
}

/// Extraction (`xtask/src/extract/voicegroups/resolve/tests.rs`
/// `a_key_split_child_tail_index_selects_the_linked_successors_first_record`)
/// fills a selected child tail index from an unreferenced linked successor.
/// The profile plans only pointer-reached groups, so the successor is no
/// recorded root; the child's `linked_slots` carries the source proof instead.
#[test]
fn a_selected_child_tail_borrowed_from_an_unrecorded_successor_matches_extraction() {
    let kid = sparse_kid_without_a_recorded_successor(SPARSE_GROUPS[1]);
    assert_eq!(
        kid.slot(2),
        Some(&VoiceEntry::DirectSound(DirectSoundVoice {
            base_key: 60,
            pan: None,
            sample: SampleId("audio/sample/direct-sound/looped".into()),
            envelope: env(255, 0, 255, 0),
            mode: DirectSoundMode::Resampled,
        })),
        "selected tail index 2 is the successor's second leaf"
    );
    assert_eq!(
        kid.slot(1),
        Some(&VoiceEntry::Empty),
        "index 1 is unselected"
    );
    assert!(kid.slots()[3..].iter().all(|s| *s == VoiceEntry::Empty));
}

/// Without source-proven coverage the neighbouring bytes are never guessed,
/// however plausible a `ToneData` they look.
#[test]
fn a_selected_child_tail_without_linked_coverage_is_never_guessed() {
    for linked in [1, 2] {
        let kid = sparse_kid_without_a_recorded_successor(with_linked(SPARSE_GROUPS[1], linked));
        assert_eq!(
            kid.slot(2),
            Some(&VoiceEntry::Empty),
            "linked_slots {linked} proves nothing at index 2"
        );
    }
}
