//! Loads and composes the visible overworld around the player.
//!
//! An [`OverworldScene`] owns the current layout, visible map connections,
//! tilesets, and sprites. Each frame is composed from that data plus the current
//! [`PlayerState`] and [`EventData`].
//!
//! # Camera
//!
//! The player sprite stays at a fixed screen position while the background
//! scroll follows the player's tile and in-progress step. The camera is not
//! clamped at map edges. It shows connected layouts where available, then the
//! current layout's repeating border outside the resolved map area.
//!
//! Upstream rests the player's metatile on screen rows 72..=87 and the 16-by-32
//! player sprite at row 56: the camera anchor sits `MAP_OFFSET` (7) metatiles
//! above the player in `pokeemerald/src/fieldmap.c`, and
//! `FieldUpdateBgTilemapScroll` in `pokeemerald/src/field_camera.c` writes
//! `BGnVOFS = sVerticalCameraPan + yPixelOffset + 8` with a resting pan of 32.
//! This module reproduces that framing with `PLAYER_VIEW_ROW`'s crop, two rows
//! short of `MAP_OFFSET` to absorb the 32-pixel pan, plus `RESTING_SCROLL_Y`
//! for the remaining 8.
//!
//! # Background layers
//!
//! Each 16-by-16-pixel metatile contains two layers of four 8-by-8-pixel tiles.
//! Its [`assets::MetatileLayerType`] assigns those layers, or transparency, to
//! the three composed backgrounds according to `DrawMetatile` in
//! `pokeemerald/src/field_camera.c`:
//!
//! | Layer | Background | Priority relative to a priority-2 player sprite |
//! |---|---|---|
//! | Top | BG1, priority 1 | In front |
//! | Middle | BG2, priority 2 | Behind on equal priority |
//! | Bottom | BG3, priority 3 | Behind |
//!
//! The player sprite carries priority 2 on an ordinary floor tile and 1 or 0
//! on a raised elevation. A sprite wins a tie with a background, so a raised
//! player draws in front of the top layer as well.
//!
//! BG0 effects are not composed.
//!
//! # Field effects
//!
//! The scene owns the tall-grass effects of the player and the object events
//! ([`grass`]): the phase starts them as either steps onto or is placed on tall
//! grass, and advances them
//! once a frame ([`OverworldScene::advance_tall_grass`]); composing only draws
//! them, as OBJs beside the player and the object events.
//!
//! # Border fallback
//!
//! Cells outside the current layout and its visible connections repeat the
//! layout's 2-by-2 border. The coordinate offset and fallback order reproduce
//! `GetBorderBlockAt` and `MapGridGetMetatileIdAt` in
//! `pokeemerald/src/fieldmap.c`. The camera therefore keeps moving at an edge
//! without exposing undefined map content.

use assets::{
    AssetError, AssetPack, BorderGrid, ImageRef, LayoutId, MapEventsTable, MapLayout,
    MetatileAttributeTable, PaletteRef,
};
use rendering::{
    compose_frame_with_effects, BgLayer, BgSlot, Bgr555, BitDepth, FrameEffects, Framebuffer,
    Palette, PaletteStage, RenderError, SpriteLayer, Tileset,
};

/// Selects the player avatar assets used to build an overworld scene.
pub use avatar::PlayerCharacter;
pub(crate) use dialog::{DialogOutcome, NpcDialog};
pub use door::DoorRequest;
/// Holds the event flags and variables that decide which map objects are
/// visible and which sprite a variable-graphics object uses.
pub use engine::event_data::EventData;
/// Describes the direction a player faces or moves.
pub use engine::overworld::Direction;
/// Holds the player position and movement state used to compose a frame.
pub use engine::overworld::PlayerState;
/// Frames a normal on-foot step takes to cross one tile.
pub use engine::overworld::WALK_FRAMES_PER_TILE;

mod avatar;
pub(crate) mod dialog;
mod door;
mod grass;
mod metatile_patch;
mod npc;
pub(crate) mod npc_scripts;
mod obj_vram;
pub(crate) use obj_vram::SheetSprite;
pub(crate) mod oldale_town_npc_reposition;
mod sprites;
mod tileset_anims;
mod viewport;

#[cfg(test)]
mod depth_tie_order_tests;
#[cfg(test)]
mod retained_elevation_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
pub(crate) mod tests;

const METATILE_PX: i32 = 16;

/// Visible framebuffer dimensions measured in whole metatiles.
const VIEW_COLS: i32 = 240 / METATILE_PX;
const VIEW_ROWS: i32 = 160 / METATILE_PX;

/// Screen location of the player's map tile within the composed tilemap,
/// measured in metatiles and before [`RESTING_SCROLL_Y`].
const PLAYER_VIEW_COL: i32 = VIEW_COLS / 2;
const PLAYER_VIEW_ROW: i32 = VIEW_ROWS / 2;

/// Tilemap padding that keeps sub-metatile scrolling inside the composed area.
const PAD: i32 = 1;

/// Baseline vertical background scroll, present in every composed frame, that
/// completes upstream's resting framing.
const RESTING_SCROLL_Y: i32 = METATILE_PX / 2;

/// Extra southward metatile row composed so [`RESTING_SCROLL_Y`] samples map
/// content instead of wrapping.
const RESTING_SCROLL_ROW: i32 = 1;

/// The screen rectangle the player's avatar covers in a composed frame,
/// measured in framebuffer pixels.
///
/// Plain data rather than a behaviour-owning type `(oop-boundaries)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvatarScreenBox {
    /// Leftmost screen pixel column the avatar covers.
    pub left: usize,
    /// Topmost screen pixel row the avatar covers.
    pub top: usize,
    /// The avatar's width in pixels.
    pub width: usize,
    /// The avatar's height in pixels.
    pub height: usize,
}

