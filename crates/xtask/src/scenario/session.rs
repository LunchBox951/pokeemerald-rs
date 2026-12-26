//! The media one scenario run owns: a private copy of the source pack and a
//! durable save file in a scratch directory of its own, so a scenario never
//! reads the checkout's pack in place, an installed pack, or a player's
//! save, and a restart reopens the very same pack and save (`main_menu.c:1067`
//! continues from the medium; `overworld.c:1705-1737`).
//!
//! Selection is explicit and fail-closed: a pack that cannot be prepared or a
//! save that cannot be opened is a [`ScenarioError::Setup`], never a run
//! against some other source. Nothing here touches the process environment.

use std::path::{Path, PathBuf};

use pokeemerald_rs::App;

use super::ScenarioError;

mod hold;

use hold::open_hold;
#[cfg(any(unix, windows))]
use hold::remove_contents;
#[cfg(windows)]
use hold::require_unique_file_ids;
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
use hold::restore_owner_access_with;
#[cfg(unix)]
use hold::{is_empty, restore_private_mode};

const PACK_FILE_NAME: &str = "pokeemerald.pack";
const SAVE_FILE_NAME: &str = "pokeemerald.sav";

/// Where a scenario's pack comes from. Either way the run reads a private
/// copy, never the source in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PackSelection {
    /// Copy an already-built pack file (the checkout-extracted pack for
    /// [`Self::checkout`]).
    Prepared(PathBuf),
    /// Import the supported ROM at this path into a fresh pack.
    ImportedRom(PathBuf),
}

impl PackSelection {
    /// The checkout's own extracted pack, `cargo xtask extract`'s output.
    pub(super) fn checkout() -> Self {
        Self::Prepared(assets::AssetPack::repo_pack_path())
    }

    /// Writes the pack as `name` inside `scratch`'s held directory.
    fn prepare(&self, scratch: &Scratch, name: &str) -> Result<(), String> {
        match self {
            Self::Prepared(source) => {
                let mut source_file = std::fs::File::open(source)
                    .map_err(|error| format!("source pack {}: {error}", source.display()))?;
                scratch
                    .write_new(name, |file| std::io::copy(&mut source_file, file).map(drop))
                    .map_err(|error| format!("source pack {}: {error}", source.display()))
            }
            Self::ImportedRom(rom) => {
                let bytes = rom_import::import_to_bytes(rom)
                    .map_err(|error| format!("ROM import of {}: {error}", rom.display()))?;
                scratch
                    .write_new(name, |file| std::io::Write::write_all(file, &bytes))
                    .map_err(|error| format!("ROM import of {}: {error}", rom.display()))
            }
        }
    }
}

/// A directory created exclusively for one session and removed with it.
///
/// The created directory stays open for the session's life. Every write and
/// the cleanup go through that hold, or first prove the pathname still names
/// the held directory; a path that was renamed away or replaced fails closed
/// and is never written into or deleted.
///
/// Unix writes and removes relative to the held descriptor. Windows compares a
/// fresh open of the pathname with the held handle's file identity (sharing
/// without `FILE_SHARE_DELETE` also keeps the directory from being renamed
/// away), but Windows has no handle-relative create here, so a swap between
/// that check and the following pathname operation remains possible there for
/// a write. Windows refuses a scratch volume without stable file IDs (FAT,
/// exFAT) when it claims the directory, before anything is written, and
/// cleanup checks again before it removes anything: only there is a file ID a
/// stable identity rather than a directory-entry slot a replacement can reuse.
/// Windows cleanup opens each listed child by name under its held parent and
/// deletes it only through a handle whose 128-bit file ID matches the
/// listing, so a child swapped in under the root is refused as on Unix.
/// `OpenFileById` is not used because it sits behind `windows-sys`'s
/// `Win32_Security` feature, outside the approved surface. The open hold is
/// also a descendant handle of every ancestor of the scratch directory, and
/// NTFS refuses to rename a directory with an open handle in its subtree;
/// the Windows test `a_held_scratch_directory_keeps_its_parent_from_being_renamed`
/// asserts that.
///
/// Residuals on every platform: the engine reopens the pack and save by
/// pathname after [`Session::start`]'s check, so a swap after that check is not
/// prevented; ownership starts at the open that follows `create_dir`, which
/// adopts only an empty (Unix: mode 0700) directory under an unguessable name,
/// so only an empty private replacement staged in that instant could be taken
/// (the owner is not compared: that needs `geteuid`, which the approved
/// `rustix` features do not include), and under a umask that withholds owner
/// bits Linux restores the mode in that same instant through an `O_PATH` pin,
/// while other Unixes refuse the directory (#2475); and
/// both remove the (emptied) root with a pathname `rmdir` after the check,
/// so a root replacement that wins that instant loses only if it is empty, never its
/// contents.
#[derive(Debug)]
struct Scratch {
    path: PathBuf,
    /// `None` only once Windows cleanup has released the hold to delete.
    hold: Option<std::fs::File>,
}

