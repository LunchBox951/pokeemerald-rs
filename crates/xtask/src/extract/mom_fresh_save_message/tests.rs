use super::super::owned_fixture::OwnedDir;
use super::*;
use assets::pack::AssetPack;
use std::path::PathBuf;

const CHARMAP: &str = "\
' ' = 00
'$' = FF
'a' = C0
'b' = C1
'c' = C2
'\\n' = FE
'\\l' = FA
PLAYER = FD 01
KUN = FD 05
";

/// The invented label stands in for nothing upstream: only the real label key
/// is shared. The other labels hold unmappable text and must stay unread.
const SCRIPTS: &str = "\
Synthetic_Unused:
	.string \"unmapped zzz$\"

@ a comment between labels
PlayersHouse_1F_Text_IsntItNiceInHere:
	.string \"a{PLAYER}\\n\"

	@ a comment inside the label
	.string \"bc$\"

Synthetic_Junk::
	.string \"unmapped zzz$\"
";

/// The stream `CHARMAP` spells for the fixture, `EOS` included.
const EXPECTED: [u8; 6] = [0xC0, 0xFD, 0x01, 0xFE, 0xC1, 0xC2];

fn expected_stream() -> Vec<u8> {
    let mut stream = EXPECTED.to_vec();
    stream.push(0xFF);
    stream
}

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn canonical(stream: &[u8]) -> Vec<u8> {
    let key = "PlayersHouse_1F_Text_IsntItNiceInHere";
    let mut out = b"MFSM\x01\x00\x01\x00".to_vec();
    out.extend_from_slice(&u16::try_from(key.len()).unwrap().to_le_bytes());
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
    out.extend_from_slice(stream);
    out
}

fn fault(result: Located<Vec<u8>>) -> (File, Fault) {
    result.expect_err("expected a source fault")
}

#[test]
fn builds_the_record_through_the_supplied_charmap() {
    let bytes = build(CHARMAP, SCRIPTS).unwrap();
    assert_eq!(bytes, canonical(&expected_stream()));
    let message = MomFreshSaveMessage::decode(&bytes).unwrap();
    assert_eq!(message.tokens(), expected_stream());
    assert_eq!(message.encode(), bytes);
    // A different charmap moves the glyph bytes: the table is not baked in.
    let remapped = CHARMAP.replace("'a' = C0", "'a' = D0");
    let mut stream = expected_stream();
    stream[0] = 0xD0;
    assert_eq!(build(&remapped, SCRIPTS).unwrap(), canonical(&stream));
}

#[test]
fn the_output_is_deterministic_and_ignores_unrelated_labels() {
    assert_eq!(
        build(CHARMAP, SCRIPTS).unwrap(),
        build(CHARMAP, SCRIPTS).unwrap()
    );
    let (head, tail) = SCRIPTS.split_at(SCRIPTS.find("PlayersHouse_1F_Text").unwrap());
    let (message, rest) = tail.split_at(tail.find("Synthetic_Junk").unwrap());
    let reordered = format!("{rest}\n{head}\n\n{message}");
    assert_ne!(reordered, SCRIPTS);
    assert_eq!(
        build(CHARMAP, &reordered).unwrap(),
        canonical(&expected_stream())
    );
}

#[test]
fn a_missing_label_is_refused_naming_it() {
    let renamed = SCRIPTS.replace("PlayersHouse_1F_Text_IsntItNiceInHere", "Synthetic_Renamed");
    let (file, fault_) = fault(build(CHARMAP, &renamed));
    assert_eq!(file, File::Scripts);
    assert_eq!(fault_.line, 0);
    assert!(
        fault_
            .detail
            .contains("PlayersHouse_1F_Text_IsntItNiceInHere"),
        "{fault_:?}"
    );
    assert_eq!(fault(build(CHARMAP, "")).0, File::Scripts);
}

#[test]
fn a_label_defined_twice_is_refused_with_its_line() {
    let twice = format!("{SCRIPTS}PlayersHouse_1F_Text_IsntItNiceInHere:\n\t.string \"a$\"\n");
    let (file, fault_) = fault(build(CHARMAP, &twice));
    assert_eq!(file, File::Scripts);
    assert!(fault_.detail.contains("defined twice"), "{fault_:?}");
    assert_eq!(fault_.line, twice.lines().count() - 1);
}

