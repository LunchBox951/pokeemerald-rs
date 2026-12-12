//! A tiny C tokenizer: identifiers, string-literal bodies, and punctuation.
//!
//! Comments, preprocessor lines, and character literals are dropped, except
//! that a conditional directive is refused: the tokenizer does not evaluate
//! branches, so definitions it scans could belong to an inactive one. String
//! bodies keep their escapes for the charmap converter. Line ends are LF, CRLF,
//! or a lone CR, as for GCC. A backslash-newline splice is removed wherever it
//! falls (between tokens, inside a name or a literal), as C does before it forms
//! tokens; tokens and diagnostics keep their physical line numbers. No source
//! text is ever handed to a compiler or a shell.

use super::Fault;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::extract) enum Tok {
    Ident(String),
    Str(String),
    Punct(char),
}

#[derive(Debug, Clone)]
pub(in crate::extract) struct Token {
    pub(in crate::extract) tok: Tok,
    pub(in crate::extract) line: usize,
}

/// The source as characters with every line end made a bare `\n`: GCC treats
/// CRLF and a lone CR as line ends, and every rule below keys on the newline
/// (start of a directive line, splices, comment ends, line numbers). A CRLF
/// counts as one line.
fn source_chars(src: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            chars.next_if_eq(&'\n');
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

pub(in crate::extract) fn tokenize(src: &str) -> Result<Vec<Token>, Fault> {
    let c = source_chars(src);
    let mut out = Vec::new();
    let (mut i, mut line, mut line_start) = (0, 1, true);
    while i < c.len() {
        let ch = c[i];
        match ch {
            '\n' => {
                line += 1;
                line_start = true;
                i += 1;
            }
            _ if ch.is_whitespace() => i += 1,
            _ if splice_len(&c, i) > 0 => {
                // C removes a splice before it forms tokens, so one between tokens
                // is nothing, and one before a directive's introducer leaves the
                // line still at its start.
                let mut cur = Spliced { c: &c, i, line };
                cur.settle();
                (i, line) = (cur.i, cur.line);
            }
            '#' | '%' if line_start && directive_introducer(&c, i, line).is_some() => {
                let Some((spelling, at, cur)) = directive_introducer(&c, i, line) else {
                    continue;
                };
                let (end, end_line, text) = read_directive(cur, at)?;
                if let Some(name) = conditional_directive(&text) {
                    return Err(Fault::new(
                        at,
                        format!("conditional directive `{spelling}{name}` is not supported"),
                    ));
                }
                (i, line) = (end, end_line);
            }
            '/' => match comment_opener(&c, i, line) {
                Some((false, next, next_line)) => {
                    (i, line) = skip_line_comment(&c, next, next_line);
                }
                Some((true, next, next_line)) => {
                    (i, line) = skip_block_comment(&c, next, next_line, line)?;
                }
                None => {
                    line_start = false;
                    out.push(Token {
                        tok: Tok::Punct('/'),
                        line,
                    });
                    i += 1;
                }
            },
            '"' => {
                line_start = false;
                let start = line;
                let (body, next, next_line) = string_body(&c, i + 1, start)?;
                (i, line) = (next, next_line);
                out.push(Token {
                    tok: Tok::Str(body),
                    line: start,
                });
            }
            '\'' => {
                line_start = false;
                (i, line) = skip_character_literal(&c, i + 1, line)?;
            }
            _ if ch.is_ascii_alphabetic() || ch == '_' => {
                line_start = false;
                let mut name = String::new();
                let mut cur = Spliced { c: &c, i, line };
                while let Some(d) = cur
                    .peek()
                    .filter(|d| d.is_ascii_alphanumeric() || *d == '_')
                {
                    cur.bump();
                    name.push(d);
                }
                out.push(Token {
                    tok: Tok::Ident(name),
                    line,
                });
                // A splice that ends the name is left for the loop to skip.
                (i, line) = (cur.i, cur.line);
            }
            _ => {
                line_start = false;
                out.push(Token {
                    tok: Tok::Punct(ch),
                    line,
                });
                i += 1;
            }
        }
    }
    Ok(out)
}

const CONDITIONAL_DIRECTIVES: [&str; 8] = [
    "if", "ifdef", "ifndef", "elif", "elifdef", "elifndef", "else", "endif",
];

/// A position read through backslash-newline splices, which C removes before
/// it recognises comments, literals, or directive names.
#[derive(Clone, Copy)]
struct Spliced<'a> {
    c: &'a [char],
    i: usize,
    line: usize,
}

