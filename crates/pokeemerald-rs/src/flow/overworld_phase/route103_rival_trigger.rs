//! The Route 103 rival battle's overworld trigger (I-5): rival sprite setup
//! on map entry, the A-press interaction that starts the fight, and the
//! per-frame driver -- the reachability half of
//! [`crate::flow::route103_rival`]'s battle construction. Mirrors
//! [`super::first_battle_trigger`]'s shape (module split,
//! doc style, trigger-then-driver pair) with one structural difference: the
//! Route 101 rescue is a *coord-event* trigger (stepping onto a tile), while
//! this one is an *interaction* trigger (facing the rival and pressing A) --
//! [`super::OverworldPhase::interaction_tokens_this_frame`]'s own
//! `InteractionOutcome` split is what keeps this from colliding with Mom's
//! ordinary NPC dialog path.
//!
//! # The upstream chain, and where this cut stops
//!
//! Upstream reaches the fight through `Route103_EventScript_Rival`
//! (`pokeemerald/data/maps/Route103/scripts.inc:19-56`), wired to the
//! rival's own object event (`LOCALID_ROUTE103_RIVAL`, local id 2) by its
//! `script` field, and to `Route103_OnTransition`
//! (`data/maps/Route103/scripts.inc:6-9`) for the sprite it wears:
//!
//! 1. `Route103_OnTransition` calls `Common_EventScript_SetupRivalGfxId`
//!    (`data/scripts/rival_graphics.inc:1-13`): `checkplayergender`, then
//!    `setvar VAR_OBJ_GFX_ID_0, OBJ_EVENT_GFX_RIVAL_MAY_NORMAL` for a male
//!    player or `..._RIVAL_BRENDAN_NORMAL` for a female one -- **ported**,
//!    see [`setup_rival_gfx_id_on_transition`].
//! 2. Facing the rival and pressing A runs `Route103_EventScript_Rival`:
//!    `lockall`, then `checkplayergender` again to pick
//!    `Route103_EventScript_RivalMay`/`_RivalBrendan`. Each opens with a
//!    `msgbox` greeting, `playbgm MUS_ENCOUNTER_{MAY,BRENDAN}`, three
//!    `applymovement`s (`Common_Movement_FacePlayer`/`_ExclamationMark`/`_Delay48`
//!    -- the rival turning, reacting, pausing), another `msgbox` ("Let's
//!    battle!"), then a `switch VAR_STARTER_MON` into one of three
//!    `trainerbattle_no_intro` calls. **Only the fight itself is ported**
//!    ([`begin_route103_rival_battle`]/[`advance_route103_rival_battle_frame`]) --
//!    the cutscene dressing around it (`lockall`/`msgbox`/`playbgm`/
//!    `applymovement`) has no counterpart here (no script engine at all,
//!    the same gap [`crate::flow::first_battle`]'s own module docs describe
//!    for Route 101's rescue cutscene), and is recorded as NOT modelled on
//!    the ledger rather than faked.
//! 3. After the battle (upstream, on a win only --
//!    `trainerbattle_no_intro`'s loss path routes to a whiteout instead of
//!    returning to this script), `Route103_EventScript_AfterMayBattle`/
//!    `Route103_EventScript_AfterBrendanBattle` show a closing `msgbox`, then
//!    `Route103_EventScript_RivalExit` plays a `switch VAR_FACING`
//!    exit-movement cutscene (the ledge-jump out of the player's way,
//!    `playse SE_LEDGE`) into `Route103_EventScript_RivalEnd`
//!    (`scripts.inc:139-149`):
//!
//!    ```text
//!    removeobject LOCALID_ROUTE103_RIVAL
//!    setvar VAR_BIRCH_LAB_STATE, 4
//!    clearflag FLAG_HIDE_LITTLEROOT_TOWN_BIRCHS_LAB_RIVAL
//!    setflag FLAG_DEFEATED_RIVAL_ROUTE103
//!    setvar VAR_OLDALE_RIVAL_STATE, 1
//!    clearflag FLAG_HIDE_OLDALE_TOWN_RIVAL
//!    savebgm MUS_DUMMY
//!    fadedefaultbgm
//!    ```
//!
//!    **Of `RivalEnd`'s own eight lines, only `removeobject`'s real effect
//!    is ported** (the generic trainer-defeated flag below is a *separate*
//!    win effect, from `CB2_EndTrainerBattle` rather than from this
//!    script). `removeobject`
//!    resolves to `RemoveObjectEventByLocalIdAndMap` ->
//!    `RemoveObjectEvent`, whose only *persistent* observable trace is
//!    `FlagSet(GetObjectEventFlagIdByObjectEventId(...))`
//!    (`pokeemerald/src/event_object_movement.c:1389-1397`) -- i.e. setting
//!    the object's own hide flag, `FLAG_HIDE_ROUTE_103_RIVAL`. That one
//!    line is [`advance_route103_rival_battle_frame`]'s job on
//!    [`battle::BattleOutcome::PlayerWon`], together with retiring the live
//!    entry (`RemoveObjectEvent`'s `active = FALSE`, ported as
//!    `ObjectEventCollection::remove_by_local_id`): the object leaves every
//!    position query at once, and the set flag keeps the scheduler from
//!    spawning it again (the hide-flag check at admission, shared with every
//!    other `FLAG_HIDE_*` object event).
//!    The other seven lines are **not** modelled: `VAR_BIRCH_LAB_STATE`,
//!    `FLAG_DEFEATED_RIVAL_ROUTE103`, `VAR_OLDALE_RIVAL_STATE`, and
//!    `FLAG_HIDE_LITTLEROOT_TOWN_BIRCHS_LAB_RIVAL`/`FLAG_HIDE_OLDALE_TOWN_RIVAL`
//!    each only unlock content this port cannot reach yet (Birch's lab
//!    post-battle dialog, Oldale's own rival encounter, the "birch's lab"
//!    world-state machine) -- writing them with nothing downstream to read
//!    them would be dead state, not fidelity. `savebgm`/`fadedefaultbgm`
//!    are audio-only and this port has no music-state stack to restore
//!    into. All recorded on the ledger's `Route103_EventScript_RivalEnd`
//!    coverage, not silently dropped.
//!
//! # The generic trainer-defeated flag
//!
//! A win also sets `TRAINER_FLAGS_START + trainerId`: `CB2_EndTrainerBattle`'s
//! non-defeat branch calls `SetBattledTrainersFlags`
//! (`src/battle_setup.c:1245-1250`, `:1340-1348`) before `RivalEnd` runs.
//!
//! # The loss decision
//!
//! Upstream's `trainerbattle_no_intro` never returns control to
//! `Route103_EventScript_RivalMay`/`Brendan`'s own `goto
//! Route103_EventScript_AfterXBattle` on a loss: `CB2_EndTrainerBattle`'s
//! `IsPlayerDefeated` branch (`src/battle_setup.c:1327-1338`) instead routes
//! to `CB2_WhiteOut`, which halves the player's money, heals the party, and
//! warps to the last-used Pokémon Center -- so `RivalEnd`, and therefore
//! `removeobject`, is simply never reached, and neither is
//! `SetBattledTrainersFlags`, which sits in the non-defeat branch
//! `CB2_EndTrainerBattle` never takes on a loss.
//! [`advance_route103_rival_battle_frame`] reproduces exactly that
//! ordering: set both [`FLAG_HIDE_ROUTE_103_RIVAL`] and
//! [`TRAINER_FLAGS_START`]` + `[`ActiveBattle::Rival`]'s own `trainer_id` on
//! [`battle::BattleOutcome::PlayerWon`] ("The generic trainer-defeated flag"
//! section above, and `RivalEnd`'s own real effect), or call
//! [`super::white_out::OverworldPhase::white_out`] on
//! [`battle::BattleOutcome::PlayerLost`] -- **not both**, mirroring upstream's
//! own exclusive branches (`CB2_EndTrainerBattle`'s `if`/`else if`, module
//! docs). Both flags stay clear on a loss exactly as they do upstream (the
//! branch that would set either is never reached), and the player is not
//! left standing next to the rival: `white_out` warps them back to the last
//! heal location before the frame ends, the same displacement upstream's
//! own white-out produces. If that location names no known map, `white_out`
//! still heals but leaves the player where the battle ended, its own
//! documented fallback.
//!
//! # No fainted lead reaches the fight
//!
//! [`OverworldPhase::begin_route103_rival_battle`] does not screen for a
//! fainted lead, because no modelled path brings one to Route 103.
//! `white_out` heals the lead in the same call that reports a rival or wild
//! loss, and moves the player off Route 103. A lost Route 101 first battle
//! (`CB2_EndFirstBattle` has no `IsPlayerDefeated` branch) is healed by
//! `super::first_battle_conclusion::OverworldPhase::conclude_first_battle`
//! the instant *that* battle reports any outcome (win, loss, or flee) --
//! `Route101_EventScript_BirchsBag`'s own `HealPlayerParty` call, which
//! upstream's `CB2_EndFirstBattle` reaches regardless of how the fight
//! ended (that module's own docs cite the chain). An unmigrated
//! multi-member save's roaming slot-0 and a failed best-effort heal are the
//! documented residual shapes, both refused downstream: a fainted battler
//! still fails closed in [`battle::Battle::new_trainer`]
//! (`battle::BattleError::FaintedBattler`), reached through
//! [`crate::flow::npc_trainer_battle::start_npc_trainer_battle`].
//!
//! `route103_rival_driver_tests::a_lost_route_101_first_battle_still_lets_the_healed_lead_fight_the_rival`
//! pins that the fainted precondition itself cannot arise `(test-ratchet)`.
//! `route103_rival_driver_tests::losing_the_rival_battle_now_heals_halves_money_and_leaves_the_hide_flag_clear`
//! (plus its pack-gated companion
//! `route103_rival_driver_tests::real_pack_losing_the_rival_battle_warps_home_to_the_default_heal_location`)
//! pins the ordinary rival-loss white-out.
//!
//! # RNG stream
//!
//! [`begin_route103_rival_battle`] draws off the phase's one shared stream
//! ([`super::OverworldPhase::rng`]'s own struct docs), exactly like
//! [`super::first_battle_trigger`]'s `begin_first_battle` and
//! [`super::OverworldPhase::begin_wild_battle`] before it -- the trigger
//! check itself draws nothing.

