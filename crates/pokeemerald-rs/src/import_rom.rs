//! `--import-rom`: turn the player's own ROM into the runtime asset pack
//! (S-4, Discussion #71 policy C).
//!
//! `rom_import` owns reading the cartridge and assembling the pack. This
//! module owns the two things only the shipped binary can decide: *where*
//! the pack goes, and how it gets there without a half-written file ever
//! being visible.
//!
//! # Where the pack goes
//!
//! Same precedence [`pack_format::default_pack_path`] reads it back with,
//! so an import and the next run agree:
//!
//! 1. `$POKEEMERALD_PACK` ([`pack_format::PACK_PATH_ENV`]), if set and
//!    non-empty. An explicit path wins outright.
//! 2. [`pack_format::user_pack_path`], the OS user-data directory. The
//!    directory is created if it does not exist.
//!
//! There is no third rung. The read side falls back to a portable install
//! and then to the build machine's checkout, and writing to either would
//! put a pack somewhere the player cannot find or is not allowed to touch.
//!
//! # Why the rename
//!
//! The pack is written to a temporary file *in the destination directory*
//! and renamed into place only after the import succeeds. A same-directory
//! rename is atomic on every OS this project targets, so an interrupted or
//! failed import leaves the previous pack intact rather than a truncated
//! one that would load as a corrupt pack.
//!
//! The temporary file is `sync_all`ed before that rename, on the same
//! reasoning `engine`'s save writer spells out for save images: the rename
//! is what survives the process dying, and the sync before it is what keeps
//! a *power* loss from publishing a name whose bytes never reached the
//! disk. The destination directory is synced after the rename, best-effort,
//! so a completed import is not silently undone by the same crash — but not
//! every platform lets a directory be synced, so its failure is ignored
//! rather than reported over an import that otherwise finished.
//!
//! Syncing the destination persists the pack's name *inside* it, never the
//! destination's own name in the level above. So a directory this run had
//! to create is one more entry starting life only in the page cache — and
//! it is the entry the pack hangs from, which a crash would take the whole
//! import with. Every level created is therefore made durable through its
//! parent, outermost first, on the same best-effort terms. The first import
//! on a machine is the one that creates the data directory, so this is the
//! ordinary path rather than a corner of it.
//!
//! Two destinations are refused outright before anything is built.
//!
//! The first is a destination that already exists as a directory --
//! checked before the ROM is read or a temporary file is built (see
//! [`Dest::name_is_directory`]).
//!
//! The second is the ROM being imported. `$POKEEMERALD_PACK` can name any
//! path, including the file the player passed to `--import-rom`, and the
//! rename would then drop the pack on top of their cartridge image. That
//! refusal is a device and inode comparison against the destination
//! directory's own handle, so a hard link or a symlink spelling of the ROM
//! is still the ROM.
//!
//! The ROM is pinned for the same reason the destination is. That refusal
//! is only as good as the two files it compares, and asking a *path* what
//! file it names answers about the moment of asking: an account that can
//! redirect a component of the ROM's path can let the comparison see a
//! harmless file and the import read the one sitting at the destination,
//! and the pack is then published over the very ROM it was built from. So
//! `--import-rom`'s file is opened once, before the comparison, and the
//! same descriptor answers both questions — `fstat` for the identity, and
//! the bytes for the pack ([`rom_import::import_pack_from_file`]). The
//! destination pin means the attacker cannot move where the pack lands;
//! the source pin means they cannot change what it was built from after
//! the guard has passed on it.
//!
//! # Why the directory is pinned
//!
//! A path is not a handle. Let `$POKEEMERALD_PACK` run through a directory
//! component another account can modify, and a check that reads the path
//! answers about the directory that component pointed at *then*: the
//! account redirects it while the pack is being built, a temporary file
//! created by path and a rename issued by path each resolve the path
//! again, and the pack lands wherever the component now points — on the
//! cartridge image itself, if the destination's file name is the ROM's.
//!
//! So the destination directory is opened once and held ([`dest::Dest`]).
//! On Unix that is a descriptor, and the directory-type check, the ROM
//! check, the temporary file's exclusive creation, the write, and the
//! publishing rename each name their file by basename against it
//! (`openat`/`renameat`, through `rustix`; `std` exposes them on no
//! platform). When this run created the destination, the open is made
//! from the descriptor the creation walk finished on rather than from the
//! path, so the directory it made cannot be swapped out in between. That
//! descriptor is released as soon as the destination is acquired, so it
//! never costs the temporary file's open a slot. Redirecting a component
//! after the open moves nothing, because nothing after the open looks at a
//! component again. What is left trusted is the final name inside that one
//! directory, and exclusive creation covers the write: a link planted
//! there is a refused import, not a write through it. An account that can
//! write the directory itself can still swap entries between creation and
//! the rename — that account can equally replace the published pack
//! outright, so the guarantee held here is only that no write ever lands
//! *through* a planted link, never that a hostile directory yields a
//! trustworthy pack.
//!
//! Off Unix there is no such descriptor — `rustix` is Unix-only — so the
//! destination is still addressed by path and the window above is still
//! open there. On Windows, `$POKEEMERALD_PACK` is trusted to name a path
//! only the player controls. The default destination, their own user-data
//! directory, is one.
//!
//! The directory levels created on the way to the destination are pinned
//! the same way on Unix, so a failed import takes back only directories
//! this run made; [`created_dirs`] owns that lifecycle.

