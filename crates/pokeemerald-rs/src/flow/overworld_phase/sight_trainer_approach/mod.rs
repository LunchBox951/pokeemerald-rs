//! The sight-trainer approach sequence (S-5): the multi-frame
//! cutscene between [`super::sight_trainer_trigger`]'s cone check and the
//! battle it hands off to -- exclamation mark, walk-up, both parties turning
//! to face each other, the template write-back, and the trainer's intro
//! speech.
//!
//! Ports `Task_RunTrainerSeeFuncList`'s own state list
//! (`pokeemerald/src/trainer_see.c:438-539`) followed by
//! `EventScript_TrainerApproach` -> `EventScript_ShowTrainerIntroMsg`
//! (`data/scripts/trainer_battle.inc:95-110`), which is where upstream's
//! `dotrainerbattle` finally starts the fight. Everything before that
//! handoff is here; the fight itself stays with the trigger module, whose
//! [`crate::flow::overworld_phase::OverworldPhase::advance_sight_trainer_battle_frame`] drives it.
//!
//! # Frames, not pixels
//!
//! This port has no field-effect renderer, so the exclamation-mark icon is
//! modelled by its **timing** rather than drawn: its own sixty-frame
//! animation ([`EXCLAMATION_ICON_FRAMES`]) is spent exactly where upstream
//! spends it. The trainer's walk is committed to the active map's live
//! object-event collection ([`crate::flow::overworld_phase::OverworldPhase::object_events`]) a tile at a
//! time, sixteen frames per tile ([`WALK_FRAMES_PER_TILE`]), with its tile,
//! facing, movement type and template write-back all really updated *there*
//! -- the [`SightApproach`] holds only the entry's local ID -- so the stopped
//! trainer is what collision, sight and rendering see once the battle
//! returns. Each tile holds a normal walk action
//! ([`ObjectEventState::begin_normal_walk`]), so the NPC renderer draws the
//! sprite sliding in from its source tile through the `Go*` walking cells.
//! The named gap is the icon, which is not drawn.
//! Behavioral fidelity first: a sequence that takes the right number of
//! frames and leaves the right state behind is worth more than one that
//! animates but mistimes the handoff.
//!
//! The write-back is to the in-memory collection of the loaded map only;
//! nothing here claims it survives a map reload or a save/continue (a reseed
//! restores the authored templates).
//!
//! # What is not modelled
//!
//! - **Two approaching trainers.** `gNoOfApproachingTrainers` /
//!   `TryPrepareSecondApproachingTrainer` (`trainer_see.c:666-687`) run this whole sequence a
//!   second time for the second trainer of a two-trainer battle. That pair is reachable on
//!   Route 103: with two usable party members, Rhett and Marcos both see `(67, 7)`, and
//!   `CheckForTrainersWantingBattle` keeps scanning past the first trainer
//!   (`trainer_see.c:197-217`). The battle crate has no doubles, so
//!   [`super::sight_trainer_trigger`] refuses that encounter before any approach starts; the
//!   sequence here therefore only ever runs for a lone trainer. With one usable member the
//!   scan stops at the first trainer, who approaches and fights alone as upstream does.
//! - **The disguise/buried reveal stages** (`TRSEE_REVEAL_DISGUISE`,
//!   `TRSEE_REVEAL_BURIED`), for the same reason the trigger module gives:
//!   only `TRAINER_TYPE_NORMAL` object events exist in this port's bundled
//!   data.
//! - **`FreezeObjectEvents`/`LockPlayerFieldControls`.** The approach owns
//!   every frame it runs on ([`super::sight_trainer_trigger::SightTrainerOutcome::owns_frame`]), which is
//!   the observable half of both; every other object event is frozen with it, and the
//!   approaching trainer finishes a step already in flight before the icon, as a patrolling
//!   trainer can be mid-step when it sees the player. The one control this port's own lock does not reach -- the
//!   start menu -- is [`super::start_menu`]'s to gate, not this module's.
//!   the loaded lead is therefore left in place until the
//!   battle actually starts, so a save taken mid-approach persists an honest
//!   pre-battle overworld and simply replays the approach on reload.

use assets::trainers::TrainerId;
use assets::TrainerDefeatSpeechContext;
use engine::overworld::{
    trainer_facing_movement_type, Direction, ObjectEventState, TilePos, WALK_FRAMES_PER_TILE,
};

/// How long the exclamation-mark icon animates, in frames:
/// `sSpriteAnim_Icons1`'s single `ANIMCMD_FRAME(0, 60)`
/// (`trainer_see.c:150-154`). The icon outlives it by
/// [`EXCLAMATION_DISPATCH_FRAMES`]. The frames *before* the icon are not
/// rounded away either: [`ApproachStage::LockHandoff`].
const EXCLAMATION_ICON_FRAMES: u8 = 60;