impl Spliced<'_> {
    fn settle(&mut self) {
        loop {
            match splice_len(self.c, self.i) {
                0 => break,
                n => {
                    self.line += 1;
                    self.i += n;
                }
            }
        }
    }

    fn peek(mut self) -> Option<char> {
        self.bump()
    }

    fn bump(&mut self) -> Option<char> {
        self.settle();
        let ch = *self.c.get(self.i)?;
        self.i += 1;
        Some(ch)
    }
}

/// Recognises the `#` that opens a preprocessor line at `i`, or its digraph
/// spelling `%:`, reading across splices as C does. Returns the spelling, the
/// line it starts on, and the cursor just past it. Comments are not skipped
/// here: `%/**/:` is not a digraph, and a comment before the introducer is
/// passed over by the caller. Trigraphs are not recognised: the upstream build
/// preprocesses with `-Wno-trigraphs` and no strict `-std`, so GCC leaves
/// `??=` alone and it does not open a directive there either.
fn directive_introducer(
    c: &[char],
    i: usize,
    line: usize,
) -> Option<(&'static str, usize, Spliced<'_>)> {
    let mut cur = Spliced { c, i, line };
    cur.settle();
    let at = cur.line;
    match cur.bump()? {
        '#' => Some(("#", at, cur)),
        '%' if cur.peek() == Some(':') => {
            cur.bump();
            Some(("%:", at, cur))
        }
        _ => None,
    }
}

/// Reads the rest of the preprocessor line after its introducer, as one
/// logical line: splices removed, comments replaced by a space, literals kept.
/// Returns the index of the terminating newline, the line number there, and the
/// text after the introducer. A literal or comment it cannot close is refused,
/// since the text after it could hide a conditional directive. `line` is the
/// line the directive starts on.
fn read_directive(mut cur: Spliced<'_>, line: usize) -> Result<(usize, usize, String), Fault> {
    let mut text = String::new();
    while let Some(ch) = cur.peek().filter(|&ch| ch != '\n') {
        cur.bump();
        match (ch, cur.peek()) {
            ('/', Some('/')) => {
                while cur.peek().is_some_and(|d| d != '\n') {
                    cur.bump();
                }
            }
            ('/', Some('*')) => {
                cur.bump();
                skip_directive_comment(&mut cur, line)?;
                text.push(' ');
            }
            ('"' | '\'', _) => {
                text.push(ch);
                copy_literal(&mut cur, ch, &mut text, line)?;
            }
            _ => text.push(ch),
        }
    }
    cur.settle();
    Ok((cur.i, cur.line, text))
}

fn skip_directive_comment(cur: &mut Spliced<'_>, start: usize) -> Result<(), Fault> {
    loop {
        match cur.bump() {
            None => return Err(Fault::new(start, "unterminated block comment")),
            Some('\n') => cur.line += 1,
            Some('*') if cur.peek() == Some('/') => {
                cur.bump();
                return Ok(());
            }
            Some(_) => {}
        }
    }
}

fn copy_literal(
    cur: &mut Spliced<'_>,
    quote: char,
    text: &mut String,
    line: usize,
) -> Result<(), Fault> {
    loop {
        match cur.peek() {
            None | Some('\n') => {
                return Err(Fault::new(
                    line,
                    "unterminated literal in a preprocessor line",
                ))
            }
            Some(d) => {
                cur.bump();
                text.push(d);
                if d == '\\' {
                    if let Some(escaped) = cur.peek().filter(|&e| e != '\n') {
                        cur.bump();
                        text.push(escaped);
                    }
                } else if d == quote {
                    return Ok(());
                }
            }
        }
    }
}

/// The conditional directive a preprocessor line's text (after the `#`) names.
fn conditional_directive(text: &str) -> Option<&'static str> {
    let name: String = text
        .trim_start_matches(char::is_whitespace)
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .collect();
    CONDITIONAL_DIRECTIVES.into_iter().find(|d| *d == name)
}

