//! Camera-following metatile composition for the overworld backgrounds.
//!
//! Raw metatile screen entries address the fixed tile slots established by
//! `CopyPrimaryTilesetToVram` and `CopySecondaryTilesetToVram`
//! (`pokeemerald/src/fieldmap.c`): primary tiles occupy the first 512 slots and
//! secondary tiles begin at slot 512 even when the primary image is shorter.

use assets::{
    BorderGrid, Direction as ConnectionDirection, ImageRef, LayoutGrid, MetatileAttributeTable,
    MetatileCell, MetatileLayerType, PaletteRef,
};
use engine::overworld::{Direction, PlayerState, NUM_METATILES_IN_PRIMARY};
use rendering::{Bgr555, BitDepth, Palette, ScreenEntry, Tilemap};

use super::{
    fill_palette_bank, pack_4bpp_region, OverworldSceneError, METATILE_PX, PAD, PLAYER_VIEW_COL,
    PLAYER_VIEW_ROW, RESTING_SCROLL_ROW, RESTING_SCROLL_Y, VIEW_COLS, VIEW_ROWS,
};

/// Fixed primary-tileset slot count from `include/fieldmap.h`.
///
/// This counts raw tiles, unlike the numerically equal
/// [`NUM_METATILES_IN_PRIMARY`].
pub(super) const NUM_TILES_IN_PRIMARY: usize = 512;

const TILES_PER_METATILE: usize = 8;
const METATILE_ENTRY_BYTES: usize = TILES_PER_METATILE * 2;
const SCREEN_ENTRY_TILE_CAPACITY: usize = 1 << 10;

const PRIMARY_PALETTE_BANKS: usize = 6;
const WORLD_PALETTE_BANKS: usize = 13;

const ROW_MAJOR_TILEMAP_DIMENSION_LIMIT: i32 = 32;
const _: () = assert!((VIEW_COLS + PAD) * 2 <= ROW_MAJOR_TILEMAP_DIMENSION_LIMIT);
const _: () =
    assert!((VIEW_ROWS + PAD + RESTING_SCROLL_ROW) * 2 <= ROW_MAJOR_TILEMAP_DIMENSION_LIMIT);

pub(super) const TOP_BG_INDEX: u8 = 1;
pub(super) const TOP_PRIORITY: u8 = 1;
pub(super) const MIDDLE_BG_INDEX: u8 = 2;
pub(super) const MIDDLE_PRIORITY: u8 = 2;
pub(super) const BOTTOM_BG_INDEX: u8 = 3;
pub(super) const BOTTOM_PRIORITY: u8 = 3;

/// Packs primary tiles into their fixed slot range, then appends secondary
/// tiles without rebasing their raw screen entries.
///
/// The returned bytes stay packed so tileset animation can patch them before
/// decoding. The returned tile index is an appended transparent fallback, or
/// tile zero when the 10-bit screen-entry index space is full.
///
/// # Errors
///
/// See [`pack_4bpp_region`].
pub(super) fn combined_world_tileset(
    primary: ImageRef<'_>,
    secondary: ImageRef<'_>,
) -> Result<(Vec<u8>, u16), OverworldSceneError> {
    let tile_bytes = BitDepth::Bpp4.tile_byte_len();

    let mut bytes = pack_4bpp_region(
        "tileset/primary",
        primary,
        0,
        0,
        primary.width as usize,
        primary.height as usize,
    )?;
    bytes.resize(NUM_TILES_IN_PRIMARY * tile_bytes, 0);
    bytes.extend(pack_4bpp_region(
        "tileset/secondary",
        secondary,
        0,
        0,
        secondary.width as usize,
        secondary.height as usize,
    )?);

    let combined_tile_count = bytes.len() / tile_bytes;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the tile count is below the 10-bit screen-entry capacity"
    )]
    let blank_tile_index = if combined_tile_count < SCREEN_ENTRY_TILE_CAPACITY {
        bytes.extend(std::iter::repeat_n(0u8, tile_bytes));
        combined_tile_count as u16
    } else {
        0
    };

    Ok((bytes, blank_tile_index))
}

