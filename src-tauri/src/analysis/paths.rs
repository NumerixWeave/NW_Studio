//! Ways through a connected group of elements: how long it is, and where it ends.
//!
//! A way goes from the middle of an element to the middle of the next one that shares a node with
//! it. On a grid such a way has corners that a crack does not have, and is up to 8 % too long in a
//! plane and 13 % in space. So it is pulled straight afterwards, as far as the straight line stays
//! in the group.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};

use super::body::{dot, length, minus, Vector};
use super::solid::{Groups, Solid};
use crate::view::surface::NONE;

/// More than twice as many as this need not be tried: each try finds two places that are farther
/// apart, and in a band without loops the second try has the farthest ones.
const TRIES: usize = 4;

/// A group closes on itself when a loop takes up more than this share of its longest way.
const CLOSED: f64 = 1.0 / 3.0;

/// Fails when the work has to end.
pub type GoOn<'a> = &'a (dyn Fn() -> Result<(), String> + Sync);
/// Elements between two looks at it.
const LOOK: usize = 4096;

/// Elements of a group, by their place in the list that it was made of.
pub struct Paths<'a> {
    solid: &'a Solid,
    elements: &'a [u32],
    middles: Vec<Vector>,
    /// From the middle of each element to its farthest corner.
    sizes: Vec<f64>,
    /// The nodes of each element, counted within the group.
    nodes: Vec<[u32; 8]>,
    /// The elements at each node, one node after the other, and where each node begins.
    around: Vec<u32>,
    starts: Vec<usize>,
    go_on: GoOn<'a>,
}

/// The end of a way, at the outer edge of its last element.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Tip {
    pub element: u32,
    pub place: Vector,
}

pub struct Longest {
    /// Elements that the way goes through.
    pub elements: usize,
    /// How long it is.
    pub way: f64,
    /// The same, unless the group closes on itself. In a ring this way goes only half around.
    pub length: Option<f64>,
    /// With all branches. `None` when there is a loop, where the way takes only one of two sides.
    pub with_branches: Option<f64>,
    /// The two ends, then those of the branches. None when the group closes on itself.
    pub tips: Vec<Tip>,
}

/// The way from some elements to each other one: how far, and which element comes before.
struct Ways {
    far: Vec<f64>,
    before: Vec<u32>,
}

impl Ways {
    fn farthest(&self) -> usize {
        let all = 0..self.far.len();
        all.max_by(|a, b| self.far[*a].total_cmp(&self.far[*b]))
            .unwrap_or_default()
    }

    /// From an element back to where the way began, or to the first one that is not farther than
    /// `least` from there.
    fn back(&self, from: usize, least: f64) -> Vec<usize> {
        let mut way = vec![from];
        let mut at = from;
        while self.before[at] != NONE && self.far[at] > least {
            at = self.before[at] as usize;
            way.push(at);
        }
        way
    }
}

impl<'a> Paths<'a> {
    pub fn new(solid: &'a Solid, elements: &'a [u32], go_on: GoOn<'a>) -> Result<Self, String> {
        go_on()?;
        let mut middles = Vec::with_capacity(elements.len());
        let mut sizes = Vec::with_capacity(elements.len());
        let mut ends = Vec::with_capacity(8 * elements.len());
        for (at, element) in elements.iter().enumerate() {
            let (corners, count) = solid.corners(*element as usize);
            let middle = solid.middle(*element as usize);
            let far = |node: &u32| length(minus(solid.place(*node), middle));
            sizes.push(corners[..count].iter().map(far).fold(0.0, f64::max));
            middles.push(middle);
            let own = corners[..count].iter().enumerate();
            ends.extend(own.map(|(corner, node)| (*node, at as u32, corner)));
        }
        ends.sort_unstable();
        let mut nodes = vec![[NONE; 8]; elements.len()];
        let mut starts = vec![0];
        for (number, same) in ends.chunk_by(|a, b| a.0 == b.0).enumerate() {
            for (_, at, corner) in same {
                nodes[*at as usize][*corner] = number as u32;
            }
            starts.push(starts[number] + same.len());
        }
        let around = ends.into_iter().map(|(_, at, _)| at).collect();
        Ok(Self {
            solid,
            elements,
            middles,
            sizes,
            nodes,
            around,
            starts,
            go_on,
        })
    }

