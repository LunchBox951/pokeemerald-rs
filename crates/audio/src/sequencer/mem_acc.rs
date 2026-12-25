//! The `MEMACC` accumulator area one sound engine shares across its players.
//!
//! Upstream declares one `gMPlayMemAccArea[0x10]` (`m4a.c:20`) and
//! `m4aSoundInit` points every table player at it (`m4a.c:83`..`:89`).
//! `ply_memacc` reads and writes only through that pointer
//! (`m4a.c:1446`..`:1520`), and `MPlayStart` neither replaces the pointer nor
//! clears the cells (`m4a.c:611`..`:666`), so a song replacement keeps what
//! the old song wrote.
//!
//! [`SharedMemAcc`] is that one area: cloning the handle shares the cells,
//! while [`Default`] makes a fresh, zeroed area for a new engine, so two
//! engines never see each other's writes.

use std::sync::{Arc, Mutex, MutexGuard};

use super::MemAccArea;

/// The shared cells and how many track steps have changed them.
#[derive(Debug, Default)]
pub(super) struct SharedCells {
    pub(super) area: MemAccArea,
    /// Bumped by every track step that leaves `area` changed. A track whose
    /// cycle snapshot was taken under another count compared against cells
    /// some other track or player has since rewritten.
    pub(super) writes: u64,
}

/// A handle to one engine's [`MemAccArea`], shared by its players.
#[derive(Clone, Debug, Default)]
pub(super) struct SharedMemAcc(Arc<Mutex<SharedCells>>);

impl SharedMemAcc {
    /// Locks the area for one track step. Never held across user code or
    /// another lock, so it cannot contend or deadlock; a poisoned lock means
    /// a track step panicked mid-write, and the engine cannot carry on.
    pub(super) fn lock(&self) -> MutexGuard<'_, SharedCells> {
        self.0.lock().expect("MEMACC area poisoned by a panic")
    }

    #[cfg(test)]
    pub(super) fn read(&self, address: u8) -> Option<u8> {
        self.lock().area.read(address)
    }

    #[cfg(test)]
    pub(super) fn write(&self, address: u8, value: u8) {
        let mut cells = self.lock();
        cells.area.write(address, value);
        cells.writes += 1;
    }
}
