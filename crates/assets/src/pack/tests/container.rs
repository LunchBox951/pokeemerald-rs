use super::super::{AssetPack, EntryKind, PackError, FORMAT_VERSION};
use super::shared::{
    image_meta, pack_bytes, synthetic_pack, write_pack, write_pack_with, write_synthetic_pack,
    Entry, EXPECTED_FRAME_HEIGHT, EXPECTED_FRAME_WIDTH, IMAGE_KIND_TAG, PALETTE_KIND_TAG,
    TEXT_WINDOW_BIT_DEPTH, TEXT_WINDOW_PALETTE_COLOR_COUNT,
};

const UNSUPPORTED_NEWER_FORMAT_VERSION: u32 = 99;
const FORMAT_VERSION_FIELD: std::ops::Range<usize> = 8..12;

#[test]
fn loads_and_reads_every_entry_kind() {
    let path = write_synthetic_pack("read-kinds");
    let pack = AssetPack::load(&path).unwrap();

    let image = pack.image("tileset/test/tiles").unwrap();
    assert_eq!(image.width, 2);
    assert_eq!(image.height, 2);
    assert_eq!(image.bit_depth, 8);
    assert_eq!(image.pixels, &[1, 2, 3, 4]);

    let palette = pack.palette("tileset/test/palette/00").unwrap();
    assert_eq!(palette.color_count, 2);
    assert_eq!(palette.color(0), Some(0x7FFF));
    assert_eq!(palette.color(1), Some(0x0000));
    assert_eq!(palette.color(2), None);
    assert_eq!(palette.colors().collect::<Vec<_>>(), vec![0x7FFF, 0x0000]);

    let raw = pack.raw("tileset/test/metatiles").unwrap();
    assert_eq!(raw, &[9, 9, 9]);

    let _ = std::fs::remove_file(path);
}

#[test]
fn entries_walks_the_whole_directory_in_sorted_order() {
    let path = write_synthetic_pack("entries");
    let pack = AssetPack::load(&path).unwrap();

    let ids: Vec<&str> = pack.entries().map(|e| e.id.as_str()).collect();
    assert!(ids.contains(&"tileset/test/tiles"));
    assert!(ids.contains(&"tileset/test/palette/00"));
    assert!(ids.contains(&"tileset/test/metatiles"));
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);

    let entry = pack
        .entries()
        .find(|e| e.id == "tileset/test/metatiles")
        .unwrap();
    assert_eq!(entry.kind, EntryKind::Raw);
    assert_eq!(
        &pack.bytes()[entry.offset..entry.offset + entry.length],
        pack.raw("tileset/test/metatiles").unwrap()
    );

    let _ = std::fs::remove_file(path);
}

