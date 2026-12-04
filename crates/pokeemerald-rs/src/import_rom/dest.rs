//! The pack's destination directory, opened once and held for the whole
//! import.
//!
//! Every operation here names its file by *basename* inside this
//! directory. Nothing takes a full path, so nothing re-walks the directory
//! components the player's `$POKEEMERALD_PACK` ran through — see
//! [`super`]'s docs for why re-walking them is the hole this closes, and
//! for what stays open off Unix.

use std::collections::hash_map::RandomState;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

// `import_rom::TEMP_PREFIX`'s own doc comment states what this is for.
use super::TEMP_PREFIX;

/// Build a fresh temporary pack name from `sequence`, this destination's own
/// naming counter (`(oop-boundaries)`: scoped to the one [`Dest`] doing the
/// import, not a process-wide global).
///
/// The file [`Dest::create_new`] makes from this name is created
/// exclusively, so the name has one job: be one nothing else already holds.
/// A process id alone is not that. It repeats across PID namespaces sharing
/// one mounted directory, it is recycled after a kill that left a stale
/// temporary file behind, and `/proc` hands it to anyone on the machine --
/// so in a pack directory another account can write to,
/// `.pokeemerald-rs-import.<pid>.tmp` is a name an attacker can pre-create
/// as a link to a file of the player's. The clock's nanoseconds and this
/// destination's own counter go in with it: no pre-created name matches
/// one, and covering a second of them is a billion files.
///
/// `sequence` alone only disambiguates repeat calls on the *same* `Dest` --
/// every import opens a fresh one and calls this exactly once
/// (`import_rom::import_to_with`), so in production `sequence` is always
/// its own instance's first value. `salt` is what still tells two
/// same-nanosecond calls apart across *separate* `Dest` instances (two
/// import attempts racing in one process, or a test driving several): a
/// freshly constructed [`RandomState`] reseeds per call from the same
/// source `HashMap`'s own DoS-resistant randomization uses, so hashing
/// nothing through it and taking the digest is a `std`-only source of a
/// fresh, unpredictable 64 bits with no counter of its own to reset.
///
/// A collision that happens anyway is a refused import naming the path,
/// never a write through someone else's link, and the next run picks a
/// different name.
///
/// What is deliberately *not* in it is the pack's own name. A 240-byte
/// basename is valid on every filesystem this ships to, and prefixing a
/// temporary name with the whole of it pushed past the 255-byte limit for
/// one component: `ENAMETOOLONG` on a name the player never typed, leaving
/// a perfectly valid destination impossible to import to. A fixed prefix
/// and a bounded run of hex numbers is bounded whatever the pack is
/// called, and the destination is not what makes the name unique anyway.
fn next_temp_name(sequence: &AtomicU64) -> OsString {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let sequence = sequence.fetch_add(1, Ordering::Relaxed);
    let salt = RandomState::new().build_hasher().finish();
    OsString::from(format!(
        "{TEMP_PREFIX}.{}.{nanos:x}.{sequence:x}.{salt:x}.tmp",
        std::process::id()
    ))
}

/// Open `path` as a directory, pinned for real I/O -- in particular,
/// `fsync` ([`Dest::publish`]), which an `O_PATH` handle cannot do. Needs
/// read permission on `path`, like any ordinary read-mode `open(2)`;
/// [`Dest::open`] falls back to [`open_traversal_directory`] when that is
/// refused.
#[cfg(unix)]
pub(super) fn open_directory(path: &Path) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// Apple `O_EXEC` (XNU `bsd/sys/fcntl.h`), which with `O_DIRECTORY` is
/// `O_SEARCH` on macOS 13 and later: search permission, not read.
#[cfg(target_vendor = "apple")]
const APPLE_O_EXEC: u32 = 0x4000_0000;

/// Opens `path` as a directory pinned for traversal only, needing search
/// permission but not read; the one path `create_directories` resolves.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn open_traversal_directory(path: &Path) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::open(
        path,
        rustix::fs::OFlags::PATH | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_traversal_directory`] on FreeBSD 13.1 and later, where `O_PATH`
/// has Linux's meaning (`open(2)`).
#[cfg(target_os = "freebsd")]
pub(super) fn open_traversal_directory(path: &Path) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::open(
        path,
        rustix::fs::OFlags::PATH | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_traversal_directory`] on Apple platforms, through