use assets::{
    AssetPack, TrainerClassNameTable, TrainerDefeatSpeechContext, TrainerDefeatSpeechTable,
    TrainerTable,
};
use engine::event_data::EventData;
use engine::save::PlayerGender;
use platform::ButtonState;

use crate::battle_narration::{Trainer, TrainerTextError};
use crate::flow::npc_trainer_battle;
use crate::flow::route103_rival::{self, PlayerStarter, Rival};

use super::{ActiveBattle, OverworldPhase, PartyReserves};

/// `MAP_ROUTE103` -- the only map this trigger, and
/// [`setup_rival_gfx_id_on_transition`], are wired to.
const ROUTE_103: assets::MapId = assets::MapId("MAP_ROUTE103");

/// `Route103_EventScript_Rival` (module docs) -- the rival object event's
/// own `script` field (`local_id` 2, `data/maps/Route103/map.json`). The
/// only script name this trigger recognizes, the same "keyed by symbolic
/// script name, only one entry" shape
/// [`super::first_battle_trigger`]'s own `TRIGGER_SCRIPT` and
/// `crate::overworld::npc_scripts::script_text` use.
const RIVAL_SCRIPT: &str = "Route103_EventScript_Rival";

/// `VAR_OBJ_GFX_ID_0` (`include/constants/vars.h:32`) -- see
/// [`setup_rival_gfx_id_on_transition`] and
/// `crate::overworld::npc`'s own module docs, which read this same id back
/// out on the rendering side. Defined independently here (not imported from
/// `npc`, a different module in a different subtree) the same way
/// `super::first_battle_trigger::VAR_ROUTE101_STATE` is its own module's
/// independent transcription rather than a shared constant.
const VAR_OBJ_GFX_ID_0: u16 = 0x4010;

