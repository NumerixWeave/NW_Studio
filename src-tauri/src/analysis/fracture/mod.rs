//! J integral and stress intensity factors along the front of a crack in the mesh.
//!
//! `front` puts the nodes of the front in order and finds the rings of elements around it, `tip` has the
//! known fields around a crack tip, `integral` has the integrals over the rings, and `checks` looks for
//! signs that the numbers do not hold. `resistance` goes on from J to JIc.

mod checks;
pub mod far;
mod front;
mod integral;
pub mod resistance;
#[cfg(test)]
pub(super) mod tests;
mod tip;

use rayon::prelude::*;
use std::ops::Range;

use self::checks::Checks;
pub use self::front::{end_of_face, Seen};
use self::front::{place_on_front, Front};
use self::integral::Sums;
pub use self::integral::{limit_of_energy, Reader};
pub use self::tip::Material;
use super::body::{cross, dot, length, minus, plus_times, Body, Symmetric, Vector};
use crate::elements::Element;

/// Rings closer to the front are left out of the result: the elements at the front cannot follow
/// the steep field there.
const LEFT_OUT: usize = 2;
/// More than any part of a mesh around a front has.
pub const MOST_RINGS: usize = 100;

/// A sharp crack that the mesh has: its two faces belong to different elements.
#[derive(Debug, Clone)]
pub struct Crack {
    /// All nodes of one front, in any order. Nodes in the middle of edges may be missing.
    pub front: Vec<u32>,
    /// Of the crack plane. KI does not depend on its sign. KII is positive when the side to which it
    /// points slides in the direction of growth. KIII is positive when that side moves along the
    /// growth times the normal. In a half model it is turned into the body, so that opening is positive.
    pub normal: Vector,
    /// For each node of the front. The mesh shows the growth, so this is needed only for a half model
    /// without load. Otherwise it is compared with what the mesh shows.
    pub growth: Option<Vec<Vector>>,
    /// The body is one half, and the crack lies in its plane of symmetry.
    pub is_half: bool,
}

