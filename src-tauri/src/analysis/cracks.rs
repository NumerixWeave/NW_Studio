//! Cracks in one step: connected elements where a field is beyond a limit, or which the run has taken
//! out, as far as they are long enough. All others are spread damage.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::body::{dot, length, mean, minus, Vector};
use super::paths::{GoOn, Longest, Paths, Tip};
use super::solid::{outward, By, Solid};
use super::values::{for_each_element, for_each_value, Limit, Which};
use crate::view::field::{Over, Reduce};
use crate::view::index::{Results, Shape};
use crate::view::surface::{MOST_FACES, NONE};

/// Elements of one group. The ways through more take minutes in each step.
const MOST_IN_GROUP: usize = 3_000_000;
/// Edge of the pieces of a crack that count as flat, in elements. Smaller ones would see the steps of
/// the elements as part of the area, larger ones would cut the corners of a curved crack.
const PIECE: f64 = 6.0;
/// A crack has a mean plane when this share of its area looks along the normal: all of it in a flat
/// crack, 0.8 along a quarter of a circle, half along a half one, and a third in a ball.
const FLAT: f64 = 0.75;
/// A piece has more than one sheet when half of the area of its faces is so many times that of its
/// largest section.
const SHEETS: f64 = 1.5;
/// An outer face is a side of the crack, not its rim, when the cosine between both normals is larger.
const ALONG: f64 = 0.7;
/// The smaller parts must have this share of the volume together with others that are connected with
/// them, for a crack to cut the part in two.
const SHARE_CUT: f64 = 0.01;

/// Which integration points, or nodes, of an element must be beyond the limit.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Points {
    Any,
    Mean,
    All,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Damage {
    /// Elements that the run has taken out.
    Eroded,
    /// Where the raw value of a field is beyond a limit. Eroded elements count too.
    Value {
        field: String,
        reduce: Reduce,
        is_above: bool,
        limit: f64,
        /// A second limit, which shows how much the results depend on the first.
        #[serde(default)]
        other: Option<f64>,
        points: Points,
    },
}

/// What is taken out before the parts that are left are counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Without {
    /// All cracks, and all eroded elements.
    #[default]
    Cracks,
    Eroded,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Asked {
    pub damage: Damage,
    /// A crack goes through at least so many elements along its length.
    pub least: usize,
    #[serde(default)]
    pub by: By,
    #[serde(default)]
    pub without: Without,
}

impl Asked {
    pub fn limits(&self) -> (f64, Option<f64>) {
        match self.damage {
            Damage::Eroded => (f64::NAN, None),
            Damage::Value { limit, other, .. } => (limit, other),
        }
    }

