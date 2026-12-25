//! Route 103's sight trainers: the per-frame
//! `TRAINER_TYPE_NORMAL` cone check
//! (`pokeemerald/src/trainer_see.c#CheckForTrainersWantingBattle`) and the
//! battle lifecycle at the far end of it. The multi-frame walk-up between
//! the two -- exclamation mark, approach, intro speech -- is the sibling
//! [`super::sight_trainer_approach`] (S-5).
//!
//! # Who owns what
//!
//! **Discovery and mapping are pure.** [`find_sight_trainer`] scans a
//! [`MapRuntime`]'s object events and *reports* what it found; it draws
//! nothing, logs nothing, and mutates nothing. [`SIGHT_TRAINERS`] is the
//! table it maps an object event's `script` name through -- this port's
//! stand-in for the trainer id upstream reads straight out of that script's
//! own bytecode (`ConfigureAndSetUpOneTrainerBattle` ->
//! `BattleSetup_ConfigureTrainerBattle` -> `TrainerBattleLoadArg16`), which
//! this port has no interpreter for.
//!
//! **Everything with a consequence belongs to [`OverworldPhase`].**
//! [`OverworldPhase::begin_sight_trainer_approach_if_seen`] decides whether
//! a frame refuses or starts an approach and says which with a
//! [`SightTrainerOutcome`], not a bare `bool`;
//! [`OverworldPhase::advance_sight_trainer_battle_frame`] drives the fight
//! and records its result; [`SightTrainerLog`] keeps a check that reruns
//! sixty times a second from *saying* so sixty times a second.
//!
//! This is the same trigger-then-driver pair
//! [`super::route103_rival_trigger`] uses, with one structural difference:
//! the rival is an *interaction* trigger (face it, press A), while this one
//! fires on its own, on any ordinary frame, the instant a cone reaches the
//! player -- matching `CheckForTrainersWantingBattle` running unconditionally
//! at the top of `ProcessPlayerFieldInput`, ahead of every other per-frame
//! check.
//!
//! Only `TRAINER_TYPE_NORMAL` is modelled: `_BURIED` (Diglett-style, hidden
//! until spotted) has no object event in this port's bundled data, and
//! upstream's own two disguise/buried reveal stages
//! (`TRSEE_REVEAL_DISGUISE`/`_BURIED`) are unreachable without one.

use assets::trainers::TrainerId;
use assets::{TrainerDefeatSpeechContext, TrainerType};
use engine::event_data::EventData;
use engine::overworld::object_event::{LiveObjectEvent, ObjectEventCollection};
use engine::overworld::{trainer_can_see_player, ConnectedMapData, MapRuntime, PlayerState};
use platform::ButtonState;

use crate::flow::npc_trainer_battle;

use super::connections::MapConnections;
use super::sight_trainer_approach::SightApproach;
use super::{ActiveBattle, OverworldPhase, PartyReserves};

/// `TRAINER_FLAGS_START` (`include/constants/flags.h:1343`): the base of the
/// per-trainer "already fought" flag range `HasTrainerBeenFought` /
/// `SetTrainerFlag` / `GetTrainerFlagFromScriptPointer` all read and write
/// (`src/battle_setup.c:1215-1270`).
///
/// `SetBattledTrainersFlags` (`:1245-1249`), called from
/// `CB2_EndTrainerBattle`'s non-defeat branch, is the only writer, and it is
/// reproduced directly against [`engine::event_data::EventData`]'s ordinary
/// flag range -- the same store a continued save already round-trips, so a
/// win stays won with no bespoke persistence of its own. `id + trainerId`
/// stays well inside that range for every id [`SIGHT_TRAINERS`] uses
/// (`MAX_TRAINERS_COUNT` tops out at `0x85F`, under
/// [`engine::event_data`]'s `FLAGS_COUNT` of `0x960`).
///
/// Unlike the rival (`removeobject`, a hide flag -- the object vanishes), a
/// defeated sight trainer stays standing exactly as upstream leaves it:
/// only the battle stops re-triggering, matching `HasTrainerBeenFought`'s
/// own scope -- it gates `CheckTrainer`, never the object event's spawn.
const TRAINER_FLAGS_START: u16 = 0x500;