/// Where the player's avatar lands on screen, the same whether the player
/// stands or walks.
pub const PLAYER_AVATAR_SCREEN_BOX: AvatarScreenBox = AvatarScreenBox {
    left: avatar::PLAYER_OBJ_X as usize,
    top: avatar::PLAYER_OBJ_Y as usize,
    width: avatar::FRAME_W,
    height: avatar::FRAME_H,
};

/// Layout used by the default-room loaders.
const DEFAULT_ROOM_LAYOUT_ID: &str = "LAYOUT_LITTLEROOT_TOWN_BRENDANS_HOUSE_2F";

/// Map whose events accompany [`DEFAULT_ROOM_LAYOUT_ID`].
const DEFAULT_ROOM_MAP_ID: assets::MapId = assets::MapId("MAP_LITTLEROOT_TOWN_BRENDANS_HOUSE_2F");

/// An error while loading or building an [`OverworldScene`]. Composing a frame
/// from a built scene is infallible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverworldSceneError {
    /// The asset pack could not be opened, read, or validated, or a
    /// required entry was missing or had the wrong kind.
    Pack(assets::PackError),
    /// A typed asset lookup failed, or a decoded payload such as a layout
    /// grid or border did not validate.
    Asset(AssetError),
    /// Rendering rejected decoded asset data.
    Render(RenderError),
    /// An image payload length differs from its declared pixel area.
    ImagePixelCountMismatch {
        /// A diagnostic label for the image's role, not its pack entry id.
        label: &'static str,
        /// The declared width in pixels.
        width: u32,
        /// The declared height in pixels.
        height: u32,
        /// The number of pixels in the payload.
        actual: usize,
    },
    /// An image cannot be divided into whole 8-by-8-pixel tiles.
    ImageNotTileAligned {
        /// A diagnostic label for the image's role, not its pack entry id.
        label: &'static str,
        /// The width in pixels.
        width: u32,
        /// The height in pixels.
        height: u32,
    },
    /// A source palette index exceeds the 4bpp destination maximum of 15.
    ///
    /// See [`ImageRef`] for the source image contract.
    ImagePaletteIndexOutOfRange {
        /// A diagnostic label for the image's role, not its pack entry id.
        label: &'static str,
        /// The rejected palette index.
        index: u8,
    },
    /// A people sprite sheet, for the player or an NPC, has dimensions the
    /// frame layout cannot use.
    SpriteSheetWrongDimensions {
        /// A diagnostic label for the sheet, not its pack entry id.
        id: &'static str,
        /// The required `(width, height)` in pixels.
        expected: (u32, u32),
        /// The supplied `(width, height)` in pixels.
        actual: (u32, u32),
    },
    /// A map layout names a tileset that the scene loader does not support.
    UnknownTileset(&'static str),
    /// The header a scene was given names a different layout than the layout
    /// it was given, so the grid would answer for one room under another's
    /// connections.
    LayoutNotOfHeader {
        /// The map the header describes.
        map: assets::MapId,
        /// The layout the header names.
        header_layout: LayoutId,
        /// The layout the scene was given.
        layout: LayoutId,
    },
    /// The events a scene was given belong to a different map than the one
    /// its header describes, so another room's NPCs, warps, and triggers
    /// would stand in this one.
    EventsNotOfHeader {
        /// The map the header describes.
        map: assets::MapId,
        /// The map that owns `map`'s events
        /// ([`MapEventsTable::resolve`]).
        owner: assets::MapId,
        /// The map that owns the events the scene was given.
        events: assets::MapId,
    },
    /// A door-animation sheet holds fewer packed tile bytes than the open and
    /// close frames read.
    DoorSheetTooShort {
        /// The packed tile bytes the sheet provides.
        sheet_bytes: usize,
        /// The packed tile bytes the door's frames need.
        needed_bytes: usize,
    },
    /// A packed tileset-animation frame has the wrong byte length.
    AnimFrameSizeMismatch {
        /// The animation region name.
        anim_name: &'static str,
        /// The required frame length in 8-by-8-pixel tiles.
        expected_tiles: u16,
        /// The supplied frame length in bytes.
        frame_bytes: usize,
    },
}

impl std::fmt::Display for OverworldSceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pack(err) => write!(f, "overworld scene: {err}"),
            Self::Asset(err) => write!(f, "overworld scene: {err}"),
            Self::Render(err) => write!(f, "overworld scene: {err}"),
            Self::ImagePixelCountMismatch {
                label,
                width,
                height,
                actual,
            } => write!(
                f,
                "overworld scene: image `{label}` declares {width}x{height} pixels but its \
                 payload contains {actual}"
            ),
            Self::ImageNotTileAligned {
                label,
                width,
                height,
            } => write!(
                f,
                "overworld scene: image `{label}` ({width}x{height}) is not a whole number of \
                 8x8 tiles"
            ),
            Self::ImagePaletteIndexOutOfRange { label, index } => write!(
                f,
                "overworld scene: image `{label}` has palette index {index}, expected 0..=15 \
                 for 4bpp"
            ),
            Self::SpriteSheetWrongDimensions {
                id,
                expected: (ew, eh),
                actual: (aw, ah),
            } => write!(
                f,
                "overworld scene: sprite sheet `{id}` is {aw}x{ah}, expected {ew}x{eh}"
            ),
            Self::UnknownTileset(symbol) => write!(
                f,
                "overworld scene: tileset `{symbol}` is not one of the tilesets `cargo xtask \
                 extract` bundles"
            ),
            Self::LayoutNotOfHeader {
                map,
                header_layout,
                layout,
            } => write!(
                f,
                "overworld scene: map `{}` names layout `{}` but was given layout `{}`",
                map.0, header_layout.0, layout.0
            ),
            Self::EventsNotOfHeader { map, owner, events } => write!(
                f,
                "overworld scene: map `{}` takes its events from `{}` but was given the \
                 events of `{}`",
                map.0, owner.0, events.0
            ),
            Self::DoorSheetTooShort {
                sheet_bytes,
                needed_bytes,
            } => write!(
                f,
                "overworld scene: a door animation sheet packs to {sheet_bytes} tile bytes, \
                 but its frames read {needed_bytes}"
            ),
            Self::AnimFrameSizeMismatch {
                anim_name,
                expected_tiles,
                frame_bytes,
            } => write!(
                f,
                "overworld scene: tileset animation `{anim_name}` frame is {frame_bytes} packed \
                 bytes, expected exactly {expected_tiles} 8x8 tiles"
            ),
        }
    }
}

