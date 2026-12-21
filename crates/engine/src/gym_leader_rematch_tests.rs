//! Scripted checks of the rematch choice against the draw order of
//! `src/gym_leader_rematch.c:32-92`.
//!
//! Every choice runs on a [`ScriptedRng`] that panics when asked for a draw past
//! its script, and each test then asserts the whole script was consumed, so a
//! missing or extra draw fails.

use super::*;

use RematchLeader::{Brawly, Flannery, Juan, Norman, Roxanne, TateAndLiza, Wattson, Winona};

/// A fixed list of draws that panics when exhausted.
struct ScriptedRng {
    values: Vec<u16>,
    index: usize,
}

impl ScriptedRng {
    fn new(values: &[u16]) -> Self {
        Self {
            values: values.to_vec(),
            index: 0,
        }
    }

    fn assert_exhausted(&self) {
        assert_eq!(
            self.index,
            self.values.len(),
            "the script holds {} draws but {} were consumed",
            self.values.len(),
            self.index
        );
    }
}

impl RandomSource for ScriptedRng {
    fn next_u16(&mut self) -> u16 {
        let value = self
            .values
            .get(self.index)
            .copied()
            .unwrap_or_else(|| panic!("ScriptedRng exhausted after {} draws", self.index));
        self.index += 1;
        value
    }
}

/// A cleared game with Wattson's rematch open and every leader unmarked at
/// tier 3.
fn open_inputs() -> RematchInputs {
    RematchInputs {
        game_clear: true,
        wattson_available: true,
        leaders: [LeaderRematch {
            saved: 0,
            next_tier: 3,
        }; LEADER_COUNT],
    }
}

fn set_tier(inputs: &mut RematchInputs, leader: RematchLeader, tier: u8) {
    inputs.leaders[leader.index()].next_tier = tier;
}

fn mark(inputs: &mut RematchInputs, leader: RematchLeader, saved: u8) {
    inputs.leaders[leader.index()].saved = saved;
}

/// Runs the choice on `script` and checks every scripted draw was taken.
fn choose(inputs: &RematchInputs, script: &[u16]) -> Option<RematchMark> {
    let mut rng = ScriptedRng::new(script);
    let result = update_gym_leader_rematch(inputs, &mut rng);
    rng.assert_exhausted();
    result
}

#[test]
fn the_candidate_order_lists_the_eight_leaders_with_wattson_third() {
    assert_eq!(
        RematchLeader::ALL,
        [
            Roxanne,
            Brawly,
            Wattson,
            Flannery,
            Norman,
            Winona,
            TateAndLiza,
            Juan
        ]
    );
    for (position, leader) in RematchLeader::ALL.into_iter().enumerate() {
        assert_eq!(leader.index(), position);
    }
}

#[test]
fn without_game_clear_nothing_is_drawn() {
    let mut inputs = open_inputs();
    inputs.game_clear = false;
    assert_eq!(choose(&inputs, &[]), None);
}

#[test]
fn a_remainder_of_30_passes_the_gate_and_draws_again() {
    let inputs = open_inputs();
    assert_eq!(
        choose(&inputs, &[30, 0]),
        Some(RematchMark {
            leader: Roxanne,
            tier: 3
        })
    );
}

#[test]
fn a_remainder_of_31_stops_after_one_draw() {
    let inputs = open_inputs();
    assert_eq!(choose(&inputs, &[31]), None);
}

#[test]
fn the_gate_takes_the_draw_modulo_100() {
    let inputs = open_inputs();
    // 130 % 100 = 30 passes; 131 % 100 = 31 stops; 65535 % 100 = 35 stops.
    assert!(choose(&inputs, &[130, 0]).is_some());
    assert_eq!(choose(&inputs, &[131]), None);
    assert_eq!(choose(&inputs, &[65_535]), None);
    // 100 % 100 = 0 passes.
    assert!(choose(&inputs, &[100, 0]).is_some());
}

#[test]
fn the_lowest_tier_wins_over_list_order() {
    let mut inputs = open_inputs();
    set_tier(&mut inputs, Norman, 1);
    assert_eq!(
        choose(&inputs, &[0, 0]),
        Some(RematchMark {
            leader: Norman,
            tier: 1
        })
    );
}

#[test]
fn only_leaders_with_a_zero_saved_byte_are_eligible() {
    let mut inputs = open_inputs();
    set_tier(&mut inputs, Roxanne, 0);
    set_tier(&mut inputs, Brawly, 1);
    mark(&mut inputs, Roxanne, 2);
    // Roxanne's tier 0 is skipped, so Brawly's tier 1 is the lowest.
    assert_eq!(
        choose(&inputs, &[0, 0]),
        Some(RematchMark {
            leader: Brawly,
            tier: 1
        })
    );
}

#[test]
fn any_nonzero_saved_byte_excludes_a_leader() {
    let mut inputs = open_inputs();
    set_tier(&mut inputs, Juan, 0);
    mark(&mut inputs, Juan, 5);
    assert_eq!(
        choose(&inputs, &[0, 0]),
        Some(RematchMark {
            leader: Roxanne,
            tier: 3
        })
    );
}

#[test]
fn nothing_eligible_ends_after_the_gate_draw() {
    let mut inputs = open_inputs();
    for leader in RematchLeader::ALL {
        mark(&mut inputs, leader, 1);
    }
    assert_eq!(choose(&inputs, &[0]), None);
}

