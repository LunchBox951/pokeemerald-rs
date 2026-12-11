//! Locating palette banks.
//!
//! A pack palette payload is the ROM's own BGR555 bytes. A 16-colour bank is
//! short enough to repeat, so a bank found twice is an error here; callers
//! with a structural tie-break (a `{data, tag}` table, adjacency to a unique
//! root) resolve it themselves.

use rom_import::Encoding;

use super::error::GenRomProfileError;
use super::locate::exactly_one;
use super::plan::{PalettePlan, ReportLine, SymbolExpectation};
use super::tilesets::len32;
use super::Context;

/// Require every palette in `ids` to hold exactly `colors` colours.
///
/// A raw palette is searched by its payload bytes alone, so a unique prefix
/// of a larger bank would otherwise be accepted and emitted with the short
/// count. Call this before searching, for banks whose runtime consumer takes
/// one fixed size.
///
/// # Errors
///
/// [`GenRomProfileError::EntryShape`] for a palette of another size, or
/// [`GenRomProfileError::WrongPackEntryKind`] for an id that is not a
/// palette.
pub fn require_color_count(
    ctx: &Context<'_>,
    ids: &[String],
    colors: u16,
) -> Result<(), GenRomProfileError> {
    for id in ids {
        let (_, found) = ctx.pack.get(id)?.palette_payload(id)?;
        if found != colors {
            return Err(GenRomProfileError::EntryShape {
                id: id.clone(),
                reason: format!("holds {found} colours: this palette is a {colors}-colour bank"),
            });
        }
    }
    Ok(())
}

/// Locate every palette in `ids`, requiring each to be unique.
///
/// `expect` gives the linker-map symbol expected at each id's address; the
/// caller owns the naming.
///
/// # Errors
///
/// [`GenRomProfileError::NotFound`] or [`GenRomProfileError::Ambiguous`]
/// for a bank that does not turn up exactly once, or
/// [`GenRomProfileError::WrongPackEntryKind`] for an id that is not a
/// palette.
pub fn locate_unique(
    ctx: &Context<'_>,
    ids: &[String],
    expect: &dyn Fn(&str) -> SymbolExpectation,
    report: &mut Vec<ReportLine>,
) -> Result<Vec<PalettePlan>, GenRomProfileError> {
    locate_unique_as(ctx, ids, Encoding::Raw, expect, report)
}

/// [`locate_unique`] for banks the ROM stores under `encoding`.
///
/// A compressed bank is matched by its decompressed colours, so the pack
/// payload is the needle either way.
///
/// # Errors
///
/// Same as [`locate_unique`].
pub fn locate_unique_as(
    ctx: &Context<'_>,
    ids: &[String],
    encoding: Encoding,
    expect: &dyn Fn(&str) -> SymbolExpectation,
    report: &mut Vec<ReportLine>,
) -> Result<Vec<PalettePlan>, GenRomProfileError> {
    let mut needles = Vec::with_capacity(ids.len());
    for id in ids {
        needles.push(ctx.pack.get(id)?.palette_payload(id)?.0.to_vec());
    }
    let hits = match encoding {
        Encoding::Raw => ctx.raw.find_all(&needles),
        Encoding::Lz77 => ctx.lz77.find_all(&needles),
    };

    let mut plans = Vec::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let (payload, color_count) = ctx.pack.get(id)?.palette_payload(id)?;
        let addr = exactly_one(id, &hits[index])?;
        let mut line = ReportLine::unique(id, addr, len32(payload));
        line.symbol = expect(id);
        report.push(line);
        plans.push(PalettePlan {
            id: id.clone(),
            addr,
            color_count,
            encoding,
        });
    }
    Ok(plans)
}
