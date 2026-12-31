//! How far the size of the elements at a crack front spoils J.
//!
//! Elements that do not know the steep field at a front are too stiff there, and the body acts as if the
//! crack were shorter by a part of an element. That part is nearly the same for all bodies, and it is
//! known here from solver runs with known solutions. J changes with the length of the crack by about
//! `1 / crack + 2 / room` of itself for each length, where `room` is what is left ahead of the front. So
//! the size of the elements at the front, the crack and the room tell how much of J is missing, without a
//! second mesh.
//!
//! It is an estimate. The numbers below were fitted to those runs, in which the error was from 0.55 to 1.55
//! times it. In 15 plates with an edge crack that had no part in the fit, from another program, it was from
//! 0.8 to 1.2 times it: 8 nodes, 2 to 64 elements along a crack over 0.1 to 0.8 of the width. The
//! number for quadratic elements has no such check with runs of its own kind.
//!
//! The crack is measured from its front to its mouth. One that ends at a second front in the body acts as
//! two cracks of half its length.

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

use super::body::{dot, length, minus, Vector};
use super::compared::is_element;
use super::fracture::Fracture;
use super::inputs::Inputs;
use super::values::for_each_element;
use crate::elements::Element;

/// The front seems to lie this part of an element back, for hexahedra with 8 nodes and 8 points.
const LINEAR: f64 = 0.29;
/// For hexahedra with 20 nodes and tetrahedra with 10.
const QUADRATIC: f64 = 0.10;
/// Places along the front from which the crack and the room are measured.
const MOST_PLACES: usize = 200;
const MOST_WAYS: usize = 16;
/// The room is that within 20 degrees of the way in which the crack grows.
const AHEAD: f64 = 0.94;
/// A node in the middle of an edge may lie off its middle by this part of the edge. A quarter point
/// element has it at a quarter, which gives the element the steep field.
const OFF_MIDDLE: f64 = 0.1;
/// Nodes nearer to each other than this part of an element are at one place.
const ONE_PLACE: f64 = 1e-3;
/// In a half model a node that opens by less than this part of the largest opening is not on the crack.
const CLOSED: f64 = 1e-3;

/// Lengths in the units of the mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sizes {
    /// The largest distance of a crack face from the front, or half of it between two fronts.
    crack: f64,
    /// From the front to the end of the body, where it is least.
    room: f64,
}

/// A crack in a step.
pub struct Seen<'a> {
    /// Of all nodes.
    pub places: &'a [Vector],
    pub displacement: &'a [Vector],
    pub found: &'a Fracture,
    pub is_half: bool,
}

/// The inner error says why nothing is known.
type Known<T> = Result<T, &'static str>;

/// The part of J that is missing. Nothing is known for elements or numbers of integration `points` that no
/// such run had, and for cracks whose length cannot be told.
pub fn missing(inputs: &Inputs, seen: &Seen, points: usize) -> Result<Known<f64>, String> {
    let mut parts = inputs.mesh.cells.iter().map(|cells| {
        let is_known = is_element(cells.vtk_type, points);
        is_known.then_some(match cells.vtk_type {
            12 => LINEAR,
            _ => QUADRATIC,
        })
    });
    let first = parts.next().flatten();
    let Some(part) = first.filter(|_| parts.all(|other| other == first)) else {
        return Ok(Err("no known solution was compared with these elements"));
    };
    let sizes = sizes(inputs, seen)?;
    // The far corner of an element in the first ring is as far as the diagonal of its section.
    let size = seen.found.reach[0] / 2_f64.sqrt();
    Ok(sizes.map(|Sizes { crack, room }| part * size * (1. / crack + 2. / room)))
}

