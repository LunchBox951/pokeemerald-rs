//! The metatile-selected door animation: showing a door open at once and
//! playing its close (`src/field_door.c`).
//!
//! A door metatile that animates names one tile sheet in the pack's door table
//! (`GetDoorGraphics`). [`OverworldScene::set_door_opened`]
//! (`FieldSetDoorOpened`) draws the sheet's resting open frame at once, and
//! [`OverworldScene::animate_door_close`] (`FieldAnimateDoorClose`) starts the
//! task [`OverworldScene::update_door_animation`] (`Task_AnimateDoor`) steps
//! one field update at a time. A door draws as background tiles that replace
//! the map's own metatiles at its position, so the map regains its appearance
//! when the animation ends; nothing here mutates the map grid.
//!
//! # Timing
//!
//! The close table lists four entries, each stored with time 4, and the task
//! steps them with a counter that starts at zero. An entry draws on the update
//! that finds the counter at zero and advances on the update that finds it at
//! four, which draws nothing, so each entry lasts **five** updates. The close
//! therefore draws on updates 1, 6, 11 and 16, restores the map on update 16,
//! and the task only ends on update 20 (`AnimateDoorFrame`, `field_door.c:389-407`).
//!
//! # Not modelled
//!
//! - The animated open and its big-door table, and the Battle Tower
//!   multi-corridor partner's second door (`ShouldUseMultiCorridorDoor`).
//! - Door sounds: the table carries them, but nothing here plays one.
//! - More than one door at a time: showing or closing another door replaces
//!   the one shown, where upstream's background tiles would keep both.
//!
//! The close path uses the ordinary close table for a large door too, and the
//! resting open frame is the ordinary open table's last offset for both sizes,
//! exactly as `StartDoorCloseAnimation` and `DrawOpenedDoor` select them
//! (`field_door.c:466-496`). For a large door those byte offsets land half a
//! frame apart, so the close crosses frame boundaries of its sheet.

use assets::{AssetPack, DoorSize, DOOR_PALETTE_SLOTS};
use engine::overworld::metatile_behavior::{MB_ANIMATED_DOOR, MB_PETALBURG_GYM_DOOR};
use engine::overworld::TilePos;
use rendering::ScreenEntry;

use super::viewport::SCREEN_ENTRY_TILE_CAPACITY;
use super::{pack_4bpp_region, OverworldScene, OverworldSceneError};

#[cfg(test)]
mod tests;

const TILE_BYTES: usize = 32;
const ONE_TILE_FRAME_TILES: usize = 8;
const LARGE_FRAME_TILES: usize = 16;
const COLUMN_PX: usize = 16;
const FRAME_HEIGHT_PX: usize = 32;
const QUAD_TILES: usize = 4;
/// The updates an entry stays on before the task advances (`time` in
/// `sDoorCloseAnimFrames`).
const ENTRY_TIME: u8 = 4;
/// The byte offset into a sheet's tiles of the resting open frame, the last
/// offset of `sDoorOpenAnimFrames`.
const OPENED_OFFSET: usize = 0x200;

/// What one entry of a door's frame table shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DoorFrame {
    /// The sheet's tiles starting this many bytes in.
    Offset(usize),
    /// The map's own metatiles (the `0xFFFF` sentinel).
    Closed,
}

/// `sDoorCloseAnimFrames`: the entries, each shown for [`ENTRY_TIME`] counts.
pub(super) const CLOSE_FRAMES: [DoorFrame; 4] = [
    DoorFrame::Offset(0x200),
    DoorFrame::Offset(0x100),
    DoorFrame::Offset(0),
    DoorFrame::Closed,
];

/// The state of upstream's `Task_AnimateDoor` over the close table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CloseTask {
    entry: usize,
    counter: u8,
}

/// The outcome of one task update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TaskUpdate {
    /// The frame this update draws, when it draws one.
    pub(super) drawn: Option<DoorFrame>,
    /// Whether the task is still alive afterwards.
    pub(super) running: bool,
}

impl CloseTask {
    pub(super) const fn new() -> Self {
        Self {
            entry: 0,
            counter: 0,
        }
    }

