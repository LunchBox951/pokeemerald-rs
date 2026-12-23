//! The per-frame object-event scheduler: spawn-window admission and the movement-type callbacks.
//!
//! [`ObjectEventCollection::run_frame`] is one overworld frame of upstream's object-event sprite
//! callbacks (`UpdateObjectEventCurrentMovement`, `event_object_movement.c:4929-4945`, run by
//! `AnimateSprites` after CB1 input, `overworld.c:1465-1469`) followed by the camera update that
//! spawns and removes objects (`UpdateObjectEventsForCameraUpdate`, `:2217-2222`).
//!
//! Callbacks run in sprite-slot order, as `AnimateSprites` walks `gSprites` by index
//! (`sprite.c:308-317`), so the order in which entries draw from the shared `Random()` stream is
//! the order of their slots, not of their templates. Admission gives an entry the lowest sprite
//! slot no active entry holds, as `TrySetupObjectEventSprite` allocates with `CreateSprite`
//! (`event_object_movement.c:1452`, `sprite.c:502-508`), and despawning frees it at once
//! (`RemoveObjectEventInternal`'s `DestroySprite`, `:1399-1404`). Only object-event slots are
//! tracked. Field-effect sprites allocate from the top with `CreateSpriteAtEnd`, so they never take
//! a low slot an object would, but other `CreateSprite` users on the field, such as a re-created
//! camera sprite (`field_camera.c:354`), are not modelled, and neither is a full sprite pool
//! (`CreateSprite` returning `MAX_SPRITES`, `event_object_movement.c:1452-1456`).
//!
//! The object pool is a separate, smaller table. `gObjectEvents` holds `OBJECT_EVENTS_COUNT` (16)
//! objects (`global.h:46`), the player's avatar always holding index 0
//! (`field_player_avatar.c:1399-1401`, created before the map's objects by `overworld.c:2170-2176`),
//! and `GetAvailableObjectEventId` hands out the lowest inactive index, refusing once all are
//! active (`event_object_movement.c:1358-1380`). A refused template stays inactive, so it runs no
//! callback and draws nothing, and the next camera pass offers it a slot again
//! (`TrySpawnObjectEvents`, `:1664-1672`). At most [`NPC_OBJECT_SLOTS`] entries are active at once,
//! counting those carried across a map connection. An entry's object slot is
//! [`LiveObjectEvent::object_slot`]; upstream's trainer discovery scans in that order
//! (`trainer_see.c:196-219`), while callbacks run in sprite-slot order.
//!
//! Movement types plug in at [`LiveObjectEvent::movement_type_step`], one match arm per upstream
//! `gMovementTypeFuncs_*` table; [`Lifecycle::Active`]'s `type_func_id` is that table's
//! `sTypeFuncId` index. Only the four fixed-facing types, the two random-facing ones
//! (`LookAround`, `FaceDownAndRight`, in [`random_facing`]), the wanderers and bounded
//! patrols (in [`wandering`]), and the walker facing up and the joggers facing left and right
//! in place (in [`in_place`]) are modelled; every other type is inert.

use assets::{MapId, MovementType};

use crate::event_data::EventData;
use crate::overworld::map_runtime::{ConnectedMapData, MapRuntime};
use crate::overworld::object_event::{object_event_is_visible, tile_is_in_view};
use crate::overworld::player::TilePos;
use crate::rng::RandomSource;

use super::{LiveObjectEvent, ObjectEventCollection, Occupant};

#[path = "object_event_random_facing.rs"]
mod random_facing;

#[path = "object_event_in_place.rs"]
mod in_place;

#[path = "object_event_wandering.rs"]
mod wandering;

/// `OBJECT_EVENTS_COUNT` (`global.h:46`): the slots of `gObjectEvents`.
const OBJECT_EVENTS_COUNT: usize = 16;

/// Object slots an NPC can take: every `gObjectEvents` index but 0, which the player's avatar
/// holds (`field_player_avatar.c:1399-1401`). Slots `1..=15`.
const NPC_OBJECT_SLOTS: usize = OBJECT_EVENTS_COUNT - 1;

