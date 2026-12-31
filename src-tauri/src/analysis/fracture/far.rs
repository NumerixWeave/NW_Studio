//! J of a crack without sharp faces, from elements far from its end.
//!
//! For a shift `q` along the growth that is one around the end of the crack and falls to zero between two
//! circles, the sum over the elements between them is the mean of `integral (W n_k - u_i,k P_ij n_j) g_k`
//! over all lines from one side of the crack to the other. So nothing within the inner circle counts, but
//! its inertia. See "Cracks without sharp faces" in the documentation for what this means.
//!
//! In a dynamic run the kinetic energy `T` goes along: `(W + T) n_k`, and the elements within have
//! `rho a_i u_i,k - rho v_i v_i,k` (Nakamura, Shih and Freund, Eng. Fract. Mech. 22, 1985). When the field moves on
//! with the crack at the speed `c`, `v_i = -c u_i,k g_k`, and these two cancel at each place. Damaged elements have
//! neither: the nodes of broken ones ring, which says nothing about the body.
//!
//! The circles are cylinders along the thickness, so that J is a mean over the thickness.

use rayon::prelude::*;
use std::collections::HashMap;

use super::front::nodes_of;
use super::integral::{self, Reader, State};
use super::tip::{Material, Matrix};
use super::Motion;
use crate::analysis::body::{dot, length, minus, plus_times, Vector};

/// An element has lost stiffness when its stress is off by more than this part from that of its strain. In
/// a phase field solution the error of J from this loss is of second order.
const MOST_LOSS: f64 = 0.2;
/// Elements with less than this part of the mean energy are too idle to be compared.
const LEAST_ENERGY: f64 = 1e-4;

/// Where the crack ends, and the part around it.
#[derive(Debug, Clone, Copy)]
pub struct End {
    /// In the plane across the front.
    pub place: Vector,
    /// Growth, across the crack, and along the front.
    pub axes: [Vector; 3],
    /// The ends of the part along the third axis.
    pub ends: [f64; 2],
    /// Along the second axis from the end of the crack, in a half model.
    pub symmetry: Option<f64>,
    /// Elements that reach nearer add no inertia. Accelerations and velocities rise too steeply there for the
    /// elements. Close to the end the field always moves on with the crack, so their sum is zero.
    pub core: f64,
}

impl End {
    /// Along the growth and across the crack.
    pub fn seen(&self, place: Vector) -> [f64; 2] {
        let way = minus(place, self.place);
        [0, 1].map(|axis| dot(way, self.axes[axis]))
    }

    pub fn distance(&self, place: Vector) -> f64 {
        let [x, y] = self.seen(place);
        x.hypot(y)
    }

    pub fn thickness(&self) -> f64 {
        self.ends[1] - self.ends[0]
    }
}

/// What an element has in a step.
#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    /// By how much its stress is off from that of its strain. Zero without constants.
    pub loss: f64,
    pub has_lost: bool,
    pub is_plastic: bool,
    pub is_number: bool,
    /// Of the displacement.
    pub gradient: f64,
}

/// How an element counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Whole,
    /// What its stress and strain add is also computed apart. J has it when the energy is half of the two. A
    /// work density also has what the damage has taken up, so J leaves the element out then. J never has its inertia
    /// and its kinetic energy.
    Damaged,
}

/// J and what one has to know about it, for one pair of circles.
#[derive(Debug, Clone, Copy, Default)]
pub struct Flux {
    pub j: f64,
    /// The same for growth across the crack: by so much J changes when the growth is turned.
    pub across: f64,
    /// What the stress and strain of the damaged elements add, or would add when `j` does not have them.
    pub damaged: f64,
    /// Not in `j`: what the inertia and the kinetic energy of the damaged elements would add.
    pub left_out: f64,
    /// The part of the mass within the larger circle that is in damaged elements, by the places of the integration points.
    /// Eroded elements have none.
    pub mass: f64,
    /// Of `j`: what the elements within the circles add.
    pub inertia: f64,
    /// Of `j`: the kinetic energy that crosses the lines.
    pub kinetic: f64,
    /// By how much the forces on nodes within the larger circle would change J.
    pub load: f64,
    pub is_plastic: bool,
    /// Difference between the stress and that of the strain, as a part of the stress.
    pub loss: f64,
    /// The largest strain.
    pub strain: f64,
}

