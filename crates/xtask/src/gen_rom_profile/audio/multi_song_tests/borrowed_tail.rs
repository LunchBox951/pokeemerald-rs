//! A key-split child borrowing a selected tail record from a linked donor the
//! pointers never reach.
//!
//! `drums` declares one record, and `other`'s key-split table
//! (`SPLIT_TABLE`) selects its index 1. The source link order places `donor`
//! right after `drums`, so the checkout extraction fills that index with
//! `donor`'s first record (`extract/voicegroups/resolve.rs`,
//! `materialize_selected_child_tail`), though no pointer reaches `donor`: it is
//! neither a planned root nor a pack entry. The profile must still decode
//! `drums` from the ROM to the extracted payload.

use assets::audio::{DirectSoundMode, DirectSoundVoice, SampleId, VoiceEntry, VoiceGroup};
use pack_format::PackWriter;

use super::{
    bus, default_groups, direct_voice, write_upstream, World, DRUMS_GROUP_AT, DRUM_AT, ENVELOPE,
    SAMPLE_DRUM,
};
use crate::extract::voicegroups::extract_voicegroup_closure;
use crate::extract::voicegroups::parser::{
    DirectSoundMode as RawMode, Envelope, RawSlot, RawVoiceGroup,
};
use crate::gen_rom_profile::audio::voicegroups::plan_for;
use crate::gen_rom_profile::error::GenRomProfileError;
use crate::gen_rom_profile::pack_source::PackSource;
use crate::gen_rom_profile::tests::scratch;

const DRUMS_ID: &str = "audio/voicegroup/drums";

/// `donor` links directly after `drums`; each top group is followed by a
/// foreign include, so no top group borrows a successor's records.
const LINKED: &str = "\
.include \"sound/voicegroups/voicegroup_title.inc\"
.include \"sound/foreign_title.inc\"
.include \"sound/voicegroups/voicegroup_other.inc\"
.include \"sound/foreign_other.inc\"
.include \"sound/voicegroups/voicegroup_drums.inc\"
.include \"sound/voicegroups/voicegroup_donor.inc\"
";

/// The same order with a foreign include between `drums` and `donor`.
const BARRED: &str = "\
.include \"sound/voicegroups/voicegroup_title.inc\"
.include \"sound/foreign_title.inc\"
.include \"sound/voicegroups/voicegroup_other.inc\"
.include \"sound/foreign_other.inc\"
.include \"sound/voicegroups/voicegroup_drums.inc\"
.include \"sound/foreign_drums.inc\"
.include \"sound/voicegroups/voicegroup_donor.inc\"
";

/// The donor's records: key 61 on `drum`, then key 62 on `drum`. Neither
/// touches `tone`, the sample whose run anchors the title group.
const DONOR: &str = "voice_group donor\n\
    \tvoice_directsound 61, 0, DirectSoundWaveData_drum, 255, 0, 255, 165\n\
    \tvoice_directsound 62, 0, DirectSoundWaveData_drum, 255, 0, 255, 165\n";

fn key_voice(sample: &str, key: u8) -> VoiceEntry {
    VoiceEntry::DirectSound(DirectSoundVoice {
        base_key: key,
        pan: None,
        sample: SampleId(sample.to_owned()),
        envelope: ENVELOPE,
        mode: DirectSoundMode::Resampled,
    })
}

fn direct_slot_keyed(sample_header: usize, key: u8) -> Vec<u8> {
    let mut slot = vec![0x00, key, 0, 0];
    slot.extend_from_slice(&bus(sample_header).to_le_bytes());
    slot.extend_from_slice(&[255, 0, 255, 165]);
    slot
}

/// A world whose source holds `donor` after `drums` under `link_order`, whose
/// ROM holds the donor's two records right after `drums`' one, and whose pack
/// holds `drums` exactly as the checkout extraction emits it.
fn world_with_donor(link_order: &str, name: &str) -> (World, VoiceGroup) {
    let mut world = World::new();
    world.groups = default_groups();
    world
        .groups
        .push(("voicegroup_donor.inc".to_owned(), DONOR.to_owned()));
    world.link_order = link_order.to_owned();
    world.write(DRUMS_GROUP_AT + 12, &direct_slot_keyed(DRUM_AT, 61));
    world.write(DRUMS_GROUP_AT + 24, &direct_slot_keyed(DRUM_AT, 62));

    let dir = scratch(name);
    let upstream = write_upstream(&dir, &world);
    let mut writer = PackWriter::new();
    extract_voicegroup_closure(&upstream, &["other".to_owned()], &mut writer)
        .expect("the checkout extraction of the group `other` closes");
    let pack_path = dir.join("extracted.pack");
    std::fs::write(&pack_path, writer.finish().expect("pack")).expect("write pack");
    let extracted = PackSource::load(&pack_path).expect("load the extracted pack");
    let payload = extracted
        .raw_payload(DRUMS_ID)
        .expect("the closure holds drums")
        .to_vec();
    let _ = std::fs::remove_dir_all(&dir);
    let drums = VoiceGroup::decode(&payload).expect("the extracted payload decodes");
    world.pack.insert(DRUMS_ID.to_owned(), payload);
    (world, drums)
}

