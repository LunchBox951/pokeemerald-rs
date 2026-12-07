//! Shared synthetic-scene fixtures for the overworld tests: a throwaway
//! pack writer plus [`super::OverworldScene`] builders over it.

use std::mem::size_of;

use super::OverworldSceneError;
use assets::{AssetPack, LayoutId, MapLayout};

/// Connected maps that answer nothing, for a test whose objects stay on the scene's own grid.
pub(crate) struct NoConnectedMaps;

impl engine::overworld::ConnectedMapData for NoConnectedMaps {
    fn dimensions(&self, _map: assets::MapId) -> Option<(u16, u16)> {
        None
    }

    fn metatile_behavior(&self, _map: assets::MapId, _x: i32, _y: i32) -> Option<u8> {
        None
    }
}

/// One directory entry for [`write_synthetic_pack`]; a private copy of
/// `assets::pack::tests`' own entry shape, which that module does not
/// export.
pub(super) struct Entry {
    pub(super) id: String,
    pub(super) kind_tag: u8,
    pub(super) meta: Vec<u8>,
    pub(super) payload: Vec<u8>,
}

/// The map a synthetic scene is built for until a test names its own
/// ([`super::OverworldScene::in_room_for_test`]): a real map whose events
/// hold no objects, so no sprite sheet is needed to load it.
const SYNTHETIC_ROOM_MAP: assets::MapId = assets::MapId("MAP_ROUTE122");

impl super::OverworldScene {
    /// The OAM entries [`Self::compose_live`] would draw for `graphics_id`'s
    /// frame block, read from `objects`' *live* tiles and facings (the
    /// template-seeded [`Self::sprite_entries`] cannot see a walked object).
    #[must_use]
    pub(crate) fn live_entries_for_test(
        &self,
        objects: &engine::overworld::object_event::ObjectEventCollection,
        player: &engine::overworld::PlayerState,
        event_data: &engine::event_data::EventData,
        graphics_id: &str,
    ) -> Vec<super::obj_vram::SheetSprite> {
        let binding = self.sprites.bindings()[graphics_id];
        let frame_block = binding.base_tile()..binding.base_tile() + binding.packed_tiles();
        self.sprites
            .live_entries(objects, player, event_data, &self.grass)
            .into_iter()
            .filter(|entry| frame_block.contains(&entry.tile_index()))
            .collect()
    }

    /// Every OAM entry [`Self::compose_live`] would draw, in draw order.
    #[must_use]
    pub(crate) fn all_live_entries_for_test(
        &self,
        objects: &engine::overworld::object_event::ObjectEventCollection,
        player: &engine::overworld::PlayerState,
        event_data: &engine::event_data::EventData,
    ) -> Vec<super::obj_vram::SheetSprite> {
        self.sprites
            .live_entries(objects, player, event_data, &self.grass)
    }

    /// Whether `graphics_id`'s OBJ precedes the player's (palette bank 0) in the live draw
    /// order, recording it as history as `compose_live` does.
    #[must_use]
    pub(crate) fn live_order_leads_for_test(
        &self,
        objects: &engine::overworld::object_event::ObjectEventCollection,
        player: &engine::overworld::PlayerState,
        event_data: &engine::event_data::EventData,
        graphics_id: &str,
    ) -> bool {
        let binding = self.sprites.bindings()[graphics_id];
        let frame_block = binding.base_tile()..binding.base_tile() + binding.packed_tiles();
        let drawn = self
            .sprites
            .live_entries(objects, player, event_data, &self.grass);
        let npc = drawn
            .iter()
            .position(|entry| frame_block.contains(&entry.tile_index()))
            .expect("the NPC is drawn");
        let player = drawn
            .iter()
            .position(|entry| entry.palette_bank() == 0)
            .expect("the player is drawn");
        npc < player
    }

    /// Whether a door is drawn open or closing over the map.
    #[must_use]
    pub(crate) fn door_drawn_for_test(&self) -> bool {
        self.door_frame().is_some()
    }

    /// The palette bank `graphics_id` is bound to.
    #[must_use]
    pub(crate) fn npc_palette_bank_for_test(&self, graphics_id: &str) -> u8 {
        self.sprites.bindings()[graphics_id].palette_bank()
    }

    /// Where the player's own OBJ sits on screen: an object `n` tiles from
    /// the player draws `n * 16` pixels from this origin.
    #[must_use]
    pub(crate) fn player_obj_origin_for_test() -> (i16, u8) {
        (
            i16::try_from(super::avatar::PLAYER_OBJ_X).expect("the column fits a screen"),
            super::avatar::PLAYER_OBJ_Y,
        )
    }

    /// [`Self::runtime`] answering from `events` in place of the visit's own,
    /// for the one test that injects a trigger stack.
    #[must_use]
    pub(crate) fn runtime_over_events_for_test<'s>(
        &'s self,
        events: &'s assets::MapEvents,
    ) -> engine::overworld::MapRuntime<'s> {
        self.runtime_over(events)
    }

    /// Re-labels a synthetic-grid scene as `map`: the map's real header
    /// (keeping the scene's own synthetic layout id) and its events, or the
    /// scene's own events when they already belong to `map`'s events owner
    /// (an explicit set, such as Oldale Town's repositioned one, is kept).
    ///
    /// The synthetic grid stands in for `map`'s real one, so a phase test
    /// can drive `map`'s real warps, NPCs, and triggers over a grid it
    /// controls. Test-only: a loaded scene gets its identity from
    /// [`super::OverworldScene::from_pack`]'s validated inputs.
    ///
    /// Relabel only to the map the scene's phase names: the overworld phase
    /// constructors refuse a scene whose [`super::OverworldScene::map_id`]
    /// differs from the phase's own.
    ///
    /// # Panics
    ///
    /// Panics if `map` has no header or events.
    #[must_use]
    pub(crate) fn in_room_for_test(mut self, map: assets::MapId) -> Self {
        let header = assets::MapHeaderTable::new()
            .header(map)
            .expect("a test room is a real map");
        let generated = assets::MapEventsTable::new()
            .resolve(map)
            .expect("a test room is a real map");
        self.map_id = map;
        self.header = assets::MapHeader {
            layout: self.layout.id,
            ..*header
        };
        if self.events.id != generated.id {
            self.events = *generated;
        }
        self
    }
}