/// Combines primary palette banks 0–5 with secondary banks 6–12, matching
/// `LoadTilesetPalette` (`pokeemerald/src/fieldmap.c`), which also
/// force-writes `RGB_BLACK` over global color 0 for a primary tileset
/// regardless of its own source color there.
pub(super) fn combined_world_palette(
    primary: &[PaletteRef<'_>; 16],
    secondary: &[PaletteRef<'_>; 16],
) -> Palette {
    let mut colors = [Bgr555::default(); Palette::LEN];
    for (bank, palette) in primary.iter().enumerate().take(PRIMARY_PALETTE_BANKS) {
        fill_palette_bank(&mut colors, bank, *palette);
    }
    for (bank, palette) in secondary
        .iter()
        .enumerate()
        .take(WORLD_PALETTE_BANKS)
        .skip(PRIMARY_PALETTE_BANKS)
    {
        fill_palette_bank(&mut colors, bank, *palette);
    }
    colors[0] = Bgr555::default();
    Palette::new(colors)
}

const MAP_OFFSET: i32 = 7;
const MAP_OFFSET_W: i32 = MAP_OFFSET * 2 + 1;
const MAP_OFFSET_H: i32 = MAP_OFFSET * 2;
const BACKUP_MAP_MIN: i32 = -MAP_OFFSET;
const BACKUP_MAP_MAX_PAST_EAST: i32 = MAP_OFFSET_W - 1 - MAP_OFFSET;
const BACKUP_MAP_MAX_PAST_SOUTH: i32 = MAP_OFFSET_H - 1 - MAP_OFFSET;

/// Tests the asymmetric area backed by upstream's `gBackupMapLayout`.
///
/// Its odd width reaches one cell farther east than its even height reaches
/// south (`InitMapLayoutData`, `pokeemerald/src/fieldmap.c`).
pub(super) fn within_backup_map_band(width: u16, height: u16, x: i64, y: i64) -> bool {
    (i64::from(BACKUP_MAP_MIN)..=i64::from(width) + i64::from(BACKUP_MAP_MAX_PAST_EAST))
        .contains(&x)
        && (i64::from(BACKUP_MAP_MIN)..=i64::from(height) + i64::from(BACKUP_MAP_MAX_PAST_SOUTH))
            .contains(&y)
}

/// A connected layout positioned relative to the active layout.
pub(super) struct ConnectionView<'a> {
    pub(super) direction: ConnectionDirection,
    pub(super) offset: i32,
    pub(super) grid: LayoutGrid<'a>,
}

/// Resolves the last declared connection that covers an out-of-bounds cell.
///
/// Declaration order and the backup-map depth limit reproduce the overwrite
/// behavior of `InitBackupMapLayoutConnections` in
/// `pokeemerald/src/fieldmap.c`.
fn connected_cell_at(
    connections: &[ConnectionView<'_>],
    width: u16,
    height: u16,
    x: impl Into<i64>,
    y: impl Into<i64>,
) -> Option<MetatileCell> {
    let (x, y) = (x.into(), y.into());
    if !within_backup_map_band(width, height, x, y) {
        return None;
    }

    connections
        .iter()
        .filter_map(|connection| {
            let offset = i64::from(connection.offset);
            let (target_x, target_y) = match connection.direction {
                ConnectionDirection::South if y >= i64::from(height) => {
                    (x - offset, y - i64::from(height))
                }
                ConnectionDirection::North if y < 0 => {
                    (x - offset, i64::from(connection.grid.height()) + y)
                }
                ConnectionDirection::West if x < 0 => {
                    (i64::from(connection.grid.width()) + x, y - offset)
                }
                ConnectionDirection::East if x >= i64::from(width) => {
                    (x - i64::from(width), y - offset)
                }
                _ => return None,
            };
            let target_x = u16::try_from(target_x).ok()?;
            let target_y = u16::try_from(target_y).ok()?;
            connection.grid.cell_at(target_x, target_y)
        })
        .next_back()
}

/// Reduces a widened backup-map coordinate to its border repeat phase.
fn border_parity(backup_map_coordinate: i64) -> i32 {
    i32::try_from(backup_map_coordinate.rem_euclid(2)).expect("a remainder of two fits in i32")
}

/// Resolves the active grid, the last matching connection, then the border.
fn cell_at(
    grid: &LayoutGrid<'_>,
    border: &BorderGrid<'_>,
    connections: &[ConnectionView<'_>],
    x: impl Into<i64>,
    y: impl Into<i64>,
) -> MetatileCell {
    let (x, y) = (x.into(), y.into());
    if let (Ok(ux), Ok(uy)) = (u16::try_from(x), u16::try_from(y)) {
        if let Some(cell) = grid.cell_at(ux, uy) {
            return cell;
        }
    }
    if let Some(cell) = connected_cell_at(connections, grid.width(), grid.height(), x, y) {
        return cell;
    }
    // The border repeats with period two, so only the parity of the widened
    // backup-map coordinate matters; reduce it before narrowing to `i32`.
    let backup_map_x = border_parity(x + i64::from(MAP_OFFSET));
    let backup_map_y = border_parity(y + i64::from(MAP_OFFSET));
    border.cell_at(backup_map_x, backup_map_y)
}

fn metatile_layers(
    metatile_id: u16,
    primary_metatiles: &[u8],
    secondary_metatiles: &[u8],
    primary_attrs: &MetatileAttributeTable<'_>,
    secondary_attrs: &MetatileAttributeTable<'_>,
) -> Option<([ScreenEntry; TILES_PER_METATILE], MetatileLayerType)> {
    let (bytes, attrs, local_id) = if metatile_id < NUM_METATILES_IN_PRIMARY {
        (primary_metatiles, primary_attrs, metatile_id)
    } else {
        (
            secondary_metatiles,
            secondary_attrs,
            metatile_id - NUM_METATILES_IN_PRIMARY,
        )
    };
    let layer_type = attrs.attribute_at(local_id)?.ok()?.layer_type;
    let offset = usize::from(local_id) * METATILE_ENTRY_BYTES;
    let raw = bytes.get(offset..offset + METATILE_ENTRY_BYTES)?;
    let mut entries = [ScreenEntry::new(0, false, false, 0); TILES_PER_METATILE];
    for (entry, chunk) in entries.iter_mut().zip(raw.chunks_exact(2)) {
        *entry = ScreenEntry::from_raw(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    Some((entries, layer_type))
}

type MetatileQuad = [ScreenEntry; 4];

/// `DrawMetatile`'s fixed BG3 screen entry for a `Normal` metatile
/// (`pokeemerald/src/field_camera.c:287-292`).
const NORMAL_BG3_ENTRY: ScreenEntry = ScreenEntry::from_raw(0x3014);

/// Routes a metatile's two halves to bottom, middle, and top backgrounds.
fn route_layers(
    entries: [ScreenEntry; TILES_PER_METATILE],
    layer_type: MetatileLayerType,
    blank: ScreenEntry,
) -> (MetatileQuad, MetatileQuad, MetatileQuad) {
    let bottom_half: MetatileQuad = [entries[0], entries[1], entries[2], entries[3]];
    let top_half: MetatileQuad = [entries[4], entries[5], entries[6], entries[7]];
    match layer_type {
        MetatileLayerType::Split => (bottom_half, [blank; 4], top_half),
        MetatileLayerType::Covered => (bottom_half, top_half, [blank; 4]),
        MetatileLayerType::Normal => ([NORMAL_BG3_ENTRY; 4], bottom_half, top_half),
    }
}

fn write_quad(map: &mut [ScreenEntry], stride: usize, col: usize, row: usize, quad: MetatileQuad) {
    let index = |c: usize, r: usize| r * stride + c;
    map[index(col, row)] = quad[0];
    map[index(col + 1, row)] = quad[1];
    map[index(col, row + 1)] = quad[2];
    map[index(col + 1, row + 1)] = quad[3];
}

/// Returns the remaining signed pixel displacement shared by backgrounds and
/// NPC sprites.
///
/// Reads the step's committed direction rather than facing: upstream derives
/// camera speed from the tracked sprite's measured per-frame displacement, not
/// a separately mutable facing (`pokeemerald/src/event_object_movement.c:2253-2261`,
/// `pokeemerald/src/field_camera.c:332-337`), and `PlayerState::face` can
/// change facing mid-step without touching the active crossing.
///
/// A tile is always [`METATILE_PX`] wide regardless of the active
/// crossing's own frame count, so the pixels already covered scale by
/// `step_progress / transit_duration` -- a dispatched slide crossing
/// (eight frames) starts owing a full metatile and covers two pixels per
/// frame, not one, unlike an ordinary step or a dispatched walk tile
/// (sixteen frames, one pixel per frame). The spin mat's slow exit step
/// covers a pixel on every other update instead.
#[must_use]
pub(super) fn camera_lag_px(player: &PlayerState) -> (i32, i32) {
    let Some(direction) = player.step_direction() else {
        return (0, 0);
    };
    let (dx, dy) = direction.delta();
    let covered_px = if player.transit_walk_slow() {
        // `UpdateWalkSlowAnim` moves a pixel on every even `sTimer`, so `k`
        // updates have covered `ceil(k / 2)` pixels
        // (`event_object_movement.c:8328-8341`).
        (i32::from(player.step_progress()) + 1) / 2
    } else {
        i32::from(player.step_progress()) * METATILE_PX / i32::from(player.transit_duration())
    };
    let lag = METATILE_PX - covered_px;
    (dx * lag, dy * lag)
}

pub(super) struct FrameViewport {
    pub(super) bottom: Tilemap,
    pub(super) middle: Tilemap,
    pub(super) top: Tilemap,
    pub(super) scroll_x: u16,
    pub(super) scroll_y: u16,
}

/// Builds the three background layers and their shared camera scroll.
///
/// Connected cells intentionally resolve through the active map's tilesets,
/// matching `DrawMetatileAt` after `InitBackupMapLayoutConnections` copies raw
/// metatile IDs (`pokeemerald/src/field_camera.c`, `src/fieldmap.c`).
///
/// The vertical scroll always carries [`RESTING_SCROLL_Y`], backed by
/// [`RESTING_SCROLL_ROW`]'s extra metatile south of the crop.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_tilemaps(
    player: &PlayerState,
    grid: &LayoutGrid<'_>,
    border: &BorderGrid<'_>,
    connections: &[ConnectionView<'_>],
    primary_metatiles: &[u8],
    secondary_metatiles: &[u8],
    primary_attrs: &MetatileAttributeTable<'_>,
    secondary_attrs: &MetatileAttributeTable<'_>,
    blank_tile_index: u16,
) -> FrameViewport {
    let (base_x, base_y) = player.position();

    let movement_delta = player.step_direction().map_or((0, 0), Direction::delta);
    let horizontal_step = movement_delta.0;
    let vertical_step = movement_delta.1;

    let west_padding = i32::from(horizontal_step > 0) * PAD;
    let east_padding = i32::from(horizontal_step < 0) * PAD;
    let north_padding = i32::from(vertical_step > 0) * PAD;
    let south_padding = i32::from(vertical_step < 0) * PAD;

    let anchor_x = i64::from(base_x) - i64::from(PLAYER_VIEW_COL) - i64::from(west_padding);
    let anchor_y = i64::from(base_y) - i64::from(PLAYER_VIEW_ROW) - i64::from(north_padding);
    let cols_metatiles = VIEW_COLS + west_padding + east_padding;
    let rows_metatiles = VIEW_ROWS + north_padding + south_padding + RESTING_SCROLL_ROW;
    #[expect(
        clippy::cast_sign_loss,
        reason = "the viewport dimensions plus nonnegative padding are positive"
    )]
    let cols_tiles = (cols_metatiles * 2) as usize;
    #[expect(
        clippy::cast_sign_loss,
        reason = "the viewport dimensions plus nonnegative padding are positive"
    )]
    let rows_tiles = (rows_metatiles * 2) as usize;

    let blank = ScreenEntry::new(blank_tile_index, false, false, 0);
    let cells = cols_tiles * rows_tiles;
    let mut bottom = vec![blank; cells];
    let mut middle = vec![blank; cells];
    let mut top = vec![blank; cells];

    for my in 0..rows_metatiles {
        for mx in 0..cols_metatiles {
            let cell = cell_at(
                grid,
                border,
                connections,
                anchor_x + i64::from(mx),
                anchor_y + i64::from(my),
            );
            let Some((entries, layer_type)) = metatile_layers(
                cell.metatile_id,
                primary_metatiles,
                secondary_metatiles,
                primary_attrs,
                secondary_attrs,
            ) else {
                continue;
            };
            let (bottom_quad, middle_quad, top_quad) = route_layers(entries, layer_type, blank);
            #[expect(clippy::cast_sign_loss, reason = "the loop coordinates begin at zero")]
            let (tile_col, tile_row) = ((mx * 2) as usize, (my * 2) as usize);
            write_quad(&mut bottom, cols_tiles, tile_col, tile_row, bottom_quad);
            write_quad(&mut middle, cols_tiles, tile_col, tile_row, middle_quad);
            write_quad(&mut top, cols_tiles, tile_col, tile_row, top_quad);
        }
    }

    let bottom = Tilemap::new(cols_tiles, rows_tiles, bottom).expect(
        "dimensions are compile-time capped at 32x32 and entries.len() matches by construction",
    );
    let middle = Tilemap::new(cols_tiles, rows_tiles, middle).expect(
        "dimensions are compile-time capped at 32x32 and entries.len() matches by construction",
    );
    let top = Tilemap::new(cols_tiles, rows_tiles, top).expect(
        "dimensions are compile-time capped at 32x32 and entries.len() matches by construction",
    );

    let (lag_x, lag_y) = camera_lag_px(player);
    #[expect(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "padding minus step lag stays within one metatile"
    )]
    let scroll_x = (west_padding * METATILE_PX - lag_x) as u16;
    #[expect(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "the resting baseline plus padding minus step lag stays within two metatiles"
    )]
    let scroll_y = (RESTING_SCROLL_Y + north_padding * METATILE_PX - lag_y) as u16;

    FrameViewport {
        bottom,
        middle,
        top,
        scroll_x,
        scroll_y,
    }
}

#[cfg(test)]
mod tests;