    /// Those that share a node with an element. Some come several times, and so does itself.
    fn near(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        let nodes = self.nodes[at].iter().take_while(|node| **node != NONE);
        nodes.flat_map(|node| {
            let node = *node as usize;
            let own = &self.around[self.starts[node]..self.starts[node + 1]];
            own.iter().map(|other| *other as usize)
        })
    }

    /// Dijkstra's algorithm.
    fn ways(&self, from: impl Iterator<Item = usize>) -> Result<Ways, String> {
        let mut far = vec![f64::INFINITY; self.elements.len()];
        let mut before = vec![NONE; self.elements.len()];
        // The bits of numbers from zero on have the same order as the numbers.
        let mut open = BinaryHeap::new();
        for start in from {
            far[start] = 0.0;
            open.push(Reverse((0_u64, start as u32)));
        }
        let mut count = 0;
        while let Some(Reverse((bits, at))) = open.pop() {
            count += 1;
            if count % LOOK == 0 {
                (self.go_on)()?;
            }
            let at = at as usize;
            if f64::from_bits(bits) > far[at] {
                continue;
            }
            for other in self.near(at) {
                let way = far[at] + length(minus(self.middles[other], self.middles[at]));
                if way < far[other] {
                    far[other] = way;
                    before[other] = at as u32;
                    open.push(Reverse((way.to_bits(), other as u32)));
                }
            }
        }
        Ok(Ways { far, before })
    }

    /// Whether the straight line between two elements stays in the group. The next element is always
    /// the one that is nearest to the line, and the line must pass within its size.
    fn sees(&self, from: usize, to: usize) -> bool {
        let start = self.middles[from];
        let line = minus(self.middles[to], start);
        let whole = length(line);
        let along = |at: usize| dot(minus(self.middles[at], start), line) / whole;
        let beside = |at: usize| {
            let way = minus(self.middles[at], start);
            (dot(way, way) - along(at).powi(2)).max(0.0).sqrt()
        };
        let mut at = from;
        while at != to {
            let now = along(at);
            // Some way forward each time, so that this ends.
            let next = self
                .near(at)
                .filter(|other| *other == to || along(*other) > now + 0.25 * self.sizes[at])
                .min_by(|a, b| beside(*a).total_cmp(&beside(*b)));
            match next {
                Some(next) if beside(next) <= self.sizes[next] => at = next,
                _ => return false,
            }
            if along(at) > whole && at != to {
                return self.near(at).any(|other| other == to);
            }
        }
        true
    }

    /// The elements at the corners of a way after it was pulled straight.
    fn pulled(&self, way: &[usize]) -> Vec<usize> {
        let last = way.len() - 1;
        let mut corners = vec![way[0]];
        let mut at = 0;
        while at < last {
            // The next element always counts. Try twice as far each time, then go between.
            let (mut good, mut step) = (at + 1, 2);
            let mut bad = last + 1;
            while good < last {
                let there = (at + step).min(last);
                if !self.sees(way[at], way[there]) {
                    bad = there;
                    break;
                }
                good = there;
                step *= 2;
            }
            while bad - good > 1 && good < last {
                let there = (good + bad) / 2;
                match self.sees(way[at], way[there]) {
                    true => good = there,
                    false => bad = there,
                }
            }
            at = good;
            corners.push(way[at]);
        }
        corners
    }

    fn length_of(&self, corners: &[usize]) -> f64 {
        let ways = corners.windows(2);
        ways.map(|two| length(minus(self.middles[two[1]], self.middles[two[0]])))
            .sum()
    }

