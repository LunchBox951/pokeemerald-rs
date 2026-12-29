//! What a failed import leaves where every level is made at its final name:
//! nothing is recorded, so rollback removes and changes nothing. These tests
//! record that retention as it stands; whether it is acceptable is not theirs
//! to say.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{self, Write as _};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::Path;

use super::acquisition::create_as_with;
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
use super::claim_seams::ClaimSeam;
use super::*;

/// Runs `walk` with restorers that make every level at its final name: through
/// the `EINVAL` claim seam where the platform has a no-replace rename, and the
/// real routes everywhere else.
fn at_final_name<T>(walk: impl FnOnce(Restorers<'_>) -> T) -> T {
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    {
        let refusing = ClaimSeam::refusing(rustix::io::Errno::INVAL);
        walk(refusing.restorers())
    }
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    {
        walk(REAL_RESTORERS)
    }
}

/// Creates `target` at its final names, running `after_mkdir` right after each
/// `mkdirat` succeeded.
fn walk_to(
    target: &Path,
    after_mkdir: &mut dyn FnMut(),
) -> Result<super::DirectoryCreation, (Vec<CreatedDirectory>, io::Error)> {
    let owner = rustix::process::geteuid().as_raw();
    at_final_name(|restorers| create_as_with(target, owner, after_mkdir, &restorers))
}

/// An `after_mkdir` hook that runs `act` once, when `level` first stands. The
/// hook also runs for a private directory the fallback then discards.
fn once_made<'a>(level: &'a Path, act: impl FnOnce() + 'a) -> impl FnMut() + 'a {
    let mut act = Some(act);
    move || {
        if level.is_dir() {
            if let Some(act) = act.take() {
                act();
            }
        }
    }
}

/// What stands at one path: enough to tell it from another entry put at that
/// name, and from itself changed since.
#[derive(Debug, PartialEq)]
struct Entry {
    identity: (u64, u64),
    mode: u32,
    contents: Option<Vec<u8>>,
}

fn entry(path: &Path) -> Entry {
    let metadata = fs::symlink_metadata(path).unwrap();
    Entry {
        identity: (metadata.dev(), metadata.ino()),
        mode: metadata.mode(),
        contents: metadata.is_file().then(|| fs::read(path).unwrap()),
    }
}

/// Everything under `root`, by its path below it. A directory whose mode
/// refuses a listing appears without its entries.
fn tree(root: &Path) -> BTreeMap<String, Entry> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.map(|listed| listed.unwrap().path()) {
            let name = path.strip_prefix(root).unwrap();
            found.insert(name.to_string_lossy().into_owned(), entry(&path));
            if path.is_dir() {
                pending.push(path);
            }
        }
    }
    found
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Gives a level its owner's access back before the fixture is removed.
struct Unlock<'a>(&'a Path);

impl Drop for Unlock<'_> {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.0, fs::Permissions::from_mode(0o700));
    }
}

/// A fixture holding `existing/old`, which stood before the import, and what
/// that looks like. No level is made with `existing`'s mode, so a change to it
/// shows.
fn fixture(label: &str) -> (TempDir, BTreeMap<String, Entry>) {
    let dir = TempDir::new(label);
    let existing = dir.join("existing");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("old"), b"old").unwrap();
    set_mode(&existing, 0o750);
    let before = tree(&dir.path);
    (dir, before)
}

/// Rolls `created` back and holds what stands under `root` to what a failed
/// import leaves there: what stood `before` it, untouched, and the entries
/// `made` since, none of them recorded.
fn assert_rollback_retains(
    root: &Path,
    before: &BTreeMap<String, Entry>,
    created: &[CreatedDirectory],
    made: &[&str],
) {
    let left = tree(root);
    super::undo_created_directories(created);
    let after = tree(root);

    let mut expected: Vec<&str> = before.keys().map(String::as_str).collect();
    expected.extend(made);
    expected.sort_unstable();
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        expected,
        "what the failed import left"
    );
    assert_eq!(after, left, "rollback changed what the failed import left");
    for (name, was) in before {
        assert_eq!(after.get(name), Some(was), "{name} stood before the import");
    }
    assert!(
        created.is_empty(),
        "a level made at its final name was recorded"
    );
}

/// The walk to `target`, which must fail part-way, and what it hands to
/// rollback.
fn partial_walk_to(target: &Path, after_mkdir: &mut dyn FnMut()) -> Vec<CreatedDirectory> {
    let Err((created, _)) = walk_to(target, after_mkdir) else {
        panic!("an overlong component was made");
    };
    created
}

