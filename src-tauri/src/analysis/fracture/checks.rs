//! Signs in the fields that J or K do not hold, and the texts about them.

use rayon::prelude::*;
use std::collections::BTreeMap;

use super::front::{nodes_of, Front};
use super::integral::{limit_of_energy, strain_and_stress, Reader, State};
use super::tip::{Material, Matrix};
use super::{Crack, Doubt, Fracture, Motion, Step, Stress};
use crate::analysis::body::{dot, length, plus_times, Vector};

/// Below this the displacement gradient of a run with large deformation is small enough for K.
const SMALL_GRADIENT: f64 = 0.01;
/// A larger force on a free node, as a part of the forces of the elements around it, is named.
const MOST_FREE_FORCE: f64 = 0.01;
/// The same for the difference between the stress and that of the displacement. Elements that
/// change the volume strain, against locking, have some.
const MOST_MISMATCH: f64 = 0.05;
/// The same for J between the rings.
const MOST_DIFFERENCE: f64 = 0.05;
/// The same for J against J from K. In solver runs with known solutions, J was too low by one to twenty times this
/// difference, so it is no measure of the error of the mesh.
const MOST_GAP: f64 = 0.01;
/// The largest value along the front may be above the mean by this part of itself.
const MOST_CHANGE: f64 = 0.1;
/// A crack face that is this far out of the crack plane, as a part of the distance to the front, is
/// not a straight crack any more.
const MOST_BEND: f64 = 0.05;
/// The largest turn of a curved front from one of its elements to the next, in radians: 10 degrees.
/// KI of a round crack was 2 % too high at 15 degrees and within 1 % at 7.5 degrees.
const MOST_TURN: f64 = 0.175;
/// A front that turns by more than this in all, in radians, is not that of a crack through a sheet. Along
/// a round one the body is stretched or pressed, and the stress from that hides the plane strain near the
/// front unless the elements are very small.
const ROUND: f64 = 1.;

pub struct Checks {
    pub free_force: f64,
    pub stress_mismatch: Option<f64>,
    pub constraint: Option<f64>,
    /// Why there are no stress intensity factors.
    pub no_k: Option<String>,
    plastic: Option<Plastic>,
    /// The largest strain, where the energy depends on the law of a large deformation.
    strain: Option<f64>,
}

/// Where the rings have plastic strain.
struct Plastic {
    in_last_ring: bool,
}

/// What an element adds to the checks.
#[derive(Default)]
struct Part {
    /// With the mass spread over the elements, and with that of each node at the node.
    forces: Vec<(u32, [Vector; 2])>,
    /// Squares of the difference between two stresses, and of the stress.
    difference: f64,
    stress: f64,
    /// The stress along the front times that for plane strain, and the square of the second.
    along: f64,
    plane: f64,
    gradient: f64,
    strain: f64,
    is_plastic: bool,
    is_number: bool,
}

impl Checks {
    pub fn of(reader: &Reader, front: &Front) -> Result<Self, String> {
        let parts: Vec<Part> = front
            .members
            .par_iter()
            .map(|m| part(reader, front, m))
            .collect();
        let rings = front.reach.len();
        for (member, part) in front.members.iter().zip(&parts) {
            if !part.is_number {
                let number = reader.body.groups[member.group].numbers[member.element];
                return Err(format!(
                    "Element {number} near the crack front has a value that is not a number."
                ));
            }
        }

        let mut at_nodes: BTreeMap<u32, [(Vector, f64); 2]> = BTreeMap::new();
        for (node, forces) in parts.iter().flat_map(|part| &part.forces) {
            for ((sum, size), force) in at_nodes.entry(*node).or_default().iter_mut().zip(forces) {
                *sum = plus_times(*sum, 1., *force);
                *size += length(*force);
            }
        }

        // The elements at the front follow the field too badly for this.
        let outer = || {
            let all = front.members.iter().zip(&parts);
            all.filter(|(member, _)| member.layer > 1 || rings == 1)
                .map(|(_, part)| part)
        };
        let sum = |of: fn(&Part) -> f64| outer().map(of).sum::<f64>();
        let ratio = |a: f64, b: f64| if b > 0. { a / b } else { 0. };
        // The solver has one of the two kinds of mass, and balances the forces with that one.
        let free_force = [0, 1].map(|mass| {
            let all = at_nodes.values().map(|both| both[mass]);
            let left: f64 = all.clone().map(|(sum, _)| dot(sum, sum)).sum();
            ratio(left, all.map(|(_, size)| size * size).sum()).sqrt()
        });
        let gradient = outer().fold(0_f64, |most, part| most.max(part.gradient));
        let is_small = matches!(reader.step.stress, Stress::Small(_)) || gradient < SMALL_GRADIENT;
        let is_plastic = parts.iter().any(|part| part.is_plastic);
        let plastic = is_plastic.then(|| Plastic {
            in_last_ring: (front.members.iter().zip(&parts))
                .any(|(member, part)| member.layer == rings && part.is_plastic),
        });
        if is_plastic && reader.step.energy.is_none() {
            return Err(
                "The material around the crack front flows. J then needs the work of the stress at \
                 the integration points: the elastic energy is too small."
                    .into(),
            );
        }

        let no_k = if reader.material.is_none() {
            Some("no elastic constants are given".into())
        } else if is_plastic {
            Some("the material around the front flows".into())
        } else if !is_small {
            Some(format!(
                "the strain or rotation near the front is large ({gradient:.2})"
            ))
        } else if front.bend > MOST_BEND {
            Some("the crack is not plane within the rings".into())
        } else {
            None
        };
        Ok(Self {
            free_force: free_force[0].min(free_force[1]),
            stress_mismatch: (reader.material.is_some()
                && (is_small || reader.step.energy.is_none()))
            .then(|| ratio(sum(|part| part.difference), sum(|part| part.stress)).sqrt()),
            constraint: is_small.then(|| constraint(front, &parts)).flatten(),
            no_k,
            plastic,
            strain: (!matches!(reader.step.stress, Stress::Small(_))
                && reader.step.energy.is_none())
            .then(|| outer().fold(0_f64, |most, part| most.max(part.strain))),
        })
    }