/// One row of [`SIGHT_TRAINERS`]: an object event's `script` name, the
/// trainer it fights as, and the speeches it opens and loses with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SightTrainer {
    /// [`assets::ObjectEvent::script`], the key upstream would instead read
    /// a trainer id out of by interpreting (module docs).
    script: &'static str,
    /// The `TRAINER_*` id in `include/constants/opponents.h`.
    id: TrainerId,
    /// This trainer's own `Route103_Text_*Intro`, transcribed from
    /// `data/text/trainers.inc` -- the line `ShowTrainerIntroSpeech` prints
    /// (`data/scripts/trainer_battle.inc:101-104`,
    /// [`super::sight_trainer_approach`]'s own intro stage). `\n`/`\l` are
    /// spelled `\n`/`{L}` for [`crate::authored_message::parse_message`].
    ///
    /// Byte-identical to upstream's own raw strings, terminator aside: all
    /// nine end `$` with no embedded `\p` (`data/text/trainers.inc:72-74`
    /// Daisy, `:83-86` Amy, `:101-103` Liv, `:159-162` Andrew, `:172-174`
    /// Miguel, `:200-202` Pete, `:213-215` Isabelle, `:224-226` Rhett,
    /// `:236-237` Marcos). Before issue #410 this table appended a synthetic
    /// trailing `{P}` to stand in for the script's own
    /// `waitmessage`/`waitbuttonpress` pair; that wait is now
    /// [`crate::overworld::dialog::NpcDialog::with_waitbuttonpress`], applied
    /// by the [`crate::overworld::dialog::NpcDialog::open_at_speed`] the
    /// intro stage opens through, so the text itself carries none of it --
    /// `npc_scripts`' own `MSGBOX_DEFAULT` line took the same migration.
    intro: &'static str,
    /// The defeat speech the script's `trainerbattle_*` names
    /// (`data/maps/Route103/scripts.inc`), printed by the battle's text.
    defeat: TrainerDefeatSpeechContext,
}

/// Every one of Route 103's nine `TRAINER_TYPE_NORMAL` sight trainers, in
/// `data/maps/Route103/map.json`'s own `object_events` order -- cross-checked
/// against `data/maps/Route103/scripts.inc` for the script name,
/// `include/constants/opponents.h` for the numeric id, and
/// `data/text/trainers.inc` for the speech.
///
/// Amy and Liv share `TRAINER_AMY_AND_LIV_1` (`481`): both
/// `Route103_EventScript_Amy` and `_Liv` are `trainerbattle_double
/// TRAINER_AMY_AND_LIV_1` (`scripts.inc:207-230`), not two distinct
/// single-battle ids -- which is also why they can never be *selected*, see
/// [`trainer_data_wants_double_battle`]. Their intro lines still differ, so
/// the speech is keyed by row rather than by id.
#[rustfmt::skip]
const SIGHT_TRAINERS: &[SightTrainer] = &[
    SightTrainer {
        script: "Route103_EventScript_Daisy",
        id: TrainerId(36), // TRAINER_DAISY
        intro: "Did you feel the tug of our\nsoul-soothing fragrance?",
        defeat: TrainerDefeatSpeechContext::Route103Daisy,
    },
    SightTrainer {
        script: "Route103_EventScript_Amy",
        id: TrainerId(481), // TRAINER_AMY_AND_LIV_1 (double)
        intro: "AMY: I'm AMY.\nAnd this is my little sister LIV.{L}We battle together!",
        defeat: TrainerDefeatSpeechContext::Route103Amy,
    },
    SightTrainer {
        script: "Route103_EventScript_Liv",
        id: TrainerId(481), // TRAINER_AMY_AND_LIV_1 (double)
        intro: "LIV: We battle together as one\nteam.",
        defeat: TrainerDefeatSpeechContext::Route103Liv,
    },
    SightTrainer {
        script: "Route103_EventScript_Andrew",
        id: TrainerId(336), // TRAINER_ANDREW
        intro: "Gah! My fishing line's all snarled up!\nI'm getting frustrated and mean!{L}That's it! Battle me!",
        defeat: TrainerDefeatSpeechContext::Route103Andrew,
    },
    SightTrainer {
        script: "Route103_EventScript_Miguel",
        id: TrainerId(293), // TRAINER_MIGUEL_1 (Oran Berry held item)
        intro: "My POKéMON is delightfully adorable!\nDon't be shy--I'll show you!",
        defeat: TrainerDefeatSpeechContext::Route103Miguel,
    },
    SightTrainer {
        script: "Route103_EventScript_Rhett",
        id: TrainerId(703), // TRAINER_RHETT
        intro: "Whoa!\nHow'd you get into a space this small?",
        defeat: TrainerDefeatSpeechContext::Route103Rhett,
    },
    SightTrainer {
        script: "Route103_EventScript_Marcos",
        id: TrainerId(702), // TRAINER_MARCOS
        intro: "Did my guitar's wailing draw you in?",
        defeat: TrainerDefeatSpeechContext::Route103Marcos,
    },
    SightTrainer {
        script: "Route103_EventScript_Isabelle",
        id: TrainerId(736), // TRAINER_ISABELLE
        intro: "Watch where you're going!\nWe're going to crash!",
        defeat: TrainerDefeatSpeechContext::Route103Isabelle,
    },
    SightTrainer {
        script: "Route103_EventScript_Pete",
        id: TrainerId(735), // TRAINER_PETE
        intro: "This sort of distance…\nYou should just swim it!",
        defeat: TrainerDefeatSpeechContext::Route103Pete,
    },
];

