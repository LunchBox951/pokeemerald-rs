//! `cargo xtask gen-rom-profile` (S-4, F-3, Discussion #71 policy C):
//! derive `rom-import`'s address table from a real ROM, once, and commit
//! the result to `crates/rom-import/src/profiles/bpee_rev0.rs`. The shipped
//! importer never scans a ROM; this developer-only tool is the one place a
//! heuristic runs.
//!
//! Every root is located by searching the ROM for the exact bytes the
//! `cargo xtask extract` pack holds for it (see [`pack_source`]), and is
//! accepted only when exactly one place matches. A tie is broken by a struct
//! back-reference or adjacency to an already-unique root, and the report
//! names which; otherwise it is an error, never a first-match-wins guess.
//! The one exception is [`plan::Resolution::ArbitraryAmongIdentical`], for
//! sheets whose duplicate candidates hold identical bytes, so the choice
//! cannot change the pack entry. The ROM is admitted only after
//! `rom_import`'s profile selection accepts its whole-file SHA-1, and
//! `--map` adds an independent witness ([`map_file`]).
//!
//! No ROM bytes leave this tool: the table carries offsets, lengths,
//! dimensions, counts, and names, plus the whole-file SHA-1 `rom_import`
//! already ships, and no other hash of ROM data. A pack missing the whole
//! fixed asset domain (fonts, tilesets, layouts, interface images and palettes) is
//! refused.

mod audio;
mod bag;
mod battle_anims;
mod battle_interface;
mod battle_messages;
mod battlers;
mod door_animation;
mod emit;
mod error;
mod evolution_scene;
mod field_messages;
mod fonts;
mod images;
mod interface;
mod intro_speeches;
mod inventory;
mod layouts;
mod locate;
mod lz77_blobs;
mod map_file;
mod mom_fresh_save_message;
mod naming_screen;
mod opening_scene;
mod pack_source;
mod palettes;
mod party_menu;
mod plan;
mod poke_ball;
mod search;
mod sight_trainer_intro_speeches;
mod sprites;
mod start_menu_messages;
mod starter_chooser;
mod text_window;
mod tilesets;
mod title;
mod trainer_battlers;
mod trainer_class_names;
mod trainer_defeat_speeches;
mod trainer_front;

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rom_import::{select_profile, Rom};

pub use error::GenRomProfileError;
pub(crate) use map_file::SymbolMap;
use pack_source::PackSource;
use plan::{ProfilePlan, ReportLine, SymbolExpectation};
use search::{Lz77Search, PointerIndex, RawSearch};

/// Default output, relative to the repo root.
pub const PROFILE_RELATIVE_PATH: &str = "crates/rom-import/src/profiles/bpee_rev0.rs";

/// One `gen-rom-profile` invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The ROM to derive addresses from.
    pub rom: PathBuf,
    /// Defaults to [`PROFILE_RELATIVE_PATH`] under the repo root.
    pub out: Option<PathBuf>,
    /// A GNU `ld` map to cross-check every address against.
    pub map: Option<PathBuf>,
}

/// What one generator run derived.
#[derive(Debug, Clone)]
pub struct GenReport {
    /// Where the module was written.
    pub out_path: PathBuf,
    /// One line per located root.
    pub lines: Vec<ReportLine>,
    /// Roots the `--map` cross-check confirmed by name.
    pub map_named: usize,
    /// Roots confirmed as some symbol's address, with no name asserted.
    pub map_confirmed: usize,
    /// Roots skipped as interior addresses.
    pub map_skipped: usize,
    /// Roots skipped as translation-unit-local symbols.
    pub map_local: usize,
    /// Whether a map was given.
    pub map_used: bool,
}

impl GenReport {
    /// Roots located.
    #[must_use]
    pub fn root_count(&self) -> usize {
        self.lines.len()
    }

