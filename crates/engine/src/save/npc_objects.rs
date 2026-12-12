//! The non-player object events a save records in `SaveBlock1::objectEvents`.
//!
//! Upstream copies every `ObjectEvent` in and out of that array whole
//! (`SaveObjectEvents`/`LoadObjectEvents`, `src/load_save.c:180-194`); slot 0 is the player
//! ([`super::block::SavedObjectEvent`]) and slots 1 to 15 hold the map's active objects.
//! [`SavedNpcObjects`] models the live state of the active ones the overworld scheduler can
//! change -- identity (the object's origin map and local id), movement type, facing, both
//! elevations, the three coordinate pairs and `directionSequenceIndex` -- at their upstream
//! offsets (`include/global.fieldmap.h:195-254`), each in the `objectEvents` slot of its
//! `gObjectEvents` index, as upstream copies them by index. Every other byte of a
//! record (sprite ids, flag bitfields, metatile behaviours, `movementDirection`, ...) is a
//! runtime value the port recreates on load, and is preserved from the base when patching.
//!
//! # Telling this port's snapshot from a legacy or imported one
//!
//! An earlier port writer never touched slots 1 to 15 and an upstream image fills them with
//! raw runtime state, so a bare `active` bit is no evidence that this writer produced a record.
//! The snapshot is therefore recognized only by:
//!
//! * a marker, the top bit of slot 1's third bitfield byte, inside the `padding:4` bits upstream
//!   never writes (`include/global.fieldmap.h:224`), set on every snapshot -- including one with
//!   no object -- so "nothing is active" differs from "nothing was saved"; and
//! * a stamp of the save counter of the write, split over the unused `padding2` byte
//!   (`include/global.fieldmap.h:253`) of slots 1 to 4 (checked by
//!   `SaveBlock1::require_generation`), so a build that does not
//!   know the snapshot, and rewrote the file leaving these bytes in place, withdraws it.
//!
//! # The template overrides
//!
//! Upstream also keeps the map's `objectEventTemplates` in `SaveBlock1` (`include/global.h:1019`),
//! and an object that stops where it stands -- a sight trainer, by `PlayerFaceApproachingTrainer`
//! (`src/trainer_see.c:517-519`) -- overwrites its template's `x`, `y` and `movementType`
//! (`src/event_object_movement.c:2478-2506`), which a later respawn reads. The snapshot records
//! those three fields of each overridden template of its map, whether or not the object is active,
//! at their upstream offsets in the template array (`include/global.fieldmap.h:92-110`), in the
//! array slot `localId - 1` that `localId` names (`src/battle_pyramid.c:1339`). A template's
//! `padding3` byte (`0x16`), which upstream never writes, is `1` for a template that carries an
//! override. Every other template byte is left as the base holds it.
//!
//! A build that predates the overrides leaves these bytes in place when it saves, but rewrites the
//! stamp and the map, so they would otherwise be applied to whatever the later snapshot holds, on
//! whatever map it names. The snapshot therefore also copies its own map (`mapGroup`, `mapNum`)
//! and stamp -- exactly, six bytes -- into `unused_9C2` (`include/global.h:1014`), which upstream
//! never writes, and the overrides are read only while those six bytes equal the snapshot's
//! current map and stamp: any other writer's save moves the stamp, and so withdraws them.
//!
//! A snapshot says it records templates in the third-highest bit of slot 1's third bitfield byte,
//! another of the `padding:4` bits, so a snapshot written before overrides were recorded -- whose
//! template region is zero, or an upstream template array -- decodes with none, and every
//! template of its map is the authored one.
//!
//! The snapshot's own map -- the one whose coordinates every record is in -- is kept in the
//! same unused `padding2` byte of slots 5 (`mapGroup`) and 6 (`mapNum`), so a loader can tell
//! a snapshot of another map from one of its own even when no record, or only an object carried
//! in across a connection, names it.
//!
//! A snapshot absent for either reason decodes to `None`, and the game falls back to seeding the
//! map's templates, as before this record existed.

use super::block::{
    read_i16, Coords16, DIRECTION_NIBBLE_MASK, MAP_OFFSET, MOVEMENT_DIRECTION_SHIFT,
    OBJECT_EVENTS_OFFSET, OBJECT_EVENT_ACTIVE_BIT, OBJECT_EVENT_CURRENT_COORDS_OFFSET,
    OBJECT_EVENT_DIRECTIONS_OFFSET, OBJECT_EVENT_ELEVATIONS_OFFSET, OBJECT_EVENT_IS_PLAYER_BIT,
    OBJECT_EVENT_LEN, OBJECT_EVENT_MARKER_BIT,
};

