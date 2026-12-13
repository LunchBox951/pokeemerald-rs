//! Wild-battle handling for [`OverworldPhase`]: screening a map's encounter
//! table, starting a battle from a fired encounter, and advancing it one frame
//! at a time. The turn engine and the RNG adapter it shares with the overworld
//! live in [`crate::flow::wild_encounter`].

use crate::flow::battle_finalize::{finalize_party_battle_turn, PartyBattleEnd};
use crate::flow::battle_sequence::TurnPolicy;
use crate::flow::lead_screen::ensure_lead_can_battle;
use crate::flow::wild_encounter;
use crate::party::{LoadedLead, PartyError};
use battle::Dex;
use platform::ButtonState;

use super::{ActiveBattle, OverworldPhase};

/// A wild battle and the saved party members beside its lead.
///
/// The lead's own [`LoadedLead`] stays in the phase, lent for the battle; `reserves` owns
/// the other members the battle may send out, one per [`battle::Battle::player_members`]
/// position after the first, so position `i + 1` is `reserves[i]`'s saved slot. A member
/// that never enters keeps the owner's untouched record.
///
/// `unplayable_member_remains` is set when a saved member that upstream counts toward the
/// party's HP total could not join the roster, so the battle's own exhaustion is not the
/// party's.
#[derive(Debug)]
pub(in crate::flow) struct WildBattle {
    pub(in crate::flow) battle: battle::Battle,
    reserves: Vec<LoadedLead>,
    unplayable_member_remains: bool,
}

#[cfg(test)]
impl WildBattle {
    /// A battle for a party that is only its lead.
    pub(in crate::flow) fn without_reserves(battle: battle::Battle) -> Self {
        Self {
            battle,
            reserves: Vec::new(),
            unplayable_member_remains: false,
        }
    }
}

impl OverworldPhase {
    /// The current map's table screen ([`wild_encounter::WildTableScreen`]), screened once
    /// per [`OverworldPhase::map_id`].
    fn wild_table_screen_for_map(&mut self) -> &wild_encounter::WildTableScreen {
        if !self
            .wild_table_screen
            .as_ref()
            .is_some_and(|screen| screen.map == self.map_id)
        {
            self.wild_table_screen = Some(wild_encounter::WildTableScreen::of(self.map_id));
        }
        self.wild_table_screen
            .as_ref()
            .expect("the screen was just filled for this map")
    }

    /// Whether the current map's land table only rolls species the battle engine can fight.
    /// `false` disables the encounter roll before any RNG draw. The party is not consulted:
    /// a trap that refuses the driver's Run is answered in the battle
    /// ([`wild_encounter::take_run_turn`]).
    pub(in crate::flow) fn wild_table_fightable(&mut self) -> bool {
        self.wild_table_screen_for_map().fightable()
    }

    /// Gates the encounter roll, since `Battle::new` refuses a fainted or inadmissible lead, or one
    /// holding an item with an unimplemented battle effect, only after `CreateWildMon`'s draws;
    /// a lead a trapping opponent this map's table can roll (or a Trace holder that copies the
    /// lead's trap) would hold, with a move with PP
    /// the engine cannot execute against it, is refused too, since the trap's refused Run would
    /// leave it no lasting action ([`wild_encounter::ensure_wild_action_available`]). A missing
    /// lead passes to `begin_wild_battle`.
    pub(in crate::flow) fn wild_lead_admissible(&mut self) -> bool {
        self.wild_table_screen_for_map();
        let screen = self.wild_table_screen.as_ref();
        let refusal = self.lead_battler().and_then(|lead| {
            ensure_lead_can_battle(lead)
                .and_then(|()| {
                    let trappers =
                        screen.map_or_else(Vec::new, |screen| screen.trappers_against(lead));
                    wild_encounter::ensure_wild_action_available(lead, &trappers)
                })
                .err()
        });
        if let Some(error) = refusal {
            if self.wild_lead_refusal != Some(error) {
                eprintln!(
                    "wild encounters: disabled while the lead can't enter a battle ({error:?})"
                );
            }
        }
        self.wild_lead_refusal = refusal;
        refusal.is_none()
    }

