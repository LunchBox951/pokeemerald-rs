//! Battle Factory move-style classification.
//!
//! Re-expresses two upstream helpers of `src/battle_factory.c`:
//! `GetMoveBattleStyle` (`:692-706`) as [`classify_move`] and
//! `GetOpponentBattleStyle` (`:657-690`) as [`classify_opponent_team`]. The
//! style lists and per-style thresholds are the extracted data in
//! [`assets::FactoryStyle`]; this module only classifies against them.
//!
//! Both functions are pure: no RNG is drawn and no state is kept, so the same
//! input always yields the same answer. The team input is the fixed
//! three-Pokémon, four-slot shape ([`FactoryTeamMoves`]); the type admits no
//! other size.

use assets::{FactoryStyle, MoveId, FACTORY_LISTED_STYLE_COUNT};

/// Pokémon in a Battle Factory team (`FRONTIER_PARTY_SIZE`).
pub const FACTORY_TEAM_SIZE: usize = 3;

/// Move slots per Pokémon (`MAX_MON_MOVES`).
pub const FACTORY_MOVE_SLOTS: usize = 4;

/// The move slots of one Battle Factory team: three Pokémon, four slots each.
/// An empty slot is [`MoveId::NONE`], which belongs to no style.
pub type FactoryTeamMoves = [[MoveId; FACTORY_MOVE_SLOTS]; FACTORY_TEAM_SIZE];

/// The result of analysing an opponent team's moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpponentStyle {
    /// No style reached its required move count (upstream's
    /// `FACTORY_STYLE_NONE` result).
    None,
    /// One or two styles qualified; this is the later of them in
    /// [`FactoryStyle::LISTED`] order. It is never [`FactoryStyle::None`].
    Style(FactoryStyle),
    /// More than two styles qualified, so no single style describes the team
    /// (upstream's `FACTORY_NUM_STYLES` result).
    NoSingularStyle,
}

/// Classifies one move: the first style in [`FactoryStyle::LISTED`] order whose
/// list holds it, or [`FactoryStyle::None`] for an unlisted move or
/// [`MoveId::NONE`].
///
/// A move in two lists takes the earlier one, so Snatch is
/// [`FactoryStyle::Preparation`], not [`FactoryStyle::SlowSteady`].
#[must_use]
pub fn classify_move(move_id: MoveId) -> FactoryStyle {
    FactoryStyle::LISTED
        .into_iter()
        .find(|style| style.lists(move_id))
        .unwrap_or(FactoryStyle::None)
}

/// Classifies an opponent team from its twelve move slots.
///
/// Each slot is classified by [`classify_move`] and counted for its style;
/// repeated moves, within one Pokémon or across the team, each count. Styles
/// are then checked in [`FactoryStyle::LISTED`] order against their own
/// [`FactoryStyle::required_move_count`]. One or two qualifying styles yield
/// the last that qualified; more than two yield
/// [`OpponentStyle::NoSingularStyle`]; none yields [`OpponentStyle::None`].
#[must_use]
pub fn classify_opponent_team(team: &FactoryTeamMoves) -> OpponentStyle {
    let mut points = [0u8; FACTORY_LISTED_STYLE_COUNT];
    for move_id in team.iter().flatten() {
        let style = classify_move(*move_id);
        if let Some(slot) = FactoryStyle::LISTED.iter().position(|s| *s == style) {
            points[slot] += 1;
        }
    }

    let mut qualifying = 0u8;
    let mut last = None;
    for (style, count) in FactoryStyle::LISTED.into_iter().zip(points) {
        if style
            .required_move_count()
            .is_some_and(|required| count >= required)
        {
            qualifying += 1;
            last = Some(style);
        }
    }

    match (qualifying, last) {
        (0, _) | (_, None) => OpponentStyle::None,
        (1 | 2, Some(style)) => OpponentStyle::Style(style),
        _ => OpponentStyle::NoSingularStyle,
    }
}
