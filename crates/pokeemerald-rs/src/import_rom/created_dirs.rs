//! The directory levels an import creates on the way to its destination,
//! from creation through durability or rollback.
//!
//! Only a level whose `mkdir` succeeded is recorded. On Unix every level
//! `mkdir` made has its parent synced once, best effort, right after it is
//! made, whether it is then recorded or, made at its final name, walked
//! through unrecorded; only a recorded level is eligible for the later sync
//! passes and for being taken back. On Unix a level is taken back only
//! through its pinned parent, and only while the name there still resolves
//! to the identity captured at creation; any level the check cannot vouch
//! for, including one past [`pin_budget`] or whose pin was shed to free a
//! descriptor, is left standing. A level is recorded only after `acquire`
//! has claimed it under a private name, since `mkdir` returns no descriptor
//! and a name made in a directory others can write may be taken by a
//! replacement. Off Unix each level is addressed by path.
//!
//! A umask can take the owner's own access to a level, and the pin of the
//! level needs some of it: Apple's `O_EXEC` open the search bit, the
//! read-mode open of other Unix systems the read bit. Linux, Android and
//! FreeBSD pin with `O_PATH`, which no mode bit gates; FreeBSD restores
//! through the held descriptor, Linux and Android through it or, without
//! owner search, through `/proc/self/fd`. Where the held descriptor cannot
//! do it, `owner_access` restores the level through a real read descriptor
//! opened from the held parent and `fstat`-checked against the level's
//! identity, which needs the owner's read bit. Nothing is ever `chmod`ed by
//! name: a name can be swapped for a symlink after the check, and no later
//! check undoes the change.
//!
//! So a mode with no owner read left and no other inode-bound route is
//! unsupported, and the create fails with a diagnostic naming the umask. By
//! the owner bits `mkdirat(0777)` leaves: on Apple, and on Linux and Android
//! without procfs, a mode with neither owner read nor owner search (owner
//! bits `0` or `2`, as under umasks `0777` and `0577`); on Unix systems that
//! pin with a read-mode open, any mode without owner read (owner bits `0` to
//! `3`, as under umasks `0444`, `0477`, `0577`, `0677` and `0777`). Every
//! other umask imports;
//! Linux and Android are covered for every umask when procfs is mounted, and
//! FreeBSD for every umask.
//!
//! Durability lives in `sync`; the Unix take-back protocol, and the
//! residuals it accepts, in `take_back`.

#[cfg(unix)]
use std::ffi::OsStr;
#[cfg(not(unix))]
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::dest;

/// The levels `dir` is missing, outermost first; empty when `dir` is
/// already a directory. A component that exists but is not a directory is
/// listed too, so creation fails on it.
pub(super) fn directories_to_create(dir: &Path) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    let mut current = Some(dir);
    while let Some(path) = current.filter(|path| !path.as_os_str().is_empty()) {
        if path.is_dir() {
            break;
        }
        missing.push(path.to_path_buf());
        current = path.parent();
    }
    missing.reverse();
    missing
}

/// A directory level [`create_directories`] made, and what
/// [`sync_created_directories`] and [`undo_created_directories`] use to find
/// it again.
#[derive(Debug)]
#[cfg(unix)]
pub(super) struct CreatedDirectory {
    /// Where this level was created; production never re-resolves it, and
    /// reads it only to name a location in a warning where the held parent
    /// cannot say where it is now.
    path: PathBuf,
    /// The directory this level was created in, shared with the level
    /// above's [`CreatedDirectory::own`]; `None` for an unpinned level.
    parent: Option<std::rc::Rc<std::os::fd::OwnedFd>>,
    /// This level's own basename inside `parent`.
    name: std::ffi::OsString,
    /// This level's device and inode, captured right after creation, in
    /// the platform-native [`rustix::fs::Stat`] since `st_dev` differs in
    /// width and signedness across Unixes.
    identity: rustix::fs::Stat,
    /// The device and inode of the directory this level was created in, so
    /// [`sync_shed_parents`] can find that directory once `parent` is shed.
    parent_identity: rustix::fs::Stat,
    /// Whether this level's entry in its parent has been synced, so a pass
    /// that comes later need not reach that parent again.
    entry_synced: bool,
    /// This level itself, held open so its inode cannot be reused before
    /// cleanup; `None` for an unpinned level, which cleanup leaves standing.
    own: Option<std::rc::Rc<std::os::fd::OwnedFd>>,
}