/// Slots 1 to 15 of `SaveBlock1::objectEvents` (`OBJECT_EVENTS_COUNT` is 16,
/// `include/constants/global.h:46`; slot 0 is the player).
pub const NPC_OBJECT_CAPACITY: usize = 15;

const FIRST_NPC_SLOT: usize = 1;
const NPC_SLOTS: std::ops::RangeInclusive<u8> = 1..=15;
const IS_PLAYER_OFFSET: usize = 0x02;
const MARKER_OFFSET: usize = 0x03;
const MOVEMENT_TYPE_OFFSET: usize = 0x06;
const LOCAL_ID_OFFSET: usize = 0x08;
const MAP_NUM_OFFSET: usize = 0x09;
const MAP_GROUP_OFFSET: usize = 0x0A;
const INITIAL_COORDS_OFFSET: usize = 0x0C;
const PREVIOUS_COORDS_OFFSET: usize = 0x14;
const DIRECTION_SEQUENCE_INDEX_OFFSET: usize = 0x21;
const PADDING2_OFFSET: usize = 0x23;
const TEMPLATES_RECORDED_BIT: u8 = 0x20;
const TEMPLATE_X_OFFSET: usize = 0x04;
const TEMPLATE_Y_OFFSET: usize = 0x06;
const TEMPLATE_MOVEMENT_TYPE_OFFSET: usize = 0x09;
const TEMPLATE_OVERRIDDEN_OFFSET: usize = 0x16;
const TEMPLATE_OVERRIDDEN: u8 = 1;
/// `unused_9C2[6]` (`include/global.h:1014`): the map and stamp the overrides were written under.
const OVERRIDES_BOUND_OFFSET: usize = 0x9C2;
const OVERRIDES_BOUND_LEN: usize = 2 + STAMP_LEN;
const TEMPLATE_LEN: usize = 0x18;
/// `OBJECT_EVENT_TEMPLATES_COUNT` (`include/constants/global.h:56`).
pub const TEMPLATE_CAPACITY: usize = 64;
const STAMP_LEN: usize = std::mem::size_of::<u32>();
// `padding2` of slots 5 and 6 (record indices 4 and 5) hold the snapshot's map.
const MAP_GROUP_RECORD: usize = STAMP_LEN;
const MAP_NUM_RECORD: usize = STAMP_LEN + 1;

const fn record(index: usize) -> usize {
    OBJECT_EVENTS_OFFSET + (FIRST_NPC_SLOT + index) * OBJECT_EVENT_LEN
}

/// The offset of the template in array slot `index` of `objectEventTemplates` (`0xC70`).
const fn template(index: usize) -> usize {
    record(NPC_OBJECT_CAPACITY) + index * TEMPLATE_LEN
}

const fn slot_record(object_slot: u8) -> usize {
    OBJECT_EVENTS_OFFSET + object_slot as usize * OBJECT_EVENT_LEN
}

// The 15 records fill `objectEvents` up to `objectEventTemplates` at 0xC70
// (`include/global.h:1018-1019`) and the stamp spans four of them.
const _: () = assert!(record(NPC_OBJECT_CAPACITY) == 0xC70);
const _: () = assert!(slot_record(*NPC_SLOTS.end()) == record(NPC_OBJECT_CAPACITY - 1));
const _: () = assert!(MAP_NUM_RECORD < NPC_OBJECT_CAPACITY);
// The 64 templates fill `objectEventTemplates` up to `flags` at 0x1270 (`include/global.h:1019-1020`).
const _: () = assert!(template(TEMPLATE_CAPACITY) == 0x1270);

