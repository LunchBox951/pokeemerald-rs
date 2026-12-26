//! Tileset animation frames against the sizes the overworld loads.

use super::{locate, TILESET_STRUCT_BYTES};
use crate::extract::scope::TILESETS;
use crate::gen_rom_profile::error::GenRomProfileError;
use crate::gen_rom_profile::plan::TilesetPlan;
use crate::gen_rom_profile::tests::with_context;
use pack_format::{image_entry_from_tiles, palette_entry, raw_entry, PackEntry};
use rom_import::fixture::RomFixture;

const CROPPED: (u32, u32) = (8, 8);

/// The frame size upstream stores for each pinned animation, and its tiles.
fn upstream_frame(anim: &str) -> ((u32, u32), u32) {
    match anim {
        "flower" | "tv_turned_on" => ((16, 16), 4),
        "land_water_edge" => ((80, 8), 10),
        "sand_water_edge" => ((16, 40), 10),
        "water" => ((16, 120), 30),
        "waterfall" => ((8, 48), 6),
        other => panic!("unknown animation {other}"),
    }
}

fn anim_of(id: &str) -> &str {
    id.split('/').nth(3).expect("animation name")
}

/// A synthetic ROM and the pack entries whose bytes it holds.
struct Fixture {
    rom: RomFixture,
    at: usize,
    state: u32,
    entries: Vec<PackEntry>,
}

impl Fixture {
    /// Bytes no other call returns, so every root matches once.
    fn noise(&mut self, len: usize) -> Vec<u8> {
        (0..len)
            .map(|_| {
                self.state ^= self.state << 13;
                self.state ^= self.state >> 17;
                self.state ^= self.state << 5;
                self.state.to_le_bytes()[1]
            })
            .collect()
    }

    fn plant(&mut self, bytes: &[u8]) -> u32 {
        let addr = u32::try_from(self.at).expect("small") + rom_import::ROM_BASE;
        self.rom = std::mem::take(&mut self.rom).write(self.at, bytes);
        self.at += bytes.len();
        addr
    }
}

/// Locate every bundled tileset in a ROM holding exactly the pack's bytes.
///
/// Each frame is packed at its upstream size unless `reshaped` names it; a
/// reshaped id outside the pinned inventory is packed as an extra frame.
/// The ROM holds `copies` copies of every reshaped frame.
fn locate_frames(
    name: &str,
    reshaped: &[(&str, (u32, u32))],
    copies: usize,
) -> Result<Vec<TilesetPlan>, GenRomProfileError> {
    let mut fixture = Fixture {
        rom: RomFixture::new().emerald_header(),
        at: 0x10_0000,
        state: 0x1234_5678,
        entries: Vec::new(),
    };
    for tileset in TILESETS {
        let id = |tail: &str| format!("tileset/{}/{tail}", tileset.name);

        let tiles = fixture.noise(32);
        let tiles_addr = fixture.plant(&tiles);
        let palettes = fixture.noise(512);
        let palettes_addr = fixture.plant(&palettes);
        let metatiles = fixture.noise(32);
        let metatiles_addr = fixture.plant(&metatiles);
        let attributes = fixture.noise(32);
        let attributes_addr = fixture.plant(&attributes);
        let mut header = vec![0u8; 4];
        for field in [
            tiles_addr,
            palettes_addr,
            metatiles_addr,
            attributes_addr,
            0,
        ] {
            header.extend_from_slice(&field.to_le_bytes());
        }
        assert_eq!(header.len(), TILESET_STRUCT_BYTES as usize);
        fixture.plant(&header);

        fixture
            .entries
            .push(image_entry_from_tiles(id("tiles"), &tiles, 4, 8, 8, None).expect("tile sheet"));
        for (n, bank) in palettes.chunks(32).enumerate() {
            let colors: Vec<u16> = bank
                .chunks(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let bank = palette_entry(id(&format!("palette/{n:02}")), &colors).expect("bank");
            fixture.entries.push(bank);
        }
        fixture.entries.push(raw_entry(id("metatiles"), metatiles));
        fixture
            .entries
            .push(raw_entry(id("metatile-attributes"), attributes));

        let mut frames = tileset.animation_ids();
        let prefix = id("anim/");
        for (extra, _) in reshaped {
            if extra.starts_with(&prefix) && !frames.iter().any(|frame| frame == extra) {
                frames.push((*extra).to_owned());
            }
        }
        for frame in frames {
            let shape = reshaped.iter().find(|(wanted, _)| *wanted == frame);
            let ((width, height), planted) = match shape {
                Some(&(_, shape)) => (shape, copies),
                None => (upstream_frame(anim_of(&frame)).0, 1),
            };
            let bytes = fixture.noise((width * height / 2) as usize);
            for _ in 0..planted {
                fixture.plant(&bytes);
            }
            fixture.entries.push(
                image_entry_from_tiles(frame, &bytes, 4, width, height, None).expect("frame"),
            );
        }
    }
    let rom = fixture.rom.finish();
    with_context(name, &rom, fixture.entries, |ctx| {
        locate(ctx, &mut Vec::new())
    })
}

/// The planned tile count of one frame.
fn tile_count(plans: &[TilesetPlan], id: &str) -> u32 {
    plans
        .iter()
        .flat_map(|plan| &plan.anims)
        .flat_map(|anim| &anim.frames)
        .find(|frame| frame.id == id)
        .expect("planned frame")
        .tile_count
}

fn assert_refused(result: &Result<Vec<TilesetPlan>, GenRomProfileError>, frame: &str) {
    assert!(
        matches!(result, Err(GenRomProfileError::EntryShape { id, .. }) if id == frame),
        "{:?}",
        result.as_ref().map(|_| "located")
    );
}

#[test]
fn every_whole_pinned_frame_is_located() {
    let plans = locate_frames("anim-whole", &[], 1).expect("located");
    for tileset in TILESETS {
        for id in tileset.animation_ids() {
            assert_eq!(
                tile_count(&plans, &id),
                upstream_frame(anim_of(&id)).1,
                "{id}"
            );
        }
    }
}

#[test]
fn a_cropped_frame_of_any_pinned_animation_is_refused() {
    for tileset in TILESETS {
        for &(anim, frames) in tileset.animations {
            let id = format!("tileset/{}/anim/{anim}/{}", tileset.name, frames - 1);
            let name = format!("anim-cropped-{anim}");
            assert_refused(&locate_frames(&name, &[(&id, CROPPED)], 1), &id);
        }
    }
}

#[test]
fn an_oversized_flower_frame_is_refused() {
    let id = "tileset/general/anim/flower/0";
    assert_refused(&locate_frames("anim-oversized", &[(id, (8, 48))], 1), id);
}

#[test]
fn a_cropped_frame_is_refused_before_the_rom_is_searched() {
    let id = "tileset/general/anim/flower/0";
    for copies in [0, 2] {
        let name = format!("anim-unsearched-{copies}");
        assert_refused(&locate_frames(&name, &[(id, CROPPED)], copies), id);
    }
}

#[test]
fn a_frame_of_the_right_tile_count_in_another_shape_is_located() {
    let id = "tileset/general/anim/flower/0";
    let plans = locate_frames("anim-wide", &[(id, (32, 8))], 1).expect("located");
    assert_eq!(tile_count(&plans, id), 4);
}

#[test]
fn a_frame_the_overworld_never_loads_is_not_size_checked() {
    let id = "tileset/general/anim/flower/3";
    let plans = locate_frames("anim-extra", &[(id, CROPPED)], 1).expect("located");
    assert_eq!(tile_count(&plans, id), 1);
}
