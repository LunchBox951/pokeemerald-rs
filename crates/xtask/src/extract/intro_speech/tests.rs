use super::super::owned_fixture::OwnedDir;
use super::*;
use assets::pack::AssetPack;
use std::io::Write as _;

/// An invented charmap: `a`..`h` stand for glyphs, and the control tokens carry
/// the real shape (`\p`, `\l`, `\n`, `{PLAYER}`, `{KUN}`) with invented text.
const CHARMAP: &str = "\
' ' = 00
'$' = FF
'a' = C0
'b' = C1
'c' = C2
'd' = C3
'e' = C4
'f' = C5
'g' = C6
'h' = C7
'\\n' = FE
'\\l' = FA
'\\p' = FB
PLAYER = FD 01
KUN = FD 05
";

/// Real labels with invented bodies. The unused and gender labels hold
/// unmappable text and must stay unread; the order differs from the inventory.
const SPEECH: &str = "\
gText_Birch_Pokemon::
	.string \"unmapped zzz$\"

gText_Birch_BoyOrGirl::
	.string \"unmapped zzz$\"

gText_Birch_YourePlayer::
	.string \"a{PLAYER}$\"

@ a comment between labels
gText_Birch_Welcome::
	.string \"a\\p\"
	.string \"b$\"

gText_Birch_AreYouReady::
	.string \"b\\l\"
	.string \"c$\"

gText_Birch_MainSpeech::
	.string \"c\\n\"
	.string \"d\\l\"

	.string \"e$\"

gText_Birch_AndYouAre::
	.string \"f$\"

gText_Birch_WhatsYourName::
	.string \"g$\"

gText_Birch_SoItsPlayer::
	.string \"h{PLAYER}{KUN}\\p$\"
";

