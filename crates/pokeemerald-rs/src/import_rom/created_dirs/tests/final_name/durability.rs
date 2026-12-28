//! Final-name parent syncs under failure and descriptor pressure. No level is
//! recorded, so a parent is synced when its level is made or carried to the
//! climb after acquisition.

use std::path::Path;

use super::*;
use crate::import_rom::created_dirs::sync::sync_shed_parents_with;

/// The identity of the directory held by `directory`.
fn stat_of(directory: &std::os::fd::OwnedFd) -> rustix::fs::Stat {
    rustix::fs::fstat(directory).expect("directory stats")
}

/// Asserts `observed` identifies exactly the `expected` directories, in order.
#[track_caller]
fn assert_directories(observed: &[rustix::fs::Stat], expected: &[&Path], what: &str) {
    let identity = |stat: &rustix::fs::Stat| (stat.st_dev, stat.st_ino);
    let observed: Vec<_> = observed.iter().map(identity).collect();
    let identities: Vec<_> = expected
        .iter()
        .map(|path| identity(&rustix::fs::stat(*path).expect("directory stats")))
        .collect();
    assert_eq!(observed, identities, "{what}: expected {expected:?}");
}

#[test]
fn two_free_descriptors_sync_a_final_name_parent_at_creation() {
    // The existing parent and the new level take both free slots, so the sync
    // needs its reopen's slot before the level is opened.
    if !in_descriptor_pressure_child() {
        run_under_descriptor_pressure(
            "import_rom::created_dirs::tests::final_name::durability::two_free_descriptors_sync_a_final_name_parent_at_creation",
        );
        return;
    }
    let dir = TempDir::new("final-name-two-slots");
    let target = dir.join("new");
    let fillers = fill_descriptor_table_leaving(2);
    let mut attempts = Vec::new();
    let (created, unsynced, _dest) = walk_at_final_name_then_acquire(&target, &mut |parent| {
        attempts.push(stat_of(parent));
        dest::reopen_for_sync(parent)
    });
    drop(fillers);

    assert!(
        created.is_empty(),
        "a level made at its final name was recorded"
    );
    assert_directories(&attempts, &[&dir.path], "synced at creation");
    assert_directories(&unsynced, &[], "carried");
}

#[test]
fn a_final_name_parent_refused_a_descriptor_at_creation_is_synced_after_acquisition() {
    // Mirrors `import_to_with_hooks`: ROM open, one new level, acquire, then
    // the parent sync. There is no claim pin to shed for the refused reopen.
    if !in_descriptor_pressure_child() {
        run_under_descriptor_pressure(
            "import_rom::created_dirs::tests::final_name::durability::a_final_name_parent_refused_a_descriptor_at_creation_is_synced_after_acquisition",
        );
        return;
    }
    let dir = TempDir::new("final-name-refused-slot");
    let target = dir.join("new");
    let rom_path = dir.join("rom.gba");
    std::fs::write(&rom_path, b"rom").expect("rom written");
    let fillers = fill_descriptor_table_leaving(3);
    let rom = std::fs::File::open(&rom_path).expect("rom opens");
    let mut attempts = Vec::new();
    let mut refusals = Vec::new();
    let (mut created, unsynced, dest) = walk_at_final_name_then_acquire(&target, &mut |parent| {
        attempts.push(stat_of(parent));
        // No slot is left for this one reopen, so the OS itself refuses it.
        let _full = fill_descriptor_table_leaving(0);
        let reopened = dest::reopen_for_sync(parent);
        refusals.push(
            reopened
                .as_ref()
                .err()
                .and_then(rustix::io::Errno::from_io_error),
        );
        reopened
    });
    let mut synced = Vec::new();
    sync_shed_parents_with(&mut created, &unsynced, &dest, &mut |directory| {
        record_fsync(&mut synced, directory)
    });
    drop(dest);
    drop(rom);
    drop(fillers);

    assert!(
        created.is_empty(),
        "a level made at its final name was recorded"
    );
    assert_eq!(refusals, [Some(rustix::io::Errno::MFILE)]);
    assert_directories(&attempts, &[&dir.path], "attempted at creation");
    assert_directories(&unsynced, &[&dir.path], "carried");
    assert_directories(&synced, &[&dir.path], "synced after acquisition");
}

#[test]
fn a_failed_final_name_fsync_is_retried_after_acquisition() {
    let dir = TempDir::new("final-name-fsync-fails");
    let first = dir.join("a");
    let target = first.join("b");
    let mut attempts = Vec::new();
    let (mut created, unsynced, dest) = walk_at_final_name_then_acquire(&target, &mut |parent| {
        attempts.push(stat_of(parent));
        // The reopen succeeds; `fsync` of the pipe it answers with fails.
        let (read, _write) = io::pipe()?;
        Ok(read.into())
    });
    let mut synced = Vec::new();
    sync_shed_parents_with(&mut created, &unsynced, &dest, &mut |directory| {
        record_fsync(&mut synced, directory)
    });

    assert!(
        created.is_empty(),
        "a level made at its final name was recorded"
    );
    assert_directories(&attempts, &[&dir.path, &first], "attempted at creation");
    assert_directories(&unsynced, &[&dir.path, &first], "carried");
    assert_directories(&synced, &[&first, &dir.path], "synced after acquisition");
}

