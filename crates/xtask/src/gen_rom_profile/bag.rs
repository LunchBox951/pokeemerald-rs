//! Locating the ordinary bag's roots.
//!
//! The expectation is the checkout's own bag inventory, which extraction
//! also reads ([`crate::extract::scope::bag_ids`]): the fixed menu and bag
//! assets plus every deduplicated item icon. Every root is found from the
//! pack payload alone. No item-to-icon mapping is kept here, because a root
//! is an image, palette, or blob keyed by file stem, never by item.
//!
//! How a root is stored is read from upstream's C: the rotating ball, the
//! select button, the HM mark, the rotating ball's palette, and the scroll
//! indicator's `red.pal`, and the menu-info sheet with its three palettes
//! (`INCGFX_U8 ".4bpp"` and `INCGFX_U16 ".gbapal"`, `graphics.c:1264-1267`) are
//! linked uncompressed; everything else is an LZ77 stream, including the
//! scroll-indicator and swap-line sheets and the swap line's own palette
//! (`graphics.c:1151-1152`, `list_menu.c:289-290`). Two item-icon images
//! are byte-identical to another and sit in the ROM twice; those are
//! reported as identical copies, which is sound because the importer reads
//! bytes.

use rom_import::Encoding;

use super::error::GenRomProfileError;
use super::images::{locate_images, ImageQuery};
use super::lz77_blobs::{locate_lz77_blobs, unnamed};
use super::palettes::{locate_unique_as, require_color_count};
use super::plan::{BagPlan, BlobPlan, PalettePlan, ReportLine, SymbolExpectation};
use super::Context;

const PREFIX: &str = "bag/";
const IMAGE_PREFIXES: [&str; 2] = ["bag/image/", "bag/item-icon/image/"];
const PALETTE_PREFIXES: [&str; 2] = ["bag/palette/", "bag/item-icon/palette/"];
const RAW_PREFIX: &str = "bag/raw/";
/// Colours in each uncompressed bag palette; the bag runtime refuses any
/// other size (`crates/assets/src/pack/bag.rs`, `BANK_PALETTE_COLORS`).
const RAW_PALETTE_COLORS: u16 = 16;
/// Colours in each LZ77 bag palette the runtime takes as one 16-colour bank.
const BANK_PALETTE_COLORS: u16 = 16;
/// Colours in the two LZ77 screen palettes: two banks each
/// (`MENU_PALETTE_COLORS` in `crates/assets/src/pack/bag.rs`).
const SCREEN_PALETTE_COLORS: u16 = 32;
const SCREEN_PALETTES: [&str; 2] = ["bag/palette/menu/male", "bag/palette/menu/female"];

/// Roots linked uncompressed; every other bag root is an LZ77 stream.
/// `item_menu_icons.c:36-37`, `item_menu.c:374`, `graphics.c:1269`,
/// `list_menu.c:289` (`INCGFX_U16 ... ".gbapal"`), `graphics.c:1264-1267`.
const UNCOMPRESSED: [&str; 9] = [
    "bag/image/rotating_ball",
    "bag/image/select_button",
    "bag/image/hm",
    "bag/palette/rotating_ball",
    "bag/palette/scroll_indicator",
    "bag/image/menu_info",
    "bag/palette/menu_info1",
    "bag/palette/menu_info2",
    "bag/palette/menu_info3",
];

fn encoding_of(id: &str) -> Encoding {
    if UNCOMPRESSED.contains(&id) {
        Encoding::Raw
    } else {
        Encoding::Lz77
    }
}

/// The expected ids under any of `prefixes`, in id order.
fn ids_under(expected: &[String], prefixes: &[&str]) -> Vec<String> {
    let mut ids: Vec<String> = expected
        .iter()
        .filter(|id| prefixes.iter().any(|prefix| id.starts_with(prefix)))
        .cloned()
        .collect();
    ids.sort();
    ids
}

