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
                // Preprocessor line, with backslash continuations.
                while i < c.len() && c[i] != '\n' {
                    if c[i] == '\\' && c.get(i + 1) == Some(&'\n') {
                        line += 1;
                        i += 1;
                    }
                    i += 1;
                }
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
