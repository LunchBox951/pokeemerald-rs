//! The text a live battle plays: the sequencer's scene, its per-frame input,
//! and its place in the composed frame (S-6).
//!
//! A battle that plays its text keeps its [`BattleSequence`] in
//! [`OverworldPhase::battle_sequence`] beside the [`ActiveBattle`] it belongs
//! to. The sequencer runs the battle's turns, so the battle slot's frame
//! driver is replaced by [`OverworldPhase::tick_battle_text`] until the
//! sequencer reports the battle over.

use assets::AssetPack;
use battle::Battle;
use engine::save::{PlayerGender, Pokemon};
use engine::text::decode_to_string;
use platform::ButtonState;
use rendering::Framebuffer;

use crate::battle_narration::{
    AssetNames, BattleKind, Battler, NarrationError, NarrationNames, Scene, Trainer,
    TrainerTextError,
};
use crate::flow::battle_sequence::{BattleSequence, Progress, SequenceError, TurnPolicy};
use crate::music::FanfareId;
use crate::overworld::dialog::confirm_printer_input;

use super::{OverworldPhase, PartyReserves};
use crate::party::LoadedLead;

/// Test-only: whether a phase's battles play their text. Production phases
/// always do.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::flow) enum BattleText {
    /// Battles print their text and wait on it.
    Played,
    /// Battles resolve a turn per frame with no text, so the many tests of
    /// battle mechanics and flow need no asset pack.
    Skipped,
}

/// The name a saved member is printed under: its nickname, or its species'
/// name when the record carries none.
///
/// # Errors
///
/// Returns [`NarrationError::Text`] for a nickname that does not decode, and
/// [`NarrationError::UnknownName`] for a species with no name.
pub(super) fn nickname_or_species(
    record: &Pokemon,
    species: assets::SpeciesId,
) -> Result<String, NarrationError> {
    let nickname = decode_to_string(&record.box_data.nickname())?;
    if nickname.is_empty() {
        AssetNames
            .species_name(species)
            .ok_or(NarrationError::UnknownName("species"))
    } else {
        Ok(nickname)
    }
}

impl OverworldPhase {
    /// The text sequencer for `battle`, a wild battle against the lead on
    /// loan, or `None` when this test phase's battles skip their text.
    ///
    /// `policy` is the action each of the battle's turns takes, and `reserves`
    /// the owners of the player's members after the lead, in the battle's order.
    /// `unplayable_member_remains` is [`WildBattle`]'s flag of that name.
    ///
    /// Text that opens repairs an out-of-range saved text speed, as upstream's
    /// message print does (`pokeemerald/src/battle_message.c:3007-3014`).
    ///
    /// # Errors
    ///
    /// Returns [`SequenceError`] when the pack cannot supply the battle text
    /// or an opening print does not expand. The save is then untouched.
    pub(super) fn open_wild_battle_text(
        &mut self,
        battle: &Battle,
        policy: TurnPolicy,
        reserves: &[LoadedLead],
        unplayable_member_remains: bool,
    ) -> Result<Option<BattleSequence>, SequenceError> {
        self.open_battle_text(
            battle,
            policy,
            reserves,
            unplayable_member_remains,
            |_, _, _| Ok(None),
        )
    }

    /// [`Self::open_wild_battle_text`] for a trainer battle, whose opposing
    /// trainer `trainer` builds from the pack with the player's name and gender.
    ///
    /// # Errors
    ///
    /// As [`Self::open_wild_battle_text`], and [`SequenceError::Trainer`] when
    /// the pack cannot supply the trainer's class or defeat speech.
    pub(super) fn open_trainer_battle_text(
        &mut self,
        battle: &Battle,
        reserves: &PartyReserves,
        trainer: impl FnOnce(&AssetPack, &str, PlayerGender) -> Result<Trainer, TrainerTextError>,
    ) -> Result<Option<BattleSequence>, SequenceError> {
        self.open_battle_text(
            battle,
            TurnPolicy::FirstUsableMove,
            reserves.owners(),
            false,
            |pack, player_name, gender| trainer(pack, player_name, gender).map(Some),
        )
    }

