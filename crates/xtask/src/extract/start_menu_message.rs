//! Start-menu messages (upstream `data/text/save.inc` and `src/strings.c`).
//!
//! Emits one raw pack entry, `start-menu-message/table`, in the schema
//! [`assets::pack::StartMenuMessageError`] guards: the twelve messages of the
//! fixed [`StartMenuMessage`] inventory. Each is mapped to charmap bytes through
//! the checkout's own `charmap.txt` the way `tools/preproc` maps it. The six
//! save labels are assembler `.string` labels whose explicit `$` ends the
//! string; the six mail symbols are `_()` definitions to which the terminator
//! is appended. Nothing is compiled or executed, and no other label or
//! definition in either file is read into the pack.

use std::path::Path;

use assets::pack::{StartMenuMessage, StartMenuMessageError, StartMenuMessageTable};
use pack_format::PackWriter;

use super::text_source::{parse_assembly_strings, parse_definitions, tokenize, Charmap, Fault};
use super::{read_text, ExtractError};

const PACK_ID: &str = "start-menu-message/table";
const CHARMAP_PATH: &str = "charmap.txt";
const SAVE_PATH: &str = "data/text/save.inc";
const STRINGS_PATH: &str = "src/strings.c";
const EOS: u8 = 0xFF;

/// The messages `data/text/save.inc` defines; the rest are in `src/strings.c`.
const SAVE_MESSAGES: [StartMenuMessage; 6] = [
    StartMenuMessage::AlreadySavedFile,
    StartMenuMessage::ConfirmSave,
    StartMenuMessage::DifferentSaveFile,
    StartMenuMessage::PlayerSavedGame,
    StartMenuMessage::SaveError,
    StartMenuMessage::SavingDontTurnOff,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum File {
    Charmap,
    Save,
    Strings,
}

impl File {
    const fn path(self) -> &'static str {
        match self {
            Self::Charmap => CHARMAP_PATH,
            Self::Save => SAVE_PATH,
            Self::Strings => STRINGS_PATH,
        }
    }
}

type Located<T> = Result<T, (File, Fault)>;

fn at(file: File) -> impl FnOnce(Fault) -> (File, Fault) {
    move |fault| (file, fault)
}

/// Extracts the start-menu message table from the checkout.
pub(super) fn extract_start_menu_message(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let charmap = read_text(&upstream.join(CHARMAP_PATH))?;
    let save = read_text(&upstream.join(SAVE_PATH))?;
    let strings = read_text(&upstream.join(STRINGS_PATH))?;
    let bytes = build(&charmap, &save, &strings).map_err(|(file, fault)| {
        ExtractError::StartMenuMessageSource {
            path: upstream.join(file.path()),
            line: fault.line,
            detail: fault.detail,
        }
    })?;
    writer.push(pack_format::raw_entry(PACK_ID.to_owned(), bytes));
    Ok(())
}

fn build(charmap: &str, save: &str, strings: &str) -> Located<Vec<u8>> {
    let charmap = Charmap::parse(charmap).map_err(at(File::Charmap))?;

    let save_symbols: Vec<&str> = SAVE_MESSAGES.iter().map(|m| m.symbol()).collect();
    let save_texts =
        parse_assembly_strings(save, &charmap, &save_symbols).map_err(at(File::Save))?;

    let tokens = tokenize(strings).map_err(at(File::Strings))?;
    let definitions = parse_definitions(&tokens).map_err(at(File::Strings))?;

    let mut streams = Vec::with_capacity(StartMenuMessage::ALL.len());
    for message in StartMenuMessage::ALL {
        let symbol = message.symbol();
        let bytes = if SAVE_MESSAGES.contains(&message) {
            save_texts
                .get(symbol)
                .expect("the parser returns every requested label")
                .clone()
        } else {
            let (body, line) = definitions.get(symbol).ok_or_else(|| {
                (
                    File::Strings,
                    Fault::new(0, format!("symbol `{symbol}` has no definition")),
                )
            })?;
            let mut bytes = charmap.convert(body, *line).map_err(at(File::Strings))?;
            bytes.push(EOS);
            bytes
        };
        streams.push((symbol, bytes));
    }
    let table = StartMenuMessageTable::from_entries(
        streams
            .iter()
            .map(|(symbol, bytes)| (*symbol, bytes.as_slice())),
    )
    .map_err(|e: StartMenuMessageError| {
        let file = match e {
            StartMenuMessageError::MalformedString { position, .. }
            | StartMenuMessageError::MissingPlayerPlaceholder { position }
                if SAVE_MESSAGES.contains(&StartMenuMessage::ALL[position]) =>
            {
                File::Save
            }
            _ => File::Strings,
        };
        (file, Fault::new(0, e))
    })?;
    Ok(table.encode())
}

#[cfg(test)]
mod tests;
