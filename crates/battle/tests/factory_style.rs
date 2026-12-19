//! Battle Factory opponent move-style classification (S-6).

use assets::{FactoryStyle, MoveId};
use battle::{
    classify_move, classify_opponent_team, FactoryTeamMoves, OpponentStyle, FACTORY_MOVE_SLOTS,
    FACTORY_TEAM_SIZE,
};

const EMPTY: MoveId = MoveId::NONE;

/// Spreads `moves` over the team's slots in row-major order; the rest stay
/// empty.
fn team(moves: &[MoveId]) -> FactoryTeamMoves {
    assert!(moves.len() <= FACTORY_TEAM_SIZE * FACTORY_MOVE_SLOTS);
    let mut team = [[EMPTY; FACTORY_MOVE_SLOTS]; FACTORY_TEAM_SIZE];
    for (i, m) in moves.iter().enumerate() {
        team[i / FACTORY_MOVE_SLOTS][i % FACTORY_MOVE_SLOTS] = *m;
    }
    team
}

// Three Preparation moves (threshold 3).
const PREP: [MoveId; 3] = [MoveId::SWORDS_DANCE, MoveId::GROWTH, MoveId::MEDITATE];
// Three Endurance moves (threshold 3).
const ENDURE: [MoveId; 3] = [MoveId::MIST, MoveId::RECOVER, MoveId::LIGHT_SCREEN];
// Two moves each for the threshold-2 styles.
const RISK: [MoveId; 2] = [MoveId::GUILLOTINE, MoveId::HORN_DRILL];
const WEAKEN: [MoveId; 2] = [MoveId::SAND_ATTACK, MoveId::TAIL_WHIP];
const WEATHER: [MoveId; 2] = [MoveId::SANDSTORM, MoveId::RAIN_DANCE];

#[test]
fn a_move_takes_the_first_listing_style() {
    assert_eq!(
        classify_move(MoveId::SWORDS_DANCE),
        FactoryStyle::Preparation
    );
    assert_eq!(classify_move(MoveId::SING), FactoryStyle::SlowSteady);
    assert_eq!(classify_move(MoveId::MIST), FactoryStyle::Endurance);
    assert_eq!(classify_move(MoveId::GUILLOTINE), FactoryStyle::HighRisk);
    assert_eq!(classify_move(MoveId::SAND_ATTACK), FactoryStyle::Weakening);
    assert_eq!(classify_move(MoveId::MIMIC), FactoryStyle::Unpredictable);
    assert_eq!(classify_move(MoveId::SANDSTORM), FactoryStyle::Weather);
}

#[test]
fn snatch_resolves_to_preparation_not_slow_and_steady() {
    assert!(FactoryStyle::SlowSteady.lists(MoveId::SNATCH));
    assert_eq!(classify_move(MoveId::SNATCH), FactoryStyle::Preparation);
}

#[test]
fn unlisted_and_empty_moves_have_no_style() {
    assert_eq!(classify_move(MoveId::TACKLE), FactoryStyle::None);
    assert_eq!(classify_move(MoveId::NONE), FactoryStyle::None);
}

#[test]
fn every_listed_move_classifies_to_its_first_style() {
    for (i, style) in FactoryStyle::LISTED.into_iter().enumerate() {
        for m in style.moves().unwrap() {
            let first = FactoryStyle::LISTED[..=i]
                .iter()
                .find(|s| s.lists(*m))
                .copied();
            assert_eq!(Some(classify_move(*m)), first, "{m:?}");
        }
    }
}

#[test]
fn zero_qualifying_styles_is_none() {
    assert_eq!(classify_opponent_team(&team(&[])), OpponentStyle::None);
    // Every slot holds a move, but none is listed.
    assert_eq!(
        classify_opponent_team(&team(&[MoveId::TACKLE; 12])),
        OpponentStyle::None
    );
}

#[test]
fn a_count_one_short_of_its_threshold_does_not_qualify() {
    // Preparation needs three, High Risk needs two.
    assert_eq!(
        classify_opponent_team(&team(&PREP[..2])),
        OpponentStyle::None
    );
    assert_eq!(
        classify_opponent_team(&team(&RISK[..1])),
        OpponentStyle::None
    );
}

