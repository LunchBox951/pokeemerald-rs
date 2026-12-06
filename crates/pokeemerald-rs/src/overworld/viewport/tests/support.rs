//! The synthetic map fixture shared by the viewport test suites.

use super::super::*;
use assets::{
    BattleScene, MapConnection, MapEvents, MapHeader, MapId, MapType, MetatileCell,
    RegionMapSectionId, Weather,
};
use engine::event_data::EventData;
use engine::overworld::Direction as EngineDirection;
use rendering::Tileset;

pub(super) const NO_FLAGS: EventData = EventData::new();
pub(super) const WALKABLE_ELEVATION: u8 = 3;
pub(super) const INTERIOR_METATILE_ID: u16 = 0;
pub(super) const BORDER_METATILE_ID: u16 = 1;
pub(super) const INTERIOR_TILE_INDEX: u16 = 1;
pub(super) const BORDER_TILE_INDEX: u16 = 2;
const LABELED_METATILE_BASE: u16 = 10;
const METATILE_LAYER_SHIFT: u32 = 12;

pub(super) fn cell(metatile_id: u16, collision: u8, elevation: u8) -> u16 {
    MetatileCell {
        metatile_id,
        collision,
        elevation,
    }
    .pack()
}

pub(super) fn uniform_grid_bytes(width: u16, height: u16, metatile_id: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    for _ in 0..(u32::from(width) * u32::from(height)) {
        bytes.extend_from_slice(&cell(metatile_id, 0, WALKABLE_ELEVATION).to_le_bytes());
    }
    bytes
}

pub(super) fn grid_bytes_from_metatile_ids(ids: impl IntoIterator<Item = u16>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for metatile_id in ids {
        bytes.extend_from_slice(&cell(metatile_id, 0, WALKABLE_ELEVATION).to_le_bytes());
    }
    bytes
}

pub(super) fn synthetic_border_bytes() -> Vec<u8> {
    grid_bytes_from_metatile_ids([BORDER_METATILE_ID; 4])
}

pub(super) fn push_plain_screen_entries(bytes: &mut Vec<u8>, tile_index: u16, count: usize) {
    for _ in 0..count {
        bytes.extend_from_slice(&tile_index.to_le_bytes());
    }
}

pub(super) fn encoded_layer_type(layer_type: MetatileLayerType) -> [u8; 2] {
    ((layer_type as u16) << METATILE_LAYER_SHIFT).to_le_bytes()
}

pub(super) fn synthetic_metatiles_and_attrs() -> (Vec<u8>, Vec<u8>) {
    let mut metatiles = Vec::new();
    push_plain_screen_entries(&mut metatiles, 0, 4);
    push_plain_screen_entries(&mut metatiles, INTERIOR_TILE_INDEX, 4);
    push_plain_screen_entries(&mut metatiles, BORDER_TILE_INDEX, 8);

    let mut attrs = Vec::new();
    attrs.extend_from_slice(&encoded_layer_type(MetatileLayerType::Normal));
    attrs.extend_from_slice(&encoded_layer_type(MetatileLayerType::Split));

    (metatiles, attrs)
}

pub(super) fn solid_color_tileset(tile_count: u16) -> Tileset {
    let mut bytes = Vec::new();
    for tile_index in 0..tile_count {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the four-bit palette mask discards higher bits"
        )]
        let palette_index = (tile_index as u8) & 0x0F;
        let pixel_pair = (palette_index << 4) | palette_index;
        bytes.extend(std::iter::repeat_n(
            pixel_pair,
            BitDepth::Bpp4.tile_byte_len(),
        ));
    }
    Tileset::decode(BitDepth::Bpp4, &bytes).unwrap()
}

pub(super) fn synthetic_palette() -> Palette {
    let mut colors = [Bgr555::default(); Palette::LEN];
    colors[1] = Bgr555::from_channels(1, 0, 0);
    colors[2] = Bgr555::from_channels(2, 0, 0);
    Palette::new(colors)
}

pub(super) fn test_layout(width: u16, height: u16) -> assets::MapLayout {
    assets::MapLayout {
        id: assets::LayoutId("MAP_TEST"),
        name: "MapTest",
        width,
        height,
        primary_tileset: "gTileset_General",
        secondary_tileset: "gTileset_General",
    }
}

pub(super) fn labeled_metatile_id(width: u16, x: u16, y: u16) -> u16 {
    LABELED_METATILE_BASE + y * width + x
}