/// What is special about the elements at the front. Their error is another one than that of plain elements.
pub fn special(
    inputs: &Inputs,
    places: &[Vector],
    found: &Fracture,
) -> Result<Option<&'static str>, String> {
    let near = ONE_PLACE * found.reach[0];
    let front: HashSet<u32> = found.nodes.iter().map(|node| node.node).collect();
    let kinds = kinds(inputs)?;
    let (mut is_collapsed, mut is_shifted) = (false, false);
    for_each_element(inputs.results, inputs.mesh, |number, nodes| {
        let element = element_of(&kinds, number);
        let corners = &nodes[..element.corners];
        let place = |node: u32| places[node as usize];
        for (n, node) in corners.iter().enumerate() {
            if front.contains(node) {
                let is_there = |other: &u32| length(minus(place(*other), place(*node))) <= near;
                is_collapsed |= corners[n + 1..].iter().chain(&corners[..n]).any(is_there);
                is_shifted |= has_shifted_middle(element, nodes, places, &front);
            }
        }
    })?;
    Ok(match (is_collapsed, is_shifted) {
        (true, _) => Some("the elements at its front are collapsed onto it"),
        (_, true) => Some("the elements at its front have nodes near a quarter of their edges"),
        _ => None,
    })
}

/// `count` of some things or fewer, evenly spread.
fn spread<T>(all: &[T], count: usize) -> Vec<&T> {
    all.iter().step_by(all.len().div_ceil(count)).collect()
}

/// The kinds of the elements, each with the number of the first element after it.
fn kinds(inputs: &Inputs) -> Result<Vec<(usize, &'static Element)>, String> {
    let mut kinds = Vec::new();
    for cells in &inputs.mesh.cells {
        let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
        let count = cells.nodes.shape[0] + kinds.last().map_or(0, |(end, _)| *end);
        kinds.push((count, element));
    }
    Ok(kinds)
}