mod created_dirs;
mod dest;

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use rom_import::{ImportError, ImportedPack, OneLinePath, OneLineText};

use created_dirs::{
    create_directories_pinned, open_shedding_pins, sync_created_directories,
    undo_created_directories,
};
use dest::Dest;

/// What a successful import produced.
///
/// Its [`Display`](fmt::Display) is the exact one-line summary the binary
/// prints on success.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    /// Where the pack was written.
    pack_path: PathBuf,
    /// How many entries it holds.
    entry_count: usize,
    /// How large it is, in bytes.
    pack_bytes: usize,
}

impl ImportOutcome {
    /// Where the pack was written.
    #[must_use]
    pub fn pack_path(&self) -> &Path {
        &self.pack_path
    }

    /// How many entries the pack holds.
    #[must_use]
    pub const fn entry_count(&self) -> usize {
        self.entry_count
    }

    /// How large the pack is, in bytes.
    #[must_use]
    pub const fn pack_bytes(&self) -> usize {
        self.pack_bytes
    }
}

impl fmt::Display for ImportOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "imported {} entries ({} bytes) to {}",
            self.entry_count,
            self.pack_bytes,
            OneLinePath(&self.pack_path)
        )
    }
}

/// Why `--import-rom` failed.
///
/// Concrete per-crate enum `(oop-boundaries)`; no `anyhow`. Every message
/// is one line, because the binary prints it on one terminal row. The paths
/// they quote come from `$POKEEMERALD_PACK` and from `--import-rom`, so they
/// render through [`OneLinePath`] to keep that row intact; the nested causes
/// render through [`OneLineText`], since an `io::Error` can carry any message
/// its builder chose. `Error::source` still returns each cause whole.
#[derive(Debug)]
pub enum ImportRomError {
    /// No destination could be resolved: `$POKEEMERALD_PACK` is unset and
    /// the OS user-data directory could not be determined either (a
    /// scrubbed environment with no `HOME`/`APPDATA`).
    NoDestination,
    /// The destination directory could not be created.
    CreateDirFailed {
        /// The directory that could not be created.
        path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },
    /// The destination directory could not be opened.
    ///
    /// The import writes through a handle on that directory rather than
    /// through its path (see the module docs), so failing to open it stops
    /// the import instead of falling back to the path.
    OpenDirFailed {
        /// The directory that could not be opened.
        path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },
    /// The importer itself failed. Carries [`ImportError`] whole, so the
    /// message the player sees is the importer's own typed diagnosis: the
    /// wrong ROM, a truncated file, or an asset the profile's addresses do
    /// not reach.
    Import {
        /// The importer's own diagnosis.
        source: ImportError,
        /// The temporary file the import had already created when it
        /// failed, if any. `None` before the ROM's own open succeeds --
        /// nothing has been created yet at that point (module docs:
        /// "everything from here on names files inside this one handle").
        temp_path: Option<PathBuf>,
        /// Whether the cleanup that followed actually removed
        /// `temp_path` -- also true when there was nothing to remove.
        /// [`Dest::discard`] swallows its own failure so it cannot
        /// displace this diagnosis, which means a partial file can still
        /// be there.
        temp_removed: bool,
    },
    /// The resolved destination names no file to publish.
    ///
    /// A `$POKEEMERALD_PACK` ending in `..` (or naming a filesystem root)
    /// has no final component, so there is no name to rename the finished
    /// pack onto. One ending in a separator — `…/pack/`, `…/pack/.` — names
    /// a directory, which is not a file to publish either. Refused before
    /// anything is written; substituting a default name, or the name in
    /// front of the separator, would publish somewhere the player did not
    /// ask for.
    DestinationNamesNoFile {
        /// The destination that names no file.
        pack_path: PathBuf,
    },
    /// The resolved destination already exists, and it is a directory.
    ///
    /// Unlike [`Self::DestinationNamesNoFile`], the path itself names a
    /// file — no trailing separator, a real final component — but that
    /// name is already occupied by a directory. Refused before anything
    /// is written; see [`Dest::name_is_directory`] for how and why.
    DestinationIsDirectory {
        /// The destination occupied by an existing directory.
        pack_path: PathBuf,
    },
    /// The resolved destination *is* the ROM being imported.
    ///
    /// Publishing renames the finished pack over the destination, so a
    /// `$POKEEMERALD_PACK` pointing at the file passed to `--import-rom`
    /// would replace the player's cartridge image with a pack. Refused
    /// before anything is written.
    DestinationIsSource {
        /// The ROM that would have been replaced.
        rom_path: PathBuf,
    },
    /// The temporary file the pack is built in could not be created, or
    /// the finished pack could not be written into it.
    ///
    /// Creation is exclusive, so a name already taken lands here as
    /// [`io::ErrorKind::AlreadyExists`] — and nothing was created, so the
    /// file that holds the name is left exactly as it was found.
    TempFileFailed {
        /// The temporary file that could not be written.
        temp_path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
        /// Whether the cleanup that followed actually removed
        /// `temp_path` -- also true when nothing was ever created (temp-
        /// file creation itself is what failed). [`Dest::discard`]
        /// swallows its own failure so it cannot displace this
        /// diagnosis, which means a partial file can still be there.
        temp_removed: bool,
    },
    /// The pack was built, but moving it from its temporary file to the
    /// destination failed.
    PublishFailed {
        /// The temporary file that holds the finished pack.
        temp_path: PathBuf,
        /// The destination it could not be moved to.
        pack_path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
        /// Whether the cleanup that followed actually removed
        /// `temp_path`. [`Dest::discard`] swallows its own failure so it
        /// cannot displace this diagnosis, which means the file can still
        /// be there — and it holds a *finished* pack, so the player is
        /// owed the truth about it rather than told it is gone.
        temp_removed: bool,
    },
}