    /// Roots resolved by something other than a unique signature.
    #[must_use]
    pub fn resolved_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.resolution != plan::Resolution::UniqueSignature)
            .count()
    }

    /// Roots picked arbitrarily from identical candidates.
    #[must_use]
    pub fn arbitrary_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.resolution == plan::Resolution::ArbitraryAmongIdentical)
            .count()
    }

    /// `None` without a map.
    #[must_use]
    pub fn map_summary(&self) -> Option<String> {
        self.map_used.then(|| {
            format!(
                "map cross-check: {} symbol name(s) matched, {} address(es) confirmed \
                 unnamed, {} interior address(es) skipped, {} translation-unit-local \
                 symbol(s) skipped",
                self.map_named, self.map_confirmed, self.map_skipped, self.map_local
            )
        })
    }
}

/// Read-only inputs shared by every locator.
pub struct Context<'a> {
    /// The validated ROM image.
    pub rom: &'a [u8],
    /// The pack holding each asset's expected bytes.
    pub pack: &'a PackSource,
    /// Batch search for uncompressed bytes.
    pub raw: RawSearch<'a>,
    /// Batch search for LZ77 streams.
    pub lz77: Lz77Search<'a>,
    /// Every aligned cartridge pointer in the image.
    pub pointers: PointerIndex,
    /// The `pokeemerald/` reference checkout.
    pub upstream: PathBuf,
    /// The `bag/` pack ids the checkout's inventory expects.
    pub bag_ids: Vec<String>,
}

fn locate_profile(
    ctx: &Context<'_>,
    lines: &mut Vec<ReportLine>,
) -> Result<ProfilePlan, GenRomProfileError> {
    inventory::preflight(ctx.pack, &ctx.bag_ids)?;
    // The battlers repeat the portraits' ROM art under their own ids, so they
    // are located from the portraits' plan rather than searched for again.
    let trainer_front = trainer_front::locate(ctx, lines)?;
    let trainer_battlers = trainer_battlers::locate(ctx, &trainer_front, lines)?;
    Ok(ProfilePlan {
        tilesets: tilesets::locate(ctx, lines)?,
        title_screen: title::locate(ctx, lines)?,
        sprites: sprites::locate(ctx, lines)?,
        layouts: layouts::locate(ctx, lines)?,
        fonts: fonts::locate(ctx, lines)?,
        font_images: fonts::locate_keypad_icons(ctx, lines)?,
        text_window: text_window::locate(ctx, lines)?,
        interface: interface::locate(ctx, lines)?,
        audio: audio::locate(ctx, lines)?,
        battle_messages: battle_messages::locate(ctx, lines)?,
        field_messages: field_messages::locate(ctx, lines)?,
        start_menu_messages: start_menu_messages::locate(ctx, lines)?,
        intro_speeches: intro_speeches::locate(ctx, lines)?,
        trainer_defeat_speeches: trainer_defeat_speeches::locate(ctx, lines)?,
        sight_trainer_intro_speeches: sight_trainer_intro_speeches::locate(ctx, lines)?,
        mom_fresh_save_message: mom_fresh_save_message::locate(ctx, lines)?,
        trainer_class_names: trainer_class_names::locate(ctx, lines)?,
        battle_anims: battle_anims::locate(ctx, lines)?,
        bag: bag::locate(ctx, lines)?,
        starter_chooser: starter_chooser::locate(ctx, lines)?,
        opening_scene: opening_scene::locate(ctx, lines)?,
        evolution_scene: evolution_scene::locate(ctx, lines)?,
        battle_interface: battle_interface::locate(ctx, lines)?,
        naming_screen: naming_screen::locate(ctx, lines)?,
        party_menu: party_menu::locate(ctx, lines)?,
        battlers: battlers::locate(ctx, lines)?,
        poke_ball: poke_ball::locate(ctx, lines)?,
        door_animation: door_animation::locate(ctx, lines)?,
        trainer_front,
        trainer_battlers,
    })
}