pub(super) fn labeled_grid_bytes(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    for y in 0..height {
        for x in 0..width {
            bytes.extend_from_slice(
                &cell(labeled_metatile_id(width, x, y), 0, WALKABLE_ELEVATION).to_le_bytes(),
            );
        }
    }
    bytes
}

/// The synthetic active map every composition and cell-resolution test
/// starts from: a square grid of [`INTERIOR_METATILE_ID`] cells, the
/// [`BORDER_METATILE_ID`] border, and the two-metatile (`Normal`, `Split`)
/// table from [`synthetic_metatiles_and_attrs`]. It owns the raw bytes the
/// borrowed assets view, so a test overrides a field before borrowing.
pub(super) struct SyntheticMap {
    pub(super) layout: assets::MapLayout,
    pub(super) grid_bytes: Vec<u8>,
    pub(super) border_bytes: Vec<u8>,
    pub(super) metatiles: Vec<u8>,
    pub(super) attrs: Vec<u8>,
}

impl SyntheticMap {
    pub(super) fn new(size: u16) -> Self {
        let (metatiles, attrs) = synthetic_metatiles_and_attrs();
        Self {
            layout: test_layout(size, size),
            grid_bytes: uniform_grid_bytes(size, size, INTERIOR_METATILE_ID),
            border_bytes: synthetic_border_bytes(),
            metatiles,
            attrs,
        }
    }

    pub(super) fn grid(&self) -> LayoutGrid<'_> {
        self.layout.grid(&self.grid_bytes).unwrap()
    }

    pub(super) fn border(&self) -> BorderGrid<'_> {
        BorderGrid::new(&self.border_bytes).unwrap()
    }

    /// [`build_tilemaps`] over this map with no connections, no secondary
    /// tileset and blank tile index 0.
    pub(super) fn compose(&self, player: &PlayerState) -> FrameViewport {
        build_tilemaps(
            player,
            &self.grid(),
            &self.border(),
            &[],
            &self.metatiles,
            &[],
            &MetatileAttributeTable::new(&self.attrs),
            &MetatileAttributeTable::new(&[]),
            0,
        )
    }
}

pub(super) fn test_header() -> MapHeader {
    MapHeader {
        id: MapId("MAP_TEST"),
        group: 0,
        num: 0,
        name: "MapTest",
        layout: assets::LayoutId("MAP_TEST"),
        music: assets::MusicId(0),
        region_map_section: RegionMapSectionId("MAPSEC_NONE"),
        requires_flash: false,
        weather: Weather::None,
        map_type: MapType::Route,
        allow_bike: true,
        allow_escape: true,
        allow_run: true,
        show_name: false,
        battle_scene: BattleScene::Normal,
        map_scripts: None,
        connections: &[] as &'static [MapConnection],
    }
}

pub(super) fn test_events() -> MapEvents {
    MapEvents {
        id: MapId("MAP_TEST"),
        shared_events_map: None,
        object_events: &[],
        warp_events: &[],
        coord_events: &[],
        bg_events: &[],
    }
}

pub(super) fn player_after_step_frames(direction: EngineDirection, elapsed: u8) -> PlayerState {
    const MAP_SIZE: u16 = 10;
    const START: (i32, i32) = (5, 5);

    let grid_bytes = uniform_grid_bytes(MAP_SIZE, MAP_SIZE, INTERIOR_METATILE_ID);
    let layout = test_layout(MAP_SIZE, MAP_SIZE);
    let grid = layout.grid(&grid_bytes).unwrap();
    let header = test_header();
    let events = test_events();
    let runtime = engine::overworld::MapRuntime::new(
        MapId("MAP_TEST"),
        &header,
        &events,
        grid,
        assets::MetatileAttributeTable::new(&[]),
        assets::MetatileAttributeTable::new(&[]),
    );
    let no_connections = |_: MapId| -> Option<(u16, u16)> { None };

    let mut player = PlayerState::new(START, WALKABLE_ELEVATION, direction);
    assert!(
        matches!(
            player.step(Some(direction), &runtime, &no_connections, &NO_FLAGS),
            engine::overworld::StepOutcome::Advanced { .. }
        ),
        "the uniform walkable map must accept a {direction:?} step from {START:?}"
    );
    for _ in 0..elapsed {
        player.tick();
    }
    player
}