/// Frames between the icon's last animation frame and the first walked tile:
/// `ANIMCMD_END` dispatch, the sprite callback's removal, then the trainer
/// task observing it (`sprite.c:943-965`; `trainer_see.c:745-752`, `:438-448`).
const EXCLAMATION_DISPATCH_FRAMES: u8 = 3;

/// Non-icon frames of [`ApproachStage::LockHandoff`] for a player standing
/// still on the trigger frame: `lockfortrainer`'s freeze task and native poll
/// (`event_object_lock.c:130-146,193-203`, `script.c:80-87`).
const LOCK_HANDOFF_FRAMES_AT_REST: u8 = 1;

/// The same, counted from the frame an in-flight step drains on: the freeze
/// task only sees the player standing still a frame later
/// (`field_player_avatar.c:901-917`, `overworld.c:1438-1469`).
const LOCK_HANDOFF_FRAMES_AFTER_DRAIN: u8 = 2;

/// Which part of the sequence the approach is currently in -- upstream's
/// `sTrainerSeeFuncList` (`trainer_see.c:89-104`) minus the two reveal
/// stages. `TRSEE_EXCLAMATION`/`_EXCLAMATION_WAIT` and
/// `TRSEE_MOVE_TO_PLAYER`'s own per-tile do/wait pair are collapsed into one
/// counting state each (this port counts the frames itself rather than
/// polling a sprite that does not exist); `TRSEE_PLAYER_FACE` and
/// `_PLAYER_FACE_WAIT` stay two ([`Self::PlayerFacesTrainer`],
/// [`Self::PlayerFaceWait`] -- that variant's own docs say why).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApproachStage {
    /// `EventScript_TrainerApproach`'s `lockfortrainer` half
    /// (`trainer_battle.inc:1-7`): `Task_FreezeObjectAndPlayer` and the
    /// script's native poll on it, which spend frames before
    /// `DoTrainerApproach` may start the icon. No icon frame is spent here.
    LockHandoff {
        /// Handoff frames still to spend; reset while the player's step is
        /// still in flight.
        frames_left: u8,
    },
    /// `TRSEE_EXCLAMATION`/`_EXCLAMATION_WAIT`: the icon is up and the
    /// trainer is standing still under it, until the task sees it removed.
    ExclamationIcon {
        /// Frames of icon animation and dispatch still to run.
        frames_left: u8,
    },
    /// `TRSEE_MOVE_TO_PLAYER`: walking the `approachDistance - 1` tiles
    /// `InitTrainerApproachTask` was given.
    WalkUp {
        /// Tiles still to start *after* the one currently being walked.
        tiles_left: u8,
        /// Frames left in the tile currently being walked. The tile itself
        /// is already committed, and the trainer holds the walk action that
        /// draws it ([`ObjectEventState::begin_normal_walk`]).
        frames_left: u8,
    },
    /// `TRSEE_PLAYER_FACE`: the trainer has stopped and turned to the
    /// player; this frame writes its movement type and template back and
    /// turns the player around to meet it.
    PlayerFacesTrainer,
    /// `TRSEE_PLAYER_FACE_WAIT`: the one frame `WaitPlayerFaceApproachingTrainer`
    /// spends before it may `SwitchTaskToFollowupFunc` (`trainer_see.c:531-539`),
    /// so the intro speech cannot open on the same frame the player turns.
    /// [`engine::overworld::PlayerState::face`] has nothing left to poll --
    /// it already wrote both directions synchronously -- so this stage
    /// exists only to spend that frame boundary.
    PlayerFaceWait,
    /// `Task_EndTrainerApproach` (`trainer_see.c:655-664`): the followup task
    /// first dispatches a frame after `SwitchTaskToFollowupFunc`
    /// (`task.c:148-153`, `task.c:110-122`) and enables the script after that
    /// frame's script pass (`overworld.c:1465-1470`), so the speech opens one
    /// frame after this stage.
    EndTrainerApproach,
    /// `EventScript_ShowTrainerIntroMsg`: `special ShowTrainerIntroSpeech`,
    /// `waitmessage`, `waitbuttonpress`
    /// (`data/scripts/trainer_battle.inc:101-107`).
    IntroMessage {
        /// Whether the message box has been opened yet -- the first frame in
        /// this stage opens it, every later one ticks it.
        opened: bool,
    },
    /// `dotrainerbattle` (`trainer_battle.inc:110`): `waitbuttonpress`
    /// returned on the previous frame's script pass, so the bytecode after it
    /// runs now (`script.c:80-87`), the intro box still up.
    BattleHandoff,
}

