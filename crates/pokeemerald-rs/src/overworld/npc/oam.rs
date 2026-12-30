//! Object-event OAM composition: size-aware anchoring on the tile, the 48x48
//! truck's twelve pieces, and the parent-based depth order that stands in for
//! upstream's subpriority sort.
//!
//! [`elevated_oam_entries`] turns each active, bound object event into a
//! [`DepthSprite`], and [`SpriteOrder`] orders the player, those sprites and
//! any field-effect sprites as `SortSprites` hands them to the PPU
//! (`sprite.c:413-419`). Every OBJ is a [`SheetSprite`] carrying the unmasked
//! index of its frame in the combined sheet until OBJ VRAM staging. Bindings,
//! sheet packing and palettes stay in the parent module.

use std::collections::HashMap;

use engine::event_data::EventData;
use engine::overworld::object_event::{tile_is_in_view, ObjectEventCollection};
use engine::overworld::PlayerState;
use rendering::{BitDepth, OamEntry};

use super::super::avatar;
use super::super::obj_vram::SheetSprite;
use super::super::METATILE_PX;
use super::{binding_key, SpriteBinding};

const OAM_X_MODULUS: i32 = 512;
pub(super) const OAM_Y_MODULUS: i32 = 256;

#[expect(
    clippy::cast_possible_truncation,
    reason = "rem_euclid bounds the result to the nine-bit OAM x range"
)]
pub(in crate::overworld) fn wrap_oam_x(x: i32) -> u16 {
    x.rem_euclid(OAM_X_MODULUS) as u16
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rem_euclid bounds the result to the eight-bit OAM y range"
)]
pub(in crate::overworld) fn wrap_oam_y(y: i32) -> u8 {
    y.rem_euclid(OAM_Y_MODULUS) as u8
}

/// [`avatar::FRAME_H`], the 16x32 player OBJ's height, in pixels.
const PLAYER_FRAME_H_PX: i32 = 32;

/// An object's unwrapped screen top-left for a frame of `size` pixels.
///
/// The sprite is centred on its tile and its bottom edge sits on the tile's
/// bottom edge: upstream's centre is `(16x + 8, 16y + 16 - height / 2)`
/// (`event_object_movement.c:1459-1464`), so the 16x32 player OBJ at
/// [`avatar::PLAYER_OBJ_X`]/[`avatar::PLAYER_OBJ_Y`] fixes every size's
/// colocated origin.
pub(super) fn object_origin(
    object_pos: (i32, i32),
    player_pos: (i32, i32),
    camera_lag: (i32, i32),
    (width, height): (u16, u16),
) -> (i32, i32) {
    let dx = (object_pos.0 - player_pos.0) * METATILE_PX + camera_lag.0;
    let dy = (object_pos.1 - player_pos.1) * METATILE_PX + camera_lag.1;
    let x = i32::from(avatar::PLAYER_OBJ_X) + dx + (METATILE_PX - i32::from(width)) / 2;
    let y = i32::from(avatar::PLAYER_OBJ_Y) + dy + (PLAYER_FRAME_H_PX - i32::from(height));
    (x, y)
}

/// [`object_origin`] of a 16x32 OBJ, wrapped to OAM coordinates.
#[cfg(test)]
pub(super) fn object_screen_position(
    object_pos: (i32, i32),
    player_pos: (i32, i32),
    camera_lag: (i32, i32),
) -> (u16, u8) {
    let (x, y) = object_origin(object_pos, player_pos, camera_lag, (16, 32));
    (wrap_oam_x(x), wrap_oam_y(y))
}

/// `sElevationToSubpriority` (`event_object_movement.c:7691-7693`). Elevations
/// sharing an OBJ priority still differ here, so it is part of the draw order.
const ELEVATION_TO_SUBPRIORITY: [u16; 16] = [
    115, 115, 83, 115, 83, 115, 83, 115, 83, 115, 83, 115, 83, 0, 0, 115,
];

/// Upstream's subpriority for an OBJ at `elevation` whose bottom edge is at
/// screen row `bottom`:
/// `sElevationToSubpriority[elevation] + (16 - (((bottom + 8) & 0xFF) >> 4)) * 2 + bias`
/// (`SetObjectSubpriorityByElevation`, `event_object_movement.c:7773-7787`).
/// Object events pass subpriority 1 (`:7739-7745`); field effects pass their
/// own bias.
pub(in crate::overworld) fn subpriority_from_bottom(bottom: i32, elevation: u8, bias: u16) -> u16 {
    let bottom_plus_bias = u16::try_from((bottom + 8).rem_euclid(OAM_Y_MODULUS)).unwrap_or(0);
    let base = ELEVATION_TO_SUBPRIORITY
        .get(usize::from(elevation))
        .copied()
        .unwrap_or(ELEVATION_TO_SUBPRIORITY[0]);
    base + (16 - (bottom_plus_bias >> 4)) * 2 + bias
}