impl std::error::Error for OverworldSceneError {}

impl From<assets::PackError> for OverworldSceneError {
    fn from(err: assets::PackError) -> Self {
        Self::Pack(err)
    }
}

impl From<AssetError> for OverworldSceneError {
    fn from(err: AssetError) -> Self {
        Self::Asset(err)
    }
}

impl From<RenderError> for OverworldSceneError {
    fn from(err: RenderError) -> Self {
        Self::Render(err)
    }
}

impl OverworldSceneError {
    /// Returns `true` only when the asset pack was not found on disk.
    #[must_use]
    pub const fn is_pack_missing(&self) -> bool {
        matches!(self, Self::Pack(assets::PackError::NotFound(_)))
    }
}

/// A camera-visible map connection, resolved by [`resolve_connections`].
///
/// Resolution omits an unbundled neighbour and returns
/// [`OverworldSceneError`] for present but malformed pack data.
#[derive(Debug)]
struct ConnectedLayout {
    /// The cardinal edge this connection is declared on.
    direction: assets::Direction,
    /// The neighbour's offset along that edge -- see
    /// [`viewport::connected_cell_at`].
    offset: i32,
    /// The neighbour's layout metadata (id, dimensions, tileset symbols).
    layout: MapLayout,
    /// The neighbour's validated `map.bin` bytes.
    grid_bytes: Vec<u8>,
}

/// Resolves `header`'s camera-visible map connections into
/// [`ConnectedLayout`]s -- see its doc comment for the omit-vs-error
/// resolution contract.
///
/// `Dive`/`Emerge` connections are excluded: upstream's
/// `InitBackupMapLayoutConnections` switch has no case for either
/// (`pokeemerald/src/fieldmap.c:137-155`), so they never produce a
/// camera-visible connection.
///
/// # Errors
///
/// See [`ConnectedLayout`]'s doc comment.
fn resolve_connections(
    pack: &AssetPack,
    header: &assets::MapHeader,
) -> Result<Vec<ConnectedLayout>, OverworldSceneError> {
    let mut resolved = Vec::new();
    for connection in header.connections {
        if !matches!(
            connection.direction,
            assets::Direction::South
                | assets::Direction::North
                | assets::Direction::West
                | assets::Direction::East
        ) {
            continue;
        }
        let Ok(target_header) = assets::MapHeaderTable::new().header(connection.target) else {
            continue;
        };
        let Ok(target_layout) = assets::LayoutTable::new().layout(target_header.layout) else {
            continue;
        };
        let target_name = layout_pack_name(target_header.layout);
        let target_bytes = match pack.layout_map(&target_name) {
            Ok(bytes) => bytes,
            Err(assets::PackError::UnknownAsset(_)) => continue,
            Err(err) => return Err(err.into()),
        };
        // Decoded only to validate against the target layout's declared
        // dimensions; the raw bytes below are what's stored.
        let _ = target_layout.grid(target_bytes)?;
        resolved.push(ConnectedLayout {
            direction: connection.direction,
            offset: connection.offset,
            layout: *target_layout,
            grid_bytes: target_bytes.to_vec(),
        });
    }
    Ok(resolved)
}

/// Loaded render resources and collision data for one overworld room.
///
/// The scene owns its pack-derived data and rebuilds borrowed grid, border,
/// and metatile-attribute views when needed. It also owns the identity of the
/// room it was loaded for -- its map, header, and the events in force for the
/// visit -- so collision, warp, and interaction queries ([`Self::runtime`])
/// answer for the same room the scene draws, and no caller restates it.
#[derive(Debug)]
pub struct OverworldScene {
    /// The map this scene was loaded for; `header.id`.
    map_id: assets::MapId,
    /// The header of `map_id`, whose `layout` is [`Self::layout`]'s id.
    header: assets::MapHeader,
    layout: MapLayout,
    grid_bytes: Vec<u8>,
    border_bytes: Vec<u8>,
    connections: Vec<ConnectedLayout>,
    primary_metatiles: Vec<u8>,
    secondary_metatiles: Vec<u8>,
    primary_attrs_bytes: Vec<u8>,
    secondary_attrs_bytes: Vec<u8>,
    /// Packed base tiles patched before decoding an animated frame.
    world_tile_bytes: Vec<u8>,
    /// Decoded cache present only when `tile_anims` is empty.
    unanimated_world_tiles: Option<Tileset>,
    world_palette: Palette,
    blank_tile_index: u16,
    tile_anims: tileset_anims::AnimatedTileset,
    sprites: sprites::SceneSprites,
    /// The player's and object events' tall-grass effects, simulated by
    /// [`Self::advance_tall_grass`] and only read by composition.
    grass: grass::TallGrassEffects,
    /// The door shown open or closing, replacing map metatiles at its
    /// position; stepped by [`Self::update_door_animation`] and only read by
    /// composition.
    door: Option<door::DoorEffect>,
    /// The events `from_pack` received, fixed for the visit. Their owner is
    /// the one [`MapEventsTable::resolve`] reports for `map_id`; their
    /// contents may differ from the generated table's, as Oldale Town's
    /// flag-chosen object placement does.
    events: assets::MapEvents,
}

