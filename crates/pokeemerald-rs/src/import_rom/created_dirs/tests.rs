use std::fs;
use std::path::PathBuf;

use super::super::tests::TempDir;
#[cfg(unix)]
use super::super::tests::{
    fill_descriptor_table_leaving, in_descriptor_pressure_child, run_under_descriptor_pressure,
};
use super::*;

#[cfg(unix)]
mod acquisition;
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod claim_seams;
mod creation;
#[cfg(unix)]
mod durability;
#[cfg(unix)]
mod final_name;
#[cfg(unix)]
mod final_name_rollback;
// Takes back levels it claimed; a target without a no-replace rename records none.
// With no record there is no quarantine and no no-room take-back to observe.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod no_room;
#[cfg(unix)]
mod owner_access_restore;
#[cfg(unix)]
mod permissions;
#[cfg(unix)]
mod quarantine;
#[cfg(unix)]
mod races;
#[cfg(unix)]
mod report;
// Restores levels it took back; a target without a no-replace rename records none.
// With no record nothing is captured, so no capture can need restoring.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod restore;
// Reports levels it took back; a target without a no-replace rename records none.
// With no record there is no level, capture or quarantine to report.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod unexamined;

#[cfg(unix)]
fn entry_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Writes `keep` into the level captured in the quarantine `held`, as a
/// writer that fills the level after rollback moved it there would.
#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn write_into_capture(held: std::os::fd::BorrowedFd<'_>) {
    use std::io::Write as _;
    let keep = rustix::fs::openat(
        held,
        format!("{}/keep", super::take_back::QUARANTINE_ENTRY),
        rustix::fs::OFlags::WRONLY | rustix::fs::OFlags::CREATE | rustix::fs::OFlags::EXCL,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .unwrap();
    fs::File::from(keep).write_all(b"x").unwrap();
}

#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
const ROLLBACK_STDERR_CHILD: &str = "POKEEMERALD_IMPORT_ROLLBACK_STDERR_CHILD";

/// Whether this process is the child [`rerun_alone_for_stderr`] spawned.
#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn in_rollback_stderr_child() -> bool {
    std::env::var_os(ROLLBACK_STDERR_CHILD).is_some()
}

/// Reruns the test at `test_path` alone in a child, fails unless it passes
/// there, and returns the child's stderr, where rollback warns.
#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn rerun_alone_for_stderr(test_path: &str) -> String {
    let exe = std::env::current_exe().unwrap();
    let output = std::process::Command::new(exe)
        .args([test_path, "--exact", "--nocapture"])
        .env(ROLLBACK_STDERR_CHILD, "1")
        .output()
        .unwrap();
    child_stderr(&output)
}

/// [`rerun_alone_for_stderr`] with the child's soft `RLIMIT_NOFILE` lowered
/// to 64, for a test that fills its descriptor table with
/// [`fill_descriptor_table_leaving`] and so must not do so in the shared
/// test process. Only the Linux and Android race tests need it.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn rerun_alone_for_stderr_under_descriptor_pressure(test_path: &str) -> String {
    let exe = std::env::current_exe().unwrap();
    let output = std::process::Command::new("bash")
        .arg("-c")
        .arg(r#"ulimit -Sn 64 && exec "$0" "$1" --exact --nocapture"#)
        .arg(exe)
        .arg(test_path)
        .env(ROLLBACK_STDERR_CHILD, "1")
        .output()
        .unwrap();
    child_stderr(&output)
}

/// The stderr of a child that must have passed its one test.
#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn child_stderr(output: &std::process::Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        stdout.contains("1 passed"),
        "child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    stderr
}

/// The path a `<lead><path><tail>` line in `stderr` names.
#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn warned_path<'a>(stderr: &'a str, lead: &str, tail: &str) -> &'a str {
    stderr
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix(lead)?;
            rest.find(tail).map(|end| &rest[..end])
        })
        .unwrap_or_else(|| panic!("no {lead:?}...{tail:?} line; stderr:\n{stderr}"))
}

/// Asserts `warned` is the path the child printed on its `marker` line,
/// as recorded or made canonical: Linux reports it through `/proc`, which
/// resolves symlinks, elsewhere it is the recorded path, which may run
/// through one (macOS's `/var`).
#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn assert_names_marked_path(stderr: &str, warned: &str, marker: &str) {
    let line = stderr
        .lines()
        .find_map(|line| line.strip_prefix(marker))
        .unwrap_or_else(|| panic!("no {marker:?} line; stderr:\n{stderr}"));
    let (recorded, canonical) = line.split_once(" | ").expect("recorded | canonical");
    assert!(
        warned == recorded || warned == canonical,
        "warned {warned:?}, expected {recorded:?} or {canonical:?}"
    );
}

/// Prints `path` after `marker` as recorded and canonical, for
/// [`assert_names_marked_path`] in the parent.
#[cfg(unix)]
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn mark_path(marker: &str, path: &std::path::Path) {
    eprintln!(
        "{marker}{} | {}",
        path.display(),
        fs::canonicalize(path).unwrap().display()
    );
}
