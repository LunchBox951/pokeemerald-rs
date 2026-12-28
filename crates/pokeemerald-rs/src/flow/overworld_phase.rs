//! The overworld-loop phase of the game flow: [`OverworldPhase`], the
//! player movable in a loaded room, with warp processing on step
//! completion. `flow` owns scene *transitions* between
//! title/menu/intro/overworld; this module owns everything the
//! `Overworld` scene state itself does per frame. See [`crate::flow`]'s
//! module docs for the transition diagram this phase slots into.
//!
//! This file keeps [`OverworldPhase`] itself -- its fields and
//! construction ([`OverworldPhase::load`]/[`OverworldPhase::new`])
//! -- and delegates each per-frame concern to a focused sibling module,
//! each contributing its own `impl OverworldPhase` block: [`step`] (input
//! -> movement -> warp/interaction/encounter, [`OverworldPhase::step`]),
//! [`connections`] (warp and map-edge crossing,
//! [`OverworldPhase::warp_to`]/[`OverworldPhase::cross_connection`]),
//! [`wild_battle`] (an in-progress wild battle,
//! [`OverworldPhase::advance_wild_battle_frame`]), [`first_battle_trigger`]
//! (the Route 101 scripted first-battle trigger,
//! [`OverworldPhase::advance_first_battle_frame`]),
//! [`first_battle_conclusion`] (its post-battle heal/var-writes/warp tail,
//! [`OverworldPhase::conclude_first_battle`]), [`route103_rival_trigger`]
//! (the Route 103 rival battle's interaction trigger and rival-sprite
//! setup, [`OverworldPhase::advance_route103_rival_battle_frame`]),
//! [`sight_trainer_trigger`] (Route 103's sight-cone trainers,
//! [`OverworldPhase::advance_sight_trainer_battle_frame`]),
//! [`sight_trainer_approach`] (the cutscene between a sight-cone trigger
//! and the battle it hands off to,
//! [`OverworldPhase::advance_sight_trainer_approach_frame`]), [`frame`]
//! (dialog ticking and frame composition,
//! [`OverworldPhase::compose_frame`]), [`start_menu`] (the field start
//! menu and the save sync behind its `SAVE` action), and [`placement`]
//! (where a continued save puts the player).

use engine::overworld::object_event::ObjectEventCollection;
use engine::overworld::{PlayerState, TilePos, WildEncounterState};
use engine::save::{PlayTimeCounter, SaveBlock1, SaveBlock2, WarpData};
use platform::ButtonState;
use std::cell::OnceCell;

use crate::game_save::SaveLineage;
use crate::new_game;
use crate::overworld::{self, NpcDialog, OverworldScene, OverworldSceneError};
use crate::start_menu::StartMenu;

use self::trainer_party::PartyReserves;
pub(super) use self::wild_battle::WildBattle;

mod animated_door;
mod battle_start_stats;
mod birth_island_rock;
mod connections;
mod escalator_arrival;
mod field_friendship;
mod field_poison;
mod field_repel;
mod first_battle_conclusion;
mod first_battle_trigger;
mod frame;
mod input;
mod interaction;
mod lead_owner;
mod live_battle_text;
mod object_events;
mod placement;
mod play_time;
mod rematch_steps;
mod route103_rival_trigger;
mod saved_objects;
mod sight_trainer_approach;
mod sight_trainer_trigger;
mod start_menu;
mod step;
mod take_item_message;
mod take_mail;
mod trainer_party;
mod white_out;
mod wild_battle;

/// `VAR_ROUTE101_STATE` (`include/constants/vars.h:116`), read here for
/// [`OverworldPhase::from_saved`]'s legacy-save check.
const VAR_ROUTE101_STATE: u16 = 0x4060;

/// The rescue cutscene's `setvar VAR_ROUTE101_STATE, 2` value
/// (`Route101_EventScript_StartBirchRescue`, `scripts.inc:40`). Current
/// code always advances this past `2` once a first battle ends, so a
/// save still holding it is [`OverworldPhase::from_saved`]'s legacy
/// signature.
const ROUTE101_TRIGGER_CONSUMED_STATE: u16 = 2;

/// The party size at or below which [`ROUTE101_TRIGGER_CONSUMED_STATE`]
/// paired with a fainted lead is [`OverworldPhase::from_saved`]'s legacy
/// signature rather than ordinary upstream state.
const LEGACY_FIRST_BATTLE_MAX_PARTY_COUNT: u8 = 1;

/// Why resuming a loaded save into an overworld phase failed.
#[derive(Debug)]
pub(crate) enum ContinueError {
    /// The save's `SaveBlock1::location` does not name any map in the
    /// generated [`assets::MapHeaderTable`]. Upstream's
    /// `Overworld_GetMapHeaderByGroupAndId` (`src/overworld.c:579-582`)
    /// indexes `gMapGroups` unchecked instead, so a bad group/number is
    /// undefined behaviour there; this port fails closed and falls back to
    /// the main menu rather than loading an arbitrary map.
    UnknownLocation {
        /// The save's `mapGroup`.
        map_group: i8,
        /// The save's `mapNum`.
        map_num: i8,
    },
    /// Loading that map's scene out of the asset pack failed.
    Scene(OverworldSceneError),
    /// A `CONTINUE_GAME_WARP` save's `SaveBlock1::continue_game_warp` did not
    /// land: it names no known map, or no position inside the map it names.
    ContinueGameWarp {
        /// The unresolvable `continueGameWarp`.
        destination: WarpData,
    },
}

impl std::fmt::Display for ContinueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownLocation { map_group, map_num } => write!(
                f,
                "continue: the save names map group {map_group}, number {map_num}, \
                 which is not in the map-header table"
            ),
            Self::Scene(err) => write!(f, "continue: {err}"),
            Self::ContinueGameWarp { destination } => write!(
                f,
                "continue: the save's continue-game warp {destination:?} does not land"
            ),
        }
    }
}

impl std::error::Error for ContinueError {}

impl From<OverworldSceneError> for ContinueError {
    fn from(err: OverworldSceneError) -> Self {
        Self::Scene(err)
    }
}

/// Test-only stand-in for [`OverworldPhase::build_start_menu`]'s pack load.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::flow) enum SyntheticStartMenu {
    /// Load the menu from the real pack source, as production does.
    RealPack,
    /// Build [`crate::start_menu::synthetic_start_menu_at`] without a pack.
    Builds,
    /// Fail the build, as a missing or unreadable pack would.
    Fails,
}

/// The battle currently owning the overworld frame, if any: at most one
/// variant is ever set. `Some` freezes the overworld for the frame, the
/// same shape [`Self::dialog`] uses. The rival and sight-trainer variants
/// carry the trainer fought, read at battle end to set its defeated flag.
#[derive(Debug)]
pub(super) enum ActiveBattle {
    /// A random wild encounter.
    Wild(WildBattle),
    /// The Route 101 scripted first battle.
    First(battle::Battle),
    /// The Route 103 rival battle, with the trainer it is fought against.
    Rival {
        battle: battle::Battle,
        trainer_id: assets::trainers::TrainerId,
        reserves: PartyReserves,
    },
    /// A Route 103 sight-trainer battle, with the trainer it is fought
    /// against.
    SightTrainer {
        battle: battle::Battle,
        trainer_id: assets::trainers::TrainerId,
        reserves: PartyReserves,
    },
}

