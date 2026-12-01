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
        identity: (0..events.len()).collect(),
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
    /// Every event standing for itself.
    identity: Vec<usize>,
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

    /// Skips the `Goto`s from `i` to the event that does something. A cycle of
    /// nothing but `Goto`s lands on its lowest member.
    fn landing(&self, representative: &[usize], i: usize) -> usize {
        let mut chain: Vec<usize> = Vec::new();
        let mut at = i;
        loop {
            at = representative[at];
            let SongEvent::Goto(target) = &self.events[at] else {
                return at;
            };
            if let Some(start) = chain.iter().position(|&seen| seen == at) {
                return chain[start..].iter().copied().min().unwrap_or(at);
            }
            chain.push(at);
            at = slot(*target);
        }
    }

    /// Each event's first behaviourally identical event of the same command.
    fn representatives(&self, points: &[Point]) -> Vec<usize> {
        let (class, _work) = self.classes();
        let mut representative: Vec<usize> = (0..self.events.len()).collect();
        let mut by_point: HashMap<&Point, Vec<usize>> = HashMap::new();
        for (i, point) in points.iter().enumerate() {
            if !matches!(self.events[i], SongEvent::Goto(_)) {
                by_point.entry(point).or_default().push(i);
            }
        }
        for members in by_point.values().filter(|members| members.len() > 1) {
            let mut first_of_class: HashMap<usize, usize> = HashMap::new();
            for &member in members {
                let first = *first_of_class.entry(class[member]).or_insert(member);
                representative[member] = first;
            }
        }
        representative
    }

    /// Partitions the events by behaviour: two events share a class exactly
    /// when they produce the same events forever (bisimilarity), reading each
    /// event as the first one that does something past its `Goto`s. Returns
    /// each event's class and the number of elements the refinement visited.
    ///
    /// This is Hopcroft's partition refinement over the graph, so one pass
    /// answers every candidate pair in `O(n log n)`, however long a loop whose
    /// laps differ in running state.
    fn classes(&self) -> (Vec<usize>, usize) {
        let count = self.events.len();
        let sink = count;
        let landed: Vec<usize> = (0..count)
            .map(|i| self.landing(&self.identity, i))
            .collect();
        // The sink stands for every successor an event lacks (the end of a
        // track, a `Fine`'s missing next), so every node has both transitions.
        let mut next = [vec![sink; count + 1], vec![sink; count + 1]];
        for (slot, transitions) in next.iter_mut().enumerate() {
            for (i, to) in transitions.iter_mut().enumerate().take(count) {
                if let Some(&successor) = self.successors(i).get(slot) {
                    if successor < count {
                        *to = landed[successor];
                    }
                }
            }
        }

        let mut labels: HashMap<String, usize> = HashMap::new();
        let mut initial: Vec<Vec<usize>> = Vec::new();
        for i in 0..count {
            let block = *labels
                .entry(behaviour_key(&self.events[i]))
                .or_insert_with(|| {
                    initial.push(Vec::new());
                    initial.len() - 1
                });
            initial[block].push(i);
        }
        initial.push(vec![sink]);

        let mut partition = Partition::new(initial, count + 1);
        let mut work = 0;
        let predecessors = [Predecessors::of(&next[0]), Predecessors::of(&next[1])];
        while let Some(splitter) = partition.take_pending() {
            let members = partition.blocks[splitter].clone();
            work += members.len();
            for symbol in &predecessors {
                for &member in &members {
                    for &predecessor in symbol.of_node(member) {
                        partition.mark(predecessor);
                        work += 1;
                    }
                }
                partition.split_marked();
            }
        }
        let class = (0..count).map(|i| partition.block_of[landed[i]]).collect();
        (class, work)
    }
}

/// What distinguishes an event's behaviour apart from where it goes next: the
/// event itself, with a branch's destination left to the successors.
fn behaviour_key(event: &SongEvent) -> String {
    match event {
        SongEvent::Goto(_) => "goto".to_owned(),
        SongEvent::MemAccBranch {
            condition,
            address,
            data,
            ..
        } => format!("branch {condition:?} {address} {data}"),
        other => format!("{other:?}"),
    }
}

