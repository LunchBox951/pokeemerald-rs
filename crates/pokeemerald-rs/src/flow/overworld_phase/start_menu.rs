//! The overworld's half of the field start menu: when `START` opens one, how
//! it owns the frame while open, and the party and player-object
//! synchronization that brackets every save write.
//!
//! The menu, its windows and the SAVE dialog chain live in
//! [`crate::start_menu`]; this module connects that type to the phase whose
//! save blocks it writes.
//!
//! # When `START` opens a menu
//!
//! [`OverworldPhase::start_menu_may_open`] refuses the press in every state
//! where upstream's `FieldGetPlayerInput` and `ProcessPlayerFieldInput`
//! (`src/field_control_avatar.c`) never act on `pressedStartButton`. Those
//! refusals are also the port's whole "do not save here" policy: a save is
//! never taken mid-battle, mid-step, mid-dialog or mid-approach because the
//! menu cannot open there.
//!
//! # Save synchronization
//!
//! `HandleSavingData` copies party and objects into the save blocks before
//! every write (`src/save.c`), and `LoadGameSave` copies them back after every
//! successful load. Here those are
//! [`OverworldPhase::copy_party_and_objects_to_save`], called by the save
//! target's write, and the lead-owner load
//! ([`OverworldPhase::load_lead_from_save`]), called by
//! [`OverworldPhase::from_saved`].

use std::cell::RefCell;

use engine::save::SavedObjectEvent;
use engine::text::render::TextSpeed;
use engine::text::Token;
use platform::{ButtonState, Buttons};

use crate::game_save::{SaveFileStatus, SaveSlot, StoreOutcome};
use crate::party;
use crate::start_menu::{self, SaveMode, SaveTarget, StartMenu, StartMenuOutcome};

use super::connections::MapConnections;
use super::{take_item_message, OverworldPhase};

mod bag;
use crate::overworld::NpcDialog;
use assets::AssetPack;
pub(super) use bag::FieldBag;

impl OverworldPhase {
    /// Drives an already-open start menu for one frame; returns whether the
    /// menu owned the frame, in which case the caller must not advance
    /// movement. With no menu open it returns `false` and does nothing.
    ///
    /// The menu is ticked every frame, and its cursor is kept on the phase so
    /// the next menu opens where this one left off. Opening a menu from a
    /// fresh `START` press is [`Self::step`]'s alone (see
    /// [`Self::start_menu_may_open`]).
    ///
    /// `save_slot` is only written if the player completes the SAVE flow.
    pub(in crate::flow) fn advance_start_menu_frame(
        &mut self,
        buttons: ButtonState,
        save_slot: &mut SaveSlot,
    ) -> bool {
        if self.start_menu.is_none() {
            return false;
        }
        if self.advance_bag_trip(buttons) {
            // The clock runs through the fades and the bag screen as through
            // any other frame (`PlayTimeCounter_Update`, `src/main.c:131-167`).
            self.tick_play_time();
            return true;
        }
        let Some(mut menu) = self.start_menu.take() else {
            return false;
        };

        self.lock_field_for_menu();

        let mut target = PhaseSaveTarget {
            phase: RefCell::new(self),
            save_slot,
        };
        let outcome = menu.tick(buttons, &mut target);
        // `sStartMenuCursorPos` (`src/start_menu.c`) is session-global, so it outlives the menu.
        self.start_menu_cursor = menu.cursor_position();
        match outcome {
            StartMenuOutcome::Open => self.start_menu = Some(menu),
            StartMenuOutcome::Closed => {}
            StartMenuOutcome::TakeItem if self.lead_holds_mail() => {
                // A mail holder gets `MENU_MAIL`, not `MENU_ITEM`
                // (`SetPartyMonFieldSelectionActions`, `party_menu.c:2631-2634`),
                // so TAKE is `CursorCb_TakeMail`; its prompts run in the menu.
                menu.begin_take_mail();
                self.start_menu = Some(menu);
            }
            // The menu is dropped first, so the take runs with field control
            // already back; the message box then takes it again.
            StartMenuOutcome::TakeItem => self.show_take_item_outcome(),
            // The menu stays up, drawn, while the field fades out under it.
            StartMenuOutcome::Bag => {
                self.start_menu = Some(menu);
                self.begin_bag_trip(buttons);
            }
        }
        self.advance_field_sprites();
        // After the menu's own tasks, so a save written this frame holds the
        // time as the frame began, as in [`Self::step`].
        self.tick_play_time();
        true
    }