impl fmt::Display for ImportRomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDestination => write!(
                f,
                "cannot tell where to write the asset pack: no user data directory, and \
                 `{}` is not set",
                pack_format::PACK_PATH_ENV
            ),
            Self::CreateDirFailed { path, source } => {
                write!(
                    f,
                    "could not create `{}`: {}",
                    OneLinePath(path),
                    OneLineText(source)
                )
            }
            Self::OpenDirFailed { path, source } => {
                write!(
                    f,
                    "could not open `{}`: {}",
                    OneLinePath(path),
                    OneLineText(source)
                )
            }
            Self::Import {
                source,
                temp_path,
                temp_removed,
            } => {
                write!(f, "{}", OneLineText(source))?;
                match temp_path {
                    Some(temp_path) if !*temp_removed => write!(
                        f,
                        " (the partial file `{}` could not be removed and is still there)",
                        OneLinePath(temp_path)
                    ),
                    _ => Ok(()),
                }
            }
            Self::DestinationNamesNoFile { pack_path } => write!(
                f,
                "cannot write the asset pack to `{}`: the path names no file — point `{}` at a \
                 file",
                OneLinePath(pack_path),
                pack_format::PACK_PATH_ENV
            ),
            Self::DestinationIsDirectory { pack_path } => write!(
                f,
                "cannot write the asset pack to `{}`: a directory is already there — point `{}` \
                 at a file",
                OneLinePath(pack_path),
                pack_format::PACK_PATH_ENV
            ),
            Self::DestinationIsSource { rom_path } => write!(
                f,
                "refusing to write the asset pack over the source ROM `{}`: point `{}` at a \
                 different file, or unset it to use the default location",
                OneLinePath(rom_path),
                pack_format::PACK_PATH_ENV
            ),
            Self::TempFileFailed {
                temp_path,
                source,
                temp_removed,
            } => {
                write!(
                    f,
                    "could not build the asset pack in `{}`: {}",
                    OneLinePath(temp_path),
                    OneLineText(source)
                )?;
                if *temp_removed {
                    Ok(())
                } else {
                    write!(
                        f,
                        " (that file could not be removed either and is still there)"
                    )
                }
            }
            Self::PublishFailed {
                temp_path,
                pack_path,
                source,
                temp_removed,
            } => write_publish_failed(f, temp_path, pack_path, source, *temp_removed),
        }
    }
}

