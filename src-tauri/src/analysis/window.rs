//! Where J of a crack without sharp faces can be taken: how far the damage around the end of the crack
//! reaches, and how far it is from there to a side of the part, another crack, or the other end.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::body::{cross, dot, length, minus, plus_times, times, Vector};
use super::cracks::{Crack, Cracks};
use super::fracture::far::End;
use super::solid::{outward, By, Solid};
use crate::elements::Element;
use crate::view::surface::{MOST_FACES, NONE};

/// Behind its end the crack may leave the line of growth by this part of the distance: 20 degrees.
const WAKE: f64 = 0.36;
/// The same for elements beside the crack that have lost stiffness: 45 degrees.
const BESIDE: f64 = 1.;
/// Sine of the angle between the growth and the mean plane of a crack that may be curved. The crack near its
/// end is compared later, and more strictly.
const OFF_PLANE: f64 = 0.7;
/// Damage nearer to the end of the crack than this part of the largest distance belongs to the end. Farther
/// damage limits the distance.
const OWN: f64 = 0.4;
/// Elements between the end of the crack and the first distance. Those at the end follow the steep field too
/// badly.
const LEAST_FAR: f64 = 3.;
/// Elements along the crack that show its direction.
const LEAST_LONG: f64 = 4.;
/// The width of a crack is the mean over so many elements along it. A row that goes up by one is 1.25 wide there.
const STRETCH: f64 = 4.;
/// Up to so many elements across, a crack is one element wide. Within 10 degrees of the growth no row goes up twice
/// in a stretch, and two elements side by side over half of it make 1.5.
const ONE_WIDE: f64 = 1.4;
/// Elements over which the shift falls to zero. J of a plate was the same to 0.1 % for 1.5 and 3.
const LEAST_WIDTH: f64 = 1.5;
/// Fewer distances cannot show that J does not depend on them.
pub const LEAST_DISTANCES: usize = 3;
/// Neither can distances whose largest is less than so many times the smallest.
const LEAST_SPAN: f64 = 1.5;
/// Places over the thickness where the crack is looked for, at most.
const MOST_SLICES: usize = 40;
/// Cosine between a face and the ends of the part, from which on it counts as one of them.
const ALONG: f64 = 0.99;
/// A face is parallel to the growth when it is turned by less than about 6 degrees.
const PARALLEL: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Lies {
    /// Along the growth, as a face of a notch.
    Along,
    Across,
    /// Like the ends of the part, but not at one of them.
    Within,
}

struct Outer {
    nodes: [u32; 4],
    side: u32,
    lies: Lies,
    /// Its normal is that of the crack.
    is_level: bool,
}

/// What does not change from step to step.
pub struct Frame {
    /// Growth, across the crack, and along the front.
    pub axes: [Vector; 3],
    /// The ends of the part along the front.
    pub ends: [f64; 2],
    /// The place of the plane of symmetry across the crack, when the crack lies in an outer face.
    pub plane: Option<f64>,
    faces: Vec<Outer>,
}

fn unit(way: Vector) -> Vector {
    times(1. / length(way), way)
}

impl Frame {
    /// From the crack in one step. `growth` is not zero.
    pub fn new(
        solid: &Solid,
        members: &[u32],
        crack: &Crack,
        growth: Vector,
    ) -> Result<Self, String> {
        let growth = unit(growth);
        let normal = crack.normal.ok_or(
            "The crack has no mean plane, because it is curved, has branches or is as thick as long. J needs one.",
        )?;
        if dot(growth, normal).abs() > OFF_PLANE {
            return Err(format!(
                "The growth points out of the mean plane of the crack, which has the normal {}.",
                shown(normal)
            ));
        }
        let guess = unit(cross(growth, normal));
        let is_in = |element: u32| members.binary_search(&element).is_ok();
        let (mut sum, mut has) = ([0.; 3], [false; 2]);
        let areas = |face: u32| {
            let inside = solid.middle(face as usize / MOST_FACES);
            outward(&solid.face(face), inside)
        };
        solid.for_each_outer(|face, _| {
            if !is_in(face / MOST_FACES as u32) {
                return;
            }
            let area = areas(face);
            let along = dot(area, guess);
            if along.abs() > 0.9 * length(area) {
                has[usize::from(along > 0.)] = true;
                sum = plus_times(sum, along.signum(), area);
            }
        });
        if has != [true; 2] {
            return Err(
                "The crack does not go through the thickness from one side of the part to the other. J is \
                 a mean over the thickness here, and does not hold for a crack that ends inside."
                    .into(),
            );
        }
        let front = unit(sum);
        let off = dot(growth, front);
        if off.abs() > PARALLEL {
            return Err("The growth does not lie in the plane of the part.".into());
        }
        let growth = unit(plus_times(growth, -off, front));
        let normal = cross(front, growth);

        let mut ends = [f64::MAX, f64::MIN];
        for element in members {
            let (corners, count) = solid.corners(*element as usize);
            for node in &corners[..count] {
                let along = dot(front, solid.place(*node));
                ends = [ends[0].min(along), ends[1].max(along)];
            }
        }
        let near = 1e-3 * (ends[1] - ends[0]);
        let mut faces = Vec::new();
        let mut is_stepped = false;
        solid.for_each_outer(|face, side| {
            let area = areas(face);
            let size = length(area);
            if size == 0. {
                return;
            }
            let [by_growth, by_normal, by_front] =
                [growth, normal, front].map(|axis| (dot(area, axis) / size).abs());
            let nodes = solid.face_nodes(face);
            let lies = if by_front > ALONG {
                let along = dot(front, solid.place(nodes[0]));
                if ends.iter().any(|end| (along - end).abs() <= near) {
                    return;
                }
                is_stepped |= is_in(face / MOST_FACES as u32);
                Lies::Within
            } else if by_growth < PARALLEL {
                Lies::Along
            } else {
                Lies::Across
            };
            faces.push(Outer {
                nodes,
                side,
                lies,
                is_level: by_normal > ALONG,
            });
        });
        if is_stepped {
            return Err(
                "The thickness of the part changes along the crack, as with side grooves. J is a mean over \
                 one thickness here."
                    .into(),
            );
        }
        let mut frame = Self {
            axes: [growth, normal, front],
            ends,
            plane: None,
            faces,
        };
        // A crack in an outer face lies in a plane of symmetry, or on a side that is free.
        let tip = frame.tip(solid, members);
        let edge = tip.size;
        frame.plane = frame.faces.iter().find_map(|face| {
            let seen = face.nodes.map(|node| tip.end.seen(solid.place(node)));
            let is_here = seen.iter().any(|[x, y]| x.hypot(*y) <= 2. * edge)
                && seen.iter().any(|[x, _]| *x > 0.01 * edge);
            (face.is_level && is_here).then(|| dot(normal, solid.place(face.nodes[0])))
        });
        Ok(frame)
    }

