//! Values at nodes from those at integration points: superconvergent patch recovery (SPR) after
//! Zienkiewicz and Zhu, 1992.
//!
//! Around each node a function is fitted to the integration points of the elements that have this
//! node, and the node takes its value there. The function has the order of the elements, as in that
//! paper: linear, or quadratic where all elements around the node have nodes between their corners.
//! Elements of another region do not take part, because a stress may jump between two materials. So a
//! node has one value for each region.
//!
//! At the outside there are often too few points for the fit. The node then takes the mean of what
//! the fits of its neighbours give at its place, see [`Patches::borrow`].
//!
//! The value is a sum over the points, `(a + b . x + x . C x) v`, with `x` from the node to the
//! point. The factors `a`, `b` and `C` depend only on the mesh and are kept. A step then needs a few
//! sums for each element, of `v`, `x v` and, with a quadratic fit, `x x v`, and the nodes share them.
//! That keeps the memory small beside one factor for each node and point.

use rayon::prelude::*;
use std::ops::Range;

use super::field::Reducer;
use super::index::{Array, At, Cells, Field, Mesh, Results};
use super::surface::{Surface, NONE};
use crate::elements::{Element, Rule, MOST_NODES};

/// Numbers that are kept for each component of a step: the terms of a fit for every element around
/// the nodes. That is 5 million elements with a linear fit and 2 million with a quadratic one, and
/// 1 GB for the six components of a stress.
pub(super) const MOST_SUMS: usize = 20_000_000;
/// Points closer to a plane than this part of their width count as lying in it.
const THINNEST: f64 = 1e-4;
/// The points must be thicker than the rounding of the coordinates by this factor.
pub(super) const ABOVE_ROUNDING: f64 = 10.0;
/// The most that the squares of the factors of a node may add up to. Errors of the points then
/// grow to twice their size at most. The corner of a single block has 1.25. It is far more where
/// points almost lie in a plane and the node does not, or where a neighbour is far away. Regular
/// meshes have exactly 4 or 2 at some nodes. The limits lie above that, so that rounding does not
/// decide there.
const MOST_GROWTH: f64 = 4.001;
/// The same for the own fit of a node of tetrahedra. Their points have larger errors than those of
/// hexahedra.
const MOST_GROWTH_OF_TETRAHEDRA: f64 = 2.001;
/// Above this the points around a node of 4 node tetrahedra lie to one side of it, as on the outside
/// of the part. Their errors do not cancel there, and the fit is often further from the truth than
/// the plain mean. In regular meshes nodes inside have about 0.1, those on a face more than 0.25.
const ONE_SIDED: f64 = 0.2;

/// The terms of a function: 1, x, y, z, and these products.
const TERMS: usize = 10;
const LINEAR: usize = 4;
const PRODUCTS: [(usize, usize); TERMS - LINEAR] = [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (0, 2)];

type Point = [f64; 3];

/// Elements with the same nodes and the same integration points.
struct Kind {
    vtk_type: u8,
    rule: &'static str,
    element: &'static Element,
    /// Share of each node in the place of each integration point.
    shapes: Vec<[f64; MOST_NODES]>,
}

/// An element that has one of the nodes.
struct Near {
    element: u32,
    kind: u32,
    /// Of its nodes in `Patches::nodes`.
    first: u32,
}

/// A node, seen from the elements of one region.
struct Side {
    node: u32,
    region: i64,
    /// In `Patches::members`.
    members: Range<usize>,
    /// In `Patches::places`.
    place: u32,
    /// Of the best fit to the own points that holds; of their mean when none does.
    factors: [f64; TERMS],
    /// Of that fit: 2, 1, or 0 for the mean.
    order: u8,
    /// That the elements allow.
    full_order: u8,
    /// The fits of neighbours are better than its own, see [`ONE_SIDED`].
    is_one_sided: bool,
    /// It lies between the corners of all its elements.
    is_middle: bool,
    is_wanted: bool,
    /// In `Patches::loans`. The node takes the mean of these, if there are any.
    loans: Range<usize>,
}

/// Where the value of a node comes from.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A fit to the points around the node, of the order of the elements.
    Fit,
    /// A linear fit, though the elements would allow a quadratic one.
    Linear,
    /// The fits of neighbouring nodes.
    Neighbours,
    /// The same, but these fits are linear, though the elements would allow quadratic ones.
    LinearNeighbours,
    /// The mean of the points around the node, because no fit holds.
    Mean,
}

impl Side {
    /// How good the own fit is. The highest is the best.
    fn rank(&self) -> (u8, bool) {
        (self.order, !self.is_one_sided)
    }

    fn borrows(&self) -> bool {
        self.is_wanted && (self.is_middle || self.is_one_sided || self.order < self.full_order)
    }

    /// Whether the fit of a neighbour is better than the own one. A node between corners always
    /// takes it: around it are only the elements of one edge.
    fn takes(&self, lender: &Side) -> bool {
        lender.order > 0 && (self.is_middle || lender.rank() > self.rank())
    }
}

/// Some nodes of a mesh with all elements around them, and what the fits need of the mesh.
pub(super) struct Patches {
    /// By node, then by region. Those that are not wanted only lend their fits.
    sides: Vec<Side>,
    members: Vec<u32>,
    near: Vec<Near>,
    /// Places of the nodes of each element in `places`.
    nodes: Vec<u32>,
    places: Vec<Point>,
    /// Their numbers in the mesh, which rise.
    numbers: Vec<u32>,
    kinds: Vec<Kind>,
    /// Integration points in each element.
    count: usize,
    /// 4 or 10: how many numbers a fit has.
    terms: usize,
    /// The side that lends a fit, and the one that takes it. By the first.
    pairs: Vec<[u32; 2]>,
    /// For each pair, as many as there are terms, with `x` from the lending node.
    lent: Vec<f64>,
    /// Places in `pairs`, by the side that takes.
    loans: Vec<u32>,
    has_regions: bool,
}