    /// Advances a wild battle taken out of [`OverworldPhase::active_battle`] by
    /// one frame. Returns the battle while it continues, `None` once it has
    /// ended or aborted. The party's members return to their owners through
    /// [`OverworldPhase::complete_wild_battle`] before any white-out runs.
    ///
    /// A battle that plays its text ([`OverworldPhase::open_wild_battle_text`])
    /// runs its turns through [`OverworldPhase::tick_battle_text`], with
    /// `buttons` answering the prompts. The engine may have decided the result
    /// turns earlier, yet nothing is filed, healed or warped until the sequence
    /// reports that the last message is answered and its hold has elapsed. A
    /// sequence that cannot continue ends the battle as a failed turn, so a
    /// result the engine had already decided still stands. A battle without
    /// text resolves one turn per frame ([`wild_encounter::advance_wild_battle`]).
    ///
    /// A [`battle::BattleOutcome::PlayerLost`] outcome, which the battle reports
    /// only once every member of its roster has fainted, runs
    /// [`OverworldPhase::white_out`] in the same frame as the ending, so no
    /// frame observes a fainted party. Every ending, a loss
    /// included, then re-initialises the field tileset animations, as returning
    /// to the field does.
    pub(super) fn advance_wild_battle_frame(
        &mut self,
        wild: WildBattle,
        buttons: ButtonState,
    ) -> Option<ActiveBattle> {
        let WildBattle {
            battle,
            reserves,
            unplayable_member_remains,
        } = wild;
        let mut slot = Some(battle);
        let end = if self.battle_sequence.is_some() {
            let battle = slot.as_mut()?;
            match self.tick_battle_text(battle, buttons) {
                None => None,
                Some(turn_failed) => finalize_party_battle_turn(&mut slot, turn_failed),
            }
        } else {
            wild_encounter::advance_wild_battle(&mut slot, &mut self.rng)
        };
        let Some(end) = end else {
            return slot.map(|battle| {
                ActiveBattle::Wild(WildBattle {
                    battle,
                    reserves,
                    unplayable_member_remains,
                })
            });
        };
        self.complete_wild_battle(end, reserves, unplayable_member_remains);
        self.return_to_field_after_battle();
        None
    }

    /// Files a finished wild battle's party back into the save and consumes its outcome.
    ///
    /// Position 0 returns to the lent lead; each reserve that was sent out returns to its
    /// own owner and is merged into its own saved slot, so members never sent out, eggs and
    /// undecodable records keep their saved bytes. With reserves, or a member left out of
    /// the roster, the lead is filed as well and the field lead is re-selected
    /// ([`Self::select_lead_after_wild_battle`]), since the member that ends the battle
    /// active need not be the one that began it. A lone lead is only handed back.
    ///
    /// The battle reports `PlayerLost` once its roster has fainted, which is the party's
    /// defeat (`Cmd_checkteamslost`, `src/battle_script_commands.c:3534-3564`;
    /// `CB2_EndWildBattle`, `src/battle_setup.c:602-616`) unless a healthy member was left
    /// out of the roster. Then upstream's HP total is not zero, so nothing whites out.
    fn complete_wild_battle(
        &mut self,
        end: PartyBattleEnd,
        reserves: Vec<LoadedLead>,
        unplayable_member_remains: bool,
    ) {
        let dex = Dex::new();
        let PartyBattleEnd {
            outcome,
            members,
            entered,
        } = end;
        let files_party = !reserves.is_empty() || unplayable_member_remains;
        let entered_owners = self.file_battle_party(&dex, members, entered, reserves, files_party);
        if let Some(outcome) = outcome {
            eprintln!("wild battle: ended -- {outcome:?}");
        }
        let party_defeated =
            outcome == Some(battle::BattleOutcome::PlayerLost) && !unplayable_member_remains;
        if party_defeated {
            self.white_out();
        } else if files_party {
            self.select_lead_after_wild_battle(&dex, entered_owners);
        }
    }