/// The [`SIGHT_TRAINERS`] row `script` names, or `None` for any other script
/// -- the honest "no data, no battle" no-op every other unrecognized-script
/// lookup in this crate already takes
/// ([`crate::overworld::npc_scripts::script_text`]'s own module docs).
#[must_use]
fn sight_trainer_for_script(script: &str) -> Option<&'static SightTrainer> {
    SIGHT_TRAINERS.iter().find(|entry| entry.script == script)
}

/// `HasTrainerBeenFought`: whether `trainer_id`'s own
/// [`TRAINER_FLAGS_START`]` + trainerId` is already set.
#[must_use]
fn already_defeated(trainer_id: TrainerId, event_data: &EventData) -> bool {
    event_data
        .flag_get(TRAINER_FLAGS_START + trainer_id.0)
        .unwrap_or(false)
}

/// Whether `trainer_id`'s real extracted party is a double battle
/// (`gTrainers[trainer_id].doubleBattle`) -- Amy & Liv's shared id, and
/// nothing else on this route.
///
/// Upstream's own gate (`GetMonsStateToDoubles_2() !=
/// PLAYER_HAS_TWO_USABLE_MONS`) lets the double battle start once the
/// player's party holds two usable mons. The `battle` crate has no doubles
/// support, so a double-battle trainer is refused whatever the party holds
/// and that gate is not evaluated: with two usable mons upstream starts the
/// fight and this port does not. Both twins' cones are still checked every
/// frame, and the scan continues to the next candidate as `CheckTrainer`'s
/// own `return 0` does; a double-battle cone scanned after a selected single
/// trainer is that trainer's partner, refused with the pair (`begin_sight_trainer_approach_if_seen`).
/// Recorded on the ledger's
/// `data/maps/Route103#Route103_SightTrainers` artifact.
///
/// `false` (proceed to attempt construction, which separately fails closed)
/// for an id [`battle::trainer_data`] does not recognize; unreachable for
/// every id [`SIGHT_TRAINERS`] lists (pinned by this module's own tests).
#[must_use]
fn trainer_data_wants_double_battle(trainer_id: TrainerId) -> bool {
    battle::trainer_data(trainer_id).is_ok_and(|data| data.double_battle)
}