    /// A frame of the field that a menu or the bag trip owns: input is
    /// locked and the player stands still, but the tileset animation and the
    /// sprites still run, as the field's main loop does around a task
    /// (`OverworldBasic`, `src/overworld.c:1465-1476`).
    pub(super) fn advance_locked_field_frame(&mut self) {
        self.lock_field_for_menu();
        self.advance_field_sprites();
    }

    fn lock_field_for_menu(&mut self) {
        self.take_field_lock();
        // `StopPlayerAvatar` in `ShowStartMenu` (`start_menu.c:581-588`).
        self.player.reset_movement_direction_to_facing();

        // Step does not run on frames the menu owns.
        self.advance_tileset_anim_tick();
        self.scene.seed_tall_grass_placement(&self.player);
    }

    fn advance_field_sprites(&mut self) {
        // As in `step`: the menu is a task, so the sprites run after it
        // (`OverworldBasic`, `src/overworld.c:1465-1476`).
        self.advance_object_events();
        let maps = MapConnections::terrain_only(
            &self.connection_pack,
            self.pack_source.clone(),
            self.map_id,
        );
        self.scene.advance_tall_grass(
            &self.player,
            &self.object_events,
            &self.save1.event_data,
            &maps,
        );
    }

    /// Whether a fresh `START` press may open the menu this frame.
    ///
    /// `field_input_claimed` is true when a branch that precedes
    /// `pressedStartButton` in `ProcessPlayerFieldInput` (arrow warp,
    /// interaction script, door warp, dive-down; `src/field_control_avatar.c`)
    /// already took the frame. Only [`super::step::OverworldPhase::step`] resolves
    /// those branches; every other caller passes `false`.
    ///
    /// Kept pure so a refused press is distinguishable, without an asset pack,
    /// from a failed menu build.
    pub(in crate::flow) fn start_menu_may_open(
        &self,
        buttons: ButtonState,
        field_input_claimed: bool,
    ) -> bool {
        buttons.is_newly_pressed(Buttons::START)
            && !field_input_claimed
            && !self.in_battle()
            && !self.mid_step()
            && self.dialog.is_none()
            && !self.bag_trip_active()
            // Upstream gates this through `LockPlayerFieldControls` in
            // `ConfigureAndSetUpOneTrainerBattle` (`src/battle_setup.c`); the
            // port has no lock, and the approach is neither a battle nor a step.
            && self.sight_approach.is_none()
            && !self.field_input_closed()
    }

    /// Builds the menu a fresh `START` press would open, without committing it,
    /// so the caller can weigh a pack load that may fail before letting the
    /// press claim the frame's movement. Call [`Self::start_menu_may_open`] first.
    ///
    /// A failed pack load is logged and returns `None`, leaving `START` inert
    /// rather than wedging the field.
    pub(super) fn build_start_menu(&self) -> Option<StartMenu> {
        #[cfg(test)]
        match self.synthetic_start_menu {
            super::SyntheticStartMenu::Builds => {
                return Some(crate::start_menu::synthetic_start_menu_at(
                    self.start_menu_cursor,
                ));
            }
            super::SyntheticStartMenu::Fails => return None,
            super::SyntheticStartMenu::RealPack => {}
        }
        match start_menu::open(
            &self.pack_source,
            self.start_menu_cursor,
            self.save2.options_window_frame_type,
        ) {
            Ok(opened) => Some(opened),
            Err(err) => {
                eprintln!("{err} -- the start menu did not open");
                None
            }
        }
    }

    /// The open start menu, drawn over the map by [`OverworldPhase::compose_frame`].
    pub(in crate::flow) const fn start_menu(&self) -> Option<&StartMenu> {
        self.start_menu.as_ref()
    }

