//! Fixed-layout save-block serialization.
//!
//! Decoding ignores unmodeled bytes. [`SaveBlock1::patch_bytes`] and
//! [`SaveBlock2::patch_bytes`] preserve them, while `to_bytes` serializes the
//! modeled fields over a zero-filled payload.
//!
//! # The saved player object's elevation pair
//!
//! Upstream copies every `ObjectEvent` in and out of `SaveBlock1::objectEvents`
//! whole (`SaveObjectEvents`/`LoadObjectEvents`, `src/load_save.c:180-194`), so
//! the player's `(currentElevation, previousElevation)` pair -- including the
//! `previousElevation` that `ObjectEventUpdateElevation` leaves untouched on a
//! transition cell (`src/event_object_movement.c:7759-7771`) -- survives a save
//! and continue. [`SaveBlock1::from_bytes`] decodes that pair as trusted
//! ([`SavedObjectEvent::active`]) in two cases:
//!
//! * A record this port's writer stored: `active` and a marker bit in the
//!   `padding:4` bits upstream never writes
//!   (`include/global.fieldmap.h:224`) both set, `currentCoords` equal to
//!   `pos` plus `MAP_OFFSET`, and (checked by [`SaveStore::load`]) the
//!   initialCoords stamp equal to the slot's save counter. This is the strong
//!   signal; any one failing withdraws trust.
//! * A pristine upstream record with no marker: `active` and `isPlayer` set,
//!   `currentCoords` equal to `pos` plus `MAP_OFFSET`, the `padding:4` bits
//!   zero, and a pair `ObjectEventUpdateElevation` could have produced (neither
//!   nibble is the multi-level value, which it never assigns).
//!
//! A record whose coordinates disagree with `pos` -- the shape an earlier port
//! writer left when it moved `pos` but preserved the stored player object --
//! is rejected either way.
//!
//! Unmarked records are **not** reliably identifiable. A record that an earlier
//! port writer re-saved at an unchanged `pos` without setting the marker keeps
//! matching coordinates, `isPlayer`, zero padding and a legal pair, so it is
//! indistinguishable from the upstream record and is now adopted; its pair is
//! then whatever the upstream image held, and the continue's
//! cell-compatibility check in the game crate is the only remaining filter.
//!
//! [`SaveStore::load`]: super::store::SaveStore::load

use super::bag::{Bag, BAG_LEN};
use super::coins::Coins;
use super::game_stats::GameStats;
use super::mail::{Mail, MAIL_COUNT};
use super::npc_objects::SavedNpcObjects;
use super::pokemon::{Pokemon, POKEMON_LEN};
use crate::event_data::{self, EventData};
use crate::overworld::ELEVATION_MULTI_LEVEL;
use assets::items::ItemId;

const PLAYER_NAME_OFFSET: usize = 0x00;
const PLAYER_GENDER_OFFSET: usize = 0x08;
const PLAYER_TRAINER_ID_OFFSET: usize = 0x0A;
// `struct SaveBlock2`'s `specialSaveWarpFlags` byte
// (`pokeemerald/include/global.h:511`).
const SPECIAL_SAVE_WARP_FLAGS_OFFSET: usize = 0x09;
// `struct SaveBlock2`'s `playTimeHours` (`u16`), then `playTimeMinutes`,
// `playTimeSeconds`, `playTimeVBlanks` and `optionsButtonMode` bytes
// (`pokeemerald/include/global.h:514-518`).
const PLAY_TIME_HOURS_OFFSET: usize = 0x0E;
const PLAY_TIME_MINUTES_OFFSET: usize = 0x10;
const PLAY_TIME_SECONDS_OFFSET: usize = 0x11;
const PLAY_TIME_VBLANKS_OFFSET: usize = 0x12;
const BUTTON_MODE_OFFSET: usize = 0x13;
// `struct SaveBlock2`'s packed `u16` options bitfield
// (`pokeemerald/include/global.h:519-525`): `optionsTextSpeed:3` (bits 0-2),
// `optionsWindowFrameType:5` (bits 3-7), then the 1-bit `optionsSound`,
// `optionsBattleStyle` and `optionsBattleSceneOff` (bits 8-10). Bit 11
// (`regionMapZoom`) and the padding above it are unmodeled and preserved from
// `base` by [`SaveBlock2::patch_bytes`].
const OPTIONS_OFFSET: usize = 0x14;
const OPTIONS_TEXT_SPEED_SHIFT: u32 = 0;
const OPTIONS_TEXT_SPEED_MASK: u16 = 0x07 << OPTIONS_TEXT_SPEED_SHIFT;
const OPTIONS_WINDOW_FRAME_TYPE_SHIFT: u32 = 3;
const OPTIONS_WINDOW_FRAME_TYPE_MASK: u16 = 0x1F << OPTIONS_WINDOW_FRAME_TYPE_SHIFT;
const OPTIONS_SOUND_BIT: u16 = 1 << 8;
const OPTIONS_BATTLE_STYLE_BIT: u16 = 1 << 9;
const OPTIONS_BATTLE_SCENE_OFF_BIT: u16 = 1 << 10;
const MODELED_OPTIONS_MASK: u16 = OPTIONS_TEXT_SPEED_MASK
    | OPTIONS_WINDOW_FRAME_TYPE_MASK
    | OPTIONS_SOUND_BIT
    | OPTIONS_BATTLE_STYLE_BIT
    | OPTIONS_BATTLE_SCENE_OFF_BIT;
const GCN_LINK_FLAGS_OFFSET: usize = 0xA8;
const ENCRYPTION_KEY_OFFSET: usize = 0xAC;

const POSITION_OFFSET: usize = 0x00;
const LOCATION_OFFSET: usize = 0x04;
const CONTINUE_GAME_WARP_OFFSET: usize = 0x0C;
const LAST_HEAL_LOCATION_OFFSET: usize = 0x1C;
const PARTY_COUNT_OFFSET: usize = 0x234;
const PARTY_OFFSET: usize = 0x238;
const MONEY_OFFSET: usize = 0x490;
const COINS_OFFSET: usize = 0x494;
// `SaveBlock1::registeredItem` follows `money` (u32 at 0x490) and `coins` (u16
// at 0x494, key-encrypted) as a plain, unencrypted u16
// (`pokeemerald/include/global.h:1002-1004`).
const REGISTERED_ITEM_OFFSET: usize = 0x496;
const BAG_ITEMS_OFFSET: usize = 0x560;
const POKEBLOCKS_OFFSET: usize = 0x848;
// `SaveBlock1::trainerRematchStepCounter`, a plain u16 between the unused bytes
// and the rematch array (`pokeemerald/include/global.h:1013-1017`).
const TRAINER_REMATCH_STEP_COUNTER_OFFSET: usize = 0x9C8;
// `SaveBlock1::trainerRematches`; two padding bytes separate it from
// `objectEvents` (`pokeemerald/include/global.h:1016-1018`).
const TRAINER_REMATCHES_OFFSET: usize = 0x9CA;
const FLAGS_OFFSET: usize = 0x1270;
const VARS_OFFSET: usize = 0x139C;
// `SaveBlock1::gameStats` (`pokeemerald/include/global.h:1022`).
const GAME_STATS_OFFSET: usize = 0x159C;
/// `SaveBlock1::mail` (`pokeemerald/include/global.h:1053`); the array ends
/// where `unlockedTrendySayings` begins, at `0x2E20` (`:1054`).
const MAIL_OFFSET: usize = 0x2BE0;
const _: () = assert!(MAIL_OFFSET + MAIL_COUNT * Mail::LEN == 0x2E20);
pub(super) const OBJECT_EVENTS_OFFSET: usize = 0xA30;
pub(super) const OBJECT_EVENT_LEN: usize = 0x24;
pub(super) const OBJECT_EVENT_DIRECTIONS_OFFSET: usize = 0x18;
// Reset clears every slot, then local initialization spawns the player before
// map objects; first-inactive allocation therefore assigns slot 0
// (event_object_movement.c:1199-1204,1358-1375; overworld.c:2163-2177).
const PLAYER_OBJECT_EVENT_INDEX: usize = 0;
const PLAYER_OBJECT_EVENT_DIRECTIONS_OFFSET: usize = OBJECT_EVENTS_OFFSET
    + PLAYER_OBJECT_EVENT_INDEX * OBJECT_EVENT_LEN
    + OBJECT_EVENT_DIRECTIONS_OFFSET;
// `ObjectEvent`'s packed `currentElevation:4` / `previousElevation:4` byte
// (include/global.fieldmap.h:232-233).
pub(super) const OBJECT_EVENT_ELEVATIONS_OFFSET: usize = 0x0B;
const PLAYER_OBJECT_EVENT_ELEVATIONS_OFFSET: usize = OBJECT_EVENTS_OFFSET
    + PLAYER_OBJECT_EVENT_INDEX * OBJECT_EVENT_LEN
    + OBJECT_EVENT_ELEVATIONS_OFFSET;
// `ObjectEvent`'s `active:1`, the low bit of its first byte
// (include/global.fieldmap.h:196).
const PLAYER_OBJECT_EVENT_ACTIVE_OFFSET: usize =
    OBJECT_EVENTS_OFFSET + PLAYER_OBJECT_EVENT_INDEX * OBJECT_EVENT_LEN;
pub(super) const OBJECT_EVENT_ACTIVE_BIT: u8 = 0x01;
// The top bit of `ObjectEvent`'s third bitfield byte, inside the
// `u32 padding:4` upstream leaves unused (include/global.fieldmap.h:224).
// Only this port's writer sets it. Set, it is the strong signal that the
// elevation pair was written with its position; clear, a record is adopted
// only by the pristine-upstream rule ([`pristine_upstream_player_object`]).
const PLAYER_OBJECT_EVENT_MARKER_OFFSET: usize =
    OBJECT_EVENTS_OFFSET + PLAYER_OBJECT_EVENT_INDEX * OBJECT_EVENT_LEN + 0x03;
pub(super) const OBJECT_EVENT_MARKER_BIT: u8 = 0x80;
// The whole `u32 padding:4` field: the high nibble of the third bitfield byte
// (include/global.fieldmap.h:224). Upstream never writes it, so a real
// upstream record reads zero here.
const OBJECT_EVENT_PADDING_MASK: u8 = 0xF0;
// `ObjectEvent`'s `isPlayer:1`, the low bit of its second bitfield byte
// (include/global.fieldmap.h:212), set on the player's object by
// `InitPlayerAvatar` (field_player_avatar.c:1401).
const PLAYER_OBJECT_EVENT_IS_PLAYER_OFFSET: usize =
    OBJECT_EVENTS_OFFSET + PLAYER_OBJECT_EVENT_INDEX * OBJECT_EVENT_LEN + 0x02;
pub(super) const OBJECT_EVENT_IS_PLAYER_BIT: u8 = 0x01;
// `ObjectEvent::currentCoords` (include/global.fieldmap.h:235), map-local plus
// `MAP_OFFSET` (include/fieldmap.h:18), as upstream keeps it against
// `SaveBlock1::pos`. Written from `pos` with the elevation pair, so a writer
// that moves `pos` but preserves the entry leaves the two disagreeing.
pub(super) const OBJECT_EVENT_CURRENT_COORDS_OFFSET: usize = 0x10;
const PLAYER_OBJECT_EVENT_COORDS_OFFSET: usize = OBJECT_EVENTS_OFFSET
    + PLAYER_OBJECT_EVENT_INDEX * OBJECT_EVENT_LEN
    + OBJECT_EVENT_CURRENT_COORDS_OFFSET;
pub(super) const MAP_OFFSET: i16 = 7;
// `ObjectEvent::initialCoords` (include/global.fieldmap.h:234): four bytes
// the model never reads and an earlier port writer never touched, reused to hold
// the save counter of the write that stored the pair. Every writer advances
// the counter, so a save by a build that does not stamp it leaves a stale one.
pub(super) const OBJECT_EVENT_INITIAL_COORDS_OFFSET: usize = 0x0C;
const PLAYER_OBJECT_EVENT_GENERATION_OFFSET: usize = OBJECT_EVENTS_OFFSET
    + PLAYER_OBJECT_EVENT_INDEX * OBJECT_EVENT_LEN
    + OBJECT_EVENT_INITIAL_COORDS_OFFSET;
pub(super) const DIRECTION_NIBBLE_MASK: u8 = 0x0F;
pub(super) const MOVEMENT_DIRECTION_SHIFT: u32 = 4;
const SERIALIZED_U16_LEN: usize = std::mem::size_of::<u16>();
const SERIALIZED_U32_LEN: usize = std::mem::size_of::<u32>();
const SAVE_BLOCK1_FULL_SECTOR_COUNT: usize = 3;
const SAVE_BLOCK1_FINAL_SECTOR_PAYLOAD_LEN: usize = 3848;

// `ObjectEvent` fixes facing before movement in one byte-sized pair of
// four-bit fields (include/global.fieldmap.h:237-243).
const _: () = assert!(OBJECT_EVENT_DIRECTIONS_OFFSET < OBJECT_EVENT_LEN);