/// The value at a node, for the elements of one region.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Recovered {
    /// `None` when the run names no regions.
    pub region: Option<i64>,
    pub value: f64,
    pub components: Vec<f64>,
    /// Around the node.
    pub elements: usize,
    pub source: Source,
}

/// The regions of the elements; `None` where the run names none.
pub(crate) struct Regions(Option<Vec<i64>>);

impl Regions {
    pub(crate) fn read(results: &Results, mesh: &Mesh) -> Result<Self, String> {
        let read = |array: &Array| {
            results.check(array)?;
            let mut all = Vec::with_capacity(array.shape[0]);
            results.for_each_piece(array, 1, |numbers| {
                all.par_extend(numbers.par_iter().map(|number| *number as i64));
                Ok(())
            })?;
            Ok::<_, String>(all)
        };
        mesh.element_region.as_ref().map(read).transpose().map(Self)
    }

    pub(crate) fn of(&self, element: u32) -> i64 {
        self.0.as_ref().map_or(0, |all| all[element as usize])
    }
}

/// The number of integration points of a field that can be recovered, or the reason why it cannot.
pub(crate) fn points_of(mesh: &Mesh, field: &Field) -> Result<usize, String> {
    if field.at != At::Point || field.values.dtype.is_whole() {
        return Err("Only real numbers at integration points can be recovered.".into());
    }
    let count = field.values.shape[1];
    let Some(cells) = mesh.cells.iter().find(|cells| cells.rule(count).is_none()) else {
        return Ok(count);
    };
    let vtk_type = cells.vtk_type;
    if Rule::names(vtk_type, count).next().is_none() {
        return Err(format!(
            "There are no recovered values: Studio does not know where {count} integration points \
             lie in an element with {} nodes.",
            cells.nodes.shape[1]
        ));
    }
    let Some(named) = cells.point_order.as_deref() else {
        return Err(format!(
            "There are no recovered values: this run does not name the order of the {count} \
             integration points in its elements with {} nodes, and there is no usual one.",
            cells.nodes.shape[1]
        ));
    };
    Err(match Rule::points_named(vtk_type, named) {
        Some(_) => format!(
            "There are no recovered values: this run names an order for another number of \
             integration points. This field has {count}."
        ),
        None => "There are no recovered values: Studio does not know the order of the \
                 integration points that this run names."
            .into(),
    })
}

/// The kinds of elements in a mesh, and which of them each of its entries has.
fn kinds_of(mesh: &Mesh, count: usize) -> Result<(Vec<Kind>, Vec<u32>), String> {
    let mut kinds: Vec<Kind> = Vec::new();
    let mut place_of = |cells: &Cells| {
        let rule = cells.rule(count)?;
        let is_it = |kind: &Kind| (kind.vtk_type, kind.rule) == (cells.vtk_type, rule);
        let place = kinds.iter().position(is_it).or_else(|| {
            let element = Element::of(cells.vtk_type)?;
            let shape = |point: &crate::elements::Point| {
                let mut shapes = [0.0; MOST_NODES];
                let shape = element.shape(point.at);
                shapes[..shape.len()].copy_from_slice(&shape);
                shapes
            };
            let points = Rule::of(cells.vtk_type, count, Some(rule))?.points;
            kinds.push(Kind {
                vtk_type: cells.vtk_type,
                rule,
                element,
                shapes: points.iter().map(shape).collect(),
            });
            Some(kinds.len() - 1)
        });
        place.map(|place| place as u32)
    };
    let places: Option<Vec<u32>> = mesh.cells.iter().map(&mut place_of).collect();
    let places = places.ok_or("The integration points of this mesh are not known.")?;
    Ok((kinds, places))
}

impl Patches {
    /// The patches of the nodes that are wanted, and of those that lend them a fit. Elements that
    /// are not alive take no part. Without room for the neighbours only the wanted nodes lend to
    /// each other. `most` is [`MOST_SUMS`], less in tests.
    pub(super) fn new(
        results: &Results,
        mesh: &Mesh,
        count: usize,
        regions: &Regions,
        alive: Option<&[bool]>,
        wanted: &[bool],
        most: usize,
    ) -> Result<Self, String> {
        let (kinds, kind_of) = kinds_of(mesh, count)?;
        let terms = match kinds.iter().any(|kind| kind.element.is_curved()) {
            true => TERMS,
            false => LINEAR,
        };
        let around =
            |wanted: &[bool]| elements_with(results, mesh, &kind_of, alive, wanted, most / terms);
        let of = |kinds: Vec<Kind>, around: Around, wanted: &[bool]| {
            Self::of(
                results,
                mesh,
                (kinds, terms, count),
                regions,
                around,
                wanted,
            )
        };
        let own = around(wanted)?
            .ok_or("Too many elements lie at this surface to recover values. Show the raw ones.")?;
        let mut patches = of(kinds, own, wanted)?;
        let borrow = patches.sides.par_iter().filter(|side| side.borrows());
        let more: Vec<u32> = borrow
            .flat_map_iter(|side| patches.corners_around(side))
            .map(|place| patches.numbers[place as usize])
            .filter(|node| !wanted[*node as usize])
            .collect();
        if !more.is_empty() {
            let mut all = wanted.to_vec();
            for node in more {
                all[node as usize] = true;
            }
            if let Some(more) = around(&all)? {
                // Both together would need twice the memory.
                let kinds = std::mem::take(&mut patches.kinds);
                drop(patches);
                patches = of(kinds, more, &all)?;
                for side in &mut patches.sides {
                    side.is_wanted = wanted[side.node as usize];
                }
            }
        }
        results.go_on()?;
        patches.borrow(mesh.rounding());
        Ok(patches)
    }

