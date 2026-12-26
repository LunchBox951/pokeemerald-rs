//! Putting a captured level back under its name, or beside it as
//! `<name>.restored-<n>`, and reporting where a capture that stays behind is.

use super::*;

/// `dir` as a restoration warning spells it. Linux and Android read the path
/// from the held descriptor, which resolves a symlinked `TMPDIR`; elsewhere
/// the warning keeps the recorded spelling.
#[cfg(unix)]
fn warned_dir(dir: &TempDir) -> std::path::PathBuf {
    if cfg!(any(target_os = "linux", target_os = "android")) {
        fs::canonicalize(&dir.path).unwrap()
    } else {
        dir.path.clone()
    }
}

#[cfg(unix)]
#[test]
fn restore_capture_puts_contents_beside_a_retaken_name() {
    // Deterministic form of the retake race: the level sits in a quarantine
    // holding `keep`, and its name was re-created meanwhile. The capture must
    // come back beside it, not stay only under the hidden quarantine.
    let dir = TempDir::new("restore-retaken");
    let created = super::create_directories(&dir.join("new")).unwrap();
    let parent = created[0].parent.as_deref().unwrap();
    let quarantine_path = dir.join(".undo-held");
    fs::create_dir(&quarantine_path).unwrap();
    let quarantine = rustix::fs::openat(
        parent,
        ".undo-held",
        rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .unwrap();
    fs::rename(
        dir.join("new"),
        quarantine_path.join(super::take_back::QUARANTINE_ENTRY),
    )
    .unwrap();
    fs::write(
        quarantine_path
            .join(super::take_back::QUARANTINE_ENTRY)
            .join("keep"),
        b"x",
    )
    .unwrap();
    fs::create_dir(dir.join("new")).unwrap();

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &super::take_back::located_beside(parent, &created[0], std::ffi::OsStr::new(".undo-held")),
        parent,
        &created[0],
    );

    let warned = warned_dir(&dir);
    assert_eq!(
        warning.as_deref(),
        Some(
            format!(
                "warning: {} was recreated during cleanup; its contents are in {}",
                warned.join("new").display(),
                warned.join("new.restored-0").display()
            )
            .as_str()
        )
    );
    assert!(dir.join("new.restored-0").join("keep").is_file());
    assert!(!quarantine_path
        .join(super::take_back::QUARANTINE_ENTRY)
        .exists());
    assert_eq!(fs::read_dir(dir.join("new")).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn a_capture_no_name_takes_back_is_reported_at_its_exact_quarantine_path() {
    // The level's name and all sixteen `.restored-<n>` names are taken, so
    // the capture stays in the quarantine; the warning must name that exact
    // directory, not a `.undo-*` pattern among other quarantines.
    let dir = TempDir::new("restore-all-taken");
    let created = super::create_directories(&dir.join("new")).unwrap();
    let parent = created[0].parent.as_deref().unwrap();
    let quarantine_path = dir.join(".undo-held");
    fs::create_dir(&quarantine_path).unwrap();
    let quarantine = rustix::fs::openat(
        parent,
        ".undo-held",
        rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .unwrap();
    let capture = quarantine_path.join(super::take_back::QUARANTINE_ENTRY);
    fs::rename(dir.join("new"), &capture).unwrap();
    fs::write(capture.join("keep"), b"x").unwrap();
    fs::create_dir(dir.join("new")).unwrap();
    for n in 0..16 {
        fs::create_dir(dir.join(&format!("new.restored-{n}"))).unwrap();
    }
    fs::create_dir(dir.join(".undo-other")).unwrap();

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &super::take_back::located_beside(parent, &created[0], std::ffi::OsStr::new(".undo-held")),
        parent,
        &created[0],
    );

    assert!(capture.join("keep").is_file(), "the capture stays put");
    let warned = warned_dir(&dir);
    assert_eq!(
        warning.as_deref(),
        Some(
            format!(
                "warning: could not put {} back; its contents remain in {}",
                warned.join("new").display(),
                warned
                    .join(".undo-held")
                    .join(super::take_back::QUARANTINE_ENTRY)
                    .display()
            )
            .as_str()
        )
    );
}

/// Stages a capture in `<parent>/.undo-held/level` holding `keep`, with the
/// level's name and all sixteen `.restored-<n>` names taken, so
/// `restore_capture` must leave it there and report it.
#[cfg(unix)]
fn stage_unrestorable_capture(
    parent_path: &std::path::Path,
    parent: &std::os::fd::OwnedFd,
) -> std::os::fd::OwnedFd {
    let quarantine_path = parent_path.join(".undo-held");
    fs::create_dir(&quarantine_path).unwrap();
    let quarantine = rustix::fs::openat(
        parent,
        ".undo-held",
        rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .unwrap();
    let capture = quarantine_path.join(super::take_back::QUARANTINE_ENTRY);
    fs::create_dir(&capture).unwrap();
    fs::write(capture.join("keep"), b"x").unwrap();
    for n in 0..16 {
        fs::create_dir(parent_path.join(format!("new.restored-{n}"))).unwrap();
    }
    quarantine
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn a_stranded_capture_is_reported_under_its_parents_current_name() {
    // The level's parent `a` is renamed to `b` after creation; rollback acts
    // through the held parent, so the warning must name `b`, not `a`.
    let dir = TempDir::new("restore-renamed-parent");
    let created = super::create_directories(&dir.join("a").join("new")).unwrap();
    let level = created.last().unwrap();
    let parent = level.parent.as_deref().unwrap();
    fs::rename(dir.join("a"), dir.join("b")).unwrap();
    let moved = fs::canonicalize(dir.join("b")).unwrap();
    let quarantine = stage_unrestorable_capture(&moved, parent);

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &super::take_back::located_beside(parent, level, std::ffi::OsStr::new(".undo-held")),
        parent,
        level,
    );

    assert_eq!(
        warning.as_deref(),
        Some(
            format!(
                "warning: could not put {} back; its contents remain in {}",
                moved.join("new").display(),
                moved
                    .join(".undo-held")
                    .join(super::take_back::QUARANTINE_ENTRY)
                    .display()
            )
            .as_str()
        )
    );
}

#[cfg(unix)]
#[test]
fn a_cleanup_warning_keeps_a_control_character_in_a_path_on_one_line() {
    let dir = TempDir::new("restore-newline");
    let parent_path = dir.join("line\nbreak");
    fs::create_dir(&parent_path).unwrap();
    let created = super::create_directories(&parent_path.join("new")).unwrap();
    let parent = created[0].parent.as_deref().unwrap();
    let quarantine = stage_unrestorable_capture(&parent_path, parent);

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &super::take_back::located_beside(parent, &created[0], std::ffi::OsStr::new(".undo-held")),
        parent,
        &created[0],
    )
    .expect("the capture is reported");

    assert!(!warning.contains('\n'), "{warning:?}");
    assert!(warning.contains("line\\nbreak"), "{warning:?}");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn a_stranded_capture_is_reported_in_its_quarantines_current_place() {
    // The quarantine was made in `a`, so the location recorded then is
    // `a/.undo-held`; `a` is renamed to `b` before the capture is given up
    // on, and the warning must name where it is now, under `b`.
    let dir = TempDir::new("restore-renamed-quarantine-home");
    let created = super::create_directories(&dir.join("a").join("new")).unwrap();
    let level = created.last().unwrap();
    let parent = level.parent.as_deref().unwrap();
    let recorded = dir.join("a").join(".undo-held");
    fs::rename(dir.join("a"), dir.join("b")).unwrap();
    let moved = fs::canonicalize(dir.join("b")).unwrap();
    let quarantine = stage_unrestorable_capture(&moved, parent);

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &recorded,
        parent,
        level,
    );

    assert_eq!(
        warning.as_deref(),
        Some(
            format!(
                "warning: could not put {} back; its contents remain in {}",
                moved.join("new").display(),
                moved
                    .join(".undo-held")
                    .join(super::take_back::QUARANTINE_ENTRY)
                    .display()
            )
            .as_str()
        )
    );
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn a_stranded_capture_is_reported_under_the_quarantines_own_current_name() {
    // The quarantine itself, not its home, is renamed after it is made:
    // `.undo-held` becomes `.undo-moved`, and the warning must name the
    // capture under `.undo-moved`, where it is, read through the held
    // quarantine descriptor rather than rebuilt from its original name.
    let dir = TempDir::new("restore-renamed-quarantine");
    let created = super::create_directories(&dir.join("a").join("new")).unwrap();
    let level = created.last().unwrap();
    let parent = level.parent.as_deref().unwrap();
    let home = fs::canonicalize(dir.join("a")).unwrap();
    let recorded = home.join(".undo-held");
    let quarantine = stage_unrestorable_capture(&home, parent);
    fs::rename(&recorded, home.join(".undo-moved")).unwrap();

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &recorded,
        parent,
        level,
    );

    assert_eq!(
        warning.as_deref(),
        Some(
            format!(
                "warning: could not put {} back; its contents remain in {}",
                home.join("new").display(),
                home.join(".undo-moved")
                    .join(super::take_back::QUARANTINE_ENTRY)
                    .display()
            )
            .as_str()
        )
    );
}

/// Sets a capture of `name` aside in a quarantine holding `keep`, retakes
/// `name`, and puts the capture back. Returns the temp dir, the warning, and
/// the quarantine entry's path.
#[cfg(unix)]
fn restore_after_retake(label: &str, name: &str) -> (TempDir, Option<String>, std::path::PathBuf) {
    let dir = TempDir::new(label);
    let created = super::create_directories(&dir.join(name)).unwrap();
    let parent = created[0].parent.as_deref().unwrap();
    let quarantine_path = dir.join(".undo-held");
    fs::create_dir(&quarantine_path).unwrap();
    let quarantine = rustix::fs::openat(
        parent,
        ".undo-held",
        rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .unwrap();
    let capture = quarantine_path.join(super::take_back::QUARANTINE_ENTRY);
    fs::rename(dir.join(name), &capture).unwrap();
    fs::write(capture.join("keep"), b"x").unwrap();
    fs::create_dir(dir.join(name)).unwrap();

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &super::take_back::located_beside(parent, &created[0], std::ffi::OsStr::new(".undo-held")),
        parent,
        &created[0],
    );
    (dir, warning, capture)
}

/// The names in `dir` other than the retaken `name` and the quarantine.
#[cfg(unix)]
fn restored_names(dir: &TempDir, name: &str) -> Vec<std::ffi::OsString> {
    fs::read_dir(dir.join(""))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|entry| entry != name && entry != ".undo-held")
        .collect()
}

#[cfg(unix)]
#[test]
fn restore_capture_puts_back_beside_a_retaken_name_max_length_name() {
    // A valid NAME_MAX (255-byte) level name is retaken: the capture must
    // still come back beside it, under a name that fits, not stay hidden in
    // the quarantine.
    let long = "n".repeat(255);
    let (dir, warning, capture) = restore_after_retake("restore-long", &long);

    assert!(
        !capture.exists(),
        "capture stranded in quarantine: {warning:?}"
    );
    let restored = restored_names(&dir, &long);
    assert_eq!(restored.len(), 1, "{restored:?}");
    let aside = restored[0].to_str().unwrap();
    assert!(
        aside.len() <= 255 && aside.ends_with(".restored-0"),
        "{aside}"
    );
    assert!(aside.starts_with(&"n".repeat(244)), "{aside}");
    assert!(dir.join(aside).join("keep").is_file());
    let warned = warned_dir(&dir);
    assert_eq!(
        warning.as_deref(),
        Some(
            format!(
                "warning: {} was recreated during cleanup; its contents are in {}",
                warned.join(&long).display(),
                warned.join(aside).display()
            )
            .as_str()
        )
    );
}

#[cfg(unix)]
#[test]
fn a_shortened_restored_name_is_cut_at_a_character_boundary() {
    // 85 three-byte characters is 255 bytes. The room left for the original
    // is 244 bytes, which lands inside a character: the name is cut before
    // it, so the recovery name stays valid UTF-8.
    let long = "€".repeat(85);
    let (dir, warning, capture) = restore_after_retake("restore-long-utf8", &long);

    assert!(
        !capture.exists(),
        "capture stranded in quarantine: {warning:?}"
    );
    let restored = restored_names(&dir, &long);
    assert_eq!(restored.len(), 1, "{restored:?}");
    let aside = restored[0].to_str().expect("recovery name is valid UTF-8");
    assert_eq!(aside, format!("{}.restored-0", "€".repeat(81)));
    assert!(dir.join(aside).join("keep").is_file());
}

#[cfg(unix)]
#[test]
fn a_shortened_restored_name_stays_unique_among_taken_names() {
    let long = "n".repeat(255);
    let taken = format!("{}.restored-0", "n".repeat(244));
    let dir = TempDir::new("restore-long-taken");
    let created = super::create_directories(&dir.join(&long)).unwrap();
    let parent = created[0].parent.as_deref().unwrap();
    let quarantine_path = dir.join(".undo-held");
    fs::create_dir(&quarantine_path).unwrap();
    let quarantine = rustix::fs::openat(
        parent,
        ".undo-held",
        rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .unwrap();
    let capture = quarantine_path.join(super::take_back::QUARANTINE_ENTRY);
    fs::rename(dir.join(&long), &capture).unwrap();
    fs::create_dir(dir.join(&long)).unwrap();
    fs::write(dir.join(&taken), b"theirs").unwrap();

    let warning = super::take_back::restore_capture(
        std::os::fd::AsFd::as_fd(&quarantine),
        std::os::fd::AsFd::as_fd(parent),
        ".undo-held",
        &super::take_back::located_beside(parent, &created[0], std::ffi::OsStr::new(".undo-held")),
        parent,
        &created[0],
    );

    let second = format!("{}.restored-1", "n".repeat(244));
    assert!(!capture.exists(), "{warning:?}");
    assert!(dir.join(&second).is_dir());
    assert_eq!(fs::read(dir.join(&taken)).unwrap(), b"theirs");
}

/// Reruns the tests above that compare a whole warning against a fixture
/// path, with `TMPDIR` reached through a symlink.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn restoration_warnings_name_resolved_paths_under_a_symlinked_tmpdir() {
    let dir = TempDir::new("restore-symlinked-tmpdir");
    fs::create_dir(dir.join("real")).unwrap();
    let link = dir.join("link");
    std::os::unix::fs::symlink("real", &link).unwrap();
    let module = module_path!().split_once("::").unwrap().1;
    let tests = [
        "restore_capture_puts_contents_beside_a_retaken_name",
        "a_capture_no_name_takes_back_is_reported_at_its_exact_quarantine_path",
        "restore_capture_puts_back_beside_a_retaken_name_max_length_name",
    ];

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(tests.map(|test| format!("{module}::{test}")))
        .arg("--exact")
        .env("TMPDIR", &link)
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 3 passed;"),
        "child status {:?}\nstdout:\n{stdout}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}