/// [`subpriority_from_bottom`] for a 16x32 `entry`.
#[cfg(test)]
pub(super) fn subpriority(entry: OamEntry, elevation: u8) -> u16 {
    subpriority_from_bottom(
        i32::from(entry.y()) + 32,
        elevation,
        OBJECT_EVENT_SUBPRIORITY,
    )
}

/// The subpriority every object event passes `SetObjectSubpriorityByElevation`.
const OBJECT_EVENT_SUBPRIORITY: u16 = 1;

/// One object event's OBJs and the parent keys they sort by. A multi-OBJ
/// object such as the truck sorts as one: upstream sorts the parent sprite
/// and emits its subsprites in place (`sprite.c:361-368`, `:1742-1750`).
#[derive(Debug, Clone)]
pub(in crate::overworld) struct DepthSprite {
    pub(super) entries: Vec<SheetSprite>,
    /// The parent's OBJ priority, from its elevation, not the subsprites'.
    pub(super) parent_priority: u8,
    /// The parent's wrapped top `y`, the final sort key.
    parent_y: u8,
    /// The parent's subpriority.
    pub(super) subpriority: u16,
    /// The parent's frame size in pixels (`graphicsInfo->width`/`->height`),
    /// from which upstream derives `centerToCornerVecX`/`Y`.
    width: u16,
    height: u16,
    /// Which sprite this is across frames, for [`SpriteOrder`]; `None` for a
    /// sprite with no history, which is new on every frame.
    id: Option<SpriteId>,
}

impl DepthSprite {
    /// A 16x32 sprite whose single OBJ is `entry` at `elevation`.
    #[cfg(test)]
    pub(in crate::overworld) fn single(entry: SheetSprite, elevation: u8) -> Self {
        Self::single_over_ground(entry, entry.y(), elevation)
    }

    /// [`Self::single`] whose subpriority comes from `ground_y`, the OBJ's top
    /// before any lift: upstream's `sprite->y` excludes `y2`
    /// (`SetObjectSubpriorityByElevation`, `event_object_movement.c:7773-7779`).
    pub(in crate::overworld) fn single_over_ground(
        entry: SheetSprite,
        ground_y: u8,
        elevation: u8,
    ) -> Self {
        Self {
            height: 32,
            ..Self::with_subpriority(
                entry,
                subpriority_from_bottom(
                    i32::from(ground_y) + 32,
                    elevation,
                    OBJECT_EVENT_SUBPRIORITY,
                ),
            )
        }
    }

    /// A single-OBJ 16x16 sprite whose subpriority is already known, such as a
    /// field effect's, which competes beside the object events.
    pub(in crate::overworld) fn with_subpriority(entry: SheetSprite, subpriority: u16) -> Self {
        Self {
            parent_priority: entry.priority(),
            parent_y: entry.y(),
            subpriority,
            entries: vec![entry],
            width: 16,
            height: 16,
            id: None,
        }
    }

    /// This sprite named `id` for [`SpriteOrder`].
    pub(in crate::overworld) const fn with_id(mut self, id: SpriteId) -> Self {
        self.id = Some(id);
        self
    }

    /// Which sprite this is, if it was named with [`Self::with_id`].
    pub(in crate::overworld) const fn id(&self) -> Option<SpriteId> {
        self.id
    }

    /// The parent's on-screen left `x`: its first OBJ's, which for the truck
    /// is the top row's left piece at the parent's origin.
    pub(in crate::overworld) fn left(&self) -> i16 {
        self.entries.first().map_or(0, |entry| entry.x())
    }

    /// The parent's wrapped OAM top `y`.
    pub(in crate::overworld) const fn top(&self) -> u8 {
        self.parent_y
    }

    /// The parent's subpriority.
    pub(in crate::overworld) const fn parent_subpriority(&self) -> u16 {
        self.subpriority
    }

    /// The parent's frame width in pixels.
    pub(in crate::overworld) const fn width(&self) -> u16 {
        self.width
    }

    /// The parent's frame height in pixels.
    pub(in crate::overworld) const fn height(&self) -> u16 {
        self.height
    }
}

/// The first wrapped OAM `y` upstream reads as negative (`DISPLAY_HEIGHT`).
const SORT_WRAP_Y: u8 = 160;

/// A wrapped OAM `y` as `SortSprites` compares it: values at or beyond
/// `DISPLAY_HEIGHT` are `y - 256` (`sprite.c:385-389`).
fn signed_screen_y(y: u8) -> i16 {
    if y >= SORT_WRAP_Y {
        i16::from(y) - 256
    } else {
        i16::from(y)
    }
}