    /// Files a finished battle's party: position 0 returns to the lent lead, and each
    /// reserve among the first `entered` members returns to its own owner and is merged
    /// into its own saved slot. With `flushes_lead` the lead is flushed to the save as
    /// well. Returns the owners that entered, whose live battlers carry state a save record
    /// does not.
    pub(super) fn file_battle_party(
        &mut self,
        dex: &Dex,
        members: Vec<battle::BattlePokemon>,
        entered: usize,
        reserves: Vec<LoadedLead>,
        flushes_lead: bool,
    ) -> Vec<LoadedLead> {
        let mut members = members.into_iter();
        let lead = members
            .next()
            .expect("a battle always has an active member");
        self.restore_lead_battler(lead);
        let mut entered_owners = Vec::new();
        for (member, mut owner) in members.zip(reserves).take(entered.saturating_sub(1)) {
            owner.restore_battler(member);
            self.save1.player_party[owner.slot()] = owner.merge_and_save(dex);
            entered_owners.push(owner);
        }
        if flushes_lead {
            self.flush_lead_to_save();
        }
        entered_owners
    }

    /// The field lead once a wild battle has filed its party: the first usable saved slot,
    /// as [`Self::reselect_lead_from_save`] picks. A slot held by one of the `entered`
    /// owners keeps that owner, whose live battler carries the state a save record does not
    /// (status, and the hidden-HP offset it has rebased); another slot is decoded from its
    /// record, which the battle never changed. A failed selection keeps the previous lead,
    /// and so does a selection that is only [`crate::party::select_active_battler`]'s
    /// fallback to a fainted slot 0: nothing usable decoded, so the lead that fought stays
    /// the lead rather than moving to another fainted member.
    pub(super) fn select_lead_after_wild_battle(
        &mut self,
        dex: &Dex,
        mut entered: Vec<LoadedLead>,
    ) {
        let selected = match LoadedLead::load(dex, &self.save1.player_party) {
            Ok(selected) => selected,
            Err(error) => {
                eprintln!("wild battle: {error} -- keeping the previously selected slot");
                return;
            }
        };
        if self.owns_lead_slot(selected.slot()) {
            return;
        }
        if selected.battler().is_fainted() {
            eprintln!(
                "wild battle: no usable member to select -- keeping the previously selected slot"
            );
            return;
        }
        let owner = entered
            .iter()
            .position(|owner| owner.slot() == selected.slot())
            .map_or(selected, |index| entered.swap_remove(index));
        self.lead = Some(owner);
        self.undecodable_lead_retained = false;
    }

    /// The saved members other than the lead that may be sent out, in slot order, each with
    /// its own owner, and whether a member that counts toward upstream's party HP total was
    /// left out, which is logged. The roster and the left-out members are
    /// [`Self::saved_reserve_owners`]'s.
    pub(super) fn wild_reserve_owners(
        &self,
        dex: &Dex,
        rolled_trapper: &[battle::BattlePokemon],
    ) -> (Vec<LoadedLead>, bool) {
        let (owners, mut unplayable) = self.saved_reserve_owners(dex);
        // A reserve the rolled opponent's trap may hold needs lasting moves to fall back on
        // ([`wild_encounter::ensure_wild_action_available`]); one without is left out.
        let (owners, without_action): (Vec<_>, Vec<_>) = owners.into_iter().partition(|owner| {
            wild_encounter::ensure_wild_action_available(owner.battler(), rolled_trapper).is_ok()
        });
        unplayable.extend(without_action.iter().map(|owner| {
            format!(
                "slot {} has no move the engine can execute to fall back on",
                owner.slot()
            )
        }));
        for reason in &unplayable {
            eprintln!("battle reserve: {reason} -- left out");
        }
        (owners, !unplayable.is_empty())
    }

