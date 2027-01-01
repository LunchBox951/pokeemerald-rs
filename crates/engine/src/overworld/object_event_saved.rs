//! Saving and restoring a collection's active objects (`SaveObjectEvents`/`LoadObjectEvents`,
//! `load_save.c:180-194`), as opposed to seeding it from templates at a map load.
//!
//! A restored object is *active* at once, with the saved state rather than its template's, and
//! with no spawn-window or hide-flag test: upstream's return to the field respawns whatever the
//! save held active (`ReturnToField` -> `TrySpawnObjectEvents` finds them already spawned,
//! `event_object_movement.c:1645-1675`; a flag set since only gates a *later* spawn).

use super::{Lifecycle, LiveObjectEvent, ObjectEventCollection, ObjectEventState, SavedLiveState};
use crate::overworld::player::TilePos;
use assets::{MapId, ObjectEvent};

/// One active object's saved state with the identity naming it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedLiveObject {
    /// The map the object's template belongs to when it is not the map the collection stands in,
    /// i.e. the object was carried in across a connection
    /// ([`super::LiveObjectEvent::carried_from`]); `None` for the collection's own map.
    pub origin: Option<MapId>,
    /// The object's `localId` on that map.
    pub local_id: u8,
    /// Its index in `gObjectEvents` (`1..=15`), which `LoadObjectEvents` restores it to
    /// (`load_save.c:188-194`).
    pub object_slot: usize,
    /// The state to put back, in the collection's current map's coordinates.
    pub state: SavedLiveState,
}

impl ObjectEventCollection {
    /// The active entries, in object-slot order -- their `gObjectEvents` order, which a return
    /// to the field also creates their sprites, and so runs them, in
    /// ([`Self::recreate_sprites_on_return_to_field`]) -- as [`Self::restore_saved`] takes them
    /// back. An entry
    /// carried in from another map is included with its origin: upstream's `SaveObjectEvents`
    /// copies every active object (`load_save.c:180-186`), wherever its template came from.
    #[must_use]
    pub fn saved_objects(&self) -> Vec<SavedLiveObject> {
        let mut by_object_slot: Vec<(usize, &LiveObjectEvent)> = self
            .entries
            .iter()
            .filter_map(|entry| Some((entry.lifecycle.object_slot()?, entry)))
            .collect();
        by_object_slot.sort_unstable_by_key(|&(object_slot, _)| object_slot);
        by_object_slot
            .into_iter()
            .filter_map(|(object_slot, entry)| {
                let Lifecycle::Active {
                    initial,
                    sequence_index,
                    range_x,
                    range_y,
                    ..
                } = entry.lifecycle
                else {
                    return None;
                };
                let state = &entry.state;
                Some(SavedLiveObject {
                    origin: entry.carried_from,
                    local_id: entry.template.local_id,
                    object_slot,
                    state: SavedLiveState {
                        position: state.position(),
                        previous_position: state.previous_position(),
                        elevation: state.elevation(),
                        previous_elevation: state.previous_elevation(),
                        facing: state.facing(),
                        movement_type: state.movement_type(),
                        initial,
                        direction_sequence_index: sequence_index,
                        range: Some((range_x, range_y)),
                    },
                })
            })
            .collect()
    }

    /// Restores `saved`, as [`Self::saved_objects`] listed them, and returns how many took.
    ///
    /// An object of the collection's own map takes the first not-yet-active entry with its
    /// `local_id`. An object carried in from `origin` becomes a new entry beside them, after the
    /// map's own, whose template `carried_template` names (`None` if the origin's events have
    /// no such object): the shape [`Self::carry_across_connection`] leaves, so a later crossing
    /// finds it by `(carried_from, local_id)`. A saved object naming no template, or repeating
    /// one already restored, is skipped, as is one whose object slot is outside `1..=15` or
    /// already held.
    ///
    /// Each takes its saved object slot, its saved `directionSequenceIndex`, and the lowest free
    /// sprite slot in turn, so sprites follow the saved order, as a return to the field creates
    /// them in `gObjectEvents` order (`SpawnObjectEventsOnReturnToField`,
    /// `event_object_movement.c:1715-1726`). Its callback restarts at step 0 with no
    /// delay, as a recreated sprite's data is cleared (`event_object_movement.c:4895-4901`).
    /// Its range is the one it was saved with (`range.rangeX`/`rangeY` are part of the
    /// `ObjectEvent` upstream copies whole), whatever its template now says; a save that did not
    /// record one gets its template's, as admission leaves it. The player
    /// tile is taken as the one the spawn window was last reconciled at, so no map-load
    /// admission follows: an entry not restored stays unadmitted until the player moves.
    pub fn restore_saved(
        &mut self,
        saved: &[SavedLiveObject],
        player_position: TilePos,
        carried_template: impl Fn(MapId, u8) -> Option<&'static ObjectEvent>,
    ) -> usize {
        let mut restored = 0;
        for object in saved {
            let object_slot = object.object_slot;
            if !self.object_slot_is_free(object_slot) {
                continue;
            }
            let sprite_slot = self.lowest_free_sprite_slot();
            let lifecycle = |admission_range: (u8, u8)| {
                let (range_x, range_y) = object.state.range.unwrap_or(admission_range);
                Lifecycle::Active {
                    object_slot,
                    sprite_slot,
                    initial: object.state.initial,
                    type_func_id: 0,
                    delay: 0,
                    scheduled: object.state.movement_type,
                    sequence_index: object.state.direction_sequence_index,
                    range_x,
                    range_y,
                }
            };
            let Some(origin) = object.origin else {
                let Some(index) = self.entries.iter().position(|entry| {
                    entry.carried_from.is_none()
                        && !entry.lifecycle.is_active()
                        && entry.template.local_id == object.local_id
                }) else {
                    continue;
                };
                let entry: &mut LiveObjectEvent = &mut self.entries[index];
                entry.state.restore_live(&object.state);
                entry.lifecycle = lifecycle(entry.admission_range());
                restored += 1;
                continue;
            };
            if self.find(Some(origin), object.local_id).is_some() {
                continue;
            }
            let Some(template) = carried_template(origin, object.local_id) else {
                continue;
            };
            let mut state = ObjectEventState::from_template(template);
            state.restore_live(&object.state);
            state.rebase_template_position(object.state.initial);
            let id = self.next_id;
            self.next_id = self.next_id.saturating_add(1);
            let mut entry = LiveObjectEvent {
                template,
                state,
                lifecycle: Lifecycle::Unadmitted,
                carried_from: Some(origin),
                id,
            };
            entry.lifecycle = lifecycle(entry.admission_range());
            self.entries.push(entry);
            restored += 1;
        }
        self.reconciled_at = Some(player_position);
        restored
    }
}

#[cfg(test)]
#[path = "object_event_saved_tests.rs"]
mod tests;
