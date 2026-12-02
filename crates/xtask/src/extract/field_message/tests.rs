use super::*;
use assets::pack::AssetPack;

const CHARMAP: &str = "\
' ' = 00
'a' = D5
'b' = D6
'c' = D7
'd' = D8
'e' = D9
'.' = AD
'…' = B0
'!' = AB
'\\l' = FA
'\\p' = FB
'\\n' = FE
STR_VAR_1 = FD 02
STR_VAR_2 = FD 03
PAUSE_UNTIL_PRESS = FC 09
PLAYER = FD 01
";

/// The invented streams `STRINGS` spells, in [`FieldMessage::ALL`] order.
const STREAMS: [&[u8]; FieldMessage::ALL.len()] = [
    &[0xFD, 0x02, 0x00, 0xD5, 0xD6, 0xB0, 0xFB, 0xFE, 0xFF],
    &[0xD6, 0xD5, 0xFE, 0xD8, 0xFF],
    &[0xFD, 0x02, 0x00, 0xD7, 0xFC, 0x09, 0xFF],
    &[
        0xD8, 0xFD, 0x03, 0xFE, 0xD8, 0xFD, 0x02, 0xAD, 0xFC, 0x09, 0xFF,
    ],
    &[0xD9, 0xAB, 0xFC, 0x09, 0xFF],
];

const STRINGS: &str = "\
// don't \"confuse\" the lexer
#include \"global.h\"
extern const u8 gText_PkmnFainted_FldPsn[];
const u8 gText_Other[] = _(\"unmapped zzz\");
/* \" ' */
const u8 gText_PkmnFainted_FldPsn[] = _(\"{STR_VAR_1} ab…\\p\\n\");
const u8 gText_NoPokemon[] = _(\"ba\\nd\");
const u8 gText_PkmnNotHolding[] = _(\"{STR_VAR_1} c{PAUSE_UNTIL_PRESS}\");
const u8 gText_ReceivedItemFromPkmn[] = _(\"d{STR_VAR_2}\\nd{STR_VAR_1}.{PAUSE_UNTIL_PRESS}\");
const u8 gText_BagFullCouldNotRemoveItem[] = _(\"e!{PAUSE_UNTIL_PRESS}\");
const u8 gText_After[] = _(\"a!\");
";

/// Hand-written so the tests do not rely on `encode` to check `encode`.
fn canonical() -> Vec<u8> {
    let mut out = b"FMSG\x01\x00\x05\x00".to_vec();
    for (id, stream) in (0u16..).zip(STREAMS) {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&u32::try_from(stream.len()).unwrap().to_le_bytes());
        out.extend_from_slice(stream);
    }
    out
}

fn detail(result: Located<Vec<u8>>) -> String {
    result.expect_err("expected a source fault").1.detail
}

#[test]
fn builds_exactly_the_five_streams_preserving_tokens() {
    assert_eq!(build(CHARMAP, STRINGS).unwrap(), canonical());
}

#[test]
fn adjacent_literals_build_the_same_payload() {
    let split = STRINGS.replace(
        "_(\"{STR_VAR_1} ab…\\p\\n\")",
        "_(\"{STR_VAR_1} \" \"ab…\"\n    \"\\p\\n\")",
    );
    assert_eq!(build(CHARMAP, &split).unwrap(), canonical());
}

#[test]
fn ellipsis_is_one_glyph_not_three_periods() {
    let periods = STRINGS.replace('…', "...");
    assert_ne!(build(CHARMAP, &periods).unwrap(), canonical());
}

#[test]
fn refuses_missing_duplicate_and_unmappable_definitions() {
    for message in FieldMessage::ALL {
        let symbol = message.symbol();
        let missing = STRINGS.replace(&format!("{symbol}[] = _"), "gText_Renamed[] = _");
        let message_detail = detail(build(CHARMAP, &missing));
        assert!(message_detail.contains("has no definition"), "{symbol}");
        assert!(message_detail.contains(symbol), "{symbol}");

        let twice = format!("{STRINGS}const u8 {symbol}[] = _(\"a\");\n");
        assert!(
            detail(build(CHARMAP, &twice)).contains("defined twice"),
            "{symbol}"
        );
    }

    let unmapped = STRINGS.replace("ab…", "a~b…");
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
    let table = pack.field_messages().unwrap();
    let checkout = super::super::repo_root().join("pokeemerald");
    let charmap = std::fs::read_to_string(checkout.join(CHARMAP_PATH)).unwrap();
    let strings = std::fs::read_to_string(checkout.join(STRINGS_PATH)).unwrap();
    for message in FieldMessage::ALL {
        assert_eq!(
            table.string(message),
            reference_stream(&charmap, &strings, message.symbol()),
            "{}",
            message.symbol()
        );
    }
    let _ = std::fs::remove_file(path);
}

/// `symbol`'s bytes read line by line from the checkout, spelled through its
/// `charmap.txt` without the extractor's tokenizer, so the pack is compared
/// with the checkout and not with the code that wrote it.
fn reference_stream(charmap: &str, strings: &str, symbol: &str) -> Vec<u8> {
    let mut glyphs: Vec<(String, Vec<u8>)> = Vec::new();
    for line in charmap.lines() {
        let Some((key, bytes)) = line.split('@').next().unwrap().split_once(" = ") else {
            continue;
        };
        let key = key.trim();
        let key = match key.strip_prefix('\'').and_then(|k| k.strip_suffix('\'')) {
            Some("\\'") => "'".to_owned(),
            Some(glyph) => glyph.to_owned(),
            None => format!("{{{key}}}"),
        };
        let bytes = bytes
            .split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).unwrap())
            .collect();
        glyphs.push((key, bytes));
    }

    let header = format!("const u8 {symbol}[] =");
    let mut text = String::new();
    let mut lines = strings
        .lines()
        .skip_while(|line| !line.starts_with(&header));
    for line in lines.by_ref() {
        text.extend(line.split('"').skip(1).step_by(2));
        if line.trim_end().ends_with(");") {
            break;
        }
    }

    let mut out = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let (key, bytes) = glyphs
            .iter()
            .filter(|(key, _)| rest.starts_with(key.as_str()))
            .max_by_key(|(key, _)| key.len())
            .unwrap_or_else(|| panic!("`{symbol}`: no charmap entry at {rest:?}"));
        out.extend_from_slice(bytes);
        rest = &rest[key.len()..];
    }
    out.push(0xFF);
    out
}