/// One active non-player object's saved state. Coordinates are the saved map's -- also for an
/// object carried in from the map it names -- as `ObjectEvent` keeps them minus `MAP_OFFSET`
/// (`include/fieldmap.h:18`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedNpcObject {
    /// The object's `gObjectEvents` index, `1..=15`: the `objectEvents` slot it is saved in.
    pub object_slot: u8,
    /// `mapGroup`: the map the object belongs to, which is the snapshot's map unless it was
    /// carried in across a connection.
    pub map_group: u8,
    /// `mapNum`.
    pub map_num: u8,
    /// `localId`.
    pub local_id: u8,
    /// `movementType`, an upstream `MOVEMENT_TYPE_*` id.
    pub movement_type: u8,
    /// `facingDirection`, an upstream `DIR_*` id.
    pub facing_direction: u8,
    /// `currentElevation`.
    pub current_elevation: u8,
    /// `previousElevation`.
    pub previous_elevation: u8,
    /// `initialCoords`, the tile the object was spawned for.
    pub initial: Coords16,
    /// `currentCoords`.
    pub current: Coords16,
    /// `previousCoords`.
    pub previous: Coords16,
    /// `directionSequenceIndex`.
    pub direction_sequence_index: u8,
}

/// The fields of one template of the saved map that an object overrode: its `x`, `y` and
/// `movementType` as the saved map's `objectEventTemplates` hold them (`x` and `y` carry no
/// [`MAP_OFFSET`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedNpcTemplate {
    /// The template's `localId`, which is also its array slot plus one, `1..=64`.
    pub local_id: u8,
    /// `x`.
    pub x: i16,
    /// `y`.
    pub y: i16,
    /// `movementType`, an upstream `MOVEMENT_TYPE_*` id.
    pub movement_type: u8,
}

/// Every non-player object active when the game was saved on one map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedNpcObjects {
    map_group: u8,
    map_num: u8,
    objects: Vec<SavedNpcObject>,
    templates: Vec<SavedNpcTemplate>,
}

impl SavedNpcObjects {
    /// A snapshot of `objects` on map (`map_group`, `map_num`), or `None` when two objects
    /// name one object slot or one names a slot outside `1..=15`: `objectEvents` holds one
    /// object per slot, and dropping one would lose it silently.
    #[must_use]
    pub fn new(map_group: u8, map_num: u8, mut objects: Vec<SavedNpcObject>) -> Option<Self> {
        objects.sort_unstable_by_key(|object| object.object_slot);
        let slots_valid = objects
            .iter()
            .all(|object| NPC_SLOTS.contains(&object.object_slot))
            && objects
                .windows(2)
                .all(|pair| pair[0].object_slot != pair[1].object_slot);
        slots_valid.then_some(Self {
            map_group,
            map_num,
            objects,
            templates: Vec::new(),
        })
    }

    /// This snapshot with `templates` as the overridden templates of its map, or `None` when one
    /// names a `local_id` outside `1..=64` or two name one: `objectEventTemplates` holds one
    /// template per slot, and dropping one would lose its override silently.
    #[must_use]
    pub fn with_templates(mut self, mut templates: Vec<SavedNpcTemplate>) -> Option<Self> {
        templates.sort_unstable_by_key(|template| template.local_id);
        let valid = templates
            .iter()
            .all(|template| (1..=TEMPLATE_CAPACITY).contains(&usize::from(template.local_id)))
            && templates
                .windows(2)
                .all(|pair| pair[0].local_id != pair[1].local_id);
        valid.then(|| {
            self.templates = templates;
            self
        })
    }

    /// The group of the map the game was saved on.
    #[must_use]
    pub const fn map_group(&self) -> u8 {
        self.map_group
    }

    /// The number of the map the game was saved on.
    #[must_use]
    pub const fn map_num(&self) -> u8 {
        self.map_num
    }

    /// The active objects, in object-slot order.
    #[must_use]
    pub fn objects(&self) -> &[SavedNpcObject] {
        &self.objects
    }

    /// The overridden templates of the saved map, in `local_id` order; none for a snapshot that
    /// predates recording them.
    #[must_use]
    pub fn templates(&self) -> &[SavedNpcTemplate] {
        &self.templates
    }

