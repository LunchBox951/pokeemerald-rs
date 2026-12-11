use super::*;
use assets::pack::AssetPack;

const CHARMAP: &str = "\
' ' = 00
'a' = D5
'd' = D8
'e' = D9
'f' = DA
'i' = DD
'n' = E2
't' = E8
'.' = AD
'…' = B0
'!' = AB
'\\l' = FA
'\\p' = FB
'\\n' = FE
STR_VAR_1 = FD 02
PLAYER = FD 01
";

const FAINTED: [u8; 14] = [
    0xFD, 0x02, 0x00, 0xDA, 0xD5, 0xDD, 0xE2, 0xE8, 0xD9, 0xD8, 0xB0, 0xFB, 0xFE, 0xFF,
];

const STRINGS: &str = "\
// don't \"confuse\" the lexer
#include \"global.h\"
extern const u8 gText_PkmnFainted_FldPsn[];
const u8 gText_Other[] = _(\"unmapped zzz\");
/* \" ' */
const u8 gText_PkmnFainted_FldPsn[] = _(\"{STR_VAR_1} fainted…\\p\\n\");
const u8 gText_After[] = _(\"a!\");
";

fn canonical(stream: &[u8]) -> Vec<u8> {
    let mut out = b"FMSG\x01\x00\x01\x00\x00\x00".to_vec();
    out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
    out.extend_from_slice(stream);
    out
}

fn detail(result: Located<Vec<u8>>) -> String {
    result.expect_err("expected a source fault").1.detail
}

#[test]
fn builds_exactly_the_upstream_stream_preserving_tokens() {
    assert_eq!(build(CHARMAP, STRINGS).unwrap(), canonical(&FAINTED));
}

#[test]
fn adjacent_literals_build_the_same_payload() {
    let split = STRINGS.replace(
        "_(\"{STR_VAR_1} fainted…\\p\\n\")",
        "_(\"{STR_VAR_1} \" \"fainted…\"\n    \"\\p\\n\")",
    );
    assert_eq!(build(CHARMAP, &split).unwrap(), canonical(&FAINTED));
}

#[test]
fn ellipsis_is_one_glyph_not_three_periods() {
    let periods = STRINGS.replace('…', "...");
    assert_ne!(build(CHARMAP, &periods).unwrap(), canonical(&FAINTED));
}

#[test]
fn refuses_missing_duplicate_and_unmappable_definitions() {
    let missing = STRINGS.replace("gText_PkmnFainted_FldPsn[] = _", "gText_Renamed[] = _");
    assert!(detail(build(CHARMAP, &missing)).contains("has no definition"));

    let twice = format!("{STRINGS}const u8 gText_PkmnFainted_FldPsn[] = _(\"a\");\n");
    assert!(detail(build(CHARMAP, &twice)).contains("defined twice"));

    let unmapped = STRINGS.replace("fainted", "fa~nted");
    assert!(detail(build(CHARMAP, &unmapped)).contains("unmapped character"));

    let unknown = STRINGS.replace("{STR_VAR_1}", "{NOPE}");
    assert!(detail(build(CHARMAP, &unknown)).contains("unknown charmap constant"));

    let escape = STRINGS.replace("\\p\\n", "\\q");
    assert!(detail(build(CHARMAP, &escape)).contains("unknown escape"));

    assert!(build("'a' = 1\n", STRINGS).is_err());
    assert!(build(CHARMAP, "const u8 x[] = _(\"open").is_err());
}

#[test]
fn a_spliced_line_comment_hides_a_definition_from_the_build() {
    let hidden = STRINGS.replace(
        "const u8 gText_PkmnFainted_FldPsn[] = _",
        "// disabled \\\nconst u8 gText_PkmnFainted_FldPsn[] = _",
    );
    assert!(detail(build(CHARMAP, &hidden)).contains("has no definition"));
}

const FAINTED_DEF: &str = "const u8 gText_PkmnFainted_FldPsn[] = _";

#[test]
fn a_spliced_comment_opener_hides_the_mandatory_definition_from_the_build() {
    for opener in [
        "/\\\n* ",
        "/\\\r\n* ",
        "/\\ \n* ",
        "/\\\n\\\r\n* ",
        "/\\\n/ ",
        "/\\\r\n/ ",
        "/\\ \n/ ",
        "/\\\n\\\r\n/ ",
    ] {
        let tail = if opener.ends_with("* ") { " */" } else { "" };
        let hidden = STRINGS.replace(
            "const u8 gText_PkmnFainted_FldPsn[] = _(\"{STR_VAR_1} fainted…\\p\\n\");",
            &format!(
                "{opener}const u8 gText_PkmnFainted_FldPsn[] = _(\"{{STR_VAR_1}} fainted…\\p\\n\");{tail}"
            ),
        );
        assert_ne!(hidden, STRINGS, "{opener:?}");
        let detail = detail(build(CHARMAP, &hidden));
        assert!(detail.contains("has no definition"), "{opener:?}: {detail}");
    }
}

#[test]
fn a_definition_commented_out_behind_a_spliced_opener_is_not_defined_twice() {
    // Without the splice handling the commented-out copy would be a second,
    // live definition and the build would refuse the name as defined twice.
    for opener in ["/\\\n* ", "/\\\r\n* ", "/\\\n/ ", "/\\\r\n/ "] {
        let tail = if opener.ends_with("* ") { " */" } else { "" };
        let stale = format!("{opener}{FAINTED_DEF}(\"unmapped zzz\");{tail}\n");
        let source = format!("{stale}{STRINGS}");
        assert_eq!(
            build(CHARMAP, &source).unwrap(),
            canonical(&FAINTED),
            "{opener:?}"
        );
    }
}

#[test]
fn extractor_pushes_exactly_one_entry_and_nothing_on_failure() {
    let dir = std::env::temp_dir().join(format!("pokeemerald-rs-fmsg-{}", std::process::id()));
    for (path, text) in [(CHARMAP_PATH, CHARMAP), (STRINGS_PATH, STRINGS)] {
        let target = dir.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, text).unwrap();
    }
    let mut writer = PackWriter::new();
    extract_field_message(&dir, &mut writer).unwrap();
    assert_eq!(writer.len(), 1);

    std::fs::write(dir.join(STRINGS_PATH), "").unwrap();
    let mut writer = PackWriter::new();
    assert!(matches!(
        extract_field_message(&dir, &mut writer),
        Err(ExtractError::FieldMessageSource { line: 0, .. })
    ));
    assert_eq!(writer.len(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "needs a local `./init.sh`-fetched pokeemerald/ checkout"]
fn field_message_is_extracted_from_the_real_checkout() {
    assert!(super::super::upstream_present(), "run ./init.sh first");
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-extract-test-field-message-{}.pack",
        std::process::id()
    ));
    super::super::extract_to(&path).expect("extraction should succeed against a real checkout");
    let pack = AssetPack::load(&path).unwrap();
    // `{STR_VAR_1}` ` ` `fainted` `…` `\p` `\n` EOS, spelled by `charmap.txt`.
    assert_eq!(
        pack.field_messages()
            .unwrap()
            .string(FieldMessage::PkmnFaintedFldPsn),
        [0xFD, 0x02, 0x00, 0xDA, 0xD5, 0xDD, 0xE2, 0xE8, 0xD9, 0xD8, 0xB0, 0xFB, 0xFE, 0xFF]
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn conditional_directives_around_definitions_are_refused() {
    let def = "const u8 gText_PkmnFainted_FldPsn[] = _(\"{STR_VAR_1} fainted…\\p\\n\");\n";
    let alternative = "const u8 gText_PkmnFainted_FldPsn[] = _(\"unmapped zzz\");\n";
    for wrapped in [
        format!("#if 0\n{def}#endif\n"),
        format!("#ifdef X\n{alternative}#else\n{def}#endif\n"),
        format!("#if 1\n{def}#elif 0\n{alternative}#endif\n"),
        format!("%:if 0\n{def}%:endif\n"),
        format!("  %: ifdef X\n{alternative}%:else\n{def}%:endif\n"),
    ] {
        let conditional = STRINGS.replace(def, &wrapped);
        assert_ne!(conditional, STRINGS);
        let detail = detail(build(CHARMAP, &conditional));
        assert!(detail.contains("conditional directive"), "{detail}");
    }
}

#[test]
fn conditional_directives_after_cr_only_newlines_are_refused() {
    let def = "const u8 gText_PkmnFainted_FldPsn[] = _(\"{STR_VAR_1} fainted…\\p\\n\");\n";
    for wrapped in [
        format!("int unused;\r#if 0\r{}\r#endif\r", def.trim_end()),
        format!("int unused;\r%:if 0\r{}\r%:endif\r", def.trim_end()),
    ] {
        let conditional = STRINGS.replace(def, &wrapped);
        assert_ne!(conditional, STRINGS);
        let detail = detail(build(CHARMAP, &conditional));
        assert!(detail.contains("conditional directive"), "{detail}");
    }
}