    /// `AnimateDoorFrame`: draws the entry on counter zero, and moves to the
    /// next entry on the update that finds the counter at [`ENTRY_TIME`].
    pub(super) fn update(&mut self) -> TaskUpdate {
        let drawn = (self.counter == 0).then(|| CLOSE_FRAMES[self.entry]);
        let running = if self.counter == ENTRY_TIME {
            self.counter = 0;
            self.entry += 1;
            self.entry < CLOSE_FRAMES.len()
        } else {
            self.counter += 1;
            true
        };
        TaskUpdate { drawn, running }
    }
}

/// What a request to show or close a door did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorRequest {
    /// The door is drawn, or its close task now runs.
    Accepted,
    /// The position is not a door metatile that animates; the map is
    /// untouched and no animation runs.
    NoAnimation,
    /// A close is still running; the request changed nothing.
    Busy,
}

/// A door's tiles in the order `CopyDoorTilesToVram` reads them: a one-column
/// sheet's tiles in plain order, and a large sheet's in two-by-four-tile
/// blocks, a frame's left column then its right.
#[derive(Debug)]
pub(super) struct DoorGraphic {
    size: DoorSize,
    palette_slots: [u8; DOOR_PALETTE_SLOTS],
    tiles: Vec<u8>,
}

impl DoorGraphic {
    const fn frame_tiles(size: DoorSize) -> usize {
        match size {
            DoorSize::OneTile => ONE_TILE_FRAME_TILES,
            DoorSize::Large => LARGE_FRAME_TILES,
        }
    }

    /// The door of `metatile`, or `None` when the table does not list it
    /// (`GetDoorGraphics`).
    ///
    /// # Errors
    ///
    /// The pack's own errors for a missing or malformed table or sheet, and
    /// [`OverworldSceneError::DoorSheetTooShort`] when the sheet lacks the
    /// tiles the open and close offsets read.
    fn load(pack: &AssetPack, metatile: u16) -> Result<Option<Self>, OverworldSceneError> {
        let Some(handle) = pack.door_animation(metatile)? else {
            return Ok(None);
        };
        let sheet = handle.sheet;
        let rows = sheet.height as usize;
        let tiles = match handle.size {
            DoorSize::OneTile => {
                pack_4bpp_region("door-animation/sheet", sheet, 0, 0, COLUMN_PX, rows)?
            }
            DoorSize::Large => {
                let mut tiles = Vec::new();
                for frame in 0..rows / FRAME_HEIGHT_PX {
                    for column in 0..2 {
                        tiles.extend(pack_4bpp_region(
                            "door-animation/sheet",
                            sheet,
                            column * COLUMN_PX,
                            frame * FRAME_HEIGHT_PX,
                            COLUMN_PX,
                            FRAME_HEIGHT_PX,
                        )?);
                    }
                }
                tiles
            }
        };
        // The deepest read is the opened frame's offset.
        let needed = OPENED_OFFSET + Self::frame_tiles(handle.size) * TILE_BYTES;
        if tiles.len() < needed {
            return Err(OverworldSceneError::DoorSheetTooShort {
                sheet_bytes: tiles.len(),
                needed_bytes: needed,
            });
        }
        Ok(Some(Self {
            size: handle.size,
            palette_slots: handle.palette_slots,
            tiles,
        }))
    }

    /// The first tile slot of the door's reserved range: the last tiles of the
    /// 1024 a screen entry names (`DOOR_TILE_START_SIZE1` and `SIZE2`).
    const fn tile_start(&self) -> usize {
        SCREEN_ENTRY_TILE_CAPACITY - Self::frame_tiles(self.size)
    }

    fn window(&self, offset: usize) -> &[u8] {
        &self.tiles[offset..offset + Self::frame_tiles(self.size) * TILE_BYTES]
    }
}

/// The door a scene shows: its position, tiles, and what is drawn now.
#[derive(Debug)]
pub(super) struct DoorEffect {
    /// The bottom-left metatile of the door, the position its callers pass.
    origin: TilePos,
    graphic: DoorGraphic,
    /// The byte offset of the frame on screen, or `None` once the map's own
    /// metatiles are back.
    shown: Option<usize>,
    task: Option<CloseTask>,
}

/// The metatile cells a door frame replaces and the tiles they draw.
#[derive(Debug, Clone, Copy)]
pub(super) struct DoorOverlay {
    origin: TilePos,
    size: DoorSize,
    palette_slots: [u8; DOOR_PALETTE_SLOTS],
    tile_start: usize,
}