#[test]
fn malformed_source_names_its_file_and_line() {
    let (file, fault_) = fault(build(CHARMAP, &SCRIPTS.replace("\"bc$\"", "\"b~$\"")));
    assert_eq!(file, File::Scripts);
    assert!(fault_.detail.contains("unmapped character"), "{fault_:?}");
    assert!(fault_.line > 0);

    let (file, fault_) = fault(build(CHARMAP, &SCRIPTS.replace("\"bc$\"", "\"b{NOPE}$\"")));
    assert_eq!(file, File::Scripts);
    assert!(fault_.line > 0, "{fault_:?}");

    let (file, fault_) = fault(build(
        CHARMAP,
        &SCRIPTS.replace("\t.string \"bc$\"", "\t.byte 0xFF"),
    ));
    assert_eq!(file, File::Scripts);
    assert!(fault_.detail.contains("unsupported line"), "{fault_:?}");
    assert!(fault_.line > 0);

    let (file, fault_) = fault(build(CHARMAP, &SCRIPTS.replace("\"bc$\"", "\"bc$")));
    assert_eq!(file, File::Scripts);
    assert!(fault_.detail.contains("unsupported line"), "{fault_:?}");

    assert_eq!(fault(build("'a' = 1\n", SCRIPTS)).0, File::Charmap);
}

#[test]
fn a_message_with_no_terminator_is_refused_by_the_schema() {
    let (file, fault_) = fault(build(CHARMAP, &SCRIPTS.replace("\"bc$\"", "\"bc\"")));
    assert_eq!(file, File::Scripts);
    assert!(
        fault_
            .detail
            .contains("PlayersHouse_1F_Text_IsntItNiceInHere"),
        "{fault_:?}"
    );
    assert!(fault_.detail.contains("terminator"), "{fault_:?}");
}

#[test]
fn a_message_without_the_player_placeholder_is_refused() {
    let (file, fault_) = fault(build(CHARMAP, &SCRIPTS.replace("{PLAYER}", "")));
    assert_eq!(file, File::Scripts);
    assert!(fault_.detail.contains("placeholder"), "{fault_:?}");
}

const FIXTURE_PREFIX: &str = "pokeemerald-rs-mfsm";

/// Runs the extraction assertions in a directory claimed under `base`, and
/// returns the path it claimed. The owner removes it on return (or unwind).
fn check_extractor_pushes_exactly_one_entry_and_nothing_on_failure(base: &Path) -> PathBuf {
    let dir = OwnedDir::create_in(base, FIXTURE_PREFIX).unwrap();
    for (path, text) in [(CHARMAP_PATH, CHARMAP), (SCRIPTS_PATH, SCRIPTS)] {
        let target = dir.path().join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
    let mut writer = PackWriter::new();
    extract_mom_fresh_save_message(dir.path(), &mut writer).unwrap();
    assert_eq!(writer.len(), 1);

    std::fs::write(dir.path().join(SCRIPTS_PATH), "").unwrap();
    let mut writer = PackWriter::new();
    assert!(matches!(
        extract_mom_fresh_save_message(dir.path(), &mut writer),
        Err(ExtractError::MomFreshSaveMessageSource { line: 0, ref path, .. })
            if path.ends_with(SCRIPTS_PATH)
    ));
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
    let base = OwnedDir::create("pokeemerald-rs-mfsm-base-populated").unwrap();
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
    let base = OwnedDir::create("pokeemerald-rs-mfsm-base-symlink").unwrap();
    let victim = OwnedDir::create("pokeemerald-rs-mfsm-victim").unwrap();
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
    assert!(!victim.path().join(SCRIPTS_PATH).exists());
    assert_eq!(
        std::fs::read(victim.path().join("unrelated-user-data.txt")).unwrap(),
        b"keep me"
    );
}

const PACK_PREFIX: &str = "pokeemerald-rs-extract-test-mom-fresh-save-message";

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
    let base = OwnedDir::create("pokeemerald-rs-mfsm-base-pack").unwrap();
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
    let base = OwnedDir::create("pokeemerald-rs-mfsm-base-pack-link").unwrap();
    let victim = OwnedDir::create("pokeemerald-rs-mfsm-pack-victim").unwrap();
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
fn the_message_is_extracted_from_the_real_checkout() {
    assert!(super::super::upstream_present(), "run ./init.sh first");
    let (_owner, path) = claim_pack_path(&std::env::temp_dir());
    super::super::extract_to(&path).expect("extraction should succeed against a real checkout");
    let pack = AssetPack::load(&path).unwrap();
    let message = pack.mom_fresh_save_message().unwrap();
    // Checked by shape, so no game text is committed: one `EOS`, at the end,
    // and the player placeholder kept as a token.
    let tokens = message.tokens();
    assert_eq!(
        tokens.iter().position(|&b| b == 0xFF),
        Some(tokens.len() - 1)
    );
    assert!(tokens.windows(2).any(|pair| pair == [0xFD, 0x01]));
}