/// A loaded [`OverworldScene`], the [`PlayerState`] it renders, and the
/// [`SaveBlock1`]/[`SaveBlock2`] pair this session persists.
///
/// `save1.pos` is re-synced to the player's tile after every
/// [`OverworldPhase::step`] and `save1.location` on every warp landing
/// ([`OverworldPhase::warp_to`]), so the save/continue path reloads where
/// the player actually stands rather than at map spawn. This pair is what
/// the field start menu's `SAVE` action hands to
/// [`crate::game_save::SaveSlot::store`] (see [`start_menu`]).
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about the save and the frame, not a state machine"
)]
pub(crate) struct OverworldPhase {
    scene: OverworldScene,
    pub(super) player: PlayerState,
    pub(super) map_id: assets::MapId,
    /// Live object events for the current map visit, seeded from the same
    /// resolved events the scene simulates
    /// ([`connections::seed_object_events`]) and replaced by a warp; a
    /// connection crossing instead carries the in-view entries forward beside
    /// the entered map's seeds
    /// ([`ObjectEventCollection::carry_across_connection`]).
    object_events: ObjectEventCollection,
    pub(super) save1: SaveBlock1,
    pub(super) save2: SaveBlock2,
    /// Whether `save2`'s play time advances ([`play_time`]'s module docs).
    play_time: PlayTimeCounter,
    /// Destination latched at step start for warp processing at step
    /// completion; `None` between steps.
    pending_landing: Option<TilePos>,
    /// Tile a stationary turn started on, awaiting its tile-centre
    /// observation once the turn's busy timer drains; `None` otherwise.
    /// Feeds only the wild-encounter gate -- never the positional
    /// coord/warp consumers `pending_landing` feeds.
    pending_turn: Option<TilePos>,
    /// An escalator warp just landed and its arrival's east step is still
    /// due ([`escalator_arrival`]); consumed by the next field frame.
    escalator_arrival_walk: Option<engine::overworld::Direction>,
    /// The tile the arrival's east step is walking onto, until its landing is
    /// consumed: that landing is held movement, not a took-step
    /// ([`escalator_arrival`]).
    escalator_walk_off_landing: Option<TilePos>,
    /// Active NPC dialog. While `Some`, [`OverworldPhase::step`] routes
    /// input to it instead of movement, and
    /// [`OverworldPhase::compose_frame`] draws it over the frame.
    dialog: Option<NpcDialog>,
    /// Tileset animation clock, advanced once per frame by
    /// [`Self::advance_tileset_anim_tick`] and fed to
    /// [`OverworldScene::compose`]. Kept running while [`Self::dialog`] or
    /// an open start menu freezes movement (upstream's
    /// `UpdateTilesetAnimations` runs every `VBlank` regardless of
    /// message-box state), and reset to `0` on a full map load
    /// ([`Self::load`]/[`Self::warp_to`]) or any battle
    /// return ([`Self::return_to_field_after_battle`]),
    /// but *not* on a connection crossing: upstream's seamless
    /// camera transition re-inits only the secondary tileset counter,
    /// which this port does not model.
    tick: u32,
    /// The memoized asset pack [`connections::MapConnections`] reads
    /// landing-tile collision from. Never consulted by anything else;
    /// warps keep their own per-transition loads.
    connection_pack: OnceCell<assets::pack::AssetPack>,
    /// Where every pack load this phase performs after construction
    /// reads from: [`Self::load`]/[`Self::continue_saved_game`]'s own
    /// `source` argument, retained for every later warp, connection
    /// crossing, dialog, and field-start-menu load this phase can trigger,
    /// not just the one that built it.
    pub(super) pack_source: crate::pack_source::PackSource,
    /// This run's single `Random()` stream, owned rather than global
    /// `(oop-boundaries)`. Every encounter roll and the wild battle it
    /// hands off to draw from it in turn, so the sequence is the one
    /// upstream would produce.
    ///
    /// Seeded from the session's [`new_game::RngSeedSource`]: a fresh 16-bit
    /// value in a real session, standing in for the hardware timer
    /// `SeedRngAndSetTrainerId` reads (`pokeemerald/src/main.c:208-214`);
    /// [`new_game::NEW_GAME_RNG_SEED`] (`0`, the boot `gRngValue`, since retail
    /// compiles out the RTC reseed at `main.c:229-236`) in a headless
    /// scenario or test, keeping those runs reproducible -- then advanced by
    /// new-game initialization's single
    /// trainer-ID draw (the id's high half; the low half reuses the raw
    /// seed itself, [`crate::new_game::trainer_id_bytes`]) before
    /// overworld play begins.
    pub(super) rng: engine::rng::Rng,
    /// Per-step encounter bookkeeping: upstream's
    /// `sWildEncounterImmunitySteps`/`sPrevMetatileBehavior`
    /// (`field_control_avatar.c:38-39`). Restarted on every map
    /// transition ([`Self::warp_to`], [`Self::cross_connection`]).
    pub(super) wild: WildEncounterState,
    /// [`Self::wild_table_fightable`]'s memo: the last map screened, keyed on
    /// the map itself so the map change is the invalidation rather than a
    /// call site having to remember to re-screen. It holds the map's table
    /// verdict and the trapping opponents it can roll, nothing about the party.
    pub(super) wild_table_screen: Option<super::wild_encounter::WildTableScreen>,
    /// The refusal [`Self::wild_lead_admissible`] last reported, so the
    /// diagnostic prints once per refusal rather than once per step.
    pub(super) wild_lead_refusal: Option<battle::BattleError>,
    /// The player's lead party mon: its battle-ready form, the saved slot it
    /// was decoded from (`SetBattlePartyIds`'s `gBattlerPartyIndexes[0]`,
    /// `pokeemerald/src/battle_controllers.c:604`), and the backing
    /// record -- what a fired encounter is fought with.
    /// Write-back ([`Self::copy_party_and_objects_to_save`]) and
    /// [`Self::white_out`]'s heal both target the lead's own slot, not always
    /// slot 0.
    ///
    /// `None` means no party at all: the state a bare [`Self::new`] (and
    /// so every `for_test` phase) starts in. While a battle runs, the lead
    /// stays and only its battler is out on loan
    /// ([`Self::take_lead_battler`]). The battle writes the mon back when it
    /// ends, so damage taken persists into the overworld the way
    /// `gPlayerParty[gBattlerPartyIndexes[0]]` does. Private: every caller goes
    /// through [`lead_owner`]'s interface.
    lead: Option<crate::party::LoadedLead>,
    /// Whether [`Self::lead`] is `None` because `save1.player_party[0]`
    /// would not decode, rather than because the slot is genuinely empty.
    ///
    /// Every decode failure sets this the same way -- an unsupported
    /// species, level, or moveset is retained on the same footing as a bad
    /// checksum, because none of them is evidence that the stored bytes
    /// are anything but real player data; they are evidence that this
    /// port cannot yet run them. Set by
    /// [`Self::load_lead_from_save`]'s error arm and cleared
    /// by its other two (empty count, clean decode); diagnostic only, and
    /// never a save-time decision input.
    pub(super) undecodable_lead_retained: bool,
    /// The battle currently being played out, if any -- struct docs on
    /// [`ActiveBattle`]. `Some` freezes the overworld for the frame -- the
    /// same shape [`Self::dialog`] uses -- while
    /// [`Self::advance_active_battle_frame`] drives whichever variant's own
    /// driver: a turn per frame, or the battle's text ([`Self::battle_sequence`]).
    pub(super) active_battle: Option<ActiveBattle>,
    /// The text sequencer of the battle in [`Self::active_battle`], when the
    /// battle plays its text ([`live_battle_text`]), as every production battle
    /// does. A test battle without one resolves a whole turn per frame.
    battle_sequence: Option<crate::flow::battle_sequence::BattleSequence>,
    /// This frame's `IsSEPlaying`, as the audio's owner last reported it
    /// ([`Self::hear_sound_effect`]).
    sound_effect_playing: bool,
    /// Test-only: whether battles play their text; see [`live_battle_text::BattleText`].
    #[cfg(test)]
    pub(in crate::flow) battle_text: live_battle_text::BattleText,
    /// `gDifferentSaveFile` (`pokeemerald/src/new_game.c:55`): whether the
    /// next SAVE must still ask the different-save-file WARNING, instead
    /// of the ordinary already-saved question.
    ///
    /// Cleared unconditionally by any dispatched save attempt, including a
    /// failed or refused one (`SaveDoSaveCallback`,
    /// `src/start_menu.c:1093-1096`), not by a successful one specifically.
    /// A session entered through [`Self::continue_saved_game`] starts it
    /// `false`: it *is* the file on disk. Distinct from
    /// [`Self::new_game_session`], which tracks whether this session's
    /// blocks are a new game's for the session's whole life, not just
    /// until the first overwrite.
    different_save_file: bool,
    /// Whether this session's save blocks are a *new game's* -- true when
    /// the phase was built by [`Self::new`], false when built by
    /// [`Self::from_saved`] (`CONTINUE`). Fixed for the session's whole
    /// life.
    ///
    /// This port defers bytes it does not model to the on-disk image, so a
    /// new game's "replaced adventure" reset has to be reapplied at every
    /// write rather than settled once the way upstream's in-RAM
    /// `NewGameInitData` settles it; this flag is what
    /// [`crate::game_save::SaveLineage`] reads at the store call in
    /// [`start_menu`] to know whether to reapply it.
    new_game_session: bool,
    /// The open field start menu, if any. `Some` freezes the overworld for
    /// the frame, the same shape [`Self::dialog`] and [`Self::active_battle`]
    /// use -- see [`start_menu`] for the gate that decides when `START`
    /// may open one.
    start_menu: Option<StartMenu>,
    /// `sStartMenuCursorPos` (`start_menu.c:83`): the item the menu opens
    /// on next, retained across close/reopen for the session's life --
    /// neither upstream close path resets it. Zero (the port's first item,
    /// BAG) at construction, matching a fresh boot's zeroed EWRAM.
    start_menu_cursor: usize,
    /// The field bag: its retained positions and the fade sequence that
    /// carries the open start menu to the bag screen and back.
    field_bag: start_menu::FieldBag,
    /// Test-only: what [`Self::build_start_menu`] does instead of
    /// [`crate::start_menu::open`]'s real pack load, so an end-to-end
    /// [`Self::step`] test can drive a menu that genuinely opens, or one
    /// that genuinely fails, without depending on a local pack.
    #[cfg(test)]
    pub(in crate::flow) synthetic_start_menu: SyntheticStartMenu,
    /// Test-only: the trainer
    /// [`Self::begin_sight_trainer_approach_if_seen`] builds its battle
    /// against, in place of the scanned object event's own, so a test can
    /// drive a cone that claims its trigger frame through [`Self::step`].
    #[cfg(test)]
    pub(in crate::flow) synthetic_sight_trainer: Option<assets::trainers::TrainerId>,
    /// Test-only: a private stream the object-event scheduler draws from instead of
    /// [`Self::rng`], so a test that pins the field stream's exact state around some other
    /// system (a wild roll, a sight trainer, a first battle) is not moved by the random-facing
    /// NPCs in view ([`Self::with_private_object_event_rng`]); `None` is production's single
    /// shared stream.
    #[cfg(test)]
    pub(in crate::flow) object_event_rng: Option<engine::rng::Rng>,
    /// The terminal result of the most recently completed Route 101
    /// scripted first battle. Cleared when a new attempt starts and set
    /// only when its driver reports a real [`battle::BattleOutcome`], so an
    /// aborted battle remains distinguishable from a completed one after
    /// [`Self::active_battle`]'s `First` arm has emptied either way.
    first_battle_outcome: Option<battle::BattleOutcome>,
    /// [`Self::first_battle_outcome`]'s sibling for [`ActiveBattle::Rival`]:
    /// cleared at trigger time, set only on a real reported outcome.
    rival_battle_outcome: Option<battle::BattleOutcome>,
    /// [`Self::rival_battle_outcome`]'s sibling for
    /// [`ActiveBattle::SightTrainer`]: cleared at trigger time, set only on
    /// a real reported outcome.
    sight_trainer_battle_outcome: Option<battle::BattleOutcome>,
    /// A sight trainer's approach cutscene currently playing out, if any --
    /// the multi-frame sequence between the cone check that started it and
    /// the [`ActiveBattle::SightTrainer`] it ends in
    /// ([`sight_trainer_approach`]). `Some` owns the frame outright, like a
    /// battle does, and is never `Some` at the same time as
    /// [`Self::active_battle`].
    sight_approach: Option<sight_trainer_approach::SightApproach>,
    /// Which sight-trainer refusals have already been logged since the
    /// player last stood outside every sight cone. Purely a logging gate:
    /// it never changes what the trigger decides, only how often it says
    /// so, on a check that reruns every frame with no button gate.
    sight_trainer_log: sight_trainer_trigger::SightTrainerLog,
}