    /// The fits of the wanted nodes from the elements around them.
    fn of(
        results: &Results,
        mesh: &Mesh,
        (kinds, terms, count): (Vec<Kind>, usize, usize),
        regions: &Regions,
        (near, mut nodes): Around,
        wanted: &[bool],
    ) -> Result<Self, String> {
        let mut numbers = nodes.clone();
        numbers.par_sort_unstable();
        numbers.dedup();
        let places = places_of(results, mesh, &numbers)?;
        let place_of = |node: u32| numbers.partition_point(|other| *other < node) as u32;

        let mut names: Vec<i64> = near.par_iter().map(|e| regions.of(e.element)).collect();
        names.par_sort_unstable();
        names.dedup();
        // Node, region, and element, the last two by their places.
        let mut all: Vec<[u32; 3]> = near
            .par_iter()
            .enumerate()
            .flat_map_iter(|(place, near)| {
                let region = names.partition_point(|name| *name < regions.of(near.element));
                let nodes = near.nodes(&kinds, &nodes);
                let own = nodes.iter().enumerate();
                // An element whose corners are one node takes part once.
                own.filter(|(n, node)| wanted[**node as usize] && !nodes[..*n].contains(node))
                    .map(move |(_, node)| [*node, region as u32, place as u32])
            })
            .collect();
        results.go_on()?;
        all.par_sort_unstable();
        nodes
            .par_iter_mut()
            .for_each(|node| *node = place_of(*node));
        let mut patches = Self {
            sides: Vec::new(),
            members: all.iter().map(|[.., place]| *place).collect(),
            near,
            nodes,
            places,
            numbers: Vec::new(),
            kinds,
            count,
            terms,
            pairs: Vec::new(),
            lent: Vec::new(),
            loans: Vec::new(),
            has_regions: regions.0.is_some(),
        };
        let mut first = 0;
        let mut sides: Vec<Side> = all
            .chunk_by(|a, b| a[..2] == b[..2])
            .map(|own| {
                let members = first..first + own.len();
                first = members.end;
                Side {
                    node: own[0][0],
                    region: names[own[0][1] as usize],
                    members,
                    place: place_of(own[0][0]),
                    factors: [0.0; TERMS],
                    order: 0,
                    full_order: 1,
                    is_one_sided: false,
                    is_middle: false,
                    is_wanted: true,
                    loans: 0..0,
                }
            })
            .collect();
        drop(all);
        results.go_on()?;
        let rounding = mesh.rounding();
        sides
            .par_iter_mut()
            .for_each_init(Vec::new, |points, side| patches.fit(side, rounding, points));
        patches.sides = sides;
        patches.numbers = numbers;
        Ok(patches)
    }

    fn near(&self, member: u32) -> (&Near, &Kind, &[u32]) {
        let near = &self.near[member as usize];
        let kind = &self.kinds[near.kind as usize];
        (near, kind, near.nodes(&self.kinds, &self.nodes))
    }