/// The [`ImportRomError::PublishFailed`] message, split out of the `Display`
/// impl so that `match` stays under the line limit.
fn write_publish_failed(
    f: &mut fmt::Formatter<'_>,
    temp_path: &Path,
    pack_path: &Path,
    source: &io::Error,
    temp_removed: bool,
) -> fmt::Result {
    write!(
        f,
        "could not publish the finished pack to `{}`: {}",
        OneLinePath(pack_path),
        OneLineText(source)
    )?;
    if temp_removed {
        write!(
            f,
            " (the temporary file `{}` was removed)",
            OneLinePath(temp_path)
        )
    } else {
        // The pack itself is finished and synced, so this is not
        // just litter to apologize for -- it is the import's
        // whole product, and naming it is what lets the player
        // move it into place or delete it themselves.
        write!(
            f,
            " (the finished pack is still at `{}`; move it to the destination or \
             delete it yourself)",
            OneLinePath(temp_path)
        )
    }
}

impl std::error::Error for ImportRomError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // Every variant is spelled out, so a future source-carrying variant
        // fails to compile here instead of reporting an empty cause chain.
        match self {
            Self::CreateDirFailed { source, .. }
            | Self::OpenDirFailed { source, .. }
            | Self::TempFileFailed { source, .. }
            | Self::PublishFailed { source, .. } => Some(source),
            Self::Import { source, .. } => Some(source),
            Self::NoDestination
            | Self::DestinationNamesNoFile { .. }
            | Self::DestinationIsDirectory { .. }
            | Self::DestinationIsSource { .. } => None,
        }
    }
}

/// Import the ROM at `rom_path` into the runtime asset pack.
///
/// Resolves the destination (see the module docs), creates its directory,
/// and writes the pack atomically.
///
/// # Errors
///
/// [`ImportRomError::NoDestination`] if no pack location can be resolved,
/// [`ImportRomError::CreateDirFailed`] or [`ImportRomError::OpenDirFailed`]
/// if its directory cannot be created or opened,
/// [`ImportRomError::DestinationNamesNoFile`] if it names no file,
/// [`ImportRomError::DestinationIsDirectory`] if a directory already
/// exists there, [`ImportRomError::DestinationIsSource`] if that location
/// is the ROM itself, [`ImportRomError::Import`] if the ROM is not the
/// supported build or the import otherwise fails,
/// [`ImportRomError::TempFileFailed`] if the pack cannot be built in its
/// temporary file, and [`ImportRomError::PublishFailed`] if the finished
/// pack cannot be moved into place.
pub fn import_rom(rom_path: &Path) -> Result<ImportOutcome, ImportRomError> {
    let pack_path = destination()?;
    import_to(rom_path, &pack_path)
}

/// The pack's destination for this run. See the module docs for the order.
fn destination() -> Result<PathBuf, ImportRomError> {
    if let Some(value) = std::env::var_os(pack_format::PACK_PATH_ENV) {
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }
    pack_format::user_pack_path().ok_or(ImportRomError::NoDestination)
}

/// [`import_rom`]'s destination-agnostic core, so tests write into a
/// temporary directory instead of the developer's real data directory.
fn import_to(rom_path: &Path, pack_path: &Path) -> Result<ImportOutcome, ImportRomError> {
    import_to_with(rom_path, pack_path, rom_import::import_pack_from_file)
}