/// What one [`find_sight_trainer`] scan found -- more than just the winner,
/// because the caller's *logging* needs to know whether the player is still
/// standing in any cone at all ([`SightTrainerLog`]).
#[derive(Debug, Default)]
struct SightScan {
    /// The first eligible candidate, in scan order, or `None`: its live
    /// entry (carrying the local ID a later approach keeps) and table row.
    selected: Option<(LiveObjectEvent, &'static SightTrainer)>,
    /// The next eligible candidate after `selected` in scan order, a double-battle row
    /// included: the second trainer upstream's loop collects when the party has two usable
    /// members (`trainer_see.c:197-217`).
    second: Option<&'static SightTrainer>,
    /// Whether *any* not-yet-defeated `TRAINER_TYPE_NORMAL` cone reached the
    /// player this scan, selected or refused. `false` is "the player is
    /// outside every cone", the one fact that resets [`SightTrainerLog`].
    any_cone_reached: bool,
    /// Trainers whose cone reached but whose real party is a double battle
    /// ([`trainer_data_wants_double_battle`]), in scan order.
    doubles_refused: Vec<TrainerId>,
}

/// Scan `objects`' admitted entries, in object-slot order, for the first `TRAINER_TYPE_NORMAL` sight
/// trainer whose cone reaches `player` and who is currently eligible to
/// fight, and for the next eligible one after it ([`SightScan::second`]).
///
/// This is `CheckForTrainersWantingBattle` (`trainer_see.c:191-246`) plus
/// `CheckTrainer` (`:248-299`): the scan order is the live object slot
/// ([`LiveObjectEvent::object_slot`], upstream's `gObjectEvents` index) --
/// not the map's `object_events` declaration order -- an already-defeated
/// trainer is skipped
/// ([`already_defeated`]), and the geometry itself
/// (`GetTrainerApproachDistance` + `CheckPathBetweenTrainerAndPlayer`) lives
/// in [`engine::overworld::trainer_can_see_player`].
///
/// Pure, and draws nothing: every refusal it notices is *reported* to the
/// caller rather than logged here, so the caller's own once-per-cone-entry
/// gate can decide what is worth saying on a check that reruns sixty times a
/// second.
#[must_use]
fn find_sight_trainer(
    objects: &ObjectEventCollection,
    runtime: &MapRuntime<'_>,
    maps: &dyn ConnectedMapData,
    player: &PlayerState,
    event_data: &EventData,
) -> SightScan {
    let mut scan = SightScan::default();
    // `CheckForTrainersWantingBattle` walks `gObjectEvents` by index and skips
    // inactive slots (`trainer_see.c:198-204`), so visit the admitted entries
    // in object-slot order. Declaration order is not that order: an object
    // takes the lowest free slot when it spawns (`GetAvailableObjectEventId`,
    // `event_object_movement.c:1358-1380`). The slots are distinct, so the
    // sort is total.
    let mut slotted: Vec<(usize, &LiveObjectEvent)> = objects
        .entries()
        .filter_map(|live| live.object_slot().map(|slot| (slot, live)))
        .collect();
    slotted.sort_unstable_by_key(|&(slot, _)| slot);
    for (_, live) in slotted {
        let event = live.template();
        if event.trainer_type != TrainerType::Normal {
            continue;
        }
        let Some(entry) = event
            .script
            .and_then(|script| sight_trainer_for_script(script.id()))
        else {
            continue;
        };
        if already_defeated(entry.id, event_data) {
            continue;
        }
        if !trainer_can_see_player(live, objects, runtime, maps, player) {
            continue;
        }
        scan.any_cone_reached = true;
        let double = trainer_data_wants_double_battle(entry.id);
        if double {
            scan.doubles_refused.push(entry.id);
        }
        if scan.selected.is_some() {
            scan.second.get_or_insert(entry);
        } else if !double {
            scan.selected = Some((*live, entry));
        }
    }
    scan
}

/// How many tiles the approaching trainer walks: upstream
/// `InitTrainerApproachTask(trainerObj, approachDistance - 1)`
/// (`trainer_see.c:292`), which stops the trainer on the tile *beside* the
/// player rather than on top of them.
///
/// `GetTrainerApproachDistance` returns the tile distance along the
/// trainer's own facing axis, and it only returns at all when the player is
/// on that axis (that is what [`trainer_can_see_player`] just confirmed), so
/// one of the two deltas is always zero and their sum is that distance. A
/// distance of 1 (already adjacent) walks nothing.
#[must_use]
fn approach_walk_tiles(trainer: (i32, i32), player: (i32, i32)) -> u8 {
    let distance = (trainer.0 - player.0).abs() + (trainer.1 - player.1).abs();
    u8::try_from(distance.saturating_sub(1)).unwrap_or(u8::MAX)
}

/// Which refusals have already been reported since the player was last
/// standing outside every sight cone.
///
/// The sight check has no button gate, so a refusal that cannot resolve
/// itself is re-reached on every one of the sixty frames a second the player
/// spends in that cone -- and sixty identical lines a second is noise, not a
/// diagnostic. Entering a cone reports once, standing in it reports nothing
/// further, and stepping out and back in reports again. The reset is keyed
/// on "no cone reached the player at all" rather than "no candidate was
/// selected", so a refused-but-reaching cone (Amy's) still counts as being
/// inside one.
///
/// Owned by [`OverworldPhase`] rather than by this module `(oop-boundaries,
/// no global mutable state)`, and deliberately the smallest state that is
/// still honest: a *set* of ids rather than "the last one refused", because
/// two cones can overlap on one tile (Amy's and Liv's do) and a single-slot
/// memo would then alternate between them and log both forever.
#[derive(Debug, Default, Clone)]
pub(super) struct SightTrainerLog {
    /// Ids already logged for this cone entry, in first-logged order. At
    /// most one entry per [`SIGHT_TRAINERS`] row, so a [`Vec`] scan is
    /// cheaper than any keyed structure.
    logged: Vec<TrainerId>,
    /// Trainers whose battle could not be built at the end of their approach
    /// ([`OverworldPhase::cancel_sight_handoff`]): not approached again until
    /// the player has left every cone.
    handoff_refused: Vec<TrainerId>,
}

impl SightTrainerLog {
    /// Whether `trainer_id`'s refusal is worth printing right now -- `true`
    /// exactly once per cone entry per trainer.
    fn should_log(&mut self, trainer_id: TrainerId) -> bool {
        if self.logged.contains(&trainer_id) {
            return false;
        }
        self.logged.push(trainer_id);
        true
    }