    pub fn check(&self) -> Result<(), String> {
        let (limit, other) = self.limits();
        if self.least == 0 {
            return Err("A crack needs a shortest length of one element or more.".into());
        }
        if self.damage != Damage::Eroded && !limit.is_finite()
            || other.is_some_and(|other| !other.is_finite())
        {
            return Err("The limit must be a number.".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Crack {
    /// Its lowest element, which names it within a step.
    pub element: u32,
    pub elements: usize,
    /// Elements along its length.
    pub along: usize,
    /// The way that its place in the list goes by, also when that is not its length.
    #[serde(skip)]
    pub way: f64,
    /// `None` when it closes on itself.
    pub length: Option<f64>,
    /// `None` when it has a loop.
    pub with_branches: Option<f64>,
    pub area: f64,
    pub volume: Option<f64>,
    /// Volume by area.
    pub thickness: Option<f64>,
    /// The lowest and the highest coordinates of its corners.
    pub ends: [Vector; 2],
    pub middle: Vector,
    /// Across the crack. `None` when it has no such direction, as a ball has none.
    pub normal: Option<Vector>,
    /// Along its largest extent, unless it is as wide as long.
    pub direction: Option<Vector>,
    /// The farthest that the middle of an element lies from the mean plane.
    pub off_plane: Option<f64>,
    pub tips: Vec<Tip>,
    /// Names of the sides of the part that it touches.
    pub touches: Vec<String>,
    /// Without it, the part falls in two or more.
    pub cuts: bool,
}

impl Crack {
    /// Length by thickness. A ball or a cube has about 3.
    pub fn slenderness(&self) -> Option<f64> {
        (self.length.zip(self.thickness)).map(|(length, thickness)| length / thickness)
    }

    /// What one has to know about its numbers.
    pub fn doubts(&self) -> Vec<&'static str> {
        let mut doubts = Vec::new();
        if self.length.is_none() {
            doubts.push(
                "A crack closes on itself, as a ring around a bar does. It has no length and no tips \
                 here. Take its area.",
            );
        } else if self.with_branches.is_none() {
            doubts.push(
                "A crack has a loop, or a hole that is not damaged. Its length takes one side of it, \
                 and there is no length with branches.",
            );
        }
        if self.area == 0.0 {
            doubts
                .push("Nothing is left around a crack, so its area is not known and stands as 0.");
        }
        doubts
    }
}

/// Damage that is not a crack, because it is not connected over a long enough way.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Spread {
    /// Connected groups.
    pub spots: usize,
    pub elements: usize,
    pub volume: Option<f64>,
    /// Of the volume of the part before any erosion.
    pub share: Option<f64>,
    /// Elements in the largest spot.
    pub largest: usize,
}

/// What is left of the part, in connected pieces.
#[derive(Debug, Clone, Default)]
pub struct Parts {
    /// The lowest element of the piece for each element that is left, else `NONE`.
    pub label: Vec<u32>,
    /// Lowest element, number of elements and volume of each piece, the largest first.
    pub list: Vec<(u32, usize, Option<f64>)>,
}

/// All that was found in a step.
pub struct Cracks {
    /// The longest first.
    pub cracks: Vec<Crack>,
    /// The elements of each crack, which rise.
    pub members: Vec<Vec<u32>>,
    /// For each element the place of its crack in the list, else `NONE`.
    pub crack_of: Vec<u32>,
    pub spread: Spread,
    /// What one has to know about all of them together.
    pub doubts: Vec<&'static str>,
    /// Faces between a crack and the rest, or on the outside: crack and number of the face.
    pub faces: Vec<(u32, u32)>,
    pub parts: Parts,
}

/// One number for each element, or `None` when only erosion counts.
pub fn amounts(results: &Results, step: u64, damage: &Damage) -> Result<Option<Vec<f32>>, String> {
    let Damage::Value {
        field,
        reduce,
        is_above,
        points,
        ..
    } = damage
    else {
        return Ok(None);
    };
    let over = match (points, is_above) {
        (Points::Mean, _) => Over::Mean,
        (Points::Any, true) | (Points::All, false) => Over::Largest,
        (Points::Any, false) | (Points::All, true) => Over::Smallest,
    };
    of_elements(results, step, field, *reduce, over).map(Some)
}

/// The number of each element, also for a field at nodes. A node without a number leaves its elements
/// without one.
pub fn of_elements(
    results: &Results,
    step: u64,
    field: &str,
    reduce: Reduce,
    over: Over,
) -> Result<Vec<f32>, String> {
    let mut values = Vec::new();
    let all = &Which::All;
    for_each_value(results, step, field, (reduce, over), all, |_, x| {
        values.push(x as f32);
    })?;
    let mesh = match &results.shape {
        Shape::Mesh(mesh) if results.is_at_nodes(step, field)? => mesh,
        _ => return Ok(values),
    };
    let mut numbers = Vec::with_capacity(mesh.element_count());
    for_each_element(results, mesh, |_, nodes| {
        let own = || nodes.iter().map(|node| values[*node as usize]);
        numbers.push(match over {
            _ if own().any(f32::is_nan) => f32::NAN,
            Over::Mean => own().sum::<f32>() / nodes.len() as f32,
            Over::Largest => own().fold(f32::MIN, f32::max),
            Over::Smallest => own().fold(f32::MAX, f32::min),
        });
    })?;
    Ok(numbers)
}

/// The elements that count as damaged. What is gone stays, whatever the field has there. A value that
/// equals the limit is not beyond it, see [`Limit`].
pub fn beyond(
    results: &Results,
    step: u64,
    damage: &Damage,
    amounts: Option<&[f32]>,
    limit: f64,
    gone: &[bool],
) -> Result<Vec<bool>, String> {
    let (
        Damage::Value {
            field, is_above, ..
        },
        Some(amounts),
    ) = (damage, amounts)
    else {
        return Ok(gone.to_vec());
    };
    let limit = Limit::new(limit, results.field(step, field)?);
    let is_beyond = |x: f64| match is_above {
        true => limit.is_exceeded_by(x),
        false => limit.is_above(x),
    };
    Ok((amounts.par_iter().zip(gone))
        .map(|(x, is_gone)| *is_gone || is_beyond(f64::from(*x)))
        .collect())
}

/// Adds the eroded elements of a step to those of earlier ones. False when the step does not say which
/// are eroded.
pub fn add_gone(results: &Results, step: u64, gone: &mut [bool]) -> Result<bool, String> {
    let alive = match &results.shape {
        Shape::Mesh(_) => results.alive(step)?,
        Shape::Grid(_) => None,
    };
    for (gone, alive) in gone.iter_mut().zip(alive.iter().flatten()) {
        *gone |= !alive;
    }
    Ok(alive.is_some())
}

/// `go_on` fails when nobody waits for the answer any more. One step of a large mesh can take long.
pub fn find(
    solid: &Solid,
    asked: &Asked,
    marks: &[bool],
    gone: &[bool],
    go_on: GoOn,
) -> Result<Cracks, String> {
    // The elements of a group beside each other.
    let label = solid.groups(marks, asked.by);
    let mut order: Vec<(u32, u32)> = (label.iter().enumerate())
        .filter(|(_, group)| **group != NONE)
        .map(|(element, group)| (*group, element as u32))
        .collect();
    order.par_sort_unstable();
    let groups: Vec<&[(u32, u32)]> = order.chunk_by(|a, b| a.0 == b.0).collect();
    if let Some(large) = groups.iter().find(|group| group.len() > MOST_IN_GROUP) {
        return Err(format!(
            "{} connected elements are beyond the limit. Studio measures cracks of up to \
             {MOST_IN_GROUP} elements. Take another limit.",
            large.len()
        ));
    }
    // A group with too few elements cannot be long enough, so most spots need no search.
    let mut long: Vec<(Vec<u32>, Longest)> = (groups.par_iter())
        .filter(|group| group.len() >= asked.least)
        .map(|group| {
            let members: Vec<u32> = group.iter().map(|(_, element)| *element).collect();
            let longest = Paths::new(solid, &members, go_on)?.longest(asked.least)?;
            Ok((members, longest))
        })
        .filter(|found| !matches!(found, Ok((_, longest)) if longest.elements < asked.least))
        .collect::<Result<_, String>>()?;
    long.sort_by(|a, b| b.1.way.total_cmp(&a.1.way));

    let mut crack_of = vec![NONE; solid.count];
    for (crack, (members, _)) in long.iter().enumerate() {
        for element in members {
            crack_of[*element as usize] = crack as u32;
        }
    }
    let spots = || {
        groups
            .iter()
            .filter(|group| crack_of[group[0].1 as usize] == NONE)
    };
    let in_spots: Vec<u32> = spots()
        .flat_map(|group| group.iter().map(|(_, n)| *n))
        .collect();
    let volume = solid.volume_of(&in_spots).ok();
    let spread = Spread {
        spots: spots().count(),
        elements: in_spots.len(),
        volume,
        share: volume
            .zip(solid.whole().ok())
            .map(|(own, whole)| own / whole),
        largest: spots().map(|group| group.len()).max().unwrap_or(0),
    };

    let is_left = |element: usize| {
        !gone[element] && (asked.without == Without::Eroded || crack_of[element] == NONE)
    };
    let left: Vec<bool> = (0..solid.count).into_par_iter().map(is_left).collect();
    let parts = parts(solid, &left);
    go_on()?;

    // Faces between a crack and what is not in it, with the element on the other side, or `NONE` on
    // the outside of the part.
    let mut around: Vec<(u32, u32, u32)> = Vec::new();
    solid.for_each_pair(|one, other| {
        let [a, b] = [one, other].map(|face| face / MOST_FACES as u32);
        let [in_a, in_b] = [a, b].map(|element| crack_of[element as usize]);
        if in_a != NONE && in_b != in_a {
            around.push((in_a, one, b));
        }
        if in_b != NONE && in_a != in_b {
            around.push((in_b, other, a));
        }
    });
    let mut touched: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); long.len()];
    solid.for_each_outer(|face, side| {
        let crack = crack_of[face as usize / MOST_FACES];
        if crack != NONE {
            around.push((crack, face, NONE));
            touched[crack as usize].insert(side);
        }
    });
    around.par_sort_unstable();
    let cuts = cutting(solid, &parts, &crack_of, long.len(), &around, asked, gone);