/// Opens the source ROM once; see [`import_to_with_hooks`].
fn open_rom(rom_path: &Path) -> Result<fs::File, ImportRomError> {
    fs::File::open(rom_path).map_err(|source| ImportRomError::Import {
        source: ImportError::ReadFailed {
            path: rom_path.to_path_buf(),
            source,
        },
        temp_path: None,
        temp_removed: true,
    })
}

/// Acquires the destination directory. On Unix, when this run walked to it,
/// that is from the walk's verified descriptor (held outside `created`, so
/// shedding a level's cleanup pin cannot lose it), never by re-resolving
/// `dir`: a path can name a different directory by now. If that open cannot
/// be made the import fails closed rather than falling back to the path.
/// Only a destination that already stood (nothing walked) is opened by path.
fn acquire_dest(
    created: &mut [created_dirs::CreatedDirectory],
    dir: &Path,
    final_directory: Option<&created_dirs::Pin>,
) -> io::Result<Dest> {
    #[cfg(unix)]
    {
        let pin = match (final_directory, created.last()) {
            (Some(pin), _) => Some(std::rc::Rc::clone(pin)),
            (None, Some(level)) => Some(
                level
                    .own_pin()
                    .ok_or_else(|| io::Error::other("created destination is no longer pinned"))?,
            ),
            (None, None) => None,
        };
        match pin {
            Some(pin) => open_shedding_pins(created, || Dest::open_pinned(&pin)),
            None => open_shedding_pins(created, || Dest::open(dir)),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = final_directory;
        open_shedding_pins(created, || Dest::open(dir))
    }
}

/// Syncs the created levels' parent entries once the destination is open;
/// the parents acquisition shed are reached through the destination itself.
fn sync_after_acquire(
    created: &mut [created_dirs::CreatedDirectory],
    unsynced_parents: &[created_dirs::ParentIdentity],
    dest: &io::Result<Dest>,
) {
    #[cfg(unix)]
    if let Ok(dest) = dest {
        created_dirs::sync_shed_parents(created, unsynced_parents, dest);
    }
    #[cfg(not(unix))]
    let _ = (dest, unsynced_parents);
    sync_created_directories(created);
}

/// [`import_to`] with the importer injected, so the write path is testable
/// on both outcomes without a real ROM (`pack_format::path`'s pure-core
/// precedent).
///
/// The importer only builds bytes. Creating the file they go in and
/// publishing it are this module's, because both have to happen against
/// the destination directory's own handle rather than its path — see the
/// module docs.
fn import_to_with(
    rom_path: &Path,
    pack_path: &Path,
    import: impl FnOnce(&fs::File, &Path) -> Result<ImportedPack, ImportError>,
) -> Result<ImportOutcome, ImportRomError> {
    import_to_with_hooks(rom_path, pack_path, import, |_| {})
}

/// The failure for a temporary file that can no longer become the pack:
/// closes the handle, removes the file, and undoes the directories this run
/// created. `temp_removed` is what the removal reported, so a file left
/// behind is named rather than assumed gone.
fn abandon_temp_file(
    file: fs::File,
    dest: &Dest,
    dir: &Path,
    temp_name: &OsStr,
    created: &[created_dirs::CreatedDirectory],
    source: io::Error,
) -> ImportRomError {
    // The handle is dropped before the removal because Windows refuses to
    // unlink a file that is still open.
    drop(file);
    let temp_removed = dest.discard(temp_name);
    undo_created_directories(created);
    ImportRomError::TempFileFailed {
        temp_path: dir.join(temp_name),
        source,
        temp_removed,
    }
}

/// [`import_to_with`] with `before_dest` run once the destination's levels
/// exist and before the destination is acquired: the window a test swaps
/// the just-created directory in. Production passes a no-op.
fn import_to_with_hooks(
    rom_path: &Path,
    pack_path: &Path,
    import: impl FnOnce(&fs::File, &Path) -> Result<ImportedPack, ImportError>,
    before_dest: impl FnOnce(&Path),
) -> Result<ImportOutcome, ImportRomError> {
    // The ROM is opened once, before anything else looks at it, and every
    // question the import asks about it is asked of this handle: whether it
    // is the file the pack would be published over, and what its bytes are.
    // See the module docs — a path answers about whichever file it named
    // when it was asked, and the source path is not this run's to trust.
    let rom = open_rom(rom_path)?;

    let dir = pack_directory(pack_path);
    // Refused before anything is created: with no final component, or with
    // the destination spelled as a directory, there is no name to publish
    // onto that the player's own path leads back to.
    let Some(name) = pack_name(pack_path) else {
        return Err(ImportRomError::DestinationNamesNoFile {
            pack_path: pack_path.to_path_buf(),
        });
    };
    // The temporary file has to sit in the destination directory for the
    // rename to be atomic, so the directory is created before the import
    // runs rather than after it succeeds. The levels this run made answer
    // both of the questions that follow: which entries a successful run has
    // to leave durable, and which directories a failed one takes back.
    let creation = match create_directories_pinned(&dir) {
        Ok(creation) => creation,
        Err((created, source)) => {
            // The creation can fail after making outer levels; take those
            // back too, not just the levels of a fully created destination.
            undo_created_directories(&created);
            return Err(ImportRomError::CreateDirFailed {
                path: dir.clone(),
                source,
            });
        }
    };
    before_dest(&dir);
    let mut created = creation.created;

    // Everything from here on names files inside this one handle. A
    // directory component redirected after this open is a component
    // nothing looks at again.
    // The destination is opened through the walk's pin before the sync, so
    // the sync may shed that pin for its own reopen without ever reopening
    // the destination by identity.
    let dest_result = acquire_dest(&mut created, &dir, creation.final_directory.as_ref());
    // `Dest` holds its own handle now; the walk's descriptor is redundant
    // and must not take a slot the sync's or the temporary file's open needs.
    #[cfg(unix)]
    drop(creation.final_directory);
    sync_after_acquire(&mut created, &creation.unsynced_parents, &dest_result);
    let dest = match dest_result {
        Ok(dest) => dest,
        Err(source) => {
            undo_created_directories(&created);
            return Err(ImportRomError::OpenDirFailed {
                path: dir.clone(),
                source,
            });
        }
    };

    if let Err(err) = refuse_existing_directory(&dest, name, pack_path) {
        undo_created_directories(&created);
        return Err(err);
    }

    // `$POKEEMERALD_PACK` can name the file the player passed to
    // `--import-rom`, and it is the *publishing rename* that would drop the
    // pack on their cartridge image: the temporary file never shares the
    // ROM's name, so no guard on that name can see this. Refuse before
    // building a pack that has nowhere safe to go.
    if dest.is_same_file_as(name, &rom, rom_path) {
        undo_created_directories(&created);
        return Err(ImportRomError::DestinationIsSource {
            rom_path: rom_path.to_path_buf(),
        });
    }

    let temp_name = dest.temp_name();
    // Exclusive, and before the import runs: every byte is written through
    // this one handle, so nothing that happens during the import can make
    // the write land through another file. The directory entry itself is
    // only as trustworthy as the directory (see the module docs). A name
    // already taken fails here having created nothing, which is what
    // leaves that file to whoever does own it.
    let mut file = match open_shedding_pins(&mut created, || dest.create_new(&temp_name)) {
        Ok(file) => file,
        Err(source) => {
            undo_created_directories(&created);
            return Err(ImportRomError::TempFileFailed {
                temp_path: dir.join(&temp_name),
                source,
                temp_removed: true,
            });
        }
    };

    // The umask can have taken the owner's read bit, and the rename below
    // would carry that mode onto the installed pack.
    if let Err(source) = dest::restore_owner_access(&file) {
        return Err(abandon_temp_file(
            file, &dest, &dir, &temp_name, &created, source,
        ));
    }

    let pack = match import(&rom, rom_path) {
        Ok(pack) => pack,
        Err(source) => {
            drop(file);
            let temp_removed = dest.discard(&temp_name);
            undo_created_directories(&created);
            return Err(ImportRomError::Import {
                source,
                temp_path: Some(dir.join(&temp_name)),
                temp_removed,
            });
        }
    };

    // A write that dies part-way leaves a prefix of a pack, and the next
    // run would pick a different name and leave this one behind, so it goes
    // with the failure. The handle is dropped before the removal because
    // Windows refuses to unlink a file that is still open.
    //
    // `sync_all` is part of the write, not an optimization after it: the
    // rename below publishes a *name*, and a power loss that lands the
    // rename without the bytes would replace a pack that worked with a
    // truncated one. Reported like any other write failure, because an
    // import that cannot get the pack onto the disk has not succeeded.
    if let Err(source) = file
        .write_all(pack.bytes())
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
    {
        return Err(abandon_temp_file(
            file, &dest, &dir, &temp_name, &created, source,
        ));
    }
    drop(file);

    dest.publish(&temp_name, name).map_err(|source| {
        let temp_removed = dest.discard(&temp_name);
        undo_created_directories(&created);
        ImportRomError::PublishFailed {
            temp_removed,
            temp_path: dir.join(&temp_name),
            pack_path: pack_path.to_path_buf(),
            source,
        }
    })?;

    Ok(ImportOutcome {
        pack_path: pack_path.to_path_buf(),
        entry_count: pack.entry_count(),
        pack_bytes: pack.bytes().len(),
    })
}

/// The directory the pack file lives in.
///
/// A bare file name has no parent, and a parent of `""` is not a directory
/// any OS accepts, so both become the current directory.
fn pack_directory(pack_path: &Path) -> PathBuf {
    match pack_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The pack file's own name inside [`pack_directory`].
///
/// Every filesystem operation the import performs names its file this way,
/// relative to the pinned directory, so the name has to survive on its own.
/// It stays an [`OsStr`] end to end: the name the player's path spells is
/// the name published, byte for byte, even off UTF-8. A path with no final
/// component (a bare `..`, a filesystem root) names no file to publish and
/// is `None` — the caller refuses it rather than inventing a name. So does
/// one spelled as a directory, for the reason [`names_a_directory`] gives.
fn pack_name(pack_path: &Path) -> Option<&OsStr> {
    if names_a_directory(pack_path) {
        return None;
    }
    pack_path.file_name()
}

/// Whether `pack_path` is spelled as a directory rather than as a file.
///
/// [`Path::file_name`] answers about *components*, and a trailing separator
/// is not one: `…/pokeemerald.pack/` and `…/pokeemerald.pack/.` both hand
/// back `pokeemerald.pack`. Publishing under that name writes a file the
/// player's own path cannot reach — every OS resolves the separator they
/// typed, and a regular file behind one is `ENOTDIR` — while replacing
/// whatever already held the name. The loader reads `$POKEEMERALD_PACK`
/// back exactly as it was set ([`pack_format::default_pack_path`]'s first
/// rung), so the import would report success over a pack the next run
/// cannot open.
///
/// Separators and `.` are ASCII, and [`OsStr::to_string_lossy`] leaves
/// ASCII bytes alone, so a destination that is not UTF-8 reads correctly
/// here too.
fn names_a_directory(pack_path: &Path) -> bool {
    let text = pack_path.as_os_str().to_string_lossy();
    let mut tail = text.chars().rev();
    match tail.next() {
        // A trailing `.` is a directory spelling only after a separator:
        // `pokeemerald.pack.` is a file name that happens to end in one.
        Some('.') => tail.next().is_some_and(std::path::is_separator),
        Some(last) => std::path::is_separator(last),
        None => false,
    }
}

/// Refuse `name` if it already exists inside `dest` as a directory.
///
/// See [`Dest::name_is_directory`] for what counts and why.
fn refuse_existing_directory(
    dest: &Dest,
    name: &OsStr,
    pack_path: &Path,
) -> Result<(), ImportRomError> {
    if dest.name_is_directory(name) {
        Err(ImportRomError::DestinationIsDirectory {
            pack_path: pack_path.to_path_buf(),
        })
    } else {
        Ok(())
    }
}

/// The fixed leading part of every temporary pack name.
///
/// The dot keeps the file out of a casual directory listing while it
/// exists; the rest says who left it there, on the rare occasion a crash
/// between the create and the publish leaves one behind.
const TEMP_PREFIX: &str = ".pokeemerald-rs-import";

#[cfg(test)]
mod tests;
