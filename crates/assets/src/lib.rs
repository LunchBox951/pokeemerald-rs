//! Assets subsystem (S-4): extraction pipeline + typed access.
//!
//! Exposes extracted upstream game data as idiomatic, owned Rust types
//! `(oop-boundaries)`. Extracted so far: the battle type-effectiveness chart
//! (see [`type_chart`]), the per-move battle-data table (see [`battle_moves`]),
//! the species base-stats table (see [`species`]), the item table (see
//! [`items`]), the per-species evolution table (see [`evolution`]), the
//! per-species TM/HM learnsets (see [`tmhm_learnsets`]), the per-species
//! move-tutor learnsets (see [`tutor_learnsets`]), the per-species
//! level-up learnsets (see [`level_up_learnsets`]), the per-species
//! egg-move lists (see [`egg_moves`]), the enemy battler elevation table (see
//! [`enemy_elevation`]), the Battle Arena per-move mind ratings (see
//! [`arena_mind_ratings`]), the Battle Arena prize-item pools (see
//! [`battle_arena_prizes`]), the Battle Palace prize-item pools (see
//! [`palace_prizes`]), the Battle Frontier held-item index lookup (see
//! [`frontier_held_items`]), the species/move/ability display text
//! (see [`species_names`], [`move_names`], [`abilities`]), the Trainer and
//! Greetings Easy Chat vocabulary groups (see [`easy_chat`]), the experience
//! growth curves (see [`experience`]), the per-map wild encounter tables (see
//! [`wild_encounters`]), the trainer roster and parties (see [`trainers`]),
//! the map layout geometry (see [`map_layouts`]), the map headers, groups,
//! and connections (see [`map_headers`]), the per-map object/warp/coord/
//! bg events (see [`map_events`]), and the fresh-save object-hide flag set
//! `EventScript_ResetAllMapFlags` applies (see [`new_game_flags`]), the
//! five favorite-Pokéblock reference recipes (see [`favorite_pokeblocks`]), the
//! Pokénav city-map selector entries (see [`pokenav_city_maps`]), and the
//! normal-ribbon description lines (see [`ribbon_descriptions`]), the Battle
//! Factory move-style lists and required counts (see
//! [`battle_factory_styles`]), the Battle Factory fixed-IV rows and rental ranges
//! (see [`battle_factory_rentals`]), the Battle Pike wild Pokémon rosters (see
//! [`battle_pike_wild_mons`]), the Battle Pike room hint and Queen-healing
//! tables (see [`battle_pike_rooms`]), the Battle Pike NPC graphics and
//! speech-index records (see [`battle_pike_npcs`]), the Battle Pyramid floor templates and
//! their per-floor options (see [`battle_pyramid_floors`]), the Battle Pyramid floor-item and Pickup
//! distributions (see [`battle_pyramid_items`]), the Battle Pyramid square
//! adjacency table (see [`pyramid_adjacency`]), the Trainer Hill prize
//! lists (see [`trainer_hill_prizes`]), the slot-machine reel strips and
//! starting positions (see [`slot_machine_reels`]), the slot-machine match
//! payouts (see [`slot_machine_payouts`]), the Reel Time number
//! strip (see [`slot_machine_reel_time`]), the region-map section
//! grid (see [`region_map_layout`]), the Battle Palace per-nature
//! move-group, target and flavor tables (see [`battle_palace`]), the Easy Chat
//! Events word group (see [`easy_chat_events`]), the facility-class portrait
//! and trainer-class lookups (see [`facility_classes`]), the Frontier opponent
//! trainer-index ranges (see [`frontier_trainer_ranges`]), the four NPC trade
//! offers with their mail messages (see [`ingame_trades`]), and the Lilycove
//! Lady quiz, favor, and contest data (see [`lilycove_lady`]), the Frontier
//! Brain appearance thresholds (see [`frontier_brain_thresholds`]), the
//! Brain conversation bit masks (see [`frontier_brain_flags`]), the
//! Frontier Maniac streak thresholds (see [`frontier_maniac`]), the
//! Battle Frontier banned-species list (see [`frontier_banned_species`]), the
//! Battle Pyramid wild Pokémon rosters (see [`battle_pyramid_wild_mons`]), the Petalburg Gym
//! sliding-door frame metatiles and delays (see [`petalburg_gym_door_frames`]),
//! the type-boosting hold-effect table (see [`hold_effect_types`]), the
//! Pokémon Lottery prize items (see [`lottery_prizes`]), the roaming
//! Pokémon location sets (see [`roamer_locations`]),
//! the Roulette wheel-slot grid squares and hit flags (see
//! [`roulette_slots`]), the Battle Dome per-round match numbers by
//! tournament position (see [`battle_dome_matches`]), the Route 119 and
//! Route 123 weather cycles (see [`weather_cycles`]), the Secret Base
//! entrance positions (see [`secret_base_entrances`]),
//! the Mauville Gym floor-switch grid coordinates (see
//! [`mauville_gym_switches`]), the
//! Roulette per-table motion settings (see [`roulette_tables`]), the
//! Low Kick weight-to-power rows (see [`low_kick_power`]), and the Contest
//! excitement matrix (see [`contest_excitement`]); more data follows as
//! the crate fills out.
//!
//! The Poké Mart clerk local ids are in [`mart_employees`].
//! The Verdanturf Battle Tent Pokémon sets are in [`verdanturf_tent_mons`].
//! The Frontier Battle Point awards are in [`frontier_battle_points`].
//! The Battle Frontier apprentice's valid-move table is in [`apprentice_moves`].
//! The elevator window-light metatiles and trip advance counts are in
//! [`elevator_window_lights`].
//! The Berry Blender arrow layout and slot-to-player tables are in [`blender_layout`].
//!
//! The backend-neutral song/voicegroup/sample pack schemas both
//! audio-extraction backends emit into (S-4) live in [`audio`].
//!
//! Binary graphics (tileset tile graphics, palettes, player/NPC sprite
//! sheets, font glyph sheets, text-window border frames) and map layout
//! grid/border bytes are not compiled into this crate as Rust source,
//! unlike the tables above — per Discussion #71 policy A they live in a
//! local, gitignored asset pack that `cargo xtask extract` produces;
//! [`pack`] is this crate's typed loader over that pack; its trainer
//! battler art is reached through `AssetPack::trainer_battler`.
//! [`map_layouts`], [`metatile_attributes`], and [`fonts`] provide the
//! decode layer those bytes feed once read out of the pack:
//! [`map_layouts::LayoutGrid`]/[`map_layouts::BorderGrid`] for a layout's
//! metatile grid, [`metatile_attributes::MetatileAttributeTable`] for a
//! tileset's per-metatile behavior/layer-type attributes, and
//! [`fonts::FontGlyphSheet`] for a Latin font's per-glyph bitmap (its
//! per-glyph advance widths, unlike the bitmaps, are ordinary Rust data —
//! see that module's docs).

