//! Locating the bundled map layouts.
//!
//! A layout's `map.bin` is unique, so it is searched for directly. Its
//! `border.bin` is four `u16` cells that repeat throughout the ROM, so the
//! border address is read from the `struct MapLayout` that points at the map
//! grid.
//!
//! `mapjson` generates layout symbols at build time, so a `--map` cross-check
//! asserts only that some symbol starts at each address, not which.
//!
//! The struct field order is `pokeemerald/include/global.fieldmap.h`'s:
//! `width`, `height`, `border`, `map`, then the two tilesets. Some upstream
//! `map.bin` files carry trailing padding beyond `width * height * 2`, so
//! `width` and `height` bound the grid from below rather than equalling it.
//!
//! A pack with no `layout/*/map` entries is refused rather than treated as
//! an empty domain.

use assets::BorderGrid;
use rom_import::Encoding;

use super::error::GenRomProfileError;
use super::locate::{exactly_one, only_one_matching, slice_at_addr, to_offset, u32_at_addr};
use super::plan::{BlobPlan, MapLayoutPlan, ReportLine, Resolution};
use super::tilesets::len32;
use super::Context;

/// Offset of the `width` field in `struct MapLayout`.
const FIELD_WIDTH: u32 = 0x00;
/// Offset of the `height` field.
const FIELD_HEIGHT: u32 = 0x04;
/// Offset of the `border` field.
const FIELD_BORDER: u32 = 0x08;
/// Offset of the `map` field.
const FIELD_MAP: u32 = 0x0C;
/// Offset of the `primaryTileset` field.
const FIELD_PRIMARY_TILESET: u32 = 0x10;
/// Offset of the `secondaryTileset` field.
const FIELD_SECONDARY_TILESET: u32 = 0x14;
/// Size of `struct MapLayout`.
const MAP_LAYOUT_BYTES: u32 = 0x18;
/// Each map grid cell is one `u16` metatile entry.
const MAP_CELL_BYTES: usize = 2;

/// Upper bound on the struct's `width` and `height`, to reject garbage
/// words.
const MAX_LAYOUT_SIDE: u32 = 1024;

