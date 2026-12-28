//! Single-battle turn resolution.
//!
//! [`Battle`] supports ordinary wild encounters, the scripted first battle,
//! and trainer parties. An accepted turn chooses the opponent's action before
//! resolving a run or move order, skips queued actions once either battler
//! faints, settles the knockouts that leaves, and then applies end-of-turn
//! residuals in an end-turn order rebuilt from current Speed.
//!
//! Construction consumes a turn-number draw and a conditional Speed-tie draw.
//! Each accepted turn consumes another turn-number draw before opponent action
//! selection. These positions preserve the shared upstream RNG sequence
//! (`src/battle_main.c:3140`, `:3852`-`:3861`, `:3923`, `:4013`).

use assets::trainers::{AiFlags, TrainerId};
use assets::{AbilityId, BattleEnvironment, MoveEffect, MoveId, MoveTarget};

use crate::badge_boosts::BadgeBoosts;
use crate::damage::{BattleRng, STRUGGLE};
use crate::dex::Dex;
use crate::error::BattleError;
use crate::eruption::{eruption_power, is_eruption_effect};
use crate::escape::{ensure_admissible, try_run_from_battle};
use crate::exp::{trainer_faint_exp, wild_faint_exp};
use crate::flail::{flail_power, is_flail_effect};
use crate::hit::{smellingsalt_carry, ScriptCarry};
use crate::leech_seed::leech_seed_residual_damage;
use crate::pokemon::{
    BattlePokemon, ExperienceStep, MoveLearnDecision, PendingMoveLearn, MAX_LEVEL, MOVE_NONE,
};
use crate::secondary;
use crate::stat_change::{self, ChangedStat};
use crate::stat_stage::StatStage;
use crate::status1::{
    bad_poison_residual_damage, burn_residual_damage, draw_freeze_canceller, draws_full_paralysis,
    draws_shed_skin_cure, poison_residual_damage, tick_sleep, try_inflict_sleep, FreezeCanceller,
    SleepTick, Status1,
};
use crate::turn_order::{resolve_order, Order};
use crate::volatile::draws_confusion_self_hit;

pub(crate) mod admission;
pub mod ai_move_history;
#[cfg(test)]
mod ai_move_history_tests;
#[cfg(test)]
mod attract_tests;
pub mod battler_state;
mod events;
mod execute;
pub(crate) mod held_item;
pub(crate) mod opponent_ai;
#[cfg(test)]
mod rollout_tests;
#[cfg(test)]
mod switch_tests;
#[cfg(test)]
mod thaw_hit_tests;
mod trace;
#[cfg(test)]
mod trace_tests;
pub mod trainer;
pub(crate) mod trainer_ai;
#[cfg(test)]
mod truant_tests;

pub use ai_move_history::{
    AiMoveQueries, AiSelector, MoveEffectQueryError, ObservedMoves, MOVE_UNAVAILABLE,
};
pub use battler_state::{BattlerSide, BattlerState, LastLandedMove, PerishSongTurns};
pub use events::{BattleEvent, TurnError};

use opponent_ai::{
    all_known_moves_are_spent, choose_enemy_action_first_battle, choose_enemy_move,
    selectable_slot, EnemyAction,
};
use trainer::TrainerContext;
use trainer_ai::choose_trainer_action;

const NO_MOVE_PRIORITY: i8 = 0;

/// A player's selected turn action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayerAction {
    /// Use the move at this index in the active Pokémon's moveset.
    UseMove(usize),
    /// Attempt to run away.
    Run,
}

/// The result of a finished battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BattleOutcome {
    /// The opposing side has no usable Pokémon.
    PlayerWon,
    /// The player's party has no usable Pokémon: the active member and every
    /// reserve have fainted (`Cmd_checkteamslost`,
    /// `src/battle_script_commands.c:3534`-`:3564`).
    PlayerLost,
    /// The player successfully ran away.
    PlayerRan,
    /// The opponent fled from the scripted first battle.
    WildFled,
}

/// Validates that one complete move-effect pipeline can execute a move in a
/// battle opened in `environment`.
pub(crate) fn ensure_executable(
    dex: &Dex,
    move_id: MoveId,
    environment: Option<BattleEnvironment>,
) -> Result<(), BattleError> {
    let pipeline = execute::MovePipeline::for_move(dex, move_id)?;
    // Outside the classifier, which reports every validator failure as the
    // ordinary-hit one.
    if pipeline == execute::MovePipeline::Camouflage && environment.is_none() {
        return Err(BattleError::MissingBattleEnvironment(move_id));
    }
    Ok(())
}