impl OverworldScene {
    /// Loads the render resources for `layout` into an owned scene of the room
    /// `header` describes.
    ///
    /// `layout` must be the layout `header` names, and `events` must belong to
    /// the map [`MapEventsTable::resolve`] reports as the owner of
    /// `header`'s events. Their contents may be the owner's generated lists or
    /// a load-time replacement of them (Oldale Town's repositioned NPCs).
    /// `header` supplies the room's connections. `event_data` is the
    /// persistent flag and variable state as it stands after the destination
    /// map's transition updates, not a per-room store; with `events` it
    /// determines the sprite bindings this scene captures for the visit.
    /// `events` is also what [`Self::map_events`] answers, and what
    /// [`Self::runtime`] queries, for the rest of the visit.
    ///
    /// # Errors
    ///
    /// Returns [`OverworldSceneError::LayoutNotOfHeader`] or
    /// [`OverworldSceneError::EventsNotOfHeader`] when the inputs do not
    /// describe one room, and [`OverworldSceneError::Asset`] when `header`'s
    /// map has no events. Otherwise returns an error when a tileset symbol is
    /// unsupported, a required pack
    /// entry is missing, or the tile, animation, layout-grid, border, or
    /// sprite-sheet bytes fail to decode. Object frames are packed per scene,
    /// only the sheet cells an object event shows, into the combined sheet
    /// that composing stages drawn frames from, and each object's draw elevation
    /// comes from its cell in the layout grid. An unbundled connected map is
    /// omitted; present but malformed connection data returns an error.
    /// Metatile definitions and metatile attributes are copied unchecked, so a
    /// truncated or undecodable entry leaves the cells that use it blank
    /// rather than failing here.
    pub fn from_pack(
        pack: &AssetPack,
        header: &assets::MapHeader,
        layout: &MapLayout,
        player: PlayerCharacter,
        events: &assets::MapEvents,
        event_data: &EventData,
    ) -> Result<Self, OverworldSceneError> {
        Self::from_pack_carrying(pack, header, layout, player, events, &[], event_data)
    }