/// Length of the backslash-newline splice starting at `i`, or 0
/// when none starts there. Like GCC, a splice may have horizontal whitespace
/// between the backslash and the newline (a warning there, not an error).
fn splice_len(c: &[char], i: usize) -> usize {
    if c.get(i) != Some(&'\\') {
        return 0;
    }
    let mut j = i + 1;
    while matches!(c.get(j), Some(' ' | '\t' | '\x0b' | '\x0c')) {
        j += 1;
    }
    if c.get(j) == Some(&'\n') {
        j + 1 - i
    } else {
        0
    }
}

/// Skip a line comment from `i` to its terminating newline, which a splice
/// can postpone; returns the index of that newline and the line reached.
fn skip_line_comment(c: &[char], mut i: usize, mut line: usize) -> (usize, usize) {
    while i < c.len() && c[i] != '\n' {
        match splice_len(c, i) {
            0 => i += 1,
            n => {
                line += 1;
                i += n;
            }
        }
    }
    (i, line)
}

/// A comment opener at `i`, read across splices: whether it is a block
/// comment, and the index and line just past `/*` or `//`. A splice may split
/// the two characters, so `/\<newline>*` opens a block comment.
fn comment_opener(c: &[char], i: usize, line: usize) -> Option<(bool, usize, usize)> {
    let mut cur = Spliced { c, i, line };
    if cur.bump()? != '/' {
        return None;
    }
    match cur.bump()? {
        '/' => Some((false, cur.i, cur.line)),
        '*' => Some((true, cur.i, cur.line)),
        _ => None,
    }
}

/// Index of the `/` reached from `i` across zero or more splices, and how many
/// splices were crossed; `None` when another character comes first.
fn spliced_slash(c: &[char], mut i: usize) -> Option<(usize, usize)> {
    let mut splices = 0;
    loop {
        match splice_len(c, i) {
            0 => break,
            n => {
                splices += 1;
                i += n;
            }
        }
    }
    (c.get(i) == Some(&'/')).then_some((i, splices))
}

/// Skip a block comment whose body starts at `i`, on physical line `line`;
/// returns the index past its terminator and the line reached. `start` is the
/// line of the opening `/`, which a spliced opener puts before `line`.
fn skip_block_comment(
    c: &[char],
    mut i: usize,
    mut line: usize,
    start: usize,
) -> Result<(usize, usize), Fault> {
    loop {
        match c.get(i) {
            Some('*') => {
                if let Some((slash, splices)) = spliced_slash(c, i + 1) {
                    return Ok((slash + 1, line + splices));
                }
            }
            Some('\n') => line += 1,
            Some(_) => {}
            None => return Err(Fault::new(start, "unterminated block comment")),
        }
        i += 1;
    }
}

/// Read a string-literal body from just past the opening quote, through any
/// splices; returns the raw body (escapes kept), the index past the closing
/// quote, and the line reached. `line` is the line of the opening quote.
fn string_body(c: &[char], i: usize, line: usize) -> Result<(String, usize, usize), Fault> {
    let mut cur = Spliced { c, i, line };
    let mut body = String::new();
    loop {
        match cur.bump() {
            None | Some('\n') => return Err(Fault::new(line, "unterminated string literal")),
            Some('"') => return Ok((body, cur.i, cur.line)),
            Some('\\') => {
                body.push('\\');
                match cur.bump() {
                    Some(next) if next != '\n' => body.push(next),
                    _ => return Err(Fault::new(line, "unterminated string literal")),
                }
            }
            Some(d) => body.push(d),
        }
    }
}

