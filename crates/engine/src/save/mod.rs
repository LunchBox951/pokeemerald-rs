//! Typed save blocks, flash sectors, rotating storage, and file persistence.

pub mod bag;
pub mod berry_tree;
pub mod block;
pub mod checksum;
pub mod coins;
pub mod contest_winner;
pub mod dewford_trend;
pub mod file;
pub mod game_stats;
pub mod mail;
pub mod npc_objects;
pub mod play_time;
pub mod pokemon;
pub mod roamer;
pub mod sector;
pub mod storage;
pub mod store;
pub mod trainer_name_record;

pub use bag::{Bag, ItemSlot};
pub use berry_tree::BerryTree;
pub use block::{
    BattleStyle, ButtonMode, Coords16, PlayTime, PlayerGender, SaveBlock1, SaveBlock2, SaveError,
    SavedObjectEvent, SoundMode, WarpData,
};
pub use coins::{Coins, MAX_COINS};
pub use contest_winner::ContestWinner;
pub use dewford_trend::DewfordTrend;
pub use file::{
    default_save_path, SaveFile, SaveFileError, SaveFileGuard, LOCK_FILE_NAME, SAVE_PATH_ENV,
};
pub use game_stats::{GameStat, GameStats};
pub use mail::{item_is_mail, Mail, MAIL_COUNT, MAIL_NONE, MAIL_PARTY_SLOTS};
pub use npc_objects::{SavedNpcObject, SavedNpcObjects, NPC_OBJECT_CAPACITY};
pub use play_time::PlayTimeCounter;
pub use pokemon::{
    BoxPokemon, Pokemon, PokemonError, PokemonSubstructures, BOX_NICKNAME_LEN, BOX_OT_NAME_LEN,
    SUBSTRUCTURE_LEN,
};
pub use roamer::Roamer;
pub use sector::{Sector, SECTOR_DATA_SIZE, SECTOR_SIGNATURE, SECTOR_SIZE};
pub use storage::{BoxSlot, PokemonStorage, StorageError};
pub use store::{BaseSnapshot, LoadOutcome, SaveStatus, SaveStore, StorageSource, FLASH_IMAGE_LEN};
pub use trainer_name_record::TrainerNameRecord;