/// One value for each integration point, group by group, element by element, point by point.
#[derive(Debug, Clone, Copy)]
pub enum Stress<'a> {
    /// For small strain and small rotation.
    Small(&'a [Symmetric]),
    /// For each deformed area, in a run with large deformation.
    Cauchy(&'a [Symmetric]),
    /// First Piola-Kirchhoff. Rows: the component of the force. Columns: the undeformed face.
    Piola(&'a [[Vector; 3]]),
}

#[derive(Debug, Clone, Copy)]
pub enum Motion<'a> {
    Static,
    Dynamic {
        /// For each undeformed volume.
        density: f64,
        /// At the nodes.
        acceleration: &'a [Vector],
    },
}

/// The fields of one step.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// At the nodes.
    pub displacement: &'a [Vector],
    pub stress: Stress<'a>,
    /// Work of the stress for each undeformed volume, at the integration points. Without it the
    /// energy is that of an elastic body with this stress.
    pub energy: Option<&'a [f64]>,
    /// Equivalent plastic strain at the integration points, where the run has it.
    pub plastic_strain: Option<&'a [f64]>,
    pub motion: Motion<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Values {
    /// Energy for each new crack area. For a half model that of the whole body.
    pub j: f64,
    /// KI, KII, KIII. Only for elastic material and small strain.
    pub k: Option<[f64; 3]>,
    /// J that belongs to `k`.
    pub j_from_k: Option<f64>,
    /// The stress in the direction of growth that does not depend on the distance to the front.
    pub t_stress: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct FrontNode {
    pub node: u32,
    pub place: Vector,
    /// Along the front from the first node.
    pub along: f64,
    /// Growth, normal of the crack plane, and along the front.
    pub axes: [Vector; 3],
    /// The front leaves the body here. The relation between J and K is then not exact.
    pub is_end: bool,
    /// For each ring. Single nodes can be uneven by some percent, the same in all rings.
    pub rings: Vec<Values>,
    /// Mean of the trusted rings, smoothed with the two neighbours.
    pub value: Values,
    /// KI, KII, KIII from the opening of the crack behind the front.
    pub k_from_opening: Option<[f64; 3]>,
}

/// The value of a front node with the largest size, with its sign.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Largest {
    pub value: f64,
    /// Its place in the nodes of the result.
    pub at: usize,
}

/// A sign that the numbers do not hold.
#[derive(Debug, Clone, PartialEq)]
pub struct Doubt {
    pub text: String,
    /// The number in the text, to find the worst of several steps. Zero for a text without one.
    pub size: f64,
}

#[derive(Debug, Clone)]
pub struct Fracture {
    /// In the order of the front.
    pub nodes: Vec<FrontNode>,
    pub is_closed: bool,
    /// Mean along the front, for each ring.
    pub average: Vec<Values>,
    /// How far each ring reaches from the front.
    pub reach: Vec<f64>,
    /// The rings that count, from 0.
    pub trusted: Range<usize>,
    /// Mean along the front and over the trusted rings. A mode that changes its sign along the front
    /// cancels here, so this must be read together with the largest values.
    pub value: Values,
    pub largest_j: Largest,
    /// For KI, KII and KIII.
    pub largest_k: Option<[Largest; 3]>,
    /// Largest minus smallest J of the trusted rings, as a part of their mean. This is not the error:
    /// rings can agree on a wrong number. `None` for a single ring.
    pub ring_dependence: Option<f64>,
    /// The force left on free nodes inside the rings, as a part of the forces that the elements put
    /// on them.
    pub free_force: f64,
    /// Difference between the stress and what the displacement gives with the constants, as a
    /// part of the stress. `None` without constants, and for large deformation where the run gives the
    /// work of the stress.
    pub stress_mismatch: Option<f64>,
    /// 1 for plane strain, 0 for plane stress.
    pub constraint: Option<f64>,
    /// Signs that the numbers do not hold. An empty list does not prove them: the notes name what cannot be
    /// seen here.
    pub doubts: Vec<Doubt>,
    /// What the numbers stand on.
    pub notes: Vec<String>,
}

/// For each node of an element after the corners: the corners at the ends of its edge.
pub fn ends_of_edges(element: &Element) -> Vec<[usize; 2]> {
    let corners = &element.nodes[..element.corners];
    let middles = element.nodes[element.corners..].iter().map(|middle| {
        let mut pairs = (0..corners.len()).flat_map(|b| (0..b).map(move |a| [a, b]));
        let is_between = |[a, b]: &[usize; 2]| {
            (0..3).all(|axis| corners[*a][axis] + corners[*b][axis] == 2. * middle[axis])
        };
        pairs.find(is_between).expect("an edge has two ends")
    });
    middles.collect()
}

fn matrix([xx, yy, zz, xy, xz, yz]: Symmetric) -> [Vector; 3] {
    [[xx, xy, xz], [xy, yy, yz], [xz, yz, zz]]
}

/// The mean, for values that stand for different lengths of the front.
fn mean(all: impl Iterator<Item = (f64, Values)> + Clone) -> Values {
    let total: f64 = all.clone().map(|(weight, _)| weight).sum();
    let of = |get: &dyn Fn(&Values) -> Option<f64>| -> Option<f64> {
        let parts = all
            .clone()
            .map(|(weight, values)| Some(weight * get(&values)?));
        Some(parts.sum::<Option<f64>>()? / total)
    };
    let k = [0, 1, 2].map(|mode| of(&|values| values.k.map(|k| k[mode])));
    Values {
        j: of(&|values| Some(values.j)).unwrap_or(f64::NAN),
        k: k[0].zip(k[1]).zip(k[2]).map(|((a, b), c)| [a, b, c]),
        j_from_k: of(&|values| values.j_from_k),
        t_stress: of(&|values| values.t_stress),
    }
}

fn largest(nodes: &[FrontNode], of: impl Fn(&Values) -> Option<f64>) -> Option<Largest> {
    let all = nodes.iter().enumerate();
    let all = all.map(|(at, node)| of(&node.value).map(|value| Largest { value, at }));
    let all: Option<Vec<Largest>> = all.collect();
    all?.into_iter()
        .max_by(|a, b| a.value.abs().total_cmp(&b.value.abs()))
}

/// J, KI, KII, KIII and the T-stress along the front of a crack, for one step.
///
/// `rings` is the number of rings of elements around the front to look at. There are fewer in the result
/// when they do not fit into the body. The material must be that of all elements in the rings.
pub fn fracture(
    body: &Body,
    step: &Step,
    crack: &Crack,
    material: Option<&Material>,
    rings: usize,
) -> Result<Fracture, String> {
    check_input(body, step, material)?;
    if !(1..=MOST_RINGS).contains(&rings) {
        return Err(format!(
            "The number of rings must be from 1 to {MOST_RINGS}."
        ));
    }
    let front = Front::find(body, crack, rings, step.displacement)?;
    let reader = Reader::new(body, step, material);
    let checks = Checks::of(&reader, &front)?;
    let elastic = material.filter(|_| checks.no_k.is_none());

    let count = front.stations.len();
    let mut reached = vec![Vec::new(); count];
    for (at, member) in front.members.iter().enumerate() {
        for near in &member.corners {
            for station in [near.segment, (near.segment + 1) % count] {
                let members: &mut Vec<usize> = &mut reached[station];
                if near.share(station, count) > 0. && members.last() != Some(&at) {
                    members.push(at);
                }
            }
        }
    }
    let by_station: Vec<Vec<Values>> = (0..count)
        .into_par_iter()
        .map(|at| {
            let members = reached[at].iter().map(|member| &front.members[*member]);
            let rings = front.reach.len();
            let sums = integral::rings(&reader, &front.stations, at, members, rings, elastic);
            let strain = strain_along(&front, step, at);
            let values = |sums| values(sums, elastic, strain, crack.is_half);
            sums.into_iter().map(values).collect()
        })
        .collect();

    let ring_count = front.reach.len();
    let trusted = LEFT_OUT.min(ring_count - 1)..ring_count;
    let area = |at: usize| front.stations[at].area;
    let average: Vec<Values> = (0..ring_count)
        .map(|ring| mean((0..count).map(|at| (area(at), by_station[at][ring]))))
        .collect();
    let over_rings = |rings: &[Values]| mean(rings[trusted.clone()].iter().map(|v| (1., *v)));
    let own: Vec<Values> = by_station.iter().map(|rings| over_rings(rings)).collect();
    let nodes = by_station.into_iter().enumerate().map(|(at, rings)| {
        let before = match at {
            0 => front.is_closed.then_some(count - 1),
            _ => Some(at - 1),
        };
        let after = Some(at + 1).filter(|after| *after < count);
        let after = after.or(front.is_closed.then_some(0));
        let beside = [before, after].into_iter().flatten();
        let parts = beside.map(|other| (0.5 * area(other), own[other]));
        let station = &front.stations[at];
        FrontNode {
            node: station.node,
            place: station.place,
            along: station.along,
            axes: station.axes,
            is_end: station.is_end,
            rings,
            value: mean(parts.chain([(area(at), own[at])])),
            k_from_opening: elastic
                .and_then(|material| k_from_opening(&front, step, at, material, crack.is_half)),
        }
    });
    let nodes: Vec<FrontNode> = nodes.collect();
    let of_mode = |mode: usize| largest(&nodes, |values| values.k.map(|k| k[mode]));
    let largest_k = of_mode(0).zip(of_mode(1)).zip(of_mode(2));
    let mut result = Fracture {
        largest_j: largest(&nodes, |values| Some(values.j)).expect("a front has nodes"),
        largest_k: largest_k.map(|((one, two), three)| [one, two, three]),
        nodes,
        is_closed: front.is_closed,
        value: over_rings(&average),
        ring_dependence: ring_dependence(&average[trusted.clone()]),
        average,
        reach: front.reach.clone(),
        trusted,
        free_force: checks.free_force,
        stress_mismatch: checks.stress_mismatch,
        constraint: checks.constraint,
        doubts: Vec::new(),
        notes: Vec::new(),
    };
    checks.write_down(&mut result, &front, step, crack, material);
    Ok(result)
}

fn check_input(body: &Body, step: &Step, material: Option<&Material>) -> Result<(), String> {
    let groups = body.groups.iter();
    let points: usize = groups
        .map(|group| group.numbers.len() * group.rule.points.len())
        .sum();
    let stress = match step.stress {
        Stress::Small(stress) | Stress::Cauchy(stress) => stress.len(),
        Stress::Piola(stress) => stress.len(),
    };
    let at_points = [step.energy, step.plastic_strain];
    let mut lengths = at_points.iter().flatten().map(|field| field.len());
    if stress != points || lengths.any(|length| length != points) {
        return Err("The fields do not have one value for each integration point.".into());
    }
    let nodes = body.places.len();
    let moves = match step.motion {
        Motion::Dynamic { acceleration, .. } => acceleration.len(),
        Motion::Static => nodes,
    };
    if step.displacement.len() != nodes || moves != nodes {
        return Err("The fields do not have one value for each node.".into());
    }
    if let Motion::Dynamic { density, .. } = step.motion {
        if !(density > 0. && density.is_finite()) {
            return Err(format!(
                "The density must be more than zero, not {density}."
            ));
        }
    }
    match material {
        Some(Material { young, poisson, .. })
            if !(*young > 0. && young.is_finite() && (0. ..0.5).contains(poisson)) =>
        {
            Err(format!(
                "Young's modulus must be more than zero and Poisson's ratio from 0 to below 0.5, \
                 not {young} and {poisson}."
            ))
        }
        None if step.energy.is_none() => Err(
            "J needs the energy of the material: E and Poisson's ratio of an elastic material, or \
             the work of the stress at the integration points."
                .into(),
        ),
        _ => Ok(()),
    }
}

fn ring_dependence(rings: &[Values]) -> Option<f64> {
    let j = rings.iter().map(|values| values.j);
    let (low, high) = j
        .clone()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), j| {
            (low.min(j), high.max(j))
        });
    let mean = j.sum::<f64>() / rings.len() as f64;
    (rings.len() > 1 && mean != 0.).then(|| (high - low) / mean.abs())
}