/// `FLAG_BADGE02_GET`, `FLAG_BADGE04_GET`, `FLAG_BADGE06_GET` and
/// `FLAG_BADGE08_GET` (`SYSTEM_FLAGS + 0x8/0xA/0xC/0xE`,
/// `include/constants/flags.h:1360`-`:1366`): the badges `IsMonDisobedient`
/// reads.
const OBEDIENCE_BADGE_FLAGS: [u16; 4] = [0x868, 0x86A, 0x86C, 0x86E];

/// `FLAG_BADGE01/03/05/07_GET` (`SYSTEM_FLAGS + 0x7/0x9/0xB/0xD`,
/// `include/constants/flags.h:1359`-`:1365`): the stat badges.
const STAT_BADGE_FLAGS: [u16; 4] = [0x867, 0x869, 0x86B, 0x86D];

/// Refuses a `scene` whose own map is not `map`, the phase's map: the scene
/// answers every header, event, and collision query the phase makes, so a
/// scene from another room would silently run `map`'s scripts over the wrong
/// grid.
///
/// # Panics
///
/// Panics if `scene.map_id()` differs from `map`.
#[track_caller]
pub(super) fn assert_scene_owns_map(scene: &OverworldScene, map: assets::MapId) {
    assert_eq!(
        scene.map_id(),
        map,
        "the overworld scene belongs to another map than the phase it is given to"
    );
}

impl OverworldPhase {
    /// The player's identity and badge limit for the battle-start boundaries
    /// that hand party members into `battle::Battle`, so traded Pokémon hit
    /// the pre-PP obedience gate (`IsMonDisobedient`,
    /// `src/battle_util.c:3923`-`:4038`).
    ///
    /// It also carries the stat badges; an unreadable flag counts as unearned.
    pub(super) fn player_obedience(&self) -> battle::PlayerObedience {
        battle::PlayerObedience::new(
            u32::from_le_bytes(self.save2.player_trainer_id),
            self.save2.player_name,
            self.read_badge_flags(OBEDIENCE_BADGE_FLAGS),
        )
        .with_stat_badges(self.stat_badges())
    }