fn square(matrix: &Matrix) -> f64 {
    matrix.iter().flatten().map(|x| x * x).sum()
}

fn strain_and_stress(reader: &Reader, state: &State) -> (Matrix, Matrix) {
    integral::strain_and_stress(reader.step, &state.gradient, &state.stress)
}

/// The work of the stress for each volume: that of the run, or that of a material whose stress grows in
/// proportion to the strain, also with less stiffness.
fn energy(reader: &Reader, state: &State) -> f64 {
    if let Some(energy) = reader.step.energy {
        return energy[state.number];
    }
    integral::half_work(&strain_and_stress(reader, state))
}

/// Each element of the body, group by group.
fn places(reader: &Reader) -> Vec<(usize, usize)> {
    let groups = reader.body.groups.iter().enumerate();
    let all = groups.flat_map(|(group, own)| (0..own.numbers.len()).map(move |n| (group, n)));
    all.collect()
}

/// Looks at each element, in the order of the body.
pub fn look(reader: &Reader) -> Vec<Look> {
    let of = |(group, element): &(usize, usize)| {
        let [mut difference, mut wanted, mut volume] = [0.; 3];
        let mut all = Look {
            is_number: true,
            ..Look::default()
        };
        for state in reader.states(*group, *element) {
            let flow = reader
                .step
                .plastic_strain
                .map_or(0., |all| all[state.number]);
            all.is_plastic |= flow > 0.;
            let size = square(&state.gradient);
            all.gradient = all.gradient.max(size.sqrt());
            all.is_number &= (size + square(&state.stress) + flow + energy(reader, &state))
                .is_finite()
                && state.inertia.iter().all(|x| x.is_finite());
            volume += state.volume;
            if let Some(material) = reader.material {
                let (strain, stress) = strain_and_stress(reader, &state);
                let expected = material.stress(&strain);
                let apart = [0, 1, 2].map(|i| minus(stress[i], expected[i]));
                difference += state.volume * square(&apart);
                wanted += state.volume * square(&expected);
            }
        }
        (all, difference, wanted, volume)
    };
    let all: Vec<_> = places(reader).par_iter().map(of).collect();
    let total: f64 = all.iter().map(|(.., volume)| volume).sum();
    let mean = all.iter().map(|(_, _, wanted, _)| wanted).sum::<f64>() / total;
    let judge = |(mut one, difference, wanted, volume): (Look, f64, f64, f64)| {
        // Flow has a stress of its own.
        if !one.is_plastic && wanted > LEAST_ENERGY * mean * volume {
            one.loss = (difference / wanted).sqrt();
            one.has_lost = one.loss > MOST_LOSS;
        }
        one
    };
    all.into_iter().map(judge).collect()
}

/// The mean of the velocities at the whole elements. One that all of the body has says nothing about the crack, and nodes
/// that ring say nothing about the body. Zero without whole elements, where nothing is left of the kinetic energy in J.
fn mean_velocity(
    reader: &Reader,
    velocity: &[Vector],
    all: &[(usize, usize)],
    parts: &[Part],
) -> Vector {
    let whole = all
        .iter()
        .zip(parts)
        .filter(|(_, part)| **part == Part::Whole);
    let nodes = whole.flat_map(|((group, n), _)| nodes_of(&reader.body.groups[*group], *n));
    let (sum, count) = nodes.fold(([0.; 3], 0.), |(sum, count), node| {
        (plus_times(sum, 1., velocity[*node as usize]), count + 1.)
    });
    sum.map(|x| x / f64::max(count, 1.))
}