    /// Test-only: opens a pack-free menu at the retained cursor. Only the
    /// chrome differs from [`Self::build_start_menu`]'s real menu. It also
    /// makes the field message boxes this menu leads to pack-free
    /// ([`Self::show_take_item_message`]).
    #[cfg(test)]
    pub(in crate::flow) fn open_synthetic_start_menu(&mut self) {
        self.synthetic_start_menu = super::SyntheticStartMenu::Builds;
        self.start_menu = Some(crate::start_menu::synthetic_start_menu_at(
            self.start_menu_cursor,
        ));
    }

    /// Test-only: the start menu's take-item hook without its message box
    /// (the ordinary-item path; a mail holder goes to
    /// [`Self::lead_holds_mail`]'s flow instead and is refused here).
    /// `CursorCb_TakeItem` (`pokeemerald/src/party_menu.c:3273-3298`) on the
    /// lead: moves the lead's held item into the bag
    /// ([`party::take_held_item`]) and, only when it moved, merges the lead
    /// into its saved slot so the save reflects the change. A refused take
    /// (nothing held, or a full bag) writes nothing. The TAKE entry
    /// ([`StartMenuOutcome::TakeItem`]) reaches the same staging and commit
    /// through [`Self::show_take_item_outcome`].
    ///
    /// This is how an imported lead whose item `battle` does not model
    /// (`lead_screen::ensure_lead_can_battle`) becomes able to
    /// battle. `None` when there is no lead to act on, including while it is
    /// lent to a battle.
    #[cfg(test)]
    pub(in crate::flow) fn take_lead_held_item(&mut self) -> Option<party::TakeHeldItem> {
        let staged = self.stage_take_lead_held_item()?;
        let outcome = staged.outcome;
        self.commit_take_lead_held_item(staged);
        Some(outcome)
    }

    /// Runs `TryTakeMonItem` on copies of the lead's battler and the bag, so
    /// the caller can look at the outcome before anything is written.
    /// `None` when there is no lead to act on, including while it is lent to
    /// a battle.
    fn stage_take_lead_held_item(&self) -> Option<StagedTake> {
        let lead = self.lead.as_ref().filter(|lead| !lead.is_lent())?;
        let mut battler = lead.battler().clone();
        let mut bag = self.save1.bag.clone();
        let outcome = party::take_held_item(&mut battler, &mut bag);
        Some(StagedTake {
            outcome,
            battler,
            bag,
        })
    }

    /// Applies a [`Self::stage_take_lead_held_item`] result: only a
    /// [`party::TakeHeldItem::Took`] moves the staged battler and bag into
    /// place and merges the lead into its saved slot. A refused take leaves
    /// the lead, the bag and the save untouched.
    fn commit_take_lead_held_item(&mut self, staged: StagedTake) {
        if !matches!(staged.outcome, party::TakeHeldItem::Took(_)) {
            return;
        }
        if let Some(lead) = self.lead.as_mut().filter(|lead| !lead.is_lent()) {
            *lead.battler_mut() = staged.battler;
        }
        self.save1.bag = staged.bag;
        self.flush_lead_to_save();
    }

    /// Runs the TAKE entry and puts what `CursorCb_TakeItem` tells the player
    /// in the field message box, which holds field input until it is dismissed.
    /// The texts and the cases without an upstream text are
    /// [`take_item_message`]'s.
    ///
    /// The message box opens before the take commits: a box that cannot be
    /// built (an unreadable pack, or one without the field messages) leaves
    /// the lead, the bag and the save as they were, so the player is never
    /// left with a transfer they were not told about.
    fn show_take_item_outcome(&mut self) {
        let staged = self.stage_take_lead_held_item();
        let outcome = staged.as_ref().map(|staged| staged.outcome);
        if matches!(outcome, Some(party::TakeHeldItem::HoldsMail(_))) {
            // `StartMenuOutcome::TakeItem` sends a mail holder to the mail flow
            // first, so this is not reachable from the menu; nothing to show.
            return;
        }
        let nickname = self
            .lead
            .as_ref()
            .map(|lead| take_item_message::nickname_tokens(lead.record(), lead.battler().species()))
            .unwrap_or_default();
        if !self.show_take_item_message(outcome, &nickname) {
            return;
        }
        if let Some(staged) = staged {
            self.commit_take_lead_held_item(staged);
        }
    }