    /// The end of a crack that reaches farthest along the growth.
    pub fn tip(&self, solid: &Solid, members: &[u32]) -> Tip {
        let [growth, normal, front] = self.axes;
        let mut sizes: Vec<f64> = Vec::with_capacity(members.len());
        let reach: Vec<f64> = members
            .iter()
            .map(|element| {
                let (corners, count) = solid.corners(*element as usize);
                sizes.push(size_of(solid, *element, front));
                let along = corners[..count].iter();
                let along = along.map(|node| dot(growth, solid.place(*node)));
                along.fold(f64::MIN, f64::max)
            })
            .collect();
        let far = reach.iter().copied().fold(f64::MIN, f64::max);
        let middle = sizes.len() / 2;
        let size = *sizes.select_nth_unstable_by(middle, f64::total_cmp).1;
        let at_end = members
            .iter()
            .zip(&reach)
            .filter(|(_, own)| **own > far - 0.5 * size);
        let across = at_end.map(|(element, _)| dot(normal, solid.middle(*element as usize)));
        let (sum, count) = across.fold((0., 0.), |(sum, count), y| (sum + y, count + 1.));
        let across = self.plane.unwrap_or(sum / count);
        let place = plus_times(times(far, growth), across, normal);
        Tip {
            far,
            size,
            end: End {
                place: plus_times(place, self.ends[0], front),
                axes: self.axes,
                ends: self.ends,
                symmetry: self.plane.map(|_| 0.),
                core: LEAST_FAR * size,
            },
        }
    }
}

/// The edge of an element across the front.
fn size_of(solid: &Solid, element: u32, front: Vector) -> f64 {
    let (corners, count) = solid.corners(element as usize);
    let along = corners[..count]
        .iter()
        .map(|node| dot(front, solid.place(*node)));
    let (low, high) = along.fold((f64::MAX, f64::MIN), |(low, high), x| {
        (low.min(x), high.max(x))
    });
    (solid.volume(element as usize).unwrap_or(0.) / (high - low)).sqrt()
}

pub struct Tip {
    /// How far the crack reaches along the growth.
    pub far: f64,
    /// Edge of its elements.
    pub size: f64,
    pub end: End,
}

/// The nearest thing that is there for all distances.
#[derive(Clone)]
struct Limit {
    /// J may be taken up to here. This can be less than `at`: the field is steep around another end of a crack.
    far: f64,
    /// Where the thing itself is.
    at: f64,
    what: String,
}

impl Limit {
    /// Something else is there. Where both leave nothing, the one that lies nearer has the word.
    fn closer(&mut self, far: f64, at: f64, what: impl FnOnce() -> String) {
        let far = far.max(0.);
        if far > self.far || (far == self.far && far > 0.) {
            return;
        }
        if far > 0. || at < self.at {
            (self.at, self.what) = (at, what());
        }
        self.far = far;
    }
}

/// Something that must not lie between the circles.
struct Hurdle {
    near: f64,
    far: f64,
    what: &'static str,
}

impl Hurdle {
    fn as_limit(&self) -> Limit {
        Limit {
            far: self.near,
            at: self.near,
            what: format!("{} is there", self.what),
        }
    }
}

/// An element around the end of the crack.
struct Around {
    near: f64,
    far: f64,
    middle: [f64; 2],
    size: f64,
    is_marked: bool,
}

/// The part around the end of a crack in one step.
pub struct Window {
    pub tip: Tip,
    /// The regions that J may be taken from.
    pub home: BTreeSet<i64>,
    /// The elements that reach nearer than the largest distance, which rise. Eroded ones are left out.
    pub elements: Vec<u32>,
    /// Those that [`Seen::around`] wants. Eroded ones are left out here too.
    pub around_end: Vec<u32>,
    around: Vec<Around>,
    limit: Limit,
    hurdles: Vec<Hurdle>,
    /// By how much the elements of the crack leave the line of growth, in radians. `None` where they are too few
    /// to tell.
    pub turn: Option<f64>,
    /// Across the band of the crack, in a half model of both sides together.
    pub wide: Option<f64>,
    /// The same at the widest place up to the largest distance, in elements across the crack.
    rows: Option<f64>,
    /// The size a of the crack, with a notch that it goes on from.
    pub long: f64,
    /// How far the crack reaches that is as wide as its band there.
    own_end: f64,
    /// The elements of the crack at its end, from which the damage around it is followed.
    at_end: Vec<u32>,
    /// How far the front stays behind its farthest place somewhere over the thickness.
    lag: f64,
    /// Behind the end: the distances that a piece of the crack covers, by the place over the thickness.
    covered: Vec<Vec<[f64; 2]>>,
}