impl DoorOverlay {
    /// The four screen entries the door draws in world cell `(x, y)`, or
    /// `None` outside the door.
    ///
    /// `BuildDoorTiles` fills a metatile's lower half with the door's tiles
    /// and leaves the upper half on tile zero; the replacement is routed as a
    /// covered metatile, so the upper half draws nothing here.
    pub(super) fn quad_at(&self, x: i64, y: i64) -> Option<[ScreenEntry; 4]> {
        let columns = match self.size {
            DoorSize::OneTile => 1,
            DoorSize::Large => 2,
        };
        let column = usize::try_from(x - i64::from(self.origin.0))
            .ok()
            .filter(|&column| column < columns)?;
        let row = match y - i64::from(self.origin.1) {
            -1 => 0,
            0 => 1,
            _ => return None,
        };
        let first_tile = self.tile_start + column * 2 * QUAD_TILES + row * QUAD_TILES;
        let slots = &self.palette_slots[row * QUAD_TILES..(row + 1) * QUAD_TILES];
        Some(std::array::from_fn(|tile| {
            let index = u16::try_from(first_tile + tile).expect("door tiles stay below 1024");
            ScreenEntry::new(index, false, false, slots[tile])
        }))
    }
}

/// One frame's door state, borrowed from a scene for composition.
pub(super) struct DoorFrameView<'a> {
    pub(super) overlay: DoorOverlay,
    graphic: &'a DoorGraphic,
    offset: usize,
}

impl DoorFrameView<'_> {
    /// The blank tile the frame's backgrounds use: `scene_blank`, unless the
    /// door's reserved tiles overwrite it, in which case tile zero, the same
    /// fallback a full tile space gets (`combined_world_tileset`).
    pub(super) fn blank_tile_index(&self, scene_blank: u16) -> u16 {
        if usize::from(scene_blank) >= self.overlay.tile_start {
            0
        } else {
            scene_blank
        }
    }

    /// Copies the frame's tiles over the reserved range of `world_tiles`,
    /// extending it with transparent tiles as far as the range needs.
    pub(super) fn stage_tiles(&self, world_tiles: &mut Vec<u8>) {
        let start = self.overlay.tile_start * TILE_BYTES;
        let window = self.graphic.window(self.offset);
        if world_tiles.len() < start + window.len() {
            world_tiles.resize(start + window.len(), 0);
        }
        world_tiles[start..start + window.len()].copy_from_slice(window);
    }
}

/// `MetatileBehavior_IsDoor` (`src/metatile_behavior.c:228-235`): the animated
/// door and the Petalburg Gym door. It is not the engine's `is_door`, which
/// names the door-shaped warp triggers.
const fn is_door_behavior(behavior: u8) -> bool {
    matches!(behavior, MB_PETALBURG_GYM_DOOR | MB_ANIMATED_DOOR)
}

impl OverworldScene {
    /// The metatile id at `pos` when its behavior is a door's.
    fn door_metatile_at(&self, pos: TilePos) -> Option<u16> {
        let runtime = self.runtime();
        let behavior = runtime.metatile_behavior(pos.0, pos.1)?;
        if !is_door_behavior(behavior) {
            return None;
        }
        Some(runtime.metatile_cell(pos.0, pos.1)?.metatile_id)
    }

    /// Whether `pos` is a door tile whose arrival plays the door exit
    /// (`MetatileBehavior_IsDoor`, `src/metatile_behavior.c:228-235`, which
    /// `SetUpWarpExitTask` selects `Task_ExitDoor` on,
    /// `src/field_screen_effect.c:262-270`). A door whose metatile has no
    /// graphics is still one; only its animation is missing.
    #[must_use]
    pub fn is_door_tile(&self, pos: TilePos) -> bool {
        self.door_metatile_at(pos).is_some()
    }

    /// Hides or shows the player's sprite (`SetPlayerVisibility`); every
    /// other sprite, the camera and the door keep drawing.
    pub fn set_player_hidden(&mut self, hidden: bool) {
        self.sprites.set_player_hidden(hidden);
    }

