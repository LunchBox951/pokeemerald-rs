//! `sound/voice_groups.inc`: the linked order of voicegroup includes and the
//! statements that break byte adjacency between them.

/// The quoted path of a statement that is exactly one `.include`; any other
/// operand text after the closing quote may emit bytes, so it has no path.
fn parse_include_path(statement: &str) -> Option<&str> {
    let operands = statement.strip_prefix(".include")?.trim_start();
    let quoted_path = operands.strip_prefix('"')?;
    let closing_quote = quoted_path.find('"')?;
    quoted_path[closing_quote + 1..]
        .trim()
        .is_empty()
        .then(|| &quoted_path[..closing_quote])
}

/// Splits a line into its `;`-separated statements, dropping any `@` comment.
/// A `;` or `@` inside a quoted string is not a delimiter. As in GNU as, a
/// backslash inside a string escapes the next character, so `\"` does not end
/// the string and `\\` leaves the following quote as the closing one.
fn split_statements(line: &str) -> Vec<&str> {
    let mut statements = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                statements.push(&line[start..index]);
                start = index + 1;
            }
            '@' if !quoted => {
                statements.push(&line[start..index]);
                start = line.len();
                break;
            }
            _ => {}
        }
    }
    statements.push(&line[start..]);
    statements
        .into_iter()
        .map(str::trim)
        .filter(|statement| !statement.is_empty())
        .collect()
}

/// Parses `sound/voice_groups.inc` into its linked order, in file order.
///
/// Only blank lines, `@` comments and well-formed `sound/voicegroups/`
/// includes are known to emit nothing between their neighbours. Every other
/// statement -- a non-voicegroup include, a byte-emitting directive such as
/// `.byte` or `.space`, or anything unrecognised -- becomes
/// [`LinkOrderItem::Foreign`], so the voicegroups on either side of it are
/// never treated as byte-adjacent. Each `;`-separated statement is classified
/// on its own, so an include sharing a line with another statement still
/// appears in the order.
pub(in crate::extract::voicegroups) fn parse_link_order(text: &str) -> Vec<LinkOrderItem> {
    const VOICEGROUP_INCLUDE_PREFIX: &str = "sound/voicegroups/";
    text.lines()
        .flat_map(split_statements)
        .map(|statement| {
            match parse_include_path(statement)
                .and_then(|path| path.strip_prefix(VOICEGROUP_INCLUDE_PREFIX))
            {
                Some(relative) => LinkOrderItem::VoiceGroup(relative.to_owned()),
                None => LinkOrderItem::Foreign,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::extract::voicegroups) enum LinkOrderItem {
    /// A `sound/voicegroups/<relative>` include -- carries `<relative>`.
    VoiceGroup(String),
    /// Any other non-comment statement, which may emit bytes and so breaks
    /// voicegroup adjacency.
    Foreign,
}