/// Screens every trainer party member's moves against the player's lead and
/// each reserve that has not fainted, ahead of constructor RNG.
fn ensure_trainer_moves_admissible(
    dex: &Dex,
    party: &[BattlePokemon],
    ai_flags: AiFlags,
    player: &BattlePokemon,
    player_reserves: &[BattlePokemon],
    environment: Option<BattleEnvironment>,
) -> Result<(), BattleError> {
    for mon in party {
        for (index, slot) in mon.moves().iter().enumerate() {
            // A depleted slot must still be real move data, but the AI
            // discards zero-PP slots before scoring and the no-PP abort
            // precedes any effect, so executable/scoreable admission
            // applies only to slots with PP remaining. A fainted member
            // can never act, so it is spared that admission too.
            if slot.move_id == MOVE_NONE {
                return Err(BattleError::PlaceholderMove(index));
            }
            dex.move_data(slot.move_id)?;
            if slot.pp > 0 && !mon.is_fainted() {
                trainer::ensure_move_playable(dex, slot.move_id, ai_flags, environment)?;
                for defender in std::iter::once(player).chain(
                    player_reserves
                        .iter()
                        .filter(|reserve| !reserve.is_fainted()),
                ) {
                    admission::ensure_move_admissible(
                        dex,
                        slot.move_id,
                        mon,
                        defender,
                        environment,
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// An owned single battle driven one turn at a time.
#[derive(Debug, Clone)]
pub struct Battle {
    dex: Dex,
    player: BattlePokemon,
    /// The player's party members other than [`Battle::player`], always in
    /// the order the owning flow passed them.
    /// [`Battle::send_out_next_player_reserve`] returns a fainted active
    /// member to its own position here rather than swapping it into the
    /// sent-out reserve's, so the party order never changes across
    /// replacements, as upstream's `gPlayerParty` records keep their slots
    /// while `gBattlerPartyIndexes` names the active one.
    player_reserves: Vec<BattlePokemon>,
    /// The position of [`Battle::player`] in the party as passed to
    /// [`Battle::new_with_player_reserves`] or
    /// [`Battle::new_trainer_with_player_reserves`]: `0` until a replacement,
    /// and never beyond `player_reserves.len()`. The player-side analogue of
    /// upstream's `gBattlerPartyIndexes` entry for the player's battler.
    player_slot: usize,
    enemy: BattlePokemon,
    run_attempts: u8,
    random_turn_number: u16,
    outcome: Option<BattleOutcome>,
    kind: BattleKind,
    /// `gBattleEnvironment`, read once as the battle opens
    /// (`src/battle_main.c:672`-`:674`).
    environment: Option<BattleEnvironment>,
    turn_counter: u8,
    turn_has_started: bool,
    pending_residual_selection: Option<ChosenMoves>,
    /// Each battler's last actually chosen move slot, `[player, enemy]`:
    /// upstream's `chosenMovePositions`: zero-initialized and never assigned
    /// for a forced Struggle (`pokeemerald/src/battle_main.c:4183`-`:4189`).
    retained_slots: [usize; 2],
    /// `gCurrentMove` (`pokeemerald/include/battle.h`): the most recently
    /// attempted move, `MOVE_NONE` before any has been. A forced trainer
    /// replacement's most-damage fallback reads this stale value as its
    /// base-damage move, matching upstream
    /// (`pokeemerald/src/battle_ai_switch_items.c:772`-`:779`).
    last_move_used: MoveId,
    /// `gDynamicBasePower`: a script's base power, kept across a disobedient
    /// battler's `jumptocalledmove` (`battle_script_commands.c:5743`) and
    /// cleared when the action ends (`battle_util.c:678`).
    dynamic_base_power: Option<u32>,
    /// `sDMG_MULTIPLIER` and the certain `MOVE_EFFECT_REMOVE_PARALYSIS` byte
    /// that `BattleScript_EffectSmellingsalt` leaves before `attackcanceler`.
    /// `jumptocalledmove` clears neither, so a disobedient battler's
    /// replacement move inherits both until its own script overwrites them
    /// (`battle_script_commands.c:5743`-`:5751`, `:3621`-`:3630`); the next
    /// action resets them (`battle_util.c:92`).
    script_carry: ScriptCarry,
    /// Move history, Perish Song, Truant and multi-turn lock state per
    /// battler, `[player, enemy]`, reset whenever a battler leaves or enters
    /// the field.
    battler_states: [BattlerState; 2],
    /// Whether each battler's turn-order slot has begun this turn,
    /// `[player, enemy]`: the singles adapter for upstream's
    /// `GetBattlerTurnOrderNum(target) > gCurrentTurnActionNumber` flinch
    /// guard (`battle_script_commands.c:2561`-`:2565`). A switch, run attempt
    /// or move action all count, whether or not a canceller then stopped it.
    /// Cleared by [`Battle::start_turn`].
    acted_this_turn: [bool; 2],
    /// Events from the battle's opening entry (the initial Trace copies),
    /// delivered ahead of the first turn's events.
    pending_entry_events: Vec<BattleEvent>,
    /// Whether the end-turn pass has started and `TurnValuesCleanUp(FALSE)`
    /// (`pokeemerald/src/battle_main.c:3974`) has not yet run behind it: a
    /// move-learn prompt raised by a residual faint holds the cleanup, and
    /// the replacement it waits for, until the prompt is answered.
    end_turn_cleanup_pending: bool,
    /// The player's identity and badge limit; `None` skips the obedience
    /// gate (every Pokémon obeys).
    player_obedience: Option<crate::obedience::PlayerObedience>,
    /// Whether the active enemy's faint has already run its reward step.
    /// Upstream's `Cmd_getexp` runs once per faint; a forced replacement
    /// refused by [`trace::ensure_trace_reentry_admissible`] leaves the
    /// fainted member active, so a later faint pass must not pay it again.
    /// Cleared when another enemy enters.
    enemy_reward_settled: bool,
}

/// How `Cmd_attackcanceler`'s tail left one action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admission {
    /// The action ended at the abort or the gate; nothing more runs.
    Ended,
    /// The action was announced and its PP spent; it executes.
    Proceed,
    /// A disobedient battler runs the move in `slot` instead
    /// (`DISOBEDIENCE_OTHER` with `gCalledMove` set).
    UsesInstead { slot: usize },
}

#[derive(Debug, Clone)]
enum BattleKind {
    Wild,
    FirstBattle,
    Trainer(TrainerContext),
}

/// What one battler selected this turn, as `GetWhoStrikesFirst(.., FALSE)`
/// still sees it when the end-turn pass rebuilds its order: the chosen move
/// position, read from whichever battler holds it at that point, so a faint
/// replacement or a spent slot changes the priority
/// (`pokeemerald/src/battle_util.c:1199`-`:1210`,
/// `pokeemerald/src/battle_main.c:4690`-`:4748`).
#[derive(Debug, Clone, Copy)]
enum Selection {
    /// A run or flee: no move is selected.
    NoMove,
    /// The move slot chosen at selection.
    Slot(usize),
    /// A forced Struggle: the end-turn comparison reads the battler's
    /// retained slot (`pokeemerald/src/battle_util.c:100`-`:104`).
    Struggle,
}

/// Both battlers' selections. Only the selection is retained from the action
/// phase, never which battler won it.
#[derive(Debug, Clone, Copy)]
struct ChosenMoves {
    player: Selection,
    enemy: Selection,
}

/// A resolved priority pair for one comparison.
#[derive(Debug, Clone, Copy)]
struct ResidualPriorities {
    player: i8,
    enemy: i8,
}

#[derive(Debug, Clone, Copy)]
enum ValidatedPlayerAction {
    /// `slot` is `None` for a forced Struggle: every known move is spent, so
    /// upstream substitutes `MOVE_STRUGGLE` at selection with no PP slot to
    /// deduct from (`AreAllMovesUnusable`, `pokeemerald/src/battle_util.c:1125`-
    /// `:1139`, `:100`-`:104`).
    UseMove {
        slot: Option<usize>,
        move_id: MoveId,
    },
    Run,
}

fn initialize_turn_rng_state(
    player: &BattlePokemon,
    enemy: &BattlePokemon,
    rng: &mut impl BattleRng,
) -> u16 {
    let random_turn_number = rng.next_u16();
    // Upstream seeds a MOVE_NONE order here. A Speed tie consumes RNG even
    // though the order is discarded (`src/battle_main.c:3852`-`:3861`).
    let _initial_order = resolve_order(
        NO_MOVE_PRIORITY,
        NO_MOVE_PRIORITY,
        player.speed_for_turn_order(),
        enemy.speed_for_turn_order(),
        rng,
    );
    random_turn_number
}

/// The lead's badges are the player side's: shared with the reserves, never
/// held by an enemy (`pokeemerald/src/pokemon.c:3407`-`:3420`).
fn assign_stat_badges<'a>(
    player: &mut BattlePokemon,
    player_reserves: &mut [BattlePokemon],
    enemies: impl Iterator<Item = &'a mut BattlePokemon>,
) {
    let badges = player.stat_badges();
    for reserve in player_reserves {
        reserve.set_stat_badges(badges);
    }
    for enemy in enemies {
        enemy.set_stat_badges(BadgeBoosts::NONE);
    }
}

/// Re-reads Deoxys's Speed Forme stats from the EVs the player's side carries
/// in. [`BattlePokemon::gain_evs`] leaves the earning battle's stats alone, as
/// `MonGainEVs` writes only the party copy (`pokemon.c:5988`); upstream's
/// battle-start copy then reads them back through `GetMonData` and
/// `GetDeoxysStat` (`battle_controller_player.c:1641`-`:1645`).
fn refresh_carried_speed_forme_stats(
    player: &mut BattlePokemon,
    player_reserves: &mut [BattlePokemon],
) {
    for mon in std::iter::once(player).chain(player_reserves.iter_mut()) {
        mon.apply_speed_forme_evs();
    }
}

/// Restores every entrant's native typing and ability at battle entry: a
/// battle never starts holding a type change or a Trace copy a previous battle
/// left on a carried mon. Entry reloads both from the party slot, and a Trace
/// holder copies afresh from its new opponent (`SwitchInClearSetData`,
/// `src/battle_main.c:3414`-`:3420`; `Cmd_switchindataupdate`,
/// `src/battle_script_commands.c:4630`-`:4639`). HP, PP and status are the
/// party record's own and stay as they were carried.
fn restore_entrant_native_state<'a>(mons: impl IntoIterator<Item = &'a mut BattlePokemon>) {
    for mon in mons {
        mon.reset_temporary_types();
        mon.clear_traced_ability();
    }
}

impl Battle {
    /// Starts an ordinary wild battle or the scripted first battle.
    ///
    /// The enemy's full moveset is validated before RNG is consumed because
    /// its action selection can choose any slot. Player moves are validated
    /// when selected. The scripted first battle suppresses critical hits,
    /// refuses Run from Pokémon without Run Away, and uses its dedicated
    /// opponent AI.
    ///
    /// Every constructor takes `environment` from its caller and holds it
    /// unchanged. `None` says the caller has none to give; it stands for no
    /// particular environment.
    ///
    /// A depleted enemy slot needs only real move data, not an executable
    /// effect: `Battle::act` fails it as [`BattleEvent::FailedNoPp`] before
    /// running one, matching `Cmd_attackcanceler`'s no-PP jump
    /// (`src/battle_script_commands.c:934`-`:939`). Soundproof's own block
    /// runs earlier still (`:932`-`:933`), but needs only the already-checked
    /// move data, not an executable effect, so it cannot make this unsafe.
    /// Struggle is that jump's one exemption (`:934`) and so the only move a
    /// depleted slot still executes; it has an executable pipeline of its own,
    /// so the relaxation still reaches `Battle::execute_move` with nothing
    /// unresolvable.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::FaintedBattler`] for a fainted participant or
    /// the first move or ability validation error from the enemy's moveset.
    /// Errors leave the RNG untouched.
    pub fn new(
        dex: Dex,
        player: BattlePokemon,
        enemy: BattlePokemon,
        first_battle: bool,
        environment: Option<BattleEnvironment>,
        rng: &mut impl BattleRng,
    ) -> Result<Self, BattleError> {
        Self::new_with_player_reserves(
            dex,
            player,
            Vec::new(),
            enemy,
            first_battle,
            environment,
            rng,
        )
    }

    /// Starts an ordinary wild battle or the scripted first battle with a
    /// player party larger than the active member.
    ///
    /// `player_reserves` is consumed in order under a headless party-order
    /// policy: an active faint sends out the first entry that is not itself
    /// fainted, with no player choice and no party-screen UI
    /// (`Cmd_checkteamslost`, `src/battle_script_commands.c:3534`-`:3564`;
    /// `BattleScript_HandleFaintedMon`'s send-out branch,
    /// `data/battle_scripts_1.s:2830`-`:2896`). [`Battle::new`] is this
    /// constructor with an empty reserve list. A reserve's own moves are
    /// validated as the player selects them, exactly like the active
    /// member's; the enemy's moveset is validated against every non-fainted
    /// reserve up front too, since any of them may face it as a defender
    /// with no further checkpoint before that turn. A fainted reserve is
    /// admitted without that check: `Battle::send_out_next_player_reserve`
    /// never selects it, so it can never become the enemy's defender.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::FaintedBattler`] for a fainted active
    /// participant, or the first move or ability validation error from the
    /// enemy's moveset against the active member or any non-fainted reserve.
    /// A fainted reserve is admitted: it models a player party that already
    /// lost a member before the battle. A non-fainted participant that is
    /// Paralysed with Limber, Poisoned or badly poisoned with Immunity, Burned with Water Veil, asleep with Insomnia or
    /// Vital Spirit, confused with Own Tempo, or holds Intimidate,
    /// Drizzle, Drought or Sand Stream fails with
    /// [`BattleError::UnportedAbilityInteraction`]; so does a Trace holder
    /// that could copy an ability whose interaction with it, or with the
    /// enemy's moves, is unmodelled. A Trace holder copies the opposing
    /// ability before this returns; its [`BattleEvent::TracedAbility`] leads
    /// the first turn's events.
    /// Errors leave the RNG untouched.
    pub fn new_with_player_reserves(
        dex: Dex,
        mut player: BattlePokemon,
        mut player_reserves: Vec<BattlePokemon>,
        mut enemy: BattlePokemon,
        first_battle: bool,
        environment: Option<BattleEnvironment>,
        rng: &mut impl BattleRng,
    ) -> Result<Self, BattleError> {
        refresh_carried_speed_forme_stats(&mut player, &mut player_reserves);
        restore_entrant_native_state(
            std::iter::once(&mut player)
                .chain(player_reserves.iter_mut())
                .chain(std::iter::once(&mut enemy)),
        );
        if player.is_fainted() {
            return Err(BattleError::FaintedBattler(true));
        }
        if enemy.is_fainted() {
            return Err(BattleError::FaintedBattler(false));
        }
        for (index, slot) in enemy.moves().iter().enumerate() {
            // A depleted slot must still be real move data -- not the
            // empty-slot placeholder or an id outside the dex -- but its
            // effect need not be executable; see the no-PP note above.
            if slot.move_id == MOVE_NONE {
                return Err(BattleError::PlaceholderMove(index));
            }
            dex.move_data(slot.move_id)?;
            // Zero-PP moves stop before applying effects, Struggle
            // excepted (`src/battle_script_commands.c:934`-`:939`). A
            // non-fainted reserve becomes this same enemy's defender the
            // moment it is sent out, with no further validation at that
            // point, so every non-fainted reserve is checked here too. A
            // fainted reserve is skipped: `send_out_next_player_reserve`
            // never selects it.
            if slot.pp > 0 {
                ensure_executable(&dex, slot.move_id, environment)?;
                for defender in std::iter::once(&player).chain(
                    player_reserves
                        .iter()
                        .filter(|reserve| !reserve.is_fainted()),
                ) {
                    admission::ensure_move_admissible(
                        &dex,
                        slot.move_id,
                        &enemy,
                        defender,
                        environment,
                    )?;
                }
            }
        }
        admission::ensure_participants_admissible(
            [&player, &enemy].into_iter().chain(
                player_reserves
                    .iter()
                    .filter(|reserve| !reserve.is_fainted()),
            ),
        )?;
        held_item::ensure_participants_hold_playable_items(
            [&player, &enemy].into_iter().chain(
                player_reserves
                    .iter()
                    .filter(|reserve| !reserve.is_fainted()),
            ),
        )?;
        trace::ensure_copies_admissible(&dex, &[&enemy], &player, &player_reserves, environment)?;
        assign_stat_badges(
            &mut player,
            &mut player_reserves,
            std::iter::once(&mut enemy),
        );
        let random_turn_number = initialize_turn_rng_state(&player, &enemy, rng);
        let battler_states = trace::battle_start_states(&player, &enemy);
        let mut battle = Self {
            dex,
            player,
            player_reserves,
            player_slot: 0,
            enemy,
            run_attempts: 0,
            random_turn_number,
            outcome: None,
            kind: if first_battle {
                BattleKind::FirstBattle
            } else {
                BattleKind::Wild
            },
            environment,
            turn_counter: 0,
            turn_has_started: false,
            pending_residual_selection: None,
            retained_slots: [0; 2],
            last_move_used: MOVE_NONE,
            dynamic_base_power: None,
            script_carry: ScriptCarry::default(),
            battler_states,
            acted_this_turn: [false; 2],
            pending_entry_events: Vec::new(),
            end_turn_cleanup_pending: false,
            enemy_reward_settled: false,
            player_obedience: None,
        };
        battle.settle_battle_start_trace()?;
        Ok(battle)
    }

    /// Starts a trainer battle with `party[0]` active and the rest on the
    /// bench. Equivalent to [`Battle::new_trainer_with_player_reserves`] with
    /// no player reserves.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::EmptyTrainerParty`] for an empty party,
    /// [`BattleError::UnknownTrainer`] for an unknown trainer,
    /// [`BattleError::FaintedBattler`] for a fainted active battler, or the
    /// first AI, move, or ability validation error. Errors leave the RNG untouched.
    pub fn new_trainer(
        dex: Dex,
        player: BattlePokemon,
        trainer: TrainerId,
        party: Vec<BattlePokemon>,
        environment: Option<BattleEnvironment>,
        rng: &mut impl BattleRng,
    ) -> Result<Self, BattleError> {
        Self::new_trainer_with_player_reserves(
            dex,
            player,
            Vec::new(),
            trainer,
            party,
            environment,
            rng,
        )
    }

    /// Starts a trainer battle with `party[0]` active and the rest on the
    /// bench, and `player_reserves` under the same ordered, headless
    /// replacement policy as [`Battle::new_with_player_reserves`]
    /// (`Cmd_checkteamslost`, `src/battle_script_commands.c:3534`-`:3564`).
    /// Every trainer party move is additionally validated against every
    /// non-fainted reserve, not just `player`.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::EmptyTrainerParty`] for an empty party,
    /// [`BattleError::UnknownTrainer`] for an unknown trainer,
    /// [`BattleError::FaintedBattler`] for a fainted active battler, or the
    /// first AI, move, or ability validation error against the active member
    /// or any non-fainted reserve, including
    /// [`BattleError::AmbiguousPlayerAbility`] for a two-ability player
    /// member without a trapping ability when the trainer scores with
    /// `CheckBadMove` and some non-fainted party member still has a
    /// PP-positive move. A fainted bench member can never act, so only its
    /// move data is validated. Errors leave the RNG untouched.
    pub fn new_trainer_with_player_reserves(
        dex: Dex,
        mut player: BattlePokemon,
        mut player_reserves: Vec<BattlePokemon>,
        trainer: TrainerId,
        mut party: Vec<BattlePokemon>,
        environment: Option<BattleEnvironment>,
        rng: &mut impl BattleRng,
    ) -> Result<Self, BattleError> {
        refresh_carried_speed_forme_stats(&mut player, &mut player_reserves);
        restore_entrant_native_state(
            std::iter::once(&mut player)
                .chain(player_reserves.iter_mut())
                .chain(party.iter_mut()),
        );
        if party.is_empty() {
            return Err(BattleError::EmptyTrainerParty(trainer));
        }
        let data = trainer::trainer_data(trainer)?;
        trainer_ai::ensure_supported_flags(data.ai_flags)?;
        held_item::ensure_trainer_bag_unused(&data.items)?;
        if player.is_fainted() {
            return Err(BattleError::FaintedBattler(true));
        }
        if party[0].is_fainted() {
            return Err(BattleError::FaintedBattler(false));
        }
        ensure_trainer_moves_admissible(
            &dex,
            &party,
            data.ai_flags,
            &player,
            &player_reserves,
            environment,
        )?;

        admission::ensure_participants_admissible(
            std::iter::once(&player)
                .chain(party.iter().filter(|mon| !mon.is_fainted()))
                .chain(
                    player_reserves
                        .iter()
                        .filter(|reserve| !reserve.is_fainted()),
                ),
        )?;

        held_item::ensure_participants_hold_playable_items(
            std::iter::once(&player)
                .chain(party.iter().filter(|mon| !mon.is_fainted()))
                .chain(
                    player_reserves
                        .iter()
                        .filter(|reserve| !reserve.is_fainted()),
                ),
        )?;

        // An all-spent battler is diverted to Struggle before the AI picks a
        // move (`battle_main.c:4183`-`:4191`), and PP never refills in
        // battle, so only a party that can still score reads the target's
        // ability.
        let party_can_score = party
            .iter()
            .any(|mon| !mon.is_fainted() && !all_known_moves_are_spent(mon));
        if party_can_score && data.ai_flags.contains(AiFlags::CHECK_BAD_MOVE) {
            for target in std::iter::once(&player).chain(
                player_reserves
                    .iter()
                    .filter(|reserve| !reserve.is_fainted()),
            ) {
                trainer_ai::ensure_target_ability_unambiguous(target)?;
            }
        }

        let usable_party: Vec<&BattlePokemon> =
            party.iter().filter(|mon| !mon.is_fainted()).collect();
        trace::ensure_copies_admissible(
            &dex,
            &usable_party,
            &player,
            &player_reserves,
            environment,
        )?;
        assign_stat_badges(&mut player, &mut player_reserves, party.iter_mut());
        let enemy = party.remove(0);
        let random_turn_number = initialize_turn_rng_state(&player, &enemy, rng);
        let battler_states = trace::battle_start_states(&player, &enemy);
        let mut battle = Self {
            dex,
            player,
            player_reserves,
            player_slot: 0,
            enemy,
            run_attempts: 0,
            random_turn_number,
            outcome: None,
            kind: BattleKind::Trainer(TrainerContext::new(trainer, data, party)),
            environment,
            turn_counter: 0,
            turn_has_started: false,
            pending_residual_selection: None,
            retained_slots: [0; 2],
            last_move_used: MOVE_NONE,
            dynamic_base_power: None,
            script_carry: ScriptCarry::default(),
            battler_states,
            acted_this_turn: [false; 2],
            pending_entry_events: Vec::new(),
            end_turn_cleanup_pending: false,
            enemy_reward_settled: false,
            player_obedience: None,
        };
        battle.settle_battle_start_trace()?;
        Ok(battle)
    }

    /// Supplies the player's identity and badge limit so the pre-PP
    /// obedience gate runs for Pokémon of another original trainer
    /// (`IsMonDisobedient`, `src/battle_util.c:3923`-`:4038`).
    ///
    /// A context holding stat badges applies them via
    /// [`Battle::with_stat_badges`]; one holding none keeps the lead's own.
    #[must_use]
    pub fn with_player_obedience(mut self, obedience: crate::obedience::PlayerObedience) -> Self {
        let badges = obedience.stat_badges();
        self.player_obedience = Some(obedience);
        if badges.is_none() {
            self
        } else {
            self.with_stat_badges(badges)
        }
    }

    /// Gives the player's side its [`BadgeBoosts`] from here on. The opening
    /// Speed comparison, and its tie draw, already ran in the constructor: set
    /// [`BattlePokemon::with_stat_badges`] on the lead beforehand to include it.
    #[must_use]
    pub fn with_stat_badges(mut self, badges: BadgeBoosts) -> Self {
        self.player.set_stat_badges(badges);
        for reserve in &mut self.player_reserves {
            reserve.set_stat_badges(badges);
        }
        self
    }

    /// The identity and badge limit the obedience gate runs on, if supplied.
    #[must_use]
    pub const fn player_obedience(&self) -> Option<&crate::obedience::PlayerObedience> {
        self.player_obedience.as_ref()
    }

    /// Returns the opponent's trainer context, if this is a trainer battle.
    #[must_use]
    pub const fn trainer(&self) -> Option<&TrainerContext> {
        match &self.kind {
            BattleKind::Trainer(context) => Some(context),
            BattleKind::Wild | BattleKind::FirstBattle => None,
        }
    }

    /// Returns a battler's move history, Perish Song and Truant state.
    #[must_use]
    pub const fn battler_state(&self, side: BattlerSide) -> &BattlerState {
        &self.battler_states[side.index()]
    }

    const fn is_first_battle(&self) -> bool {
        matches!(self.kind, BattleKind::FirstBattle)
    }

    /// The environment the battle was constructed with.
    #[must_use]
    pub const fn environment(&self) -> Option<BattleEnvironment> {
        self.environment
    }

    /// Returns the zero-based battle-turn counter used by trainer AI.
    #[must_use]
    pub const fn turn_counter(&self) -> u8 {
        self.turn_counter
    }

    /// Returns the player's active Pokémon.
    #[must_use]
    pub const fn player(&self) -> &BattlePokemon {
        &self.player
    }

    /// Returns every player-side party member in the order it was passed to
    /// [`Battle::new_with_player_reserves`] or
    /// [`Battle::new_trainer_with_player_reserves`] -- the starting active
    /// member first, then each reserve -- whichever member is active now.
    ///
    /// The position is the stable link back to the caller's party slot: it
    /// survives every replacement, so two members that share species,
    /// personality, and original trainer id still reconcile to their own
    /// slots. Each entry carries its final HP, PP, and experience state;
    /// its identity ([`BattlePokemon::personality`],
    /// [`BattlePokemon::original_trainer_id`]) remains available for the
    /// owning flow to check each slot's record against, as it already does
    /// for a single lead.
    pub fn player_members(&self) -> impl Iterator<Item = &BattlePokemon> {
        let (before, after) = self.player_reserves.split_at(self.player_slot);
        before
            .iter()
            .chain(std::iter::once(&self.player))
            .chain(after.iter())
    }

    /// Returns where the active player Pokémon sits in the order
    /// [`Battle::player_members`] yields -- `0` until a replacement, as
    /// upstream's `gBattlerPartyIndexes` entry for the player's battler
    /// names the member out. When no member started fainted, every member
    /// before it was out at some point, because a replacement always takes the
    /// first reserve that has not fainted.
    #[must_use]
    pub const fn player_position(&self) -> usize {
        self.player_slot
    }

    /// Returns the opponent's active Pokémon.
    #[must_use]
    pub const fn enemy(&self) -> &BattlePokemon {
        &self.enemy
    }

    /// Returns the outcome once the battle has ended.
    #[must_use]
    pub const fn outcome(&self) -> Option<BattleOutcome> {
        self.outcome
    }

    /// Returns the level-up move waiting for a learn or decline decision.
    ///
    /// A pending decision blocks another turn and defers the battle outcome or
    /// trainer replacement until [`Battle::resolve_move_learn`] resolves it.
    #[must_use]
    pub const fn pending_move_learn(&self) -> Option<PendingMoveLearn> {
        self.player.pending_move_learn()
    }

    /// Resolves the pending move-learning decision and returns its ordered events.
    ///
    /// Another prompt may follow immediately. Resolving the final prompt also
    /// releases any deferred replacement, prize money, and battle outcome, and
    /// then runs the residual pass the prompt held back — `rng` feeds that
    /// released pass, at the stream position it would have drawn from had no
    /// prompt deferred it.
    ///
    /// # Errors
    ///
    /// Returns [`TurnError`] in two kinds.
    ///
    /// Refused before anything commits, with no events: the battle and `rng`
    /// are left as they were, the decision stays pending, and a retry meets
    /// the same state. These are [`BattleError::NoMoveLearnPending`] when no
    /// decision is waiting, [`BattleError::InvalidMoveSlot`] for an invalid
    /// replacement slot, [`BattleError::HmMoveCantBeForgotten`] for an HM
    /// replacement, and [`BattleError::UnportedAbilityInteraction`] when the
    /// released trainer replacement or the Trace copy that follows it would
    /// reach an interaction the engine does not model.
    ///
    /// Stopped inside the released residual pass or the faint handling behind
    /// it, which draw from `rng`: the decision is committed and the error
    /// carries every event committed before it, as [`Battle::take_turn`]
    /// reports the same failure in an ordinary turn. Neither battle state nor
    /// `rng` is rolled back, and the end-of-turn cleanup still runs behind the
    /// refusal. These are [`BattleError::UnportedAbilityInteraction`]
    /// when a Trace copy or replacement there is refused, and
    /// [`BattleError::UnknownSpecies`] when the pass fells a battler whose
    /// reward needs a dex lookup.
    pub fn resolve_move_learn(
        &mut self,
        decision: MoveLearnDecision,
        rng: &mut impl BattleRng,
    ) -> Result<Vec<BattleEvent>, TurnError> {
        let asked_move = self
            .player
            .pending_move_learn()
            .ok_or(BattleError::NoMoveLearnPending)?
            .move_id();
        // The answer, the released replacement and the Trace drain draw no
        // RNG, so they run on a copy that replaces the battle only once every
        // step has been admitted; a refusal leaves the prompt pending.
        let mut staged = self.clone();
        let resolution = staged.player.resolve_move_learn(&staged.dex, decision)?;

        let mut events = Vec::new();
        match resolution.learned {
            Some(learned) => events.push(BattleEvent::MoveReplaced {
                learned: learned.move_id,
                forgotten: learned.forgotten,
                slot: learned.slot,
            }),
            None => events.push(BattleEvent::MoveLearnDeclined {
                move_id: asked_move,
            }),
        }
        events.extend(
            resolution
                .steps
                .into_iter()
                .map(|step| staged.experience_event(step)),
        );
        if let Some(next) = resolution.next {
            events.push(BattleEvent::MoveLearnPrompt {
                move_id: next.move_id(),
            });
            *self = staged;
            return Ok(events);
        }
        staged.settle_fainted_enemy(&mut events)?;
        staged.resolve_trace_queue(&mut events)?;
        *self = staged;
        // The released pass draws from the caller's `rng`, which cannot be
        // rewound, so a refusal from here on keeps what it committed.
        match self.run_released_residuals(&mut events, rng) {
            Ok(()) => Ok(events),
            Err(error) => Err(TurnError { events, error }),
        }
    }

    /// Runs the residual pass a move-learn prompt held back, the faint
    /// handling behind it, and the end-of-turn cleanup.
    fn run_released_residuals(
        &mut self,
        events: &mut Vec<BattleEvent>,
        rng: &mut impl BattleRng,
    ) -> Result<(), BattleError> {
        // Upstream's yes/no box sits inside `HandleFaintedMonActions`,
        // which every path to the residual pass crosses first
        // (`src/battle_util.c:1912`-`:1923`).
        if let Some(chosen) = self.pending_residual_selection.take() {
            return self.run_end_of_turn_pass(chosen, events, rng);
        }
        self.finish_end_turn_cleanup();
        Ok(())
    }

    /// The cleanup runs behind a refusal too: the refusal is an engine limit,
    /// not a turn the battle can replay, so the cleanup it owes must not wait
    /// on a later turn that may never complete one.
    fn run_end_of_turn_pass(
        &mut self,
        chosen: ChosenMoves,
        events: &mut Vec<BattleEvent>,
        rng: &mut impl BattleRng,
    ) -> Result<(), BattleError> {
        // Upstream zeroes `gCurrentMove` as each action closes, before the
        // residual pass runs, regardless of a move-learn prompt deferring that
        // pass to a later call (`pokeemerald/src/battle_util.c:658`-`:671`).
        self.last_move_used = MOVE_NONE;
        let settled = self
            .residual_effects(chosen, events, rng)
            .and_then(|()| self.handle_fainted_mons(events));
        self.finish_end_turn_cleanup();
        settled
    }

    /// Returns the number of ordinary run attempts made in this battle. A
    /// Run Away holder's escape does not advance this counter
    /// (`pokeemerald/src/battle_util.c:427`-`:447`, `:475`).
    #[must_use]
    pub const fn run_tries(&self) -> u8 {
        self.run_attempts
    }

    /// Returns the turn-number draw captured during construction or turn start.
    #[must_use]
    pub const fn random_turn_number(&self) -> u16 {
        self.random_turn_number
    }

    fn validate_player_move(&self, index: usize) -> Result<MoveId, BattleError> {
        let slot = self
            .player
            .moves()
            .get(index)
            .ok_or(BattleError::InvalidMoveSlot(index))?;
        if !selectable_slot(Some(slot.move_id)) {
            return Err(BattleError::PlaceholderMove(index));
        }
        // `Cmd_attackcanceler`'s no-PP abort exempts Struggle
        // (`battle_script_commands.c:934`).
        if slot.pp == 0 && slot.move_id != STRUGGLE {
            return Err(BattleError::NoPpRemaining(index));
        }
        self.ensure_move_admissible(slot.move_id, &self.player, &self.enemy)?;
        Ok(slot.move_id)
    }

    /// The pipeline and ability-interaction screens for one battler using
    /// `move_id` on the other.
    fn ensure_move_admissible(
        &self,
        move_id: MoveId,
        attacker: &BattlePokemon,
        defender: &BattlePokemon,
    ) -> Result<(), BattleError> {
        ensure_executable(&self.dex, move_id, self.environment)?;
        admission::ensure_move_admissible(&self.dex, move_id, attacker, defender, self.environment)
    }

    /// Screens, before the turn's first draw, the moves a disobedient draw
    /// could run in place of the selected one: the drawn move is known only
    /// after the gate's draws, too late to refuse a Camouflage it cannot run
    /// or an attack that stops being admissible once the enemy Camouflages.
    fn screen_disobedient_alternates(
        &self,
        action: ValidatedPlayerAction,
    ) -> Result<(), BattleError> {
        // A forced Struggle has every slot spent, so there is no alternate.
        let ValidatedPlayerAction::UseMove {
            slot: Some(chosen), ..
        } = action
        else {
            return Ok(());
        };
        if !self
            .player_obedience
            .is_some_and(|obedience| obedience.may_use_another_move(&self.player))
        {
            return Ok(());
        }
        // A locked battler skips the gate (`Cmd_attackcanceler`,
        // `battle_script_commands.c:944`). Only an enemy Spite emptying the
        // locked move can release the lock before an action that still runs.
        if self
            .battler_state(BattlerSide::Player)
            .locked_move()
            .is_some()
            && !self
                .enemy
                .moves()
                .iter()
                .any(|slot| slot.move_id == MoveId::SPITE && slot.pp > 0)
        {
            return Ok(());
        }
        for (index, slot) in self.player.moves().iter().enumerate() {
            if index == chosen || slot.pp == 0 {
                continue;
            }
            if slot.move_id == MoveId::CAMOUFLAGE {
                self.ensure_move_admissible(slot.move_id, &self.player, &self.enemy)?;
            } else if secondary::ensure_admissible(
                &self.dex,
                slot.move_id,
                &self.player,
                &self.enemy,
            )
            .is_ok()
            {
                // A move today's typing already refuses keeps its refusal
                // at the draw.
                admission::ensure_move_admissible(
                    &self.dex,
                    slot.move_id,
                    &self.player,
                    &self.enemy,
                    self.environment,
                )?;
            }
        }
        Ok(())
    }

    /// Re-screens the enemy's moveset with [`admission::ensure_move_admissible`],
    /// the same PP gate construction used, against the current battlers
    /// rather than the ones construction saw; see the crate root docs for why.
    fn revalidate_enemy_admission(&self) -> Result<(), BattleError> {
        // A locked enemy can select nothing but its locked move.
        if let Some(locked) = self.battler_state(BattlerSide::Enemy).locked_move() {
            return self.ensure_move_admissible(locked, &self.enemy, &self.player);
        }
        for slot in self.enemy.moves() {
            if slot.pp > 0 {
                self.ensure_move_admissible(slot.move_id, &self.enemy, &self.player)?;
            }
        }
        Ok(())
    }

    /// Resolves one player action and returns the resulting events in order.
    ///
    /// The action is validated before RNG is consumed. The opponent then chooses
    /// an action before a run attempt or move ordering resolves. A battler
    /// locked into a move ([`BattlerState::locked_move`]) is not asked: the
    /// player's submitted action is replaced by the locked move, and the
    /// opponent's choice draws nothing.
    ///
    /// # Errors
    ///
    /// Returns [`TurnError`] for an invalid state or action. Pre-turn failures
    /// consume no RNG and contain no events, and keep any opening
    /// [`BattleEvent::TracedAbility`] for the next valid turn. A pending move-learning decision
    /// takes precedence over an existing outcome. A refusal inside the
    /// end-of-turn faint handling still runs the end-of-turn cleanup, and the
    /// error carries the events committed before it.
    pub fn take_turn(
        &mut self,
        player_action: PlayerAction,
        rng: &mut impl BattleRng,
    ) -> Result<Vec<BattleEvent>, TurnError> {
        let mut events = Vec::new();
        match self.resolve_turn(player_action, rng, &mut events) {
            Ok(()) => Ok(events),
            Err(error) => Err(TurnError { events, error }),
        }
    }

    /// Run Away or equal-or-greater raw Speed escapes without a draw and ends
    /// the turn before the enemy acts (`pokeemerald/src/battle_util.c:427-447,463-481`).
    fn escape_is_guaranteed(&self, action: ValidatedPlayerAction) -> bool {
        matches!(action, ValidatedPlayerAction::Run)
            && (self.player.ability() == AbilityId::RUN_AWAY
                || self.player.stats().speed >= self.enemy.stats().speed)
    }

    fn resolve_turn(
        &mut self,
        player_action: PlayerAction,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let player_action = self.validate_player_action(player_action)?;
        if !self.escape_is_guaranteed(player_action) {
            self.revalidate_enemy_admission()?;
        }
        self.screen_disobedient_alternates(player_action)?;
        events.append(&mut self.pending_entry_events);
        self.start_turn(rng);
        let enemy_action = self.choose_enemy_action(rng)?;
        self.resolve_selected_actions(player_action, enemy_action, rng, events)
    }

    /// Resolves the turn's two selected actions, then the end-of-turn pass.
    fn resolve_selected_actions(
        &mut self,
        player_action: ValidatedPlayerAction,
        enemy_action: EnemyAction,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        if let EnemyAction::Switch(slot) = enemy_action {
            let incoming = match &self.kind {
                BattleKind::Trainer(context) => context.switch_target(slot)?,
                BattleKind::Wild | BattleKind::FirstBattle => {
                    return Err(BattleError::InvalidTrainerSwitch(slot));
                }
            };
            if let ValidatedPlayerAction::UseMove { move_id, .. } = player_action {
                // The player's move was admitted against the outgoing defender.
                secondary::ensure_admissible(&self.dex, move_id, &self.player, incoming)?;
            }
            // A switch precedes every player move, so the entrant copies the
            // ability the player holds now.
            trace::ensure_trace_reentry_admissible(incoming, &self.player)?;
        }
        let chosen = ChosenMoves {
            player: match player_action {
                ValidatedPlayerAction::UseMove {
                    slot: Some(slot), ..
                } => Selection::Slot(slot),
                ValidatedPlayerAction::UseMove { slot: None, .. } => Selection::Struggle,
                ValidatedPlayerAction::Run => Selection::NoMove,
            },
            enemy: match enemy_action {
                EnemyAction::Move(slot) => Selection::Slot(slot),
                EnemyAction::Struggle => Selection::Struggle,
                EnemyAction::Flee | EnemyAction::Switch(_) => Selection::NoMove,
            },
        };
        if let Selection::Slot(slot) = chosen.player {
            self.retained_slots[0] = slot;
        }
        if let Selection::Slot(slot) = chosen.enemy {
            self.retained_slots[1] = slot;
        }
        let priorities = self.priorities_of(chosen, false)?;
        match player_action {
            ValidatedPlayerAction::UseMove { slot, move_id, .. } => {
                self.resolve_move_exchange(slot, move_id, priorities, enemy_action, rng, events)?;
            }
            ValidatedPlayerAction::Run => {
                self.resolve_run_attempt(enemy_action, rng, events)?;
                if self.outcome.is_some() {
                    return Ok(());
                }
            }
        }

        self.pass_turn(chosen, events, rng)
    }

    fn validate_player_action(
        &self,
        action: PlayerAction,
    ) -> Result<ValidatedPlayerAction, BattleError> {
        if let Some(pending) = self.player.pending_move_learn() {
            return Err(BattleError::MoveLearnPending(pending.move_id()));
        }
        if self.outcome.is_some() {
            return Err(BattleError::BattleAlreadyOver);
        }
        if let Some(locked) = self.battler_state(BattlerSide::Player).locked_move() {
            return self.validate_locked_player_action(action, locked);
        }

        match action {
            PlayerAction::Run => match self.kind {
                BattleKind::Trainer(_) => Err(BattleError::NoRunningFromTrainer),
                // Run Away is admitted before this refusal
                // (`pokeemerald/src/battle_main.c:4038`-`:4039`, `:4078`-`:4082`).
                BattleKind::FirstBattle => {
                    if self.player.ability() == AbilityId::RUN_AWAY {
                        Ok(ValidatedPlayerAction::Run)
                    } else {
                        Err(BattleError::RunForbidden)
                    }
                }
                BattleKind::Wild => {
                    ensure_admissible(&self.player, &self.enemy)?;
                    Ok(ValidatedPlayerAction::Run)
                }
            },
            // `AreAllMovesUnusable` (`pokeemerald/src/battle_util.c:1125`-
            // `:1139`) forces Struggle before the chosen slot is read; the
            // cursor can only name an existing slot
            // (`src/battle_controller_player.c:552`-`:597`).
            PlayerAction::UseMove(slot) if all_known_moves_are_spent(&self.player) => {
                if slot >= self.player.moves().len() {
                    return Err(BattleError::InvalidMoveSlot(slot));
                }
                Ok(ValidatedPlayerAction::UseMove {
                    slot: None,
                    move_id: STRUGGLE,
                })
            }
            PlayerAction::UseMove(slot) => Ok(ValidatedPlayerAction::UseMove {
                slot: Some(slot),
                move_id: self.validate_player_move(slot)?,
            }),
        }
    }

    /// A locked battler never reaches the action menu or the move list
    /// (`pokeemerald/src/battle_main.c:4160`-`:4163`): whatever the caller
    /// submitted, the action is the locked move from the slot last chosen,
    /// which `HandleAction_UseMove` reads without a PP test
    /// (`pokeemerald/src/battle_util.c:107`-`:110`). Only a slot outside the
    /// moveset is still refused.
    fn validate_locked_player_action(
        &self,
        action: PlayerAction,
        locked: MoveId,
    ) -> Result<ValidatedPlayerAction, BattleError> {
        if let PlayerAction::UseMove(slot) = action {
            if slot >= self.player.moves().len() {
                return Err(BattleError::InvalidMoveSlot(slot));
            }
        }
        self.ensure_move_admissible(locked, &self.player, &self.enemy)?;
        Ok(ValidatedPlayerAction::UseMove {
            slot: Some(self.retained_slots[0]),
            move_id: locked,
        })
    }

    fn start_turn(&mut self, rng: &mut impl BattleRng) {
        if self.turn_has_started {
            self.turn_counter = self.turn_counter.saturating_add(1);
        }
        self.turn_has_started = true;
        self.acted_this_turn = [false; 2];
        self.random_turn_number = rng.next_u16();
    }

    fn choose_enemy_action(
        &mut self,
        rng: &mut impl BattleRng,
    ) -> Result<EnemyAction, BattleError> {
        // A locked enemy skips its AI and consumes no draw
        // (`pokeemerald/src/battle_main.c:4160`-`:4163`); the slot it last
        // chose holds the locked move.
        if self
            .battler_state(BattlerSide::Enemy)
            .locked_move()
            .is_some()
        {
            return Ok(EnemyAction::Move(self.retained_slots[1]));
        }
        match &self.kind {
            BattleKind::FirstBattle => Ok(choose_enemy_action_first_battle(
                &self.enemy,
                &self.player,
                rng,
            )),
            BattleKind::Trainer(context) => {
                // `ChooseMoveOrAction_Singles` samples the target's last move
                // before any scoring flag runs, but only once the enemy has a
                // move to choose (`battle_main.c:4183`-`:4191`).
                if !all_known_moves_are_spent(&self.enemy) {
                    self.battler_states[BattlerSide::Player.index()].observe_last_move_for_ai();
                }
                choose_trainer_action(
                    &self.dex,
                    &self.enemy,
                    &self.player,
                    context.ai_flags(),
                    self.turn_counter,
                    self.battler_states[BattlerSide::Player.index()].last_move_for_ai(),
                    rng,
                )
            }
            BattleKind::Wild => Ok(match choose_enemy_move(&self.enemy, rng) {
                Some(index) => EnemyAction::Move(index),
                None => EnemyAction::Struggle,
            }),
        }
    }

    fn resolve_run_attempt(
        &mut self,
        enemy_action: EnemyAction,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        self.acted_this_turn[0] = true;
        // Run Away escapes with no draw and no `run_tries` increment
        // (`pokeemerald/src/battle_util.c:427`-`:447`, `:475`).
        let success = if self.player.ability() == AbilityId::RUN_AWAY {
            true
        } else {
            // Escape uses raw battle stats, not stage-modified turn-order
            // Speed (`src/battle_util.c:463`-`:465`).
            let success = try_run_from_battle(
                self.player.stats().speed,
                self.enemy.stats().speed,
                self.run_attempts,
                rng,
            );
            self.run_attempts = self.run_attempts.wrapping_add(1);
            success
        };
        events.push(BattleEvent::RunAttempt {
            by_player: true,
            success,
        });
        if success {
            self.finish(events, BattleOutcome::PlayerRan);
            return Ok(());
        }
        self.resolve_enemy_action(enemy_action, rng, events)
    }

    /// Priorities of the two selections against the battlers as they stand
    /// now; a missing slot reads as no move.
    ///
    /// `end_turn` is the rebuilt end-turn comparison, which reads a forced
    /// Struggle's retained slot instead of Struggle.
    fn priorities_of(
        &self,
        chosen: ChosenMoves,
        end_turn: bool,
    ) -> Result<ResidualPriorities, BattleError> {
        let slot_priority = |battler: &BattlePokemon, slot: usize| {
            battler.moves().get(slot).map_or(Ok(NO_MOVE_PRIORITY), |m| {
                self.dex.move_data(m.move_id).map(|data| data.priority)
            })
        };
        let priority =
            |selection: Selection, battler: &BattlePokemon, retained: usize| match selection {
                Selection::NoMove => Ok(NO_MOVE_PRIORITY),
                Selection::Slot(slot) => slot_priority(battler, slot),
                Selection::Struggle if end_turn => slot_priority(battler, retained),
                Selection::Struggle => self.dex.move_data(STRUGGLE).map(|data| data.priority),
            };
        Ok(ResidualPriorities {
            player: priority(chosen.player, &self.player, self.retained_slots[0])?,
            enemy: priority(chosen.enemy, &self.enemy, self.retained_slots[1])?,
        })
    }

    fn resolve_move_exchange(
        &mut self,
        player_slot: Option<usize>,
        player_move: MoveId,
        priorities: ResidualPriorities,
        enemy_action: EnemyAction,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        // `SetActionsAndBattlersTurnOrder` queues switch actions ahead of
        // every move action, so a switch consumes no order comparison
        // (`pokeemerald/src/battle_main.c:4817`-`:4847`).
        if matches!(enemy_action, EnemyAction::Switch(_)) {
            self.resolve_enemy_action(enemy_action, rng, events)?;
            self.act(true, player_move, player_slot, rng, events)?;
            return Ok(());
        }
        let order = resolve_order(
            priorities.player,
            priorities.enemy,
            self.player.speed_for_turn_order(),
            self.enemy.speed_for_turn_order(),
            rng,
        );

        match order {
            Order::AttackerFirst => {
                self.act(true, player_move, player_slot, rng, events)?;
                if self.both_battlers_can_act() {
                    self.resolve_enemy_action(enemy_action, rng, events)?;
                }
            }
            Order::DefenderFirst => {
                self.resolve_enemy_action(enemy_action, rng, events)?;
                if self.both_battlers_can_act() {
                    self.act(true, player_move, player_slot, rng, events)?;
                }
            }
        }
        Ok(())
    }

    fn both_battlers_can_act(&self) -> bool {
        self.outcome.is_none() && !self.player.is_fainted() && !self.enemy.is_fainted()
    }

    fn pass_turn(
        &mut self,
        chosen: ChosenMoves,
        events: &mut Vec<BattleEvent>,
        rng: &mut impl BattleRng,
    ) -> Result<(), BattleError> {
        // Upstream reaches `HandleFaintedMonActions` twice a turn: from each
        // action's own `Cmd_end`, and again behind `BattleTurnPassed`'s
        // residual pass (`src/battle_main.c:549`, `:3960`-`:3968`).
        self.handle_fainted_mons(events)?;
        if self.player.pending_move_learn().is_some() {
            self.pending_residual_selection = Some(chosen);
            return Ok(());
        }
        self.run_end_of_turn_pass(chosen, events, rng)
    }

    /// `BattleTurnPassed`'s closing `TurnValuesCleanUp(FALSE)`, which runs
    /// after the end-turn effects and `HandleFaintedMonActions` have settled
    /// and decrements every battler's `isFirstTurn`
    /// (`pokeemerald/src/battle_main.c:3960`-`:3974`, `:4875`-`:4876`). A
    /// replacement sent out behind the residual pass is therefore already past
    /// its suppressed turn, while one sent out earlier this turn is not.
    /// Runs even when the faint handling decided the battle or refused, and
    /// waits while a move-learn prompt holds the replacement back.
    fn finish_end_turn_cleanup(&mut self) {
        if !self.end_turn_cleanup_pending {
            return;
        }
        // The cleanup is unconditional once the end-turn pass ran, a decided
        // battle included: `BattleTurnPassed` reaches it after
        // `HandleFaintedMonActions` whatever `gBattleOutcome` says
        // (`pokeemerald/src/battle_main.c:3968`-`:3974`).
        if self.player.pending_move_learn().is_some() {
            return;
        }
        for state in &mut self.battler_states {
            state.tick_first_turn();
        }
        self.end_turn_cleanup_pending = false;
    }

    fn residual_effects(
        &mut self,
        chosen: ChosenMoves,
        events: &mut Vec<BattleEvent>,
        rng: &mut impl BattleRng,
    ) -> Result<(), BattleError> {
        // `HandleEndTurn_ContinueBattle` clears every battler's flinch before
        // `BattleTurnPassed` runs the residual pass, whether or not a canceller
        // consumed it (`src/battle_main.c:3941`-`:3945`).
        self.player.volatiles_mut().take_flinched();
        self.enemy.volatiles_mut().take_flinched();
        if self.outcome.is_some() {
            return Ok(());
        }
        // `DoFieldEndTurnEffects` rebuilds `gBattlerByTurnOrder` from battler
        // identity and compares the pair afresh, at the battlers' current
        // Speed, so a Speed-stage change or a surviving tie is re-decided
        // rather than inherited from the action phase
        // (`src/battle_util.c:1199`-`:1210`).
        let priorities = self.priorities_of(chosen, true)?;
        self.end_turn_cleanup_pending = true;
        let order = resolve_order(
            priorities.player,
            priorities.enemy,
            self.player.speed_for_turn_order(),
            self.enemy.speed_for_turn_order(),
            rng,
        );
        // `DoBattlerEndTurnEffects` walks that rebuilt order and within each battler's pass reaches
        // ENDTURN_ABILITIES (Shed Skin, Speed Boost) before ENDTURN_ITEMS1 (Oran Berry),
        // ENDTURN_ITEMS1 before ENDTURN_LEECH_SEED, ENDTURN_LEECH_SEED before
        // ENDTURN_POISON, ENDTURN_POISON before ENDTURN_BURN, and
        // ENDTURN_BURN before ENDTURN_CHARGE
        // (`src/battle_util.c:1442`-`:1474`, `:1494`-`:1560`).
        let player_first = matches!(order, Order::AttackerFirst);
        for is_player in [player_first, !player_first] {
            let already_fainted = if is_player {
                self.player.is_fainted()
            } else {
                self.enemy.is_fainted()
            };
            if already_fainted {
                continue;
            }
            self.apply_shed_skin_residual(is_player, rng, events);
            self.apply_speed_boost_residual(is_player, events);
            self.apply_truant_residual(is_player);
            self.apply_held_item_residual(is_player, events);
            if self.apply_leech_seed_residual(is_player, events) {
                // `BattleScript_LeechSeedTurnDrain` ends in `end2` without
                // `checkteamslost`, so a drain that fells the battler cannot
                // end the battle here, unlike poison and burn
                // (`data/battle_scripts_1.s:3265`-`:3284`, `:3736`-`:3753`).
                // The rest of this battler's pass is skipped, and the other
                // battler's pass still runs.
                continue;
            }
            self.apply_poison_residual(is_player, events);
            self.apply_bad_poison_residual(is_player, events);
            self.apply_burn_residual(is_player, events);
            if is_player {
                self.player.volatiles_mut().tick_charge();
            } else {
                self.enemy.volatiles_mut().tick_charge();
            }
            self.apply_yawn_residual(is_player, rng, events);
            let now_fainted = if is_player {
                self.player.is_fainted()
            } else {
                self.enemy.is_fainted()
            };
            if now_fainted {
                self.settle_faint(is_player, events);
                if self.fainting_decides_the_battle(is_player) {
                    break;
                }
            }
        }
        Ok(())
    }

    /// `ENDTURN_YAWN` (`pokeemerald/src/battle_util.c:1753`-`:1771`): a living
    /// drowsy battler ticks once per end of turn, after its own Charge tick.
    /// The first tick draws nothing. The expiring tick clears the drowsiness
    /// and, only if sleep can land, draws one `(Random() & 3) + 2` duration
    /// ([`try_inflict_sleep`]); a refused expiry is silent and draws nothing.
    /// Landed sleep releases the sleeper's multi-turn lock (`:1761`); a
    /// refused expiry leaves it.
    fn apply_yawn_residual(
        &mut self,
        is_player: bool,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) {
        let battler = if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if battler.is_fainted() || !battler.volatiles_mut().tick_yawn() {
            return;
        }
        let Some(asleep) = try_inflict_sleep(battler.status1(), battler.ability(), rng) else {
            return;
        };
        battler.set_status1(asleep);
        self.cancel_multi_turn_moves(is_player);
        events.push(BattleEvent::FellAsleepFromYawn {
            by_player: is_player,
        });
    }

    fn fainting_decides_the_battle(&self, is_player: bool) -> bool {
        // `Cmd_checkteamslost` totals a whole party's HP
        // (`src/battle_script_commands.c:3534`-`:3577`); the player side is
        // exhausted only once its active member and every reserve have
        // fainted.
        if is_player {
            return self.usable_player_reserves() == 0;
        }
        match &self.kind {
            BattleKind::Trainer(context) => context.bench().iter().all(BattlePokemon::is_fainted),
            BattleKind::Wild | BattleKind::FirstBattle => true,
        }
    }

    /// `ABILITYEFFECT_ENDTURN`'s `ABILITY_SHED_SKIN` case: a living battler
    /// whose ability is Shed Skin draws to cure its own primary status
    /// (`pokeemerald/src/battle_util.c:2601`-`:2602`, `:2620`-`:2640`).
    fn apply_shed_skin_residual(
        &mut self,
        is_player: bool,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) {
        let battler = if is_player { &self.player } else { &self.enemy };
        if battler.is_fainted() || battler.ability() != AbilityId::SHED_SKIN {
            return;
        }
        let status = battler.status1();
        if !draws_shed_skin_cure(status, rng) {
            return;
        }
        let target = if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        target.set_status1(Status1::Healthy);
        events.push(BattleEvent::ShedSkinCured {
            by_player: is_player,
            status,
        });
    }

    /// `ABILITYEFFECT_ENDTURN`'s `ABILITY_SPEED_BOOST` case: a living holder
    /// below +6 whose `isFirstTurn` is not 2 raises its own Speed stage by one,
    /// with no RNG draw (`pokeemerald/src/battle_util.c:2601`-`:2602`,
    /// `:2642`-`:2652`). Any other holder is silent.
    fn apply_speed_boost_residual(&mut self, is_player: bool, events: &mut Vec<BattleEvent>) {
        let side = BattlerSide::from_is_player(is_player);
        let suppressed = self.battler_states[side.index()].suppresses_speed_boost();
        let battler = if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if battler.is_fainted() || battler.ability() != AbilityId::SPEED_BOOST || suppressed {
            return;
        }
        let stage = stat_change::stage_of(battler, ChangedStat::Speed);
        if stage == StatStage::MAX {
            return;
        }
        let new_stage = stage.saturating_add(1);
        stat_change::set_stage(battler, ChangedStat::Speed, new_stage);
        events.push(BattleEvent::SpeedBoostActivated {
            by_player: is_player,
            new_stage,
        });
    }

    /// `ENDTURN_LEECH_SEED`: a seeded battler loses an eighth of its max HP,
    /// at least one, and the seeder's slot regains the HP actually lost, or
    /// loses it when the seeded battler has Liquid Ooze, with no RNG draw.
    /// Nothing happens unless the seeder's slot is occupied by a living
    /// battler (`src/battle_util.c:1509`-`:1523`;
    /// `data/battle_scripts_1.s:3265`-`:3284`). Reports whether the drain
    /// felled the seeded battler, after settling both faints.
    fn apply_leech_seed_residual(
        &mut self,
        is_player: bool,
        events: &mut Vec<BattleEvent>,
    ) -> bool {
        let seeded = if is_player { &self.player } else { &self.enemy };
        let Some(source) = seeded.volatiles().leech_seed_source else {
            return false;
        };
        let receiver_is_player = source == BattlerSide::Player;
        let receiver = if receiver_is_player {
            &self.player
        } else {
            &self.enemy
        };
        if seeded.is_fainted() || receiver.is_fainted() {
            return false;
        }
        let damage = leech_seed_residual_damage(seeded.stats().max_hp);
        let dealt = damage.min(seeded.current_hp());
        let inverted = crate::ability::inverts_drain(seeded.ability());
        let victim = if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        victim.apply_damage(dealt);
        let fainted = victim.is_fainted();
        events.push(BattleEvent::SappedByLeechSeed {
            by_player: is_player,
            damage: dealt,
        });
        let receiver = if receiver_is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        let before = receiver.current_hp();
        if inverted {
            receiver.apply_damage(dealt);
            events.push(BattleEvent::LiquidOoze {
                by_player: receiver_is_player,
                move_id: MoveId::LEECH_SEED,
                damage: before - receiver.current_hp(),
            });
        } else {
            receiver.heal_hp(dealt);
            // A loaded record keeps its HP byte-exact, so `before` can sit
            // above the maximum the heal clamps to; that case healed nothing.
            events.push(BattleEvent::LeechSeedHealed {
                by_player: receiver_is_player,
                healed: receiver.current_hp().saturating_sub(before),
            });
        }
        // The script tries both faints, the seeded battler's first
        // (`data/battle_scripts_1.s:3282`-`:3283`). A receiver whose loaded
        // maximum is zero is clamped to no HP by its own heal, and that faint
        // is settled like any other.
        self.settle_faint(is_player, events);
        self.settle_faint(receiver_is_player, events);
        fainted
    }

    /// `ABILITYEFFECT_ENDTURN`'s `ABILITY_TRUANT` case: a living holder
    /// toggles its loafing counter whether or not it acted this turn
    /// (`pokeemerald/src/battle_util.c:2601`-`:2602`, `:2653`-`:2655`). It draws
    /// nothing and reports nothing.
    fn apply_truant_residual(&mut self, is_player: bool) {
        let battler = if is_player { &self.player } else { &self.enemy };
        if battler.is_fainted() || battler.ability() != AbilityId::TRUANT {
            return;
        }
        self.battler_states[BattlerSide::from_is_player(is_player).index()].toggle_truant();
    }

    fn apply_poison_residual(&mut self, is_player: bool, events: &mut Vec<BattleEvent>) {
        let battler = if is_player { &self.player } else { &self.enemy };
        if battler.is_fainted() || !battler.status1().is_poisoned() {
            return;
        }
        let damage = poison_residual_damage(battler.stats().max_hp);
        let target = if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        let dealt = damage.min(target.current_hp());
        target.apply_damage(dealt);
        events.push(BattleEvent::HurtByPoison {
            by_player: is_player,
            damage: dealt,
        });
    }

    /// `ENDTURN_BAD_POISON`: a living badly poisoned battler raises its toxic
    /// count (at most 15) and loses `max(1, max HP / 16)` times that count,
    /// with no RNG draw and no status write-back
    /// (`pokeemerald/src/battle_util.c:1536`-`:1549`). It reports through the
    /// same script and message as ordinary poison.
    fn apply_bad_poison_residual(&mut self, is_player: bool, events: &mut Vec<BattleEvent>) {
        let target = if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if target.is_fainted() {
            return;
        }
        let max_hp = target.stats().max_hp;
        let Some(counter) = target.advance_toxic_turns() else {
            return;
        };
        let dealt = bad_poison_residual_damage(max_hp, counter).min(target.current_hp());
        target.apply_damage(dealt);
        events.push(BattleEvent::HurtByPoison {
            by_player: is_player,
            damage: dealt,
        });
    }

    /// `ENDTURN_BURN`: a living burned battler loses an eighth of its max HP,
    /// at least one, with no RNG draw (`pokeemerald/src/battle_util.c:1550`-
    /// `:1560`).
    fn apply_burn_residual(&mut self, is_player: bool, events: &mut Vec<BattleEvent>) {
        let battler = if is_player { &self.player } else { &self.enemy };
        if battler.is_fainted() || !battler.status1().is_burned() {
            return;
        }
        let damage = burn_residual_damage(battler.stats().max_hp);
        let target = if is_player {
            &mut self.player
        } else {
            &mut self.enemy
        };
        let dealt = damage.min(target.current_hp());
        target.apply_damage(dealt);
        events.push(BattleEvent::HurtByBurn {
            by_player: is_player,
            damage: dealt,
        });
    }

    /// `HandleFaintedMonActions`: the replacement batch, then the queued
    /// entry abilities (`src/battle_util.c:1912`-`:1963`).
    fn handle_fainted_mons(&mut self, events: &mut Vec<BattleEvent>) -> Result<(), BattleError> {
        self.send_out_replacements(events)?;
        self.resolve_trace_queue(events)?;
        Ok(())
    }

    fn send_out_replacements(&mut self, events: &mut Vec<BattleEvent>) -> Result<(), BattleError> {
        if self.outcome.is_some() || self.player.pending_move_learn().is_some() {
            return Ok(());
        }
        // `Cmd_checkteamslost` ORs both sides' outcome bits from independent
        // whole-party HP totals (`src/battle_script_commands.c:3534`-
        // `:3577`); an exhausted player party sets the loss regardless of
        // the enemy's own total, so this precedes any enemy-side handling.
        if self.player.is_fainted() && self.usable_player_reserves() == 0 {
            self.finish(events, BattleOutcome::PlayerLost);
            return Ok(());
        }
        if !self.enemy.is_fainted() {
            if self.player.is_fainted() {
                self.send_out_next_player_reserve(events);
            }
            return Ok(());
        }
        // Case 1 runs `BattleScript_GiveExp` to completion, the yes/no box
        // included, before case 4 replaces or pays out
        // (`src/battle_util.c:1912`-`:1946`). This runs against whichever
        // member was active during the exchange, ahead of any reserve
        // replacement below.
        self.settle_enemy_reward(events)?;
        if self.player.pending_move_learn().is_some() {
            return Ok(());
        }
        // `HandleFaintedMonActions` case 4 walks battlers from 0
        // (`src/battle_util.c:1924`-`:1935`), so the player's replacement is
        // out before the trainer picks its own against it. A battle the
        // enemy's faint ends never reaches the player's send-out branch
        // (`data/battle_scripts_1.s:2830`-`:2832`).
        if self.player.is_fainted() && self.trainer_has_usable_bench() {
            self.send_out_next_player_reserve(events);
        }
        self.settle_fainted_enemy(events)
    }

    fn trainer_has_usable_bench(&self) -> bool {
        matches!(&self.kind, BattleKind::Trainer(context)
            if context.bench().iter().any(|mon| !mon.is_fainted()))
    }

    /// The player-side analogue of [`Battle::settle_fainted_enemy`]:
    /// `Cmd_checkteamslost`'s player-side HP total
    /// (`src/battle_script_commands.c:3534`-`:3564`) reads zero only once
    /// every party member has fainted, so `BattleScript_HandleFaintedMon`
    /// reaches its send-out branch first
    /// (`data/battle_scripts_1.s:2830`-`:2896`). This crate's headless
    /// party-order policy always takes the first non-fainted reserve, with
    /// no player choice and no party-screen UI.
    ///
    /// The fainted member goes back to its own party position among the
    /// reserves, so [`Battle::player_members`] keeps the caller's order:
    /// upstream likewise leaves every `gPlayerParty` record in its slot and
    /// only repoints `gBattlerPartyIndexes` at the replacement
    /// (`src/battle_script_commands.c:4613`).
    ///
    /// Returns `false`, leaving `self.player` untouched, once every reserve
    /// is fainted too.
    fn send_out_next_player_reserve(&mut self, events: &mut Vec<BattleEvent>) -> bool {
        let Some(index) = self
            .player_reserves
            .iter()
            .position(|reserve| !reserve.is_fainted())
        else {
            return false;
        };
        // `player_reserves` holds every party position but `player_slot`, in
        // order, so reserve `index` sits at party position `index` below the
        // active member's and one past it above.
        let replacement_slot = if index < self.player_slot {
            index
        } else {
            index + 1
        };
        let replacement = self.player_reserves.remove(index);
        let fainted = std::mem::replace(&mut self.player, replacement);
        // Likewise, with both members out of the list, the fainted member's
        // party position is its reserve index below the replacement's and
        // one less above it.
        let fainted_index = if self.player_slot < replacement_slot {
            self.player_slot
        } else {
            self.player_slot - 1
        };
        self.player_reserves.insert(fainted_index, fainted);
        self.player_slot = replacement_slot;
        // `SwitchInClearSetData` for the incoming battler
        // (`pokeemerald/src/battle_main.c:3152`-`:3261`), which zeroes
        // `gCurrentMove` too: after a double faint the player's send-out runs
        // first, so the trainer's replacement scores against `MOVE_NONE`
        // (`battle_util.c:1936`-`:1946`, `battle_ai_switch_items.c:772`-`:779`).
        self.player_reserves[fainted_index].clear_battle_scratch();
        self.player.clear_battle_scratch();
        self.clear_infatuation_from(BattlerSide::Player);
        // `SwitchInClearSetData`, then `Cmd_switchineffects` sets an incoming
        // Truant holder's counter (`battle_script_commands.c:5258`-`:5263`)
        // and the switch-in ability check queues a Trace holder.
        self.battler_states[BattlerSide::Player.index()] =
            BattlerState::after_switch_in(self.player.native_ability());
        self.last_move_used = MOVE_NONE;
        events.push(BattleEvent::PlayerSentOut {
            species: self.player.species(),
            reserves_remaining: self.usable_player_reserves(),
        });
        true
    }

    /// The number of player-side reserves that have not fainted.
    fn usable_player_reserves(&self) -> usize {
        self.player_reserves
            .iter()
            .filter(|reserve| !reserve.is_fainted())
            .count()
    }

    fn settle_enemy_reward(&mut self, events: &mut Vec<BattleEvent>) -> Result<(), BattleError> {
        if std::mem::replace(&mut self.enemy_reward_settled, true) {
            return Ok(());
        }
        // `Cmd_getexp` case 2 zeroes the award and jumps past both the string
        // and `MonGainEVs` for a recipient already at the cap
        // (`src/battle_script_commands.c:3351`-`:3356`), and does the same
        // for a recipient at zero HP -- a simultaneous double faint's own
        // victor included (`:3367`, `:3431`).
        if self.player.level() >= MAX_LEVEL || self.player.is_fainted() {
            return Ok(());
        }
        let defeated = self.dex.species(self.enemy.species())?;
        let level = self.enemy.level();
        let mut exp = if self.trainer().is_some() {
            trainer_faint_exp(defeated.base_exp, level)
        } else {
            wild_faint_exp(defeated.base_exp, level)
        };
        // A traded recipient's award takes one more truncating 150% after the
        // trainer multiplier (`src/battle_script_commands.c:3378`-`:3390`).
        let boosted = self.player.is_traded_recipient();
        if boosted {
            exp = exp * 150 / 100;
        }
        // `MonGainEVs` runs ahead of the exp and level-up sequence, so a
        // level crossed this turn snapshots the gain
        // (`src/battle_script_commands.c:3420`).
        self.player.gain_evs(defeated.ev_yield);
        let award = self.player.apply_experience_reporting(&self.dex, exp)?;
        events.push(BattleEvent::ExpGained {
            amount: exp,
            boosted,
        });
        // `BattleScript_LevelUp` prints each level, then each free-slot learn
        // as the walk reaches it (`data/battle_scripts_1.s:3155`-`:3160`,
        // `:3182`-`:3188`), ahead of the question the first full-moveset entry
        // opens (`:3164`-`:3171`).
        events.extend(
            award
                .steps
                .into_iter()
                .map(|step| self.experience_event(step)),
        );
        if let Some(prompt) = award.pending {
            events.push(BattleEvent::MoveLearnPrompt {
                move_id: prompt.move_id(),
            });
        }
        Ok(())
    }

    /// The event reporting one step of the active player Pokémon's award.
    const fn experience_event(&self, step: ExperienceStep) -> BattleEvent {
        match step {
            ExperienceStep::LevelGained(new_level) => BattleEvent::LevelGained {
                party_slot: self.player_slot,
                new_level,
            },
            ExperienceStep::MoveLearned(move_id) => BattleEvent::MoveLearned { move_id },
        }
    }

    fn settle_fainted_enemy(&mut self, events: &mut Vec<BattleEvent>) -> Result<(), BattleError> {
        if self.outcome.is_some() || !self.enemy.is_fainted() {
            return Ok(());
        }
        let (replacement, money) = match &self.kind {
            BattleKind::Trainer(context) => (
                context.select_replacement(
                    &self.dex,
                    &self.enemy,
                    self.last_move_used,
                    &self.player,
                )?,
                context.money(),
            ),
            BattleKind::Wild | BattleKind::FirstBattle => {
                self.finish(events, BattleOutcome::PlayerWon);
                return Ok(());
            }
        };
        if let Some(slot) = replacement {
            return self.switch_enemy_to(slot, events);
        }
        events.push(BattleEvent::MoneyGained(money));
        self.finish(events, BattleOutcome::PlayerWon);
        Ok(())
    }

    /// Makes original party slot `slot` the active enemy: the outgoing
    /// member returns to its own slot and the incoming one enters with
    /// `SwitchInClearSetData`'s reset (`pokeemerald/src/battle_main.c:3152`-
    /// `:3261`). A prechosen voluntary switch and a forced post-faint
    /// replacement both land here; neither draws from `rng`.
    ///
    /// # Errors
    ///
    /// Returns [`BattleError::InvalidTrainerSwitch`] when this is not a
    /// trainer battle or `slot` is not a healthy non-active member, and
    /// [`BattleError::UnportedAbilityInteraction`] when the member is a Trace
    /// holder whose status the player's ability forbids it to copy
    /// ([`trace::ensure_trace_reentry_admissible`]); nothing changes then.
    fn switch_enemy_to(
        &mut self,
        slot: usize,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let BattleKind::Trainer(context) = &mut self.kind else {
            return Err(BattleError::InvalidTrainerSwitch(slot));
        };
        trace::ensure_trace_reentry_admissible(context.switch_target(slot)?, &self.player)?;
        // `Cmd_switchoutabilities` cures the leaving member before it returns
        // to its party record (`battle_script_commands.c:9590`-`:9603`). A
        // fainted member leaving for a forced replacement is already healthy.
        if self.enemy.ability() == AbilityId::NATURAL_CURE {
            self.enemy.set_status1(Status1::Healthy);
        }
        self.enemy.clear_battle_scratch();
        context.switch_active(&mut self.enemy, slot)?;
        self.enemy.clear_battle_scratch();
        self.enemy_reward_settled = false;
        // The departing member's own copy went with its scratch; the player's
        // battler is the only other holder, and `context` still borrows
        // `self.kind`.
        self.player
            .volatiles_mut()
            .clear_infatuation_from(BattlerSide::Enemy);
        // `SwitchInClearSetData`, then `Cmd_switchineffects` sets an incoming
        // Truant holder's counter (`battle_script_commands.c:5258`-`:5263`)
        // and the switch-in ability check queues a Trace holder.
        self.battler_states[BattlerSide::Enemy.index()] =
            BattlerState::after_switch_in(self.enemy.native_ability());
        // `SwitchInClearSetData` zeroes `gCurrentMove` (`battle_main.c:3257`).
        self.last_move_used = MOVE_NONE;
        events.push(BattleEvent::TrainerSentOut {
            species: self.enemy.species(),
            party_slot: slot,
            bench_remaining: context.bench_len(),
        });
        Ok(())
    }

    /// Runs one battler's turn-order slot, then closes the action as
    /// `HandleAction_ActionFinished` does: the acting battler's own
    /// last-landed move returns to none (`pokeemerald/src/battle_util.c:671`).
    /// Its last hitter and the move it landed on its target remain.
    fn act(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        slot: Option<usize>,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let move_id = self.queued_move_after_lock_end(player_is_attacker, move_id, slot)?;
        let result = self.run_action(player_is_attacker, move_id, slot, rng, events);
        self.dynamic_base_power = None;
        self.script_carry = ScriptCarry::default();
        self.battler_states[BattlerSide::from_is_player(player_is_attacker).index()]
            .clear_last_landed_move();
        result
    }

    /// The move a queued action runs. `HandleAction_UseMove` reads the lock
    /// when the action starts, not when it was queued
    /// (`pokeemerald/src/battle_util.c:97`-`:138`): once a lock ended earlier
    /// in the turn (Spite emptying the locked move), the action takes the
    /// move in the slot last selected. A disobedient draw never rewrote that
    /// slot (`:3989`-`:3993`), so it can hold a move other than the lock's.
    /// That move was screened on the turn it was selected; it is screened
    /// again against the current participants, as the disobedient
    /// alternate is.
    fn queued_move_after_lock_end(
        &self,
        player_is_attacker: bool,
        move_id: MoveId,
        slot: Option<usize>,
    ) -> Result<MoveId, BattleError> {
        let side = BattlerSide::from_is_player(player_is_attacker);
        let Some(slot) = slot else {
            return Ok(move_id);
        };
        if self.battler_state(side).locked_move().is_some() {
            return Ok(move_id);
        }
        let (attacker, defender) = if player_is_attacker {
            (&self.player, &self.enemy)
        } else {
            (&self.enemy, &self.player)
        };
        let selected = attacker.moves()[slot].move_id;
        if selected == move_id {
            return Ok(move_id);
        }
        self.ensure_move_admissible(selected, attacker, defender)?;
        Ok(selected)
    }

    /// Runs one battler's turn-order slot: the sleep decrement, the frozen
    /// draw, the Truant loafing gate, the flinch cancel, the confusion decrement, the
    /// full-paralysis draw, the infatuation coin, the thaw-hit thaw, the Soundproof block, PP
    /// handling, then
    /// execution.
    ///
    /// `slot` is `None` for a forced Struggle, which spends no PP
    /// (`HITMARKER_NO_PPDEDUCT`, `pokeemerald/src/battle_util.c:100`-`:104`).
    fn run_action(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        slot: Option<usize>,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        // A forced Struggle (`noValidMoves`) picks its target before any
        // canceller runs, so the draws are spent even when sleep, paralysis
        // or the like then cancels the action (`HandleAction_UseMove`,
        // `pokeemerald/src/battle_util.c:100`-`:105`).
        if slot.is_none() && move_id == STRUGGLE {
            draw_struggle_target(player_is_attacker, rng);
        }
        // `gCurrentMove` is set for the chosen action before anything can
        // gate its execution (`HandleAction_UseMove`,
        // `pokeemerald/src/battle_util.c:78`-`:137`), so it holds the move
        // even when full paralysis or empty PP stop this one from landing.
        self.last_move_used = move_id;
        self.acted_this_turn[BattlerSide::from_is_player(player_is_attacker).index()] = true;
        // The selected script's own base-power command runs ahead of
        // `attackcanceler`, on the HP the attacker holds when its action
        // begins (`BattleScript_EffectFlail`, `data/battle_scripts_1.s:1345`;
        // `BattleScript_EffectEruption`, `:2493`).
        self.dynamic_base_power = None;
        self.script_carry = ScriptCarry::default();
        self.prepare_move_script(player_is_attacker, move_id)?;
        if self.tick_attacker_sleep(player_is_attacker, move_id, events)? {
            return Ok(());
        }
        let Some(thaws_with_move) =
            self.run_freeze_canceller(player_is_attacker, move_id, rng, events)?
        else {
            return Ok(());
        };
        if self.cancels_for_truant(player_is_attacker, move_id, events)? {
            return Ok(());
        }
        // `CANCELER_FLINCH` follows Truant and precedes confusion
        // (`src/battle_util.c:2086`-`:2121`): it consumes the flag, draws
        // nothing, and ends the action before confusion's decrement and
        // coin or paralysis's draw.
        if self.cancels_for_flinch(player_is_attacker, move_id, events)? {
            return Ok(());
        }
        // `CANCELER_CONFUSED` decrements the attacker's confusion duration
        // ahead of `CANCELER_PARALYZED` (`src/battle_util.c:2157`-`:2199`).
        // A duration that survives the decrement draws once more before the
        // paralysis draw and PP handling: a self-hit ends the action here.
        let attacker = if player_is_attacker {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if attacker.volatiles_mut().tick_confusion() {
            events.push(BattleEvent::SnappedOutOfConfusion {
                by_player: player_is_attacker,
            });
        } else if attacker.volatiles().confused() {
            events.push(BattleEvent::Confused {
                by_player: player_is_attacker,
            });
            if draws_confusion_self_hit(rng) {
                // `BattleScript_DoSelfConfusionDmg` cancels the series before
                // the self-hit lands (`data/battle_scripts_1.s:3802`).
                self.cancel_multi_turn_moves(player_is_attacker);
                self.apply_self_hit(player_is_attacker, false, move_id, rng, events)?;
                self.record_self_hit(player_is_attacker, move_id, false);
                return Ok(());
            }
        }
        let attacker_status1 = if player_is_attacker {
            self.player.status1()
        } else {
            self.enemy.status1()
        };
        if draws_full_paralysis(attacker_status1, rng) {
            // The canceller's own call is commented out; the script cancels
            // (`data/battle_scripts_1.s:3777`).
            self.cancel_multi_turn_moves(player_is_attacker);
            events.push(BattleEvent::FullyParalyzed {
                by_player: player_is_attacker,
                move_id,
            });
            self.record_cancelled_move(player_is_attacker, move_id)?;
            return Ok(());
        }
        // `CANCELER_IN_LOVE` follows paralysis and precedes the thaw
        // (`src/battle_util.c:2188`-`:2262`).
        if self.cancels_for_love(player_is_attacker, move_id, rng, events)? {
            return Ok(());
        }
        if thaws_with_move {
            self.thaw_with_move(player_is_attacker, move_id, events);
        }
        self.admit_and_execute(player_is_attacker, move_id, slot, false, rng, events)
    }

    /// A move script's commands that run ahead of `attackcanceler`. Three
    /// leave state behind for the rest of the action. Flail and Reversal's
    /// `remaininghptopower` (`data/battle_scripts_1.s:1345`-`:1347`) reads the
    /// attacker's HP as it stands now and always stores `gDynamicBasePower`.
    /// Eruption and Water Spout's `scaledamagebyhealthratio`
    /// (`:2493`-`:2495`) reads the same HP and stores a power only while none
    /// is set (`battle_script_commands.c:9379`-`:9389`), so a disobedient
    /// battler's replacement Eruption keeps the selected Flail's power.
    /// `SmellingSalt` carries its certain paralysis cure and, against a
    /// paralysed target, `sDMG_MULTIPLIER` of two (`:2268`-`:2275`). Every
    /// other supported script leaves both untouched.
    fn prepare_move_script(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
    ) -> Result<(), BattleError> {
        let data = self.dex.move_data(move_id)?;
        if data.effect == MoveEffect::SMELLINGSALT {
            let target = if player_is_attacker {
                &self.enemy
            } else {
                &self.player
            };
            self.script_carry = smellingsalt_carry(target);
        }
        let attacker = if player_is_attacker {
            &self.player
        } else {
            &self.enemy
        };
        if is_flail_effect(data.effect) {
            let power = flail_power(attacker.current_hp(), attacker.stats().max_hp);
            self.dynamic_base_power = Some(u32::from(power));
        } else if is_eruption_effect(data.effect) && self.dynamic_base_power.is_none() {
            let power = eruption_power(attacker.current_hp(), attacker.stats().max_hp, data.power);
            self.dynamic_base_power = Some(power);
        }
        Ok(())
    }

    /// The base power `Cmd_damagecalc` hands the damage formula for
    /// `move_id`: the carried `gDynamicBasePower` when a script set one,
    /// otherwise the move's table power (`battle_script_commands.c:1290`-
    /// `:1296`, `pokemon.c:3119`-`:3122`).
    pub(in crate::battle) fn script_base_power(&self, move_id: MoveId) -> Result<u32, BattleError> {
        match self.dynamic_base_power {
            Some(power) => Ok(power),
            None => Ok(u32::from(self.dex.move_data(move_id)?.power)),
        }
    }

    /// The rest of `Cmd_attackcanceler` once the status cancellers are past:
    /// the Soundproof block, the no-PP abort, the obedience gate, the
    /// announcement, `ppreduce` and execution. `obeys` is
    /// `HITMARKER_OBEYS`: set when a disobedient battler's alternate move
    /// re-enters here through `jumptocalledmove`
    /// (`BattleScript_IgnoresAndUsesRandomMove`, `data/battle_scripts_1.s:4227`-
    /// `:4230`), whose fresh `attackcanceler` reruns the block and the abort
    /// for the alternate move but skips the gate
    /// (`battle_script_commands.c:944`).
    fn admit_and_execute(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        slot: Option<usize>,
        obeys: bool,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        let pp_cost = self.move_pp_cost(player_is_attacker, move_id)?;
        // `attackcanceler` runs the Soundproof move-block ahead of its no-PP
        // test (`battle_script_commands.c:932-939`); the blocked script's
        // `ppreduce` spends nothing from an empty slot (`:1230`).
        let (attacker, defender) = if player_is_attacker {
            (&mut self.player, &self.enemy)
        } else {
            (&mut self.enemy, &self.player)
        };
        if stat_change::soundproof_block(&self.dex, move_id, defender)? {
            if let Some(slot) = slot {
                if attacker.moves()[slot].pp > 0 {
                    attacker.deduct_pp_by(slot, pp_cost)?;
                }
            }
            Self::announce_move(player_is_attacker, move_id, events);
            events.push(BattleEvent::SoundproofProtected {
                by_player: player_is_attacker,
                move_id,
            });
            self.record_blocked_move(player_is_attacker, move_id, obeys)?;
            return Ok(());
        }
        match self.spend_pp_or_abort(player_is_attacker, move_id, slot, obeys, rng, events)? {
            Admission::Ended => Ok(()),
            Admission::Proceed => self.execute_move(player_is_attacker, move_id, rng, events),
            Admission::UsesInstead { slot } => {
                // `jumptocalledmove FALSE` replaces both `gChosenMove` and
                // `gCurrentMove` (`battle_script_commands.c:5743`-`:5751`),
                // and `IsMonDisobedient` already moved `gCurrMovePos` to the
                // drawn slot (`battle_util.c:3989`-`:3993`), so the move-end
                // records and `ppreduce` see the alternate move.
                let alternate = self.player.moves()[slot].move_id;
                // A directly selected move passes `validate_player_move`'s
                // pipeline and ability-interaction screens before the turn;
                // the drawn move only exists after the gate's draws, so it
                // is screened here, against the current participants,
                // before it is announced or spends PP.
                self.ensure_move_admissible(alternate, &self.player, &self.enemy)?;
                self.last_move_used = alternate;
                // The replacement's own script entry runs its base-power
                // command, if it has one; Eruption's keeps a power already
                // set, and any other script leaves the power the selected
                // script's entry computed in place (`jumptocalledmove` does
                // not clear it).
                self.prepare_move_script(player_is_attacker, alternate)?;
                self.admit_and_execute(player_is_attacker, alternate, Some(slot), true, rng, events)
            }
        }
    }

    /// `CANCELER_FROZEN` follows sleep and precedes confusion and paralysis
    /// (`src/battle_util.c:2059`-`:2083`): a frozen attacker spends one draw
    /// before its move is consulted.
    ///
    /// Returns `None` when the move is cancelled, otherwise whether a
    /// thaw-hit move proceeded still frozen and must thaw in
    /// [`Battle::thaw_with_move`] once the later cancellers let it through.
    fn run_freeze_canceller(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<Option<bool>, BattleError> {
        let thaw_hit = self.dex.move_data(move_id)?.effect == MoveEffect::THAW_HIT;
        let attacker = if player_is_attacker {
            &mut self.player
        } else {
            &mut self.enemy
        };
        match draw_freeze_canceller(attacker.status1(), thaw_hit, rng) {
            FreezeCanceller::NotFrozen => Ok(Some(false)),
            FreezeCanceller::Thawed => {
                attacker.set_status1(Status1::Healthy);
                events.push(BattleEvent::Thawed {
                    by_player: player_is_attacker,
                });
                Ok(Some(false))
            }
            FreezeCanceller::FrozenSolid => {
                events.push(BattleEvent::FrozenSolid {
                    by_player: player_is_attacker,
                    move_id,
                });
                self.record_cancelled_move(player_is_attacker, move_id)?;
                Ok(None)
            }
            FreezeCanceller::ThawsWithMove => Ok(Some(true)),
        }
    }

    /// `CANCELER_FLINCH` (`src/battle_util.c:2110`-`:2121`): a flinched
    /// attacker loses its action, the flag is consumed and a multi-turn lock
    /// such as Rollout's is released (`CancelMultiTurnMoves`, `:2115`).
    /// Reports whether the move was cancelled.
    fn cancels_for_flinch(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<bool, BattleError> {
        let attacker = if player_is_attacker {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if !attacker.volatiles_mut().take_flinched() {
            return Ok(false);
        }
        self.cancel_multi_turn_moves(player_is_attacker);
        events.push(BattleEvent::Flinched {
            by_player: player_is_attacker,
            move_id,
        });
        self.record_cancelled_move(player_is_attacker, move_id)?;
        Ok(true)
    }

    /// `CANCELER_THAW` thaws a battler whose thaw-hit move got past the
    /// confusion and paralysis cancellers, with no further draw
    /// (`src/battle_util.c:2250`-`:2262`).
    fn thaw_with_move(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) {
        let attacker = if player_is_attacker {
            &mut self.player
        } else {
            &mut self.enemy
        };
        attacker.set_status1(Status1::Healthy);
        events.push(BattleEvent::ThawedByMove {
            by_player: player_is_attacker,
            move_id,
        });
    }

    /// `CANCELER_TRUANT` follows sleep and the frozen draw and precedes
    /// every later canceller (`src/battle_util.c:2086`-`:2097`): a holder whose
    /// counter is set loafs before the confusion and paralysis draws and PP handling.
    /// `BattleScript_MoveUsedLoafingAround` runs `moveendto
    /// MOVEEND_NEXT_TARGET`, which includes `MOVEEND_UPDATE_LAST_MOVES`, so
    /// the cancelled move is recorded like sleep's. Returns whether the
    /// action ended here.
    fn cancels_for_truant(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<bool, BattleError> {
        let attacker = if player_is_attacker {
            &self.player
        } else {
            &self.enemy
        };
        let side = BattlerSide::from_is_player(player_is_attacker);
        if attacker.ability() != AbilityId::TRUANT
            || !self.battler_states[side.index()].truant_loafing()
        {
            return Ok(false);
        }
        // The canceller releases a multi-turn lock before the script runs
        // (`src/battle_util.c:2088`).
        self.cancel_multi_turn_moves(player_is_attacker);
        events.push(BattleEvent::LoafingAround {
            by_player: player_is_attacker,
            move_id,
        });
        self.record_cancelled_move(player_is_attacker, move_id)?;
        Ok(true)
    }

    /// Runs the attacker's `CANCELER_ASLEEP` step: sleep is decremented ahead
    /// of every other modelled canceller (`src/battle_util.c:2015`-`:2057`).
    /// A duration that survives cancels the move and returns `true`, except
    /// for Snore and Sleep Talk, which the cancel exempts
    /// (`src/battle_util.c:2038`): they keep the decrement but proceed to the
    /// later cancellers and the no-PP abort. Expiry wakes the attacker and
    /// lets the move proceed.
    fn tick_attacker_sleep(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        events: &mut Vec<BattleEvent>,
    ) -> Result<bool, BattleError> {
        let attacker = if player_is_attacker {
            &mut self.player
        } else {
            &mut self.enemy
        };
        match tick_sleep(attacker.status1(), attacker.ability()) {
            SleepTick::NotAsleep => Ok(false),
            SleepTick::StillAsleep(status) => {
                attacker.set_status1(status);
                if move_id == MoveId::SNORE || move_id == MoveId::SLEEP_TALK {
                    return Ok(false);
                }
                events.push(BattleEvent::FastAsleep {
                    by_player: player_is_attacker,
                    move_id,
                });
                self.record_cancelled_move(player_is_attacker, move_id)?;
                Ok(true)
            }
            SleepTick::WokeUp => {
                attacker.set_status1(Status1::Healthy);
                events.push(BattleEvent::WokeUp {
                    by_player: player_is_attacker,
                });
                Ok(false)
            }
        }
    }

    /// `attackstring`: the move announcement every script that reaches it
    /// prints, after `Cmd_attackcanceler` has let the action through or sent
    /// it to a script that announces anyway (`BattleScript_NoPPForMove`,
    /// `BattleScript_SoundproofProtected`). A disobedience refusal prints
    /// none (`BattleScript_MoveUsedLoafingAround`,
    /// `BattleScript_IgnoresAndHitsItself`, `data/battle_scripts_1.s:4232`-
    /// `:4255`).
    fn announce_move(player_is_attacker: bool, move_id: MoveId, events: &mut Vec<BattleEvent>) {
        events.push(BattleEvent::UsedMove {
            by_player: player_is_attacker,
            move_id,
        });
    }

    /// The no-PP abort, `IsMonDisobedient`, the move announcement and
    /// `ppreduce` for a chosen action.
    ///
    /// A locked attempt skips the abort, the gate and the PP spend
    /// (`Cmd_attackcanceler`, `battle_script_commands.c:934`-`:945`;
    /// `data/battle_scripts_1.s:1599`-`:1600`), so only a series' first
    /// attempt is screened and spends PP. A slotless action (a forced
    /// Struggle) has nothing to abort or spend but still faces the gate.
    /// `obeys` (`HITMARKER_OBEYS`) skips the gate for a disobedient
    /// battler's alternate move.
    fn spend_pp_or_abort(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        slot: Option<usize>,
        obeys: bool,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<Admission, BattleError> {
        let pp_cost = self.move_pp_cost(player_is_attacker, move_id)?;
        let locked = self
            .battler_state(BattlerSide::from_is_player(player_is_attacker))
            .locked_move()
            .is_some();
        if !locked {
            if let Some(slot) = slot {
                let attacker = if player_is_attacker {
                    &self.player
                } else {
                    &self.enemy
                };
                // `Cmd_attackcanceler` exempts Struggle from the no-PP abort
                // (`battle_script_commands.c:934`); `Cmd_ppreduce` spends
                // nothing from an empty slot (`:1230`).
                if attacker.moves()[slot].pp == 0 && move_id != STRUGGLE {
                    Self::announce_move(player_is_attacker, move_id, events);
                    events.push(BattleEvent::FailedNoPp {
                        by_player: player_is_attacker,
                        move_id,
                    });
                    self.record_blocked_move(player_is_attacker, move_id, obeys)?;
                    return Ok(Admission::Ended);
                }
            }
            if !obeys {
                match self.run_obedience_gate(player_is_attacker, move_id, slot, rng, events)? {
                    Admission::Proceed => {}
                    other => return Ok(other),
                }
            }
        }
        if self.snore_reports_sleep(player_is_attacker, move_id) {
            events.push(BattleEvent::FastAsleep {
                by_player: player_is_attacker,
                move_id,
            });
        }
        Self::announce_move(player_is_attacker, move_id, events);
        if let Some(slot) = slot.filter(|_| !locked) {
            self.spend_move_pp(player_is_attacker, slot, pp_cost)?;
        }
        Ok(Admission::Proceed)
    }

    /// `Cmd_ppreduce` for one slot: spends `pp_cost`, nothing from an empty
    /// slot (`battle_script_commands.c:1230`).
    fn spend_move_pp(
        &mut self,
        player_is_attacker: bool,
        slot: usize,
        pp_cost: u8,
    ) -> Result<(), BattleError> {
        let attacker = if player_is_attacker {
            &mut self.player
        } else {
            &mut self.enemy
        };
        if attacker.moves()[slot].pp == 0 {
            return Ok(());
        }
        attacker.deduct_pp_by(slot, pp_cost)
    }

    /// `IsMonDisobedient` sits after the no-PP abort and before `ppreduce`
    /// (`battle_script_commands.c:944`-`:957`), so a refused action spends no
    /// PP. Non-obvious: a loaf and a nap still run `MOVEEND_UPDATE_LAST_MOVES`
    /// (`data/battle_scripts_1.s:4232`-`:4250`, `battle_script_commands.c:4405`-
    /// `:4417`), so the attacker becomes its target's last hitter even though
    /// no move ran. The nap's sleep guards already held at the gate, so
    /// `SetMoveEffect` cannot fail there (`:2287`-`:2298`). A sleeping
    /// Snore ignored after the first draw ends the same way
    /// (`BattleScript_IgnoresWhileAsleep`, `data/battle_scripts_1.s:4221`).
    fn run_obedience_gate(
        &mut self,
        player_is_attacker: bool,
        move_id: MoveId,
        slot: Option<usize>,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<Admission, BattleError> {
        let Some(obedience) = self.player_obedience.filter(|_| player_is_attacker) else {
            return Ok(Admission::Proceed);
        };
        match crate::obedience::check(&obedience, &self.player, move_id, slot, rng) {
            crate::obedience::Obedience::Obeys => Ok(Admission::Proceed),
            crate::obedience::Obedience::IgnoresWhileAsleep => {
                events.push(BattleEvent::IgnoredOrdersWhileAsleep);
                self.record_cancelled_move(true, move_id)?;
                Ok(Admission::Ended)
            }
            crate::obedience::Obedience::Loafs(message) => {
                events.push(BattleEvent::Disobeyed { message });
                self.record_cancelled_move(true, move_id)?;
                Ok(Admission::Ended)
            }
            crate::obedience::Obedience::UsesInstead { slot } => {
                let alternate = self.player.moves()[slot].move_id;
                crate::obedience::draw_move_target(self.dex.move_data(alternate)?.target, rng);
                events.push(BattleEvent::IgnoredOrders);
                Ok(Admission::UsesInstead { slot })
            }
            crate::obedience::Obedience::Naps => {
                let Some(asleep) =
                    try_inflict_sleep(self.player.status1(), self.player.ability(), rng)
                else {
                    unreachable!("the nap draw already required a healthy, non-Insomnia, non-Vital Spirit sleeper");
                };
                self.player.set_status1(asleep);
                self.cancel_multi_turn_moves(true);
                events.push(BattleEvent::DisobedientNap);
                self.record_cancelled_move(true, move_id)?;
                Ok(Admission::Ended)
            }
            crate::obedience::Obedience::HurtsItself => {
                self.apply_self_hit(true, true, move_id, rng, events)?;
                self.record_self_hit(true, move_id, true);
                Ok(Admission::Ended)
            }
        }
    }

    /// PP a move spends: two against a distinct target with Pressure, one
    /// otherwise; self-targeted moves are exempt
    /// (`battle_script_commands.c:1205`-`:1228`).
    fn move_pp_cost(&self, player_is_attacker: bool, move_id: MoveId) -> Result<u8, BattleError> {
        let target = self.dex.move_data(move_id)?.target;
        if target == MoveTarget::USER {
            return Ok(1);
        }
        let defender = if player_is_attacker {
            &self.enemy
        } else {
            &self.player
        };
        if defender.ability() == AbilityId::PRESSURE {
            Ok(2)
        } else {
            Ok(1)
        }
    }

    fn resolve_enemy_action(
        &mut self,
        action: EnemyAction,
        rng: &mut impl BattleRng,
        events: &mut Vec<BattleEvent>,
    ) -> Result<(), BattleError> {
        match action {
            EnemyAction::Move(slot) => self.act(
                false,
                self.enemy.moves()[slot].move_id,
                Some(slot),
                rng,
                events,
            ),
            // An all-spent opponent's forced Struggle runs through the same
            // slot as an ordinary move, just with no PP to deduct
            // (`AreAllMovesUnusable`, `pokeemerald/src/battle_util.c:1125`-
            // `:1139`, `:100`-`:104`).
            EnemyAction::Struggle => self.act(false, STRUGGLE, None, rng, events),
            EnemyAction::Switch(slot) => {
                self.acted_this_turn[1] = true;
                self.switch_enemy_to(slot, events)?;
                self.resolve_trace_queue(events)?;
                Ok(())
            }
            EnemyAction::Flee => {
                events.push(BattleEvent::WildFled);
                self.finish(events, BattleOutcome::WildFled);
                Ok(())
            }
        }
    }

    fn finish(&mut self, events: &mut Vec<BattleEvent>, outcome: BattleOutcome) {
        self.outcome = Some(outcome);
        self.player.volatiles_mut().foresight = false;
        self.enemy.volatiles_mut().foresight = false;
        events.push(BattleEvent::Ended(outcome));
    }
}

/// `GetMoveTarget(MOVE_STRUGGLE, NO_TARGET_OVERRIDE)` in singles: redraws
/// `Random() % 2` until it names the opposing battler (the player accepts an
/// odd result, the opponent an even one), `pokeemerald/src/battle_util.c:3849`-
/// `:3853`. Follow Me and the Lightning Rod swap never apply to Struggle here.
fn draw_struggle_target(player_is_attacker: bool, rng: &mut impl BattleRng) {
    loop {
        let targets_player = rng.next_u16().is_multiple_of(2);
        if targets_player != player_is_attacker {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use assets::trainers::AiFlags;
    use assets::SpeciesId;

    use super::*;
    use crate::pokemon::Ivs;
    use crate::script_rng::SequenceRng;

    const MAX_IVS: Ivs = Ivs {
        hp: 31,
        attack: 31,
        defense: 31,
        speed: 31,
        sp_attack: 31,
        sp_defense: 31,
    };
    const ABSORB: MoveId = MoveId::ABSORB;
    const TACKLE: MoveId = MoveId::TACKLE;
    const BULBASAUR: SpeciesId = SpeciesId(1);
    const SQUIRTLE: SpeciesId = SpeciesId(7);
    const TENTACOOL: SpeciesId = SpeciesId(72);
    const MAY_ROUTE_103_MUDKIP: TrainerId = TrainerId(529);
    const ENEMY_LEVEL: u8 = 50;
    const PLAYER_LEVEL: u8 = 30;
    const ENEMY_REMAINING_HP: u32 = 5;
    const ENEMY_SPEED: u32 = 65;
    const PLAYER_SPEED: u32 = 56;
    const LIQUID_OOZE_PERSONALITY: u32 = 1;
    const PLAYER_MOVE_SLOT: usize = 0;
    const DRAWS_THROUGH_ENEMY_ABSORB: usize = 9;

    fn trainer_battle_with_faster_absorb_user() -> (Battle, u32, u8) {
        let dex = Dex::new();
        let mut enemy = BattlePokemon::new(&dex, BULBASAUR, ENEMY_LEVEL, MAX_IVS, 0, vec![ABSORB])
            .expect("valid enemy");
        assert_eq!(enemy.stats().speed, ENEMY_SPEED);
        enemy.apply_damage(enemy.stats().max_hp - ENEMY_REMAINING_HP);
        let player = BattlePokemon::new(
            &dex,
            TENTACOOL,
            PLAYER_LEVEL,
            MAX_IVS,
            LIQUID_OOZE_PERSONALITY,
            vec![TACKLE],
        )
        .expect("valid player");
        assert_eq!(player.stats().speed, PLAYER_SPEED);
        assert_eq!(player.ability(), crate::ability::LIQUID_OOZE);
        let player_max_hp = player.stats().max_hp;

        let mut trainer_without_ai =
            *trainer::trainer_data(MAY_ROUTE_103_MUDKIP).expect("known trainer");
        trainer_without_ai.ai_flags = AiFlags::NONE;
        let bench =
            vec![
                BattlePokemon::new(&dex, SQUIRTLE, PLAYER_LEVEL, MAX_IVS, 0, vec![TACKLE])
                    .expect("valid bench mon"),
            ];
        let trainer = TrainerContext::new(MAY_ROUTE_103_MUDKIP, &trainer_without_ai, bench);
        let player_move_max_pp = dex.move_data(TACKLE).expect("known move").pp;

        let battle = Battle {
            dex,
            player,
            player_reserves: Vec::new(),
            player_slot: 0,
            enemy,
            run_attempts: 0,
            random_turn_number: 0,
            outcome: None,
            kind: BattleKind::Trainer(trainer),
            environment: None,
            turn_counter: 0,
            turn_has_started: false,
            pending_residual_selection: None,
            retained_slots: [0; 2],
            last_move_used: MOVE_NONE,
            dynamic_base_power: None,
            script_carry: ScriptCarry::default(),
            battler_states: [BattlerState::initial_lead(); 2],
            acted_this_turn: [false; 2],
            pending_entry_events: Vec::new(),
            end_turn_cleanup_pending: false,
            enemy_reward_settled: false,
            player_obedience: None,
        };
        (battle, player_max_hp, player_move_max_pp)
    }

    #[test]
    fn liquid_ooze_recoil_ko_skips_the_players_queued_move() {
        let (mut battle, player_max_hp, player_move_max_pp) =
            trainer_battle_with_faster_absorb_user();

        let mut rng = SequenceRng::new([0; DRAWS_THROUGH_ENEMY_ABSORB]);
        let events = battle
            .take_turn(PlayerAction::UseMove(PLAYER_MOVE_SLOT), &mut rng)
            .unwrap();

        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, BattleEvent::Fainted { by_player: false }))
                .count(),
            1,
            "the enemy should faint exactly once: {events:?}"
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, BattleEvent::ExpGained { .. }))
                .count(),
            1,
            "experience should be awarded exactly once: {events:?}"
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(
                    e,
                    BattleEvent::Hit {
                        by_player: true,
                        ..
                    }
                ))
                .count(),
            0,
            "the player's queued move should not execute: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, BattleEvent::Fainted { by_player: true })),
            "the player never fainted here: {events:?}"
        );
        let player_damage_taken: u32 = events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Hit {
                    by_player: false,
                    damage,
                    ..
                } => Some(*damage),
                _ => None,
            })
            .sum();
        assert_eq!(
            battle.player().current_hp(),
            player_max_hp - player_damage_taken,
            "only the enemy's hit should reduce player HP: {events:?}"
        );
        assert_eq!(
            battle.player().moves()[PLAYER_MOVE_SLOT].pp,
            player_move_max_pp,
            "the skipped move should preserve PP"
        );
        assert_eq!(
            battle.outcome(),
            None,
            "the trainer's bench is not empty, so the battle continues"
        );
        assert!(
            events.contains(&BattleEvent::TrainerSentOut {
                species: SQUIRTLE,
                party_slot: 1,
                bench_remaining: 0,
            }),
            "the replacement should enter after the turn: {events:?}"
        );
        assert_eq!(
            battle.enemy().species(),
            SQUIRTLE,
            "the replacement is active by the time `take_turn` returns"
        );
    }
}