    /// The earned stat badges, stamped on the lead and reserves before the
    /// battle is built so the opening Speed comparison sees badge 3
    /// (`src/battle_main.c:3852`-`:3861`, `:4639`-`:4645`).
    pub(super) fn stat_badges(&self) -> battle::BadgeBoosts {
        battle::BadgeBoosts::from_badges(self.read_badge_flags(STAT_BADGE_FLAGS))
    }

    fn read_badge_flags(&self, flags: [u16; 4]) -> [bool; 4] {
        flags.map(|flag| self.save1.event_data.flag_get(flag).unwrap_or(false))
    }

    /// Start a new overworld run from `source`, with `options` carrying the
    /// `SaveBlock2` preferences a NEW GAME over an intact save must inherit
    /// rather than default (module docs on [`Self::new`]).
    ///
    /// # Errors
    ///
    /// Returns an error if the spawn room's scene fails to load.
    #[cfg(test)]
    pub(super) fn load(
        source: crate::pack_source::PackSource,
        options: new_game::NewGameOptions,
        identity: new_game::NewGameIdentity,
    ) -> Result<Self, OverworldSceneError> {
        Self::load_seeded(source, options, identity, new_game::NEW_GAME_RNG_SEED)
    }

    /// [`Self::load`] with the session's RNG `seed` named: the trainer ID's
    /// low half and the start of the field stream
    /// (`SeedRngAndSetTrainerId`, `pokeemerald/src/main.c:208-214`). The
    /// production boundary draws it from
    /// [`new_game::RngSeedSource`]; [`Self::load`] pins
    /// [`new_game::NEW_GAME_RNG_SEED`] for every deterministic test.
    ///
    /// # Errors
    ///
    /// Returns an error if the spawn room's scene fails to load.
    pub(super) fn load_seeded(
        source: crate::pack_source::PackSource,
        options: new_game::NewGameOptions,
        identity: new_game::NewGameIdentity,
        seed: u32,
    ) -> Result<Self, OverworldSceneError> {
        // The identity is committed to the save first; the first scene then
        // loads with that save's event data and the selected avatar, so no
        // male or empty-flag frame is ever composed.
        let (initial_save1, initial_save2) = new_game::init_save_blocks_with_identity(
            &mut engine::rng::Rng::new(seed),
            options,
            identity,
        );
        let arrival = new_game::bedroom_arrival(initial_save2.player_gender);
        let scene = overworld::load_room_from_source(
            &source,
            arrival.map_id,
            initial_save2.player_gender.into(),
            &initial_save1.event_data,
        )?;
        let player = PlayerState::new(arrival.position, arrival.elevation, arrival.facing);
        let mut phase = Self::new(
            scene,
            arrival.map_id,
            player,
            None,
            source,
            options,
            identity,
            seed,
        );
        // The stand-in for the un-ported starter handout: without a lead,
        // every encounter would be rolled and dropped. Deliberately draws
        // nothing from `phase.rng` -- see `new_game::provisional_starter`'s
        // docs.
        let trainer_id = u32::from_le_bytes(phase.save2.player_trainer_id);
        phase.install_fresh_lead(
            new_game::provisional_starter().with_original_trainer_id(trainer_id),
        );
        Ok(phase)
    }

    /// The live `optionsButtonMode` (`SaveBlock2`) the session plays under.
    pub(super) fn button_mode(&self) -> engine::save::ButtonMode {
        self.save2.options_button_mode
    }

    /// `CB2_ContinueSavedGame` (`pokeemerald/src/overworld.c:1705-1754`):
    /// resume play from an already-loaded save pair, at the map and
    /// position the save names. See [`Self::from_saved`] for the facing
    /// and elevation placement derives, and for everything a continue
    /// does not restore.
    ///
    /// # Errors
    ///
    /// [`ContinueError::UnknownLocation`] if the save's location names no
    /// known map; [`ContinueError::Scene`] if that map's scene will not load
    /// (most commonly: no extracted pack); [`ContinueError::ContinueGameWarp`]
    /// if a flagged save's `continue_game_warp` does not land.
    #[cfg(test)]
    pub(super) fn continue_saved_game(
        source: crate::pack_source::PackSource,
        block1: SaveBlock1,
        block2: SaveBlock2,
    ) -> Result<Self, ContinueError> {
        Self::continue_saved_game_seeded(source, block1, block2, new_game::NEW_GAME_RNG_SEED)
    }

    /// [`Self::continue_saved_game`] with the field stream's start `seed`
    /// named, as [`Self::load_seeded`] names a new game's. A save holds no
    /// RNG state, so every continue starts the stream afresh; the production
    /// boundary draws `seed` per continue so two boots do not replay one
    /// stream.
    ///
    /// # Errors
    ///
    /// As [`Self::continue_saved_game`].
    pub(super) fn continue_saved_game_seeded(
        source: crate::pack_source::PackSource,
        block1: SaveBlock1,
        mut block2: SaveBlock2,
        seed: u32,
    ) -> Result<Self, ContinueError> {
        if let Some((warp_map, destination)) = take_continue_game_warp(&block1, &mut block2)? {
            return Self::continue_at_continue_game_warp(
                source,
                block1,
                block2,
                warp_map,
                destination,
                seed,
            );
        }
        let map_id = saved_map_id(block1.location).ok_or(ContinueError::UnknownLocation {
            map_group: block1.location.map_group,
            map_num: block1.location.map_num,
        })?;
        // Loaded with the save's own event data, not a fresh store: a
        // continue does not rerun the map's on-transition script, so a
        // previously set var (e.g. Route 103's rival sprite) must already
        // be here for the first composed frame to resolve it correctly.
        // The scene binds the sprites of the objects the save holds from a neighbouring map too,
        // as a connection crossing's does, or they would stand solid and undrawn.
        let carried = saved_objects::carried_templates(map_id, &block1);
        let scene = overworld::load_room_carrying_from_source(
            &source,
            map_id,
            block2.player_gender.into(),
            &block1.event_data,
            &carried,
        )?;
        let mut phase = Self::from_saved_seeded(scene, map_id, block1, block2, seed);
        // The one production caller: retains the source the scene above
        // actually loaded through, overriding `from_saved`'s inert
        // `Runtime` default, so every later load this phase performs
        // keeps honoring it too.
        phase.pack_source = source;
        Ok(phase)
    }

    /// [`Self::continue_saved_game`] for a flagged save:
    /// `SetWarpDestinationToContinueGameWarp` + `WarpIntoMap`
    /// (`src/overworld.c:1741-1743`) in place of `InitMapFromSavedGame`.
    /// The save's stale `location` need not name a loadable map; the
    /// destination seeds the phase.
    ///
    /// Stages the destination the way `LoadMapFromWarp` enters it -- temp
    /// field data cleared and the on-transition effects run
    /// ([`connections::map_entry_event_data`]) -- and loads its scene
    /// **once**, building the phase directly around it rather than loading
    /// the destination for [`Self::from_saved`] and again for
    /// [`Self::warp_to_saved_location`]. Staging from the save's own event
    /// data instead of the phase's matches that two-load order exactly:
    /// the only event-data write [`Self::from_saved`] makes first,
    /// [`first_battle_trigger::sync_route_101_state_on_entry`], is
    /// idempotent and touches no temp var or on-transition input, and
    /// staging reruns it.
    ///
    /// The flag is already consumed ([`take_continue_game_warp`]), matching
    /// upstream, which clears it before the warp; a refused warp fails the
    /// continue, so the caller's copy of the save, flag still set, is what
    /// stays on disk.
    fn continue_at_continue_game_warp(
        source: crate::pack_source::PackSource,
        block1: SaveBlock1,
        block2: SaveBlock2,
        warp_map: assets::MapId,
        destination: WarpData,
        seed: u32,
    ) -> Result<Self, ContinueError> {
        let refused = ContinueError::ContinueGameWarp { destination };
        if assets::MapHeaderTable::new().header(warp_map).is_err()
            || assets::MapEventsTable::new().resolve(warp_map).is_err()
        {
            return Err(refused);
        }
        let event_data =
            connections::map_entry_event_data(&block1.event_data, warp_map, block2.player_gender);
        let scene = overworld::load_room_from_source(
            &source,
            warp_map,
            block2.player_gender.into(),
            &event_data,
        )?;
        let object_events = connections::seed_object_events(&scene);
        let Some(landing) = connections::saved_location_landing(&scene, destination) else {
            return Err(refused);
        };
        let mut phase = Self::from_saved_seeded(scene, warp_map, block1, block2, seed);
        phase.pack_source = source;
        phase.commit_saved_location_landing(
            warp_map,
            destination,
            landing,
            event_data,
            object_events,
        );
        Ok(phase)
    }

