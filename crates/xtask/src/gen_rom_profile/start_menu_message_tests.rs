//! Start-menu message locator tests over a synthetic ROM and pack.
//!
//! Every message body is invented. The fixture plants the six save messages
//! back to back in `save.inc` order on a word boundary (after a byte that is
//! not an `EOS`, as the assembler's alignment leaves it), the six mail messages
//! each after an `EOS`, and builds the pack entry the extractor would write.
//! Each failure test breaks one fact: a missing, misaligned, reordered or
//! duplicated block, a missing or duplicated mail string, a malformed or
//! surplus entry.

use assets::pack::{StartMenuMessage, StartMenuMessageTable};
use pack_format::{image_entry, raw_entry, PackEntry};
use rom_import::fixture::RomFixture;
use rom_import::ROM_BASE;

use super::error::GenRomProfileError;
use super::plan::{ReportLine, Resolution, StartMenuMessagePlan, SymbolExpectation};
use super::start_menu_messages::locate;
use super::tests::{cross_check_ld_map, with_context};

const PACK_ID: &str = rom_import::START_MENU_MESSAGE_PACK_ID;
/// The word-aligned start of the save block.
const BLOCK: usize = 0x2000;
/// The first mail string; the rest follow at [`MAIL_STRIDE`].
const MAIL: usize = 0x4000;
const MAIL_STRIDE: usize = 0x40;

/// The invented stream for a message: distinct, longer than the search anchor.
fn stream(message: StartMenuMessage) -> Vec<u8> {
    let letter = 0xBB + u8::try_from(message as usize).expect("a small position");
    let mut bytes = if message.needs_player_name() {
        vec![0xFD, 0x01]
    } else {
        vec![letter]
    };
    bytes.extend([
        letter, letter, 0xFE, letter, letter, 0xFC, 0x09, letter, 0xFF,
    ]);
    bytes
}

const SAVE_ORDER: [StartMenuMessage; 6] = [
    StartMenuMessage::ConfirmSave,
    StartMenuMessage::AlreadySavedFile,
    StartMenuMessage::SavingDontTurnOff,
    StartMenuMessage::PlayerSavedGame,
    StartMenuMessage::DifferentSaveFile,
    StartMenuMessage::SaveError,
];

const MAIL_ORDER: [StartMenuMessage; 6] = [
    StartMenuMessage::BagFullCouldNotRemoveItem,
    StartMenuMessage::MailMessageWillBeLost,
    StartMenuMessage::MailSentToPc,
    StartMenuMessage::MailTakenFromPkmn,
    StartMenuMessage::PcMailboxFull,
    StartMenuMessage::SendMailToPc,
];

fn save_block() -> Vec<u8> {
    SAVE_ORDER.iter().flat_map(|m| stream(*m)).collect()
}

fn mail_offset(message: StartMenuMessage) -> usize {
    let index = MAIL_ORDER
        .iter()
        .position(|m| *m == message)
        .expect("a mail message");
    MAIL + index * MAIL_STRIDE
}

/// The save-message offsets inside a block starting at `block`.
fn save_offset(block: usize, message: StartMenuMessage) -> usize {
    let before: usize = SAVE_ORDER
        .iter()
        .take_while(|m| **m != message)
        .map(|m| stream(*m).len())
        .sum();
    block + before
}

fn payload() -> Vec<u8> {
    let streams: Vec<(&str, Vec<u8>)> = StartMenuMessage::ALL
        .into_iter()
        .map(|m| (m.symbol(), stream(m)))
        .collect();
    StartMenuMessageTable::from_entries(streams.iter().map(|(s, b)| (*s, b.as_slice())))
        .expect("the invented streams are valid")
        .encode()
}

fn pack() -> Vec<PackEntry> {
    vec![raw_entry(PACK_ID.to_owned(), payload())]
}

/// A string at `offset` after an `EOS` that ends the string before it.
fn with_mail(rom: RomFixture, message: StartMenuMessage, offset: usize) -> RomFixture {
    rom.write(offset - 1, &[0xFF])
        .write(offset, &stream(message))
}

