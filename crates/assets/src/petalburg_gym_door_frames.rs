//! The five frames of the Petalburg Gym sliding-door animation: the metatile
//! each frame shows and its per-frame delay value.
//!
//! Source: `sPetalburgGymSlidingDoorMetatiles` and `sSlidingDoorNextFrameDelay`
//! (`src/field_specials.c:784-792`), with the `METATILE_PetalburgGym_SlidingDoor_Frame*`
//! values from `include/constants/metatile_labels.h:400-404`. The two upstream
//! arrays are index-aligned (`Task_PetalburgGymSlideOpenRoomDoors`,
//! `src/field_specials.c:802-818`, reads both at the same frame index); here
//! each frame is one [`DoorFrame`] holding both values, so they cannot drift
//! apart. Frames are indexed from `0` in upstream order and every lookup
//! refuses an index outside them instead of clamping it.
//!
//! This is data only. How the task consumes the delay, the room-door
//! coordinates, the map edits, the sound effect and the script resumption are
//! not ported here.

use std::error::Error;
use std::fmt;

/// The number of sliding-door frames (`ARRAY_COUNT(sPetalburgGymSlidingDoorMetatiles)`).
pub const DOOR_FRAME_COUNT: usize = 5;

/// A failed lookup in the Petalburg Gym sliding-door frame data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorFrameError {
    /// The frame index is not below [`DOOR_FRAME_COUNT`].
    UnknownFrame(usize),
}

impl fmt::Display for DoorFrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFrame(frame) => write!(
                f,
                "unknown Petalburg Gym sliding-door frame `{frame}` (there are {DOOR_FRAME_COUNT})"
            ),
        }
    }
}

impl Error for DoorFrameError {}

/// One sliding-door frame: the metatile it shows and its delay value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DoorFrame {
    metatile: u16,
    delay: u8,
}

impl DoorFrame {
    /// Returns the metatile id of this frame
    /// (`METATILE_PetalburgGym_SlidingDoor_Frame0` to `Frame4`), a value in
    /// `0x218..=0x21C`.
    #[must_use]
    pub const fn metatile(self) -> u16 {
        self.metatile
    }

    /// Returns this frame's `sSlidingDoorNextFrameDelay` entry, `0` or `1`
    /// (upstream a `bool8`). Only the stored value is pinned; this module does
    /// not state the unit or model how the task uses it.
    #[must_use]
    pub const fn delay(self) -> u8 {
        self.delay
    }
}

/// The frames, in upstream index order.
const FRAMES: [DoorFrame; DOOR_FRAME_COUNT] = [
    DoorFrame {
        metatile: 0x218,
        delay: 0,
    },
    DoorFrame {
        metatile: 0x219,
        delay: 1,
    },
    DoorFrame {
        metatile: 0x21A,
        delay: 1,
    },
    DoorFrame {
        metatile: 0x21B,
        delay: 1,
    },
    DoorFrame {
        metatile: 0x21C,
        delay: 1,
    },
];

/// Returns all [`DOOR_FRAME_COUNT`] frames, frame `0` first, in upstream order.
#[must_use]
pub const fn door_frames() -> &'static [DoorFrame; DOOR_FRAME_COUNT] {
    &FRAMES
}

/// Returns the frame at `index`, where `0` is the first frame upstream.
///
/// # Errors
///
/// Returns [`DoorFrameError::UnknownFrame`] when `index` is not below
/// [`DOOR_FRAME_COUNT`].
pub fn door_frame(index: usize) -> Result<DoorFrame, DoorFrameError> {
    FRAMES
        .get(index)
        .copied()
        .ok_or(DoorFrameError::UnknownFrame(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (metatile, delay) per frame, read independently of `FRAMES` from
    /// `src/field_specials.c:784-792` and `include/constants/metatile_labels.h:400-404`.
    const EXPECTED: [(u16, u8); DOOR_FRAME_COUNT] =
        [(0x218, 0), (0x219, 1), (0x21A, 1), (0x21B, 1), (0x21C, 1)];

    #[test]
    fn every_frame_is_pinned() {
        for (index, (metatile, delay)) in EXPECTED.into_iter().enumerate() {
            let frame = door_frame(index).unwrap();
            assert_eq!(frame.metatile(), metatile, "frame {index} metatile");
            assert_eq!(frame.delay(), delay, "frame {index} delay");
        }
    }

    #[test]
    fn first_and_last_frames_are_pinned() {
        let first = door_frame(0).unwrap();
        assert_eq!((first.metatile(), first.delay()), (0x218, 0));
        let last = door_frame(DOOR_FRAME_COUNT - 1).unwrap();
        assert_eq!((last.metatile(), last.delay()), (0x21C, 1));
    }

    #[test]
    fn the_list_is_ordered_and_matches_the_lookup() {
        assert_eq!(door_frames().len(), 5);
        for (index, frame) in door_frames().iter().enumerate() {
            assert_eq!(door_frame(index), Ok(*frame));
        }
        assert!(door_frames()
            .windows(2)
            .all(|pair| pair[0].metatile() + 1 == pair[1].metatile()));
    }

    #[test]
    fn an_invalid_frame_is_refused() {
        assert_eq!(
            door_frame(DOOR_FRAME_COUNT),
            Err(DoorFrameError::UnknownFrame(DOOR_FRAME_COUNT))
        );
        assert_eq!(
            door_frame(usize::MAX),
            Err(DoorFrameError::UnknownFrame(usize::MAX))
        );
    }

    #[test]
    fn the_error_names_the_offending_frame() {
        assert!(DoorFrameError::UnknownFrame(9).to_string().contains('9'));
    }

    /// Reads a file of the pinned upstream checkout.
    fn upstream_file(relative: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("crate sits two levels below the workspace root")
            .join("pokeemerald");
        std::fs::read_to_string(root.join(relative)).unwrap_or_else(|error| {
            panic!("cannot read pokeemerald/{relative}: {error}; run ./init.sh")
        })
    }

    /// The text between `start` and the next `end` after it.
    fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source
            .find(start)
            .unwrap_or_else(|| panic!("`{start}` not found"))
            + start.len();
        let length = source[from..]
            .find(end)
            .unwrap_or_else(|| panic!("`{end}` not found after `{start}`"));
        &source[from..from + length]
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_tables() {
        let source = upstream_file("src/field_specials.c");
        let labels = upstream_file("include/constants/metatile_labels.h");

        let delays: Vec<u8> = between(
            &source,
            "static const bool8 sSlidingDoorNextFrameDelay[] = {",
            "};",
        )
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.parse().unwrap())
        .collect();

        let names: Vec<&str> = between(
            &source,
            "static const u16 sPetalburgGymSlidingDoorMetatiles[] = {",
            "};",
        )
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect();
        let metatiles: Vec<u16> = names
            .iter()
            .map(|name| {
                let line = labels
                    .lines()
                    .find(|line| line.split_whitespace().nth(1) == Some(name))
                    .unwrap_or_else(|| panic!("`{name}` not found in metatile_labels.h"));
                let value = line.split_whitespace().nth(2).unwrap();
                u16::from_str_radix(value.trim_start_matches("0x"), 16).unwrap()
            })
            .collect();

        assert_eq!(delays.len(), DOOR_FRAME_COUNT);
        assert_eq!(metatiles.len(), DOOR_FRAME_COUNT);
        for (index, frame) in door_frames().iter().enumerate() {
            assert_eq!(frame.metatile(), metatiles[index], "frame {index} metatile");
            assert_eq!(frame.delay(), delays[index], "frame {index} delay");
        }
    }
}
