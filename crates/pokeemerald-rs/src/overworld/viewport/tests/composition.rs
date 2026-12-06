//! `build_tilemaps` composition and the full viewport.

use super::super::*;
use super::support::*;
use engine::overworld::{Direction as EngineDirection, WALK_FRAMES_PER_TILE};

#[test]
fn metatile_layers_reads_the_primary_or_secondary_table_by_id() {
    let (metatiles, attrs) = synthetic_metatiles_and_attrs();
    let attrs = MetatileAttributeTable::new(&attrs);
    let (entries, layer_type) = metatile_layers(
        0,
        &metatiles,
        &[],
        &attrs,
        &MetatileAttributeTable::new(&[]),
    )
    .unwrap();
    assert_eq!(layer_type, MetatileLayerType::Normal);
    assert_eq!(entries[0].tile_index(), 0);
    assert_eq!(entries[4].tile_index(), 1);
}

#[test]
fn metatile_layers_is_none_when_the_table_does_not_cover_the_id() {
    let (metatiles, attrs) = synthetic_metatiles_and_attrs();
    let attrs = MetatileAttributeTable::new(&attrs);
    assert!(metatile_layers(
        5,
        &metatiles,
        &[],
        &attrs,
        &MetatileAttributeTable::new(&[])
    )
    .is_none());
}

#[test]
fn route_layers_matches_draw_metatile_per_layer_type() {
    let mut entries = [ScreenEntry::new(0, false, false, 0); TILES_PER_METATILE];
    for (i, entry) in entries.iter_mut().enumerate() {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a metatile contains only eight screen entries"
        )]
        let idx = i as u16;
        *entry = ScreenEntry::new(idx, false, false, 0);
    }
    let blank = ScreenEntry::new(99, false, false, 0);

    let (b, m, t) = route_layers(entries, MetatileLayerType::Split, blank);
    assert_eq!(b, [entries[0], entries[1], entries[2], entries[3]]);
    assert_eq!(m, [blank; 4]);
    assert_eq!(t, [entries[4], entries[5], entries[6], entries[7]]);

    let (b, m, t) = route_layers(entries, MetatileLayerType::Covered, blank);
    assert_eq!(b, [entries[0], entries[1], entries[2], entries[3]]);
    assert_eq!(m, [entries[4], entries[5], entries[6], entries[7]]);
    assert_eq!(t, [blank; 4]);

    let (b, m, t) = route_layers(entries, MetatileLayerType::Normal, blank);
    assert_eq!(b, [ScreenEntry::from_raw(0x3014); 4]);
    assert_eq!(m, [entries[0], entries[1], entries[2], entries[3]]);
    assert_eq!(t, [entries[4], entries[5], entries[6], entries[7]]);
}

#[test]
fn build_tilemaps_centers_the_players_tile_and_fills_the_border_past_the_edge() {
    let map = SyntheticMap::new(4);

    let player = PlayerState::new((0, 0), WALKABLE_ELEVATION, EngineDirection::South);
    let viewport = map.compose(&player);

    let (expected_cols, expected_rows) = (
        (VIEW_COLS * 2) as usize,
        ((VIEW_ROWS + RESTING_SCROLL_ROW) * 2) as usize,
    );
    assert_eq!(viewport.bottom.width_tiles(), expected_cols);
    assert_eq!(
        viewport.bottom.height_tiles(),
        expected_rows,
        "one extra row of southward capacity always backs the resting scroll"
    );

    assert_eq!(
        viewport.bottom.entry(0, 0).unwrap().tile_index(),
        BORDER_TILE_INDEX,
        "the top-left viewport cell lies beyond the active grid"
    );

    assert_eq!(viewport.scroll_x, 0);
    assert_eq!(
        viewport.scroll_y, 8,
        "upstream's resting 8px BG offset (field_camera.c:74-85)"
    );
}