    /// [`Self::continue_saved_game`]'s pack-free core: build the resumed
    /// phase around an already-loaded `scene` for `map_id`, restoring
    /// `block1`/`block2` as this phase's save state.
    ///
    /// Facing falls back to the tile-derived direction ([`saved_facing`]),
    /// the elevation pair to the saved player object's
    /// ([`placement::saved_elevations`]) and, for a save that holds none or
    /// one the landing cell forbids, to the tile's, and elevation to [`new_game::SPAWN_ELEVATION`] when the saved data
    /// will not decode, rather than panicking. Does not rerun the map's
    /// on-transition script, but does run the same on-frame Route 101
    /// update every map-entry point runs
    /// ([`first_battle_trigger::sync_route_101_state_on_entry`]); see the
    /// body for the legacy-save migrations it also applies.
    ///
    /// # Panics
    ///
    /// Panics if `scene` is not `map_id`'s ([`assert_scene_owns_map`]).
    ///
    /// Always builds with [`crate::pack_source::PackSource::Runtime`]:
    /// [`Self::continue_saved_game`] overwrites [`Self::pack_source`]
    /// immediately afterward, so its only other caller -- a test with an
    /// already-decoded `scene` -- is spared an inert parameter.
    #[cfg(test)]
    pub(super) fn from_saved(
        scene: OverworldScene,
        map_id: assets::MapId,
        block1: SaveBlock1,
        block2: SaveBlock2,
    ) -> Self {
        Self::from_saved_seeded(scene, map_id, block1, block2, new_game::NEW_GAME_RNG_SEED)
    }

    /// Heals the fainted lead of a save written before the first battle
    /// concluded with a heal.
    fn heal_legacy_first_battle_lead(&mut self) {
        // A fainted lead with a single-member party still at the
        // trigger-consumed Route 101 state is otherwise unreachable:
        // current code always heals or advances that state once a first
        // battle ends. An ordinary fainted lead with healthy party
        // members behind it is valid state and round-trips untouched.
        let legacy_first_battle_save = self.save1.player_party_count
            <= LEGACY_FIRST_BATTLE_MAX_PARTY_COUNT
            && self
                .save1
                .event_data
                .var_get(VAR_ROUTE101_STATE)
                .is_ok_and(|state| state == ROUTE101_TRIGGER_CONSUMED_STATE);
        if legacy_first_battle_save {
            if let Some(lead) = self.lead_battler_mut() {
                if lead.is_fainted() {
                    eprintln!(
                        "continue: this save predates the first-battle conclusion (issue #251) \
                         and carries a fainted lead -- healing it, as the conclusion now does on \
                         every outcome"
                    );
                    if let Err(error) = lead.heal(&battle::Dex::new()) {
                        eprintln!(
                            "continue: couldn't heal the migrated lead ({error}) -- left as-is"
                        );
                    }
                }
            }
        }
    }

    /// [`Self::from_saved`] starting the field stream from `seed`.
    ///
    /// # Panics
    ///
    /// As [`Self::from_saved`].
    pub(super) fn from_saved_seeded(
        scene: OverworldScene,
        map_id: assets::MapId,
        mut block1: SaveBlock1,
        block2: SaveBlock2,
        seed: u32,
    ) -> Self {
        assert_scene_owns_map(&scene, map_id);
        // A zeroed `last_heal_location` resolves to a real map (group
        // 0/num 0) and would send a white-out to Petalburg at `(0, 0)`
        // instead of home. No writer produces that all-zero value, so it
        // unambiguously identifies a save with no tracked heal location,
        // migrated to the same gender default a fresh game gets.
        if block1.last_heal_location == WarpData::default() {
            let migrated = new_game::default_last_heal_location(block2.player_gender);
            if migrated != block1.last_heal_location {
                eprintln!(
                    "continue: this save predates heal-location tracking (issue #261) -- \
                     adopting the default respawn {migrated:?}"
                );
                block1.last_heal_location = migrated;
            }
        }
        let position = (i32::from(block1.pos.x), i32::from(block1.pos.y));
        let (tile_elevation, tile_facing) = placement::saved_tile_placement(&scene, position);
        let facing = placement::saved_facing(&block1, tile_facing);
        let (elevation, previous_elevation) = placement::saved_elevations(
            &block1,
            placement::saved_cell_elevation(&scene, position),
            tile_elevation,
        );
        // An ordinary continue puts back the objects the save held; only a save without a
        // snapshot of this map seeds the templates (and is admitted below).
        let object_events = saved_objects::restore_or_seed(&scene, map_id, &block1, position);
        let mut phase = Self {
            scene,
            player: PlayerState::with_saved_elevations(
                position,
                elevation,
                previous_elevation,
                facing,
            ),
            map_id,
            object_events,
            save1: block1,
            save2: block2,
            play_time: PlayTimeCounter::new(),
            pending_landing: None,
            pending_turn: None,
            escalator_arrival_walk: None,
            escalator_walk_off_landing: None,
            dialog: None,
            tick: 0,
            connection_pack: OnceCell::new(),
            pack_source: crate::pack_source::PackSource::Runtime,
            // Seeded as `Self::new` seeds a new game's stream. Upstream's
            // continue never reaches the naming screen, its one reseed point
            // on the way to the field, but the title and main menu spend a
            // timing-dependent number of draws first, so no two boots reach
            // the field at one stream position; the port models none of those
            // draws, and a `seed` drawn per continue stands in for them.
            rng: engine::rng::Rng::new(seed),
            wild: WildEncounterState::new(),
            wild_table_screen: None,
            wild_lead_refusal: None,
            lead: None,
            undecodable_lead_retained: false,
            active_battle: None,
            battle_sequence: None,
            sound_effect_playing: false,
            #[cfg(test)]
            battle_text: live_battle_text::BattleText::Skipped,
            different_save_file: false,
            new_game_session: false,
            start_menu: None,
            start_menu_cursor: 0,
            field_bag: start_menu::FieldBag::default(),
            #[cfg(test)]
            synthetic_start_menu: SyntheticStartMenu::RealPack,
            #[cfg(test)]
            synthetic_sight_trainer: None,
            #[cfg(test)]
            object_event_rng: None,
            first_battle_outcome: None,
            rival_battle_outcome: None,
            sight_trainer_battle_outcome: None,
            sight_approach: None,
            sight_trainer_log: sight_trainer_trigger::SightTrainerLog::default(),
        };
        phase.load_lead_from_save();
        phase.heal_legacy_first_battle_lead();
        // A continue reaches the field through ordinary field callbacks,
        // which poll the on-frame map script like any other frame, so this
        // runs here too rather than only on a map transition.
        first_battle_trigger::sync_route_101_state_on_entry(map_id, &mut phase.save1.event_data);
        connections::admit_object_events_at_map_load(
            &mut phase.object_events,
            &phase.player,
            &phase.save1.event_data,
        );
        phase.enter_saved_game();
        phase
    }