/// The circles between which J is taken.
#[derive(Debug, Clone)]
pub struct Circles {
    pub all: Vec<[f64; 2]>,
    /// Why there is none farther out.
    pub limit: String,
    /// What else lies within the smallest one.
    pub holds: BTreeSet<&'static str>,
}

/// What the search for the window needs from a step.
pub struct Seen<'a> {
    pub cracks: &'a Cracks,
    /// The place of the crack in the list.
    pub own: usize,
    /// Eroded, or beyond the limit.
    pub marks: &'a [bool],
    pub gone: &'a [bool],
    /// Of the elements, where the run has regions.
    pub regions: Option<&'a [i64]>,
    /// The regions that J may be taken from, by those that the crack has to do with, or why there is no J.
    pub home: &'a dyn Fn(&Entered) -> Result<BTreeSet<i64>, String>,
    /// The user wants none farther out.
    pub farthest: Option<f64>,
    /// All elements of which a part is nearer to the end than this are wanted, also where J is not taken from them.
    pub around: f64,
}

fn is_behind([x, y]: [f64; 2], part: f64, more: f64) -> bool {
    x < 0. && y.abs() <= part * -x + more
}

const NOTCH: &str = "the end of a notch";
const OTHER: &str = "another crack is near there";
const SOFT: &str = "an element whose stress does not fit its strain and the constants";
/// Eroded or damaged elements that do not belong to a crack.
pub const APART: &str = "damage apart from the crack";

/// The regions that a crack has to do with.
#[derive(Debug, Default)]
pub struct Entered {
    /// Of the material that its end lies in. Eroded elements take no part in J, so their own region, such as that of
    /// a layer that was meant to fail, says nothing. Those that touch the end count then.
    pub at_end: BTreeSet<i64>,
    /// All that it goes through: of its elements, and when they are eroded also of those that touch them.
    pub through: BTreeSet<i64>,
}

const OF_CRACK: u8 = 1;
const OF_END: u8 = 2;

/// Finds them while somebody goes through all elements.
struct Entering<'a> {
    solid: &'a Solid,
    regions: &'a [i64],
    found: Entered,
    of_members: BTreeSet<i64>,
    /// Of each node, up to the last one of the crack. Empty when some elements of the crack are not eroded.
    nodes: Vec<u8>,
    /// Nothing more is to be learned from this region.
    known: Option<i64>,
}

impl<'a> Entering<'a> {
    fn new(
        solid: &'a Solid,
        tip: &Tip,
        members: &[u32],
        gone: &[bool],
        regions: &'a [i64],
    ) -> Self {
        let members = || members.iter().map(|element| *element as usize);
        let of_members: BTreeSet<i64> = members().map(|n| regions[n]).collect();
        let at_end: BTreeSet<i64> = members()
            .filter(|n| !gone[*n])
            .map(|n| regions[n])
            .collect();
        let mut nodes = Vec::new();
        for element in members().filter(|_| at_end.is_empty()) {
            let (corners, count) = solid.corners(element);
            for node in &corners[..count] {
                let is_near = tip.end.distance(solid.place(*node)) < 1.5 * tip.size;
                let node = *node as usize;
                if node >= nodes.len() {
                    nodes.resize(node + 1, 0);
                }
                nodes[node] = if is_near { OF_CRACK | OF_END } else { OF_CRACK };
            }
        }
        Self {
            solid,
            regions,
            found: Entered {
                at_end,
                through: of_members.clone(),
            },
            of_members,
            nodes,
            known: None,
        }
    }

    /// Looks at an element that is not eroded.
    fn look(&mut self, element: usize) {
        let region = self.regions[element];
        if self.known == Some(region) {
            return;
        }
        let Entered { at_end, through } = &mut self.found;
        if at_end.contains(&region) && through.contains(&region) {
            self.known = Some(region);
        }
        if self.nodes.is_empty() || self.known == Some(region) {
            return;
        }
        let (corners, count) = self.solid.corners(element);
        let of = |node: &u32| self.nodes.get(*node as usize).copied().unwrap_or(0);
        let touched = corners[..count].iter().fold(0, |all, node| all | of(node));
        if touched & OF_CRACK != 0 {
            through.insert(region);
        }
        if touched & OF_END != 0 {
            at_end.insert(region);
        }
    }

    fn found(self) -> Entered {
        let mut found = self.found;
        if found.at_end.is_empty() {
            found.at_end = self.of_members;
        }
        found
    }
}

pub fn entered(
    solid: &Solid,
    tip: &Tip,
    members: &[u32],
    gone: &[bool],
    regions: &[i64],
) -> Entered {
    let mut all = Entering::new(solid, tip, members, gone, regions);
    (0..solid.count)
        .filter(|n| !gone[*n])
        .for_each(|n| all.look(n));
    all.found()
}

/// What the elements of a region that J may not be taken from are near to.
#[derive(Clone, Copy)]
struct Beyond {
    near: f64,
    /// The nearest one that belongs to another crack.
    crack: f64,
}