/// Derive the profile and write it.
///
/// # Errors
///
/// [`GenRomProfileError::RomUnusable`] if the ROM is not the supported
/// build, [`GenRomProfileError::OutputIsRom`] if the output names the same
/// file as the ROM, [`GenRomProfileError::PackUnreadable`] without a pack
/// to compare against, any locator failure,
/// [`GenRomProfileError::MapMismatch`] if a `--map` cross-check disagrees,
/// or [`GenRomProfileError::WriteFailed`].
pub fn run(options: &Options) -> Result<GenReport, GenRomProfileError> {
    let repo_root = crate::extract::repo_root();
    let rom = Rom::load(&options.rom).map_err(|err| GenRomProfileError::RomUnusable {
        path: options.rom.clone(),
        reason: err.to_string(),
    })?;

    let out_path = options
        .out
        .clone()
        .unwrap_or_else(|| repo_root.join(PROFILE_RELATIVE_PATH));
    // Asked before `select_profile` and before the search: the ROM is the
    // developer's own dump and cannot be regenerated. `write_module` asks
    // again after creating the output directory, which can change the answer.
    // Same refusal as `ImportRomError::DestinationIsSource`.
    if rom_import::overwrites_rom(&options.rom, &out_path) {
        return Err(GenRomProfileError::OutputIsRom {
            rom_path: options.rom.clone(),
            out_path,
        });
    }

    let profile = select_profile(&rom).map_err(|err| GenRomProfileError::RomUnusable {
        path: options.rom.clone(),
        reason: err.to_string(),
    })?;

    let pack = PackSource::load(&repo_root.join(pack_format::OUTPUT_RELATIVE_PATH))?;
    let upstream = repo_root.join("pokeemerald");
    let bag_ids = crate::extract::scope::bag_ids(&upstream).map_err(|err| {
        GenRomProfileError::UpstreamSource {
            path: upstream.clone(),
            reason: err.to_string(),
        }
    })?;
    let ctx = Context {
        rom: rom.bytes(),
        pack: &pack,
        raw: RawSearch::new(rom.bytes()),
        lz77: Lz77Search::new(rom.bytes()),
        pointers: PointerIndex::build(rom.bytes()),
        upstream,
        bag_ids,
    };

    generate(&ctx, &profile.sha1.to_string(), options, out_path)
}

/// Nothing is written unless locating and the map cross-check both succeed.
fn generate(
    ctx: &Context<'_>,
    sha1: &str,
    options: &Options,
    out_path: PathBuf,
) -> Result<GenReport, GenRomProfileError> {
    let mut lines = Vec::new();
    let plan = locate_profile(ctx, &mut lines)?;

    let map = cross_check(options.map.as_deref(), &mut lines)?;

    let module = emit::module(&plan, sha1, &lines);
    write_module(&options.rom, &out_path, &module)?;

    Ok(GenReport {
        out_path,
        lines,
        map_named: map.named,
        map_confirmed: map.confirmed,
        map_skipped: map.skipped,
        map_local: map.local,
        map_used: map.used,
    })
}