/// [`APPLE_O_EXEC`].
#[cfg(target_vendor = "apple")]
pub(super) fn open_traversal_directory(path: &Path) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::open(
        path,
        rustix::fs::OFlags::from_bits_retain(APPLE_O_EXEC)
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_traversal_directory`] on every other Unix: [`open_directory`]'s
/// read-mode open, best effort outside the platform floor RELEASE.md owns.
#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_vendor = "apple"
    ))
))]
pub(super) fn open_traversal_directory(path: &Path) -> io::Result<std::os::fd::OwnedFd> {
    open_directory(path)
}

/// Opens `name` inside the pinned directory `parent` for traversal only,
/// following a final symlink: how `create_directories` descends into a
/// level that already stands. A level this run made goes through
/// [`open_created_directory_at`].
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn open_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::PATH | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_directory_at`] on FreeBSD.
#[cfg(target_os = "freebsd")]
pub(super) fn open_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::PATH | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_directory_at`] on Apple platforms, through [`APPLE_O_EXEC`].
#[cfg(target_vendor = "apple")]
pub(super) fn open_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::from_bits_retain(APPLE_O_EXEC)
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_directory_at`] on every other Unix, best effort.
#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_vendor = "apple"
    ))
))]
pub(super) fn open_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_directory_at`] for a level this run just made with `mkdirat`,
/// refusing a final symlink: `mkdirat` cannot have produced one, so any
/// symlink there is a swap landed since, and descending through it would
/// hand later levels a directory someone else chose.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn open_created_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::PATH
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::CLOEXEC
            | rustix::fs::OFlags::NOFOLLOW,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_created_directory_at`] on FreeBSD.