/// [`CreatedDirectory`]'s off-Unix shape: see its own docs for why.
#[derive(Debug)]
#[cfg(not(unix))]
pub(super) struct CreatedDirectory {
    /// Where this level was created.
    path: PathBuf,
}

#[cfg(unix)]
impl CreatedDirectory {
    /// This level's own pin, if it still holds one.
    pub(super) fn own_pin(&self) -> Option<Pin> {
        self.own.clone()
    }
}

/// Whether `a` and `b` name the same file: the same device and inode,
/// `create_directories_with_hooks`'s and [`undo_created_directories`]'s
/// shared test for "is this still the directory this run made".
#[cfg(unix)]
fn same_directory_identity(a: &rustix::fs::Stat, b: &rustix::fs::Stat) -> bool {
    a.st_dev == b.st_dev && a.st_ino == b.st_ino
}

/// The most levels ever pinned at once; [`pin_budget`] may be lower.
#[cfg(unix)]
const MAX_PINNED_LEVELS: usize = 32;

/// Descriptors the import needs outside the pinned chain: stdio, the ROM,
/// the traversal handle, the destination and temporary-pack opens, and
/// margin. A guess, not a measurement; [`open_shedding_pins`] covers the
/// shortfall.
#[cfg(unix)]
const RESERVED_DESCRIPTORS: usize = 10;

/// The most levels this run should try to keep pinned at once, given the
/// process's own soft `RLIMIT_NOFILE` right now: never more than
/// [`MAX_PINNED_LEVELS`], and never so many that [`RESERVED_DESCRIPTORS`]
/// worth of headroom would not survive them.
#[cfg(unix)]
fn pin_budget() -> usize {
    pin_budget_for(rustix::process::getrlimit(rustix::process::Resource::Nofile).current)
}

/// [`pin_budget`]'s formula over a soft limit, `None` for no limit.
#[cfg(unix)]
fn pin_budget_for(soft: Option<u64>) -> usize {
    match soft {
        Some(soft) => {
            let soft = usize::try_from(soft).unwrap_or(usize::MAX);
            MAX_PINNED_LEVELS.min(soft.saturating_sub(RESERVED_DESCRIPTORS))
        }
        None => MAX_PINNED_LEVELS,
    }
}

/// Whether `error` is the OS refusing one more descriptor (`EMFILE` or
/// `ENFILE`) -- the two [`shed_outermost_pinned_level`] exists to answer by
/// giving one back rather than failing the whole create.
#[cfg(unix)]
fn is_out_of_descriptors(error: rustix::io::Errno) -> bool {
    error == rustix::io::Errno::MFILE || error == rustix::io::Errno::NFILE
}

/// [`is_out_of_descriptors`] for an already-converted [`io::Error`], the
/// shape a reopen's own seam hands back.
#[cfg(unix)]
fn is_out_of_descriptors_io(error: &io::Error) -> bool {
    rustix::io::Errno::from_io_error(error).is_some_and(is_out_of_descriptors)
}

/// Whether `error` is `EACCES`, the refusal a mode that took the owner's
/// access gives a pin or a restore.
#[cfg(unix)]
fn is_access_denied(error: &io::Error) -> bool {
    rustix::io::Errno::from_io_error(error) == Some(rustix::io::Errno::ACCESS)
}