impl Window {
    pub fn new(solid: &Solid, frame: &Frame, seen: &Seen) -> Result<Self, String> {
        let members = &seen.cracks.members[seen.own];
        let tip = frame.tip(solid, members);
        let end = &tip.end;
        let front = frame.axes[2];
        let radii = |nodes: &[u32]| {
            let far = nodes.iter().map(|node| end.distance(solid.place(*node)));
            far.fold((f64::MAX, 0_f64), |(near, far), r| {
                (near.min(r), far.max(r))
            })
        };
        let slices = {
            let mut along: Vec<f64> = members
                .iter()
                .map(|n| span(solid, *n, front))
                .map(|[a, b]| b - a)
                .collect();
            let middle = along.len() / 2;
            let own = *along.select_nth_unstable_by(middle, f64::total_cmp).1;
            ((end.thickness() / own).round() as usize).clamp(1, MOST_SLICES)
        };
        let slice_at =
            |n: usize| frame.ends[0] + end.thickness() * (n as f64 + 0.5) / slices as f64;
        let mut covered = vec![Vec::new(); slices];
        let mut fronts = vec![f64::MIN; slices];
        let mut hurdles = Vec::new();
        let slack = 0.5 * tip.size;

        let wanted = seen.farthest.unwrap_or(f64::MAX);
        let mut limit = Limit {
            far: wanted,
            at: wanted,
            what: "you want none farther out".into(),
        };
        // Of the crack, in each slice.
        let mut extent = vec![0_f64; slices];
        // In a half model there is half of the band.
        let both = if frame.plane.is_some() { 2. } else { 1. };
        let band = both * seen.cracks.cracks[seen.own].thickness.unwrap_or(0.);
        let own_size = (1.5 * band).max(LEAST_FAR * tip.size);
        let mut own_end = 0_f64;
        let mut lines: Option<Option<[f64; 2]>> = None;

        // The crack itself.
        for element in members {
            let (corners, count) = solid.corners(*element as usize);
            let corners = &corners[..count];
            let (near, far) = radii(corners);
            let middle = end.seen(solid.middle(*element as usize));
            let [low, high] = span(solid, *element, front);
            let reach = corners.iter().map(|node| end.seen(solid.place(*node))[0]);
            let reach = reach.fold(f64::MIN, f64::max);
            let is_wake = is_behind(middle, WAKE, slack);
            for n in (0..slices).filter(|n| (low..=high).contains(&slice_at(*n))) {
                fronts[n] = fronts[n].max(reach);
                extent[n] = extent[n].max(far);
                if is_wake {
                    covered[n].push([near, far]);
                }
            }
            if is_wake {
                continue;
            }
            // The end of a thick band is as wide as the band. The mean width says too little when the crack began thin.
            let is_end = far <= own_size || {
                let lines = lines.get_or_insert_with(|| side_lines(solid, members, &tip));
                lines.is_some_and(|[low, high]| (low..=high).contains(&middle[1]))
            };
            if is_end {
                own_end = own_end.max(far);
            } else {
                own_end = own_end.max(own_size);
                limit.closer(near, near, || {
                    "a bend or a branch of the crack is there".into()
                });
            }
        }
        if fronts.contains(&f64::MIN) {
            return Err("The crack does not go through the whole thickness.".into());
        }
        let lag = -fronts.iter().copied().fold(f64::MAX, f64::min);

        // The outside of the part.
        // Where the crack comes out of the part.
        let mut mouth = f64::MAX;
        let is_behind_end = |face: &Outer| {
            let mut places = face.nodes.iter().map(|node| end.seen(solid.place(*node)));
            places.all(|place| is_behind(place, WAKE, slack))
        };
        // Beside the last elements of the crack, as when a row along a slit is eroded up to the end of the slit.
        let is_at_end = |face: &Outer| {
            let mut places = face.nodes.iter().map(|node| end.seen(solid.place(*node)));
            places.all(|[x, y]| x <= 0.01 * tip.size && x.hypot(y) <= own_size)
        };
        let is_there = |face: &Outer| is_behind_end(face) || is_at_end(face);
        let goes_on = connected(solid, members, &frame.faces, is_there);
        for (face, goes_on) in frame.faces.iter().zip(goes_on) {
            let nodes = &face.nodes;
            let (near, far) = radii(nodes);
            let mut places = nodes.iter().map(|node| end.seen(solid.place(*node)));
            let side = || solid.sides[face.side as usize].clone();
            // Sides beyond the first six are notches, holes, and all of a part that is turned.
            let is_end = face.side < 6;
            let is_plane = |plane: f64| {
                face.is_level && places.all(|[_, y]| (y - plane).abs() <= 0.01 * tip.size)
            };
            if end.symmetry.is_some_and(is_plane) {
                continue;
            }
            if goes_on && !is_behind_end(face) {
                own_end = own_end.max(far);
                continue;
            }
            if face.lies == Lies::Across && goes_on {
                mouth = mouth.min(near);
            }
            // Any other side limits the distances. Within the circles it would be a part of the zone that moves
            // on with the crack, which a hole does not.
            match (face.lies, goes_on) {
                (Lies::Within, _) => {
                    limit.closer(near, near, || "the thickness changes there".into())
                }
                (Lies::Along, true) if !is_end => {
                    let along = nodes.iter().map(|node| dot(front, solid.place(*node)));
                    let [low, high] =
                        along.fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)]);
                    for n in (0..slices).filter(|n| (low..=high).contains(&slice_at(*n))) {
                        covered[n].push([near, far]);
                    }
                }
                (_, true) if !is_end => hurdles.push(Hurdle {
                    near,
                    far,
                    what: NOTCH,
                }),
                _ => limit.closer(near, near, || {
                    format!("a side of the part, {}, is there", side())
                }),
            }
        }
        // From the end to where the crack comes out of the part, or half of it when it has two ends.
        let last = covered.iter().flatten();
        let last = last.fold(0_f64, |last: f64, piece: &[f64; 2]| last.max(piece[1]));
        let long = match last > mouth - 0.5 * tip.size {
            true => last,
            false => 0.5 * last,
        };
        // The field around another end is steep too.
        let steep = LEAST_FAR * tip.size;
        // Behind the last piece of the crack no line goes from one side of it to the other.
        for (pieces, extent) in covered.iter_mut().zip(extent) {
            pieces.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let last = pieces.iter().fold(0_f64, |last, piece| last.max(piece[1]));
            match last > mouth - 0.5 * tip.size {
                true => limit.closer(last, last, || {
                    "the crack comes out of the part there".into()
                }),
                false => {
                    // A crack that nowhere lies behind its end has its other end elsewhere.
                    let at = if pieces.is_empty() { extent } else { last };
                    limit.closer(last - steep, at, || {
                        "the crack has its other end near there".into()
                    })
                }
            }
        }

        let mut elements = Vec::new();
        let mut around_end = Vec::new();
        let mut around = Vec::new();
        let mut entering =
            (seen.regions).map(|regions| Entering::new(solid, &tip, members, seen.gone, regions));
        // Whether a region is a border is known only after all elements.
        let mut beyond: BTreeMap<i64, Beyond> = BTreeMap::new();
        for element in 0..solid.count {
            if let Some(entering) = entering.as_mut().filter(|_| !seen.gone[element]) {
                entering.look(element);
            }
            let (corners, count) = solid.corners(element);
            let (near, far) = radii(&corners[..count]);
            let is_wanted = seen.around > 0. && !seen.gone[element];
            if is_wanted && is_within(solid, element, end, seen.around) {
                around_end.push(element as u32);
            }
            let crack = seen.cracks.crack_of[element];
            let is_own = crack == seen.own as u32;
            let is_other = seen.marks[element] && !is_own && crack != NONE;
            // The elements that stay free before another crack can reach nearer than the limit.
            if near - if is_other { steep } else { 0. } >= limit.far {
                continue;
            }
            let region = seen.regions.map(|regions| regions[element]);
            let known = entering.as_ref().and_then(|own| own.known);
            if let Some(region) = region.filter(|_| !seen.gone[element] && region != known) {
                let own = beyond.entry(region).or_insert(Beyond {
                    near: f64::MAX,
                    crack: f64::MAX,
                });
                own.near = own.near.min(near);
                if is_other {
                    own.crack = own.crack.min(near);
                    continue;
                }
            }
            if seen.marks[element] && !is_own {
                if is_other {
                    limit.closer(near - steep, near, || OTHER.into());
                    continue;
                }
                hurdles.push(Hurdle {
                    near,
                    far,
                    what: APART,
                });
            }
            if !seen.gone[element] {
                elements.push(element as u32);
                around.push(Around {
                    near,
                    far,
                    middle: end.seen(solid.middle(element)),
                    size: size_of(solid, element as u32, front),
                    is_marked: seen.marks[element],
                });
            }
        }
        let entered = entering.map(Entering::found).unwrap_or_default();
        let home = (seen.home)(&entered)?;
        for (region, own) in &beyond {
            if !home.contains(region) {
                limit.closer(own.near, own.near, || {
                    format!("region {region} begins there")
                });
            }
            // Its field is steep also on this side of the border.
            limit.closer(own.crack - steep, own.crack, || OTHER.into());
        }
        let start = own_end.max(tip.size);
        let starts_near = |element: &&u32| {
            let (corners, count) = solid.corners(**element as usize);
            radii(&corners[..count]).0 <= start
        };
        let at_end = members.iter().filter(starts_near).copied().collect();
        let along = members.iter().flat_map(|element| {
            let (corners, count) = solid.corners(*element as usize);
            corners.into_iter().take(count)
        });
        let along = along.map(|node| end.seen(solid.place(node))[0]);
        let first = along.fold(0., f64::min);
        let both = if frame.plane.is_some() { 2. } else { 1. };
        let wide = solid.volume_of(members).ok();
        let wide = wide.map(|volume| both * volume / (-first * end.thickness()));
        let turn = {
            let all = turn_of(solid, members, &tip, limit.far);
            // A crack that bends behind its end has another direction near it.
            let own = turn_of(solid, members, &tip, 0.5 * limit.far).or(all);
            all.zip(own)
                .map(|(a, b)| if a.abs() > b.abs() { a } else { b })
        };
        let rows = rows_of(solid, members, &tip, limit.far).map(|rows| both * rows);
        // Elements beyond a limit that was found later are not needed.
        let is_near: Vec<bool> = around.iter().map(|one| one.near < limit.far).collect();
        let mut keep = is_near.iter();
        elements.retain(|_| *keep.next().unwrap_or(&false));
        let mut keep = is_near.iter();
        around.retain(|_| *keep.next().unwrap_or(&false));
        Ok(Self {
            home,
            wide,
            rows,
            long,
            turn,
            tip,
            elements,
            around_end,
            around,
            limit,
            hurdles,
            own_end,
            at_end,
            lag,
            covered,
        })
    }

    /// The crack is as wide as one of its elements. Not so when nobody knows their volumes.
    pub fn is_one_wide(&self) -> bool {
        self.rows.is_some_and(|rows| rows < ONE_WIDE)
    }

    /// The largest distance that the outside of the part allows.
    pub fn limit(&self) -> f64 {
        self.limit.far
    }

    /// Whether an element is damaged: it is beyond the limit of the user, or it has lost stiffness.
    pub fn is_damaged(&self, at: usize, has_lost: bool) -> bool {
        self.around[at].is_marked || has_lost
    }

    /// The circles, once it is known which of the elements have lost stiffness.
    pub fn circles(
        &self,
        solid: &Solid,
        has_lost: &[bool],
        count: usize,
    ) -> Result<Circles, String> {
        // The end of a notch does no harm within the circles, but there J is not that of the crack alone.
        let around = |zone: &[bool]| {
            let without = self.circles_with(has_lost, count, OWN, zone);
            without.or_else(|why| {
                self.circles_with(has_lost, count, 1., zone)
                    .map_err(|_| why)
            })
        };
        let none = vec![false; has_lost.len()];
        // The second look knows what belongs to the end, so its reason is the better one.
        around(&none).or_else(|_| around(&self.zone(solid, has_lost)))
    }

    /// The elements that have lost stiffness and are connected with the end of the crack over faces of others. They
    /// fade out around it, so no fixed part of the largest distance tells which of them belong to the end.
    fn zone(&self, solid: &Solid, has_lost: &[bool]) -> Vec<bool> {
        let mut is_in = vec![false; solid.count];
        for (element, lost) in self.elements.iter().zip(has_lost) {
            is_in[*element as usize] = *lost;
        }
        for element in &self.at_end {
            is_in[*element as usize] = true;
        }
        let group = solid.groups(&is_in, By::Faces);
        let of_end: BTreeSet<u32> = self.at_end.iter().map(|n| group[*n as usize]).collect();
        let lost = self.elements.iter().zip(has_lost);
        lost.map(|(n, lost)| *lost && of_end.contains(&group[*n as usize]))
            .collect()
    }

    /// `of_notch` is the part of the largest distance up to which the end of a notch may lie within. The elements
    /// of `zone` belong to the end of the crack.
    fn circles_with(
        &self,
        has_lost: &[bool],
        count: usize,
        of_notch: f64,
        zone: &[bool],
    ) -> Result<Circles, String> {
        let whole = self.limit.far;
        let (mut inner, mut holds) = (self.own_end, BTreeSet::new());
        let mut found: Vec<Hurdle> = Vec::new();
        let mut look = |near: f64, far: f64, what: &'static str, name: Option<&'static str>| {
            let part = if name == Some(NOTCH) { of_notch } else { OWN };
            if far <= part * whole {
                inner = inner.max(far);
                holds.extend(name);
            } else if near < whole {
                found.push(Hurdle { near, far, what });
            }
        };
        for hurdle in &self.hurdles {
            look(hurdle.near, hurdle.far, hurdle.what, Some(hurdle.what));
        }
        let mut within = 0_f64;
        for ((one, has_lost), is_own) in self.around.iter().zip(has_lost).zip(zone) {
            if *has_lost && !one.is_marked && !is_behind(one.middle, BESIDE, 0.) {
                match is_own {
                    true => within = within.max(one.far),
                    false => look(one.near, one.far, SOFT, None),
                }
            }
        }
        let size = self.tip.size;
        let inner = inner.max(within).max(LEAST_FAR * size).max(self.lag + size);
        found.sort_by(|a, b| a.near.total_cmp(&b.near));
        let end = found.first().map(Hurdle::as_limit);
        let end = end.unwrap_or_else(|| self.limit.clone());
        let end = self.open_up_to(inner, end);
        let room = self.room(inner, end.far, count);
        let Some((count, width)) = room.fits else {
            return Err(self.no_room(inner, end, &found, count));
        };
        let at = |n: usize| inner + width * n as f64;
        Ok(Circles {
            all: (0..count).map(|n| [at(n), at(n + 1)]).collect(),
            limit: end.what,
            holds,
        })
    }

    /// The crack has to be open behind its end, from the smallest circle on.
    fn open_up_to(&self, inner: f64, limit: Limit) -> Limit {
        let size = self.tip.size;
        let mut limit = limit;
        for pieces in &self.covered {
            let mut end = inner;
            for [near, far] in pieces {
                if *near > end + 0.01 * size {
                    break;
                }
                end = end.max(*far);
            }
            if end < limit.far * (1. - 1e-6) {
                limit = Limit {
                    far: end,
                    at: end,
                    what: "the crack behind its end is not open over the whole thickness there"
                        .into(),
                };
            }
        }
        limit
    }

    fn room(&self, inner: f64, outer: f64, count: usize) -> Room {
        let touched = self
            .around
            .iter()
            .filter(|one| one.near < outer && one.far > inner);
        let largest = touched.fold(self.tip.size, |most, one| most.max(one.size));
        let room = (outer - inner).max(0.);
        let count = count.min((room / (LEAST_WIDTH * largest) + 1e-6) as usize);
        let width = room / count.max(1) as f64;
        let span = (outer - 0.5 * width) / (inner + 0.5 * width);
        let fits = count >= LEAST_DISTANCES && span >= LEAST_SPAN;
        Room {
            fits: fits.then_some((count, width)),
            largest,
        }
    }

    /// Says what takes the room. What begins within the reach of the end is a part of it, and then the next thing takes
    /// the room, unless J would have room before that one. `found` rises.
    fn no_room(&self, inner: f64, first: Limit, found: &[Hurdle], count: usize) -> String {
        let (mut reach, mut limit) = (inner, first);
        if limit.far <= inner && !found.is_empty() {
            let mut end = inner;
            let mut rest = found.iter().skip_while(|own| {
                let is_in = own.near <= end;
                if is_in {
                    end = end.max(own.far);
                }
                is_in
            });
            let next = rest.next().map(Hurdle::as_limit);
            let next = self.open_up_to(end, next.unwrap_or_else(|| self.limit.clone()));
            if self.room(end, next.far, count).fits.is_none() {
                (reach, limit) = (end, next);
            }
        }
        let at = match limit.at > 0.01 * self.tip.size {
            true => format!("at {}", short(limit.at)),
            false => "right at the end of the crack".into(),
        };
        let free = match limit.far < limit.at {
            true => format!(" The last {LEAST_FAR} elements before it stay free, because the field is steep there."),
            false => String::new(),
        };
        format!(
            "There is no room for J. The end of the crack, with the damage around it, reaches {} far, and {}, {at}.{free} \
             Between them {LEAST_DISTANCES} distances of {LEAST_WIDTH} elements must fit, and the largest must be \
             {LEAST_SPAN} times the smallest. The elements there are up to {} large.",
            short(reach),
            limit.what,
            short(self.room(reach, limit.far, count).largest)
        )
    }
}

