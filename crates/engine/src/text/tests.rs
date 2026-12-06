use super::*;

const EXT_CTRL_CODE_RESET_FONT: u8 = 0x07;
const UNASSIGNED_LATIN_BYTE: u8 = 0x60;
const UNKNOWN_EXT_CTRL_CODE: u8 = 0xFF;

#[test]
fn round_trip_printable_string() {
    let s = "Hello, TRAINER! (99%) go/go.";
    let bytes = encode_str(s).unwrap();
    assert_eq!(*bytes.last().unwrap(), EOS);
    let back = decode_to_string(&bytes).unwrap();
    assert_eq!(back, s);
}

#[test]
fn round_trip_tokens_including_control_codes() {
    let tokens = vec![
        Token::Char('H'),
        Token::Char('i'),
        Token::Newline,
        Token::Placeholder(PLACEHOLDER_PLAYER),
        Token::Dynamic(0x03),
        Token::PromptScroll,
        Token::PromptClear,
        Token::ExtCtrl {
            sub: EXT_CTRL_CODE_COLOR,
            args: vec![0x02],
        },
        Token::ExtCtrl {
            sub: EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
            args: vec![0x01, 0x02, 0x03],
        },
        Token::ExtCtrl {
            sub: EXT_CTRL_CODE_RESET_FONT,
            args: vec![],
        },
        Token::End,
    ];
    let bytes = encode(&tokens).unwrap();
    let back = decode(&bytes).unwrap();
    assert_eq!(back, tokens);
}

#[test]
fn latin_glyph_bytes_match_encoding() {
    assert_eq!(char_to_byte(' '), Some(0x00));
    assert_eq!(char_to_byte('A'), Some(0xBB));
    assert_eq!(char_to_byte('Z'), Some(0xD4));
    assert_eq!(char_to_byte('a'), Some(0xD5));
    assert_eq!(char_to_byte('z'), Some(0xEE));
    assert_eq!(char_to_byte('0'), Some(0xA1));
    assert_eq!(char_to_byte('9'), Some(0xAA));
    assert_eq!(char_to_byte('!'), Some(0xAB));
    assert_eq!(char_to_byte('?'), Some(0xAC));
    assert_eq!(char_to_byte('.'), Some(0xAD));
    assert_eq!(char_to_byte(','), Some(0xB8));
    assert_eq!(char_to_byte('/'), Some(0xBA));
    assert_eq!(char_to_byte(':'), Some(0xF0));
    assert_eq!(char_to_byte('é'), Some(0x1B));
    assert_eq!(char_to_byte('…'), Some(0xB0));
    assert_eq!(char_to_byte('♂'), Some(0xB5));
    assert_eq!(char_to_byte('♀'), Some(0xB6));
    assert_eq!(char_to_byte('<'), Some(0x85));
    assert_eq!(char_to_byte('>'), Some(0x86));
    assert_eq!(char_to_byte('À'), Some(0x01));
    assert_eq!(char_to_byte('ü'), Some(0xF6));
    // Both apostrophes share 0xB4 upstream; decode canonicalises to '’'.
    assert_eq!(char_to_byte('’'), Some(0xB4));
    assert_eq!(char_to_byte('\''), Some(0xB4));
    assert_eq!(byte_to_char(0xBB), Some('A'));
    assert_eq!(byte_to_char(0xD5), Some('a'));
    assert_eq!(byte_to_char(0xA1), Some('0'));
    assert_eq!(byte_to_char(0xB4), Some('’'));
    assert_eq!(byte_to_char(0x00), Some(' '));
}

#[test]
fn contiguous_runs_match_charmap_layout() {
    let check_run = |start: char, end: char, base: u8| {
        let last = base + (end as u8 - start as u8);
        for (c, byte) in (start..=end).zip(base..=last) {
            assert_eq!(char_to_byte(c), Some(byte), "run char {c}");
        }
    };
    check_run('A', 'Z', 0xBB);
    check_run('a', 'z', 0xD5);
    check_run('0', '9', 0xA1);
}