    /// The player is outside every sight cone: the next entry into any of
    /// them is a new event worth reporting again.
    fn left_every_cone(&mut self) {
        self.logged.clear();
        self.handoff_refused.clear();
    }

    /// Records that `trainer_id`'s battle could not be built at the handoff.
    pub(super) fn refuse_handoff(&mut self, trainer_id: TrainerId) {
        if !self.handoff_refused.contains(&trainer_id) {
            self.handoff_refused.push(trainer_id);
        }
    }

    /// Whether `trainer_id`'s battle already failed to build at a handoff
    /// since the player was last outside every cone.
    fn handoff_was_refused(&self, trainer_id: TrainerId) -> bool {
        self.handoff_refused.contains(&trainer_id)
    }
}

/// What one frame of the sight-trainer chain did to that frame -- the
/// explicit replacement for the `bool` this trigger used to collapse to,
/// which could only say "preempted" and left the *reason* to a comment.
///
/// [`super::step::OverworldPhase::step`] cares about exactly one bit of this
/// ([`Self::owns_frame`]), but the three preempting cases are genuinely
/// different events, and the tests that pin them (and the reader following
/// upstream's `ProcessPlayerFieldInput` short-circuit) need to tell a frame
/// that *started* something from one that merely continued it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SightTrainerOutcome {
    /// Nothing happened: no cone reached the player, or the one that did was
    /// refused (a two-trainer encounter included). The rest of the frame runs as usual -- movement, warps,
    /// encounters and interactions all still get their turn.
    ///
    /// Refusals deliberately do *not* preempt: this check reruns every
    /// single frame with no button gate at all, so freezing movement on a
    /// refusal that can never resolve itself (Miguel's cone, forever) would
    /// be a real soft lock, not the cosmetic one-frame stall a discarded
    /// A-press is elsewhere in this crate.
    Refused,
    /// A cone reached the player and the approach sequence started this
    /// frame ([`super::sight_trainer_approach`]). The frame is preempted.
    ApproachStarted,
    /// An already-running approach advanced by one frame and owns it.
    ApproachAdvanced,
    /// The approach finished and the battle is now
    /// [`OverworldPhase::active_battle`]'s `SightTrainer` variant; from the
    /// next frame on it is the battle driver that owns the frame.
    BattleStarted,
}