    /// [`Self::from_pack`] for a room entered over a seamless connection, whose
    /// sprite bindings also cover `carried`: the templates of the live objects
    /// the crossing keeps, whose sheets the entered map's own events need not
    /// name. Without them a carried object would stay live and solid but draw
    /// nothing.
    ///
    /// # Errors
    ///
    /// As [`Self::from_pack`]; a carried object's missing sheet fails the load
    /// like an entered event's would.
    pub(crate) fn from_pack_carrying(
        pack: &AssetPack,
        header: &assets::MapHeader,
        layout: &MapLayout,
        player: PlayerCharacter,
        events: &assets::MapEvents,
        carried: &[&'static assets::ObjectEvent],
        event_data: &EventData,
    ) -> Result<Self, OverworldSceneError> {
        if layout.id != header.layout {
            return Err(OverworldSceneError::LayoutNotOfHeader {
                map: header.id,
                header_layout: header.layout,
                layout: layout.id,
            });
        }
        let events_owner = MapEventsTable::new().resolve(header.id)?.id;
        if events.id != events_owner {
            return Err(OverworldSceneError::EventsNotOfHeader {
                map: header.id,
                owner: events_owner,
                events: events.id,
            });
        }

        let primary_tileset_name = resolve_tileset_pack_name(layout.primary_tileset)?;
        let secondary_tileset_name = resolve_tileset_pack_name(layout.secondary_tileset)?;
        let primary_tileset = pack.tileset(primary_tileset_name)?;
        let secondary_tileset = pack.tileset(secondary_tileset_name)?;

        let (world_tile_bytes, blank_tile_index) =
            viewport::combined_world_tileset(primary_tileset.tiles, secondary_tileset.tiles)?;
        let world_palette = viewport::combined_world_palette(
            &primary_tileset.palettes,
            &secondary_tileset.palettes,
        );
        let tile_anims = tileset_anims::AnimatedTileset::load(pack, primary_tileset_name)?;
        let unanimated_world_tiles = if tile_anims.is_empty() {
            Some(Tileset::decode(BitDepth::Bpp4, &world_tile_bytes)?)
        } else {
            None
        };

        let layout_name = layout_pack_name(layout.id);
        let grid_bytes = pack.layout_map(&layout_name)?.to_vec();
        let border_bytes = pack.layout_border(&layout_name)?.to_vec();
        let grid = layout.grid(&grid_bytes)?;
        let _ = BorderGrid::new(&border_bytes)?;

        let connections = resolve_connections(pack, header)?;
        let sprites =
            sprites::SceneSprites::from_pack(pack, player, events, carried, &grid, event_data)?;

        Ok(Self {
            map_id: header.id,
            header: *header,
            layout: *layout,
            grid_bytes,
            border_bytes,
            connections,
            primary_metatiles: primary_tileset.metatiles.to_vec(),
            secondary_metatiles: secondary_tileset.metatiles.to_vec(),
            primary_attrs_bytes: primary_tileset.metatile_attributes.to_vec(),
            secondary_attrs_bytes: secondary_tileset.metatile_attributes.to_vec(),
            world_tile_bytes,
            unanimated_world_tiles,
            world_palette,
            blank_tile_index,
            tile_anims,
            sprites,
            grass: grass::TallGrassEffects::new(),
            door: None,
            events: *events,
        })
    }

    /// The map this scene was loaded for.
    #[must_use]
    pub const fn map_id(&self) -> assets::MapId {
        self.map_id
    }

    /// The events collision, interaction, and rendering share during this
    /// visit.
    ///
    /// These are the events as loaded, so a transition-time object placement
    /// such as Oldale Town's holds until the next load even if the flags that
    /// chose it change.
    #[must_use]
    pub const fn map_events(&self) -> &assets::MapEvents {
        &self.events
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn binds_sprite(&self, graphics_id: &str) -> bool {
        self.sprites.bindings().contains_key(graphics_id)
    }

    /// Composes the current map view, visible objects, and tileset animation into a new
    /// [`Framebuffer`].
    ///
    /// `event_data` controls object visibility, and `tick` selects the animated tile frames.
    /// The result is deterministic for this scene, the supplied arguments, and the
    /// scene's composition history: sprites tied in every depth key keep the order
    /// of the previous composition (`sSpriteOrder`, `sprite.c:372-440`), so an
    /// intervening [`Self::compose_live`] can change which of two overlapping tied
    /// sprites is drawn on top. Composing the same frame again changes nothing.
    /// The sprite layer uses the reduced HBlank-free interval OAM budget because overworld setup enables
    /// `DISPCNT_HBLANK_INTERVAL` (`pokeemerald/src/overworld.c:2122-2123`).
    ///
    /// # Panics
    ///
    /// Panics if scene-owned map or tile bytes no longer decode. Successful construction
    /// validates those bytes, and tile animation only patches existing byte ranges.
    #[must_use]
    pub fn compose(&self, player: &PlayerState, event_data: &EventData, tick: u32) -> Framebuffer {
        self.compose_staged(player, event_data, tick, PaletteStage::default())
    }

    /// [`Self::compose`] with `palette` applied to the BG and OBJ palette
    /// colours before composition, as upstream's palette fade blends the
    /// palette RAM the hardware samples (`pokeemerald/src/palette.c:407-509`).
    /// The default stage is the identity.
    ///
    /// # Panics
    ///
    /// As [`Self::compose`].
    #[must_use]
    pub fn compose_staged(
        &self,
        player: &PlayerState,
        event_data: &EventData,
        tick: u32,
        palette: PaletteStage<'_>,
    ) -> Framebuffer {
        let player_first_oam_entries = self.sprite_entries(player, event_data);
        self.compose_with_sprite_entries(player, tick, &player_first_oam_entries, palette)
    }

    /// The depth-ordered OAM entries of the player, the visible object events,
    /// and the tall-grass effects.
    pub(crate) fn sprite_entries(
        &self,
        player: &PlayerState,
        event_data: &EventData,
    ) -> Vec<SheetSprite> {
        self.sprites.entries(player, event_data, &self.grass)
    }

    /// Settles each object's elevations on the cell it stands on
    /// (`ObjectEventUpdateElevation`, `event_object_movement.c:7759-7771`).
    /// Call it after creating `objects` and after they move, before
    /// [`Self::compose_live`], which only reads the settled elevations.
    ///
    /// A cell past this map's edge resolves through `maps`, the connected
    /// maps' rows the backup layout keeps there ([`engine::overworld::MapRuntime::metatile_cell_in_band`]),
    /// so an object a connection crossing carried over takes its cell's
    /// elevation as the scheduler's own update does.
    pub fn update_object_elevations(
        &self,
        objects: &mut engine::overworld::object_event::ObjectEventCollection,
        maps: &dyn engine::overworld::ConnectedMapData,
    ) {
        sprites::update_object_elevations(objects, &self.runtime(), maps);
    }

    /// Settles the elevations of `objects` freshly seeded from this map's templates, which
    /// stand on its own cells: no connection crossing has carried anything into a new
    /// collection, so no neighbour's cell is read.
    pub fn seed_object_elevations(
        &self,
        objects: &mut engine::overworld::object_event::ObjectEventCollection,
    ) {
        self.sprites.seed_object_elevations(objects);
    }

    /// [`Self::update_object_elevations`] for one object: the finish-step update
    /// (`DoGroundEffects_OnFinishStep`, `event_object_movement.c:8119-8132`) a driver
    /// that ends one walked tile and begins the next in a single frame runs between them.
    pub fn update_object_elevation(
        &self,
        state: &mut engine::overworld::ObjectEventState,
        maps: &dyn engine::overworld::ConnectedMapData,
    ) {
        sprites::update_object_elevation(state, &self.runtime(), maps);
    }

    /// [`Self::compose`] with object-event sprites drawn from `objects`' live
    /// tile, facing, and retained elevation instead of the scene's authored
    /// templates, under `palette` as [`Self::compose_staged`] applies it.
    /// `objects` must be seeded from this scene's map events and settled by
    /// [`Self::update_object_elevations`].
    #[must_use]
    pub fn compose_live(
        &self,
        player: &PlayerState,
        event_data: &EventData,
        tick: u32,
        objects: &engine::overworld::object_event::ObjectEventCollection,
        palette: PaletteStage<'_>,
    ) -> Framebuffer {
        self.compose_live_displaced(player, event_data, tick, objects, palette, (0, 0))
    }

    /// [`Self::compose_live`] with the player's OBJ drawn `player_offset`
    /// pixels from its fixed screen position, the sprite's `x2`/`y2`. Only
    /// the OBJ moves: the viewport, collision, and every other sprite stay
    /// with the player's tile, so a ride across a stationary camera is a
    /// displacement alone.
    #[must_use]
    pub fn compose_live_displaced(
        &self,
        player: &PlayerState,
        event_data: &EventData,
        tick: u32,
        objects: &engine::overworld::object_event::ObjectEventCollection,
        palette: PaletteStage<'_>,
        player_offset: (i8, i8),
    ) -> Framebuffer {
        let player_first_oam_entries =
            self.sprites
                .live_entries(objects, player, event_data, &self.grass, player_offset);
        self.compose_with_sprite_entries(player, tick, &player_first_oam_entries, palette)
    }

    /// [`Self::compose`] with every sprite layer empty: only the three
    /// background layers, no player avatar or object-event sprite.
    #[must_use]
    pub fn compose_map_only_frame(&self, player: &PlayerState, tick: u32) -> Box<platform::Frame> {
        crate::frame::to_platform_frame(&self.compose_with_sprite_entries(
            player,
            tick,
            &[],
            PaletteStage::default(),
        ))
    }

    fn compose_with_sprite_entries(
        &self,
        player: &PlayerState,
        tick: u32,
        sprite_entries: &[SheetSprite],
        palette: PaletteStage<'_>,
    ) -> Framebuffer {
        let door = self.door_frame();
        let viewport::FrameViewport {
            bottom,
            middle,
            top,
            scroll_x,
            scroll_y,
        } = self.frame_viewport(player, door.as_ref());

        let animated_world_tiles;
        let world_tiles = if let (None, Some(tiles)) = (&door, &self.unanimated_world_tiles) {
            tiles
        } else {
            let mut world_tile_bytes = self.world_tile_bytes.clone();
            self.tile_anims.patch(&mut world_tile_bytes, tick);
            if let Some(door) = &door {
                door.stage_tiles(&mut world_tile_bytes);
            }
            animated_world_tiles = Tileset::decode(BitDepth::Bpp4, &world_tile_bytes)
                .expect("world_tile_bytes' length is unchanged from from_pack's validated build");
            &animated_world_tiles
        };

        let bottom_layer = BgLayer::new(world_tiles, &self.world_palette, &bottom);
        let middle_layer = BgLayer::new(world_tiles, &self.world_palette, &middle);
        let top_layer = BgLayer::new(world_tiles, &self.world_palette, &top);

        let backgrounds_enabled = true;
        let background_slots = [
            BgSlot::new(
                bottom_layer,
                viewport::BOTTOM_BG_INDEX,
                viewport::BOTTOM_PRIORITY,
                scroll_x,
                scroll_y,
                backgrounds_enabled,
            ),
            BgSlot::new(
                middle_layer,
                viewport::MIDDLE_BG_INDEX,
                viewport::MIDDLE_PRIORITY,
                scroll_x,
                scroll_y,
                backgrounds_enabled,
            ),
            BgSlot::new(
                top_layer,
                viewport::TOP_BG_INDEX,
                viewport::TOP_PRIORITY,
                scroll_x,
                scroll_y,
                backgrounds_enabled,
            ),
        ];

        // Upstream copies only each sprite's current frame into OBJ VRAM, so
        // the ten-bit tile field bounds the frame's drawn sprites, not the
        // map's resolved sheets (`obj_vram`).
        let staged = obj_vram::stage(sprite_entries, self.sprites.tiles());
        debug_assert_eq!(
            staged.dropped, 0,
            "a checkpoint frame's sprites fit in OBJ VRAM"
        );
        let sprites = SpriteLayer::new(
            &staged.entries,
            &staged.tiles,
            &staged.tiles,
            self.sprites.palette(),
        )
        .with_hblank_free_interval(true);

        // The GBA backdrop is BG palette colour 0 wherever every enabled layer is transparent.
        let effects = FrameEffects {
            backdrop: self.world_palette.color(0).to_rgb888(),
            palette,
            ..FrameEffects::default()
        };
        compose_frame_with_effects(&sprites, &background_slots, &effects)
    }

    fn frame_viewport(
        &self,
        player: &PlayerState,
        door: Option<&door::DoorFrameView<'_>>,
    ) -> viewport::FrameViewport {
        let grid = self
            .layout
            .grid(&self.grid_bytes)
            .expect("grid_bytes validated in from_pack");
        let border =
            BorderGrid::new(&self.border_bytes).expect("border_bytes validated in from_pack");
        let primary_attrs = MetatileAttributeTable::new(&self.primary_attrs_bytes);
        let secondary_attrs = MetatileAttributeTable::new(&self.secondary_attrs_bytes);
        let connection_views: Vec<viewport::ConnectionView<'_>> = self
            .connections
            .iter()
            .map(|connection| viewport::ConnectionView {
                direction: connection.direction,
                offset: connection.offset,
                grid: connection
                    .layout
                    .grid(&connection.grid_bytes)
                    .expect("grid_bytes validated in resolve_connections"),
            })
            .collect();

        viewport::build_tilemaps(
            player,
            &grid,
            &border,
            &connection_views,
            &self.primary_metatiles,
            &self.secondary_metatiles,
            &primary_attrs,
            &secondary_attrs,
            door.map_or(self.blank_tile_index, |door| {
                door.blank_tile_index(self.blank_tile_index)
            }),
            door.map(|door| &door.overlay),
        )
    }

    #[cfg(test)]
    pub(crate) fn oam_entries_and_bg_scroll(
        &self,
        player: &PlayerState,
        event_data: &EventData,
    ) -> (Vec<SheetSprite>, (u16, u16)) {
        let viewport = self.frame_viewport(player, None);
        let player_first_oam_entries = self.sprite_entries(player, event_data);
        let background_scroll = (viewport.scroll_x, viewport.scroll_y);
        (player_first_oam_entries, background_scroll)
    }

    /// Composes the scene in the platform's presentation-ready pixel format.
    #[must_use]
    pub fn compose_frame(
        &self,
        player: &PlayerState,
        event_data: &EventData,
        tick: u32,
    ) -> Box<platform::Frame> {
        crate::frame::to_platform_frame(&self.compose(player, event_data, tick))
    }

    /// Borrows this scene's grid, metatile attributes, and owned room identity
    /// into a map runtime for [`Self::map_id`], answering from
    /// [`Self::map_events`].
    ///
    /// # Panics
    ///
    /// Panics if the private grid bytes no longer match the layout validated by
    /// [`Self::from_pack`].
    #[must_use]
    pub fn runtime(&self) -> engine::overworld::MapRuntime<'_> {
        self.runtime_over(&self.events)
    }

    /// [`Self::runtime`] answering from `events` in place of the visit's own,
    /// for the one test that injects a trigger stack.
    fn runtime_over<'s>(
        &'s self,
        events: &'s assets::MapEvents,
    ) -> engine::overworld::MapRuntime<'s> {
        let grid = self
            .layout
            .grid(&self.grid_bytes)
            .expect("grid_bytes validated in from_pack");
        let primary_attributes = MetatileAttributeTable::new(&self.primary_attrs_bytes);
        let secondary_attributes = MetatileAttributeTable::new(&self.secondary_attrs_bytes);
        engine::overworld::MapRuntime::new(
            self.map_id,
            &self.header,
            events,
            grid,
            primary_attributes,
            secondary_attributes,
        )
    }
}