/// Pins each control byte to its upstream `characters.h` value.
///
/// Tests that build byte sequences out of these constants cannot catch a
/// drifted constant, because their input and their expectation move
/// together. These literals are the independent anchor.
#[test]
fn control_code_constants_match_upstream() {
    assert_eq!(EOS, 0xFF);
    assert_eq!(CHAR_NEWLINE, 0xFE);
    assert_eq!(PLACEHOLDER_BEGIN, 0xFD);
    assert_eq!(EXT_CTRL_CODE_BEGIN, 0xFC);
    assert_eq!(CHAR_PROMPT_CLEAR, 0xFB);
    assert_eq!(CHAR_PROMPT_SCROLL, 0xFA);
    assert_eq!(CHAR_EXTRA_SYMBOL, 0xF9);
    assert_eq!(CHAR_KEYPAD_ICON, 0xF8);
    assert_eq!(CHAR_DYNAMIC, 0xF7);
    assert_eq!(CHAR_BARD_WORD_DELIMIT, 0x37);
    // charmap.txt spells the player's name as `PLAYER = FD 01`.
    assert_eq!(PLACEHOLDER_PLAYER, 0x01);
}

/// Pins each extended-control subcode to its upstream `characters.h` value.
///
/// [`ext_ctrl_code_arg_lengths_match_upstream`] asks these same constants
/// for an argument count, so it agrees with itself whichever number a
/// constant holds. These literals pin the numbers themselves.
#[test]
fn ext_ctrl_code_subcodes_match_upstream() {
    assert_eq!(EXT_CTRL_CODE_COLOR, 0x01);
    assert_eq!(EXT_CTRL_CODE_HIGHLIGHT, 0x02);
    assert_eq!(EXT_CTRL_CODE_SHADOW, 0x03);
    assert_eq!(EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW, 0x04);
    assert_eq!(EXT_CTRL_CODE_PALETTE, 0x05);
    assert_eq!(EXT_CTRL_CODE_FONT, 0x06);
    assert_eq!(EXT_CTRL_CODE_RESET_FONT, 0x07);
    assert_eq!(EXT_CTRL_CODE_PAUSE, 0x08);
    assert_eq!(EXT_CTRL_CODE_PAUSE_UNTIL_PRESS, 0x09);
    assert_eq!(EXT_CTRL_CODE_PLAY_BGM, 0x0B);
    assert_eq!(EXT_CTRL_CODE_ESCAPE, 0x0C);
    assert_eq!(EXT_CTRL_CODE_SHIFT_RIGHT, 0x0D);
    assert_eq!(EXT_CTRL_CODE_SHIFT_DOWN, 0x0E);
    assert_eq!(EXT_CTRL_CODE_FILL_WINDOW, 0x0F);
    assert_eq!(EXT_CTRL_CODE_PLAY_SE, 0x10);
    assert_eq!(EXT_CTRL_CODE_CLEAR, 0x11);
    assert_eq!(EXT_CTRL_CODE_SKIP, 0x12);
    assert_eq!(EXT_CTRL_CODE_CLEAR_TO, 0x13);
    assert_eq!(EXT_CTRL_CODE_MIN_LETTER_SPACING, 0x14);
    assert_eq!(EXT_CTRL_CODE_JPN, 0x15);
    assert_eq!(EXT_CTRL_CODE_ENG, 0x16);
}

#[test]
fn terminator_ends_decode_and_ignores_trailing_bytes() {
    let bytes = [
        char_to_byte('H').unwrap(),
        char_to_byte('i').unwrap(),
        EOS,
        UNASSIGNED_LATIN_BYTE,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(toks, vec![Token::Char('H'), Token::Char('i'), Token::End]);
}

#[test]
fn newline_is_preserved_not_dropped() {
    let bytes = [
        char_to_byte('H').unwrap(),
        CHAR_NEWLINE,
        char_to_byte('i').unwrap(),
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::Char('H'),
            Token::Newline,
            Token::Char('i'),
            Token::End
        ]
    );
}

#[test]
fn player_placeholder_is_preserved() {
    let bytes = [PLACEHOLDER_BEGIN, PLACEHOLDER_PLAYER, EOS];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![Token::Placeholder(PLACEHOLDER_PLAYER), Token::End]
    );
}

