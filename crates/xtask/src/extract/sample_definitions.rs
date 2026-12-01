//! The one parser for the `label::` / `.incbin "<path>"` grammar of `sound/direct_sound_data.inc`
//! and `sound/programmable_wave_data.inc`.
//!
//! Both the sample extractor (`audio_samples`) and the cry extractor (`cry`) read this grammar.
//! This module owns its syntax and nothing else: it yields each label with the path its `.incbin`
//! binds and the line that `.incbin` sits on, and leaves what a path means (its directory, its
//! extension, its stem) and how a fault is reported to each consumer.
//!
//! Blank lines, `@` comments, and `.align 2` are skipped. Every label must be followed by exactly
//! one `.incbin "<path>"`; a label without one, a repeated label (of any family), an `.incbin`
//! with no label, an operand that is not one quoted path, and any other statement are refused.

use std::collections::BTreeSet;
use std::iter::Enumerate;
use std::str::Lines;

/// One label and the path its `.incbin` binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Definition<'a> {
    pub(super) label: &'a str,
    pub(super) path: &'a str,
    /// The one-based line of the `.incbin`.
    pub(super) line: usize,
}

/// A syntax fault: the one-based line it sits on and what is wrong there.
pub(super) type SyntaxError = (usize, String);

/// Strips a trailing `@` comment and surrounding whitespace.
pub(super) fn code_of(line: &str) -> &str {
    line.split('@').next().unwrap_or_default().trim()
}

/// Yields the definitions of a file in file order, then stops after the first fault.
///
/// Iterating lets a consumer act on each definition as it is read, so its own faults keep file
/// order against the syntax faults that follow them.
pub(super) struct Parser<'a> {
    lines: Enumerate<Lines<'a>>,
    pending: Option<(usize, &'a str)>,
    labels: BTreeSet<&'a str>,
    finished: bool,
}

impl<'a> Parser<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self {
            lines: text.lines().enumerate(),
            pending: None,
            labels: BTreeSet::new(),
            finished: false,
        }
    }

    fn advance(&mut self) -> Result<Option<Definition<'a>>, SyntaxError> {
        for (index, line) in &mut self.lines {
            let number = index + 1;
            let code = code_of(line);
            if code.is_empty() || code == ".align 2" {
                continue;
            }
            if let Some(label) = code.strip_suffix("::") {
                if let Some((at, previous)) = self.pending {
                    return Err((at, format!("`{previous}` has no `.incbin`")));
                }
                if !self.labels.insert(label) {
                    return Err((number, format!("duplicate label `{label}`")));
                }
                self.pending = Some((number, label));
                continue;
            }
            let Some(operand) = code.strip_prefix(".incbin") else {
                return Err((number, format!("unexpected statement `{code}`")));
            };
            let Some((_, label)) = self.pending.take() else {
                return Err((number, "`.incbin` without a label".to_owned()));
            };
            let path = operand
                .trim()
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
                .filter(|path| !path.contains('"'))
                .ok_or((number, "`.incbin` takes one quoted path".to_owned()))?;
            return Ok(Some(Definition {
                label,
                path,
                line: number,
            }));
        }
        match self.pending.take() {
            Some((at, label)) => Err((at, format!("`{label}` has no `.incbin`"))),
            None => Ok(None),
        }
    }
}

impl<'a> Iterator for Parser<'a> {
    type Item = Result<Definition<'a>, SyntaxError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let item = self.advance().transpose();
        if !matches!(item, Some(Ok(_))) {
            self.finished = true;
        }
        item
    }
}

#[cfg(test)]
mod tests {
    use super::{Definition, Parser};

    type Flat<'a> = (&'a str, &'a str, usize);

    fn definitions(text: &str) -> Result<Vec<Flat<'_>>, (usize, String)> {
        Parser::new(text)
            .map(|d| d.map(|Definition { label, path, line }| (label, path, line)))
            .collect()
    }

    #[test]
    fn definitions_come_in_file_order_with_their_incbin_line() {
        let text = "\n@ lead\n\t.align 2\nZ:: @ label\n\n\t.incbin \"z.bin\" @ operand\n\
                    A::\n\t.incbin \"a.bin\"\n";
        assert_eq!(
            definitions(text).unwrap(),
            [("Z", "z.bin", 6), ("A", "a.bin", 8)]
        );
        assert_eq!(definitions("").unwrap(), []);
    }

    #[test]
    fn a_quoted_empty_path_is_syntax_not_semantics() {
        assert_eq!(definitions("A::\n.incbin \"\"\n").unwrap(), [("A", "", 2)]);
    }

    #[test]
    fn malformed_definitions_are_refused_at_their_line() {
        for (text, line, detail) in [
            ("A::\nB::\n.incbin \"x.bin\"\n", 1, "`A` has no `.incbin`"),
            (
                "A::\n.incbin \"x.bin\"\nA::\n.incbin \"y.bin\"\n",
                3,
                "duplicate label `A`",
            ),
            (".incbin \"x.bin\"\n", 1, "`.incbin` without a label"),
            ("A::\n.incbin x.bin\n", 2, "`.incbin` takes one quoted path"),
            (
                "A::\n.incbin \"x.bin\" \"y.bin\"\n",
                2,
                "`.incbin` takes one quoted path",
            ),
            ("A::\n.word 1\n", 2, "unexpected statement `.word 1`"),
            ("A::\n", 1, "`A` has no `.incbin`"),
            (
                "A::\n.incbin \"x.bin\"\n.incbin \"y.bin\"\n",
                3,
                "`.incbin` without a label",
            ),
        ] {
            assert_eq!(
                definitions(text),
                Err((line, detail.to_owned())),
                "{text:?}"
            );
        }
    }

    #[test]
    fn the_parser_stops_after_a_fault_or_the_end() {
        let mut parser = Parser::new("A::\n.word 1\nB::\n.incbin \"b.bin\"\n");
        assert!(matches!(parser.next(), Some(Err((2, _)))));
        assert!(parser.next().is_none());

        let mut parser = Parser::new("A::\n.incbin \"a.bin\"\n");
        assert!(matches!(parser.next(), Some(Ok(_))));
        assert!(parser.next().is_none());
        assert!(parser.next().is_none());
    }
}
