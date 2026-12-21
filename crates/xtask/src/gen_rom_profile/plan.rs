//! Owned mirror of `rom_import::Roots`, plus the per-root report.
//!
//! `Roots` is all `&'static` data, which a running generator cannot build.
//! These types hold the same facts as owned strings and vectors;
//! [`super::emit`] turns them into the `const` the profile module ships.

use rom_import::Encoding;

/// How a located root's address was settled, for the report and the `--map`
/// cross-check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// Exactly one place in the ROM held the expected bytes.
    UniqueSignature,
    /// The bytes appeared more than once; a struct field or an adjacent,
    /// already-unique root chose between them.
    StructDerived,
    /// The address came from a pointer inside an already-located struct,
    /// never from a search.
    PointerWalk,
    /// Several addresses held the root's bytes, all identical, and nothing
    /// in the ROM distinguishes them, so the choice is arbitrary.
    ///
    /// Sound only because the importer reads bytes: every candidate yields
    /// the same pack entry. Never use it where the copies differ, or where a
    /// table or an adjacency could decide.
    ArbitraryAmongIdentical,
}

impl Resolution {
    /// The word the report prints for this resolution.
    pub const fn label(self) -> &'static str {
        match self {
            Self::UniqueSignature => "unique",
            Self::StructDerived => "struct",
            Self::PointerWalk => "pointer",
            Self::ArbitraryAmongIdentical => "identical",
        }
    }
}

/// What the `--map` cross-check asserts about the linker-map symbol at a
/// root's address.
///
/// Exact where the symbol name follows from the pack id and upstream
/// declares it global; only "some symbol
/// starts here" where it does not (a map layout's symbol is generated at
/// build time and is absent from the checkout); nothing where the address is
/// deliberately inside another symbol or the symbol is `static` and so
/// absent from the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolExpectation {
    /// The address is inside another symbol; nothing to assert.
    Interior,
    /// Some symbol must start here; its name is not derivable.
    Unnamed,
    /// A symbol with exactly this name must start here.
    Exact(String),
    /// Upstream declares the root `static`, so the symbol is local to its
    /// translation unit and an ordinary linker map does not list it. The
    /// name documents the root; nothing in a map can confirm it.
    Local(String),
    /// A symbol whose name contains every one of these fragments must start
    /// here. For assets whose `static` and global spellings differ only in
    /// prefix.
    Contains(Vec<String>),
}

/// One line of the generator's report: a root, where it landed, and how.
#[derive(Debug, Clone)]
pub struct ReportLine {
    /// The pack id, or the upstream symbol's role for a root with no pack
    /// entry of its own (`tileset/general` names its `struct Tileset`).
    pub id: String,
    /// The GBA bus address.
    pub addr: u32,
    /// The root's length in bytes, decompressed.
    pub len: u32,
    /// How the address was settled.
    pub resolution: Resolution,
    /// What a linker map should say about this address.
    pub symbol: SymbolExpectation,
    /// Context a report reader needs to interpret the line, such as how a
    /// duplicate was resolved, what was counted or seeded, or which map
    /// symbols the `--map` cross-check found.
    pub note: Option<String>,
}

impl ReportLine {
    /// A line for a root found at a unique byte signature, with no symbol
    /// name derived.
    pub fn unique(id: impl Into<String>, addr: u32, len: u32) -> Self {
        Self {
            id: id.into(),
            addr,
            len,
            resolution: Resolution::UniqueSignature,
            symbol: SymbolExpectation::Unnamed,
            note: None,
        }
    }

    /// Replace the resolution.
    #[must_use]
    pub const fn with(mut self, resolution: Resolution) -> Self {
        self.resolution = resolution;
        self
    }

    /// Set the symbol expectation directly.
    #[must_use]
    pub fn with_symbol(mut self, symbol: SymbolExpectation) -> Self {
        self.symbol = symbol;
        self
    }

    /// Mark the address as interior to another symbol.
    #[must_use]
    pub fn interior(mut self) -> Self {
        self.symbol = SymbolExpectation::Interior;
        self
    }

