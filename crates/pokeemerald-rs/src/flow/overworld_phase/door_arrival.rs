//! The walk out of an animated door an arrival on one plays.
//!
//! A default warp's field callback, `FieldCB_DefaultWarpExit`, starts a fade
//! in and, when the destination tile is a door (`MetatileBehavior_IsDoor`),
//! the task `Task_ExitDoor` (`src/field_screen_effect.c:256-279,317-364`).
//! The task holds the field controls and runs five states, one per frame it
//! reaches them:
//!
//! 0. [`ExitTask::Hide`] hides the player, freezes the object events
//!    (`FreezeObjectEvents`, `src/event_object_movement.c:8140-8189`) and draws
//!    the door open.
//! 1. [`ExitTask::WaitForFade`] waits for the weather to report the fade done,
//!    then shows the player and holds one normal step south.
//! 2. [`ExitTask::WalkOff`] waits for that step to finish and starts the door's
//!    close.
//! 3. [`ExitTask::WaitForClose`] waits for the close task to end and unfreezes
//!    the object events.
//! 4. [`ExitTask::Unlock`] unlocks the field controls and ends the task.
//!
//! Arrivals on a tile that is not an animated door, an escalator's included,
//! never reach this module; see [`OverworldPhase::warp_to`].
//!
//! # Timeline
//!
//! Frame `F0` is the one whose input fires the warp: the map loads, the fade
//! begins (`BeginNormalPaletteFade` updates once as it begins,
//! `src/palette.c:156-199`), and no task has run. `F1` is the next call. Each
//! later frame runs, in CB2's order (`src/overworld.c:1465-1474`): the
//! priority-10 exit task, then the priority-80 weather and door-close tasks
//! (`src/field_weather.c:179`, `src/field_door.c:445`), then the movement of
//! the player, then the palette fade. A task created during the pass runs in
//! it (`RunTasks`, `src/task.c:47-80`).
//!
//! - `F1`: state 0. The fade's update 1 follows.
//! - A normal fade needs 22 updates after its begin, so the last is `F22`
//!   ([`rendering::NormalPaletteFade`]). The weather task sees the palette
//!   finished on `F23`, after the exit task has polled it, so
//!   `WaitForWeatherFadeIn` (`src/field_screen_effect.c:476-481`) first reports
//!   done to the exit task on `F24`.
//! - `F24`: state 1 holds the step; its first of sixteen movement updates runs
//!   the same frame, so the player stands on the tile south of the door
//!   from `F24` and finishes the step on `F39`.
//! - `F40`: state 2. `IsPlayerStandingStill` reads the transition state CB1
//!   derives from the movement that finished on `F39`
//!   (`src/field_player_avatar.c:901-917`), so the close begins here, a frame
//!   after the step's last update. Its 20 updates run `F40` to `F59`
//!   (`crate::overworld::OverworldScene::update_door_animation`).
//! - `F60`: state 3 finds the close task gone, one frame after its last update
//!   since the exit task polls first, and unfreezes the object events.
//!   The object events run this frame.
//! - `F61`: state 4 unlocks the controls. Input is still ignored: CB1 skips
//!   input for the frame, the lock having been read before the task.
//! - `F62`: the first frame that reads input.
//!
//! Only the normal-weather fade is modelled, which is every bundled
//! destination. A destination whose weather runs its own fade
//! (`src/field_weather.c:373-409`) waits a different count, and the white fade
//! `FieldCB_WarpExitFadeFromWhite` selects is not drawn.
//!
//! # Held movement
//!
//! The step is held movement, not a keypad step: `runningState` stays
//! `NOT_MOVING`, so no `tookStep` consumer sees its landing
//! (`src/field_control_avatar.c:116-122`) and the first direction pressed
//! afterwards turns before it steps. Upstream's field controls are locked
//! throughout, so the landing's tile is never observed.

use std::cell::OnceCell;

use assets::AssetPack;
use engine::overworld::{Direction, StepOutcome, TilePos};
use rendering::{NormalPaletteFade, PaletteFadeTarget, PaletteStage};

use super::connections::MapConnections;
use super::input::advance_player_one_frame;
use super::OverworldPhase;
use crate::overworld::OverworldScene;
use crate::pack_source::PackSource;

/// The states of `Task_ExitDoor`, named for what each does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExitTask {
    /// State 0.
    Hide,
    /// State 1.
    WaitForFade,
    /// State 2.
    WalkOff,
    /// State 3.
    WaitForClose,
    /// State 4.
    Unlock,
}

/// An arrival on an animated door whose exit task has not ended.
#[derive(Debug, Clone)]
pub(super) struct DoorArrival {
    task: ExitTask,
    /// The door the player arrived on, which the close animates.
    door: TilePos,
    /// The arrival's fade in.
    fade: NormalPaletteFade,
    /// Whether the weather task has seen the fade finish
    /// (`WaitForWeatherFadeIn`).
    weather_ready: bool,
}

impl DoorArrival {
    /// The exit of an arrival on `door` in `scene`, with its fade begun, or
    /// `None` when that tile is not an animated door.
    pub(super) fn begin(scene: &OverworldScene, door: TilePos) -> Option<Self> {
        scene.is_door_tile(door).then(|| Self {
            task: ExitTask::Hide,
            door,
            fade: NormalPaletteFade::begin_in(PaletteFadeTarget::Black),
            weather_ready: false,
        })
    }

