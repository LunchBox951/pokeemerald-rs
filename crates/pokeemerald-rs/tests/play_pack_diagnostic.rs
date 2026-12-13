//! The Play branch's startup diagnostic, through the shipped binary.
//!
//! `$POKEEMERALD_PACK` is player-supplied, and a missing pack's diagnostic
//! quotes it. The binary fails in the title load, before it opens a window,
//! so this runs headless: it drives `main`'s own `eprintln!`, the terminal
//! boundary the escaping has to hold at.

use std::process::Command;

#[test]
fn a_missing_configured_pack_path_prints_as_one_escaped_row() {
    let output = Command::new(env!("CARGO_BIN_EXE_pokeemerald-rs"))
        .env(
            "POKEEMERALD_PACK",
            "/definitely/not\nforged: ok\u{1b}[2J\u{202e}/exist.pack",
        )
        .output()
        .expect("the binary starts");

    assert!(
        !output.status.success(),
        "a missing pack must fail the start"
    );
    let stderr = String::from_utf8(output.stderr).expect("the diagnostic is UTF-8");
    let row = stderr.strip_suffix('\n').expect("one terminated row");
    assert!(
        !row.chars().any(char::is_control) && !row.contains('\u{202e}'),
        "the diagnostic must stay one printable row: {row:?}"
    );
    assert!(
        row.contains(r"/definitely/not\nforged: ok\u{1b}[2J\u{202e}/exist.pack"),
        "the path must survive, escaped: {row}"
    );
}
