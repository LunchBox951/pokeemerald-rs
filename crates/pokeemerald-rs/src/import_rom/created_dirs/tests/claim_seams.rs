//! The claim's test seams, carried by the walk they steer. A [`ClaimSeam`]
//! owns what a test changes about how a level is claimed (the errno every
//! no-replace rename answers with, or whether every parent reads as
//! append-only) and lends it to one walk as [`Restorers`], so no other
//! walk, on this thread or any other, sees it.

use std::cell::Cell;
use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::rc::Rc;

use super::*;

type Rename = dyn Fn(&OwnedFd, &OsStr, &OwnedFd, &OsStr) -> rustix::io::Result<()>;
type AppendsOnly = dyn Fn(&OwnedFd) -> bool;

/// A change to the claim for the walk it is passed to, through
/// [`Self::restorers`].
pub(super) struct ClaimSeam {
    refusals: Rc<Cell<usize>>,
    rename: Box<Rename>,
    appends_only: Box<AppendsOnly>,
}

impl ClaimSeam {
    /// Makes every no-replace rename of the walk fail with `errno`.
    pub(super) fn refusing(errno: rustix::io::Errno) -> Self {
        let refusals = Rc::new(Cell::new(0));
        let counted = Rc::clone(&refusals);
        Self {
            refusals,
            rename: Box::new(move |_: &OwnedFd, _: &OsStr, _: &OwnedFd, _: &OsStr| {
                counted.set(counted.get() + 1);
                Err(errno)
            }),
            appends_only: Box::new(acquire::appends_only),
        }
    }

    /// Makes every parent of the walk read as append-only.
    pub(super) fn append_only() -> Self {
        Self {
            refusals: Rc::new(Cell::new(0)),
            rename: Box::new(acquire::rename_no_replace),
            appends_only: Box::new(|_: &OwnedFd| true),
        }
    }

    /// How many renames the seam has failed.
    pub(super) fn refusals(&self) -> usize {
        self.refusals.get()
    }

    /// The real restore routes with this seam's rename and append-only probe.
    pub(super) fn restorers(&self) -> Restorers<'_> {
        Restorers {
            rename_no_replace: &*self.rename,
            appends_only: &*self.appends_only,
            ..REAL_RESTORERS
        }
    }
}