    /// Writes `snapshot` over slots 1 to 15 of `base`, touching only the modeled bits and
    /// bytes. `None` withdraws any snapshot `base` held by clearing its marker, leaving the
    /// stale records unrecognized rather than rewritten.
    pub(super) fn patch(snapshot: Option<&Self>, base: &mut [u8]) {
        base[record(0) + MARKER_OFFSET] &= !OBJECT_EVENT_MARKER_BIT;
        let Some(snapshot) = snapshot else {
            return;
        };
        base[record(0) + MARKER_OFFSET] |= OBJECT_EVENT_MARKER_BIT | TEMPLATES_RECORDED_BIT;
        patch_templates(&snapshot.templates, base);
        base[record(MAP_GROUP_RECORD) + PADDING2_OFFSET] = snapshot.map_group;
        base[record(MAP_NUM_RECORD) + PADDING2_OFFSET] = snapshot.map_num;
        for index in 0..NPC_OBJECT_CAPACITY {
            base[record(index)] &= !OBJECT_EVENT_ACTIVE_BIT;
        }
        for object in &snapshot.objects {
            let at = slot_record(object.object_slot);
            base[at] |= OBJECT_EVENT_ACTIVE_BIT;
            base[at + IS_PLAYER_OFFSET] &= !OBJECT_EVENT_IS_PLAYER_BIT;
            base[at + MOVEMENT_TYPE_OFFSET] = object.movement_type;
            base[at + LOCAL_ID_OFFSET] = object.local_id;
            base[at + MAP_NUM_OFFSET] = object.map_num;
            base[at + MAP_GROUP_OFFSET] = object.map_group;
            base[at + OBJECT_EVENT_ELEVATIONS_OFFSET] = (object.current_elevation
                & DIRECTION_NIBBLE_MASK)
                | ((object.previous_elevation & DIRECTION_NIBBLE_MASK) << MOVEMENT_DIRECTION_SHIFT);
            write_coords(base, at + INITIAL_COORDS_OFFSET, object.initial);
            write_coords(
                base,
                at + OBJECT_EVENT_CURRENT_COORDS_OFFSET,
                object.current,
            );
            write_coords(base, at + PREVIOUS_COORDS_OFFSET, object.previous);
            base[at + DIRECTION_SEQUENCE_INDEX_OFFSET] = object.direction_sequence_index;
            // Only the facing nibble is modeled; `movementDirection` stays as loaded.
            let directions = &mut base[at + OBJECT_EVENT_DIRECTIONS_OFFSET];
            *directions = (*directions & !DIRECTION_NIBBLE_MASK)
                | (object.facing_direction & DIRECTION_NIBBLE_MASK);
        }
        bind_overrides(base);
    }

    /// Stamps `counter` into `bytes` when `snapshot` is recorded there.
    pub(super) fn stamp(snapshot: Option<&Self>, bytes: &mut [u8], counter: u32) {
        if snapshot.is_some() {
            for (index, byte) in counter.to_le_bytes().into_iter().enumerate() {
                bytes[record(index) + PADDING2_OFFSET] = byte;
            }
            bind_overrides(bytes);
        }
    }

    /// Whether `bytes` carry a marked snapshot whose stamp is not `counter`.
    pub(super) fn is_stale(bytes: &[u8], counter: u32) -> bool {
        is_marked(bytes) && read_stamp(bytes) != counter
    }

    /// Decodes the snapshot `bytes` hold, if their marker is set.
    pub(super) fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if !is_marked(bytes) {
            return None;
        }
        let map_group = bytes[record(MAP_GROUP_RECORD) + PADDING2_OFFSET];
        let map_num = bytes[record(MAP_NUM_RECORD) + PADDING2_OFFSET];
        let objects = NPC_SLOTS
            .map(|object_slot| (object_slot, slot_record(object_slot)))
            .filter(|&(_, at)| {
                bytes[at] & OBJECT_EVENT_ACTIVE_BIT != 0
                    && bytes[at + IS_PLAYER_OFFSET] & OBJECT_EVENT_IS_PLAYER_BIT == 0
            })
            .map(|(object_slot, at)| SavedNpcObject {
                object_slot,
                map_group: bytes[at + MAP_GROUP_OFFSET],
                map_num: bytes[at + MAP_NUM_OFFSET],
                local_id: bytes[at + LOCAL_ID_OFFSET],
                movement_type: bytes[at + MOVEMENT_TYPE_OFFSET],
                facing_direction: bytes[at + OBJECT_EVENT_DIRECTIONS_OFFSET]
                    & DIRECTION_NIBBLE_MASK,
                current_elevation: bytes[at + OBJECT_EVENT_ELEVATIONS_OFFSET]
                    & DIRECTION_NIBBLE_MASK,
                previous_elevation: bytes[at + OBJECT_EVENT_ELEVATIONS_OFFSET]
                    >> MOVEMENT_DIRECTION_SHIFT,
                initial: read_coords(bytes, at + INITIAL_COORDS_OFFSET),
                current: read_coords(bytes, at + OBJECT_EVENT_CURRENT_COORDS_OFFSET),
                previous: read_coords(bytes, at + PREVIOUS_COORDS_OFFSET),
                direction_sequence_index: bytes[at + DIRECTION_SEQUENCE_INDEX_OFFSET],
            })
            .collect();
        Some(Self {
            map_group,
            map_num,
            objects,
            templates: read_templates(bytes),
        })
    }
}