/// Which sprite a [`DepthSprite`] is from one frame to the next: the slot
/// upstream's `sSpriteOrder` keeps its place for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::overworld) enum SpriteId {
    /// The player's object event.
    Player,
    /// The scene's object event with this `LiveObjectEvent::id`.
    Object(u32),
    /// A tall-grass effect, by the serial it was created with, which it keeps
    /// for its whole life.
    Effect(u32),
}

/// Upstream's persistent `sSpriteOrder`, as far as it shows in the draw order.
///
/// `SortSprites` (`sprite.c:372-440`) is an insertion sort over the previous
/// frame's permutation that swaps two neighbours only when the earlier one has
/// a strictly greater `subpriority | priority << 8`, or an equal one and a
/// strictly smaller signed `oam.y` (`:413-415`). That is a stable sort of the
/// previous order, so sprites tied in every key keep last frame's order. The
/// order is reset to the identity only with the sprite table
/// (`ResetAllSprites`, `sprite.c:848-858`), which a scene's load stands for.
///
/// An unused sprite is `sDummySprite` (subpriority `0xFF`, OBJ priority 3,
/// `y` 160; `sprite.c:101-115,159-169,682-685`), so every unused slot sorts
/// after each sprite the field draws (priority 0 to 2). A sprite created later
/// takes a free slot without moving it in the order (`CreateSprite`,
/// `:502-508`), so it starts its first sort behind every sprite that existed
/// and loses an exact tie to them; a sprite that goes away leaves the others'
/// relative order alone. The sprites of one frame that are new together keep
/// their input order, standing for slot order.
///
/// Not modelled: an object the port does not draw (outside the screen margin)
/// keeps its place in upstream's order as an invisible sprite, here it rejoins
/// as a new sprite; and a slot freed and reused before an intervening sort
/// would hand the new sprite its predecessor's place, but the port has no slot
/// to name.
#[derive(Debug, Default, Clone)]
pub(in crate::overworld) struct SpriteOrder {
    previous: Vec<SpriteId>,
}

impl SpriteOrder {
    /// Orders `sprites` as upstream emits OAM, ascending by parent OBJ
    /// priority, then subpriority, then lower on-screen signed `y`
    /// (`SortSprites`, `sprite.c:413-419`); sprites tied in all three keep the
    /// order they had in the previous call. Each sprite's OBJs stay together
    /// and keep their wrapped `y`.
    pub(in crate::overworld) fn order(&mut self, sprites: &[DepthSprite]) -> Vec<SheetSprite> {
        let mut placed = vec![false; sprites.len()];
        let mut sequence: Vec<&DepthSprite> = Vec::with_capacity(sprites.len());
        for id in &self.previous {
            let found = sprites
                .iter()
                .enumerate()
                .find(|&(index, sprite)| !placed[index] && sprite.id == Some(*id));
            if let Some((index, sprite)) = found {
                placed[index] = true;
                sequence.push(sprite);
            }
        }
        sequence.extend(
            sprites
                .iter()
                .enumerate()
                .filter(|&(index, _)| !placed[index])
                .map(|(_, sprite)| sprite),
        );
        sequence.sort_by_key(|sprite| {
            (
                sprite.parent_priority,
                sprite.subpriority,
                std::cmp::Reverse(signed_screen_y(sprite.parent_y)),
            )
        });
        self.previous = sequence.iter().filter_map(|sprite| sprite.id).collect();
        sequence
            .into_iter()
            .flat_map(|sprite| sprite.entries.iter().copied())
            .collect()
    }
}

/// [`SpriteOrder::order`] with no earlier frame: ties keep input order.
#[cfg(test)]
pub(in crate::overworld) fn order_sprites(sprites: &[DepthSprite]) -> Vec<SheetSprite> {
    SpriteOrder::default().order(sprites)
}

/// [`order_sprites`] for 16x32 OBJs given as `(entry, elevation)`.
#[cfg(test)]
pub(super) fn order_by_depth(entries: &[(SheetSprite, u8)]) -> Vec<SheetSprite> {
    let sprites: Vec<DepthSprite> = entries
        .iter()
        .map(|&(entry, elevation)| DepthSprite::single(entry, elevation))
        .collect();
    order_sprites(&sprites)
}

/// Builds OAM entries for visible events with resolved sprite bindings.
#[cfg(test)]
#[must_use]
pub(super) fn oam_entries(
    objects: &ObjectEventCollection,
    bindings: &HashMap<&'static str, SpriteBinding>,
    player: &PlayerState,
    event_data: &EventData,
) -> Vec<SheetSprite> {
    let elevations: Vec<u8> = objects
        .iter()
        .map(|live| live.state().elevation())
        .collect();
    elevated_oam_entries(objects, &elevations, bindings, player, event_data)
        .into_iter()
        .flat_map(|sprite| sprite.entries)
        .collect()
}

