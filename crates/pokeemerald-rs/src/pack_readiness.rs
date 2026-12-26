//! Runtime requirements from the supported importer's compiled asset inventory.
//! Addresses and ROM bytes are never read while checking an installed pack.

use std::path::Path;

use assets::pack::{ConsumerConstraint, PackReadinessError, RequiredAsset};
use assets::{AssetPack, EntryKind};
use rom_import::{BlobRoot, ImageRoot, PaletteRoot, Roots};

/// Load the selected pack only if its format and game content are compatible.
///
/// Application release versions do not affect compatibility. Extra entries
/// are allowed and supported payload schemas are checked throughout the pack.
///
/// # Errors
/// Returns the first [`PackReadinessError`] with the pack path and extraction
/// guidance. The pack and saved game remain untouched.
pub fn load_ready_pack(path: &Path) -> Result<AssetPack, PackReadinessError> {
    let pack = AssetPack::load_ready(path, &Requirements::for_game().0)?;
    check_text_decodes(&pack)
        .map_err(|(id, reason)| PackReadinessError::invalid_asset(path, id, reason))?;
    Ok(pack)
}

/// Text the game decodes with the runtime text codec must hold only bytes that
/// codec knows. The pack reader checks token boundaries alone. The dialog that
/// reads Mom's message drops it when the decode fails, and a battle does not
/// start when a battle string, a trainer class name or a defeat speech fails.
/// A battle template the game prints must also hold only placeholders the
/// battle text expander resolves, or the message that prints it fails.
fn check_text_decodes(pack: &AssetPack) -> Result<(), (&'static str, String)> {
    let decodes = |id, stream: &[u8]| {
        engine::text::decode(stream)
            .map(|_| ())
            .map_err(|err| (id, err.to_string()))
    };
    if let Ok(message) = pack.mom_fresh_save_message() {
        decodes(rom_import::MOM_FRESH_SAVE_MESSAGE_PACK_ID, message.tokens())?;
    }
    if let Ok(table) = pack.battle_messages() {
        let special = (0..).map_while(|index| table.special(index));
        for stream in table.strings().map(|(_, stream)| stream).chain(special) {
            decodes(rom_import::BATTLE_MESSAGE_PACK_ID, stream)?;
        }
        if let Some(reason) = crate::battle_narration::unexpandable_template(&table) {
            return Err((rom_import::BATTLE_MESSAGE_PACK_ID, reason));
        }
    }
    if let Ok(classes) = pack.trainer_class_names() {
        for class in 0..=u8::MAX {
            if let Some(name) = classes.name(assets::TrainerClass(class)) {
                decodes(rom_import::TRAINER_CLASS_NAME_PACK_ID, name)?;
            }
        }
    }
    if let Ok(speeches) = pack.trainer_defeat_speeches() {
        for context in assets::TrainerDefeatSpeechContext::ALL {
            decodes(
                rom_import::TRAINER_DEFEAT_SPEECH_PACK_ID,
                speeches.speech(context),
            )?;
        }
    }
    Ok(())
}

/// The entry ids [`load_ready_pack`] requires. A pack holding only these must
/// be ready and play from boot through NEW GAME, the first battle, and CONTINUE.
pub fn required_pack_ids() -> impl Iterator<Item = String> {
    Requirements::for_game().0.into_iter().map(|asset| asset.id)
}

/// The song the title screen starts as its music.
const TITLE_SONG_ID: &str = "audio/song/mus_title";

struct Requirements(Vec<RequiredAsset>);

impl Requirements {
    fn for_game() -> Self {
        let mut required = Self(Vec::new());
        required.add_roots(&rom_import::EMERALD_US_REV0.roots);
        required
    }

    /// Domains no game screen reads stay optional, so adding one to the
    /// importer never forces players to extract again.
    fn add_roots(&mut self, roots: &Roots) {
        self.add_screen_graphics(roots);
        self.add_world_graphics(roots);
        self.add_audio_and_tables(roots);
    }