    /// The saved members other than the lead that may be sent out, in slot order, each with
    /// its own owner, and one description per member that counts toward upstream's party HP
    /// total but cannot join. Nothing is logged. Every slot is inspected, not only the
    /// stored count's prefix (`SetBattlePartyIds` scans all six,
    /// `pokeemerald/src/battle_controllers.c:591-606`), and an unsaved party (count 0) has
    /// no reserves. Left out, and so retained untouched: eggs and Bad Eggs (a failed
    /// checksum is one), records that are empty, fainted members, and the members that have
    /// HP but cannot join: valid records that do not decode into a battler, and members the
    /// battle engine cannot play yet ([`ensure_lead_can_battle`]).
    pub(super) fn saved_reserve_owners(&self, dex: &Dex) -> (Vec<LoadedLead>, Vec<String>) {
        let stored = usize::from(self.save1.player_party_count).min(self.save1.player_party.len());
        let Some(lead_slot) = self.lead.as_ref().map(LoadedLead::slot) else {
            return (Vec::new(), Vec::new());
        };
        if stored == 0 {
            return (Vec::new(), Vec::new());
        }
        let mut owners = Vec::new();
        let mut unplayable = Vec::new();
        for (slot, record) in self.save1.player_party.iter().enumerate() {
            if slot == lead_slot {
                continue;
            }
            let owner = match LoadedLead::load_slot(dex, slot, record) {
                Ok(owner) => owner,
                // A failed secure checksum makes `GetBoxMonData` report a Bad Egg
                // (`pokeemerald/src/pokemon.c:3742-3747`), which the HP total leaves out.
                Err(PartyError::Egg | PartyError::Substructures(_)) => continue,
                Err(error) => {
                    if record.hp != 0 && crate::party::record_has_validated_species(record) {
                        unplayable.push(format!("slot {slot}'s record {error}"));
                    }
                    continue;
                }
            };
            if owner.battler().is_fainted() {
                continue;
            }
            if let Err(error) = ensure_lead_can_battle(owner.battler()) {
                unplayable.push(format!("slot {slot} can't enter a battle ({error:?})"));
                continue;
            }
            owners.push(owner);
        }
        (owners, unplayable)
    }

    /// The ability party slot 0 brings to wild level selection: the saved slot even when it
    /// is fainted behind another battle lead, or the live lead of an unsaved party.
    pub(super) fn slot_zero_wild_level_ability(&self) -> Option<assets::AbilityId> {
        let stored = usize::from(self.save1.player_party_count).min(self.save1.player_party.len());
        if stored == 0 {
            return self.lead_battler().map(battle::BattlePokemon::ability);
        }
        crate::party::slot_zero_wild_level_ability(&Dex::new(), &self.save1.player_party[..stored])
    }

    /// The flute flags, the Cleanse Tag and slot 0's ability that scale this step's
    /// encounter rate (`ApplyFluteEncounterRateMod`, `ApplyCleanseTagEncounterRateMod`,
    /// the ability steps, `src/wild_encounter.c:507-522`). The Tag is the item the saved
    /// party slot 0 holds even when that slot is fainted, an egg, or not the battle
    /// lead, or the live lead of an unsaved party. The ability is the same slot's, but an
    /// egg has none (`:509`); this caller is the ordinary land check, which passes
    /// `ignoreAbility = FALSE` (`:601`).
    pub(super) fn encounter_rate_modifiers(
        &self,
    ) -> engine::overworld::wild_encounter::EncounterRateModifiers {
        let flag_set = |flag| matches!(self.save1.event_data.flag_get(flag), Ok(true));
        let stored = usize::from(self.save1.player_party_count).min(self.save1.player_party.len());
        let slot_zero_item = if stored == 0 {
            self.lead_battler().map_or(
                assets::items::ItemId::NONE,
                battle::BattlePokemon::held_item,
            )
        } else {
            crate::party::slot_zero_held_item(&self.save1.player_party[..stored])
        };
        engine::overworld::wild_encounter::EncounterRateModifiers {
            encounter_up_flute: flag_set(engine::event_data::FLAG_SYS_ENC_UP_ITEM),
            encounter_down_flute: flag_set(engine::event_data::FLAG_SYS_ENC_DOWN_ITEM),
            slot_zero_holds_cleanse_tag: slot_zero_item == assets::items::ItemId::CLEANSE_TAG,
            slot_zero_ability: self.slot_zero_wild_level_ability(),
        }
    }

