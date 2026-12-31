//! Intro speech (upstream `data/text/birch_speech.inc` and `src/strings.c`).
//!
//! Emits one raw pack entry, `intro-speech/table`, in the schema
//! [`assets::pack::IntroSpeechError`] guards: the eight messages the new-game
//! intro displays. Seven are assembler `.string` labels in
//! `data/text/birch_speech.inc`, mapped to charmap bytes through the checkout's
//! own `charmap.txt` the way `tools/preproc` maps them; the `$` ends each
//! string, so no terminator is appended. The eighth is the C `_()` definition
//! [`C_LABEL`] in `src/strings.c`, mapped the same way with the `_()`
//! terminator appended. Control codes and the `{PLAYER}` placeholder stay
//! tokens; no name is substituted. Nothing is compiled or executed, and no
//! other label or definition in either file is read into the pack.

use std::path::Path;

use assets::pack::IntroSpeechError;
use assets::{IntroSpeechTable, INTRO_SPEECH_COUNT, INTRO_SPEECH_LABELS};
use pack_format::PackWriter;

use super::text_source::{parse_assembly_strings, parse_definitions, tokenize, Charmap, Fault};
use super::{read_text, ExtractError};

const PACK_ID: &str = "intro-speech/table";
const CHARMAP_PATH: &str = "charmap.txt";
const SPEECH_PATH: &str = "data/text/birch_speech.inc";
const STRINGS_PATH: &str = "src/strings.c";
/// The one message defined in `src/strings.c`; the rest are assembly labels.
const C_LABEL: &str = "gText_ThisIsAPokemon";
const EOS: u8 = 0xFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum File {
    Charmap,
    Speech,
    Strings,
}

impl File {
    const fn path(self) -> &'static str {
        match self {
            Self::Charmap => CHARMAP_PATH,
            Self::Speech => SPEECH_PATH,
            Self::Strings => STRINGS_PATH,
        }
    }
}

type Located<T> = Result<T, (File, Fault)>;

fn at(file: File) -> impl FnOnce(Fault) -> (File, Fault) {
    move |fault| (file, fault)
}

/// Extracts the intro-speech table from the checkout.
pub(super) fn extract_intro_speech(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let charmap = read_text(&upstream.join(CHARMAP_PATH))?;
    let speech = read_text(&upstream.join(SPEECH_PATH))?;
    let strings = read_text(&upstream.join(STRINGS_PATH))?;
    let bytes = build(&charmap, &speech, &strings).map_err(|(file, fault)| {
        ExtractError::IntroSpeechSource {
            path: upstream.join(file.path()),
            line: fault.line,
            detail: fault.detail,
        }
    })?;
    writer.push(pack_format::raw_entry(PACK_ID.to_owned(), bytes));
    Ok(())
}

/// The file a schema failure on the message at `position` is attributed to.
fn file_of(position: usize) -> File {
    if INTRO_SPEECH_LABELS[position] == C_LABEL {
        File::Strings
    } else {
        File::Speech
    }
}

fn schema_fault(error: IntroSpeechError) -> (File, Fault) {
    let file = match error {
        IntroSpeechError::MalformedString { position, .. }
        | IntroSpeechError::MissingPlayerPlaceholder { position }
        | IntroSpeechError::MissingLabel { position }
        | IntroSpeechError::DuplicateLabel { position } => file_of(position),
        _ => File::Speech,
    };
    (file, Fault::new(0, error))
}

fn build(charmap: &str, speech: &str, strings: &str) -> Located<Vec<u8>> {
    let charmap = Charmap::parse(charmap).map_err(at(File::Charmap))?;

    let assembly_labels: Vec<&str> = INTRO_SPEECH_LABELS
        .into_iter()
        .filter(|label| *label != C_LABEL)
        .collect();
    let texts =
        parse_assembly_strings(speech, &charmap, &assembly_labels).map_err(at(File::Speech))?;

    let tokens = tokenize(strings).map_err(at(File::Strings))?;
    let definitions = parse_definitions(&tokens).map_err(at(File::Strings))?;
    let (body, line) = definitions.get(C_LABEL).ok_or_else(|| {
        (
            File::Strings,
            Fault::new(0, format!("symbol `{C_LABEL}` has no definition")),
        )
    })?;
    let mut c_stream = charmap.convert(body, *line).map_err(at(File::Strings))?;
    c_stream.push(EOS);

    let mut streams: Vec<(&str, &[u8])> = Vec::with_capacity(INTRO_SPEECH_COUNT);
    for label in INTRO_SPEECH_LABELS {
        let stream = if label == C_LABEL {
            c_stream.as_slice()
        } else {
            texts
                .get(label)
                .expect("the parser returns every requested label")
                .as_slice()
        };
        streams.push((label, stream));
    }
    let table = IntroSpeechTable::from_entries(streams).map_err(schema_fault)?;
    Ok(table.encode())
}

#[cfg(test)]
mod tests;