    /// The integration points of an element, from its first corner.
    fn points(&self, member: u32) -> impl Iterator<Item = Point> + '_ {
        let (_, kind, nodes) = self.near(member);
        let first = self.places[nodes[0] as usize];
        let mut ways = [[0.0; 3]; MOST_NODES];
        for (way, node) in ways.iter_mut().zip(nodes) {
            *way = minus(self.places[*node as usize], first);
        }
        let count = nodes.len();
        kind.shapes.iter().map(move |shape| {
            let mut at = [0.0; 3];
            for (share, way) in shape[..count].iter().zip(&ways[..count]) {
                for (at, way) in at.iter_mut().zip(way) {
                    *at += share * way;
                }
            }
            at
        })
    }

    /// From a node to the first corner of an element.
    fn way(&self, side: &Side, member: u32) -> Point {
        let corner = self.near(member).2[0];
        minus(
            self.places[corner as usize],
            self.places[side.place as usize],
        )
    }

    /// The corners of the elements around a node, each once.
    fn corners_around(&self, side: &Side) -> Vec<u32> {
        let mut corners = Vec::new();
        for member in &self.members[side.members.clone()] {
            let (_, kind, nodes) = self.near(*member);
            corners.extend(&nodes[..kind.element.corners]);
        }
        corners.sort_unstable();
        corners.dedup();
        corners
    }

    /// The integration points around a node, from it.
    fn patch(&self, side: &Side, points: &mut Vec<Point>) -> Patch {
        let mut patch = Patch::default();
        points.clear();
        for member in &self.members[side.members.clone()] {
            let way = self.way(side, *member);
            for point in self.points(*member) {
                let point = [0, 1, 2].map(|i| way[i] + point[i]);
                patch.add(point);
                points.push(point);
            }
        }
        patch
    }

    fn fit(&self, side: &mut Side, rounding: f64, points: &mut Vec<Point>) {
        let members = &self.members[side.members.clone()];
        side.is_middle = members.iter().all(|member| {
            let (_, kind, nodes) = self.near(*member);
            !nodes[..kind.element.corners].contains(&side.place)
        });
        let is_curved = |member: &u32| self.near(*member).1.element.is_curved();
        side.full_order = if members.iter().all(is_curved) { 2 } else { 1 };
        let patch = self.patch(side, points);
        let rounding = rounding * farthest(self.places[side.place as usize]);
        let is_tetrahedron = |member: &u32| self.near(*member).1.element.is_tetrahedron();
        let has_tetrahedra = members.iter().any(is_tetrahedron);
        let most = match has_tetrahedra {
            true => MOST_GROWTH_OF_TETRAHEDRA,
            false => MOST_GROWTH,
        };
        if side.full_order == 2 {
            let basis = Basis::new(&patch, points, 2, rounding);
            if let Some(factors) = basis.and_then(|basis| basis.at([0.0; 3], most)) {
                (side.factors, side.order) = (factors, 2);
                return;
            }
        }
        let fit = patch.fit(rounding).filter(|(growth, _)| *growth <= most);
        side.order = u8::from(fit.is_some());
        side.is_one_sided = has_tetrahedra
            && side.full_order == 1
            && fit.is_some_and(|(growth, _)| growth > ONE_SIDED);
        let (a, b) = fit.unwrap_or((1.0 / patch.count, [0.0; 3]));
        side.factors[0] = a;
        side.factors[1..LINEAR].copy_from_slice(&b);
    }

    /// Where the points around a node do not allow a good fit of the full order, the node takes the
    /// mean of the values that the fits of its neighbours give at its place: of the best ones, when
    /// they are better than its own. Neighbours share an element of the region.
    /// A node between corners prefers the two ends of its edge, which are the nearest.
    /// A fit that is too far away to hold there is left out.
    fn borrow(&mut self, rounding: f64) {
        let sides = &self.sides;
        let takers = sides.par_iter().enumerate();
        let mut pairs: Vec<[u32; 2]> = takers
            .filter(|(_, side)| side.borrows())
            .flat_map_iter(|(taker, side)| {
                let lender = move |place: u32| {
                    let key = (place, side.region);
                    let lender =
                        sides.binary_search_by_key(&key, |other| (other.place, other.region));
                    lender.ok().filter(|lender| side.takes(&sides[*lender]))
                };
                let corners = self.corners_around(side).into_iter();
                (corners.filter_map(lender)).map(move |lender| [lender as u32, taker as u32])
            })
            .collect();
        pairs.par_sort_unstable();
        // Not a number where the fit does not hold.
        let of_lender = |own: &[[u32; 2]]| {
            let lender = &sides[own[0][0] as usize];
            let from = self.places[lender.place as usize];
            let mut points = Vec::new();
            let patch = self.patch(lender, &mut points);
            let basis = Basis::new(&patch, &points, lender.order, rounding * farthest(from));
            let mut lent = Vec::with_capacity(own.len() * self.terms);
            for [_, taker] in own {
                let to = self.places[sides[*taker as usize].place as usize];
                let factors = basis
                    .as_ref()
                    .and_then(|basis| basis.at(minus(to, from), MOST_GROWTH));
                lent.extend_from_slice(&factors.unwrap_or([f64::NAN; TERMS])[..self.terms]);
            }
            lent
        };
        let lent: Vec<f64> = pairs
            .par_chunk_by(|a, b| a[0] == b[0])
            .flat_map_iter(of_lender)
            .collect();
        let holds = |pair: &u32| !lent[*pair as usize * self.terms].is_nan();
        let mut loans: Vec<u32> = (0..pairs.len() as u32)
            .into_par_iter()
            .filter(holds)
            .collect();
        let taker = |pair: u32| pairs[pair as usize][1];
        // The best come first.
        let rank = |pair: u32| {
            let [lender, taker] = pairs[pair as usize].map(|side| &sides[side as usize]);
            (
                std::cmp::Reverse(lender.rank()),
                taker.is_middle && !self.is_end(lender, taker),
            )
        };
        loans.par_sort_unstable_by_key(|pair| (taker(*pair), rank(*pair), *pair));
        let mut first = 0;
        let mut found = Vec::new();
        for own in loans.chunk_by(|a, b| taker(*a) == taker(*b)) {
            let best = own.partition_point(|pair| rank(*pair) == rank(own[0]));
            found.push((taker(own[0]), first..first + best));
            first += own.len();
        }
        for (taker, loans) in found {
            self.sides[taker as usize].loans = loans;
        }
        (self.pairs, self.lent, self.loans) = (pairs, lent, loans);
    }

    /// Whether a corner is at the end of the edge on which a node lies.
    fn is_end(&self, corner: &Side, node: &Side) -> bool {
        let members = &self.members[node.members.clone()];
        members.iter().any(|member| {
            let (_, kind, nodes) = self.near(*member);
            let place = |side: &Side| nodes.iter().position(|place| *place == side.place);
            let both = place(corner).zip(place(node));
            both.is_some_and(|(corner, node)| kind.element.is_end(corner, node))
        })
    }

    /// Adds up what the values need of an element, for each of the columns. `values` are its rows,
    /// one for each point. The sums are over its points: of the value, and of the value times each
    /// other term of the way to the point from the first corner.
    fn add(&self, member: u32, values: &[f64], columns: &[usize], sums: &mut [f64]) {
        let width = values.len() / self.count;
        for (at, row) in self.points(member).zip(values.chunks_exact(width)) {
            for (sums, column) in sums.chunks_exact_mut(self.terms).zip(columns) {
                let value = row[*column];
                sums[0] += value;
                for (sum, x) in sums[1..LINEAR].iter_mut().zip(at) {
                    *sum += x * value;
                }
                for (sum, (i, j)) in sums[LINEAR..].iter_mut().zip(PRODUCTS) {
                    *sum += at[i] * at[j] * value;
                }
            }
        }
    }

    /// The sum over the points around a node, each times its factor.
    fn sum<'a>(&self, side: &Side, factors: &[f64], sums_of: &impl Fn(u32) -> &'a [f64]) -> f64 {
        let mut all = 0.0;
        for member in &self.members[side.members.clone()] {
            let way = self.way(side, *member);
            let sums = sums_of(*member);
            let along = |i: usize| factors[1 + i] * (sums[1 + i] + way[i] * sums[0]);
            let mut share = factors[0] * sums[0] + along(0) + along(1) + along(2);
            let products = factors[LINEAR..].iter().zip(&sums[LINEAR..]);
            for ((factor, sum), (i, j)) in products.zip(PRODUCTS) {
                let moved = way[i] * sums[1 + j] + way[j] * sums[1 + i] + way[i] * way[j] * sums[0];
                share += factor * (sum + moved);
            }
            all += share;
        }
        all
    }

    fn source(&self, side: &Side) -> Source {
        if let Some(pair) = self.loans[side.loans.clone()].first() {
            // All of them have the same order.
            let lender = &self.sides[self.pairs[*pair as usize][0] as usize];
            return match lender.order < side.full_order {
                true => Source::LinearNeighbours,
                false => Source::Neighbours,
            };
        }
        match side.order {
            0 => Source::Mean,
            order if order < side.full_order => Source::Linear,
            _ => Source::Fit,
        }
    }

    /// The value of one column at a node. `sums_of` gives the sums of an element. A neighbour with a
    /// missing number among its points does not lend. When none is left, the own points count.
    fn value<'a>(&self, side: &Side, sums_of: impl Fn(u32) -> &'a [f64]) -> f64 {
        let of_loan = |pair: &u32| {
            let pair = *pair as usize;
            let lender = &self.sides[self.pairs[pair][0] as usize];
            self.sum(
                lender,
                &self.lent[pair * self.terms..][..self.terms],
                &sums_of,
            )
        };
        let (mut all, mut count) = (0.0, 0.0);
        for value in self.loans[side.loans.clone()].iter().map(of_loan) {
            if value.is_finite() {
                all += value;
                count += 1.0;
            }
        }
        if count == 0.0 {
            return self.sum(side, &side.factors[..self.terms], &sums_of);
        }
        all / count
    }

    fn sides_of(&self, node: u32) -> Range<usize> {
        let first = self.sides.partition_point(|side| side.node < node);
        let count = self.sides[first..].partition_point(|side| side.node == node);
        first..first + count
    }

    pub(super) fn has(&self, node: u32) -> bool {
        self.sides[self.sides_of(node)]
            .iter()
            .any(|side| side.is_wanted)
    }

    /// The value at a node for each region that meets there. Empty when no element is left.
    pub(super) fn at(
        &self,
        results: &Results,
        field: &Field,
        reducer: Reducer,
        node: u32,
    ) -> Result<Vec<Recovered>, String> {
        let width = field.width();
        let columns: Vec<usize> = (0..width).collect();
        let (length, all) = (width * self.count, width * self.terms);
        let of_side = |side: &Side| {
            let mut members = self.members[side.members.clone()].to_vec();
            for pair in &self.loans[side.loans.clone()] {
                let lender = &self.sides[self.pairs[*pair as usize][0] as usize];
                members.extend(&self.members[lender.members.clone()]);
            }
            members.sort_unstable();
            members.dedup();
            let mut sums = vec![0.0; members.len() * all];
            let mut left = members.iter().zip(sums.chunks_exact_mut(all));
            let first = |member: &u32| self.near[*member as usize].element as usize * length;
            results.go_on()?;
            results.read_part(&field.values, members.iter().map(first), length, |values| {
                if let Some((member, sums)) = left.next() {
                    self.add(*member, values, &columns, sums);
                }
            })?;
            let of_column = |column: &usize| {
                self.value(side, |member| {
                    let place = members.partition_point(|other| *other < member);
                    &sums[place * all + column * self.terms..][..self.terms]
                })
            };
            let components: Vec<f64> = columns.iter().map(of_column).collect();
            Ok(Recovered {
                region: self.has_regions.then_some(side.region),
                value: reducer.of(&components),
                components,
                elements: side.members.len(),
                source: self.source(side),
            })
        };
        self.sides[self.sides_of(node)]
            .iter()
            .map(of_side)
            .collect()
    }
}