/// # Errors
///
/// [`GenRomProfileError::MissingPackEntry`] if the pack holds no
/// `interface/palette/*` entries at all or lacks a required fixed
/// interface palette, or any other
/// [`GenRomProfileError`] [`palettes::locate_unique`] raises.
fn locate_interface_palettes(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<Vec<plan::PalettePlan>, GenRomProfileError> {
    let ids = ctx.pack.ids_with_prefix("interface/palette/");
    if ids.is_empty() {
        return Err(GenRomProfileError::MissingPackEntry(
            "interface/palette/*".to_owned(),
        ));
    }
    inventory::require_interface_palettes(ctx.pack)?;
    palettes::locate_unique(ctx, &ids, &interface_palette_symbol, report)
}

/// The one interface palette extraction emits is `sMainMenuBgPal`, declared
/// `static` (`main_menu.c:406`), so a linker map cannot list it. An id with no
/// cited declaration keeps the any-symbol check instead of a guessed claim.
fn interface_palette_symbol(id: &str) -> SymbolExpectation {
    match id {
        crate::extract::scope::MAIN_MENU_BG_PALETTE_ID => {
            SymbolExpectation::Local("sMainMenuBgPal".to_owned())
        }
        _ => SymbolExpectation::Unnamed,
    }
}

/// Mark every line of `lines` that `local` names as a translation-unit-local
/// `static`, which a linker map does not list.
///
/// A locator that reports through shared helpers
/// ([`images::locate_images`], [`palettes::locate_unique`]) leaves each root
/// [`SymbolExpectation::Unnamed`]; its domain calls this once on the lines it
/// added, from a table of upstream declarations.
fn mark_local_roots(lines: &mut [ReportLine], local: &dyn Fn(&str) -> Option<&'static str>) {
    for line in lines {
        if let Some(name) = local(&line.id) {
            line.symbol = SymbolExpectation::Local(name.to_owned());
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct MapCheck {
    /// Roots whose expected symbol name the map confirmed.
    named: usize,
    /// Roots the map placed a symbol at, without a name to assert.
    confirmed: usize,
    /// Roots skipped because their address is interior to another symbol.
    skipped: usize,
    /// Roots skipped because their symbol is local to a translation unit.
    local: usize,
    /// Whether a map was given at all.
    used: bool,
}

/// Interior and translation-unit-local roots are skipped (a linker map lists
/// only global symbols). A disagreement is an error, not an annotation.
fn cross_check(
    map_path: Option<&Path>,
    lines: &mut [ReportLine],
) -> Result<MapCheck, GenRomProfileError> {
    let Some(map_path) = map_path else {
        return Ok(MapCheck::default());
    };
    let map = SymbolMap::load(map_path)?;
    let mut check = MapCheck {
        used: true,
        ..MapCheck::default()
    };
    for line in lines.iter_mut() {
        match line.symbol {
            SymbolExpectation::Interior => {
                check.skipped += 1;
                continue;
            }
            SymbolExpectation::Local(_) => {
                check.local += 1;
                continue;
            }
            _ => {}
        }
        let symbols = map.symbols_at(line.addr);
        let accepted = match &line.symbol {
            SymbolExpectation::Interior | SymbolExpectation::Local(_) => {
                unreachable!("skipped above")
            }
            SymbolExpectation::Unnamed => !symbols.is_empty(),
            SymbolExpectation::Exact(name) => symbols.iter().any(|found| found == name),
            SymbolExpectation::Contains(fragments) => symbols
                .iter()
                .any(|found| fragments.iter().all(|fragment| found.contains(fragment))),
        };
        if !accepted {
            return Err(GenRomProfileError::MapMismatch {
                id: line.id.clone(),
                generated: line.addr,
                expected: describe(&line.symbol),
                found: symbols.join(", "),
            });
        }
        if matches!(line.symbol, SymbolExpectation::Unnamed) {
            check.confirmed += 1;
        } else {
            check.named += 1;
        }
        let named = symbols.join(", ");
        line.note = Some(match line.note.take() {
            Some(existing) => format!("{existing}; map: {named}"),
            None => format!("map: {named}"),
        });
    }
    Ok(check)
}

fn describe(expectation: &SymbolExpectation) -> String {
    match expectation {
        SymbolExpectation::Interior => "an interior address".to_owned(),
        SymbolExpectation::Local(name) => format!("the translation-unit-local `{name}`"),
        SymbolExpectation::Unnamed => "any symbol".to_owned(),
        SymbolExpectation::Exact(name) => format!("the symbol `{name}`"),
        SymbolExpectation::Contains(fragments) => {
            format!("a symbol containing {}", fragments.join(" + "))
        }
    }
}

/// Repeats [`run`]'s ROM-overwrite guard after creating the parent: an
/// `--out absent/../emerald.gba` beside the ROM resolves to nothing until
/// the parent exists, and `rom_import::overwrites_rom` answers `false` for
/// what it cannot resolve.
fn write_module(rom_path: &Path, path: &Path, module: &str) -> Result<(), GenRomProfileError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| GenRomProfileError::WriteFailed {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;
    }
    if rom_import::overwrites_rom(rom_path, path) {
        return Err(GenRomProfileError::OutputIsRom {
            rom_path: rom_path.to_path_buf(),
            out_path: path.to_path_buf(),
        });
    }
    publish(path, module)
}

/// Never a truncating write onto `path`: the rename replaces a name, so a
/// hard link to the ROM that `rom_import::overwrites_rom` cannot see off
/// Unix loses only the alias. A mid-write death also keeps the old profile.
fn publish(path: &Path, module: &str) -> Result<(), GenRomProfileError> {
    publish_with(path, |file, _temp| file.write_all(module.as_bytes()))
}

/// [`publish`] with the write injected for tests; `write` receives the
/// staging file's path, picked inside this call.
///
/// The staging file lives in a directory created for this call alone, so no
/// other writer shares its name space. On Unix that directory is `0700`: a
/// writer under another account cannot plant, replace, or delete anything in
/// it. The retained descriptor then backs every step that acts on the
/// pathname: the rename that publishes and the unlink that cleans up each
/// run only once the entry at the path is that descriptor's file (same device
/// and inode), so an entry substituted before the check is neither published
/// nor deleted.
///
/// Neither check binds the rename to the descriptor: `std` has no
/// descriptor-relative rename, so a writer with this account's own access can
/// still swap the entry after the check and before the rename or unlink, and
/// that swap is neither prevented nor detected. Excluding that
/// writer needs a handle-relative rename (`rustix`, held back by #2807 and
/// #2873). Windows has no `std` way to make the directory private either: the
/// staging file is opened sharing nothing, which blocks every other opener
/// while it is held, but the hold must end before the rename.
fn publish_with(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File, &Path) -> std::io::Result<()>,
) -> Result<(), GenRomProfileError> {
    let failed = |err: std::io::Error| GenRomProfileError::WriteFailed {
        path: path.to_path_buf(),
        reason: err.to_string(),
    };
    let stage = create_staging_dir(&temp_sibling(path)).map_err(failed)?;
    let temp = stage.join("profile.tmp");
    let mut staged = match Staged::create(&temp) {
        Ok(staged) => staged,
        Err(err) => return Err(failed(remove_dir_after(&stage, err))),
    };
    // The umask can have taken the owner's read bit, and the rename below
    // would carry that mode onto the published module.
    let result = restore_owner_access(&staged.file)
        .and_then(|()| write(&mut staged.file, &temp))
        .and_then(|()| staged.file.sync_all())
        .and_then(|()| staged.require_ours(&temp))
        .and_then(|()| {
            #[cfg(windows)]
            staged.release_hold();
            std::fs::rename(&temp, path)
        });
    match result {
        Ok(()) => std::fs::remove_dir(&stage).map_err(|err| {
            failed(std::io::Error::new(
                err.kind(),
                format!(
                    "the profile was published, but the staging directory `{}` could not be removed: {err}",
                    stage.display()
                ),
            ))
        }),
        Err(err) => Err(failed(clean_up_after(staged, &temp, &stage, err))),
    }
}

/// Creates `dir` exclusively, so nothing already at the name is reused, and
/// leaves it readable and writable by this account alone.
fn create_staging_dir(dir: &Path) -> std::io::Result<PathBuf> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;

        builder.mode(0o700);
    }
    builder.create(dir)?;
    // A umask that strips owner bits would leave a directory this run cannot
    // enter, and `mode` above never grants more than the umask allows.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        if let Err(err) = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)) {
            return Err(remove_dir_after(dir, err));
        }
    }
    Ok(dir.to_path_buf())
}