fn with_mails(mut rom: RomFixture) -> RomFixture {
    for message in MAIL_ORDER {
        rom = with_mail(rom, message, mail_offset(message));
    }
    rom
}

/// The block at `offset`, after a non-`EOS` byte.
fn with_block(rom: RomFixture, offset: usize) -> RomFixture {
    rom.write(offset - 1, &[0xAD]).write(offset, &save_block())
}

fn full_rom() -> RomFixture {
    with_mails(with_block(RomFixture::new().emerald_header(), BLOCK))
}

type Located = Result<(StartMenuMessagePlan, Vec<ReportLine>), GenRomProfileError>;

fn locate_in(name: &str, rom: RomFixture, entries: Vec<PackEntry>) -> Located {
    with_context(name, &rom.finish(), entries, |ctx| {
        let mut report = Vec::new();
        locate(ctx, &mut report).map(|plan| (plan, report))
    })
}

fn bus(offset: usize) -> u32 {
    ROM_BASE + u32::try_from(offset).expect("fits")
}

fn addr_of(plan: &StartMenuMessagePlan, message: StartMenuMessage) -> u32 {
    plan.messages
        .iter()
        .find(|m| m.symbol == message.symbol())
        .expect("every message has a root")
        .addr
}

#[test]
fn every_message_is_located_in_inventory_order_with_its_global_symbol() {
    let (plan, report) = locate_in("sm-ok", full_rom(), pack()).expect("a matching ROM");
    let symbols: Vec<_> = plan.messages.iter().map(|m| m.symbol).collect();
    let expected: Vec<_> = StartMenuMessage::ALL.iter().map(|m| m.symbol()).collect();
    assert_eq!(symbols, expected);

    for message in SAVE_ORDER {
        assert_eq!(
            addr_of(&plan, message),
            bus(save_offset(BLOCK, message)),
            "{message:?}"
        );
    }
    for message in MAIL_ORDER {
        assert_eq!(
            addr_of(&plan, message),
            bus(mail_offset(message)),
            "{message:?}"
        );
    }

    assert_eq!(report.len(), StartMenuMessage::ALL.len());
    for (line, message) in report.iter().zip(StartMenuMessage::ALL) {
        assert_eq!(line.id, PACK_ID);
        assert_eq!(
            line.len,
            u32::try_from(stream(message).len()).expect("fits")
        );
        assert_eq!(
            line.symbol,
            SymbolExpectation::Exact(message.symbol().to_owned())
        );
        let expected = if SAVE_ORDER.contains(&message) {
            Resolution::StructDerived
        } else {
            Resolution::UniqueSignature
        };
        assert_eq!(line.resolution, expected, "{message:?}");
    }
}

#[test]
fn the_report_survives_an_ordinary_ld_map_with_every_symbol_global() {
    let (_, mut report) = locate_in("sm-map", full_rom(), pack()).expect("a matching ROM");
    let check = cross_check_ld_map("sm-map-check", &mut report, &[])
        .expect("twelve named global roots pass a map that lists them");
    assert_eq!(check.named, 12);
}

#[test]
fn a_block_after_non_eos_padding_is_found() {
    // The first save string follows alignment padding, never an `EOS`.
    let rom = with_mails(with_block(
        RomFixture::new().emerald_header(),
        BLOCK + 0x100,
    ));
    let (plan, _) = locate_in("sm-padding", rom, pack()).expect("the block start needs no EOS");
    assert_eq!(
        addr_of(&plan, StartMenuMessage::ConfirmSave),
        bus(BLOCK + 0x100)
    );
}