/// `OBJ_EVENT_GFX_RIVAL_BRENDAN_NORMAL`'s own numeric id
/// (`include/constants/event_objects.h:107`) -- written to
/// [`VAR_OBJ_GFX_ID_0`] for a female player (module docs).
const RIVAL_BRENDAN_NORMAL_GFX_ID: u16 = 100;

/// `OBJ_EVENT_GFX_RIVAL_MAY_NORMAL`'s own numeric id
/// (`include/constants/event_objects.h:112`) -- written to
/// [`VAR_OBJ_GFX_ID_0`] for a male player (module docs).
const RIVAL_MAY_NORMAL_GFX_ID: u16 = 105;

/// `FLAG_HIDE_ROUTE_103_RIVAL` (`include/constants/flags.h:772`) -- the
/// rival object event's own hide flag, and the one write
/// `Route103_EventScript_RivalEnd`'s `removeobject` actually performs
/// (module docs).
const FLAG_HIDE_ROUTE_103_RIVAL: u16 = 0x2D3;

/// `LOCALID_ROUTE103_RIVAL` (`data/maps/Route103/map.json`, `local_id` 2): the object
/// `removeobject` retires.
const RIVAL_LOCAL_ID: u8 = 2;

/// `TRAINER_FLAGS_START` (`include/constants/flags.h:1343`): base of the
/// per-trainer defeated-flag range `SetBattledTrainersFlags` writes
/// (`src/battle_setup.c:1245-1250`); transcribed like [`VAR_OBJ_GFX_ID_0`].
const TRAINER_FLAGS_START: u16 = 0x500;