/// How many distances there are between two circles.
struct Room {
    /// Their number and the width of each. `None` when they are too few.
    fits: Option<(usize, f64)>,
    /// The size of the largest element there.
    largest: f64,
}

/// The lines along the growth between which the crack lies behind its end. The end of a band lies between them too,
/// however blunt and uneven it is, and a branch or a bend does not. They begin three elements behind the end and go on
/// to where all between them is in the wake. `None` where the crack ends before, or has a gap: two arms are no band. In a
/// half model there is a gap also between the crack and the plane of symmetry, because the other half has the other arm.
fn side_lines(solid: &Solid, members: &[u32], tip: &Tip) -> Option<[f64; 2]> {
    let [growth, normal, _] = tip.end.axes;
    let middle = dot(normal, tip.end.place);
    let mut all = Vec::with_capacity(members.len());
    for element in members {
        let [low, high] = span(solid, *element, growth);
        let across = span(solid, *element, normal).map(|y| y - middle);
        let volume = solid.volume(*element as usize).ok()?;
        let wide = volume / ((high - low) * tip.end.thickness());
        all.push(([tip.far - high, tip.far - low], across, wide));
    }
    // The other half has each gap a second time.
    let both = if tip.end.symmetry.is_some() { 2. } else { 1. };
    let mut lines = [f64::MIN, f64::MAX];
    let mut behind = (LEAST_FAR + 0.25) * tip.size;
    loop {
        let there = all
            .iter()
            .filter(|([near, far], ..)| (*near..*far).contains(&behind));
        let none = [f64::MAX, f64::MIN];
        let (mut ends, mut filled) = (tip.end.symmetry.map_or(none, |plane| [plane; 2]), 0.);
        for (_, [low, high], wide) in there {
            ends = [ends[0].min(*low), ends[1].max(*high)];
            filled += wide;
        }
        if both * (ends[1] - ends[0] - filled) > 0.5 * tip.size {
            return None;
        }
        lines = [lines[0].max(ends[0]), lines[1].min(ends[1])];
        if lines[0] >= lines[1] {
            return None;
        }
        behind += 0.5 * tip.size;
        // The middles of the outermost elements lie in the wake from here on.
        if WAKE * behind > lines[0].abs().max(lines[1].abs()) - 0.5 * tip.size {
            return Some(lines);
        }
    }
}