/// The mean of the displacement gradient over the whole elements. A constant gradient adds nothing to J when the
/// forces are in balance. When the body has turned it is much larger than the strain, and would make a small
/// rest of the balance large, so it is taken away. The part along an axis in which a support can hold the body
/// stays: the force of the support is not in the balance.
fn mean_gradient(reader: &Reader, end: &End, all: &[(usize, usize)], parts: &[Part]) -> Matrix {
    let of = |((group, element), part): (&(usize, usize), &Part)| {
        let mut sums = ([[0.; 3]; 3], 0.);
        for state in reader
            .states(*group, *element)
            .filter(|_| *part == Part::Whole)
        {
            for (sum, row) in sums.0.iter_mut().zip(state.gradient) {
                *sum = plus_times(*sum, state.volume, row);
            }
            sums.1 += state.volume;
        }
        sums
    };
    let each: Vec<(Matrix, f64)> = all.par_iter().zip(parts).map(of).collect();
    let volume: f64 = each.iter().map(|(_, volume)| volume).sum();
    let mut mean = [[0.; 3]; 3];
    for (sum, _) in each.iter().filter(|_| volume > 0.) {
        for (own, row) in mean.iter_mut().zip(sum) {
            *own = plus_times(*own, 1. / volume, *row);
        }
    }
    let held = [Some(end.axes[2]), end.symmetry.map(|_| end.axes[1])];
    for axis in held.into_iter().flatten() {
        let along = [0, 1, 2].map(|k| dot(axis, mean.map(|row| row[k])));
        mean = [0, 1, 2].map(|i| plus_times(mean[i], -axis[i], along));
    }
    mean
}

/// What an element adds: along the growth and across it, then its inertia for both.
#[derive(Default, Clone, Copy)]
struct Sums {
    flux: [f64; 2],
    inertia: [f64; 2],
    kinetic: [f64; 2],
    difference: f64,
    stress: f64,
    strain: f64,
    volume: f64,
}