/// `VAR_STARTER_MON` (`include/constants/vars.h:53`) -- independently
/// transcribed, the same "own transcription, not a shared constant"
/// convention [`VAR_OBJ_GFX_ID_0`]'s own doc comment explains.
/// `super::first_battle_conclusion::OverworldPhase::conclude_first_battle`
/// is this var's one writer (issue #251); [`OverworldPhase::begin_route103_rival_battle`]
/// is its reader here.
const VAR_STARTER_MON: u16 = 0x4023;

/// Port of `Route103_OnTransition`'s `call Common_EventScript_SetupRivalGfxId`
/// (module docs, step 1): on entering Route 103, write the rival's numeric
/// graphics id -- the *opposite* protagonist's -- into `VAR_OBJ_GFX_ID_0`,
/// so `crate::overworld::npc`'s own `OBJ_EVENT_GFX_VAR_0` exception resolves
/// the rival object event to a real sprite instead of leaving it undrawn.
///
/// A targeted port of one effect, the same scope
/// [`super::connections::run_on_transition_map_script`] and
/// [`super::first_battle_trigger::sync_route_101_state_on_entry`] already
/// keep for their own single on-transition effects -- not a script
/// interpreter. `ProfBirch_EventScript_UpdateLocation`, the other half of
/// `Route103_OnTransition` (`call ProfBirch_EventScript_UpdateLocation`), is
/// not modelled: it only ever affects where a *later* Pokédex-rating dialog
/// finds Birch standing, which this port does not render.
///
/// [`PlayerGender::Other`] is upstream's own no-op ([`Rival::for_gender`]'s
/// docs): the var is left untouched, matching
/// `Common_EventScript_SetupRivalGfxId`'s own `checkplayergender` falling
/// through both `goto_if_eq`s to a bare `end`.
///
/// Called at every one of [`OverworldPhase`]'s map-entry points (`Self::new`,
/// `Self::warp_to`, `Self::cross_connection`), gated on `map` being
/// [`ROUTE_103`] so entering any other map is a costless no-op -- the same
/// "called everywhere, gated by map" shape
/// [`super::first_battle_trigger::sync_route_101_state_on_entry`] keeps.
/// `Self::new`'s only production caller spawns the player's bedroom, never
/// Route 103, so it is called there purely for completeness.
///
/// # Panics
///
/// Never in practice: [`VAR_OBJ_GFX_ID_0`] is a transcribed
/// `include/constants/vars.h` literal well inside
/// [`engine::event_data`]'s ordinary var range, the same reasoning
/// `super::first_battle_trigger`'s own `VAR_ROUTE101_STATE` write rests on.
pub(super) fn setup_rival_gfx_id_on_transition(
    map: assets::MapId,
    event_data: &mut EventData,
    gender: PlayerGender,
) {
    if map != ROUTE_103 {
        return;
    }
    let Some(rival) = Rival::for_gender(gender) else {
        return;
    };
    let gfx_id = match rival {
        Rival::Brendan => RIVAL_BRENDAN_NORMAL_GFX_ID,
        Rival::May => RIVAL_MAY_NORMAL_GFX_ID,
    };
    event_data
        .var_set(VAR_OBJ_GFX_ID_0, gfx_id)
        .expect("VAR_OBJ_GFX_ID_0 is an ordinary var id");
}

