//! A tiny C tokenizer: identifiers, string-literal bodies, and punctuation.
//!
//! Comments, preprocessor lines, and character literals are dropped, except
//! that a conditional directive is refused: the tokenizer does not evaluate
//! branches, so definitions it scans could belong to an inactive one. String
//! bodies keep their escapes for the charmap converter. No source text is ever
//! handed to a compiler or a shell.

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

pub(in crate::extract) fn tokenize(src: &str) -> Result<Vec<Token>, Fault> {
    let c: Vec<char> = src.chars().collect();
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
            '#' if line_start => {
                let (end, end_line, text) = read_directive(&c, i, line)?;
                if let Some(name) = conditional_directive(&text) {
                    return Err(Fault::new(
                        line,
                        format!("conditional directive `#{name}` is not supported"),
                    ));
                }
                (i, line) = (end, end_line);
            }
            '/' if c.get(i + 1) == Some(&'/') => {
                while i < c.len() && c[i] != '\n' {
                    match splice_len(&c, i) {
                        0 => i += 1,
                        n => {
                            line += 1;
                            i += n;
                        }
                    }
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                (i, line) = skip_block_comment(&c, i + 2, line)?;
            }
            '"' => {
                line_start = false;
                let start = line;
                let (body, next) = string_body(&c, i + 1, start)?;
                i = next;
                out.push(Token {
                    tok: Tok::Str(body),
                    line: start,
                });
            }
            '\'' => {
                line_start = false;
                i += 1;
                while i < c.len() && c[i] != '\'' {
                    if c[i] == '\n' {
                        return Err(Fault::new(line, "unterminated character literal"));
                    }
                    i += if c[i] == '\\' { 2 } else { 1 };
                }
                if i >= c.len() {
                    return Err(Fault::new(line, "unterminated character literal"));
                }
                i += 1;
            }
            _ if ch.is_ascii_alphabetic() || ch == '_' => {
                line_start = false;
                let start = i;
                while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                out.push(Token {
                    tok: Tok::Ident(c[start..i].iter().collect()),
                    line,
                });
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

/// Reads the preprocessor line whose `#` is at `i` as one logical line:
/// splices removed, comments replaced by a space, literals kept. Returns the
/// index of the terminating newline, the line number there, and the text after
/// the `#`. A literal or comment it cannot close is refused, since the text
/// after it could hide a conditional directive.
fn read_directive(c: &[char], i: usize, line: usize) -> Result<(usize, usize, String), Fault> {
    let mut cur = Spliced { c, i: i + 1, line };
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
                skip_block_comment(&mut cur, line)?;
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

fn skip_block_comment(cur: &mut Spliced<'_>, start: usize) -> Result<(), Fault> {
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

/// Length of the backslash-newline splice starting at `i` (LF or CRLF), or 0
/// when none starts there.
fn splice_len(c: &[char], i: usize) -> usize {
    match (c.get(i), c.get(i + 1), c.get(i + 2)) {
        (Some('\\'), Some('\n'), _) => 2,
        (Some('\\'), Some('\r'), Some('\n')) => 3,
        _ => 0,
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
/// returns the index past its terminator and the line reached.
fn skip_block_comment(c: &[char], mut i: usize, mut line: usize) -> Result<(usize, usize), Fault> {
    let start = line;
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

/// Read a string-literal body from just past the opening quote; returns the raw
/// body (escapes kept) and the index past the closing quote.
fn string_body(c: &[char], mut i: usize, line: usize) -> Result<(String, usize), Fault> {
    let mut body = String::new();
    loop {
        match c.get(i) {
            None | Some('\n') => return Err(Fault::new(line, "unterminated string literal")),
            Some('"') => return Ok((body, i + 1)),
            Some('\\') => {
                body.push('\\');
                match c.get(i + 1) {
                    Some(&next) if next != '\n' => body.push(next),
                    _ => return Err(Fault::new(line, "unterminated string literal")),
                }
                i += 2;
            }
            Some(&d) => {
                body.push(d);
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_definitions;
    use super::{tokenize, Tok};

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
}
