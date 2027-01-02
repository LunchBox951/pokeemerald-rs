//! Normal-mode ordering of `src/dewford_trend.c` (`:209-224`, `:328-338`, `:364-367`).

use std::cmp::Ordering;

use crate::rng::RandomSource;

/// Returns the indices into `keys` in upstream's normal-mode order.
///
/// Each key is `(trendiness, maximum trendiness)`. The higher trendiness ranks
/// first, then the higher maximum. Comparing equal keys consumes one draw from
/// `rng`, whose low bit decides that comparison; comparing unequal keys consumes
/// none.
#[must_use]
pub fn normal_order<const N: usize>(
    keys: &[(u8, u8); N],
    rng: &mut impl RandomSource,
) -> [usize; N] {
    let mut order: [usize; N] = std::array::from_fn(|index| index);
    // The traversal is observable (`src/dewford_trend.c:212-220`): a library sort
    // settles ties differently and draws a different number of times.
    for slot in 0..N {
        for challenger in slot + 1..N {
            if outranks(keys[order[challenger]], keys[order[slot]], rng) {
                order.swap(slot, challenger);
            }
        }
    }
    order
}

fn outranks(challenger: (u8, u8), incumbent: (u8, u8), rng: &mut impl RandomSource) -> bool {
    match challenger.cmp(&incumbent) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => rng.next_u16() & 1 == 1,
    }
}

#[cfg(test)]
mod tests {
    use super::normal_order;
    use crate::overworld::object_event_harness::ScriptedRng;

    fn assert_order<const N: usize>(
        keys: [(u8, u8); N],
        draws: impl IntoIterator<Item = u16>,
        expected: [usize; N],
    ) {
        let script: Vec<u16> = draws.into_iter().collect();
        let mut rng = ScriptedRng::new(script.iter().copied());

        assert_eq!(
            normal_order(&keys, &mut rng),
            expected,
            "{keys:?} {script:?}"
        );
        assert_eq!(rng.draws(), script.len(), "{keys:?} {script:?}");
    }

    #[test]
    fn the_higher_trendiness_ranks_first_whatever_the_maximum_without_drawing() {
        assert_order([(50, 100), (60, 70)], [], [1, 0]);
        assert_order([(60, 70), (50, 100)], [], [0, 1]);
    }

    #[test]
    fn equal_trendiness_ranks_the_higher_maximum_first_without_drawing() {
        assert_order([(60, 80), (60, 90)], [], [1, 0]);
        assert_order([(60, 90), (60, 80)], [], [0, 1]);
    }

    #[test]
    fn an_even_draw_keeps_the_earlier_of_two_equal_keys_in_front() {
        for even in [0, 0xFFFE] {
            assert_order([(60, 90), (60, 90)], [even], [0, 1]);
        }
    }

    #[test]
    fn an_odd_draw_moves_the_later_of_two_equal_keys_in_front() {
        for odd in [1, 0xFFFF] {
            assert_order([(60, 90), (60, 90)], [odd], [1, 0]);
        }
    }

    #[test]
    fn mixed_ties_follow_the_pairwise_exchange_traversal() {
        assert_order(
            [(40, 100), (60, 90), (60, 90), (60, 80), (60, 90)],
            [0x0001, 0xFFFE, 0xFFFF],
            [2, 4, 1, 3, 0],
        );
    }

    #[test]
    fn all_tied_keys_draw_once_for_each_of_the_ten_pairs() {
        assert_order([(60, 90); 5], 1..=10, [3, 4, 2, 1, 0]);
    }
}
