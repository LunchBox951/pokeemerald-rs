//! Per-battler move history, Perish Song, Truant, Trace and multi-turn lock state.
//!
//! Upstream keeps these in arrays indexed by battler (`gLastLandedMoves`,
//! `gLastHitBy`, `gLastMoves`, `gStatuses3[].perishSongTimer`, `gLockedMoves`,
//! `gDisableStructs[].rolloutTimer`, `gDisableStructs[].truantCounter`,
//! `gStatuses3[].STATUS3_TRACE`) that `SwitchInClearSetData` and
//! `FaintClearSetData` reset, so they belong to the battler's occupancy of the
//! field and not to a party member. None of it reaches a save.
//!
//! The same-turn damage receipts Revenge reads (`gProtectStructs[].physicalDmg`
//! and its siblings) live here too: `TurnValuesCleanUp` clears them every turn
//! (`src/battle_main.c:4870`-`:4876`) and a replaced battler starts without any.

use assets::{AbilityId, MoveId};

use crate::damage::MoveCategory;

/// One of the two battlers in a single battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BattlerSide {
    /// The player's active battler.
    Player,
    /// The opponent's active battler.
    Enemy,
}

impl BattlerSide {
    /// Returns the side for a `by_player` flag.
    #[must_use]
    pub const fn from_is_player(is_player: bool) -> Self {
        if is_player {
            Self::Player
        } else {
            Self::Enemy
        }
    }

    /// Returns the index of this side in a `[player, enemy]` pair.
    pub(super) const fn index(self) -> usize {
        match self {
            Self::Player => 0,
            Self::Enemy => 1,
        }
    }
}

/// `gLastLandedMoves[battler]`: the last move that took effect on a battler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LastLandedMove {
    /// No move has been recorded since the battler entered the field.
    #[default]
    None,
    /// A move landed on the battler.
    Move(MoveId),
    /// The last action aimed at the battler did not land: `MOVE_UNAVAILABLE`.
    Unavailable,
}

/// The turns left on a Perish Song countdown. Zero is the turn the countdown
/// ends on, distinct from no countdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerishSongTurns(pub u8);

/// `gDisableStructs[battler].isFirstTurn` when a battler has just entered the
/// field: `BattleStartClearSetData`, `SwitchInClearSetData` and
/// `FaintClearSetData` all write 2 (`battle_main.c:3051`, `:3220`, `:3312`).
const FRESH_FIRST_TURN: u8 = 2;

/// A multi-turn lock on a battler's selection: `gLockedMoves[battler]` with
/// `STATUS2_MULTIPLETURNS` set, and the `rolloutTimer` that counts it down
/// (`Cmd_rolloutdamagecalculation`, `src/battle_script_commands.c:8547`-
/// `:8557`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MoveLock {
    /// The move the battler is forced to select.
    pub(super) move_id: MoveId,
    /// Attempts left before the lock releases; always at least one.
    pub(super) attempts_left: u8,
}

/// One `gProtectStructs[].physicalDmg`/`physicalBattlerId` (or special) pair:
/// the HP the battler actually lost to the latest move-damage write of one
/// category, and the battler that dealt it
/// (`src/battle_script_commands.c:1938`-`:1968`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DamageReceipt {
    hp_lost: u32,
    source: BattlerSide,
}

/// Everything the battle remembers about one battler's time on the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattlerState {
    /// Same-turn physical damage receipt; a later write replaces it.
    physical_damage: Option<DamageReceipt>,
    /// Same-turn special damage receipt; a later write replaces it.
    special_damage: Option<DamageReceipt>,
    last_landed_move: LastLandedMove,
    last_hitter: Option<BattlerSide>,
    last_chosen_move: Option<MoveId>,
    perish_song: Option<PerishSongTurns>,
    move_lock: Option<MoveLock>,
    truant_loafing: bool,
    trace_pending: bool,
    /// `isFirstTurn`: 2 until the first end-of-turn cleanup after the battler
    /// entered, then 1, then 0. Speed Boost is suppressed only while it is 2.
    first_turn: u8,
}

impl Default for BattlerState {
    /// A battler that has just entered the field (a send-out or a faint
    /// clear), whose Speed Boost stays quiet until the turn after the next
    /// end-turn cleanup.
    fn default() -> Self {
        Self {
            physical_damage: None,
            special_damage: None,
            last_landed_move: LastLandedMove::None,
            last_hitter: None,
            last_chosen_move: None,
            perish_song: None,
            move_lock: None,
            truant_loafing: false,
            trace_pending: false,
            first_turn: FRESH_FIRST_TURN,
        }
    }
}

