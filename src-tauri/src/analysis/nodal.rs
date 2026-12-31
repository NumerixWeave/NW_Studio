//! Forces that follow from the stress at the integration points of elements.
//!
//! The force of an element at one of its nodes is the integral of the slopes of the node's shape
//! function times the stress. It is what must act on the element there to hold its stress. The sum over
//! the elements, with mass times acceleration in a dynamic run, is therefore the force that acts on the
//! body at the node from outside: the force of the support on the body, or a load.
//!
//! A Cauchy stress belongs to the deformed body. A small strain and a first Piola-Kirchhoff stress
//! belong to the undeformed one.
//!
//! A wrong order of the points, a wrong shape of the body or lengths in two units still give forces that
//! look right. So the forces at all nodes are computed, and those without a load are looked at.

use rayon::prelude::*;
use std::ops::Range;

use super::body::{dot, length, minus, plus, times, Body, Group, Inner, Vector};
use super::job::listed;
use super::outline::Outline;
use super::series::{Notes, Status};

/// A node without a load may keep this part of the forces that the elements around it have there.
/// Saved runs keep less than 1e-6 in single precision. One with the undeformed shape at a strain of
/// 0.2 % keeps more at a third of the nodes, and one with a wrong order of the points at most of them.
const MOST_LEFT: f64 = 1e-4;
/// The part of the nodes that must keep less. Not all, because supports that nobody has named are
/// among them.
const MOST_NODES: f64 = 0.75;
/// Nodes with less than this part of the largest forces are not looked at. A part of the body without
/// stress is in balance whatever is wrong elsewhere.
const LEAST_FORCE: f64 = 1e-3;
/// With fewer nodes than this nothing can be said about most of them.
const LEAST_NODES: usize = 8;
/// A face belongs to an edge when its normal is turned by more than 30 degrees from the mean one.
const LEAST_TURN: f64 = 0.5;
/// Two numbers count as the same when they are apart by less than this part of their size.
pub const SAME: f64 = 1e-3;

/// Elements that one processor takes at a time.
const SHARE: usize = 1 << 9;

/// Three rows, one for each direction of the force.
type Matrix = [Vector; 3];

/// What some elements that follow each other give to their nodes.
#[derive(Default)]
pub struct ElementForces {
    /// Node by node, one element after the other.
    pub forces: Vec<Vector>,
    /// The part of the surface of the element that belongs to each node, along the normal outward.
    pub areas: Vec<Vector>,
    /// Of each integration point.
    pub volumes: Vec<f64>,
    pub faults: Faults,
}

/// Elements that have no usable shape.
#[derive(Debug, Clone, Copy, Default)]
pub struct Faults {
    pub flat: usize,
    pub turned: usize,
    /// Integration points with a stress that is not a number.
    pub without_number: usize,
}

impl Faults {
    pub fn add(&mut self, other: Self) {
        self.flat += other.flat;
        self.turned += other.turned;
        self.without_number += other.without_number;
    }

    pub fn note(of_steps: impl Iterator<Item = (u64, Self)>, notes: &mut Notes) {
        let mut all = Self::default();
        for (step, own) in of_steps {
            all.add(own);
            if own.without_number > 0 {
                notes.add(format!(
                    "The stress in step {step} is not a number at {} integration points.",
                    own.without_number
                ));
            }
        }
        if all.flat > 0 {
            notes.add("Some elements have a point without volume. It was left out.");
        }
        if all.turned > 0 {
            notes.add("Some elements are turned inside out. Their share is doubtful.");
        }
    }
}

/// The forces of the elements with these places in the group, in the shape that `body` has. `rows` has
/// the stresses of the group, and `tensor` the places of xx, xy, xz, yx and so on in one of them.
/// `before` are the places of the nodes before any displacement.
pub fn of_elements(
    body: &Body,
    before: &[Vector],
    group: &Group,
    elements: Range<usize>,
    rows: &[f64],
    tensor: &[usize; 9],
) -> ElementForces {
    let (count, points) = (group.element.nodes.len(), group.rule.points.len());
    let width = rows.len() / (group.numbers.len() * points);
    let inner = group.rule.points.iter();
    let inner: Vec<Inner> = inner.map(|p| Inner::new(group.element, p)).collect();
    let mut found = ElementForces {
        forces: vec![[0.; 3]; elements.len() * count],
        areas: vec![[0.; 3]; elements.len() * count],
        ..Default::default()
    };
    let (mut places, mut slopes) = (Vec::new(), Vec::new());
    let nodes = found.forces.chunks_exact_mut(count);
    let nodes = nodes.zip(found.areas.chunks_exact_mut(count));
    for (element, (forces, areas)) in elements.zip(nodes) {
        let own = &group.nodes[element * count..][..count];
        places.clear();
        places.extend(own.iter().map(|node| body.places[*node as usize]));
        let mut faults = Faults::default();
        // Files count the nodes of a wedge in two orders. With one of them all volumes are negative
        // from the start, so a wedge is turned inside out when its sign has changed since.
        let sign = if group.element.corners == 6 {
            let first: Vec<Vector> = own.iter().map(|node| before[*node as usize]).collect();
            let mut volumes = inner.iter().filter_map(|p| p.place(&first, &mut slopes));
            volumes.next().map_or(1., f64::signum)
        } else {
            1.
        };
        for (number, inner) in inner.iter().enumerate() {
            let volume = inner.place(&places, &mut slopes);
            found.volumes.push(volume.map_or(0., f64::abs));
            let Some(volume) = volume else {
                faults.flat = 1;
                continue;
            };
            if volume * sign < 0. {
                faults.turned = 1;
            }
            let row = &rows[(element * points + number) * width..][..width];
            if tensor.iter().any(|place| !row[*place].is_finite()) {
                faults.without_number += 1;
            }
            let stress: Matrix = [0, 1, 2].map(|i| [0, 1, 2].map(|j| row[tensor[3 * i + j]]));
            for ((force, area), slope) in forces.iter_mut().zip(areas.iter_mut()).zip(&slopes) {
                let slope = times(volume.abs(), *slope);
                *force = plus(*force, stress.map(|row| dot(row, slope)));
                *area = plus(*area, slope);
            }
        }
        found.faults.add(faults);
    }
    found
}