#[test]
fn without_wattson_he_is_left_out_and_the_limit_is_1() {
    let mut inputs = open_inputs();
    inputs.wattson_available = false;
    for leader in RematchLeader::ALL {
        set_tier(&mut inputs, leader, 4);
    }
    set_tier(&mut inputs, Wattson, 0);
    set_tier(&mut inputs, Flannery, 1);
    // Wattson's tier 0 does not count; Flannery's 1 is within the limit.
    assert_eq!(
        choose(&inputs, &[0, 0]),
        Some(RematchMark {
            leader: Flannery,
            tier: 1
        })
    );
}

#[test]
fn without_wattson_the_tie_pool_has_seven_leaders() {
    let mut inputs = open_inputs();
    inputs.wattson_available = false;
    for leader in RematchLeader::ALL {
        set_tier(&mut inputs, leader, 1);
    }
    // Seven eligible: remainder 2 picks the third of Roxanne, Brawly, Flannery.
    assert_eq!(
        choose(&inputs, &[0, 2]),
        Some(RematchMark {
            leader: Flannery,
            tier: 1
        })
    );
    // A draw of 7 wraps to the first of seven; a draw of 6 reaches Juan, the
    // seventh.
    assert_eq!(
        choose(&inputs, &[0, 7]),
        Some(RematchMark {
            leader: Roxanne,
            tier: 1
        })
    );
    assert_eq!(
        choose(&inputs, &[0, 6]),
        Some(RematchMark {
            leader: Juan,
            tier: 1
        })
    );
}

#[test]
fn with_wattson_the_tie_pool_has_eight_leaders() {
    let mut inputs = open_inputs();
    for leader in RematchLeader::ALL {
        set_tier(&mut inputs, leader, 1);
    }
    assert_eq!(
        choose(&inputs, &[0, 2]),
        Some(RematchMark {
            leader: Wattson,
            tier: 1
        })
    );
    assert_eq!(
        choose(&inputs, &[0, 7]),
        Some(RematchMark {
            leader: Juan,
            tier: 1
        })
    );
    assert_eq!(
        choose(&inputs, &[0, 8]),
        Some(RematchMark {
            leader: Roxanne,
            tier: 1
        })
    );
}

#[test]
fn a_limit_of_1_refuses_a_lowest_tier_of_2_without_a_second_draw() {
    let mut inputs = open_inputs();
    inputs.wattson_available = false;
    for leader in RematchLeader::ALL {
        set_tier(&mut inputs, leader, 2);
    }
    assert_eq!(choose(&inputs, &[0]), None);
}

#[test]
fn the_same_tier_of_2_is_chosen_once_wattson_raises_the_limit() {
    let mut inputs = open_inputs();
    for leader in RematchLeader::ALL {
        set_tier(&mut inputs, leader, 2);
    }
    assert_eq!(
        choose(&inputs, &[0, 0]),
        Some(RematchMark {
            leader: Roxanne,
            tier: 2
        })
    );
}

#[test]
fn a_lowest_tier_of_5_is_within_the_limit_with_wattson() {
    let mut inputs = open_inputs();
    for leader in RematchLeader::ALL {
        set_tier(&mut inputs, leader, 5);
    }
    assert_eq!(
        choose(&inputs, &[0, 3]),
        Some(RematchMark {
            leader: Flannery,
            tier: 5
        })
    );
}

#[test]
fn a_tier_above_5_counts_as_5() {
    let mut inputs = open_inputs();
    for leader in RematchLeader::ALL {
        set_tier(&mut inputs, leader, 200);
    }
    assert_eq!(
        choose(&inputs, &[0, 0]),
        Some(RematchMark {
            leader: Roxanne,
            tier: 5
        })
    );
}

#[test]
fn a_three_way_tie_is_resolved_by_each_remainder_in_list_order() {
    let mut inputs = open_inputs();
    set_tier(&mut inputs, Brawly, 2);
    set_tier(&mut inputs, Norman, 2);
    set_tier(&mut inputs, Juan, 2);
    let expected = [
        (0, Brawly),
        (1, Norman),
        (2, Juan),
        (3, Brawly),
        (7, Norman),
    ];
    for (draw, leader) in expected {
        assert_eq!(
            choose(&inputs, &[0, draw]),
            Some(RematchMark { leader, tier: 2 }),
            "second draw {draw}"
        );
    }
}

#[test]
fn a_tie_ignores_leaders_at_a_higher_tier_and_marked_leaders() {
    let mut inputs = open_inputs();
    set_tier(&mut inputs, Brawly, 1);
    set_tier(&mut inputs, Flannery, 1);
    set_tier(&mut inputs, Winona, 1);
    set_tier(&mut inputs, TateAndLiza, 1);
    mark(&mut inputs, Flannery, 1);
    // Eligible at tier 1: Brawly, Winona, Tate and Liza.
    assert_eq!(
        choose(&inputs, &[0, 1]),
        Some(RematchMark {
            leader: Winona,
            tier: 1
        })
    );
}

#[test]
fn tier_0_is_stored_as_0() {
    let mut inputs = open_inputs();
    set_tier(&mut inputs, Winona, 0);
    let chosen = choose(&inputs, &[0, 0]);
    assert_eq!(
        chosen,
        Some(RematchMark {
            leader: Winona,
            tier: 0
        })
    );
}