fn is_marked(bytes: &[u8]) -> bool {
    bytes[record(0) + MARKER_OFFSET] & OBJECT_EVENT_MARKER_BIT != 0
}

/// Marks exactly `templates` as overridden in the template array and writes their fields.
fn patch_templates(templates: &[SavedNpcTemplate], base: &mut [u8]) {
    for index in 0..TEMPLATE_CAPACITY {
        base[template(index) + TEMPLATE_OVERRIDDEN_OFFSET] = 0;
    }
    for saved in templates {
        let at = template(usize::from(saved.local_id) - 1);
        base[at + TEMPLATE_X_OFFSET..][..2].copy_from_slice(&saved.x.to_le_bytes());
        base[at + TEMPLATE_Y_OFFSET..][..2].copy_from_slice(&saved.y.to_le_bytes());
        base[at + TEMPLATE_MOVEMENT_TYPE_OFFSET] = saved.movement_type;
        base[at + TEMPLATE_OVERRIDDEN_OFFSET] = TEMPLATE_OVERRIDDEN;
    }
}

/// Copies the map and stamp now in `bytes` into the bytes that bind the overrides to them.
fn bind_overrides(bytes: &mut [u8]) {
    let binding = current_binding(bytes);
    bytes[OVERRIDES_BOUND_OFFSET..][..OVERRIDES_BOUND_LEN].copy_from_slice(&binding);
}

/// The saved map's group and number, then its stamp, as the snapshot in `bytes` holds them.
fn current_binding(bytes: &[u8]) -> [u8; OVERRIDES_BOUND_LEN] {
    let mut binding = [0u8; OVERRIDES_BOUND_LEN];
    binding[0] = bytes[record(MAP_GROUP_RECORD) + PADDING2_OFFSET];
    binding[1] = bytes[record(MAP_NUM_RECORD) + PADDING2_OFFSET];
    binding[2..].copy_from_slice(&read_stamp(bytes).to_le_bytes());
    binding
}

/// The overridden templates `bytes` record, none unless their snapshot says it records them;
/// none either while the map and stamp they were bound to are not the snapshot's current ones.
fn read_templates(bytes: &[u8]) -> Vec<SavedNpcTemplate> {
    if bytes[record(0) + MARKER_OFFSET] & TEMPLATES_RECORDED_BIT == 0
        || bytes[OVERRIDES_BOUND_OFFSET..][..OVERRIDES_BOUND_LEN] != current_binding(bytes)
    {
        return Vec::new();
    }
    (0..TEMPLATE_CAPACITY)
        .filter(|&index| bytes[template(index) + TEMPLATE_OVERRIDDEN_OFFSET] == TEMPLATE_OVERRIDDEN)
        .filter_map(|index| {
            let at = template(index);
            Some(SavedNpcTemplate {
                local_id: u8::try_from(index + 1).ok()?,
                x: read_i16(bytes, at + TEMPLATE_X_OFFSET),
                y: read_i16(bytes, at + TEMPLATE_Y_OFFSET),
                movement_type: bytes[at + TEMPLATE_MOVEMENT_TYPE_OFFSET],
            })
        })
        .collect()
}

fn read_stamp(bytes: &[u8]) -> u32 {
    let mut stamp = [0u8; STAMP_LEN];
    for (index, byte) in stamp.iter_mut().enumerate() {
        *byte = bytes[record(index) + PADDING2_OFFSET];
    }
    u32::from_le_bytes(stamp)
}

fn write_coords(base: &mut [u8], at: usize, coords: Coords16) {
    let on_disk = Coords16 {
        x: coords.x.wrapping_add(MAP_OFFSET),
        y: coords.y.wrapping_add(MAP_OFFSET),
    };
    base[at..at + Coords16::LEN].copy_from_slice(&on_disk.to_bytes());
}

fn read_coords(bytes: &[u8], at: usize) -> Coords16 {
    Coords16 {
        x: read_i16(bytes, at).wrapping_sub(MAP_OFFSET),
        y: read_i16(bytes, at + 2).wrapping_sub(MAP_OFFSET),
    }
}

#[cfg(test)]
#[path = "npc_objects_tests.rs"]
mod tests;
