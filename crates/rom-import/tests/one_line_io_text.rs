//! The one-line contract against I/O error text, profile names, and table
//! names.

use std::error::Error;
use std::io;
use std::path::PathBuf;

use rom_import::{GbaPtr, ImportError, PartialFile, RomReader};

#[test]
fn io_error_text_and_profile_name_stay_one_line() {
    let cases = [
        ImportError::ReadFailed {
            path: PathBuf::from("rom.gba"),
            source: io::Error::other("first\nsecond\u{1b}[2K"),
        },
        ImportError::WriteFailed {
            path: PathBuf::from("out.pack"),
            partial: PartialFile::Unreadable(io::Error::other("why\nnext")),
            source: io::Error::other("first\nsecond"),
        },
        ImportError::WriteFailed {
            path: PathBuf::from("out.pack"),
            partial: PartialFile::RemovalFailed(io::Error::other("why\u{1b}[2Knext\r")),
            source: io::Error::other("first"),
        },
        ImportError::ProfileHeaderMismatch {
            profile: "name\nnext\u{1b}[2K",
        },
    ];
    let bad: Vec<String> = cases
        .iter()
        .map(ToString::to_string)
        .filter(|text| text.contains(['\n', '\r', '\u{1b}']))
        .collect();
    assert!(
        bad.is_empty(),
        "multi-line or control-bearing diagnostics: {bad:#?}"
    );
}

#[test]
fn escaped_causes_stay_legible() {
    let read = ImportError::ReadFailed {
        path: PathBuf::from("rom.gba"),
        source: io::Error::other("first\nsecond\u{1b}[2K"),
    };
    assert_eq!(
        read.to_string(),
        r"could not read ROM `rom.gba`: first\nsecond\u{1b}[2K"
    );

    let write = ImportError::WriteFailed {
        path: PathBuf::from("out.pack"),
        partial: PartialFile::RemovalFailed(io::Error::other("why\nnext")),
        source: io::Error::other("first\tsecond"),
    };
    assert_eq!(
        write.to_string(),
        r"could not write `out.pack`: first\tsecond (a partial file remains there and could not be removed: why\nnext; retry with a fresh destination name)"
    );
}

#[test]
fn escaping_the_text_leaves_the_io_error_source_whole() {
    let read = ImportError::ReadFailed {
        path: PathBuf::from("rom.gba"),
        source: io::Error::other("first\nsecond"),
    };
    let source = read.source().expect("ReadFailed carries its cause");
    assert_eq!(source.to_string(), "first\nsecond");

    let write = ImportError::WriteFailed {
        path: PathBuf::from("out.pack"),
        partial: PartialFile::Gone,
        source: io::Error::from_raw_os_error(28),
    };
    let io_source = write
        .source()
        .and_then(|source| source.downcast_ref::<io::Error>())
        .expect("WriteFailed carries the io::Error itself");
    assert_eq!(io_source.raw_os_error(), Some(28));
}

#[test]
fn nested_pack_and_animation_error_text_stays_one_line() {
    let cases = [
        ImportError::PackWrite(pack_format::PackWriteError::DuplicateId(
            "first\nsecond\u{1b}[2K".into(),
        )),
        ImportError::BattleAnimation {
            id: "anim",
            source: assets::BattleAnimationError::DuplicateSymbol("first\nsecond\u{1b}[2K".into()),
        },
    ];
    let bad: Vec<String> = cases
        .iter()
        .map(ToString::to_string)
        .filter(|text| text.chars().any(char::is_control))
        .collect();
    assert!(
        bad.is_empty(),
        "multi-line or control-bearing diagnostics: {bad:#?}"
    );
}

#[test]
fn a_table_name_is_escaped_and_an_ordinary_one_prints_unchanged() {
    let reader = RomReader::new(&[]);
    let message = |table| {
        reader
            .table_entry(table, GbaPtr::AT_BASE, 0, 0, 1)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        message("a\nb\u{1b}[2K"),
        r"index 0 is past the end of table `a\nb\u{1b}[2K` (0 entries)"
    );
    assert_eq!(
        message("gMonFrontPicTable"),
        "index 0 is past the end of table `gMonFrontPicTable` (0 entries)"
    );
}