    pub fn write_down(
        self,
        result: &mut Fracture,
        front: &Front,
        step: &Step,
        crack: &Crack,
        material: Option<&Material>,
    ) {
        let percent = |part: f64| format!("{:.1} %", 100. * part);
        let rings = result.average.len();
        let mut doubts = Vec::new();
        let mut doubt = |size: f64, text: String| doubts.push(Doubt { text, size });
        let mut notes = Vec::new();

        if self.free_force > MOST_FREE_FORCE {
            let inertia = match step.motion {
                Motion::Dynamic { .. } => "",
                Motion::Static => " inertia,",
            };
            doubt(self.free_force, format!(
                "The forces on free nodes in the rings do not add up to zero: {} is left. A load on \
                 the crack faces, contact,{inertia} hourglass forces, or another order of the \
                 integration points can be the reason. J does not contain them.",
                percent(self.free_force)
            ));
        }
        if let Some(mismatch) = self.stress_mismatch.filter(|part| *part > MOST_MISMATCH) {
            doubt(mismatch, format!(
                "The stress differs by {} from what the displacement gives with E and Poisson's \
                 ratio. Wrong constants, another material in the rings, thermal or initial strain, \
                 plastic flow, damage, or strain that is too large for these constants can be the reason. J \
                 and K do not hold with any of them.",
                percent(mismatch)
            ));
        }
        match self.strain {
            Some(strain) if strain > super::super::body::SMALL_STRAIN => {
                doubt(strain, limit_of_energy(strain))
            }
            Some(strain) => notes.push(limit_of_energy(strain)),
            None => {}
        }
        if let Some(plastic) = &self.plastic {
            doubt(
                0.,
                "The material around the front flows. J holds only while the load has grown in \
                 proportion everywhere: not after unloading, and not for a crack that has grown."
                    .into(),
            );
            if plastic.in_last_ring {
                doubt(
                    0.,
                    "The plastic zone reaches the last ring. Take more rings, until J does not \
                     change any more."
                        .into(),
                );
            }
        }
        if rings <= super::LEFT_OUT {
            doubt(
                0.,
                format!(
                    "There is no ring beyond the first {}. The elements at the front make these \
                 unreliable.",
                    super::LEFT_OUT
                ),
            );
        }
        if let Some(part) = result
            .ring_dependence
            .filter(|part| *part > MOST_DIFFERENCE)
        {
            doubt(
                part,
                format!("J changes by {} from ring to ring.", percent(part)),
            );
        }
        let j = result.value.j;
        if let Some(from_k) = result.value.j_from_k {
            let part = (from_k - j).abs() / j.abs().max(from_k.abs());
            if part > MOST_GAP {
                doubt(part, format!(
                    "J from K differs by {} from J. Elements that are too large are the usual reason, and \
                     then J is wrong by about as much as this or by several times as much. Take smaller \
                     elements. Wrong constants, or plane stress taken for plane strain, can be the reason \
                     too.",
                    percent(part)
                ));
            }
        }
        if let (Some(constraint), Some(material)) = (self.constraint, material) {
            let (is, other) = match material.is_plane_stress {
                true => ("plane stress", "plane strain"),
                false => ("plane strain", "plane stress"),
            };
            let is_hidden = front.all_turns > ROUND && !material.is_plane_stress;
            if (constraint < 0.5) != material.is_plane_stress && !is_hidden {
                doubt(
                    0.,
                    format!(
                    "The stress along the front fits {other} better than {is}, which was chosen."
                ),
                );
            }
        }
        if front.turn > MOST_TURN && result.value.k.is_some() {
            doubt(front.turn, format!(
                "The front turns by up to {:.0} degrees from one element to the next. The stress \
                 intensity factors take it as straight between two nodes, and need smaller elements \
                 along the front.",
                front.turn.to_degrees()
            ));
        }
        // The mean hides these.
        let peak = |mean: f64, largest: f64, size: f64| (largest.abs() - mean.abs()) / size;
        let place = |largest: &super::Largest| {
            let node = result.nodes[largest.at].node;
            format!("{:.4e} at node {node}", largest.value)
        };
        let (mut peaks, mut worst) = (Vec::new(), 0_f64);
        let part = peak(j, result.largest_j.value, result.largest_j.value.abs());
        if part > MOST_CHANGE {
            worst = part;
            peaks.push(format!(
                "J is {}, with a mean of {j:.4e}",
                place(&result.largest_j)
            ));
        }
        if let (Some(k), Some(largest)) = (result.value.k, &result.largest_k) {
            let size = largest
                .iter()
                .fold(0_f64, |most, k| most.max(k.value.abs()));
            for ((mean, largest), name) in k.iter().zip(largest).zip(["KI", "KII", "KIII"]) {
                let part = peak(*mean, largest.value, size);
                if part > MOST_CHANGE {
                    worst = worst.max(part);
                    peaks.push(format!(
                        "{name} is {}, with a mean of {mean:.4e}",
                        place(largest)
                    ));
                }
            }
        }
        if !peaks.is_empty() {
            doubt(worst, format!(
                "The mean along the front does not stand for all of it: {}. Read the values along the front.",
                peaks.join("; ")
            ));
        }
        // Rounding must not look like contact.
        let gaps = front.pairs.iter().map(|pair| {
            let [above, below] = [pair.above, pair.below].map(|n| step.displacement[n as usize]);
            let station = &front.stations[pair.near.segment];
            let from = match crack.is_half {
                true => step.displacement[station.node as usize],
                false => below,
            };
            dot(station.axes[1], plus_times(above, -1., from))
        });
        let (low, high) = gaps.fold((0_f64, 0_f64), |(low, high), gap| {
            (low.min(gap), high.max(gap.abs()))
        });
        if low < -0.01 * high {
            doubt(0.,
                "The crack faces overlap. Where they press on each other, KI has no meaning, and J \
                 does not contain the contact."
                    .into(),
            );
        }

        if let Some(reason) = &front.stopped {
            notes.push(format!("{reason} So there are only {rings} rings."));
        }
        if rings > super::LEFT_OUT {
            notes.push(format!(
                "The result is the mean of rings {} to {rings}. The first {} are left out, because \
                 the elements at the front cannot follow the field there.",
                super::LEFT_OUT + 1,
                super::LEFT_OUT
            ));
        }
        match (&self.no_k, material) {
            (Some(reason), _) => {
                notes.push(format!("There are no stress intensity factors: {reason}."))
            }
            (None, Some(material)) => {
                notes.push(match material.is_plane_stress {
                    true => "J and K are related as in plane stress.".into(),
                    false => {
                        "J and K are related as in plane strain. Where the front leaves the body \
                              this is not exact."
                            .into()
                    }
                });
                if result
                    .nodes
                    .iter()
                    .all(|node| node.k_from_opening.is_none())
                {
                    notes.push(
                        "There is no K from the opening of the crack: the nodes of its two faces do \
                         not lie on each other, or too few are in the rings."
                            .into(),
                    );
                }
            }
            (None, None) => {}
        }
        if crack.is_half {
            notes.push(
                "J is twice that of the half model. There is only KI: the other half cancels the \
                 other modes."
                    .into(),
            );
        }
        if matches!(step.motion, Motion::Dynamic { .. }) {
            notes.push("Inertia is included, for a crack that does not grow.".into());
        }
        if step.energy.is_none() {
            notes.push("The energy is that of an elastic material with this stress.".into());
            if step.plastic_strain.is_none() {
                notes.push("The run does not say whether the material flows.".into());
            }
        }
        let is_linear = |member: &super::front::Member| member.corners.len() == 4;
        if result.value.k.is_some() && front.members.iter().any(is_linear) {
            notes.push(
                "In tetrahedra, values at single nodes of the front are uneven, and with 4 nodes one mode \
                 can show up in another by about 1 %. Where the load is even along the front, the mean is better."
                    .into(),
            );
        }
        notes.push(
            "Rings that agree do not show the error of the mesh. Compare with a second, finer mesh.".into(),
        );
        notes.push(
            "Thermal and initial strain, body forces, loads on the crack faces, damage, and a border \
             between two materials in the rings are not taken into account."
                .into(),
        );
        result.doubts = doubts;
        result.notes = notes;
    }
}