/// J for each pair of radii. `parts` and `states` have an entry for each element of the body. Half of the square of
/// a `velocity` is the kinetic energy for each volume.
pub fn flux(
    reader: &Reader,
    velocity: Option<&[Vector]>,
    end: &End,
    circles: &[[f64; 2]],
    parts: &[Part],
    states: &[Look],
) -> Vec<Flux> {
    let all = places(reader);
    let mean = mean_gradient(reader, end, &all, parts);
    let common = velocity.map(|velocity| mean_velocity(reader, velocity, &all, parts));
    let of = |at: usize| {
        let (group, element) = all[at];
        let nodes = nodes_of(&reader.body.groups[group], element);
        let far: Vec<f64> = nodes
            .iter()
            .map(|node| end.distance(reader.body.places[*node as usize]))
            .collect();
        let near = far.iter().copied().fold(f64::INFINITY, f64::min);
        let farthest = far.iter().copied().fold(0., f64::max);
        // An element can reach into a circle with none of its nodes in it.
        let first = reader.body.places[nodes[0] as usize];
        let reach = nodes.iter().fold(0., |most, node| {
            let way = minus(reader.body.places[*node as usize], first);
            f64::max(most, dot(way, way).sqrt())
        });
        let touched: Vec<usize> = (0..circles.len())
            .filter(|n| near - reach < circles[*n][1])
            .collect();
        let mut sums = vec![Sums::default(); touched.len()];
        if touched.is_empty() {
            return (touched, sums);
        }
        for state in reader.states(group, element) {
            let energy = energy(reader, &state);
            let gradient = [0, 1, 2].map(|i| minus(state.gradient[i], mean[i]));
            let moved = [0, 1].map(|axis| gradient.map(|row| dot(row, end.axes[axis])));
            // The velocity, and its change along each axis.
            let speed = velocity.zip(common).map(|(velocity, common)| {
                let own = nodes
                    .iter()
                    .map(|node| minus(velocity[*node as usize], common));
                let shape = own.clone().zip(&state.at.shape);
                let value = shape.fold([0.; 3], |sum, (v, shape)| plus_times(sum, *shape, v));
                let slopes = [0, 1, 2].map(|i| state.at.gradient(own.clone().map(|v| v[i])));
                (
                    value,
                    [0, 1].map(|axis| slopes.map(|row| dot(row, end.axes[axis]))),
                )
            });
            let (strain, stress) = strain_and_stress(reader, &state);
            let off = reader.material.map_or(0., |material| {
                let expected = material.stress(&strain);
                square(&[0, 1, 2].map(|i| minus(stress[i], expected[i])))
            });
            for (sum, circle) in sums.iter_mut().zip(touched.iter().map(|n| circles[*n])) {
                let [inner, outer] = circle;
                let shift = |far: f64| ((outer - far) / (outer - inner)).clamp(0., 1.);
                let (mut value, mut slope) = (0., [0.; 3]);
                for ((far, shape), own) in far.iter().zip(&state.at.shape).zip(&state.at.slopes) {
                    value += shift(*far) * shape;
                    slope = plus_times(slope, shift(*far), *own);
                }
                let pull = state.stress.map(|row| dot(row, slope));
                for (axis, moved) in moved.iter().enumerate() {
                    let flux = dot(*moved, pull) - energy * dot(slope, end.axes[axis]);
                    sum.flux[axis] += state.volume * flux;
                    let value = if near < end.core { 0. } else { value };
                    sum.inertia[axis] += state.volume * value * dot(state.inertia, *moved);
                    if let Some((speed, changes)) = &speed {
                        let energy = 0.5 * dot(*speed, *speed);
                        sum.kinetic[axis] -= state.volume * energy * dot(slope, end.axes[axis]);
                        sum.inertia[axis] -= state.volume * value * dot(*speed, changes[axis]);
                    }
                }
                if end.distance(state.place) < outer {
                    sum.volume += state.volume;
                }
                // Elsewhere the slope of the shift is zero but for rounding.
                if farthest > inner && near < outer {
                    sum.difference += state.volume * off;
                    sum.stress += state.volume * square(&state.stress);
                    sum.strain = sum.strain.max(square(&strain).sqrt());
                }
            }
        }
        (touched, sums)
    };
    let found: Vec<_> = (0..all.len()).into_par_iter().map(of).collect();
    let both = if end.symmetry.is_some() { 2. } else { 1. };
    let factor = both / end.thickness();
    let mut result = vec![Flux::default(); circles.len()];
    let mut sizes = vec![[0.; 2]; circles.len()];
    // Of the whole elements, and of the damaged ones.
    let mut volumes = vec![[0.; 2]; circles.len()];
    for (at, (touched, sums)) in found.into_iter().enumerate() {
        for (n, sum) in touched.into_iter().zip(sums) {
            let own = &mut result[n];
            own.is_plastic |= states[at].is_plastic && sum.stress > 0.;
            volumes[n][usize::from(parts[at] == Part::Damaged)] += sum.volume;
            if parts[at] == Part::Damaged {
                own.damaged += factor * sum.flux[0];
                own.left_out += factor * (sum.kinetic[0] + sum.inertia[0]);
                if reader.step.energy.is_none() {
                    own.j += factor * sum.flux[0];
                    own.across += factor * sum.flux[1];
                }
                continue;
            }
            own.j += factor * (sum.flux[0] + sum.kinetic[0] + sum.inertia[0]);
            own.across += factor * (sum.flux[1] + sum.kinetic[1] + sum.inertia[1]);
            own.inertia += factor * sum.inertia[0];
            own.kinetic += factor * sum.kinetic[0];
            // A band of damage opens like a crack, so its strain says nothing about the material around.
            own.strain = own.strain.max(sum.strain);
            sizes[n][0] += sum.difference;
            sizes[n][1] += sum.stress;
        }
    }
    for (own, [difference, stress]) in result.iter_mut().zip(sizes) {
        if stress > 0. {
            own.loss = (difference / stress).sqrt();
        }
    }
    for (own, [whole, damaged]) in result.iter_mut().zip(volumes) {
        if damaged > 0. {
            own.mass = damaged / (whole + damaged);
        }
    }
    result
}