/// The routes a walk takes that a test can replace for that walk alone:
/// how the owner's access to a level the umask closed is restored (the
/// setter for the held descriptor and the readable open for the by-name
/// route), and, where the platform can rename without replacing, how a
/// private directory is renamed into place and whether a parent is read as
/// append-only. Production walks with [`REAL_RESTORERS`]; a test passes its
/// own to make one route fail as it does where the mode bits, a missing
/// procfs or a filesystem with no no-replace rename refuse it, with no state
/// outside the call that carries it.
#[cfg(unix)]
struct Restorers<'a> {
    /// Sets a held level's mode; see [`dest::restore_directory_owner_access`].
    set_mode: &'a dyn Fn(&std::os::fd::OwnedFd, rustix::fs::Mode) -> io::Result<()>,
    /// Opens a level of `parent` for reading; see [`owner_access::restore_by_name_with`].
    open_readable: &'a dyn Fn(&std::os::fd::OwnedFd, &OsStr) -> io::Result<std::os::fd::OwnedFd>,
    /// Renames without replacing; see [`acquire::rename_no_replace`].
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    rename_no_replace: &'a dyn Fn(
        &std::os::fd::OwnedFd,
        &OsStr,
        &std::os::fd::OwnedFd,
        &OsStr,
    ) -> rustix::io::Result<()>,
    /// Whether a parent is append-only; see [`acquire::appends_only`].
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    appends_only: &'a dyn Fn(&std::os::fd::OwnedFd) -> bool,
}

/// The restorers every real walk uses.
#[cfg(unix)]
const REAL_RESTORERS: Restorers<'static> = Restorers {
    set_mode: &dest::set_held_directory_mode,
    open_readable: &dest::open_readable_created_at,
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    rename_no_replace: &acquire::rename_no_replace,
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    appends_only: &acquire::appends_only,
};

/// [`dest::restore_directory_owner_access`] on the pinned, just-recorded
/// last level of `created`, falling back to [`owner_access::restore_by_name_with`]
/// through the level's held parent when the descriptor alone is refused. A
/// full descriptor table sheds a pin and tries again. A level neither route
/// can reach is an [`owner_access::unrestorable`] error; the level stays
/// recorded.
#[cfg(unix)]
fn restore_recorded_level(
    created: &mut [CreatedDirectory],
    pin_from: &mut usize,
    pin: &std::os::fd::OwnedFd,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
    restorers: &Restorers<'_>,
) -> io::Result<()> {
    let Some(level) = created.last() else {
        return Ok(());
    };
    let Err(source) = dest::restore_directory_owner_access(pin, restorers.set_mode) else {
        return Ok(());
    };
    // Cloned so shedding a pin below cannot close what the retry needs.
    let Some(parent) = level.parent.clone().filter(|_| is_access_denied(&source)) else {
        return Err(source);
    };
    let (name, identity) = (level.name.clone(), level.identity);
    loop {
        match owner_access::restore_by_name_with(
            &parent,
            &name,
            &identity,
            Some(pin),
            &mut |parent, name| (restorers.open_readable)(parent, name),
        ) {
            Ok(()) => return Ok(()),
            Err(owner_access::Refused::OutOfDescriptors(source)) => {
                if !sync_and_shed_outermost_pinned_level(created, pin_from, sync_reopen) {
                    return Err(source);
                }
            }
            Err(owner_access::Refused::Replaced(replaced)) => return Err(replaced),
            Err(owner_access::Refused::Failed) => return Err(owner_access::unrestorable()),
        }
    }
}

/// Releases the outermost level at or after the `pin_from` cursor that
/// still holds a pin, advancing the cursor past it; `false` when none is
/// left. Adjacent levels share a descriptor, so a release may take a
/// second call to close it.
#[cfg(unix)]
fn shed_outermost_pinned_level(created: &mut [CreatedDirectory], pin_from: &mut usize) -> bool {
    while let Some(level) = created.get_mut(*pin_from) {
        if level.own.is_none() && level.parent.is_none() {
            *pin_from += 1;
            continue;
        }
        level.own = None;
        level.parent = None;
        *pin_from += 1;
        return true;
    }
    false
}