impl Near {
    fn nodes<'a>(&self, kinds: &[Kind], nodes: &'a [u32]) -> &'a [u32] {
        let count = kinds[self.kind as usize].element.nodes.len();
        &nodes[self.first as usize..][..count]
    }
}

/// How many drawn nodes have a value that is not from a full fit of their own.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Counts {
    pub(crate) means: usize,
    pub(crate) neighbours: usize,
    /// From linear fits where the elements would allow quadratic ones, also those of neighbours.
    pub(crate) linear: usize,
}

/// The nodes of a surface, and which of their values each face takes.
pub(super) struct Drawn {
    pub(super) patches: Patches,
    /// Places of the four corners in the sides, or `NONE` where no element is left at the node.
    faces: Vec<[u32; 4]>,
    pub(super) counts: Counts,
}

impl Drawn {
    pub(super) fn new(
        results: &Results,
        mesh: &Mesh,
        count: usize,
        surface: &Surface,
        alive: Option<&[bool]>,
    ) -> Result<Self, String> {
        let regions = Regions::read(results, mesh)?;
        let mut is_drawn = vec![false; mesh.node_count()];
        for node in surface.corners.iter().flatten().filter(|n| **n != NONE) {
            is_drawn[*node as usize] = true;
        }
        let patches = Patches::new(results, mesh, count, &regions, alive, &is_drawn, MOST_SUMS)?;
        let sides = &patches.sides;
        let faces: Vec<[u32; 4]> = (surface.corners.par_iter().zip(&surface.owner))
            .map(|(corners, owner)| {
                // Its corners may have values, but those belong to its neighbours.
                if alive.is_some_and(|alive| !alive[*owner as usize]) {
                    return [NONE; 4];
                }
                let region = regions.of(*owner);
                super::field::own(corners).map(|node| {
                    sides
                        .binary_search_by_key(&(node, region), |side| (side.node, side.region))
                        .map_or(NONE, |place| place as u32)
                })
            })
            .collect();
        let mut is_shown = vec![false; sides.len()];
        for place in faces.iter().flatten().filter(|place| **place != NONE) {
            is_shown[*place as usize] = true;
        }
        let count = |sources: &[Source]| {
            let shown = sides
                .iter()
                .zip(&is_shown)
                .filter(|(_, is_shown)| **is_shown);
            let own = shown.filter(|(side, _)| sources.contains(&patches.source(side)));
            let mut nodes: Vec<u32> = own.map(|(side, _)| side.node).collect();
            nodes.dedup();
            nodes.len()
        };
        let counts = Counts {
            means: count(&[Source::Mean]),
            neighbours: count(&[Source::Neighbours, Source::LinearNeighbours]),
            linear: count(&[Source::Linear, Source::LinearNeighbours]),
        };
        Ok(Self {
            patches,
            faces,
            counts,
        })
    }