/// The force left on nodes within the largest circle, as a part of the forces of the elements there. All elements
/// that have such a node must be in the body. A load that acts there is not in J: `load` of each flux gets what
/// it would change.
pub fn free_force(
    reader: &Reader,
    end: &End,
    circles: &[[f64; 2]],
    parts: &[Part],
    flux: &mut [Flux],
) -> f64 {
    let all = places(reader);
    let mean = mean_gradient(reader, end, &all, parts);
    let reach = circles.iter().map(|circle| circle[1]).fold(0., f64::max);
    // The elements were chosen by places with 32 bits, so nodes at the rim can lack some of theirs.
    let size = end.place.iter().fold(reach, |most, x| most.max(x.abs()));
    let reach = reach - 4. * f64::from(f32::EPSILON) * size - 1e-6 * reach;
    let of = |(group, element): &(usize, usize)| {
        let nodes = nodes_of(&reader.body.groups[*group], *element);
        let mut forces = vec![[[0.; 3]; 2]; nodes.len()];
        for state in reader.states(*group, *element) {
            for (node, both) in forces.iter_mut().enumerate() {
                let push = state.stress.map(|row| dot(row, state.at.slopes[node]));
                let own = match reader.step.motion {
                    Motion::Dynamic {
                        density,
                        acceleration,
                    } => acceleration[nodes[node] as usize].map(|a| density * a),
                    Motion::Static => [0.; 3],
                };
                for (force, inertia) in both.iter_mut().zip([state.inertia, own]) {
                    let push = plus_times(push, state.at.shape[node], inertia);
                    *force = plus_times(*force, state.volume, push);
                }
            }
        }
        let mut moved = ([0.; 3], 0.);
        for state in reader.states(*group, *element) {
            let own = [0, 1, 2].map(|i| dot(minus(state.gradient[i], mean[i]), end.axes[0]));
            moved = (
                plus_times(moved.0, state.volume, own),
                moved.1 + state.volume,
            );
        }
        (nodes.iter().copied().zip(forces).collect::<Vec<_>>(), moved)
    };
    let forces: Vec<_> = all.par_iter().map(of).collect();
    let mut at_nodes: HashMap<u32, [(Vector, f64); 2]> = HashMap::new();
    // The change of the displacement along the growth, from the whole elements at each node.
    let mut changes: HashMap<u32, (Vector, f64)> = HashMap::new();
    for ((forces, moved), part) in forces.iter().zip(parts) {
        for (node, _) in forces.iter().filter(|_| *part == Part::Whole) {
            let own = changes.entry(*node).or_default();
            *own = (plus_times(own.0, 1., moved.0), own.1 + moved.1);
        }
    }
    for (node, both) in forces.into_iter().flat_map(|(forces, _)| forces) {
        let place = reader.body.places[node as usize];
        if end.distance(place) >= reach {
            continue;
        }
        // A support can hold these nodes across the end of the part, or the plane of symmetry.
        let near = 1e-4 * end.thickness();
        let along = dot(place, end.axes[2]);
        let is_at_end = end.ends.iter().any(|end| (along - end).abs() <= near);
        let across = end.seen(place)[1];
        let is_held = end
            .symmetry
            .is_some_and(|plane| (across - plane).abs() <= near);
        for ((sum, size), mut force) in at_nodes.entry(node).or_default().iter_mut().zip(both) {
            for (is_held, axis) in [(is_at_end, end.axes[2]), (is_held, end.axes[1])] {
                if is_held {
                    force = plus_times(force, -dot(force, axis), axis);
                }
            }
            *sum = plus_times(*sum, 1., force);
            *size += length(force);
        }
    }
    // The solver has one of the two kinds of mass, and balances the forces with that one.
    let of = |mass: usize| {
        let sums = at_nodes.values().map(|both| both[mass]);
        let (left, all) = sums.fold((0., 0.), |(left, all), (sum, size)| {
            (left + dot(sum, sum), all + size * size)
        });
        if all > 0. {
            f64::sqrt(left / all)
        } else {
            0.
        }
    };
    let left = [of(0), of(1)];
    let mass = usize::from(left[1] < left[0]);
    let both = if end.symmetry.is_some() { 2. } else { 1. };
    for (own, [inner, outer]) in flux.iter_mut().zip(circles) {
        let load = at_nodes.iter().map(|(node, sums)| {
            let far = end.distance(reader.body.places[*node as usize]);
            let shift = ((outer - far) / (outer - inner)).clamp(0., 1.);
            let change = changes
                .get(node)
                .map_or([0.; 3], |(sum, size)| sum.map(|x| x / size));
            shift * dot(sums[mass].0, change)
        });
        own.load = both * load.sum::<f64>() / end.thickness();
    }
    left[mass]
}