#[test]
fn tileset_handle_needs_all_sixteen_palettes() {
    let path = write_synthetic_pack("missing-slots");
    let pack = AssetPack::load(&path).unwrap();
    let err = pack.tileset("test").unwrap_err();
    assert!(matches!(err, PackError::UnknownAsset(id) if id == "tileset/test/palette/01"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn unknown_asset_id_is_reported() {
    let path = write_synthetic_pack("unknown-id");
    let pack = AssetPack::load(&path).unwrap();
    let err = pack.image("does/not/exist").unwrap_err();
    assert!(matches!(err, PackError::UnknownAsset(id) if id == "does/not/exist"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn wrong_kind_is_reported() {
    let path = write_synthetic_pack("wrong-kind");
    let pack = AssetPack::load(&path).unwrap();
    let err = pack.palette("tileset/test/tiles").unwrap_err();
    assert!(matches!(
        err,
        PackError::WrongKind {
            expected: "palette",
            actual: "image",
            ..
        }
    ));
    let _ = std::fs::remove_file(path);
}

#[test]
fn missing_pack_file_gives_the_required_diagnostic() {
    let err = AssetPack::load(std::path::Path::new("/definitely/does/not/exist.pack")).unwrap_err();
    assert!(matches!(err, PackError::NotFound(_)));
    // Pinned whole: the message serves two audiences, and dropping either
    // half strands one of them (Discussion #71 policy A and policy C).
    assert_eq!(
        err.to_string(),
        "asset pack not found at `/definitely/does/not/exist.pack`: players run \
         `pokeemerald-rs --import-rom <path to your Pokemon Emerald (US) ROM>`; developers \
         run `./init.sh` then `cargo xtask extract`"
    );
}

#[test]
fn bad_magic_is_rejected() {
    let path = write_synthetic_pack("bad-magic");
    let mut bytes = synthetic_pack();
    bytes[0] = 0;
    std::fs::write(&path, &bytes).unwrap();
    let err = AssetPack::load(&path).unwrap_err();
    assert_eq!(err, PackError::BadMagic);
    let _ = std::fs::remove_file(path);
}

#[test]
fn unsupported_version_is_rejected() {
    let path = write_synthetic_pack("bad-version");
    let mut bytes = synthetic_pack();
    bytes[FORMAT_VERSION_FIELD].copy_from_slice(&UNSUPPORTED_NEWER_FORMAT_VERSION.to_le_bytes());
    std::fs::write(&path, &bytes).unwrap();
    let err = AssetPack::load(&path).unwrap_err();
    assert_eq!(
        err,
        PackError::UnsupportedVersion(UNSUPPORTED_NEWER_FORMAT_VERSION)
    );
    assert_eq!(
        err.to_string(),
        "asset pack: unsupported format version `99`: the pack uses a newer format than \
         this build supports; players rebuild it with `pokeemerald-rs --import-rom <path \
         to your Pokemon Emerald (US) ROM>`, developers with `cargo xtask extract`"
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_pack_newer_than_this_build_is_not_described_as_older() {
    let newer = PackError::UnsupportedVersion(FORMAT_VERSION + 1).to_string();
    assert!(
        newer.contains(&(FORMAT_VERSION + 1).to_string()),
        "the diagnostic must name the version found: {newer}"
    );
    assert!(
        !newer.contains("predates"),
        "a pack newer than this build must not be reported as older: {newer}"
    );
    assert_ne!(
        newer,
        PackError::UnsupportedVersion(FORMAT_VERSION - 1).to_string(),
        "an older and a newer pack stand in opposite relations to this build"
    );
}

#[test]
fn a_pack_older_than_this_build_is_described_as_predating_it() {
    let path = write_synthetic_pack("older-version");
    let mut bytes = synthetic_pack();
    let older = FORMAT_VERSION - 1;
    bytes[FORMAT_VERSION_FIELD].copy_from_slice(&older.to_le_bytes());
    std::fs::write(&path, &bytes).unwrap();
    let err = AssetPack::load(&path).unwrap_err();
    assert_eq!(err, PackError::UnsupportedVersion(older));
    assert_eq!(
        err.to_string(),
        format!(
            "asset pack: unsupported format version `{older}`: the pack predates this \
             build's format; players rebuild it with `pokeemerald-rs --import-rom <path \
             to your Pokemon Emerald (US) ROM>`, developers with `cargo xtask extract`"
        )
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn truncated_pack_is_rejected() {
    let path = write_synthetic_pack("truncated");
    let bytes = synthetic_pack();
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    let err = AssetPack::load(&path).unwrap_err();
    assert_eq!(err, PackError::Truncated);
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_entry_whose_payload_contradicts_its_metadata_is_refused_at_load() {
    let truncated_palette = write_pack(
        "misshapen-palette",
        &pack_bytes(vec![Entry {
            id: "text-window/palette/text_pal2",
            kind_tag: PALETTE_KIND_TAG,
            meta: TEXT_WINDOW_PALETTE_COLOR_COUNT.to_le_bytes().to_vec(),
            payload: vec![0x55u8, 0x00, 0x66, 0x00, 0x77, 0x00, 0x88, 0x00],
        }]),
    );
    assert!(matches!(
        AssetPack::load(&truncated_palette).unwrap_err(),
        PackError::Truncated
    ));
    let _ = std::fs::remove_file(truncated_palette);

    let truncated_image = write_pack(
        "misshapen-image",
        &pack_bytes(vec![Entry {
            id: "text-window/image/4",
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(
                EXPECTED_FRAME_WIDTH,
                EXPECTED_FRAME_HEIGHT,
                TEXT_WINDOW_BIT_DEPTH,
            ),
            payload: vec![0u8, 1, 2],
        }]),
    );
    assert!(matches!(
        AssetPack::load(&truncated_image).unwrap_err(),
        PackError::Truncated
    ));
    let _ = std::fs::remove_file(truncated_image);
}

#[test]
fn default_path_ends_with_expected_relative_path() {
    if std::env::var_os(pack_format::PACK_PATH_ENV).is_some()
        || pack_format::user_pack_path().is_some_and(|p| p.is_file())
    {
        return;
    }
    let path = AssetPack::default_path();
    assert!(path.ends_with("assets-pack/pokeemerald.pack"));
}

#[test]
fn repo_pack_path_is_the_workspace_roots_own_extract_output() {
    let path = AssetPack::repo_pack_path();
    assert!(path.is_absolute(), "{} must be absolute", path.display());
    assert!(path.ends_with(pack_format::OUTPUT_RELATIVE_PATH));

    let root = path
        .parent()
        .and_then(std::path::Path::parent)
        .expect("the pack sits two components under the root it names");
    let manifest = std::fs::read_to_string(root.join("Cargo.toml"))
        .expect("the root repo_pack_path names must hold a Cargo manifest");
    assert!(
        manifest.contains("[workspace]"),
        "{} must be this workspace's root, not an install location",
        root.display()
    );
}

#[cfg(unix)]
#[test]
fn write_pack_does_not_follow_a_preplanted_symlink() {
    const SENTINEL: &[u8] = b"precious";
    let hint = "symlink-regression";
    let link = super::shared::pack_fixture_path(hint, 0);
    let _ = std::fs::remove_file(&link);
    // Exclusively created, so the sentinel itself never follows a planted link.
    let target = write_pack("symlink-regression-target", SENTINEL);
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let bytes = synthetic_pack();
    let path = write_pack(hint, &bytes);

    let target_after = std::fs::read(&target).unwrap();
    let written = std::fs::read(&path).unwrap();
    let link_is_symlink = std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink();
    let distinct = path != link;
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&target);

    assert!(target_after == SENTINEL, "symlink target was modified");
    assert!(
        link_is_symlink && distinct,
        "fixture reused the symlink path"
    );
    assert!(written == bytes, "fixture bytes differ");
}

/// A directory this test created, and so owns. `create_dir` refuses an existing
/// entry (a symlink included), so a leftover from an earlier run with this
/// process id is never adopted; the next name is tried instead. Dropping the
/// guard removes only this directory.
struct OwnedScratchDir(std::path::PathBuf);

impl OwnedScratchDir {
    fn new(hint: &str) -> Self {
        for attempt in 0..64 {
            let path = std::env::temp_dir().join(format!(
                "pokeemerald-rs-assets-pack-test-{hint}-{}-{attempt}.dir",
                std::process::id()
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => panic!("create scratch dir {}: {err}", path.display()),
            }
        }
        panic!("no unowned scratch dir name for {hint}");
    }

    /// Where the fixture for the candidate `path` lives: inside this directory,
    /// never at the shared temp-dir name the candidate asks for.
    fn slot(&self, path: &std::path::Path) -> std::path::PathBuf {
        self.0
            .join(path.file_name().expect("a candidate names a file"))
    }

    fn create(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::shared::create_exclusive(&self.slot(path))
    }
}

impl Drop for OwnedScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn panic_message(outcome: std::thread::Result<std::path::PathBuf>) -> String {
    *outcome
        .expect_err("the writer must panic")
        .downcast::<String>()
        .unwrap()
}

#[test]
fn write_pack_skips_a_name_that_answers_access_denied() {
    const REFUSED_NAMES: usize = 2;
    let bytes = synthetic_pack();
    let scratch = OwnedScratchDir::new("access-denied-skip");
    let mut asked = Vec::new();
    let path = write_pack_with("access-denied-skip", &bytes, |path| {
        asked.push(path.to_path_buf());
        if asked.len() <= REFUSED_NAMES {
            Err(std::io::ErrorKind::PermissionDenied.into())
        } else {
            scratch.create(path)
        }
    });

    let written = std::fs::read(scratch.slot(&path)).unwrap();

    assert_eq!(asked.len(), REFUSED_NAMES + 1, "names asked: {asked:?}");
    assert_eq!(Some(&path), asked.last(), "returned a name not accepted");
    assert!(
        asked.windows(2).all(|pair| pair[0] != pair[1]),
        "a refused name was asked again: {asked:?}"
    );
    assert!(written == bytes, "fixture bytes differ");
}

#[test]
fn write_pack_tries_exactly_sixty_four_names_before_giving_up() {
    const LIMIT: usize = 64;
    let bytes = synthetic_pack();

    let scratch = OwnedScratchDir::new("access-denied-limit-reached");
    let mut asked = Vec::new();
    let path = write_pack_with("access-denied-limit-reached", &bytes, |path| {
        asked.push(path.to_path_buf());
        if asked.len() < LIMIT {
            Err(std::io::ErrorKind::PermissionDenied.into())
        } else {
            scratch.create(path)
        }
    });
    let written = std::fs::read(scratch.slot(&path)).unwrap();
    assert_eq!(asked.len(), LIMIT, "names asked: {asked:?}");
    assert_eq!(Some(&path), asked.last(), "returned a name not accepted");
    assert!(written == bytes, "fixture bytes differ");

    let mut asked = Vec::new();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        write_pack_with("access-denied-limit-exceeded", &[], |path| {
            asked.push(path.to_path_buf());
            Err(std::io::ErrorKind::PermissionDenied.into())
        })
    }));
    let message = panic_message(outcome);
    assert_eq!(asked.len(), LIMIT, "names asked: {asked:?}");
    assert!(
        message.contains(&asked[LIMIT - 1].display().to_string()),
        "panic does not name the last path: {message}"
    );
}

#[test]
fn write_pack_gives_up_on_a_persistent_access_denied_naming_the_path() {
    let mut asked = Vec::new();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        write_pack_with("access-denied-persistent", &[], |path| {
            asked.push(path.to_path_buf());
            Err(std::io::ErrorKind::PermissionDenied.into())
        })
    }));

    let message = panic_message(outcome);
    let last = asked.last().expect("the writer asked for no name");
    let mut distinct = asked.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), asked.len(), "a name was asked twice");
    assert!(
        message.contains(&last.display().to_string()),
        "panic does not name the last path: {message}"
    );
}

#[test]
fn write_pack_panics_at_once_on_an_error_that_is_not_a_taken_name() {
    let mut asked = Vec::new();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        write_pack_with("other-error", &[], |path| {
            asked.push(path.to_path_buf());
            Err(std::io::ErrorKind::NotFound.into())
        })
    }));

    let message = panic_message(outcome);
    assert_eq!(asked.len(), 1, "names asked: {asked:?}");
    assert!(
        message.contains(&asked[0].display().to_string()),
        "panic does not name the path: {message}"
    );
}