/// The one C-defined message, among definitions that must stay unread.
const STRINGS: &str = "\
// don't \"confuse\" the lexer
#include \"global.h\"
extern const u8 gText_ThisIsAPokemon[];
const u8 gText_Other[] = _(\"unmapped zzz\");
/* \" ' */
const u8 gText_ThisIsAPokemon[] = _(\"d\\p\"
    \"e\");
const u8 gText_After[] = _(\"unmapped zzz\");
";

/// The streams the fixtures spell, `EOS` included, in inventory order.
fn expected() -> Vec<Vec<u8>> {
    vec![
        vec![0xC0, 0xFB, 0xC1, 0xFF],
        vec![0xC3, 0xFB, 0xC4, 0xFF],
        vec![0xC2, 0xFE, 0xC3, 0xFA, 0xC4, 0xFF],
        vec![0xC5, 0xFF],
        vec![0xC6, 0xFF],
        vec![0xC7, 0xFD, 0x01, 0xFD, 0x05, 0xFB, 0xFF],
        vec![0xC0, 0xFD, 0x01, 0xFF],
        vec![0xC1, 0xFA, 0xC2, 0xFF],
    ]
}

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn canonical(streams: &[Vec<u8>]) -> Vec<u8> {
    let keys = [
        "gText_Birch_Welcome",
        "gText_ThisIsAPokemon",
        "gText_Birch_MainSpeech",
        "gText_Birch_AndYouAre",
        "gText_Birch_WhatsYourName",
        "gText_Birch_SoItsPlayer",
        "gText_Birch_YourePlayer",
        "gText_Birch_AreYouReady",
    ];
    let mut out = b"INSP\x01\x00".to_vec();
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

fn speech_fault(speech: &str) -> (File, Fault) {
    fault(build(CHARMAP, speech, STRINGS))
}

fn strings_fault(strings: &str) -> (File, Fault) {
    fault(build(CHARMAP, SPEECH, strings))
}

#[test]
fn builds_exactly_the_eight_streams_preserving_tokens() {
    assert_eq!(
        build(CHARMAP, SPEECH, STRINGS).unwrap(),
        canonical(&expected())
    );
}

#[test]
fn the_output_does_not_depend_on_definition_order() {
    let (first, second) = SPEECH.split_at(SPEECH.find("gText_Birch_AreYouReady").unwrap());
    let flipped = format!("{second}{first}");
    assert_ne!(flipped, SPEECH);
    assert_eq!(
        build(CHARMAP, &flipped, STRINGS).unwrap(),
        canonical(&expected())
    );
    let moved = format!(
        "{}{}",
        STRINGS.replace("const u8 gText_After[] = _(\"unmapped zzz\");\n", ""),
        "const u8 gText_After[] = _(\"unmapped zzz\");\n"
    );
    assert_eq!(
        build(CHARMAP, SPEECH, &moved).unwrap(),
        canonical(&expected())
    );
}

#[test]
fn adjacent_c_literals_build_the_same_payload_as_one() {
    let joined = STRINGS.replace("_(\"d\\p\"\n    \"e\")", "_(\"d\\pe\")");
    assert_ne!(joined, STRINGS);
    assert_eq!(
        build(CHARMAP, SPEECH, &joined).unwrap(),
        canonical(&expected())
    );
}

#[test]
fn the_decoded_table_answers_by_label_and_keeps_the_placeholder_a_token() {
    let bytes = build(CHARMAP, SPEECH, STRINGS).unwrap();
    let table = IntroSpeechTable::decode(&bytes).unwrap();
    for (label, stream) in INTRO_SPEECH_LABELS.iter().zip(expected()) {
        assert_eq!(table.speech(label), Some(stream.as_slice()), "{label}");
    }
    assert_eq!(table.speech("gText_Birch_Pokemon"), None);
    assert_eq!(table.speech("gText_Birch_BoyOrGirl"), None);
}

#[test]
fn a_missing_or_renamed_assembly_label_is_refused_naming_it() {
    for label in INTRO_SPEECH_LABELS.into_iter().filter(|l| *l != C_LABEL) {
        let renamed = SPEECH.replace(&format!("{label}::"), &format!("{label}_Renamed::"));
        assert_ne!(renamed, SPEECH, "{label}");
        let (file, fault_) = speech_fault(&renamed);
        assert_eq!(file, File::Speech, "{label}");
        assert_eq!(fault_.line, 0, "{label}");
        assert!(fault_.detail.contains(label), "{fault_:?}");
        assert!(fault_.detail.contains("not defined"), "{fault_:?}");
    }
}

#[test]
fn an_assembly_label_defined_twice_is_refused_with_its_line() {
    let twice = format!("{SPEECH}gText_Birch_AndYouAre::\n\t.string \"a$\"\n");
    let (file, fault_) = speech_fault(&twice);
    assert_eq!(file, File::Speech);
    assert!(fault_.detail.contains("defined twice"), "{fault_:?}");
    assert_eq!(fault_.line, twice.lines().count() - 1);
}

#[test]
fn a_missing_or_duplicate_c_definition_is_refused() {
    let (file, fault_) = strings_fault(&STRINGS.replace("gText_ThisIsAPokemon[] =", "gText_Z[] ="));
    assert_eq!(file, File::Strings);
    assert_eq!(fault_.line, 0);
    assert!(fault_.detail.contains(C_LABEL), "{fault_:?}");

    // A forward declaration alone is no definition.
    let (file, fault_) = strings_fault("extern const u8 gText_ThisIsAPokemon[];\n");
    assert_eq!(file, File::Strings);
    assert!(fault_.detail.contains(C_LABEL), "{fault_:?}");

    let twice = format!("{STRINGS}const u8 gText_ThisIsAPokemon[] = _(\"a\");\n");
    let (file, fault_) = strings_fault(&twice);
    assert_eq!(file, File::Strings);
    assert!(fault_.detail.contains("defined twice"), "{fault_:?}");
    assert_eq!(fault_.line, twice.lines().count());
}

#[test]
fn malformed_assembly_names_its_file_and_line() {
    let (file, fault_) = speech_fault(&SPEECH.replace("\"f$\"", "\"~$\""));
    assert_eq!(file, File::Speech);
    assert!(fault_.detail.contains("unmapped character"), "{fault_:?}");
    assert!(fault_.line > 0);

    let (file, fault_) = speech_fault(&SPEECH.replace("\"f$\"", "\"f{NOPE}$\""));
    assert_eq!(file, File::Speech);
    assert!(fault_.line > 0, "{fault_:?}");

    let (file, fault_) = speech_fault(&SPEECH.replace("\t.string \"f$\"", "\t.byte 0xFF"));
    assert_eq!(file, File::Speech);
    assert!(fault_.detail.contains("unsupported line"), "{fault_:?}");
    assert!(fault_.line > 0);

    let (file, fault_) = speech_fault(&SPEECH.replace("\"f$\"", "\"f$"));
    assert_eq!(file, File::Speech);
    assert!(fault_.detail.contains("unsupported line"), "{fault_:?}");
}

#[test]
fn malformed_c_names_its_file_and_line() {
    let (file, fault_) = strings_fault(&STRINGS.replace("\"d\\p\"", "\"~\""));
    assert_eq!(file, File::Strings);
    assert!(fault_.detail.contains("unmapped character"), "{fault_:?}");
    assert!(fault_.line > 0);

    let (file, fault_) = strings_fault(&STRINGS.replace("\"e\")", "\"e\""));
    assert_eq!(file, File::Strings);
    assert!(fault_.line > 0, "{fault_:?}");

    let (file, fault_) = strings_fault(&STRINGS.replace("\"e\")", "42)"));
    assert_eq!(file, File::Strings);
    assert!(fault_.detail.contains("unexpected token"), "{fault_:?}");
}

#[test]
fn a_malformed_charmap_names_the_charmap() {
    assert_eq!(fault(build("'a' = 1\n", SPEECH, STRINGS)).0, File::Charmap);
}

/// The text under `label` up to the line of the next label.
fn body_of(label: &str) -> &'static str {
    let marker = format!("{label}::\n");
    let rest = &SPEECH[SPEECH.find(&marker).unwrap() + marker.len()..];
    let end = rest.find("::\n").map_or(rest.len(), |at| {
        rest[..at].rfind('\n').map_or(0, |newline| newline + 1)
    });
    &rest[..end]
}

#[test]
fn an_unterminated_or_empty_message_is_refused_by_the_schema_naming_its_file() {
    for label in INTRO_SPEECH_LABELS.into_iter().filter(|l| *l != C_LABEL) {
        let body = body_of(label);
        let open = SPEECH.replace(body, &body.replace('$', ""));
        assert_ne!(open, SPEECH, "{label}");
        let (file, fault_) = speech_fault(&open);
        assert_eq!(file, File::Speech, "{label}");
        assert!(fault_.detail.contains(label), "{fault_:?}");
        assert!(fault_.detail.contains("terminator"), "{fault_:?}");

        let empty = SPEECH.replace(body, "");
        let (file, fault_) = speech_fault(&empty);
        assert_eq!(file, File::Speech, "{label}");
        assert!(fault_.detail.contains(label), "{fault_:?}");
    }
}

#[test]
fn an_early_terminator_in_the_c_message_is_refused_not_normalised() {
    // The `$` maps to `EOS`, and the `_()` terminator follows it.
    let (file, fault_) = strings_fault(&STRINGS.replace("\"e\")", "\"e$\")"));
    assert_eq!(file, File::Strings);
    assert!(fault_.detail.contains(C_LABEL), "{fault_:?}");
    assert!(
        fault_.detail.contains("follow the terminator"),
        "{fault_:?}"
    );
}

#[test]
fn a_name_message_without_the_player_placeholder_is_refused() {
    for label in ["gText_Birch_SoItsPlayer", "gText_Birch_YourePlayer"] {
        let body = body_of(label);
        // A baked-in name in its place is plain glyphs, which is refused.
        let (file, fault_) = speech_fault(&SPEECH.replace(body, &body.replace("{PLAYER}", "abc")));
        assert_eq!(file, File::Speech, "{label}");
        assert!(fault_.detail.contains(label), "{fault_:?}");
        assert!(fault_.detail.contains("placeholder"), "{fault_:?}");
    }
}

fn write_fixture(dir: &OwnedDir, files: &[(&str, &str)]) {
    for (path, text) in files {
        let target = dir.path().join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
}

#[test]
fn extractor_pushes_exactly_one_entry_and_nothing_on_failure() {
    let dir = OwnedDir::create("pokeemerald-rs-intro-speech").unwrap();
    let files = [
        (CHARMAP_PATH, CHARMAP),
        (SPEECH_PATH, SPEECH),
        (STRINGS_PATH, STRINGS),
    ];
    write_fixture(&dir, &files);
    let mut writer = PackWriter::new();
    extract_intro_speech(dir.path(), &mut writer).unwrap();
    assert_eq!(writer.len(), 1);

    // A source fault names the file it is in and queues nothing.
    for (path, broken) in [
        (SPEECH_PATH, ""),
        (STRINGS_PATH, "const u8 gText_X[] = _(\"a\");\n"),
        (CHARMAP_PATH, "'a' = 1\n"),
    ] {
        write_fixture(&dir, &files);
        write_fixture(&dir, &[(path, broken)]);
        let mut writer = PackWriter::new();
        let result = extract_intro_speech(dir.path(), &mut writer);
        assert!(
            matches!(
                result,
                Err(ExtractError::IntroSpeechSource { path: ref p, .. }) if p.ends_with(path)
            ),
            "{path}: {result:?}"
        );
        assert_eq!(writer.len(), 0, "{path}");
    }

    // A missing input is a read failure, not a silent skip.
    for (path, _) in files {
        write_fixture(&dir, &files);
        std::fs::remove_file(dir.path().join(path)).unwrap();
        let mut writer = PackWriter::new();
        assert!(
            matches!(
                extract_intro_speech(dir.path(), &mut writer),
                Err(ExtractError::ReadFailed(ref p, _)) if p.ends_with(path)
            ),
            "{path}"
        );
        assert_eq!(writer.len(), 0, "{path}");
    }
}

#[test]
fn the_source_error_names_the_file_and_line() {
    let error = ExtractError::IntroSpeechSource {
        path: "pokeemerald/data/text/birch_speech.inc".into(),
        line: 7,
        detail: "synthetic".to_owned(),
    };
    let text = error.to_string();
    assert!(text.contains("birch_speech.inc"), "{text}");
    assert!(text.contains("line 7"), "{text}");
    assert!(text.contains("synthetic"), "{text}");
}

#[test]
#[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
fn intro_speeches_are_extracted_from_the_real_checkout() {
    assert!(super::super::upstream_present(), "run ./init.sh first");
    // Publishing replaces any regular file at its destination, so the pack
    // goes inside a directory this test claimed.
    let dir = OwnedDir::create("pokeemerald-rs-extract-test-intro-speech").unwrap();
    let path = dir.path().join("intro-speech.pack");
    super::super::extract_to(&path).expect("extraction should succeed against a real checkout");
    let pack = AssetPack::load(&path).unwrap();
    let table = pack.intro_speeches().unwrap();
    // Checked by shape, so no game text is committed: the table validated every
    // stream as one terminated token string, and the name messages keep the
    // player placeholder as a token.
    assert_eq!(INTRO_SPEECH_COUNT, 8);
    for label in INTRO_SPEECH_LABELS {
        let speech = table.speech(label).unwrap();
        assert!(speech.len() > 1, "{label}");
        assert_eq!(speech.last(), Some(&0xFF), "{label}");
    }
}

#[test]
#[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
fn the_checkout_test_leaves_a_preexisting_file_at_its_temp_name_intact() {
    // A predictable name the checkout test does not own.
    let occupied = std::env::temp_dir().join(format!(
        "pokeemerald-rs-extract-test-intro-speech-{}.pack",
        std::process::id()
    ));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&occupied)
        .unwrap()
        .write_all(b"keep me")
        .unwrap();

    intro_speeches_are_extracted_from_the_real_checkout();

    let survived = std::fs::read(&occupied).ok();
    let _ = std::fs::remove_file(&occupied);
    assert_eq!(survived.as_deref(), Some(&b"keep me"[..]));
}

#[test]
fn conditional_directives_around_the_c_definition_are_refused() {
    let def = "const u8 gText_ThisIsAPokemon[] = _(\"d\\p\"\n    \"e\");\n";
    let alternative = "const u8 gText_ThisIsAPokemon[] = _(\"unmapped zzz\");\n";
    for wrapped in [
        format!("#if 0\n{def}#endif\n"),
        format!("#ifndef X\n{def}#else\n{alternative}#endif\n"),
        format!("%:if 0\n{def}%:endif\n"),
    ] {
        let strings = STRINGS.replace(def, &wrapped);
        assert_ne!(strings, STRINGS);
        let message = fault(build(CHARMAP, SPEECH, &strings)).1.detail;
        assert!(message.contains("conditional directive"), "{message}");
    }
}
