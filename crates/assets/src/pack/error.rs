//! Asset-pack loading and lookup failures.

use std::fmt;
use std::path::PathBuf;

use crate::audio::AudioError;
use crate::event_scripts::EventScriptError;
use crate::pokedex::PokedexError;
use crate::SpeciesId;

use super::battle_message::BattleMessageError;
use super::field_message::FieldMessageError;
use super::intro_speech::IntroSpeechError;
use super::mom_fresh_save_message::MomFreshSaveMessageError;
use super::sight_trainer_intro_speech::SightTrainerIntroSpeechError;
use super::start_menu_message::StartMenuMessageError;
use super::summary_identity::SummaryIdentityError;
use super::summary_move::SummaryMoveError;
use super::trainer_class_names::TrainerClassNameError;
use super::trainer_defeat_speech::TrainerDefeatSpeechError;
use crate::battle_anim::BattleAnimationError;
use crate::TrainerPicId;

use super::format::FORMAT_VERSION;

/// A failure while loading or querying an [`AssetPack`](crate::pack::AssetPack).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackError {
    /// No file exists at the requested path.
    NotFound(PathBuf),
    /// Reading the pack failed for another I/O reason.
    ReadFailed(PathBuf, String),
    /// The file does not begin with [`super::format::MAGIC`].
    BadMagic,
    /// The file declares a version other than [`super::format::FORMAT_VERSION`].
    UnsupportedVersion(u32),
    /// The header or directory is malformed, or a payload range lies outside the file.
    Truncated,
    /// A directory entry has an unrecognized content-kind tag.
    BadEntryKind(u8),
    /// The pack has no entry with the requested asset id.
    UnknownAsset(String),
    /// An entry's [`super::EntryKind`] differs from the requested kind.
    WrongKind {
        /// Requested asset id.
        id: String,
        /// Requested content-kind label.
        expected: &'static str,
        /// Stored content-kind label.
        actual: &'static str,
    },
    /// A text-window palette is not one complete 16-colour GBA palette bank.
    MalformedTextWindowPalette {
        /// Palette asset id.
        id: String,
        /// Declared colour count.
        color_count: u16,
        /// Payload length in bytes.
        byte_len: usize,
    },
    /// A text-window image has dimensions that do not match its frame kind.
    TextWindowImageWrongDimensions {
        /// Image asset id.
        id: String,
        /// Declared width in pixels.
        width: u32,
        /// Declared height in pixels.
        height: u32,
        /// Required width in pixels.
        expected_width: u32,
        /// Required height in pixels.
        expected_height: u32,
    },
    /// A text-window image's payload length differs from its declared pixel count.
    MalformedTextWindowImage {
        /// Image asset id.
        id: String,
        /// Declared width in pixels.
        width: u32,
        /// Declared height in pixels.
        height: u32,
        /// Payload length in bytes.
        byte_len: usize,
    },
    /// A text-window image contains an index outside its bundled palette.
    TextWindowPixelOutsidePalette {
        /// Image asset id.
        id: String,
        /// Out-of-range palette index.
        pixel: u8,
        /// Bundled palette length.
        palette_len: u16,
    },
    /// A starter-chooser entry differs from the upstream graphic's shape.
    MalformedStarterAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A Poké Ball entry differs from the upstream graphic's shape.
    MalformedPokeBallAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A battler entry differs from the upstream graphic's shape.
    MalformedBattlerAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// The pack carries no battler art for this species.
    UnsupportedBattlerSpecies(SpeciesId),
    /// A trainer front picture entry differs from the upstream graphic's shape.
    MalformedTrainerPicAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// The pack carries no trainer picture for this identity.
    UnsupportedTrainerPic(TrainerPicId),
    /// A PC wallpaper entry differs from the upstream graphic's shape.
    MalformedPcWallpaperAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// The byte is not one of the non-default standard wallpapers (4 to 15).
    UnsupportedPcWallpaper(u8),
    /// A trainer battler entry differs from the upstream graphic's shape.
    MalformedTrainerBattlerAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// The pack carries no battler art for this trainer.
    UnsupportedTrainerBattler(TrainerPicId),
    /// An opening-scene entry (Birch's speech scene or the wall clock) differs
    /// from the upstream graphic's shape.
    MalformedOpeningSceneAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// An evolution-scene entry differs from the upstream graphic's shape.
    MalformedEvolutionSceneAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A Pokédex graphics entry differs from the upstream graphic's shape.
    MalformedPokedexGraphic {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A battle interface entry differs from the upstream graphic's shape.
    MalformedBattleInterfaceAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A party-menu graphics entry differs from the upstream graphic's shape.
    MalformedPartyMenuAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A door-animation entry differs from the upstream graphic's shape.
    MalformedDoorAnimationAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A battle-effect sprite entry differs from the upstream graphic's shape.
    MalformedBattleEffectAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A naming-screen entry differs from the upstream graphic's shape.
    MalformedNamingScreenAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// An ordinary-bag entry differs from the upstream graphic's shape.
    MalformedBagAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// The text printer's down-arrow sheet differs from the upstream graphic's shape.
    MalformedTextPrinterAsset {
        /// Asset id.
        id: String,
        /// What differs from the expected shape.
        detail: String,
    },
    /// A raw audio entry failed its schema's structural decode.
    AudioDecode {
        /// Audio asset id.
        id: String,
        /// Underlying schema error.
        source: AudioError,
    },
    /// The battle-message table failed its schema's structural decode.
    BattleMessageDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: BattleMessageError,
    },
    /// The field-message table failed its schema's structural decode.
    FieldMessageDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: FieldMessageError,
    },
    /// The trainer class-name table failed its schema's structural decode.
    TrainerClassNameDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: TrainerClassNameError,
    },
    /// The trainer defeat-speech table failed its schema's structural decode.
    TrainerDefeatSpeechDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: TrainerDefeatSpeechError,
    },
    /// The sight-trainer intro-speech table failed its schema's structural decode.
    SightTrainerIntroSpeechDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: SightTrainerIntroSpeechError,
    },
    /// The intro-speech table failed its schema's structural decode.
    IntroSpeechDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: IntroSpeechError,
    },
    /// The Mom fresh-save message record failed its schema's structural decode.
    MomFreshSaveMessageDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: MomFreshSaveMessageError,
    },
    /// The start-menu message table failed its schema's structural decode.
    StartMenuMessageDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: StartMenuMessageError,
    },
    /// The summary-screen move table failed its schema's structural decode.
    SummaryMoveDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: SummaryMoveError,
    },
    /// The summary-screen identity table failed its schema's structural decode.
    SummaryIdentityDecode {
        /// Table asset id.
        id: String,
        /// Underlying schema error.
        source: SummaryIdentityError,
    },
    /// The `battle-anim/catalog` entry failed its schema's decode.
    BattleAnimationDecode {
        /// Catalog asset id.
        id: String,
        /// Underlying schema error.
        source: BattleAnimationError,
    },
    /// The `script/events` entry failed its schema's decode.
    EventScriptDecode {
        /// Entry asset id.
        id: String,
        /// Underlying schema error.
        source: EventScriptError,
    },
    /// A reference into the `script/events` payload does not resolve: the
    /// root, table, symbol or standard-script slot is absent.
    EventScriptResolve {
        /// Entry asset id.
        id: String,
        /// Underlying lookup error.
        source: EventScriptError,
    },
    /// The `pokedex/data` entry failed its schema's decode.
    PokedexDecode {
        /// Pokédex asset id.
        id: String,
        /// Underlying schema error.
        source: PokedexError,
    },
}