    /// Takes the values of a step in the order of the file.
    pub(super) fn step(&self, reducer: Reducer, width: usize) -> Step<'_> {
        let (columns, reducer) = reducer.narrow(width);
        Step {
            drawn: self,
            gathered: Gathered::new(&self.patches, columns, width),
            reducer,
        }
    }
}

pub(super) struct Step<'a> {
    drawn: &'a Drawn,
    gathered: Gathered<'a>,
    reducer: Reducer,
}

impl Step<'_> {
    /// The rows of the next elements.
    pub(super) fn take(&mut self, rows: &[f64]) {
        self.gathered.take(rows);
    }

    /// Four numbers for each face, as [`Surface::numbers`] has them.
    pub(super) fn numbers(self) -> Vec<f32> {
        let count = self.gathered.columns.len();
        let of_side = |components: &mut Vec<f64>, side: &Side| {
            if !side.is_wanted {
                return f32::NAN;
            }
            self.gathered.components(side, components);
            let number = self.reducer.of(components) as f32;
            if number.is_finite() {
                number
            } else {
                f32::NAN
            }
        };
        let sides = self.drawn.patches.sides.par_iter();
        let values: Vec<f32> = sides.map_init(|| vec![0.0; count], of_side).collect();
        let of_corner = |place: &u32| values.get(*place as usize).copied().unwrap_or(f32::NAN);
        let faces = self.drawn.faces.as_flattened();
        faces.par_iter().map(of_corner).collect()
    }
}

/// What the fits need of the values of a step.
pub(crate) struct Gathered<'a> {
    patches: &'a Patches,
    /// Components that the number needs. The others are not kept.
    columns: Vec<usize>,
    width: usize,
    /// For each element near the nodes, each of the columns, and each term.
    sums: Vec<f64>,
    /// Elements of the mesh that were taken, and those near the nodes among them.
    elements: usize,
    done: usize,
}

impl<'a> Gathered<'a> {
    fn new(patches: &'a Patches, columns: Vec<usize>, width: usize) -> Self {
        Self {
            patches,
            sums: vec![0.0; patches.near.len() * columns.len() * patches.terms],
            columns,
            width,
            elements: 0,
            done: 0,
        }
    }

    /// The rows of the next elements, in the order of the file.
    pub(crate) fn take(&mut self, rows: &[f64]) {
        let patches = self.patches;
        let columns = &self.columns;
        let length = self.width * patches.count;
        let first = self.elements;
        self.elements += rows.len() / length;
        let end = self.elements;
        let count = patches.near[self.done..].partition_point(|near| (near.element as usize) < end);
        let own = self.done..self.done + count;
        self.done = own.end;
        let all = columns.len() * patches.terms;
        let sums = &mut self.sums[own.start * all..own.end * all];
        (sums.par_chunks_mut(all).zip(own)).for_each(|(sums, member)| {
            let element = patches.near[member].element as usize;
            let values = &rows[(element - first) * length..][..length];
            patches.add(member as u32, values, columns, sums);
        });
    }

    fn components(&self, side: &Side, components: &mut [f64]) {
        let (terms, count) = (self.patches.terms, self.columns.len());
        for (column, component) in components.iter_mut().enumerate() {
            *component = self.patches.value(side, |member| {
                &self.sums[(member as usize * count + column) * terms..][..terms]
            });
        }
    }

    /// The columns of each side one after the other, see [`Everywhere::side`].
    pub(crate) fn values(self) -> Vec<f64> {
        let count = self.columns.len();
        let mut all = vec![0.0; self.patches.sides.len() * count];
        let sides = all.par_chunks_exact_mut(count).zip(&self.patches.sides);
        sides.for_each(|(components, side)| self.components(side, components));
        all
    }
}

/// The fits at all nodes of a mesh, for the analyses. A node has a side for each region that meets
/// there.
pub(crate) struct Everywhere {
    patches: Patches,
    regions: Regions,
    /// The first side of each node, and the end of the last one.
    first: Vec<u32>,
    pub(crate) sources: Counts,
}

impl Everywhere {
    /// Whether there is room for the fits at all nodes.
    pub(crate) fn check_size(mesh: &Mesh) -> Result<(), String> {
        let is_curved = |cells: &Cells| Element::of(cells.vtk_type).is_some_and(Element::is_curved);
        let most = match mesh.cells.iter().any(is_curved) {
            true => MOST_SUMS / TERMS,
            false => MOST_SUMS / LINEAR,
        };
        match mesh.element_count() > most {
            true => Err(format!(
                "There are no recovered values in the whole of this mesh: it has more than {} million \
                 elements.",
                most / 1_000_000
            )),
            false => Ok(()),
        }
    }

    /// Elements that are not alive take no part. The error is the reason why nothing is recovered.
    pub(crate) fn new(
        results: &Results,
        mesh: &Mesh,
        field: &Field,
        alive: Option<&[bool]>,
    ) -> Result<Self, String> {
        let count = points_of(mesh, field)?;
        Self::check_size(mesh)?;
        let regions = Regions::read(results, mesh)?;
        let wanted = vec![true; mesh.node_count()];
        let patches = Patches::new(results, mesh, count, &regions, alive, &wanted, MOST_SUMS)?;
        let mut first = vec![0; mesh.node_count() + 1];
        for side in &patches.sides {
            first[side.node as usize + 1] += 1;
        }
        for node in 0..mesh.node_count() {
            first[node + 1] += first[node];
        }
        let of = |sources: &[Source]| {
            let sides = patches.sides.par_iter();
            (sides.filter(|side| sources.contains(&patches.source(side)))).count()
        };
        let sources = Counts {
            means: of(&[Source::Mean]),
            neighbours: of(&[Source::Neighbours, Source::LinearNeighbours]),
            linear: of(&[Source::Linear, Source::LinearNeighbours]),
        };
        Ok(Self {
            patches,
            regions,
            first,
            sources,
        })
    }