/// Locate every bag root the checkout expects.
///
/// # Errors
///
/// [`GenRomProfileError::MissingPackEntry`] for an expected entry the pack
/// lacks, [`GenRomProfileError::StructMismatch`] for an expected id outside
/// the bag families, [`GenRomProfileError::WrongPackEntryKind`] or
/// [`GenRomProfileError::EntryShape`] for a malformed entry, and
/// [`GenRomProfileError::NotFound`] or [`GenRomProfileError::Ambiguous`]
/// for a root the ROM does not hold as expected.
pub fn locate(
    ctx: &Context<'_>,
    report: &mut Vec<ReportLine>,
) -> Result<BagPlan, GenRomProfileError> {
    locate_expected(ctx, &ctx.bag_ids, report)
}

/// [`locate`] against an explicit expectation.
fn locate_expected(
    ctx: &Context<'_>,
    expected: &[String],
    report: &mut Vec<ReportLine>,
) -> Result<BagPlan, GenRomProfileError> {
    super::inventory::require_bag(ctx.pack, expected)?;
    let images = ids_under(expected, &IMAGE_PREFIXES);
    let palettes = ids_under(expected, &PALETTE_PREFIXES);
    let raws = ids_under(expected, &[RAW_PREFIX]);
    if let Some(stray) = expected.iter().find(|id| {
        !id.starts_with(PREFIX)
            || ![&images, &palettes, &raws]
                .iter()
                .any(|family| family.contains(id))
    }) {
        return Err(GenRomProfileError::StructMismatch {
            id: stray.clone(),
            reason: "is not a bag image, palette, or raw id".to_owned(),
        });
    }

    let queries: Vec<ImageQuery> = images
        .into_iter()
        .map(|id| ImageQuery {
            encoding: encoding_of(&id),
            id,
        })
        .collect();
    Ok(BagPlan {
        images: locate_images(ctx, &queries, report)?,
        palettes: locate_palettes(ctx, &palettes, report)?,
        raws: locate_raws(ctx, &raws, report)?,
    })
}

/// What a linker map should say at one bag palette's address.
///
/// `sRotatingBall_Pal` (`item_menu_icons.c:36`) and `sRedInterface_Pal`
/// (`list_menu.c:289`) are `static`, so a map omits them.
fn palette_symbol(id: &str) -> SymbolExpectation {
    match id {
        "bag/palette/rotating_ball" => SymbolExpectation::Local("sRotatingBall_Pal".to_owned()),
        "bag/palette/scroll_indicator" => SymbolExpectation::Local("sRedInterface_Pal".to_owned()),
        _ => SymbolExpectation::Unnamed,
    }
}

/// Locate each palette under the encoding its family stores it in.
fn locate_palettes(
    ctx: &Context<'_>,
    ids: &[String],
    report: &mut Vec<ReportLine>,
) -> Result<Vec<PalettePlan>, GenRomProfileError> {
    let mut plans = Vec::with_capacity(ids.len());
    for encoding in [Encoding::Raw, Encoding::Lz77] {
        let group: Vec<String> = ids
            .iter()
            .filter(|id| encoding_of(id) == encoding)
            .cloned()
            .collect();
        if encoding == Encoding::Raw {
            require_color_count(ctx, &group, RAW_PALETTE_COLORS)?;
        } else {
            // A compressed bank is matched by its whole decompressed bytes, so
            // a wrong-size entry still locates when the ROM holds a stream of
            // exactly that size. Refuse it before the search.
            let (screen, banks): (Vec<String>, Vec<String>) = group
                .iter()
                .cloned()
                .partition(|id| SCREEN_PALETTES.contains(&id.as_str()));
            require_color_count(ctx, &screen, SCREEN_PALETTE_COLORS)?;
            require_color_count(ctx, &banks, BANK_PALETTE_COLORS)?;
        }
        plans.extend(locate_unique_as(
            ctx,
            &group,
            encoding,
            &palette_symbol,
            report,
        )?);
    }
    plans.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(plans)
}

/// Locate each `bag/raw/*` blob as the LZ77 stream it is.
fn locate_raws(
    ctx: &Context<'_>,
    ids: &[String],
    report: &mut Vec<ReportLine>,
) -> Result<Vec<BlobPlan>, GenRomProfileError> {
    locate_lz77_blobs(ctx, ids, &unnamed, report)
}

#[cfg(test)]
#[path = "bag_tests.rs"]
mod tests;