impl fmt::Display for PackError {
    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive match keeps every pack diagnostic together"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(
                f,
                "asset pack not found at `{}`: players run `pokeemerald-rs --import-rom <path \
                 to your Pokemon Emerald (US) ROM>`; developers run `./init.sh` then \
                 `cargo xtask extract`",
                path.display()
            ),
            Self::ReadFailed(path, msg) => {
                write!(f, "reading asset pack `{}` failed: {msg}", path.display())
            }
            Self::BadMagic => write!(f, "asset pack: bad magic (not a pokeemerald-rs pack file)"),
            Self::UnsupportedVersion(version) => {
                let diagnosis = if *version > FORMAT_VERSION {
                    "the pack uses a newer format than this build supports"
                } else {
                    "the pack predates this build's format"
                };
                write!(
                    f,
                    "asset pack: unsupported format version `{version}`: {diagnosis}; players \
                     rebuild it with `pokeemerald-rs --import-rom <path to your Pokemon \
                     Emerald (US) ROM>`, developers with `cargo xtask extract`"
                )
            }
            Self::Truncated => write!(f, "asset pack: truncated or corrupt"),
            Self::BadEntryKind(byte) => write!(f, "asset pack: invalid entry kind byte `{byte}`"),
            Self::UnknownAsset(id) => write!(f, "asset pack: no entry with id `{id}`"),
            Self::WrongKind {
                id,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "asset pack: entry `{id}` is a {actual}, not a {expected}"
                )
            }
            Self::MalformedTextWindowPalette {
                id,
                color_count,
                byte_len,
            } => write!(
                f,
                "asset pack: text-window palette `{id}` declares {color_count} colours in \
                 {byte_len} bytes: expected exactly 16 colours in 32 bytes"
            ),
            Self::TextWindowImageWrongDimensions {
                id,
                width,
                height,
                expected_width,
                expected_height,
            } => write!(
                f,
                "asset pack: text-window image `{id}` is {width}x{height}: this frame kind \
                 requires exactly {expected_width}x{expected_height}"
            ),
            Self::MalformedTextWindowImage {
                id,
                width,
                height,
                byte_len,
            } => write!(
                f,
                "asset pack: text-window image `{id}` declares {width}x{height} pixels but \
                 carries {byte_len} payload bytes"
            ),
            Self::TextWindowPixelOutsidePalette {
                id,
                pixel,
                palette_len,
            } => write!(
                f,
                "asset pack: text-window image `{id}` has pixel index {pixel}: its bundled \
                 palette only has {palette_len} colours"
            ),
            Self::MalformedStarterAsset { id, detail } => {
                write!(f, "asset pack: starter-chooser entry `{id}` {detail}")
            }
            Self::MalformedPokeBallAsset { id, detail } => {
                write!(f, "asset pack: poke-ball entry `{id}` {detail}")
            }
            Self::MalformedBattlerAsset { id, detail } => {
                write!(f, "asset pack: battler entry `{id}` {detail}")
            }
            Self::UnsupportedBattlerSpecies(species) => write!(
                f,
                "asset pack: no battler art for species {}",
                species.index()
            ),
            Self::MalformedTrainerPicAsset { id, detail } => {
                write!(f, "asset pack: trainer picture entry `{id}` {detail}")
            }
            Self::MalformedPcWallpaperAsset { id, detail } => {
                write!(f, "asset pack: PC wallpaper entry `{id}` {detail}")
            }
            Self::UnsupportedPcWallpaper(byte) => write!(
                f,
                "asset pack: unsupported PC wallpaper id {byte}: expected 4..=15"
            ),
            Self::UnsupportedTrainerPic(pic) => write!(
                f,
                "asset pack: no trainer picture for index {}",
                pic.index()
            ),
            Self::MalformedTrainerBattlerAsset { id, detail } => {
                write!(f, "asset pack: trainer battler entry `{id}` {detail}")
            }
            Self::UnsupportedTrainerBattler(trainer) => write!(
                f,
                "asset pack: no trainer battler art for trainer picture {}",
                trainer.index()
            ),
            Self::MalformedOpeningSceneAsset { id, detail } => {
                write!(f, "asset pack: opening-scene entry `{id}` {detail}")
            }
            Self::MalformedEvolutionSceneAsset { id, detail } => {
                write!(f, "asset pack: evolution-scene entry `{id}` {detail}")
            }
            Self::MalformedPokedexGraphic { id, detail } => {
                write!(f, "asset pack: Pokédex graphics entry `{id}` {detail}")
            }
            Self::MalformedBattleInterfaceAsset { id, detail } => {
                write!(f, "asset pack: battle interface entry `{id}` {detail}")
            }
            Self::MalformedPartyMenuAsset { id, detail } => {
                write!(f, "asset pack: party-menu entry `{id}` {detail}")
            }
            Self::MalformedDoorAnimationAsset { id, detail } => {
                write!(f, "asset pack: door-animation entry `{id}` {detail}")
            }
            Self::MalformedBattleEffectAsset { id, detail } => {
                write!(f, "asset pack: battle-effect entry `{id}` {detail}")
            }
            Self::MalformedNamingScreenAsset { id, detail } => {
                write!(f, "asset pack: naming-screen entry `{id}` {detail}")
            }
            Self::MalformedBagAsset { id, detail } => {
                write!(f, "asset pack: bag entry `{id}` {detail}")
            }
            Self::MalformedTextPrinterAsset { id, detail } => {
                write!(f, "asset pack: text-printer entry `{id}` {detail}")
            }
            Self::AudioDecode { id, source } => {
                write!(
                    f,
                    "asset pack: audio entry `{id}` failed to decode: {source}"
                )
            }
            Self::BattleMessageDecode { id, source } => {
                write!(
                    f,
                    "asset pack: battle-message entry `{id}` failed to decode: {source}"
                )
            }
            Self::FieldMessageDecode { id, source } => {
                write!(
                    f,
                    "asset pack: field-message entry `{id}` failed to decode: {source}"
                )
            }
            Self::TrainerClassNameDecode { id, source } => {
                write!(
                    f,
                    "asset pack: trainer class-name entry `{id}` failed to decode: {source}"
                )
            }
            Self::IntroSpeechDecode { id, source } => {
                write!(
                    f,
                    "asset pack: intro-speech entry `{id}` failed to decode: {source}"
                )
            }
            Self::MomFreshSaveMessageDecode { id, source } => {
                write!(
                    f,
                    "asset pack: Mom fresh-save message entry `{id}` failed to decode: {source}"
                )
            }
            Self::StartMenuMessageDecode { id, source } => {
                write!(
                    f,
                    "asset pack: start-menu message entry `{id}` failed to decode: {source}"
                )
            }
            Self::SightTrainerIntroSpeechDecode { id, source } => {
                write!(
                    f,
                    "asset pack: sight-trainer intro-speech entry `{id}` failed to decode: {source}"
                )
            }
            Self::TrainerDefeatSpeechDecode { id, source } => {
                write!(
                    f,
                    "asset pack: trainer defeat-speech entry `{id}` failed to decode: {source}"
                )
            }
            Self::SummaryMoveDecode { id, source } => {
                write!(
                    f,
                    "asset pack: summary-move entry `{id}` failed to decode: {source}"
                )
            }
            Self::SummaryIdentityDecode { id, source } => {
                write!(
                    f,
                    "asset pack: summary-identity entry `{id}` failed to decode: {source}"
                )
            }
            Self::BattleAnimationDecode { id, source } => {
                write!(
                    f,
                    "asset pack: battle-animation entry `{id}` failed to decode: {source}"
                )
            }
            Self::EventScriptDecode { id, source } => {
                write!(
                    f,
                    "asset pack: event-script entry `{id}` failed to decode: {source}"
                )
            }
            Self::EventScriptResolve { id, source } => {
                write!(
                    f,
                    "asset pack: event-script reference does not resolve in `{id}`: {source}"
                )
            }
            Self::PokedexDecode { id, source } => {
                write!(
                    f,
                    "asset pack: Pokédex entry `{id}` failed to decode: {source}"
                )
            }
        }
    }
}