/// Where an entry stands in upstream's object-event slot lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lifecycle {
    /// Seeded, but the spawn window has not admitted it yet; upstream has no object for it.
    Unadmitted,
    /// Spawned: `object_slot` is the object's index in `gObjectEvents` (`1..=15`, the player
    /// holding 0), `sprite_slot` is the sprite's index in `gSprites`, `initial` is
    /// `initialCoords`, the template tile at admission, `type_func_id` is the sprite's `sTypeFuncId`, `delay` is
    /// its `data[3]` movement-delay counter, and `scheduled` is the movement type those three
    /// belong to. `sequence_index` is `directionSequenceIndex`, and `range_x` and `range_y` are
    /// `range.rangeX` and `range.rangeY` as admission left them: a zero authored range is
    /// raised to one for a type that has a range (`sMovementTypeHasRange`,
    /// `event_object_movement.c:1323-1328`) and stays zero, unbounded, for any other.
    Active {
        object_slot: usize,
        sprite_slot: usize,
        initial: TilePos,
        type_func_id: u8,
        delay: i16,
        scheduled: MovementType,
        sequence_index: u8,
        range_x: u8,
        range_y: u8,
    },
    /// Removed for lying outside the view; the next admission reinitialises its state.
    Despawned,
}

impl Lifecycle {
    pub(super) const fn is_active(self) -> bool {
        matches!(self, Self::Active { .. })
    }

    pub(super) const fn object_slot(self) -> Option<usize> {
        match self {
            Self::Active { object_slot, .. } => Some(object_slot),
            Self::Unadmitted | Self::Despawned => None,
        }
    }

    const fn sprite_slot(self) -> Option<usize> {
        match self {
            Self::Active { sprite_slot, .. } => Some(sprite_slot),
            Self::Unadmitted | Self::Despawned => None,
        }
    }
}

/// What one overworld frame lets the scheduler see of the rest of the game.
#[derive(Clone, Copy)]
pub struct FrameContext<'a> {
    /// The player's tile, `gSaveBlock1Ptr->pos`, centring the spawn window.
    pub player_position: TilePos,
    /// Flags, for the spawn-time hide check (`FlagGet(template->flagId)`).
    pub event_data: &'a EventData,
    /// Whether object events are frozen (`FreezeObjectEvents`): active entries then skip their
    /// movement-type callback (`UpdateObjectEventCurrentMovement`, `:4934-4937`).
    pub frozen: bool,
    /// Whether the player avatar carries `PLAYER_AVATAR_FLAG_DASH`, the one gate on a trainer
    /// waking early to the player running nearby (`ObjectEventIsTrainerAndCloseToPlayer`,
    /// `:2643`).
    pub player_dashing: bool,
    /// The map's cells and metatile behaviours, for an object's step to be checked against
    /// (`GetCollisionAtCoords`). Unbound: other objects come from the collection itself.
    pub terrain: MapRuntime<'a>,
    /// The maps `terrain` connects to, whose rows the backup layout keeps in reach of the edge,
    /// where an object a crossing carried over may stand
    /// ([`MapRuntime::metatile_cell_in_band`]).
    pub connected_maps: &'a dyn ConnectedMapData,
    /// The tile the player is leaving, `gObjectEvents[0].previousCoords`; equal to
    /// `player_position` while the player stands still.
    pub player_previous_position: TilePos,
    /// The player's collision elevation, `gObjectEvents[0].currentElevation`.
    pub player_elevation: u8,
}

impl std::fmt::Debug for FrameContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameContext")
            .field("player_position", &self.player_position)
            .field("frozen", &self.frozen)
            .field("player_dashing", &self.player_dashing)
            .field("terrain", &self.terrain)
            .field("player_previous_position", &self.player_previous_position)
            .field("player_elevation", &self.player_elevation)
            .finish_non_exhaustive()
    }
}

impl ObjectEventCollection {
    /// Advances every active entry's movement type by one frame, then reconciles the spawn window
    /// if the camera moved.
    ///
    /// The window is reconciled when `player_position` differs from the tile it last was, as
    /// `UpdateObjectEventsForCameraUpdate` runs only on a camera tile delta
    /// (`field_camera.c:413-416`), so a hide flag cleared while the camera is still admits
    /// nothing until the next move. The first call admits the entries already in view before any
    /// callback runs, unless [`Self::admit_on_map_load`] has. An entry the camera pass admits
    /// first runs on the following frame.
    ///
    /// `rng` is the field's `Random()` stream, for the movement types that draw from it, in
    /// sprite-slot order; the fixed-facing types never touch it.
    pub fn run_frame(&mut self, context: &FrameContext<'_>, rng: &mut impl RandomSource) {
        self.run_frame_finishing_step(context, None, rng);
    }