    pub(crate) fn gather(&self, columns: Vec<usize>, width: usize) -> Gathered<'_> {
        Gathered::new(&self.patches, columns, width)
    }

    /// The side of a node to which an element belongs. `None` when no element of its region is left
    /// there.
    pub(crate) fn side(&self, node: u32, element: u32) -> Option<usize> {
        let own = self.first[node as usize] as usize..self.first[node as usize + 1] as usize;
        let region = self.regions.of(element);
        let place = (self.patches.sides[own.clone()].iter()).position(|side| side.region == region);
        place.map(|place| own.start + place)
    }
}

/// Elements in their order, and their nodes one after the other.
type Around = (Vec<Near>, Vec<u32>);

/// Elements that are alive and have a wanted node. `None` when there are more than `most`.
fn elements_with(
    results: &Results,
    mesh: &Mesh,
    kinds: &[u32],
    alive: Option<&[bool]>,
    wanted: &[bool],
    most: usize,
) -> Result<Option<Around>, String> {
    let (mut near, mut nodes) = (Vec::new(), Vec::new());
    let mut first = 0;
    for (cells, kind) in mesh.cells.iter().zip(kinds) {
        let width = cells.nodes.shape[1];
        results.for_each_piece(&cells.nodes, width, |numbers| {
            let count = wanted.len() as f64;
            if !numbers.par_iter().all(|node| *node >= 0.0 && *node < count) {
                return Err("The elements of this mesh name a node that is not there.".into());
            }
            if near.len() <= most {
                let rows = numbers.par_chunks_exact(width).enumerate();
                let takes_part = |(row, nodes): &(usize, &[f64])| {
                    alive.is_none_or(|alive| alive[first + row])
                        && nodes.iter().any(|node| wanted[*node as usize])
                };
                let rows: Vec<(usize, &[f64])> = rows.filter(takes_part).collect();
                let start = nodes.len();
                near.par_extend(rows.par_iter().enumerate().map(|(n, (row, _))| Near {
                    element: (first + row) as u32,
                    kind: *kind,
                    first: (start + n * width) as u32,
                }));
                let own = rows.par_iter().flat_map_iter(|(_, nodes)| *nodes);
                nodes.par_extend(own.map(|node| *node as u32));
            }
            first += numbers.len() / width;
            Ok(())
        })?;
    }
    Ok((near.len() <= most).then_some((near, nodes)))
}

/// The places of some nodes, which rise, before any displacement.
fn places_of(results: &Results, mesh: &Mesh, nodes: &[u32]) -> Result<Vec<Point>, String> {
    let mut places = Vec::with_capacity(nodes.len());
    let mut first = 0;
    results.for_each_piece(&mesh.points, 3, |numbers| {
        let end = first + numbers.len() / 3;
        while let Some(node) = nodes.get(places.len()).map(|node| *node as usize) {
            if node >= end {
                break;
            }
            let row = 3 * (node - first);
            places.push([numbers[row], numbers[row + 1], numbers[row + 2]]);
        }
        first = end;
        Ok(())
    })?;
    Ok(places)
}

/// Integration points around a node, which is at the origin.
#[derive(Default)]
pub(super) struct Patch {
    count: f64,
    sum: Point,
    products: [Point; 3],
    /// Square of the way to the farthest point.
    size: f64,
}

impl Patch {
    pub(super) fn add(&mut self, point: Point) {
        self.count += 1.0;
        for i in 0..3 {
            self.sum[i] += point[i];
            for j in 0..3 {
                self.products[i][j] += point[i] * point[j];
            }
        }
        self.size = self.size.max(dot(point, point));
    }

    /// How the points spread; `None` when they lie in a plane, or hardly beside it. `rounding` is
    /// that of the coordinates.
    fn spread(&self, rounding: f64) -> Option<Spread> {
        let size = self.size.sqrt();
        let middle = self.sum.map(|x| x / size / self.count);
        let spread = [0, 1, 2].map(|i| {
            [0, 1, 2].map(|j| self.products[i][j] / self.size - self.count * middle[i] * middle[j])
        });
        let (along, axes) = axes_of(spread);
        let least = along.into_iter().fold(f64::INFINITY, f64::min);
        let most = along.into_iter().fold(0.0, f64::max);
        let thickness = (least / self.count).sqrt() * size;
        // A coordinate that is not a number, or no way at all to the points, ends here too.
        let is_solid = along.iter().all(|x| x.is_finite())
            && least > THINNEST * THINNEST * most
            && thickness > ABOVE_ROUNDING * rounding;
        is_solid.then_some(Spread {
            size,
            middle,
            along,
            axes,
            thickness,
        })
    }

    /// `a` and `b` of the least-squares fit of a linear function, so that its value at the node is
    /// the sum of `(a + b . x) v`. `None` when the points do not determine it, or hardly do.
    pub(super) fn fit(&self, rounding: f64) -> Option<(f64, Point)> {
        let spread = self.spread(rounding)?;
        let mut slope = [0.0; 3];
        for (along, axis) in spread.along.into_iter().zip(spread.axes) {
            let part = dot(axis, spread.middle) / along;
            for (slope, x) in slope.iter_mut().zip(axis) {
                *slope += part * x;
            }
        }
        // The sum of the squares of all factors is the same number as `a`.
        let a = 1.0 / self.count + dot(slope, spread.middle);
        (a <= MOST_GROWTH).then(|| (a, slope.map(|x| -x / spread.size)))
    }
}