/// Creates the levels `dir` is missing, outermost first, one level at a
/// time so that only a create this run won is recorded; a level that
/// already exists belongs to someone else. A failure hands back the levels
/// made before it. On Unix only the first existing ancestor is resolved by
/// path; every level below it is reached through its parent's descriptor
/// (`dest` owns the per-platform open flags).
#[cfg(test)]
pub(super) fn create_directories(
    dir: &Path,
) -> Result<Vec<CreatedDirectory>, (Vec<CreatedDirectory>, io::Error)> {
    create_directories_pinned(dir).map(|creation| creation.created)
}

/// What [`create_directories_pinned`] made, and the directory it ended in.
#[derive(Debug)]
pub(super) struct DirectoryCreation {
    /// The levels this run made, as [`create_directories`] reports them.
    pub(super) created: Vec<CreatedDirectory>,
    /// The descriptor the walk finished on when no created level owns it
    /// (an existing destination reached through its parents). `None` means
    /// nothing was walked, or the last created level is the destination:
    /// the destination is then `created.last()`'s own pin.
    pub(super) final_directory: Option<Pin>,
    /// The identities of the parents of levels made at their final name
    /// whose sync at creation failed. They are no rollback records, and no
    /// descriptor is kept for them: [`sync_shed_parents`] finds each again
    /// from the destination after it is acquired.
    pub(super) unsynced_parents: Vec<ParentIdentity>,
}

/// A directory's device and inode, which is all a parent kept by identity
/// needs; off Unix no parent is ever carried.
#[cfg(unix)]
pub(super) type ParentIdentity = rustix::fs::Stat;
/// A directory's device and inode, which is all a parent kept by identity
/// needs; off Unix no parent is ever carried.
#[cfg(not(unix))]
pub(super) type ParentIdentity = std::convert::Infallible;

/// The descriptor kept for the destination; off Unix there is none to keep.
#[cfg(unix)]
pub(super) type Pin = std::rc::Rc<std::os::fd::OwnedFd>;
/// The descriptor kept for the destination; off Unix there is none to keep.
#[cfg(not(unix))]
pub(super) type Pin = std::convert::Infallible;

/// [`create_directories`], keeping the final directory's descriptor so the
/// destination can be acquired through it instead of by path again.
#[cfg(unix)]
pub(super) fn create_directories_pinned(
    dir: &Path,
) -> Result<DirectoryCreation, (Vec<CreatedDirectory>, io::Error)> {
    create_directories_pinned_with_restorers(
        dir,
        pin_budget(),
        &mut || {},
        &mut || None,
        &mut || None,
        &mut dest::reopen_for_sync,
        &REAL_RESTORERS,
    )
}

#[cfg(all(unix, test))]
fn create_directories_with_hooks(
    dir: &Path,
    pin_limit: usize,
    before_dotdot: &mut dyn FnMut(),
    before_reopen: &mut dyn FnMut() -> Option<io::Error>,
    before_open: &mut dyn FnMut() -> Option<io::Error>,
) -> Result<Vec<CreatedDirectory>, (Vec<CreatedDirectory>, io::Error)> {
    create_directories_with_restorers(
        dir,
        pin_limit,
        before_dotdot,
        before_reopen,
        before_open,
        &REAL_RESTORERS,
    )
}

/// [`create_directories_with_hooks`] with the owner-access restore routes
/// replaced by `restorers`.
#[cfg(all(unix, test))]
fn create_directories_with_restorers(
    dir: &Path,
    pin_limit: usize,
    before_dotdot: &mut dyn FnMut(),
    before_reopen: &mut dyn FnMut() -> Option<io::Error>,
    before_open: &mut dyn FnMut() -> Option<io::Error>,
    restorers: &Restorers<'_>,
) -> Result<Vec<CreatedDirectory>, (Vec<CreatedDirectory>, io::Error)> {
    create_directories_pinned_with_restorers(
        dir,
        pin_limit,
        before_dotdot,
        before_reopen,
        before_open,
        &mut dest::reopen_for_sync,
        restorers,
    )
    .map(|creation| creation.created)
}