    let mut cracks: Vec<Crack> = (long.par_iter().enumerate())
        .map(|(number, (members, longest))| {
            let crack = number as u32;
            let first = around.partition_point(|(other, ..)| *other < crack);
            let end = around.partition_point(|(other, ..)| *other <= crack);
            go_on()?;
            Ok(measure(solid, members, longest, &around[first..end]))
        })
        .collect::<Result<_, String>>()?;
    for (n, crack) in cracks.iter_mut().enumerate() {
        let names = touched[n]
            .iter()
            .map(|side| solid.sides[*side as usize].clone());
        crack.touches = names.collect();
        crack.cuts = cuts[n];
    }
    let mut doubts = Vec::new();
    if asked.by == By::Faces && touch_over_edges(solid, marks, &groups, asked.least) {
        doubts.push(
            "Some cracks or spots touch each other over an edge only. So one inclined crack can be \
             counted as many short ones, or as spread damage. Choose \"an edge or a face\" to join them.",
        );
    }
    let size = |part: &(u32, usize, Option<f64>)| part.2.unwrap_or(part.1 as f64);
    let whole: f64 = parts.list.iter().map(size).sum();
    let is_apart = parts
        .list
        .get(1)
        .is_some_and(|part| size(part) >= SHARE_CUT * whole);
    if is_apart && !cracks.is_empty() && !cuts.contains(&true) {
        doubts.push(
            "The part is in pieces, but no crack cuts it by itself. Several may do so together, or it \
             had pieces before.",
        );
    }
    Ok(Cracks {
        doubts,
        cracks,
        members: long.into_iter().map(|(members, _)| members).collect(),
        crack_of,
        spread,
        faces: (around.iter())
            .map(|(crack, face, _)| (*crack, *face))
            .collect(),
        parts,
    })
}