impl Scratch {
    fn create_in(base: &Path) -> std::io::Result<Self> {
        // The exclusive `create_dir` is the only arbiter of uniqueness: the
        // first caller to claim a name owns it. The random component keeps the
        // name unguessable, so a swap cannot be staged ahead of creation.
        loop {
            let path = base.join(format!(
                "pokeemerald-scenario-{}-{:016x}",
                std::process::id(),
                unpredictable()
            ));
            match create_private_dir(&path) {
                Ok(()) => return Self::claim(path),
                // Taken by another session, or left by an earlier process.
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// Pins the just-created directory and refuses anything it cannot show it
    /// created: the opened directory must be empty and, on Unix, mode 0700. A
    /// replacement that lands between `create_dir` and this open is therefore
    /// adopted only if it is itself an empty private directory.
    fn claim(path: PathBuf) -> std::io::Result<Self> {
        #[cfg(windows)]
        let require_volume = require_unique_file_ids;
        #[cfg(not(windows))]
        let require_volume = |_: &std::fs::File| Ok(());
        Self::claim_with(path, require_volume)
    }

    /// [`Self::claim`] with the scratch volume's check injected, so a test can
    /// refuse the volume. Only Windows checks the volume (see [`Scratch`]).
    fn claim_with(
        path: PathBuf,
        require_volume: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<Self> {
        let hold = open_hold(&path)?;
        let mut scratch = Self {
            path,
            hold: Some(hold),
        };
        let proven = scratch
            .require_path(&scratch.path)
            .and_then(|()| scratch.require_fresh());
        if let Err(error) = proven {
            // Never let `Drop` clean up a directory that was not proven ours.
            scratch.hold = None;
            return Err(error);
        }
        // Refuse an unsupported volume before anything is written, rather
        // than leave the session's media behind at drop. The directory is
        // proven ours and still empty, so it goes with the same empty-only
        // `remove_dir` that ends a normal cleanup.
        if let Err(error) = scratch.hold().and_then(require_volume) {
            scratch.hold = None;
            let _ = std::fs::remove_dir(&scratch.path);
            return Err(error);
        }
        Ok(scratch)
    }

    /// Fails unless the held directory is empty and (Unix) mode 0700.
    fn require_fresh(&self) -> std::io::Result<()> {
        let hold = self.hold()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            // mkdir inherits a setgid parent's setgid bit, so a directory this
            // session just created may be 0o2700; setuid and sticky never are.
            let mode = hold.metadata()?.permissions().mode() & 0o5777;
            if mode != 0o700 {
                return Err(not_fresh(&self.path));
            }
            if !is_empty(hold)? {
                return Err(not_fresh(&self.path));
            }
        }
        #[cfg(not(unix))]
        {
            let _ = hold;
            if std::fs::read_dir(&self.path)?.next().is_some() {
                return Err(not_fresh(&self.path));
            }
        }
        Ok(())
    }

    fn hold(&self) -> std::io::Result<&std::fs::File> {
        self.hold.as_ref().ok_or_else(|| {
            std::io::Error::other("the scratch directory's hold was already released")
        })
    }

    /// Fails unless `path` still names the held directory.
    fn require_path(&self, path: &Path) -> std::io::Result<()> {
        let hold = self.hold()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            let pinned = hold.metadata()?;
            let found = std::fs::symlink_metadata(path)?;
            if !found.is_dir() || (pinned.dev(), pinned.ino()) != (found.dev(), found.ino()) {
                return Err(not_the_held_directory(path));
            }
        }
        #[cfg(windows)]
        {
            use win_fs::WindowsFileIdentity;
            let fresh = open_hold(path)?;
            if WindowsFileIdentity::of(&fresh)? != WindowsFileIdentity::of(hold)? {
                return Err(not_the_held_directory(path));
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (path, hold);
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        #[cfg(any(unix, windows))]
        Ok(())
    }

    /// Creates `name` exclusively inside the held directory and fills it.
    fn write_new(
        &self,
        name: &str,
        populate: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        self.require_path(&self.path)?;
        let mut file = self.create_new(name)?;
        populate(&mut file)
    }

    #[cfg(unix)]
    fn create_new(&self, name: &str) -> std::io::Result<std::fs::File> {
        let file = rustix::fs::openat(
            self.hold()?,
            name,
            rustix::fs::OFlags::WRONLY
                | rustix::fs::OFlags::CREATE
                | rustix::fs::OFlags::EXCL
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        )?;
        // The umask may have withheld owner read, which the engine needs to
        // reopen the pack; set the mode through the new descriptor.
        rustix::fs::fchmod(&file, rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR)?;
        Ok(std::fs::File::from(file))
    }

    #[cfg(not(unix))]
    fn create_new(&self, name: &str) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.path.join(name))
    }

    /// Removes the scratch tree at `path` only if it is the held directory.
    /// Returns an error, leaving whatever `path` names untouched, otherwise.
    fn remove_all_at(&mut self, path: &Path) -> std::io::Result<()> {
        self.require_path(path)?;
        #[cfg(unix)]
        {
            remove_contents(self.hold()?, &mut |_| {})?;
            // `rmdir` only removes an empty directory, so a replacement that
            // wins the instant after the check can lose at most itself if it
            // is empty; it never loses content.
            std::fs::remove_dir(path)
        }
        #[cfg(windows)]
        {
            // The hold shares no delete access, so while the contents go the
            // root can be neither renamed away nor replaced.
            remove_contents(self.hold()?, path, &mut |_| {})?;
            // The hold denies deleting the root itself, so it is released for
            // an empty-only `remove_dir`: a replacement that wins that instant
            // loses at most itself if it is empty, never its contents.
            self.hold = None;
            std::fs::remove_dir(path)
        }
        #[cfg(not(any(unix, windows)))]
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let path = self.path.clone();
        let _ = self.remove_all_at(&path);
    }
}

fn not_fresh(path: &Path) -> std::io::Error {
    std::io::Error::other(format!(
        "the directory at {} is not the empty private directory this session created",
        path.display()
    ))
}

/// Eight bytes a swapper cannot predict: a `SipHash` with keys std seeds from
/// the operating system's random source, on every platform.
fn unpredictable() -> u64 {
    use std::hash::{BuildHasher as _, Hasher as _};
    std::hash::RandomState::new().build_hasher().finish()
}

fn not_the_held_directory(path: &Path) -> std::io::Error {
    std::io::Error::other(format!(
        "the directory at {} no longer matches the session's held scratch directory",
        path.display()
    ))
}

fn create_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().mode(0o700).create(path)?;
        // A umask that strips owner bits (0o444 leaves 0o300) would make the
        // directory unopenable for the hold and fail the 0o700 claim, so set
        // the mode the umask withheld. The claim that follows still verifies
        // the opened directory.
        restore_private_mode(path)
    }
    #[cfg(not(unix))]
    std::fs::create_dir(path)
}

