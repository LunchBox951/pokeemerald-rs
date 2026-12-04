//! Typed save blocks, flash sectors, rotating storage, and file persistence.

pub mod bag;
pub mod block;
pub mod checksum;
pub mod coins;
pub mod file;
pub mod game_stats;
pub mod hall_of_fame;
pub mod mail;
pub mod npc_objects;
pub mod play_time;
pub mod pokemon;
pub mod sector;
pub mod storage;
pub mod store;

pub use bag::{Bag, ItemSlot};
pub use block::{
    BattleStyle, ButtonMode, Coords16, PlayTime, PlayerGender, SaveBlock1, SaveBlock2, SaveError,
    SavedObjectEvent, SoundMode, WarpData,
};
pub use coins::{Coins, MAX_COINS};
pub use file::{
    default_save_path, SaveFile, SaveFileError, SaveFileGuard, LOCK_FILE_NAME, SAVE_PATH_ENV,
};
pub use game_stats::{GameStat, GameStats};
pub use hall_of_fame::{
    HallOfFameError, HallOfFameMon, HallOfFameTeam, HALL_OF_FAME_MAX_LEVEL,
    HALL_OF_FAME_MAX_SPECIES, HALL_OF_FAME_TEAM_SIZE,
};
pub use mail::{item_is_mail, Mail, MAIL_COUNT, MAIL_NONE, MAIL_PARTY_SLOTS};
pub use npc_objects::{SavedNpcObject, SavedNpcObjects, NPC_OBJECT_CAPACITY};
pub use play_time::PlayTimeCounter;
pub use pokemon::{
    BoxPokemon, Pokemon, PokemonError, PokemonSubstructures, BOX_NICKNAME_LEN, BOX_OT_NAME_LEN,
    SUBSTRUCTURE_LEN,
};
pub use sector::{Sector, SECTOR_DATA_SIZE, SECTOR_SIGNATURE, SECTOR_SIZE};
pub use storage::{BoxSlot, PokemonStorage, StorageError};
pub use store::{BaseSnapshot, LoadOutcome, SaveStatus, SaveStore, StorageSource, FLASH_IMAGE_LEN};