/// Loads the fixed initial bedroom from the runtime asset pack as Brendan.
///
/// `event_data` determines the object sprites captured in the scene. Pass
/// fresh event data for a new game; use [`load_room`] when loading saved map
/// state.
///
/// # Errors
///
/// Returns an error if the runtime asset pack cannot be loaded or the initial
/// room's resources are missing or malformed.
pub fn load_default_room(event_data: &EventData) -> Result<OverworldScene, OverworldSceneError> {
    load_default_room_from_source(&crate::pack_source::PackSource::Runtime, event_data)
}

/// [`load_default_room`], pinned to the checkout's own extracted pack
/// ([`AssetPack::load_repo`]) instead of the runtime resolution order --
/// the overworld half of [`crate::title::load_repo`], and for the same
/// reason.
///
/// `xtask`'s smoke e2e must judge the pack the checkout just produced.
/// [`AssetPack::default_path`]'s earlier rungs are the two destinations
/// `pokeemerald-rs --import-rom` writes to, so resolving through them would
/// let an installed user pack shadow the checkout: a broken freshly
/// extracted pack could pass the gate against an older installed one, and a
/// stale installed one could fail a checkout that is fine `(test-ratchet)`.
/// Players never reach this; the shipped binary loads through
/// [`load_default_room`].
///
/// # Errors
///
/// [`OverworldSceneError::Pack`] with
/// [`OverworldSceneError::is_pack_missing`] true if the checkout has no
/// extracted pack yet (`./init.sh` then `cargo xtask extract`); otherwise
/// as [`load_default_room`].
pub fn load_repo_default_room(
    event_data: &EventData,
) -> Result<OverworldScene, OverworldSceneError> {
    load_default_room_from_source(&crate::pack_source::PackSource::Repo, event_data)
}

