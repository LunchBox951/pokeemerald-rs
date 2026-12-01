//! Parser for the `Cry_*` definitions in `sound/direct_sound_data.inc`.

use std::collections::BTreeMap;

use super::super::sample_definitions::{Definition, Parser};
use super::tables::is_cry_symbol;
use super::LineError;

const CRY_DIR: &str = "sound/direct_sound_samples/cries/";
/// The pack id prefix of every cry sample, under the `DirectSound` family `CryTable` accepts.
pub(crate) const SAMPLE_ID_PREFIX: &str = "audio/sample/direct-sound/cry/";

/// One resolved `Cry_*` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CrySource {
    /// Source `.wav`, relative to the checkout root.
    pub(super) wav_path: String,
    /// The pack id of the extracted sample.
    pub(super) sample_id: String,
}

/// Validates an `.incbin` operand and derives the sample's `.wav` path and pack id from it.
///
/// Only the declared path is used; no name is inferred from the symbol or its neighbours.
fn source_of(path: &str) -> Result<CrySource, String> {
    let stem = path
        .strip_prefix(CRY_DIR)
        .and_then(|rest| rest.strip_suffix(".bin"))
        .ok_or_else(|| format!("`{path}` is not a `{CRY_DIR}<stem>.bin` path"))?;
    let valid = !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valid {
        return Err(format!("`{path}` has an invalid sample stem `{stem}`"));
    }
    Ok(CrySource {
        wav_path: format!("{CRY_DIR}{stem}.wav"),
        sample_id: format!("{SAMPLE_ID_PREFIX}{stem}"),
    })
}

/// Parses `direct_sound_data.inc` into its `Cry_*` definitions, keyed by symbol.
///
/// Every definition is checked against the shared grammar (`sample_definitions`), whatever its
/// label: a label without exactly one `.incbin "<path>"`, a repeated label, an `.incbin` with no
/// label, an operand that is not one quoted path, and any other statement are refused. Only a
/// `Cry_*` definition then has its path read as a cry sample.
pub(super) fn parse_cry_sources(text: &str) -> Result<BTreeMap<String, CrySource>, LineError> {
    let mut sources = BTreeMap::new();
    for definition in Parser::new(text) {
        let Definition { label, path, line } =
            definition.map_err(|(line, detail)| LineError::new(line, detail))?;
        if !is_cry_symbol(label) {
            continue;
        }
        let source = source_of(path).map_err(|detail| LineError::new(line, detail))?;
        sources.insert(label.to_owned(), source);
    }
    Ok(sources)
}