/// One sight trainer's in-progress approach: which live object event is being
/// walked, the speech it will give, and which trainer's fight waits at the end of it.
///
/// Owned by [`crate::flow::overworld_phase::OverworldPhase`] (one field, `Option`-shaped, exactly like the
/// battles it hands off to), constructed by
/// [`crate::flow::overworld_phase::OverworldPhase::begin_sight_trainer_approach_if_seen`], and driven one
/// frame at a time by
/// [`crate::flow::overworld_phase::OverworldPhase::advance_sight_trainer_approach_frame`].
///
/// No battle is built yet. The trigger admits the trainer with the per-member pre-flight
/// screens, and the party is built at the handoff from the shared stream as it stands then --
/// upstream's `CreateNPCTrainerParty` runs after the intro speech (see that trigger method's
/// own docs). The handoff can still be refused, by the battle crate's whole-player-side Trace
/// screen, which the pre-flight cannot run, or by battle text the pack cannot supply; the
/// approach is then abandoned
/// ([`crate::flow::overworld_phase::OverworldPhase::cancel_sight_handoff`]).
#[derive(Debug)]
pub(super) struct SightApproach {
    /// The local ID of the live collection entry that was selected: every
    /// walk, turn and write-back of this approach lands on that entry
    /// ([`crate::flow::overworld_phase::OverworldPhase::object_events`]), so the stopped trainer
    /// outlives the approach. A local id names an object only within its own
    /// map, so it resolves together with [`Self::carried_from`].
    local_id: u8,
    /// The map a connection crossing carried the selected entry out of, if it
    /// did ([`engine::overworld::object_event::LiveObjectEvent::carried_from`]).
    /// With `local_id` it is the entry's identity
    /// (`GetObjectEventIdByLocalIdAndMap`, `event_object_movement.c:1263-1285`),
    /// so a namesake of the entered map is never the one that walks.
    carried_from: Option<assets::MapId>,
    /// `InitTrainerApproachTask`'s `range` argument, `approachDistance - 1`
    /// -- how many tiles the trainer walks in total.
    walk_tiles: u8,
    /// This trainer's own intro speech, in
    /// [`crate::authored_message::parse_message`]'s authored form.
    intro: &'static str,
    /// Which trainer the fight at the end of the approach is against: the party built at the
    /// handoff, and the defeated flag
    /// [`crate::flow::overworld_phase::OverworldPhase::advance_sight_trainer_battle_frame`] sets on a win.
    trainer_id: TrainerId,
    /// The script context naming this trainer's defeat speech, which the battle's text
    /// prints. One trainer id can carry several speeches, so it travels with the approach.
    defeat_speech: TrainerDefeatSpeechContext,
    /// Where in the sequence this approach currently is.
    stage: ApproachStage,
}

impl SightApproach {
    /// Start `trainer`'s approach: the icon goes up once the player stands
    /// still (`TrainerExclamationMark`'s `FieldEffectStart`, gated behind
    /// `lockfortrainer` -- [`crate::flow::overworld_phase::OverworldPhase`]'s driver holds the countdown
    /// while a step is in flight) and the walk-up begins when it comes down.
    pub(super) const fn new(
        local_id: u8,
        carried_from: Option<assets::MapId>,
        walk_tiles: u8,
        intro: &'static str,
        trainer_id: TrainerId,
        defeat_speech: TrainerDefeatSpeechContext,
    ) -> Self {
        Self {
            local_id,
            carried_from,
            walk_tiles,
            intro,
            trainer_id,
            defeat_speech,
            stage: ApproachStage::LockHandoff {
                frames_left: LOCK_HANDOFF_FRAMES_AT_REST,
            },
        }
    }

    /// The local ID of the live collection entry this approach is for.
    #[cfg(test)]
    pub(super) const fn local_id(&self) -> u8 {
        self.local_id
    }

    /// The map the live collection entry this approach is for was carried
    /// out of, if a connection crossing carried it.
    #[cfg(test)]
    pub(super) const fn carried_from(&self) -> Option<assets::MapId> {
        self.carried_from
    }

    /// Test-only: jump straight to the intro message's
    /// `waitmessage`/`waitbuttonpress` half, as though the box had already
    /// been opened.
    ///
    /// [`NpcDialog::open_at_speed`] reads the extracted asset pack, which CI
    /// does not have, so the *handshake* (the battle waits for the box, the
    /// box waits for the player) would otherwise only ever be exercised on a
    /// developer machine. A test that puts the box there itself -- with
    /// [`crate::overworld::dialog::synthetic_dialog`], the same seam
    /// `step_tests`' own dialog-freeze tests use -- pins it everywhere.
    #[cfg(test)]
    pub(super) const fn skip_to_open_intro_message(&mut self) {
        self.stage = ApproachStage::IntroMessage { opened: true };
    }