/// The staging file this run created, and what lets it tell that file from
/// another entry at the same path.
struct Staged {
    /// The descriptor that created the file. Its file cannot be freed while it
    /// is open, so no later entry can inherit its identity. Windows ends it
    /// before the rename and the cleanup, which it would otherwise block.
    file: std::fs::File,
    /// Reads the file's identity wherever its name has gone, without blocking
    /// the rename or the delete of the entry.
    #[cfg(windows)]
    witness: std::fs::File,
}

impl Staged {
    /// Creates `path` exclusively; an existing file, directory, or symlink
    /// there is refused, never followed or truncated.
    fn create(path: &Path) -> std::io::Result<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;

            // Nothing shared: until the hold ends no other opener can open,
            // delete, or rename the entry.
            options.share_mode(0);
        }
        let file = options.open(path)?;
        #[cfg(windows)]
        let witness = {
            let witness = open_without_access(path)?;
            if win_fs::WindowsFileIdentity::of(&witness)? != win_fs::WindowsFileIdentity::of(&file)?
            {
                return Err(std::io::Error::other(format!(
                    "the witness opened at {} is not the staging file",
                    path.display()
                )));
            }
            witness
        };
        Ok(Self {
            file,
            #[cfg(windows)]
            witness,
        })
    }

    /// Whether `path` holds the very file [`Self::file`] created: a regular
    /// file, not a symlink to it, with the same device and inode.
    #[cfg(unix)]
    fn is_ours(&self, path: &Path) -> std::io::Result<bool> {
        use std::os::unix::fs::MetadataExt as _;

        let found = std::fs::symlink_metadata(path)?;
        let held = self.file.metadata()?;
        Ok(found.is_file() && (held.dev(), held.ino()) == (found.dev(), found.ino()))
    }

    /// Whether `path` holds the very file the witness refers to. The identities
    /// are read now, not remembered: on FAT they move with a rename.
    #[cfg(windows)]
    fn is_ours(&self, path: &Path) -> std::io::Result<bool> {
        let fresh = open_without_access(path)?;
        Ok(fresh.metadata()?.file_type().is_file()
            && win_fs::WindowsFileIdentity::of(&fresh)?
                == win_fs::WindowsFileIdentity::of(&self.witness)?)
    }

    /// Where there is no identity to read back, the entry is taken to be ours.
    #[cfg(not(any(unix, windows)))]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "one signature for every platform; only the unix and windows arms can fail to read an identity"
    )]
    fn is_ours(&self, _path: &Path) -> std::io::Result<bool> {
        Ok(true)
    }

    /// [`Self::is_ours`] as an error, so a substituted entry stops the publish.
    fn require_ours(&self, path: &Path) -> std::io::Result<()> {
        if self.is_ours(path)? {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "the staging file `{}` was replaced before it could be published",
                path.display()
            )))
        }
    }

    /// Ends the hold where the platform needs it ended: Windows refuses to
    /// rename or delete an entry whose open handle shares nothing, the holder's
    /// own rename included.
    #[cfg(windows)]
    fn release_hold(&mut self) {
        // A handle that shares nothing cannot be reopened, so the witness
        // stands in for the descriptor; the placeholder is the witness's own
        // clone and is never written.
        if let Ok(placeholder) = self.witness.try_clone() {
            drop(std::mem::replace(&mut self.file, placeholder));
        }
    }
}