/// Whether `script` -- the script field of an object event `self.player`
/// currently faces on `map` -- is the Route 103 rival's own interaction
/// trigger (module docs, step 2).
///
/// Any other map reports `false` on the strength of [`ROUTE_103`] alone, so
/// no other bundled map's object event can accidentally match
/// [`RIVAL_SCRIPT`] (none currently does, but the check does not rely on
/// that). [`super::OverworldPhase::find_interaction_outcome`] is the
/// only caller: [`crate::overworld::npc_scripts::script_text`] never
/// recognizes [`RIVAL_SCRIPT`] as a dialog (it is deliberately out of that
/// module's own bounded table), so without this check the rival would
/// simply open no dialog on A -- an easy silent gap this makes into an
/// explicit branch instead.
#[must_use]
pub(super) fn is_rival_trigger(map: assets::MapId, script: &str) -> bool {
    map == ROUTE_103 && script == RIVAL_SCRIPT
}

/// The defeat-speech script context of `rival`: the speech each of
/// `Route103_EventScript_StartMayBattle*` and `..._StartBrendanBattle*` names
/// in its `trainerbattle_no_intro` (`data/maps/Route103/scripts.inc:62`-`:87`).
/// One speech serves a rival's three starter variants, so the starter selects
/// the trainer but not the speech.
const fn rival_defeat_speech(rival: Rival) -> TrainerDefeatSpeechContext {
    match rival {
        Rival::May => TrainerDefeatSpeechContext::Route103May,
        Rival::Brendan => TrainerDefeatSpeechContext::Route103Brendan,
    }
}

/// The rival's narration trainer from the pack's two tables: the class, name,
/// and `{PLAYER}`/`{KUN}`-expanded defeat speech of
/// [`route103_rival::route103_rival_for`]`(rival, starter)`, ready to be the
/// `trainer` of a battle scene (S-6).
///
/// # Errors
///
/// [`TrainerTextError`] for a trainer identity or stream the tables cannot
/// supply.
pub(super) fn route103_rival_narration_trainer_from_tables(
    classes: &TrainerClassNameTable<'_>,
    speeches: &TrainerDefeatSpeechTable<'_>,
    rival: Rival,
    starter: PlayerStarter,
    player_name: &str,
    gender: PlayerGender,
) -> Result<Trainer, TrainerTextError> {
    let data = TrainerTable::new()
        .trainer(route103_rival::route103_rival_for(rival, starter))
        .map_err(|_| TrainerTextError::UnknownTrainer)?;
    Trainer::from_tables(
        classes,
        speeches,
        data.class,
        data.name,
        rival_defeat_speech(rival),
        player_name,
        gender,
    )
}

/// [`route103_rival_narration_trainer_from_tables`] over `pack`'s tables.
///
/// # Errors
///
/// [`TrainerTextError::Pack`] when the pack cannot supply a table, and the
/// errors of [`route103_rival_narration_trainer_from_tables`].
pub(super) fn route103_rival_narration_trainer(
    pack: &AssetPack,
    rival: Rival,
    starter: PlayerStarter,
    player_name: &str,
    gender: PlayerGender,
) -> Result<Trainer, TrainerTextError> {
    route103_rival_narration_trainer_from_tables(
        &pack.trainer_class_names()?,
        &pack.trainer_defeat_speeches()?,
        rival,
        starter,
        player_name,
        gender,
    )
}

