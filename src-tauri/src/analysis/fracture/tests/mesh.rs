//! Blocks with a crack, cut into elements of any kind, with a field put on their nodes.

use std::collections::HashMap;

use super::super::{ends_of_edges, tip, Crack, Material, Motion, Step, Stress};
use crate::analysis::body::{AtPoint, Body, Group, Symmetric, Vector};
use crate::elements::{Element, Rule};

/// A block of cubes of size one. The front runs along z at x = 0 and y = 0, and the crack lies at
/// y = 0 behind it, where x is negative.
#[derive(Clone, Copy)]
pub struct Block {
    /// VTK's number of the element. 0 stands for hexahedra and wedges in turn.
    pub kind: u8,
    pub points: usize,
    /// Elements behind the front. Further: ahead of it, to each side, and along it.
    pub behind: i32,
    /// How far the crack goes back. Beyond `behind` it starts at the outside.
    pub open: i32,
    pub ahead: i32,
    pub side: i32,
    pub along: i32,
    /// Only the side with positive y.
    pub is_half: bool,
    /// The last layer of nodes along the front is the first one again.
    pub is_closed: bool,
    /// Moves the nodes by this part of an element, by chance. The outside stays plane.
    pub uneven: f64,
}

pub const HEXAHEDRA: Block = Block {
    kind: 12,
    points: 8,
    behind: 7,
    open: 100,
    ahead: 7,
    side: 7,
    along: 4,
    is_half: false,
    is_closed: false,
    uneven: 0.,
};

/// All element kinds with the numbers of points that the library knows, and a mix.
pub const KINDS: [(u8, usize); 8] = [
    (12, 8),
    (12, 1),
    (25, 8),
    (25, 27),
    (10, 1),
    (24, 4),
    (13, 6),
    (0, 8),
];

pub struct Model {
    pub body: Body,
    pub crack: Crack,
    pub displacement: Vec<Vector>,
    pub stress: Vec<Symmetric>,
    /// The node at each corner of the block, by its place there and whether it is below the crack.
    pub nodes: HashMap<([i32; 3], bool), u32>,
}

/// Between -0.5 and 0.5, always the same for the same place.
fn chance(at: [i32; 3], axis: i32) -> f64 {
    let mixed = f64::from(at[0] * 127 + at[1] * 311 + at[2] * 74 + axis * 97 + 13).sin() * 43758.5;
    mixed - mixed.floor() - 0.5
}

impl Block {
    /// `field` gives the place and the displacement for a place of the block. On the lower face of the
    /// crack, y is minus zero.
    pub fn with(self, material: &Material, field: impl Fn(Vector) -> (Vector, Vector)) -> Model {
        let mut nodes: HashMap<([i32; 3], bool), u32> = HashMap::new();
        // Places in the block, with nodes in the middle of edges at half steps.
        let mut inner: Vec<Vector> = Vec::new();
        let mut kinds: Vec<(u8, Vec<u32>)> = Vec::new();
        let low = if self.is_half { 0 } else { -self.side };
        for k in 0..self.along {
            for j in low..self.side {
                for i in -self.behind..self.ahead {
                    let mut corner = |by: [f64; 3]| {
                        let mut at = [i, j, k];
                        (0..3).for_each(|axis| at[axis] += i32::from(by[axis] > 0.));
                        let is_below = j < 0 && at[1] == 0 && (1 - self.open..0).contains(&at[0]);
                        let place = self.place(at, is_below);
                        if self.is_closed {
                            at[2] %= self.along;
                        }
                        *nodes.entry((at, is_below)).or_insert_with(|| {
                            inner.push(place);
                            inner.len() as u32 - 1
                        })
                    };
                    let cube = Element::of(12).unwrap().nodes.iter();
                    let cube: Vec<u32> = cube.map(|at| corner(*at)).collect();
                    let is_even = (i + j).rem_euclid(2) == 0;
                    let parts: &[&[usize]] = match self.kind {
                        10 | 24 => &[
                            &[0, 1, 2, 6],
                            &[0, 2, 3, 6],
                            &[0, 3, 7, 6],
                            &[0, 7, 4, 6],
                            &[0, 4, 5, 6],
                            &[0, 5, 1, 6],
                        ],
                        13 => &[&[0, 1, 2, 4, 5, 6], &[0, 2, 3, 4, 6, 7]],
                        0 if is_even => &[&[0, 1, 2, 4, 5, 6], &[0, 2, 3, 4, 6, 7]],
                        _ => &[&[0, 1, 2, 3, 4, 5, 6, 7]],
                    };
                    for part in parts {
                        let kind = match (self.kind, part.len()) {
                            (0, 6) => 13,
                            (0, _) => 12,
                            (kind, _) => kind,
                        };
                        kinds.push((kind, part.iter().map(|corner| cube[*corner]).collect()));
                    }
                }
            }
        }
        // Around a closed front, the last layer has the places of the first one.
        let turn = f64::from(self.along);
        let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
        for (kind, own) in &mut kinds {
            for [a, b] in ends_of_edges(Element::of(*kind).unwrap()) {
                let mut key = [own[a], own[b]];
                key.sort_unstable();
                let middle = middles.entry(key).or_insert_with(|| {
                    let [mut a, mut b] = key.map(|node| inner[node as usize]);
                    if self.is_closed && (a[2] - b[2]).abs() > 0.5 * turn {
                        let lower = if a[2] < b[2] { &mut a } else { &mut b };
                        lower[2] += turn;
                    }
                    let mut middle = [0, 1, 2].map(|axis| 0.5 * (a[axis] + b[axis]));
                    // The lower face of the crack ends at the front, where zero has no sign.
                    let is_below = [a, b].iter().any(|end| end[1].is_sign_negative());
                    if middle[1] == 0. && is_below {
                        middle[1] = -0.;
                    }
                    inner.push(middle);
                    inner.len() as u32 - 1
                });
                own.push(*middle);
            }
        }

        let mut groups: Vec<Group> = Vec::new();
        for (number, (kind, own)) in kinds.into_iter().enumerate() {
            let element = Element::of(kind).unwrap();
            if !groups.iter().any(|group| group.element == element) {
                groups.push(Group {
                    element,
                    rule: Rule::of_shape(kind, if kind == 13 { 6 } else { self.points }).unwrap(),
                    numbers: Vec::new(),
                    nodes: Vec::new(),
                });
            }
            let group = groups.iter_mut().find(|group| group.element == element);
            let group = group.unwrap();
            group.numbers.push(number as u32);
            group.nodes.extend(own);
        }
        let (places, displacement): (Vec<_>, Vec<_>) = inner.into_iter().map(&field).unzip();
        let body = Body { places, groups };
        let front = 0..self.along + i32::from(!self.is_closed);
        let [origin, up] = [[0.; 3], [0., 1e-3, 0.]].map(|at| field(at).0);
        Model {
            crack: Crack {
                front: front.map(|k| nodes[&([0, 0, k], false)]).collect(),
                normal: [0, 1, 2].map(|i| up[i] - origin[i]),
                growth: None,
                is_half: self.is_half,
            },
            stress: stress_of(&body, &displacement, material),
            body,
            displacement,
            nodes,
        }
    }