impl SightTrainerOutcome {
    /// Whether this outcome consumes the frame --
    /// [`super::step::OverworldPhase::step`]'s early return, the same
    /// short-circuit upstream's `ProcessPlayerFieldInput` performs by
    /// returning `TRUE` before `PlayerStep`.
    pub(super) const fn owns_frame(self) -> bool {
        !matches!(self, Self::Refused)
    }
}

impl OverworldPhase {
    /// Start a Route 103 sight trainer's approach the instant their cone
    /// reaches the player -- the sight-trigger counterpart of
    /// [`super::route103_rival_trigger::OverworldPhase::begin_route103_rival_battle`],
    /// called unconditionally on every ordinary frame
    /// ([`super::step::OverworldPhase::step`]) rather than from a same-frame
    /// interaction token.
    ///
    /// # Admitted here, built when the approach completes
    ///
    /// Upstream builds the party at the *end* of the sequence
    /// (`dotrainerbattle` -> `CB2_InitBattleInternal` ->
    /// `CreateNPCTrainerParty`, after the intro speech), so this method only
    /// *admits* the trainer: it screens the refusals the pre-flight can predict
    /// -- the lead, the trainer's data and name encoding, and every healthy
    /// saved member ([`npc_trainer_battle::preflight_npc_trainer_battle`],
    /// [`OverworldPhase::trainer_party_reserves`]) -- and starts the approach only
    /// for a fight that will start (the battle crate's whole-player-side Trace screen
    /// runs only once the party is built, and is handled at the handoff, below). The party is built by
    /// [`super::sight_trainer_approach`]'s handoff, from the shared stream as it
    /// stands then, so any draw that lands on that stream during the approach
    /// (the per-frame draw of #4413) is part of what the party is built from.
    ///
    /// - **No soft lock.** Every refusal is permanent for as long as the
    ///   player stands there, and the check reruns every frame, so it must
    ///   happen *before* the cutscene, not after a hundred frames of it. The
    ///   construction after the approach re-runs the same screens on the same
    ///   party, which nothing can change in between (the approach owns every frame
    ///   and `START` is refused). Should it be refused anyway, the handoff abandons
    ///   the approach and the trainer is not approached again until the player has
    ///   left every cone ([`SightTrainerLog::refuse_handoff`]).
    /// - **Admission draws nothing.** The party's draws happen at the handoff, so
    ///   a refusal, and every frame spent in a refused cone, leaves the stream
    ///   untouched.
    ///
    /// The lead is deliberately *not* lent here, only observed: it is lent when
    /// the battle actually starts ([`super::sight_trainer_approach`]). A
    /// mid-approach save cannot observe the difference -- `start_menu_may_open`
    /// refuses `START` while an approach is in flight ([`super::start_menu`]'s
    /// gates) -- but it keeps the overworld's party authoritative for every frame
    /// the battle has not yet claimed it.
    ///
    /// # Refusals cost nothing, forever
    ///
    /// This check has **no button gate**, so a cone whose battle cannot be
    /// constructed is re-attempted on every frame the player stands in it.
    /// Building the party first and refusing afterwards therefore leaked
    /// `CreateNPCTrainerParty`'s per-mon OT-id draws sixty times a second
    /// off the same stream the next wild encounter rolls from (issue #264
    /// review, F1). The refusal now happens inside
    /// [`npc_trainer_battle::start_npc_trainer_battle`] itself, ahead of its
    /// first draw -- a fainted-lead check, then
    /// [`battle::ensure_trainer_party_startable`]'s pre-flight for
    /// everything else -- so standing in any Route 103 cone whose battle is
    /// refused leaves the stream byte-identical for as long as the player
    /// cares to stand there.
    ///
    /// Two eligible trainers with two usable party members are refused the same way, ahead of
    /// the lead lookup and every draw: upstream's loop keeps scanning past the first trainer
    /// when `GetMonsStateToDoubles_2` reports two usable members and starts a two-trainer
    /// battle (`trainer_see.c:197-217,228-239`), which this port cannot field. With one usable
    /// member (an egg or a fainted member beside the lead included) the first trainer in scan
    /// order fights alone, as upstream's `break` at `:216` leaves it.
    ///
    /// The walls that remain on this route, each pinned with its exact error
    /// by this module's
    /// `refused_sight_trainers_real_parties_fail_to_construct_for_exactly_these_reasons`:
    ///
    /// - **Six trainers fight**: Daisy, Andrew, Rhett, Marcos, Pete and
    ///   Isabelle carry `NoItemDefaultMoves` parties -- real level-up movesets
    ///   ([`battle::initial_moveset`]) whose every move the engine executes
    ///   and the trainer AI scores.
    /// - **Held items are carried, not dropped**:
    ///   [`crate::flow::npc_trainer_battle`] threads each member's item onto
    ///   its `BattlePokemon`, and the battle crate refuses only an item whose
    ///   effect it does not model ([`battle::ensure_held_item_playable`]).
    ///   Miguel's Skitty holds an Oran Berry, which the battle crate admits,
    ///   and its selected Cute Charm is modelled; a move screen refuses it.
    /// - **Miguel and Amy & Liv** stop on a move the engine does not execute
    ///   (Miguel's Sing) or (for Amy & Liv) a double battle this port does not
    ///   field.
    pub(super) fn begin_sight_trainer_approach_if_seen(&mut self) -> SightTrainerOutcome {
        let runtime = self.scene.runtime();
        let maps = MapConnections::terrain_only(
            &self.connection_pack,
            self.pack_source.clone(),
            self.map_id,
        );
        let scan = find_sight_trainer(
            &self.object_events,
            &runtime,
            &maps,
            &self.player,
            &self.save1.event_data,
        );
        if !scan.any_cone_reached {
            self.sight_trainer_log.left_every_cone();
            return SightTrainerOutcome::Refused;
        }
        for refused in scan.doubles_refused {
            if self.sight_trainer_log.should_log(refused) {
                eprintln!(
                    "sight trainer: trainer {refused:?}'s cone reached the player, but its \
                     real party is a double battle -- this port has no doubles support; \
                     skipping to the next candidate"
                );
            }
        }
        let Some((live, entry)) = scan.selected else {
            return SightTrainerOutcome::Refused;
        };
        if let Some(second) = scan.second {
            if self.party_has_two_usable_members() {
                if self.sight_trainer_log.should_log(entry.id) {
                    eprintln!(
                        "sight trainer: trainers {:?} and {:?} both see the player and the party \
                         has two usable members -- upstream starts a two-trainer battle, which \
                         this port has no doubles support for; refused before any draw",
                        entry.id, second.id
                    );
                }
                return SightTrainerOutcome::Refused;
            }
        }
        let trainer_id = entry.id;
        // `Self::synthetic_sight_trainer`: a constructible party in place of
        // one no listed sight trainer has yet.
        #[cfg(test)]
        let trainer_id = self.synthetic_sight_trainer.unwrap_or(trainer_id);

        self.sight_trainer_battle_outcome = None;
        if self.sight_trainer_log.handoff_was_refused(trainer_id) {
            return SightTrainerOutcome::Refused;
        }
        let first_report = self.sight_trainer_log.should_log(trainer_id);
        if first_report {
            eprintln!(
                "sight trainer: cone reached the player -- approaching as trainer \
                 {trainer_id:?} (issue #264)"
            );
        }

        let Some(lead) = self.lead_for_battle() else {
            if first_report {
                eprintln!("sight trainer: no party mon yet -- no battle to start");
            }
            return SightTrainerOutcome::Refused;
        };
        // The pre-flight refuses a trainer this cone cannot fight before the saved party is
        // inspected, and a healthy saved member that cannot join refuses the fight next. The
        // per-frame retry of a refused cone logs nothing and draws nothing either way. Nothing
        // is built: the party comes from the stream as it stands when the approach ends, and
        // the reserves screened here are read again then.
        let admitted = npc_trainer_battle::preflight_npc_trainer_battle(&lead, trainer_id)
            .and_then(|()| self.trainer_party_reserves(trainer_id).map(drop));
        match admitted {
            Ok(()) => {
                let walk_tiles =
                    approach_walk_tiles(live.state().position(), self.player.position());
                self.sight_approach = Some(SightApproach::new(
                    live.template().local_id,
                    live.carried_from(),
                    walk_tiles,
                    entry.intro,
                    trainer_id,
                    entry.defeat,
                ));
                SightTrainerOutcome::ApproachStarted
            }
            Err(error) => {
                if first_report {
                    eprintln!(
                        "sight trainer: can't start against trainer {trainer_id:?} ({error}) -- \
                         refused before any draw (a held-item party or lead, an unimplemented \
                         moveset, a fainted lead, or a healthy saved member that cannot join)"
                    );
                }
                SightTrainerOutcome::Refused
            }
        }
    }