/// The faces that the crack goes on into behind its end, as those of a notch: they lie there, and are connected
/// with the crack over others that do.
fn connected(
    solid: &Solid,
    members: &[u32],
    faces: &[Outer],
    is_there: impl Fn(&Outer) -> bool,
) -> Vec<bool> {
    let mut reached: HashSet<u32> = HashSet::new();
    for element in members {
        let (corners, count) = solid.corners(*element as usize);
        reached.extend(&corners[..count]);
    }
    let mut open: Vec<usize> = (0..faces.len()).filter(|n| is_there(&faces[*n])).collect();
    let mut is_in = vec![false; faces.len()];
    loop {
        let before = open.len();
        open.retain(|n| {
            let is_new = faces[*n].nodes.iter().any(|node| reached.contains(node));
            if is_new {
                is_in[*n] = true;
                reached.extend(&faces[*n].nodes);
            }
            !is_new
        });
        if open.len() == before {
            return is_in;
        }
    }
}

/// The angle between the growth and the elements of the crack behind its end, up to a distance. `None` when
/// there are too few of them.
fn turn_of(solid: &Solid, members: &[u32], tip: &Tip, reach: f64) -> Option<f64> {
    let mut sums = [0.; 5];
    for element in members.iter().map(|n| *n as usize) {
        let [x, y] = tip.end.seen(solid.middle(element));
        if x < 0. && x.hypot(y) < reach {
            let weight = solid.volume(element).unwrap_or(1.);
            let own = [1., x, y, x * x, x * y];
            (sums.iter_mut().zip(own)).for_each(|(sum, x)| *sum += weight * x);
        }
    }
    let [all, x, y, xx, xy] = sums;
    let spread = xx / all - (x / all).powi(2);
    // A straight band has the twelfth part of the square of its length.
    let is_long = spread > (LEAST_LONG * tip.size).powi(2) / 12.;
    is_long.then(|| ((xy / all - x / all * y / all) / spread).atan())
}