    /// Test-only: a phase around an already-built `scene`. `map_id` must
    /// name a real map; a synthetic-grid `scene` is re-labelled as that map
    /// ([`OverworldScene::in_room_for_test`]) so [`Self::step`] queries the
    /// map's header and events, exactly as a loaded scene's own would answer.
    /// The relabel is to the phase's own `map_id`, so the scene always
    /// satisfies [`assert_scene_owns_map`].
    #[cfg(test)]
    pub(super) fn for_test(
        scene: OverworldScene,
        map_id: assets::MapId,
        player: PlayerState,
        dialog: Option<NpcDialog>,
    ) -> Self {
        Self::for_test_with_source(
            scene,
            map_id,
            player,
            dialog,
            crate::pack_source::PackSource::Runtime,
        )
    }

    /// Test-only: [`Self::for_test`] with an explicit `pack_source`, so a
    /// test that later lazy-loads a room, warp, dialog, or connection reads
    /// the pack that source names. Pass [`PackSource::Repo`](crate::pack_source::PackSource::Repo)
    /// to read this checkout's own pack rather than `default_path()`;
    /// [`Self::for_test`] stays on `PackSource::Runtime` for pack-free tests.
    #[cfg(test)]
    pub(super) fn for_test_with_source(
        scene: OverworldScene,
        map_id: assets::MapId,
        player: PlayerState,
        dialog: Option<NpcDialog>,
        pack_source: crate::pack_source::PackSource,
    ) -> Self {
        Self::new(
            scene.in_room_for_test(map_id),
            map_id,
            player,
            dialog,
            pack_source,
            new_game::NewGameOptions::DEFAULT,
            new_game::NewGameIdentity::DEFAULT,
            new_game::NEW_GAME_RNG_SEED,
        )
    }

    /// Test-only: gives the object-event scheduler a private stream, for a test that pins the
    /// field stream's exact state around some other system (a wild roll, a sight trainer, a
    /// first battle) and so must not be moved by the random-facing NPCs in view. The test
    /// then no longer observes the scheduler's own draws.
    #[cfg(test)]
    pub(super) fn with_private_object_event_rng(mut self) -> Self {
        self.object_event_rng = Some(engine::rng::Rng::new(0));
        self
    }

