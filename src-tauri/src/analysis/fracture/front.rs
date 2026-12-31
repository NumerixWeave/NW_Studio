//! The crack front in the mesh, and the rings of elements around it.
//!
//! Only corner nodes count here. A node in the middle of an edge follows from the two ends.

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

use super::{ends_of_edges, Crack};
use crate::analysis::body::{
    cross, dot, length, mean, minus, plus_times, times, Body, Group, Vector,
};

/// Unit vectors with a larger product than this count as parallel: 8 degrees between them.
const PARALLEL: f64 = 0.99;
/// Faces of a crack may turn by this much from one element to the next: 25 degrees.
const SMOOTH: f64 = 0.9;
/// Nodes at the same place, as a part of their coordinates. More than the rounding of f32.
const SAME_PLACE: f64 = 2e-7;
/// Of a node that is held in the symmetry plane, as a part of the opening next to the front.
const MOST_HELD_LIFT: f64 = 0.01;
const UNSET: u32 = u32::MAX;

/// Zero stays zero.
fn unit(a: Vector) -> Vector {
    let length = length(a);
    a.map(|x| if length > 0. { x / length } else { 0. })
}

/// A corner of the front.
pub struct Station {
    pub node: u32,
    pub place: Vector,
    /// Growth, normal of the crack plane, and along the front.
    pub axes: [Vector; 3],
    /// The way in which the front moves here, of length one. It is the growth, but stays in the
    /// outer face at an end of the front.
    pub shift: Vector,
    /// The crack area that the shift adds when it falls to zero at the neighbours.
    pub area: f64,
    /// Along the front from the first one.
    pub along: f64,
    pub is_end: bool,
    /// Of the front, in the crack plane or out of it. Infinite where the front is straight.
    pub radius: f64,
}

/// A corner node near the front.
#[derive(Debug, Clone, Copy)]
pub struct Near {
    /// How many elements lie between it and the front. Zero on the front.
    pub layer: usize,
    /// The nearest place of the front: between this station and the next, and the part of the way.
    pub segment: usize,
    pub part: f64,
    /// Of the outer face through which the front leaves the body. Zero for other nodes.
    pub outer: Vector,
}

/// An element near the front, by its group and its place there.
pub struct Member {
    pub group: usize,
    pub element: usize,
    /// The first ring that has it, from 1.
    pub layer: usize,
    pub corners: Vec<Near>,
    /// Those of its faces, by number, through which the front leaves the body.
    pub outer_faces: Vec<usize>,
}

/// Two nodes on the faces of the crack that were at one place.
pub struct Pair {
    /// On the side to which the normal points. In a half model both are the same.
    pub above: u32,
    pub below: u32,
    pub place: Vector,
    pub near: Near,
}

pub struct Front {
    pub stations: Vec<Station>,
    pub is_closed: bool,
    /// In the order of their layers.
    pub members: Vec<Member>,
    pub pairs: Vec<Pair>,
    /// The nodes in the symmetry plane of a half model that are not on the crack.
    pub held: HashSet<u32>,
    /// How far each ring reaches from the front.
    pub reach: Vec<f64>,
    /// Why there are fewer rings than asked for.
    pub stopped: Option<String>,
    /// Largest distance of a crack face from the crack plane, as a part of the distance to the front.
    pub bend: f64,
    /// Largest angle between two neighbouring edges of the front, in radians.
    pub turn: f64,
    /// The sum of these angles.
    pub all_turns: f64,
}

impl Near {
    /// The weight along the front: one at the station, zero at its neighbours.
    pub fn share(&self, station: usize, stations: usize) -> f64 {
        if self.segment == station {
            1. - self.part
        } else if (self.segment + 1) % stations == station {
            self.part
        } else {
            0.
        }
    }
}

/// A face that belongs to one element only.
struct Face {
    /// The place of the element among those around the front, and the number of the face.
    of: (usize, usize),
    /// Nodes of the front at one place count as one, so an element that is collapsed onto the front
    /// has faces with fewer corners.
    corners: Vec<u32>,
    middle: Vector,
    /// Away from the body.
    normal: Vector,
}

impl Face {
    fn edges(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let next = self.corners.iter().cycle().skip(1);
        self.corners.iter().zip(next).map(|(a, b)| pair(*a, *b))
    }
}