fn element_of(kinds: &[(usize, &'static Element)], number: usize) -> &'static Element {
    kinds[kinds.partition_point(|(end, _)| *end <= number)].1
}

fn sizes(inputs: &Inputs, seen: &Seen) -> Result<Known<Sizes>, String> {
    let (places, nodes) = (seen.places, &seen.found.nodes);
    let [_, normal, _] = nodes[0].axes;
    let origin = nodes[0].place;
    let height = |a: Vector| dot(minus(a, origin), normal);
    let most = 1e-3 * seen.found.reach[0];
    if !nodes.iter().all(|node| height(node.place).abs() <= most) {
        return Ok(Err("its front does not lie in one plane"));
    }
    let in_plane = places.par_iter().map(|x| height(*x).abs() <= most);
    let in_plane: Vec<bool> = in_plane.collect();
    let front: HashSet<u32> = nodes.iter().map(|node| node.node).collect();
    let kinds = kinds(inputs)?;

    // A face that two elements share is not one of the crack. Each has the side of its element.
    let mut open: HashMap<Vec<u32>, bool> = HashMap::new();
    for_each_element(inputs.results, inputs.mesh, |number, nodes| {
        let element = element_of(&kinds, number);
        let corners = &nodes[..element.corners];
        if corners.iter().filter(|n| in_plane[**n as usize]).count() < 3 {
            return;
        }
        for face in element.faces {
            let mut key: Vec<u32> = face.iter().map(|corner| nodes[*corner as usize]).collect();
            if key.iter().all(|node| in_plane[*node as usize]) {
                key.sort_unstable();
                if open.remove(&key).is_none() {
                    let heights = corners.iter().map(|node| height(places[*node as usize]));
                    open.insert(key, heights.sum::<f64>() > 0.);
                }
            }
        }
    })?;

    // The crack ends at nodes that both of its faces have, or that the plane of symmetry holds.
    let is_end: Box<dyn Fn(u32) -> bool> = match seen.is_half {
        true => {
            let way = |node: u32| dot(seen.displacement[node as usize], normal);
            let at_front = nodes.iter().map(|node| way(node.node)).sum::<f64>();
            let at_front = at_front / nodes.len() as f64;
            let opening = move |node: u32| (way(node) - at_front).abs();
            let all = open.keys().flatten().map(|node| opening(*node));
            let least = CLOSED * all.fold(0., f64::max);
            Box::new(move |node| opening(node) <= least)
        }
        false => {
            let mut sides: HashMap<u32, [bool; 2]> = HashMap::new();
            for (face, is_above) in &open {
                for node in face {
                    sides.entry(*node).or_default()[usize::from(*is_above)] = true;
                }
            }
            Box::new(move |node| sides.get(&node) == Some(&[true; 2]))
        }
    };
    // Those between ends only are the part of the plane of symmetry ahead of a crack.
    let faces = open.into_keys();
    let faces: Vec<Vec<u32>> = faces
        .filter(|face| !seen.is_half || !face.iter().all(|node| is_end(*node)))
        .collect();
    let crack = joined(&faces, &front);
    let is_other = |node: &u32| !front.contains(node) && is_end(*node);
    let has_other = crack.iter().any(is_other);
    let mut touching = faces.iter().filter(|face| face.iter().any(is_other));
    if touching.any(|face| face.iter().any(|node| front.contains(node))) {
        return Ok(Err("another part of its front meets the chosen one"));
    }

    let stations: Vec<_> = nodes.iter().collect();
    let distance = |node: &u32| {
        let near = spread(&stations, MOST_PLACES).into_iter();
        let near = near.map(|station| length(minus(places[*node as usize], station.place)));
        near.fold(f64::INFINITY, f64::min)
    };
    let crack: Vec<u32> = crack.into_iter().collect();
    let crack = crack.par_iter().map(distance).reduce(|| 0., f64::max);
    let crack = if has_other { 0.5 * crack } else { crack };
    let rooms = spread(&stations, MOST_WAYS).into_iter().map(|station| {
        let ahead = places.par_iter().map(|place| {
            let way = minus(*place, station.place);
            let ahead = dot(way, station.axes[0]);
            if ahead > AHEAD * length(way) {
                ahead
            } else {
                0.
            }
        });
        ahead.reduce(|| 0., f64::max)
    });
    let room = rooms.fold(f64::INFINITY, f64::min);
    Ok(match crack > 0. && room > 0. {
        true => Ok(Sizes { crack, room }),
        false => Err("the length of the crack is not found"),
    })
}

/// The nodes of the faces that hang together with the front.
fn joined(faces: &[Vec<u32>], front: &HashSet<u32>) -> HashSet<u32> {
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (number, face) in faces.iter().enumerate() {
        face.iter()
            .for_each(|node| at.entry(*node).or_default().push(number));
    }
    let mut known = front.clone();
    let mut new: Vec<u32> = front.iter().copied().collect();
    while let Some(node) = new.pop() {
        for face in at.remove(&node).into_iter().flatten() {
            new.extend(faces[face].iter().filter(|node| known.insert(**node)));
        }
    }
    known
}

/// An edge that leads away from the front has its middle node somewhere else.
fn has_shifted_middle(
    element: &Element,
    nodes: &[u32],
    places: &[Vector],
    front: &HashSet<u32>,
) -> bool {
    let place = |at: usize| places[nodes[at] as usize];
    let ends = super::fracture::ends_of_edges(element);
    (element.corners..).zip(ends).any(|(middle, [a, b])| {
        let is_away = front.contains(&nodes[a]) != front.contains(&nodes[b]);
        let parts = [a, b].map(|end| length(minus(place(middle), place(end))));
        is_away && (parts[0] - parts[1]).abs() > 2. * OFF_MIDDLE * (parts[0] + parts[1])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_with_quarter_points_is_known_by_its_middle_nodes() {
        let element = Element::of(25).unwrap();
        // The front is the edge between the corners 0 and 4.
        let front = HashSet::from([0, 4]);
        let nodes: Vec<u32> = (0..20).collect();
        let mut places = element.nodes.to_vec();
        assert!(!has_shifted_middle(element, &nodes, &places, &front));
        // The middle of the edge from corner 0 to corner 1.
        assert_eq!(places[8], [0., -1., -1.]);
        places[8][0] = -0.1;
        assert!(!has_shifted_middle(element, &nodes, &places, &front));
        places[8][0] = -0.5;
        assert!(has_shifted_middle(element, &nodes, &places, &front));
        // One that does not lead to the front says nothing.
        assert!(!has_shifted_middle(
            element,
            &nodes,
            &places,
            &HashSet::from([2, 6])
        ));
    }
}