    /// The `(carried_from, local_id)` of the approaching trainer while the lock handoff waits
    /// on it: `FreezeForApproachingTrainers` leaves it unfrozen until its in-flight step ends
    /// (`event_object_lock.c:130-147`), so the scheduler lets that step finish. The walk-up and
    /// the icon drive the trainer themselves.
    pub(in crate::flow::overworld_phase) fn trainer_finishing_step(
        &self,
    ) -> Option<(Option<assets::MapId>, u8)> {
        matches!(self.stage, ApproachStage::LockHandoff { .. })
            .then_some((self.carried_from, self.local_id))
    }

    /// Spend one frame of [`ApproachStage::LockHandoff`]. `player_was_moving`
    /// is whether the player's step, or the approaching trainer's, was still in flight *before*
    /// this frame's animation ran: the freeze task polls the state the previous frame left,
    /// so the frame a step drains on is still a moving frame -- the trigger
    /// frame included, which [`crate::flow::overworld_phase::OverworldPhase::step`] reports itself.
    pub(super) fn advance_lock_handoff(&mut self, player_was_moving: bool) {
        let ApproachStage::LockHandoff { frames_left } = self.stage else {
            return;
        };
        let frames_left = if player_was_moving {
            LOCK_HANDOFF_FRAMES_AFTER_DRAIN
        } else {
            frames_left - 1
        };
        self.stage = if frames_left == 0 {
            ApproachStage::ExclamationIcon {
                frames_left: EXCLAMATION_ICON_FRAMES + EXCLAMATION_DISPATCH_FRAMES,
            }
        } else {
            ApproachStage::LockHandoff { frames_left }
        };
    }

    /// `TrainerExclamationMark` re-faces the trainer, settling its previous tile
    /// (`trainer_see.c:465-466`; `event_object_movement.c:5048-5068,2162-2165`).
    pub(super) fn exclamation_mark(trainer: &mut ObjectEventState) {
        trainer.face_in_place();
    }

    /// Spend one frame of the icon or the walk-up
    /// (`WaitTrainerExclamationMark`, `TrainerMoveToPlayer`).
    ///
    /// Stage changes happen *within* the frame that earns them, matching
    /// `Task_RunTrainerSeeFuncList`'s own
    /// `while (sTrainerSeeFuncList[task->tFuncId](...))` chaining
    /// (`trainer_see.c:438-448`): the frame the task sees the icon removed
    /// is also the frame the first walked tile is committed on, and
    /// the frame the last tile's animation ends on is also the frame the
    /// trainer turns to the player.
    ///
    /// `settle` is the finish-step elevation update
    /// (`DoGroundEffects_OnFinishStep`, `event_object_movement.c:8119-8132`), which the driver
    /// supplies because only the scene holds the cell grid. It runs as each walked tile ends,
    /// after the trainer's previous tile is settled and before the next tile begins: upstream
    /// finishes a tile in `AnimateSprites` and starts the next one only on the following
    /// frame's trainer-see task (`trainer_see.c:490-505`), so each intermediate tile reads
    /// `(dest, dest)` ahead of the next tile's begin-step update. This port chains both into
    /// one frame, so the next tile's begin must not run ahead of it.
    fn advance_movement(
        &mut self,
        trainer: &mut ObjectEventState,
        player_position: TilePos,
        mut settle: impl FnMut(&mut ObjectEventState),
    ) {
        match self.stage {
            ApproachStage::ExclamationIcon { frames_left } => {
                let frames_left = frames_left.saturating_sub(1);
                if frames_left == 0 {
                    self.begin_walk_up(trainer, player_position);
                } else {
                    self.stage = ApproachStage::ExclamationIcon { frames_left };
                }
            }
            ApproachStage::WalkUp {
                tiles_left,
                frames_left,
            } => {
                if frames_left > 0 {
                    trainer.advance_step();
                    let frames_left = frames_left - 1;
                    self.stage = ApproachStage::WalkUp {
                        tiles_left,
                        frames_left,
                    };
                } else {
                    settle(trainer);
                    if tiles_left > 0 {
                        self.begin_tile(trainer, tiles_left - 1);
                    } else {
                        self.face_player(trainer, player_position);
                    }
                }
            }
            // Driven by `OverworldPhase`, which owns the player and the
            // message box this module's later stages touch; the handoff is
            // driven by `advance_lock_handoff`.
            ApproachStage::LockHandoff { .. }
            | ApproachStage::PlayerFacesTrainer
            | ApproachStage::PlayerFaceWait
            | ApproachStage::EndTrainerApproach
            | ApproachStage::IntroMessage { .. }
            | ApproachStage::BattleHandoff => {}
        }
    }

