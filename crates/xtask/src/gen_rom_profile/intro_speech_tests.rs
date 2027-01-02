//! Intro-speech locator tests: invented streams only, never game text.

use assets::pack::{IntroSpeechTable, INTRO_SPEECH_LABELS};
use pack_format::{image_entry, raw_entry, PackEntry};
use rom_import::fixture::RomFixture;
use rom_import::ROM_BASE;

use super::error::GenRomProfileError;
use super::intro_speeches::{check_distinct, check_plan, locate};
use super::plan::{
    IntroSpeechPlan, IntroSpeechRootPlan, ReportLine, Resolution, SymbolExpectation,
};
use super::tests::with_context;

const PACK_ID: &str = rom_import::INTRO_SPEECH_PACK_ID;
const FIRST: usize = 0x2000;
const STRIDE: usize = 0x100;
/// Positions whose stream must keep the player placeholder.
const PLAYER_POSITIONS: [usize; 2] = [5, 6];

fn offset(position: usize) -> usize {
    FIRST + position * STRIDE
}

fn bus(offset: usize) -> u32 {
    ROM_BASE + u32::try_from(offset).expect("fits")
}

/// A distinct invented stream per position. Every stream is at least eight
/// bytes: the raw search skips shorter needles.
fn stream(position: usize) -> Vec<u8> {
    let glyph = 0x10 + 0x10 * u8::try_from(position).expect("a position fits in u8");
    let mut out: Vec<u8> = (0..8).map(|step| glyph + step).collect();
    if PLAYER_POSITIONS.contains(&position) {
        out.extend_from_slice(&[0xFD, 0x01, glyph + 9]);
    }
    out.extend_from_slice(&[0xFC, 0x08, 0xFF, glyph + 8, 0xFF]);
    out
}

fn payload_of(streams: &[Vec<u8>]) -> Vec<u8> {
    IntroSpeechTable::from_entries(
        INTRO_SPEECH_LABELS
            .into_iter()
            .zip(streams)
            .map(|(label, stream)| (label, stream.as_slice())),
    )
    .expect("the fixture streams are valid")
    .encode()
}

fn streams() -> Vec<Vec<u8>> {
    (0..INTRO_SPEECH_LABELS.len()).map(stream).collect()
}

fn pack() -> Vec<PackEntry> {
    vec![raw_entry(PACK_ID.to_owned(), payload_of(&streams()))]
}

/// The stream `position` at `at`, after an `EOS` that ends the string before it.
fn with_stream(rom: RomFixture, position: usize, at: usize) -> RomFixture {
    rom.write(at - 1, &[0xFF]).write(at, &stream(position))
}

fn full_rom() -> RomFixture {
    (0..INTRO_SPEECH_LABELS.len()).fold(RomFixture::new().emerald_header(), |rom, position| {
        with_stream(rom, position, offset(position))
    })
}

type Located = Result<(IntroSpeechPlan, Vec<ReportLine>), GenRomProfileError>;

fn locate_in(name: &str, rom: RomFixture, entries: Vec<PackEntry>) -> Located {
    with_context(name, &rom.finish(), entries, |ctx| {
        let mut report = Vec::new();
        locate(ctx, &mut report).map(|plan| (plan, report))
    })
}

#[test]
fn every_message_is_located_once_in_inventory_order() {
    let (plan, report) = locate_in("is-ok", full_rom(), pack()).expect("matching strings");
    assert_eq!(plan.messages.len(), 8);
    assert_eq!(report.len(), 8);
    for (position, label) in INTRO_SPEECH_LABELS.into_iter().enumerate() {
        let message = &plan.messages[position];
        assert_eq!(message.symbol, label);
        assert_eq!(message.addr, bus(offset(position)), "{label}");

        let line = &report[position];
        assert_eq!(line.id, PACK_ID);
        assert_eq!(line.addr, bus(offset(position)));
        assert_eq!(line.len, u32::try_from(stream(position).len()).unwrap());
        assert_eq!(line.resolution, Resolution::UniqueSignature);
        assert_eq!(line.symbol, SymbolExpectation::Exact(label.to_owned()));
    }
}