/// The strain of the front itself.
fn strain_along(front: &Front, step: &Step, at: usize) -> f64 {
    let count = front.stations.len();
    let (before, after) = match front.is_closed {
        true => ((at + count - 1) % count, (at + 1) % count),
        false => (at.saturating_sub(1), (at + 1).min(count - 1)),
    };
    let [a, b] = [before, after].map(|at| &front.stations[at]);
    let moved = |node: u32| step.displacement[node as usize];
    let way = minus(b.place, a.place);
    dot(minus(moved(b.node), moved(a.node)), way) / dot(way, way)
}

fn values(sums: Sums, material: Option<&Material>, strain: f64, is_half: bool) -> Values {
    let both = if is_half { 2. } else { 1. };
    let [j, one, two, three, force] = sums.map(|sum| both * sum);
    let k = material.map(|material| {
        let (plane, shear) = (0.5 * material.plane(), material.shear());
        // The other half cancels modes II and III.
        match is_half {
            true => [plane * one, 0., 0.],
            false => [plane * one, plane * two, shear * three],
        }
    });
    Values {
        j,
        k,
        j_from_k: material.zip(k).map(|(material, k)| material.j_of(k)),
        t_stress: material.map(|material| {
            let across = match material.is_plane_stress {
                true => 0.,
                false => material.poisson * strain,
            };
            material.plane() * (force + across)
        }),
    }
}