fn pair(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// The first rings of elements around some nodes. The elements of a ring share a corner with the
/// ring before.
struct Layers {
    /// Of each corner in the body.
    of_node: Vec<u32>,
    /// Group, element and ring.
    elements: Vec<(usize, usize, usize)>,
}

fn layers(body: &Body, front: &[u32], count: usize) -> Layers {
    let mut of_node = vec![UNSET; body.places.len()];
    for node in front {
        of_node[*node as usize] = 0;
    }
    let mut elements = Vec::new();
    for layer in 1..=count {
        let before = elements.len();
        for (at, group) in body.groups.iter().enumerate() {
            let (width, corners) = (group.element.nodes.len(), group.element.corners);
            // Elements of earlier rings have a corner that is closer.
            let is_in_ring = |nodes: &[u32]| {
                let layers = nodes[..corners].iter().map(|node| of_node[*node as usize]);
                layers.min() == Some(layer as u32 - 1)
            };
            let all = group.nodes.par_chunks_exact(width).enumerate();
            let found = all.filter(|(_, nodes)| is_in_ring(nodes));
            elements.par_extend(found.map(|(element, _)| (at, element, layer)));
        }
        for (group, element, _) in &elements[before..] {
            for node in corners_of(&body.groups[*group], *element) {
                let known = &mut of_node[*node as usize];
                *known = (*known).min(layer as u32);
            }
        }
    }
    Layers { of_node, elements }
}

pub fn nodes_of(group: &Group, element: usize) -> &[u32] {
    let width = group.element.nodes.len();
    &group.nodes[element * width..][..width]
}

fn corners_of(group: &Group, element: usize) -> &[u32] {
    &nodes_of(group, element)[..group.element.corners]
}

/// The faces of some elements that no other of them has. `one` gives the same number to nodes that
/// count as one.
fn open_faces(
    body: &Body,
    elements: &[(usize, usize, usize)],
    one: &HashMap<u32, u32>,
) -> Vec<Face> {
    let one = |node: &u32| *one.get(node).unwrap_or(node);
    let mut all: Vec<([u32; 4], usize, usize)> = elements
        .par_iter()
        .enumerate()
        .flat_map_iter(|(at, (group, element, _))| {
            let group = &body.groups[*group];
            let nodes = corners_of(group, *element);
            group
                .element
                .faces
                .iter()
                .enumerate()
                .map(move |(face, corners)| {
                    let mut key = [UNSET; 4];
                    for (key, corner) in key.iter_mut().zip(*corners) {
                        *key = one(&nodes[*corner as usize]);
                    }
                    key.sort_unstable();
                    (key, at, face)
                })
        })
        .collect();
    all.par_sort_unstable();
    let single = all
        .chunk_by(|a, b| a.0 == b.0)
        .filter(|same| same.len() == 1);
    let faces = single.filter_map(|same| {
        let (_, at, face) = same[0];
        let (group, element, _) = elements[at];
        let group = &body.groups[group];
        let nodes = corners_of(group, element);
        let place = |node: &u32| body.places[*node as usize];
        let mut corners: Vec<u32> = group.element.faces[face]
            .iter()
            .map(|corner| one(&nodes[*corner as usize]))
            .collect();
        corners.dedup();
        if corners.len() > 1 && corners.first() == corners.last() {
            corners.pop();
        }
        if corners.len() < 3 {
            return None;
        }
        let middle = mean(corners.iter().map(place));
        let around = corners.iter().zip(corners.iter().cycle().skip(1));
        let normal = around.fold([0.; 3], |sum, (a, b)| {
            plus_times(
                sum,
                1.,
                cross(minus(place(a), middle), minus(place(b), middle)),
            )
        });
        // Not by the order of the corners: it is the other way round in some files.
        let inside = minus(mean(nodes.iter().map(place)), middle);
        let side = if dot(normal, inside) > 0. { -1. } else { 1. };
        Some(Face {
            of: (at, face),
            corners,
            middle,
            normal: unit(normal).map(|x| side * x),
        })
    });
    faces.collect()
}

/// The way from an edge into a face, square to the edge.
fn into_face(body: &Body, edge: (u32, u32), face: &Face) -> Vector {
    let [a, b] = [edge.0, edge.1].map(|node| body.places[node as usize]);
    let (along, way) = (unit(minus(b, a)), minus(face.middle, a));
    unit(plus_times(way, -dot(way, along), along))
}

/// Two faces that lie back to back, and end at the same edge.
fn is_sharp(body: &Body, edge: (u32, u32), faces: [&Face; 2]) -> bool {
    let [a, b] = faces.map(|face| into_face(body, edge, face));
    dot(faces[0].normal, faces[1].normal) < -PARALLEL && dot(a, b) > PARALLEL
}

/// Puts the nodes in the order of the front. Returns whether it is closed.
fn in_order<'a>(
    nodes: &[u32],
    edges: impl Iterator<Item = &'a (u32, u32)>,
) -> Result<(Vec<u32>, bool), String> {
    let mut beside: HashMap<u32, Vec<u32>> = HashMap::new();
    for (a, b) in edges {
        beside.entry(*a).or_default().push(*b);
        beside.entry(*b).or_default().push(*a);
    }
    let count = |node: &u32| beside.get(node).map_or(0, Vec::len);
    // A chosen area has corners without an edge of the front too, but its branches say what it is.
    if let Some(node) = nodes.iter().find(|node| count(node) > 2) {
        return Err(format!(
            "The crack front has a branch at node {node}: {} edges of the mesh lead from it to other chosen \
             nodes, so these are no line. Choose only the nodes of one front.",
            count(node)
        ));
    }
    if let Some(node) = nodes.iter().find(|node| count(node) == 0) {
        return Err(format!(
            "The mesh has no sharp crack that ends at node {node}. J needs two faces of the mesh that lie on \
             each other and end at the front, or, in a half model, a front in the symmetry plane."
        ));
    }
    let ends = nodes.iter().filter(|node| beside[node].len() == 1);
    let first = ends.min();
    let mut order = vec![*first.or(nodes.iter().min()).expect("a front has nodes")];
    let mut last = None;
    loop {
        let here = order[order.len() - 1];
        let next = beside[&here]
            .iter()
            .filter(|next| Some(**next) != last)
            .min();
        match next {
            Some(next) if *next != order[0] => order.push(*next),
            _ => break,
        }
        last = Some(here);
    }
    if order.len() < nodes.len() {
        let known: HashSet<u32> = order.iter().copied().collect();
        let left = nodes.iter().find(|node| !known.contains(node));
        return Err(format!(
            "The nodes of the crack front are not one line: no edge of the crack leads from node {} \
             to node {}. Give all nodes of one front.",
            order[order.len() - 1],
            left.expect("a node is missing"),
        ));
    }
    Ok((order, first.is_none()))
}

/// The corner nodes that the user names as the front.
struct Named {
    /// One for each place.
    nodes: Vec<u32>,
    /// For each named corner, the one of `nodes` at its place.
    one: HashMap<u32, u32>,
    /// The node in the middle of an edge between two of `nodes`.
    middles: HashMap<(u32, u32), u32>,
}