    /// Build a new overworld run. New-game initialization consumes exactly
    /// one RNG draw, for the trainer id's high half -- the low half is the
    /// seed itself, not a second draw
    /// ([`new_game::init_save_blocks`]'s module docs) -- and the advanced
    /// generator remains owned by the phase for all subsequent draws.
    #[expect(
        clippy::too_many_arguments,
        reason = "the scene's own inputs beside the new game's options, identity and seed; both callers name each"
    )]
    fn new(
        scene: OverworldScene,
        map_id: assets::MapId,
        player: PlayerState,
        dialog: Option<NpcDialog>,
        pack_source: crate::pack_source::PackSource,
        options: new_game::NewGameOptions,
        identity: new_game::NewGameIdentity,
        seed: u32,
    ) -> Self {
        assert_scene_owns_map(&scene, map_id);
        let mut rng = engine::rng::Rng::new(seed);
        let (mut save1, save2) =
            new_game::init_save_blocks_with_identity(&mut rng, options, identity);
        connections::run_on_transition_map_script(map_id, &mut save1.event_data);
        first_battle_trigger::sync_route_101_state_on_entry(map_id, &mut save1.event_data);
        route103_rival_trigger::setup_rival_gfx_id_on_transition(
            map_id,
            &mut save1.event_data,
            save2.player_gender,
        );
        let mut object_events = connections::seed_object_events(&scene);
        connections::admit_object_events_at_map_load(
            &mut object_events,
            &player,
            &save1.event_data,
        );
        let mut phase = Self {
            scene,
            player,
            map_id,
            object_events,
            save1,
            save2,
            play_time: PlayTimeCounter::new(),
            pending_landing: None,
            pending_turn: None,
            escalator_arrival_walk: None,
            escalator_walk_off_landing: None,
            dialog,
            tick: 0,
            connection_pack: OnceCell::new(),
            pack_source,
            rng,
            wild: WildEncounterState::new(),
            wild_table_screen: None,
            wild_lead_refusal: None,
            lead: None,
            undecodable_lead_retained: false,
            active_battle: None,
            battle_sequence: None,
            sound_effect_playing: false,
            #[cfg(test)]
            battle_text: live_battle_text::BattleText::Skipped,
            different_save_file: true,
            new_game_session: true,
            start_menu: None,
            start_menu_cursor: 0,
            field_bag: start_menu::FieldBag::default(),
            #[cfg(test)]
            synthetic_start_menu: SyntheticStartMenu::RealPack,
            #[cfg(test)]
            synthetic_sight_trainer: None,
            #[cfg(test)]
            object_event_rng: None,
            first_battle_outcome: None,
            rival_battle_outcome: None,
            sight_trainer_battle_outcome: None,
            sight_approach: None,
            sight_trainer_log: sight_trainer_trigger::SightTrainerLog::default(),
        };
        phase.enter_new_game();
        phase
    }

    /// This run's live [`SaveBlock1`].
    #[must_use]
    pub(crate) const fn save1(&self) -> &SaveBlock1 {
        &self.save1
    }

    /// This run's live [`SaveBlock2`].
    #[must_use]
    pub(crate) const fn save2(&self) -> &SaveBlock2 {
        &self.save2
    }

    /// Whether the scripted Route 101 first battle currently owns the
    /// overworld frame.
    #[must_use]
    pub(crate) const fn is_first_battle_active(&self) -> bool {
        matches!(self.active_battle, Some(ActiveBattle::First(_)))
    }

    /// The terminal result retained after the scripted Route 101 first
    /// battle ends, or `None` before it resolves and after an abort.
    #[must_use]
    pub(crate) const fn first_battle_outcome(&self) -> Option<battle::BattleOutcome> {
        self.first_battle_outcome
    }

    /// Whether a random wild battle currently owns the overworld frame.
    #[must_use]
    pub(crate) const fn is_wild_battle_active(&self) -> bool {
        matches!(self.active_battle, Some(ActiveBattle::Wild(_)))
    }

    /// Whether the Route 103 rival battle currently owns the overworld
    /// frame.
    #[must_use]
    pub(crate) const fn is_rival_battle_active(&self) -> bool {
        matches!(self.active_battle, Some(ActiveBattle::Rival { .. }))
    }

    /// The terminal result retained after the Route 103 rival battle ends,
    /// or `None` before it resolves and after an abort.
    #[must_use]
    pub(crate) const fn rival_battle_outcome(&self) -> Option<battle::BattleOutcome> {
        self.rival_battle_outcome
    }

    /// Whether a Route 103 sight-trainer battle currently owns the overworld
    /// frame.
    #[must_use]
    pub(crate) const fn is_sight_trainer_battle_active(&self) -> bool {
        matches!(self.active_battle, Some(ActiveBattle::SightTrainer { .. }))
    }

    /// The terminal result retained after a Route 103 sight-trainer battle
    /// ends, or `None` before it resolves and after an abort.
    #[must_use]
    pub(crate) const fn sight_trainer_battle_outcome(&self) -> Option<battle::BattleOutcome> {
        self.sight_trainer_battle_outcome
    }

    /// `gDifferentSaveFile`: whether the start menu's SAVE flow shows the
    /// different-file warning. Test-only accessor; production reads the
    /// field directly.
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn different_save_file(&self) -> bool {
        self.different_save_file
    }

    /// [`Self::new_game_session`] as the [`SaveLineage`] read at the one
    /// store call site, in [`start_menu`]'s `PhaseSaveTarget::try_saving_data`.
    #[must_use]
    pub(super) const fn save_lineage(&self) -> SaveLineage {
        if self.new_game_session {
            SaveLineage::NewGame
        } else {
            SaveLineage::Continued
        }
    }

    /// Whether any battle currently owns the phase -- one of the gates
    /// [`Self::start_menu_may_open`] checks, since mid-battle state (the
    /// live combat, consumed RNG draws, borrowed party lead) lives outside
    /// the `SaveBlock`s until the battle's driver finishes it, and a save
    /// taken now would persist the pre-battle overworld instead.
    #[must_use]
    pub(crate) const fn in_battle(&self) -> bool {
        self.active_battle.is_some()
    }

    /// Whether a step is still in flight -- the transit frames themselves,
    /// or a latched [`Self::pending_landing`] whose warp/encounter/
    /// coordinate-event processing [`Self::step`] has not run yet.
    /// [`Self::start_menu_may_open`] checks this too: `save1.pos` is
    /// written at step *start*, so a save taken now would persist the
    /// destination tile while dropping everything landing on it triggers.
    #[must_use]
    pub(crate) const fn mid_step(&self) -> bool {
        self.pending_landing.is_some() || self.player.in_transit()
    }

    /// Whether the player's standing field state closes `FieldGetPlayerInput`'s
    /// button block: a forced landing's tile-centre frame
    /// ([`engine::overworld::PlayerState::field_input_suppressed`]), or a Secret
    /// Base mat sequence, whose spin holds `LockPlayerFieldControls` and whose
    /// jump is never tile-centre or at rest (`field_player_avatar.c:1587-1594,
    /// 1640`, `field_control_avatar.c:95-113`, `overworld.c:1445-1447`).
    #[must_use]
    pub(super) fn field_input_closed(&self) -> bool {
        self.player.field_input_suppressed() || self.player.forced_mat().is_some()
    }

    /// Restart the field's animations on return to the field.
    ///
    /// Every upstream `CB2_ReturnToField` reload runs `InitMapView` ->
    /// `InitTilesetAnimations` (`src/overworld.c:523-530`,
    /// `src/tileset_anims.c:600-616`), zeroing both animation counters, and
    /// `ResumeMap`'s `ResetSpriteData` (`:2134`) destroys every field-effect
    /// sprite, after which the player's respawn places a settled tall-grass
    /// effect again (`ResetObjectEventFldEffData`,
    /// `event_object_movement.c:1799-1802`). The bag's return and
    /// [`Self::return_to_field_after_battle`] call this; a loss's `white_out`
    /// warp has already zeroed `tick` and rebuilt the scene.
    pub(super) fn reinit_field_tileset_animations(&mut self) {
        self.tick = 0;
        self.scene.reset_field_effects();
    }

    /// Restart the field's animations, give every object event a new sprite and reset the
    /// player avatar, as `CB2_ReturnToField` does after a battle (`src/battle_setup.c:602-616,
    /// 950-954,1327-1345`; `src/overworld.c:1961-1971`).
    ///
    /// A loss's `white_out` warp has already loaded the new map's objects, which this
    /// leaves as loaded.
    pub(super) fn return_to_field_after_battle(&mut self) {
        self.reinit_field_tileset_animations();
        self.object_events.recreate_sprites_on_return_to_field();
        self.player.recover_on_return_to_field();
    }

    /// Play one frame of whichever battle currently owns the overworld
    /// frame, if any -- the one place any battle's turn is driven. `buttons`
    /// is this frame's input, which a battle that plays its text answers
    /// prompts with. Returns whether a battle owned this frame.
    pub(super) fn advance_active_battle_frame(&mut self, buttons: ButtonState) -> bool {
        let Some(active) = self.active_battle.take() else {
            return false;
        };
        // `ClearPoisonStepCounter` runs as each battle starts
        // (`battle_setup.c:365-372,930-943`); every battle's frames pass here.
        self.clear_poison_step_counter();
        self.active_battle = match active {
            ActiveBattle::Wild(battle) => self.advance_wild_battle_frame(battle, buttons),
            ActiveBattle::First(battle) => self.advance_first_battle_frame(battle, buttons),
            ActiveBattle::Rival {
                battle,
                trainer_id,
                reserves,
            } => self.advance_route103_rival_battle_frame(battle, trainer_id, reserves, buttons),
            ActiveBattle::SightTrainer {
                battle,
                trainer_id,
                reserves,
            } => self.advance_sight_trainer_battle_frame(battle, trainer_id, reserves, buttons),
        };
        true
    }

    /// Test-only: how many times the live battle's text sequence has run its
    /// engine producer (a turn, or a move-learning decline), or `None` while no
    /// sequence is installed. The sequence is dropped when its battle ends, so
    /// `None` is never a count of zero.
    ///
    /// Unlike the shared RNG, which any frame may draw from, this advances only
    /// when the sequence's gate releases the engine
    /// ([`crate::flow::battle_sequence::BattleSequence::tick`]).
    #[cfg(test)]
    fn battle_engine_advances_for_test(&self) -> Option<usize> {
        self.battle_sequence
            .as_ref()
            .map(crate::flow::battle_sequence::BattleSequence::engine_advances_for_test)
    }
}

/// `UseContinueGameWarp` + `ClearContinueGameWarpStatus`
/// (`src/load_save.c:134-142`, taken at `src/overworld.c:1739-1741`):
/// when `block2` carries `CONTINUE_GAME_WARP`, clears that bit and returns
/// the map and warp `block1.continue_game_warp` names. `None` leaves
/// `block2` untouched: the ordinary `InitMapFromSavedGame` continue.
pub(super) fn take_continue_game_warp(
    block1: &SaveBlock1,
    block2: &mut SaveBlock2,
) -> Result<Option<(assets::MapId, WarpData)>, ContinueError> {
    if !block2.continue_game_warp_pending() {
        return Ok(None);
    }
    let destination = block1.continue_game_warp;
    let map = saved_map_id(destination).ok_or(ContinueError::ContinueGameWarp { destination })?;
    block2.clear_continue_game_warp();
    Ok(Some((map, destination)))
}

/// The map `warp` names, resolved through the generated
/// [`assets::MapHeaderTable`] instead of upstream's unchecked `gMapGroups`
/// double index.
///
/// Takes a bare [`WarpData`] rather than a whole [`SaveBlock1`] so both of
/// `SaveBlock1`'s map-naming fields ([`OverworldPhase::continue_saved_game`]'s
/// `block1.location` and [`OverworldPhase::white_out`]'s
/// `save1.last_heal_location`) can share this one resolver.
///
/// `None` for a negative or unknown group/num: upstream's own
/// `MAP_GROUP`/`MAP_NUM` values are never negative, so a negative here can
/// only come from corrupt save data, which this must not resolve to an
/// arbitrary map.
pub(super) fn saved_map_id(warp: WarpData) -> Option<assets::MapId> {
    let group = u8::try_from(warp.map_group).ok()?;
    let num = u8::try_from(warp.map_num).ok()?;
    Some(
        assets::MapHeaderTable::new()
            .get_by_position(group, num)?
            .id,
    )
}