    /// [`Self::run_frame`] for a frozen frame that still lets one object finish the step it is
    /// in the middle of: `finishing` is that entry's `(carried_from, local_id)`
    /// ([`Self::find`]). `FreezeForApproachingTrainers` freezes the approaching trainer only
    /// once its `singleMovementActive` clears, so until then its callback keeps running
    /// (`event_object_lock.c:130-147,151-190`); the frame after the step ends, the entry is
    /// frozen like the rest and starts nothing new. An unfrozen frame runs every entry, so
    /// `finishing` changes nothing then.
    pub fn run_frame_finishing_step(
        &mut self,
        context: &FrameContext<'_>,
        finishing: Option<(Option<MapId>, u8)>,
        rng: &mut impl RandomSource,
    ) {
        let _ = self.admit_on_map_load(context.player_position, context.event_data);
        if !context.frozen {
            for index in self.active_indices_in_sprite_slot_order() {
                // Callbacks run one after another, so each sees the tiles the earlier ones
                // have just taken or released.
                let occupants = self.occupants_other_than(index, context);
                self.entries[index].run_movement_type(context, rng, &occupants);
            }
        } else if let Some((carried_from, local_id)) = finishing {
            let in_flight = self.entries.iter().position(|entry| {
                entry.carried_from == carried_from
                    && entry.template.local_id == local_id
                    && entry.state.step().is_some()
            });
            if let Some(index) = in_flight {
                let occupants = self.occupants_other_than(index, context);
                self.entries[index].run_movement_type(context, rng, &occupants);
            }
        }
        if self.reconciled_at != Some(context.player_position) {
            self.reconcile_with_view(context.player_position, context.event_data);
        }
    }

    /// Admits the entries already in view, once per collection, as map load's
    /// `TrySpawnObjectEvents` does before the first frame (`overworld.c:2163`); a later call does
    /// nothing. No callback runs. Admission reads the player's tile and the hide flags alone, so
    /// a map load needs no frame context.
    ///
    /// Position queries return only admitted entries, so a caller that seeds or replaces a
    /// collection calls this at map load, before its first [`Self::run_frame`]; a connection
    /// crossing then finds the objects upstream already holds
    /// ([`Self::carry_across_connection`]). Returns whether this call did the admission.
    pub fn admit_on_map_load(&mut self, player_position: TilePos, event_data: &EventData) -> bool {
        let first = self.reconciled_at.is_none();
        if first {
            self.reconcile_with_view(player_position, event_data);
        }
        first
    }

    /// Gives every active entry a new sprite, as a return to the field does after
    /// `ResetSpriteData` (`SpawnObjectEventsOnReturnToField`,
    /// `event_object_movement.c:1715-1797`). `CreateSprite` hands back a zeroed sprite
    /// (`sprite.c:159-169,502-508`), so the movement type starts over at step 0 with no delay
    /// pending, and `ResetObjectEventFldEffData` drops the action the object was in the middle
    /// of (`:1799-1809`); the new sprite's walk animation starts over on command 0. The object
    /// itself is kept: its tiles, the destination of an interrupted walk included, its facing,
    /// range and `directionSequenceIndex`. Sprites are created in `gObjectEvents` order, so the
    /// sprite slots follow the object slots.
    pub fn recreate_sprites_on_return_to_field(&mut self) {
        let mut by_object_slot: Vec<(usize, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| Some((entry.lifecycle.object_slot()?, index)))
            .collect();
        by_object_slot.sort_unstable();
        for (new_sprite_slot, (_, index)) in by_object_slot.into_iter().enumerate() {
            let entry = &mut self.entries[index];
            entry.state.recreate_sprite();
            if let Lifecycle::Active {
                sprite_slot,
                type_func_id,
                delay,
                ..
            } = &mut entry.lifecycle
            {
                *sprite_slot = new_sprite_slot;
                *type_func_id = 0;
                *delay = 0;
            }
        }
    }

    /// Retires the current map's entry whose template declares `local_id`, the `RemoveObjectEvent`
    /// half of `RemoveObjectEventByLocalIdAndMap` (`active = FALSE`,
    /// `event_object_movement.c:1383-1397`). An entry carried in from another map is never taken,
    /// as upstream matches the map too. Position queries stop returning it until a later
    /// admission pass spawns it again. The script verb's `FlagSet` of the object's hide flag is
    /// the caller's, so that later pass does not respawn it. Returns whether an active entry was
    /// retired.
    pub fn remove_by_local_id(&mut self, local_id: u8) -> bool {
        let Some(entry) = self.find_mut(None, local_id) else {
            return false;
        };
        let was_active = entry.lifecycle.is_active();
        if was_active {
            entry.lifecycle = Lifecycle::Despawned;
        }
        was_active
    }