pub mod abilities;
pub mod apprentice_moves;
pub mod arena_mind_ratings;
pub mod audio;
pub mod bard_events;
pub mod battle_anim;
pub mod battle_arena_prizes;
pub mod battle_dome_matches;
pub mod battle_environment_moves;
pub mod battle_factory_rentals;
pub mod battle_factory_styles;
pub mod battle_moves;
pub mod battle_palace;
pub mod battle_pike_npcs;
pub mod battle_pike_rooms;
pub mod battle_pike_wild_mons;
pub mod battle_pyramid_floors;
pub mod battle_pyramid_items;
pub mod battle_pyramid_prizes;
pub mod battle_pyramid_wild_mons;
pub mod battle_tent_rewards;
pub mod berries;
pub mod blender_layout;
pub mod blender_npc_berries;
pub mod bundled_overworld;
pub mod contest_excitement;
pub mod credits;
pub mod decorations;
pub mod easy_chat;
pub mod easy_chat_events;
pub mod egg_moves;
pub mod elevator_window_lights;
pub mod enemy_elevation;
pub mod error;
pub mod event_scripts;
pub mod evolution;
pub mod experience;
pub mod facility_classes;
pub mod favorite_pokeblocks;
pub mod fishing_rounds;
pub mod fonts;
pub mod frontier_banned_species;
pub mod frontier_battle_points;
pub mod frontier_brain_flags;
pub mod frontier_brain_ids;
pub mod frontier_brain_thresholds;
pub mod frontier_exchange_corner;
pub mod frontier_held_items;
pub mod frontier_maniac;
pub mod frontier_trainer_ranges;
pub mod frontier_tutor_moves;
pub mod hidden_item_flags;
pub mod hold_effect_types;
pub mod ingame_trades;
pub mod items;
pub mod keypad_icons;
pub mod level_up_learnsets;
pub mod lilycove_lady;
pub mod lottery_prizes;
pub mod low_kick_power;
pub mod map_events;
pub mod map_headers;
pub mod map_layouts;
pub mod mart_employees;
pub mod mauville_gym_switches;
pub mod metatile_attributes;
pub mod move_names;
pub mod new_game_flags;
pub mod object_event_flags;
pub mod pack;
pub mod palace_prizes;
pub mod petalburg_gym_door_frames;
pub mod pickup;
pub mod pokeblock_feed_natures;
pub mod pokeblock_flavors;
pub mod pokedex;
pub mod pokenav_city_maps;
pub mod pyramid_adjacency;
pub mod region_map_layout;
pub mod ribbon_descriptions;
pub mod roamer_locations;
pub mod roulette_slots;
pub mod roulette_tables;
pub mod script_refs;
pub mod secret_base_entrances;
pub mod slot_machine_payouts;
pub mod slot_machine_reel_time;
pub mod slot_machine_reels;
pub mod species;
pub mod species_names;
pub mod tmhm_learnsets;
pub mod trainer_hill_prizes;
pub mod trainers;
pub mod tutor_learnsets;
pub mod type_chart;
pub mod verdanturf_tent_mons;
pub mod weather_cycles;
pub mod wild_encounters;