/// The stress along the front compared with that for plane strain. Only close to the front, where the
/// field of the crack rules.
fn constraint(front: &Front, parts: &[Part]) -> Option<f64> {
    let close = front.members.iter().zip(parts);
    let close = close.filter(|(member, _)| member.layer <= 2);
    let [along, plane, stress] = close.fold([0.; 3], |sum, (_, part)| {
        plus_times(sum, 1., [part.along, part.plane, part.stress])
    });
    // Tearing, or a material that does not get thinner, does not tell the two apart.
    (plane > 1e-3 * stress).then(|| along / plane)
}

/// The stress that belongs to a gradient of the displacement, in the measure of [`Reader`]. For large
/// deformation Hooke's law ties the second Piola stress to the strain of Green and Lagrange. A rotation
/// changes neither, and for strain of some percent it is good enough.
fn expected_stress(material: &Material, step: &Step, gradient: &Matrix) -> Matrix {
    if let Stress::Small(_) = step.stress {
        return material.stress(gradient);
    }
    let column = |j: usize| gradient.map(|row| row[j]);
    // The symmetric part of this is the strain.
    let strain =
        [0, 1, 2].map(|i| [0, 1, 2].map(|j| gradient[i][j] + 0.5 * dot(column(i), column(j))));
    let second = material.stress(&strain);
    // It is symmetric, so its rows are its columns.
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| second[i][j] + dot(gradient[i], second[j])))
}