    /// Opens the field message box for a take `outcome`, with its sentences
    /// from the pack's field messages. A pack that cannot be read, or whose
    /// messages cannot be decoded, is logged and the box does not open; the
    /// return says whether it opened.
    fn show_take_item_message(
        &mut self,
        outcome: Option<party::TakeHeldItem>,
        nickname: &[Token],
    ) -> bool {
        #[cfg(test)]
        if matches!(self.synthetic_start_menu, super::SyntheticStartMenu::Builds) {
            let tokens = take_item_message::synthetic_take_item_message(outcome, nickname);
            self.dialog =
                Some(crate::overworld::dialog::synthetic_dialog(tokens).with_waitbuttonpress());
            return true;
        }
        let pack = match self.pack_source.load() {
            Ok(pack) => pack,
            Err(err) => {
                eprintln!("field message: {err} -- staying in the overworld");
                return false;
            }
        };
        let tokens = match pack.field_messages() {
            Ok(table) => take_item_message::take_item_message(&table, outcome, nickname)
                .map_err(|err| err.to_string()),
            Err(err) => Err(err.to_string()),
        };
        match tokens {
            Ok(tokens) => self.open_field_message(&pack, tokens),
            Err(err) => {
                eprintln!("field message: {err} -- staying in the overworld");
                false
            }
        }
    }

    /// Opens `tokens` in the field message box (`ShowFieldMessage`) over an
    /// already-loaded `pack`, at the saved text speed. A box that cannot be
    /// built is logged and the field carries on without it; the return says
    /// whether it opened.
    fn open_field_message(&mut self, pack: &AssetPack, tokens: Vec<Token>) -> bool {
        let text_speed = self.field_dialog_text_speed();
        match NpcDialog::from_pack_at_speed(pack, tokens, text_speed) {
            Ok(dialog) => {
                self.dialog = Some(dialog);
                true
            }
            Err(err) => {
                eprintln!("field message: {err} -- staying in the overworld");
                false
            }
        }
    }

    /// `CopyPartyAndObjectsToSave` (`src/load_save.c`): mirrors the live party
    /// lead and the player object event into the save blocks before a write.
    ///
    /// The lead is merged into `player_party[LoadedLead::slot]` through
    /// [`party::merge_into_save_pokemon`], which keeps the loaded record's
    /// fields the battle model does not carry and builds a fresh record when
    /// the slot cannot be reused. Other slots and an existing party count are
    /// untouched.
    ///
    /// With no lead, whether the slot is empty or its bytes were retained as
    /// undecodable ([`OverworldPhase::undecodable_lead_retained`]), the slot
    /// and count stay exactly as loaded; upstream's `SavePlayerParty` also
    /// copies all records and the count unconditionally.
    ///
    /// The player's facing and movement directions are saved from separate
    /// fields. Opening the menu has already reset the movement direction to
    /// the facing, as `StopPlayerAvatar` does (`src/start_menu.c:581-588`,
    /// `src/field_player_avatar.c:1223-1228`), so a save from a slide's
    /// landing frame stores the locked facing in both.
    pub(super) fn copy_party_and_objects_to_save(&mut self) {
        self.flush_lead_to_save();
        self.save1.player_object_event = SavedObjectEvent {
            facing_direction: self.player.facing().to_dir_id(),
            movement_direction: self.player.movement_direction().to_dir_id(),
            active: true,
            current_elevation: self.player.elevation(),
            previous_elevation: self.player.previous_elevation(),
        };
        // `SaveObjectEvents` (`src/load_save.c:180-186`) copies every object slot; a map holding
        // more active objects than the array has slots (or a tile no `s16` holds) saves none, and
        // a continue seeds the templates.
        self.save1.npc_objects = super::saved_objects::capture(self.map_id, &self.object_events);
    }
}

/// A `TryTakeMonItem` run on copies, held until its message box has opened
/// ([`OverworldPhase::stage_take_lead_held_item`]).
struct StagedTake {
    outcome: party::TakeHeldItem,
    /// The lead's battler after the take.
    battler: battle::BattlePokemon,
    /// The bag after the take.
    bag: engine::save::Bag,
}

