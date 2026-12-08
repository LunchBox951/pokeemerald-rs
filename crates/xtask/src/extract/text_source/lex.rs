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
                if let Some(name) = conditional_directive(&c, i + 1) {
                    return Err(Fault::new(
                        line,
                        format!("conditional directive `#{name}` is not supported"),
                    ));
                }
                (i, line) = skip_directive(&c, i, line);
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
                let start = line;
                i += 2;
                loop {
                    match (c.get(i), c.get(i + 1)) {
                        (Some('*'), Some('/')) => {
                            i += 2;
                            break;
                        }
                        (Some(&d), _) => {
                            if d == '\n' {
                                line += 1;
                            }
                            i += 1;
                        }
                        (None, _) => return Err(Fault::new(start, "unterminated block comment")),
                    }
                }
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

/// Index past the whitespace, block comments, and splices from `i`.
fn skip_trivia(c: &[char], mut i: usize) -> usize {
    loop {
        match (c.get(i), c.get(i + 1)) {
            (Some(' ' | '\t'), _) => i += 1,
            (Some('/'), Some('*')) => {
                let end =
                    (i + 2..c.len().saturating_sub(1)).find(|&k| c[k] == '*' && c[k + 1] == '/');
                match end {
                    Some(k) => i = k + 2,
                    None => return c.len(),
                }
            }
            _ => match splice_len(c, i) {
                0 => return i,
                n => i += n,
            },
        }
    }
}

/// Past a preprocessor line from its `#` at `i`, with backslash continuations
/// and block comments that run on across lines; returns the index and line.
fn skip_directive(c: &[char], mut i: usize, mut line: usize) -> (usize, usize) {
    while i < c.len() && c[i] != '\n' {
        if c[i] == '\\' && c.get(i + 1) == Some(&'\n') {
            line += 1;
            i += 1;
        } else if c[i] == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                line += usize::from(c[i] == '\n');
                i += 1;
            }
            i += 1;
        }
        i += 1;
    }
    (i, line)
}

/// The conditional directive named after the `#` before index `i`, if any.
/// Whitespace, block comments, and line splices may precede or interrupt the
/// name, as they do in C translation phases 2 and 3.
fn conditional_directive(c: &[char], i: usize) -> Option<&'static str> {
    let mut i = skip_trivia(c, i);
    let mut word = String::new();
    while let Some(&ch) = c.get(i) {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            word.push(ch);
            i += 1;
        } else {
            match splice_len(c, i) {
                0 => break,
                n => i += n,
            }
        }
    }
    CONDITIONAL_DIRECTIVES.into_iter().find(|d| *d == word)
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
}