/// Whether groups that are connected over faces would become clearly larger over edges: by as many
/// elements as the shortest crack has.
fn touch_over_edges(solid: &Solid, marks: &[bool], groups: &[&[(u32, u32)]], least: usize) -> bool {
    if groups.len() < 2 {
        return false;
    }
    let label = solid.groups(marks, By::Edges);
    // All elements, and those of the largest group.
    let mut joined: HashMap<u32, (usize, usize)> = HashMap::new();
    for group in groups {
        let own = joined.entry(label[group[0].1 as usize]).or_default();
        *own = (own.0 + group.len(), own.1.max(group.len()));
    }
    joined.values().any(|(all, largest)| all - largest >= least)
}

fn parts(solid: &Solid, left: &[bool]) -> Parts {
    let label = solid.groups(left, By::Faces);
    let mut found: BTreeMap<u32, (usize, Option<f64>)> = BTreeMap::new();
    let mut first = 0;
    for same in label.chunk_by(|a, b| a == b) {
        let elements = first..first + same.len();
        first = elements.end;
        if same[0] != NONE {
            let volume: Option<f64> = elements.map(|n| solid.volume(n).ok()).sum();
            let all = found.entry(same[0]).or_insert((0, Some(0.0)));
            *all = (all.0 + same.len(), all.1.zip(volume).map(|(a, b)| a + b));
        }
    }
    let mut list: Vec<_> = (found.into_iter())
        .map(|(part, (count, volume))| (part, count, volume))
        .collect();
    list.sort_by(|a, b| {
        let size = |part: &(u32, usize, Option<f64>)| part.2.unwrap_or(part.1 as f64);
        size(b).total_cmp(&size(a))
    });
    Parts { label, list }
}

