//! Combined overworld sprite resources and per-frame OAM entries.
//!
//! [`rendering::SpriteLayer`] accepts one tileset and palette. Player walking
//! frames occupy the first tile block; each distinct object graphic's frames
//! follow ([`npc::resolve_bindings`]), then the player's running frames, then
//! the tall-grass effect's cells, with palette banks assigned by
//! [`npc::build_combined_palette`]. This combined sheet is the scene's
//! ROM-side image store; composing stages only the drawn frames into OBJ VRAM
//! (`super::obj_vram`), so its size is not bound by the ten-bit OBJ tile field.

use std::cell::RefCell;
use std::collections::HashMap;

use assets::pack::AssetPack;
use assets::{LayoutGrid, ObjectEvent};
use engine::event_data::EventData;
use engine::overworld::object_event::{ObjectEventCollection, ObjectEventState};
use engine::overworld::{ConnectedMapData, MapRuntime, PlayerState};
use rendering::{BitDepth, Palette, Tileset};

use super::avatar::{self, PlayerCharacter};
use super::grass::{self, DepthObject, TallGrassEffects};
use super::npc::{self, SpriteBinding};
use super::obj_vram::SheetSprite;
use super::OverworldSceneError;

#[derive(Debug)]
pub(super) struct SceneSprites {
    tiles: Tileset,
    palette: Palette,
    /// First tile of the player's running sheet, packed after every NPC sheet
    /// so NPC blocks keep their offsets from the walking block.
    run_base_tile: u16,
    /// First tile of the tall-grass effect's cells, packed after the running
    /// sheet; `None` when the pack carries no field-effect sheet.
    grass_base_tile: Option<u16>,
    /// Template-seeded state for callers that own no live collection.
    seed_objects: ObjectEventCollection,
    /// The layout's cell elevations, which settle the template-seeded objects'
    /// elevations ([`Self::seed_object_elevations`]). The live passes read the
    /// terrain and the connected maps instead
    /// ([`update_object_elevations`]).
    cell_elevations: CellElevations,
    bindings: HashMap<&'static str, SpriteBinding>,
    /// The previous frame's draw order, which an exact depth tie keeps
    /// (`sSpriteOrder`, `sprite.c:372-440`). Composing is `&self`, so the
    /// history is interior state; composing the same frame again changes nothing.
    sprite_order: RefCell<npc::SpriteOrder>,
}

use engine::overworld::collision::ELEVATION_TRANSITION;

/// Each cell's elevation, row-major, copied from the layout grid so the
/// sprites need not borrow it.
#[derive(Debug)]
struct CellElevations {
    width: u16,
    height: u16,
    elevations: Vec<u8>,
}

impl CellElevations {
    fn from_grid(grid: &LayoutGrid<'_>) -> Self {
        let (width, height) = (grid.width(), grid.height());
        let elevations = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| {
                grid.cell_at(x, y)
                    .map_or(ELEVATION_TRANSITION, |c| c.elevation)
            })
            .collect();
        Self {
            width,
            height,
            elevations,
        }
    }

    /// The elevation of the cell at `tile`; `None` off the grid.
    fn at(&self, tile: (i32, i32)) -> Option<u8> {
        u16::try_from(tile.0)
            .ok()
            .zip(u16::try_from(tile.1).ok())
            .filter(|&(x, y)| x < self.width && y < self.height)
            .and_then(|(x, y)| {
                self.elevations
                    .get(usize::from(y) * usize::from(self.width) + usize::from(x))
            })
            .copied()
    }

    /// [`settle`] against the layout grid alone.
    fn update(&self, state: &mut ObjectEventState) {
        settle(state, |tile| self.at(tile));
    }

    /// Updates every object's elevations from the cells they stand on.
    fn update_all(&self, objects: &mut ObjectEventCollection) {
        for live in objects.iter_mut() {
            self.update(live.state_mut());
        }
    }
}

/// `ObjectEventUpdateElevation` (`event_object_movement.c:7759-7771`) for one
/// object: its stored elevations take its current and previous cells', which
/// `elevation_at` reads. An object whose current cell it cannot read keeps what
/// it has, and an unreadable previous cell reads as a transition.
fn settle(state: &mut ObjectEventState, elevation_at: impl Fn((i32, i32)) -> Option<u8>) {
    if let Some(current) = elevation_at(state.position()) {
        let previous = elevation_at(state.previous_position()).unwrap_or(ELEVATION_TRANSITION);
        state.update_elevation(current, previous);
    }
}

