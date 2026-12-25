//! Pins regular-BG mosaic snapping and the 8bpp per-span prefetch/hold under window spans.

use super::super::{compose_frame_with_effects, BgSlot, FrameEffects};
use super::shared::{
    bg0_spans, bpp4_tile_with_top_left_2x2, empty_sprite_layer, two_tile_gradient_8bpp_fixture,
};
use crate::mosaic::MosaicSize;
use crate::oam::OamEntry;
use crate::palette::{Bgr555, Palette};
use crate::tile::{BitDepth, Tileset};
use crate::tilemap::{ScreenEntry, Tilemap};
use crate::window::WindowConfig;

fn quadrant_bg_fixture() -> (Tileset, Palette, Tilemap) {
    let bytes = bpp4_tile_with_top_left_2x2([[1, 2], [3, 4]]);
    let tileset = Tileset::decode(BitDepth::Bpp4, &bytes).unwrap();
    let mut colors = [Bgr555::default(); Palette::LEN];
    colors[1] = Bgr555::from_channels(1, 0, 0);
    colors[2] = Bgr555::from_channels(2, 0, 0);
    colors[3] = Bgr555::from_channels(3, 0, 0);
    colors[4] = Bgr555::from_channels(4, 0, 0);
    let palette = Palette::new(colors);
    let entries = vec![ScreenEntry::new(0, false, false, 0)];
    let tilemap = Tilemap::new(1, 1, entries).unwrap();
    (tileset, palette, tilemap)
}

#[test]
fn mosaic_snaps_bg_sampling_to_its_block_origin() {
    let (tileset, palette, tilemap) = quadrant_bg_fixture();
    let layer = crate::bg::BgLayer::new(&tileset, &palette, &tilemap);
    let slot = BgSlot::new(layer, 0, 0, 0, 0, true).with_mosaic(true);
    let entries: [OamEntry; 0] = [];
    let no_sprite_tiles = Tileset::decode(BitDepth::Bpp4, &[]).unwrap();
    let sprites = empty_sprite_layer(&entries, &no_sprite_tiles);

    let effects = FrameEffects {
        mosaic: crate::mosaic::MosaicConfig {
            bg: MosaicSize::new(2, 2),
            obj: MosaicSize::NONE,
        },
        ..FrameEffects::default()
    };
    let fb = compose_frame_with_effects(&sprites, &[slot], &effects);

    let origin_color = Bgr555::from_channels(1, 0, 0).to_rgb888();
    assert_eq!(fb.pixel(0, 0), Some(origin_color));
    assert_eq!(
        fb.pixel(1, 0),
        Some(origin_color),
        "snapped from (1,0) to (0,0)"
    );
    assert_eq!(
        fb.pixel(0, 1),
        Some(origin_color),
        "snapped from (0,1) to (0,0)"
    );
    assert_eq!(
        fb.pixel(1, 1),
        Some(origin_color),
        "snapped from (1,1) to (0,0)"
    );
}

#[test]
fn mosaic_only_applies_to_bg_slots_with_their_own_mosaic_bit_set() {
    let (tileset, palette, tilemap) = quadrant_bg_fixture();
    let layer = crate::bg::BgLayer::new(&tileset, &palette, &tilemap);
    let slot = BgSlot::new(layer, 0, 0, 0, 0, true);
    let entries: [OamEntry; 0] = [];
    let no_sprite_tiles = Tileset::decode(BitDepth::Bpp4, &[]).unwrap();
    let sprites = empty_sprite_layer(&entries, &no_sprite_tiles);

    let effects = FrameEffects {
        mosaic: crate::mosaic::MosaicConfig {
            bg: MosaicSize::new(2, 2),
            obj: MosaicSize::NONE,
        },
        ..FrameEffects::default()
    };
    let fb = compose_frame_with_effects(&sprites, &[slot], &effects);

    assert_eq!(
        fb.pixel(1, 1),
        Some(Bgr555::from_channels(4, 0, 0).to_rgb888())
    );
}