#[cfg(target_os = "freebsd")]
pub(super) fn open_created_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::PATH
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::CLOEXEC
            | rustix::fs::OFlags::NOFOLLOW,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_created_directory_at`] on Apple platforms, through
/// [`APPLE_O_EXEC`].
#[cfg(target_vendor = "apple")]
pub(super) fn open_created_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::from_bits_retain(APPLE_O_EXEC)
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::CLOEXEC
            | rustix::fs::OFlags::NOFOLLOW,
        rustix::fs::Mode::empty(),
    )?)
}

/// [`open_created_directory_at`] on every other Unix, best effort.
#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_vendor = "apple"
    ))
))]
pub(super) fn open_created_directory_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::CLOEXEC
            | rustix::fs::OFlags::NOFOLLOW,
        rustix::fs::Mode::empty(),
    )?)
}

/// Reopen the directory `dir` (possibly an `O_PATH` handle) names, for real
/// I/O -- in particular `fsync`, for `sync_created_directories`'s Unix arm,
/// and for [`Dest::open_pinned`]'s destination acquisition.
/// Needs read permission `open_traversal_directory` did not, so a parent
/// this run cannot read is a sync silently skipped, best-effort like
/// [`Dest::publish`]'s own. [`Dest::open_pinned`] falls back to
/// [`open_directory_at`] on the same refusal.
#[cfg(unix)]
pub(super) fn reopen_for_sync(dir: &std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        dir,
        ".",
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// Opens the parent of the pinned directory `dir`, readable so it can be
/// `fsync`ed directly. Syncing a wrong directory only costs time.
#[cfg(unix)]
pub(super) fn open_parent_for_sync(dir: &std::os::fd::OwnedFd) -> io::Result<std::os::fd::OwnedFd> {
    Ok(rustix::fs::openat(
        dir,
        "..",
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?)
}

/// Get `path`'s own directory entries onto the storage device, or give up.
///
/// `import_rom::sync_created_directories`'s off-Unix arm: no descriptor is
/// pinned there, so a level created is still addressed by path. Windows
/// will not open a directory as a file, so this is a no-op there --
/// exactly as it is for [`Dest::publish`]'s own sync.
#[cfg(not(unix))]
pub(super) fn sync_directory(path: &Path) {
    let _ = File::open(path).and_then(|dir| dir.sync_all());
}

/// Give `file`'s owner read and write access if the umask took either, and
/// leave every other mode bit as it is.
///
/// [`Dest::create_new`] asks for `0o666`, and a umask that strips the owner
/// bits (`0444`) leaves a file its owner can no longer read. The rename in
/// [`Dest::publish`] carries that mode onto the installed pack, and the
/// engine then fails to load it. The mode changes only when an owner bit is
/// missing, through the descriptor that created the file.
///
/// # Errors
///
/// Whatever `fstat(2)` or `fchmod(2)` reports.
#[cfg(unix)]
pub(super) fn restore_owner_access(file: &File) -> io::Result<()> {
    let owner = rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR;
    let mode = rustix::fs::Mode::from_raw_mode(rustix::fs::fstat(file)?.st_mode);
    if !mode.contains(owner) {
        rustix::fs::fchmod(file, mode | owner)?;
    }
    Ok(())
}

/// Give the directory `level` the owner's read, write and search if the
/// umask took any, and leave every other mode bit as it is.
///
/// `mkdirat` asks for `0o777`, so a umask such as `0444` leaves a level its
/// owner cannot list and `0277` one the owner cannot create the next level
/// in. The mode is set through the descriptor held for the level, never by
/// its name, so a swap since the level was verified cannot redirect it; and
/// only when an owner bit is missing.
///
/// The level must already be held. This is the descriptor half of the
/// restore: on Linux and Android a level without owner search is reached
/// only through its `/proc/self/fd` link, so without procfs it fails here
/// with `EACCES`. `created_dirs` answers that, and a pin the mode refused,
/// through `owner_access`; which umasks each target covers is the contract
/// in the `created_dirs` module docs.
///
/// # Errors
///
/// Whatever `fstat(2)` or the setter reports.
#[cfg(unix)]
pub(super) fn restore_directory_owner_access(level: &std::os::fd::OwnedFd) -> io::Result<()> {
    let mode = rustix::fs::Mode::from_raw_mode(rustix::fs::fstat(level)?.st_mode);
    if mode.contains(rustix::fs::Mode::RWXU) {
        return Ok(());
    }
    set_held_directory_mode(level, mode | rustix::fs::Mode::RWXU)
}

/// [`restore_directory_owner_access`]'s setter on Linux and Android, where
/// the held level is an `O_PATH` descriptor and `fchmod(2)` refuses it:
/// `fchmodat(level, ".")` acts on the held inode, and needs only the search
/// bit the umasks above leave. With that bit gone too, the descriptor's
/// `/proc/self/fd` link names the same inode. Rollback also grants a held
/// level's owner the bits to list it through this.
///
/// Without procfs a level without owner search answers `EACCES`: rustix 1.1
/// does not expose `fchmodat2(AT_EMPTY_PATH)`, which would reach the inode
/// directly. What the caller does then is in the `created_dirs` module docs.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn set_held_directory_mode(
    level: &std::os::fd::OwnedFd,
    mode: rustix::fs::Mode,
) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;

    match rustix::fs::chmodat(level, ".", mode, rustix::fs::AtFlags::empty()) {
        Err(rustix::io::Errno::ACCESS) => {
            #[cfg(test)]
            if procfs_unavailable::get() {
                return Err(rustix::io::Errno::ACCESS.into());
            }
            rustix::fs::chmod(
                format!("/proc/self/fd/{}", level.as_raw_fd()).as_str(),
                mode,
            )
            .map_err(|_| rustix::io::Errno::ACCESS.into())
        }
        result => Ok(result?),
    }
}

/// Test seam state: the set of threads a seam is switched on for, in a safe
/// `Mutex`. A `thread_local!` would do the same, but its expansion carries
/// `unsafe` blocks this crate does not author and cannot review; keyed by
/// [`std::thread::ThreadId`], a seam on one test thread is invisible to
/// every other, as before.
#[cfg(all(test, unix))]
pub(super) struct ThreadFlag(std::sync::Mutex<Vec<std::thread::ThreadId>>);

#[cfg(all(test, unix))]
impl ThreadFlag {
    const fn new() -> Self {
        Self(std::sync::Mutex::new(Vec::new()))
    }

    fn threads(&self) -> std::sync::MutexGuard<'_, Vec<std::thread::ThreadId>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the seam is on for the calling thread.
    pub(super) fn get(&self) -> bool {
        self.threads().contains(&std::thread::current().id())
    }

    /// Switches the seam on or off for the calling thread alone.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(super) fn set(&self, on: bool) {
        let id = std::thread::current().id();
        let mut threads = self.threads();
        threads.retain(|&thread| thread != id);
        if on {
            threads.push(id);
        }
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod thread_flag_tests {
    use super::ThreadFlag;

    #[test]
    fn a_flag_set_on_one_thread_is_clear_on_every_other_and_clears_on_reset() {
        let flag = ThreadFlag::new();
        assert!(!flag.get());
        flag.set(true);
        assert!(flag.get());
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    assert!(!flag.get(), "another thread saw this thread's seam");
                    flag.set(true);
                    flag.set(false);
                    assert!(!flag.get());
                })
                .join()
                .unwrap();
        });
        assert!(
            flag.get(),
            "another thread's reset cleared this thread's seam"
        );
        flag.set(true);
        flag.set(false);
        assert!(!flag.get());
    }
}

/// Test seam: makes [`set_held_directory_mode`]'s `/proc/self/fd` route
/// fail on this thread, as it does where procfs is not mounted.
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
pub(super) mod procfs_unavailable {
    use super::ThreadFlag;

    static UNAVAILABLE: ThreadFlag = ThreadFlag::new();

    pub(super) fn get() -> bool {
        UNAVAILABLE.get()
    }

    /// Holds the route unavailable until dropped.
    pub(in crate::import_rom) struct Guard(());

    pub(in crate::import_rom) fn make_unavailable() -> Guard {
        UNAVAILABLE.set(true);
        Guard(())
    }

    #[cfg(target_os = "linux")]
    impl Drop for Guard {
        fn drop(&mut self) {
            UNAVAILABLE.set(false);
        }
    }
}

/// [`set_held_directory_mode`] on FreeBSD, where `fchmodat(2)` takes the
/// held `O_PATH` descriptor itself with an empty path.
#[cfg(target_os = "freebsd")]
pub(super) fn set_held_directory_mode(
    level: &std::os::fd::OwnedFd,
    mode: rustix::fs::Mode,
) -> io::Result<()> {
    Ok(rustix::fs::chmodat(
        level,
        "",
        mode,
        rustix::fs::AtFlags::EMPTY_PATH,
    )?)
}

/// [`set_held_directory_mode`] on every other Unix: `fchmod(2)` on the
/// descriptor opened for the level.
#[cfg(all(
    unix,
    not(any(target_os = "linux", target_os = "android", target_os = "freebsd"))
))]
pub(super) fn set_held_directory_mode(
    level: &std::os::fd::OwnedFd,
    mode: rustix::fs::Mode,
) -> io::Result<()> {
    Ok(rustix::fs::fchmod(level, mode)?)
}

/// Opens the level `name` in `parent` for reading, refusing a final
/// symlink: a real descriptor [`restore_real_directory_owner_access`] can
/// `fchmod`. Needs the owner's read bit, so it fails on the modes the
/// held-descriptor routes cannot reach either; `owner_access` then refuses
/// the level rather than `chmod` it by name.
#[cfg(unix)]
pub(super) fn open_readable_created_at(
    parent: &std::os::fd::OwnedFd,
    name: &OsStr,
) -> io::Result<std::os::fd::OwnedFd> {
    #[cfg(test)]
    if readable_open_refused::get() {
        return Err(rustix::io::Errno::ACCESS.into());
    }
    Ok(rustix::fs::openat(
        parent,
        name,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::CLOEXEC
            | rustix::fs::OFlags::NOFOLLOW,
        rustix::fs::Mode::empty(),
    )?)
}

/// Test seam: makes [`open_readable_created_at`] refuse on this thread with
/// `EACCES`, as the mode bits do once the owner's read is gone, for a level
/// whose read bit the runner still holds.
#[cfg(all(test, unix))]
pub(super) mod readable_open_refused {
    use super::ThreadFlag;

    static REFUSED: ThreadFlag = ThreadFlag::new();

    pub(super) fn get() -> bool {
        REFUSED.get()
    }

    /// Holds the open refused until dropped.
    #[cfg(target_os = "linux")]
    pub(in crate::import_rom) struct Guard(());

    #[cfg(target_os = "linux")]
    pub(in crate::import_rom) fn refuse() -> Guard {
        REFUSED.set(true);
        Guard(())
    }

    #[cfg(target_os = "linux")]
    impl Drop for Guard {
        fn drop(&mut self) {
            REFUSED.set(false);
        }
    }
}

/// [`restore_directory_owner_access`] for a descriptor that is a real open
/// of the directory, where `fchmod(2)` is accepted on every target.
///
/// # Errors
///
/// Whatever `fstat(2)` or `fchmod(2)` reports.
#[cfg(unix)]
pub(super) fn restore_real_directory_owner_access(level: &std::os::fd::OwnedFd) -> io::Result<()> {
    let mode = rustix::fs::Mode::from_raw_mode(rustix::fs::fstat(level)?.st_mode);
    if !mode.contains(rustix::fs::Mode::RWXU) {
        rustix::fs::fchmod(level, mode | rustix::fs::Mode::RWXU)?;
    }
    Ok(())
}

/// Off Unix a file has no owner mode bits to restore.
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the Unix twin is fallible, so callers see one signature on every target"
)]
pub(super) fn restore_owner_access(_file: &File) -> io::Result<()> {
    Ok(())
}

/// The destination directory, pinned open.
///
/// On Unix this is a descriptor for the directory itself: the kernel
/// resolved the path once, when it was opened, and every later
/// `openat`/`renameat`/`unlinkat` starts from the directory that
/// descriptor names. Redirecting a symlink the path ran through afterwards
/// changes nothing this handle can reach.
#[cfg(unix)]
pub(super) struct Dest {
    /// The open directory. Held for the life of the import. Opened for
    /// reading when this user may read it, else for traversal only: the
    /// basename-relative operations below need only search and write.
    dir: std::os::fd::OwnedFd,
    /// Whether `dir` was opened for reading, and so can be `fsync`ed. A
    /// destination this user may write and search but not read (mode
    /// `0o300`) has no such handle, and its entries go unsynced.
    syncable: bool,
    /// This destination's own temporary-name counter -- [`Self::temp_name`].
    temp_sequence: AtomicU64,
}

#[cfg(unix)]
impl Dest {
    /// Acquire the directory `pin` is, with no path involved: reopen `"."`
    /// relative to the pinned descriptor for real I/O (a pin may be an
    /// `O_PATH` or search-only handle, which `fsync` cannot use). A
    /// directory this user may not read is held for traversal instead, as
    /// [`Self::adopt`] says.
    ///
    /// # Errors
    ///
    /// Whatever `openat(2)` reports; `EMFILE` is the caller's cue to shed
    /// another cleanup pin and retry.
    pub(super) fn open_pinned(pin: &std::os::fd::OwnedFd) -> io::Result<Self> {
        Self::adopt(reopen_for_sync(pin), || {
            open_directory_at(pin, OsStr::new("."))
        })
    }

    /// Open `dir` and keep it open.
    ///
    /// `O_DIRECTORY` is what makes the handle worth holding: a `dir` that
    /// is not a directory fails here rather than at the first create. A
    /// directory this user may not read is held for traversal instead, as
    /// [`Self::adopt`] says; `dir` is resolved a second time only then, and
    /// only the handle that second open returns is kept.
    ///
    /// # Errors
    ///
    /// Whatever `open(2)` reports: the directory is gone, is not a
    /// directory, or is not searchable by this user.
    pub(super) fn open(dir: &Path) -> io::Result<Self> {
        Self::adopt(open_directory(dir), || open_traversal_directory(dir))
    }

    /// Build a destination from `readable`, the read-mode open of the
    /// directory, falling back to `traversal`, an open that needs no read
    /// permission, when the directory refused reading.
    ///
    /// Creating, renaming, removing and stat'ing a basename need only
    /// search and write on the directory, so a destination at mode `0o300`
    /// is usable; what it lacks is a handle to `fsync`, and that sync is
    /// best-effort anyway ([`Self::publish`]). Only a refused read falls
    /// back: any other error, `EMFILE` above all, is the caller's to act on.
    fn adopt(
        readable: io::Result<std::os::fd::OwnedFd>,
        traversal: impl FnOnce() -> io::Result<std::os::fd::OwnedFd>,
    ) -> io::Result<Self> {
        let (dir, syncable) = match readable {
            Ok(dir) => (dir, true),
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => (traversal()?, false),
            Err(err) => return Err(err),
        };
        Ok(Self {
            dir,
            syncable,
            temp_sequence: AtomicU64::new(0),
        })
    }

    /// This destination's own handle, for an `fsync` of its entries; `None`
    /// when this user may not read the directory and the handle is
    /// traversal-only.
    pub(super) fn handle(&self) -> Option<&std::os::fd::OwnedFd> {
        self.syncable.then_some(&self.dir)
    }

    /// This destination's device and inode, from its own handle.
    pub(super) fn identity(&self) -> io::Result<rustix::fs::Stat> {
        Ok(rustix::fs::fstat(&self.dir)?)
    }

    /// [`open_parent_for_sync`] on this destination's own handle.
    pub(super) fn open_parent_for_sync(&self) -> io::Result<std::os::fd::OwnedFd> {
        open_parent_for_sync(&self.dir)
    }

    /// The name of the temporary file this import's pack is built in,
    /// beside the pack -- see [`next_temp_name`] for why it looks the way
    /// it does.
    pub(super) fn temp_name(&self) -> OsString {
        next_temp_name(&self.temp_sequence)
    }

    /// Whether `name`, inside this directory, is the open file `rom`.
    ///
    /// A device and inode pair names the file itself, so a hard link under
    /// another name is still the same file — the comparison `std` cannot
    /// make. `statat` without `AT_SYMLINK_NOFOLLOW` follows a link at
    /// `name`, which is the question being asked: not which name the
    /// destination took, but which file a write through it would land on.
    ///
    /// Both sides are handles, not paths. `fstat` on the descriptor the
    /// importer reads from is what makes the answer keep: a ROM path
    /// another account can redirect would otherwise be one file when it is
    /// checked and another when it is read. `rom_path` is unused here for
    /// exactly that reason; it stays in the signature because the
    /// non-Unix arm has no descriptor to ask.
    ///
    /// `false` when either side cannot be read. A destination that does
    /// not exist yet is not the ROM.
    pub(super) fn is_same_file_as(&self, name: &OsStr, rom: &File, _rom_path: &Path) -> bool {
        let (Ok(here), Ok(there)) = (
            rustix::fs::statat(&self.dir, name, rustix::fs::AtFlags::empty()),
            rustix::fs::fstat(rom),
        ) else {
            return false;
        };
        here.st_dev == there.st_dev && here.st_ino == there.st_ino
    }

    /// Whether `name`, inside this directory, is itself a directory.
    ///
    /// A courtesy check the caller makes before the ROM is read or a
    /// temporary file is built: an existing directory at `name` would
    /// otherwise only fail at the publishing rename, after both of those
    /// have already happened. Read through the pinned handle by
    /// basename, the same guarantee [`Self::is_same_file_as`] rests on: a
    /// directory component redirected after [`Self::open`] cannot make
    /// this answer about a different entry than the one the rename will
    /// later touch. Still racy against a directory appearing at `name`
    /// afterward -- [`Self::publish`]'s own failure stays the authority
    /// for that window.
    ///
    /// A final symlink at `name` is *not* followed, unlike
    /// [`Self::is_same_file_as`]'s read of `name`. `rename(2)`/`renameat(2)`
    /// never dereferences their destination's last component either: a
    /// symlink sitting at `name` is itself replaced by [`Self::publish`],
    /// whatever it points to, so a symlink to a directory is a case
    /// [`Self::publish`] already handles like any other occupied name and
    /// must not be refused here as though it were the directory itself.
    ///
    /// `false` when `name` does not exist or cannot be stat'd — a
    /// destination that is not there yet is not a directory occupying it,
    /// and the caller's real work still has to run to find out what, if
    /// anything, is wrong with a name this cannot answer for.
    pub(super) fn name_is_directory(&self, name: &OsStr) -> bool {
        rustix::fs::statat(&self.dir, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW).is_ok_and(
            |stat| {
                rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Directory
            },
        )
    }

    /// Create `name` inside this directory, refusing a name already taken.
    ///
    /// `O_EXCL` is the only open that cannot be redirected: it refuses a
    /// symlink sitting at `name`, even a dangling one, so a link planted
    /// in a pack directory another account can write to becomes a refused
    /// import rather than a write through it.
    ///
    /// The mode is `File::create`'s own 0o666; the kernel masks it with
    /// the player's umask either way.
    ///
    /// # Errors
    ///
    /// Whatever `openat(2)` reports, including
    /// [`AlreadyExists`](io::ErrorKind::AlreadyExists) for a taken name.
    pub(super) fn create_new(&self, name: &OsStr) -> io::Result<File> {
        let file = rustix::fs::openat(
            &self.dir,
            name,
            rustix::fs::OFlags::WRONLY
                | rustix::fs::OFlags::CREATE
                | rustix::fs::OFlags::EXCL
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::RUSR
                | rustix::fs::Mode::WUSR
                | rustix::fs::Mode::RGRP
                | rustix::fs::Mode::WGRP
                | rustix::fs::Mode::ROTH
                | rustix::fs::Mode::WOTH,
        )?;
        Ok(File::from(file))
    }

    /// Rename `from` onto `to`, both inside this directory.
    ///
    /// Same directory on both sides of one `renameat`, so the publication
    /// is atomic: a reader sees the old pack or the new one, never a
    /// partial file.
    ///
    /// The directory is `fsync`ed afterwards, which is what makes the
    /// rename itself outlive a power loss — the pinned descriptor is
    /// already the handle to sync, so it costs no second open; an
    /// unreadable directory has none to sync. Best-effort:
    /// the pack's bytes are durable before this is reached (the caller
    /// syncs the temporary file), so a directory entry left in the page
    /// cache is not worth failing an otherwise finished import over.
    ///
    /// # Errors
    ///
    /// Whatever `renameat(2)` reports.
    pub(super) fn publish(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        rustix::fs::renameat(&self.dir, from, &self.dir, to)?;
        if let Some(directory) = self.handle() {
            let _ = rustix::fs::fsync(directory);
        }
        Ok(())
    }

    /// Remove `name` from this directory, ignoring a failure.
    ///
    /// Only ever called with a name [`Self::create_new`] created, and the
    /// removal is name-scoped and never follows a final-component link, so
    /// in a directory only the player writes it removes exactly the file
    /// the import made. An account that can write the directory can have
    /// swapped the entry, and then this removes that account's own entry —
    /// see [`super`]'s docs for why that grants it nothing. A removal that
    /// fails leaves litter but must not replace the diagnosis the caller
    /// is already returning.
    ///
    /// Answers whether the name is gone afterwards, so a caller whose
    /// diagnostic mentions the temporary file can say which of the two
    /// happened instead of asserting the tidy one. Already absent counts as
    /// gone: the caller's question is "is there a file left behind", not
    /// "did this call do the removing".
    pub(super) fn discard(&self, name: &OsStr) -> bool {
        match rustix::fs::unlinkat(&self.dir, name, rustix::fs::AtFlags::empty()) {
            Ok(()) => true,
            Err(err) => err == rustix::io::Errno::NOENT,
        }
    }
}

/// The failure [`Dest::open`]'s non-Unix arm reports when `dir` is not a
/// directory. Carries no path: [`super::ImportRomError::OpenDirFailed`]
/// renders that once, through `rom_import::OneLinePath`.
#[cfg(any(not(unix), test))]
pub(super) fn not_a_directory_error() -> io::Error {
    io::Error::other("not a directory")
}

/// The destination directory, addressed by path.
///
/// Off Unix there is no descriptor to pin: `std` exposes no `openat` on
/// any platform, and `rustix` is Unix-only. Every operation re-resolves
/// the path, exactly as this module's callers did before the Unix handle
/// existed. [`super`]'s docs state what that leaves trusted.
#[cfg(not(unix))]
pub(super) struct Dest {
    /// The directory path, re-resolved on every operation.
    dir: std::path::PathBuf,
    /// This destination's own temporary-name counter -- [`Self::temp_name`].
    temp_sequence: AtomicU64,
}

#[cfg(not(unix))]
impl Dest {
    /// Take `dir` as the destination.
    ///
    /// # Errors
    ///
    /// [`not_a_directory_error`] if `dir` is not a directory. Nothing is
    /// pinned, so this is a question about the path now, not a guarantee
    /// about it later.
    pub(super) fn open(dir: &Path) -> io::Result<Self> {
        if !dir.is_dir() {
            return Err(not_a_directory_error());
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            temp_sequence: AtomicU64::new(0),
        })
    }

    /// The name of the temporary file this import's pack is built in,
    /// beside the pack -- see [`next_temp_name`] for why it looks the way
    /// it does.
    pub(super) fn temp_name(&self) -> OsString {
        next_temp_name(&self.temp_sequence)
    }

    /// Whether `name`, inside this directory, is the open file `rom`.
    ///
    /// The path-level answer: canonical paths, since Windows exposes no
    /// stable file identity through `std` (`rom_import::overwrites_rom`).
    /// The open handle is therefore no use here, and the window the Unix
    /// arm closes stays open — [`super`]'s docs state what that leaves
    /// trusted.
    pub(super) fn is_same_file_as(&self, name: &OsStr, _rom: &File, rom_path: &Path) -> bool {
        rom_import::overwrites_rom(rom_path, &self.dir.join(name))
    }

    /// Whether `name`, inside this directory, is itself a directory.
    ///
    /// Path-based, like the rest of this arm: [`super`]'s docs state what
    /// that leaves trusted off Unix. [`std::fs::symlink_metadata`], not
    /// [`Path::is_dir`], for the same reason the Unix arm does not follow
    /// a final symlink: `rename` never dereferences its destination's
    /// last component, so a symlink to a directory is a case
    /// [`Self::publish`] already handles like any other occupied name.
    /// `false` when `name` does not exist — a destination that is not
    /// there yet is not a directory occupying it.
    pub(super) fn name_is_directory(&self, name: &OsStr) -> bool {
        std::fs::symlink_metadata(self.dir.join(name)).is_ok_and(|meta| meta.is_dir())
    }

    /// Create `name` inside this directory, refusing a name already taken.
    ///
    /// # Errors
    ///
    /// Whatever the create reports. `CREATE_NEW` refuses an existing name,
    /// so a taken one is
    /// [`AlreadyExists`](io::ErrorKind::AlreadyExists).
    pub(super) fn create_new(&self, name: &OsStr) -> io::Result<File> {
        File::options()
            .write(true)
            .create_new(true)
            .open(self.dir.join(name))
    }

    /// Rename `from` onto `to`, both inside this directory.
    ///
    /// The directory sync that follows the rename on Unix has no portable
    /// equivalent — Windows will not open a directory as a file — so the
    /// rename's own durability is left to the platform here. The pack's
    /// bytes are already synced either way.
    ///
    /// # Errors
    ///
    /// Whatever the rename reports.
    pub(super) fn publish(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        std::fs::rename(self.dir.join(from), self.dir.join(to))?;
        let _ = File::open(&self.dir).and_then(|dir| dir.sync_all());
        Ok(())
    }

    /// Remove `name` from this directory, ignoring a failure.
    ///
    /// Answers whether the name is gone afterwards, as the Unix arm does
    /// and for the same reason.
    pub(super) fn discard(&self, name: &OsStr) -> bool {
        match std::fs::remove_file(self.dir.join(name)) {
            Ok(()) => true,
            Err(err) => err.kind() == io::ErrorKind::NotFound,
        }
    }
}