/// Records a level just claimed at `name` in `parent_fd` as `claim`:
/// reopens it, restores the owner's access the umask took through
/// `restorers`, and answers with the descriptor the next level descends
/// through. The claim's descriptor on the level is held until the reopen has
/// been checked, so the level's inode cannot be freed and handed to a
/// replacement in between.
#[cfg(unix)]
#[expect(
    clippy::too_many_arguments,
    reason = "the walk state, the pin window, the claim and the three seams are all needed to reopen one level"
)]
fn create_missing_level(
    created: &mut Vec<CreatedDirectory>,
    pin_from: &mut usize,
    pin_limit: usize,
    parent_fd: std::rc::Rc<std::os::fd::OwnedFd>,
    path: PathBuf,
    name: std::ffi::OsString,
    claim: Claimed,
    before_reopen: &mut dyn FnMut() -> Option<io::Error>,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
    restorers: &Restorers<'_>,
) -> Result<std::rc::Rc<std::os::fd::OwnedFd>, io::Error> {
    // `fstat` takes no descriptor, so it cannot fail for want of one.
    let identity = claim.identity;
    let parent_identity = rustix::fs::fstat(&*parent_fd)?;
    // `identity` was taken before the reopen so a failed reopen cannot
    // un-record a level that was made.
    // The new entry is synced while its parent is still held: shedding may
    // later find no slot to reopen the parent for a sync, and a parent off
    // the destination's ancestry is out of [`sync_shed_parents`]'s reach.
    let entry_synced = sync_new_entry(created, pin_from, &parent_fd, sync_reopen);
    match reopen_created_level(
        created,
        pin_from,
        &parent_fd,
        &name,
        claim,
        before_reopen,
        sync_reopen,
        restorers,
    ) {
        ReopenedLevel::Pinned(descend) => {
            created.push(CreatedDirectory {
                path,
                parent: Some(parent_fd),
                name,
                identity,
                parent_identity,
                entry_synced,
                own: Some(std::rc::Rc::clone(&descend)),
            });
            // The umask may have taken the owner's access to the level just
            // made; the next level is created in it, so it is restored first.
            // The level stays recorded if this fails.
            restore_recorded_level(created, pin_from, &descend, sync_reopen, restorers)?;
            // This level just made the pinned window one longer than
            // `pin_limit`; shed the outermost to bring it back -- one call
            // always suffices, since nothing but this push could have grown
            // the window since the last time it was checked.
            if created.len() - *pin_from > pin_limit {
                sync_and_shed_outermost_pinned_level(created, pin_from, sync_reopen);
            }
            Ok(descend)
        }
        // A real reopen failure, not a budget choice: kept on the same
        // terms as before `MAX_PINNED_LEVELS` existed, so cleanup still
        // stops here rather than past it.
        ReopenedLevel::Unpinned(source) => {
            created.push(CreatedDirectory {
                path,
                parent: Some(parent_fd),
                name,
                identity,
                parent_identity,
                entry_synced,
                own: None,
            });
            Err(source)
        }
        ReopenedLevel::Unverified(source) => Err(source),
    }
}

/// Reopens and fsyncs `parent` right after an entry was made in it,
/// dropping the temporary descriptor at once; with the table full, sheds
/// pins to find a slot. Answers whether the entry was synced -- best
/// effort, an unsynced entry is left to the shedding and recovery syncs.
#[cfg(unix)]
fn sync_new_entry(
    created: &mut [CreatedDirectory],
    pin_from: &mut usize,
    parent: &std::rc::Rc<std::os::fd::OwnedFd>,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
) -> bool {
    loop {
        match sync_reopen(parent) {
            Ok(real) => return rustix::fs::fsync(&real).is_ok(),
            Err(source)
                if is_out_of_descriptors_io(&source)
                    && sync_and_shed_outermost_pinned_level(created, pin_from, sync_reopen) => {}
            Err(_) => return false,
        }
    }
}