impl Named {
    /// The user may name nodes in the middle of edges too, and several at one place. `around` are the
    /// elements that have one of them.
    fn find(body: &Body, front: &[u32], around: &[(usize, usize, usize)]) -> Result<Self, String> {
        let place = |node: u32| body.places[node as usize];
        let around = || {
            let all = around.iter();
            all.map(|(group, element, _)| (&body.groups[*group], *element))
        };
        let corners: HashSet<u32> = around()
            .flat_map(|(group, element)| corners_of(group, element).iter().copied())
            .collect();
        let rounding = |at: Vector| SAME_PLACE * at.iter().fold(0_f64, |most, x| most.max(x.abs()));
        let named = || front.iter().filter(|node| corners.contains(node));
        // Cubes of space, so that a node is compared with those close to it only.
        let largest = named().map(|node| rounding(place(*node)));
        let size = 4. * largest.fold(f64::MIN_POSITIVE, f64::max);
        let cube = |x: f64| (x / size).floor() as i64;
        let mut in_cube: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        let mut one = HashMap::new();
        let mut nodes: Vec<u32> = Vec::new();
        for node in named() {
            if one.contains_key(node) {
                continue;
            }
            let (at, most) = (place(*node), rounding(place(*node)));
            let [x, y, z] = at.map(|x| cube(x - most)..=cube(x + most));
            let cubes = x.flat_map(|x| y.clone().map(move |y| (x, y)));
            let cubes = cubes.flat_map(|(x, y)| z.clone().map(move |z| [x, y, z]));
            let others = cubes.filter_map(|cube| in_cube.get(&cube)).flatten();
            let is_here = |other: &&usize| length(minus(place(nodes[**other]), at)) <= most;
            match others.filter(is_here).min() {
                Some(same) => {
                    one.insert(*node, nodes[*same]);
                }
                None => {
                    in_cube.entry(at.map(cube)).or_default().push(nodes.len());
                    one.insert(*node, *node);
                    nodes.push(*node);
                }
            }
        }
        let mut middles = HashMap::new();
        let mut others: HashSet<u32> = HashSet::new();
        for (group, element) in around() {
            let (corners, between) = nodes_of(group, element).split_at(group.element.corners);
            others.extend(between);
            for (middle, [a, b]) in between.iter().zip(ends_of_edges(group.element)) {
                if let (Some(a), Some(b)) = (one.get(&corners[a]), one.get(&corners[b])) {
                    middles.insert(pair(*a, *b), *middle);
                }
            }
        }
        let is_unknown = |node: &&u32| !corners.contains(node) && !others.contains(node);
        if let Some(node) = front.iter().find(is_unknown) {
            return Err(format!(
                "Node {node} of the crack front belongs to no element here."
            ));
        }
        if nodes.len() < 2 {
            return Err("A crack front needs at least two corner nodes.".into());
        }
        Ok(Self {
            nodes,
            one,
            middles,
        })
    }
}

/// The faces around the front that belong to one element only.
struct Faces {
    all: Vec<Face>,
    by_edge: HashMap<(u32, u32), Vec<usize>>,
}

impl Faces {
    fn new(all: Vec<Face>) -> Self {
        let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (at, face) in all.iter().enumerate() {
            for edge in face.edges() {
                by_edge.entry(edge).or_default().push(at);
            }
        }
        Self { all, by_edge }
    }

    /// The two faces at an edge of the front: back to back, or, in a half model, on in one plane.
    fn at_tip(&self, body: &Body, edge: (u32, u32), half: Option<Vector>) -> Option<[&Face; 2]> {
        let [a, b] = self.by_edge.get(&edge)?[..] else {
            return None;
        };
        let both = [&self.all[a], &self.all[b]];
        let is_tip = match half {
            Some(normal) => {
                let [a, b] = both.map(|face| dot(face.normal, normal));
                a.abs() > PARALLEL && b.abs() > PARALLEL && a * b > 0.
            }
            None => is_sharp(body, edge, both),
        };
        is_tip.then_some(both)
    }

    /// The normal of two faces that go on in one plane from an edge between these nodes. Of several such
    /// edges, that with the lowest nodes.
    fn flat(&self, nodes: &[u32]) -> Option<Vector> {
        let nodes: HashSet<u32> = nodes.iter().copied().collect();
        let edges = self.by_edge.iter().filter_map(|(edge, at)| {
            let [a, b] = at[..] else { return None };
            let [a, b] = [a, b].map(|face| self.all[face].normal);
            let is_it = nodes.contains(&edge.0) && nodes.contains(&edge.1) && dot(a, b) > PARALLEL;
            is_it.then_some((*edge, a))
        });
        let first = edges.min_by_key(|(edge, _)| *edge);
        first.map(|(_, normal)| normal)
    }

    /// The edges of the front, with their faces.
    fn front(
        &self,
        body: &Body,
        nodes: &[u32],
        half: Option<Vector>,
    ) -> HashMap<(u32, u32), [&Face; 2]> {
        let nodes: HashSet<u32> = nodes.iter().copied().collect();
        let is_front = |node: &u32| nodes.contains(node);
        let mut cuts: HashSet<(u32, u32)> = HashSet::new();
        // In a half model, a triangle with all corners on a curved front has one edge that is not of
        // the front. Otherwise such an edge has the faces of both sides of the crack.
        for face in &self.all {
            if face.corners.len() == 3 && face.corners.iter().all(is_front) {
                let size = |edge: &(u32, u32)| {
                    let [a, b] = [edge.0, edge.1].map(|node| body.places[node as usize]);
                    length(minus(a, b))
                };
                cuts.extend(face.edges().max_by(|a, b| size(a).total_cmp(&size(b))));
            }
        }
        let edges = self.by_edge.keys().copied();
        let edges = edges.filter(|edge| is_front(&edge.0) && is_front(&edge.1));
        edges
            .filter(|edge| !cuts.contains(edge))
            .filter_map(|edge| Some((edge, self.at_tip(body, edge, half)?)))
            .collect()
    }