    /// The sequencer both kinds of battle open. The pack is read once per battle
    /// from the phase's [`Self::pack_source`].
    fn open_battle_text(
        &mut self,
        battle: &Battle,
        policy: TurnPolicy,
        reserves: &[LoadedLead],
        unplayable_member_remains: bool,
        trainer: impl FnOnce(
            &AssetPack,
            &str,
            PlayerGender,
        ) -> Result<Option<Trainer>, TrainerTextError>,
    ) -> Result<Option<BattleSequence>, SequenceError> {
        #[cfg(test)]
        if self.battle_text == BattleText::Skipped {
            return Ok(None);
        }
        let replacements = battle
            .player_members()
            .skip(1)
            .zip(reserves)
            .map(|(member, owner)| {
                Ok(Battler {
                    name: nickname_or_species(owner.record(), member.species())?,
                    ability: Some(member.ability()),
                })
            })
            .collect::<Result<Vec<_>, NarrationError>>()?;
        let pack = self.pack_source.load()?;
        let player_name = decode_to_string(&self.save2.player_name).unwrap_or_default();
        let trainer = trainer(&pack, &player_name, self.save2.player_gender)?;
        let scene = self.battle_scene(battle, player_name, trainer)?;
        let sequence = BattleSequence::begin(
            pack,
            self.save2.options_text_speed,
            scene,
            policy,
            replacements,
            unplayable_member_remains,
        )?;
        self.repair_saved_text_speed();
        Ok(Some(sequence))
    }

    /// The narrator's opening scene: the player's name, the lead's nickname and
    /// ability as `BufferStringBattle` copies them, the opponent named after its
    /// species (`CreateMon` gives a wild or trainer mon its species name as
    /// nickname), and the opposing `trainer` of a trainer battle.
    fn battle_scene(
        &self,
        battle: &Battle,
        player_name: String,
        trainer: Option<Trainer>,
    ) -> Result<Scene, NarrationError> {
        let player = battle.player();
        let species_name = |species| {
            AssetNames
                .species_name(species)
                .ok_or(NarrationError::UnknownName("species"))
        };
        let lead_name = match &self.lead {
            Some(lead) => nickname_or_species(lead.record(), player.species())?,
            None => species_name(player.species())?,
        };
        Ok(Scene {
            kind: if trainer.is_some() {
                BattleKind::Trainer
            } else {
                BattleKind::Wild
            },
            player_name,
            player: Battler {
                name: lead_name,
                ability: Some(player.ability()),
            },
            opponent: Battler {
                name: species_name(battle.enemy().species())?,
                ability: Some(battle.enemy().ability()),
            },
            trainer,
            hp_scale: 0,
        })
    }

    /// Plays one frame of the battle's text and, once it is all printed,
    /// reports how the battle ended: `Some(turn_failed)`, or `None` while the
    /// text or a turn is still to come. A sequencer that cannot continue ends
    /// the battle as a failed turn, the way a turn the engine refuses does.
    pub(super) fn tick_battle_text(
        &mut self,
        battle: &mut Battle,
        buttons: ButtonState,
    ) -> Option<bool> {
        let sequence = self.battle_sequence.as_mut()?;
        let progress = sequence.tick(
            battle,
            &mut self.rng,
            &mut self.save1.money,
            confirm_printer_input(buttons),
            self.sound_effect_playing,
        );
        let turn_failed = match progress {
            Ok(Progress::Running) => return None,
            Ok(Progress::Finished { turn_failed }) => turn_failed,
            Err(error) => {
                eprintln!("battle: its text cannot continue ({error}) -- ending the encounter");
                true
            }
        };
        self.battle_sequence = None;
        Some(turn_failed)
    }

    /// The fanfare the live battle's text asked for this frame, with the pack
    /// that holds its song.
    pub(in crate::flow) fn take_fanfare(&mut self) -> Option<(FanfareId, &AssetPack)> {
        self.battle_sequence.as_mut()?.take_fanfare()
    }

    /// Draws the live battle's text over `framebuffer`.
    pub(super) fn draw_battle_text(&self, framebuffer: &mut Framebuffer) {
        if let Some(sequence) = &self.battle_sequence {
            sequence.draw(framebuffer);
        }
    }
}