/// The nodes whose transition on one symbol lands on each node.
struct Predecessors {
    start: Vec<usize>,
    nodes: Vec<usize>,
}

impl Predecessors {
    fn of(next: &[usize]) -> Self {
        let mut start = vec![0; next.len() + 1];
        for &to in next {
            start[to + 1] += 1;
        }
        for i in 0..next.len() {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut nodes = vec![0; next.len()];
        for (from, &to) in next.iter().enumerate() {
            nodes[fill[to]] = from;
            fill[to] += 1;
        }
        Self { start, nodes }
    }

    fn of_node(&self, node: usize) -> &[usize] {
        &self.nodes[self.start[node]..self.start[node + 1]]
    }
}

/// A partition of the nodes into blocks, refined by splitting.
struct Partition {
    blocks: Vec<Vec<usize>>,
    block_of: Vec<usize>,
    /// Each node's index inside its block.
    position: Vec<usize>,
    /// Blocks still to be used as splitters.
    pending: Vec<usize>,
    is_pending: Vec<bool>,
    /// Blocks holding marked nodes (kept at the end of the block) and how many.
    marked: Vec<usize>,
    touched: Vec<usize>,
}

impl Partition {
    fn new(blocks: Vec<Vec<usize>>, nodes: usize) -> Self {
        let mut block_of = vec![0; nodes];
        let mut position = vec![0; nodes];
        for (id, block) in blocks.iter().enumerate() {
            for (at, &node) in block.iter().enumerate() {
                block_of[node] = id;
                position[node] = at;
            }
        }
        // Hopcroft: every block but the largest must split the rest.
        let largest = (0..blocks.len()).max_by_key(|&id| blocks[id].len());
        let pending: Vec<usize> = (0..blocks.len())
            .filter(|&id| Some(id) != largest)
            .collect();
        let mut is_pending = vec![false; blocks.len()];
        for &id in &pending {
            is_pending[id] = true;
        }
        Self {
            marked: vec![0; blocks.len()],
            blocks,
            block_of,
            position,
            pending,
            is_pending,
            touched: Vec::new(),
        }
    }

    fn take_pending(&mut self) -> Option<usize> {
        let block = self.pending.pop()?;
        self.is_pending[block] = false;
        Some(block)
    }

    /// Moves `node` to the marked end of its block.
    fn mark(&mut self, node: usize) {
        let block = self.block_of[node];
        if self.marked[block] == 0 {
            self.touched.push(block);
        }
        let last = self.blocks[block].len() - 1 - self.marked[block];
        let at = self.position[node];
        let other = self.blocks[block][last];
        self.blocks[block].swap(at, last);
        self.position[node] = last;
        self.position[other] = at;
        self.marked[block] += 1;
    }