/// Opens `name` inside `parent` for a `..` or an already-existing level,
/// shedding a pin and retrying while descriptors run out; `before_open` is
/// its test seam.
#[cfg(unix)]
fn open_existing_level(
    created: &mut [CreatedDirectory],
    pin_from: &mut usize,
    parent: &std::rc::Rc<std::os::fd::OwnedFd>,
    name: &OsStr,
    before_open: &mut dyn FnMut() -> Option<io::Error>,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
) -> io::Result<std::os::fd::OwnedFd> {
    loop {
        let attempt = match before_open() {
            Some(err) => Err(err),
            None => dest::open_directory_at(parent, name),
        };
        match attempt {
            Err(source)
                if is_out_of_descriptors_io(&source)
                    && sync_and_shed_outermost_pinned_level(created, pin_from, sync_reopen) => {}
            result => return result,
        }
    }
}

/// Walks through `name` in `parent`, which the claim found taken with
/// `mkdir_err`. An existing directory is no failure and not this run's to
/// record; a final symlink to one counts, as for `Path::is_dir`. Anything
/// else is `mkdir_err`.
#[cfg(unix)]
fn walk_through_taken_level(
    created: &mut [CreatedDirectory],
    pin_from: &mut usize,
    parent: &std::rc::Rc<std::os::fd::OwnedFd>,
    name: &OsStr,
    mkdir_err: io::Error,
    before_open: &mut dyn FnMut() -> Option<io::Error>,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
) -> io::Result<std::rc::Rc<std::os::fd::OwnedFd>> {
    let already_a_directory = rustix::fs::statat(&**parent, name, rustix::fs::AtFlags::empty())
        .is_ok_and(|stat| {
            rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Directory
        });
    if !already_a_directory {
        return Err(mkdir_err);
    }
    // The open's own failure is the real diagnosis now; the `mkdir`
    // collision only ever proved the name was taken, which it still is.
    open_existing_level(created, pin_from, parent, name, before_open, sync_reopen)
        .map(std::rc::Rc::new)
}

/// [`create_directories_pinned_with_restorers`] with the real restore
/// routes, for a test that drives the walk's other hooks.
#[cfg(all(
    unix,
    test,
    any(target_os = "linux", target_os = "android", target_vendor = "apple")
))]
fn create_directories_pinned_with_hooks(
    dir: &Path,
    pin_limit: usize,
    before_dotdot: &mut dyn FnMut(),
    before_reopen: &mut dyn FnMut() -> Option<io::Error>,
    before_open: &mut dyn FnMut() -> Option<io::Error>,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
) -> Result<DirectoryCreation, (Vec<CreatedDirectory>, io::Error)> {
    create_directories_pinned_with_restorers(
        dir,
        pin_limit,
        before_dotdot,
        before_reopen,
        before_open,
        sync_reopen,
        &REAL_RESTORERS,
    )
}

/// [`create_directories`]'s body on Unix for this process's own user, with
/// no post-mkdir seam. `before_dotdot` runs before a `..` level is resolved,
/// `before_reopen` and `before_open` may replace the reopen of a created
/// level or the open of an existing one with a failure, `pin_limit` caps the
/// pinned levels, `sync_reopen` reopens a parent to sync it before its pin
/// is shed, and `restorers` restore a level the umask closed; production
/// passes no-ops, [`pin_budget`], [`dest::reopen_for_sync`] and
/// [`REAL_RESTORERS`].
#[cfg(unix)]
fn create_directories_pinned_with_restorers(
    dir: &Path,
    pin_limit: usize,
    before_dotdot: &mut dyn FnMut(),
    before_reopen: &mut dyn FnMut() -> Option<io::Error>,
    before_open: &mut dyn FnMut() -> Option<io::Error>,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
    restorers: &Restorers<'_>,
) -> Result<DirectoryCreation, (Vec<CreatedDirectory>, io::Error)> {
    create_directories_pinned_after_mkdir(
        dir,
        pin_limit,
        before_dotdot,
        before_reopen,
        before_open,
        sync_reopen,
        rustix::process::geteuid().as_raw(),
        &mut || {},
        restorers,
    )
}