/// The elevation of `tile` as the scheduler's own reads see it: the map's cell,
/// or a connected map's across the backup layout's band
/// ([`MapRuntime::metatile_cell_in_band`], `fieldmap.c:121-314`).
fn band_elevation(
    terrain: &MapRuntime<'_>,
    maps: &dyn ConnectedMapData,
    tile: (i32, i32),
) -> Option<u8> {
    terrain
        .metatile_cell_in_band(tile.0, tile.1, maps)
        .map(|cell| cell.elevation)
}

/// Settles every live object's elevations on the cells it stands on
/// (`ObjectEventUpdateElevation`). Rendering only reads the result, so a
/// caller runs this after creating or moving objects and before composing.
/// A cell in the backup layout's band resolves through `maps`, as the
/// scheduler's own reads do, so an object a connection crossing carried
/// over adopts its neighbour's cell elevation.
pub(super) fn update_object_elevations(
    objects: &mut ObjectEventCollection,
    terrain: &MapRuntime<'_>,
    maps: &dyn ConnectedMapData,
) {
    for live in objects.iter_mut() {
        settle(live.state_mut(), |tile| band_elevation(terrain, maps, tile));
    }
}

/// Settles one object's elevations on the cells it stands on, for a caller that
/// runs a finish-step update between frames ([`update_object_elevations`]).
pub(super) fn update_object_elevation(
    state: &mut ObjectEventState,
    terrain: &MapRuntime<'_>,
    maps: &dyn ConnectedMapData,
) {
    settle(state, |tile| band_elevation(terrain, maps, tile));
}