#[test]
fn ext_ctrl_code_arg_lengths_match_upstream() {
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_COLOR), 2);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_HIGHLIGHT), 2);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_SHADOW), 2);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW), 4);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_PALETTE), 2);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_FONT), 2);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_RESET_FONT), 1);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_PLAY_BGM), 3);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_PLAY_SE), 3);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_JPN), 1);
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_PAUSE_UNTIL_PRESS), 1);
    // FILL_WINDOW (`0x0F`) is zero-argument: `charmap.txt:427` maps it as
    // `FC 0F` and `string_util.c:676` gives it length 1.
    assert_eq!(ext_ctrl_code_len(EXT_CTRL_CODE_FILL_WINDOW), 1);
    // RESUME_MUSIC (0x18) pinned by raw byte: it must stay zero-argument,
    // and no argument-bearing match arm may absorb it.
    assert_eq!(ext_ctrl_code_len(0x18), 1);
    assert_eq!(ext_ctrl_code_len(UNKNOWN_EXT_CTRL_CODE), 1);
}

#[test]
fn ext_ctrl_code_consumes_correct_bytes() {
    let bytes = [
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
        0x01,
        0x02,
        0x03,
        char_to_byte('A').unwrap(),
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::ExtCtrl {
                sub: EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
                args: vec![0x01, 0x02, 0x03],
            },
            Token::Char('A'),
            Token::End,
        ]
    );
}

/// `EXT_CTRL_CODE_PAUSE_UNTIL_PRESS` takes no argument bytes: the
/// following byte belongs to the next token, not this one.
#[test]
fn pause_until_press_decodes_with_zero_args() {
    let bytes = [
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_PAUSE_UNTIL_PRESS,
        char_to_byte('A').unwrap(),
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::ExtCtrl {
                sub: EXT_CTRL_CODE_PAUSE_UNTIL_PRESS,
                args: vec![],
            },
            Token::Char('A'),
            Token::End,
        ]
    );
    assert_eq!(encode(&toks).unwrap(), bytes);
}

#[test]
fn unknown_byte_is_an_error_not_garbage() {
    let err = decode(&[UNASSIGNED_LATIN_BYTE]).unwrap_err();
    assert_eq!(err, TextError::UnknownByte(UNASSIGNED_LATIN_BYTE));
}

#[test]
fn truncated_placeholder_is_an_error() {
    let err = decode(&[PLACEHOLDER_BEGIN]).unwrap_err();
    assert_eq!(err, TextError::Truncated(PLACEHOLDER_BEGIN));
}

#[test]
fn truncated_ext_ctrl_args_is_an_error() {
    let err = decode(&[
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
        0x01,
    ])
    .unwrap_err();
    assert_eq!(err, TextError::Truncated(EXT_CTRL_CODE_BEGIN));
}

#[test]
fn unencodable_char_is_an_error() {
    let err = encode_str("π").unwrap_err();
    assert_eq!(err, TextError::UnencodableChar('π'));
}

#[test]
fn encode_rejects_ext_ctrl_missing_args() {
    let tok = Token::ExtCtrl {
        sub: EXT_CTRL_CODE_COLOR,
        args: vec![],
    };
    let err = encode(&[tok]).unwrap_err();
    assert_eq!(
        err,
        TextError::ExtCtrlArity {
            sub: EXT_CTRL_CODE_COLOR,
            expected: 1,
            got: 0,
        }
    );
}

#[test]
fn encode_rejects_ext_ctrl_excess_args() {
    let tok = Token::ExtCtrl {
        sub: EXT_CTRL_CODE_RESET_FONT,
        args: vec![0xBB],
    };
    let err = encode(&[tok]).unwrap_err();
    assert_eq!(
        err,
        TextError::ExtCtrlArity {
            sub: EXT_CTRL_CODE_RESET_FONT,
            expected: 0,
            got: 1,
        }
    );
}

#[test]
fn encode_rejects_ext_ctrl_wrong_multi_arg_count() {
    let too_few = Token::ExtCtrl {
        sub: EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
        args: vec![0x01, 0x02],
    };
    assert_eq!(
        encode(&[too_few]).unwrap_err(),
        TextError::ExtCtrlArity {
            sub: EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
            expected: 3,
            got: 2,
        }
    );

    let too_many = Token::ExtCtrl {
        sub: EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
        args: vec![0x01, 0x02, 0x03, 0x04],
    };
    assert_eq!(
        encode(&[too_many]).unwrap_err(),
        TextError::ExtCtrlArity {
            sub: EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
            expected: 3,
            got: 4,
        }
    );
}

