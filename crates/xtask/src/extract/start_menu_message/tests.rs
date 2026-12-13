use super::super::owned_fixture::OwnedDir;
use super::*;
use assets::pack::AssetPack;
use std::path::PathBuf;

/// Invented glyph bytes; only the control tokens follow the real structure.
const CHARMAP: &str = "\
' ' = 00
'a' = C0
'b' = C1
'c' = C2
'd' = C3
'e' = C4
'f' = C5
'g' = C6
'h' = C7
'i' = C8
'…' = B0
'$' = FF
'\\n' = FE
'\\l' = FA
'\\p' = FB
PLAYER = FD 01
PAUSE_UNTIL_PRESS = FC 09
";

/// Every label of the inventory in invented text, in a shuffled file order.
/// The power-off copy, the `_Chat` copy and the neighbouring definitions hold
/// unmappable text and must stay unread.
const SAVE: &str = "\
	.align 2
Synthetic_Neighbour::
	.string \"unmapped zzz$\"

gText_ConfirmSave::
	.string \"ab$\"

@ a comment between labels
gText_AlreadySavedFile::
	.string \"ac\\n\"
	.string \"ad$\"

gText_SavingDontTurnOff::
	.string \"a…\\n\"
	.string \"b$\"

gText_PlayerSavedGame::
	.string \"{PLAYER}a$\"

gText_DifferentSaveFile::
	.string \"ae\\p\"
	.string \"af\\n\"
	.string \"ag\\l\"
	.string \"ah$\"

gText_SaveError::
	.string \"b\\pc$\"

gText_SavingDontTurnOffPower::
	.string \"unmapped zzz$\"
";

