//! Where the claim says a private directory it did not remove is: the warning
//! and the error name the level's parent as the destination spells it, so a
//! nested destination with repeated names still says which directory to look in.

use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::path::Path;

use super::*;

/// The name of the one private directory left in `dir`.
fn only_private_entry(dir: &Path) -> String {
    let mut entries = private_entries(dir);
    assert_eq!(entries.len(), 1, "one private directory is left in {dir:?}");
    entries.remove(0)
}

#[test]
fn a_private_directory_that_could_not_be_removed_is_warned_of_with_its_parent() {
    if !super::super::in_rollback_stderr_child() {
        let stderr = super::super::rerun_alone_for_stderr(
            "import_rom::created_dirs::tests::acquisition::diagnostics::\
             a_private_directory_that_could_not_be_removed_is_warned_of_with_its_parent",
        );
        let expected = super::super::warned_path(&stderr, "expected: ", "|end");
        assert!(
            stderr.lines().any(|line| line == expected),
            "no line {expected:?}; stderr:\n{stderr}"
        );
        return;
    }
    // Relative, so the warning must not gain the current directory.
    let dir = TempDir::new("warning-parent");
    std::env::set_current_dir(&dir.path).unwrap();
    fs::create_dir("out").unwrap();
    let parent = Path::new("out").join("x");

    // The second `x` is refused after a file is put in its private directory,
    // so cleanup cannot remove that one.
    let claims = Cell::new(0);
    let aside = RefCell::new(None);
    let rename = |from_dir: &OwnedFd, from: &OsStr, to_dir: &OwnedFd, to: &OsStr| {
        if to == "x" {
            claims.set(claims.get() + 1);
            if claims.get() == 2 {
                fs::write(parent.join(from).join("keep"), b"x").unwrap();
                return Err(rustix::io::Errno::ACCESS);
            }
        } else {
            aside.replace(Some(to.to_owned()));
        }
        super::super::super::acquire::rename_no_replace(from_dir, from, to_dir, to)
    };
    let restorers = Restorers {
        rename_no_replace: &rename,
        ..super::super::super::REAL_RESTORERS
    };
    let owner = rustix::process::geteuid().as_raw();

    let result = create_as_with(&parent.join("x"), owner, &mut || {}, &restorers);

    let Err((created, _)) = result else {
        panic!("the refused claim did not fail the walk");
    };
    assert_eq!(claims.get(), 2, "both levels named `x` were claimed");
    assert_eq!(created.len(), 1, "only the first `x` was made");
    let aside = aside
        .into_inner()
        .expect("cleanup moved the directory aside");
    assert!(parent.join(&aside).join("keep").is_file());
    let not_empty = std::io::Error::from(rustix::io::Errno::NOTEMPTY);
    eprintln!(
        "expected: warning: could not remove the directory {} made while creating {}: \
         {not_empty}; it may no longer be empty, so check it before deleting|end",
        parent.join(&aside).display(),
        parent.join("x").display(),
    );
}

/// The walk's error for `target`, whose first missing level belongs, as far as
/// the walk is told, to another user: it cannot be checked, and stays.
fn unchecked_level_error(target: &Path) -> String {
    let other = rustix::process::geteuid().as_raw().wrapping_add(1);
    let Err((created, source)) = create_as(target, other, &mut || {}) else {
        panic!("a level of another user was accepted");
    };
    assert!(created.is_empty(), "the level was recorded");
    source.to_string()
}

/// What [`unchecked_level_error`] says of the private directory at `left`.
fn unchecked_message(left: &Path) -> String {
    format!(
        "directory level is not a directory owned by this user; the directory {} made for \
         the level could not be checked and was left in place",
        left.display()
    )
}

#[test]
fn a_private_directory_that_could_not_be_checked_is_named_with_its_parent() {
    let dir = TempDir::new("unchecked-parent");
    let parent = dir.join("out").join("x");
    fs::create_dir_all(&parent).unwrap();

    let message = unchecked_level_error(&parent.join("x"));

    let left = parent.join(only_private_entry(&parent));
    assert_eq!(message, unchecked_message(&left));
}

#[test]
fn a_bare_relative_level_is_named_in_the_current_directory() {
    if !super::super::in_rollback_stderr_child() {
        super::super::rerun_alone_for_stderr(
            "import_rom::created_dirs::tests::acquisition::diagnostics::\
             a_bare_relative_level_is_named_in_the_current_directory",
        );
        return;
    }
    let dir = TempDir::new("unchecked-bare");
    std::env::set_current_dir(&dir.path).unwrap();

    let message = unchecked_level_error(Path::new("x"));

    let left = Path::new(".").join(only_private_entry(Path::new(".")));
    assert_eq!(message, unchecked_message(&left));
}

#[test]
fn every_left_standing_warning_places_its_paths_under_the_parent() {
    let parent = Path::new("out").join("x");
    let at = std::ffi::OsString::from(".import-0123456789abcdef");
    let level = parent.join("x");
    let left = parent.join(&at);
    let (level, left) = (level.display(), left.display());
    let warning = |outcome| {
        super::super::super::acquire::left_standing_warning(&outcome, &parent, OsStr::new("x"))
    };
    use super::super::super::acquire::Discard;

    assert_eq!(
        warning(Discard::Foreign { at: at.clone() }).unwrap(),
        format!(
            "warning: the directory made while creating {level} was replaced, and what \
             stands at {left} is not this import's to delete"
        )
    );
    assert_eq!(
        warning(Discard::Gone { at: at.clone() }).unwrap(),
        format!(
            "warning: the directory {left} made while creating {level} was moved away \
             before it could be removed, and nothing was removed"
        )
    );
    assert_eq!(warning(Discard::Removed), None);
}