/// [`create_directories_pinned_with_restorers`] with `after_mkdir`, the seam
/// where a test replaces a level right after its `mkdirat` succeeded and
/// before anything looks at it, and `owner`, the user a level must
/// belong to; production passes a no-op and its own effective user.
/// `restorers` reach every route that restores a level's owner access, the
/// claim's own included.
#[cfg(unix)]
#[expect(
    clippy::too_many_arguments,
    reason = "the four hooks, the pin budget, the owner, the post-mkdir seam and the restorers all steer one walk"
)]
fn create_directories_pinned_after_mkdir(
    dir: &Path,
    pin_limit: usize,
    before_dotdot: &mut dyn FnMut(),
    before_reopen: &mut dyn FnMut() -> Option<io::Error>,
    before_open: &mut dyn FnMut() -> Option<io::Error>,
    sync_reopen: &mut dyn FnMut(&std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd>,
    owner: u32,
    after_mkdir: &mut dyn FnMut(),
    restorers: &Restorers<'_>,
) -> Result<DirectoryCreation, (Vec<CreatedDirectory>, io::Error)> {
    let levels = directories_to_create(dir);
    let Some(first) = levels.first() else {
        return Ok(DirectoryCreation {
            created: Vec::new(),
            final_directory: None,
            unsynced_parents: Vec::new(),
        });
    };
    // A bare relative name has no parent, and `""` is not a directory any OS
    // accepts, so it is the current directory — the same rule
    // [`super::pack_directory`] resolves the destination with.
    let start = first
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut parent_fd = match dest::open_traversal_directory(start) {
        Ok(fd) => std::rc::Rc::new(fd),
        Err(source) => return Err((Vec::new(), source)),
    };

    // Pins are counted against `created`, not `levels`: a `..` creates
    // nothing.
    let mut pin_from = 0;
    let mut created = Vec::new();
    let mut unsynced_parents = Vec::new();
    for level in levels {
        // A `..` level (`file_name` is `None`) resolves relative to the
        // descent, never by reopening the full path.
        let Some(name) = level.file_name().map(std::ffi::OsStr::to_os_string) else {
            before_dotdot();
            parent_fd = match open_existing_level(
                &mut created,
                &mut pin_from,
                &parent_fd,
                OsStr::new(".."),
                before_open,
                sync_reopen,
            ) {
                Ok(fd) => std::rc::Rc::new(fd),
                Err(source) => return Err((created, source)),
            };
            continue;
        };
        // A name that already resolves is walked through, never claimed:
        // creating means making an entry in `parent`, which an existing
        // level under a parent this user cannot write must not need. A name
        // that appears after this look is still caught by the claim itself.
        let claimed =
            if rustix::fs::statat(&*parent_fd, &name, rustix::fs::AtFlags::empty()).is_ok() {
                Err(ClaimError::Taken(rustix::io::Errno::EXIST.into()))
            } else {
                claim_level(
                    &mut created,
                    &mut pin_from,
                    &parent_fd,
                    &name,
                    owner,
                    after_mkdir,
                    sync_reopen,
                    restorers,
                )
            };
        match claimed {
            Ok(claim) => match create_missing_level(
                &mut created,
                &mut pin_from,
                pin_limit,
                parent_fd,
                level,
                name,
                claim,
                before_reopen,
                sync_reopen,
                restorers,
            ) {
                Ok(descend) => parent_fd = descend,
                Err(source) => return Err((created, source)),
            },
            // One made at its final name is not this run's to record either:
            // nothing ties it to this run's `mkdirat`. It is descended
            // through as `acquire` opened it, never through a symlink.
            Err(ClaimError::Unowned {
                level,
                unsynced_parent,
            }) => {
                unsynced_parents.extend(unsynced_parent.map(|stat| *stat));
                parent_fd = std::rc::Rc::new(level);
            }
            Err(ClaimError::Taken(mkdir_err)) => match walk_through_taken_level(
                &mut created,
                &mut pin_from,
                &parent_fd,
                &name,
                mkdir_err,
                before_open,
                sync_reopen,
            ) {
                Ok(fd) => parent_fd = fd,
                Err(source) => return Err((created, source)),
            },
            Err(ClaimError::Failed(source)) => return Err((created, source)),
        }
    }
    // The last level made already is this descriptor's owner; a second
    // owner would stop the sync from freeing it under descriptor pressure.
    let owned_by_created = created
        .last()
        .and_then(|level| level.own.as_ref())
        .is_some_and(|own| std::rc::Rc::ptr_eq(own, &parent_fd));
    Ok(DirectoryCreation {
        created,
        final_directory: (!owned_by_created).then_some(parent_fd),
        unsynced_parents,
    })
}

/// [`create_directories`]'s off-Unix arm: no descriptor to pin, so each
/// level is [`std::fs::create_dir`] addressed by path.
#[cfg(not(unix))]
pub(super) fn create_directories_pinned(
    dir: &Path,
) -> Result<DirectoryCreation, (Vec<CreatedDirectory>, io::Error)> {
    let mut created = Vec::new();
    for level in directories_to_create(dir) {
        match fs::create_dir(&level) {
            Ok(()) => created.push(CreatedDirectory { path: level }),
            // A level that stands as a directory now is no failure, whoever
            // made it — `create_dir_all`'s own rule. It is simply not this
            // run's to record.
            Err(_) if level.is_dir() => {}
            Err(source) => return Err((created, source)),
        }
    }
    Ok(DirectoryCreation {
        created,
        final_directory: None,
        unsynced_parents: Vec::new(),
    })
}

/// Removes, innermost first, each created level that is still empty and
/// still resolves in its pinned parent to the identity captured at
/// creation, so a failed import leaves no chain of empty directories, through
/// the protocol in [`take_back`]. The first refusal, or the first unpinned
/// level still standing, ends the walk, with a warning naming the level.
#[cfg(unix)]
pub(super) fn undo_created_directories(created: &[CreatedDirectory]) {
    take_back::undo_created_directories_with_hooks(created, &mut || {});
}

/// [`undo_created_directories`]'s off-Unix arm: no identity to check, so
/// each recorded level is removed by path.
#[cfg(not(unix))]
pub(super) fn undo_created_directories(created: &[CreatedDirectory]) {
    for dir in created.iter().rev() {
        if fs::remove_dir(&dir.path).is_err() {
            // A missing or non-directory level was never made; a directory
            // that refuses removal holds something, and so do the levels
            // above it.
            match fs::symlink_metadata(&dir.path) {
                Ok(meta) if meta.is_dir() => break,
                _ => {}
            }
        }
    }
}

#[cfg(unix)]
mod acquire;
#[cfg(unix)]
mod owner_access;
mod sync;
#[cfg(unix)]
mod take_back;

#[cfg(unix)]
use acquire::{claim_level, reopen_created_level, ClaimError, Claimed, ReopenedLevel};

#[cfg(unix)]
use sync::sync_and_shed_outermost_pinned_level;
#[cfg(unix)]
pub(super) use sync::sync_shed_parents;
pub(super) use sync::{open_shedding_pins, sync_created_directories};

/// Whether a run records the levels it makes: where a no-replace rename can
/// claim a level, and everywhere off Unix. On any other Unix target a level is
/// made at its final name and never recorded (`acquire`), so the run owns
/// nothing, however many levels it made.
#[cfg(test)]
pub(super) const RECORDS_LEVELS: bool = cfg!(any(
    not(unix),
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple"
));

#[cfg(test)]
mod tests;
