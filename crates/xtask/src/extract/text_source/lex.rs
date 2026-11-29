//! A tiny C tokenizer: identifiers, string-literal bodies, and punctuation.
//!
//! Comments, preprocessor lines, and character literals are dropped. String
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
    scan(src).map(|(tokens, _)| tokens)
}

/// Like [`tokenize`], and also the line of the first preprocessor directive,
/// which the token stream drops. A directive is a `#` that is the first token
/// of its line once backslash-newlines are spliced away and comments are read
/// as whitespace, as C's translation phases see it, so neither a comment before
/// the `#` nor a comment closed across a splice hides it.
pub(in crate::extract) fn tokenize_with_directive(
    src: &str,
) -> Result<(Vec<Token>, Option<usize>), Fault> {
    scan(src)
}

/// Tokens and the line of the first dropped preprocessor directive.
fn scan(src: &str) -> Result<(Vec<Token>, Option<usize>), Fault> {
    let (c, lines) = splice_lines(src);
    let mut out = Vec::new();
    let mut directive = None;
    let (mut i, mut line_start) = (0, true);
    while i < c.len() {
        let ch = c[i];
        let line = lines[i];
        match ch {
            '\n' => {
                line_start = true;
                i += 1;
            }
            _ if ch.is_whitespace() => i += 1,
            '#' if line_start => {
                directive.get_or_insert(line);
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if c.get(i + 1) == Some(&'/') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                i += 2;
                loop {
                    match (c.get(i), c.get(i + 1)) {
                        (Some('*'), Some('/')) => {
                            i += 2;
                            break;
                        }
                        (Some(_), _) => i += 1,
                        (None, _) => return Err(Fault::new(line, "unterminated block comment")),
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
    Ok((out, directive))
}

/// The source characters with each line splice removed, as C's second
/// translation phase does before comments and directives are recognized, and
/// the physical line each remaining character came from. A splice is a
/// backslash and a newline (LF or CRLF); like GNU cpp, the backslash may be
/// followed by blanks first.
fn splice_lines(src: &str) -> (Vec<char>, Vec<usize>) {
    let raw: Vec<char> = src.chars().collect();
    let (mut chars, mut lines) = (Vec::with_capacity(raw.len()), Vec::with_capacity(raw.len()));
    let (mut i, mut line) = (0, 1);
    while i < raw.len() {
        if let Some(len) = splice_len(&raw[i..]) {
            line += 1;
            i += len;
            continue;
        }
        chars.push(raw[i]);
        lines.push(line);
        if raw[i] == '\n' {
            line += 1;
        }
        i += 1;
    }
    (chars, lines)
}

/// The length of the line splice that begins `rest`, if one does.
fn splice_len(rest: &[char]) -> Option<usize> {
    if rest.first() != Some(&'\\') {
        return None;
    }
    let blanks = rest[1..]
        .iter()
        .take_while(|c| matches!(c, ' ' | '\t' | '\u{b}' | '\u{c}'))
        .count();
    match (rest.get(1 + blanks), rest.get(2 + blanks)) {
        (Some('\n'), _) => Some(blanks + 2),
        (Some('\r'), Some('\n')) => Some(blanks + 3),
        _ => None,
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
