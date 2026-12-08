//! Trainer defeat speeches (upstream `data/text/trainers.inc` and
//! `data/maps/Route103/scripts.inc`).
//!
//! Emits one raw pack entry, `trainer-defeat-speech/table`, in the schema
//! [`assets::pack::TrainerDefeatSpeechError`] guards: the defeat text of each
//! [`TrainerDefeatSpeechContext`]. Each context's label is the defeat operand of
//! the first `trainerbattle*` command of the script or scripts that start its
//! fight, read from `scripts.inc`, not derived from the label's spelling; the
//! three starter scripts of a rival must name the same label. The texts are
//! assembler `.string` labels, mapped to charmap bytes through the checkout's
//! own `charmap.txt` the way `tools/preproc` maps them. The `$` ends each
//! string, so no terminator is appended. Nothing is compiled or executed, and
//! no other script or label is read into the pack.
//!
//! A text is looked up only in the file that holds its context's text today
//! (`source_of`): a script retargeted to a label in the other file is refused
//! as a missing label.

use std::path::Path;

use assets::pack::TrainerDefeatSpeechError;
use assets::{TrainerDefeatSpeechContext, TrainerDefeatSpeechTable, TRAINER_DEFEAT_SPEECH_COUNT};
use pack_format::PackWriter;

use super::text_source::{parse_assembly_strings, Charmap, Fault};
use super::{read_text, ExtractError};

const PACK_ID: &str = "trainer-defeat-speech/table";
const CHARMAP_PATH: &str = "charmap.txt";
const TRAINERS_PATH: &str = "data/text/trainers.inc";
const ROUTE_103_PATH: &str = "data/maps/Route103/scripts.inc";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum File {
    Charmap,
    Trainers,
    Route103,
}

impl File {
    const fn path(self) -> &'static str {
        match self {
            Self::Charmap => CHARMAP_PATH,
            Self::Trainers => TRAINERS_PATH,
            Self::Route103 => ROUTE_103_PATH,
        }
    }
}

type Located<T> = Result<T, (File, Fault)>;

fn at(file: File) -> impl FnOnce(Fault) -> (File, Fault) {
    move |fault| (file, fault)
}

/// The file defining a context's label: the two rival texts are script-local.
const fn source_of(context: TrainerDefeatSpeechContext) -> File {
    match context {
        TrainerDefeatSpeechContext::Route103May | TrainerDefeatSpeechContext::Route103Brendan => {
            File::Route103
        }
        _ => File::Trainers,
    }
}

/// The scripts whose first command names a context's defeat text, all in
/// `Route103/scripts.inc` (the `Route102_` rematch scripts included).
const fn scripts_of(context: TrainerDefeatSpeechContext) -> &'static [&'static str] {
    match context {
        TrainerDefeatSpeechContext::Route103Daisy => &["Route103_EventScript_Daisy"],
        TrainerDefeatSpeechContext::Route103Amy => &["Route103_EventScript_Amy"],
        TrainerDefeatSpeechContext::Route103Liv => &["Route103_EventScript_Liv"],
        TrainerDefeatSpeechContext::Route103AmyRematch => &["Route102_EventScript_AmyRematch"],
        TrainerDefeatSpeechContext::Route103LivRematch => &["Route102_EventScript_LivRematch"],
        TrainerDefeatSpeechContext::Route103Andrew => &["Route103_EventScript_Andrew"],
        TrainerDefeatSpeechContext::Route103Miguel => &["Route103_EventScript_Miguel"],
        TrainerDefeatSpeechContext::Route103MiguelRematch => {
            &["Route103_EventScript_MiguelRematch"]
        }
        TrainerDefeatSpeechContext::Route103Pete => &["Route103_EventScript_Pete"],
        TrainerDefeatSpeechContext::Route103Isabelle => &["Route103_EventScript_Isabelle"],
        TrainerDefeatSpeechContext::Route103Rhett => &["Route103_EventScript_Rhett"],
        TrainerDefeatSpeechContext::Route103Marcos => &["Route103_EventScript_Marcos"],
        TrainerDefeatSpeechContext::Route103May => &[
            "Route103_EventScript_StartMayBattleTreecko",
            "Route103_EventScript_StartMayBattleTorchic",
            "Route103_EventScript_StartMayBattleMudkip",
        ],
        TrainerDefeatSpeechContext::Route103Brendan => &[
            "Route103_EventScript_StartBrendanBattleTreecko",
            "Route103_EventScript_StartBrendanBattleTorchic",
            "Route103_EventScript_StartBrendanBattleMudkip",
        ],
    }
}

/// Extracts the trainer defeat-speech table from the checkout.
pub(super) fn extract_trainer_defeat_speech(
    upstream: &Path,
    writer: &mut PackWriter,
) -> Result<(), ExtractError> {
    let charmap = read_text(&upstream.join(CHARMAP_PATH))?;
    let trainers = read_text(&upstream.join(TRAINERS_PATH))?;
    let route_103 = read_text(&upstream.join(ROUTE_103_PATH))?;
    let bytes = build(&charmap, &trainers, &route_103).map_err(|(file, fault)| {
        ExtractError::TrainerDefeatSpeechSource {
            path: upstream.join(file.path()),
            line: fault.line,
            detail: fault.detail,
        }
    })?;
    writer.push(pack_format::raw_entry(PACK_ID.to_owned(), bytes));
    Ok(())
}

/// A script's first command: where it is and the defeat label it names.
#[derive(Clone, Copy)]
struct Resolved<'a> {
    line: usize,
    label: &'a str,
}