    /// Starts a wild battle from a fired encounter, taking the party lead into
    /// it. Nothing starts, and the lead stays in place, when the encounter is
    /// `None`, when no lead exists (a bare [`OverworldPhase::new`] phase), or
    /// when [`wild_encounter::start_wild_battle`] rejects the battle; the
    /// last two log and drop the encounter. The roll's own RNG draws are
    /// already consumed; the no-lead path draws nothing more, while a
    /// rejected start may have drawn while building the opponent.
    ///
    /// A lead that is fainted because the whole saved party is unusable is
    /// refused by the shared lead screen ([`ensure_lead_can_battle`]) with
    /// `FaintedBattler` before the opponent is built, so the refusal draws
    /// nothing. A party with a usable member never reaches this state,
    /// because [`crate::party::select_active_battler`] picks that member as
    /// lead (`SetBattlePartyIds`, `pokeemerald/src/battle_controllers.c:585-606`).
    pub(super) fn begin_wild_battle(
        &mut self,
        encounter: Option<engine::overworld::WildEncounter>,
    ) {
        let Some(encounter) = encounter else {
            return;
        };
        eprintln!(
            "wild encounter: slot {} -- species {:?} at level {}",
            encounter.slot, encounter.species, encounter.level
        );
        let Some(lead) = self.take_lead_for_battle() else {
            eprintln!("wild encounter: no party mon yet -- no battle to start");
            return;
        };
        let player_trainer_id = u32::from_le_bytes(self.save2.player_trainer_id);
        // `CreateWildMon` consults party slot 0, which is not the battle lead when it is
        // fainted; an unsaved party (count 0) has the live lead as its whole party.
        let stored = usize::from(self.save1.player_party_count).min(self.save1.player_party.len());
        let dex = Dex::new();
        let lead_effects = if stored == 0 {
            wild_encounter::WildLeadEffects {
                synchronize_nature: (lead.ability() == assets::AbilityId::SYNCHRONIZE)
                    .then(|| lead.nature()),
                cute_charm_gender: crate::party::live_lead_cute_charm_wild_gender(&dex, &lead),
                compound_eyes: lead.ability() == assets::AbilityId::COMPOUND_EYES,
            }
        } else {
            let saved_party = &self.save1.player_party[..stored];
            wild_encounter::WildLeadEffects {
                synchronize_nature: crate::party::slot_zero_synchronize_nature(&dex, saved_party),
                cute_charm_gender: crate::party::slot_zero_cute_charm_wild_gender(
                    &dex,
                    saved_party,
                ),
                compound_eyes: crate::party::slot_zero_wild_level_ability(&dex, saved_party)
                    == Some(assets::AbilityId::COMPOUND_EYES),
            }
        };
        let rolled_trapper = wild_encounter::rolled_trapper(
            &lead,
            &encounter,
            lead_effects.synchronize_nature,
            lead_effects.cute_charm_gender,
            &self.rng,
        );
        let (mut reserves, unplayable_member_remains) =
            self.wild_reserve_owners(&dex, &rolled_trapper);
        // Each reserve is classified against the save owner like the lead (`IsTradedMon`,
        // `pokeemerald/src/pokemon.c:6602-6626`), so its `Cmd_getexp` award is boosted too.
        let player_reserves = reserves
            .iter_mut()
            .map(|owner| {
                let record = *owner.record();
                let battler = owner.take_battler();
                self.classified_against_record(Some(&record), battler)
            })
            .collect();
        // The start consumes its copies; the lent original returns on rejection.
        match wild_encounter::start_wild_battle_with_lead_effects(
            lead.clone(),
            player_reserves,
            lead_effects,
            encounter,
            player_trainer_id,
            &mut self.rng,
        ) {
            Ok(battle) => {
                let battle = battle.with_player_obedience(self.player_obedience());
                match self.open_wild_battle_text(
                    &battle,
                    TurnPolicy::Run,
                    &reserves,
                    unplayable_member_remains,
                ) {
                    Ok(sequence) => self.battle_sequence = sequence,
                    Err(error) => {
                        // The saved records were never touched, so dropping the
                        // reserve owners and the unstarted battle undoes the start.
                        eprintln!("wild encounter: can't play its text ({error})");
                        self.restore_lead_battler(lead);
                        return;
                    }
                }
                self.active_battle = Some(ActiveBattle::Wild(WildBattle {
                    battle,
                    reserves,
                    unplayable_member_remains,
                }));
                self.count_wild_battle_start();
            }
            Err(error) => {
                eprintln!("wild encounter: can't start a battle ({error:?})");
                self.restore_lead_battler(lead);
            }
        }
    }

    /// A first-battle landing never carries a wild encounter, so at most one
    /// battle starts.
    pub(super) fn begin_step_battle(
        &mut self,
        first_battle_triggered: bool,
        encounter: Option<engine::overworld::WildEncounter>,
    ) {
        if first_battle_triggered {
            self.begin_first_battle();
        } else {
            self.begin_wild_battle(encounter);
        }
    }
}