    /// Whether the saved party holds two usable members (`GetMonsStateToDoubles_2`,
    /// `pokemon.c:4527-4544`), the gate on a second trainer joining the scan. An unsaved
    /// party counts none: its lead is not a saved record.
    fn party_has_two_usable_members(&self) -> bool {
        crate::party::usable_member_count(&self.save1.player_party) >= 2
    }

    /// Play one frame of an in-progress sight-trainer battle (issue #264) --
    /// [`OverworldPhase::advance_active_battle_frame`]'s `SightTrainer` arm,
    /// mirroring
    /// [`super::route103_rival_trigger::OverworldPhase::advance_route103_rival_battle_frame`]'s
    /// shape, with [`TRAINER_FLAGS_START`] in place of a bespoke hide flag on
    /// a win (`SetBattledTrainersFlags`, that constant's own docs) and
    /// `CB2_EndTrainerBattle`'s `IsPlayerDefeated` white-out on a loss.
    pub(super) fn advance_sight_trainer_battle_frame(
        &mut self,
        battle: battle::Battle,
        trainer_id: TrainerId,
        reserves: PartyReserves,
        buttons: ButtonState,
    ) -> Option<ActiveBattle> {
        let mut slot = Some(battle);
        let end = self.advance_trainer_battle(&mut slot, buttons);
        let Some(end) = end else {
            // Ongoing: the whole variant stays, party included.
            return slot.map(|battle| ActiveBattle::SightTrainer {
                battle,
                trainer_id,
                reserves,
            });
        };
        let outcome = end.outcome;
        // Back with the owners before the flags, the white-out or any routing.
        let filed = self.file_trainer_party(end, reserves);
        if let Some(outcome) = outcome {
            eprintln!("sight trainer: ended -- {outcome:?}");
            self.sight_trainer_battle_outcome = Some(outcome);
            if outcome == battle::BattleOutcome::PlayerWon {
                if let Err(error) = self
                    .save1
                    .event_data
                    .flag_set(TRAINER_FLAGS_START + trainer_id.0)
                {
                    eprintln!(
                        "sight trainer: couldn't set trainer {trainer_id:?}'s defeated \
                         flag ({error}) -- it may re-trigger"
                    );
                }
            }
        }
        self.settle_trainer_party(outcome, filed);
        self.return_to_field_after_battle();
        // The slot emptied, an abort included: `trainer_id` goes with the variant.
        None
    }
}

#[cfg(test)]
mod tests;