    /// The faces of the crack: all that go on smoothly from those at the front. In a half model that
    /// is the whole plane of symmetry.
    fn on_crack(&self, front: impl Iterator<Item = (u32, u32)>) -> Vec<bool> {
        let mut on_crack = vec![false; self.all.len()];
        let mut open: Vec<usize> = front.flat_map(|edge| self.by_edge[&edge].clone()).collect();
        while let Some(at) = open.pop() {
            if std::mem::replace(&mut on_crack[at], true) {
                continue;
            }
            let face = &self.all[at];
            let beside = face.edges().flat_map(|edge| &self.by_edge[&edge]).copied();
            open.extend(beside.filter(|other| {
                !on_crack[*other] && dot(self.all[*other].normal, face.normal) > SMOOTH
            }));
        }
        on_crack
    }
}

/// Whether the crack grows to the left of the way along the front, seen from the side of the normal.
/// `front` has the edges in order, each with its two faces.
fn grows_left(
    body: &Body,
    crack: &Crack,
    normal: Vector,
    front: &[((u32, u32), [&Face; 2])],
    one: &HashMap<u32, u32>,
    displacement: &[Vector],
) -> Result<bool, String> {
    let place = |node: u32| body.places[node as usize];
    let to_left = |(a, b): (u32, u32)| cross(normal, unit(minus(place(b), place(a))));
    // On the right and on the left: whether the crack has faces there, and how far they open.
    let mut has_faces = [false; 2];
    let mut opening = [0.; 2];
    for (edge, both) in front {
        for face in both {
            let across = dot(face.normal, normal);
            let side = dot(into_face(body, *edge, face), to_left(*edge));
            if across.abs() < 0.5 || side.abs() < 0.5 {
                return Err(format!(
                    "The normal {:?} does not fit the crack: at node {} its faces have the normal \
                     {:?}.",
                    crack.normal, edge.0, face.normal
                ));
            }
            let side = usize::from(side > 0.);
            has_faces[side] = true;
            let height = |node: u32| dot(displacement[node as usize], normal);
            let level = 0.5 * (height(edge.0) + height(edge.1));
            let behind = face.corners.iter().filter(|node| !one.contains_key(node));
            opening[side] += behind
                .map(|node| (height(*node) - level).abs())
                .sum::<f64>();
        }
    }
    let mut wished = None;
    if let Some(growth) = &crack.growth {
        if growth.len() != crack.front.len() {
            return Err("There must be one direction of growth for each node.".into());
        }
        for (node, growth) in crack.front.iter().zip(growth) {
            let Some(own) = one.get(node) else { continue };
            let edge = front.iter().find(|((a, b), _)| a == own || b == own);
            let edge = edge.expect("every corner of the front has an edge").0;
            let is_left = dot(*growth, to_left(edge)) > 0.;
            if *wished.get_or_insert(is_left) != is_left {
                return Err(format!(
                    "The direction of growth changes sides at node {node} of the front."
                ));
            }
        }
    }
    if crack.is_half {
        let is_left = wished.unwrap_or(opening[1] < opening[0]);
        let (ahead, behind) = (
            opening[usize::from(is_left)],
            opening[usize::from(!is_left)],
        );
        if ahead > MOST_HELD_LIFT * behind || (wished.is_none() && behind == 0.) {
            return Err(
                "The symmetry plane is not held ahead of the crack: neither side of the front keeps \
                 its place along the normal. Without a load, give the direction of growth."
                    .into(),
            );
        }
        return Ok(is_left);
    }
    match has_faces {
        [true, true] => Err("The crack changes from one side of the front to the other.".into()),
        [is_left, _] if wished.is_some_and(|wished| wished != is_left) => {
            Err("The direction of growth points into the open crack.".into())
        }
        [is_left, _] => Ok(is_left),
    }
}

