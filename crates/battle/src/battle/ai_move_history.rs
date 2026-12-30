//! The trainer AI's observed-move history and the move queries that read it.
//!
//! The AI never sees the opponent's moveset. Upstream gives each battler a
//! four-entry list of moves it has been seen to use (`BattleHistory.usedMoves`,
//! `include/battle.h:190`-`:202`). It starts empty
//! (`src/battle_ai_script_commands.c:283`-`:289`), is filled by sampling the
//! target's last-used move before singles scoring (`:397`-`:405`, `:618`-`:635`)
//! and is cleared when the occupant leaves the field (`ClearBattlerMoveHistory`,
//! `:637`-`:641`; `src/battle_main.c:3260`-`:3261`, `:3353`-`:3354`). It
//! belongs to the battler's occupancy, so [`super::BattlerState`] owns it and
//! no party or save record carries it.
//!
//! Ability and item history are separate lists and are not modelled.

use assets::{MoveEffect, MoveId};

use crate::dex::Dex;
use crate::error::BattleError;
use crate::pokemon::{BattlePokemon, MAX_MON_MOVES, MOVE_NONE};

/// `MOVE_UNAVAILABLE`: the move a battler "used" when its action was stopped
/// before it was obeyed. The recorder stores it like any other move.
pub const MOVE_UNAVAILABLE: MoveId = MoveId(0xFFFF);

/// The moves one battler has been observed to use, oldest first.
///
/// An entry is [`MOVE_NONE`] until filled. Entries are never evicted or
/// reordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedMoves {
    moves: [MoveId; MAX_MON_MOVES],
}

impl Default for ObservedMoves {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl ObservedMoves {
    /// A battler nobody has seen act.
    pub(super) const EMPTY: Self = Self {
        moves: [MOVE_NONE; MAX_MON_MOVES],
    };

    /// The four entries, with [`MOVE_NONE`] for an unfilled one.
    #[must_use]
    pub const fn moves(&self) -> [MoveId; MAX_MON_MOVES] {
        self.moves
    }

    /// `RecordLastUsedMoveByTarget`: stops at the first entry equal to
    /// `last_used`, otherwise fills the first empty entry. A full list keeps
    /// its entries. No dex check, no RNG: "no move" finds the first empty entry
    /// equal to itself and changes nothing, and [`MOVE_UNAVAILABLE`] is stored.
    pub(super) fn record(&mut self, last_used: MoveId) {
        for entry in &mut self.moves {
            if *entry == last_used {
                return;
            }
            if *entry == MOVE_NONE {
                *entry = last_used;
                return;
            }
        }
    }
}

/// Which battler a move query reads, as the script's selector operand does.
/// Partner selectors belong to double battles, which are not modelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiSelector {
    /// The AI battler's real moveset.
    User,
    /// The opposing battler's observed-move history.
    Target,
}

/// Why an effect query could not be answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveEffectQueryError {
    /// The scan reached a [`MOVE_UNAVAILABLE`] history entry. Upstream indexes
    /// its 355-entry move table with `0xFFFF` there
    /// (`src/battle_ai_script_commands.c:1925`, `:1962`;
    /// `include/constants/moves.h:360`-`:363`), an out-of-bounds read whose
    /// effect byte is not established, so no answer is invented.
    UnavailableMove,
    /// The move table has no entry for a history move.
    MoveData(BattleError),
}

impl From<BattleError> for MoveEffectQueryError {
    fn from(error: BattleError) -> Self {
        Self::MoveData(error)
    }
}

/// `Cmd_if_has_move`, `Cmd_if_doesnt_have_move`, `Cmd_if_has_move_with_effect`
/// and `Cmd_if_doesnt_have_move_with_effect` for a singles AI battler
/// (`src/battle_ai_script_commands.c:1803`-`:1971`). Each returns whether the
/// script takes its jump.
#[derive(Debug, Clone, Copy)]
pub struct AiMoveQueries<'a> {
    dex: &'a Dex,
    user: &'a BattlePokemon,
    target_history: &'a ObservedMoves,
}

impl<'a> AiMoveQueries<'a> {
    /// Queries for `user` against what the AI has observed its target use.
    #[must_use]
    pub const fn new(
        dex: &'a Dex,
        user: &'a BattlePokemon,
        target_history: &'a ObservedMoves,
    ) -> Self {
        Self {
            dex,
            user,
            target_history,
        }
    }

    /// `if_has_move`: some entry of the selected list equals `move_id`.
    #[must_use]
    pub fn has_move(&self, selector: AiSelector, move_id: MoveId) -> bool {
        self.entries(selector).contains(&move_id)
    }

    /// `if_doesnt_have_move`: no entry of the selected list equals `move_id`.
    #[must_use]
    pub fn doesnt_have_move(&self, selector: AiSelector, move_id: MoveId) -> bool {
        !self.has_move(selector, move_id)
    }

    /// `if_has_move_with_effect`.
    ///
    /// For the target this keeps retail's bug (`BUGFIX` is off,
    /// `include/config.h:48`): history slot `i` counts only while the AI
    /// user's own move slot `i` is occupied, and then its effect is read even
    /// when the entry is [`MOVE_NONE`] (effect `HIT`).
    ///
    /// # Errors
    ///
    /// [`MoveEffectQueryError::UnavailableMove`] when the scan reaches a
    /// [`MOVE_UNAVAILABLE`] entry before it finds a match.
    pub fn has_move_with_effect(
        &self,
        selector: AiSelector,
        effect: MoveEffect,
    ) -> Result<bool, MoveEffectQueryError> {
        let entries = self.entries(selector);
        for (slot, entry) in entries.into_iter().enumerate() {
            let slot_counts = match selector {
                AiSelector::User => entry != MOVE_NONE,
                AiSelector::Target => self.user_entries()[slot] != MOVE_NONE,
            };
            if slot_counts && self.effect_of(entry)? == effect {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `if_doesnt_have_move_with_effect`: no non-empty entry of the selected
    /// list has `effect`. Unlike [`Self::has_move_with_effect`] the target
    /// list gates on its own entry, so this is not that query's complement.
    ///
    /// # Errors
    ///
    /// [`MoveEffectQueryError::UnavailableMove`] when the scan reaches a
    /// [`MOVE_UNAVAILABLE`] entry before it finds a match.
    pub fn doesnt_have_move_with_effect(
        &self,
        selector: AiSelector,
        effect: MoveEffect,
    ) -> Result<bool, MoveEffectQueryError> {
        for entry in self.entries(selector) {
            if entry != MOVE_NONE && self.effect_of(entry)? == effect {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn entries(&self, selector: AiSelector) -> [MoveId; MAX_MON_MOVES] {
        match selector {
            AiSelector::User => self.user_entries(),
            AiSelector::Target => self.target_history.moves(),
        }
    }

    /// The user's four move slots, [`MOVE_NONE`] past its known moves.
    fn user_entries(&self) -> [MoveId; MAX_MON_MOVES] {
        std::array::from_fn(|slot| self.user.move_at(slot).unwrap_or(MOVE_NONE))
    }

    fn effect_of(&self, move_id: MoveId) -> Result<MoveEffect, MoveEffectQueryError> {
        if move_id == MOVE_UNAVAILABLE {
            return Err(MoveEffectQueryError::UnavailableMove);
        }
        Ok(self.dex.move_data(move_id)?.effect)
    }
}