/// [`load_default_room`]/[`load_repo_default_room`]'s shared core (issue
/// #412): both are thin wrappers over the one [`crate::pack_source::PackSource`]
/// this crate's construction sites choose between, so a headless-real
/// scenario's lazily-loaded `Intro` -> `Overworld` transition
/// ([`crate::flow::OverworldPhase::load`]) can request the checkout pin the
/// same way its title screen already does, without a third near-duplicate
/// public entry point.
///
/// # Errors
///
/// See [`load_default_room`].
pub(crate) fn load_default_room_from_source(
    source: &crate::pack_source::PackSource,
    event_data: &EventData,
) -> Result<OverworldScene, OverworldSceneError> {
    let pack = source.load()?;
    let header = assets::MapHeaderTable::new().header(DEFAULT_ROOM_MAP_ID)?;
    let layout = assets::LayoutTable::new().layout(LayoutId(DEFAULT_ROOM_LAYOUT_ID))?;
    let events = MapEventsTable::new().resolve(DEFAULT_ROOM_MAP_ID)?;
    OverworldScene::from_pack(
        &pack,
        header,
        layout,
        PlayerCharacter::Brendan,
        events,
        event_data,
    )
}

/// Loads `map_id` from the runtime asset pack with `player`'s walking sprite.
///
/// `event_data` must include any destination-map transition updates because
/// variable object graphics resolve while the scene loads. Oldale Town's object
/// events are repositioned or left at their map.json tiles according to
/// `event_data`'s own `FLAG_ADVENTURE_STARTED`/`FLAG_RECEIVED_POTION_OLDALE`
/// before scene construction.
///
/// # Errors
///
/// Returns an error if the runtime asset pack cannot be loaded, `map_id` or its
/// layout is unknown, or the room's resources are missing or malformed.
pub fn load_room(
    map_id: assets::MapId,
    player: PlayerCharacter,
    event_data: &EventData,
) -> Result<OverworldScene, OverworldSceneError> {
    load_room_from_source(
        &crate::pack_source::PackSource::Runtime,
        map_id,
        player,
        event_data,
    )
}