#[test]
fn equal_copies_outside_the_block_are_not_chosen() {
    // The two strings with equal copies elsewhere in upstream: each also
    // stands alone after an `EOS`, at a lower address than the block.
    let mut rom = RomFixture::new().emerald_header();
    for (message, offset) in [
        (StartMenuMessage::AlreadySavedFile, 0x1000),
        (StartMenuMessage::SavingDontTurnOff, 0x1100),
        (StartMenuMessage::SavingDontTurnOff, 0x1200),
    ] {
        rom = with_mail(rom, message, offset);
    }
    let rom = with_mails(with_block(rom, BLOCK));
    let (plan, _) = locate_in("sm-copies", rom, pack()).expect("the block's copies are chosen");
    assert_eq!(
        addr_of(&plan, StartMenuMessage::AlreadySavedFile),
        bus(save_offset(BLOCK, StartMenuMessage::AlreadySavedFile))
    );
    assert_eq!(
        addr_of(&plan, StartMenuMessage::SavingDontTurnOff),
        bus(save_offset(BLOCK, StartMenuMessage::SavingDontTurnOff))
    );
}

#[test]
fn equal_copies_without_a_block_are_not_found_never_a_first_copy() {
    let mut rom = RomFixture::new().emerald_header();
    for message in SAVE_ORDER {
        rom = with_mail(rom, message, 0x1000 + 0x40 * (message as usize));
    }
    let err = locate_in("sm-no-block", with_mails(rom), pack()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::NotFound { id } if id.contains("save-dialog block")),
        "{err}"
    );
}

#[test]
fn a_damaged_misordered_or_misaligned_block_is_not_found() {
    // A member corrupted, two members swapped, the block cut short, and the
    // block off a word boundary each fail to be the declared block.
    let mut corrupt = save_block();
    corrupt[3] ^= 0x01;

    let mut swapped = Vec::new();
    for message in [
        StartMenuMessage::AlreadySavedFile,
        StartMenuMessage::ConfirmSave,
        StartMenuMessage::SavingDontTurnOff,
        StartMenuMessage::PlayerSavedGame,
        StartMenuMessage::DifferentSaveFile,
        StartMenuMessage::SaveError,
    ] {
        swapped.extend(stream(message));
    }
    let mut short = save_block();
    short.truncate(short.len() - 1);

    for (name, block, offset) in [
        ("corrupt", corrupt, BLOCK),
        ("swapped", swapped, BLOCK),
        ("short", short, BLOCK),
        ("misaligned", save_block(), BLOCK + 2),
    ] {
        let rom = RomFixture::new()
            .emerald_header()
            .write(offset - 1, &[0xAD])
            .write(offset, &block)
            // The fixture's filler is `EOS`; a cut block must see a non-`EOS`.
            .write(offset + block.len(), &[0x00]);
        let err = locate_in(&format!("sm-bad-{name}"), with_mails(rom), pack()).expect_err(name);
        assert!(
            matches!(&err, GenRomProfileError::NotFound { id } if id.contains("save-dialog block")),
            "{name}: {err}"
        );
    }
}