#[test]
fn a_longer_string_ending_in_the_stream_is_not_a_second_start() {
    // A glyph then the stream: it matches as a suffix but does not begin a string.
    let rom = full_rom().write(0x8000, &[0xAD]).write(0x8001, &stream(3));
    let (plan, _) = locate_in("is-suffix", rom, pack()).expect("only the string start counts");
    assert_eq!(plan.messages[3].addr, bus(offset(3)));
}

#[test]
fn a_message_absent_from_the_rom_is_not_found() {
    let rom = (0..8)
        .filter(|position| *position != 5)
        .fold(RomFixture::new().emerald_header(), |rom, position| {
            with_stream(rom, position, offset(position))
        });
    let err = locate_in("is-absent", rom, pack()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::NotFound { id } if id == INTRO_SPEECH_LABELS[5]),
        "{err}"
    );
}

#[test]
fn a_message_found_twice_is_ambiguous_not_guessed() {
    let rom = with_stream(full_rom(), 2, 0x9000);
    let err = locate_in("is-twice", rom, pack()).unwrap_err();
    match err {
        GenRomProfileError::Ambiguous { id, addrs } => {
            assert_eq!(id, INTRO_SPEECH_LABELS[2]);
            assert_eq!(addrs, [bus(offset(2)), bus(0x9000)]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
}

#[test]
fn a_stream_differing_by_one_byte_is_not_a_match() {
    // The ROM's copy of the player message loses its placeholder byte.
    let mut wrong = stream(5);
    wrong[8] = 0x02;
    let rom = full_rom().write(offset(5), &wrong);
    let err = locate_in("is-mismatch", rom, pack()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::NotFound { id } if id == INTRO_SPEECH_LABELS[5]),
        "{err}"
    );
}

#[test]
fn a_stream_cut_short_in_the_rom_is_not_a_match() {
    // The last message's terminator is gone: it runs into the next string.
    let mut cut = stream(7);
    cut.pop();
    let rom = full_rom()
        .write(offset(7), &cut)
        .write(offset(7) + cut.len(), &[0x01, 0x02]);
    let err = locate_in("is-cut", rom, pack()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::NotFound { id } if id == INTRO_SPEECH_LABELS[7]),
        "{err}"
    );
}

#[test]
fn a_pack_without_the_table_entry_is_refused() {
    let err = locate_in("is-no-entry", full_rom(), Vec::new()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::MissingPackEntry(id) if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_table_entry_of_the_wrong_kind_is_refused() {
    let entry = image_entry(PACK_ID.to_owned(), 1, 1, 8, vec![0]).expect("an image entry");
    let err = locate_in("is-wrong-kind", full_rom(), vec![entry]).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::WrongPackEntryKind { id, .. } if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_malformed_table_entry_is_refused_as_an_entry_shape() {
    let good = payload_of(&streams());
    let mut truncated = good.clone();
    truncated.truncate(truncated.len() - 3);
    let mut trailing = good.clone();
    trailing.push(0);
    for (name, bytes) in [
        ("is-truncated", truncated),
        ("is-trailing", trailing),
        ("is-empty", Vec::new()),
        ("is-bad-magic", {
            let mut bytes = good.clone();
            bytes[0] = b'X';
            bytes
        }),
    ] {
        let entries = vec![raw_entry(PACK_ID.to_owned(), bytes)];
        let err = locate_in(name, full_rom(), entries).unwrap_err();
        assert!(
            matches!(&err, GenRomProfileError::EntryShape { id, .. } if id == PACK_ID),
            "{name}: {err}"
        );
    }
}

#[test]
fn a_pack_entry_the_domain_does_not_cover_is_refused() {
    let mut entries = pack();
    entries.push(raw_entry("intro-speech/extra".to_owned(), vec![0xFF]));
    let err = locate_in("is-extra", full_rom(), entries).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { id, .. } if id == "intro-speech/*"),
        "{err}"
    );
}

/// Plant `count` suffix-only copies of `position`'s stream (each preceded by a
/// non-`EOS` byte), from `base` on.
fn with_suffix_matches(mut rom: RomFixture, position: usize, count: usize) -> RomFixture {
    for i in 0..count {
        let at = 0x10000 + i * 0x100;
        rom = rom.write(at, &[0xAD]).write(at + 1, &stream(position));
    }
    rom
}

#[test]
fn suffix_matches_past_the_search_cap_do_not_hide_a_second_start() {
    // The real start, fifteen suffix matches, then a second start.
    let rom = with_stream(with_suffix_matches(full_rom(), 1, 15), 1, 0x12000);
    let err = locate_in("is-capped", rom, pack()).map(|(plan, _)| plan.messages[1].addr);
    match err {
        Err(GenRomProfileError::Ambiguous { id, addrs }) => {
            assert_eq!(id, INTRO_SPEECH_LABELS[1]);
            assert_eq!(addrs, [bus(offset(1)), bus(0x12000)]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
}

#[test]
fn sixteen_leading_suffix_matches_do_not_hide_the_only_start() {
    // The suffix matches sit at lower offsets than the only real start, so
    // they would fill the raw-hit cap before the start is reached.
    let mut rom = RomFixture::new().emerald_header();
    for i in 0..16 {
        let at = 0x800 + i * 0x80;
        rom = rom.write(at, &[0xAD]).write(at + 1, &stream(0));
    }
    // Message 0 is only at its real start; the others follow as usual.
    let rom = (0..8).fold(rom, |rom, position| {
        with_stream(rom, position, offset(position))
    });
    let (plan, _) = locate_in("is-leading", rom, pack()).expect("the only start is found");
    assert_eq!(plan.messages[0].addr, bus(offset(0)));
}

#[test]
fn two_messages_cannot_share_an_address() {
    let message = |position: usize, addr| IntroSpeechRootPlan {
        symbol: INTRO_SPEECH_LABELS[position],
        addr,
    };
    check_distinct(&[message(0, bus(0x2000)), message(1, bus(0x3000))]).expect("distinct roots");
    let err = check_distinct(&[message(0, bus(0x2000)), message(1, bus(0x2000))]).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { id, .. } if id == INTRO_SPEECH_LABELS[1]),
        "{err}"
    );
}

#[test]
fn a_plan_the_reader_rejects_or_reads_differently_is_refused() {
    let payload = payload_of(&streams());
    let good = |addr_of: &dyn Fn(usize) -> u32| IntroSpeechPlan {
        messages: INTRO_SPEECH_LABELS
            .into_iter()
            .enumerate()
            .map(|(position, symbol)| IntroSpeechRootPlan {
                symbol,
                addr: addr_of(position),
            })
            .collect(),
    };
    let check = |name: &str, plan: &IntroSpeechPlan, payload: &[u8]| {
        with_context(name, &full_rom().finish(), pack(), |ctx| {
            check_plan(ctx, plan, payload)
        })
    };

    check(
        "is-plan-ok",
        &good(&|position| bus(offset(position))),
        &payload,
    )
    .expect("the located plan reads back as the pack entry");

    // A well-formed but wrong address: message 0 pointed at message 1.
    let swapped = good(&|position| {
        bus(offset(
            usize::from(position == 0) + position * usize::from(position != 0),
        ))
    });
    let err = check("is-plan-swapped", &swapped, &payload).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { reason, .. } if reason.contains("differ")),
        "{err}"
    );

    // An address outside the ROM window.
    let outside = good(&|position| {
        if position == 4 {
            0x0200_0000
        } else {
            bus(offset(position))
        }
    });
    let err = check("is-plan-outside", &outside, &payload).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { id, reason }
            if id == INTRO_SPEECH_LABELS[4] && reason.contains("outside")),
        "{err}"
    );

    // An address past the image: the reader cannot read it.
    let past = good(&|position| {
        if position == 2 {
            bus(0x0100_0000)
        } else {
            bus(offset(position))
        }
    });
    let err = check("is-plan-past", &past, &payload).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { reason, .. } if reason.contains("do not decode")),
        "{err}"
    );

    // A truncated plan.
    let mut short = good(&|position| bus(offset(position)));
    short.messages.pop();
    let err = check("is-plan-short", &short, &payload).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { reason, .. } if reason.contains("do not decode")),
        "{err}"
    );
}