/// `sOamTable_48x48` (`object_event_subsprites.h:281-386`): per 8-pixel row,
/// a 32x8 OBJ then a 16x8 OBJ whose tiles follow it in the row-major frame,
/// each at priority 2 whatever the elevation.
const TRUCK_PIECE_PRIORITY: u8 = 2;

pub(super) fn truck_entries(binding: SpriteBinding, (left, top): (i32, i32)) -> Vec<SheetSprite> {
    const ROWS: i32 = 6;
    const ROW_TILES: u16 = 6;
    let piece = |x: i32, y: i32, tile: u16, size: u8| {
        SheetSprite::new(
            OamEntry::new(
                wrap_oam_x(x),
                wrap_oam_y(y),
                tile,
                binding.palette_bank,
                BitDepth::Bpp4,
                false,
                false,
                rendering::ObjShape::Horizontal,
                size,
                TRUCK_PIECE_PRIORITY,
                true,
            ),
            tile,
        )
    };
    (0..ROWS)
        .flat_map(|row| {
            let y = top + row * 8;
            let tile = binding.base_tile + u16::try_from(row).unwrap_or(0) * ROW_TILES;
            [piece(left, y, tile, 1), piece(left + 32, y, tile + 4, 0)]
        })
        .collect()
}

/// The OAM shape and size index of a single-OBJ frame of `size` pixels.
const fn single_obj_shape(width: u16, height: u16) -> (rendering::ObjShape, u8) {
    match (width, height) {
        (16, 16) => (rendering::ObjShape::Square, 1),
        (32, 32) => (rendering::ObjShape::Square, 2),
        _ => (avatar::PLAYER_OBJ_SHAPE, avatar::PLAYER_OBJ_SIZE),
    }
}

/// [`oam_entries`] with each object's parent depth keys. `elevations` holds
/// each object's effective elevation, aligned with `objects`' iteration order:
/// it selects the OBJ priority and the subpriority base.
///
/// Position and facing come from each entry's live state; the template keeps
/// the graphics id. Only active entries draw: the hide flag was applied at admission, and a flag
/// set afterwards leaves the sprite until a script retires the entry. The standing frame follows the live facing
/// (`GetFaceDirectionAnimNum`, `event_object_movement.c`), and the spawn window
/// is evaluated at the live tile.
#[must_use]
pub(in crate::overworld) fn elevated_oam_entries(
    objects: &ObjectEventCollection,
    elevations: &[u8],
    bindings: &HashMap<&'static str, SpriteBinding>,
    player: &PlayerState,
    _event_data: &EventData,
) -> Vec<DepthSprite> {
    let player_pos = player.position();
    let camera_lag = super::super::viewport::camera_lag_px(player);
    objects
        .iter()
        .enumerate()
        .filter(|(_, live)| {
            live.is_active() && tile_is_in_view(live.state().position(), player_pos)
        })
        .filter_map(|(index, live)| {
            let state = live.state();
            let binding = *bindings.get(binding_key(live.template()))?;
            let elevation = elevations.get(index).copied().unwrap_or(state.elevation());
            // A normal-speed step draws from its own action: the position is the committed
            // destination plus the pixels still to cross, and the cell is the `Go*`
            // animation's command for the elapsed frames (`event_object_movement.c:5101-5124`).
            let step = state.step();
            let (cell, h_flip) = match (step, binding.walk) {
                (Some(step), Some(walk)) => walk.cell_for(step.direction(), step.go_command()),
                _ => binding.facing.cell_for(state.facing()),
            };
            let tile_index = binding.frame_tile(cell);
            let (base_x, base_y) = object_origin(
                state.position(),
                player_pos,
                camera_lag,
                (binding.width, binding.height),
            );
            let (to_go_x, to_go_y) = step.map_or((0, 0), |step| step.pixel_offset());
            let origin = (base_x + to_go_x, base_y + to_go_y);
            let parent_priority = avatar::priority_for_elevation(elevation);
            let entries = if binding.width == 48 {
                truck_entries(binding, origin)
            } else {
                let (shape, size) = single_obj_shape(binding.width, binding.height);
                vec![SheetSprite::new(
                    OamEntry::new(
                        wrap_oam_x(origin.0),
                        wrap_oam_y(origin.1),
                        tile_index,
                        binding.palette_bank,
                        BitDepth::Bpp4,
                        h_flip,
                        false,
                        shape,
                        size,
                        parent_priority,
                        true,
                    ),
                    tile_index,
                )]
            };
            Some(DepthSprite {
                entries,
                parent_priority,
                parent_y: wrap_oam_y(origin.1),
                subpriority: subpriority_from_bottom(
                    origin.1 + i32::from(binding.height),
                    elevation,
                    OBJECT_EVENT_SUBPRIORITY,
                ),
                width: binding.width,
                height: binding.height,
                id: Some(SpriteId::Object(live.id())),
            })
        })
        .collect()
}