#[test]
fn two_aligned_blocks_are_ambiguous_not_guessed() {
    let rom = with_block(full_rom(), BLOCK + 0x800);
    let err = locate_in("sm-two-blocks", rom, pack()).unwrap_err();
    match err {
        GenRomProfileError::Ambiguous { addrs, .. } => {
            assert_eq!(addrs, [bus(BLOCK), bus(BLOCK + 0x800)]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
}

#[test]
fn a_missing_mail_string_is_not_found() {
    let rom = with_block(RomFixture::new().emerald_header(), BLOCK);
    let err = locate_in("sm-no-mail", rom, pack()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::NotFound { id }
            if id == StartMenuMessage::BagFullCouldNotRemoveItem.symbol()),
        "{err}"
    );
}

#[test]
fn a_mail_string_found_twice_is_ambiguous_not_guessed() {
    let message = StartMenuMessage::MailSentToPc;
    let rom = with_mail(full_rom(), message, 0x6000);
    let err = locate_in("sm-two-mails", rom, pack()).unwrap_err();
    match err {
        GenRomProfileError::Ambiguous { id, addrs } => {
            assert_eq!(id, message.symbol());
            assert_eq!(addrs, [bus(mail_offset(message)), bus(0x6000)]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
}

#[test]
fn a_mail_suffix_not_after_an_eos_is_not_a_second_start() {
    let message = StartMenuMessage::PcMailboxFull;
    let rom = full_rom()
        .write(0x6000, &[0xAD])
        .write(0x6001, &stream(message));
    let (plan, _) = locate_in("sm-suffix", rom, pack()).expect("only a string start counts");
    assert_eq!(addr_of(&plan, message), bus(mail_offset(message)));
}

/// Plant `count` suffix-only copies of a mail stream (each preceded by a
/// non-`EOS` byte) below `from`.
fn with_suffix_matches(
    mut rom: RomFixture,
    message: StartMenuMessage,
    from: usize,
    count: usize,
) -> RomFixture {
    for i in 0..count {
        let at = from + i * 0x40;
        rom = rom.write(at, &[0xAD]).write(at + 1, &stream(message));
    }
    rom
}

#[test]
fn suffix_matches_past_the_search_cap_do_not_hide_a_second_start() {
    let message = StartMenuMessage::SendMailToPc;
    let rom = with_suffix_matches(full_rom(), message, 0x1000, 0x20);
    let rom = with_mail(rom, message, 0x7000);
    let err = locate_in("sm-capped", rom, pack()).unwrap_err();
    match err {
        GenRomProfileError::Ambiguous { addrs, .. } => {
            assert_eq!(addrs, [bus(mail_offset(message)), bus(0x7000)]);
        }
        other => panic!("expected Ambiguous, got {other:?}"),
    }
}

#[test]
fn many_leading_suffix_matches_do_not_hide_the_only_start() {
    let message = StartMenuMessage::SendMailToPc;
    let rom = with_suffix_matches(full_rom(), message, 0x1000, 0x20);
    let (plan, _) = locate_in("sm-leading", rom, pack()).expect("the only start is found");
    assert_eq!(addr_of(&plan, message), bus(mail_offset(message)));
}

#[test]
fn misaligned_block_copies_past_the_search_cap_do_not_hide_the_block() {
    // More misaligned copies of the whole block than the search cap, all at
    // lower addresses than the aligned one.
    let mut rom = RomFixture::new().emerald_header();
    for i in 0..0x20 {
        let at = 0x8000 + i * 0x100 + 1;
        rom = rom.write(at, &save_block());
    }
    let rom = with_mails(with_block(rom, 0x20000));
    let (plan, _) = locate_in("sm-misaligned-cap", rom, pack()).expect("the aligned block");
    assert_eq!(addr_of(&plan, StartMenuMessage::ConfirmSave), bus(0x20000));
}

#[test]
fn a_pack_without_the_table_entry_is_refused() {
    let err = locate_in("sm-no-entry", full_rom(), Vec::new()).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::MissingPackEntry(id) if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_table_entry_of_the_wrong_kind_is_refused() {
    let entry = image_entry(PACK_ID.to_owned(), 1, 1, 8, vec![0]).expect("an image entry");
    let err = locate_in("sm-wrong-kind", full_rom(), vec![entry]).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::WrongPackEntryKind { id, .. } if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_malformed_table_entry_is_refused_as_an_entry_shape() {
    let mut truncated = payload();
    truncated.truncate(truncated.len() - 3);
    let entries = vec![raw_entry(PACK_ID.to_owned(), truncated)];
    let err = locate_in("sm-truncated", full_rom(), entries).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::EntryShape { id, .. } if id == PACK_ID),
        "{err}"
    );
}

#[test]
fn a_pack_entry_the_domain_does_not_cover_is_refused() {
    let mut entries = pack();
    entries.push(raw_entry("start-menu-message/extra".to_owned(), vec![0xFF]));
    let err = locate_in("sm-extra", full_rom(), entries).unwrap_err();
    assert!(
        matches!(&err, GenRomProfileError::StructMismatch { id, .. } if id == "start-menu-message/*"),
        "{err}"
    );
}