/// How points spread around their middle, in units of the size.
struct Spread {
    size: f64,
    middle: Point,
    /// Sums of the squares along each axis.
    along: Point,
    axes: [Point; 3],
    /// Mean way from the middle along the thinnest axis.
    thickness: f64,
}

/// Functions, by their terms, whose products add up to 1 for a function with itself and to 0 for two
/// of them, over the points of a patch. With them a fit needs no system of equations, and it does
/// not matter how thin or how large the patch is.
struct Basis(Vec<[f64; TERMS]>);

impl Basis {
    /// `None` when the points do not determine a function of this order, or hardly do.
    fn new(patch: &Patch, points: &[Point], order: u8, rounding: f64) -> Option<Self> {
        let spread = patch.spread(rounding)?;
        let mut constant = [0.0; TERMS];
        constant[0] = 1.0 / patch.count.sqrt();
        let mut all = vec![constant];
        for (along, axis) in spread.along.into_iter().zip(spread.axes) {
            let mut linear = [0.0; TERMS];
            linear[0] = -dot(axis, spread.middle) / along.sqrt();
            for (term, x) in linear[1..].iter_mut().zip(axis) {
                *term = x / along.sqrt() / spread.size;
            }
            all.push(linear);
        }
        if order < 2 {
            return Some(Self(all));
        }
        // The products of the linear ones, less what the others have of them.
        let of_points = |terms: &[f64; TERMS]| -> Vec<f64> {
            points.iter().map(|at| value_at(terms, *at)).collect()
        };
        let mut known: Vec<Vec<f64>> = all.iter().map(of_points).collect();
        let least = THINNEST.max(ABOVE_ROUNDING * rounding / spread.thickness);
        for (i, j) in PRODUCTS {
            let mut terms = product(&all[1 + i], &all[1 + j]).map(|x| x * patch.count);
            let mut values: Vec<f64> = (known[1 + i].iter().zip(&known[1 + j]))
                .map(|(a, b)| a * b * patch.count)
                .collect();
            // The second time takes away what rounding has left.
            for _ in 0..2 {
                for (other, own) in all.iter().zip(&known) {
                    let part: f64 = values.iter().zip(own).map(|(a, b)| a * b).sum();
                    (terms.iter_mut().zip(other)).for_each(|(a, b)| *a -= part * b);
                    (values.iter_mut().zip(own)).for_each(|(a, b)| *a -= part * b);
                }
            }
            let length = values.iter().map(|x| x * x).sum::<f64>().sqrt();
            // Without the others nothing is left of it when the points lie in too few layers.
            if length <= least * patch.count.sqrt() || !length.is_finite() {
                return None;
            }
            all.push(terms.map(|x| x / length));
            known.push(values.into_iter().map(|x| x / length).collect());
        }
        Some(Self(all))
    }

    /// The factors for the value of the fit at a place. `None` where errors would grow too much.
    fn at(&self, place: Point, most: f64) -> Option<[f64; TERMS]> {
        let mut factors = [0.0; TERMS];
        let mut growth = 0.0;
        for terms in &self.0 {
            let own = value_at(terms, place);
            growth += own * own;
            (factors.iter_mut().zip(terms)).for_each(|(a, b)| *a += own * b);
        }
        (growth <= most).then_some(factors)
    }
}

fn value_at(terms: &[f64; TERMS], at: Point) -> f64 {
    let products = terms[LINEAR..].iter().zip(PRODUCTS);
    let products = products.map(|(term, (i, j))| term * at[i] * at[j]);
    terms[0] + dot([terms[1], terms[2], terms[3]], at) + products.sum::<f64>()
}

/// Of two linear functions.
fn product(a: &[f64; TERMS], b: &[f64; TERMS]) -> [f64; TERMS] {
    let mut terms = [0.0; TERMS];
    terms[0] = a[0] * b[0];
    for i in 1..LINEAR {
        terms[i] = a[0] * b[i] + a[i] * b[0];
    }
    for (term, (i, j)) in terms[LINEAR..].iter_mut().zip(PRODUCTS) {
        let (i, j) = (1 + i, 1 + j);
        *term = if i == j {
            a[i] * b[i]
        } else {
            a[i] * b[j] + a[j] * b[i]
        };
    }
    terms
}

/// The largest coordinate, which has the largest rounding.
fn farthest(place: Point) -> f64 {
    place.iter().fold(0.0, |far: f64, x| far.max(x.abs()))
}

/// Eigenvalues and eigenvectors of a symmetric matrix, by Jacobi's rotations.
pub(super) fn axes_of(mut matrix: [Point; 3]) -> (Point, [Point; 3]) {
    let mut axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // Each round at least squares what is left beside the diagonal, so this is more than enough.
    for _ in 0..10 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if matrix[p][q] == 0.0 {
                continue;
            }
            let half = (matrix[q][q] - matrix[p][p]) / (2.0 * matrix[p][q]);
            let tangent = half.signum() / (half.abs() + half.hypot(1.0));
            let cosine = 1.0 / tangent.hypot(1.0);
            let sine = tangent * cosine;
            let turn = |a: f64, b: f64| (cosine * a - sine * b, sine * a + cosine * b);
            for row in &mut matrix {
                (row[p], row[q]) = turn(row[p], row[q]);
            }
            for i in 0..3 {
                (matrix[p][i], matrix[q][i]) = turn(matrix[p][i], matrix[q][i]);
                (axes[p][i], axes[q][i]) = turn(axes[p][i], axes[q][i]);
            }
        }
    }
    ([0, 1, 2].map(|i| matrix[i][i]), axes)
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
