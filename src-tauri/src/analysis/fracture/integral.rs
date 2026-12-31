//! Integrals over the rings of elements around one place of the front.
//!
//! The front is moved by a field `q` that is the shift of the station at the front, falls to zero at
//! its neighbours, is constant inside a ring and falls to zero across the last elements of the ring. With
//! the tensor `M_kj = W d_kj - u_i,k P_ij` (Eshelby), the energy release is
//! `J A = - integral (M_kj q_k,j + M_kj,j q_k) dV`, where `A` is the crack area that `q` adds
//! (Shih, Moran and Nakamura, Int. J. Fract. 30, 1986). Without inertia and body forces the
//! divergence of `M` is zero. With inertia it is `- rho a_i u_i,k`.
//!
//! The kinetic energy does not appear. Its two terms, `T q_k,k` and `rho v_i v_i,k q_k`, add up to the
//! divergence of `T q`, and that integral is zero as long as the front does not move.
//!
//! `P` is the first Piola stress and all derivatives are by the places in the undeformed body, so
//! this holds for large deformations. For small ones `P` is the stress.
//!
//! For the stress intensity factors the same integral is taken of the part of `M` that a known
//! field and the field of the run have together (Yau, Wang and Corten, J. Appl. Mech. 47, 1980).
//! The known field belongs to a straight crack along the tangent of the front at the station. It is
//! an exact solution in all of space, so a curved front brings no further terms. Only the
//! short piece of the front between the neighbours is taken as straight.
//!
//! The known field does not leave the outer faces at the ends of the front free. So the integral of
//! `M_kj n_j q_k` over these faces is added. It is zero for J, on free faces and in planes of
//! symmetry.

use super::front::{nodes_of, Member, Station};
use super::tip::{Material, Matrix, FIELDS};
use super::{ends_of_edges, matrix, Motion, Step, Stress};
use crate::analysis::body::{
    cofactors_of, cross, dot, minus, plus_times, AtPoint, Body, Group, Vector,
};
use crate::elements::{Element, Point};

/// J, and what the field of the run has in common with each of [`FIELDS`]. For one unit of area.
pub type Sums = [f64; 5];

/// Reads the fields of a step at the integration points.
pub struct Reader<'a> {
    pub body: &'a Body,
    pub step: &'a Step<'a>,
    pub material: Option<&'a Material>,
    /// The number of integration points before each group.
    pub first_point: Vec<usize>,
}

/// The state at an integration point.
pub struct State {
    pub at: AtPoint,
    pub place: Vector,
    /// Positive, also where the order of the nodes turns the element inside out.
    pub volume: f64,
    /// Of the displacement.
    pub gradient: Matrix,
    /// First Piola, or the stress itself for small strain.
    pub stress: Matrix,
    /// For each undeformed volume.
    pub energy: f64,
    /// Density times acceleration.
    pub inertia: Vector,
    /// The number of the point in the fields.
    pub number: usize,
}

impl<'a> Reader<'a> {
    pub fn new(body: &'a Body, step: &'a Step<'a>, material: Option<&'a Material>) -> Self {
        let mut points = 0;
        let first_point = body.groups.iter().map(|group| {
            let first = points;
            points += group.numbers.len() * group.rule.points.len();
            first
        });
        Self {
            first_point: first_point.collect(),
            body,
            step,
            material,
        }
    }

    /// Shape functions, place and displacement gradient at a point of an element.
    fn look(
        &self,
        element: &Element,
        nodes: &[u32],
        reference: &Point,
    ) -> Option<(AtPoint, Vector, Matrix)> {
        let places: Vec<Vector> = nodes
            .iter()
            .map(|n| self.body.places[*n as usize])
            .collect();
        let at = AtPoint::new(element, reference, &places)?;
        let parts = places.iter().zip(&at.shape);
        let place = parts.fold([0.; 3], |sum, (place, shape)| {
            plus_times(sum, *shape, *place)
        });
        let moved = |node: &u32| self.step.displacement[*node as usize];
        let gradient = [0, 1, 2].map(|i| at.gradient(nodes.iter().map(|node| moved(node)[i])));
        Some((at, place, gradient))
    }