/// For each crack, whether the part falls apart where this crack is, also when all others were
/// healed. Then two groups of parts that only this crack joins have both a real share of the volume.
fn cutting(
    solid: &Solid,
    parts: &Parts,
    crack_of: &[u32],
    cracks: usize,
    around: &[(u32, u32, u32)],
    asked: &Asked,
    gone: &[bool],
) -> Vec<bool> {
    let own;
    let parts = match asked.without {
        Without::Cracks => parts,
        Without::Eroded => {
            let is_left = |n: usize| !gone[n] && crack_of[n] == NONE;
            let left: Vec<bool> = (0..solid.count).map(is_left).collect();
            own = self::parts(solid, &left);
            &own
        }
    };
    if parts.list.len() < 2 {
        return vec![false; cracks];
    }
    let place: HashMap<u32, u32> = (parts.list.iter().enumerate())
        .map(|(n, (part, ..))| (*part, n as u32))
        .collect();
    let mut touching: Vec<(u32, u32)> = (around.iter())
        .filter(|(_, _, other)| *other != NONE && parts.label[*other as usize] != NONE)
        .map(|(crack, _, other)| (*crack, place[&parts.label[*other as usize]]))
        .collect();
    touching.sort_unstable();
    touching.dedup();
    let size = |part: &(u32, usize, Option<f64>)| part.2.unwrap_or(part.1 as f64);
    let sizes: Vec<f64> = parts.list.iter().map(size).collect();
    separating(&sizes, cracks, &touching)
}

/// For each crack, whether two groups of parts with a real share of the whole are connected over this
/// crack only. `touching` has a crack and a part that it touches, each pair once.
///
/// One search through the graph of cracks and parts tells it for all of them: what was first reached
/// over a crack, and has no other way to what was there before, is a group of its own without it.
pub(super) fn separating(sizes: &[f64], cracks: usize, touching: &[(u32, u32)]) -> Vec<bool> {
    let count = sizes.len();
    let mut near = vec![Vec::new(); count + cracks];
    for (crack, part) in touching {
        let crack = count + *crack as usize;
        near[*part as usize].push(crack);
        near[crack].push(*part as usize);
    }
    let least = SHARE_CUT * sizes.iter().sum::<f64>();
    // When each was reached, counted from 1, and the first one that it or what follows it touches.
    let mut reached = vec![0; near.len()];
    let mut lowest = vec![0; near.len()];
    // The size of each with all that was reached over it, and of the groups that a crack separates.
    let mut below: Vec<f64> = sizes.to_vec();
    below.resize(near.len(), 0.0);
    let mut apart = vec![(0.0, 0); near.len()];
    let mut order = Vec::new();
    let mut time = 0;
    for start in 0..count {
        if reached[start] != 0 {
            continue;
        }
        order.clear();
        // Each with the one before it, and how many of its neighbours were seen.
        let mut open = vec![(start, NONE as usize, 0)];
        while let Some((at, before, seen)) = open.last_mut() {
            let (at, before) = (*at, *before);
            if *seen == 0 {
                time += 1;
                (reached[at], lowest[at]) = (time, time);
                order.push(at);
            }
            if let Some(next) = near[at].get(*seen).copied() {
                *seen += 1;
                if reached[next] == 0 {
                    open.push((next, at, 0));
                } else if next != before {
                    lowest[at] = lowest[at].min(reached[next]);
                }
                continue;
            }
            open.pop();
            if open.is_empty() {
                continue;
            }
            lowest[before] = lowest[before].min(lowest[at]);
            below[before] += below[at];
            if lowest[at] >= reached[before] {
                apart[before].0 += below[at];
                apart[before].1 += usize::from(below[at] >= least);
            }
        }
        // What is left of the group without the crack, on the side of the start.
        let all = below[start];
        for at in &order {
            let (size, groups) = &mut apart[*at];
            *groups += usize::from(all - *size >= least);
        }
    }
    apart[count..]
        .iter()
        .map(|(_, groups)| *groups > 1)
        .collect()
}