pub(super) const IMAGE_KIND_TAG: u8 = 0;
pub(super) const PALETTE_KIND_TAG: u8 = 1;
pub(super) const RAW_KIND_TAG: u8 = 2;

const METATILE_RAW_ENTRY_COUNT: usize = 8;
const BORDER_CELL_COUNT: usize = 4;
/// `METATILE_LAYER_TYPE_COVERED`'s bit: the bottom/middle layers draw the
/// opaque tile and the top stays transparent, so the player OBJ (drawn
/// between the middle and top layers) is never hidden by this fixture's
/// otherwise-uniform world content.
const COVERED_LAYER_TYPE_BITS: u16 = 1 << 12;
const WALKABLE_ELEVATION: u8 = 3;
const FIRST_SPECIAL_METATILE_ID: u16 = 1;
const GROUND_PALETTE_INDEX: u8 = 5;
const SPRITE_PIXEL_PALETTE_INDEX: u8 = 9;
/// The synthetic running sheet's opaque index, distinct from walking's.
const RUN_SPRITE_PIXEL_PALETTE_INDEX: u8 = 10;
const RED_BGR555: u16 = 0x001F;
const BLUE_BGR555: u16 = 0x7C00;
const TILESET_PALETTE_BANK_COUNT: u8 = 16;
const SPRITE_PALETTE_COLOR_COUNT: u16 = 16;

/// The scratch path [`synthetic_scene_result_with_connections_and_events`]
/// writes its pack to.
pub(super) fn scene_scratch_pack_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "pokeemerald-rs-overworld-test-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ))
}

pub(crate) use crate::pack_test_support::write_scratch_exclusive;

/// Plants a symlink at `path` pointing at a fresh victim file holding
/// `sentinel`, runs `write`, and asserts the writer refused (panicked) and
/// left both the symlink and the victim untouched. Returns after removing
/// the planted entry and the victim.
#[cfg(unix)]
pub(crate) fn assert_planted_symlink_untouched(path: &std::path::Path, write: impl FnOnce()) {
    let victim = std::env::temp_dir().join(format!(
        "pokeemerald-rs-symlink-victim-{}-{:?}-{}",
        std::process::id(),
        std::thread::current().id(),
        path.file_name().unwrap().to_string_lossy()
    ));
    let sentinel = b"victim must survive";
    // The victim's path is as predictable as `path`, so it is claimed the
    // same way: a link planted there cannot turn the setup itself into the
    // overwrite these regressions guard against.
    write_scratch_exclusive(&victim, sentinel);
    let _ = std::fs::remove_file(path);
    std::os::unix::fs::symlink(&victim, path).unwrap();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(write));
    let after = std::fs::read(&victim).unwrap();
    let link_kept = std::fs::read_link(path).is_ok_and(|target| target == victim);
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(&victim);
    assert_eq!(
        after, sentinel,
        "a planted symlink's target was overwritten"
    );
    assert!(
        link_kept,
        "the writer removed or replaced a planted symlink"
    );
    assert!(
        outcome.is_err(),
        "the writer must refuse a planted symlink, not claim it"
    );
}