impl Front {
    /// `displacement` tells the open side of a half model from the side that still holds.
    pub fn find(
        body: &Body,
        crack: &Crack,
        rings: usize,
        displacement: &[Vector],
    ) -> Result<Self, String> {
        let place = |node: u32| body.places[node as usize];
        if let Some(node) = crack
            .front
            .iter()
            .find(|n| **n as usize >= body.places.len())
        {
            return Err(format!("The mesh has no node {node}."));
        }
        let mut normal = unit(crack.normal);
        if normal == [0.; 3] || !length(normal).is_finite() {
            return Err("The normal of the crack plane has no length.".into());
        }
        let layers = layers(body, &crack.front, rings);
        let layer_of = |node: &u32| layers.of_node[*node as usize] as usize;
        let first = layers.elements.partition_point(|(.., layer)| *layer == 1);
        let Named {
            nodes,
            one,
            middles,
        } = Named::find(body, &crack.front, &layers.elements[..first])?;
        let mut faces = open_faces(body, &layers.elements, &one);
        // Faces on the outside of the last ring can belong to elements that were not looked at.
        faces.retain(|face| face.corners.iter().any(|node| layer_of(node) < rings));
        let faces = Faces::new(faces);

        let tips = faces.front(body, &nodes, crack.is_half.then_some(normal));
        let (mut order, is_closed) = in_order(&nodes, tips.keys())?;
        let edges = order.iter().zip(order.iter().cycle().skip(1));
        let edges = edges.take(order.len() - usize::from(!is_closed));
        let in_line: Vec<_> = edges
            .map(|(a, b)| ((*a, *b), tips[&pair(*a, *b)]))
            .collect();
        // Into the body of a half model, so that the opening is positive.
        if crack.is_half && dot(in_line[0].1[0].normal, normal) > 0. {
            normal = normal.map(|x| -x);
        }
        // Then the growth is the normal times the way along the front.
        if !grows_left(body, crack, normal, &in_line, &one, displacement)? {
            order.reverse();
        }
        let mut stations = stations(body, &order, is_closed, &middles, &tips, normal);
        let turns = stations
            .windows(2)
            .map(|two| dot(two[0].axes[2], two[1].axes[2]));
        let turns = turns.map(|turn| turn.min(1.).acos());
        let (turn, all_turns) = turns.fold((0_f64, 0.), |(most, sum), turn| {
            (most.max(turn), sum + turn)
        });

        let on_crack = faces.on_crack(tips.keys().copied());
        let split = || faces.all.iter().zip(&on_crack);
        let outside = || {
            split()
                .filter(|(_, on_crack)| !**on_crack)
                .map(|(face, _)| face)
        };
        // Where the front leaves the body, it moves within the outer face.
        for station in stations.iter_mut().filter(|station| station.is_end) {
            let outer = outside().filter(|face| {
                face.corners.contains(&station.node)
                    && dot(face.normal, station.axes[2]).abs() > 0.5
            });
            let outer = unit(outer.fold([0.; 3], |sum, face| plus_times(sum, 1., face.normal)));
            if outer == [0.; 3] {
                return Err(format!(
                    "The crack front goes on beyond node {}. Give all its nodes, up to the outside \
                     of the body.",
                    station.node
                ));
            }
            let growth = station.axes[0];
            station.shift = unit(plus_times(growth, -dot(growth, outer), outer));
        }
        measure_areas(&mut stations, body, is_closed, &middles);

        // Places along the front, and what else touches the rings.
        let mut near: HashMap<u32, Near> = layers
            .elements
            .iter()
            .flat_map(|(group, element, _)| corners_of(&body.groups[*group], *element))
            .copied()
            .collect::<HashSet<u32>>()
            .into_par_iter()
            .map(|node| {
                let near = nearest(&stations, is_closed, place(node), layer_of(&node));
                (node, near)
            })
            .collect();
        let mut stopped = None;
        let mut fits = rings;
        let mut stop = |layer: usize, reason: &str| {
            if layer < fits {
                fits = layer;
                stopped = Some(format!("Ring {} reaches {reason}.", layer + 1));
            }
        };
        for (edge, at) in &faces.by_edge {
            let [a, b] = at[..] else { continue };
            if on_crack[a]
                && on_crack[b]
                && !tips.contains_key(edge)
                && is_sharp(body, *edge, [&faces.all[a], &faces.all[b]])
            {
                let layer = layer_of(&edge.0).min(layer_of(&edge.1));
                stop(layer, "another end of the crack");
            }
        }
        // In a half model the whole plane of symmetry counts as crack. What moves away from it tells where
        // the crack is open.
        if crack.is_half {
            let on_plane = split().filter(|(_, on_crack)| **on_crack);
            let nodes: HashSet<u32> = on_plane
                .flat_map(|(face, _)| face.corners.iter().copied())
                .collect();
            let lifts = nodes.iter().map(|node| {
                let near = &near[node];
                let station = &stations[near.segment];
                let way = minus(place(*node), place_on_front(&stations, near));
                let [own, tip] = [*node, station.node].map(|node| displacement[node as usize]);
                let lift = dot(minus(own, tip), normal).abs();
                (near.layer, dot(way, station.axes[0]) > 0., lift)
            });
            let lifts: Vec<(usize, bool, f64)> = lifts.collect();
            let behind = lifts
                .iter()
                .filter(|(layer, ahead, _)| *layer == 1 && !ahead);
            let least = MOST_HELD_LIFT * behind.fold(0_f64, |most, (.., lift)| most.max(*lift));
            for (layer, is_ahead, lift) in lifts {
                if layer > 0 && !is_ahead && lift < least {
                    stop(
                        layer,
                        "a place where the crack is shut, or another end of it",
                    );
                } else if layer > 1 && is_ahead && lift > least {
                    stop(layer - 1, "another crack in the symmetry plane");
                }
            }
        }
        let mut outer_faces: HashMap<usize, Vec<usize>> = HashMap::new();
        for face in outside() {
            let along = stations[near[&face.corners[0]].segment].axes[2];
            if dot(face.normal, along).abs() > 0.5 {
                outer_faces.entry(face.of.0).or_default().push(face.of.1);
                for node in &face.corners {
                    let near = near.get_mut(node).expect("a corner of a ring");
                    near.outer = plus_times(near.outer, 1., face.normal);
                }
            } else if let Some(layer) = face.corners.iter().map(layer_of).min() {
                stop(layer, "the outside of the body or another crack");
            }
        }
        let mut reach = vec![0_f64; rings];
        for (node, near) in &mut near {
            near.outer = unit(near.outer);
            if near.layer > 0 {
                let reach = &mut reach[near.layer - 1];
                *reach = reach.max(length(minus(place(*node), place_on_front(&stations, near))));
            }
        }
        let radius = stations
            .iter()
            .fold(f64::INFINITY, |least, s| least.min(s.radius));
        if let Some(layer) = reach.iter().position(|reach| *reach > radius) {
            stop(layer, "beyond the radius of the front");
        }
        reach.truncate(fits);
        if fits == 0 {
            return Err(
                "No ring of elements fits around the front: it is too close to the outside of the \
                 body or to another crack, or it is curved within one element."
                    .into(),
            );
        }

        let mut bend = 0_f64;
        let (mut above, mut below, mut held) = (HashSet::new(), HashSet::new(), HashSet::new());
        for (face, _) in split().filter(|(_, on_crack)| **on_crack) {
            for node in &face.corners {
                let near = near[node];
                if near.layer == 0 || near.layer > fits {
                    continue;
                }
                let station = &stations[near.segment];
                let way = minus(place(*node), place_on_front(&stations, &near));
                bend = bend.max(dot(way, station.axes[1]).abs() / length(way));
                if crack.is_half && dot(way, station.axes[0]) > 0. {
                    held.insert(*node);
                } else if crack.is_half || dot(face.normal, station.axes[1]) < 0. {
                    above.insert(*node);
                } else {
                    below.insert(*node);
                }
            }
        }
        if crack.is_half {
            held.extend(&crack.front);
        }
        let pairs = match crack.is_half {
            true => above.iter().map(|node| (*node, *node)).collect(),
            false => at_one_place(body, &stations, &near, &above, &below),
        };
        let pairs = pairs.into_iter().map(|(above, below)| Pair {
            above,
            below,
            place: place(above),
            near: near[&above],
        });
        let mut pairs: Vec<Pair> = pairs.collect();
        pairs.sort_by_key(|pair| pair.above);

        let in_rings = layers
            .elements
            .iter()
            .take_while(|(.., layer)| *layer <= fits);
        let members = in_rings
            .enumerate()
            .map(|(at, (group, element, layer))| Member {
                group: *group,
                element: *element,
                layer: *layer,
                corners: corners_of(&body.groups[*group], *element)
                    .iter()
                    .map(|node| near[node])
                    .collect(),
                outer_faces: outer_faces.remove(&at).unwrap_or_default(),
            });
        Ok(Self {
            members: members.collect(),
            stations,
            is_closed,
            pairs,
            held,
            reach,
            stopped,
            bend,
            turn,
            all_turns,
        })
    }
}