#[test]
fn one_qualifying_style_is_selected_at_its_own_threshold() {
    assert_eq!(
        classify_opponent_team(&team(&PREP)),
        OpponentStyle::Style(FactoryStyle::Preparation)
    );
    assert_eq!(
        classify_opponent_team(&team(&RISK)),
        OpponentStyle::Style(FactoryStyle::HighRisk)
    );
    assert_eq!(
        classify_opponent_team(&team(&WEATHER)),
        OpponentStyle::Style(FactoryStyle::Weather)
    );
}

#[test]
fn exactly_two_qualifying_styles_return_the_later_one() {
    let mut moves = PREP.to_vec();
    moves.extend(WEATHER);
    assert_eq!(
        classify_opponent_team(&team(&moves)),
        OpponentStyle::Style(FactoryStyle::Weather)
    );

    // The later style in scan order wins whichever sits first in the slots.
    let mut moves = RISK.to_vec();
    moves.extend(ENDURE);
    assert_eq!(
        classify_opponent_team(&team(&moves)),
        OpponentStyle::Style(FactoryStyle::HighRisk)
    );
    let mut moves = ENDURE.to_vec();
    moves.extend(PREP);
    assert_eq!(
        classify_opponent_team(&team(&moves)),
        OpponentStyle::Style(FactoryStyle::Endurance)
    );
}

#[test]
fn more_than_two_qualifying_styles_have_no_singular_style() {
    let mut moves = PREP.to_vec();
    moves.extend(RISK);
    moves.extend(WEATHER);
    assert_eq!(
        classify_opponent_team(&team(&moves)),
        OpponentStyle::NoSingularStyle
    );

    // Five styles at once fill all twelve slots.
    let mut moves = PREP.to_vec();
    moves.extend(ENDURE);
    moves.extend(RISK);
    moves.extend(WEAKEN);
    moves.extend(WEATHER);
    assert_eq!(moves.len(), 12);
    assert_eq!(
        classify_opponent_team(&team(&moves)),
        OpponentStyle::NoSingularStyle
    );
}

#[test]
fn repeated_move_slots_each_count() {
    // One move repeated across three Pokémon reaches Preparation's threshold.
    let repeated = [
        [MoveId::SWORDS_DANCE, EMPTY, EMPTY, EMPTY],
        [MoveId::SWORDS_DANCE, EMPTY, EMPTY, EMPTY],
        [MoveId::SWORDS_DANCE, EMPTY, EMPTY, EMPTY],
    ];
    assert_eq!(
        classify_opponent_team(&repeated),
        OpponentStyle::Style(FactoryStyle::Preparation)
    );
    // The same move twice inside one Pokémon counts twice.
    let doubled = [
        [MoveId::GUILLOTINE, MoveId::GUILLOTINE, EMPTY, EMPTY],
        [EMPTY; FACTORY_MOVE_SLOTS],
        [EMPTY; FACTORY_MOVE_SLOTS],
    ];
    assert_eq!(
        classify_opponent_team(&doubled),
        OpponentStyle::Style(FactoryStyle::HighRisk)
    );
}

#[test]
fn snatch_counts_for_preparation_only() {
    // Three Snatch slots make Preparation, not Slow and Steady.
    assert_eq!(
        classify_opponent_team(&team(&[MoveId::SNATCH; 3])),
        OpponentStyle::Style(FactoryStyle::Preparation)
    );
    // Snatch plus two Slow-and-Steady moves would reach Slow and Steady's
    // threshold of three if Snatch counted there; it does not, and
    // Preparation holds only the one.
    assert_eq!(
        classify_opponent_team(&team(&[MoveId::SNATCH, MoveId::SING, MoveId::SUPERSONIC])),
        OpponentStyle::None
    );
}

#[test]
fn classification_is_deterministic() {
    let mut moves = PREP.to_vec();
    moves.extend(WEATHER);
    let t = team(&moves);
    assert_eq!(classify_opponent_team(&t), classify_opponent_team(&t));
}