fn part(reader: &Reader, front: &Front, member: &super::front::Member) -> Part {
    let group = &reader.body.groups[member.group];
    let nodes = nodes_of(group, member.element);
    let axes = &front.stations[member.corners[0].segment].axes;
    let mut part = Part {
        is_number: true,
        ..Part::default()
    };
    // All elements around these nodes are in the rings.
    let inside = |corner: &usize| member.corners[*corner].layer < front.reach.len();
    let inside = (0..group.element.corners).filter(inside);
    let mut forces: Vec<(usize, [Vector; 2])> =
        inside.map(|corner| (corner, [[0.; 3]; 2])).collect();
    for state in reader.states(member.group, member.element) {
        let State {
            at,
            stress,
            gradient,
            volume,
            ..
        } = &state;
        for (corner, both) in &mut forces {
            let push = stress.map(|row| dot(row, at.slopes[*corner]));
            let own = match reader.step.motion {
                Motion::Dynamic {
                    density,
                    acceleration,
                } => acceleration[nodes[*corner] as usize].map(|a| density * a),
                Motion::Static => [0.; 3],
            };
            for (force, inertia) in both.iter_mut().zip([state.inertia, own]) {
                let push = plus_times(push, at.shape[*corner], inertia);
                *force = plus_times(*force, *volume, push);
            }
        }
        let square = |matrix: [Vector; 3]| matrix.iter().flatten().map(|x| x * x).sum::<f64>();
        if let Some(material) = reader.material {
            let expected = expected_stress(material, reader.step, gradient);
            let difference = [0, 1, 2].map(|i| plus_times(stress[i], -1., expected[i]));
            part.difference += volume * square(difference);
            part.stress += volume * square(*stress);
            let along = |axis: &Vector| dot(*axis, stress.map(|row| dot(row, *axis)));
            let plane = material.poisson * (along(&axes[0]) + along(&axes[1]));
            part.along += volume * along(&axes[2]) * plane;
            part.plane += volume * plane * plane;
        }
        part.gradient = part.gradient.max(square(*gradient).sqrt());
        let (strain, _) = strain_and_stress(reader.step, gradient, stress);
        part.strain = part.strain.max(square(strain).sqrt());
        let flow = reader
            .step
            .plastic_strain
            .map_or(0., |all| all[state.number]);
        part.is_plastic |= flow > 0.;
        part.is_number &= (square(*stress) + square(*gradient) + state.energy + flow).is_finite()
            && state.inertia.iter().all(|x| x.is_finite());
    }
    let forces = forces.into_iter().map(|(corner, both)| {
        // A support can hold these nodes along the normal of their plane.
        let free_of =
            |force: Vector, normal: Vector| plus_times(force, -dot(force, normal), normal);
        let near = &member.corners[corner];
        let is_held = front.held.contains(&nodes[corner]);
        let both = both.map(|force| {
            let force = free_of(force, near.outer);
            match is_held {
                true => free_of(force, front.stations[near.segment].axes[1]),
                false => force,
            }
        });
        (nodes[corner], both)
    });
    part.forces = forces.collect();
    part
}