impl SceneSprites {
    pub(super) fn from_pack(
        pack: &AssetPack,
        player: PlayerCharacter,
        events: &assets::MapEvents,
        carried: &[&'static ObjectEvent],
        grid: &LayoutGrid<'_>,
        event_data: &EventData,
    ) -> Result<Self, OverworldSceneError> {
        let sprite_image = pack.sprite(player.sprite_path())?;
        let palette_ref = pack.sprite_palette(player.palette_name())?;
        let mut bytes = avatar::pack_people_sheet_frames("sprite/*/walking", sprite_image)?;
        let bindings = npc::resolve_bindings(
            pack,
            player,
            events.object_events.iter().chain(carried.iter().copied()),
            &mut bytes,
            event_data,
        )?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scene contains only a small number of NPC sheets"
        )]
        let run_base_tile = (bytes.len() / BitDepth::Bpp4.tile_byte_len()) as u16;
        bytes.extend(avatar::pack_people_sheet_frames(
            "sprite/*/running",
            pack.sprite(player.run_sprite_path())?,
        )?);
        let grass = grass::load_resources(pack)?;
        let cell_elevations = CellElevations::from_grid(grid);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scene contains only a small number of sprite sheets"
        )]
        let grass_base_tile = grass
            .as_ref()
            .map(|_| (bytes.len() / BitDepth::Bpp4.tile_byte_len()) as u16);
        if let Some(grass) = &grass {
            bytes.extend_from_slice(&grass.tile_bytes);
        }
        Ok(Self {
            tiles: Tileset::decode(BitDepth::Bpp4, &bytes)?,
            run_base_tile,
            grass_base_tile,
            palette: npc::build_combined_palette(
                pack,
                player,
                palette_ref,
                &bindings,
                grass.as_ref().map(|grass| grass.palette),
            )?,
            seed_objects: {
                let mut seeds = ObjectEventCollection::from_templates(events.object_events);
                cell_elevations.update_all(&mut seeds);
                seeds
            },
            cell_elevations,
            bindings,
            sprite_order: RefCell::default(),
        })
    }

    #[cfg(test)]
    pub(super) const fn grass_base_tile(&self) -> Option<u16> {
        self.grass_base_tile
    }

    /// Forgets the draw-order history, as `ResetSpriteData` resets `sSpriteOrder`
    /// to the identity (`sprite.c:848-858`).
    pub(super) fn reset_sprite_order(&self) {
        self.sprite_order.take();
    }

    /// Takes over `departed`'s draw-order history after a seamless connection
    /// crossing, which keeps every sprite and so `sSpriteOrder`
    /// (`LoadMapFromCameraTransition`, `overworld.c:784-825`).
    pub(super) fn carry_sprite_order_from(&self, departed: &Self) {
        self.sprite_order
            .replace(departed.sprite_order.borrow().clone());
    }

    /// Whether the pack supplied the tall-grass effect's sheet and palette.
    pub(super) const fn draws_tall_grass(&self) -> bool {
        self.grass_base_tile.is_some()
    }

    /// Settles the template-seeded objects' elevations on the layout's own cells, for a
    /// collection no connection crossing has carried anything into.
    pub(super) fn seed_object_elevations(&self, objects: &mut ObjectEventCollection) {
        self.cell_elevations.update_all(objects);
    }

    /// [`Self::live_entries`] over the template-seeded state, admitted as map load would admit
    /// it for `player` under `event_data`.
    #[must_use]
    pub(super) fn entries(
        &self,
        player: &PlayerState,
        event_data: &EventData,
        grass: &TallGrassEffects,
    ) -> Vec<SheetSprite> {
        let mut objects = self.seed_objects.clone();
        let _ = objects.admit_on_map_load(player.position(), event_data);
        self.live_entries(&objects, player, event_data, grass, (0, 0))
    }

    /// Lists the player first, then NPCs in `objects` order, then the tall-grass
    /// effects (each effect's overlap scan runs in object-slot order instead,
    /// [`grass_depth_objects`]), and orders by OBJ priority and y-derived subpriority
    /// ([`npc::SpriteOrder`]); a tie in every sort key keeps the order of the
    /// previous call, and sprites new together tie in this listing order.
    /// `objects` supplies tile, facing, and the retained elevation that sets
    /// each sprite's priority, settled by
    /// [`Self::update_object_elevations`]; the scene's templates keep the graphics
    /// bindings. Each effect carries its own subpriority, set against the
    /// object sprites it overlaps. `player_offset` displaces the player's
    /// OBJ alone, as the sprite's `x2`/`y2` do.
    #[must_use]
    pub(super) fn live_entries(
        &self,
        objects: &ObjectEventCollection,
        player: &PlayerState,
        event_data: &EventData,
        grass: &TallGrassEffects,
        player_offset: (i8, i8),
    ) -> Vec<SheetSprite> {
        let elevations: Vec<u8> = objects
            .iter()
            .map(|live| live.state().previous_elevation())
            .collect();
        let mut sprites =
            vec![
                avatar::player_depth_sprite(player, self.run_base_tile, player_offset)
                    .with_id(npc::SpriteId::Player),
            ];
        sprites.extend(npc::elevated_oam_entries(
            objects,
            &elevations,
            &self.bindings,
            player,
            event_data,
        ));
        if let Some(first_tile) = self.grass_base_tile {
            let depth_objects = grass_depth_objects(&sprites, objects);
            sprites.extend(
                grass
                    .oam_entries(player, first_tile, &depth_objects)
                    .into_iter()
                    .map(|(entry, subpriority, id)| {
                        npc::DepthSprite::with_subpriority(entry, subpriority).with_id(id)
                    }),
            );
        }
        self.sprite_order.borrow_mut().order(&sprites)
    }

    pub(super) const fn tiles(&self) -> &Tileset {
        &self.tiles
    }

    pub(super) const fn palette(&self) -> &Palette {
        &self.palette
    }

    #[cfg(test)]
    pub(super) const fn bindings(&self) -> &HashMap<&'static str, SpriteBinding> {
        &self.bindings
    }
}

/// The objects an effect's depth is compared against, in the order upstream's scan reaches them
/// (`UpdateGrassFieldEffectSubpriority`, `field_effect_helpers.c:1667-1688`): `gObjectEvents` slot
/// order, the player's avatar at slot zero, whatever order the sprites are listed in. A slot is
/// the lowest one free at admission, so it follows neither declaration order nor draw order once
/// an object is admitted late, reuses a freed slot, or is carried across a connection
/// ([`engine::overworld::object_event::LiveObjectEvent::object_slot`]). `sprites` holds the
/// player's and the objects' sprites by [`npc::SpriteId`]; one naming no admitted object is not
/// scanned.
fn grass_depth_objects(
    sprites: &[npc::DepthSprite],
    objects: &ObjectEventCollection,
) -> Vec<DepthObject> {
    let mut by_slot: Vec<(usize, &npc::DepthSprite)> = sprites
        .iter()
        .filter_map(|sprite| {
            let slot = match sprite.id()? {
                npc::SpriteId::Player => 0,
                npc::SpriteId::Object(id) => objects.by_id(id)?.object_slot()?,
                npc::SpriteId::Effect(_) => return None,
            };
            Some((slot, sprite))
        })
        .collect();
    // Admitted objects hold distinct slots, and the player alone holds zero.
    by_slot.sort_unstable_by_key(|&(slot, _)| slot);
    by_slot
        .into_iter()
        .map(|(_, sprite)| DepthObject {
            left: i32::from(sprite.left()),
            top: signed_screen_y(sprite.top()),
            width: i32::from(sprite.width()),
            height: i32::from(sprite.height()),
            subpriority: sprite.parent_subpriority(),
        })
        .collect()
}