#[test]
fn build_tilemaps_composes_a_stationary_player_at_every_extreme_coordinate() {
    let map = SyntheticMap::new(4);

    for position in [
        (i32::MIN, 0),
        (i32::MAX, 0),
        (0, i32::MIN),
        (0, i32::MAX),
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
    ] {
        let player = PlayerState::new(position, WALKABLE_ELEVATION, EngineDirection::South);
        let viewport = map.compose(&player);
        assert_eq!(viewport.bottom.width_tiles(), (VIEW_COLS * 2) as usize);
        assert_eq!(
            viewport.bottom.entry(0, 0).unwrap().tile_index(),
            BORDER_TILE_INDEX,
            "{position:?} lies far outside the active grid, so the border fills the view"
        );
        assert_eq!((viewport.scroll_x, viewport.scroll_y), (0, 8));
    }
}

#[test]
fn build_tilemaps_scroll_lags_behind_during_a_transit_and_settles_at_rest() {
    const MAP_SIZE: u16 = 10;
    const HALF_STEP: u8 = WALK_FRAMES_PER_TILE / 2;

    let map = SyntheticMap::new(MAP_SIZE);

    let compose = |player: &PlayerState| map.compose(player);

    let mut player = player_after_step_frames(EngineDirection::East, 0);
    assert_eq!(player.position(), (6, 5), "the tile commits at once");

    let viewport = compose(&player);
    assert_eq!(viewport.scroll_x, 0);
    assert_eq!(
        viewport.scroll_y, 8,
        "the resting vertical baseline holds regardless of horizontal motion"
    );
    let padded_cols = ((VIEW_COLS + PAD) * 2) as usize;
    assert_eq!(
        viewport.bottom.width_tiles(),
        padded_cols,
        "moving east pads the west edge by one metatile"
    );

    for _ in 0..HALF_STEP {
        player.tick();
    }
    assert!(player.in_transit(), "the half-step remains in transit");
    assert_eq!(player.step_progress(), HALF_STEP);
    let viewport = compose(&player);
    assert_eq!(
        viewport.scroll_x,
        u16::from(HALF_STEP),
        "eastward scroll advances one pixel per frame"
    );
    assert_eq!(viewport.scroll_y, 8, "no vertical movement");
    assert_eq!(
        viewport.bottom.width_tiles(),
        padded_cols,
        "still padded while still in transit"
    );

    for _ in HALF_STEP..WALK_FRAMES_PER_TILE {
        player.tick();
    }
    assert!(!player.in_transit());
    let viewport = compose(&player);
    assert_eq!(viewport.scroll_x, 0);
    assert_eq!(viewport.scroll_y, 8);
    let unpadded_cols = (VIEW_COLS * 2) as usize;
    assert_eq!(
        viewport.bottom.width_tiles(),
        unpadded_cols,
        "at rest, no directional padding edge is needed"
    );
}

#[test]
fn composing_the_full_viewport_shows_border_fill_and_interior_content_distinctly() {
    let map = SyntheticMap::new(4);
    let player = PlayerState::new((0, 0), WALKABLE_ELEVATION, EngineDirection::South);
    let viewport = map.compose(&player);

    let tileset = solid_color_tileset(3);
    let palette = synthetic_palette();
    let bottom_layer = rendering::BgLayer::new(&tileset, &palette, &viewport.bottom);
    let middle_layer = rendering::BgLayer::new(&tileset, &palette, &viewport.middle);
    let top_layer = rendering::BgLayer::new(&tileset, &palette, &viewport.top);
    let slots = [
        rendering::BgSlot::new(
            bottom_layer,
            BOTTOM_BG_INDEX,
            BOTTOM_PRIORITY,
            viewport.scroll_x,
            viewport.scroll_y,
            true,
        ),
        rendering::BgSlot::new(
            middle_layer,
            MIDDLE_BG_INDEX,
            MIDDLE_PRIORITY,
            viewport.scroll_x,
            viewport.scroll_y,
            true,
        ),
        rendering::BgSlot::new(
            top_layer,
            TOP_BG_INDEX,
            TOP_PRIORITY,
            viewport.scroll_x,
            viewport.scroll_y,
            true,
        ),
    ];
    let no_sprites: [rendering::OamEntry; 0] = [];
    let sprites = rendering::SpriteLayer::new(&no_sprites, &tileset, &tileset, &palette);
    let frame = rendering::compose_frame(&sprites, &slots);

    assert_eq!(
        frame.pixel(0, 0),
        Some(Bgr555::from_channels(u8::try_from(BORDER_TILE_INDEX).unwrap(), 0, 0).to_rgb888()),
        "the screen corner displays the border tile"
    );

    let player_screen_position = (
        (PLAYER_VIEW_COL * METATILE_PX) as usize,
        (PLAYER_VIEW_ROW * METATILE_PX) as usize,
    );
    assert_eq!(
        frame.pixel(player_screen_position.0, player_screen_position.1),
        Some(Bgr555::from_channels(u8::try_from(INTERIOR_TILE_INDEX).unwrap(), 0, 0).to_rgb888()),
        "the active grid's top layer displays at the player's screen position"
    );
}

