//! Locating the interface images and palettes.
//!
//! The images are the text printer's two down-arrow sheets, `sDownArrowTiles`
//! and `sDarkDownArrowTiles` (`src/text.c:71-72`): raw 4bpp tiles, searched
//! for through [`super::images`] and accepted only at a single address, since
//! a second copy would be evidence the search is wrong rather than a twin to
//! pair. Both sheets must be 8x48 at 4bpp, the shape the text printer
//! accessors (`AssetPack::text_printer_down_arrow`) require, so a sheet built
//! from the same tiles in another layout is refused before the search. The
//! palettes are located by [`super::locate_interface_palettes`].

use super::error::GenRomProfileError;
use super::images::{locate_unique_images, ImageQuery};
use super::inventory;
use super::plan::{InterfacePlan, ReportLine};
use super::Context;
use crate::extract::scope::INTERFACE_IMAGE_IDS;

/// The arrow sheet's pixel width, height, and bit depth.
const ARROW_WIDTH: u32 = 8;
const ARROW_HEIGHT: u32 = 48;
const ARROW_BIT_DEPTH: u8 = 4;

/// Locate every interface image and palette.
///
/// # Errors
///
/// [`GenRomProfileError::MissingPackEntry`] if the pack lacks a required
/// interface image or palette; [`GenRomProfileError::EntryShape`] if an arrow
/// sheet is not 8x48 at 4bpp; otherwise any error
/// [`locate_unique_images`] or [`super::locate_interface_palettes`] raises.
pub fn locate(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<InterfacePlan, GenRomProfileError> {
    inventory::require_interface_images(ctx.pack)?;
    validate_shapes(ctx)?;
    let queries: Vec<ImageQuery> = INTERFACE_IMAGE_IDS
        .into_iter()
        .map(ImageQuery::raw)
        .collect();
    Ok(InterfacePlan {
        images: locate_unique_images(ctx, &queries, report)?,
        palettes: super::locate_interface_palettes(ctx, report)?,
    })
}

/// Refuse an arrow sheet that is not the 8x48, 4bpp strip of six tiles the
/// text printer blits (`sDownArrowTiles`, `src/text.c:71-72`).
///
/// The tiles of a 48x8 or 16x24 sheet carry the same ROM bytes, so the search
/// would match and the generated root would then fail the runtime accessor.
fn validate_shapes(ctx: &Context<'_>) -> Result<(), GenRomProfileError> {
    for id in INTERFACE_IMAGE_IDS {
        let (_, width, height, bit_depth) = ctx.pack.get(id)?.image_raster(id)?;
        if (width, height, bit_depth) != (ARROW_WIDTH, ARROW_HEIGHT, ARROW_BIT_DEPTH) {
            return Err(GenRomProfileError::EntryShape {
                id: id.to_owned(),
                reason: format!(
                    "is {width}x{height} at {bit_depth} bits: the text printer stores \
                     {ARROW_WIDTH}x{ARROW_HEIGHT} at {ARROW_BIT_DEPTH} bits"
                ),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "interface_tests.rs"]
mod tests;