    /// Require a linker map to name exactly this symbol at the address.
    #[must_use]
    pub fn symbol(mut self, name: impl Into<String>) -> Self {
        self.symbol = SymbolExpectation::Exact(name.into());
        self
    }

    /// Record the upstream name of a `static` root a linker map cannot list.
    #[must_use]
    pub fn local_symbol(mut self, name: impl Into<String>) -> Self {
        self.symbol = SymbolExpectation::Local(name.into());
        self
    }

    /// Require a linker map to name a symbol containing every fragment.
    #[must_use]
    pub fn symbol_contains<I, S>(mut self, fragments: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.symbol = SymbolExpectation::Contains(fragments.into_iter().map(Into::into).collect());
        self
    }

    /// Set the report note.
    #[must_use]
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// The interface images and palettes.
#[derive(Debug, Clone)]
pub struct InterfacePlan {
    /// Every `interface/image/*` sheet.
    pub images: Vec<ImagePlan>,
    /// Every `interface/palette/*` bank.
    pub palettes: Vec<PalettePlan>,
}

/// An image root, owned.
#[derive(Debug, Clone)]
pub struct ImagePlan {
    /// The pack id this root produces.
    pub id: String,
    /// The GBA bus address.
    pub addr: u32,
    /// How the bytes are stored.
    pub encoding: Encoding,
    /// Bits per pixel as the ROM packs the tiles.
    pub rom_bit_depth: u8,
    /// Bits per pixel the pack entry records.
    pub pack_bit_depth: u8,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `gbagfx`'s `-mwidth`, in tiles.
    pub metatile_width: u32,
    /// `gbagfx`'s `-mheight`, in tiles.
    pub metatile_height: u32,
    /// How many 8x8 tiles the ROM stores.
    pub tile_count: u32,
}

/// A palette root, owned.
#[derive(Debug, Clone)]
pub struct PalettePlan {
    /// The pack id this root produces.
    pub id: String,
    /// The GBA bus address.
    pub addr: u32,
    /// How many colours to read.
    pub color_count: u16,
    /// How the ROM stores the colours.
    pub encoding: Encoding,
}

/// A blob root, owned.
#[derive(Debug, Clone)]
pub struct BlobPlan {
    /// The pack id this root produces.
    pub id: String,
    /// The GBA bus address.
    pub addr: u32,
    /// How the bytes are stored.
    pub encoding: Encoding,
    /// Length in bytes, after decompression.
    pub len: u32,
}

/// A tileset root, owned.
#[derive(Debug, Clone)]
pub struct TilesetPlan {
    /// The normalized pack name.
    pub name: String,
    /// Where the upstream struct itself sits.
    pub struct_addr: u32,
    /// The struct's `isCompressed` field.
    pub is_compressed: bool,
    /// The struct's `isSecondary` field.
    pub is_secondary: bool,
    /// The tile sheet the struct points at.
    pub tiles: ImagePlan,
    /// The palette banks this root owns.
    pub palettes: Vec<PalettePlan>,
    /// The metatile table.
    pub metatiles: BlobPlan,
    /// The metatile attribute table.
    pub metatile_attributes: BlobPlan,
    /// The struct's `callback` field.
    pub callback: u32,
    /// The animations this tileset drives.
    pub anims: Vec<TileAnimPlan>,
}

/// A tileset animation, owned.
#[derive(Debug, Clone)]
pub struct TileAnimPlan {
    /// The normalized pack name.
    pub name: String,
    /// The frames, in pack-id order.
    pub frames: Vec<ImagePlan>,
}

/// The title screen's roots, owned.
#[derive(Debug, Clone)]
pub struct TitleScreenPlan {
    /// Every image root in this domain.
    pub images: Vec<ImagePlan>,
    /// Every tilemap blob in this domain.
    pub tilemaps: Vec<BlobPlan>,
    /// The palette banks this root owns.
    pub palettes: Vec<PalettePlan>,
    /// `gTitleScreenBgPalettes`.
    pub bg_palettes: u32,
}

/// The object-event sprite roots, owned.
#[derive(Debug, Clone)]
pub struct SpritePlan {
    /// `sObjectEventSpritePalettes`.
    pub palette_table: u32,
    /// Every sprite sheet: the object-event sheets and the tall-grass
    /// field-effect sheet.
    pub sheets: Vec<ImagePlan>,
    /// The object-event palette banks, each named by `sObjectEventSpritePalettes`.
    pub palettes: Vec<PalettePlan>,
    /// The field-effect palette banks, which the object-event palette table
    /// does not name.
    pub field_effect_palettes: Vec<PalettePlan>,
}

/// A map layout root, owned.
#[derive(Debug, Clone)]
pub struct MapLayoutPlan {
    /// The normalized pack name.
    pub name: String,
    /// Where the upstream struct itself sits.
    pub struct_addr: u32,
    /// Width in metatiles.
    pub width: u32,
    /// Height in metatiles.
    pub height: u32,
    /// The `map.bin` grid.
    pub map: BlobPlan,
    /// The `border.bin` block.
    pub border: BlobPlan,
    /// The struct's `primaryTileset` field.
    pub primary_tileset: u32,
    /// The struct's `secondaryTileset` field.
    pub secondary_tileset: u32,
}

/// A Latin glyph sheet root, owned.
#[derive(Debug, Clone)]
pub struct FontPlan {
    /// The pack id this root produces.
    pub id: String,
    /// The GBA bus address.
    pub addr: u32,
    /// Length in bytes, after decompression.
    pub len: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Bits per pixel.
    pub bit_depth: u8,
}

/// The text-window roots, owned.
#[derive(Debug, Clone)]
pub struct TextWindowPlan {
    /// Every image root in this domain.
    pub images: Vec<ImagePlan>,
    /// The palette banks this root owns.
    pub palettes: Vec<PalettePlan>,
    /// `sTextWindowPalettes`.
    pub window_palettes: u32,
}

/// One song's roots, owned.
#[derive(Debug, Clone)]
pub struct SongPlan {
    /// The pack id this root produces.
    pub id: String,
    /// The `MUS_*` index into `gSongTable`.
    pub index: u16,
    /// The `SongHeader` the table entry points at.
    pub header: u32,
    /// The header's `trackCount`.
    pub track_count: u8,
    /// The voicegroup the header plays through.
    pub voicegroup: u32,
}

/// One voicegroup's roots, owned.
#[derive(Debug, Clone)]
pub struct VoicegroupPlan {
    /// The pack id this root produces.
    pub id: String,
    /// The upstream symbol label, minus its prefix.
    pub label: String,
    /// The GBA bus address.
    pub addr: u32,
    /// The declared `starting_note` bias.
    pub starting_note: u8,
    /// How many slots the upstream `.inc` declares.
    pub declared_slots: u16,
}

/// One key-split table's roots, owned.
#[derive(Debug, Clone)]
pub struct KeysplitPlan {
    /// The upstream symbol label, minus its prefix.
    pub label: String,
    /// The GBA bus address.
    pub addr: u32,
    /// The declared `starting_note` bias.
    pub starting_note: u8,
    /// How many notes the table maps.
    pub len: u16,
}

/// One sample's roots, owned.
#[derive(Debug, Clone)]
pub struct SamplePlan {
    /// The pack id this root produces.
    pub id: String,
    /// The GBA bus address.
    pub addr: u32,
    /// The `WaveData` header length, `0` if none.
    pub header_len: u32,
    /// The PCM payload length in bytes.
    pub data_len: u32,
}

/// The species cry tables and their samples, owned.
#[derive(Debug, Clone)]
pub struct CryPlan {
    /// `gCryTable`.
    pub normal: u32,
    /// `gCryTable_Reverse`.
    pub reverse: u32,
    /// Every cry sample in table order. `data_len` is the decoded count.
    pub samples: Vec<SamplePlan>,
}

/// The audio roots, owned.
#[derive(Debug, Clone)]
pub struct AudioPlan {
    /// `gSongTable`.
    pub song_table: u32,
    /// Every located song. A `Vec` because the emitter and the runtime
    /// importer iterate songs generically.
    pub songs: Vec<SongPlan>,
    /// Every voicegroup reached from that song.
    pub voicegroups: Vec<VoicegroupPlan>,
    /// Every key-split table those voicegroups use.
    pub keysplits: Vec<KeysplitPlan>,
    /// Every `DirectSound` sample.
    pub direct_sound: Vec<SamplePlan>,
    /// Every CGB programmable-wave table.
    pub programmable_wave: Vec<SamplePlan>,
    /// The species cries, or `None` for a pack that holds none.
    pub cry: Option<CryPlan>,
}

/// One special battle-message template's root, owned.
#[derive(Debug, Clone)]
pub struct SpecialMessagePlan {
    /// The upstream symbol, as `SPECIAL_TEMPLATES` spells it.
    pub symbol: &'static str,
    /// The GBA bus address of the template's token stream.
    pub addr: u32,
}

/// The battle-message roots, owned.
#[derive(Debug, Clone)]
pub struct BattleMessagePlan {
    /// `gBattleStringsTable`.
    pub table: u32,
    /// Every special template, in `SPECIAL_TEMPLATES` order.
    pub specials: Vec<SpecialMessagePlan>,
}

/// One field message's root, owned.
#[derive(Debug, Clone)]
pub struct FieldMessageRootPlan {
    /// The upstream symbol, as `FieldMessage::symbol` spells it.
    pub symbol: &'static str,
    /// The GBA bus address of the message's token stream.
    pub addr: u32,
}

/// The field-message roots, owned.
#[derive(Debug, Clone)]
pub struct FieldMessagePlan {
    /// Every field message, in `FieldMessage::ALL` order.
    pub messages: Vec<FieldMessageRootPlan>,
}

/// One start-menu message's root, owned.
#[derive(Debug, Clone)]
pub struct StartMenuMessageRootPlan {
    /// The upstream symbol, as `StartMenuMessage::symbol` spells it.
    pub symbol: &'static str,
    /// The GBA bus address of the message's token stream.
    pub addr: u32,
}

/// The start-menu message roots, owned.
#[derive(Debug, Clone)]
pub struct StartMenuMessagePlan {
    /// Every start-menu message, in `StartMenuMessage::ALL` order.
    pub messages: Vec<StartMenuMessageRootPlan>,
}

/// One intro-speech message's root, owned.
#[derive(Debug, Clone)]
pub struct IntroSpeechRootPlan {
    /// The upstream symbol, as `INTRO_SPEECH_LABELS` spells it.
    pub symbol: &'static str,
    /// The GBA bus address of the message's token stream.
    pub addr: u32,
}

/// The intro-speech roots, owned.
#[derive(Debug, Clone)]
pub struct IntroSpeechPlan {
    /// Every intro message, in `INTRO_SPEECH_LABELS` order.
    pub messages: Vec<IntroSpeechRootPlan>,
}

/// One trainer defeat speech's root, owned.
#[derive(Debug, Clone)]
pub struct TrainerDefeatSpeechRootPlan {
    /// The upstream label, as `TrainerDefeatSpeechContext::symbol` spells it.
    pub symbol: &'static str,
    /// The GBA bus address of the speech's token stream.
    pub addr: u32,
    /// The GBA bus address of the `trainerbattle` command that names the
    /// speech, for one whose text alone does not identify it.
    pub script: Option<u32>,
}

/// The trainer defeat-speech roots, owned.
#[derive(Debug, Clone)]
pub struct TrainerDefeatSpeechPlan {
    /// Every speech, in `TrainerDefeatSpeechContext::ALL` order.
    pub speeches: Vec<TrainerDefeatSpeechRootPlan>,
}

/// One sight-trainer intro speech's root, owned.
#[derive(Debug, Clone)]
pub struct SightTrainerIntroSpeechRootPlan {
    /// The object-event script, as `assets::SIGHT_TRAINER_INTRO_SCRIPTS` spells it.
    pub symbol: &'static str,
    /// The GBA bus address of the speech's token stream.
    pub addr: u32,
    /// The GBA bus address of the `trainerbattle` command that names the speech.
    pub script: u32,
}

/// The sight-trainer intro-speech roots, owned.
#[derive(Debug, Clone)]
pub struct SightTrainerIntroSpeechPlan {
    /// Every speech, in `assets::SIGHT_TRAINER_INTRO_SCRIPTS` order.
    pub speeches: Vec<SightTrainerIntroSpeechRootPlan>,
}

/// Mom's fresh-save message root, owned.
#[derive(Debug, Clone)]
pub struct MomFreshSaveMessagePlan {
    /// The GBA bus address of the message's token stream.
    pub addr: u32,
    /// The GBA bus address of Mom's script, whose `msgbox` names the message.
    pub script: u32,
}

/// The trainer class-name table's root, owned.
#[derive(Debug, Clone)]
pub struct TrainerClassNamePlan {
    /// The GBA bus address of `gTrainerClassNames`, 66 rows of 13 bytes.
    pub addr: u32,
}

/// The summary screen's move and contest roots, owned.
#[derive(Debug, Clone)]
pub struct SummaryMovePlan {
    /// `gMoveDescriptionPointers`.
    pub descriptions: u32,
    /// `gContestMoves`.
    pub contest_moves: u32,
    /// `gContestEffects`.
    pub contest_effects: u32,
    /// `gContestEffectDescriptionPointers`.
    pub effect_descriptions: u32,
}

/// The summary screen's identity and met-location roots, owned.
#[derive(Debug, Clone)]
pub struct SummaryIdentityPlan {
    /// `gNatureNamePointers`.
    pub natures: u32,
    /// `gRegionMapEntries`.
    pub region_map_entries: u32,
    /// `gText_Ferry`.
    pub ferry: u32,
    /// `gText_SecretBase`.
    pub secret_base: u32,
    /// `gText_Hideout`.
    pub hideout: u32,
    /// `sSpeciesToNationalPokedexNum`.
    pub species_to_national: u32,
}

/// One battle-animation program's root, owned.
#[derive(Debug, Clone)]
pub struct AnimProgramPlan {
    /// The upstream label, as the catalog spells it.
    pub symbol: String,
    /// The GBA bus address of the program's first command.
    pub addr: u32,
    /// The bytes through the program's first terminator.
    pub len: u16,
}

/// A sprite template or task function a script command names, owned.
#[derive(Debug, Clone)]
pub struct AnimSymbolPlan {
    /// The upstream C identifier.
    pub symbol: String,
    /// The address the command operand holds.
    pub addr: u32,
}

/// The battle-animation roots, owned.
#[derive(Debug, Clone)]
pub struct BattleAnimationPlan {
    /// The four selector tables, in `AnimationTable::ALL` order.
    pub tables: [u32; 4],
    /// Every program, in catalog order.
    pub programs: Vec<AnimProgramPlan>,
    /// Every `createsprite` template, by name.
    pub templates: Vec<AnimSymbolPlan>,
    /// Every task function, by name.
    pub tasks: Vec<AnimSymbolPlan>,
    /// The program each selector runs, as a position in `programs`.
    pub selectors: Vec<u16>,
}

/// The ordinary-bag roots, owned.
#[derive(Debug, Clone)]
pub struct BagPlan {
    /// Every `bag/image/*` and `bag/item-icon/image/*` root.
    pub images: Vec<ImagePlan>,
    /// Every `bag/palette/*` and `bag/item-icon/palette/*` root.
    pub palettes: Vec<PalettePlan>,
    /// Every `bag/raw/*` root.
    pub raws: Vec<BlobPlan>,
}

/// One species' battler roots, owned.
#[derive(Debug, Clone)]
pub struct BattlerSpeciesPlan {
    /// The species' `SPECIES_*` value.
    pub species: u16,
    /// The front image.
    pub front: ImagePlan,
    /// The back image.
    pub back: ImagePlan,
    /// The normal palette.
    pub normal: PalettePlan,
    /// The shiny palette.
    pub shiny: PalettePlan,
}

/// The static battler art, owned.
#[derive(Debug, Clone)]
pub struct BattlerPlan {
    /// `gMonStillFrontPicTable`.
    pub front_table: u32,
    /// `gMonBackPicTable`.
    pub back_table: u32,
    /// `gMonPaletteTable`.
    pub palette_table: u32,
    /// `gMonShinyPaletteTable`.
    pub shiny_palette_table: u32,
    /// Every species with pack entries.
    pub species: Vec<BattlerSpeciesPlan>,
}

/// The starter chooser's roots, owned.
#[derive(Debug, Clone)]
pub struct StarterChooserPlan {
    /// Every `starter-chooser/image/*` root.
    pub images: Vec<ImagePlan>,
    /// Every `starter-chooser/palette/*` root.
    pub palettes: Vec<PalettePlan>,
    /// Every `starter-chooser/raw/*` tilemap root.
    pub tilemaps: Vec<BlobPlan>,
}

/// Birch's speech scene and the wall clock, owned.
#[derive(Debug, Clone)]
pub struct OpeningScenePlan {
    /// Every `opening-scene/image/*` root.
    pub images: Vec<ImagePlan>,
    /// Every `opening-scene/palette/*` root.
    pub palettes: Vec<PalettePlan>,
    /// Every `opening-scene/raw/*` tilemap root.
    pub tilemaps: Vec<BlobPlan>,
}

/// The evolution scene's background and sparkle sprite, owned.
#[derive(Debug, Clone)]
pub struct EvolutionScenePlan {
    /// Every `evolution-scene/image/*` root.
    pub images: Vec<ImagePlan>,
    /// Every `evolution-scene/palette/*` root.
    pub palettes: Vec<PalettePlan>,
    /// Every `evolution-scene/raw/*` tilemap root.
    pub tilemaps: Vec<BlobPlan>,
}

/// The Poké Ball's roots, owned.
#[derive(Debug, Clone)]
pub struct PokeBallPlan {
    /// `gBallSpriteSheets`.
    pub sheet_table: u32,
    /// `gBallSpritePalettes`.
    pub palette_table: u32,
    /// The closed-ball sheet.
    pub sheet: ImagePlan,
    /// The Poké Ball palette.
    pub palette: PalettePlan,
    /// The opened-ball sheet.
    pub open_sheet: ImagePlan,
}

/// One row of the door table, owned.
#[derive(Debug, Clone)]
pub struct DoorRowPlan {
    /// The door metatile the row animates.
    pub metatile: u16,
    /// The normalized name of the row's sheet.
    pub sheet: String,
    /// The bus address of the row's eight-byte palette-bank array.
    pub palette_slots: u32,
}

/// The door animations' roots, owned.
#[derive(Debug, Clone)]
pub struct DoorAnimationPlan {
    /// `sDoorAnimGraphicsTable`.
    pub table: u32,
    /// The table's rows, in ROM order.
    pub rows: Vec<DoorRowPlan>,
    /// Every door sheet the rows name.
    pub images: Vec<ImagePlan>,
}

/// One trainer front picture's roots, owned.
#[derive(Debug, Clone)]
pub struct TrainerFrontPicPlan {
    /// The picture's `TRAINER_PIC_*` value, the row index in both tables.
    pub trainer_pic: u16,
    /// The front image.
    pub front: ImagePlan,
    /// The palette.
    pub palette: PalettePlan,
}

/// The Birch-speech trainer front pictures, owned.
#[derive(Debug, Clone)]
pub struct TrainerFrontPlan {
    /// `gTrainerFrontPicTable`.
    pub front_table: u32,
    /// `gTrainerFrontPicPaletteTable`.
    pub palette_table: u32,
    /// Brendan, then May.
    pub trainers: Vec<TrainerFrontPicPlan>,
}

/// One trainer back picture's root, owned.
#[derive(Debug, Clone)]
pub struct TrainerBackPlan {
    /// The trainer's front picture index, naming the front plan whose palette it shares.
    pub trainer_pic: u16,
    /// The picture's `TRAINER_BACK_PIC_*` value, the row index in both back tables.
    pub back_pic: u16,
    /// The uncompressed four-frame sheet.
    pub back: ImagePlan,
}

/// The Brendan and May trainer battlers, owned.
#[derive(Debug, Clone)]
pub struct TrainerBattlerPlan {
    /// The `trainer/` front pictures and palettes, with the front tables.
    pub front: TrainerFrontPlan,
    /// `gTrainerBackPicTable`.
    pub back_table: u32,
    /// `gTrainerBackPicPaletteTable`.
    pub back_palette_table: u32,
    /// Brendan, then May.
    pub backs: Vec<TrainerBackPlan>,
}

/// The battle textbox, menu text palettes, health-box elements, and battle
/// bar, owned.
#[derive(Debug, Clone)]
pub struct BattleInterfacePlan {
    /// Every `battle-interface/image/*` root.
    pub images: Vec<ImagePlan>,
    /// Every `battle-interface/palette/*` root.
    pub palettes: Vec<PalettePlan>,
    /// Every `battle-interface/raw/*` tilemap root.
    pub tilemaps: Vec<BlobPlan>,
    /// The thirteen `battle-interface/raw/healthbox_element/*` roots, in
    /// `gHealthboxElementsGfxTable` order.
    pub healthbox_elements: Vec<BlobPlan>,
    /// `battle-interface/raw/battle_bar`.
    pub battle_bar: BlobPlan,
}

/// The naming screen's sheets, palettes, and tilemaps, owned.
#[derive(Debug, Clone)]
pub struct NamingScreenPlan {
    /// Every `naming-screen/image/*` root.
    pub images: Vec<ImagePlan>,
    /// Every `naming-screen/palette/*` root.
    pub palettes: Vec<PalettePlan>,
    /// Every `naming-screen/raw/*` tilemap root.
    pub tilemaps: Vec<BlobPlan>,
}

/// The party menu's sheets, palettes, and maps, owned.
#[derive(Debug, Clone)]
pub struct PartyMenuPlan {
    /// Every `party-menu/image/*` root.
    pub images: Vec<ImagePlan>,
    /// Every `party-menu/palette/*` root.
    pub palettes: Vec<PalettePlan>,
    /// Every `party-menu/raw/*` map root.
    pub tilemaps: Vec<BlobPlan>,
}

/// Everything one generator run derived.
#[derive(Debug, Clone)]
pub struct ProfilePlan {
    /// The bundled tilesets.
    pub tilesets: Vec<TilesetPlan>,
    /// The title screen.
    pub title_screen: TitleScreenPlan,
    /// Object-event sprites and palettes.
    pub sprites: SpritePlan,
    /// The bundled map layouts.
    pub layouts: Vec<MapLayoutPlan>,
    /// The Latin glyph sheets.
    pub fonts: Vec<FontPlan>,
    /// Font bitmaps that are ordinary tile sheets: the keypad-icon sheet.
    pub font_images: Vec<ImagePlan>,
    /// Text-window frames and palettes.
    pub text_window: TextWindowPlan,
    /// Interface images and palettes.
    pub interface: InterfacePlan,
    /// The checkpoint songs and everything they play through.
    pub audio: AudioPlan,
    /// The battle-message token table.
    pub battle_messages: BattleMessagePlan,
    /// The field-message token table.
    pub field_messages: FieldMessagePlan,
    /// The start-menu message roots.
    pub start_menu_messages: StartMenuMessagePlan,
    /// The intro-speech token table.
    pub intro_speeches: IntroSpeechPlan,
    /// The trainer defeat-speech table.
    pub trainer_defeat_speeches: TrainerDefeatSpeechPlan,
    /// The sight-trainer intro-speech table.
    pub sight_trainer_intro_speeches: SightTrainerIntroSpeechPlan,
    /// Mom's fresh-save message.
    pub mom_fresh_save_message: MomFreshSaveMessagePlan,
    /// The trainer class display-name table.
    pub trainer_class_names: TrainerClassNamePlan,
    /// The summary screen's move descriptions and contest records.
    pub summary_moves: SummaryMovePlan,
    /// The summary screen's nature names, region-map section names and species conversion.
    pub summary_identity: SummaryIdentityPlan,
    /// The battle-animation program catalog.
    pub battle_anims: BattleAnimationPlan,
    /// The ordinary bag's images, palettes, and tilemap.
    pub bag: BagPlan,
    /// The starter chooser's sheets, palettes, and background tilemaps.
    pub starter_chooser: StarterChooserPlan,
    /// Birch's speech scene and the wall clock.
    pub opening_scene: OpeningScenePlan,
    /// The evolution scene's background and sparkle sprite.
    pub evolution_scene: EvolutionScenePlan,
    /// The battle textbox and menu text palettes.
    pub battle_interface: BattleInterfacePlan,
    /// The naming screen's sheets, palettes, and tilemaps.
    pub naming_screen: NamingScreenPlan,
    /// The party menu's sheets, palettes, and maps.
    pub party_menu: PartyMenuPlan,
    /// The static battler art.
    pub battlers: BattlerPlan,
    /// The Poké Ball's sheet, palette, and opened-ball sheet.
    pub poke_ball: PokeBallPlan,
    /// The door animations' table and sheets.
    pub door_animation: DoorAnimationPlan,
    /// The Birch-speech trainer front pictures.
    pub trainer_front: TrainerFrontPlan,
    /// The Brendan and May trainer battlers.
    pub trainer_battlers: TrainerBattlerPlan,
}

#[cfg(test)]
mod tests {
    use super::{ReportLine, Resolution, SymbolExpectation};