/// Upstream's resting field camera puts the player's own metatile
/// *exactly* centred on the 160px screen (issue #977) -- the module
/// docs' "Camera" section owns the full upstream derivation
/// (`field_camera.c`/`fieldmap.c`/`event_object_movement.c` citations)
/// for why that lands at screen row 72 for the metatile and 56 for the
/// player OBJ; this test only pins those two numbers against a
/// synthetic, uniquely-labelled map.
#[test]
fn resting_camera_centres_the_players_metatile_like_upstreams_pan_plus_bg_offset() {
    const UPSTREAM_METATILE_SCREEN_Y: i32 = 72;
    const UPSTREAM_PLAYER_OBJ_SCREEN_Y: u8 = 56;
    const MAP_SIZE: u16 = 16;
    const PLAYER: (u16, u16) = (7, 7);

    let mut map = SyntheticMap::new(MAP_SIZE);
    map.grid_bytes = labeled_grid_bytes(MAP_SIZE, MAP_SIZE);

    // One `Covered` metatile per labelled id, every screen entry carrying
    // `id + 1` as its tile index, so a composed bottom-layer entry names
    // the exact map cell it came from.
    let max_id = labeled_metatile_id(MAP_SIZE, MAP_SIZE - 1, MAP_SIZE - 1);
    map.metatiles.clear();
    map.attrs.clear();
    for id in 0..=max_id {
        push_plain_screen_entries(&mut map.metatiles, id + 1, 8);
        map.attrs
            .extend_from_slice(&encoded_layer_type(MetatileLayerType::Covered));
    }

    let player = PlayerState::new(
        (i32::from(PLAYER.0), i32::from(PLAYER.1)),
        WALKABLE_ELEVATION,
        EngineDirection::South,
    );
    assert!(!player.in_transit(), "a resting camera, no step in flight");

    let viewport = map.compose(&player);

    let players_tile_index = labeled_metatile_id(MAP_SIZE, PLAYER.0, PLAYER.1) + 1;
    let players_tile_row = (0..viewport.bottom.height_tiles())
        .find(|&row| {
            (0..viewport.bottom.width_tiles()).any(|col| {
                viewport.bottom.entry(col, row).unwrap().tile_index() == players_tile_index
            })
        })
        .expect("the player's own metatile is inside its own viewport");

    let tile_dim = i32::try_from(BitDepth::TILE_DIM).unwrap();
    let metatile_screen_y =
        i32::try_from(players_tile_row).unwrap() * tile_dim - i32::from(viewport.scroll_y);
    assert_eq!(
        metatile_screen_y, UPSTREAM_METATILE_SCREEN_Y,
        "the player's standing metatile must sit where upstream's 32px \
         resting pan plus 8px BG offset put it"
    );
    assert_eq!(
        super::super::super::avatar::PLAYER_OBJ_Y,
        UPSTREAM_PLAYER_OBJ_SCREEN_Y,
        "the player OBJ's fixed screen row must match the same camera"
    );
}