impl std::error::Error for PackError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AudioDecode { source, .. } => Some(source),
            Self::BattleMessageDecode { source, .. } => Some(source),
            Self::FieldMessageDecode { source, .. } => Some(source),
            Self::TrainerClassNameDecode { source, .. } => Some(source),
            Self::TrainerDefeatSpeechDecode { source, .. } => Some(source),
            Self::SightTrainerIntroSpeechDecode { source, .. } => Some(source),
            Self::IntroSpeechDecode { source, .. } => Some(source),
            Self::MomFreshSaveMessageDecode { source, .. } => Some(source),
            Self::StartMenuMessageDecode { source, .. } => Some(source),
            Self::SummaryMoveDecode { source, .. } => Some(source),
            Self::SummaryIdentityDecode { source, .. } => Some(source),
            Self::PokedexDecode { source, .. } => Some(source),
            Self::EventScriptDecode { source, .. } | Self::EventScriptResolve { source, .. } => {
                Some(source)
            }
            Self::BattleAnimationDecode { source, .. } => Some(source),
            Self::NotFound(_)
            | Self::ReadFailed(..)
            | Self::BadMagic
            | Self::UnsupportedVersion(_)
            | Self::Truncated
            | Self::BadEntryKind(_)
            | Self::UnknownAsset(_)
            | Self::WrongKind { .. }
            | Self::MalformedTextWindowPalette { .. }
            | Self::TextWindowImageWrongDimensions { .. }
            | Self::MalformedTextWindowImage { .. }
            | Self::TextWindowPixelOutsidePalette { .. }
            | Self::MalformedStarterAsset { .. }
            | Self::MalformedPokeBallAsset { .. }
            | Self::MalformedBattlerAsset { .. }
            | Self::UnsupportedBattlerSpecies(_)
            | Self::MalformedTrainerPicAsset { .. }
            | Self::UnsupportedTrainerPic(_)
            | Self::MalformedPcWallpaperAsset { .. }
            | Self::UnsupportedPcWallpaper(_)
            | Self::MalformedTrainerBattlerAsset { .. }
            | Self::UnsupportedTrainerBattler(_)
            | Self::MalformedOpeningSceneAsset { .. }
            | Self::MalformedEvolutionSceneAsset { .. }
            | Self::MalformedPokedexGraphic { .. }
            | Self::MalformedBattleInterfaceAsset { .. }
            | Self::MalformedPartyMenuAsset { .. }
            | Self::MalformedBattleEffectAsset { .. }
            | Self::MalformedNamingScreenAsset { .. }
            | Self::MalformedBagAsset { .. }
            | Self::MalformedTextPrinterAsset { .. }
            | Self::MalformedDoorAnimationAsset { .. } => None,
        }
    }
}