    fn add_screen_graphics(&mut self, roots: &Roots) {
        for image in roots
            .title_screen
            .images
            .iter()
            .chain(roots.sprites.sheets)
            .chain(roots.font_images)
            .chain(roots.text_window.images)
            .chain(roots.interface.images)
            .chain(roots.bag.images)
            .chain(roots.battle_interface.images)
            .chain(roots.naming_screen.images)
            .chain(roots.starter_chooser.images)
            .chain(roots.door_animation.images)
        {
            self.image(image);
        }
        for palette in roots
            .title_screen
            .palettes
            .iter()
            .chain(roots.sprites.palettes)
            .chain(roots.sprites.field_effect_palettes)
            .chain(roots.text_window.palettes)
            .chain(roots.interface.palettes)
            .chain(roots.bag.palettes)
            .chain(roots.battle_interface.palettes)
            .chain(roots.naming_screen.palettes)
            .chain(roots.starter_chooser.palettes)
        {
            self.palette(palette);
        }
        for blob in roots
            .title_screen
            .tilemaps
            .iter()
            .chain(roots.bag.raws)
            .chain(roots.battle_interface.tilemaps)
            .chain(roots.naming_screen.tilemaps)
            .chain(roots.starter_chooser.tilemaps)
        {
            self.blob(blob);
        }
    }

    fn add_world_graphics(&mut self, roots: &Roots) {
        for tileset in roots.tilesets {
            self.image(&tileset.tiles);
            for palette in tileset.palettes {
                self.palette(palette);
            }
            self.blob(&tileset.metatiles);
            self.blob(&tileset.metatile_attributes);
            for animation in tileset.anims {
                for frame in animation.frames {
                    self.image(frame);
                }
            }
        }
        for layout in roots.layouts {
            self.blob(&layout.map);
            self.blob(&layout.border);
        }
        for font in roots.fonts {
            self.0.push(RequiredAsset {
                id: font.id.into(),
                kind: EntryKind::Image {
                    width: font.width,
                    height: font.height,
                    bit_depth: font.bit_depth,
                },
                byte_len: None,
                consumer: None,
            });
        }
        for battler in roots.battlers.species {
            self.image(&battler.front);
            self.image(&battler.back);
            self.palette(&battler.normal);
            self.palette(&battler.shiny);
        }
    }

    fn add_audio_and_tables(&mut self, roots: &Roots) {
        for song in roots.audio.songs {
            self.raw(song.id);
            if song.id == TITLE_SONG_ID {
                // The title music is best-effort at runtime, so an
                // unroutable player or an unplayable voice would silently
                // start the game without it.
                if let Some(asset) = self.0.last_mut() {
                    asset.consumer = Some(ConsumerConstraint::PlayableSong {
                        players: crate::music::SessionSlot::ALL.len(),
                    });
                }
            }
        }
        for voicegroup in roots.audio.voicegroups {
            self.raw(voicegroup.id);
        }
        for sample in roots
            .audio
            .direct_sound
            .iter()
            .chain(roots.audio.programmable_wave)
        {
            self.raw(sample.id);
        }
        self.raw(rom_import::BATTLE_MESSAGE_PACK_ID);
        self.raw(rom_import::DOOR_ANIMATION_PACK_ID);
        if roots.mom_fresh_save_message.is_some() {
            self.raw(rom_import::MOM_FRESH_SAVE_MESSAGE_PACK_ID);
        }
        // Trainer battles read both tables when the opponent is introduced.
        if roots.trainer_class_names.is_some() {
            self.raw(rom_import::TRAINER_CLASS_NAME_PACK_ID);
        }
        if !roots.trainer_defeat_speeches.is_empty() {
            self.raw(rom_import::TRAINER_DEFEAT_SPEECH_PACK_ID);
        }
    }

    fn image(&mut self, root: &ImageRoot) {
        // The title renderer repacks this sheet at 4bpp although the pack
        // declares 8bpp, so an index above 15 passes metadata but fails there.
        let consumer = (root.id == crate::title::PRESS_START_IMAGE_ID)
            .then_some(ConsumerConstraint::ImagePixelDepth(4));
        self.0.push(RequiredAsset {
            id: root.id.into(),
            kind: EntryKind::Image {
                width: root.width,
                height: root.height,
                bit_depth: root.pack_bit_depth,
            },
            byte_len: None,
            consumer,
        });
    }

    fn palette(&mut self, root: &PaletteRoot) {
        self.0.push(RequiredAsset {
            id: root.id.into(),
            kind: EntryKind::Palette {
                color_count: root.color_count,
            },
            byte_len: None,
            consumer: None,
        });
    }

    fn blob(&mut self, root: &BlobRoot) {
        self.0.push(RequiredAsset {
            id: root.id.into(),
            kind: EntryKind::Raw,
            byte_len: Some(u64::from(root.len)),
            consumer: None,
        });
    }

    fn raw(&mut self, id: &str) {
        self.0.push(RequiredAsset {
            id: id.into(),
            kind: EntryKind::Raw,
            byte_len: None,
            consumer: None,
        });
    }
}

#[cfg(test)]
mod tests;