#[test]
fn a_selected_tail_borrowed_from_an_unreached_donor_decodes_from_the_rom() {
    let (world, drums) = world_with_donor(LINKED, "borrowed-tail-linked-extract");
    // Extraction borrows donor's first record for the selected index 1 and
    // leaves every other slot empty.
    assert_eq!(drums.slot(0), Some(&direct_voice(SAMPLE_DRUM)));
    assert_eq!(drums.slot(1), Some(&key_voice(SAMPLE_DRUM, 61)));
    assert!(drums.slots()[2..].iter().all(|s| *s == VoiceEntry::Empty));

    let plan = world
        .locate("borrowed-tail-linked-locate")
        .expect("the profile plans and the ROM decode equals the checkout payload");
    let ids: Vec<&str> = plan.voicegroups.iter().map(|g| g.id.as_str()).collect();
    assert!(
        !ids.iter().any(|id| id.contains("donor")),
        "the donor is no root: {ids:?}"
    );
    let planned = plan
        .voicegroups
        .iter()
        .find(|g| g.id == DRUMS_ID)
        .expect("drums is planned");
    assert_eq!((planned.declared_slots, planned.linked_slots), (1, 3));
    assert!(
        !world.pack.contains_key("audio/voicegroup/donor"),
        "the donor has no pack entry"
    );
}

#[test]
fn a_foreign_include_between_child_and_donor_proves_no_coverage() {
    let (world, drums) = world_with_donor(BARRED, "borrowed-tail-barred-extract");
    assert_eq!(drums.slot(1), Some(&VoiceEntry::Empty));
    let plan = world
        .locate("borrowed-tail-barred-locate")
        .expect("the bytes after drums are not guessed");
    let planned = plan
        .voicegroups
        .iter()
        .find(|g| g.id == DRUMS_ID)
        .expect("drums is planned");
    assert_eq!((planned.declared_slots, planned.linked_slots), (1, 1));
}

#[test]
fn a_pack_entry_borrowing_what_the_rom_does_not_prove_is_refused() {
    // The pack carries the donor's record, but the planner sees no link.
    let (mut linked, _) = world_with_donor(LINKED, "borrowed-tail-mismatch-extract");
    linked.link_order = BARRED.to_owned();
    let err = linked
        .locate("borrowed-tail-mismatch-locate")
        .expect_err("the ROM decode leaves index 1 empty");
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { id, .. } if id == DRUMS_ID),
        "{err:?}"
    );
}

#[test]
fn the_donor_records_beyond_the_selected_index_are_not_filled() {
    let (_, drums) = world_with_donor(LINKED, "borrowed-tail-unselected-extract");
    // Index 2 would be donor's second record (key 62 on `drum`); no table
    // entry selects it.
    assert_ne!(drums.slot(2), Some(&key_voice(SAMPLE_DRUM, 62)));
}

/// A group of `slots` raw records biased by `starting_note`.
fn raw_group(starting_note: u8, slots: usize) -> RawVoiceGroup {
    RawVoiceGroup {
        label: "g".to_owned(),
        starting_note,
        slots: vec![
            RawSlot::DirectSound {
                base_key: 60,
                pan: None,
                sample_symbol: "DirectSoundWaveData_tone".to_owned(),
                envelope: Envelope {
                    attack: 255,
                    decay: 0,
                    sustain: 255,
                    release: 165,
                },
                mode: RawMode::Resampled,
            };
            slots
        ],
    }
}

#[test]
fn linked_coverage_is_the_alias_prefix_plus_declared_plus_successor_records() {
    let linked = |note, slots, successors| {
        let plan = plan_for("g", 0x0800_0000, &raw_group(note, slots), successors);
        (plan.declared_slots, plan.linked_slots)
    };
    assert_eq!(linked(0, 1, 0), (1, 1), "no successor proves nothing");
    assert_eq!(linked(0, 1, 2), (1, 3), "a two-record donor");
    assert_eq!(
        linked(2, 1, 1),
        (1, 4),
        "the alias prefix counts from the address"
    );
    assert_eq!(
        linked(0, 100, 500),
        (100, 128),
        "capped at the addressable slots"
    );
}
