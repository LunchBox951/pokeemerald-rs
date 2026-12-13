//! `pokeemerald-rs` binary entry point (I-1 boot shell; I-2 real title
//! screen; S-4 `--import-rom`).
//!
//! Loads the real title screen from the installed asset pack, opens the
//! game window, and drives the frame loop at the GBA's
//! real ~59.73 Hz cadence -- see [`pokeemerald_rs::App`] for the owned shell
//! `main` delegates to (`main` stays thin `(oop-boundaries)`) and the
//! library crate root (`src/lib.rs`) for why `App` lives there rather than
//! here.
//!
//! [`cli`] parses the one flag this binary takes. `--import-rom <path>`
//! builds the asset pack from the player's own Pokemon Emerald (US) ROM
//! ([`pokeemerald_rs::import_rom`]) and exits without opening a window;
//! `--help` prints [`cli::USAGE`]; anything else plays the game.
//!
//! No pack yet? `App::new` fails with a clean diagnostic (naming both
//! `--import-rom` for players and `./init.sh`/`cargo xtask extract` for
//! developers) printed by
//! this `main`, not a panic -- see [`pokeemerald_rs::app::AppError`].
//!
//! Everything past the title screen -- scene flow, battles, saving,
//! audio -- lives behind [`pokeemerald_rs::App`]; `main` only constructs
//! it and pumps frames. The live status write-up for each subsystem is
//! its crate root's `//!` doc (`src/lib.rs` here, and each subsystem
//! crate's own), per `AGENTS.md`; this entry-point overview deliberately
//! does not restate it.
//!
//! **The window is manual-run only**: CI is headless, so no test opens it.
//! The library crate's headless glue is unit-tested, and `xtask`'s
//! `e2e --suite smoke` run drives `App::new_headless` in-process (F-3, V-1);
//! that constructor always uses the I-1 synthetic scene, never the real
//! title screen (see `pokeemerald_rs::app`'s module docs). Two test groups run
//! under `cargo test --workspace` without a window: [`cli`]'s parse tests,
//! as this target's unit tests, and `tests/play_pack_diagnostic.rs`, which
//! runs this binary against a missing pack, where the title load fails
//! before any window opens, and checks that the printed diagnostic is one
//! escaped row. Verify the real windowed shell locally with:
//!
//! ```sh
//! cargo xtask extract   # once, after ./init.sh
//! cargo run --release -p pokeemerald-rs
//! ```
//!
//! which opens a window presenting the real title screen at ~59.73 Hz.
//! Close the window or press Escape to exit cleanly.

use std::process::ExitCode;

use pokeemerald_rs::App;

mod cli;

use cli::Command;

fn main() -> ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let command = match cli::parse(&args) {
        Ok(command) => command,
        Err(err) => {
            eprintln!("pokeemerald-rs: {err}");
            return ExitCode::FAILURE;
        }
    };

    match command {
        // Help is what was asked for, so delivering it is success.
        Command::Help => {
            println!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Command::ImportRom { path } => match pokeemerald_rs::import_rom(&path) {
            Ok(outcome) => {
                println!("{outcome}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("pokeemerald-rs: {err}");
                ExitCode::FAILURE
            }
        },
        Command::Play => match App::new("pokeemerald-rs").and_then(|mut app| app.run()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("pokeemerald-rs: {}", err.terminal_row());
                ExitCode::FAILURE
            }
        },
    }
}