#[test]
fn a_pack_from_the_format_without_the_keypad_sheet_is_refused_on_load() {
    const PREVIOUS_FORMAT_VERSION: u32 = 12;
    let path = write_synthetic_pack("keypad-icons-previous-version");
    let mut bytes = synthetic_pack();
    bytes[FORMAT_VERSION_FIELD].copy_from_slice(&PREVIOUS_FORMAT_VERSION.to_le_bytes());
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(
        AssetPack::load(&path).map(|_| ()),
        Err(PackError::UnsupportedVersion(PREVIOUS_FORMAT_VERSION))
    );
    let _ = std::fs::remove_file(path);
}

/// What an entry at a shared candidate name is, seen without opening anything
/// that could block: a regular file by its bytes, a symlink by its target, and
/// any other kind (a FIFO, a socket, a device, a directory) by its type alone.
/// A regular file that cannot be read is seen by its length and modification
/// time, so an edit to it still compares unequal.
#[derive(Debug, PartialEq, Eq)]
enum Observed {
    Regular(Vec<u8>),
    Unreadable {
        len: u64,
        modified: Option<std::time::SystemTime>,
    },
    Symlink(std::path::PathBuf),
    Special(std::fs::FileType),
}

/// `O_NONBLOCK` where its value is fixed for the target, as `xtask`'s
/// `rom_build` pins it; the assets crate carries no libc dependency. It has no
/// effect on reads from a regular file. Elsewhere the open is plain.
#[cfg(unix)]
const O_NONBLOCK: Option<i32> = if cfg!(all(
    any(target_os = "linux", target_os = "android"),
    any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "riscv64",
        target_arch = "powerpc64",
        target_arch = "s390x"
    )
)) {
    Some(0o4000)
} else if cfg!(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)) {
    Some(0x0004)
} else {
    None
};