    /// `TrainerMoveToPlayer`'s first invocation: walk the first tile, or --
    /// for a trainer already standing next to the player, whose
    /// `approachDistance - 1` is zero -- skip straight to
    /// `MOVEMENT_ACTION_FACE_PLAYER`.
    fn begin_walk_up(&mut self, trainer: &mut ObjectEventState, player_position: TilePos) {
        if self.walk_tiles > 0 {
            self.begin_tile(trainer, self.walk_tiles - 1);
        } else {
            self.face_player(trainer, player_position);
        }
    }

    /// `ObjectEventSetHeldMovement(trainerObj,
    /// GetWalkNormalMovementAction(trainerObj->facingDirection))`: commit
    /// one tile in the direction the trainer is already facing (the cone
    /// check is what guarantees that is the player's direction) and hold a
    /// normal walk action for its [`WALK_FRAMES_PER_TILE`] frames, whose
    /// last frame shifts the previous tile onto the new one
    /// (`UpdateMovementNormal`, `event_object_movement.c:5116-5125`).
    fn begin_tile(&mut self, trainer: &mut ObjectEventState, tiles_left: u8) {
        trainer.begin_normal_walk(trainer.facing());
        self.stage = ApproachStage::WalkUp {
            tiles_left,
            frames_left: WALK_FRAMES_PER_TILE - 1,
        };
    }

    /// `MOVEMENT_ACTION_FACE_PLAYER` (`MovementAction_FacePlayer_Step0` ->
    /// `GetDirectionToFace`, `event_object_movement.c:4622-4634`): turn to
    /// the player's tile, then wait for the next frame to stop properly.
    ///
    /// After a walk-up along the trainer's own facing axis this is the
    /// direction it is already facing; it is computed rather than assumed so
    /// that a zero-tile approach (the trainer was already adjacent, possibly
    /// having been *walked into* rather than having walked) turns the same
    /// way upstream would.
    ///
    /// `FaceDirection` also settles the previous tile
    /// (`event_object_movement.c:5048-5056,2162-2165`).
    fn face_player(&mut self, trainer: &mut ObjectEventState, player_position: TilePos) {
        trainer.face(direction_to_face(trainer.position(), player_position));
        trainer.settle_previous_position();
        self.stage = ApproachStage::PlayerFacesTrainer;
    }

    /// `PlayerFaceApproachingTrainer`'s three write-backs
    /// (`trainer_see.c:517-519`): pin the movement type so the trainer keeps
    /// facing the player instead of resuming its patrol
    /// (`SetTrainerMovementType`), and write both that movement type and the
    /// tile it stopped on into its own template
    /// (`TryOverrideTemplateCoordsForObjectEvent`, then
    /// `OverrideTemplateCoordsForObjectEvent`) so a respawn from the
    /// live entry's template snapshot would keep where it stopped.
    ///
    /// Returns the direction the player must turn to meet it --
    /// `GetOppositeDirection(trainerObj->facingDirection)` (`:526`) --
    /// which only [`crate::flow::overworld_phase::OverworldPhase`] can apply.
    ///
    /// Advances to [`ApproachStage::PlayerFaceWait`] -- that variant's own
    /// docs say why not straight to `IntroMessage`.
    fn stop_facing_player(&mut self, trainer: &mut ObjectEventState) -> Direction {
        let movement_type = trainer_facing_movement_type(trainer.facing());
        trainer.set_movement_type(movement_type);
        trainer.override_template_movement_type(movement_type);
        trainer.override_template_coords();
        self.stage = ApproachStage::PlayerFaceWait;
        trainer.opposite_facing()
    }
}

/// `GetDirectionToFace` (`event_object_movement.c:4622-4634`): x first, then
/// y, with south as the fallback for an exactly-coincident tile -- ported
/// verbatim rather than shortest-axis, because the tie-breaking order is
/// observable for any target that is not axis-aligned.
#[must_use]
fn direction_to_face(from: TilePos, target: TilePos) -> Direction {
    if from.0 > target.0 {
        Direction::West
    } else if from.0 < target.0 {
        Direction::East
    } else if from.1 > target.1 {
        Direction::North
    } else {
        Direction::South
    }
}

mod driver;

#[cfg(test)]
mod tests;