/// What the mesh alone shows about a front, before any field is read.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// The corner nodes in the order of the front.
    pub nodes: Vec<u32>,
    pub is_closed: bool,
    pub length: f64,
    /// Two faces of the mesh lie back to back and end at the front. Otherwise the front lies in a flat
    /// outer face, as in a half model, and only somebody who knows the model can say what it is.
    pub is_sharp: bool,
    /// Of the faces at the front, with its largest component positive. `None` when they do not lie in
    /// one plane.
    pub normal: Option<Vector>,
    /// In the middle of the front. A half model does not show it.
    pub growth: Option<Vector>,
}

/// The elements at some nodes, and those of their faces that belong to one element only.
fn faces_at(body: &Body, nodes: &[u32], one: &HashMap<u32, u32>) -> Faces {
    let layers = layers(body, nodes, 1);
    let mut faces = open_faces(body, &layers.elements, one);
    // Other faces can belong to elements that were not looked at.
    let is_at = |node: &u32| layers.of_node[*node as usize] == 0;
    faces.retain(|face| face.corners.iter().any(is_at));
    Faces::new(faces)
}

impl Seen {
    /// `body` needs the elements that have one of the nodes.
    pub fn find(body: &Body, front: &[u32]) -> Result<Self, String> {
        let layers = layers(body, front, 1);
        let Named {
            nodes,
            one,
            middles,
        } = Named::find(body, front, &layers.elements)?;
        let faces = faces_at(body, front, &one);
        let mut tips = faces.front(body, &nodes, None);
        let is_sharp = !tips.is_empty();
        if !is_sharp {
            if let Some(normal) = faces.flat(&nodes) {
                tips = faces.front(body, &nodes, Some(normal));
            }
        }
        let (order, is_closed) = in_order(&nodes, tips.keys())?;
        let place = |node: u32| body.places[node as usize];
        let edges = order.iter().zip(order.iter().cycle().skip(1));
        let edges = edges.take(order.len() - usize::from(!is_closed));
        let edges: Vec<(u32, u32)> = edges.map(|(a, b)| pair(*a, *b)).collect();
        let length = edges.iter().map(|edge| {
            let way = |a, b| length(minus(place(b), place(a)));
            match middles.get(edge) {
                Some(middle) => way(edge.0, *middle) + way(*middle, edge.1),
                None => way(edge.0, edge.1),
            }
        });
        let normals = edges.iter().flat_map(|edge| tips[edge]);
        let normals: Vec<Vector> = normals.map(|face| face.normal).collect();
        let sum = normals.iter().fold([0.; 3], |sum, normal| {
            plus_times(sum, dot(*normal, normals[0]).signum(), *normal)
        });
        let largest = sum.into_iter().max_by(|a, b| a.abs().total_cmp(&b.abs()));
        let normal = unit(times(largest.map_or(1., f64::signum), sum));
        let is_plane = normals.iter().all(|own| dot(*own, normal).abs() > PARALLEL);
        let middle = edges[edges.len() / 2];
        Ok(Self {
            is_closed,
            length: length.sum(),
            is_sharp,
            // Zero is not written with a sign.
            normal: is_plane.then(|| normal.map(|x| x + 0.)),
            growth: is_sharp.then(|| into_face(body, middle, tips[&middle][0]).map(|x| 0. - x)),
            nodes: order,
        })
    }
}