/// Skip a character literal from just past its opening quote, through any
/// splices; returns the index past the closing quote and the line reached.
fn skip_character_literal(c: &[char], i: usize, line: usize) -> Result<(usize, usize), Fault> {
    let mut cur = Spliced { c, i, line };
    loop {
        match cur.bump() {
            None | Some('\n') => return Err(Fault::new(line, "unterminated character literal")),
            Some('\'') => return Ok((cur.i, cur.line)),
            Some('\\') => {
                if matches!(cur.bump(), None | Some('\n')) {
                    return Err(Fault::new(line, "unterminated character literal"));
                }
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_definitions;
    use super::{tokenize, Tok};

    #[test]
    fn an_initializer_with_tokens_after_its_call_is_refused() {
        let tokens = tokenize("const u8 gText_A[] = _(\"fa\") + 1;\n").expect("tokenizes");
        let fault = parse_definitions(&tokens).expect_err("the suffix is not dropped");
        assert_eq!(fault.line, 1);
        assert!(fault.detail.contains("gText_A"), "{}", fault.detail);
        let tokens = tokenize("const u8 gText_A[] = _(\"f\" \"a\");\n").expect("tokenizes");
        assert_eq!(
            parse_definitions(&tokens).expect("parses")["gText_A"].0,
            "fa"
        );
    }

    #[test]
    fn a_spliced_line_comment_hides_the_next_definition() {
        let src = "// disabled \\\nconst u8 gText_PkmnFainted_FldPsn[] = _(\"a\");\nconst u8 gText_PkmnFainted_FldPsn[] = _(\"b\");\n";
        let tokens = tokenize(src).expect("tokenizes");
        let defs = parse_definitions(&tokens).expect("C sees exactly one definition");
        assert_eq!(defs["gText_PkmnFainted_FldPsn"].0, "b");
    }

    #[test]
    fn a_splice_may_continue_a_comment_across_several_lines_and_a_crlf() {
        let tokens = tokenize("// a \\\r\n b \\\n c\nx\n").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].tok, Tok::Ident("x".to_owned()));
        assert_eq!(tokens[0].line, 4);
    }

    #[test]
    fn a_backslash_pair_before_the_newline_still_splices() {
        let tokens = tokenize("// a \\\\\nx\ny\n").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].tok, Tok::Ident("y".to_owned()));
        assert_eq!(tokens[0].line, 3);
    }

    #[test]
    fn every_conditional_directive_is_refused_with_its_line() {
        for name in super::CONDITIONAL_DIRECTIVES {
            for form in [
                format!("#{name}"),
                format!("  #  {name} 1"),
                format!("#\t{name}"),
            ] {
                let fault = tokenize(&format!("x\n{form}\ny\n")).expect_err(&form);
                assert_eq!(fault.line, 2, "{form}");
                assert!(
                    fault.detail.contains(&format!("`#{name}`")),
                    "{}",
                    fault.detail
                );
            }
        }
    }

    #[test]
    fn a_conditional_directive_is_refused_through_comments_and_splices() {
        for src in [
            "#/**/if 0\nx\n#/**/endif\n",
            "# /* a */ /* b */ else\n",
            "#/* spans\nlines */ifdef X\n",
            "#\\\nif 0\n",
            "#i\\\nf 0\n",
            "#\\\r\n endif\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src}");
        }
    }

    #[test]
    fn a_directive_name_inside_a_comment_opened_on_a_directive_line_is_not_a_directive() {
        let fault = tokenize("#define UNUSED /*\n#if 0 */\nx\n#if 0\n").expect_err("real #if");
        assert_eq!(fault.line, 4);
        let tokens = tokenize("#define UNUSED /*\n#if 0 */\nx\n").expect("comment text");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 3);
    }

    #[test]
    fn a_comment_opener_in_a_directive_string_or_line_comment_does_not_hide_a_conditional() {
        for src in [
            "#define MARK \"/*\"\n#if 0\nconst u8 hidden[] = _(\"x\");\n#endif\n",
            "#define MARK 1 // /*\n#if 0\nconst u8 hidden[] = _(\"x\");\n#endif\n",
            "#define MARK '\"' /* \" */\n#if 0\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src}");
        }
    }

    #[test]
    fn a_conditional_directive_is_refused_when_a_splice_splits_a_comment_delimiter() {
        for src in [
            "# /\\\n**/if 0\nconst u8 x[] = _(\"a\");\n# /\\\n**/endif\n",
            "#/*\\\n*/if 0\n",
            "#/* a *\\\n/ if 0\n",
            "#/\\\r\n/ c\n#if 0\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src}");
        }
    }

    #[test]
    fn a_conditional_directive_is_refused_after_form_feed_or_vertical_tab() {
        for src in ["#\x0cif 0\nx\n#\x0cendif\n", "#\x0bif 0\nx\n#\x0bendif\n"] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src:?}");
        }
    }

    #[test]
    fn a_crlf_continued_define_hides_its_continuation_from_the_conditional_check() {
        let tokens = tokenize("#define UNUSED \\\r\n#if 0\r\nx\r\n").expect("one directive");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].tok, Tok::Ident("x".to_owned()));
        assert_eq!(tokens[0].line, 3);
    }

    #[test]
    fn a_directive_line_the_scanner_cannot_close_is_refused() {
        for src in [
            "#define A \"open\nx\n",
            "#define A 'o\nx\n",
            "#define A /* open\nx\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("unterminated"), "{src}");
        }
    }

    #[test]
    fn other_directives_and_commented_conditionals_are_still_skipped() {
        let src =
            "#include \"a.h\"\n#define IF 1\n#ifdefx\n#pragma once\n// #if 0\n/* #else */\nz\n";
        let tokens = tokenize(src).expect("tokenizes");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].tok, Tok::Ident("z".to_owned()));
    }

    #[test]
    fn a_digraph_conditional_directive_is_refused() {
        let fault = tokenize("%:if 0\nconst u8 hidden[] = _(\"x\");\n%:endif\n").expect_err("%:if");
        assert_eq!(fault.line, 1);
        assert!(fault.detail.contains("`%:if`"), "{}", fault.detail);
    }

    #[test]
    fn every_conditional_directive_is_refused_in_its_digraph_spelling() {
        for name in super::CONDITIONAL_DIRECTIVES {
            for form in [
                format!("%:{name}"),
                format!("  %:  {name} 1"),
                format!("%:\t{name}"),
                format!("\x0c%:\x0b{name}"),
                format!("/* a */ %:{name}"),
                format!("%:/**/{name}"),
                format!("%:{name}\r"),
            ] {
                let fault = tokenize(&format!("x\n{form}\ny\n")).expect_err(&form);
                assert_eq!(fault.line, 2, "{form:?}");
                assert!(
                    fault.detail.contains(&format!("`%:{name}`")),
                    "{}",
                    fault.detail
                );
            }
        }
    }

    #[test]
    fn a_digraph_conditional_directive_is_refused_through_comments_and_splices() {
        for src in [
            "%:/**/if 0\nx\n%:/**/endif\n",
            "%: /* a */ /* b */ else\n",
            "%:/* spans\nlines */ifdef X\n",
            "%:\\\nif 0\n",
            "%:i\\\nf 0\n",
            "%:\\\r\n endif\n",
            "%\\\n:if 0\n",
            "%\\\r\n:if 0\n",
            "\\\n%:if 0\n",
            "\\\r\n  \\\n%\\\n:if 0\n",
            "%: /\\\n**/if 0\n",
            "%:/\\\r\n/ c\n%:if 0\n",
            "#define A \\\r\n\n%:if 0\n",
            "%:define MARK \"/*\"\n%:if 0\n",
            "%:define MARK 1 // /*\n%:if 0\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src:?}");
        }
    }

    #[test]
    fn a_digraph_conditional_directive_is_refused_after_a_comment_before_the_introducer() {
        for src in [
            "/* a */ %:if 0\n",
            "/* a\nb */ %:if 0\n",
            "// c\n%:if 0\n",
            "/* a */ /* b */ \x0c %:if 0\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("`%:if`"), "{src:?}");
        }
    }

    #[test]
    fn a_digraph_directive_reports_the_line_it_starts_on() {
        let fault = tokenize("x\n\\\n%\\\n:if 0\n").expect_err("spliced %:if");
        assert_eq!(fault.line, 3);
        let fault = tokenize("a\n/* a\nb */ %:if 0\n").expect_err("%:if after a comment");
        assert_eq!(fault.line, 3);
    }

    #[test]
    fn a_digraph_directive_not_at_the_start_of_a_line_is_not_a_directive() {
        for src in [
            "x %:if 0\n",
            "x /* a */ %:if 0\n",
            "%/**/:if 0\n",
            "% :if 0\n",
        ] {
            let tokens = tokenize(src).expect(src);
            assert!(!tokens.is_empty(), "{src:?}");
        }
    }

    #[test]
    fn other_digraph_directives_are_skipped_like_their_hash_spelling() {
        let src = "%:include \"a.h\"\n%:define IF 1\n%:ifdefx\n%:pragma once\n%:\n%:define W \\\n%:if 0\nz\n";
        let tokens = tokenize(src).expect("tokenizes");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].tok, Tok::Ident("z".to_owned()));
        assert_eq!(tokens[0].line, 8);
    }

    #[test]
    fn a_crlf_continued_digraph_define_hides_its_continuation_from_the_conditional_check() {
        let tokens = tokenize("%:define UNUSED \\\r\n%:if 0\r\nx\r\n").expect("one directive");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].tok, Tok::Ident("x".to_owned()));
        assert_eq!(tokens[0].line, 3);
    }

    #[test]
    fn a_digraph_directive_line_the_scanner_cannot_close_is_refused() {
        for src in [
            "%:define A \"open\nx\n",
            "%:define A 'o\nx\n",
            "%:define A /* open\nx\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("unterminated"), "{src:?}");
        }
    }

    #[test]
    fn a_digraph_directive_does_not_hide_a_following_definition() {
        let src = "%:define A 1\nconst u8 gText_PkmnFainted_FldPsn[] = _(\"a\");\n";
        let tokens = tokenize(src).expect("tokenizes");
        let defs = parse_definitions(&tokens).expect("parses");
        assert_eq!(defs["gText_PkmnFainted_FldPsn"].0, "a");
    }

    // The upstream Makefile preprocesses with `-Wno-trigraphs` and no strict
    // `-std`, so GCC leaves trigraphs unreplaced: `??=` is three punctuation
    // characters, never the `#` of a directive. The scanner matches that.
    #[test]
    fn a_trigraph_is_not_a_directive_introducer() {
        let tokens = tokenize("??=if 0\nx\n??=endif\n").expect("no directive is seen");
        assert!(tokens
            .iter()
            .any(|t| t.tok == Tok::Ident("x".to_owned()) && t.line == 2));
    }

    #[test]
    fn a_long_splice_chain_before_an_introducer_lexes_in_linear_time() {
        for introducer in ["#", "%:"] {
            let src = format!("{}{introducer}if 0\n", "\\\n".repeat(LONG_CHAIN));
            let fault = tokenize(&src).expect_err(introducer);
            assert_eq!(fault.line, LONG_CHAIN + 1);
        }
    }

    #[test]
    fn a_comment_opener_split_by_a_splice_hides_a_following_directive_from_the_scan() {
        // C removes the splice first, so `/\<newline>**/` is a comment and the
        // `#if` after it still opens a directive line.
        for src in [
            "/\\\n**/ #if 0\nconst u8 hidden[] = _(\"a\");\n/\\\n**/ #endif\n",
            "/\\\r\n**/ %:if 0\n",
            "/*\\\n*/ #if 0\n",
            "/\\\n/ c\n#if 0\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src:?}");
        }
        let tokens = tokenize("/\\\n/ a \\\n b\nx\n").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 4);
        let tokens = tokenize("a /\\\n b\n").unwrap();
        assert!(tokens.iter().any(|t| t.tok == Tok::Punct('/')));
    }

    #[test]
    fn a_backslash_followed_by_blanks_before_the_newline_still_splices() {
        for src in [
            "#i\\ \nf 0\n",
            "#end\\\t\r\nif\n",
            "#\\\x0c \nif 0\n",
            "%\\ \n:if 0\n",
            "%:i\\  \nf 0\n",
            "\\ \n#if 0\n",
            "\\\t\n%:if 0\n",
            "/\\ \n**/ #if 0\n",
            "#/\\ \n* c */if 0\n",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src:?}");
        }
        let tokens = tokenize("// a \\ \n b\nx\n").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 3);
        let tokens = tokenize("#define A \\ \n#if 0\nx\n").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 3);
    }

    #[test]
    fn a_conditional_directive_after_a_cr_only_newline_is_refused() {
        let fault = tokenize("int unused;\r#if 0\rint x;\r#endif\r").expect_err("cr-only");
        assert!(
            fault.detail.contains("conditional directive"),
            "{}",
            fault.detail
        );
        assert_eq!(fault.line, 2);
    }

    #[test]
    fn a_lone_cr_is_a_line_end_wherever_the_scanner_looks_for_one() {
        // A digraph directive, and a directive after a `//` comment ended by CR.
        for src in [
            "int unused;\r%:if 0\r",
            "int unused; // c\r#if 0\r",
            "int unused;\r  %: ifdef X\r",
            "int a;\r/* c */ #if 0\r",
            "int a;\r\x0c#if 0\r",
            "int a;\r\\\r#if 0\r",
            "int a;\r\\ \r%:if 0\r",
            "int a;\r#\\\rif 0\r",
            "int a;\r#define A \\\r\rint b;\r#endif\r",
        ] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("conditional directive"), "{src:?}");
        }
        // A CR ends a directive line, a splice continues it, and a `//` comment ends.
        let tokens = tokenize("#define A \\\r#if 0\rx\r").expect("one directive");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 3);
        let tokens = tokenize("// c \\\r d\rx\r").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 3);
        let tokens = tokenize("%:define A 1\r%:include \"a.h\"\rx\r").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 3);
    }

    #[test]
    fn crlf_lf_and_cr_each_count_as_one_line_in_a_mixed_file() {
        let tokens = tokenize("a\r\nb\rc\nd\r\r\ne\n\rf\r").unwrap();
        let lines: Vec<usize> = tokens.iter().map(|t| t.line).collect();
        assert_eq!(lines, [1, 2, 3, 4, 6, 8]);
        let fault = tokenize("a\r\nb\rc\n#if 0\n").expect_err("mixed");
        assert_eq!(fault.line, 4);
    }

    #[test]
    fn a_string_or_character_literal_a_cr_interrupts_is_unterminated() {
        for src in ["x \"ab\rcd\"\n", "x 'a\r'\n"] {
            let fault = tokenize(src).expect_err(src);
            assert!(fault.detail.contains("unterminated"), "{src:?}");
        }
    }

    #[test]
    fn a_backslash_not_before_a_newline_ends_nothing() {
        let tokens = tokenize("// a \\ b\nx\n").unwrap();
        assert_eq!(tokens[0].tok, Tok::Ident("x".to_owned()));
        assert_eq!(tokens[0].line, 2);
    }

    #[test]
    fn a_spliced_block_comment_terminator_ends_the_comment() {
        let src = "const u8 gText_PkmnFainted_FldPsn[] = _(\"a\" /*x*\\\n/ \"a\" /*y*/);\n";
        let tokens = tokenize(src).expect("tokenizes");
        let defs = parse_definitions(&tokens).expect("parses");
        assert_eq!(defs["gText_PkmnFainted_FldPsn"].0, "aa");
    }

    #[test]
    fn several_splices_and_a_crlf_may_sit_inside_a_block_comment_terminator() {
        let tokens = tokenize("/* a *\\\r\n\\\n/ x\ny\n").unwrap();
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].tok, Tok::Ident("x".to_owned()));
        assert_eq!(tokens[0].line, 3);
        assert_eq!(tokens[1].line, 4);
    }

    #[test]
    fn a_star_before_a_splice_that_does_not_reach_a_slash_stays_in_the_comment() {
        let tokens = tokenize("/* a *\\\n b */ x\n").unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, 2);
    }

    // Sized so that rescanning the chain from every character could not finish.
    const LONG_CHAIN: usize = 200_000;

    #[test]
    fn a_long_splice_chain_inside_a_block_comment_lexes_in_linear_time() {
        let src = format!("/*{}*/ x\n", "\\\n".repeat(LONG_CHAIN));
        let tokens = tokenize(&src).unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].line, LONG_CHAIN + 1);
    }

    #[test]
    fn repeated_stars_before_long_splice_chains_that_miss_the_slash_lex_in_linear_time() {
        let chain = "\\\n".repeat(LONG_CHAIN / 100);
        let src = format!("/*{}*/ x\n", format!("*{chain} ").repeat(100));
        let tokens = tokenize(&src).unwrap();
        assert_eq!(tokens.len(), 1);
    }

    fn idents(src: &str) -> Vec<(String, usize)> {
        tokenize(src)
            .expect(src)
            .into_iter()
            .map(|t| match t.tok {
                Tok::Ident(name) => (name, t.line),
                Tok::Str(body) => (format!("\"{body}\""), t.line),
                Tok::Punct(p) => (p.to_string(), t.line),
            })
            .collect()
    }

    #[test]
    fn a_splice_between_punctuation_characters_leaves_no_backslash_token() {
        for nl in ["\n", "\r\n", "\r"] {
            let src = format!("a /\\{nl} b{nl}");
            assert_eq!(
                idents(&src),
                [("a".into(), 1), ("/".into(), 1), ("b".into(), 2)],
                "{src:?}"
            );
            let src = format!("a ;\\{nl};{nl}");
            assert_eq!(
                idents(&src),
                [("a".into(), 1), (";".into(), 1), (";".into(), 2)],
                "{src:?}"
            );
            let src = format!("a \\ {nl}\\{nl}b{nl}");
            assert_eq!(idents(&src), [("a".into(), 1), ("b".into(), 3)], "{src:?}");
        }
    }

    #[test]
    fn a_splice_inside_an_identifier_joins_its_halves() {
        for nl in ["\n", "\r\n", "\r"] {
            let src = format!("gText_Pkmn\\{nl}Fainted x{nl}");
            assert_eq!(
                idents(&src),
                [("gText_PkmnFainted".into(), 1), ("x".into(), 2)],
                "{src:?}"
            );
        }
        assert_eq!(
            idents("a\\ \n\\\nb c\n"),
            [("ab".into(), 1), ("c".into(), 3)]
        );
        // A splice after an identifier ends it without joining the next one.
        assert_eq!(
            idents("a\\\n+b\n"),
            [("a".into(), 1), ("+".into(), 2), ("b".into(), 2)]
        );
    }

    #[test]
    fn a_splice_inside_a_definition_name_still_defines_it() {
        let src = "const u8 gText_PkmnFainted_\\\nFldPsn[] = _(\"a\");\n";
        let tokens = tokenize(src).expect("tokenizes");
        let defs = parse_definitions(&tokens).expect("parses");
        assert_eq!(defs["gText_PkmnFainted_FldPsn"], ("a".to_owned(), 1));
    }

    #[test]
    fn a_splice_inside_a_string_or_character_literal_is_removed() {
        for nl in ["\n", "\r\n", "\r"] {
            let src = format!("\"ab\\{nl}cd\" x{nl}");
            assert_eq!(
                idents(&src),
                [("\"abcd\"".into(), 1), ("x".into(), 2)],
                "{src:?}"
            );
            // The splice sits between a backslash and the escaped character.
            let src = format!("\"a\\\\{nl}n\" x{nl}");
            assert_eq!(
                idents(&src),
                [("\"a\\n\"".into(), 1), ("x".into(), 2)],
                "{src:?}"
            );
            let src = format!("'a\\{nl}' x{nl}");
            assert_eq!(idents(&src), [("x".into(), 2)], "{src:?}");
            let src = format!("'\\\\{nl}n' x{nl}");
            assert_eq!(idents(&src), [("x".into(), 2)], "{src:?}");
        }
    }

    #[test]
    fn a_literal_a_splice_leaves_open_is_unterminated_at_its_first_line() {
        let fault = tokenize("x\n\"ab\\\ncd\ny\n").expect_err("open string");
        assert_eq!(fault.line, 2);
        assert!(fault.detail.contains("unterminated"), "{}", fault.detail);
        let fault = tokenize("x\n'a\\\nb\ny\n").expect_err("open character literal");
        assert!(fault.detail.contains("unterminated"), "{}", fault.detail);
    }

    #[test]
    fn a_lone_backslash_and_a_mid_line_splice_do_not_open_a_directive() {
        assert_eq!(
            idents("a \\ b\n"),
            [("a".into(), 1), ("\\".into(), 1), ("b".into(), 1)]
        );
        // The splice joins the lines, so the `#` is not first on its logical line.
        assert_eq!(
            idents("x \\\n#if 0\n"),
            [
                ("x".into(), 1),
                ("#".into(), 2),
                ("if".into(), 2),
                ("0".into(), 2)
            ]
        );
    }

    #[test]
    fn long_splice_chains_inside_an_identifier_or_string_lex_in_linear_time() {
        let src = format!("a{}b x\n", "\\\n".repeat(LONG_CHAIN));
        assert_eq!(
            idents(&src),
            [("ab".into(), 1), ("x".into(), LONG_CHAIN + 1)]
        );
        let src = format!("\"a{}b\" x\n", "\\\n".repeat(LONG_CHAIN));
        assert_eq!(
            idents(&src),
            [("\"ab\"".into(), 1), ("x".into(), LONG_CHAIN + 1)]
        );
        let src = format!("a {} b\n", "\\\n".repeat(LONG_CHAIN));
        assert_eq!(
            idents(&src),
            [("a".into(), 1), ("b".into(), LONG_CHAIN + 1)]
        );
    }

    #[test]
    fn an_unterminated_block_comment_is_reported_at_its_opening_slash() {
        for (src, line) in [
            ("/* a\n", 1),
            ("x\n/\\\n* a\n", 2),
            ("x\n/\\\r\n\\\n* a\n", 2),
            ("x\n\\\n/\\\n* a\n", 3),
        ] {
            let fault = tokenize(src).expect_err(src);
            assert_eq!(fault.line, line, "{src:?}");
            assert!(fault.detail.contains("unterminated"), "{src:?}");
        }
    }
}