/// Sums over elements on one side of a crack, each times the volume.
#[derive(Default, Clone, Copy)]
struct Side {
    moved: Vector,
    place: Vector,
    gradient: Matrix,
    volume: f64,
}

impl Side {
    fn add(&mut self, part: f64, other: &Self) {
        self.moved = plus_times(self.moved, part, other.moved);
        self.place = plus_times(self.place, part, other.place);
        for (sum, row) in self.gradient.iter_mut().zip(other.gradient) {
            *sum = plus_times(*sum, part, row);
        }
        self.volume += part * other.volume;
    }

    /// The displacement at a place, from that at the mean place.
    fn at(&self, place: Vector) -> Vector {
        let way = minus(place, self.mean_place());
        let moved = plus_times(self.moved, 1., self.gradient.map(|row| dot(row, way)));
        moved.map(|x| x / self.volume)
    }

    fn mean_place(&self) -> Vector {
        self.place.map(|x| x / self.volume)
    }
}

/// A whole element beside the crack.
struct Beside {
    is_above: bool,
    /// Its corners and its middle: how far behind the end, and how far from the crack on its own side.
    nodes: Vec<[f64; 2]>,
    middle: [f64; 2],
    sums: Side,
}

impl Beside {
    /// How far its corners reach along a direction.
    fn span(&self, way: [f64; 2]) -> [f64; 2] {
        let along = self.nodes.iter().map(|[x, y]| x * way[0] + y * way[1]);
        along.fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)])
    }

    /// Whether a place lies in it, or on its border. Then no line between two corners has it farther out than all of them.
    fn covers(&self, [x, y]: [f64; 2]) -> bool {
        let is_within = |way: [f64; 2]| {
            let [low, high] = self.span(way);
            let along = x * way[0] + y * way[1];
            let rounding = 1e-4 * (high - low);
            (low - rounding..=high + rounding).contains(&along)
        };
        let nodes = &self.nodes;
        let mut lines = (nodes.iter().enumerate())
            .flat_map(|(n, [a, b])| nodes[..n].iter().map(move |[c, d]| [b - d, c - a]));
        is_within([1., 0.]) && is_within([0., 1.]) && lines.all(is_within)
    }
}