#[test]
fn a_partial_final_name_creation_leaves_its_unclaimed_prefix() {
    let (dir, before) = fixture("final-name-partial");
    let target = dir.join("existing/new").join("x".repeat(300));

    let created = partial_walk_to(&target, &mut || {});

    assert_rollback_retains(&dir.path, &before, &created, &["existing/new"]);
}

#[test]
fn a_partial_final_name_creation_leaves_a_replacement_untouched() {
    let (dir, before) = fixture("final-name-partial-replaced");
    let new = dir.join("existing/new");
    let original = dir.join("existing/original");
    let mut put = None;

    let created = partial_walk_to(
        &new.join("x".repeat(300)),
        &mut once_made(&new, || {
            fs::rename(&new, &original).unwrap();
            fs::create_dir(&new).unwrap();
            set_mode(&new, 0o750);
            put = Some(entry(&new));
        }),
    );

    assert_rollback_retains(
        &dir.path,
        &before,
        &created,
        &["existing/new", "existing/original"],
    );
    assert_eq!(
        tree(&dir.path).get("existing/new"),
        put.as_ref(),
        "the replacement was changed"
    );
}

#[test]
fn a_partial_final_name_creation_leaves_a_populated_level_untouched() {
    let (dir, before) = fixture("final-name-partial-populated");
    let new = dir.join("existing/new");
    let keep = new.join("keep");
    let mut put = None;

    let created = partial_walk_to(
        &new.join("x".repeat(300)),
        &mut once_made(&new, || {
            fs::write(&keep, b"keep").unwrap();
            put = Some(entry(&keep));
        }),
    );

    assert_rollback_retains(
        &dir.path,
        &before,
        &created,
        &["existing/new", "existing/new/keep"],
    );
    assert_eq!(
        tree(&dir.path).get("existing/new/keep"),
        put.as_ref(),
        "what the level holds was changed"
    );
}

/// Walks to `existing/new/data`, writes a pack into the destination acquired
/// there, runs `meanwhile`, then fails to publish it under a name no
/// filesystem takes and discards it. Returns what rollback is handed.
fn fail_publication(dir: &TempDir, meanwhile: impl FnOnce(&Path)) -> Vec<CreatedDirectory> {
    let target = dir.join("existing/new/data");
    let creation = walk_to(&target, &mut || {})
        .map_err(|(_, source)| source)
        .expect("every level is made");
    let mut created = creation.created;
    let dest =
        crate::import_rom::acquire_dest(&mut created, &target, creation.final_directory.as_ref())
            .expect("the destination opens");
    drop(creation.final_directory);
    let temporary = dest.temp_name();
    dest.create_new(&temporary)
        .unwrap()
        .write_all(b"finished pack")
        .unwrap();

    meanwhile(&target);

    dest.publish(&temporary, OsStr::new(&"x".repeat(300)))
        .expect_err("an overlong pack name was published");
    assert!(
        dest.discard(&temporary),
        "the temporary file was not discarded"
    );
    created
}

#[test]
fn a_failed_publication_leaves_final_name_levels_unclaimed() {
    let (dir, before) = fixture("final-name-unpublished");

    let created = fail_publication(&dir, |_| {});

    assert_rollback_retains(
        &dir.path,
        &before,
        &created,
        &["existing/new", "existing/new/data"],
    );
}

#[test]
fn a_failed_publication_leaves_a_final_name_replacement_untouched() {
    let (dir, before) = fixture("final-name-unpublished-replaced");
    let original = dir.join("existing/new/data-original");
    let mut put = None;

    let created = fail_publication(&dir, |data| {
        fs::rename(data, &original).unwrap();
        fs::create_dir(data).unwrap();
        set_mode(data, 0o750);
        put = Some(entry(data));
    });

    assert_rollback_retains(
        &dir.path,
        &before,
        &created,
        &[
            "existing/new",
            "existing/new/data",
            "existing/new/data-original",
        ],
    );
    assert_eq!(
        tree(&dir.path).get("existing/new/data"),
        put.as_ref(),
        "the replacement was changed"
    );
}