impl BattlerState {
    /// An initial lead: `BattleStartClearSetData` sets `isFirstTurn` to 2 and
    /// `TryDoEventsBeforeFirstTurn`'s `TurnValuesCleanUp(FALSE)` takes it to 1
    /// before turn one (`battle_main.c:3051`, `:3901`, `:4875`-`:4876`), so a
    /// lead's Speed Boost already acts at the end of turn one.
    pub(super) const fn initial_lead() -> Self {
        Self {
            physical_damage: None,
            special_damage: None,
            last_landed_move: LastLandedMove::None,
            last_hitter: None,
            last_chosen_move: None,
            perish_song: None,
            move_lock: None,
            truant_loafing: false,
            trace_pending: false,
            first_turn: FRESH_FIRST_TURN - 1,
        }
    }

    /// `Cmd_datahpupdate`'s damage-tracker write for a move hit
    /// (`battle_script_commands.c:1938`-`:1968`): the actual HP lost and its
    /// source replace this battler's receipt of the move's category. A zero
    /// loss still overwrites, leaving that category unable to qualify.
    pub(super) fn record_damage_taken(
        &mut self,
        category: MoveCategory,
        hp_lost: u32,
        source: BattlerSide,
    ) {
        let receipt = Some(DamageReceipt { hp_lost, source });
        match category {
            MoveCategory::Physical => self.physical_damage = receipt,
            MoveCategory::Special => self.special_damage = receipt,
        }
    }

    /// `Cmd_doubledamagedealtifdamaged`'s test for the battler that will
    /// act: a nonzero physical or special receipt naming `target` as its
    /// source (`battle_script_commands.c:9341`-`:9345`).
    pub(super) fn was_damaged_by(self, target: BattlerSide) -> bool {
        [self.physical_damage, self.special_damage]
            .into_iter()
            .flatten()
            .any(|receipt| receipt.hp_lost != 0 && receipt.source == target)
    }

    /// `TurnValuesCleanUp`'s clear of the damage receipts
    /// (`battle_main.c:4870`-`:4873`).
    pub(super) fn clear_damage_receipts(&mut self) {
        self.physical_damage = None;
        self.special_damage = None;
    }

    /// Whether `isFirstTurn` is 2, the only value Speed Boost refuses
    /// (`battle_util.c:2643`).
    pub(super) const fn suppresses_speed_boost(self) -> bool {
        self.first_turn == FRESH_FIRST_TURN
    }

    /// Whether `isFirstTurn` is nonzero, the test `Cmd_jumpifnotfirstturn`
    /// applies for Fake Out (`battle_script_commands.c:6786`-`:6794`). Unlike
    /// [`Self::suppresses_speed_boost`] it also passes a counter of 1.
    pub(super) const fn is_on_first_turn(self) -> bool {
        self.first_turn != 0
    }

    /// The raw `isFirstTurn` value, for tests that pin the cleanup itself.
    #[cfg(test)]
    pub(super) const fn first_turn(self) -> u8 {
        self.first_turn
    }

    /// `TurnValuesCleanUp(FALSE)`'s `isFirstTurn--` when nonzero
    /// (`battle_main.c:4875`-`:4876`).
    pub(super) fn tick_first_turn(&mut self) {
        self.first_turn = self.first_turn.saturating_sub(1);
    }

    /// Returns the last move that landed on this battler (`gLastLandedMoves`).
    #[must_use]
    pub const fn last_landed_move(&self) -> LastLandedMove {
        self.last_landed_move
    }

    /// Returns the battler that last acted on this one while it survived
    /// (`gLastHitBy`).
    #[must_use]
    pub const fn last_hitter(&self) -> Option<BattlerSide> {
        self.last_hitter
    }

    /// Returns the move this battler last chose and obeyed (`gLastMoves`), or
    /// `None` when it has not acted since entering the field or its last
    /// action was stopped before it was obeyed (`MOVE_UNAVAILABLE`). An
    /// obeyed move that missed or failed still counts; the target-side
    /// [`Self::last_landed_move`] is a separate record.
    #[must_use]
    pub const fn last_chosen_move(&self) -> Option<MoveId> {
        self.last_chosen_move
    }

    /// Returns the Perish Song countdown, or `None` when the battler has none.
    #[must_use]
    pub const fn perish_song(&self) -> Option<PerishSongTurns> {
        self.perish_song
    }

    /// Returns the move this battler is forced to select, or `None` when its
    /// selection is free (`STATUS2_MULTIPLETURNS`, `gLockedMoves`).
    #[must_use]
    pub const fn locked_move(&self) -> Option<MoveId> {
        match self.move_lock {
            Some(lock) => Some(lock.move_id),
            None => None,
        }
    }