/// `symlink_metadata` names the entry's own type, so only a regular file is ever
/// opened. `fs::read` of a FIFO with no writer, or of a symlink to one, waits
/// forever, and a FIFO can replace the regular file between the type check and
/// the open: the open is non-blocking and the opened handle is checked again,
/// so a swapped-in entry is reported by its type instead of read. `None` means
/// the entry is gone.
fn observe(path: &std::path::Path) -> Option<Observed> {
    use std::io::Read;
    let before = std::fs::symlink_metadata(path).ok()?;
    let kind = before.file_type();
    if kind.is_symlink() {
        return std::fs::read_link(path).ok().map(Observed::Symlink);
    }
    if !kind.is_file() {
        return Some(Observed::Special(kind));
    }
    let unreadable = Observed::Unreadable {
        len: before.len(),
        modified: before.modified().ok(),
    };
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    if let Some(flag) = O_NONBLOCK {
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, flag);
    }
    let Ok(mut file) = options.open(path) else {
        return Some(unreadable);
    };
    let Ok(after) = file.metadata() else {
        return Some(unreadable);
    };
    if !after.is_file() {
        return Some(Observed::Special(after.file_type()));
    }
    let mut bytes = Vec::new();
    match file.read_to_end(&mut bytes) {
        Ok(_) => Some(Observed::Regular(bytes)),
        Err(_) => Some(unreadable),
    }
}