    /// The integration points of an element. Those without a volume are left out: they count for
    /// nothing in an integral.
    pub fn states(&self, group: usize, element: usize) -> impl Iterator<Item = State> + '_ {
        let first = self.first_point[group];
        let group = &self.body.groups[group];
        let nodes = nodes_of(group, element);
        let points = group.rule.points.iter().enumerate();
        points.filter_map(move |(point, reference)| {
            let (at, place, gradient) = self.look(group.element, nodes, reference)?;
            let number = first + element * group.rule.points.len() + point;
            let stress = self.stress(number, &gradient);
            let energy = match (self.step.energy, self.material) {
                (Some(energy), _) => energy[number],
                (None, Some(material)) => match self.step.stress {
                    Stress::Small(_) => material.energy(&stress),
                    _ => half_work(&strain_and_stress(self.step, &gradient, &stress)),
                },
                (None, None) => f64::NAN,
            };
            let inertia = match self.step.motion {
                Motion::Dynamic {
                    density,
                    acceleration,
                } => nodes
                    .iter()
                    .zip(&at.shape)
                    .fold([0.; 3], |sum, (node, shape)| {
                        plus_times(sum, density * shape, acceleration[*node as usize])
                    }),
                Motion::Static => [0.; 3],
            };
            Some(State {
                place,
                volume: at.volume.abs(),
                at,
                gradient,
                stress,
                energy,
                inertia,
                number,
            })
        })
    }

    /// The first Piola stress, or the stress itself for small strain.
    fn stress(&self, number: usize, gradient: &Matrix) -> Matrix {
        match self.step.stress {
            Stress::Small(stress) => matrix(stress[number]),
            Stress::Piola(stress) => stress[number],
            Stress::Cauchy(stress) => {
                let (turned, _) = cofactors(gradient);
                // P = sigma . cof F. Row i of sigma, column j of cof F.
                let column = |j: usize| turned.map(|row| row[j]);
                matrix(stress[number]).map(|row| [0, 1, 2].map(|j| dot(row, column(j))))
            }
        }
    }
}

/// The inverse of the deformation gradient, transposed, times its determinant, and the determinant.
fn cofactors(gradient: &Matrix) -> (Matrix, f64) {
    let mut f = *gradient;
    (0..3).for_each(|i| f[i][i] += 1.);
    cofactors_of(&f)
}

/// The strain and the stress that does work on it: for large deformation those of Green and Lagrange, and
/// of Piola and Kirchhoff. `stress` is that of a [`State`].
pub fn strain_and_stress(step: &Step, gradient: &Matrix, stress: &Matrix) -> (Matrix, Matrix) {
    let is_small = matches!(step.stress, Stress::Small(_));
    let column = |j: usize| gradient.map(|row| row[j]);
    let more = |i: usize, j: usize| match is_small {
        true => 0.,
        false => 0.5 * dot(column(i), column(j)),
    };
    let strain =
        [0, 1, 2].map(|i| [0, 1, 2].map(|j| 0.5 * (gradient[i][j] + gradient[j][i]) + more(i, j)));
    if is_small {
        return (strain, *stress);
    }
    let (turned, growth) = cofactors(gradient);
    let second = [0, 1, 2].map(|i| {
        [0, 1, 2].map(|j| (0..3).map(|k| turned[k][i] * stress[k][j]).sum::<f64>() / growth)
    });
    (strain, second)
}

/// The energy for each undeformed volume of a material whose stress grows in proportion to the strain. Large
/// deformation has this only with a law after St. Venant and Kirchhoff.
pub fn half_work((strain, stress): &(Matrix, Matrix)) -> f64 {
    0.5 * (0..3).map(|i| dot(strain[i], stress[i])).sum::<f64>()
}

/// What to say of a run with large deformation that does not give the work of the stress. `strain` is the
/// largest one where J is taken from.
pub fn limit_of_energy(strain: f64) -> String {
    format!(
        "The run has large deformation and names no work of the stress. J takes the energy of a material \
         after St. Venant and Kirchhoff, whose second Piola-Kirchhoff stress grows in proportion to the strain \
         of Green and Lagrange. That strain is up to {:.2} % where J is taken from. With another law the energy, \
         and J with it, can be wrong by about three times this.",
        100. * strain
    )
}

/// Components in the axes of a station.
fn seen_from(axes: &[Vector; 3], matrix: &Matrix) -> Matrix {
    axes.map(|a| {
        let row = [0, 1, 2].map(|j| dot(a, matrix.map(|row| row[j])));
        axes.map(|b| dot(row, b))
    })
}