/// Row 0 (x = 0..12) of a regular 8bpp mosaic BG (`h` x 1) under `windows`,
/// as red channels; `0` is the black backdrop.
fn regular_8bpp_mosaic_row(
    h: u8,
    scroll_x: u16,
    first_hflip: bool,
    windows: WindowConfig,
) -> Vec<u8> {
    let (tileset, palette, tilemap) = two_tile_gradient_8bpp_fixture(first_hflip);
    let layer = crate::bg::BgLayer::new(&tileset, &palette, &tilemap);
    let slot = BgSlot::new(layer, 0, 0, scroll_x, 0, true).with_mosaic(true);
    let entries: [OamEntry; 0] = [];
    let no_sprite_tiles = Tileset::decode(BitDepth::Bpp4, &[]).unwrap();
    let sprites = empty_sprite_layer(&entries, &no_sprite_tiles);
    let effects = FrameEffects {
        windows,
        mosaic: crate::mosaic::MosaicConfig {
            bg: MosaicSize::new(h, 1),
            obj: MosaicSize::NONE,
        },
        ..FrameEffects::default()
    };
    let fb = compose_frame_with_effects(&sprites, &[slot], &effects);
    (0..12)
        .map(|x| fb.pixel(x, 0).unwrap())
        .map(|rgb| {
            (0..=31u8)
                .find(|c| Bgr555::from_channels(*c, 0, 0).to_rgb888() == rgb)
                .unwrap()
        })
        .collect()
}

#[test]
fn regular_8bpp_mosaic_window_span_starting_mid_block_prefetches_span_start_texel() {
    // mGBA `DRAW_BACKGROUND_MODE_0_MOSAIC_256` (software-mode0.c:320-366)
    // prefetches the pixel column `inX & 7` of the span start, not the
    // block origin's, and holds it for `mosaicWait` columns; the draw call
    // restarts per window span (video-software.c:628-639).
    let row = regular_8bpp_mosaic_row(4, 0, false, bg0_spans((1, 4), None));
    assert_eq!(&row[..6], &[0, 2, 2, 2, 0, 0]);
}

#[test]
fn regular_8bpp_mosaic_prefetch_reloads_at_the_next_block_boundary() {
    let row = regular_8bpp_mosaic_row(4, 0, false, bg0_spans((1, 8), None));
    assert_eq!(&row[..9], &[0, 2, 2, 2, 5, 5, 5, 5, 0]);
}

#[test]
fn regular_8bpp_mosaic_prefetch_honors_horizontal_flip() {
    // Pixel column `7 - x` of the flipped entry; the boundary reload then
    // samples the flipped column under x = 4 (column 3).
    let row = regular_8bpp_mosaic_row(4, 0, true, bg0_spans((1, 8), None));
    assert_eq!(&row[1..8], &[7, 7, 7, 4, 4, 4, 4]);
}

#[test]
fn regular_8bpp_mosaic_prefetch_uses_the_scrolled_span_start_column() {
    // HOFS=2: span start 1 scrolls to pixel column 3 (held), and the
    // reload at x=4 samples scrolled column 6.
    let row = regular_8bpp_mosaic_row(4, 2, false, bg0_spans((1, 8), None));
    assert_eq!(&row[1..8], &[4, 4, 4, 7, 7, 7, 7]);
}

#[test]
fn regular_8bpp_mosaic_prefetch_steps_back_a_tile_when_the_origin_is_negative() {
    // HOFS=7: span start 1 scrolls to tile 1 pixel column 0, but the block
    // origin lies in the previous tile, which mGBA's `(16 + baseX) >> 3`
    // rule selects while keeping pixel column 0 (software-mode0.c:325-335).
    let row = regular_8bpp_mosaic_row(4, 7, false, bg0_spans((1, 8), None));
    assert_eq!(&row[1..8], &[1, 1, 1, 12, 12, 12, 12]);
}