/// A save-block serialization error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// The input does not contain a complete block payload.
    Truncated {
        /// Required byte length.
        expected: usize,
        /// Supplied byte length.
        got: usize,
    },
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated { expected, got } => {
                write!(f, "expected at least {expected} bytes, got {got}")
            }
        }
    }
}

impl std::error::Error for SaveError {}

/// Maximum player-name glyph count.
pub const PLAYER_NAME_LENGTH: usize = 7;
/// Player-name byte length including the terminator slot.
pub const PLAYER_NAME_BUF_LEN: usize = PLAYER_NAME_LENGTH + 1;
/// Trainer ID byte length.
pub const TRAINER_ID_LENGTH: usize = 4;
/// Maximum party size.
pub const PARTY_SIZE: usize = 6;
/// Stored trainer-rematch readiness entries (`MAX_REMATCH_ENTRIES`,
/// `pokeemerald/include/constants/global.h:61`), more than the rematch table
/// uses.
pub const TRAINER_REMATCH_COUNT: usize = 100;

/// Signed world-map tile coordinates.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Coords16 {
    /// X coordinate.
    pub x: i16,
    /// Y coordinate.
    pub y: i16,
}

/// The `currentCoords` an object at save position `pos` holds
/// (`pos` plus `MAP_OFFSET`, wrapping like the `s16` upstream stores).
fn object_event_coords(pos: Coords16) -> Coords16 {
    Coords16 {
        x: pos.x.wrapping_add(MAP_OFFSET),
        y: pos.y.wrapping_add(MAP_OFFSET),
    }
}

impl Coords16 {
    const X_OFFSET: usize = 0;
    const Y_OFFSET: usize = Self::X_OFFSET + SERIALIZED_U16_LEN;
    pub(super) const LEN: usize = Self::Y_OFFSET + SERIALIZED_U16_LEN;

    pub(super) fn to_bytes(self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[Self::X_OFFSET..Self::X_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&self.x.to_le_bytes());
        out[Self::Y_OFFSET..Self::Y_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&self.y.to_le_bytes());
        out
    }

    fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            x: read_i16(bytes, Self::X_OFFSET),
            y: read_i16(bytes, Self::Y_OFFSET),
        }
    }
}

/// A map/warp target and its signed destination coordinates.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WarpData {
    /// Map group.
    pub map_group: i8,
    /// Map number.
    pub map_num: i8,
    /// Warp-event id.
    pub warp_id: i8,
    /// Destination X coordinate.
    pub x: i16,
    /// Destination Y coordinate.
    pub y: i16,
}

impl WarpData {
    const MAP_GROUP_OFFSET: usize = 0;
    const MAP_NUM_OFFSET: usize = Self::MAP_GROUP_OFFSET + std::mem::size_of::<i8>();
    const WARP_ID_OFFSET: usize = Self::MAP_NUM_OFFSET + std::mem::size_of::<i8>();
    // Upstream padding between `warpId` and `x`, unmodeled here (`pokeemerald/include/global.h:581-588`).
    const PADDING_OFFSET: usize = Self::WARP_ID_OFFSET + std::mem::size_of::<i8>();
    const X_OFFSET: usize = Self::PADDING_OFFSET + std::mem::size_of::<u8>();
    const Y_OFFSET: usize = Self::X_OFFSET + SERIALIZED_U16_LEN;
    const LEN: usize = Self::Y_OFFSET + SERIALIZED_U16_LEN;

    fn to_bytes(self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[Self::MAP_GROUP_OFFSET] = self.map_group.to_le_bytes()[0];
        out[Self::MAP_NUM_OFFSET] = self.map_num.to_le_bytes()[0];
        out[Self::WARP_ID_OFFSET] = self.warp_id.to_le_bytes()[0];
        out[Self::X_OFFSET..Self::X_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&self.x.to_le_bytes());
        out[Self::Y_OFFSET..Self::Y_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&self.y.to_le_bytes());
        out
    }

    fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            map_group: bytes[Self::MAP_GROUP_OFFSET].cast_signed(),
            map_num: bytes[Self::MAP_NUM_OFFSET].cast_signed(),
            warp_id: bytes[Self::WARP_ID_OFFSET].cast_signed(),
            x: read_i16(bytes, Self::X_OFFSET),
            y: read_i16(bytes, Self::Y_OFFSET),
        }
    }
}

/// Player gender stored in `SaveBlock2`.
///
/// Values outside the two player models remain lossless because Emerald loads
/// any checksum-valid gender byte (`CopySaveSlotData`, `src/save.c:485-508`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerGender {
    /// The male player model.
    #[default]
    Male,
    /// The female player model.
    Female,
    /// An unrecognized raw value.
    Other(u8),
}

impl PlayerGender {
    const MALE_VALUE: u8 = 0;
    const FEMALE_VALUE: u8 = 1;

    fn to_byte(self) -> u8 {
        match self {
            Self::Male => Self::MALE_VALUE,
            Self::Female => Self::FEMALE_VALUE,
            Self::Other(byte) => byte,
        }
    }

    fn from_byte(byte: u8) -> Self {
        match byte {
            Self::MALE_VALUE => Self::Male,
            Self::FEMALE_VALUE => Self::Female,
            other => Self::Other(other),
        }
    }
}

/// `optionsButtonMode` (`pokeemerald/include/constants/global.h:131-133`).
/// Values outside the three modes stay lossless, as [`PlayerGender`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonMode {
    /// `OPTIONS_BUTTON_MODE_NORMAL`.
    #[default]
    Normal,
    /// `OPTIONS_BUTTON_MODE_LR`.
    Lr,
    /// `OPTIONS_BUTTON_MODE_L_EQUALS_A`.
    LEqualsA,
    /// An unrecognized raw value.
    Other(u8),
}

impl ButtonMode {
    const NORMAL_VALUE: u8 = 0;
    const LR_VALUE: u8 = 1;
    const L_EQUALS_A_VALUE: u8 = 2;

    /// The stored `optionsButtonMode` byte, unrecognized values included.
    #[must_use]
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Normal => Self::NORMAL_VALUE,
            Self::Lr => Self::LR_VALUE,
            Self::LEqualsA => Self::L_EQUALS_A_VALUE,
            Self::Other(byte) => byte,
        }
    }

    /// Reads a stored `optionsButtonMode` byte without discarding unknown values.
    #[must_use]
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            Self::NORMAL_VALUE => Self::Normal,
            Self::LR_VALUE => Self::Lr,
            Self::L_EQUALS_A_VALUE => Self::LEqualsA,
            other => Self::Other(other),
        }
    }
}

/// `optionsSound` (`pokeemerald/include/constants/global.h:123-125`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SoundMode {
    /// `OPTIONS_SOUND_MONO`.
    #[default]
    Mono,
    /// `OPTIONS_SOUND_STEREO`.
    Stereo,
}

/// `optionsBattleStyle` (`pokeemerald/include/constants/global.h:134-135`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BattleStyle {
    /// `OPTIONS_BATTLE_STYLE_SHIFT`.
    #[default]
    Shift,
    /// `OPTIONS_BATTLE_STYLE_SET`.
    Set,
}

/// `playTimeHours`/`Minutes`/`Seconds`/`VBlanks`
/// (`pokeemerald/include/global.h:514-517`), stored as loaded: ticking and
/// clamping belong to [`super::play_time::PlayTimeCounter`]
/// (`pokeemerald/src/play_time.c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayTime {
    /// `playTimeHours`.
    pub hours: u16,
    /// `playTimeMinutes`.
    pub minutes: u8,
    /// `playTimeSeconds`.
    pub seconds: u8,
    /// `playTimeVBlanks`.
    pub vblanks: u8,
}

/// Modeled fields from the fixed-size secondary save block.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaveBlock2 {
    /// Raw game-text player name.
    pub player_name: [u8; PLAYER_NAME_BUF_LEN],
    /// Player gender.
    pub player_gender: PlayerGender,
    /// Raw trainer ID.
    pub player_trainer_id: [u8; TRAINER_ID_LENGTH],
    /// Raw `specialSaveWarpFlags` byte (`pokeemerald/include/global.h:511`).
    /// Only [`SaveBlock2::CONTINUE_GAME_WARP`] is interpreted (through
    /// [`Self::continue_game_warp_pending`] and
    /// [`Self::clear_continue_game_warp`]); the whole byte is kept so every
    /// sibling flag survives a decode and re-encode untouched.
    pub special_save_warp_flags: u8,
    /// Raw `gcnLinkFlags` word (`pokeemerald/include/global.h:531`). Only
    /// [`Self::set_unlocked_pokedex_flags`] writes it; every other bit is kept
    /// so a decode and re-encode leaves it untouched. Seen and caught records
    /// live elsewhere.
    pub gcn_link_flags: u32,
    /// Key used to serialize money and item quantities.
    pub encryption_key: u32,
    /// `optionsTextSpeed` (`pokeemerald/include/global.h:519`): the
    /// player's chosen message pacing, `0..=7` (3 bits) though only
    /// `0..=2` (`OPTIONS_TEXT_SPEED_[SLOW/MID/FAST]`,
    /// `pokeemerald/include/constants/global.h:127-129`) name a real speed
    /// -- `GetPlayerTextSpeedDelay` falls back to MID above that
    /// (`pokeemerald/src/menu.c:481-487`), which
    /// [`crate::text::render::TextSpeed::from_raw_option`] mirrors, so this
    /// stays a plain `u8` rather than a bounded enum.
    pub options_text_speed: u8,
    /// `optionsWindowFrameType` (`pokeemerald/include/global.h:520`): the
    /// player's chosen text-window border, `0..=31` (5 bits) though only
    /// `0..=19` name a real `sWindowFrames` entry --
    /// `GetWindowFrameTilesPal` falls back to `0` above that, which
    /// [`assets::pack::AssetPack::text_window_frame`] mirrors, so this
    /// stays a plain `u8` rather than a bounded enum.
    pub options_window_frame_type: u8,
    /// `playTimeHours` through `playTimeVBlanks`.
    pub play_time: PlayTime,
    /// `optionsButtonMode` (`pokeemerald/include/global.h:518`).
    pub options_button_mode: ButtonMode,
    /// `optionsSound` (`pokeemerald/include/global.h:521`).
    pub options_sound: SoundMode,
    /// `optionsBattleStyle` (`pokeemerald/include/global.h:522`).
    pub options_battle_style: BattleStyle,
    /// `optionsBattleSceneOff` (`pokeemerald/include/global.h:523`): `true`
    /// plays no battle animations.
    pub options_battle_scene_off: bool,
}

impl SaveBlock2 {
    /// Serialized byte length of a complete secondary block.
    pub const PAYLOAD_LEN: usize = 0xF2C;

    /// `CONTINUE_GAME_WARP` (`pokeemerald/include/save_location.h:5`): the
    /// `specialSaveWarpFlags` bit asking the next continue to land at
    /// `SaveBlock1::continue_game_warp`.
    pub const CONTINUE_GAME_WARP: u8 = 1 << 0;

    /// The `gcnLinkFlags` bits `SetUnlockedPokedexFlags` sets: bits 0-5 and 15
    /// (`pokeemerald/src/save_location.c:125-133`).
    pub const UNLOCKED_POKEDEX_FLAGS: u32 = 0x0000_803F;

    /// `SetUnlockedPokedexFlags`: ORs [`Self::UNLOCKED_POKEDEX_FLAGS`] into
    /// [`Self::gcn_link_flags`], leaving every other bit as it was.
    pub const fn set_unlocked_pokedex_flags(&mut self) {
        self.gcn_link_flags |= Self::UNLOCKED_POKEDEX_FLAGS;
    }

    /// `UseContinueGameWarp` (`pokeemerald/src/load_save.c:134-137`).
    #[must_use]
    pub const fn continue_game_warp_pending(&self) -> bool {
        self.special_save_warp_flags & Self::CONTINUE_GAME_WARP != 0
    }

    /// `ClearContinueGameWarpStatus` (`pokeemerald/src/load_save.c:139-142`):
    /// clears only `CONTINUE_GAME_WARP`, leaving the sibling flag bits.
    pub const fn clear_continue_game_warp(&mut self) {
        self.special_save_warp_flags &= !Self::CONTINUE_GAME_WARP;
    }

