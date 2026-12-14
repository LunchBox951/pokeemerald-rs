//! A tiny C tokenizer: identifiers, string-literal bodies, and punctuation.
//!
//! Comments, preprocessor lines, and character literals are dropped, with two
//! refusals. A conditional directive is refused: the tokenizer does not
//! evaluate branches, so definitions it scans could belong to an inactive one.
//! A `#define` or `#undef` is refused when it could change what the scanned
//! text means, since upstream preprocesses before `preproc` reads a message and
//! this tokenizer applies no macro: any directive on `_`, and any on a name
//! that occurs in the source up to the end of its last array initializer
//! (`NAME[..] = _(` or `NAME[..] = {`), where the definitions and table rows
//! are read. Order is ignored, which is conservative. A macro used only after
//! that data, such as a helper in a function body, is dropped as before.
//! Included files are not followed. String
//! bodies keep their escapes for the charmap converter. Line ends are LF, CRLF,
//! or a lone CR, as for GCC. No source text is ever
//! handed to a compiler or a shell.

use std::collections::HashSet;

use super::{is_punct, skip_brackets, Fault};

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
    let mut macros = Vec::new();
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
            _ if line_start && splice_len(&c, i) > 0 => {
                // A splice before the introducer is removed before C looks for it.
                let mut cur = Spliced { c: &c, i, line };
                cur.settle();
                (i, line) = (cur.i, cur.line);
            }
            '#' | '%' if line_start && directive_introducer(&c, i, line).is_some() => {
                let Some((spelling, at, cur)) = directive_introducer(&c, i, line) else {
                    continue;
                };
                let (end, end_line, text) = read_directive(cur, at)?;
                note_directive(spelling, at, &text, &mut macros)?;
                (i, line) = (end, end_line);
            }
            '/' => match comment_opener(&c, i, line) {
                Some((false, next, next_line)) => {
                    (i, line) = skip_line_comment(&c, next, next_line);
                }
                Some((true, next, next_line)) => {
                    (i, line) = skip_block_comment(&c, next, next_line)?;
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
    refuse_macros_over_data(&out, &macros)?;
    Ok(out)
}

/// Refuses a conditional directive, and a macro directive on `_`; keeps any
/// other macro directive for the check against the data it could affect.
fn note_directive(
    spelling: &'static str,
    line: usize,
    text: &str,
    macros: &mut Vec<MacroSite>,
) -> Result<(), Fault> {
    if let Some(name) = conditional_directive(text) {
        return Err(Fault::new(
            line,
            format!("conditional directive `{spelling}{name}` is not supported"),
        ));
    }
    if let Some((directive, name)) = macro_directive(text) {
        let site = MacroSite {
            spelling,
            directive,
            name,
            line,
        };
        if site.name == "_" {
            return Err(site.refusal());
        }
        macros.push(site);
    }
    Ok(())
}

/// A `#define` or `#undef` the tokenizer dropped, kept until the data it could
/// affect is known.
struct MacroSite {
    spelling: &'static str,
    directive: &'static str,
    name: String,
    line: usize,
}

impl MacroSite {
    fn refusal(&self) -> Fault {
        Fault::new(
            self.line,
            format!(
                "source-local macro directive `{}{} {}` is not supported",
                self.spelling, self.directive, self.name
            ),
        )
    }
}

/// The `define` or `undef` a preprocessor line's text (after the `#`) holds,
/// with the macro name it names. A function-like parameter list, and anything
/// after the name, is ignored: either form can change the text.
fn macro_directive(text: &str) -> Option<(&'static str, String)> {
    let word = |s: &str| -> String {
        s.chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
            .collect()
    };
    let rest = text.trim_start_matches(char::is_whitespace);
    let directive = word(rest);
    let directive = MACRO_DIRECTIVES.into_iter().find(|d| *d == directive)?;
    let name = word(rest[directive.len()..].trim_start_matches(char::is_whitespace));
    (!name.starts_with(|ch: char| ch.is_ascii_digit()) && !name.is_empty())
        .then_some((directive, name))
}

/// Refuses a macro directive naming any identifier that occurs up to the end
/// of the last array initializer: the names and shapes of the definitions, the
/// table designators, and the declaration tokens around them.
fn refuse_macros_over_data(tokens: &[Token], macros: &[MacroSite]) -> Result<(), Fault> {
    if macros.is_empty() {
        return Ok(());
    }
    let protected: HashSet<&str> = tokens[..data_end(tokens)]
        .iter()
        .filter_map(|t| match &t.tok {
            Tok::Ident(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    match macros.iter().find(|m| protected.contains(m.name.as_str())) {
        Some(site) => Err(site.refusal()),
        None => Ok(()),
    }
}

/// The token index just past the last `NAME[..] = _(` or `NAME[..] = {`
/// initializer, up to its terminating `;` (or the end of the tokens when it has
/// none); 0 when there is none.
fn data_end(tokens: &[Token]) -> usize {
    let (mut end, mut i) = (0, 0);
    while i < tokens.len() {
        let j = skip_brackets(tokens, i + 1);
        let named = matches!(tokens[i].tok, Tok::Ident(_)) && j > i + 1;
        let initializer = is_punct(tokens, j + 1, '{')
            || (matches!(tokens.get(j + 1).map(|t| &t.tok), Some(Tok::Ident(n)) if n == "_")
                && is_punct(tokens, j + 2, '('));
        if !(named && is_punct(tokens, j, '=') && initializer) {
            i += 1;
            continue;
        }
        let mut depth = 0usize;
        i = j + 1;
        while let Some(token) = tokens.get(i) {
            i += 1;
            match token.tok {
                Tok::Punct('(' | '[' | '{') => depth += 1,
                Tok::Punct(')' | ']' | '}') => depth = depth.saturating_sub(1),
                Tok::Punct(';') if depth == 0 => break,
                _ => {}
            }
        }
        end = i;
    }
    end
}

const MACRO_DIRECTIVES: [&str; 2] = ["define", "undef"];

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

    const DEF_A: &str = "const u8 gText_A[] = _(\"a\");\n";

    #[test]
    fn a_macro_directive_naming_the_text_call_is_refused_in_every_spelling() {
        for src in [
            "#define _(x) _(\"b\")\n",
            "#define _ x\n",
            "#define _\n",
            "# undef _\n",
            "%:define _(x) _(\"b\")\n",
            "%:undef _\n",
            "#/**/define/**/_/**/(x) x\n",
            "#\tundef\t_\n",
            "#\x0cdefine\x0b_ 1\n",
            "#def\\\nine _ 1\n",
            "#define \\\n_ 1\n",
            "#define\\ \n _ 1\n",
            "%\\\n:undef _\n",
            "#define \\\r_ 1\r",
            "#define \\\r\n_ 1\r\n",
        ] {
            let fault = tokenize(&format!("{src}{DEF_A}")).expect_err(src);
            assert!(
                fault.detail.contains("macro directive"),
                "{src:?}: {}",
                fault.detail
            );
            assert!(fault.detail.contains(" _`"), "{src:?}: {}", fault.detail);
            assert_eq!(fault.line, 1, "{src:?}");
        }
        let fault = tokenize("x\n\\\n%\\\n:undef _\n").expect_err("spliced introducer");
        assert_eq!(fault.line, 3);
        assert_eq!(
            tokenize("a;\n#define _ 1\n")
                .expect_err("without any definition")
                .detail,
            "source-local macro directive `#define _` is not supported"
        );
    }

    #[test]
    fn a_macro_directive_after_the_definition_is_refused_too() {
        let fault = tokenize(&format!("{DEF_A}#undef _\n")).expect_err("late undef");
        assert_eq!(fault.line, 2);
        let fault = tokenize(&format!("{DEF_A}#define gText_A gText_B\n")).expect_err("late alias");
        assert_eq!(fault.line, 2);
        assert!(
            fault.detail.contains("`#define gText_A`"),
            "{}",
            fault.detail
        );
    }

    #[test]
    fn a_macro_named_like_a_token_of_a_data_declaration_is_refused() {
        for name in ["gText_A", "const", "u8"] {
            for directive in ["define", "undef"] {
                let src = format!("#{directive} {name}\n{DEF_A}");
                let fault = tokenize(&src).expect_err(&src);
                assert!(fault.detail.contains(name), "{}", fault.detail);
            }
        }
        let fault = tokenize(&format!("#define gText_A(x) x\n{DEF_A}")).expect_err("function-like");
        assert_eq!(fault.line, 1);
        let fault = tokenize(&format!("#define gText_\\\nA Other\n{DEF_A}")).expect_err("spliced");
        assert!(fault.detail.contains("gText_A"), "{}", fault.detail);
    }

    #[test]
    fn a_macro_named_like_a_table_token_is_refused_without_any_text_call() {
        let table = "const u8 *const Table[N] = { [ID] = Target };\n";
        for name in ["Table", "N", "ID", "Target", "const", "u8"] {
            let src = format!("#define {name} X\n{table}");
            tokenize(&src).expect_err(&src);
        }
        tokenize(&format!("#define Other X\n{table}")).expect("unrelated name");
    }

    #[test]
    fn an_unrelated_or_trailing_macro_is_still_allowed() {
        for src in [
            format!("#define UNUSED 1\n{DEF_A}"),
            format!("#undef UNUSED\n{DEF_A}"),
            format!("%:define UNUSED 1\n{DEF_A}"),
            format!("{DEF_A}#define HELPER(a) \\\n    if (a) \\\n        go();\nvoid f(void) {{ HELPER(1) }}\n"),
            format!("#define HELPER(a) a\n{DEF_A}void f(void) {{ HELPER(1); }}\n"),
            "#include \"a.h\"\n#define _GUARD\n".to_owned(),
        ] {
            let tokens = tokenize(&src).expect(&src);
            let defs = parse_definitions(&tokens).expect("parses");
            assert_eq!(defs.len(), usize::from(src.contains("gText_A")), "{src}");
        }
    }

    #[test]
    fn a_macro_directive_text_inside_a_literal_or_comment_is_not_a_directive() {
        for src in [
            "const char *s = \"#define _ 1\";\n",
            "// #define _ 1\n/* #undef _ */\n",
            "x %:define _ 1\n",
            "%/**/:define _ 1\n",
            "#define UNUSED \"#define _ 1\"\n",
            "#define UNUSED /* \n#define _ 1 */\n",
        ] {
            tokenize(src).expect(src);
        }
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