/// The vertical analogue of
/// [`build_tilemaps_scroll_lags_behind_during_a_transit_and_settles_at_rest`]:
/// [`RESTING_SCROLL_Y`]'s baseline must hold at both ends of a vertical
/// step (full lag cancels the direction padding at the start; settling
/// drops the padding again), and the direction padding must still stack
/// on top of it while a step is in flight, matching upstream's
/// `gSpriteCoordOffsetY`/`BGnVOFS` never dropping the `+8` term
/// mid-pan (`field_camera.c:74-85`, `:456-464`).
#[test]
fn build_tilemaps_vertical_scroll_carries_the_resting_baseline_through_a_transit() {
    const MAP_SIZE: u16 = 10;
    const HALF_STEP: u8 = WALK_FRAMES_PER_TILE / 2;

    let map = SyntheticMap::new(MAP_SIZE);

    let compose = |player: &PlayerState| map.compose(player);

    let resting_rows = ((VIEW_ROWS + RESTING_SCROLL_ROW) * 2) as usize;
    let padded_rows = ((VIEW_ROWS + PAD + RESTING_SCROLL_ROW) * 2) as usize;

    let mut player = player_after_step_frames(EngineDirection::South, 0);
    assert_eq!(player.position(), (5, 6), "the tile commits at once");

    let viewport = compose(&player);
    assert_eq!(
        viewport.scroll_y, 8,
        "full lag cancels the direction padding, leaving just the resting baseline"
    );
    assert_eq!(
        viewport.bottom.height_tiles(),
        padded_rows,
        "moving south pads the viewport by one metatile on top of the permanent resting row"
    );

    for _ in 0..HALF_STEP {
        player.tick();
    }
    assert!(player.in_transit(), "the half-step remains in transit");
    let viewport = compose(&player);
    assert_eq!(
        viewport.scroll_y,
        8 + u16::from(HALF_STEP),
        "southward scroll advances one pixel per frame past the resting baseline"
    );

    for _ in HALF_STEP..WALK_FRAMES_PER_TILE {
        player.tick();
    }
    assert!(!player.in_transit());
    let viewport = compose(&player);
    assert_eq!(
        viewport.scroll_y, 8,
        "settling drops the direction padding, returning to the resting baseline"
    );
    assert_eq!(
        viewport.bottom.height_tiles(),
        resting_rows,
        "at rest, only the permanent resting row remains"
    );
}

#[test]
fn build_tilemaps_padding_and_scroll_follow_the_committed_step_after_a_scripted_face_turn() {
    const MAP_SIZE: u16 = 10;
    const HALF_STEP: u8 = WALK_FRAMES_PER_TILE / 2;

    let map = SyntheticMap::new(MAP_SIZE);

    let compose = |player: &PlayerState| map.compose(player);

    let resting_cols = (VIEW_COLS * 2) as usize;
    let padded_rows = ((VIEW_ROWS + PAD + RESTING_SCROLL_ROW) * 2) as usize;

    let mut player = player_after_step_frames(EngineDirection::South, HALF_STEP);
    assert!(player.in_transit(), "the half-step remains in transit");

    player.face(EngineDirection::West);
    assert_eq!(player.facing(), EngineDirection::West);
    assert!(player.in_transit(), "facing does not interrupt the step");

    let viewport = compose(&player);
    assert_eq!(
        viewport.scroll_x, 0,
        "a southbound step must not acquire horizontal scroll after a scripted west turn"
    );
    assert_eq!(
        viewport.scroll_y,
        8 + u16::from(HALF_STEP),
        "southward scroll keeps following the committed step, not the new facing"
    );
    assert_eq!(
        viewport.bottom.width_tiles(),
        resting_cols,
        "a southbound step needs no horizontal direction padding"
    );
    assert_eq!(
        viewport.bottom.height_tiles(),
        padded_rows,
        "southward padding survives the scripted face turn"
    );
}