/// The nodes at which a face of a sharp crack ends inside of the body. `face` has the nodes of one of its
/// two faces, of both, or of the whole plane.
pub fn end_of_face(body: &Body, face: &[u32]) -> Result<Vec<u32>, String> {
    let faces = faces_at(body, face, &HashMap::new());
    let chosen: HashSet<u32> = face.iter().copied().collect();
    let is_end = |(edge, at): &(&(u32, u32), &Vec<usize>)| match at[..] {
        [a, b] => {
            chosen.contains(&edge.0)
                && chosen.contains(&edge.1)
                && is_sharp(body, **edge, [&faces.all[a], &faces.all[b]])
        }
        _ => false,
    };
    let ends = faces.by_edge.iter().filter(is_end).map(|(edge, _)| *edge);
    let mut beside: HashMap<u32, Vec<u32>> = HashMap::new();
    for (a, b) in ends {
        beside.entry(a).or_default().push(b);
        beside.entry(b).or_default().push(a);
    }
    let mut all: Vec<u32> = beside.keys().copied().collect();
    all.sort_unstable();
    let Some(first) = all.first() else {
        return Err(
            "No sharp crack ends in the chosen face: nowhere do two faces of the mesh lie on each \
             other and end at an edge between chosen nodes. In a half model choose the nodes of the \
             front itself."
                .into(),
        );
    };
    let (mut found, mut open) = (HashSet::from([*first]), vec![*first]);
    while let Some(node) = open.pop() {
        open.extend(beside[&node].iter().filter(|next| found.insert(**next)));
    }
    if let Some(other) = all.iter().find(|node| !found.contains(node)) {
        return Err(format!(
            "The chosen face has more than one crack front: one at node {first} and another at node \
             {other}. Choose the nodes of one of them."
        ));
    }
    Ok(all)
}

/// Places and axes. The way along the front at a station is that of the parabola through it and its
/// neighbours.
fn stations(
    body: &Body,
    order: &[u32],
    is_closed: bool,
    middles: &HashMap<(u32, u32), u32>,
    tips: &HashMap<(u32, u32), [&Face; 2]>,
    normal: Vector,
) -> Vec<Station> {
    let count = order.len();
    let place = |at: usize| body.places[order[at % count] as usize];
    let edges = if is_closed { count } else { count - 1 };
    let ways: Vec<Vector> = (0..edges)
        .map(|at| minus(place(at + 1), place(at)))
        .collect();
    let slope = |edge: usize| unit(ways[edge]);
    // Between two edges: the way along the front, and how it bends.
    let between = |before: usize, after: usize| {
        let [a, b] = [before, after].map(|edge| length(ways[edge]));
        let way = plus_times(
            slope(before).map(|x| x * b / (a + b)),
            a / (a + b),
            slope(after),
        );
        let bend = minus(slope(after), slope(before)).map(|x| 2. * x / (a + b));
        (way, length(bend))
    };
    let mut along = 0.;
    let each = (0..count).map(|at| {
        let (before, after) = match is_closed {
            true => ((at + count - 1) % count, at),
            false => (at.saturating_sub(1), at.min(edges - 1)),
        };
        let (way, bend) = if before != after {
            between(before, after)
        } else if edges == 1 {
            (slope(0), 0.)
        } else {
            // At an end the parabola goes on from the next station.
            let (next, bend) = if at == 0 {
                between(0, 1)
            } else {
                between(edges - 2, edges - 1)
            };
            (minus(slope(before).map(|x| 2. * x), next), bend)
        };
        let way = unit(way);
        let faces = [before, after]
            .into_iter()
            .flat_map(|edge| tips[&pair(order[edge], order[(edge + 1) % count])]);
        let own = faces.fold([0.; 3], |sum, face| {
            plus_times(sum, dot(face.normal, normal).signum(), face.normal)
        });
        let own = unit(plus_times(own, -dot(own, way), way));
        let growth = cross(own, way);
        let station = Station {
            node: order[at],
            place: place(at),
            axes: [growth, own, way],
            shift: growth,
            area: 0.,
            along,
            is_end: !is_closed && (at == 0 || at == count - 1),
            radius: 1. / bend,
        };
        if at < edges {
            let middle = middles.get(&pair(order[at], order[(at + 1) % count]));
            along += match middle.map(|node| body.places[*node as usize]) {
                Some(middle) => {
                    length(minus(middle, place(at))) + length(minus(place(at + 1), middle))
                }
                None => length(ways[at]),
            };
        }
        station
    });
    each.collect()
}

/// The integral along the front of the weight of each station times the way across its shift.
fn measure_areas(
    stations: &mut [Station],
    body: &Body,
    is_closed: bool,
    middles: &HashMap<(u32, u32), u32>,
) {
    let count = stations.len();
    for a in 0..if is_closed { count } else { count - 1 } {
        let b = (a + 1) % count;
        let [from, to] = [a, b].map(|at| stations[at].place);
        let half = minus(to, from).map(|x| 0.5 * x);
        // An edge with a node in the middle is a parabola.
        let bend = match middles.get(&pair(stations[a].node, stations[b].node)) {
            Some(node) => plus_times(plus_times(from, 1., to), -2., body.places[*node as usize]),
            None => [0.; 3],
        };
        for (at, sign) in [(a, -1. / 3.), (b, 1. / 3.)] {
            let station = &mut stations[at];
            let way = plus_times(half, sign, bend);
            station.area += dot(cross(way, station.shift), station.axes[1]);
        }
    }
}