/// How the two sides of the crack have moved apart behind its end, between two circles: along the growth, across the
/// crack and along the front. The displacement of each element is followed to the line of the crack with its own
/// gradient, so a turn of the body is no slide and no opening. The field is steep near the end, and damage can leave
/// other elements on one side than on the other. So the middle of an element counts only where an element of the other
/// side covers the same place: as far behind the end, and as far from the crack. `None` where there is none.
pub fn apart(
    reader: &Reader,
    end: &End,
    [inner, outer]: [f64; 2],
    parts: &[Part],
) -> Option<Vector> {
    let mut found: Vec<Beside> = Vec::new();
    let mut largest = [0_f64; 2];
    let all = places(reader).into_iter().zip(parts);
    for ((group, element), _) in all.filter(|(_, part)| **part == Part::Whole) {
        let nodes = nodes_of(&reader.body.groups[group], element);
        let seen = nodes
            .iter()
            .map(|node| end.seen(reader.body.places[*node as usize]));
        let share = 1. / nodes.len() as f64;
        let [x, y] = seen
            .clone()
            .fold([0.; 2], |[a, b], [x, y]| [a + share * x, b + share * y]);
        if y.abs() > -x || !(inner..outer).contains(&x.hypot(y)) {
            continue;
        }
        let mut sums = Side::default();
        let mut middle = [0.; 2];
        for state in reader.states(group, element) {
            let shares = nodes.iter().zip(&state.at.shape);
            let moved = shares.fold([0.; 3], |sum, (node, shape)| {
                plus_times(sum, *shape, reader.step.displacement[*node as usize])
            });
            let slope = state.gradient.map(|row| dot(row, end.axes[1]));
            let [along, across] = end.seen(state.place);
            let of_point = Side {
                moved: plus_times(moved, -across, slope),
                // On the line of the crack, where the displacement is taken.
                place: plus_times(minus(state.place, end.place), -across, end.axes[1]),
                gradient: state.gradient,
                volume: 1.,
            };
            sums.add(state.volume, &of_point);
            middle[0] -= state.volume * along;
            middle[1] += state.volume * across * y.signum();
        }
        let own = Beside {
            is_above: y > 0.,
            nodes: seen
                .map(|[along, across]| [-along, across * y.signum()])
                .collect(),
            middle: middle.map(|x| x / sums.volume),
            sums,
        };
        for (axis, largest) in largest.iter_mut().enumerate() {
            let [low, high] = own.span([[1., 0.], [0., 1.]][axis]);
            *largest = largest.max(high - low);
        }
        found.push(own);
    }
    // All elements that may cover a place, in squares as large as the largest one.
    let square = |place: [f64; 2]| [0, 1].map(|axis| (place[axis] / largest[axis]).floor() as i64);
    let mut near: HashMap<([i64; 2], bool), Vec<&Beside>> = HashMap::new();
    for own in &found {
        let [x, y] = [own.span([1., 0.]), own.span([0., 1.])];
        let [low, high] = [0, 1].map(|n| square([x[n], y[n]]));
        for n in low[0]..=high[0] {
            for m in low[1]..=high[1] {
                near.entry(([n, m], own.is_above)).or_default().push(own);
            }
        }
    }
    let moved_apart = |own: &Beside| {
        let there = near.get(&(square(own.middle), !own.is_above))?;
        let mut other = Side::default();
        for one in there.iter().filter(|one| one.covers(own.middle)) {
            other.add(1., &one.sums);
        }
        let place = own.sums.mean_place();
        let sign = if own.is_above { 1. } else { -1. };
        let way = minus(own.sums.at(place), other.at(place)).map(|x| sign * x);
        (other.volume > 0.).then_some((own.sums.volume, way))
    };
    let all: Vec<_> = found.par_iter().filter_map(moved_apart).collect();
    let volume: f64 = all.iter().map(|(volume, _)| volume).sum();
    let sum = (all.iter()).fold([0.; 3], |sum, (part, way)| plus_times(sum, *part, *way));
    (volume > 0.).then(|| end.axes.map(|axis| dot(sum, axis) / volume))
}

/// The stress along the front compared with that for plane strain.
#[derive(Debug, Clone, Copy)]
pub struct Constraint {
    /// 1 in plane strain and 0 in plane stress, as the mean over the whole elements.
    pub part: f64,
    /// By how much the stress is off from place to place, as a part of that in plane strain. It is never less than
    /// what `part` is off from 1, and what is above in one place and below in another does not cancel.
    pub off: f64,
}

/// `None` where the stress for plane strain would be too small to tell.
pub fn constraint(
    reader: &Reader,
    material: &Material,
    end: &End,
    parts: &[Part],
) -> Option<Constraint> {
    let of = |(place, part): (&(usize, usize), &Part)| {
        let mut sums = [0.; 4];
        for state in reader
            .states(place.0, place.1)
            .filter(|_| *part == Part::Whole)
        {
            let along = |axis: &Vector| dot(*axis, state.stress.map(|row| dot(row, *axis)));
            let plane = material.poisson * (along(&end.axes[0]) + along(&end.axes[1]));
            let front = along(&end.axes[2]);
            let own = [
                front * plane,
                plane * plane,
                square(&state.stress),
                (front - plane).powi(2),
            ];
            (sums.iter_mut().zip(own)).for_each(|(sum, x)| *sum += state.volume * x);
        }
        sums
    };
    let sums: Vec<[f64; 4]> = places(reader).par_iter().zip(parts).map(of).collect();
    let [along, plane, stress, off] = sums
        .iter()
        .fold([0.; 4], |sum, own| [0, 1, 2, 3].map(|n| sum[n] + own[n]));
    (plane > 1e-3 * stress).then(|| Constraint {
        part: along / plane,
        off: (off / plane).sqrt(),
    })
}
