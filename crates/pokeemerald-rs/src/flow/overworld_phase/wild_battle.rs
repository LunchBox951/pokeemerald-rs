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
    /// Whether the current map's land table only rolls species the battle
    /// engine can fight, and none whose trap holds the lead or a reserve that
    /// could replace it ([`wild_encounter::WildTableScreen`]). `false` disables the encounter
    /// roll before any RNG draw. The map's table is screened once per
    /// [`OverworldPhase::map_id`]; the trap is judged against the party on every
    /// call, so a party change takes effect without a map change.
    pub(in crate::flow) fn wild_table_fightable(&mut self) -> bool {
        if !self
            .wild_table_screen
            .as_ref()
            .is_some_and(|screen| screen.map == self.map_id)
        {
            self.wild_table_screen = Some(wild_encounter::WildTableScreen::of(self.map_id));
        }
        let screen = self
            .wild_table_screen
            .as_ref()
            .expect("the screen was just filled for this map");
        if !screen.fightable() {
            return false;
        }
        let holder = self.trapper_holding_party(screen);
        let map = self.map_id;
        let screen = self
            .wild_table_screen
            .as_mut()
            .expect("the screen was just filled for this map");
        if let Some(species) = holder {
            if screen.reported_holder != holder {
                eprintln!(
                    "wild encounters: disabled on {} while the lead can't escape {species:?}'s trap",
                    map.name()
                );
            }
        }
        screen.reported_holder = holder;
        holder.is_none()
    }

    /// The species of a trapper `screen` finds holding the lead, or a reserve the battle
    /// would send out in its place. A Run Away lead escapes on its first selection, before
    /// any reply, so it never hands over to a reserve. Any other member may faint on a
    /// failed escape, and the next reserve in party order, which the battle sends out,
    /// could not then run if the trap holds it. That reserve ends the scan only when it is
    /// certain to reach its own Run ([`Self::run_away_reserve_reaches_its_run`]).
    fn trapper_holding_party(
        &self,
        screen: &wild_encounter::WildTableScreen,
    ) -> Option<assets::SpeciesId> {
        let lead = self.lead_battler()?;
        if let Some(species) = screen.trapper_holding(lead) {
            return Some(species);
        }
        if !screen.can_trap() || lead.ability() == assets::AbilityId::RUN_AWAY {
            return None;
        }
        let (reserves, _) = self.saved_reserve_owners(&Dex::new());
        // Set once the reserve ahead fainted to its end-turn status, which hands over to
        // this one only after the end-turn effects.
        let mut enters_after_end_turn = false;
        for reserve in reserves.iter().map(LoadedLead::battler) {
            if let Some(species) = screen.trapper_holding(reserve) {
                return Some(species);
            }
            if reserve.ability() == assets::AbilityId::RUN_AWAY {
                if enters_after_end_turn || Self::run_away_reserve_reaches_its_run(reserve) {
                    break;
                }
                enters_after_end_turn = true;
            } else {
                enters_after_end_turn = false;
            }
        }
        None
    }

    /// Whether a Run Away `reserve` survives the end-turn effects of the turn that sends it
    /// out, and so selects its Run. `Battle::pass_turn` replaces a fainted member before the
    /// end-turn effects as well as after them (`HandleAction_TryFinish`,
    /// `pokeemerald/src/battle_util.c:638-645`; `BattleTurnPassed`,
    /// `pokeemerald/src/battle_main.c:3957-3968`), so a replacement sent out for a lead that
    /// fainted to a failed escape takes poison, toxic or burn damage first
    /// (`ENDTURN_POISON`, `ENDTURN_BAD_POISON` and `ENDTURN_BURN`,
    /// `pokeemerald/src/battle_util.c:1525-1559`) and faints if that is lethal. The only
    /// end-turn effects a fresh arrival can feel are those: its Oran Berry, which the
    /// battler's pass reaches before its status damage, and that damage
    /// (`ENDTURN_ITEMS1`, `pokeemerald/src/battle_util.c:1498-1502`, `:3331-3346`).
    fn run_away_reserve_reaches_its_run(reserve: &battle::BattlePokemon) -> bool {
        let max_hp = reserve.stats().max_hp;
        let mut hp = reserve.current_hp();
        if reserve.held_item() == assets::items::ItemId::ORAN_BERRY && hp <= max_hp / 2 {
            let restored = assets::items::ItemTable::new()
                .get(reserve.held_item())
                .map_or(0, |item| u32::from(item.hold_effect_param));
            hp += restored.min(max_hp - hp);
        }
        let status = reserve.status1();
        let damage = if status.is_burned() {
            battle::status1::burn_residual_damage(max_hp)
        } else if status.is_poisoned() {
            battle::status1::poison_residual_damage(max_hp)
        } else if let battle::Status1::BadPoisoned { counter } = status {
            let counter = counter
                .saturating_add(1)
                .min(battle::status1::TOXIC_COUNTER_MAX);
            battle::status1::bad_poison_residual_damage(max_hp, counter)
        } else {
            0
        };
        hp > damage
    }

    /// Gates the encounter roll, since `Battle::new` refuses a fainted or inadmissible lead, or one
    /// holding an item with an unimplemented battle effect, only after `CreateWildMon`'s draws; a missing lead passes to `begin_wild_battle`.
    pub(in crate::flow) fn wild_lead_admissible(&mut self) -> bool {
        let refusal = self
            .lead_battler()
            .and_then(|lead| ensure_lead_can_battle(lead).err());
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
        self.reinit_field_tileset_animations();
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
    pub(super) fn wild_reserve_owners(&self, dex: &Dex) -> (Vec<LoadedLead>, bool) {
        let (owners, unplayable) = self.saved_reserve_owners(dex);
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
        let (synchronize_nature, cute_charm_gender) = if stored == 0 {
            (
                (lead.ability() == assets::AbilityId::SYNCHRONIZE).then(|| lead.nature()),
                crate::party::live_lead_cute_charm_wild_gender(&dex, &lead),
            )
        } else {
            let saved_party = &self.save1.player_party[..stored];
            (
                crate::party::slot_zero_synchronize_nature(&dex, saved_party),
                crate::party::slot_zero_cute_charm_wild_gender(&dex, saved_party),
            )
        };
        let (mut reserves, unplayable_member_remains) = self.wild_reserve_owners(&dex);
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
            synchronize_nature,
            cute_charm_gender,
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