pub use abilities::{Abilities, AbilityData, ABILITIES_COUNT};
// `audio::VoiceGroupId`/`audio::SampleId` are re-exported here alongside the
// three schema types they identify; `audio`'s own internal cross-references
// between them stay reachable through the `audio` module path too.
pub use apprentice_moves::{is_valid_apprentice_move, APPRENTICE_VALID_MOVE_COUNT};
pub use arena_mind_ratings::{
    arena_mind_rating, MIND_PENALISED_MOVE_COUNT, MIND_REWARDED_MOVE_COUNT,
};
pub use audio::{
    cry_id, AudioError, CryId, CryMode, CrySettings, CryTable, DirectSoundMode, DirectSoundSample,
    DirectSoundVoice, Envelope, KeySplitVoice, MusicPlayerId, NoiseVoice, ProgrammableWave,
    ProgrammableWaveVoice, RhythmVoice, Sample, SampleId, Song, SongEvent, Square1Voice,
    Square2Voice, VoiceEntry, VoiceGroup, VoiceGroupId, MAX_TRACKS, VOICE_SLOT_COUNT,
};
pub use bard_events::{BardEventsError, BardSlot, BardSoundTemplate, EventsBardTemplates};
pub use battle_dome_matches::{
    match_number, match_number_at, match_numbers, DomeMatchError, DomeRound, TournamentPosition,
    DOME_ROUND_COUNT, TOURNAMENT_POSITION_COUNT,
};
pub use battle_environment_moves::{
    BattleEnvironment, BattleEnvironmentError, BATTLE_ENVIRONMENT_COUNT,
};
pub use battle_factory_rentals::{
    fixed_iv_row, initial_rental_range, FactoryIvRow, FactoryLevelMode, FactoryRentalRange,
    FactoryRentalsError, FIXED_IV_ROWS, RENTAL_RANGE_ROWS,
};
pub use battle_factory_styles::{FactoryStyle, FACTORY_LISTED_STYLE_COUNT};
pub use battle_moves::{
    MoveData, MoveEffect, MoveFlags, MoveId, MoveTable, MoveTarget, MoveType, MOVES_COUNT,
};
pub use battle_palace::{
    battle_palace_flavor_text, battle_palace_move_group_likelihood, battle_palace_move_target,
    BattlePalaceError, MoveGroupLikelihood, PalaceFlavorText, PalaceTarget, NATURES_COUNT,
};
pub use battle_pike_npcs::{
    pike_npc, pike_npcs, PikeNpc, PikeNpcError, PIKE_NPC_COUNT, PIKE_NPC_FIRST_SPEECH_LAST_BATTLE,
    PIKE_NPC_SECOND_SPEECH_LAST_BATTLE, PIKE_NPC_SPEECHES, PIKE_NPC_SPEECH_TABLE_LEN,
};
pub use battle_pike_rooms::{
    queen_heal_count, room_hint, PikeHint, PikeRoomError, PikeRoomType, PIKE_QUEEN_HEAL_ROWS,
    PIKE_ROOM_POSITIONS, PIKE_ROOM_TYPES,
};
pub use battle_pike_wild_mons::{
    pike_header, pike_wild_mon, PikeLevelDecrement, PikeLevelMode, PikeWildMon, PikeWildMonError,
    PIKE_WILD_HEADERS, PIKE_WILD_MON_MOVES, PIKE_WILD_MON_SLOTS,
};
pub use battle_pyramid_floors::{
    all_floor_template_options, floor_template, floor_template_option_offset,
    floor_template_options, floor_templates, FloorTemplateOption, ObjectPositions,
    PyramidFloorError, PyramidFloorTemplate, FLOOR_TEMPLATE_COUNT, FLOOR_TEMPLATE_OPTION_COUNT,
    LAYOUT_OFFSETS_PER_TEMPLATE,
};
pub use battle_pyramid_items::{
    floor_item_row_offset, floor_item_rows, pickup_threshold, pickup_thresholds, pyramid_item,
    pyramid_round_items, FloorItemRow, PyramidItemError, PyramidItemMode,
    FLOOR_ITEM_ROWS_PER_FLOOR, FLOOR_ITEM_ROW_COUNT, PICKUP_ITEMS_PER_ROUND, PYRAMID_FLOORS,
    PYRAMID_ROUNDS,
};
pub use battle_pyramid_wild_mons::{
    pyramid_round, pyramid_wild_mon, PyramidAbilitySelector, PyramidLevelMode, PyramidLevelOffset,
    PyramidMonLevel, PyramidRosterPosition, PyramidWildLevel, PyramidWildMon, PyramidWildMonError,
    PYRAMID_WILD_MON_MOVES, PYRAMID_WILD_MON_SLOTS,
};
pub use contest_excitement::{
    excitement_matrix, move_excitement, move_excitement_from_raw, ContestExcitementError,
};
pub use easy_chat::{
    EasyChatError, GreetingsGroup, GreetingsWord, GreetingsWordIndex, TrainerGroup, TrainerWord,
    TrainerWordIndex, GREETINGS_WORD_COUNT, TRAINER_WORD_COUNT,
};
pub use egg_moves::{
    EggMoveList, EggMoveTable, EGG_MOVES_SPECIES_OFFSET, EGG_MOVES_TERMINATOR,
    EGG_MOVE_SPECIES_COUNT,
};
pub use elevator_window_lights::{
    light_cycle_count, window_light_metatile, window_light_row, window_light_rows,
    ElevatorDirection, ElevatorWindowLightError, WindowLightRow, FLOOR_DELTA_COUNT,
    LIGHT_STAGE_COUNT, WINDOW_ROW_COUNT,
};
pub use enemy_elevation::{enemy_elevation, ENEMY_ELEVATED_SPECIES_COUNT};
pub use error::AssetError;
pub use evolution::{EvoMethod, Evolution, EvolutionTable};
pub use experience::{experience_for_level, MAX_LEVEL};
pub use facility_classes::{
    facility_class_to_pic_index, facility_class_to_trainer_class, FacilityClass,
    FacilityClassError, FACILITY_CLASSES_COUNT,
};
pub use favorite_pokeblocks::{
    favorite_pokeblock, favorite_pokeblock_at, favorite_pokeblocks, FavoritePokeblock,
    FavoritePokeblockError,
};
pub use fishing_rounds::{
    extra_round_chance, required_rounds, rod_from_raw, FishingRoundsError, RequiredRounds,
    EXTRA_ROUND_CHANCE_ROUNDS, ROD_COUNT,
};
pub use fonts::{
    FontGlyphSheet, FontId, FontImageRef, Glyph, GlyphSource, GlyphSources, OwnedFontGlyphSheet,
    OwnedGlyphSources, GLYPH_COLUMNS, GLYPH_COUNT, GLYPH_PIXELS, GLYPH_ROWS, GLYPH_SIZE,
    SHEET_HEIGHT, SHEET_WIDTH,
};
pub use frontier_banned_species::{
    is_frontier_banned, FRONTIER_BANNED_SPECIES, FRONTIER_BANNED_SPECIES_COUNT,
};
pub use frontier_battle_points::{
    battle_point_award, BattlePointAwardError, FrontierFacility, FrontierMode,
    BATTLE_POINT_AWARD_ROWS, FRONTIER_MODE_COUNT,
};
pub use frontier_brain_flags::{
    frontier_brain_conversation_mask, BrainConversationTier, FrontierBrainFlagsError,
};
pub use frontier_brain_thresholds::{
    frontier_brain_thresholds, FrontierBrainThresholds, FrontierBrainThresholdsError,
    FRONTIER_FACILITY_COUNT,
};
pub use frontier_held_items::{
    frontier_held_item, FrontierHeldItemError, FrontierItemIndex, FRONTIER_HELD_ITEM_COUNT,
};
pub use frontier_maniac::{
    frontier_maniac_thresholds, FrontierManiacThresholds, FrontierManiacThresholdsError,
    FRONTIER_MANIAC_FACILITY_COUNT,
};
pub use frontier_trainer_ranges::{
    trainer_range, FrontierTrainerId, FrontierTrainerRange, FrontierTrainerRangeError,
    FrontierTrainerTable, FRONTIER_TRAINER_RANGE_ROWS,
};
pub use hold_effect_types::{boosted_type, HOLD_EFFECT_TYPES, HOLD_EFFECT_TYPE_COUNT};
pub use ingame_trades::{
    InGameTrade, InGameTradeError, InGameTradeId, InGameTradeMail, InGameTradeTable, TradeOtGender,
    INGAME_TRADES_COUNT, INGAME_TRADE_MAIL_COUNT, INGAME_TRADE_MAIL_WORDS_COUNT,
};
pub use keypad_icons::KeypadIconSheet;
pub use level_up_learnsets::{LevelUpLearnsets, LevelUpMove, SPECIES_COUNT};
pub use lilycove_lady::{
    ContestCategory, ContestLadyRecord, FavorLadyRequest, LilycoveLadyData, LilycoveLadyError,
    LilycoveLadyKind, QuizLadyQuiz, CONTEST_CATEGORY_COUNT, EC_EMPTY_WORD, FAVOR_REQUEST_COUNT,
    LILYCOVE_LADY_COUNT, QUIZ_COUNT, QUIZ_QUESTION_LEN,
};
pub use lottery_prizes::{lottery_prize, LotteryPrizeError, LOTTERY_PRIZE_TIER_COUNT};
pub use low_kick_power::{
    low_kick_row, low_kick_rows, LowKickError, LowKickRow, LOW_KICK_ROW_COUNT,
};
pub use map_events::{
    BgEvent, BgEventKind, CoordEvent, CoordEventKind, CoordWeather, FacingDirection, MapEvents,
    MapEventsTable, MovementType, ObjectEvent, SecretBaseId, TrainerType, WarpDestination,
    WarpEvent, WarpId, MAP_EVENTS_COUNT,
};
pub use map_headers::{
    BattleScene, Direction, MapConnection, MapGroup, MapHeader, MapHeaderTable, MapType, MusicId,
    RegionMapSectionId, Weather, MAP_COUNT, MAP_GROUP_COUNT,
};
pub use map_layouts::{
    BorderGrid, LayoutGrid, LayoutId, LayoutTable, MapLayout, MetatileCell, BORDER_CELLS,
    BORDER_HEIGHT, BORDER_WIDTH, LAYOUT_COUNT,
};
pub use mart_employees::{
    mart_employee, mart_employee_at, mart_employees, MartEmployee, MartEmployeeError,
    MART_EMPLOYEE_COUNT,
};
pub use mauville_gym_switches::{
    switch_coords, switch_coords_table, MauvilleGymSwitchError, SwitchCoords, MAP_OFFSET,
    SWITCH_COUNT,
};
pub use metatile_attributes::{MetatileAttribute, MetatileAttributeTable, MetatileLayerType};
pub use new_game_flags::{
    FLAG_HIDE_LITTLEROOT_TOWN_BRENDANS_HOUSE_RIVAL_BEDROOM, RESET_MAP_FLAGS,
    TRUCK_INTRO_FLAGS_FEMALE, TRUCK_INTRO_FLAGS_MALE, TRUCK_INTRO_VARS_FEMALE,
    TRUCK_INTRO_VARS_MALE, WALL_CLOCK_VIGOROTH_HIDE_FLAGS,
};
pub use pokenav_city_maps::{CityMapCatalog, CityMapEntry, CityMapId, CITY_MAP_COUNT};
pub use pyramid_adjacency::{
    pyramid_square_neighbors, PyramidSquareError, PYRAMID_SQUARES, PYRAMID_SQUARE_NEIGHBOR_SLOTS,
};
pub use region_map_layout::{
    map_section_at, map_section_layout, RegionMapLayoutError, MAPSEC_NONE, REGION_MAP_HEIGHT,
    REGION_MAP_WIDTH,
};
pub use roamer_locations::{
    roamer_location_set, roamer_location_sets, RoamerLocationError, RoamerLocationSet,
    ROAMER_CANDIDATES_PER_SET, ROAMER_LOCATION_SET_COUNT,
};
pub use script_refs::{MapScriptTableRef, ScriptRef};
pub use secret_base_entrances::{
    secret_base_entrance, SecretBaseEntrance, SecretBaseEntranceError, SECRET_BASE_GROUP_COUNT,
};
pub use slot_machine_payouts::{slot_match_payout, SlotMatch, SlotMatchError, SLOT_MATCH_COUNT};