    /// Splits every touched block into its marked and unmarked nodes.
    fn split_marked(&mut self) {
        for block in std::mem::take(&mut self.touched) {
            let marked = std::mem::take(&mut self.marked[block]);
            if marked == self.blocks[block].len() {
                continue;
            }
            let split_at = self.blocks[block].len() - marked;
            let moved = self.blocks[block].split_off(split_at);
            let fresh = self.blocks.len();
            for (at, &node) in moved.iter().enumerate() {
                self.block_of[node] = fresh;
                self.position[node] = at;
            }
            self.blocks.push(moved);
            self.marked.push(0);
            self.is_pending.push(false);
            let smaller = if self.blocks[fresh].len() <= self.blocks[block].len() {
                fresh
            } else {
                block
            };
            if self.is_pending[block] {
                self.is_pending[fresh] = true;
                self.pending.push(fresh);
            } else {
                self.is_pending[smaller] = true;
                self.pending.push(smaller);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pairwise bisimulation by merging reached pairs: the slow reference the
    /// partition refinement must agree with.
    fn reference_equivalent(graph: &Graph<'_>, a: usize, b: usize) -> bool {
        let landing = |i: usize| graph.landing(&graph.identity, i);
        let mut merged: HashMap<usize, usize> = HashMap::new();
        let root = |merged: &HashMap<usize, usize>, mut node: usize| {
            while let Some(&parent) = merged.get(&node) {
                node = parent;
            }
            node
        };
        let mut pairs = vec![(landing(a), landing(b))];
        while let Some((x, y)) = pairs.pop() {
            let (x, y) = (root(&merged, x), root(&merged, y));
            if x == y {
                continue;
            }
            if behaviour_key(&graph.events[x]) != behaviour_key(&graph.events[y]) {
                return false;
            }
            let (next_x, next_y) = (graph.successors(x), graph.successors(y));
            if next_x.len() != next_y.len() {
                return false;
            }
            merged.insert(x, y);
            pairs.extend(
                next_x
                    .into_iter()
                    .zip(next_y)
                    .map(|(p, q)| (landing(p), landing(q))),
            );
        }
        true
    }

    #[test]
    fn classes_agree_with_pairwise_equivalence_on_random_graphs() {
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut random = move |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            usize::try_from(seed % u64::try_from(bound).unwrap()).unwrap()
        };
        for _ in 0..400 {
            let len = 2 + random(10);
            let events: Vec<SongEvent> = (0..len)
                .map(|i| match random(6) {
                    0 => SongEvent::Goto(u32::try_from(random(len)).unwrap()),
                    1 => SongEvent::MemAccBranch {
                        condition: assets::audio::MemAccCondition::Eq,
                        address: 0,
                        data: u8::try_from(random(2)).unwrap(),
                        target: u32::try_from(random(len)).unwrap(),
                    },
                    2 if i + 1 < len => SongEvent::Wait(u8::try_from(random(2)).unwrap()),
                    _ => SongEvent::Fine,
                })
                // A fall-through off the end is not a graph the decoder builds.
                .enumerate()
                .map(|(i, event)| {
                    if i + 1 == len && !matches!(event, SongEvent::Goto(_)) {
                        SongEvent::Fine
                    } else {
                        event
                    }
                })
                .collect();
            let graph = Graph {
                events: &events,
                identity: (0..len).collect(),
            };
            let (class, _) = graph.classes();
            for a in 0..len {
                for b in 0..len {
                    if matches!(events[a], SongEvent::Goto(_))
                        || matches!(events[b], SongEvent::Goto(_))
                    {
                        continue;
                    }
                    assert_eq!(
                        class[a] == class[b],
                        reference_equivalent(&graph, a, b),
                        "{events:?} {a} {b}"
                    );
                }
            }
        }
    }

    /// The decoder's output for `VOICE 1; loop: n x W01; N01 60 100; GOTO
    /// loop; FINE`: the first lap, a `Goto` into the second, and the second.
    fn two_lap_loop(n: usize) -> (Vec<SongEvent>, Vec<Point>) {
        let to = |i: usize| u32::try_from(i).unwrap();
        let note = SongEvent::Note {
            key: 60,
            velocity: 100,
            gate: 1,
        };
        let mut events = vec![SongEvent::Voice(1)];
        let mut points: Vec<Point> = vec![(0, vec![])];
        for _lap in 0..2 {
            events.extend(std::iter::repeat_n(SongEvent::Wait(1), n));
            points.extend((1..=n).map(|k| (k, vec![])));
            events.push(note.clone());
            points.push((n + 1, vec![]));
            events.push(SongEvent::Goto(to(n + 3)));
            points.push((n + 2, vec![]));
        }
        events.push(SongEvent::Fine);
        points.push((n + 3, vec![]));
        (events, points)
    }

    #[test]
    fn a_two_lap_loop_folds_in_work_linear_in_its_length() {
        let mut work = Vec::new();
        for n in [1_000, 4_000] {
            let (events, points) = two_lap_loop(n);
            let graph = Graph {
                events: &events,
                identity: (0..events.len()).collect(),
            };
            let (class, steps) = graph.classes();
            let representative = graph.representatives(&points);
            for k in 1..=n {
                assert_eq!(class[k], class[n + 2 + k]);
                assert_eq!(representative[n + 2 + k], k);
            }
            assert_eq!(fold_equivalent_contexts(&events, &points).len(), n + 4);
            work.push((events.len(), steps));
        }
        // Quadratic work would grow sixteen-fold for four times the events.
        let ((small_len, small), (large_len, large)) = (work[0], work[1]);
        assert!(small <= 16 * small_len, "{small} steps for {small_len}");
        assert!(large <= 16 * large_len, "{large} steps for {large_len}");
    }
}