fn measure(solid: &Solid, members: &[u32], longest: &Longest, around: &[(u32, u32, u32)]) -> Crack {
    let faces: Vec<Face> = (around.iter())
        .map(|(_, face, other)| {
            let corners = solid.face(*face);
            let inside = solid.middle(*face as usize / MOST_FACES);
            Face {
                middle: mean(corners.into_iter()),
                area: outward(&corners, inside),
                inside,
                is_outer: *other == NONE,
            }
        })
        .collect();
    let inner = || faces.iter().filter(|face| !face.is_outer);
    let mean_area = inner().map(|face| length(face.area)).sum::<f64>() / inner().count() as f64;
    let places: Vec<(Vector, f64)> = (members.iter())
        .map(|element| {
            let weight = solid.volume(*element as usize);
            let weight = weight.unwrap_or(mean_area.powf(1.5));
            (solid.middle(*element as usize), weight)
        })
        .collect();
    let mut sections = Vec::new();
    let body = (places.clone(), faces.iter().collect());
    cut_up(body, PIECE * mean_area.sqrt(), PIECE, &mut sections);
    let area = sections.iter().map(|section| length(*section)).sum::<f64>();
    let volume = solid.volume_of(members).ok();
    let thickness = volume.map(|volume| volume / area).filter(|x| x.is_finite());

    let whole: f64 = places.iter().map(|(_, weight)| weight).sum();
    let sum = |axis: usize| {
        places
            .iter()
            .map(|(x, weight)| x[axis] * weight)
            .sum::<f64>()
    };
    let middle = [0, 1, 2].map(|axis| sum(axis) / whole);
    // A flat crack has one normal everywhere, and a ball all of them alike.
    let normals = main_axes(products(sections.iter().map(|x| (*x, 1.0 / length(*x)))));
    let is_flat = normals[0].1 > FLAT * area;
    // The sections at the tips are a little askew, so the main axis of the elements beside that normal
    // is taken. The smallest extent alone does not tell: a crack through a thin sheet can be smaller
    // across the sheet.
    let around = places
        .iter()
        .map(|(x, weight)| (minus(*x, middle), weight / whole));
    let mut axes = main_axes(products(around)).to_vec();
    let beside = |n: &usize| dot(axes[*n].0, normals[0].0).abs();
    let across = (0..3)
        .max_by(|a, b| beside(a).total_cmp(&beside(b)))
        .unwrap_or(2);
    let normal = axes.remove(across).0;
    // Extents, as the roots of the mean squares.
    let [long, wide] = [0, 1].map(|n| axes[n].1.max(0.0).sqrt());
    let far = |(x, _): &(Vector, f64)| dot(minus(*x, middle), normal).abs();
    let off_plane = places.iter().map(far).fold(0.0, f64::max);
    let mut ends = [[f64::MAX; 3], [f64::MIN; 3]];
    for element in members {
        let (corners, count) = solid.corners(*element as usize);
        for place in corners[..count].iter().map(|node| solid.place(*node)) {
            for axis in 0..3 {
                ends[0][axis] = ends[0][axis].min(place[axis]);
                ends[1][axis] = ends[1][axis].max(place[axis]);
            }
        }
    }
    Crack {
        element: members[0],
        elements: members.len(),
        along: longest.elements,
        way: longest.way,
        length: longest.length,
        with_branches: longest.with_branches,
        area,
        volume,
        thickness,
        ends,
        middle,
        normal: is_flat.then_some(normal),
        direction: (is_flat && long > 1.2 * wide).then_some(axes[0].0),
        off_plane: is_flat.then_some(off_plane),
        tips: longest.tips.clone(),
        touches: Vec::new(),
        cuts: false,
    }
}

/// A face around a crack.
struct Face {
    middle: Vector,
    /// Away from the crack.
    area: Vector,
    /// The middle of its element in the crack.
    inside: Vector,
    /// On the outside of the part, not between the crack and another element.
    is_outer: bool,
}

type Piece<'a> = (Vec<(Vector, f64)>, Vec<&'a Face>);

/// The middle surface of a thin body in pieces, each as its area along its normal. The faces of
/// elements go up and down in steps along an inclined crack, so they are taken together. A piece has
/// the area of its largest section through the middle of its elements, which have places and weights.
/// The pieces are cubes with this edge, which is `size` elements. A cube with several sheets, or with
/// one that branches, is cut again: one section would only see the largest of them.
fn cut_up((places, faces): Piece, edge: f64, size: f64, found: &mut Vec<Vector>) {
    let piece = |place: Vector| place.map(|x| (x / edge).floor() as i64);
    // In a fixed order, so that the last digits are the same each time.
    let mut pieces: BTreeMap<[i64; 3], Piece> = BTreeMap::new();
    for place in places {
        pieces.entry(piece(place.0)).or_default().0.push(place);
    }
    for face in faces {
        if let Some(own) = pieces.get_mut(&piece(face.inside)) {
            own.1.push(face);
        }
    }
    for own in pieces.into_values() {
        let weight: f64 = own.0.iter().map(|(_, weight)| weight).sum();
        let middle = [0, 1, 2].map(|i| own.0.iter().map(|(x, w)| w * x[i]).sum::<f64>() / weight);
        let (section, sides) = largest_section(&own.1, middle);
        let seen: f64 = section.iter().map(|x| x.abs()).sum();
        // How far the elements lie from the plane of the section: 0.29 of the thickness in a sheet, as
        // the root of the mean square. The rough sides of tetrahedra alone make no second sheet. A
        // plane between two sheets sees little of them, so the faces have a say in the thickness.
        let area = length(section);
        let far = |(x, w): &(Vector, f64)| w * (dot(minus(*x, middle), section) / area).powi(2);
        let far = (own.0.iter().map(far).sum::<f64>() / weight).sqrt();
        let is_apart = far > 0.3 * weight / area.max(sides / 2.0) + 0.3 * edge / size;
        if size > 1.0 && sides > SHEETS * seen && is_apart {
            cut_up(own, edge / 2.0, size / 2.0, found);
        } else if seen > 0.0 {
            found.push(section);
        }
    }
}