/// The stress intensity factors from the jump of the displacement at the nodes of the crack faces. Each
/// node at a distance `r` gives a value, and `K + a r + b / r` is fitted to them. The first of the added
/// terms is the next one of the exact field. The second is that of the elements at the front, which
/// are too stiff: the crack opens as if it were a little shorter.
fn k_from_opening(
    front: &Front,
    step: &Step,
    at: usize,
    material: &Material,
    is_half: bool,
) -> Option<[f64; 3]> {
    let station = &front.stations[at];
    let moved = |node: u32| step.displacement[node as usize];
    let near = front.pairs.iter().filter(|pair| pair.near.layer > 1);
    let samples = near.filter_map(|pair| {
        let weight = pair.near.share(at, front.stations.len());
        let place = place_on_front(&front.stations, &pair.near);
        let distance = length(minus(pair.place, place));
        let mut jump = station
            .axes
            .map(|axis| dot(axis, minus(moved(pair.above), moved(pair.below))));
        if is_half {
            let lift = minus(moved(pair.above), moved(station.node));
            jump = [0., 2. * dot(station.axes[1], lift), 0.];
        }
        (weight > 0.).then(|| {
            (
                weight,
                distance,
                tip::from_opening(material, jump, distance),
            )
        })
    });
    let samples: Vec<_> = samples.collect();
    let size = samples.iter().map(|(_, r, _)| r).sum::<f64>() / samples.len() as f64;
    let (mut matrix, mut sums) = ([[0.; 3]; 3], [[0.; 3]; 3]);
    for (weight, r, k) in &samples {
        let terms = [1., r / size, size / r];
        for i in 0..3 {
            matrix[i] = plus_times(matrix[i], weight * terms[i], terms);
            // By mode, then by term.
            sums[i] = plus_times(sums[i], weight * k[i], terms);
        }
    }
    let first = cross(matrix[1], matrix[2]);
    let determinant = dot(matrix[0], first);
    // At least three different distances.
    let is_enough = determinant > 1e-6 * matrix[0][0] * matrix[1][1] * matrix[2][2];
    is_enough.then(|| sums.map(|sum| dot(sum, first) / determinant))
}