    /// Draws the door at `pos`, the bottom-left metatile of the door, open at
    /// once (`FieldSetDoorOpened`).
    ///
    /// The map's own metatiles return when [`Self::animate_door_close`]'s
    /// animation ends. During a running close, the same door shows open at
    /// once and the close carries on; another door is [`DoorRequest::Busy`].
    ///
    /// # Errors
    ///
    /// The pack's errors for a missing or malformed door table or sheet, and
    /// [`OverworldSceneError::DoorSheetTooShort`]. Nothing is drawn on error.
    pub fn set_door_opened(
        &mut self,
        pack: &AssetPack,
        pos: TilePos,
    ) -> Result<DoorRequest, OverworldSceneError> {
        let Some(metatile) = self.door_metatile_at(pos) else {
            return Ok(DoorRequest::NoAnimation);
        };
        let Some(graphic) = DoorGraphic::load(pack, metatile)? else {
            return Ok(DoorRequest::NoAnimation);
        };
        if let Some(door) = self.door.as_mut().filter(|door| door.task.is_some()) {
            // Upstream draws at once and leaves the running task alone; one
            // door at a time means only the running door can be drawn.
            if door.origin != pos {
                return Ok(DoorRequest::Busy);
            }
            door.shown = Some(OPENED_OFFSET);
            return Ok(DoorRequest::Accepted);
        }
        self.door = Some(DoorEffect {
            origin: pos,
            graphic,
            shown: Some(OPENED_OFFSET),
            task: None,
        });
        Ok(DoorRequest::Accepted)
    }

    /// Starts the close animation of the door at `pos`, the bottom-left
    /// metatile of the door (`FieldAnimateDoorClose`). Step it with
    /// [`Self::update_door_animation`]; its first update draws the first
    /// frame.
    ///
    /// # Errors
    ///
    /// As [`Self::set_door_opened`]. Nothing changes on error.
    pub fn animate_door_close(
        &mut self,
        pack: &AssetPack,
        pos: TilePos,
    ) -> Result<DoorRequest, OverworldSceneError> {
        let Some(metatile) = self.door_metatile_at(pos) else {
            return Ok(DoorRequest::NoAnimation);
        };
        let Some(graphic) = DoorGraphic::load(pack, metatile)? else {
            return Ok(DoorRequest::NoAnimation);
        };
        if self.door_animation_running() {
            return Ok(DoorRequest::Busy);
        }
        let shown = self
            .door
            .as_ref()
            .filter(|door| door.origin == pos)
            .and_then(|door| door.shown);
        self.door = Some(DoorEffect {
            origin: pos,
            graphic,
            shown,
            task: Some(CloseTask::new()),
        });
        Ok(DoorRequest::Accepted)
    }

    /// Whether a door close is still running (`FieldIsDoorAnimationRunning`).
    #[must_use]
    pub fn door_animation_running(&self) -> bool {
        self.door.as_ref().is_some_and(|door| door.task.is_some())
    }

    /// Runs one update of the door task (`Task_AnimateDoor`) and reports
    /// whether it is still running. Composition never calls it, so drawing a
    /// frame twice does not age the animation. Without a running close it
    /// does nothing and reports `false`.
    pub fn update_door_animation(&mut self) -> bool {
        let Some(door) = self.door.as_mut() else {
            return false;
        };
        let Some(task) = door.task.as_mut() else {
            return false;
        };
        let update = task.update();
        match update.drawn {
            Some(DoorFrame::Offset(offset)) => door.shown = Some(offset),
            Some(DoorFrame::Closed) => door.shown = None,
            None => {}
        }
        if !update.running {
            // The task ends; what is drawn stays, so a door opened after the
            // closed frame outlives it.
            door.task = None;
            if door.shown.is_none() {
                self.door = None;
            }
        }
        update.running
    }

    /// The door as it draws this frame, if any metatile is replaced.
    pub(super) fn door_frame(&self) -> Option<DoorFrameView<'_>> {
        let door = self.door.as_ref()?;
        let offset = door.shown?;
        Some(DoorFrameView {
            overlay: DoorOverlay {
                origin: door.origin,
                size: door.graphic.size,
                palette_slots: door.graphic.palette_slots,
                tile_start: door.graphic.tile_start(),
            },
            graphic: &door.graphic,
            offset,
        })
    }
}