/// The faces on one side of a plane through a closed body have the area of the section there, when
/// they are added as vectors. The mean of both sides, for the direction with the most. Also half of
/// the area of all faces, as the sum of its parts along x, y and z: for a single sheet that is what
/// the section has, too.
fn largest_section(faces: &[&Face], middle: Vector) -> (Vector, f64) {
    let mut most = [0.0; 3];
    let inner = || faces.iter().filter(|face| !face.is_outer);
    for start in 0..27 {
        let mut way = [start / 9, start / 3 % 3, start % 3].map(|x| f64::from(x) - 1.0);
        // The other half looks from behind.
        if way.iter().find(|x| **x != 0.0) != Some(&1.0) {
            continue;
        }
        // The normal of a section is a better start. A few rounds are enough.
        for _ in 0..5 {
            let mut sum = [0.0; 3];
            for face in inner() {
                let is_below = dot(minus(face.middle, middle), way) < 0.0;
                let half = if is_below { -0.5 } else { 0.5 };
                sum = [0, 1, 2].map(|i| sum[i] + half * face.area[i]);
            }
            if length(sum) > length(most) {
                most = sum;
            }
            way = sum;
        }
    }
    let half = |face: &Face| 0.5 * face.area.iter().map(|x| x.abs()).sum::<f64>();
    let mut sides: f64 = inner().map(|face| half(face)).sum();
    // A crack on a plane of symmetry has its other side on the outside of the part. Outer faces across
    // the crack are its rim, and do not count.
    let size = length(most);
    let mut more = 0.0;
    for face in faces.iter().filter(|face| face.is_outer) {
        let along = dot(face.area, most).abs() / size;
        if along > ALONG * length(face.area) {
            more += 0.5 * along;
            sides += half(face);
        }
    }
    (most.map(|x| x * (1.0 + more / size)), sides)
}

/// The sum of the products of each vector with itself, times a weight.
fn products(vectors: impl Iterator<Item = (Vector, f64)>) -> [Vector; 3] {
    let mut sum = [[0.0; 3]; 3];
    for (x, weight) in vectors {
        for (row, a) in sum.iter_mut().zip(x) {
            for (sum, b) in row.iter_mut().zip(x) {
                *sum += weight * a * b;
            }
        }
    }
    sum
}

/// The axes of a symmetric matrix with their values, the largest first. After Jacobi.
fn main_axes(mut a: [Vector; 3]) -> [(Vector, f64); 3] {
    let mut axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..30 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() <= 1e-15 * (a[p][p].abs() + a[q][q].abs()) {
                continue;
            }
            let angle = 0.5 * (2.0 * a[p][q]).atan2(a[p][p] - a[q][q]);
            let (s, c) = angle.sin_cos();
            let turn = |x: f64, y: f64| (c * x + s * y, c * y - s * x);
            for row in &mut a {
                (row[p], row[q]) = turn(row[p], row[q]);
            }
            for n in 0..3 {
                (a[p][n], a[q][n]) = turn(a[p][n], a[q][n]);
                (axes[p][n], axes[q][n]) = turn(axes[p][n], axes[q][n]);
            }
        }
    }
    let mut all = [0, 1, 2].map(|n| (axes[n], a[n][n]));
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    // The sign means nothing, so the largest component is positive.
    all.map(|(axis, value)| {
        let largest = axis
            .into_iter()
            .fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a });
        (axis.map(|x| if largest < 0.0 { -x } else { x }), value)
    })
}