    #[test]
    fn a_report_line_records_how_its_address_was_settled() {
        let line = ReportLine::unique("tileset/general/tiles", 0x0800_0010, 32);
        assert_eq!(line.resolution, Resolution::UniqueSignature);
        assert_eq!(line.symbol, SymbolExpectation::Unnamed);
        assert!(line.note.is_none());

        let derived = ReportLine::unique("sprite/palette/brendan", 0x0800_0020, 32)
            .with(Resolution::StructDerived)
            .interior()
            .note("three identical banks");
        assert_eq!(derived.resolution, Resolution::StructDerived);
        assert_eq!(derived.symbol, SymbolExpectation::Interior);
        assert_eq!(derived.note.as_deref(), Some("three identical banks"));
    }

    #[test]
    fn a_report_line_carries_the_symbol_a_map_should_name() {
        let exact = ReportLine::unique("x", 0x0800_0000, 4).symbol("gTileset_General");
        assert_eq!(
            exact.symbol,
            SymbolExpectation::Exact("gTileset_General".to_owned())
        );
        let loose = ReportLine::unique("x", 0x0800_0000, 4).symbol_contains([
            "TitleScreen",
            "Rayquaza",
            "Gfx",
        ]);
        assert_eq!(
            loose.symbol,
            SymbolExpectation::Contains(vec![
                "TitleScreen".to_owned(),
                "Rayquaza".to_owned(),
                "Gfx".to_owned(),
            ])
        );
    }

    #[test]
    fn every_resolution_has_a_short_label() {
        assert_eq!(Resolution::UniqueSignature.label(), "unique");
        assert_eq!(Resolution::StructDerived.label(), "struct");
        assert_eq!(Resolution::PointerWalk.label(), "pointer");
        assert_eq!(Resolution::ArbitraryAmongIdentical.label(), "identical");
    }
}