impl OverworldPhase {
    /// Start the Route 103 rival battle in [`OverworldPhase::active_battle`]'s
    /// `Rival` variant (module docs, step 2) -- the interaction-trigger
    /// counterpart of
    /// [`super::first_battle_trigger::OverworldPhase::begin_first_battle`],
    /// called the instant [`is_rival_trigger`] fires rather than from a
    /// step landing.
    ///
    /// Derives [`Rival`] from [`OverworldPhase::save2`]'s `player_gender`
    /// (always the *opposite* protagonist, [`Rival::for_gender`]) and
    /// [`PlayerStarter`] from the real `VAR_STARTER_MON`
    /// ([`PlayerStarter::from_var`]) -- issue #251 gives that var a real
    /// write (`super::first_battle_conclusion`), retiring the
    /// species-derived stand-in [`PlayerStarter::from_species`] this method
    /// used before: production always has
    /// [`crate::new_game::PROVISIONAL_STARTER_SPECIES`]'s own encoding
    /// there by the time Route 103 is reachable at all (the rescue chain
    /// runs first).
    ///
    /// Clears [`OverworldPhase::rival_battle_outcome`] first, as
    /// `begin_first_battle` clears its own outcome, so a stale outcome from an
    /// earlier fight can never survive into this one -- including every
    /// early-return path below, which leaves no battle at all.
    ///
    /// No longer screens a fainted lead before building the party (issue
    /// #251 review; module docs' "The loss decision" section). The one
    /// residual state that screen existed for -- a lost Route 101 first
    /// battle leaving a fainted lead standing in the overworld,
    /// `CB2_EndFirstBattle` having no `IsPlayerDefeated` branch to route
    /// through `white_out` -- no longer exists at all:
    /// `super::first_battle_conclusion::OverworldPhase::conclude_first_battle`
    /// now heals the lead in the same frame that battle ends, on every
    /// outcome. See
    /// `super::route103_rival_driver_tests::a_lost_route_101_first_battle_still_lets_the_healed_lead_fight_the_rival`
    /// for the replacement, strictly stronger pin.
    ///
    /// This method lends the same lead the sight
    /// trigger does, off the same overworld state -- so the closed
    /// precondition above applied to `super::sight_trainer_trigger`'s own
    /// caller-side fainted-lead screen exactly as much as it did to this
    /// method's now-retired one. That screen survived here, uninspected,
    /// until issue #347 traced it back to the same #251 healing and
    /// retired it too, moving the actual screen into
    /// [`crate::flow::npc_trainer_battle::start_npc_trainer_battle`] so it
    /// runs unconditionally for both callers rather than depending on each
    /// one remembering to add its own. `battle::Battle::new_trainer` keeps
    /// its own fainted-player check as the backstop, so the flow-level
    /// screen only moves the refusal ahead of the party build's draws.
    pub(super) fn begin_route103_rival_battle(&mut self) {
        self.rival_battle_outcome = None;
        eprintln!(
            "route 103 rival: interaction trigger reached -- starting the scripted rival \
             battle (issue #248)"
        );

        let Some(rival) = Rival::for_gender(self.save2.player_gender) else {
            eprintln!(
                "route 103 rival: player gender {:?} has no opposite-gender rival -- no battle \
                 to start",
                self.save2.player_gender
            );
            return;
        };
        let Some(lead) = self.take_lead_for_battle() else {
            eprintln!("route 103 rival: no party mon yet -- no battle to start");
            return;
        };
        let starter_value = match self.save1.event_data.var_get(VAR_STARTER_MON) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("route 103 rival: couldn't read VAR_STARTER_MON ({error}) -- no battle to start");
                self.restore_lead_battler(lead);
                return;
            }
        };
        let Some(starter) = PlayerStarter::from_var(starter_value) else {
            eprintln!(
                "route 103 rival: VAR_STARTER_MON reads {starter_value}, which names no \
                 PlayerStarter -- no battle to start"
            );
            self.restore_lead_battler(lead);
            return;
        };
        let trainer = route103_rival::route103_rival_for(rival, starter);
        // The saved party behind the lead goes in with it; the start consumes the copies, and
        // the lent originals return through `file_trainer_party`. A healthy saved member that
        // cannot join refuses the fight here, before any draw.
        let (player_reserves, reserves) = match self.trainer_party_reserves(trainer) {
            Ok(party) => party,
            Err(error) => {
                eprintln!("route 103 rival: can't start ({error})");
                self.restore_lead_battler(lead);
                return;
            }
        };
        // Committed only with the battle's text, so a setup the pack rejects draws nothing.
        let mut staged_rng = self.rng.clone();
        match npc_trainer_battle::start_npc_trainer_battle_with_reserves(
            lead.clone(),
            player_reserves,
            trainer,
            &mut staged_rng,
        ) {
            Ok(battle) => {
                let battle = battle.with_player_obedience(self.player_obedience());
                match self.open_trainer_battle_text(&battle, &reserves, |pack, name, gender| {
                    route103_rival_narration_trainer(pack, rival, starter, name, gender)
                }) {
                    Ok(sequence) => {
                        self.battle_sequence = sequence;
                        self.rng = staged_rng;
                    }
                    Err(error) => {
                        eprintln!("route 103 rival: can't play its text ({error})");
                        self.restore_lead_battler(lead);
                        return;
                    }
                }
                self.active_battle = Some(ActiveBattle::Rival {
                    battle,
                    trainer_id: trainer,
                    reserves,
                });
                self.count_trainer_battle_start();
                // Mirrors `begin_first_battle`'s own
                // `RestartWildEncounterImmunitySteps` call
                // (`CB2_StartFirstBattle`-equivalent reasoning): unobservable
                // on Route 103 itself against this port's bundled tables
                // (no wild table is fightable there yet), but kept so the
                // stream of immunity restarts matches every other battle
                // handoff `(behavioral-fidelity)`.
                self.wild.restart_immunity_steps();
            }
            Err(error) => {
                eprintln!("route 103 rival: can't start ({error})");
                self.restore_lead_battler(lead);
            }
        }
    }

    /// Play one frame of an in-progress Route 103 rival battle (issue #248)
    /// -- [`OverworldPhase::advance_active_battle_frame`]'s `Rival` arm,
    /// mirroring
    /// [`super::first_battle_trigger::OverworldPhase::advance_first_battle_frame`]'s
    /// shape, with two additions on [`battle::BattleOutcome::PlayerWon`]: sets
    /// [`FLAG_HIDE_ROUTE_103_RIVAL`] and the fought trainer's
    /// [`TRAINER_FLAGS_START`] flag, on no other outcome -- matching
    /// `CB2_EndTrainerBattle`'s non-defeat/defeat `if`/`else if` split.
    pub(super) fn advance_route103_rival_battle_frame(
        &mut self,
        battle: battle::Battle,
        trainer_id: assets::trainers::TrainerId,
        reserves: PartyReserves,
        buttons: ButtonState,
    ) -> Option<ActiveBattle> {
        self.take_field_lock();
        let mut slot = Some(battle);
        let end = self.advance_trainer_battle(&mut slot, buttons);
        let Some(end) = end else {
            // Ongoing: the whole variant stays, party included.
            return slot.map(|battle| ActiveBattle::Rival {
                battle,
                trainer_id,
                reserves,
            });
        };
        let outcome = end.outcome;
        // Back with the owners before the flags, the white-out or any routing.
        let filed = self.file_trainer_party(end, reserves);
        if let Some(outcome) = outcome {
            eprintln!("route 103 rival: ended -- {outcome:?}");
            self.rival_battle_outcome = Some(outcome);
            if outcome == battle::BattleOutcome::PlayerWon {
                if let Err(error) = self.save1.event_data.flag_set(FLAG_HIDE_ROUTE_103_RIVAL) {
                    eprintln!(
                        "route 103 rival: couldn't set FLAG_HIDE_ROUTE_103_RIVAL ({error}) -- \
                         the rival may remain interactable"
                    );
                }
                // `removeobject` also deactivates the object, and the scheduler does not retire an
                // admitted entry for its flag (`event_object_movement.c:1383-1397`).
                self.object_events.remove_by_local_id(RIVAL_LOCAL_ID);
                if let Err(error) = self
                    .save1
                    .event_data
                    .flag_set(TRAINER_FLAGS_START + trainer_id.0)
                {
                    eprintln!(
                        "route 103 rival: couldn't set trainer {trainer_id:?}'s defeated \
                         flag ({error}) -- it may re-trigger"
                    );
                }
            }
        }
        // `CB2_EndTrainerBattle`'s `IsPlayerDefeated` branch
        // (`src/battle_setup.c:1333-1338`) -> `CB2_WhiteOut`: heal, halve money, warp
        // home, through the `Self::white_out` the wild-battle driver also calls, once
        // the whole party is exhausted (`settle_trainer_party`).
        self.settle_trainer_party(outcome, filed);
        self.return_to_field_after_battle();
        // The battle slot emptied: the whole variant goes with it.
        None
    }
}