    /// Spawns every in-window, unhidden entry in template order, then removes every active entry
    /// outside the view (`TrySpawnObjectEvents` then `RemoveObjectEventsOutsideView`,
    /// `:1645-1675,1677-1710`), so a slot freed by this pass's removals goes to a later admission.
    /// An entry that finds the object pool full is left as it was (`InitObjectEventStateFromTemplate`
    /// returning on `GetAvailableObjectEventId` refusing, `:1294-1300`), and the scan goes on.
    fn reconcile_with_view(&mut self, player_position: TilePos, event_data: &EventData) {
        self.reconciled_at = Some(player_position);
        for index in 0..self.entries.len() {
            if !self.entries[index].should_spawn(player_position, event_data) {
                continue;
            }
            let Some(object_slot) = self.lowest_free_object_slot() else {
                continue;
            };
            let sprite_slot = self.lowest_free_sprite_slot();
            self.entries[index].spawn(object_slot, sprite_slot);
        }
        for entry in &mut self.entries {
            entry.remove_if_outside_view(player_position);
        }
        // A removed carried entry has no template left to respawn from: it ceases to exist.
        self.entries.retain(|entry| {
            entry.carried_from.is_none() || entry.lifecycle != Lifecycle::Despawned
        });
    }

    /// `GetAvailableObjectEventId` (`:1367-1374`): the lowest object slot in `1..=15` no active
    /// entry holds, carried ones included, or `None` once the pool is full.
    pub(super) fn lowest_free_object_slot(&self) -> Option<usize> {
        (1..=NPC_OBJECT_SLOTS).find(|&slot| self.object_slot_is_free(slot))
    }

    /// Whether `slot` is an NPC slot (`1..=15`) no active entry holds.
    pub(super) fn object_slot_is_free(&self, slot: usize) -> bool {
        (1..=NPC_OBJECT_SLOTS).contains(&slot)
            && !self
                .entries
                .iter()
                .any(|entry| entry.lifecycle.object_slot() == Some(slot))
    }

    /// The lowest sprite slot no active entry holds: the first index at which the sorted held slots
    /// stop counting up from zero.
    pub(super) fn lowest_free_sprite_slot(&self) -> usize {
        let mut held: Vec<usize> = self
            .entries
            .iter()
            .filter_map(|entry| entry.lifecycle.sprite_slot())
            .collect();
        held.sort_unstable();
        held.iter()
            .zip(0..)
            .take_while(|&(&slot, expected)| slot == expected)
            .count()
    }

    /// The objects `DoesObjectCollideWithObjectAt` scans for the entry at `mover`: every other
    /// admitted entry, and the player.
    fn occupants_other_than(&self, mover: usize, context: &FrameContext<'_>) -> Vec<Occupant> {
        self.entries
            .iter()
            .enumerate()
            .filter(|&(index, entry)| index != mover && entry.is_active())
            .map(|(_, entry)| Occupant {
                current: entry.state.position(),
                previous: entry.state.previous_position(),
                elevation: entry.state.elevation(),
            })
            .chain([Occupant {
                current: context.player_position,
                previous: context.player_previous_position,
                elevation: context.player_elevation,
            }])
            .collect()
    }

    fn active_indices_in_sprite_slot_order(&self) -> Vec<usize> {
        let mut active: Vec<(usize, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| Some((entry.lifecycle.sprite_slot()?, index)))
            .collect();
        active.sort_unstable();
        active.into_iter().map(|(_, index)| index).collect()
    }
}

impl LiveObjectEvent {
    fn should_spawn(&self, player_position: TilePos, event_data: &EventData) -> bool {
        !self.lifecycle.is_active()
            && tile_is_in_view(self.state.template_position(), player_position)
            && object_event_is_visible(self.template, event_data)
    }

    fn spawn(&mut self, object_slot: usize, sprite_slot: usize) {
        if self.lifecycle == Lifecycle::Despawned {
            self.state.reinit_from_template_snapshots();
        }
        let (range_x, range_y) = self.admission_range();
        self.lifecycle = Lifecycle::Active {
            object_slot,
            sprite_slot,
            initial: self.state.template_position(),
            type_func_id: 0,
            delay: 0,
            scheduled: self.state.movement_type(),
            sequence_index: 0,
            range_x,
            range_y,
        };
    }

    pub(super) fn remove_if_outside_view(&mut self, player_position: TilePos) {
        let Lifecycle::Active { initial, .. } = self.lifecycle else {
            return;
        };
        if !tile_is_in_view(self.state.position(), player_position)
            && !tile_is_in_view(initial, player_position)
        {
            self.lifecycle = Lifecycle::Despawned;
        }
    }

