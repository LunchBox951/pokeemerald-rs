//! Fixed pack roots that must exist before location; ids come from [`crate::extract::scope`].

use super::error::GenRomProfileError;
use super::pack_source::PackSource;
use crate::extract::scope::{
    battle_interface_ids, door_animation_ids, evolution_scene_ids, healthbox_element_ids,
    healthbox_frame_ids, layout_ids, naming_screen_ids, opening_scene_ids, party_menu_ids,
    poke_ball_ids, sprite_palette_ids, sprite_sheet_ids, starter_chooser_ids, text_window_ids,
    tileset_animation_ids, title_ids, BATTLERS, FONTS, GENERAL_1_PALETTE_ID, INTERFACE_IMAGE_IDS,
    INTERFACE_PALETTE_IDS, KEYPAD_ICONS, TALL_GRASS_IMAGE_ID, TILESETS,
};
use crate::extract::scope::{trainer_battler_ids, trainer_front_ids};

/// Every fixed payload root of a tileset: tiles, metatiles, metatile
/// attributes, and each palette bank, as `tilesets::locate_one` asks for them.
pub fn tileset_payload_ids(name: &str) -> Vec<String> {
    [
        format!("tileset/{name}/tiles"),
        format!("tileset/{name}/metatiles"),
        format!("tileset/{name}/metatile-attributes"),
    ]
    .into_iter()
    .chain(
        (0..super::tilesets::PALETTE_BANKS).map(|bank| format!("tileset/{name}/palette/{bank:02}")),
    )
    .collect()
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every tileset payload root and pinned animation frame is present.
pub fn require_tilesets(pack: &PackSource) -> Result<(), GenRomProfileError> {
    TILESETS
        .into_iter()
        .flat_map(|tileset| tileset_payload_ids(tileset.name))
        .try_for_each(|id| pack.get(&id).map(|_| ()))?;
    tileset_animation_ids()
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every pinned sprite sheet and sprite palette, and the tall-grass field-effect sheet and palette, is present.
pub fn require_sprites(pack: &PackSource) -> Result<(), GenRomProfileError> {
    sprite_sheet_ids()
        .into_iter()
        .chain(sprite_palette_ids())
        .chain([
            TALL_GRASS_IMAGE_ID.to_owned(),
            GENERAL_1_PALETTE_ID.to_owned(),
        ])
        .try_for_each(|id| pack.get(&id).map(|_| ()))
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every title image, tilemap, and palette is present.
pub fn require_title(pack: &PackSource) -> Result<(), GenRomProfileError> {
    title_ids()
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every Latin glyph sheet and the keypad-icon sheet are present.
pub fn require_fonts(pack: &PackSource) -> Result<(), GenRomProfileError> {
    FONTS
        .into_iter()
        .chain([KEYPAD_ICONS])
        .try_for_each(|font| pack.get(font.pack_id).map(|_| ()))
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every layout map and border is present.
pub fn require_layouts(pack: &PackSource) -> Result<(), GenRomProfileError> {
    layout_ids()
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every text-window frame, message box, and palette is present.
pub fn require_text_window(pack: &PackSource) -> Result<(), GenRomProfileError> {
    text_window_ids()
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the battle-message token table is present.
pub fn require_battle_messages(pack: &PackSource) -> Result<(), GenRomProfileError> {
    pack.get(rom_import::BATTLE_MESSAGE_PACK_ID).map(|_| ())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the field-message token table is present.
pub fn require_field_messages(pack: &PackSource) -> Result<(), GenRomProfileError> {
    pack.get(rom_import::FIELD_MESSAGE_PACK_ID).map(|_| ())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the trainer defeat-speech table is present.
pub fn require_trainer_defeat_speeches(pack: &PackSource) -> Result<(), GenRomProfileError> {
    pack.get(rom_import::TRAINER_DEFEAT_SPEECH_PACK_ID)
        .map(|_| ())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the sight-trainer intro-speech table is present.
pub fn require_sight_trainer_intro_speeches(pack: &PackSource) -> Result<(), GenRomProfileError> {
    pack.get(rom_import::SIGHT_TRAINER_INTRO_SPEECH_PACK_ID)
        .map(|_| ())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the trainer class-name table is present.
pub fn require_trainer_class_names(pack: &PackSource) -> Result<(), GenRomProfileError> {
    pack.get(rom_import::TRAINER_CLASS_NAME_PACK_ID).map(|_| ())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the battle-animation catalog is present.
pub fn require_battle_anims(pack: &PackSource) -> Result<(), GenRomProfileError> {
    pack.get(rom_import::BATTLE_ANIM_PACK_ID).map(|_| ())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every battler image and palette is present.
pub fn require_battlers(pack: &PackSource) -> Result<(), GenRomProfileError> {
    BATTLERS
        .iter()
        .flat_map(|battler| battler.ids())
        .try_for_each(|id| pack.get(&id).map(|_| ()))
}

/// Refuses with `MissingPackEntry` for an absent entry, or for an empty expectation (`bag/*`) so a
/// whole missing family cannot pass as a complete one, and with
/// [`GenRomProfileError::StructMismatch`] for a pack `bag/` entry the expectation lacks, which
/// the bag locator, reading only the expectation, would otherwise silently leave out of the profile.
pub fn require_bag(pack: &PackSource, expected: &[String]) -> Result<(), GenRomProfileError> {
    if expected.is_empty() {
        return Err(GenRomProfileError::MissingPackEntry("bag/*".to_owned()));
    }
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("bag/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's bag inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every starter-chooser image,
/// palette, and tilemap is present, and with [`GenRomProfileError::StructMismatch`] for a pack
/// `starter-chooser/` entry outside the fixed inventory, which the locator, reading only the
/// inventory, would otherwise silently leave out of the profile.
pub fn require_starter_chooser(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = starter_chooser_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("starter-chooser/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's starter-chooser inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every opening-scene image,
/// palette, and tilemap is present, and with [`GenRomProfileError::StructMismatch`] for a pack
/// `opening-scene/` entry outside the fixed inventory, which the locator, reading only the
/// inventory, would otherwise silently leave out of the profile.
pub fn require_opening_scene(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = opening_scene_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("opening-scene/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's opening-scene inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every evolution-scene image,
/// palette, and tilemap is present, and with [`GenRomProfileError::StructMismatch`] for a pack
/// `evolution-scene/` entry outside the fixed inventory, which the locator, reading only the
/// inventory, would otherwise silently leave out of the profile. A palette whose colour count
/// differs from the fixed size is refused with [`GenRomProfileError::StructMismatch`].
pub fn require_evolution_scene(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = evolution_scene_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("evolution-scene/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's evolution-scene inventory".to_owned(),
        });
    }
    require_evolution_palette_sizes(pack)
}

/// The colour count each evolution-scene palette must hold, which `AssetPack::evolution_scene`
/// requires of its handle: the 256-colour intro file, the 32-colour animation table, and the
/// 16-colour sparkle palette.
pub(super) const EVOLUTION_PALETTE_COLORS: [(&str, u16); 3] = [
    ("evolution-scene/palette/bg_anim_intro", 256),
    ("evolution-scene/palette/bg_anim", 32),
    ("evolution-scene/palette/evo_sparkle", 16),
];

/// Refuses with [`GenRomProfileError::StructMismatch`] unless each evolution-scene palette holds
/// exactly the colours the runtime handle requires, two bytes each. The ROM comparison is only as
/// long as the pack payload, so a unique shorter prefix would otherwise be emitted as-is.
fn require_evolution_palette_sizes(pack: &PackSource) -> Result<(), GenRomProfileError> {
    for (id, expected) in EVOLUTION_PALETTE_COLORS {
        let asset = pack.get(id)?;
        let color_count = asset.palette_colors(id)?;
        let payload_bytes = asset.payload.len();
        if color_count != expected || payload_bytes != usize::from(expected) * 2 {
            return Err(GenRomProfileError::StructMismatch {
                id: id.to_owned(),
                reason: format!(
                    "must hold exactly {expected} colours ({} bytes), found {color_count} \
                     colours ({payload_bytes} bytes)",
                    usize::from(expected) * 2
                ),
            });
        }
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every door sheet and the door
/// table are present, and with [`GenRomProfileError::StructMismatch`] for a pack
/// `door-animation/` entry outside the fixed inventory, which the locator, reading only the
/// inventory, would otherwise silently leave out of the profile.
pub fn require_door_animation(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = door_animation_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("door-animation/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's door-animation inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the Poké Ball's sheet, palette,
/// and opened-ball sheet are all present, and with [`GenRomProfileError::StructMismatch`] for a
/// pack `poke-ball/` entry outside the fixed inventory, which the locator, reading only the
/// inventory, would otherwise silently leave out of the profile.
pub fn require_poke_ball(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = poke_ball_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("poke-ball/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's poke-ball inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every naming-screen image,
/// palette, and tilemap is present, and with [`GenRomProfileError::StructMismatch`] for a pack
/// `naming-screen/` entry outside the fixed inventory, which the locator, reading only the
/// inventory, would otherwise silently leave out of the profile.
pub fn require_naming_screen(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = naming_screen_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("naming-screen/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's naming-screen inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every party-menu sheet, palette,
/// and map is present, and with [`GenRomProfileError::StructMismatch`] for a pack `party-menu/`
/// entry outside the fixed inventory, which the locator, reading only the inventory, would
/// otherwise silently leave out of the profile.
pub fn require_party_menu(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = party_menu_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("party-menu/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's party-menu inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless the battle textbox image, its
/// three palettes, its tilemap, the health-box elements, the battle bar, the two singles frames,
/// the enemy shadow, and the two ball palettes are present, and with
/// [`GenRomProfileError::StructMismatch`] for a pack `battle-interface/` entry outside the fixed
/// inventory, which the locator, reading only the inventory, would otherwise silently leave out
/// of the profile. The same holds for every health-box record the checkout extracts there.
pub fn require_battle_interface(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected: Vec<String> = battle_interface_ids()
        .into_iter()
        .chain(healthbox_element_ids())
        .chain(healthbox_frame_ids())
        .collect();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("battle-interface/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's battle-interface inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless both trainer front pictures and
/// their palettes are present, and with [`GenRomProfileError::StructMismatch`] for a pack
/// `trainer-pic/` entry outside the fixed inventory, which the locator, reading only the
/// inventory, would otherwise silently leave out of the profile.
pub fn require_trainer_front(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = trainer_front_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("trainer-pic/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's trainer-pic inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless both trainers' battler front
/// pictures, back sheets and palettes are present, and with
/// [`GenRomProfileError::StructMismatch`] for a pack `trainer/` entry outside the fixed inventory.
pub fn require_trainer_battlers(pack: &PackSource) -> Result<(), GenRomProfileError> {
    let expected = trainer_battler_ids();
    expected
        .iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))?;
    if let Some(surplus) = pack
        .ids_with_prefix("trainer/")
        .into_iter()
        .find(|id| !expected.contains(id))
    {
        return Err(GenRomProfileError::StructMismatch {
            id: surplus,
            reason: "is not in the checkout's trainer battler inventory".to_owned(),
        });
    }
    Ok(())
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every interface palette is present.
pub fn require_interface_palettes(pack: &PackSource) -> Result<(), GenRomProfileError> {
    INTERFACE_PALETTE_IDS
        .into_iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))
}

/// Refuses with [`GenRomProfileError::MissingPackEntry`] unless every interface image is present.
pub fn require_interface_images(pack: &PackSource) -> Result<(), GenRomProfileError> {
    INTERFACE_IMAGE_IDS
        .into_iter()
        .try_for_each(|id| pack.get(id).map(|_| ()))
}

/// Refuses every missing fixed root, and any surplus `bag/` entry, before a domain writes a report line.
pub fn preflight(pack: &PackSource, bag_ids: &[String]) -> Result<(), GenRomProfileError> {
    require_tilesets(pack)?;
    require_title(pack)?;
    require_fonts(pack)?;
    require_layouts(pack)?;
    require_text_window(pack)?;
    require_sprites(pack)?;
    require_battle_anims(pack)?;
    require_battlers(pack)?;
    require_battle_messages(pack)?;
    require_field_messages(pack)?;
    require_trainer_defeat_speeches(pack)?;
    require_sight_trainer_intro_speeches(pack)?;
    require_trainer_class_names(pack)?;
    require_interface_images(pack)?;
    require_interface_palettes(pack)?;
    require_bag(pack, bag_ids)?;
    require_starter_chooser(pack)?;
    require_opening_scene(pack)?;
    require_evolution_scene(pack)?;
    require_poke_ball(pack)?;
    require_door_animation(pack)?;
    require_battle_interface(pack)?;
    require_naming_screen(pack)?;
    require_party_menu(pack)?;
    require_trainer_front(pack)?;
    require_trainer_battlers(pack)
}