/// Opens `path` asking for no access and sharing everything, without
/// following a final symlink: Windows' sharing check does not apply to such an
/// open, so it coexists with the exclusive hold and never blocks a rename or a
/// delete of the entry.
#[cfg(windows)]
fn open_without_access(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt as _;

    const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_ALL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// Give `file`'s owner read and write access if the umask took either, and
/// leave every other mode bit as it is.
///
/// `OpenOptions` asks for `0o666`, and a umask that strips the owner bits
/// (`0444`) leaves a file its owner can no longer read; the publishing rename
/// would install that mode over a readable module. The mode changes only when
/// an owner bit is missing, through the descriptor that created the file.
#[cfg(unix)]
fn restore_owner_access(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    const OWNER: u32 = 0o600;
    let mut permissions = file.metadata()?.permissions();
    let mode = permissions.mode();
    if mode & OWNER != OWNER {
        permissions.set_mode(mode | OWNER);
        file.set_permissions(permissions)?;
    }
    Ok(())
}

/// Off Unix a file has no owner mode bits to restore.
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "one signature for every platform; only the unix arm can fail to change a mode"
)]
fn restore_owner_access(_file: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}

/// Removes what a failed publish left behind, but only what this run owns,
/// and folds the outcome into `original`, keeping its `ErrorKind`, because
/// [`temp_sibling`] never reuses a name and nothing would clean it later.
///
/// An entry at `temp` that is not the staging file this run created is another
/// writer's: it is left in place, with its directory, and named. `NotFound`
/// means nothing was left to remove.
fn clean_up_after(
    staged: Staged,
    temp: &Path,
    stage: &Path,
    original: std::io::Error,
) -> std::io::Error {
    let kept = |why: String| {
        std::io::Error::new(
            original.kind(),
            format!(
                "{original} (additionally, `{}` was left in place: {why})",
                temp.display()
            ),
        )
    };
    let ours = staged.is_ours(temp);
    // Windows defers a delete until every handle to the file is closed, which
    // would leave the directory non-empty for the removal below.
    drop(staged);
    match ours {
        Ok(true) => {}
        Ok(false) => return kept("it is not the staging file this run created".to_owned()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return remove_dir_after(stage, original);
        }
        Err(err) => return kept(format!("its owner could not be confirmed: {err}")),
    }
    match std::fs::remove_file(temp) {
        Ok(()) => remove_dir_after(stage, original),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => remove_dir_after(stage, original),
        Err(cleanup_err) => std::io::Error::new(
            original.kind(),
            format!(
                "{original} (additionally, failed to remove partial profile `{}`: {cleanup_err})",
                temp.display()
            ),
        ),
    }
}