#[cfg(test)]
mod active_battle_dispatch_tests;
#[cfg(test)]
mod animated_door_elevation_tests;
#[cfg(test)]
mod animation_tick_tests;
#[cfg(test)]
mod battle_start_stats_tests;
#[cfg(test)]
mod bedroom_collision_tests;
#[cfg(test)]
mod birth_island_rock_tests;
#[cfg(test)]
mod connection_live_objects_tests;
#[cfg(test)]
mod connections_tests;
#[cfg(test)]
mod cute_charm_slot_zero_tests;
#[cfg(test)]
mod decoration_tests;
#[cfg(test)]
mod dialog_pacing_tests;
#[cfg(test)]
mod door_sequencing_tests;
/// Continue's active-battler selection ([`party::select_active_battler`])
/// against both battle handoffs and the write-back merge that follows.
#[cfg(test)]
mod fainted_lead_party_tests;
#[cfg(test)]
mod field_friendship_tests;
#[cfg(test)]
mod field_input_ordering_tests;
#[cfg(test)]
mod field_poison_tests;
#[cfg(test)]
mod field_repel_tests;
#[cfg(test)]
mod first_battle_conclusion_tests;
#[cfg(test)]
mod first_battle_trigger_tests;
/// Fixed-facing object events driven by the production frame.
#[cfg(test)]
mod fixed_facing_tests;
#[cfg(test)]
mod forced_landing_field_input_gate_tests;
#[cfg(test)]
mod forced_movement_encounter_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod game_stat_steps_tests;
#[cfg(test)]
mod input_tests;
#[cfg(test)]
mod interaction_tests;
#[cfg(test)]
mod landing_call_arrow_elevation_tests;
/// `crate::overworld::oldale_town_npc_reposition` collision tests reachable
/// from this module; its own unit tests live with that module instead.
#[cfg(test)]
mod lead_owner_tests;
/// The first battle against the real battle text: a turn or the result cannot
/// overtake the text before it.
#[cfg(test)]
mod live_first_battle_tests;
/// The Route 103 trainer battles against the real battle text: the prize, the
/// white-out, a replacement and the result wait on the text before them.
#[cfg(test)]
mod live_trainer_battle_tests;
/// Random and party wild battles against the real battle text: their result
/// and the party's return wait on the last message.
#[cfg(test)]
mod live_wild_battle_tests;
#[cfg(test)]
mod mat_field_input_gate_tests;
#[cfg(test)]
mod mom_faceplayer_tests;
#[cfg(test)]
mod npc_walking_real_pack_tests;
#[cfg(test)]
mod obedience_tests;
#[cfg(test)]
mod oldale_reposition_tests;
/// Wild and scripted first-battle opponents carry the save owner's OT id.
#[cfg(test)]
mod opponent_ot_id_tests;
/// Which frames tick the play-time clock, and how a session enters it.
#[cfg(test)]
mod play_time_tests;
#[cfg(test)]
mod pre_movement_arrow_elevation_tests;
/// Random-facing object events driven by the production frame.
#[cfg(test)]
mod random_facing_tests;
#[cfg(test)]
mod rematch_steps_tests;
#[cfg(test)]
mod route103_rival_driver_tests;
#[cfg(test)]
mod route103_rival_frame_order_tests;
#[cfg(test)]
mod route103_rival_narration_tests;
#[cfg(test)]
mod route103_rival_test_support;
#[cfg(test)]
mod route103_rival_tests;
#[cfg(test)]
mod running_tests;
#[cfg(test)]
mod session_seed_tests;
#[cfg(test)]
mod sight_trainer_tests;
#[cfg(test)]
mod stat_badge_tests;
#[cfg(test)]
mod step_tests;
#[cfg(test)]
mod tall_grass_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod traded_lead_battle_tests;
#[cfg(test)]
mod trainer_party_tests;
#[cfg(test)]
mod warp_tests;
#[cfg(test)]
mod wild_battle_tests;
#[cfg(test)]
mod wild_reserve_roster_tests;

#[cfg(test)]
mod pinned_source_tests {
    use super::*;
    use crate::pack_source::PackSource;
    use engine::overworld::Direction;

    /// The source-aware fixture retains the supplied source, and
    /// `for_test` stays on the runtime resolver. Needs no pack.
    #[test]
    fn for_test_with_source_retains_the_supplied_pack_source() {
        let build = |source| {
            OverworldPhase::for_test_with_source(
                crate::overworld::test_support::synthetic_scene(10, 10),
                assets::MapId("MAP_LITTLEROOT_TOWN"),
                PlayerState::new((1, 1), 3, Direction::North),
                None,
                source,
            )
        };
        assert_eq!(build(PackSource::Repo).pack_source, PackSource::Repo);
        assert_eq!(build(PackSource::Runtime).pack_source, PackSource::Runtime);

        let default = OverworldPhase::for_test(
            crate::overworld::test_support::synthetic_scene(10, 10),
            assets::MapId("MAP_LITTLEROOT_TOWN"),
            PlayerState::new((1, 1), 3, Direction::North),
            None,
        );
        assert_eq!(default.pack_source, PackSource::Runtime);
    }
}

#[cfg(test)]
mod scene_ownership_tests {
    use super::*;
    use engine::overworld::Direction;

    const LITTLEROOT: assets::MapId = assets::MapId("MAP_LITTLEROOT_TOWN");

    /// A synthetic scene still labelled as its default room
    /// (`MAP_ROUTE122`), so it belongs to neither map the tests name.
    fn route_122_scene() -> OverworldScene {
        let scene = crate::overworld::test_support::synthetic_scene(10, 10);
        assert_ne!(
            scene.map_id(),
            LITTLEROOT,
            "fixture precondition: the scene must be another map's"
        );
        scene
    }

    #[test]
    #[should_panic(expected = "belongs to another map than the phase")]
    fn new_refuses_a_scene_owned_by_another_map() {
        let _ = OverworldPhase::new(
            route_122_scene(),
            LITTLEROOT,
            PlayerState::new((1, 1), 3, Direction::North),
            None,
            crate::pack_source::PackSource::Runtime,
            new_game::NewGameOptions::DEFAULT,
            new_game::NewGameIdentity::DEFAULT,
            new_game::NEW_GAME_RNG_SEED,
        );
    }

    #[test]
    #[should_panic(expected = "belongs to another map than the phase")]
    fn from_saved_refuses_a_scene_owned_by_another_map() {
        let _ = OverworldPhase::from_saved(
            route_122_scene(),
            LITTLEROOT,
            SaveBlock1::default(),
            SaveBlock2::default(),
        );
    }

    #[test]
    fn a_scene_relabelled_to_the_phases_map_is_accepted() {
        let scene = route_122_scene().in_room_for_test(LITTLEROOT);
        let saved = OverworldPhase::from_saved(
            scene,
            LITTLEROOT,
            SaveBlock1::default(),
            SaveBlock2::default(),
        );
        assert_eq!(saved.scene.map_id(), saved.map_id);

        let fresh = OverworldPhase::for_test(
            route_122_scene(),
            LITTLEROOT,
            PlayerState::new((1, 1), 3, Direction::North),
            None,
        );
        assert_eq!(fresh.scene.map_id(), fresh.map_id);
    }
}