/// Do something for each fixed share of the elements of a group, on all processors, and return the
/// answers in the order of the elements. So the last digits of a sum do not depend on the number of
/// processors.
pub fn in_shares<T: Send>(group: &Group, of_share: impl Fn(Range<usize>) -> T + Sync) -> Vec<T> {
    let count = group.numbers.len();
    let shares = (0..count.div_ceil(SHARE)).into_par_iter();
    let range = |share: usize| share * SHARE..count.min((share + 1) * SHARE);
    shares.map(|share| of_share(range(share))).collect()
}

/// Sums at each node of the mesh.
pub struct Nodal {
    force: Vec<Vector>,
    /// The part of the outside of the body that belongs to the node. Nothing inside of it.
    area: Vec<Vector>,
    /// Of the sizes of what was added to the force and to the area.
    sizes: Vec<[f64; 2]>,
}

/// What is left at the nodes without a load.
#[derive(Debug, Clone, Copy)]
pub struct Left {
    pub force: f64,
    /// As a part of the forces of the elements at the node.
    pub ratio: f64,
    /// The largest forces of the elements at a node.
    pub most: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum Check {
    /// Some forces are not known.
    #[default]
    Impossible,
    /// Too few nodes without a load have any, as at the start of a wave.
    TooFew,
    /// The elements have no forces.
    Unloaded,
    Left(Left),
}

impl Nodal {
    pub fn new(nodes: usize) -> Self {
        Self {
            force: vec![[0.; 3]; nodes],
            area: vec![[0.; 3]; nodes],
            sizes: vec![[0.; 2]; nodes],
        }
    }

    pub fn add(&mut self, node: usize, force: Vector, area: Vector) {
        self.force[node] = plus(self.force[node], force);
        self.area[node] = plus(self.area[node], area);
        self.sizes[node][0] += length(force);
        self.sizes[node][1] += length(area);
    }

    /// The largest change of the force at a node, as a part of the largest forces. `None` when these are
    /// the same forces.
    pub fn apart(&self, other: &Self) -> Option<f64> {
        let ways = self.force.iter().zip(&other.force);
        let way = ways.map(|(a, b)| length(minus(*a, *b))).fold(0., f64::max);
        let most = self.sizes.iter().map(|[size, _]| *size).fold(0., f64::max);
        Some(way / most).filter(|part| *part > SAME)
    }