/// Removes the empty staging directory `dir`, folding a failure into
/// `original`. A directory something else has filled is not emptied.
fn remove_dir_after(dir: &Path, original: std::io::Error) -> std::io::Error {
    match std::fs::remove_dir(dir) {
        Ok(()) => original,
        Err(cleanup_err) if cleanup_err.kind() == std::io::ErrorKind::NotFound => original,
        Err(cleanup_err) => std::io::Error::new(
            original.kind(),
            format!(
                "{original} (additionally, failed to remove staging directory `{}`: {cleanup_err})",
                dir.display()
            ),
        ),
    }
}

/// The staging directory's name, beside `path` so the rename never crosses
/// filesystems. The clock and `RandomState` salt keep concurrent runs apart
/// where a PID alone would not (separate PID namespaces); [`publish_with`]'s
/// exclusive directory create turns a collision into an error.
fn temp_sibling(path: &Path) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let salt = RandomState::new().build_hasher().finish();
    // No basename, so the name fits any component limit the output's does.
    path.with_file_name(format!(
        ".profile.{}.{nanos:x}.{salt:x}.tmp",
        std::process::id()
    ))
}

#[cfg(test)]
mod battle_anim_tests;
#[cfg(test)]
mod battle_message_tests;
#[cfg(test)]
mod field_message_tests;
#[cfg(test)]
mod intro_speech_tests;
#[cfg(test)]
mod inventory_tests;
#[cfg(test)]
mod start_menu_message_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trainer_class_name_tests;
#[cfg(test)]
mod trainer_defeat_speech_tests;