#[test]
fn regular_8bpp_mosaic_prefetch_restarts_at_every_pass_boundary() {
    // A second span reopened by WIN1 starts mid-block again and prefetches
    // its own start texel (column 5 at x=5), not the first span's.
    let row = regular_8bpp_mosaic_row(4, 0, false, bg0_spans((1, 3), Some((5, 8))));
    assert_eq!(&row[..9], &[0, 2, 2, 0, 0, 6, 6, 6, 0]);
}

#[test]
fn regular_8bpp_mosaic_span_starting_on_a_block_boundary_matches_the_snap() {
    let row = regular_8bpp_mosaic_row(4, 0, false, bg0_spans((4, 8), None));
    assert_eq!(&row[3..9], &[0, 5, 5, 5, 5, 0]);
}

#[test]
fn regular_8bpp_mosaic_prefetch_wraps_within_a_non_power_of_two_tilemap() {
    // A 3-tile-wide map wraps the scrolled coordinate at 24 pixels, not at
    // the 512-pixel register width: HOFS=511 puts span start 5 on tile
    // `516 % 24 / 8 = 1`, which the prefetch must hold (flat color 2).
    const TILE_COUNT: usize = 3;
    let tile_byte_len = BitDepth::Bpp8.tile_byte_len();
    let mut bytes = vec![0u8; tile_byte_len * TILE_COUNT];
    for (tile, chunk) in bytes.chunks_exact_mut(tile_byte_len).enumerate() {
        chunk.fill(u8::try_from(tile + 1).unwrap());
    }
    let tileset = Tileset::decode(BitDepth::Bpp8, &bytes).unwrap();
    let mut colors = [Bgr555::default(); Palette::LEN];
    for (index, color) in colors[1..=TILE_COUNT].iter_mut().enumerate() {
        *color = Bgr555::from_channels(u8::try_from(index + 1).unwrap(), 0, 0);
    }
    let palette = Palette::new(colors);
    let entries = (0..TILE_COUNT)
        .map(|tile| ScreenEntry::new(u16::try_from(tile).unwrap(), false, false, 0))
        .collect();
    let tilemap = Tilemap::new(TILE_COUNT, 1, entries).unwrap();
    let layer = crate::bg::BgLayer::new(&tileset, &palette, &tilemap);
    let slot = BgSlot::new(layer, 0, 0, 511, 0, true).with_mosaic(true);
    let sprite_entries: [OamEntry; 0] = [];
    let no_sprite_tiles = Tileset::decode(BitDepth::Bpp4, &[]).unwrap();
    let sprites = empty_sprite_layer(&sprite_entries, &no_sprite_tiles);
    let effects = FrameEffects {
        windows: bg0_spans((5, 8), None),
        mosaic: crate::mosaic::MosaicConfig {
            bg: MosaicSize::new(4, 1),
            obj: MosaicSize::NONE,
        },
        ..FrameEffects::default()
    };
    let fb = compose_frame_with_effects(&sprites, &[slot], &effects);
    let held = Some(Bgr555::from_channels(2, 0, 0).to_rgb888());
    assert_eq!(
        (5..8).map(|x| fb.pixel(x, 0)).collect::<Vec<_>>(),
        vec![held; 3]
    );
}