    #[cfg(test)]
    pub(super) const fn task(&self) -> ExitTask {
        self.task
    }

    /// Whether the object events are frozen: from the arrival's own frame
    /// until state 3 unfreezes them. The frame the warp fires on counts,
    /// though the task's first state has not run yet to freeze them: the
    /// port loads the destination inside that frame, and upstream's map load
    /// runs no object callback before the first task frame.
    pub(super) const fn freezes_objects(&self) -> bool {
        !matches!(self.task, ExitTask::Unlock)
    }

    /// The fade's palette stage for the frame being drawn.
    pub(super) fn palette_stage(&self) -> PaletteStage<'_> {
        self.fade.palette_stage()
    }
}

/// The memoized pack, loaded on first use as the connection resolver does.
fn cached_pack<'a>(cell: &'a OnceCell<AssetPack>, source: &PackSource) -> Option<&'a AssetPack> {
    if cell.get().is_none() {
        match source.load() {
            Ok(pack) => {
                let _ = cell.set(pack);
            }
            Err(err) => {
                eprintln!("door arrival: asset pack unavailable ({err}) -- no door animation");
                return None;
            }
        }
    }
    cell.get()
}

impl OverworldPhase {
    /// Runs the frame of an arrival's exit task, if one is running, and
    /// returns whether it owned the frame. An owned frame ignores input and
    /// every field event: upstream's field controls are locked
    /// (`LockPlayerFieldControls`), which stops input but not the sprites,
    /// so the object events, the tile animations and the door still advance
    /// around it. See the module docs for the frame each state runs on.
    pub(super) fn advance_door_arrival_frame(&mut self) -> bool {
        let Some(mut arrival) = self.door_arrival.take() else {
            return false;
        };
        // Read before this frame's movement, as CB1 reads the transition state
        // the previous frame's sprite update left.
        let standing_still = !self.player.in_transit();
        let mut hold_step = false;
        match arrival.task {
            ExitTask::Hide => {
                self.scene.set_player_hidden(true);
                self.set_arrival_door_opened(arrival.door);
                arrival.task = ExitTask::WaitForFade;
            }
            ExitTask::WaitForFade if arrival.weather_ready => {
                self.scene.set_player_hidden(false);
                hold_step = true;
                arrival.task = ExitTask::WalkOff;
            }
            ExitTask::WalkOff if standing_still => {
                self.animate_arrival_door_close(arrival.door);
                arrival.task = ExitTask::WaitForClose;
            }
            ExitTask::WaitForClose if !self.scene.door_animation_running() => {
                arrival.task = ExitTask::Unlock;
            }
            ExitTask::Unlock => {
                self.sync_saved_position();
                return true;
            }
            _ => {}
        }
        // The priority-80 tasks follow the exit task: the close it may have
        // just started, and the weather task, which sees the fade as the
        // previous frame's palette update left it.
        self.scene.update_door_animation();
        arrival.weather_ready |= arrival.fade.is_done();
        self.move_player_under_arrival(hold_step);
        if !arrival.fade.is_done() {
            arrival.fade.update();
        }
        self.door_arrival = Some(arrival);
        self.sync_saved_position();
        true
    }

    /// One frame of the player's own movement during the exit: the held step
    /// south when `hold_step`, else only the walk already under way.
    fn move_player_under_arrival(&mut self, hold_step: bool) {
        if hold_step {
            let runtime = self.scene.runtime().with_object_events(&self.object_events);
            let maps = MapConnections::terrain_only(
                &self.connection_pack,
                self.pack_source.clone(),
                self.map_id,
            );
            let outcome = advance_player_one_frame(
                &mut self.player,
                Some(Direction::South),
                false,
                &runtime,
                &maps,
                &self.save1.event_data,
            );
            if let StepOutcome::Advanced { to, .. } = outcome {
                self.scene
                    .player_step_began(to, self.player.previous_elevation());
            }
        } else {
            self.player.tick();
        }
        // Held movement latches no landing for a later frame's consumers.
        self.pending_landing = None;
        self.pending_turn = None;
        if !self.player.in_transit() {
            self.player.end_movement_streak();
        }
    }

    /// `FieldSetDoorOpened` at the arrival tile.
    fn set_arrival_door_opened(&mut self, door: TilePos) {
        let Some(pack) = cached_pack(&self.connection_pack, &self.pack_source) else {
            return;
        };
        if let Err(err) = self.scene.set_door_opened(pack, door) {
            eprintln!("door arrival: the door cannot be drawn open ({err}) -- continuing");
        }
    }

    /// `FieldAnimateDoorClose` at the arrival tile. A door with no animation
    /// starts no task, which the next state reads as one already ended.
    fn animate_arrival_door_close(&mut self, door: TilePos) {
        let Some(pack) = cached_pack(&self.connection_pack, &self.pack_source) else {
            return;
        };
        if let Err(err) = self.scene.animate_door_close(pack, door) {
            eprintln!("door arrival: the door cannot close ({err}) -- continuing");
        }
    }

    /// The palette stage the arrival's fade holds the frame under.
    pub(super) fn door_arrival_palette_stage(&self) -> PaletteStage<'_> {
        self.door_arrival
            .as_ref()
            .map_or_else(PaletteStage::default, DoorArrival::palette_stage)
    }
}