    fn place(&self, at: [i32; 3], is_below: bool) -> Vector {
        let moves = |axis: usize| {
            let is_outside = match axis {
                0 => at[0] == -self.behind || at[0] == self.ahead,
                1 => at[1].abs() == self.side,
                _ => at[2] == 0 || at[2] == self.along,
            };
            let is_held = match axis {
                1 => at[1] == 0,
                _ => at[0] == 0 && at[1] == 0,
            };
            !is_outside && !is_held
        };
        let mut place = [0, 1, 2].map(|axis| {
            let by = if moves(axis) {
                self.uneven * chance(at, axis as i32)
            } else {
                0.
            };
            f64::from(at[axis]) + by
        });
        if is_below {
            place[1] = -0.;
        }
        place
    }
}

/// The gradient of the displacement at the integration points.
pub fn gradients(body: &Body, displacement: &[Vector]) -> Vec<[Vector; 3]> {
    let mut all = Vec::new();
    for group in &body.groups {
        for nodes in group.nodes.chunks(group.element.nodes.len()) {
            let places: Vec<Vector> = nodes.iter().map(|n| body.places[*n as usize]).collect();
            for point in &group.rule.points {
                let at = AtPoint::new(group.element, point, &places).unwrap();
                let moved = |i: usize| nodes.iter().map(move |n| displacement[*n as usize][i]);
                all.push([0, 1, 2].map(|i| at.gradient(moved(i))));
            }
        }
    }
    all
}

/// The stress at the integration points of an elastic body, as a solver has it.
fn stress_of(body: &Body, displacement: &[Vector], material: &Material) -> Vec<Symmetric> {
    let stress = gradients(body, displacement).into_iter().map(|gradient| {
        let s = material.stress(&gradient);
        [s[0][0], s[1][1], s[2][2], s[0][1], s[0][2], s[1][2]]
    });
    stress.collect()
}

impl Model {
    pub fn step(&self) -> Step<'_> {
        Step {
            displacement: &self.displacement,
            stress: Stress::Small(&self.stress),
            energy: None,
            plastic_strain: None,
            motion: Motion::Static,
        }
    }
}

/// The displacement around a straight front with these stress intensity factors.
pub fn around_tip(material: &Material, k: [f64; 3], [x, y, _]: Vector) -> Vector {
    let mut sum = [0.; 3];
    for (mode, k) in k.iter().enumerate() {
        let one = tip::displacement(mode, material, x, y);
        (0..3).for_each(|i| sum[i] += k * one[i]);
    }
    sum
}