    /// Serializes modeled fields over a zero-filled payload.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::PAYLOAD_LEN] {
        let mut out = [0u8; Self::PAYLOAD_LEN];
        self.patch_bytes(&mut out);
        out
    }

    /// Writes modeled fields at their fixed offsets, preserving every other
    /// byte -- including the unmodeled options bits (`regionMapZoom` and the
    /// padding above it, `pokeemerald/include/global.h:524-525`).
    pub fn patch_bytes(&self, base: &mut [u8; Self::PAYLOAD_LEN]) {
        base[PLAYER_NAME_OFFSET..PLAYER_NAME_OFFSET + PLAYER_NAME_BUF_LEN]
            .copy_from_slice(&self.player_name);
        base[PLAYER_GENDER_OFFSET] = self.player_gender.to_byte();
        base[SPECIAL_SAVE_WARP_FLAGS_OFFSET] = self.special_save_warp_flags;
        base[PLAYER_TRAINER_ID_OFFSET..PLAYER_TRAINER_ID_OFFSET + TRAINER_ID_LENGTH]
            .copy_from_slice(&self.player_trainer_id);
        base[PLAY_TIME_HOURS_OFFSET..PLAY_TIME_HOURS_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&self.play_time.hours.to_le_bytes());
        base[PLAY_TIME_MINUTES_OFFSET] = self.play_time.minutes;
        base[PLAY_TIME_SECONDS_OFFSET] = self.play_time.seconds;
        base[PLAY_TIME_VBLANKS_OFFSET] = self.play_time.vblanks;
        base[BUTTON_MODE_OFFSET] = self.options_button_mode.to_byte();
        let options = read_u16(base, OPTIONS_OFFSET) & !MODELED_OPTIONS_MASK
            | (u16::from(self.options_text_speed) << OPTIONS_TEXT_SPEED_SHIFT)
                & OPTIONS_TEXT_SPEED_MASK
            | (u16::from(self.options_window_frame_type) << OPTIONS_WINDOW_FRAME_TYPE_SHIFT)
                & OPTIONS_WINDOW_FRAME_TYPE_MASK
            | if self.options_sound == SoundMode::Stereo {
                OPTIONS_SOUND_BIT
            } else {
                0
            }
            | if self.options_battle_style == BattleStyle::Set {
                OPTIONS_BATTLE_STYLE_BIT
            } else {
                0
            }
            | if self.options_battle_scene_off {
                OPTIONS_BATTLE_SCENE_OFF_BIT
            } else {
                0
            };
        base[OPTIONS_OFFSET..OPTIONS_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&options.to_le_bytes());
        base[GCN_LINK_FLAGS_OFFSET..GCN_LINK_FLAGS_OFFSET + SERIALIZED_U32_LEN]
            .copy_from_slice(&self.gcn_link_flags.to_le_bytes());
        base[ENCRYPTION_KEY_OFFSET..ENCRYPTION_KEY_OFFSET + SERIALIZED_U32_LEN]
            .copy_from_slice(&self.encryption_key.to_le_bytes());
    }

    /// Decodes modeled fields from a complete secondary-block payload.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::Truncated`] when `bytes` is shorter than
    /// [`Self::PAYLOAD_LEN`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        require_len(bytes, Self::PAYLOAD_LEN)?;
        let mut player_name = [0u8; PLAYER_NAME_BUF_LEN];
        player_name
            .copy_from_slice(&bytes[PLAYER_NAME_OFFSET..PLAYER_NAME_OFFSET + PLAYER_NAME_BUF_LEN]);
        let player_gender = PlayerGender::from_byte(bytes[PLAYER_GENDER_OFFSET]);
        let mut player_trainer_id = [0u8; TRAINER_ID_LENGTH];
        player_trainer_id.copy_from_slice(
            &bytes[PLAYER_TRAINER_ID_OFFSET..PLAYER_TRAINER_ID_OFFSET + TRAINER_ID_LENGTH],
        );
        let options_text_speed = ((read_u16(bytes, OPTIONS_OFFSET) & OPTIONS_TEXT_SPEED_MASK)
            >> OPTIONS_TEXT_SPEED_SHIFT) as u8;
        let options_window_frame_type = ((read_u16(bytes, OPTIONS_OFFSET)
            & OPTIONS_WINDOW_FRAME_TYPE_MASK)
            >> OPTIONS_WINDOW_FRAME_TYPE_SHIFT) as u8;
        let options = read_u16(bytes, OPTIONS_OFFSET);
        Ok(Self {
            player_name,
            player_gender,
            play_time: PlayTime {
                hours: read_u16(bytes, PLAY_TIME_HOURS_OFFSET),
                minutes: bytes[PLAY_TIME_MINUTES_OFFSET],
                seconds: bytes[PLAY_TIME_SECONDS_OFFSET],
                vblanks: bytes[PLAY_TIME_VBLANKS_OFFSET],
            },
            options_button_mode: ButtonMode::from_byte(bytes[BUTTON_MODE_OFFSET]),
            options_sound: if options & OPTIONS_SOUND_BIT != 0 {
                SoundMode::Stereo
            } else {
                SoundMode::Mono
            },
            options_battle_style: if options & OPTIONS_BATTLE_STYLE_BIT != 0 {
                BattleStyle::Set
            } else {
                BattleStyle::Shift
            },
            options_battle_scene_off: options & OPTIONS_BATTLE_SCENE_OFF_BIT != 0,
            player_trainer_id,
            special_save_warp_flags: bytes[SPECIAL_SAVE_WARP_FLAGS_OFFSET],
            gcn_link_flags: read_u32(bytes, GCN_LINK_FLAGS_OFFSET),
            encryption_key: read_u32(bytes, ENCRYPTION_KEY_OFFSET),
            options_text_speed,
            options_window_frame_type,
        })
    }
}

/// The player object's raw saved direction and elevation nibbles.
///
/// Raw values include the no-direction value from a zero-filled entry, which
/// has no equivalent walking direction. `active` marks an entry whose
/// elevation pair is trusted, since a zero elevation pair is valid and cannot
/// mark it (see the module documentation for the rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SavedObjectEvent {
    /// The slot holds a live player object whose elevation pair is trusted
    /// under the module documentation's rule. Clear, it tells a zero-filled or
    /// untrusted entry from a real `(0, 0)` pair.
    pub active: bool,
    /// Facing direction stored in the low nibble.
    pub facing_direction: u8,
    /// Movement direction stored in the high nibble.
    pub movement_direction: u8,
    /// `currentElevation`, stored in the low nibble of the elevation byte.
    pub current_elevation: u8,
    /// `previousElevation`, stored in the high nibble of the elevation byte.
    pub previous_elevation: u8,
}

impl SavedObjectEvent {
    /// Packs both elevation values into their four-bit fields.
    #[must_use]
    pub const fn to_elevation_byte(self) -> u8 {
        (self.current_elevation & DIRECTION_NIBBLE_MASK)
            | ((self.previous_elevation & DIRECTION_NIBBLE_MASK) << MOVEMENT_DIRECTION_SHIFT)
    }

    /// Sets [`Self::active`].
    #[must_use]
    pub const fn with_active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Unpacks the elevation byte into `self`, leaving directions as they are.
    #[must_use]
    pub const fn with_elevation_byte(mut self, byte: u8) -> Self {
        self.current_elevation = byte & DIRECTION_NIBBLE_MASK;
        self.previous_elevation = byte >> MOVEMENT_DIRECTION_SHIFT;
        self
    }

    /// Packs both direction values into their four-bit fields.
    #[must_use]
    pub const fn to_direction_byte(self) -> u8 {
        (self.facing_direction & DIRECTION_NIBBLE_MASK)
            | ((self.movement_direction & DIRECTION_NIBBLE_MASK) << MOVEMENT_DIRECTION_SHIFT)
    }

    /// Unpacks facing and movement direction values.
    #[must_use]
    pub const fn from_direction_byte(byte: u8) -> Self {
        Self {
            facing_direction: byte & DIRECTION_NIBBLE_MASK,
            movement_direction: byte >> MOVEMENT_DIRECTION_SHIFT,
            current_elevation: 0,
            previous_elevation: 0,
            active: false,
        }
    }
}

/// Modeled fields from the fixed-size primary save block.
#[derive(Debug, Clone)]
pub struct SaveBlock1 {
    /// Current tile coordinates.
    pub pos: Coords16,
    /// Current warp location.
    pub location: WarpData,
    /// Warp used when continuing the game.
    pub continue_game_warp: WarpData,
    /// Whiteout/Teleport destination.
    pub last_heal_location: WarpData,
    /// Raw stored party count. Values above six are preserved.
    pub player_party_count: u8,
    /// Fixed-capacity party storage.
    pub player_party: [Pokemon; PARTY_SIZE],
    /// Plaintext money.
    pub money: u32,
    /// Plaintext Game Corner coin balance, stored at 0x494 as a `u16` xor-ed
    /// with the key's low 16 bits (`coins`,
    /// `pokeemerald/include/global.h:1003`, `pokeemerald/src/coins.c:41-49`).
    pub coins: Coins,
    /// Item registered for use with SELECT, stored unencrypted at 0x496
    /// (`registeredItem`, `pokeemerald/include/global.h:1004`);
    /// [`ItemId::NONE`] means nothing is registered.
    pub registered_item: ItemId,
    /// Steps taken since the last rematch roll, stored unencrypted at 0x9C8
    /// (`trainerRematchStepCounter`, `pokeemerald/include/global.h:1015`); a
    /// loaded value is kept as stored.
    pub trainer_rematch_step_counter: u16,
    /// Rematch readiness, one raw byte per entry, stored unencrypted at 0x9CA
    /// (`trainerRematches`, `pokeemerald/include/global.h:1016`). Every stored
    /// entry and byte value is kept, including entries no trainer uses.
    pub trainer_rematches: [u8; TRAINER_REMATCH_COUNT],
    /// Plaintext bag contents.
    pub bag: Bag,
    /// Persistent flags and variables.
    pub event_data: EventData,
    /// Saved directions from the player object entry.
    pub player_object_event: SavedObjectEvent,
    /// The active non-player objects saved in `objectEvents` slots 1 to 15
    /// ([`SavedNpcObjects`]); `None` when the save holds no snapshot of this port's
    /// (a legacy or foreign write), so the map's templates are seeded instead.
    pub npc_objects: Option<SavedNpcObjects>,
    /// Plaintext `gameStats` counters.
    pub game_stats: GameStats,
    /// `mail`: six party slots, then the PC mailbox's ten (see [`super::mail`]).
    pub mail: [Mail; MAIL_COUNT],
}

impl Default for SaveBlock1 {
    fn default() -> Self {
        Self {
            pos: Coords16::default(),
            location: WarpData::default(),
            continue_game_warp: WarpData::default(),
            last_heal_location: WarpData::default(),
            player_party_count: 0,
            player_party: [Pokemon::default(); PARTY_SIZE],
            money: 0,
            coins: Coins::default(),
            registered_item: ItemId::NONE,
            trainer_rematch_step_counter: 0,
            trainer_rematches: [0; TRAINER_REMATCH_COUNT],
            bag: Bag::default(),
            event_data: EventData::default(),
            player_object_event: SavedObjectEvent::default(),
            npc_objects: None,
            game_stats: GameStats::default(),
            mail: [Mail::default(); MAIL_COUNT],
        }
    }
}

impl SaveBlock1 {
    /// Records `counter`, the save counter the write carries, in the player
    /// object's entry when [`SavedObjectEvent::active`] is set.
    pub(crate) fn stamp_generation(&self, bytes: &mut [u8; Self::PAYLOAD_LEN], counter: u32) {
        if self.player_object_event.active {
            bytes[PLAYER_OBJECT_EVENT_GENERATION_OFFSET..][..SERIALIZED_U32_LEN]
                .copy_from_slice(&counter.to_le_bytes());
        }
        SavedNpcObjects::stamp(self.npc_objects.as_ref(), bytes, counter);
    }

    /// Withdraws trust in a marked saved elevation pair unless the stamp in
    /// `bytes` equals `counter`, the counter of the slot they were read from.
    ///
    /// Only the port's own writer stamps, and it also sets the marker, so an
    /// unmarked record (a pristine upstream one adopted by
    /// [`Self::from_bytes`]) carries no stamp to check: its `initialCoords`
    /// hold upstream's own spawn coordinates.
    pub(crate) fn require_generation(&mut self, bytes: &[u8], counter: u32) {
        let marked = bytes[PLAYER_OBJECT_EVENT_MARKER_OFFSET] & OBJECT_EVENT_MARKER_BIT != 0;
        if marked && read_u32(bytes, PLAYER_OBJECT_EVENT_GENERATION_OFFSET) != counter {
            self.player_object_event.active = false;
        }
        if SavedNpcObjects::is_stale(bytes, counter) {
            self.npc_objects = None;
        }
    }

    /// Serialized byte length of a complete primary block.
    pub const PAYLOAD_LEN: usize = 0x3D88;

    /// Serializes modeled fields over a zero-filled payload.
    /// Money, coins and bag quantities are encrypted with `encryption_key`.
    #[must_use]
    pub fn to_bytes(&self, encryption_key: u32) -> [u8; Self::PAYLOAD_LEN] {
        let mut out = [0u8; Self::PAYLOAD_LEN];
        self.patch_bytes(&mut out, encryption_key);
        out
    }

