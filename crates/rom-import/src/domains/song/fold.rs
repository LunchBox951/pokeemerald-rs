//! Folds decoder contexts that behave the same back into one event stream.
//!
//! The decoder specializes a command by the running status, key and velocity
//! it runs under, because an elided operand reads them. A loop's second lap
//! usually arrives with different values from its first, though the loop
//! never reads them before setting them, and the unfolded stream then holds
//! the loop body twice. The checkout compiler emits the body once with a
//! `Goto` back to it, and so does this fold.
//!
//! Only events from one command (same address, same pattern return stack) are
//! ever merged, and only when everything that can follow them is identical,
//! so a repeated phrase at a different address stays repeated.

use std::collections::HashMap;

use assets::SongEvent;

/// Where an event's command sits: its address and the pattern return stack it
/// ran under.
pub(super) type Point = (usize, Vec<usize>);

enum Item {
    Event(usize),
    Jump(usize),
}

/// `events` with every set of equivalent same-`point` events merged into the
/// first of the set.
///
/// `points` is aligned with `events`. Dropped events take their jumps with
/// them: a fall-through that no longer reaches its neighbour becomes an
/// explicit `Goto`, in the same shape as the checkout compiler's loop end.
pub(super) fn fold_equivalent_contexts(events: &[SongEvent], points: &[Point]) -> Vec<SongEvent> {
    let graph = Graph {
        events,
        landed: goto_landings(events, &mut 0),
    };
    let representative = graph.representatives(points);
    let landing: Vec<usize> = (0..events.len())
        .map(|i| graph.landing(&representative, i))
        .collect();

    let mut kept: Vec<usize> = (0..events.len())
        .filter(|&i| representative[i] == i && !matches!(events[i], SongEvent::Goto(_)))
        .chain(
            landing
                .iter()
                .copied()
                .filter(|&i| matches!(events[i], SongEvent::Goto(_))),
        )
        .collect();
    kept.sort_unstable();
    kept.dedup();

    let mut layout = Vec::with_capacity(kept.len());
    for (position, &event) in kept.iter().enumerate() {
        layout.push(Item::Event(event));
        let falls_through = !matches!(events[event], SongEvent::Fine | SongEvent::Goto(_));
        if let (true, Some(&next)) = (falls_through, landing.get(event + 1)) {
            if kept.get(position + 1) != Some(&next) {
                layout.push(Item::Jump(next));
            }
        }
    }

    let mut position = HashMap::new();
    for (index, item) in layout.iter().enumerate() {
        if let Item::Event(event) = item {
            position.insert(*event, index);
        }
    }
    let at = |original: usize| index(position[&landing[original]]);
    layout
        .into_iter()
        .map(|item| match item {
            Item::Jump(target) => SongEvent::Goto(index(position[&target])),
            Item::Event(event) => match &events[event] {
                SongEvent::Goto(target) => SongEvent::Goto(at(slot(*target))),
                SongEvent::MemAccBranch {
                    condition,
                    address,
                    data,
                    target,
                } => SongEvent::MemAccBranch {
                    condition: *condition,
                    address: *address,
                    data: *data,
                    target: at(slot(*target)),
                },
                other => other.clone(),
            },
        })
        .collect()
}

fn index(position: usize) -> u32 {
    u32::try_from(position).expect("a folded track is no longer than the decoded one")
}

fn slot(target: u32) -> usize {
    usize::try_from(target).expect("an event index fits in usize")
}

/// The decoded events as a control-flow graph.
struct Graph<'a> {
    events: &'a [SongEvent],
    /// Each event's landing with every event standing for itself.
    landed: Vec<usize>,
}

impl Graph<'_> {
    /// Where execution goes after event `i`, fall-through first.
    fn successors(&self, i: usize) -> Vec<usize> {
        match &self.events[i] {
            SongEvent::Fine => Vec::new(),
            SongEvent::Goto(target) => vec![slot(*target)],
            SongEvent::MemAccBranch { target, .. } => vec![i + 1, slot(*target)],
            _ => vec![i + 1],
        }
    }

    /// Where `i` lands once `representative` stands in for each event it
    /// reaches. A cycle of nothing but `Goto`s lands on its lowest member.
    fn landing(&self, representative: &[usize], i: usize) -> usize {
        let landed = self.landed[i];
        match self.events[landed] {
            SongEvent::Goto(_) => landed,
            _ => representative[landed],
        }
    }

    /// Each event's first behaviourally identical event of the same command.
    fn representatives(&self, points: &[Point]) -> Vec<usize> {
        let mut representative: Vec<usize> = (0..self.events.len()).collect();
        let mut by_point: HashMap<&Point, Vec<usize>> = HashMap::new();
        for (i, point) in points.iter().enumerate() {
            if !matches!(self.events[i], SongEvent::Goto(_)) {
                by_point.entry(point).or_default().push(i);
            }
        }
        for members in by_point.values().filter(|members| members.len() > 1) {
            let mut firsts: Vec<usize> = Vec::new();
            for &member in members {
                match firsts.iter().find(|&&first| self.equivalent(first, member)) {
                    Some(&first) => representative[member] = first,
                    None => firsts.push(member),
                }
            }
        }
        representative
    }

    /// Whether `a` and `b` produce the same events forever (bisimilarity,
    /// checked by merging the pairs they reach until one differs).
    fn equivalent(&self, a: usize, b: usize) -> bool {
        let mut merged: HashMap<usize, usize> = HashMap::new();
        let mut pairs = vec![(self.landed[a], self.landed[b])];
        while let Some((x, y)) = pairs.pop() {
            let (x, y) = (root(&mut merged, x), root(&mut merged, y));
            if x == y {
                continue;
            }
            if !same_behaviour(&self.events[x], &self.events[y]) {
                return false;
            }
            let (next_x, next_y) = (self.successors(x), self.successors(y));
            if next_x.len() != next_y.len() {
                return false;
            }
            merged.insert(x, y);
            pairs.extend(
                next_x
                    .into_iter()
                    .zip(next_y)
                    .map(|(p, q)| (self.landed[p], self.landed[q])),
            );
        }
        true
    }
}