    /// The outer edge of the first element of a way, and how far it is from the middle.
    fn end(&self, corners: &[usize]) -> (Tip, f64) {
        let first = corners[0];
        let element = self.elements[first];
        let middle = self.middles[first];
        let way = match corners.get(1) {
            Some(next) => minus(middle, self.middles[*next]),
            None => [0.0; 3],
        };
        let size = length(way).max(f64::MIN_POSITIVE);
        let way = way.map(|x| x / size);
        let (nodes, count) = self.solid.corners(element as usize);
        let far = nodes[..count]
            .iter()
            .map(|node| dot(minus(self.solid.place(*node), middle), way))
            .fold(0.0, f64::max);
        let place = [0, 1, 2].map(|i| middle[i] + far * way[i]);
        (Tip { element, place }, far)
    }

    /// The longest of the shortest ways between two elements of the group. A side way counts as a
    /// branch when it goes through `least` elements or more.
    pub fn longest(&self, least: usize) -> Result<Longest, String> {
        let from = |at: usize| self.ways(std::iter::once(at));
        let mut start = from(0)?.farthest();
        let mut ways = from(start)?;
        let mut end = ways.farthest();
        for _ in 2..TRIES {
            let next = from(end)?;
            let far = next.farthest();
            // Both ways round are the same up to rounding.
            if next.far[far] <= ways.far[end] * (1.0 + 1e-9) {
                break;
            }
            (start, end, ways) = (end, far, next);
        }
        debug_assert_eq!(ways.far[start], 0.0);
        let way = ways.back(end, 0.0);
        let mut corners = self.pulled(&way);
        let (tip, more) = self.end(&corners);
        let mut long = self.length_of(&corners) + more;
        corners.reverse();
        let (other, more) = self.end(&corners);
        long += more;
        let mut found = Longest {
            elements: way.len(),
            way: long,
            length: Some(long),
            with_branches: Some(long),
            tips: vec![tip, other],
        };
        let round = self.largest_loop(&ways)?;
        if round > CLOSED * ways.far[end] {
            (found.length, found.with_branches) = (None, None);
            found.tips.clear();
            return Ok(found);
        }
        // As long as a side way that counts.
        let has_loop = round * way.len() as f64 >= least as f64 * ways.far[end] && round > 0.0;
        for (at, joins) in self.side_ways(&ways)? {
            let way = ways.back(at, joins);
            if way.len() < least {
                continue;
            }
            let corners = self.pulled(&way);
            let (tip, more) = self.end(&corners);
            let long = self.length_of(&corners) + more;
            found.with_branches = found.with_branches.map(|all| all + long);
            found.tips.push(tip);
        }
        if has_loop {
            found.with_branches = None;
        }
        Ok(found)
    }