    /// Writes modeled fields at their fixed offsets, preserving every other byte.
    ///
    /// Money, coins and bag quantities are encrypted with `encryption_key`. The base
    /// must share that key's save lineage because unmodeled encrypted fields
    /// remain untouched; use [`Self::to_bytes`] for a zero-filled base.
    pub fn patch_bytes(&self, base: &mut [u8; Self::PAYLOAD_LEN], encryption_key: u32) {
        base[POSITION_OFFSET..POSITION_OFFSET + Coords16::LEN]
            .copy_from_slice(&self.pos.to_bytes());
        write_warp(base, LOCATION_OFFSET, self.location);
        write_warp(base, CONTINUE_GAME_WARP_OFFSET, self.continue_game_warp);
        write_warp(base, LAST_HEAL_LOCATION_OFFSET, self.last_heal_location);
        base[PARTY_COUNT_OFFSET] = self.player_party_count;
        for (index, pokemon) in self.player_party.iter().enumerate() {
            let offset = PARTY_OFFSET + index * POKEMON_LEN;
            base[offset..offset + POKEMON_LEN].copy_from_slice(&pokemon.to_bytes());
        }
        base[MONEY_OFFSET..MONEY_OFFSET + SERIALIZED_U32_LEN]
            .copy_from_slice(&(self.money ^ encryption_key).to_le_bytes());
        base[COINS_OFFSET..COINS_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&(self.coins.get() ^ key_low16(encryption_key)).to_le_bytes());
        base[REGISTERED_ITEM_OFFSET..REGISTERED_ITEM_OFFSET + SERIALIZED_U16_LEN]
            .copy_from_slice(&self.registered_item.index().to_le_bytes());
        base[TRAINER_REMATCH_STEP_COUNTER_OFFSET..][..SERIALIZED_U16_LEN]
            .copy_from_slice(&self.trainer_rematch_step_counter.to_le_bytes());
        base[TRAINER_REMATCHES_OFFSET..][..TRAINER_REMATCH_COUNT]
            .copy_from_slice(&self.trainer_rematches);
        base[BAG_ITEMS_OFFSET..BAG_ITEMS_OFFSET + BAG_LEN]
            .copy_from_slice(&self.bag.to_bytes(encryption_key));
        base[FLAGS_OFFSET..FLAGS_OFFSET + event_data::NUM_FLAG_BYTES]
            .copy_from_slice(self.event_data.flag_bytes());
        for (index, value) in self.event_data.vars_raw().iter().enumerate() {
            let offset = VARS_OFFSET + index * SERIALIZED_U16_LEN;
            base[offset..offset + SERIALIZED_U16_LEN].copy_from_slice(&value.to_le_bytes());
        }
        base[GAME_STATS_OFFSET..GAME_STATS_OFFSET + GameStats::LEN]
            .copy_from_slice(&self.game_stats.to_bytes(encryption_key));
        for (index, mail) in self.mail.iter().enumerate() {
            let offset = MAIL_OFFSET + index * Mail::LEN;
            base[offset..offset + Mail::LEN].copy_from_slice(&mail.to_bytes());
        }
        base[PLAYER_OBJECT_EVENT_DIRECTIONS_OFFSET] = self.player_object_event.to_direction_byte();
        base[PLAYER_OBJECT_EVENT_ELEVATIONS_OFFSET] = self.player_object_event.to_elevation_byte();
        // Only bit 0 is modeled; the byte's other bitfields stay as loaded.
        let active_byte = &mut base[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET];
        *active_byte &= !OBJECT_EVENT_ACTIVE_BIT;
        let marker_byte = &mut base[PLAYER_OBJECT_EVENT_MARKER_OFFSET];
        *marker_byte &= !OBJECT_EVENT_MARKER_BIT;
        if self.player_object_event.active {
            base[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET] |= OBJECT_EVENT_ACTIVE_BIT;
            base[PLAYER_OBJECT_EVENT_MARKER_OFFSET] |= OBJECT_EVENT_MARKER_BIT;
            base[PLAYER_OBJECT_EVENT_COORDS_OFFSET..][..Coords16::LEN]
                .copy_from_slice(&object_event_coords(self.pos).to_bytes());
        }
        SavedNpcObjects::patch(self.npc_objects.as_ref(), base);
    }

    /// Decodes modeled fields and decrypts money, coins and bag quantities.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::Truncated`] when `bytes` is shorter than
    /// [`Self::PAYLOAD_LEN`].
    pub fn from_bytes(bytes: &[u8], encryption_key: u32) -> Result<Self, SaveError> {
        require_len(bytes, Self::PAYLOAD_LEN)?;
        let mut player_party = [Pokemon::default(); PARTY_SIZE];
        for (index, pokemon) in player_party.iter_mut().enumerate() {
            let offset = PARTY_OFFSET + index * POKEMON_LEN;
            let mut raw = [0u8; POKEMON_LEN];
            raw.copy_from_slice(&bytes[offset..offset + POKEMON_LEN]);
            *pokemon = Pokemon::from_bytes(raw);
        }

        let mut bag_bytes = [0u8; BAG_LEN];
        bag_bytes.copy_from_slice(&bytes[BAG_ITEMS_OFFSET..BAG_ITEMS_OFFSET + BAG_LEN]);
        let mut trainer_rematches = [0u8; TRAINER_REMATCH_COUNT];
        trainer_rematches
            .copy_from_slice(&bytes[TRAINER_REMATCHES_OFFSET..][..TRAINER_REMATCH_COUNT]);
        let mut flags = [0u8; event_data::NUM_FLAG_BYTES];
        flags.copy_from_slice(&bytes[FLAGS_OFFSET..FLAGS_OFFSET + event_data::NUM_FLAG_BYTES]);
        let mut vars = [0u16; event_data::VARS_COUNT];
        for (index, value) in vars.iter_mut().enumerate() {
            *value = read_u16(bytes, VARS_OFFSET + index * SERIALIZED_U16_LEN);
        }

        let mail = std::array::from_fn(|index| {
            let offset = MAIL_OFFSET + index * Mail::LEN;
            let mut raw = [0u8; Mail::LEN];
            raw.copy_from_slice(&bytes[offset..offset + Mail::LEN]);
            Mail::from_bytes(&raw)
        });
        let pos = Coords16::from_bytes(&bytes[POSITION_OFFSET..POSITION_OFFSET + Coords16::LEN]);
        Ok(Self {
            pos,
            location: WarpData::from_bytes(
                &bytes[LOCATION_OFFSET..LOCATION_OFFSET + WarpData::LEN],
            ),
            continue_game_warp: WarpData::from_bytes(
                &bytes[CONTINUE_GAME_WARP_OFFSET..CONTINUE_GAME_WARP_OFFSET + WarpData::LEN],
            ),
            last_heal_location: WarpData::from_bytes(
                &bytes[LAST_HEAL_LOCATION_OFFSET..LAST_HEAL_LOCATION_OFFSET + WarpData::LEN],
            ),
            player_party_count: bytes[PARTY_COUNT_OFFSET],
            player_party,
            money: read_u32(bytes, MONEY_OFFSET) ^ encryption_key,
            coins: Coins::new(read_u16(bytes, COINS_OFFSET) ^ key_low16(encryption_key)),
            registered_item: ItemId(read_u16(bytes, REGISTERED_ITEM_OFFSET)),
            trainer_rematch_step_counter: read_u16(bytes, TRAINER_REMATCH_STEP_COUNTER_OFFSET),
            trainer_rematches,
            bag: Bag::from_bytes(bag_bytes, encryption_key),
            event_data: EventData::from_saved_state(flags, vars),
            game_stats: GameStats::from_bytes(
                &bytes[GAME_STATS_OFFSET..GAME_STATS_OFFSET + GameStats::LEN],
                encryption_key,
            )?,
            player_object_event: SavedObjectEvent::from_direction_byte(
                bytes[PLAYER_OBJECT_EVENT_DIRECTIONS_OFFSET],
            )
            .with_elevation_byte(bytes[PLAYER_OBJECT_EVENT_ELEVATIONS_OFFSET])
            .with_active(trusted_player_object(bytes, pos)),
            npc_objects: SavedNpcObjects::from_bytes(bytes),
            mail,
        })
    }
}

/// Whether the player object in `bytes` holds an elevation pair to trust for
/// a save at `pos`: `active` set, `currentCoords` equal to `pos` plus
/// `MAP_OFFSET`, and either the port's marker bit (the strong signal) or the
/// shape of a pristine upstream record ([`pristine_upstream_player_object`]).
fn trusted_player_object(bytes: &[u8], pos: Coords16) -> bool {
    bytes[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET] & OBJECT_EVENT_ACTIVE_BIT != 0
        && Coords16::from_bytes(&bytes[PLAYER_OBJECT_EVENT_COORDS_OFFSET..][..Coords16::LEN])
            == object_event_coords(pos)
        && (bytes[PLAYER_OBJECT_EVENT_MARKER_OFFSET] & OBJECT_EVENT_MARKER_BIT != 0
            || pristine_upstream_player_object(bytes))
}

/// Whether the unmarked player object in `bytes` could be one upstream's
/// `SaveObjectEvents` copied out (`src/load_save.c:180-186`): `isPlayer` set,
/// the unused `padding:4` bits zero, and an elevation pair
/// `ObjectEventUpdateElevation` could have left
/// (`src/event_object_movement.c:7759-7771`). The player spawns with
/// elevation 0 (`InitPlayerAvatar`, `src/field_player_avatar.c:1391`) and that
/// function returns early on [`ELEVATION_MULTI_LEVEL`], so neither field is
/// ever assigned the multi-level value.
///
/// This cannot tell a pristine record from one an earlier port writer
/// re-saved at an unchanged `pos`; see the module documentation.
fn pristine_upstream_player_object(bytes: &[u8]) -> bool {
    let elevations = SavedObjectEvent::default()
        .with_elevation_byte(bytes[PLAYER_OBJECT_EVENT_ELEVATIONS_OFFSET]);
    bytes[PLAYER_OBJECT_EVENT_IS_PLAYER_OFFSET] & OBJECT_EVENT_IS_PLAYER_BIT != 0
        && bytes[PLAYER_OBJECT_EVENT_MARKER_OFFSET] & OBJECT_EVENT_PADDING_MASK == 0
        && elevations.current_elevation != ELEVATION_MULTI_LEVEL
        && elevations.previous_elevation != ELEVATION_MULTI_LEVEL
}

fn require_len(bytes: &[u8], expected: usize) -> Result<(), SaveError> {
    if bytes.len() < expected {
        Err(SaveError::Truncated {
            expected,
            got: bytes.len(),
        })
    } else {
        Ok(())
    }
}

/// Writes only `warp`'s modeled fields, leaving `WarpData::PADDING_OFFSET` in `out` untouched.
fn write_warp(out: &mut [u8], offset: usize, warp: WarpData) {
    let bytes = warp.to_bytes();
    out[offset + WarpData::MAP_GROUP_OFFSET] = bytes[WarpData::MAP_GROUP_OFFSET];
    out[offset + WarpData::MAP_NUM_OFFSET] = bytes[WarpData::MAP_NUM_OFFSET];
    out[offset + WarpData::WARP_ID_OFFSET] = bytes[WarpData::WARP_ID_OFFSET];

    let x_offset = offset + WarpData::X_OFFSET;
    out[x_offset..x_offset + SERIALIZED_U16_LEN]
        .copy_from_slice(&bytes[WarpData::X_OFFSET..WarpData::X_OFFSET + SERIALIZED_U16_LEN]);

    let y_offset = offset + WarpData::Y_OFFSET;
    out[y_offset..y_offset + SERIALIZED_U16_LEN]
        .copy_from_slice(&bytes[WarpData::Y_OFFSET..WarpData::Y_OFFSET + SERIALIZED_U16_LEN]);
}

