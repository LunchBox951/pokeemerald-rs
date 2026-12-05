//! Move-learning policy for headless battles.
//!
//! Headless battles cannot ask which move the player wants to forget. They
//! decline each prompt because that is the only decision that preserves the
//! player's moveset.

use battle::{Battle, BattleEvent, MoveLearnDecision, TurnError};
use engine::rng::Rng;

use super::wild_encounter::SharedRng;

/// Declines the pending prompt and returns the events that decision released,
/// including a following prompt or the deferred battle aftermath.
///
/// `rng` feeds the residual pass the last prompt's decision releases, as in
/// [`settle_move_learn_prompts`].
///
/// # Errors
///
/// [`Battle::resolve_move_learn`]'s error. One refused before the decline
/// commits carries no events and leaves the battle unchanged and the prompt
/// pending; one raised in the released residual pass carries the events the
/// committed decline released before it.
pub(super) fn decline_pending_move_learn(
    battle: &mut Battle,
    rng: &mut Rng,
) -> Result<Vec<BattleEvent>, TurnError> {
    battle.resolve_move_learn(MoveLearnDecision::Decline, &mut SharedRng::new(rng))
}

/// Declines every pending prompt and returns all events released by those
/// decisions, including deferred battle aftermath.
///
/// `rng` feeds the residual pass a deferred prompt released -- the same
/// shared stream the caller's own turn already drew from.
pub(super) fn settle_move_learn_prompts(battle: &mut Battle, rng: &mut Rng) -> Vec<BattleEvent> {
    let mut released_events = Vec::new();
    while battle.pending_move_learn().is_some() {
        match decline_pending_move_learn(battle, rng) {
            Ok(events) => released_events.extend(events),
            Err(unexpected_error) => {
                eprintln!(
                    "move learn: declining failed ({:?}) -- stopping",
                    unexpected_error.error()
                );
                released_events.extend(unexpected_error.into_events());
                break;
            }
        }
    }
    released_events
}

#[cfg(test)]
mod tests;