#[test]
fn a_failed_publication_leaves_a_populated_final_name_level_untouched() {
    let (dir, before) = fixture("final-name-unpublished-populated");
    let mut put = None;

    let created = fail_publication(&dir, |data| {
        let keep = data.join("keep");
        fs::write(&keep, b"keep").unwrap();
        put = Some(entry(&keep));
    });

    assert_rollback_retains(
        &dir.path,
        &before,
        &created,
        &[
            "existing/new",
            "existing/new/data",
            "existing/new/data/keep",
        ],
    );
    assert_eq!(
        tree(&dir.path).get("existing/new/data/keep"),
        put.as_ref(),
        "what the level holds was changed"
    );
}

#[test]
fn final_name_creation_restores_owner_access_before_descent() {
    let (dir, before) = fixture("final-name-owner-bits");
    let made = [
        "existing/a",
        "existing/a/b",
        "existing/a/b/c",
        "existing/a/b/c/d",
    ];
    let levels = made.map(|level| dir.join(level));
    // Stands in for a umask that took these bits. Each keeps owner read,
    // which the read-mode pin of other Unix systems needs.
    let left_by_umask = [0o500, 0o555, 0o750, 0o600];
    let mut next = 0;

    let creation = walk_to(&levels[3], &mut || {
        if levels.get(next).is_some_and(|level| level.is_dir()) {
            set_mode(&levels[next], left_by_umask[next]);
            next += 1;
        }
    })
    .map_err(|(_, source)| source)
    .expect("every level is created, whatever the mode left");

    let modes = levels.each_ref().map(|level| entry(level).mode & 0o777);
    assert_eq!(modes, [0o700, 0o755, 0o750, 0o700]);
    assert_rollback_retains(&dir.path, &before, &creation.created, &made);
}

#[test]
fn final_name_creation_restores_by_name_where_the_held_descriptor_cannot() {
    let (dir, before) = fixture("final-name-restore-by-name");
    let made = ["existing/new", "existing/new/closed"];
    let closed = dir.join("existing/new/closed");
    let owner = rustix::process::geteuid().as_raw();

    let creation = at_final_name(|restorers| {
        // As without procfs: only the route through the parent reaches it.
        let by_name = Restorers {
            set_mode: &|_, _| Err(rustix::io::Errno::ACCESS.into()),
            ..restorers
        };
        create_as_with(
            &closed,
            owner,
            &mut once_made(&closed, || set_mode(&closed, 0o500)),
            &by_name,
        )
    })
    .map_err(|(_, source)| source)
    .expect("the level is restored through its parent");

    assert_eq!(entry(&closed).mode & 0o777, 0o700);
    assert_rollback_retains(&dir.path, &before, &creation.created, &made);
}

#[test]
fn a_final_name_restore_refusal_leaves_the_failed_level_unrecorded() {
    let (dir, before) = fixture("final-name-restore-refused");
    let closed = dir.join("existing/new/closed");
    let owner = rustix::process::geteuid().as_raw();

    let outcome = at_final_name(|restorers| {
        // Both routes to the mode refuse, so this holds under root too.
        let refused = Restorers {
            set_mode: &|_, _| Err(rustix::io::Errno::ACCESS.into()),
            open_readable: &|_, _| Err(rustix::io::Errno::ACCESS.into()),
            ..restorers
        };
        create_as_with(
            &closed,
            owner,
            &mut once_made(&closed, || set_mode(&closed, 0o500)),
            &refused,
        )
    });

    let Err((created, source)) = outcome else {
        panic!("a level that could not be restored was walked");
    };
    assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
    assert_rollback_retains(
        &dir.path,
        &before,
        &created,
        &["existing/new", "existing/new/closed"],
    );
    assert_eq!(
        entry(&closed).mode & 0o777,
        0o500,
        "the refused level was changed"
    );
}

#[test]
fn rollback_leaves_an_unclaimed_levels_mode_untouched() {
    // Claimed levels at these modes are taken back (`permissions`); an
    // unclaimed one stays, with its mode and what it holds.
    for (mode, populated) in [(0o000, false), (0o500, true), (0o300, false)] {
        let (dir, before) = fixture("final-name-kept-mode");
        let data = dir.join("existing/new/data");
        let creation = walk_to(&data, &mut || {})
            .map_err(|(_, source)| source)
            .expect("every level is made");
        let mut made = vec!["existing/new", "existing/new/data"];
        if populated {
            fs::write(data.join("keep"), b"keep").unwrap();
            made.push("existing/new/data/keep");
        }
        set_mode(&data, mode);
        let _unlock = Unlock(&data);

        assert_rollback_retains(&dir.path, &before, &creation.created, &made);
    }
}
