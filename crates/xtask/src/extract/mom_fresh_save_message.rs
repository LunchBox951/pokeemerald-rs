//! Mom's fresh-save message (upstream
//! `data/maps/LittlerootTown_BrendansHouse_1F/scripts.inc`).
//!
//! Emits one raw pack entry, `mom-fresh-save-message/table`, in the schema
//! [`assets::pack::MomFreshSaveMessageError`] guards: the one text label
//! [`assets::MOM_FRESH_SAVE_MESSAGE_LABEL`] names. The text is an assembler
//! `.string` label, mapped to charmap bytes through the checkout's own
//! `charmap.txt` the way `tools/preproc` maps it; the `$` ends the string, so
//! no terminator is appended, and the player placeholder stays a token.
//! Nothing is compiled or executed, and no other label in the file is read
//! into the pack.

use std::path::Path;

use assets::pack::MomFreshSaveMessageError;
use assets::{MomFreshSaveMessage, MOM_FRESH_SAVE_MESSAGE_LABEL};
use pack_format::PackWriter;

use super::text_source::{parse_assembly_strings, Charmap, Fault};
use super::{read_text, ExtractError};

const PACK_ID: &str = "mom-fresh-save-message/table";
const CHARMAP_PATH: &str = "charmap.txt";
const SCRIPTS_PATH: &str = "data/maps/LittlerootTown_BrendansHouse_1F/scripts.inc";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum File {
    Charmap,
    Scripts,
}

impl File {
    const fn path(self) -> &'static str {
        match self {
            Self::Charmap => CHARMAP_PATH,
            Self::Scripts => SCRIPTS_PATH,
        }
    }
}

type Located<T> = Result<T, (File, Fault)>;

fn at(file: File) -> impl FnOnce(Fault) -> (File, Fault) {
    move |fault| (file, fault)
}

/// Extracts Mom's fresh-save message record from the checkout.
pub(super) fn extract_mom_fresh_save_message(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let charmap = read_text(&upstream.join(CHARMAP_PATH))?;
    let scripts = read_text(&upstream.join(SCRIPTS_PATH))?;
    let bytes = build(&charmap, &scripts).map_err(|(file, fault)| {
        ExtractError::MomFreshSaveMessageSource {
            path: upstream.join(file.path()),
            line: fault.line,
            detail: fault.detail,
        }
    })?;
    writer.push(pack_format::raw_entry(PACK_ID.to_owned(), bytes));
    Ok(())
}

fn build(charmap: &str, scripts: &str) -> Located<Vec<u8>> {
    let charmap = Charmap::parse(charmap).map_err(at(File::Charmap))?;
    let texts = parse_assembly_strings(scripts, &charmap, &[MOM_FRESH_SAVE_MESSAGE_LABEL])
        .map_err(at(File::Scripts))?;
    let stream = texts
        .get(MOM_FRESH_SAVE_MESSAGE_LABEL)
        .expect("the parser returns every requested label");
    let message = MomFreshSaveMessage::from_stream(stream)
        .map_err(|e: MomFreshSaveMessageError| (File::Scripts, Fault::new(0, e)))?;
    Ok(message.encode())
}

#[cfg(test)]
mod tests;