/// Flat-colour 4bpp tiles `1..=4`, one per map column, each tile's palette
/// colour red channel equal to its tile number, so only the tile choice (not
/// the in-tile pixel column) decides the composited colour.
fn flat_4bpp_mosaic_row(scroll_x: u16, mosaic_h: u8, span: (u8, u8)) -> Vec<u8> {
    const TILE_COUNT: usize = 4;
    let tile_byte_len = BitDepth::Bpp4.tile_byte_len();
    let mut bytes = vec![0u8; tile_byte_len * TILE_COUNT];
    for (tile, chunk) in bytes.chunks_exact_mut(tile_byte_len).enumerate() {
        let c = u8::try_from(tile + 1).unwrap();
        chunk.fill(c | (c << 4));
    }
    let tileset = Tileset::decode(BitDepth::Bpp4, &bytes).unwrap();
    let mut colors = [Bgr555::default(); Palette::LEN];
    for (index, color) in colors[1..=TILE_COUNT].iter_mut().enumerate() {
        *color = Bgr555::from_channels(u8::try_from(index + 1).unwrap(), 0, 0);
    }
    let palette = Palette::new(colors);
    let entries = (0..TILE_COUNT)
        .map(|tile| ScreenEntry::new(u16::try_from(tile).unwrap(), false, false, 0))
        .collect();
    let tilemap = Tilemap::new(TILE_COUNT, 1, entries).unwrap();
    let layer = crate::bg::BgLayer::new(&tileset, &palette, &tilemap);
    let slot = BgSlot::new(layer, 0, 0, scroll_x, 0, true).with_mosaic(true);
    let sprite_entries: [OamEntry; 0] = [];
    let no_sprite_tiles = Tileset::decode(BitDepth::Bpp4, &[]).unwrap();
    let sprites = empty_sprite_layer(&sprite_entries, &no_sprite_tiles);
    let effects = FrameEffects {
        windows: bg0_spans(span, None),
        mosaic: crate::mosaic::MosaicConfig {
            bg: MosaicSize::new(mosaic_h, 1),
            obj: MosaicSize::NONE,
        },
        ..FrameEffects::default()
    };
    let fb = compose_frame_with_effects(&sprites, &[slot], &effects);
    (usize::from(span.0)..usize::from(span.1))
        .map(|x| fb.pixel(x, 0).map_or(0, |rgb| rgb.r / 8))
        .collect()
}

#[test]
fn regular_4bpp_mosaic_window_span_far_into_a_wide_block_prefetches_mgba_tile() {
    // mGBA `DRAW_BACKGROUND_MODE_0_MOSAIC_16` (software-mode0.c:66-105):
    // h=16, HOFS=7, span start x=9 -> inX=16, mosaicWait=7, baseX=-9,
    // disturbX=(16-9)>>3=0, so the prefetch reads tile column 2, not the
    // block origin's tile column 0 (scrolled x=7).
    //
    // Unverified: which pixel column of that tile mGBA displays. The C shifts
    // the tile word by `4 * baseX` with `baseX < 0`, which is undefined
    // behaviour, and no stock-desktop mGBA oracle was available. Only the
    // tile choice is pinned, hence the flat-colour tiles.
    assert_eq!(flat_4bpp_mosaic_row(7, 16, (9, 16)), vec![3; 7]);
}

// The next two tests are boundary guards, not regressions: they pass on the
// unfixed global snap too, and pin that the prefetch rule leaves the origin
// tile alone while the origin is at most one tile behind the span start.
// Only the second is a defined case in mGBA: with `baseX < 0` the C still
// shifts by a negative count (it lowers `baseX` by `disturbX << 3` first), so
// the first pins the tile choice alone, hence the flat-colour tiles.
#[test]
fn regular_4bpp_mosaic_prefetch_keeps_the_origin_tile_when_the_origin_is_one_tile_back() {
    // h=16, HOFS=7, span start x=8: baseX=-1, disturbX=1, so the prefetch
    // steps back one tile to scrolled x=7, the block origin's tile 0. The
    // displayed column is unverified: baseX is -9 at the shift.
    assert_eq!(flat_4bpp_mosaic_row(7, 16, (8, 16)), vec![1; 8]);
}

#[test]
fn regular_4bpp_mosaic_prefetch_matches_the_snap_when_the_origin_is_in_the_start_tile() {
    // h=8, HOFS=0, span start x=3: baseX=3 >= 0, so the prefetch tile is the
    // block origin's tile 0 and the span holds it to the block end.
    assert_eq!(flat_4bpp_mosaic_row(0, 8, (3, 8)), vec![1; 5]);
}
