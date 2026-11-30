//! The wild opponent's held item (`SetWildMonHeldItem`, `pokeemerald/src/pokemon.c:6678-6731`).

use assets::items::ItemId;
use assets::SpeciesId;
use battle::{BattleError, Dex};

/// The item a wild Pokémon of a species with `common` and `rare` held items carries after the
/// held-item draw `roll`, taken `% 100`, for a party slot 0 that does (`compound_eyes`) or does
/// not hold the Compound Eyes ability. A species whose two items are the same real item always
/// holds it.
///
/// An item the battle engine cannot play yet ([`battle::ensure_held_item_playable`]) is left
/// off, the draw still spent, because a battle refuses to start with it. The Altering Cave's
/// own item list is not applied.
pub(super) fn select_wild_held_item(
    roll: u16,
    common: ItemId,
    rare: ItemId,
    compound_eyes: bool,
) -> ItemId {
    let (none_below, rare_from) = if compound_eyes { (20, 80) } else { (45, 95) };
    let roll = roll % 100;
    let item = if common == rare && common != ItemId::NONE {
        common
    } else if roll < none_below {
        ItemId::NONE
    } else if roll < rare_from {
        common
    } else {
        rare
    };
    if battle::ensure_held_item_playable(item).is_ok() {
        item
    } else {
        ItemId::NONE
    }
}

/// The common and rare held items `species` can carry, as full item-table identifiers.
///
/// # Errors
///
/// The species lookup's error.
pub(super) fn possible_held_items(
    dex: &Dex,
    species: SpeciesId,
) -> Result<(ItemId, ItemId), BattleError> {
    let data = dex.species(species)?;
    Ok((ItemId(data.held_common.0), ItemId(data.held_rare.0)))
}