#[test]
fn encode_accepts_correct_ext_ctrl_arity_and_round_trips() {
    for tok in [
        Token::ExtCtrl {
            sub: EXT_CTRL_CODE_RESET_FONT,
            args: vec![],
        },
        Token::ExtCtrl {
            sub: EXT_CTRL_CODE_COLOR,
            args: vec![0x02],
        },
        Token::ExtCtrl {
            sub: EXT_CTRL_CODE_COLOR_HIGHLIGHT_SHADOW,
            args: vec![0x01, 0x02, 0x03],
        },
    ] {
        let bytes = encode(std::slice::from_ref(&tok)).unwrap();
        let toks = decode(&bytes).unwrap();
        assert_eq!(toks, vec![tok]);
    }
}

#[test]
fn ascii_apostrophe_aliases_typographic() {
    assert_eq!(char_to_byte('\''), Some(TYPOGRAPHIC_APOSTROPHE_BYTE));
    assert_eq!(char_to_byte('’'), Some(TYPOGRAPHIC_APOSTROPHE_BYTE));
    assert_eq!(byte_to_char(TYPOGRAPHIC_APOSTROPHE_BYTE), Some('’'));
}

#[test]
fn no_terminator_decodes_all_bytes_without_end() {
    let bytes = [char_to_byte('H').unwrap(), char_to_byte('i').unwrap()];
    let toks = decode(&bytes).unwrap();
    assert_eq!(toks, vec![Token::Char('H'), Token::Char('i')]);
}

#[test]
fn glyph_table_has_no_duplicate_bytes() {
    let mut bytes: Vec<u8> = GLYPHS.iter().map(|&(_, b)| b).collect();
    bytes.sort_unstable();
    let before = bytes.len();
    bytes.dedup();
    assert_eq!(before, bytes.len(), "duplicate byte in GLYPHS table");
}

#[test]
fn named_symbol_bytes_match_encoding() {
    assert_eq!(byte_from_symbol(Symbol::SuperEr), 0x2C);
    assert_eq!(byte_from_symbol(Symbol::Lv), 0x34);
    assert_eq!(byte_from_symbol(Symbol::Pk), 0x53);
    assert_eq!(byte_from_symbol(Symbol::Mn), 0x54);
    assert_eq!(byte_from_symbol(Symbol::Pokeblock1), 0x55);
    assert_eq!(byte_from_symbol(Symbol::Pokeblock2), 0x56);
    assert_eq!(byte_from_symbol(Symbol::Pokeblock3), 0x57);
    assert_eq!(byte_from_symbol(Symbol::Pokeblock4), 0x58);
    assert_eq!(byte_from_symbol(Symbol::Pokeblock5), 0x59);
    assert_eq!(byte_from_symbol(Symbol::Spacer), 0x77);
    assert_eq!(byte_from_symbol(Symbol::UpArrow), 0x79);
    assert_eq!(byte_from_symbol(Symbol::DownArrow), 0x7A);
    assert_eq!(byte_from_symbol(Symbol::LeftArrow), 0x7B);
    assert_eq!(byte_from_symbol(Symbol::RightArrow), 0x7C);
    assert_eq!(byte_from_symbol(Symbol::SuperE), 0x84);
    assert_eq!(byte_from_symbol(Symbol::SuperRe), 0xA0);
}

/// Requires [`SYMBOLS`] to list every [`Symbol`] variant.
///
/// `byte_from_symbol` matches on the variant, so the compiler assigns every
/// new tile a byte; `symbol_from_byte` instead searches [`SYMBOLS`], which
/// nothing forces a new tile to join. A tile in one and not the other
/// encodes to a byte that decodes back as [`TextError::UnknownByte`].
///
/// The match below is exhaustive over [`Symbol`], so a new variant stops
/// this test compiling. Counting it in `SYMBOL_VARIANT_COUNT` then fails
/// the assertion until the variant also joins [`SYMBOLS`].
#[test]
fn symbols_list_covers_every_symbol_variant() {
    const SYMBOL_VARIANT_COUNT: usize = 16;

    for &sym in SYMBOLS {
        match sym {
            Symbol::Lv
            | Symbol::Pk
            | Symbol::Mn
            | Symbol::Pokeblock1
            | Symbol::Pokeblock2
            | Symbol::Pokeblock3
            | Symbol::Pokeblock4
            | Symbol::Pokeblock5
            | Symbol::Spacer
            | Symbol::UpArrow
            | Symbol::DownArrow
            | Symbol::LeftArrow
            | Symbol::RightArrow
            | Symbol::SuperEr
            | Symbol::SuperE
            | Symbol::SuperRe => {}
        }
    }
    assert_eq!(
        SYMBOLS.len(),
        SYMBOL_VARIANT_COUNT,
        "every Symbol variant must be listed in SYMBOLS so that it decodes"
    );
}