pub(super) fn read_i16(bytes: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

/// The key's low 16 bits, which encrypt `coins`
/// (`pokeemerald/src/coins.c:41-49`: the `u16` field XOR the `u32` key,
/// narrowed back to 16 bits).
fn key_low16(key: u32) -> u16 {
    let [low, high, ..] = key.to_le_bytes();
    u16::from_le_bytes([low, high])
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

pub(super) fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

const _: () = assert!(std::mem::size_of::<Coords16>() == Coords16::LEN);
const _: () = assert!(std::mem::align_of::<Coords16>() == 2);
const _: () = assert!(std::mem::size_of::<WarpData>() == WarpData::LEN);
const _: () = assert!(std::mem::align_of::<WarpData>() == 2);
const _: () = assert!(SaveBlock2::PAYLOAD_LEN.is_multiple_of(SERIALIZED_U32_LEN));
const _: () = assert!(SaveBlock1::PAYLOAD_LEN.is_multiple_of(SERIALIZED_U32_LEN));
const _: () = assert!(PARTY_OFFSET + PARTY_SIZE * POKEMON_LEN == MONEY_OFFSET);
const _: () = assert!(BAG_ITEMS_OFFSET + BAG_LEN == POKEBLOCKS_OFFSET);
const _: () = assert!(FLAGS_OFFSET + event_data::NUM_FLAG_BYTES == VARS_OFFSET);
const _: () = assert!(TRAINER_REMATCHES_OFFSET + TRAINER_REMATCH_COUNT == 0xA2E);
const _: () = assert!(
    SaveBlock1::PAYLOAD_LEN
        == super::sector::SECTOR_DATA_SIZE * SAVE_BLOCK1_FULL_SECTOR_COUNT
            + SAVE_BLOCK1_FINAL_SECTOR_PAYLOAD_LEN
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::game_stats::GameStat;
    use crate::save::{ItemSlot, PokemonSubstructures};

    const UNMODELED_POKEDEX_OFFSET: usize = 0x20;
    const DIRECTION_WEST: u8 = 3;
    const DIRECTION_EAST: u8 = 4;
    const PLAINTEXT_MONEY: u32 = 123_456;

    fn sample_warp(seed: i8) -> WarpData {
        WarpData {
            map_group: seed,
            map_num: seed.wrapping_add(1),
            warp_id: seed.wrapping_add(2),
            x: i16::from(seed) * -101,
            y: i16::from(seed) * 203,
        }
    }

    fn sample_pokemon(index: u8) -> Pokemon {
        let personality = u32::from(index) * 5 + 1;
        let mut pokemon = Pokemon {
            box_data: super::super::pokemon::BoxPokemon::new(
                personality,
                0xA5A5_0000 | u32::from(index),
            ),
            status: 0x1020_3040 + u32::from(index),
            level: 10 + index,
            mail: 20 + index,
            hp: 100 + u16::from(index),
            max_hp: 110 + u16::from(index),
            attack: 120 + u16::from(index),
            defense: 130 + u16::from(index),
            speed: 140 + u16::from(index),
            special_attack: 150 + u16::from(index),
            special_defense: 160 + u16::from(index),
        };
        pokemon.box_data.set_substructures(&PokemonSubstructures {
            growth: [index; 12],
            attacks: [index.wrapping_add(1); 12],
            evs_and_condition: [index.wrapping_add(2); 12],
            misc: [index.wrapping_add(3); 12],
        });
        pokemon
    }

    /// `partial` names byte indices this block shares between a modeled
    /// field and a genuinely unmodeled sibling -- excluded from the
    /// base-independence check below, since preserving the sibling bits
    /// makes those bytes legitimately base-dependent.
    /// [`save_block2_patch_bytes_preserves_the_truly_unmodeled_high_byte`]
    /// covers `SaveBlock2`'s own such byte (the shared options `u16`'s high
    /// half) at bit granularity instead -- its low half is `partial`-free
    /// now that [`SaveBlock2::options_text_speed`] and
    /// [`SaveBlock2::options_window_frame_type`] together cover every bit
    /// of it.
    fn assert_only_modeled_bytes_are_patched<const N: usize>(
        zero_based: [u8; N],
        patch: impl Fn(&mut [u8; N]),
        partial: &[usize],
    ) -> [u8; N] {
        const FIRST_BASE_BYTE: u8 = 0xEE;
        const SECOND_BASE_BYTE: u8 = 0x11;

        let mut first_base = [FIRST_BASE_BYTE; N];
        let mut second_base = [SECOND_BASE_BYTE; N];
        patch(&mut first_base);
        patch(&mut second_base);

        let mut preserved_byte_count = 0;
        for (index, (&first, &second)) in first_base.iter().zip(&second_base).enumerate() {
            if partial.contains(&index) {
                continue;
            }
            if first == FIRST_BASE_BYTE && second == SECOND_BASE_BYTE {
                preserved_byte_count += 1;
            } else {
                assert_eq!(
                    first, second,
                    "modeled byte {index:#X} must not depend on the base"
                );
                assert_eq!(
                    first, zero_based[index],
                    "modeled byte {index:#X} must match zero-based serialization"
                );
            }
        }
        assert!(
            preserved_byte_count > 0,
            "the block must retain at least one unmodeled byte"
        );

        first_base
    }

    #[test]
    fn save_block2_serializes_every_modeled_field_at_its_fixed_offset() {
        let block = SaveBlock2 {
            player_name: *b"RUSTY\xFF\0\0",
            player_gender: PlayerGender::Female,
            player_trainer_id: [0x12, 0x34, 0x56, 0x78],
            special_save_warp_flags: 0x81,
            gcn_link_flags: 0x1234_5678,
            encryption_key: 0x89AB_CDEF,
            options_text_speed: 2,
            options_window_frame_type: 19,
            ..SaveBlock2::default()
        };
        let bytes = block.to_bytes();
        assert_eq!(bytes.len(), 0xF2C);
        assert_eq!(&bytes[0x00..0x08], b"RUSTY\xFF\0\0");
        assert_eq!(bytes[0x08], 1);
        assert_eq!(bytes[0x09], 0x81);
        assert_eq!(&bytes[0x0A..0x0E], &[0x12, 0x34, 0x56, 0x78]);
        // `optionsTextSpeed` (`pokeemerald/include/global.h:519`) is bits
        // 0-2 of the `u16` at 0x14 (`2`) and `optionsWindowFrameType`
        // (`:520`) is bits 3-7 (`19` (0b10011) << 3 == 0x98), so the low
        // byte is `0x98 | 0x02 == 0x9A`; the high byte (0x15) carries only
        // the other, unmodeled option bits -- zero here since `to_bytes`
        // starts from a zero-filled payload.
        assert_eq!(bytes[0x14], 0x9A);
        assert_eq!(bytes[0x15], 0x00);
        assert_eq!(&bytes[0xA8..0xAC], &[0x78, 0x56, 0x34, 0x12]);
        assert_eq!(&bytes[0xAC..0xB0], &[0xEF, 0xCD, 0xAB, 0x89]);
        assert_eq!(SaveBlock2::from_bytes(&bytes).unwrap(), block);
    }

    /// Speed, frame type, sound, battle style and scene-off cover bits 0-10 of
    /// the shared options `u16` (`pokeemerald/include/global.h:519-525`).
    /// [`SaveBlock2::patch_bytes`] patches each independently while bits 11-15
    /// (`regionMapZoom` and padding) stay exactly as `base` had them.
    #[test]
    fn save_block2_patch_bytes_preserves_the_unmodeled_option_bits() {
        let mut base = [0u8; SaveBlock2::PAYLOAD_LEN];
        base[0x14..0x16].copy_from_slice(&0xFFFF_u16.to_le_bytes());
        base[0x16..0x18].copy_from_slice(&[0xC3, 0x3C]);

        let block = SaveBlock2 {
            options_text_speed: 5, // out of the valid 0..=2 range, still stored losslessly
            options_window_frame_type: 19,
            options_sound: SoundMode::Mono,
            options_battle_style: BattleStyle::Set,
            options_battle_scene_off: false,
            ..SaveBlock2::default()
        };
        block.patch_bytes(&mut base);

        // 5 | 19 << 3 | battle style set (bit 9); sound and scene off clear;
        // bits 11-15 stay set.
        assert_eq!(&base[0x14..0x16], &0xFA9D_u16.to_le_bytes());
        assert_eq!(&base[0x16..0x18], &[0xC3, 0x3C]);
        assert_eq!(SaveBlock2::from_bytes(&base).unwrap(), block);
    }

    #[test]
    fn save_block2_options_toggle_independently_and_mask_oversized_input() {
        for bit in 0..5 {
            let block = SaveBlock2 {
                options_sound: if bit == 0 {
                    SoundMode::Stereo
                } else {
                    SoundMode::Mono
                },
                options_battle_style: if bit == 1 {
                    BattleStyle::Set
                } else {
                    BattleStyle::Shift
                },
                options_battle_scene_off: bit == 2,
                options_text_speed: if bit == 3 { 7 } else { 0 },
                options_window_frame_type: if bit == 4 { 31 } else { 0 },
                ..SaveBlock2::default()
            };
            let expected: u16 = [0x0100, 0x0200, 0x0400, 0x0007, 0x00F8][bit];
            assert_eq!(&block.to_bytes()[0x14..0x16], &expected.to_le_bytes());
            assert_eq!(SaveBlock2::from_bytes(&block.to_bytes()).unwrap(), block);
        }
        let oversized = SaveBlock2 {
            options_text_speed: 0xFF,
            options_window_frame_type: 0xFF,
            ..SaveBlock2::default()
        };
        assert_eq!(&oversized.to_bytes()[0x14..0x16], &0x00FF_u16.to_le_bytes());
    }

    #[test]
    fn save_block2_encodes_play_time_and_button_mode_at_their_fixed_offsets() {
        for (mode, byte) in [
            (ButtonMode::Normal, 0),
            (ButtonMode::Lr, 1),
            (ButtonMode::LEqualsA, 2),
            (ButtonMode::Other(0xFE), 0xFE),
        ] {
            let block = SaveBlock2 {
                play_time: PlayTime {
                    hours: 0x1234,
                    minutes: 0x56,
                    seconds: 0x78,
                    vblanks: 0x9A,
                },
                options_button_mode: mode,
                ..SaveBlock2::default()
            };
            let bytes = block.to_bytes();
            assert_eq!(&bytes[0x0E..0x13], &[0x34, 0x12, 0x56, 0x78, 0x9A]);
            assert_eq!(bytes[0x13], byte);
            assert_eq!(SaveBlock2::from_bytes(&bytes).unwrap(), block);
        }
    }

    #[test]
    fn save_block2_patches_a_loaded_image_changing_only_menu_owned_bytes() {
        let mut image = [0x5Au8; SaveBlock2::PAYLOAD_LEN];
        let before = image;
        let mut block = SaveBlock2::from_bytes(&image).unwrap();
        block.play_time = PlayTime {
            hours: 999,
            minutes: 59,
            seconds: 58,
            vblanks: 57,
        };
        block.options_button_mode = ButtonMode::LEqualsA;
        block.options_sound = SoundMode::Stereo;
        block.patch_bytes(&mut image);

        let changed: Vec<usize> = (0..image.len())
            .filter(|&i| image[i] != before[i])
            .collect();
        assert_eq!(changed, [0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x15]);
        assert_eq!(&image[0x0E..0x13], &[0xE7, 0x03, 59, 58, 57]);
        assert_eq!(image[0x13], 2);
        assert_eq!(image[0x14], 0x5A);
        assert_eq!(
            image[0x15], 0x5B,
            "only the sound bit changed in the high byte"
        );
    }

    /// An image written before these fields were modeled decodes to the same
    /// values everywhere else, and re-patching it without touching the new
    /// fields returns it byte for byte.
    #[test]
    fn a_pre_change_image_decodes_identically_outside_the_new_fields() {
        let key = 0xA1B2_C3D4;
        let mut block2_image = SaveBlock2 {
            player_name: *b"RUSTY\xFF\0\0",
            player_gender: PlayerGender::Female,
            player_trainer_id: [1, 2, 3, 4],
            special_save_warp_flags: 0x81,
            gcn_link_flags: 0x1234_5678,
            encryption_key: key,
            options_text_speed: 2,
            options_window_frame_type: 7,
            ..SaveBlock2::default()
        }
        .to_bytes();
        // Bytes a pre-change build wrote there: unmodeled and nonzero.
        block2_image[0x0E..0x14].copy_from_slice(&[9, 8, 7, 6, 5, 4]);
        block2_image[0x15] = 0xF9;
        let decoded = SaveBlock2::from_bytes(&block2_image).unwrap();
        assert_eq!(decoded.player_name, *b"RUSTY\xFF\0\0");
        assert_eq!(decoded.player_gender, PlayerGender::Female);
        assert_eq!(decoded.player_trainer_id, [1, 2, 3, 4]);
        assert_eq!(decoded.special_save_warp_flags, 0x81);
        assert_eq!(decoded.gcn_link_flags, 0x1234_5678);
        assert_eq!(decoded.encryption_key, key);
        assert_eq!(decoded.options_text_speed, 2);
        assert_eq!(decoded.options_window_frame_type, 7);
        let mut repatched = block2_image;
        decoded.patch_bytes(&mut repatched);
        assert_eq!(repatched[..], block2_image[..]);

        let mut block1 = SaveBlock1 {
            money: 4242,
            player_party_count: 2,
            ..SaveBlock1::default()
        };
        block1.bag.items[0] = ItemSlot {
            item_id: 13,
            quantity: 5,
        };
        block1.event_data.flag_set(0x20).unwrap();
        let mut block1_image = block1.to_bytes(key);
        // The stats region of an old image: zero bytes, never encrypted.
        block1_image[0x159C..0x169C].fill(0);
        let decoded = SaveBlock1::from_bytes(&block1_image, key).unwrap();
        assert_eq!(decoded.money, 4242);
        assert_eq!(decoded.player_party_count, 2);
        assert_eq!(decoded.bag, block1.bag);
        assert_eq!(decoded.event_data.flag_get(0x20), Ok(true));
        let mut repatched = block1_image;
        decoded.patch_bytes(&mut repatched, key);
        assert_eq!(repatched[..], block1_image[..]);
    }

    #[test]
    fn game_stats_encode_xor_the_key_at_fixed_slots() {
        let key = 0x1234_5678;
        let mut block = SaveBlock1::default();
        block.game_stats.set(GameStat::SavedGame, 0x1122_3344);
        block.game_stats.set(GameStat::CheckedPokedex, 0x5566_7788);
        let bytes = block.to_bytes(key);
        assert_eq!(&bytes[0x159C..0x15A0], &[0x3C, 0x65, 0x16, 0x03]);
        assert_eq!(&bytes[0x1640..0x1644], &[0xF0, 0x21, 0x52, 0x47]);
        assert_eq!(&bytes[0x15A0..0x15A4], &key.to_le_bytes());
        let decoded = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(decoded.game_stats.get(GameStat::SavedGame), 0x1122_3344);
        assert_eq!(
            decoded.game_stats.get(GameStat::CheckedPokedex),
            0x5566_7788
        );
        assert_eq!(decoded.game_stats, block.game_stats);

        let mut keyless = SaveBlock1::default();
        keyless.game_stats.set(GameStat::CheckedPokedex, u32::MAX);
        assert_eq!(&keyless.to_bytes(0)[0x1640..0x1644], &[0xFF; 4]);
    }

    /// `GAME_STAT_STEPS` is word 5 of `gameStats` (`game_stat.h:9`), at
    /// `0x159C + 5 * 4` in the key-XORed image.
    #[test]
    fn the_steps_stat_round_trips_at_its_slot_and_caps_at_the_ceiling() {
        let key = 0x1234_5678;
        let mut block = SaveBlock1::default();
        block.game_stats.set(GameStat::Steps, 0x00AB_CDEF);
        let bytes = block.to_bytes(key);
        assert_eq!(&bytes[0x15B0..0x15B4], &(0x00AB_CDEF ^ key).to_le_bytes());
        let decoded = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(decoded.game_stats.get(GameStat::Steps), 0x00AB_CDEF);

        let mut capped = decoded;
        capped.game_stats.set(GameStat::Steps, 0xFF_FFFE);
        capped.game_stats.increment(GameStat::Steps);
        capped.game_stats.increment(GameStat::Steps);
        let reloaded = SaveBlock1::from_bytes(&capped.to_bytes(key), key).unwrap();
        assert_eq!(reloaded.game_stats.get(GameStat::Steps), 0xFF_FFFF);
    }

    #[test]
    fn game_stats_patch_a_loaded_image_changing_only_the_selected_word() {
        let key = 0xDEAD_BEEF;
        let mut image = SaveBlock1::default().to_bytes(key);
        image[0x15A0..0x169C].fill(0x77);
        let before = image;
        let mut block = SaveBlock1::from_bytes(&image, key).unwrap();
        let loaded_money = block.money;
        block.game_stats.set(GameStat::SavedGame, 7);
        block.patch_bytes(&mut image, key);

        assert_eq!(&image[0x159C..0x15A0], &(7 ^ key).to_le_bytes());
        assert_eq!(block.money, loaded_money);
        let changed: Vec<usize> = (0..image.len())
            .filter(|&i| image[i] != before[i])
            .collect();
        assert!(changed.iter().all(|i| (0x159C..0x15A0).contains(i)));
        assert_eq!(&image[0x15A0..0x169C], &before[0x15A0..0x169C]);
        assert_eq!(image[0x169C], before[0x169C]);
    }

    /// `CONTINUE_GAME_WARP` is bit 0 of the byte at 0x09
    /// (`pokeemerald/include/save_location.h:5`); consuming it must clear
    /// that bit alone, in the decoded value and in a patched image whose
    /// previous byte still had it set.
    #[test]
    fn save_block2_decodes_and_clears_only_the_continue_game_warp_bit() {
        let mut bytes = [0u8; SaveBlock2::PAYLOAD_LEN];
        bytes[0x09] = 0b1000_0001;
        let mut block = SaveBlock2::from_bytes(&bytes).unwrap();
        assert_eq!(block.special_save_warp_flags, 0b1000_0001);
        assert!(block.continue_game_warp_pending());

        block.clear_continue_game_warp();
        assert!(!block.continue_game_warp_pending());
        assert_eq!(block.special_save_warp_flags, 0b1000_0000);

        block.patch_bytes(&mut bytes);
        assert_eq!(
            bytes[0x09], 0b1000_0000,
            "the patch must drop the stale bit"
        );
        assert!(!SaveBlock2::from_bytes(&bytes)
            .unwrap()
            .continue_game_warp_pending());
    }

    #[test]
    fn save_block2_reports_no_pending_warp_when_only_sibling_bits_are_set() {
        let block = SaveBlock2 {
            special_save_warp_flags: 0b1111_1110,
            ..SaveBlock2::default()
        };
        assert!(!block.continue_game_warp_pending());
    }

    #[test]
    fn save_block2_ignores_unmodeled_bytes_and_zeroes_them_on_encode() {
        let mut bytes = [0xA5; SaveBlock2::PAYLOAD_LEN];
        bytes[PLAYER_GENDER_OFFSET] = PlayerGender::MALE_VALUE;
        let decoded = SaveBlock2::from_bytes(&bytes).unwrap();
        let encoded = decoded.to_bytes();
        assert_eq!(
            encoded[SPECIAL_SAVE_WARP_FLAGS_OFFSET], 0xA5,
            "specialSaveWarpFlags is modeled: the whole byte round-trips"
        );
        assert_eq!(encoded[UNMODELED_POKEDEX_OFFSET], 0);
        assert_eq!(encoded[SaveBlock2::PAYLOAD_LEN - 1], 0);
    }

    #[test]
    fn save_block2_patch_bytes_touches_only_modeled_offsets() {
        let block = SaveBlock2 {
            player_name: *b"RUSTY\xFF\0\0",
            player_gender: PlayerGender::Female,
            player_trainer_id: [0x12, 0x34, 0x56, 0x78],
            special_save_warp_flags: 0x81,
            gcn_link_flags: 0x1234_5678,
            encryption_key: 0x89AB_CDEF,
            options_text_speed: 2,
            options_window_frame_type: 19,
            ..SaveBlock2::default()
        };
        // `OPTIONS_OFFSET` (the low byte, 0x14) is no longer partial:
        // `options_text_speed` and `options_window_frame_type` together
        // cover every one of its bits, so it is fully modeled like any
        // other byte here -- only the shared `u16`'s high byte (0x15)
        // stays base-dependent (the test above covers that one).
        let patched = assert_only_modeled_bytes_are_patched(
            block.to_bytes(),
            |base| block.patch_bytes(base),
            // Bit 11 and up of the options `u16` (`regionMapZoom`, padding)
            // are unmodeled and preserved.
            &[OPTIONS_OFFSET + 1],
        );
        assert_eq!(SaveBlock2::from_bytes(&patched).unwrap(), block);
    }

    #[test]
    fn unlocking_the_pokedex_sets_only_the_upstream_link_bits() {
        assert_eq!(SaveBlock2::UNLOCKED_POKEDEX_FLAGS, 0b1000_0000_0011_1111);
        for old in [0, 0x0000_7FC0, 0xFFFF_0000, 0xDEAD_BEEF, u32::MAX] {
            let mut block = SaveBlock2 {
                gcn_link_flags: old,
                ..SaveBlock2::default()
            };
            block.set_unlocked_pokedex_flags();
            assert_eq!(block.gcn_link_flags, old | 0x0000_803F);
            let once = block.gcn_link_flags;
            block.set_unlocked_pokedex_flags();
            assert_eq!(block.gcn_link_flags, once, "unlocking is idempotent");
        }
    }

    #[test]
    fn unlocking_the_pokedex_persists_over_an_imported_base_without_other_changes() {
        let mut block = SaveBlock2 {
            gcn_link_flags: 0x00F0_4A40,
            encryption_key: 0xA1B2_C3D4,
            ..SaveBlock2::default()
        };
        block.set_unlocked_pokedex_flags();
        let mut base = [0xEE_u8; SaveBlock2::PAYLOAD_LEN];
        block.patch_bytes(&mut base);
        assert_eq!(&base[0xA8..0xAC], &0x00F0_CA7F_u32.to_le_bytes());
        assert_eq!(&base[0xAC..0xB0], &0xA1B2_C3D4_u32.to_le_bytes());
        assert_eq!(base[0xA7], 0xEE);
        assert_eq!(base[0xB0], 0xEE);
        assert_eq!(
            SaveBlock2::from_bytes(&base).unwrap().gcn_link_flags,
            0x00F0_CA7F
        );
    }

    #[test]
    fn save_block1_patch_bytes_touches_only_modeled_offsets() {
        let key = 0xA1B2_C3D4;
        let mut block = SaveBlock1 {
            pos: Coords16 { x: -1234, y: 2345 },
            money: 0x1234_5678,
            registered_item: ItemId(0x1234),
            trainer_rematches: sample_rematches(),
            ..SaveBlock1::default()
        };
        block.bag.items[0] = ItemSlot {
            item_id: 0x1234,
            quantity: 0x5678,
        };
        let patched = assert_only_modeled_bytes_are_patched(
            block.to_bytes(key),
            |base| {
                block.patch_bytes(base, key);
            },
            // The player object's first byte shares `active` (bit 0) with
            // unmodeled bitfields, which patching preserves. The first non-player
            // object's third bitfield byte likewise shares the snapshot marker
            // (`npc_objects`' tests check it, and its sibling bits, at bit level).
            &[
                PLAYER_OBJECT_EVENT_ACTIVE_OFFSET,
                PLAYER_OBJECT_EVENT_ACTIVE_OFFSET + OBJECT_EVENT_LEN + 0x03,
                PLAYER_OBJECT_EVENT_MARKER_OFFSET,
                PLAYER_OBJECT_EVENT_COORDS_OFFSET,
                PLAYER_OBJECT_EVENT_COORDS_OFFSET + 1,
                PLAYER_OBJECT_EVENT_COORDS_OFFSET + 2,
                PLAYER_OBJECT_EVENT_COORDS_OFFSET + 3,
            ],
        );
        assert_eq!(
            SaveBlock1::from_bytes(&patched, key).unwrap().money,
            block.money
        );
        assert_eq!(
            SaveBlock1::from_bytes(&patched, key)
                .unwrap()
                .registered_item,
            block.registered_item
        );
        // The helper reads an unwritten span as preserved, so pin it here.
        assert_eq!(&patched[0x9CA..0xA2E], &sample_rematches());

        let mut base = [0xEE_u8; SaveBlock1::PAYLOAD_LEN];
        block.player_object_event.active = true;
        block.patch_bytes(&mut base, key);
        assert_eq!(
            base[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET], 0xEF,
            "active is set and the other seven bits are kept"
        );
        assert_eq!(
            base[PLAYER_OBJECT_EVENT_MARKER_OFFSET],
            0xEE | OBJECT_EVENT_MARKER_BIT,
            "the marker is set and the other seven bits are kept"
        );
        block.player_object_event.active = false;
        block.patch_bytes(&mut base, key);
        assert_eq!(base[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET], 0xEE);
        assert_eq!(
            base[PLAYER_OBJECT_EVENT_MARKER_OFFSET],
            0xEE & !OBJECT_EVENT_MARKER_BIT
        );

        // A zero-filled image with only `active` and a stale elevation byte:
        // not a player object (`isPlayer` clear, coordinates unset).
        let mut upstream = [0u8; SaveBlock1::PAYLOAD_LEN];
        upstream[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET] = OBJECT_EVENT_ACTIVE_BIT;
        upstream[PLAYER_OBJECT_EVENT_ELEVATIONS_OFFSET] = 0x30;
        let decoded = SaveBlock1::from_bytes(&upstream, key).unwrap();
        assert!(
            !decoded.player_object_event.active,
            "no marker and not a pristine upstream record, not trusted"
        );
    }

    /// A player object as upstream's `SaveObjectEvents` copies it out
    /// (`src/load_save.c:180-186`) for a save at `pos`: `active` and
    /// `isPlayer` set, `currentCoords` equal to `pos` plus `MAP_OFFSET`,
    /// `padding:4` zero, elevation byte `elevations`.
    fn pristine_upstream_image(pos: Coords16, elevations: u8) -> [u8; SaveBlock1::PAYLOAD_LEN] {
        let mut bytes = SaveBlock1 {
            pos,
            ..SaveBlock1::default()
        }
        .to_bytes(0xA1B2_C3D4);
        bytes[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET] = OBJECT_EVENT_ACTIVE_BIT;
        bytes[PLAYER_OBJECT_EVENT_IS_PLAYER_OFFSET] = OBJECT_EVENT_IS_PLAYER_BIT;
        bytes[PLAYER_OBJECT_EVENT_MARKER_OFFSET] = 0;
        bytes[PLAYER_OBJECT_EVENT_ELEVATIONS_OFFSET] = elevations;
        bytes[PLAYER_OBJECT_EVENT_COORDS_OFFSET..][..Coords16::LEN]
            .copy_from_slice(&object_event_coords(pos).to_bytes());
        bytes
    }

    #[test]
    fn a_pristine_upstream_player_object_is_adopted_with_its_elevation_pair() {
        let key = 0xA1B2_C3D4;
        let pos = Coords16 { x: 4, y: 4 };
        // Walked from an elevation-4 floor onto a transition cell: (0, 4).
        let image = pristine_upstream_image(pos, 0x40);
        let event = SaveBlock1::from_bytes(&image, key)
            .unwrap()
            .player_object_event;
        assert!(event.active, "an unmarked pristine upstream record");
        assert_eq!((event.current_elevation, event.previous_elevation), (0, 4));
        // The marker is the port's own signal, absent here.
        assert_eq!(
            image[PLAYER_OBJECT_EVENT_MARKER_OFFSET] & OBJECT_EVENT_MARKER_BIT,
            0
        );
    }

    #[test]
    fn an_unmarked_player_object_that_upstream_could_not_have_written_is_not_adopted() {
        let key = 0xA1B2_C3D4;
        let pos = Coords16 { x: 4, y: 4 };
        let adopted = |image: &[u8; SaveBlock1::PAYLOAD_LEN]| {
            SaveBlock1::from_bytes(image, key)
                .unwrap()
                .player_object_event
                .active
        };

        // Coordinates left behind by a writer that moved `pos` but kept the slot.
        let mut stale = pristine_upstream_image(pos, 0x30);
        stale[PLAYER_OBJECT_EVENT_COORDS_OFFSET..][..Coords16::LEN]
            .copy_from_slice(&object_event_coords(Coords16 { x: 3, y: 4 }).to_bytes());
        assert!(!adopted(&stale), "coords disagree with pos");

        let mut not_player = pristine_upstream_image(pos, 0x30);
        not_player[PLAYER_OBJECT_EVENT_IS_PLAYER_OFFSET] = 0;
        assert!(!adopted(&not_player), "isPlayer clear");

        let mut inactive = pristine_upstream_image(pos, 0x30);
        inactive[PLAYER_OBJECT_EVENT_ACTIVE_OFFSET] = 0;
        assert!(!adopted(&inactive), "active clear");

        for padding in [0x10, 0x20, 0x40] {
            let mut dirty = pristine_upstream_image(pos, 0x30);
            dirty[PLAYER_OBJECT_EVENT_MARKER_OFFSET] = padding;
            assert!(!adopted(&dirty), "padding bits {padding:#x} set");
        }

        // `ObjectEventUpdateElevation` never assigns the multi-level value.
        for elevations in [0x0F, 0xF0, 0xFF] {
            let illegal = pristine_upstream_image(pos, elevations);
            assert!(!adopted(&illegal), "elevation byte {elevations:#x}");
        }
        assert!(adopted(&pristine_upstream_image(pos, 0x00)));
        assert!(adopted(&pristine_upstream_image(pos, 0xEE)));
    }

    #[test]
    fn a_marked_record_keeps_trust_despite_a_clear_is_player_bit() {
        // The port's writer does not set `isPlayer`; the marker stands alone.
        let key = 0xA1B2_C3D4;
        let mut block = SaveBlock1 {
            pos: Coords16 { x: 4, y: 4 },
            ..SaveBlock1::default()
        };
        block.player_object_event.active = true;
        let bytes = block.to_bytes(key);
        assert_eq!(bytes[PLAYER_OBJECT_EVENT_IS_PLAYER_OFFSET], 0);
        assert!(
            SaveBlock1::from_bytes(&bytes, key)
                .unwrap()
                .player_object_event
                .active
        );
    }

    #[test]
    fn a_pre_801_resave_that_moves_pos_leaves_the_elevation_pair_untrusted() {
        let key = 0xA1B2_C3D4;
        let mut block = SaveBlock1 {
            pos: Coords16 { x: 4, y: 4 },
            ..SaveBlock1::default()
        };
        block.player_object_event.active = true;
        block.player_object_event.current_elevation = 0;
        block.player_object_event.previous_elevation = 3;
        let mut bytes = block.to_bytes(key);
        assert!(
            SaveBlock1::from_bytes(&bytes, key)
                .unwrap()
                .player_object_event
                .active,
            "a fresh save is trusted"
        );

        // An earlier port writer: new position and directions over the loaded
        // bytes, every other byte -- marker, elevations, coords -- preserved.
        bytes[POSITION_OFFSET..POSITION_OFFSET + Coords16::LEN]
            .copy_from_slice(&Coords16 { x: 5, y: 4 }.to_bytes());
        let reopened = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(reopened.pos, Coords16 { x: 5, y: 4 });
        assert!(
            !reopened.player_object_event.active,
            "a pair written for another position must not be trusted"
        );
    }

    #[test]
    fn save_block1_round_trips_every_modeled_offset() {
        let key = 0xA1B2_C3D4;
        let mut block = SaveBlock1 {
            pos: Coords16 { x: -1234, y: 2345 },
            location: sample_warp(-3),
            continue_game_warp: sample_warp(7),
            last_heal_location: sample_warp(-11),
            player_party_count: 0xFE,
            player_party: std::array::from_fn(|index| sample_pokemon(u8::try_from(index).unwrap())),
            money: 0x1234_5678,
            registered_item: ItemId(0xABCD),
            trainer_rematches: sample_rematches(),
            player_object_event: SavedObjectEvent {
                facing_direction: DIRECTION_WEST,
                movement_direction: DIRECTION_EAST,
                current_elevation: 0,
                previous_elevation: 3,
                active: true,
            },
            ..SaveBlock1::default()
        };
        block.bag.items[0] = ItemSlot {
            item_id: 0x1234,
            quantity: 0x5678,
        };
        block.bag.berries[45] = ItemSlot {
            item_id: 0xABCD,
            quantity: 0xEF01,
        };
        block.event_data.flag_set(0x95F).unwrap();
        block
            .event_data
            .var_set(event_data::VARS_END, 0xBEEF)
            .unwrap();
        block.mail[0] = sample_mail(1);
        block.mail[MAIL_COUNT - 1] = sample_mail(2);

        let bytes = block.to_bytes(key);
        assert_eq!(bytes.len(), 0x3D88);
        assert_eq!(&bytes[0x2BE0..0x2BE0 + 0x24], &sample_mail(1).to_bytes());
        assert_eq!(&bytes[0x2E20 - 0x24..0x2E20], &sample_mail(2).to_bytes());
        assert_eq!(&bytes[0x00..0x04], &block.pos.to_bytes());
        assert_eq!(&bytes[0x04..0x0C], &block.location.to_bytes());
        assert_eq!(&bytes[0x0C..0x14], &block.continue_game_warp.to_bytes());
        assert_eq!(&bytes[0x1C..0x24], &block.last_heal_location.to_bytes());
        assert_eq!(bytes[0x234], 0xFE);
        for index in 0..PARTY_SIZE {
            let offset = 0x238 + index * POKEMON_LEN;
            assert_eq!(
                &bytes[offset..offset + POKEMON_LEN],
                &block.player_party[index].to_bytes()
            );
        }
        assert_eq!(
            read_u32(&bytes, 0x490),
            block.money ^ key,
            "money uses the full 32-bit key"
        );
        assert_eq!(
            &bytes[0x496..0x498],
            &[0xCD, 0xAB],
            "the registered item is a plain little-endian u16, never keyed"
        );
        assert_eq!(&bytes[0x560..0x564], &[0x34, 0x12, 0xAC, 0x95]);
        assert_eq!(&bytes[0x9CA..0xA2E], &sample_rematches());
        assert_eq!(&bytes[0x844..0x848], &[0xCD, 0xAB, 0xD5, 0x2C]);
        assert_eq!(bytes[0x1270 + event_data::NUM_FLAG_BYTES - 1], 0x80);
        assert_eq!(&bytes[0x159A..0x159C], &[0xEF, 0xBE]);
        assert_eq!(bytes[0xA48], 0x43);
        assert_eq!(bytes[0xA3B], 0x30, "previous 3 high, current 0 low");
        assert_eq!(bytes[0xA30] & 1, 1, "the player object is active");

        let restored = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(restored.pos, block.pos);
        assert_eq!(restored.location, block.location);
        assert_eq!(restored.continue_game_warp, block.continue_game_warp);
        assert_eq!(restored.last_heal_location, block.last_heal_location);
        assert_eq!(restored.player_party_count, 0xFE);
        assert_eq!(restored.player_party, block.player_party);
        assert_eq!(restored.money, block.money);
        assert_eq!(restored.registered_item, ItemId(0xABCD));
        assert_eq!(restored.trainer_rematches, sample_rematches());
        assert_eq!(restored.bag, block.bag);
        assert_eq!(restored.event_data.flag_get(0x95F), Ok(true));
        assert_eq!(
            restored.event_data.var_get(event_data::VARS_END),
            Ok(0xBEEF)
        );
        assert_eq!(restored.player_object_event, block.player_object_event);
        assert_eq!(restored.mail, block.mail);
    }

    fn sample_mail(seed: u8) -> Mail {
        Mail {
            words: [u16::from(seed) << 8 | 0x34; 9],
            player_name: [seed; 8],
            trainer_id: [seed + 1; 4],
            species: 0x0100 + u16::from(seed),
            item_id: ItemId::ORANGE_MAIL,
            padding: [seed + 2, seed + 3],
        }
    }

    #[test]
    fn patching_the_mail_array_leaves_its_neighbours_alone() {
        let key = 0xA1B2_C3D4;
        let mut block = SaveBlock1::default();
        block.mail[3] = sample_mail(7);
        let mut base = [0x5A_u8; SaveBlock1::PAYLOAD_LEN];
        block.patch_bytes(&mut base, key);
        assert_eq!(base[0x2BDF], 0x5A, "easyChatBattleLost's last byte");
        assert_eq!(base[0x2E20], 0x5A, "unlockedTrendySayings");
        assert_eq!(
            &base[0x2BE0 + 3 * 0x24..0x2BE0 + 4 * 0x24],
            &sample_mail(7).to_bytes()
        );
        assert_eq!(
            SaveBlock1::from_bytes(&base, key).unwrap().mail[3],
            sample_mail(7)
        );
    }

    #[test]
    fn a_zeroed_mail_region_loads_as_sixteen_empty_slots() {
        let block = SaveBlock1::from_bytes(&[0; SaveBlock1::PAYLOAD_LEN], 0).unwrap();
        assert!(block.mail.iter().all(Mail::is_empty));
        assert_eq!(
            block.mail[0].words, [0; 9],
            "loaded zeros are not rewritten"
        );
    }

    #[test]
    fn saved_object_event_packs_two_direction_nibbles() {
        let event = SavedObjectEvent {
            facing_direction: 1,
            movement_direction: 2,
            ..SavedObjectEvent::default()
        };
        assert_eq!(event.to_direction_byte(), 0x21);
        assert_eq!(SavedObjectEvent::from_direction_byte(0x21), event);
        assert_eq!(
            SavedObjectEvent {
                facing_direction: 0xFF,
                movement_direction: 0xF0,
                ..SavedObjectEvent::default()
            }
            .to_direction_byte(),
            0x0F,
            "each nibble truncates like its bitfield, never spilling into the other"
        );
    }

    #[test]
    fn saved_object_event_packs_two_elevation_nibbles() {
        let event = SavedObjectEvent::default().with_elevation_byte(0x30);
        assert_eq!((event.current_elevation, event.previous_elevation), (0, 3));
        assert_eq!(event.to_elevation_byte(), 0x30);
        assert_eq!(
            SavedObjectEvent {
                current_elevation: 0xFF,
                previous_elevation: 0xF0,
                ..SavedObjectEvent::default()
            }
            .to_elevation_byte(),
            0x0F,
            "each nibble truncates like its bitfield, never spilling into the other"
        );
    }

    #[test]
    fn save_block1_registered_item_defaults_to_none_and_decodes_empty() {
        let key = 0xA1B2_C3D4;
        assert_eq!(SaveBlock1::default().registered_item, ItemId::NONE);
        let bytes = SaveBlock1::default().to_bytes(key);
        assert_eq!(&bytes[0x496..0x498], &[0, 0]);
        assert_eq!(
            SaveBlock1::from_bytes(&bytes, key).unwrap().registered_item,
            ItemId::NONE
        );
    }

    #[test]
    fn save_block1_patch_bytes_preserves_a_registered_item_over_its_loaded_base() {
        let key = 0xA1B2_C3D4;
        let mut bytes = [0xEE_u8; SaveBlock1::PAYLOAD_LEN];
        bytes[0x496..0x498].copy_from_slice(&0x0145_u16.to_le_bytes());

        let mut block = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(block.registered_item, ItemId(0x0145));
        block.money = 7;
        block.patch_bytes(&mut bytes, key);

        assert_eq!(&bytes[0x496..0x498], &0x0145_u16.to_le_bytes());
        let reloaded = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(reloaded.registered_item, ItemId(0x0145));
        assert_eq!(reloaded.money, 7);

        block.registered_item = ItemId::NONE;
        block.patch_bytes(&mut bytes, key);
        assert_eq!(
            &bytes[0x496..0x498],
            &[0, 0],
            "clearing the registration writes the empty item"
        );
    }

    #[test]
    fn save_block1_rematch_step_counter_round_trips_at_0x9c8_under_any_key() {
        assert_eq!(SaveBlock1::default().trainer_rematch_step_counter, 0);
        for key in [0, 0xA1B2_C3D4] {
            for counter in [0_u16, 254, 255, 256, 0x1234, u16::MAX] {
                let block = SaveBlock1 {
                    trainer_rematch_step_counter: counter,
                    ..SaveBlock1::default()
                };
                let bytes = block.to_bytes(key);
                assert_eq!(&bytes[0x9C8..0x9CA], &counter.to_le_bytes());
                assert_eq!(
                    SaveBlock1::from_bytes(&bytes, key)
                        .unwrap()
                        .trainer_rematch_step_counter,
                    counter,
                    "key {key:#X}, counter {counter}"
                );
            }
        }
    }

    #[test]
    fn save_block1_patch_bytes_writes_only_the_rematch_step_counter_bytes() {
        let key = 0xA1B2_C3D4;
        let mut bytes = SaveBlock1::default().to_bytes(key);
        bytes[0x9BC..0xA30].fill(0x5A);
        let mut block = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(block.trainer_rematch_step_counter, 0x5A5A);

        block.trainer_rematch_step_counter = 0x1234;
        let mut patched = bytes;
        block.patch_bytes(&mut patched, key);

        let changed: Vec<usize> = (0..bytes.len())
            .filter(|&i| bytes[i] != patched[i])
            .collect();
        assert_eq!(changed, [0x9C8, 0x9C9]);
        assert_eq!(&patched[0x9C8..0x9CA], &[0x34, 0x12]);
    }

    /// Readiness bytes with distinct values at the first (0), last used (77)
    /// and last stored (99) entries.
    fn sample_rematches() -> [u8; TRAINER_REMATCH_COUNT] {
        let mut rematches = std::array::from_fn(|index| u8::try_from(index).unwrap() + 1);
        rematches[0] = 0x80;
        rematches[77] = 0xFE;
        rematches[99] = 0xFF;
        rematches
    }

    #[test]
    fn save_block1_trainer_rematches_default_to_100_zero_bytes() {
        assert_eq!(SaveBlock1::default().trainer_rematches, [0; 100]);
        for key in [0, 0xA1B2_C3D4] {
            let bytes = SaveBlock1::default().to_bytes(key);
            assert_eq!(&bytes[0x9CA..0xA2E], &[0; 100], "key {key:#X}");
        }
    }

    #[test]
    fn a_loaded_rematch_span_decodes_and_reserializes_unchanged() {
        let key = 0xA1B2_C3D4;
        let mut bytes = SaveBlock1::default().to_bytes(key);
        bytes[0x9CA..0xA2E].copy_from_slice(&sample_rematches());

        let block = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(block.trainer_rematches, sample_rematches());
        assert_eq!(block.trainer_rematches[0], bytes[0x9CA]);
        assert_eq!(block.trainer_rematches[77], bytes[0xA17]);
        assert_eq!(block.trainer_rematches[99], bytes[0xA2D]);

        assert_eq!(block.to_bytes(key)[0x9CA..0xA2E], sample_rematches());
        let mut patched = bytes;
        block.patch_bytes(&mut patched, key);
        assert_eq!(patched, bytes);
    }

    #[test]
    fn every_raw_rematch_byte_value_round_trips() {
        let key = 0xA1B2_C3D4;
        for value in 0..=u8::MAX {
            let mut bytes = SaveBlock1::default().to_bytes(key);
            bytes[0x9CA..0xA2E].fill(value);
            let block = SaveBlock1::from_bytes(&bytes, key).unwrap();
            assert_eq!(block.trainer_rematches, [value; 100]);
            assert_eq!(block.to_bytes(key)[0x9CA..0xA2E], [value; 100]);
        }
    }

    #[test]
    fn save_block1_patch_bytes_writes_only_the_rematch_span() {
        let key = 0xA1B2_C3D4;
        let mut bytes = SaveBlock1::default().to_bytes(key);
        bytes[0x9C7] = 0x3C;
        bytes[0x9C8..0x9CA].copy_from_slice(&[0x34, 0x12]);
        // A fill absent from the sample, so every entry has to change.
        bytes[0x9CA..0xA2E].fill(0xAA);
        bytes[0xA2E..0xA30].copy_from_slice(&[0xC3, 0x5E]);
        let mut block = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(block.trainer_rematch_step_counter, 0x1234);

        block.trainer_rematches = sample_rematches();
        let mut patched = bytes;
        block.patch_bytes(&mut patched, key);
        let changed: Vec<usize> = (0..bytes.len())
            .filter(|&i| bytes[i] != patched[i])
            .collect();
        assert_eq!(changed, (0x9CA..0xA2E).collect::<Vec<_>>());

        // A cleared entry is written as zero, not left as loaded.
        block.trainer_rematches = [0; 100];
        block.patch_bytes(&mut patched, key);
        assert_eq!(&patched[0x9CA..0xA2E], &[0; 100]);
        assert_eq!(patched[..0x9CA], bytes[..0x9CA]);
        assert_eq!(patched[0xA2E..], bytes[0xA2E..]);
    }

    #[test]
    fn coins_encode_at_0x494_xored_with_the_keys_low_sixteen_bits() {
        let key = 0xA1B2_C3D4;
        let mut block = SaveBlock1::default();
        block.coins.set(0x1234);
        let bytes = block.to_bytes(key);
        // 0x1234 ^ 0xC3D4 = 0xD1E0, little-endian; the key's high half is unused.
        assert_eq!(&bytes[0x494..0x496], &[0xE0, 0xD1]);
        assert_eq!(&bytes[0x490..0x494], &key.to_le_bytes());
        assert_eq!(&bytes[0x496..0x498], &[0, 0]);

        let decoded = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(decoded.coins.get(), 0x1234);
    }

    #[test]
    fn a_new_game_holds_zero_coins_which_serialize_as_the_bare_key() {
        let key = 0xA1B2_C3D4;
        assert_eq!(SaveBlock1::default().coins.get(), 0);
        let bytes = SaveBlock1::default().to_bytes(key);
        assert_eq!(&bytes[0x494..0x496], &[0xD4, 0xC3]);
        assert_eq!(SaveBlock1::from_bytes(&bytes, key).unwrap().coins.get(), 0);
        assert_eq!(&SaveBlock1::default().to_bytes(0)[0x494..0x496], &[0, 0]);
    }

    #[test]
    fn coin_balances_round_trip_under_a_nonzero_key() {
        let key = 0x89AB_CDEF;
        for amount in [0, 1, 9999, 0x7FFF, 0xFFFF] {
            let mut block = SaveBlock1::default();
            block.coins.set(amount);
            let bytes = block.to_bytes(key);
            assert_eq!(
                &bytes[0x494..0x496],
                &(amount ^ 0xCDEF).to_le_bytes(),
                "balance {amount}"
            );
            assert_eq!(
                SaveBlock1::from_bytes(&bytes, key).unwrap().coins.get(),
                amount
            );
        }
    }

    #[test]
    fn an_out_of_range_imported_balance_decodes_unnormalised() {
        let key = 0x0000_1111;
        let mut bytes = [0u8; SaveBlock1::PAYLOAD_LEN];
        bytes[0x494..0x496].copy_from_slice(&(0xFFFF_u16 ^ 0x1111).to_le_bytes());
        let block = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(block.coins.get(), 0xFFFF);
        block.patch_bytes(&mut bytes, key);
        assert_eq!(&bytes[0x494..0x496], &(0xFFFF_u16 ^ 0x1111).to_le_bytes());
    }

    #[test]
    fn patching_the_coin_balance_leaves_its_neighbouring_bytes_unchanged() {
        let key = 0xDEAD_BEEF;
        let mut image = SaveBlock1::default().to_bytes(key);
        image[0x480..0x4A0].fill(0x77);
        let before = image;
        let mut block = SaveBlock1::from_bytes(&image, key).unwrap();
        let (money, registered) = (block.money, block.registered_item);
        block.coins.set(0x0141);
        block.patch_bytes(&mut image, key);

        assert_eq!(&image[0x494..0x496], &(0x0141_u16 ^ 0xBEEF).to_le_bytes());
        assert_eq!(block.money, money);
        assert_eq!(block.registered_item, registered);
        let changed: Vec<usize> = (0..image.len())
            .filter(|&i| image[i] != before[i])
            .collect();
        assert!(
            changed.iter().all(|i| (0x494..0x496).contains(i)),
            "only the coin bytes may change, got {changed:#X?}"
        );
        assert!(!changed.is_empty());
    }

    #[test]
    fn coin_operations_survive_a_serialize_and_reload() {
        let key = 0x0102_0304;
        let mut block = SaveBlock1::default();
        assert!(block.coins.add(9998));
        assert!(block.coins.add(5));
        assert!(block.coins.remove(99));
        let reloaded = SaveBlock1::from_bytes(&block.to_bytes(key), key).unwrap();
        assert_eq!(reloaded.coins.get(), 9900);
    }

    #[test]
    fn hand_built_block1_bytes_decode_signed_warps_money_and_bag() {
        let key = u32::MAX;
        let mut bytes = [0u8; SaveBlock1::PAYLOAD_LEN];
        bytes[0x00..0x04].copy_from_slice(&Coords16 { x: -1, y: i16::MIN }.to_bytes());
        bytes[0x04..0x0C].copy_from_slice(&sample_warp(-8).to_bytes());
        bytes[0x0C..0x14].copy_from_slice(&sample_warp(9).to_bytes());
        bytes[0x1C..0x24].copy_from_slice(&sample_warp(-10).to_bytes());
        bytes[0x234] = 7;
        bytes[0x490..0x494].copy_from_slice(&(PLAINTEXT_MONEY ^ key).to_le_bytes());
        bytes[0x496..0x498].copy_from_slice(&[0x45, 0x01]);
        bytes[0x560..0x564].copy_from_slice(&[2, 0, 0xFC, 0xFF]);

        let block = SaveBlock1::from_bytes(&bytes, key).unwrap();
        assert_eq!(block.pos, Coords16 { x: -1, y: i16::MIN });
        assert_eq!(block.location, sample_warp(-8));
        assert_eq!(block.continue_game_warp, sample_warp(9));
        assert_eq!(block.last_heal_location, sample_warp(-10));
        assert_eq!(block.player_party_count, 7);
        assert_eq!(block.money, PLAINTEXT_MONEY);
        assert_eq!(
            block.registered_item,
            ItemId(0x0145),
            "the unkeyed u16 at 0x496 decodes as the registered item"
        );
        assert_eq!(
            block.bag.items[0],
            ItemSlot {
                item_id: 2,
                quantity: 3
            }
        );
    }

    #[test]
    fn block_decoders_reject_short_full_size_payloads() {
        assert_eq!(
            SaveBlock2::from_bytes(&vec![0; SaveBlock2::PAYLOAD_LEN - 1]),
            Err(SaveError::Truncated {
                expected: SaveBlock2::PAYLOAD_LEN,
                got: SaveBlock2::PAYLOAD_LEN - 1,
            })
        );
        assert_eq!(
            SaveBlock1::from_bytes(&vec![0; SaveBlock1::PAYLOAD_LEN - 1], 0).unwrap_err(),
            SaveError::Truncated {
                expected: SaveBlock1::PAYLOAD_LEN,
                got: SaveBlock1::PAYLOAD_LEN - 1,
            }
        );
    }

    #[test]
    fn save_block2_preserves_out_of_range_gender_byte_losslessly() {
        let mut bytes = SaveBlock2::default().to_bytes();
        bytes[PLAYER_GENDER_OFFSET] = 9;
        let decoded = SaveBlock2::from_bytes(&bytes).unwrap();
        assert_eq!(decoded.player_gender, PlayerGender::Other(9));
        assert_eq!(decoded.to_bytes()[PLAYER_GENDER_OFFSET], 9);
    }

    /// `WarpData` byte 3 is upstream padding (`pokeemerald/include/global.h:581-588`),
    /// so it is unmodeled and [`SaveBlock1::patch_bytes`] must leave it alone.
    #[test]
    fn save_block1_patch_bytes_preserves_warp_padding() {
        let key = 0xA1B2_C3D4;
        let block = SaveBlock1 {
            location: sample_warp(-3),
            continue_game_warp: sample_warp(7),
            last_heal_location: sample_warp(-11),
            ..SaveBlock1::default()
        };
        let mut base = [0xEE; SaveBlock1::PAYLOAD_LEN];
        block.patch_bytes(&mut base, key);
        for offset in [
            LOCATION_OFFSET,
            CONTINUE_GAME_WARP_OFFSET,
            LAST_HEAL_LOCATION_OFFSET,
        ] {
            let padding = offset + WarpData::PADDING_OFFSET;
            assert_eq!(
                base[padding], 0xEE,
                "unmodeled warp padding at {padding:#X} must survive patching"
            );
        }
    }
}
