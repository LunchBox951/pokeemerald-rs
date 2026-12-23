//! Removing a private directory whose claim did not finish, without ever
//! unlinking a name that was only checked a moment ago, and saying where one
//! that could not be removed is left.

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use super::super::{same_directory_identity, Restorers};
use super::no_replace_unsupported;

/// What [`discard_private`] left behind.
pub(in super::super) enum Discard {
    /// The directory this run made is gone.
    Removed,
    /// This run's directory could not be removed and stands at `at`, a name
    /// in the parent: `error` says why. It was empty when made and may not be
    /// now, so it is not to be called empty or safe to delete.
    Kept {
        at: std::ffi::OsString,
        error: io::Error,
    },
    /// What stands at `at` was not found to be the directory this run made
    /// (someone replaced it), so it was not removed. Cleanup may have moved it
    /// to the aside name, and back to the private name where that could be
    /// done without replacing anything; `at` is the name it stands at now.
    Foreign { at: std::ffi::OsString },
    /// Nothing stood at `at` when cleanup reached it: someone moved this
    /// run's directory away, so nothing was removed and where it is now is
    /// unknown.
    Gone { at: std::ffi::OsString },
}

/// Removes the directory this run made as `private` in `parent`, which
/// `held` is open on, without ever unlinking a name that was only checked a
/// moment ago: the entry is first renamed to a fresh unguessable name
/// (no-replace, or plainly where the filesystem has no such rename, since
/// nothing stands at a name never made), and only what is found there to be
/// `held` is removed. Anything else was put at `private` by someone else
/// after it was vouched for; it is renamed back (no-replace) if `private` is
/// still free and such a rename exists, else left where it is. `aside` is
/// that fresh name, chosen by the caller so no descriptor is
/// needed here. A directory that is not removed is reported with the name it
/// actually stands at (`private` or `aside`, whichever the last rename left
/// it under) and, where this run's own directory could not be removed, the
/// error: unlinking it can fail because an entry appeared in it after it was
/// moved aside. `before_move` is the test seam that runs just before the
/// entry is moved aside; the renames are made through
/// `restorers.rename_no_replace`.
pub(in super::super) fn discard_private(
    parent: &std::rc::Rc<std::os::fd::OwnedFd>,
    private: &OsStr,
    aside: &OsStr,
    held: &std::os::fd::OwnedFd,
    before_move: &mut dyn FnMut(),
    restorers: &Restorers<'_>,
) -> Discard {
    discard_private_with(
        parent,
        private,
        aside,
        held,
        before_move,
        &mut || {},
        restorers,
    )
}

/// [`discard_private`] with `before_unlink`, the test seam that runs once the
/// entry moved aside was found to be `held` and just before it is unlinked:
/// the gap a check of `private` followed by an unlink of `private` would
/// leave open.
pub(in super::super) fn discard_private_with(
    parent: &std::rc::Rc<std::os::fd::OwnedFd>,
    private: &OsStr,
    aside: &OsStr,
    held: &std::os::fd::OwnedFd,
    before_move: &mut dyn FnMut(),
    before_unlink: &mut dyn FnMut(),
    restorers: &Restorers<'_>,
) -> Discard {
    discard_private_seamed(
        parent,
        private,
        aside,
        held,
        before_move,
        &mut || {},
        before_unlink,
        restorers,
    )
}