    /// Returns the attempts left on the lock (`rolloutTimer`), or `None`
    /// when the battler is not locked.
    #[must_use]
    pub const fn lock_attempts_left(&self) -> Option<u8> {
        match self.move_lock {
            Some(lock) => Some(lock.attempts_left),
            None => None,
        }
    }

    /// Installs or advances the lock after a successful attempt. A lock whose
    /// remaining attempts reach zero is released.
    pub(super) fn set_move_lock(&mut self, lock: Option<MoveLock>) {
        self.move_lock = lock;
    }

    /// `CancelMultiTurnMoves` (`src/battle_util.c:877`-`:887`): the one seam
    /// that releases a lock early. A failed attempt, a Truant loafing turn,
    /// a full-paralysis or confusion self-hit cancellation and an accepted
    /// sleep all end here. Defense Curl and ordinary confusion are separate
    /// state and stay.
    pub(super) fn cancel_multi_turn_moves(&mut self) {
        self.move_lock = None;
    }

    /// Whether this occupant's Truant counter (`gDisableStructs[].truantCounter`)
    /// is set, so its next move action loafs. Only a Truant holder ever
    /// carries it, and it starts clear for an initially active battler.
    #[must_use]
    pub const fn truant_loafing(&self) -> bool {
        self.truant_loafing
    }

    /// Whether this occupant's Trace activation is queued
    /// (`STATUS3_TRACE`), waiting for a living opponent with an ability.
    #[must_use]
    pub const fn trace_pending(&self) -> bool {
        self.trace_pending
    }

    /// The state of a battler present when the battle starts: no Truant
    /// counter, and a native Trace holder queued by its switch-in ability
    /// check (`battle_util.c:2575`-`:2580`).
    pub(super) fn at_battle_start(native_ability: AbilityId) -> Self {
        Self {
            trace_pending: native_ability == AbilityId::TRACE,
            ..Self::initial_lead()
        }
    }

    /// A fresh occupant's state after `SwitchInClearSetData`: `Cmd_switchineffects`
    /// sets an incoming Truant holder's counter
    /// (`battle_script_commands.c:5258`-`:5263`), and the switch-in ability
    /// check queues a Trace holder (`battle_util.c:2575`-`:2580`). Both read
    /// the native ability; a copy happens only when the queue drains.
    pub(super) fn after_switch_in(native_ability: AbilityId) -> Self {
        Self {
            truant_loafing: native_ability == AbilityId::TRUANT,
            trace_pending: native_ability == AbilityId::TRACE,
            ..Self::default()
        }
    }

    /// A Trace activation succeeded: `BattleScript_TraceActivates` clears
    /// `STATUS3_TRACE` (`battle_util.c:3065`).
    pub(super) fn settle_trace(&mut self) {
        self.trace_pending = false;
    }

    /// `ABILITYEFFECT_ENDTURN`'s `ABILITY_TRUANT` case toggles the counter
    /// (`battle_util.c:2653`-`:2655`).
    pub(super) fn toggle_truant(&mut self) {
        self.truant_loafing = !self.truant_loafing;
    }

    /// `Cmd_moveend`'s `MOVEEND_UPDATE_LAST_MOVES` write for the target: a
    /// surviving target remembers its hitter even when the move failed.
    pub(super) fn record_move_end(
        &mut self,
        hitter: BattlerSide,
        target_survived: bool,
        landed: LastLandedMove,
    ) {
        if target_survived {
            self.last_hitter = Some(hitter);
        }
        self.last_landed_move = landed;
    }

    /// `Cmd_moveend`'s `MOVEEND_UPDATE_LAST_MOVES` write to the acting
    /// battler's own `gLastMoves`: the chosen move when the action was
    /// obeyed, `None` when a canceller stopped it first.
    pub(super) fn record_chosen_move(&mut self, chosen: Option<MoveId>) {
        self.last_chosen_move = chosen;
    }

    /// `HandleAction_ActionFinished` clears the finished action's attacker
    /// landed-move entry (`battle_util.c:671`); its hitter stays.
    pub(super) fn clear_last_landed_move(&mut self) {
        self.last_landed_move = LastLandedMove::None;
    }

    /// Sets a Perish Song countdown. No move produces one yet, so only tests
    /// install it.
    #[cfg(test)]
    pub(super) fn set_perish_song(&mut self, turns: Option<PerishSongTurns>) {
        self.perish_song = turns;
    }
}