/// One scenario's owned pack and save media.
#[derive(Debug)]
pub(super) struct Session {
    pack: PathBuf,
    save: PathBuf,
    scratch: Scratch,
}

impl Session {
    /// Prepare the media for `selection`.
    ///
    /// # Errors
    ///
    /// [`ScenarioError::Setup`] if the scratch directory cannot be created
    /// or the pack cannot be prepared.
    pub(super) fn new(selection: &PackSelection) -> Result<Self, ScenarioError> {
        Self::new_in(selection, &std::env::temp_dir())
    }

    fn new_in(selection: &PackSelection, base: &Path) -> Result<Self, ScenarioError> {
        let scratch = Scratch::create_in(base)
            .map_err(|error| ScenarioError::Setup(format!("scratch directory: {error}")))?;
        selection
            .prepare(&scratch, PACK_FILE_NAME)
            .map_err(ScenarioError::Setup)?;
        let pack = scratch.path.join(PACK_FILE_NAME);
        let save = scratch.path.join("save").join(SAVE_FILE_NAME);
        Ok(Self {
            pack,
            save,
            scratch,
        })
    }

    /// Construct the production [`App`] on this session's pack and save.
    /// Dropping it and calling this again restarts onto the same save.
    ///
    /// # Errors
    ///
    /// [`ScenarioError::Start`] if the pack does not load or the save
    /// medium cannot be opened.
    pub(super) fn start(&self) -> Result<App, ScenarioError> {
        // The engine reopens the pack and save by pathname, so refuse to start
        // on a path that no longer names the directory this session created.
        self.scratch
            .require_path(&self.scratch.path)
            .map_err(|error| ScenarioError::Start(format!("scratch directory: {error}")))?;
        App::new_headless_real_at(&self.pack, &self.save)
            .map_err(|error| ScenarioError::Start(error.to_string()))
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod restart_tests;

#[cfg(test)]
mod required_pack_tests;