    /// Most nodes have less than this. A node may have a force across the surface, from a pressure or a
    /// support, so there only the part along the surface counts, at an edge that along the edge, and
    /// nothing at a corner. `shape` has the places of the nodes, and `has_load` leaves out more nodes.
    pub fn left(
        &self,
        outline: &Outline,
        shape: &[Vector],
        has_load: impl Fn(usize) -> bool + Sync,
    ) -> Check {
        let sizes = || self.sizes.iter().map(|[size, _]| *size);
        let most = sizes().fold(0., f64::max);
        if most == 0. {
            return match sizes().any(f64::is_nan) {
                true => Check::Impossible,
                false => Check::Unloaded,
            };
        }
        let normals = outline.normals(shape);
        let of_node = |node: usize| {
            let ([size, around], area) = (self.sizes[node], self.area[node]);
            // A size that is not a number is not small.
            if around == 0. || has_load(node) || size < LEAST_FORCE * most {
                return None;
            }
            let outside = length(area);
            let mean = (outside > 1e-3 * around).then(|| times(1. / outside, area));
            let mut across: Vec<Vector> = Vec::new();
            for normal in mean
                .into_iter()
                .chain(outline.of_node(node).map(|face| normals[face]))
            {
                let new = across_of(&across, normal);
                let size = length(new);
                if size > LEAST_TURN {
                    across.push(times(1. / size, new));
                }
                if across.len() == 3 {
                    return None;
                }
            }
            let left = length(across_of(&across, self.force[node]));
            let ratio = left / size;
            let ratio = if ratio.is_nan() { f64::INFINITY } else { ratio };
            Some([left, ratio])
        };
        let nodes = 0..self.force.len();
        let all: Vec<[f64; 2]> = nodes.into_par_iter().filter_map(of_node).collect();
        if all.len() < LEAST_NODES {
            // One without a number is no force that is known.
            return match all.iter().all(|[_, ratio]| ratio.is_finite()) {
                true => Check::TooFew,
                false => Check::Impossible,
            };
        }
        let below = |which: usize| {
            let mut all: Vec<f64> = all.iter().map(|both| both[which]).collect();
            let place = (MOST_NODES * all.len() as f64) as usize;
            *all.select_nth_unstable_by(place, f64::total_cmp).1
        };
        Check::Left(Left {
            force: below(0),
            ratio: below(1),
            most,
        })
    }
}

/// What remains of a vector without its parts along some directions that are square to each other.
fn across_of(directions: &[Vector], vector: Vector) -> Vector {
    let without = |left: Vector, along: &Vector| minus(left, times(dot(left, *along), *along));
    directions.iter().fold(vector, without)
}

impl Left {
    pub fn is_small(self) -> bool {
        self.ratio <= MOST_LEFT
    }
}

impl Check {
    pub fn left(self) -> Option<Left> {
        match self {
            Self::Left(left) => Some(left),
            _ => None,
        }
    }

    /// The largest forces of the elements at a node, when nodes without a load keep too much.
    pub fn failed_with(self) -> Option<f64> {
        self.left()
            .filter(|left| !left.is_small())
            .map(|left| left.most)
    }
}

/// How far the forces of some steps can be trusted, and the sentence that says why. The notes get it
/// too, and what else one has to know.
pub fn judge(checks: &[(u64, Check)], notes: &mut Notes) -> (Status, String) {
    let largest = checks.iter().filter_map(|(_, check)| check.left());
    let largest = largest.fold(0., |most: f64, left| most.max(left.most));
    let (mut wrong, mut tiny, mut open, mut few) = (vec![], vec![], vec![], vec![]);
    let mut is_checked = false;
    for (step, check) in checks {
        match check {
            Check::Unloaded => {}
            Check::Impossible => open.push(*step),
            Check::TooFew => few.push(*step),
            Check::Left(left) if left.is_small() => is_checked = true,
            // After unloading only the rest of the last iteration is there.
            Check::Left(left) if left.ratio * left.most <= MOST_LEFT * largest => tiny.push(*step),
            Check::Left(_) => wrong.push(*step),
        }
    }
    if !tiny.is_empty() {
        notes.add(format!(
            "Forces that are tiny against those of other steps do not balance. The numbers say only that \
             they are tiny in {}.",
            listed(&tiny)
        ));
    }
    if !few.is_empty() && is_checked {
        notes.add(format!(
            "The other steps show that the forces are right. Too few nodes without a load have a force to \
             look at in {}.",
            listed(&few)
        ));
    }
    let (status, why) = if !wrong.is_empty() {
        let why = format!("{UNBALANCED} This is so in {}.", listed(&wrong));
        (Status::NotBalanced, why)
    } else if !is_checked {
        (Status::Unchecked, UNCHECKED.to_string())
    } else if !open.is_empty() {
        let why = format!("{UNCHECKED} This is so in {}.", listed(&open));
        (Status::Unchecked, why)
    } else {
        (Status::Balanced, BALANCED.to_string())
    };
    notes.add(why.clone());
    (status, why)
}

const UNCHECKED: &str = "It could not be checked whether nodes without a load keep a force.";
const BALANCED: &str =
    "Checked: nodes without a load keep nearly no force. This says little where the \
    stress is nearly the same everywhere.";
const UNBALANCED: &str = "Does not balance: many nodes that should have no load keep a force, so the \
    numbers can be wrong. Possible reasons are gravity or other body forces, the order of the \
    integration points, the measure of the stress, units of length, contact, cohesive elements, \
    hourglass forces, elements of the F-bar kind, a solver that stopped early, or loads and supports \
    that are at many of the nodes.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_with_too_few_loaded_nodes_does_not_spoil_the_others() {
        let good = Check::Left(Left {
            force: 0.,
            ratio: 1e-7,
            most: 1.,
        });
        let mut notes = Notes::default();
        let (status, _) = judge(&[(0, Check::TooFew), (1, good)], &mut notes);
        assert_eq!(status, Status::Balanced);
        assert!(notes
            .0
            .iter()
            .any(|note| note.contains("Too few nodes") && note.contains("step 0")));
        for (own, other) in [(Check::TooFew, Check::TooFew), (Check::Impossible, good)] {
            let (status, _) = judge(&[(0, own), (1, other)], &mut Notes::default());
            assert_eq!(status, Status::Unchecked);
        }
    }
}