/// The lines between the middles of the opposite faces of a hexahedron.
fn middle_lines(solid: &Solid, element: u32) -> Option<[[Vector; 2]; 3]> {
    let (corners, count) = solid.corners(element as usize);
    (count == 8).then(|| {
        let mut lines = [[[0.; 3]; 2]; 3];
        for (n, node) in corners.into_iter().enumerate() {
            let sides = [matches!(n % 4, 1 | 2), n % 4 > 1, n > 3];
            for (line, side) in lines.iter_mut().zip(sides) {
                let end = &mut line[usize::from(side)];
                *end = plus_times(*end, 0.25, solid.place(node));
            }
        }
        lines
    })
}

/// How many elements lie across the crack where it is widest, from its end up to a distance. A hexahedron counts over
/// its middle line along the crack. Neighbours in a row share the end of that line, so a row counts as one however
/// distorted it is. A stretch is as long as some of the elements that it begins or ends with.
pub fn rows_of(solid: &Solid, members: &[u32], tip: &Tip, reach: f64) -> Option<f64> {
    let [growth, normal, front] = tip.end.axes;
    // How far behind the end each of them begins and ends.
    let mut own = Vec::new();
    // Where the number of rows changes, and by how much.
    let mut changes = Vec::new();
    for element in members {
        let lines = middle_lines(solid, *element);
        let longest = |way: Vector| {
            let all = lines?.map(|line| line.map(|place| dot(way, place)));
            let all = all.map(|[a, b]| [a.min(b), a.max(b)]);
            all.into_iter()
                .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
        };
        let [low, high] = longest(growth).unwrap_or_else(|| span(solid, *element, growth));
        let [near, far] = [tip.far - high, tip.far - low];
        if near >= reach || far <= near {
            continue;
        }
        let layer = match longest(front) {
            Some([low, high]) => high - low,
            // Others count by the volume in the box around them. A crack with them is on trial for its elements.
            None => {
                let [low, high] = span(solid, *element, normal);
                solid.volume(*element as usize).ok()? / ((far - near) * (high - low))
            }
        };
        let rows = layer / tip.end.thickness();
        own.push([near, far]);
        changes.extend([(near, rows), (far, -rows)]);
    }
    changes.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The place, the sum of the rows up to there, and the rows from there on.
    let mut sums: Vec<[f64; 3]> = Vec::with_capacity(changes.len());
    for (place, change) in changes {
        let [before, sum, rows] = sums.last().copied().unwrap_or([place, 0., 0.]);
        sums.push([place, sum + rows * (place - before), rows + change]);
    }
    let first = sums.first()?[0];
    let last = sums.last()?[0];
    let up_to = |x: f64| {
        let next = sums.partition_point(|[place, ..]| *place <= x);
        let [place, sum, rows] = sums[next.max(1) - 1];
        sum + rows * (x - place)
    };
    let stretches = own.iter().flat_map(|[near, far]| {
        let long = (STRETCH * (far - near)).min(last - first);
        [*near, far - long].map(|start| {
            let start = start.clamp(first, last - long);
            (up_to(start + long) - up_to(start)) / long
        })
    });
    stretches.max_by(f64::total_cmp)
}