/// [`OverworldPhase`] and [`SaveSlot`] as the [`SaveTarget`] of the start menu's
/// SAVE flow, replacing upstream's globals (`gSaveFileStatus`,
/// `gDifferentSaveFile`, `gSaveBlock2Ptr`, `TrySavingData`).
///
/// `phase` is a [`RefCell`] because [`SaveTarget::player_text_speed`] repairs
/// saved state through the trait's `&self` receiver.
pub(super) struct PhaseSaveTarget<'a> {
    pub(super) phase: RefCell<&'a mut OverworldPhase>,
    save_slot: &'a mut SaveSlot,
}

impl SaveTarget for PhaseSaveTarget<'_> {
    fn boot_status(&self) -> SaveFileStatus {
        self.save_slot.boot_status()
    }

    fn different_save_file(&self) -> bool {
        self.phase.borrow().different_save_file
    }

    /// The player's name as printable tokens, empty if it does not decode.
    fn player_name(&self) -> Vec<Token> {
        let mut tokens =
            engine::text::decode(&self.phase.borrow().save2.player_name).unwrap_or_default();
        // The name is spliced into a longer message, so its terminator must not truncate it.
        tokens.retain(|token| *token != Token::End);
        tokens
    }

    /// The saved text speed, repaired in place as `GetPlayerTextSpeedDelay`
    /// does (`src/menu.c`). Every save-flow message reads this before the
    /// player answers a prompt, so a cancelled flow repairs it too.
    fn player_text_speed(&self) -> TextSpeed {
        self.phase.borrow_mut().field_dialog_text_speed()
    }

    /// `TrySavingData(mode)` (`src/save.c`) after `CopyPartyAndObjectsToSave`,
    /// as `HandleSavingData` orders them.
    ///
    /// Returns `false` for every refusal and I/O failure, which the flow shows
    /// as `gText_SaveError`. Each is logged first because the on-screen message
    /// cannot say which it was.
    ///
    /// `mode` selects only the store entry point; the bytes depend on
    /// [`OverworldPhase::save_lineage`], read identically for every mode.
    fn try_saving_data(&mut self, mode: SaveMode) -> bool {
        let phase: &mut OverworldPhase = self.phase.get_mut();
        phase.copy_party_and_objects_to_save();
        let lineage = phase.save_lineage();
        let (block1, block2) = (&phase.save1, &phase.save2);
        let outcome = match mode {
            SaveMode::Normal | SaveMode::OverwriteDifferentFile { prompted: true } => {
                self.save_slot.store(block1, block2, lineage)
            }
            // No prompt preceded this write, so it is checked against the file on disk.
            SaveMode::OverwriteDifferentFile { prompted: false } => self
                .save_slot
                .store_unless_foreign_save(block1, block2, lineage),
        };
        // `SaveDoSaveCallback` (`src/start_menu.c`) clears `gDifferentSaveFile`
        // before reading the status, so a failed write clears it too and the
        // retry asks the ordinary overwrite question, not the warning again.
        if matches!(mode, SaveMode::OverwriteDifferentFile { .. }) {
            self.phase.get_mut().different_save_file = false;
        }
        match outcome {
            Ok(StoreOutcome::Written) => true,
            Ok(StoreOutcome::RefusedExistingSave) => {
                eprintln!(
                    "save: a saved game this session never loaded appeared on disk -- \
                     refusing to overwrite it without asking; the game was not saved"
                );
                false
            }
            Ok(StoreOutcome::RefusedStaleSession) => {
                eprintln!(
                    "save: the save on disk changed since this session loaded it \
                     (another instance saved?) -- refusing to overwrite newer \
                     progress with stale state; the game was not saved"
                );
                false
            }
            Ok(StoreOutcome::RefusedConflictingSave) => {
                eprintln!(
                    "save: the save on disk has this session's save count but different \
                     contents (was it replaced?) -- refusing to overwrite it; the game \
                     was not saved"
                );
                false
            }
            Err(err) => {
                eprintln!("save: {err} -- the game was not saved");
                false
            }
        }
    }
}