/// [`load_room`], pinned to whichever [`crate::pack_source::PackSource`]
/// `source` names instead of always the runtime resolver (issue #412) --
/// what every [`crate::flow::OverworldPhase`]-owned load reachable after
/// construction (`continue_saved_game`, a resolved or explicit-coordinate
/// warp, a map-edge connection crossing) calls with the phase's own
/// retained source, so none of them can re-resolve a headless-real
/// scenario's pin away mid-run.
///
/// # Errors
///
/// See [`load_room`].
pub(crate) fn load_room_from_source(
    source: &crate::pack_source::PackSource,
    map_id: assets::MapId,
    player: PlayerCharacter,
    event_data: &EventData,
) -> Result<OverworldScene, OverworldSceneError> {
    load_room_carrying_from_source(source, map_id, player, event_data, &[])
}

/// [`load_room_from_source`] for a room entered over a seamless connection,
/// binding the sprites of the `carried` live objects too
/// ([`OverworldScene::from_pack_carrying`]).
///
/// # Errors
///
/// See [`load_room`].
pub(crate) fn load_room_carrying_from_source(
    source: &crate::pack_source::PackSource,
    map_id: assets::MapId,
    player: PlayerCharacter,
    event_data: &EventData,
    carried: &[&'static assets::ObjectEvent],
) -> Result<OverworldScene, OverworldSceneError> {
    let pack = source.load()?;
    let header = assets::MapHeaderTable::new().header(map_id)?;
    let layout = assets::LayoutTable::new().layout(header.layout)?;
    let events = oldale_town_npc_reposition::resolve_map_events(map_id, event_data)?;
    OverworldScene::from_pack_carrying(&pack, header, layout, player, &events, carried, event_data)
}

/// Returns the asset-pack name of `tileset_symbol`, which must be one of the
/// [`assets::bundled_overworld::BUNDLED_TILESETS`]: the only tilesets the
/// pack carries, so a layout naming any other cannot be composed.
pub(crate) fn resolve_tileset_pack_name(
    tileset_symbol: &'static str,
) -> Result<&'static str, OverworldSceneError> {
    assets::bundled_overworld::bundled_tileset_pack_name(tileset_symbol)
        .ok_or(OverworldSceneError::UnknownTileset(tileset_symbol))
}

/// Returns the asset-pack layout name after removing `LAYOUT_` and lowercasing
/// the remaining symbol.
pub(crate) fn layout_pack_name(layout_id: LayoutId) -> String {
    let layout_symbol = layout_id.name();
    layout_symbol
        .strip_prefix("LAYOUT_")
        .unwrap_or(layout_symbol)
        .to_lowercase()
}

/// Copies `raw` into 4bpp `bank` (0-15) of `colors`: at most
/// [`Palette::BANK_LEN`] colours, in source order. Slots past a shorter
/// palette, and every other bank, keep their value.
fn fill_palette_bank(colors: &mut [Bgr555; Palette::LEN], bank: usize, raw: PaletteRef<'_>) {
    let count = usize::from(raw.color_count).min(Palette::BANK_LEN);
    let start = bank * Palette::BANK_LEN;
    for (slot, color) in colors[start..start + Palette::BANK_LEN]
        .iter_mut()
        .zip(raw.colors())
        .take(count)
    {
        *slot = Bgr555::from_raw(color);
    }
}

fn pack_4bpp_region(
    label: &'static str,
    image: ImageRef<'_>,
    origin_x: usize,
    origin_y: usize,
    width: usize,
    height: usize,
) -> Result<Vec<u8>, OverworldSceneError> {
    const TILE_SIDE: usize = BitDepth::TILE_DIM;
    const PIXELS_PER_BYTE: usize = 2;
    const MAX_PIXEL_INDEX: u8 = 0x0F;
    const HIGH_NIBBLE_SHIFT: u32 = 4;

    let image_row_width = image.width as usize;
    let expected_pixel_count = image_row_width * image.height as usize;
    if image.pixels.len() != expected_pixel_count {
        return Err(OverworldSceneError::ImagePixelCountMismatch {
            label,
            width: image.width,
            height: image.height,
            actual: image.pixels.len(),
        });
    }
    if !width.is_multiple_of(TILE_SIDE) || !height.is_multiple_of(TILE_SIDE) {
        return Err(OverworldSceneError::ImageNotTileAligned {
            label,
            width: image.width,
            height: image.height,
        });
    }

    let tiles_wide = width / TILE_SIDE;
    let tiles_high = height / TILE_SIDE;
    let mut packed_bytes =
        Vec::with_capacity(tiles_wide * tiles_high * BitDepth::Bpp4.tile_byte_len());
    for tile_y in 0..tiles_high {
        for tile_x in 0..tiles_wide {
            let mut tile_pixels = [0u8; TILE_SIDE * TILE_SIDE];
            for row_in_tile in 0..TILE_SIDE {
                let source_y = origin_y + tile_y * TILE_SIDE + row_in_tile;
                let source_row_start = source_y * image_row_width + origin_x + tile_x * TILE_SIDE;
                let tile_row_start = row_in_tile * TILE_SIDE;
                tile_pixels[tile_row_start..tile_row_start + TILE_SIDE]
                    .copy_from_slice(&image.pixels[source_row_start..source_row_start + TILE_SIDE]);
            }
            for pixel_pair in tile_pixels.chunks_exact(PIXELS_PER_BYTE) {
                if let Some(&index) = pixel_pair.iter().find(|&&index| index > MAX_PIXEL_INDEX) {
                    return Err(OverworldSceneError::ImagePaletteIndexOutOfRange { label, index });
                }
                let low_nibble = pixel_pair[0];
                let high_nibble = pixel_pair[1] << HIGH_NIBBLE_SHIFT;
                packed_bytes.push(low_nibble | high_nibble);
            }
        }
    }
    Ok(packed_bytes)
}