/// Points on a face of an element, each with its vector out of the element, as long as its area. They
/// lie like the integration points inside, so that errors of the elements at the front cancel.
fn on_face(group: &Group, element: usize, face: usize, places: &[Vector]) -> Vec<(Point, Vector)> {
    let kind = group.element;
    let corners: Vec<Vector> = kind.faces[face]
        .iter()
        .map(|c| kind.nodes[usize::from(*c)])
        .collect();
    let [near, far] = [(1. / 3_f64).sqrt(), 0.6_f64.sqrt()];
    let line = match group.rule.points.len() {
        1 => vec![(0., 2.)],
        27 => vec![(-far, 5. / 9.), (0., 8. / 9.), (far, 5. / 9.)],
        _ => vec![(-near, 1.), (near, 1.)],
    };
    // The place on the face with its two derivatives, from two coordinates.
    let nodes = nodes_of(group, element);
    let sides = |a: usize, b: usize| minus(corners[b], corners[a]);
    let mut points: Vec<([Vector; 3], f64)> = Vec::new();
    if corners.len() == 3 {
        let near: &[f64] = if line.len() == 1 {
            &[1. / 3.]
        } else {
            &[1. / 6., 2. / 3.]
        };
        for a in near {
            for b in near.iter().filter(|b| a + **b < 1.) {
                let at = plus_times(plus_times(corners[0], *a, sides(0, 1)), *b, sides(0, 2));
                let weight = if line.len() == 1 { 0.5 } else { 1. / 6. };
                points.push(([at, sides(0, 1), sides(0, 2)], weight));
            }
        }
    } else {
        for (a, by_a) in &line {
            for (b, by_b) in &line {
                // The faces of the reference elements are rectangles.
                let [one, two] = [sides(0, 1), sides(0, 3)].map(|side| side.map(|x| 0.5 * x));
                let at = plus_times(plus_times(corners[0], 1. + a, one), 1. + b, two);
                points.push(([at, one, two], by_a * by_b));
            }
        }
    }
    let inside = plus_times(
        [0.; 3],
        1. / nodes.len() as f64,
        places.iter().fold([0.; 3], |s, p| plus_times(s, 1., *p)),
    );
    let points = points.into_iter().map(|([at, one, two], weight)| {
        let slopes = kind.slopes(at);
        let real = |way: Vector| {
            let parts = places.iter().zip(&slopes);
            parts.fold([0.; 3], |sum, (place, slope)| {
                plus_times(sum, dot(*slope, way), *place)
            })
        };
        let area = cross(real(one), real(two));
        let shape = kind.shape(at);
        let place = places
            .iter()
            .zip(shape)
            .fold([0.; 3], |sum, (p, s)| plus_times(sum, s, *p));
        let sign = if dot(area, minus(place, inside)) < 0. {
            -1.
        } else {
            1.
        };
        (Point { at, weight: 1. }, area.map(|x| sign * weight * x))
    });
    points.collect()
}

/// What a station takes from the elements around it.
struct Shift<'a> {
    station: &'a Station,
    member: &'a Member,
    /// For each corner, in the axes of the station.
    corners: Vec<Vector>,
    ends: Vec<[usize; 2]>,
}

/// The shift at a point and its gradient, row by component.
type Moved = (Vector, Matrix);

impl<'a> Shift<'a> {
    fn new(element: &Element, own: usize, stations: &'a [Station], member: &'a Member) -> Self {
        let station = &stations[own];
        let corners = member.corners.iter().map(|near| {
            let within = plus_times(station.shift, -dot(station.shift, near.outer), near.outer);
            let share = near.share(own, stations.len());
            station.axes.map(|axis| share * dot(axis, within))
        });
        Self {
            corners: corners.collect(),
            ends: ends_of_edges(element),
            station,
            member,
        }
    }

    /// For the ring that ends with this element, where the shift falls to zero, and for those that go
    /// on beyond it. The shift is linear between corners: a node in the middle has the mean of both ends.
    fn at(&self, at: &AtPoint) -> [Moved; 2] {
        let count = self.corners.len();
        let mut weights = at.shape[..count].to_vec();
        let mut slopes = at.slopes[..count].to_vec();
        for (middle, both) in (count..).zip(&self.ends) {
            for end in both {
                weights[*end] += 0.5 * at.shape[middle];
                slopes[*end] = plus_times(slopes[*end], 0.5, at.slopes[middle]);
            }
        }
        let mut both = [([0.; 3], [[0.; 3]; 3]); 2];
        for (corner, shift) in self.corners.iter().enumerate() {
            let slope = self.station.axes.map(|axis| dot(axis, slopes[corner]));
            let is_inside = self.member.corners[corner].layer < self.member.layer;
            for (value, gradient) in &mut both[usize::from(!is_inside)..] {
                *value = plus_times(*value, weights[corner], *shift);
                for (row, x) in gradient.iter_mut().zip(shift) {
                    *row = plus_times(*row, *x, slope);
                }
            }
        }
        both
    }
}