/// The place on the front that a node belongs to: between the planes across the front at two
/// neighbouring stations.
fn nearest(stations: &[Station], is_closed: bool, place: Vector, layer: usize) -> Near {
    let count = stations.len();
    let segments = if is_closed { count } else { count - 1 };
    let far = |station: &Station| length(minus(place, station.place));
    let ahead = |station: &Station| dot(minus(place, station.place), station.axes[2]);
    let closer = |a: &(f64, usize, f64), b: &(f64, usize, f64)| a.0.total_cmp(&b.0);
    let (to_station, station) = (stations.iter().map(far).zip(0..))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("a front has stations");
    let between = (0..segments).filter_map(|segment| {
        let (a, b) = (&stations[segment], &stations[(segment + 1) % count]);
        let (from, to) = (ahead(a), ahead(b));
        let part = from / (from - to);
        let on_front = plus_times(a.place, part, minus(b.place, a.place));
        (from >= 0. && to <= 0. && from > to)
            .then(|| (length(minus(place, on_front)), segment, part))
    });
    let (segment, part) = match between.min_by(closer) {
        // The planes of another part of a bent front can hold the node too.
        Some((distance, segment, part)) if distance <= 1.1 * to_station => (segment, part),
        _ if station == segments => (station - 1, 1.),
        _ => (station, 0.),
    };
    Near {
        layer,
        segment,
        part,
        outer: [0.; 3],
    }
}

pub fn place_on_front(stations: &[Station], near: &Near) -> Vector {
    let a = stations[near.segment].place;
    let b = stations[(near.segment + 1) % stations.len()].place;
    plus_times(a, near.part, minus(b, a))
}

/// Nodes of the two faces of the crack that were at one place. Where the faces have different
/// meshes there are none.
fn at_one_place(
    body: &Body,
    stations: &[Station],
    near: &HashMap<u32, Near>,
    above: &HashSet<u32>,
    below: &HashSet<u32>,
) -> Vec<(u32, u32)> {
    let mut by_segment: HashMap<usize, Vec<u32>> = HashMap::new();
    for node in below {
        by_segment
            .entry(near[node].segment)
            .or_default()
            .push(*node);
    }
    let count = stations.len();
    let place = |node: u32| body.places[node as usize];
    let find = |node: &u32| {
        let near = near[node];
        let to_front = length(minus(place(*node), place_on_front(stations, &near)));
        let around = [count - 1, 0, 1].map(|by| (near.segment + by) % count);
        let others = around.iter().filter_map(|segment| by_segment.get(segment));
        let other = others
            .flatten()
            .map(|other| (length(minus(place(*node), place(*other))), *other))
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        (other.0 < 0.01 * to_front).then_some((*node, other.1))
    };
    above.iter().filter_map(find).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars in a row along z, each with nodes of its own, so that every place between two has 2 nodes.
    fn bars(count: u32) -> Body {
        let element = crate::elements::Element::of(12).unwrap();
        let corners = element.nodes.iter().map(|at| at.map(|x| 0.5 + 0.5 * x));
        let corners: Vec<Vector> = corners.collect();
        let places = (0..count).flat_map(|bar| {
            let up = move |[x, y, z]: &Vector| [*x, *y, z + f64::from(bar)];
            corners.iter().map(up).collect::<Vec<_>>()
        });
        Body {
            places: places.collect(),
            groups: vec![Group {
                element,
                rule: crate::elements::Rule::of(12, 8, None).unwrap(),
                nodes: (0..8 * count).collect(),
                numbers: (0..count).collect(),
            }],
        }
    }

    /// Nodes at one place count as one, also when rounding has moved them, and a large selection does
    /// not take a time that grows with its square.
    #[test]
    fn nodes_at_one_place_are_found_among_many() {
        let count = 12_000;
        let mut body = bars(count);
        for (at, place) in body.places.iter_mut().enumerate() {
            place[2] += [-5e-5, 0., 5e-5][at % 3];
        }
        let all: Vec<u32> = (0..8 * count).collect();
        let around: Vec<_> = (0..count as usize).map(|at| (0, at, 1)).collect();
        let start = std::time::Instant::now();
        let named = Named::find(&body, &all, &around).unwrap();
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
        // Rounding of 1.2e-3 at the far end, and nearly none at the first place.
        let far = &body.places[named.one[&(8 * count - 1)] as usize];
        assert!((far[2] - f64::from(count)).abs() < 1e-3);
        let one = |node: u32| named.one[&node];
        for bar in count - 100..count {
            for (below, above) in (0..4).zip(4..8) {
                assert_eq!(one(8 * bar + below), one(8 * (bar - 1) + above));
            }
        }
        assert_ne!(one(8), one(4));
    }

    /// A front like a U. A node just beyond its first end lies between the planes of its other arm.
    #[test]
    fn a_node_beyond_an_end_does_not_go_to_another_part_of_the_front() {
        let station = |place: Vector, way: Vector| Station {
            node: 0,
            place,
            axes: [[0.; 3], [0.; 3], way],
            shift: [0.; 3],
            area: 0.,
            along: 0.,
            is_end: false,
            radius: f64::INFINITY,
        };
        let front = |wide: f64| {
            [
                station([0., 0., 0.], [0., 0., 1.]),
                station([0., 0., 1.], [0., 0., 1.]),
                station([wide, 0., 1.], [0., 0., -1.]),
                station([wide, 0., -1.], [0., 0., -1.]),
            ]
        };
        let near = nearest(&front(5.), false, [0.3, 0., -0.4], 1);
        assert_eq!((near.segment, near.part), (0, 0.));
        // The other arm is 0.54 away, and the end 0.5.
        let near = nearest(&front(0.84), false, [0.3, 0., -0.4], 1);
        assert_eq!((near.segment, near.part), (2, 0.7));
        let near = nearest(&front(0.86), false, [0.3, 0., -0.4], 1);
        assert_eq!((near.segment, near.part), (0, 0.));
    }
}