#[test]
fn every_symbol_byte_decodes_and_round_trips() {
    for &sym in SYMBOLS {
        let byte = byte_from_symbol(sym);
        assert_eq!(symbol_from_byte(byte), Some(sym), "byte {byte:#04x}");
        let toks = decode(&[byte]).unwrap();
        assert_eq!(toks, vec![Token::Symbol(sym)], "decode {byte:#04x}");
        let back = encode(&toks).unwrap();
        assert_eq!(back, vec![byte], "encode {sym:?}");
    }
}

#[test]
fn realistic_symbol_sequence_decodes_and_round_trips() {
    let bytes = [
        byte_from_symbol(Symbol::Lv),
        byte_from_symbol(Symbol::Pk),
        byte_from_symbol(Symbol::Mn),
        byte_from_symbol(Symbol::UpArrow),
        byte_from_symbol(Symbol::Pokeblock1),
        byte_from_symbol(Symbol::Pokeblock2),
        byte_from_symbol(Symbol::Pokeblock3),
        byte_from_symbol(Symbol::Pokeblock4),
        byte_from_symbol(Symbol::Pokeblock5),
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::Symbol(Symbol::Lv),
            Token::Symbol(Symbol::Pk),
            Token::Symbol(Symbol::Mn),
            Token::Symbol(Symbol::UpArrow),
            Token::Symbol(Symbol::Pokeblock1),
            Token::Symbol(Symbol::Pokeblock2),
            Token::Symbol(Symbol::Pokeblock3),
            Token::Symbol(Symbol::Pokeblock4),
            Token::Symbol(Symbol::Pokeblock5),
            Token::End,
        ]
    );
    assert_eq!(encode(&toks).unwrap(), bytes);
}

#[test]
fn symbol_table_has_no_duplicate_bytes() {
    let mut bytes: Vec<u8> = SYMBOLS.iter().copied().map(byte_from_symbol).collect();
    bytes.sort_unstable();
    let before = bytes.len();
    bytes.dedup();
    assert_eq!(before, bytes.len(), "duplicate byte in SYMBOLS table");
}

#[test]
fn glyphs_and_symbols_are_disjoint() {
    for &(_, gb) in GLYPHS {
        assert!(
            symbol_from_byte(gb).is_none(),
            "byte {gb:#04x} is in both GLYPHS and SYMBOLS"
        );
    }
}

#[test]
fn unassigned_latin_byte_is_still_unknown() {
    assert_eq!(byte_to_char(UNASSIGNED_LATIN_BYTE), None);
    assert_eq!(symbol_from_byte(UNASSIGNED_LATIN_BYTE), None);
}

#[test]
fn bard_word_delimiter_decodes_and_round_trips() {
    assert_eq!(CHAR_BARD_WORD_DELIMIT, 0x37);
    let bytes = [
        char_to_byte('H').unwrap(),
        CHAR_BARD_WORD_DELIMIT,
        char_to_byte('i').unwrap(),
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::Char('H'),
            Token::BardWordDelimit,
            Token::Char('i'),
            Token::End,
        ]
    );
    assert_eq!(encode(&toks).unwrap(), bytes);
    assert_ne!(
        encode(&[Token::BardWordDelimit]).unwrap(),
        vec![char_to_byte(' ').unwrap()]
    );
}

#[test]
fn dynamic_is_a_two_byte_sequence_not_a_bare_token() {
    let bytes = [CHAR_DYNAMIC, 0x03, char_to_byte('A').unwrap(), EOS];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![Token::Dynamic(0x03), Token::Char('A'), Token::End]
    );
    assert_eq!(encode(&toks).unwrap(), bytes);
    assert_eq!(
        decode(&[CHAR_DYNAMIC]).unwrap_err(),
        TextError::Truncated(CHAR_DYNAMIC)
    );
}