    /// How far it is, along the ways, from where two of them part to where they meet again, in the
    /// largest loop of the group. Zero without a loop.
    ///
    /// The elements are put in rings by how far they are from the start, each as wide as the largest
    /// element, so that neighbours are in the same ring or the next. The connected pieces of the rings
    /// make a small graph that has the loops of the group.
    fn largest_loop(&self, ways: &Ways) -> Result<f64, String> {
        let wide = 2.0 * self.sizes.iter().copied().fold(0.0, f64::max);
        let ring = |at: usize| (ways.far[at] / wide) as u32;
        let mut pieces = Groups::new(self.elements.len());
        for at in 0..self.elements.len() {
            if at % LOOK == 0 {
                (self.go_on)()?;
            }
            for other in self.near(at).filter(|other| ring(*other) == ring(at)) {
                pieces.join(at as u32, other as u32);
            }
        }
        // Each piece with those of the next ring that it touches, from the farthest to the nearest.
        let mut links = BTreeSet::new();
        for at in 0..self.elements.len() {
            if at % LOOK == 0 {
                (self.go_on)()?;
            }
            let mut last = NONE;
            for other in self.near(at).filter(|other| ring(*other) > ring(at)) {
                let other = pieces.first(other as u32);
                if other != last {
                    links.insert((Reverse(ring(at)), pieces.first(at as u32), other));
                    last = other;
                }
            }
        }
        let links: Vec<_> = links.into_iter().collect();
        let mut near: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut farther = Groups::new(self.elements.len());
        let mut largest = 0;
        for same in links.chunk_by(|a, b| a.1 == b.1) {
            let (Reverse(own), piece, first) = same[0];
            for (_, _, other) in &same[1..] {
                // Two that are connected farther out close a loop.
                let known = same.iter().map(|(_, _, one)| *one);
                let known = known.take_while(|one| one != other);
                let group = farther.first(*other);
                let twin = known.filter(|one| farther.first(*one) == group).last();
                if let Some(twin) = twin {
                    (self.go_on)()?;
                    let top = meeting(&near, *other, twin, |piece| ring(piece as usize));
                    largest = largest.max(top - own);
                }
            }
            for (_, _, other) in same {
                near.entry(piece).or_default().push(*other);
                near.entry(*other).or_default().push(piece);
            }
            for (_, _, other) in same {
                farther.join(first, *other);
            }
            farther.join(piece, first);
        }
        Ok(f64::from(largest) * wide)
    }

    /// The far ends of side ways, and how far from the start each joins a longer one. Elements are
    /// taken from the farthest to the nearest. A side way begins where none of the neighbours is
    /// farther, and ends where it touches one that goes farther out.
    fn side_ways(&self, ways: &Ways) -> Result<Vec<(usize, f64)>, String> {
        let mut order: Vec<usize> = (0..self.elements.len()).collect();
        // The first of two that are as far has the lower number, as in `Groups`.
        order.sort_by(|a, b| ways.far[*b].total_cmp(&ways.far[*a]));
        let mut rank = vec![0; order.len()];
        for (n, at) in order.iter().enumerate() {
            rank[*at] = n as u32;
        }
        let mut groups = Groups::new(order.len());
        let mut found = Vec::new();
        for (n, at) in order.iter().enumerate() {
            if n % LOOK == 0 {
                (self.go_on)()?;
            }
            for other in self.near(*at) {
                let other = rank[other];
                if other >= n as u32 {
                    continue;
                }
                let (one, other) = (groups.first(n as u32), groups.first(other));
                // One that begins here is no way yet.
                if one != other && one.max(other) != n as u32 {
                    found.push((order[one.max(other) as usize], ways.far[*at]));
                }
                groups.join(one, other);
            }
        }
        Ok(found)
    }

    /// The longest of the shortest ways from some elements of the group to any other, from middle to
    /// middle, and its end. `None` when none of them is in the group.
    pub fn beyond_start(&self, start: &[u32]) -> Result<Option<(f64, Tip)>, String> {
        let mut from = (start.iter())
            .filter_map(|element| self.elements.binary_search(element).ok())
            .peekable();
        if from.peek().is_none() {
            return Ok(None);
        }
        let ways = self.ways(from)?;
        let corners = self.pulled(&ways.back(ways.farthest(), 0.0));
        Ok(Some((self.length_of(&corners), self.end(&corners).0)))
    }
}

/// The lowest ring that a way between two connected pieces has to reach.
fn meeting(near: &HashMap<u32, Vec<u32>>, from: u32, to: u32, ring: impl Fn(u32) -> u32) -> u32 {
    let mut open = BinaryHeap::from([Reverse((ring(from), from))]);
    let mut seen = HashSet::from([from]);
    let mut top = ring(from);
    while let Some(Reverse((own, piece))) = open.pop() {
        top = top.max(own);
        if piece == to {
            break;
        }
        for other in near.get(&piece).into_iter().flatten() {
            if seen.insert(*other) {
                open.push(Reverse((ring(*other), *other)));
            }
        }
    }
    top
}