#[test]
fn a_carried_parent_past_a_raced_level_is_synced_not_its_child() {
    // `base/a/x/b`: this run makes `a` and `b`, and another creator makes `x`
    // in between, so no `..` step from `b` stands for a level of this run.
    let dir = TempDir::new("final-name-raced-gap");
    let a = dir.join("a");
    let x = a.join("x");
    let target = x.join("b");
    let mut attempts = Vec::new();
    let (mut created, unsynced, dest) = walk_at_final_name_then_acquire(&target, &mut |parent| {
        if attempts.is_empty() {
            std::fs::create_dir(&x).expect("the other creator makes x");
        }
        attempts.push(stat_of(parent));
        Err(io::Error::other("sync reopen refused"))
    });
    let mut synced = Vec::new();
    sync_shed_parents_with(&mut created, &unsynced, &dest, &mut |directory| {
        record_fsync(&mut synced, directory)
    });

    assert!(
        created.is_empty(),
        "a level made at its final name was recorded"
    );
    assert_directories(&attempts, &[&dir.path, &x], "attempted at creation");
    assert_directories(&unsynced, &[&dir.path, &x], "carried");
    assert_directories(&synced, &[&x, &dir.path], "synced after acquisition");
}

#[test]
fn a_carried_parent_past_a_dotdot_level_is_synced_once() {
    // `base/a/b/../c`: `b` and `c` are both made in `a`, and the climb from
    // `c` never passes `b`.
    let dir = TempDir::new("final-name-sibling");
    let a = dir.join("a");
    let target = a.join("b").join("..").join("c");
    let mut attempts = Vec::new();
    let (mut created, unsynced, dest) = walk_at_final_name_then_acquire(&target, &mut |parent| {
        attempts.push(stat_of(parent));
        Err(io::Error::other("sync reopen refused"))
    });
    let mut synced = Vec::new();
    sync_shed_parents_with(&mut created, &unsynced, &dest, &mut |directory| {
        record_fsync(&mut synced, directory)
    });

    assert!(
        created.is_empty(),
        "a level made at its final name was recorded"
    );
    assert_directories(&attempts, &[&dir.path, &a, &a], "attempted at creation");
    assert_directories(&unsynced, &[&dir.path, &a, &a], "carried");
    assert_directories(&synced, &[&a, &dir.path], "synced after acquisition");
}

#[test]
fn a_carried_parent_off_the_destinations_ancestry_is_not_synced() {
    // `base/a/x/c`: another creator makes `x` a symlink to `external`, and
    // this run makes `c` there. `base` holds `a`'s entry, but the climb from
    // `external/c` never reaches it, and no claim pin does either.
    let dir = TempDir::new("final-name-symlinked-level");
    let base = dir.join("base");
    let external = dir.join("external");
    std::fs::create_dir(&base).expect("base made");
    std::fs::create_dir(&external).expect("external made");
    let x = base.join("a").join("x");
    let target = x.join("c");
    let mut attempts = Vec::new();
    let (mut created, unsynced, dest) = walk_at_final_name_then_acquire(&target, &mut |parent| {
        if attempts.is_empty() {
            std::os::unix::fs::symlink(&external, &x).expect("the other creator links x");
        }
        attempts.push(stat_of(parent));
        Err(io::Error::other("sync reopen refused"))
    });
    let mut synced = Vec::new();
    sync_shed_parents_with(&mut created, &unsynced, &dest, &mut |directory| {
        record_fsync(&mut synced, directory)
    });

    assert!(
        created.is_empty(),
        "a level made at its final name was recorded"
    );
    assert_directories(&attempts, &[&base, &external], "attempted at creation");
    assert_directories(&unsynced, &[&base, &external], "carried");
    assert_directories(&synced, &[&external], "synced after acquisition");
}

#[test]
fn a_full_table_limits_the_climb_to_the_carried_parents_it_can_reach() {
    // The climb holds the directory it stands in while opening the next, and
    // has no claim pin to release for that slot.
    if !in_descriptor_pressure_child() {
        run_under_descriptor_pressure(
            "import_rom::created_dirs::tests::final_name::durability::a_full_table_limits_the_climb_to_the_carried_parents_it_can_reach",
        );
        return;
    }
    // By free slots: the destination's own handle, then one level each.
    for (free, reached) in [(0, 1), (1, 2), (2, 3)] {
        let dir = TempDir::new("final-name-full-table");
        let a = dir.join("a");
        let b = a.join("b");
        let target = b.join("c").join("..");
        let mut attempts = Vec::new();
        let (mut created, unsynced, dest) =
            walk_at_final_name_then_acquire(&target, &mut |parent| {
                attempts.push(stat_of(parent));
                Err(io::Error::other("sync reopen refused"))
            });
        let fillers = fill_descriptor_table_leaving(free);
        let mut synced = Vec::new();
        sync_shed_parents_with(&mut created, &unsynced, &dest, &mut |directory| {
            record_fsync(&mut synced, directory)
        });
        drop(fillers);

        assert!(
            created.is_empty(),
            "a level made at its final name was recorded"
        );
        assert_directories(&attempts, &[&dir.path, &a, &b], "attempted at creation");
        assert_directories(&unsynced, &[&dir.path, &a, &b], "carried");
        let innermost_first: [&Path; 3] = [&b, &a, &dir.path];
        assert_directories(
            &synced,
            &innermost_first[..reached],
            &format!("synced with {free} free"),
        );
    }
}