#[test]
fn keypad_icon_and_extra_symbol_are_two_byte_codes() {
    assert_eq!(CHAR_KEYPAD_ICON, 0xF8);
    assert_eq!(CHAR_EXTRA_SYMBOL, 0xF9);
    let bytes = [
        CHAR_KEYPAD_ICON,
        0x02,
        CHAR_EXTRA_SYMBOL,
        0x05,
        char_to_byte('A').unwrap(),
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::KeypadIcon(0x02),
            Token::ExtraSymbol(0x05),
            Token::Char('A'),
            Token::End,
        ]
    );
    assert_eq!(encode(&toks).unwrap(), bytes);
    assert_eq!(
        decode(&[CHAR_KEYPAD_ICON]).unwrap_err(),
        TextError::Truncated(CHAR_KEYPAD_ICON)
    );
    assert_eq!(
        decode(&[CHAR_EXTRA_SYMBOL]).unwrap_err(),
        TextError::Truncated(CHAR_EXTRA_SYMBOL)
    );
}

#[test]
fn japanese_font_switch_errors_rather_than_misdecoding() {
    let latin_a = char_to_byte('A').unwrap();
    let bytes = [EXT_CTRL_CODE_BEGIN, EXT_CTRL_CODE_JPN, latin_a, EOS];
    assert_eq!(
        decode(&bytes).unwrap_err(),
        TextError::UnsupportedJapanese(latin_a)
    );
    let bytes = [
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_JPN,
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_ENG,
        latin_a,
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::ExtCtrl {
                sub: EXT_CTRL_CODE_JPN,
                args: vec![]
            },
            Token::ExtCtrl {
                sub: EXT_CTRL_CODE_ENG,
                args: vec![]
            },
            Token::Char('A'),
            Token::End,
        ]
    );
    assert_eq!(encode(&toks).unwrap(), bytes);
}

#[test]
fn encode_rejects_latin_glyphs_under_japanese_font() {
    let latin_a = char_to_byte('A').unwrap();
    let jpn_switch = Token::ExtCtrl {
        sub: EXT_CTRL_CODE_JPN,
        args: vec![],
    };
    assert_eq!(
        encode(&[jpn_switch.clone(), Token::Char('A'), Token::End]).unwrap_err(),
        TextError::UnsupportedJapanese(latin_a)
    );
    assert_eq!(
        encode(&[jpn_switch.clone(), Token::Symbol(Symbol::Lv), Token::End]).unwrap_err(),
        TextError::UnsupportedJapanese(byte_from_symbol(Symbol::Lv))
    );
    assert_eq!(
        encode(&[jpn_switch.clone(), Token::BardWordDelimit, Token::End]).unwrap_err(),
        TextError::UnsupportedJapanese(CHAR_BARD_WORD_DELIMIT)
    );
    assert_eq!(
        encode(&[jpn_switch, Token::End, Token::Char('A'), Token::End]).unwrap(),
        vec![EXT_CTRL_CODE_BEGIN, EXT_CTRL_CODE_JPN, EOS, latin_a, EOS],
        "a terminator ends the Japanese font along with the string"
    );
}

#[test]
fn encode_restores_latin_glyphs_after_english_font_switch() {
    let latin_a = char_to_byte('A').unwrap();
    let jpn_switch = Token::ExtCtrl {
        sub: EXT_CTRL_CODE_JPN,
        args: vec![],
    };
    let eng_switch = Token::ExtCtrl {
        sub: EXT_CTRL_CODE_ENG,
        args: vec![],
    };

    // Without the English-font switch, the same glyph is still rejected;
    // this is the failure boundary the English switch must clear.
    assert_eq!(
        encode(&[jpn_switch.clone(), Token::Char('A'), Token::End]).unwrap_err(),
        TextError::UnsupportedJapanese(latin_a)
    );

    let toks = vec![jpn_switch, eng_switch, Token::Char('A'), Token::End];
    let bytes = [
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_JPN,
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_ENG,
        latin_a,
        EOS,
    ];
    assert_eq!(encode(&toks).unwrap(), bytes);
    assert_eq!(decode(&bytes).unwrap(), toks);
}

#[test]
fn control_codes_still_decode_under_japanese_font() {
    let bytes = [
        EXT_CTRL_CODE_BEGIN,
        EXT_CTRL_CODE_JPN,
        CHAR_NEWLINE,
        PLACEHOLDER_BEGIN,
        PLACEHOLDER_PLAYER,
        EOS,
    ];
    let toks = decode(&bytes).unwrap();
    assert_eq!(
        toks,
        vec![
            Token::ExtCtrl {
                sub: EXT_CTRL_CODE_JPN,
                args: vec![]
            },
            Token::Newline,
            Token::Placeholder(PLACEHOLDER_PLAYER),
            Token::End,
        ]
    );
}