/// Serializes `entries`, sorted by id as the pack format requires, into a
/// pack file's bytes.
pub(super) fn write_synthetic_pack(mut entries: Vec<Entry>) -> Vec<u8> {
    entries.sort_by(|a, b| a.id.cmp(&b.id));

    let header_size = assets::pack::MAGIC.len() + size_of::<u32>() + size_of::<u32>();
    let mut directory_size = 0usize;
    for e in &entries {
        directory_size += size_of::<u16>()
            + e.id.len()
            + size_of::<u8>()
            + size_of::<u64>()
            + size_of::<u64>()
            + e.meta.len();
    }
    let mut offset = header_size + directory_size;
    let mut offsets = Vec::new();
    for e in &entries {
        offsets.push(offset);
        offset += e.payload.len();
    }

    let mut out = Vec::new();
    out.extend_from_slice(&assets::pack::MAGIC);
    out.extend_from_slice(&assets::pack::FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&u32::try_from(entries.len()).unwrap().to_le_bytes());
    for (e, &off) in entries.iter().zip(&offsets) {
        out.extend_from_slice(&u16::try_from(e.id.len()).unwrap().to_le_bytes());
        out.extend_from_slice(e.id.as_bytes());
        out.push(e.kind_tag);
        out.extend_from_slice(&u64::try_from(off).unwrap().to_le_bytes());
        out.extend_from_slice(&u64::try_from(e.payload.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&e.meta);
    }
    for e in &entries {
        out.extend_from_slice(&e.payload);
    }
    out
}

pub(super) fn image_meta(width: u32, height: u32, bit_depth: u8) -> Vec<u8> {
    let mut m = Vec::new();
    m.extend_from_slice(&width.to_le_bytes());
    m.extend_from_slice(&height.to_le_bytes());
    m.push(bit_depth);
    m
}

fn synthetic_overworld_pack_bytes(width: u16, height: u16) -> Vec<u8> {
    synthetic_overworld_pack_bytes_for("general", width, height)
}

/// [`synthetic_overworld_pack_bytes`], parameterized on the tileset pack
/// name so a test can also build the *unanimated*-primary shape, e.g.
/// `petalburg` -- a real bundled secondary tileset [`super::tileset_anims`]
/// declares no regions for.
pub(super) fn synthetic_overworld_pack_bytes_for(
    tileset: &str,
    width: u16,
    height: u16,
) -> Vec<u8> {
    write_synthetic_pack(synthetic_overworld_pack_entries_for(tileset, width, height))
}

/// The entries behind [`synthetic_overworld_pack_bytes_for`]: one opaque
/// metatile covering a `width` x `height` layout for `tileset`, plus
/// Brendan's walking sheet/palette. Exposed directly so a test can corrupt
/// one entry deliberately before writing the pack.
///
/// [`push_general_anim_frames`]'s frames (fabricated only for `"general"`)
/// land in tile padding this default fixture's one metatile never references,
/// so `AnimatedTileset` patching stays exercised without changing a composed
/// pixel; [`super::tests::synthetic_animated_flower_pack_bytes`] overrides that to observe
/// animated output.
pub(super) fn synthetic_overworld_pack_entries_for(
    tileset: &str,
    width: u16,
    height: u16,
) -> Vec<Entry> {
    let tile_pixels = vec![GROUND_PALETTE_INDEX; 8 * 8];

    let metatiles: Vec<u8> = std::iter::repeat_n(0u16.to_le_bytes(), METATILE_RAW_ENTRY_COUNT)
        .flatten()
        .collect();
    let metatile_attrs = COVERED_LAYER_TYPE_BITS.to_le_bytes().to_vec();

    let grid_cell = assets::MetatileCell {
        metatile_id: 0,
        collision: 0,
        elevation: WALKABLE_ELEVATION,
    }
    .pack();
    let cells = usize::from(width) * usize::from(height);
    let grid: Vec<u8> = std::iter::repeat_n(grid_cell.to_le_bytes(), cells)
        .flatten()
        .collect();
    let border: Vec<u8> = std::iter::repeat_n(grid_cell.to_le_bytes(), BORDER_CELL_COUNT)
        .flatten()
        .collect();

    let bank0_payload = {
        let mut p = vec![0u8; usize::from(GROUND_PALETTE_INDEX) * 2];
        p.extend_from_slice(&RED_BGR555.to_le_bytes());
        p
    };

    let mut entries = vec![
        Entry {
            id: format!("tileset/{tileset}/tiles"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(8, 8, 4),
            payload: tile_pixels,
        },
        Entry {
            id: format!("tileset/{tileset}/metatiles"),
            kind_tag: RAW_KIND_TAG,
            meta: vec![],
            payload: metatiles,
        },
        Entry {
            id: format!("tileset/{tileset}/metatile-attributes"),
            kind_tag: RAW_KIND_TAG,
            meta: vec![],
            payload: metatile_attrs,
        },
        Entry {
            id: "layout/map_test/map".into(),
            kind_tag: RAW_KIND_TAG,
            meta: vec![],
            payload: grid,
        },
        Entry {
            id: "layout/map_test/border".into(),
            kind_tag: RAW_KIND_TAG,
            meta: vec![],
            payload: border,
        },
        Entry {
            id: "sprite/brendan/walking".into(),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(144, 32, 8),
            // Opaque and distinct from GROUND_PALETTE_INDEX, so a composed
            // frame can tell the sprite layer from the world layer.
            payload: vec![SPRITE_PIXEL_PALETTE_INDEX; 144 * 32],
        },
        Entry {
            id: "sprite/brendan/running".into(),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(144, 32, 8),
            // A different opaque index from walking, so a composed frame can
            // tell which sheet the avatar drew from.
            payload: vec![RUN_SPRITE_PIXEL_PALETTE_INDEX; 144 * 32],
        },
        Entry {
            id: "sprite/palette/brendan".into(),
            kind_tag: PALETTE_KIND_TAG,
            meta: SPRITE_PALETTE_COLOR_COUNT.to_le_bytes().to_vec(),
            payload: {
                let mut p = vec![0u8; usize::from(SPRITE_PIXEL_PALETTE_INDEX) * 2];
                p.extend_from_slice(&BLUE_BGR555.to_le_bytes());
                p.resize(usize::from(SPRITE_PALETTE_COLOR_COUNT) * 2, 0);
                p
            },
        },
    ];
    for slot in 0..TILESET_PALETTE_BANK_COUNT {
        let id = format!("tileset/{tileset}/palette/{slot:02}");
        entries.push(Entry {
            id,
            kind_tag: PALETTE_KIND_TAG,
            meta: 0u16.to_le_bytes().to_vec(),
            payload: vec![],
        });
    }
    if let Some(bank0) = entries
        .iter_mut()
        .find(|e| e.id == format!("tileset/{tileset}/palette/00"))
    {
        bank0.meta = (u16::from(GROUND_PALETTE_INDEX) + 1).to_le_bytes().to_vec();
        bank0.payload = bank0_payload;
    }

    if tileset == "general" {
        push_general_anim_frames(&mut entries);
    }
    push_unconditional_sprite_palettes(&mut entries);

    entries
}

/// [`synthetic_overworld_pack_entries_for`]'s `"general"` entries, with an
/// extra metatile per entry of `specials` appended: same collision,
/// elevation, and tile/palette bytes as the uniform fixture, differing only
/// in the one byte `MapRuntime::metatile_behavior` reads, so every special
/// cell renders identically to an ordinary one.
pub(super) fn synthetic_overworld_pack_entries_with_special_tiles(
    width: u16,
    height: u16,
    specials: &[((u16, u16), u8)],
) -> Vec<Entry> {
    let mut entries = synthetic_overworld_pack_entries_for("general", width, height);

    for (index, ((sx, sy), special_behavior)) in specials.iter().copied().enumerate() {
        let metatile: Vec<u8> = std::iter::repeat_n(0u16.to_le_bytes(), METATILE_RAW_ENTRY_COUNT)
            .flatten()
            .collect();
        let metatiles = entries
            .iter_mut()
            .find(|e| e.id == "tileset/general/metatiles")
            .expect("the general fixture always fabricates its own metatiles entry");
        metatiles.payload.extend_from_slice(&metatile);

        let attr = (COVERED_LAYER_TYPE_BITS | u16::from(special_behavior)).to_le_bytes();
        let attrs = entries
            .iter_mut()
            .find(|e| e.id == "tileset/general/metatile-attributes")
            .expect("the general fixture always fabricates its own metatile-attributes entry");
        attrs.payload.extend_from_slice(&attr);

        assert!(
            sx < width && sy < height,
            "special tile ({sx}, {sy}) must lie inside the {width}x{height} fixture"
        );
        let metatile_id = u16::try_from(index + usize::from(FIRST_SPECIAL_METATILE_ID))
            .expect("a fixture never needs 65k special tiles");
        let cell = assets::MetatileCell {
            metatile_id,
            collision: 0,
            elevation: WALKABLE_ELEVATION,
        }
        .pack();
        let grid = entries
            .iter_mut()
            .find(|e| e.id == "layout/map_test/map")
            .expect("the general fixture always fabricates its own layout entry");
        let idx = (usize::from(sy) * usize::from(width) + usize::from(sx)) * 2;
        grid.payload[idx..idx + 2].copy_from_slice(&cell.to_le_bytes());
    }

    entries
}

/// One frame per entry of every animated region [`super::tileset_anims`]
/// declares for `general`: `AnimatedTileset::load` rejects a frame whose
/// packed length disagrees with its region's declared tile count.
fn push_general_anim_frames(entries: &mut Vec<Entry>) {
    for (anim, frame_count, tiles) in [
        ("flower", 3u8, 4u32),
        ("water", 8, 30),
        ("sand_water_edge", 7, 10),
        ("waterfall", 4, 6),
        ("land_water_edge", 4, 10),
    ] {
        for n in 0..frame_count {
            entries.push(Entry {
                id: format!("tileset/general/anim/{anim}/{n}"),
                kind_tag: IMAGE_KIND_TAG,
                meta: image_meta(8, 8 * tiles, 4),
                payload: vec![GROUND_PALETTE_INDEX; 8 * 8 * tiles as usize],
            });
        }
    }
}

/// The sprite palettes `OverworldScene::from_pack` loads unconditionally --
/// the four generic `npc_1..4` banks and the other playable protagonist's
/// own (see `npc::build_combined_palette`) -- as empty placeholders, so
/// these lookups succeed regardless of whether a fixture's object events
/// reference them. This fixture's player is Brendan, so the "other
/// protagonist" bank is May's.
fn push_unconditional_sprite_palettes(entries: &mut Vec<Entry>) {
    let mut placeholder = |id: String| {
        entries.push(Entry {
            id,
            kind_tag: PALETTE_KIND_TAG,
            meta: 0u16.to_le_bytes().to_vec(),
            payload: vec![],
        });
    };
    for n in 1..=4u8 {
        placeholder(format!("sprite/palette/npc_{n}"));
    }
    placeholder("sprite/palette/may".into());
}

static NO_OBJECT_EVENTS: assets::MapEvents = assets::MapEvents {
    id: SYNTHETIC_ROOM_MAP,
    shared_events_map: None,
    object_events: &[],
    warp_events: &[],
    coord_events: &[],
    bg_events: &[],
};

/// An [`super::OverworldScene`] over a freshly written, then removed,
/// synthetic pack: a `width` x `height` room of one uniform opaque
/// metatile, Brendan's sprite, and no object events.
///
/// `pub(crate)` so `crate::flow::overworld_phase`'s headless tests can build
/// an `OverworldPhase` around one without a real pack.
pub(crate) fn synthetic_scene(width: u16, height: u16) -> super::OverworldScene {
    synthetic_scene_result(
        synthetic_overworld_pack_bytes(width, height),
        "gTileset_General",
        width,
        height,
    )
    .expect("synthetic pack should decode cleanly")
}

/// [`synthetic_scene`], loaded with `events` instead of no object events,
/// plus an opaque 16x32 people sheet for each of `sprite_paths` so those
/// events' sprites bind and draw.
pub(crate) fn synthetic_scene_with_events(
    width: u16,
    height: u16,
    events: &'static assets::MapEvents,
    sprite_paths: &[&str],
) -> super::OverworldScene {
    let mut entries = synthetic_overworld_pack_entries_for("general", width, height);
    for path in sprite_paths {
        entries.push(Entry {
            id: format!("sprite/{path}"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(144, 32, 8),
            payload: vec![3u8; 144 * 32],
        });
    }
    synthetic_scene_result_with_connections_and_events(
        write_synthetic_pack(entries),
        "gTileset_General",
        width,
        height,
        &[],
        events,
    )
    .expect("synthetic pack with object-event sprites should decode cleanly")
}

/// [`synthetic_scene_with_events`], but each sheet's third (side-facing) 16x32 frame keeps only
/// its left half opaque, so a south-to-west turn changes the painted pixels.
pub(crate) fn synthetic_scene_with_events_and_distinct_side_frame(
    width: u16,
    height: u16,
    events: &'static assets::MapEvents,
    sprite_paths: &[&str],
) -> super::OverworldScene {
    let mut entries = synthetic_overworld_pack_entries_for("general", width, height);
    let payload: Vec<u8> = (0..32usize)
        .flat_map(|_| (0..144usize).map(|x| if x / 16 == 2 && x % 16 >= 8 { 0 } else { 3 }))
        .collect();
    for path in sprite_paths {
        entries.push(Entry {
            id: format!("sprite/{path}"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(144, 32, 8),
            payload: payload.clone(),
        });
    }
    synthetic_scene_result_with_connections_and_events(
        write_synthetic_pack(entries),
        "gTileset_General",
        width,
        height,
        &[],
        events,
    )
    .expect("synthetic pack with object-event sprites should decode cleanly")
}

/// [`synthetic_scene`], but the cell at `special_pos` is a second, distinct
/// metatile with `special_behavior` instead of ordinary ground
/// (`MB_NORMAL`); otherwise identical: fully walkable, uniform elevation
/// throughout.
///
/// No bundled real map can exercise a legal step into an arrow-warp tile's
/// own direction: every arrow tile this port's data reaches has that
/// direction's neighboring cell impassable.
pub(crate) fn synthetic_scene_with_special_tile(
    width: u16,
    height: u16,
    special_pos: (u16, u16),
    special_behavior: u8,
) -> super::OverworldScene {
    synthetic_scene_with_special_tiles(width, height, &[(special_pos, special_behavior)])
}

/// [`synthetic_scene_with_special_tile`] for more than one tile: each entry
/// gets its own metatile id and behavior, everything else stays the uniform
/// walkable fixture.
///
/// A land-encounter tile and a door-shaped warp tile coexisting on one map
/// drives upstream's `ProcessPlayerFieldInput` precedence
/// (`field_control_avatar.c:155-172`) through a real `OverworldPhase::step`,
/// which no single-behavior fixture can express.
pub(crate) fn synthetic_scene_with_special_tiles(
    width: u16,
    height: u16,
    specials: &[((u16, u16), u8)],
) -> super::OverworldScene {
    synthetic_scene_result(
        write_synthetic_pack(synthetic_overworld_pack_entries_with_special_tiles(
            width, height, specials,
        )),
        "gTileset_General",
        width,
        height,
    )
    .expect("synthetic pack with special tiles should decode cleanly")
}

/// [`synthetic_scene`], but the cell at `pos` carries `elevation` instead of
/// the fixture's uniform ground elevation.
pub(crate) fn synthetic_scene_with_cell_elevation(
    width: u16,
    height: u16,
    pos: (u16, u16),
    elevation: u8,
) -> super::OverworldScene {
    synthetic_scene_with_cell_elevations(width, height, &[(pos, elevation)])
}

/// [`synthetic_scene`], but each listed cell carries its own elevation instead
/// of the fixture's uniform ground elevation.
pub(crate) fn synthetic_scene_with_cell_elevations(
    width: u16,
    height: u16,
    cells: &[((u16, u16), u8)],
) -> super::OverworldScene {
    let mut entries = synthetic_overworld_pack_entries_for("general", width, height);
    let grid = entries
        .iter_mut()
        .find(|e| e.id == "layout/map_test/map")
        .expect("the general fixture always fabricates its own layout entry");
    for &(pos, elevation) in cells {
        assert!(
            pos.0 < width && pos.1 < height,
            "elevated tile {pos:?} must lie inside the {width}x{height} fixture"
        );
        let cell = assets::MetatileCell {
            metatile_id: 0,
            collision: 0,
            elevation,
        }
        .pack();
        let idx = (usize::from(pos.1) * usize::from(width) + usize::from(pos.0)) * 2;
        grid.payload[idx..idx + 2].copy_from_slice(&cell.to_le_bytes());
    }
    synthetic_scene_result(
        write_synthetic_pack(entries),
        "gTileset_General",
        width,
        height,
    )
    .expect("synthetic pack with elevated cells should decode cleanly")
}

pub(crate) fn synthetic_scene_with_special_tiles_at_elevations(
    width: u16,
    height: u16,
    specials: &[((u16, u16), u8, u8)],
) -> super::OverworldScene {
    synthetic_scene_result(
        write_synthetic_pack(special_tile_entries_at_elevations(width, height, specials)),
        "gTileset_General",
        width,
        height,
    )
    .expect("synthetic pack with elevated special tiles should decode cleanly")
}

/// The pack entries behind [`synthetic_scene_with_special_tiles_at_elevations`].
fn special_tile_entries_at_elevations(
    width: u16,
    height: u16,
    specials: &[((u16, u16), u8, u8)],
) -> Vec<Entry> {
    let behaviors: Vec<((u16, u16), u8)> = specials
        .iter()
        .map(|&(pos, behavior, _)| (pos, behavior))
        .collect();
    let mut entries =
        synthetic_overworld_pack_entries_with_special_tiles(width, height, &behaviors);
    for (index, &((sx, sy), _, elevation)) in specials.iter().enumerate() {
        let metatile_id = u16::try_from(index + usize::from(FIRST_SPECIAL_METATILE_ID))
            .expect("a fixture never needs 65k special tiles");
        let cell = assets::MetatileCell {
            metatile_id,
            collision: 0,
            elevation,
        }
        .pack();
        let grid = entries
            .iter_mut()
            .find(|e| e.id == "layout/map_test/map")
            .expect("the general fixture always fabricates its own layout entry");
        let idx = (usize::from(sy) * usize::from(width) + usize::from(sx)) * 2;
        grid.payload[idx..idx + 2].copy_from_slice(&cell.to_le_bytes());
    }
    entries
}

/// The palette index each cell of the synthetic tall-grass sheet is filled
/// with, so a composed pixel names the cell it came from.
pub(crate) const TALL_GRASS_CELL_PIXELS: [u8; 5] = [11, 12, 13, 14, 15];

/// The colour [`TALL_GRASS_CELL_PIXELS`]' index takes in the synthetic
/// `field-effect/palette/general_1`, one distinct colour per cell.
pub(crate) const TALL_GRASS_CELL_COLORS: [u16; 5] = [0x03E0, 0x03FF, 0x7FE0, 0x7C1F, 0x7FFF];

/// The synthetic tall-grass sheet and palette entries.
fn tall_grass_entries() -> [Entry; 2] {
    let row: Vec<u8> = TALL_GRASS_CELL_PIXELS
        .iter()
        .flat_map(|&pixel| [pixel; 16])
        .collect();
    let image = Entry {
        id: "field-effect/image/tall_grass".into(),
        kind_tag: IMAGE_KIND_TAG,
        meta: image_meta(80, 16, 8),
        payload: row.repeat(16),
    };
    let mut palette = vec![0u8; usize::from(SPRITE_PALETTE_COLOR_COUNT) * 2];
    for (pixel, color) in TALL_GRASS_CELL_PIXELS.iter().zip(TALL_GRASS_CELL_COLORS) {
        let at = usize::from(*pixel) * 2;
        palette[at..at + 2].copy_from_slice(&color.to_le_bytes());
    }
    let palette = Entry {
        id: "field-effect/palette/general_1".into(),
        kind_tag: PALETTE_KIND_TAG,
        meta: SPRITE_PALETTE_COLOR_COUNT.to_le_bytes().to_vec(),
        payload: palette,
    };
    [image, palette]
}

/// [`synthetic_scene_with_tall_grass_sprites`], loaded with `events` and an
/// opaque people sheet for each of `sprite_paths`.
pub(crate) fn synthetic_scene_with_tall_grass_sprites_and_events(
    width: u16,
    height: u16,
    specials: &[((u16, u16), u8, u8)],
    events: &'static assets::MapEvents,
    sprite_paths: &[&str],
) -> super::OverworldScene {
    let mut entries = special_tile_entries_at_elevations(width, height, specials);
    entries.extend(tall_grass_entries());
    for path in sprite_paths {
        let (width, height) = synthetic_sheet_dimensions(path);
        entries.push(Entry {
            id: format!("sprite/{path}"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(width, height, 8),
            payload: vec![3u8; usize::try_from(width * height).unwrap()],
        });
    }
    synthetic_scene_result_with_connections_and_events(
        write_synthetic_pack(entries),
        "gTileset_General",
        width,
        height,
        &[],
        events,
    )
    .expect("synthetic pack should decode cleanly")
}

/// [`synthetic_scene_with_special_tiles_at_elevations`] over a pack that also
/// carries the tall-grass field-effect sheet and palette.
pub(crate) fn synthetic_scene_with_tall_grass_sprites(
    width: u16,
    height: u16,
    specials: &[((u16, u16), u8, u8)],
) -> super::OverworldScene {
    let mut entries = special_tile_entries_at_elevations(width, height, specials);
    entries.extend(tall_grass_entries());
    synthetic_scene_result(
        write_synthetic_pack(entries),
        "gTileset_General",
        width,
        height,
    )
    .expect("synthetic pack with the tall-grass sheet should decode cleanly")
}

/// [`synthetic_scene`]'s fallible core, parameterized on the pack bytes and
/// the layout's tileset symbol, so a test can assert on rejection errors and
/// on non-`general` fixtures too.
pub(super) fn synthetic_scene_result(
    pack_bytes: Vec<u8>,
    tileset_symbol: &'static str,
    width: u16,
    height: u16,
) -> Result<super::OverworldScene, OverworldSceneError> {
    synthetic_scene_result_with_connections(pack_bytes, tileset_symbol, width, height, &[])
}

/// [`synthetic_scene_result`], with `connections` threaded onto the
/// synthetic room's [`assets::MapHeader`]. A connection's `target` still
/// resolves against the real generated `assets::MapHeaderTable`/
/// `assets::LayoutTable` -- there is no synthetic map-table stand-in -- so a
/// target must be a real bundled `MapId` whose pack entry `pack_bytes` also
/// supplies.
pub(super) fn synthetic_scene_result_with_connections(
    pack_bytes: Vec<u8>,
    tileset_symbol: &'static str,
    width: u16,
    height: u16,
    connections: &'static [assets::MapConnection],
) -> Result<super::OverworldScene, OverworldSceneError> {
    synthetic_scene_result_with_connections_and_events(
        pack_bytes,
        tileset_symbol,
        width,
        height,
        connections,
        &NO_OBJECT_EVENTS,
    )
}

/// [`synthetic_scene_result_with_connections`], with `events` -- rather than
/// the always-empty [`NO_OBJECT_EVENTS`] -- threaded into
/// `super::OverworldScene::from_pack`, so a test can exercise NPC rendering
/// over a synthetic pack instead of needing a real one.
pub(super) fn synthetic_scene_result_with_connections_and_events(
    pack_bytes: Vec<u8>,
    tileset_symbol: &'static str,
    width: u16,
    height: u16,
    connections: &'static [assets::MapConnection],
    events: &'static assets::MapEvents,
) -> Result<super::OverworldScene, OverworldSceneError> {
    // pid + thread id keep concurrently-running tests' scratch packs from
    // colliding on the same path.
    let path = scene_scratch_pack_path();
    write_scratch_exclusive(&path, pack_bytes);
    let pack = AssetPack::load(&path).unwrap();
    let layout = MapLayout {
        id: LayoutId("LAYOUT_MAP_TEST"),
        name: "MapTest",
        width,
        height,
        primary_tileset: tileset_symbol,
        secondary_tileset: tileset_symbol,
    };
    let header = assets::MapHeader {
        id: events.id,
        group: 0,
        num: 0,
        name: "MapTest",
        layout: LayoutId("LAYOUT_MAP_TEST"),
        music: assets::MusicId(0),
        region_map_section: assets::RegionMapSectionId("MAPSEC_NONE"),
        requires_flash: false,
        weather: assets::Weather::None,
        map_type: assets::MapType::Route,
        allow_bike: true,
        allow_escape: true,
        allow_run: true,
        show_name: false,
        battle_scene: assets::BattleScene::Normal,
        map_scripts: None,
        connections,
    };
    let scene = super::OverworldScene::from_pack(
        &pack,
        &header,
        &layout,
        super::PlayerCharacter::Brendan,
        events,
        &engine::event_data::EventData::new(),
    );
    let _ = std::fs::remove_file(path);
    scene
}

/// Writes a synthetic pack at `path` that loads the *real* bundled
/// `MAP_OLDALE_TOWN` header and layout (`general`/`petalburg`, 20x20) through
/// [`super::load_room_from_source`], with an opaque people sheet for each of
/// `sprite_paths`, so a phase test can complete a real map transition.
pub(crate) fn write_oldale_layout_pack(path: &std::path::Path, sprite_paths: &[&str]) {
    let mut entries: Vec<Entry> = synthetic_overworld_pack_entries_for("general", 20, 20)
        .into_iter()
        .map(|mut e| {
            if e.id == "layout/map_test/map" {
                e.id = "layout/oldale_town/map".into();
            } else if e.id == "layout/map_test/border" {
                e.id = "layout/oldale_town/border".into();
            }
            e
        })
        .collect();
    entries.extend(
        synthetic_overworld_pack_entries_for("petalburg", 20, 20)
            .into_iter()
            .filter(|e| e.id.starts_with("tileset/petalburg/")),
    );
    for sprite in sprite_paths {
        let (width, height) = synthetic_sheet_dimensions(sprite);
        entries.push(Entry {
            id: format!("sprite/{sprite}"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(width, height, 8),
            payload: vec![3u8; usize::try_from(width * height).unwrap()],
        });
    }
    write_scratch_exclusive(path, write_synthetic_pack(entries));
}

/// The pixel size of the real sheet a fixture sprite path stands for: nine
/// 16x32 frames for a people sheet, except the 16x16 Birch's bag and the
/// nine-frame 32x32 Zigzagoon.
fn synthetic_sheet_dimensions(sprite_path: &str) -> (u32, u32) {
    match sprite_path {
        "misc/birchs_bag" | "misc/item_ball" => (16, 16),
        "pokemon/enemy_zigzagoon" => (288, 32),
        _ => (144, 32),
    }
}

/// Writes a synthetic pack at `path` that loads the *real* bundled
/// `MAP_ROUTE101` and `MAP_OLDALE_TOWN` headers and layouts (both
/// `general`/`petalburg`, 20x20, joined by an offset-0 north/south
/// connection) through [`super::load_room_from_source`], with each of
/// `oldale_specials` a distinct metatile carrying its own behavior on
/// Oldale's grid, and an opaque people sheet for each of `sprite_paths`.
///
/// Both layouts share the one `general` attribute table, so a phase test can
/// cross the real connection, through `OverworldPhase::cross_connection`,
/// onto a behaviour-bearing landing tile.
pub(crate) fn write_route101_oldale_layout_pack(
    path: &std::path::Path,
    oldale_specials: &[((u16, u16), u8)],
    sprite_paths: &[&str],
) {
    write_route101_oldale_layout_pack_with(path, oldale_specials, sprite_paths, false);
}

/// [`write_route101_oldale_layout_pack`], and the tall-grass sheet and palette
/// too when `with_tall_grass`.
pub(crate) fn write_route101_oldale_layout_pack_with(
    path: &std::path::Path,
    oldale_specials: &[((u16, u16), u8)],
    sprite_paths: &[&str],
    with_tall_grass: bool,
) {
    write_route101_oldale_layout_pack_with_route101_elevations(
        path,
        oldale_specials,
        sprite_paths,
        with_tall_grass,
        &[],
    );
}

/// [`write_route101_oldale_layout_pack_with`], with each of `route101_elevations` setting its
/// cell's elevation on Route 101's 20x20 grid, so Oldale's backup band reads a different
/// elevation than the ground the departed scene stood on.
pub(crate) fn write_route101_oldale_layout_pack_with_route101_elevations(
    path: &std::path::Path,
    oldale_specials: &[((u16, u16), u8)],
    sprite_paths: &[&str],
    with_tall_grass: bool,
    route101_elevations: &[((u16, u16), u8)],
) {
    let mut entries = route101_oldale_entries(oldale_specials, sprite_paths, with_tall_grass);
    let route101_grid = entries
        .iter_mut()
        .find(|e| e.id == "layout/route101/map")
        .expect("the Route 101 grid was just added");
    for &((x, y), elevation) in route101_elevations {
        assert!(
            x < 20 && y < 20,
            "elevated tile ({x}, {y}) must lie inside Route 101's 20x20 grid"
        );
        let cell = assets::MetatileCell {
            metatile_id: 0,
            collision: 0,
            elevation,
        }
        .pack();
        let idx = (usize::from(y) * 20 + usize::from(x)) * 2;
        route101_grid.payload[idx..idx + 2].copy_from_slice(&cell.to_le_bytes());
    }
    write_scratch_exclusive(path, write_synthetic_pack(entries));
}

/// The bytes of [`write_route101_oldale_layout_pack_with`]'s pack (with the tall-grass sheet) where
/// Route 101's cells at `route101_grass` hold the metatile Oldale's tileset decodes as
/// `MB_TALL_GRASS`, so the same tiles read as tall grass from Oldale's connected band. The caller
/// claims a scratch file for the bytes.
pub(crate) fn route101_oldale_pack_bytes_with_route101_grass(
    oldale_specials: &[((u16, u16), u8)],
    route101_grass: &[(u16, u16)],
    sprite_paths: &[&str],
) -> Vec<u8> {
    // The grass metatile follows `oldale_specials`' own, and sits on Oldale's `(0, 0)`.
    let grass_metatile = FIRST_SPECIAL_METATILE_ID
        + u16::try_from(oldale_specials.len()).expect("a fixture has few special tiles");
    let specials: Vec<_> = oldale_specials
        .iter()
        .copied()
        .chain([((0, 0), engine::overworld::metatile_behavior::MB_TALL_GRASS)])
        .collect();
    let mut entries = route101_oldale_entries(&specials, sprite_paths, true);
    let grid = entries
        .iter_mut()
        .find(|e| e.id == "layout/route101/map")
        .expect("the fixture carries Route 101's layout");
    let cell = assets::MetatileCell {
        metatile_id: grass_metatile,
        collision: 0,
        elevation: WALKABLE_ELEVATION,
    }
    .pack();
    for &(x, y) in route101_grass {
        let idx = (usize::from(y) * 20 + usize::from(x)) * 2;
        grid.payload[idx..idx + 2].copy_from_slice(&cell.to_le_bytes());
    }
    write_synthetic_pack(entries)
}

fn route101_oldale_entries(
    oldale_specials: &[((u16, u16), u8)],
    sprite_paths: &[&str],
    with_tall_grass: bool,
) -> Vec<Entry> {
    let rename = |mut e: Entry, layout: &str| {
        if e.id == "layout/map_test/map" {
            e.id = format!("layout/{layout}/map");
        } else if e.id == "layout/map_test/border" {
            e.id = format!("layout/{layout}/border");
        }
        e
    };
    let mut entries: Vec<Entry> =
        synthetic_overworld_pack_entries_with_special_tiles(20, 20, oldale_specials)
            .into_iter()
            .map(|e| rename(e, "oldale_town"))
            .collect();
    entries.extend(
        synthetic_overworld_pack_entries_for("general", 20, 20)
            .into_iter()
            .filter(|e| e.id.starts_with("layout/map_test/"))
            .map(|e| rename(e, "route101")),
    );
    entries.extend(
        synthetic_overworld_pack_entries_for("petalburg", 20, 20)
            .into_iter()
            .filter(|e| e.id.starts_with("tileset/petalburg/")),
    );
    for sprite in sprite_paths {
        let (width, height) = synthetic_sheet_dimensions(sprite);
        entries.push(Entry {
            id: format!("sprite/{sprite}"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(width, height, 8),
            payload: vec![3u8; usize::try_from(width * height).unwrap()],
        });
    }
    entries.push(Entry {
        id: "sprite/palette/enemy_zigzagoon".into(),
        kind_tag: PALETTE_KIND_TAG,
        meta: 0u16.to_le_bytes().to_vec(),
        payload: vec![],
    });
    if with_tall_grass {
        entries.extend(tall_grass_entries());
    }
    entries
}

/// Writes a synthetic pack at `path` that loads the *real* bundled
/// `MAP_LITTLEROOT_TOWN_PROFESSOR_BIRCHS_LAB` header and layout (`building`
/// over `lab`, 13x13) through [`super::load_room_from_source`], with the two
/// `tv_turned_on` frames the `building` primary tileset animates, and an
/// opaque sheet for each of `sprite_paths`, so a phase test can complete the
/// first-battle conclusion's warp without an extracted pack.
pub(crate) fn write_birchs_lab_layout_pack(path: &std::path::Path, sprite_paths: &[&str]) {
    let mut entries: Vec<Entry> = synthetic_overworld_pack_entries_for("building", 13, 13)
        .into_iter()
        .map(|mut e| {
            if e.id == "layout/map_test/map" {
                e.id = "layout/littleroot_town_professor_birchs_lab/map".into();
            } else if e.id == "layout/map_test/border" {
                e.id = "layout/littleroot_town_professor_birchs_lab/border".into();
            }
            e
        })
        .collect();
    entries.extend(
        synthetic_overworld_pack_entries_for("lab", 13, 13)
            .into_iter()
            .filter(|e| e.id.starts_with("tileset/lab/")),
    );
    for n in 0..2u8 {
        entries.push(Entry {
            id: format!("tileset/building/anim/tv_turned_on/{n}"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(8, 8 * 4, 4),
            payload: vec![GROUND_PALETTE_INDEX; 8 * 8 * 4],
        });
    }
    for sprite in sprite_paths {
        let (width, height) = synthetic_sheet_dimensions(sprite);
        entries.push(Entry {
            id: format!("sprite/{sprite}"),
            kind_tag: IMAGE_KIND_TAG,
            meta: image_meta(width, height, 8),
            payload: vec![3u8; usize::try_from(width * height).unwrap()],
        });
    }
    write_scratch_exclusive(path, write_synthetic_pack(entries));
}

/// The people and item sheets Birch's lab's visible object events draw
/// (`MAP_LITTLEROOT_TOWN_PROFESSOR_BIRCHS_LAB`: scientist, Birch, starter
/// balls; the rival's variable graphic stays undrawn while its var is 0).
const BIRCHS_LAB_SPRITES: [&str; 3] = ["scientist_1", "prof_birch", "misc/item_ball"];

/// A scratch pack file that lets `MAP_LITTLEROOT_TOWN_PROFESSOR_BIRCHS_LAB`
/// load ([`write_birchs_lab_layout_pack`]), removed on drop. Hand
/// [`Self::source`] to a phase so a warp into the lab succeeds without an
/// extracted pack.
pub(crate) struct BirchsLabPack {
    path: std::path::PathBuf,
}

impl BirchsLabPack {
    pub(crate) fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pokeemerald-rs-birchs-lab-{}-{}.pack",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        write_birchs_lab_layout_pack(&path, &BIRCHS_LAB_SPRITES);
        Self { path }
    }

    pub(crate) fn source(&self) -> crate::pack_source::PackSource {
        crate::pack_source::PackSource::Explicit(self.path.as_path().into())
    }
}

impl Drop for BirchsLabPack {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A pack whose door table gives each of `metatiles` a one-tile door drawn
/// from one invented 16x96 sheet of three frames; no map data. An empty list
/// is a valid, empty table.
pub(crate) fn synthetic_door_pack(metatiles: &[u16]) -> AssetPack {
    let records = metatiles
        .iter()
        .map(|metatile| assets::DoorAnimationRecord {
            metatile: *metatile,
            sound: assets::DoorSound::Normal,
            size: assets::DoorSize::OneTile,
            palette_slots: [0; assets::DOOR_PALETTE_SLOTS],
            sheet: "door".to_owned(),
        })
        .collect();
    let sheet_pixels = (0..96usize)
        .flat_map(|y| (0..16).map(move |_| u8::try_from(1 + y / 32).expect("three frames")))
        .collect();
    let path = std::env::temp_dir().join(format!(
        "pokeemerald-rs-door-arrival-test-{}-{:?}.pack",
        std::process::id(),
        std::thread::current().id()
    ));
    write_scratch_exclusive(
        &path,
        write_synthetic_pack(vec![
            Entry {
                id: "door-animation/table".to_owned(),
                kind_tag: RAW_KIND_TAG,
                meta: vec![],
                payload: assets::DoorAnimationTable::new(records)
                    .expect("the invented table is valid")
                    .encode(),
            },
            Entry {
                id: "door-animation/image/door".to_owned(),
                kind_tag: IMAGE_KIND_TAG,
                meta: image_meta(16, 96, 4),
                payload: sheet_pixels,
            },
        ]),
    );
    let pack = AssetPack::load(&path).expect("the door pack loads");
    let _ = std::fs::remove_file(path);
    pack
}