/// The defeat-text operand of a script's first command, with the operand counts
/// of the `trainerbattle_*` macros in `asm/macros/event.inc`.
fn defeat_operand<'a>(command: &'a str, script: &str, line: usize) -> Result<&'a str, Fault> {
    let (name, operands) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    // The defeat operand's index and the accepted operand counts.
    let (index, min, max) = match name {
        "trainerbattle_single" => (2, 3, 5),
        "trainerbattle_double" => (2, 4, 6),
        "trainerbattle_rematch" => (2, 3, 3),
        "trainerbattle_rematch_double" => (2, 4, 4),
        "trainerbattle_no_intro" => (1, 2, 2),
        _ => {
            return Err(Fault::new(
                line,
                format!("`{script}` does not start with a supported trainerbattle command"),
            ))
        }
    };
    let operands: Vec<&str> = operands.split(',').map(str::trim).collect();
    let malformed = || Fault::new(line, format!("`{script}` has malformed `{name}` operands"));
    if !(min..=max).contains(&operands.len()) || operands.iter().any(|operand| operand.is_empty()) {
        return Err(malformed());
    }
    let label = operands[index];
    let mut chars = label.chars();
    let identifier = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if identifier {
        Ok(label)
    } else {
        Err(malformed())
    }
}

/// The defeat label of the first command of each script in `scripts`.
fn script_labels<'a>(route_103: &'a str, scripts: &[&str]) -> Result<Vec<Resolved<'a>>, Fault> {
    let mut defined: Vec<Option<usize>> = vec![None; scripts.len()];
    let mut resolved: Vec<Option<Resolved<'a>>> = vec![None; scripts.len()];
    let mut current: Option<usize> = None;
    for (index, raw) in route_103.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.split('@').next().unwrap_or_default().trim();
        if let Some(label) = trimmed
            .strip_suffix("::")
            .or_else(|| trimmed.strip_suffix(':'))
        {
            current = scripts.iter().position(|script| *script == label);
            if let Some(position) = current {
                if defined[position].replace(line).is_some() {
                    return Err(Fault::new(line, format!("`{label}` is defined twice")));
                }
            }
            continue;
        }
        let Some(position) = current else { continue };
        if trimmed.is_empty() || resolved[position].is_some() {
            continue;
        }
        let label = defeat_operand(trimmed, scripts[position], line)?;
        resolved[position] = Some(Resolved { line, label });
    }
    scripts
        .iter()
        .zip(defined.into_iter().zip(resolved))
        .map(|(script, (defined, resolved))| match (defined, resolved) {
            (None, _) => Err(Fault::new(0, format!("`{script}` is not defined"))),
            (Some(line), None) => Err(Fault::new(line, format!("`{script}` has no command"))),
            (Some(_), Some(resolved)) => Ok(resolved),
        })
        .collect()
}

/// The defeat label of every context, in ID order.
fn defeat_labels(route_103: &str) -> Result<[&str; TRAINER_DEFEAT_SPEECH_COUNT], Fault> {
    let scripts: Vec<&str> = TrainerDefeatSpeechContext::ALL
        .into_iter()
        .flat_map(|context| scripts_of(context).iter().copied())
        .collect();
    let mut resolved = script_labels(route_103, &scripts)?.into_iter();
    let mut labels = [""; TRAINER_DEFEAT_SPEECH_COUNT];
    for context in TrainerDefeatSpeechContext::ALL {
        let mut agreed: Option<(&str, &str)> = None;
        for script in scripts_of(context) {
            let found = resolved.next().expect("one label per script");
            match agreed {
                Some((first_script, first)) if first != found.label => {
                    return Err(Fault::new(
                        found.line,
                        format!(
                            "`{script}` names defeat text `{}` but `{first_script}` names `{first}`",
                            found.label
                        ),
                    ));
                }
                Some(_) => {}
                None => agreed = Some((script, found.label)),
            }
        }
        labels[usize::from(context.id())] = agreed.expect("every context has a script").1;
    }
    Ok(labels)
}

fn build(charmap: &str, trainers: &str, route_103: &str) -> Located<Vec<u8>> {
    let charmap = Charmap::parse(charmap).map_err(at(File::Charmap))?;
    let labels = defeat_labels(route_103).map_err(at(File::Route103))?;
    let labels_in = |file: File| -> Vec<&str> {
        TrainerDefeatSpeechContext::ALL
            .into_iter()
            .filter(|context| source_of(*context) == file)
            .map(|context| labels[usize::from(context.id())])
            .collect()
    };
    let from_trainers = parse_assembly_strings(trainers, &charmap, &labels_in(File::Trainers))
        .map_err(at(File::Trainers))?;
    let from_route_103 = parse_assembly_strings(route_103, &charmap, &labels_in(File::Route103))
        .map_err(at(File::Route103))?;

    let mut streams = Vec::with_capacity(TrainerDefeatSpeechContext::ALL.len());
    for context in TrainerDefeatSpeechContext::ALL {
        let source = if source_of(context) == File::Route103 {
            &from_route_103
        } else {
            &from_trainers
        };
        let stream = source
            .get(labels[usize::from(context.id())])
            .expect("the parser returns every requested label");
        streams.push((context.id(), stream.as_slice()));
    }
    let table = TrainerDefeatSpeechTable::from_entries(streams).map_err(|e| {
        let file = match e {
            TrainerDefeatSpeechError::MalformedString { id, .. } => TrainerDefeatSpeechContext::ALL
                .get(usize::from(id))
                .map_or(File::Trainers, |context| source_of(*context)),
            _ => File::Trainers,
        };
        (file, Fault::new(0, e))
    })?;
    Ok(table.encode())
}

#[cfg(test)]
mod tests;
