use super::*;
use assets::pack::AssetPack;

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

#[test]
fn extractor_pushes_exactly_one_entry_and_nothing_on_failure() {
    let dir = std::env::temp_dir().join(format!("pokeemerald-rs-mfsm-{}", std::process::id()));
    for (path, text) in [(CHARMAP_PATH, CHARMAP), (SCRIPTS_PATH, SCRIPTS)] {
        let target = dir.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
    let mut writer = PackWriter::new();
    extract_mom_fresh_save_message(&dir, &mut writer).unwrap();
    assert_eq!(writer.len(), 1);

    std::fs::write(dir.join(SCRIPTS_PATH), "").unwrap();
    let mut writer = PackWriter::new();
    assert!(matches!(
        extract_mom_fresh_save_message(&dir, &mut writer),
        Err(ExtractError::MomFreshSaveMessageSource { line: 0, ref path, .. })
            if path.ends_with(SCRIPTS_PATH)
    ));
    assert_eq!(writer.len(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
fn the_message_is_extracted_from_the_real_checkout() {
    assert!(super::super::upstream_present(), "run ./init.sh first");
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-extract-test-mom-fresh-save-message-{}.pack",
        std::process::id()
    ));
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
    let _ = std::fs::remove_file(path);
}