const STRINGS: &str = "\
// don't \"confuse\" the lexer
#include \"global.h\"
extern const u8 gText_SendMailToPC[];
const u8 gText_SendMailToPC_Chat[] = _(\"unmapped zzz\");
const u8 gText_SendMailToPC[] = _(\"ca\\nb\");
const u8 gText_MailSentToPC[] = _(\"d{PAUSE_UNTIL_PRESS}\");
const u8 gText_PCMailboxFull[] = _(\"e{PAUSE_UNTIL_PRESS}\");
const u8 gText_MailMessageWillBeLost[] = _(\"fa\");
/* \" ' */
const u8 gText_RemoveMailBeforeItem[] = _(\"unmapped zzz\");
const u8 gText_MailTakenFromPkmn[] = _(\"g{PAUSE_UNTIL_PRESS}\");
const u8 gText_BagFullCouldNotRemoveItem[] = _(\"h\\ni{PAUSE_UNTIL_PRESS}\");
";

/// The streams `CHARMAP` spells for the fixtures, `EOS` included, in
/// canonical (symbol) order, as `StartMenuMessage::ALL` lists them.
fn expected() -> Vec<Vec<u8>> {
    vec![
        vec![0xC0, 0xC2, 0xFE, 0xC0, 0xC3, 0xFF],
        vec![0xC7, 0xFE, 0xC8, 0xFC, 0x09, 0xFF],
        vec![0xC0, 0xC1, 0xFF],
        vec![
            0xC0, 0xC4, 0xFB, 0xC0, 0xC5, 0xFE, 0xC0, 0xC6, 0xFA, 0xC0, 0xC7, 0xFF,
        ],
        vec![0xC5, 0xC0, 0xFF],
        vec![0xC3, 0xFC, 0x09, 0xFF],
        vec![0xC6, 0xFC, 0x09, 0xFF],
        vec![0xC4, 0xFC, 0x09, 0xFF],
        vec![0xFD, 0x01, 0xC0, 0xFF],
        vec![0xC1, 0xFB, 0xC2, 0xFF],
        vec![0xC0, 0xB0, 0xFE, 0xC1, 0xFF],
        vec![0xC2, 0xC0, 0xFE, 0xC1, 0xFF],
    ]
}

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn canonical(streams: &[Vec<u8>]) -> Vec<u8> {
    let keys = [
        "gText_AlreadySavedFile",
        "gText_BagFullCouldNotRemoveItem",
        "gText_ConfirmSave",
        "gText_DifferentSaveFile",
        "gText_MailMessageWillBeLost",
        "gText_MailSentToPC",
        "gText_MailTakenFromPkmn",
        "gText_PCMailboxFull",
        "gText_PlayerSavedGame",
        "gText_SaveError",
        "gText_SavingDontTurnOff",
        "gText_SendMailToPC",
    ];
    let mut out = b"SMMT\x01\x00".to_vec();
    out.extend_from_slice(&u16::try_from(streams.len()).unwrap().to_le_bytes());
    for (key, stream) in keys.iter().zip(streams) {
        out.extend_from_slice(&u16::try_from(key.len()).unwrap().to_le_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
        out.extend_from_slice(stream);
    }
    out
}

fn fault(result: Located<Vec<u8>>) -> (File, Fault) {
    result.expect_err("expected a source fault")
}

#[test]
fn the_two_sources_partition_the_inventory() {
    assert_eq!(SAVE_MESSAGES.len(), 6);
    let mut symbols: Vec<&str> = SAVE_MESSAGES.iter().map(|m| m.symbol()).collect();
    symbols.sort_unstable();
    symbols.dedup();
    assert_eq!(symbols.len(), 6);
    let from_strings = StartMenuMessage::ALL
        .into_iter()
        .filter(|m| !SAVE_MESSAGES.contains(m))
        .count();
    assert_eq!(from_strings, 6);
}

#[test]
fn builds_every_message_from_its_own_source() {
    assert_eq!(
        build(CHARMAP, SAVE, STRINGS).unwrap(),
        canonical(&expected())
    );
}

#[test]
fn the_output_does_not_depend_on_definition_order() {
    let (head, tail) = SAVE.split_at(SAVE.find("gText_SaveError").unwrap());
    let (error, power) = tail.split_at(tail.find("gText_SavingDontTurnOffPower").unwrap());
    let (neighbour, rest) = head.split_at(head.find("gText_ConfirmSave").unwrap());
    let save = format!("{rest}{power}{neighbour}{error}");
    assert_ne!(save, SAVE);
    let mut lines: Vec<&str> = STRINGS.lines().collect();
    lines.reverse();
    let strings = lines.join("\n");
    assert_eq!(
        build(CHARMAP, &save, &strings).unwrap(),
        canonical(&expected())
    );
}

#[test]
fn a_save_label_with_no_definition_is_refused_naming_the_label() {
    for message in SAVE_MESSAGES {
        let symbol = message.symbol();
        let renamed = SAVE.replace(&format!("{symbol}::"), &format!("{symbol}_Renamed::"));
        let (file, fault_) = fault(build(CHARMAP, &renamed, STRINGS));
        assert_eq!(file, File::Save);
        assert_eq!(fault_.line, 0);
        assert!(fault_.detail.contains(symbol), "{fault_:?}");
        assert!(fault_.detail.contains("not defined"), "{fault_:?}");
    }
}

#[test]
fn a_c_definition_with_no_definition_is_refused_naming_the_symbol() {
    for message in StartMenuMessage::ALL {
        if SAVE_MESSAGES.contains(&message) {
            continue;
        }
        let symbol = message.symbol();
        let renamed = STRINGS.replace(
            &format!("{symbol}[] = _("),
            &format!("{symbol}_Renamed[] = _("),
        );
        assert_ne!(renamed, STRINGS, "{symbol}");
        let (file, fault_) = fault(build(CHARMAP, SAVE, &renamed));
        assert_eq!(file, File::Strings);
        assert!(fault_.detail.contains(symbol), "{fault_:?}");
        assert!(fault_.detail.contains("no definition"), "{fault_:?}");
    }
}

#[test]
fn a_duplicate_definition_is_refused_with_its_line() {
    let twice = format!("{SAVE}gText_SaveError::\n\t.string \"a$\"\n");
    let (file, fault_) = fault(build(CHARMAP, &twice, STRINGS));
    assert_eq!(file, File::Save);
    assert!(fault_.detail.contains("defined twice"), "{fault_:?}");
    assert_eq!(fault_.line, twice.lines().count() - 1);

    let twice = format!("{STRINGS}const u8 gText_PCMailboxFull[] = _(\"a\");\n");
    let (file, fault_) = fault(build(CHARMAP, SAVE, &twice));
    assert_eq!(file, File::Strings);
    assert!(fault_.detail.contains("defined twice"), "{fault_:?}");
    assert_eq!(fault_.line, twice.lines().count());
}

#[test]
fn text_faults_name_their_file_and_line() {
    let (file, fault_) = fault(build(CHARMAP, &SAVE.replace("\"ab$\"", "\"~$\""), STRINGS));
    assert_eq!(file, File::Save);
    assert!(fault_.detail.contains("unmapped character"), "{fault_:?}");
    assert!(fault_.line > 0);

    let (file, fault_) = fault(build(
        CHARMAP,
        &SAVE.replace("\t.string \"ab$\"", "\t.byte 0xFF"),
        STRINGS,
    ));
    assert_eq!(file, File::Save);
    assert!(fault_.detail.contains("unsupported line"), "{fault_:?}");

    let (file, fault_) = fault(build(CHARMAP, SAVE, &STRINGS.replace("\"fa\"", "\"f~\"")));
    assert_eq!(file, File::Strings);
    assert!(fault_.detail.contains("unmapped character"), "{fault_:?}");
    assert!(fault_.line > 0);

    let (file, fault_) = fault(build(
        CHARMAP,
        SAVE,
        &STRINGS.replace("_(\"fa\")", "_(\"fa\""),
    ));
    assert_eq!(file, File::Strings);
    assert!(fault_.line > 0, "{fault_:?}");

    assert_eq!(fault(build("'a' = 1\n", SAVE, STRINGS)).0, File::Charmap);
}

#[test]
fn a_save_text_with_no_or_an_early_terminator_is_refused_by_the_schema() {
    let (file, fault_) = fault(build(CHARMAP, &SAVE.replace("\"ab$\"", "\"ab\""), STRINGS));
    assert_eq!(file, File::Save);
    assert!(fault_.detail.contains("gText_ConfirmSave"), "{fault_:?}");

    let (file, fault_) = fault(build(
        CHARMAP,
        &SAVE.replace("\"ab$\"", "\"a$b$\""),
        STRINGS,
    ));
    assert_eq!(file, File::Save);
    assert!(fault_.detail.contains("gText_ConfirmSave"), "{fault_:?}");
}

#[test]
fn the_player_message_must_keep_its_placeholder() {
    let (file, fault_) = fault(build(CHARMAP, &SAVE.replace("{PLAYER}a$", "a$"), STRINGS));
    assert_eq!(file, File::Save);
    assert!(
        fault_.detail.contains("gText_PlayerSavedGame"),
        "{fault_:?}"
    );
    assert!(fault_.detail.contains("placeholder"), "{fault_:?}");
}

const FIXTURE_PREFIX: &str = "pokeemerald-rs-smm";

/// Runs the extraction assertions in a directory claimed under `base`, and
/// returns the path it claimed. The owner removes it on return (or unwind).
fn check_extractor_pushes_exactly_one_entry_and_nothing_on_failure(base: &Path) -> PathBuf {
    let dir = OwnedDir::create_in(base, FIXTURE_PREFIX).unwrap();
    for (path, text) in [
        (CHARMAP_PATH, CHARMAP),
        (SAVE_PATH, SAVE),
        (STRINGS_PATH, STRINGS),
    ] {
        let target = dir.path().join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
    let mut writer = PackWriter::new();
    extract_start_menu_message(dir.path(), &mut writer).unwrap();
    assert_eq!(writer.len(), 1);

    std::fs::write(dir.path().join(SAVE_PATH), "").unwrap();
    let mut writer = PackWriter::new();
    assert!(matches!(
        extract_start_menu_message(dir.path(), &mut writer),
        Err(ExtractError::StartMenuMessageSource { line: 0, ref path, .. })
            if path.ends_with(SAVE_PATH)
    ));
    assert_eq!(writer.len(), 0);

    std::fs::remove_file(dir.path().join(STRINGS_PATH)).unwrap();
    let mut writer = PackWriter::new();
    assert!(extract_start_menu_message(dir.path(), &mut writer).is_err());
    assert_eq!(writer.len(), 0);
    dir.path().to_path_buf()
}

#[test]
fn extractor_pushes_exactly_one_entry_and_nothing_on_failure() {
    let claimed =
        check_extractor_pushes_exactly_one_entry_and_nothing_on_failure(&std::env::temp_dir());
    assert!(!claimed.exists(), "the fixture was not cleaned up");
}

/// The name `OwnedDir` tries on attempt `attempt` under `base`.
fn fixture_name(base: &Path, attempt: u64) -> PathBuf {
    base.join(format!("{FIXTURE_PREFIX}-{}-{attempt}", std::process::id()))
}

/// Each regression runs the fixture under its own private base, so none of
/// them can race another test or touch the shared temp directory's names.
#[test]
fn the_fixture_leaves_a_preexisting_directory_intact() {
    let base = OwnedDir::create("pokeemerald-rs-smm-base-populated").unwrap();
    let occupied = fixture_name(base.path(), 0);
    std::fs::create_dir(&occupied).unwrap();
    std::fs::write(occupied.join("unrelated-user-data.txt"), "keep me").unwrap();
    std::fs::create_dir_all(occupied.join(CHARMAP_PATH).parent().unwrap()).unwrap();
    std::fs::write(occupied.join(CHARMAP_PATH), "keep me too").unwrap();

    let claimed = check_extractor_pushes_exactly_one_entry_and_nothing_on_failure(base.path());

    assert_eq!(
        claimed,
        fixture_name(base.path(), 1),
        "the occupied name was reused"
    );
    assert!(!claimed.exists(), "the fixture was not cleaned up");
    assert_eq!(
        std::fs::read(occupied.join("unrelated-user-data.txt")).unwrap(),
        b"keep me"
    );
    assert_eq!(
        std::fs::read(occupied.join(CHARMAP_PATH)).unwrap(),
        b"keep me too"
    );
}

#[cfg(unix)]
#[test]
fn the_fixture_never_writes_through_or_removes_a_planted_symlink_target() {
    let base = OwnedDir::create("pokeemerald-rs-smm-base-symlink").unwrap();
    let victim = OwnedDir::create("pokeemerald-rs-smm-victim").unwrap();
    let victim_charmap = victim.path().join(CHARMAP_PATH);
    std::fs::create_dir_all(victim_charmap.parent().unwrap()).unwrap();
    std::fs::write(&victim_charmap, "keep me").unwrap();
    std::fs::write(victim.path().join("unrelated-user-data.txt"), "keep me").unwrap();
    let link = fixture_name(base.path(), 0);
    std::os::unix::fs::symlink(victim.path(), &link).unwrap();

    let claimed = check_extractor_pushes_exactly_one_entry_and_nothing_on_failure(base.path());

    assert_eq!(
        claimed,
        fixture_name(base.path(), 1),
        "the symlink name was reused"
    );
    assert!(!claimed.exists(), "the fixture was not cleaned up");
    assert!(link.is_symlink(), "the planted symlink was removed");
    assert_eq!(std::fs::read(&victim_charmap).unwrap(), b"keep me");
    assert!(!victim.path().join(SAVE_PATH).exists());
    assert_eq!(
        std::fs::read(victim.path().join("unrelated-user-data.txt")).unwrap(),
        b"keep me"
    );
}

const PACK_PREFIX: &str = "pokeemerald-rs-extract-test-start-menu-message";

/// Claims a private directory under `base` and names the pack file inside it.
/// The owner removes the directory, and so the pack, when it is dropped.
fn claim_pack_path(base: &Path) -> (OwnedDir, PathBuf) {
    let owner = OwnedDir::create_in(base, PACK_PREFIX).unwrap();
    let path = owner.path().join("assets.pack");
    (owner, path)
}

/// A PID-only pack path directly under `base`, a name the claim must never
/// publish to or remove.
fn pid_only_pack_path(base: &Path) -> PathBuf {
    base.join(format!("{PACK_PREFIX}-{}.pack", std::process::id()))
}

#[test]
fn the_checkout_pack_is_published_beneath_a_claimed_directory() {
    let base = OwnedDir::create("pokeemerald-rs-smm-base-pack").unwrap();
    let pid_only = pid_only_pack_path(base.path());
    std::fs::write(&pid_only, "keep me").unwrap();
    let occupied = base
        .path()
        .join(format!("{PACK_PREFIX}-{}-0", std::process::id()));
    std::fs::create_dir(&occupied).unwrap();
    std::fs::write(occupied.join("assets.pack"), "keep me too").unwrap();

    let (owner, path) = claim_pack_path(base.path());
    super::super::publish::write_pack_atomically(&path, b"published").unwrap();

    assert!(path.starts_with(owner.path()));
    assert_ne!(owner.path(), occupied, "the occupied name was reused");
    assert_eq!(std::fs::read(&path).unwrap(), b"published");
    drop(owner);
    assert!(!path.exists(), "the pack outlived its owner");
    assert_eq!(std::fs::read(&pid_only).unwrap(), b"keep me");
    assert_eq!(
        std::fs::read(occupied.join("assets.pack")).unwrap(),
        b"keep me too"
    );
}

#[cfg(unix)]
#[test]
fn the_checkout_pack_is_never_published_through_a_planted_symlink() {
    let base = OwnedDir::create("pokeemerald-rs-smm-base-pack-link").unwrap();
    let victim = OwnedDir::create("pokeemerald-rs-smm-pack-victim").unwrap();
    std::fs::write(victim.path().join("assets.pack"), "keep me").unwrap();
    let link = base
        .path()
        .join(format!("{PACK_PREFIX}-{}-0", std::process::id()));
    std::os::unix::fs::symlink(victim.path(), &link).unwrap();

    let (owner, path) = claim_pack_path(base.path());
    super::super::publish::write_pack_atomically(&path, b"published").unwrap();
    drop(owner);

    assert!(link.is_symlink(), "the planted symlink was removed");
    assert_eq!(
        std::fs::read(victim.path().join("assets.pack")).unwrap(),
        b"keep me"
    );
}

#[test]
#[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
fn start_menu_messages_are_extracted_from_the_real_checkout() {
    assert!(super::super::upstream_present(), "run ./init.sh first");
    let (_owner, path) = claim_pack_path(&std::env::temp_dir());
    super::super::extract_to(&path).expect("extraction should succeed against a real checkout");
    let pack = AssetPack::load(&path).unwrap();
    let table = pack.start_menu_messages().unwrap();
    // Checked by shape, so no game text is committed: non-empty, one `EOS`, at
    // the end, and the placeholder where the message names the player.
    for message in StartMenuMessage::ALL {
        let tokens = table.tokens(message);
        assert!(tokens.len() > 1, "{}", message.symbol());
        assert_eq!(
            tokens.iter().position(|&b| b == 0xFF),
            Some(tokens.len() - 1),
            "{}",
            message.symbol()
        );
    }
    assert!(table
        .tokens(StartMenuMessage::PlayerSavedGame)
        .starts_with(&[0xFD, 0x01]));
    assert_ne!(
        table.tokens(StartMenuMessage::SavingDontTurnOff),
        table.tokens(StartMenuMessage::ConfirmSave)
    );
}