/// [`discard_private_with`] with `after_move`, the test seam that runs once
/// the entry was moved to `aside` and before anything there is looked at.
#[expect(
    clippy::too_many_arguments,
    reason = "the parent, the two names, the held directory, the three seams and the rename route are all needed to discard one directory"
)]
pub(in super::super) fn discard_private_seamed(
    parent: &std::rc::Rc<std::os::fd::OwnedFd>,
    private: &OsStr,
    aside: &OsStr,
    held: &std::os::fd::OwnedFd,
    before_move: &mut dyn FnMut(),
    after_move: &mut dyn FnMut(),
    before_unlink: &mut dyn FnMut(),
    restorers: &Restorers<'_>,
) -> Discard {
    before_move();
    let moved = match (restorers.rename_no_replace)(parent, private, parent, aside) {
        // No rename that refuses to replace here. `aside` was never made
        // and nobody else knows it, so a plain rename has nothing there to
        // replace; the entry is still moved before it is checked, so the
        // private name, which a lister of the parent has seen, is never
        // unlinked after only a check.
        Err(errno) if no_replace_unsupported(errno) => {
            rustix::fs::renameat(&**parent, private, &**parent, aside)
        }
        moved => moved,
    };
    match moved {
        Ok(()) => {}
        Err(rustix::io::Errno::NOENT) => {
            return Discard::Gone {
                at: private.to_owned(),
            }
        }
        // Nothing was moved, so whatever stands at `private` is still there;
        // it is called this run's only once it is found to be `held`.
        Err(errno) => {
            return unless_held_at(parent, private, held).unwrap_or_else(|| Discard::Kept {
                at: private.to_owned(),
                error: errno.into(),
            })
        }
    }
    after_move();
    let found = rustix::fs::statat(&**parent, aside, rustix::fs::AtFlags::SYMLINK_NOFOLLOW);
    // Moved away from `aside` before it could be looked at.
    if matches!(found, Err(rustix::io::Errno::NOENT)) {
        return Discard::Gone {
            at: aside.to_owned(),
        };
    }
    let ours = found
        .ok()
        .zip(rustix::fs::fstat(held).ok())
        .is_some_and(|(found, ours)| same_directory_identity(&found, &ours));
    if ours {
        before_unlink();
        match rustix::fs::unlinkat(&**parent, aside, rustix::fs::AtFlags::REMOVEDIR) {
            Ok(()) => Discard::Removed,
            // Moved away from `aside` since it was found there.
            Err(rustix::io::Errno::NOENT) => Discard::Gone {
                at: aside.to_owned(),
            },
            // It stands at `aside`, not at `private`.
            Err(errno) => Discard::Kept {
                at: aside.to_owned(),
                error: errno.into(),
            },
        }
    } else {
        let at = match (restorers.rename_no_replace)(parent, aside, parent, private) {
            Ok(()) => private,
            Err(_) => aside,
        };
        Discard::Foreign { at: at.to_owned() }
    }
}

/// What cleanup reports for `private` in `parent` when the entry there is
/// not `held`: [`Discard::Gone`] if nothing stands there, else
/// [`Discard::Foreign`], including when it cannot be looked at. `None` when
/// it is found to be `held`.
fn unless_held_at(
    parent: &std::os::fd::OwnedFd,
    private: &OsStr,
    held: &std::os::fd::OwnedFd,
) -> Option<Discard> {
    let found = rustix::fs::statat(parent, private, rustix::fs::AtFlags::SYMLINK_NOFOLLOW);
    if matches!(found, Err(rustix::io::Errno::NOENT)) {
        return Some(Discard::Gone {
            at: private.to_owned(),
        });
    }
    let ours = found
        .ok()
        .zip(rustix::fs::fstat(held).ok())
        .is_some_and(|(found, ours)| same_directory_identity(&found, &ours));
    (!ours).then(|| Discard::Foreign {
        at: private.to_owned(),
    })
}

/// Says on stderr where a private directory that [`discard_private`] did not
/// remove now stands, as [`left_standing_warning`] words it.
pub(super) fn report_left_standing(outcome: &Discard, parent_path: &Path, name: &OsStr) {
    if let Some(warning) = left_standing_warning(outcome, parent_path, name) {
        eprintln!("{warning}");
    }
}

/// The warning for a private directory that [`discard_private`] did not
/// remove: the pathname the user can act on and that of the level being made
/// (`name`), both under `parent_path`, the parent as the destination spells
/// it. A parent renamed since takes the entry with it. `None` once it is gone.
pub(in super::super) fn left_standing_warning(
    outcome: &Discard,
    parent_path: &Path,
    name: &OsStr,
) -> Option<String> {
    let level = parent_path.join(name);
    let level = rom_import::OneLinePath(&level);
    match outcome {
        Discard::Removed => None,
        Discard::Kept { at, error } => Some(format!(
            "warning: could not remove the directory {} made while creating {level}: \
             {error}; it may no longer be empty, so check it before deleting",
            rom_import::OneLinePath(&parent_path.join(at))
        )),
        Discard::Foreign { at } => Some(format!(
            "warning: the directory made while creating {level} was replaced, and \
             what stands at {} is not this import's to delete",
            rom_import::OneLinePath(&parent_path.join(at))
        )),
        Discard::Gone { at } => Some(format!(
            "warning: the directory {} made while creating {level} was moved away \
             before it could be removed, and nothing was removed",
            rom_import::OneLinePath(&parent_path.join(at))
        )),
    }
}