/// The work of a stress on the change of the displacement that the shift brings.
fn work(gradient: &Matrix, stress: &Matrix, by: &Matrix) -> f64 {
    let of = |i: usize, j: usize| (0..3).map(|k| gradient[i][k] * by[k][j]).sum::<f64>();
    let all = (0..9).map(|at| (at / 3, at % 3));
    all.map(|(i, j)| stress[i][j] * of(i, j)).sum()
}

/// The work of a force on the displacement that the shift brings.
fn push(gradient: &Matrix, force: Vector, shift: Vector) -> f64 {
    dot(force, gradient.map(|row| dot(row, shift)))
}

/// The sums for a station and each ring, from the elements that its shift reaches. The known fields are
/// used only with `elastic`.
pub fn rings<'a>(
    reader: &Reader,
    stations: &[Station],
    own: usize,
    members: impl Iterator<Item = &'a Member>,
    count: usize,
    elastic: Option<&Material>,
) -> Vec<Sums> {
    let station = &stations[own];
    let axes = &station.axes;
    // The gradient and the stress of each known field at a place.
    let known_at = |place: Vector| {
        let way = minus(place, station.place);
        let [x, y] = [0, 1].map(|axis| dot(way, axes[axis]));
        elastic.map(|material| FIELDS.map(|field| field.at(material, x, y)))
    };
    // By layer. A ring has the first of its last layer, and the second of all layers before.
    let mut parts = vec![[[0.; 5]; 2]; count];
    for member in members {
        let group = &reader.body.groups[member.group];
        let shift = Shift::new(group.element, own, stations, member);
        let parts = &mut parts[member.layer - 1];
        for state in reader.states(member.group, member.element) {
            let known = known_at(state.place);
            let gradient = seen_from(axes, &state.gradient);
            let stress = seen_from(axes, &state.stress);
            let inertia = axes.map(|axis| dot(axis, state.inertia));
            for (part, (shift, by)) in parts.iter_mut().zip(shift.at(&state.at)) {
                let grown = by[0][0] + by[1][1] + by[2][2];
                let j = work(&gradient, &stress, &by) - state.energy * grown
                    + push(&gradient, inertia, shift);
                part[0] += state.volume * j;
                for (sum, (known, known_stress)) in part[1..].iter_mut().zip(known.iter().flatten())
                {
                    let both: f64 = (0..3).map(|i| dot(stress[i], known[i])).sum();
                    let release = work(known, &stress, &by) + work(&gradient, known_stress, &by)
                        - both * grown
                        + push(known, inertia, shift);
                    *sum += state.volume * release;
                }
            }
        }
        let Some(material) = elastic else { continue };
        let nodes = nodes_of(group, member.element);
        let places: Vec<Vector> = nodes
            .iter()
            .map(|n| reader.body.places[*n as usize])
            .collect();
        for face in &member.outer_faces {
            for (point, area) in on_face(group, member.element, *face, &places) {
                let Some((at, place, gradient)) = reader.look(group.element, nodes, &point) else {
                    continue;
                };
                let stress = seen_from(axes, &material.stress(&gradient));
                let gradient = seen_from(axes, &gradient);
                let area = axes.map(|axis| dot(axis, area));
                // A support can hold the face along its normal. Nothing pulls it sideways.
                let pull = dot(area, stress.map(|row| dot(row, area))) / dot(area, area);
                let known = known_at(place);
                for (part, (shift, _)) in parts.iter_mut().zip(shift.at(&at)) {
                    for (sum, (known, known_stress)) in
                        part[1..].iter_mut().zip(known.iter().flatten())
                    {
                        *sum -= push(known, area.map(|x| pull * x), shift);
                        *sum -= push(&gradient, known_stress.map(|row| dot(row, area)), shift);
                    }
                }
            }
        }
    }
    let mut inside = [0.; 5];
    let rings = parts.iter().map(|[last, whole]| {
        let ring = [0, 1, 2, 3, 4].map(|at| (inside[at] + last[at]) / station.area);
        inside = [0, 1, 2, 3, 4].map(|at| inside[at] + whole[at]);
        ring
    });
    rings.collect()
}