/// Skips the `Goto`s from every event to the event that does something, in
/// work linear in `events.len()`: each `Goto` is stepped over once, and every
/// event on a chain takes the landing the chain's end already has. A cycle of
/// nothing but `Goto`s lands on its lowest member. `work` counts the events
/// stepped over.
fn goto_landings(events: &[SongEvent], work: &mut usize) -> Vec<usize> {
    let mut landed: Vec<Option<usize>> = vec![None; events.len()];
    let mut on_path: Vec<Option<usize>> = vec![None; events.len()];
    for start in 0..events.len() {
        let mut path: Vec<usize> = Vec::new();
        let mut at = start;
        let end = loop {
            if let Some(end) = landed[at] {
                break end;
            }
            *work += 1;
            let SongEvent::Goto(target) = &events[at] else {
                break at;
            };
            if let Some(first) = on_path[at] {
                break path[first..].iter().copied().min().unwrap_or(at);
            }
            on_path[at] = Some(path.len());
            path.push(at);
            at = slot(*target);
        };
        for node in path {
            landed[node] = Some(end);
        }
        landed[start] = Some(end);
    }
    landed.into_iter().flatten().collect()
}

fn root(merged: &mut HashMap<usize, usize>, mut node: usize) -> usize {
    while let Some(&parent) = merged.get(&node) {
        node = parent;
    }
    node
}

/// Equal but for a branch's destination, which the successors carry.
fn same_behaviour(a: &SongEvent, b: &SongEvent) -> bool {
    match (a, b) {
        (SongEvent::Goto(_), SongEvent::Goto(_)) => true,
        (
            SongEvent::MemAccBranch {
                condition: c1,
                address: a1,
                data: d1,
                ..
            },
            SongEvent::MemAccBranch {
                condition: c2,
                address: a2,
                data: d2,
                ..
            },
        ) => (c1, a1, d1) == (c2, a2, d2),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference landing: walks the chain from `i` alone.
    fn walked_landing(events: &[SongEvent], i: usize) -> usize {
        let mut chain: Vec<usize> = Vec::new();
        let mut at = i;
        loop {
            let SongEvent::Goto(target) = &events[at] else {
                return at;
            };
            if let Some(start) = chain.iter().position(|&seen| seen == at) {
                return chain[start..].iter().copied().min().unwrap_or(at);
            }
            chain.push(at);
            at = slot(*target);
        }
    }

    fn goto(target: usize) -> SongEvent {
        SongEvent::Goto(index(target))
    }

    #[test]
    fn a_goto_chain_lands_in_work_linear_in_its_length() {
        let mut worked = Vec::new();
        for length in [1_000, 2_000, 4_000] {
            let mut events: Vec<SongEvent> = (1..=length).map(goto).collect();
            events.push(SongEvent::Fine);
            let mut work = 0;
            let landed = goto_landings(&events, &mut work);
            assert!(landed.iter().all(|&at| at == length));
            assert!(work <= 2 * events.len(), "{work} steps for {length} gotos");
            worked.push(work);
        }
        assert!(worked[2] < 5 * worked[0], "work grew faster than the chain");
    }

    #[test]
    fn a_goto_cycle_with_a_long_lead_in_lands_in_linear_work() {
        let length = 3_000;
        let mut events: Vec<SongEvent> = (1..length).map(goto).collect();
        events.push(goto(length / 2));
        let mut work = 0;
        let landed = goto_landings(&events, &mut work);
        assert!(landed.iter().all(|&at| at == length / 2));
        assert!(work <= 2 * events.len(), "{work} steps for {length} gotos");
    }

    #[test]
    fn a_goto_chain_folds_to_the_event_it_ends_on() {
        let length = 2_000;
        let mut events: Vec<SongEvent> = (1..=length).map(goto).collect();
        events.push(SongEvent::Fine);
        let points: Vec<Point> = (0..events.len()).map(|at| (at, Vec::new())).collect();
        assert_eq!(
            fold_equivalent_contexts(&events, &points),
            vec![SongEvent::Fine]
        );
    }

    #[test]
    fn landings_match_walking_each_chain_on_random_graphs() {
        let mut state = 0x2545_f491_u64;
        let mut next = |bound: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(state >> 33).expect("a 31-bit value fits in usize") % bound
        };
        for _ in 0..500 {
            let count = 1 + next(12);
            let events: Vec<SongEvent> = (0..count)
                .map(|_| match next(4) {
                    0 => SongEvent::Wait(1),
                    _ => goto(next(count)),
                })
                .collect();
            let expected: Vec<usize> = (0..count).map(|i| walked_landing(&events, i)).collect();
            assert_eq!(
                goto_landings(&events, &mut 0),
                expected,
                "events {events:?}"
            );
        }
    }
}