/// Whether a part of an element is nearer to the end than a distance. It is taken as large as the box around it along
/// the axes of the crack, so a turned one can count a little early.
fn is_within(solid: &Solid, element: usize, end: &End, reach: f64) -> bool {
    let (corners, count) = solid.corners(element);
    let seen = corners[..count].iter();
    let seen = seen.map(|node| end.seen(solid.place(*node)));
    let [low, high] = seen.fold([[f64::MAX; 2], [f64::MIN; 2]], |[low, high], at| {
        [
            [0, 1].map(|axis| at[axis].min(low[axis])),
            [0, 1].map(|axis| at[axis].max(high[axis])),
        ]
    });
    let [x, y] = [0, 1].map(|axis| low[axis].max(-high[axis]).max(0.));
    // One that only touches it is not within, whatever the rounding of its place.
    x.hypot(y) < (1. - 1e-3) * reach
}

/// The longest edge across the front of the elements of which a part lies within a distance from the end.
pub fn edge_near(solid: &Solid, elements: &[u32], tip: &Tip, reach: f64) -> Option<f64> {
    let front = tip.end.axes[2];
    let near = elements.iter().map(|element| *element as usize);
    let near = near.filter(|element| is_within(solid, *element, &tip.end, reach));
    let longest = near.map(|element| {
        let (corners, count) = solid.corners(element);
        let kind = Element::with_corners(count);
        let faces = kind.map_or(&[][..], |kind| kind.faces).iter();
        let edges = faces.flat_map(|face| {
            let place = |n: usize| solid.place(corners[usize::from(face[n % face.len()])]);
            (0..face.len()).map(move |n| minus(place(n + 1), place(n)))
        });
        let across = edges.map(|way| length(plus_times(way, -dot(way, front), front)));
        across.fold(0., f64::max)
    });
    longest.reduce(f64::max)
}

/// How far an element reaches along a direction.
fn span(solid: &Solid, element: u32, way: Vector) -> [f64; 2] {
    let (corners, count) = solid.corners(element as usize);
    let along = corners[..count]
        .iter()
        .map(|node| dot(way, solid.place(*node)));
    along.fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)])
}

pub fn short(x: f64) -> f64 {
    format!("{x:.3e}").parse().unwrap_or(x)
}

pub fn shown(way: Vector) -> String {
    // Rounding must not leave a zero with a sign.
    let [x, y, z] = way.map(|x| (1e3 * x).round() / 1e3 + 0.);
    format!("({x}, {y}, {z})")
}