/// An entry at a shared candidate name that the test must leave as it found it.
/// A vacant name gets `contents`, created exclusively, and is the test's to
/// remove; an occupied name belongs to someone else and is only observed.
struct Occupant {
    path: std::path::PathBuf,
    owned: bool,
    expected: Option<Observed>,
}

impl Occupant {
    fn at(path: std::path::PathBuf, contents: &[u8]) -> Self {
        use std::io::Write;
        match super::shared::create_exclusive(&path) {
            Ok(mut file) => {
                file.write_all(contents).unwrap();
                Self {
                    path,
                    owned: true,
                    expected: Some(Observed::Regular(contents.to_vec())),
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                let expected = observe(&path);
                Self {
                    path,
                    owned: false,
                    expected,
                }
            }
            Err(err) => panic!("occupy {}: {err}", path.display()),
        }
    }

    fn is_unchanged(&self) -> bool {
        std::fs::symlink_metadata(&self.path).is_ok() && observe(&self.path) == self.expected
    }
}

impl Drop for Occupant {
    fn drop(&mut self) {
        if self.owned {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[test]
fn access_denied_skip_fixture_leaves_a_preexisting_accepted_candidate_untouched() {
    const PLANTED: &[u8] = b"not the fixture's file";
    // The third candidate is the one the skip regression accepts.
    let planted = Occupant::at(
        super::shared::pack_fixture_path("access-denied-skip", 2),
        PLANTED,
    );
    let outcome = std::panic::catch_unwind(write_pack_skips_a_name_that_answers_access_denied);
    assert!(
        planted.is_unchanged(),
        "the skip fixture changed an entry it did not create"
    );
    assert!(
        outcome.is_ok(),
        "the skip regression failed beside a planted entry"
    );
}

#[test]
fn limit_fixture_leaves_a_preexisting_accepted_candidate_untouched() {
    const PLANTED: &[u8] = b"not the fixture's file";
    // The sixty-fourth candidate is the one the limit regression accepts.
    let planted = Occupant::at(
        super::shared::pack_fixture_path("access-denied-limit-reached", 63),
        PLANTED,
    );
    let outcome =
        std::panic::catch_unwind(write_pack_tries_exactly_sixty_four_names_before_giving_up);
    assert!(
        planted.is_unchanged(),
        "the limit fixture changed an entry it did not create"
    );
    assert!(
        outcome.is_ok(),
        "the limit regression failed beside a planted entry"
    );
}

#[test]
fn an_occupant_over_a_leftover_observes_it_and_never_removes_it() {
    let scratch = OwnedScratchDir::new("occupant-leftover");
    let leftover = scratch.0.join("leftover.pack");
    std::fs::write(&leftover, b"leftover").unwrap();
    {
        let occupant = Occupant::at(leftover.clone(), b"not the leftover");
        assert!(!occupant.owned);
        assert!(occupant.is_unchanged());
        std::fs::write(&leftover, b"edited").unwrap();
        assert!(!occupant.is_unchanged(), "an edit went unnoticed");
    }
    assert_eq!(std::fs::read(&leftover).unwrap(), b"edited");
}

/// Makes a FIFO at `path`; std has no way to, and the assets crate carries no
/// libc dependency, so the `mkfifo` tool does it as the engine's save tests do.
#[cfg(unix)]
fn make_fifo(path: &std::path::Path) {
    assert!(
        std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .expect("mkfifo must run")
            .success(),
        "mkfifo must create the FIFO this test stands on"
    );
}

/// Runs `probe` off-thread so a regression that waits for a writer fails here
/// rather than hanging the whole test run.
#[cfg(unix)]
fn returns_within_a_few_seconds<T: Send + 'static>(
    probe: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || drop(sender.send(probe())));
    receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .ok()
}

#[cfg(unix)]
#[test]
fn an_occupant_over_a_writerless_fifo_observes_it_without_blocking() {
    use std::os::unix::fs::FileTypeExt;
    let scratch = OwnedScratchDir::new("occupant-fifo");
    let fifo = scratch.0.join("fifo.pack");
    make_fifo(&fifo);

    let probe = fifo.clone();
    let kept = returns_within_a_few_seconds(move || {
        let occupant = Occupant::at(probe, b"not the fifo");
        (occupant.owned, occupant.is_unchanged())
    });
    assert_eq!(kept, Some((false, true)), "a FIFO occupant blocked or lied");
    assert!(
        std::fs::symlink_metadata(&fifo)
            .unwrap()
            .file_type()
            .is_fifo(),
        "the occupant replaced the FIFO"
    );
}

#[cfg(unix)]
#[test]
fn an_occupant_over_a_symlink_to_a_writerless_fifo_observes_it_without_blocking() {
    let scratch = OwnedScratchDir::new("occupant-fifo-link");
    let fifo = scratch.0.join("fifo.pack");
    let link = scratch.0.join("link.pack");
    make_fifo(&fifo);
    std::os::unix::fs::symlink(&fifo, &link).unwrap();

    let probe = link.clone();
    let kept = returns_within_a_few_seconds(move || {
        let occupant = Occupant::at(probe, b"not the link");
        (occupant.owned, occupant.is_unchanged())
    });
    assert_eq!(
        kept,
        Some((false, true)),
        "a symlinked FIFO occupant blocked or lied"
    );
    assert_eq!(std::fs::read_link(&link).unwrap(), fifo);
}

#[cfg(unix)]
#[test]
fn an_occupant_over_a_symlink_notices_it_being_retargeted() {
    let scratch = OwnedScratchDir::new("occupant-retarget");
    let first = scratch.0.join("first.pack");
    let second = scratch.0.join("second.pack");
    let link = scratch.0.join("link.pack");
    std::fs::write(&first, b"same").unwrap();
    std::fs::write(&second, b"same").unwrap();
    std::os::unix::fs::symlink(&first, &link).unwrap();

    let occupant = Occupant::at(link.clone(), b"not the link");
    assert!(!occupant.owned);
    assert!(occupant.is_unchanged());
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&second, &link).unwrap();
    assert!(!occupant.is_unchanged(), "a retargeted link went unnoticed");
}

/// A permission-less user cannot read a write-only file; root can, and then the
/// occupant compares bytes. Either way the edit must be noticed.
#[cfg(unix)]
#[test]
fn an_occupant_over_an_unreadable_file_notices_its_contents_changing() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = OwnedScratchDir::new("occupant-unreadable");
    let unreadable = scratch.0.join("unreadable.pack");
    std::fs::write(&unreadable, b"before").unwrap();
    std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o200)).unwrap();

    let occupant = Occupant::at(unreadable.clone(), b"not the unreadable file");
    assert!(!occupant.owned);
    assert!(occupant.is_unchanged());
    std::fs::write(&unreadable, b"after, a different length").unwrap();
    assert!(
        !occupant.is_unchanged(),
        "an edit to an unreadable occupant went unnoticed"
    );
}

#[cfg(unix)]
#[test]
fn observe_does_not_block_when_a_regular_file_is_swapped_for_a_fifo() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let scratch = OwnedScratchDir::new("observe-swap-race");
    let shared = scratch.0.join("shared.pack");
    let regular = scratch.0.join("regular.pack");
    let fifo = scratch.0.join("fifo.pack");
    std::fs::write(&regular, b"regular").unwrap();
    make_fifo(&fifo);

    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let halt = stop.clone();
    let (contested, plain, pipe) = (shared.clone(), regular, fifo);
    let swapper = std::thread::spawn(move || {
        while !halt.load(Ordering::Relaxed) {
            let _ = std::fs::rename(&plain, &contested);
            let _ = std::fs::rename(&contested, &plain);
            let _ = std::fs::rename(&pipe, &contested);
            let _ = std::fs::rename(&contested, &pipe);
        }
    });

    let finished = returns_within_a_few_seconds(move || {
        for _ in 0..200_000 {
            let _ = observe(&shared);
        }
    });
    stop.store(true, Ordering::Relaxed);
    swapper.join().unwrap();
    assert!(
        finished.is_some(),
        "observe blocked on a FIFO swapped in after its type check"
    );
}