    /// `while (callback(objectEvent, sprite));` (`:4937`): runs steps until one reports done.
    fn run_movement_type(
        &mut self,
        context: &FrameContext<'_>,
        rng: &mut impl RandomSource,
        occupants: &[Occupant],
    ) {
        if self.lifecycle.is_active() {
            self.restart_if_movement_type_changed();
            while self.movement_type_step(context, rng, occupants) {}
        }
    }

    /// A movement type set on a live object starts its table over at step 0
    /// (`SetTrainerMovementType` writes `sTypeFuncId = 0` and `directionSequenceIndex = 0`,
    /// `:4638-4642`), dropping any delay the previous type was counting down.
    fn restart_if_movement_type_changed(&mut self) {
        let current = self.state.movement_type();
        if let Lifecycle::Active {
            type_func_id,
            delay,
            scheduled,
            sequence_index,
            ..
        } = &mut self.lifecycle
        {
            if *scheduled != current {
                *scheduled = current;
                *type_func_id = 0;
                *delay = 0;
                *sequence_index = 0;
            }
        }
    }

    /// One call of the entry's `gMovementTypeFuncs_*[sTypeFuncId]`; `true` runs the next step
    /// this frame.
    fn movement_type_step(
        &mut self,
        context: &FrameContext<'_>,
        rng: &mut impl RandomSource,
        occupants: &[Occupant],
    ) -> bool {
        match self.state.movement_type() {
            MovementType::FaceUp
            | MovementType::FaceDown
            | MovementType::FaceLeft
            | MovementType::FaceRight => self.face_direction_step(),
            MovementType::LookAround => {
                self.random_facing_step(&random_facing::LOOK_AROUND, context, rng)
            }
            MovementType::FaceDownAndRight => {
                self.random_facing_step(&random_facing::FACE_DOWN_AND_RIGHT, context, rng)
            }
            MovementType::WanderAround => {
                self.wander_step(&wandering::WANDER_AROUND, context, rng, occupants)
            }
            MovementType::WanderUpAndDown => {
                self.wander_step(&wandering::WANDER_UP_AND_DOWN, context, rng, occupants)
            }
            MovementType::WanderLeftAndRight => {
                self.wander_step(&wandering::WANDER_LEFT_AND_RIGHT, context, rng, occupants)
            }
            MovementType::WalkInPlaceUp => self.in_place_step(in_place::InPlacePace::Normal),
            MovementType::JogInPlaceLeft | MovementType::JogInPlaceRight => {
                self.in_place_step(in_place::InPlacePace::Fast)
            }
            MovementType::WalkUpAndDown
            | MovementType::WalkDownAndUp
            | MovementType::WalkLeftAndRight
            | MovementType::WalkRightAndLeft => self.walk_back_and_forth_step(context, occupants),
            _ => false,
        }
    }

    /// `MovementType_FaceDirection_Step0` to `_Step2` (`:3033-3057`). The first step drops any
    /// running action (`ClearObjectEventMovement`, `:4486-4493`), so a walk begun under the
    /// previous movement type does not outlive it. The first two steps queue and run the face
    /// action for the *current* facing, so a facing a script set persists, then the third idles
    /// every later frame.
    fn face_direction_step(&mut self) -> bool {
        match self.type_func_id() {
            0 => {
                self.state.clear_step();
                self.set_type_func_id(1);
                true
            }
            1 => {
                self.state.face_in_place();
                self.set_type_func_id(2);
                true
            }
            _ => false,
        }
    }

    fn type_func_id(&self) -> u8 {
        match self.lifecycle {
            Lifecycle::Active { type_func_id, .. } => type_func_id,
            Lifecycle::Unadmitted | Lifecycle::Despawned => 0,
        }
    }

    fn set_type_func_id(&mut self, next: u8) {
        if let Lifecycle::Active { type_func_id, .. } = &mut self.lifecycle {
            *type_func_id = next;
        }
    }

    /// `SetMovementDelay` (`:8532-8535`).
    fn set_movement_delay(&mut self, next: i16) {
        if let Lifecycle::Active { delay, .. } = &mut self.lifecycle {
            *delay = next;
        }
    }

    /// `WaitForMovementDelay`: predecrements, and is `true` once the counter reaches zero
    /// (`:8537-8544`).
    fn movement_delay_elapsed(&mut self) -> bool {
        let Lifecycle::Active { delay, .. } = &mut self.lifecycle else {
            return false;
        };
        *delay = delay.wrapping_sub(1);
        *delay == 0
    }
}

#[cfg(test)]
#[path = "object_event_scheduler_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "object_event_return_to_field_tests.rs"]
mod return_to_field_tests;