/// Locate every map layout the pack holds.
///
/// # Errors
///
/// [`GenRomProfileError::MissingPackEntry`] naming the first fixed layout
/// map or border the pack lacks, or any other [`GenRomProfileError`] a
/// locator raises.
pub fn locate(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<Vec<MapLayoutPlan>, GenRomProfileError> {
    super::inventory::require_layouts(ctx.pack)?;
    let names = layout_names(ctx);
    let mut needles = Vec::with_capacity(names.len());
    for name in &names {
        needles.push(
            ctx.pack
                .raw_payload(&format!("layout/{name}/map"))?
                .to_vec(),
        );
    }
    let hits = ctx.raw.find_all(&needles);

    let mut plans = Vec::new();
    for (index, name) in names.iter().enumerate() {
        plans.push(locate_one(ctx, name, &hits[index], report)?);
    }
    Ok(plans)
}

/// Every layout name in the pack, ascending.
fn layout_names(ctx: &Context<'_>) -> Vec<String> {
    ctx.pack
        .ids_with_prefix("layout/")
        .into_iter()
        .filter_map(|id| id.strip_suffix("/map").map(str::to_owned))
        .filter_map(|id| id.strip_prefix("layout/").map(str::to_owned))
        .collect()
}

fn locate_one(
    ctx: &Context<'_>,
    name: &str,
    map_hits: &[u32],
    report: &mut Vec<ReportLine>,
) -> Result<MapLayoutPlan, GenRomProfileError> {
    let map_id = format!("layout/{name}/map");
    let border_id = format!("layout/{name}/border");
    let map_bytes = ctx.pack.raw_payload(&map_id)?;
    let border_bytes = ctx.pack.raw_payload(&border_id)?;
    check_border_shape(&border_id, border_bytes)?;

    let map_addr = exactly_one(&map_id, map_hits)?;
    let struct_addr = only_one_matching(
        name,
        "the `struct MapLayout` layout",
        ctx.pointers
            .refs_to(map_addr)
            .iter()
            .filter_map(|at| at.checked_sub(FIELD_MAP)),
        |&base| is_map_layout(ctx, base, map_bytes.len(), border_bytes),
    )?;

    let width = u32_at_addr(ctx.rom, struct_addr + FIELD_WIDTH).unwrap_or(0);
    let height = u32_at_addr(ctx.rom, struct_addr + FIELD_HEIGHT).unwrap_or(0);
    let border_addr = u32_at_addr(ctx.rom, struct_addr + FIELD_BORDER).unwrap_or(0);
    let primary_tileset = u32_at_addr(ctx.rom, struct_addr + FIELD_PRIMARY_TILESET).unwrap_or(0);
    let secondary_tileset =
        u32_at_addr(ctx.rom, struct_addr + FIELD_SECONDARY_TILESET).unwrap_or(0);

    report.push(
        ReportLine::unique(format!("layout/{name}"), struct_addr, MAP_LAYOUT_BYTES)
            .with(Resolution::StructDerived)
            .note("found through its map grid"),
    );
    report.push(ReportLine::unique(&map_id, map_addr, len32(map_bytes)));
    report.push(
        ReportLine::unique(&border_id, border_addr, len32(border_bytes))
            .with(Resolution::StructDerived)
            .note("four cells repeat everywhere; taken from the layout struct"),
    );

    Ok(MapLayoutPlan {
        name: name.to_owned(),
        struct_addr,
        width,
        height,
        map: BlobPlan {
            id: map_id,
            addr: map_addr,
            encoding: Encoding::Raw,
            len: len32(map_bytes),
        },
        border: BlobPlan {
            id: border_id,
            addr: border_addr,
            encoding: Encoding::Raw,
            len: len32(border_bytes),
        },
        primary_tileset,
        secondary_tileset,
    })
}

/// Refuse a border the runtime would not load, before any root is located: a
/// prefix of the real border also matches the ROM's struct, so the search
/// would record the short length for a layout the overworld cannot open.
/// [`BorderGrid::new`] owns the length, so the check cannot drift from it.
fn check_border_shape(id: &str, border: &[u8]) -> Result<(), GenRomProfileError> {
    BorderGrid::new(border)
        .map(drop)
        .map_err(|err| GenRomProfileError::EntryShape {
            id: id.to_owned(),
            reason: err.to_string(),
        })
}

/// Whether the bytes at `base` read as the `struct MapLayout` for this grid.
fn is_map_layout(ctx: &Context<'_>, base: u32, map_len: usize, border: &[u8]) -> bool {
    let Some(width) = u32_at_addr(ctx.rom, base + FIELD_WIDTH) else {
        return false;
    };
    let Some(height) = u32_at_addr(ctx.rom, base + FIELD_HEIGHT) else {
        return false;
    };
    if width == 0 || height == 0 || width > MAX_LAYOUT_SIDE || height > MAX_LAYOUT_SIDE {
        return false;
    }
    if (width as usize) * (height as usize) * MAP_CELL_BYTES > map_len {
        return false;
    }
    let Some(border_addr) = u32_at_addr(ctx.rom, base + FIELD_BORDER) else {
        return false;
    };
    if slice_at_addr(ctx.rom, border_addr, border.len()) != Some(border) {
        return false;
    }
    [FIELD_PRIMARY_TILESET, FIELD_SECONDARY_TILESET]
        .iter()
        .all(|field| {
            u32_at_addr(ctx.rom, base + field).is_some_and(|value| to_offset(value).is_some())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen_rom_profile::tests::{image_twin, with_context};
    use pack_format::raw_entry;

    fn wrong_kind(err: &GenRomProfileError) -> Option<&str> {
        match err {
            GenRomProfileError::WrongPackEntryKind { id, .. } => Some(id),
            _ => None,
        }
    }

    #[test]
    fn a_layout_map_or_border_of_the_wrong_kind_is_refused() {
        let bytes = [1u8, 2, 3, 4, 5, 6, 7, 8];
        for (map_raw, wrong) in [(false, "layout/demo/map"), (true, "layout/demo/border")] {
            let (map, border) = (
                if map_raw {
                    raw_entry("layout/demo/map".to_owned(), bytes.to_vec())
                } else {
                    image_twin("layout/demo/map", &bytes)
                },
                if map_raw {
                    image_twin("layout/demo/border", &bytes)
                } else {
                    raw_entry("layout/demo/border".to_owned(), bytes.to_vec())
                },
            );
            let err = with_context("layout-wrong-kind", &bytes, vec![map, border], |ctx| {
                locate_one(ctx, "demo", &[0x0800_0000], &mut Vec::new())
            })
            .expect_err("a non-raw layout entry is refused");
            assert_eq!(wrong_kind(&err), Some(wrong), "{err:?}");
        }
    }

    /// The eight border bytes the fixture ROM carries.
    const ROM_BORDER: [u8; 8] = [0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18];

    /// A layout whose struct and map are uniquely locatable, with `pack_border`
    /// as the pack's border entry.
    fn border_fixture(
        pack_border: &[u8],
        report: &mut Vec<ReportLine>,
    ) -> Result<MapLayoutPlan, GenRomProfileError> {
        let mut rom = vec![0u8; 0x40];
        for (at, word) in [
            (0x00, 2u32),
            (0x04, 2),
            (0x08, 0x0800_0020),
            (0x0C, 0x0800_0030),
            (0x10, 0x0800_0000),
            (0x14, 0x0800_0000),
        ] {
            rom[at..at + 4].copy_from_slice(&u32::to_le_bytes(word));
        }
        let border = ROM_BORDER;
        let map: Vec<u8> = (0xA1..=0xA8).collect();
        rom[0x20..0x28].copy_from_slice(&border);
        rom[0x30..0x38].copy_from_slice(&map);
        let entries = vec![
            raw_entry("layout/demo/map".to_owned(), map),
            raw_entry("layout/demo/border".to_owned(), pack_border.to_vec()),
        ];
        with_context(
            &format!("layout-border-len-{}", pack_border.len()),
            &rom,
            entries,
            |ctx| locate_one(ctx, "demo", &[0x30], report),
        )
    }

    #[test]
    fn a_full_border_is_located() {
        let plan = border_fixture(&ROM_BORDER, &mut Vec::new()).expect("full border located");
        assert_eq!(plan.border.len, 8);
        assert_eq!(plan.border.addr, 0x0800_0020);
        assert!(BorderGrid::new(&[0u8; 8]).is_ok());
    }

    #[test]
    fn a_border_that_is_not_the_runtime_length_is_refused() {
        let longer = [ROM_BORDER.as_slice(), &[0x19]].concat();
        let borders = [
            &ROM_BORDER[..0],
            &ROM_BORDER[..2],
            &ROM_BORDER[..4],
            &ROM_BORDER[..7],
            &longer,
        ];
        for border in borders {
            let len = border.len();
            let mut report = Vec::new();
            let err = border_fixture(border, &mut report)
                .expect_err(&format!("a {len}-byte border must be refused"));
            assert!(
                matches!(&err, GenRomProfileError::EntryShape { id, .. } if id == "layout/demo/border"),
                "{len}: {err:?}"
            );
            assert!(report.is_empty(), "refused before reporting roots");
            assert!(
                BorderGrid::new(border).is_err(),
                "the runtime refuses the same {len} bytes"
            );
        }
    }
}