// `items::ItemId` is the full item-table identifier; it is intentionally *not*
// re-exported at the crate root to avoid clashing with `species::ItemId` (the
// lightweight held-item reference used by the species table). Reach it via the
// `items` module path.
pub use battle_anim::{
    AnimCommand, AnimSymbol, AnimationSelector, AnimationTable, BattleAnimationCatalog,
    BattleAnimationError, BattleAnimationProgram, EffectSpriteId, PanSweep, ProgramId,
};
pub use battle_arena_prizes::{prize_items, ArenaPrizePool};
pub use blender_layout::{
    arrow_layout, arrow_layouts, initial_arrow_angle, initial_arrow_angle_index, slot_players,
    ArrowLayout, BlenderLayoutError, ARROW_SLOT_COUNT, ARROW_START_ANGLES, ARROW_TURN,
    MAX_PARTICIPANTS, MIN_PARTICIPANTS,
};
pub use items::{
    BattleUsage, HoldEffect, ItemData, ItemDisplayData, ItemDisplayTable, ItemTable, ItemType,
    Pocket, ITEMS_COUNT,
};
pub use move_names::MoveNames;
pub use pack::{
    AssetPack, BagAssets, BattlerDirection, BattlerHandle, BirchSpeechHandle, DoorAnimationHandle,
    DoorAnimationRecord, DoorAnimationTable, DoorSize, DoorSound, DoorTableError, EntryKind,
    EvolutionSceneHandle, ImageRef, PackError, PaletteRef, PaletteVariant, PalettedImage,
    PartyMenuBackground, PartyMenuButton, PartyMenuHandle, PartyMenuSlot, PcWallpaperHandle,
    PcWallpaperId, PcWallpaperTile, PokeBallHandle, PokedexGraphicsHandle, StarterChooserHandle,
    StarterPreviewHandle, StarterSpecies, TextPrinterDownArrow, TilesetHandle,
    TrainerBattlerHandle, TrainerPicHandle, WallClockHandle, DOOR_PALETTE_SLOTS,
};
pub use pack::{
    IntroSpeechTable, MomFreshSaveMessage, SightTrainerIntroSpeechTable, StartMenuMessage,
    StartMenuMessageTable, INTRO_SPEECH_COUNT, INTRO_SPEECH_LABELS, MOM_FRESH_SAVE_MESSAGE_LABEL,
    SIGHT_TRAINER_INTRO_COUNT, SIGHT_TRAINER_INTRO_SCRIPTS, START_MENU_MESSAGE_COUNT,
};
pub use palace_prizes::{
    BATTLE_PALACE_EARLY_PRIZES, BATTLE_PALACE_EARLY_PRIZE_COUNT, BATTLE_PALACE_LATE_PRIZES,
    BATTLE_PALACE_LATE_PRIZE_COUNT,
};
pub use petalburg_gym_door_frames::{
    door_frame, door_frames, DoorFrame, DoorFrameError, DOOR_FRAME_COUNT,
};
pub use pokedex::{
    NationalDexNo, PokedexData, PokedexEntry, PokedexError, PokedexOrderKind, PokedexOrders,
    NATIONAL_DEX_COUNT, NATIONAL_DEX_LAST, NATIONAL_DEX_OLD_UNOWN_COUNT,
};
pub use ribbon_descriptions::{
    NormalRibbonId, RibbonDescription, RibbonDescriptionTable, RibbonError, NORMAL_RIBBON_COUNT,
};
pub use roulette_slots::{
    wheel_slot, wheel_slot_at, wheel_slots, GridSquare, RouletteSlot, RouletteSlotError, WheelSlot,
    WHEEL_SLOT_COUNT,
};
pub use roulette_tables::{
    roulette_motion_at, RouletteMotionSettings, RouletteTableError, ShroomishSettings,
    TaillowSettings, ROULETTE_TABLE_COUNT,
};
pub use slot_machine_reel_time::{
    reel_time_number_at, reel_time_strip, ReelTimeError, ReelTimeNumber, REEL_TIME_POSITIONS,
};
pub use slot_machine_reels::{
    initial_position, reel_strip, symbol_at, Reel, ReelSymbol, SlotMachineError, StartKind,
    REEL_COUNT, SYMBOLS_PER_REEL, SYMBOL_COUNT,
};
pub use species::{
    AbilityId, BaseStats, BodyColor, EggGroup, EvYield, GenderRatio, GrowthRate, ItemId, SpeciesId,
    SpeciesTable,
};
pub use species_names::SpeciesNames;
pub use tmhm_learnsets::{is_hm_move, TmHmLearnsets, TmHmSlot};
pub use trainer_hill_prizes::{
    prize_item, prize_list, PrizeListError, PRIZE_LISTS_PER_SET, PRIZE_LIST_LEN, PRIZE_SET_COUNT,
};
pub use trainers::{
    AiFlags, EncounterMusic, TrainerClass, TrainerClassNameTable, TrainerData,
    TrainerDefeatSpeechContext, TrainerDefeatSpeechTable, TrainerId, TrainerMonItemCustomMoves,
    TrainerMonItemDefaultMoves, TrainerMonNoItemCustomMoves, TrainerMonNoItemDefaultMoves,
    TrainerParty, TrainerPicId, TrainerTable, MAX_TRAINER_ITEMS, TRAINERS_COUNT,
    TRAINER_CLASS_NAME_COUNT, TRAINER_CLASS_NAME_ROW_BYTES, TRAINER_DEFEAT_SPEECH_COUNT,
};
pub use tutor_learnsets::{TutorLearnsets, TutorSlot};
pub use type_chart::{Effectiveness, Type, TypeChart};
pub use verdanturf_tent_mons::{
    verdanturf_tent_mon, verdanturf_tent_roster, TentEvSpread, TentHeldItemIndex,
    VerdanturfTentMon, VerdanturfTentMonError, VerdanturfTentSetId, VERDANTURF_TENT_MON_COUNT,
    VERDANTURF_TENT_MON_MOVES,
};
pub use weather_cycles::{
    weather_cycle_stage, WeatherCycle, WeatherCycleError, WEATHER_CYCLE_LENGTH,
};
pub use wild_encounters::{
    FishingEncounters, FishingRod, LandEncounters, MapId, RockSmashEncounters, WaterEncounters,
    WildEncounterHeader, WildEncounterTable, WildPokemon, FISHING_SLOTS, LAND_SLOTS,
    MAP_HEADER_COUNT, ROCK_SMASH_SLOTS, WATER_SLOTS,
};