/// An OAM `y` as a screen row, reading the wrapped rows just above the screen
/// as negative.
fn signed_screen_y(y: u8) -> i32 {
    const SCREEN_BOTTOM: i32 = 192;
    let y = i32::from(y);
    if y > SCREEN_BOTTOM {
        y - 256
    } else {
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::{MapLayout, MetatileCell};

    fn grid_with_elevation_row(elevations: [u8; 3]) -> (MapLayout, Vec<u8>) {
        let layout = MapLayout {
            id: assets::LayoutId("MAP_TEST"),
            name: "MapTest",
            width: 3,
            height: 1,
            primary_tileset: "gTileset_General",
            secondary_tileset: "gTileset_General",
        };
        let bytes = elevations
            .into_iter()
            .flat_map(|elevation| {
                MetatileCell {
                    metatile_id: 0,
                    collision: 0,
                    elevation,
                }
                .pack()
                .to_le_bytes()
            })
            .collect();
        (layout, bytes)
    }

    fn npc_state(x: i16, elevation: u8) -> ObjectEventState {
        ObjectEventState::from_template(&assets::ObjectEvent {
            local_id: 1,
            graphics_id: "OBJ_EVENT_GFX_MOM",
            x,
            y: 0,
            elevation,
            movement_type: assets::MovementType::FaceRight,
            movement_range_x: 0,
            movement_range_y: 0,
            trainer_type: assets::TrainerType::None,
            trainer_sight_or_berry_tree_id: "0",
            script: None,
            flag: "0",
        })
    }

    fn settle(cells: &CellElevations, state: &mut ObjectEventState) -> (u8, u8) {
        cells.update(state);
        (state.elevation(), state.previous_elevation())
    }

    /// `ObjectEventUpdateElevation`: a cell's elevation replaces the
    /// template's, except the transition (0) and multi-level (15) cells.
    #[test]
    fn a_spawned_object_takes_its_cells_elevation_unless_transition_or_multi_level() {
        let (layout, bytes) = grid_with_elevation_row([3, ELEVATION_TRANSITION, 15]);
        let cells = CellElevations::from_grid(&layout.grid(&bytes).unwrap());
        assert_eq!(settle(&cells, &mut npc_state(0, 4)), (3, 3));
        assert_eq!(settle(&cells, &mut npc_state(1, 3)), (0, 3));
        assert_eq!(settle(&cells, &mut npc_state(1, 4)), (0, 4));
        assert_eq!(settle(&cells, &mut npc_state(2, 4)), (4, 4));
        assert_eq!(settle(&cells, &mut npc_state(9, 4)), (4, 4), "off the grid");
        assert_eq!(
            settle(&cells, &mut npc_state(-1, 4)),
            (4, 4),
            "left of the grid"
        );
    }

    /// `ObjectEventUpdateElevation` keeps `previousElevation` from the last
    /// ordinary cell when the object steps onto a transition cell.
    #[test]
    fn walking_onto_a_transition_keeps_the_settled_elevation() {
        let (layout, bytes) = grid_with_elevation_row([4, ELEVATION_TRANSITION, 4]);
        let cells = CellElevations::from_grid(&layout.grid(&bytes).unwrap());
        let mut state = npc_state(0, 3);
        assert_eq!(settle(&cells, &mut state), (4, 4));
        state.walk(engine::overworld::Direction::East);
        assert_eq!(settle(&cells, &mut state), (0, 4));
    }

    /// `ObjectEventUpdateElevation` returns early when the previous cell is
    /// multi-level, leaving the elevation unchanged.
    #[test]
    fn leaving_a_multi_level_cell_keeps_the_elevation() {
        let (layout, bytes) = grid_with_elevation_row([4, 15, 6]);
        let cells = CellElevations::from_grid(&layout.grid(&bytes).unwrap());
        let mut state = npc_state(1, 4);
        assert_eq!(settle(&cells, &mut state), (4, 4));
        state.walk(engine::overworld::Direction::East);
        assert_eq!(settle(&cells, &mut state), (4, 4));
    }
}
