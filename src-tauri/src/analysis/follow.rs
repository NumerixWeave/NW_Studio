//! Cracks over all steps: how they grow, and which one is which.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use super::body::Vector;
use super::crack_tables::{define, doubts, unit_of, without_number, Totals};
use super::cracks::{add_gone, amounts, beyond, find, Asked, Crack, Cracks, Damage};
use super::inputs::TimeUnit;
use super::job::{listed, over_steps, Progress};
use super::paths::{GoOn, Paths};
use super::question::Given;
use super::series::{Column, Row, Series};
use super::solid::Solid;
use super::units::{in_si, Kind};
use crate::view::facts::Analysis;
use crate::view::index::{Results, Shape, Step};
use crate::view::surface::NONE;

/// Tables of single cracks. The others are in the sums.
const MOST_TABLES: usize = 50;
/// Places in the row of a crack.
const EXTENSION: usize = 0;
const SPEED: usize = 5;

#[derive(Debug, Clone, Deserialize)]
pub struct Following {
    #[serde(flatten)]
    pub cracks: Asked,
    /// Saved steps in a row whose slope is the speed.
    pub window: usize,
    /// Of the part along the front of the crack, so that the area gives a mean length.
    #[serde(default)]
    pub width: Option<f64>,
    /// Where the crack grows to. Without it, growth to all sides counts as extension.
    #[serde(default)]
    pub along: Option<Along>,
}

/// A direction along x, y or z: 0, 1 or 2.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Along {
    pub axis: usize,
    pub is_high: bool,
}

impl Along {
    fn name(self) -> String {
        let sign = if self.is_high { "+" } else { "-" };
        format!("{sign}{}", ["x", "y", "z"][self.axis])
    }

    /// How far some elements reach, and the outer edge of the one that reaches farthest.
    fn reach(self, solid: &Solid, elements: &[u32]) -> (f64, Vector) {
        let sign = if self.is_high { 1.0 } else { -1.0 };
        let of = |element: &u32| {
            let (corners, count) = solid.corners(*element as usize);
            let far = corners[..count]
                .iter()
                .map(|node| sign * solid.place(*node)[self.axis])
                .fold(f64::MIN, f64::max);
            (far, *element)
        };
        // Of several that reach as far, the first.
        let farthest = |a: (f64, u32), b: (f64, u32)| if b.0 > a.0 { b } else { a };
        let (far, element) = elements.iter().map(of).fold((f64::MIN, NONE), farthest);
        let mut place = solid.middle(element as usize);
        place[self.axis] = sign * far;
        (far, place)
    }
}

/// Which crack a group is in a step.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Name {
    pub step: u64,
    /// The lowest one of the group, as in [`Crack::element`].
    pub element: u32,
    pub crack: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub step: u64,
    pub time: Option<f64>,
    pub crack: usize,
    /// The crack that it joins or splits off from.
    pub other: Option<usize>,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Followed {
    pub all: Series,
    /// The names of the cracks that have a table, and their tables, by the greatest length.
    pub cracks: Vec<(usize, Series)>,
    pub names: Vec<Name>,
    pub events: Vec<Event>,
}

/// A crack with its history.
struct Track {
    /// Its elements and its area in the first step.
    start: Vec<u32>,
    first_area: f64,
    /// Another crack has joined it.
    has_joined: bool,
    touches: BTreeSet<String>,
    cuts: bool,
    longest: f64,
    /// What can make its numbers mislead, with the first step.
    doubts: BTreeMap<&'static str, u64>,
    /// By step.
    rows: BTreeMap<u64, Vec<f64>>,
}

struct Tracks {
    all: Vec<Track>,
    /// The name of the last crack at each element, counted from 1; 0 for none.
    names: Vec<u32>,
    /// Those that were there in the last step that could be read.
    alive: BTreeSet<u32>,
    events: Vec<Event>,
}

impl Tracks {
    fn say(&mut self, step: &Step, crack: u32, other: Option<u32>, text: String) {
        self.events.push(Event {
            step: step.step,
            time: step.time,
            crack: crack as usize,
            other: other.map(|other| other as usize),
            text,
        });
    }

    /// Gives each crack of a step its name. A crack hands its name on to the one that has most of its
    /// elements. When several come together, the name of the one that had the most elements in it
    /// stays.
    fn name(&mut self, step: &Step, found: &Cracks) -> Vec<u32> {
        // How many elements each crack has from each earlier one.
        let mut shared: Vec<(usize, u32, usize)> = Vec::new();
        for (n, members) in found.members.iter().enumerate() {
            let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
            for element in members {
                let before = self.names[*element as usize];
                if before != 0 {
                    *counts.entry(before).or_default() += 1;
                }
            }
            shared.extend(counts.into_iter().map(|(before, count)| (count, before, n)));
        }
        // The most elements first; of two alike the older crack.
        shared.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut names = vec![0; found.cracks.len()];
        let mut heir: BTreeMap<u32, usize> = BTreeMap::new();
        // One that was gone for a while comes back only where no other goes on.
        for is_alive in [true, false] {
            let some = shared
                .iter()
                .filter(|(_, before, _)| self.alive.contains(before) == is_alive);
            for (_, before, n) in some {
                if heir.contains_key(before) || (!is_alive && names[*n] != 0) {
                    continue;
                }
                heir.insert(*before, *n);
                if names[*n] == 0 {
                    names[*n] = *before;
                }
            }
        }
        for (n, crack) in found.cracks.iter().enumerate() {
            if names[n] != 0 {
                continue;
            }
            self.all.push(Track {
                start: found.members[n].clone(),
                first_area: crack.area,
                has_joined: false,
                touches: BTreeSet::new(),
                cuts: false,
                longest: 0.0,
                doubts: BTreeMap::new(),
                rows: BTreeMap::new(),
            });
            names[n] = self.all.len() as u32;
            let from = shared
                .iter()
                .find(|(_, before, other)| *other == n && self.alive.contains(before))
                .map(|(_, from, _)| *from);
            let text = match from {
                Some(from) => format!("splits off from crack {from}"),
                None => "starts".into(),
            };
            let at = match crack.touches.is_empty() {
                true => " inside the part".into(),
                false => format!(" at {}", crack.touches.join(", ")),
            };
            self.say(step, names[n], from, text + &at);
            self.all[names[n] as usize - 1].touches = crack.touches.iter().cloned().collect();
        }
        for (before, n) in &heir {
            if !self.alive.contains(before) {
                self.say(step, *before, None, "is there again".into());
            } else if names[*n] != *before {
                let into = names[*n];
                self.all[into as usize - 1].has_joined = true;
                self.say(step, *before, Some(into), format!("joins crack {into}"));
            }
        }
        let gone: Vec<u32> = (self.alive.iter())
            .filter(|before| !heir.contains_key(before))
            .copied()
            .collect();
        for before in gone {
            self.say(
                step,
                before,
                None,
                "is no longer there, or too short".into(),
            );
        }
        self.alive = names.iter().copied().collect();
        for (members, name) in found.members.iter().zip(&names) {
            for element in members {
                self.names[*element as usize] = *name;
            }
        }
        for (crack, name) in found.cracks.iter().zip(&names) {
            let own = *name as usize - 1;
            for side in &crack.touches {
                if self.all[own].touches.insert(side.clone()) {
                    self.say(step, *name, None, format!("reaches {side}"));
                }
            }
            if crack.cuts && !self.all[own].cuts {
                self.all[own].cuts = true;
                self.say(step, *name, None, "cuts the part".into());
            }
        }
        names
    }
}

pub fn follow(
    results: &Results,
    solid: &Solid,
    asked: &Following,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
) -> Result<Followed, String> {
    let rule = &asked.cracks;
    rule.check()?;
    if asked.window < 2 {
        return Err("A speed needs at least two steps.".into());
    }
    if asked
        .width
        .is_some_and(|width| !width.is_finite() || width <= 0.0)
    {
        return Err("The width of the front must be a number above 0.".into());
    }
    if asked.along.is_some_and(|along| along.axis > 2) {
        return Err("A crack grows along x, y or z.".into());
    }
    let (limit, other) = rule.limits();
    let unit = |power| unit_of(results, power);
    let mut series = Series::new("cracks", columns_of_all(results, other));
    define(results, rule, &mut series)?;
    series.note("Spread damage: its share is that of the volume of the part before any erosion.");
    if let Err(why) = solid.whole() {
        series.doubt(format!("There is no volume and no thickness: {why}."));
    }
    let mut tracks = Tracks {
        all: Vec::new(),
        names: vec![0; solid.count],
        alive: BTreeSet::new(),
        events: Vec::new(),
    };
    let mut names = Vec::new();
    let mut all_doubts: BTreeMap<&'static str, u64> = BTreeMap::new();
    let mut gone = vec![false; solid.count];
    let mut knows_gone = false;
    let mut most_missing = 0;
    let go_on: GoOn = &|| results.go_on();
    let mut series = over_steps(results, series, is_stopped, tell, |step| {
        knows_gone |= add_gone(results, step.step, &mut gone)?;
        let is_there = match &rule.damage {
            Damage::Eroded => knows_gone,
            Damage::Value { field, .. } => step.fields.contains_key(field),
        };
        if !is_there {
            return Ok(None);
        }
        let amounts = amounts(results, step.step, &rule.damage)?;
        let search = |limit: f64| {
            let damage = &rule.damage;
            let marks = beyond(results, step.step, damage, amounts.as_deref(), limit, &gone)?;
            find(solid, rule, &marks, &gone, go_on)
        };
        let found = search(limit)?;
        let with_other = other.map(search).transpose()?;
        most_missing = most_missing.max(without_number(&amounts, &gone));
        let own = tracks.name(step, &found);
        for (n, (crack, name)) in found.cracks.iter().zip(&own).enumerate() {
            names.push(Name {
                step: step.step,
                element: crack.element,
                crack: *name as usize,
            });
            let track = &mut tracks.all[*name as usize - 1];
            let row = row_of(
                solid,
                asked,
                crack,
                &found.members[n],
                track,
                &with_other,
                go_on,
            )?;
            track.longest = track.longest.max(crack.way);
            track.rows.insert(step.step, row);
            for doubt in crack.doubts() {
                track.doubts.entry(doubt).or_insert(step.step);
            }
        }
        for doubt in doubts(&found) {
            all_doubts.entry(doubt).or_insert(step.step);
        }
        let mut row = totals(&Totals::of(&found.cracks));
        let spread = &found.spread;
        row.extend([
            spread.spots as f64,
            spread.volume.unwrap_or(f64::NAN),
            100.0 * spread.share.unwrap_or(f64::NAN),
        ]);
        let left = &found.parts.list;
        let size = |part: &(u32, usize, Option<f64>)| part.2.unwrap_or(part.1 as f64);
        let all: f64 = left.iter().map(size).sum();
        row.extend([
            left.len() as f64,
            100.0 * left.first().map_or(f64::NAN, size) / all,
        ]);
        if let Some(other) = &with_other {
            row.extend(totals(&Totals::of(&other.cracks)));
        }
        Ok(Some(row))
    })?;
    if most_missing > 0 {
        series.doubt(format!(
            "Up to {most_missing} elements have no number in this field in a step and count as not damaged."
        ));
    }
    tell_doubts(&all_doubts, &mut series);
    let mut order: Vec<usize> = (0..tracks.all.len()).collect();
    order.sort_by(|a, b| tracks.all[*b].longest.total_cmp(&tracks.all[*a].longest));
    if order.len() > MOST_TABLES {
        series.note(format!(
            "Only the {MOST_TABLES} longest of {} cracks have a table of their own.",
            order.len()
        ));
    }
    for event in &tracks.events {
        series.note(format!(
            "Step {}: crack {} {}.",
            event.step, event.crack, event.text
        ));
    }
    let mut cracks = Vec::new();
    let shear = shear_speed(results);
    for number in order.into_iter().take(MOST_TABLES) {
        let mut own = Series::new(
            format!("crack {}", number + 1),
            columns_of_one(asked, &unit),
        );
        own.status = series.status;
        define(results, rule, &mut own)?;
        let is_own = |event: &&Event| event.crack == number + 1 || event.other == Some(number + 1);
        for event in tracks.events.iter().filter(is_own) {
            own.note(format!(
                "Step {}: crack {} {}.",
                event.step, event.crack, event.text
            ));
        }
        let track = &tracks.all[number];
        about_growth(asked, track.has_joined, &mut own);
        tell_doubts(&track.doubts, &mut own);
        if series.rows.len() < results.steps.len() {
            let (done, all) = (series.rows.len(), results.steps.len());
            own.doubt(format!("Stopped after {done} of {all} steps."));
        }
        for row in &series.rows {
            let step = row.step.unwrap_or_default();
            let values = track.rows.get(&step).map(Vec::as_slice).unwrap_or_default();
            own.rows.push(own.row(step, row.time, values));
        }
        add_speed(asked.window, &mut own);
        if let Some(shear) = shear {
            doubt_speed(shear, &mut own);
        }
        cracks.push((number + 1, own.finish()));
    }
    Ok(Followed {
        all: series,
        cracks,
        names,
        events: tracks.events,
    })
}

fn tell_doubts(doubts: &BTreeMap<&'static str, u64>, series: &mut Series) {
    for (doubt, step) in doubts {
        series.doubt(format!("First in step {step}: {doubt}"));
    }
}

fn totals(of: &Totals) -> Vec<f64> {
    vec![
        of.cracks as f64,
        of.longest.unwrap_or(f64::NAN),
        of.length.unwrap_or(f64::NAN),
        of.area,
        of.volume.unwrap_or(f64::NAN),
    ]
}

fn columns_of_all(results: &Results, other: Option<f64>) -> Vec<Column> {
    let unit = |power| unit_of(results, power);
    let plain = || Some(String::new());
    let of_cracks = |more: &str| {
        vec![
            Column::new(format!("number of cracks{more}"), plain()),
            Column::new(format!("longest crack{more}"), unit(1)),
            Column::new(format!("length of all cracks with branches{more}"), unit(1)),
            Column::new(format!("area of all cracks{more}"), unit(2)),
            Column::new(format!("volume of all cracks{more}"), unit(3)),
        ]
    };
    let mut columns = of_cracks("");
    columns.extend([
        Column::new("spots of spread damage", plain()),
        Column::new("volume of spread damage", unit(3)),
        Column::new("share of spread damage", Some("%".into())),
        Column::new("parts that are left", plain()),
        Column::new("share of the largest part", Some("%".into())),
    ]);
    if let Some(other) = other {
        columns.extend(of_cracks(&format!(" at the limit {other:?}")));
    }
    columns
}

fn columns_of_one(asked: &Following, unit: &impl Fn(usize) -> Option<String>) -> Vec<Column> {
    // The name says what counts, since both are easily taken for growth ahead.
    let way = match asked.along {
        Some(along) => format!("along {}", along.name()),
        None => "to any side".into(),
    };
    let mut columns = vec![
        Column::new(format!("extension {way}"), unit(1)),
        Column::new("length", unit(1)),
        Column::new("tip x", unit(1)),
        Column::new("tip y", unit(1)),
        Column::new("tip z", unit(1)),
        Column::new(
            format!("speed {way}"),
            unit(1).map(|unit| format!("{unit} per unit of time")),
        ),
        Column::new("length with branches", unit(1)),
        Column::new("area", unit(2)),
        Column::new("volume", unit(3)),
        Column::new("thickness", unit(1)),
        Column::new("length by thickness", Some(String::new())),
    ];
    if let (_, Some(other)) = asked.cracks.limits() {
        columns.push(Column::new(
            format!("length at the limit {other:?}"),
            unit(1),
        ));
        columns.push(Column::new(format!("area at the limit {other:?}"), unit(2)));
    }
    if let Some(width) = asked.width {
        columns.push(Column::new(
            format!("mean length over a front of {width:?}"),
            unit(1),
        ));
        columns.push(Column::new(
            format!("mean extension over a front of {width:?}"),
            unit(1),
        ));
    }
    columns
}

fn row_of(
    solid: &Solid,
    asked: &Following,
    crack: &Crack,
    members: &[u32],
    track: &Track,
    with_other: &Option<Cracks>,
    go_on: GoOn,
) -> Result<Vec<f64>, String> {
    let (extension, tip) = match asked.along {
        Some(along) => {
            let (far, tip) = along.reach(solid, members);
            (far - along.reach(solid, &track.start).0, tip)
        }
        // The way from its own start can end anywhere in the other crack from then on.
        None if track.has_joined => (f64::NAN, [f64::NAN; 3]),
        None => match Paths::new(solid, members, go_on)?.beyond_start(&track.start)? {
            Some((extension, tip)) => (extension, tip.place),
            None => (f64::NAN, [f64::NAN; 3]),
        },
    };
    let mut row = vec![
        extension,
        crack.length.unwrap_or(f64::NAN),
        tip[0],
        tip[1],
        tip[2],
        // The speed needs all steps.
        f64::NAN,
        crack.with_branches.unwrap_or(f64::NAN),
        crack.area,
        crack.volume.unwrap_or(f64::NAN),
        crack.thickness.unwrap_or(f64::NAN),
        crack.slenderness().unwrap_or(f64::NAN),
    ];
    if let Some(other) = with_other {
        // The crack there that has the most elements of this one.
        let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
        for element in members {
            let there = other.crack_of[*element as usize];
            if there != NONE {
                *counts.entry(there).or_default() += 1;
            }
        }
        let most = counts.into_iter().max_by_key(|(_, count)| *count);
        let there = most.map(|(n, _)| &other.cracks[n as usize]);
        row.push(there.map_or(f64::NAN, |crack| crack.length.unwrap_or(f64::NAN)));
        row.push(there.map_or(f64::NAN, |crack| crack.area));
    }
    if let Some(width) = asked.width {
        row.push(crack.area / width);
        row.push((crack.area - track.first_area) / width);
    }
    Ok(row)
}

fn about_growth(asked: &Following, has_joined: bool, series: &mut Series) {
    if let Some(along) = asked.along {
        let name = along.name();
        series.note(format!(
            "Extension along {name}: how far the crack reaches that way, less how far it did in the \
             first step in which it was long enough. It is that of the farthest place of the front, not \
             a mean, and growth to other sides does not count. When another crack joins, its reach \
             counts too."
        ));
        series.note(format!(
            "Tip: the outer edge of the element that reaches farthest along {name}, or of the first of \
             several."
        ));
    } else {
        series.doubt(
            "Extension to any side: the longest of the shortest ways through the crack from any element \
             that it had in the first step in which it was long enough, from middle to middle. It is \
             zero in that step. Growth along the front and in thickness counts like growth ahead, so it \
             is not for a resistance curve. For growth ahead, say where the crack grows to.",
        );
        series.note(
            "Tip: the end of that way, at the outer edge of its last element. It can change from one \
             side of the crack to the other.",
        );
        if has_joined {
            series.doubt(
                "There is no extension, speed and tip from the step on in which another crack joins, \
                 because this way can then end on any side. Say where the crack grows to.",
            );
        }
    }
    series.note(format!(
        "Speed: the slope of the straight line that fits the extension best over {} saved steps around \
         each, fewer at both ends. The extension grows by whole elements, so the speed of a short \
         window jumps.",
        asked.window
    ));
    if let Some(width) = asked.width {
        series.note(format!(
            "Mean length: area by the width {width:?} of the front, which you have given. For a crack \
             through the thickness it is the mean of the length over the front. Mean extension: the \
             same, less that in the first step in which the crack was long enough. The area of a crack \
             that joins counts from then on."
        ));
    }
}

/// The speed of shear waves in the units of the speeds in the tables, the highest of all materials. `None` when the run
/// is static, does not name the constants, or names only some of the units.
fn shear_speed(results: &Results) -> Option<f64> {
    let (Some(Ok(Analysis::Dynamic)), Shape::Mesh(mesh)) = (&results.analysis, &results.shape)
    else {
        return None;
    };
    let time = TimeUnit::of(results, &Given::default()).ok()?;
    let speeds = mesh.materials.iter().map(|own| {
        let own = own.as_ref().ok()?;
        (own.check_density().and(own.check_elastic())).ok()?;
        let shear = 0.5 * own.youngs_modulus? / (1.0 + own.poissons_ratio?);
        let speed = (shear / own.density?).sqrt();
        let units = (
            &own.modulus_unit,
            &own.density_unit,
            &mesh.length_unit,
            &time,
        );
        match units {
            // All numbers are in the units of the run.
            (None, None, None, None) => Some(speed),
            (Some(modulus), Some(density), Some(long), Some(time)) => {
                let square = in_si(Kind::Modulus, modulus)? / in_si(Kind::Density, density)?;
                Some(speed * square.sqrt() * time.in_si / in_si(Kind::Length, long)?)
            }
            _ => None,
        }
    });
    let speeds: Option<Vec<f64>> = speeds.collect();
    speeds?.into_iter().reduce(f64::max)
}

/// A speed above that of shear waves is the slope of a jump.
fn doubt_speed(shear: f64, series: &mut Series) {
    let is_above = |row: &&Row| row.values[SPEED].is_some_and(|speed| speed > shear);
    let steps: Vec<u64> = series
        .rows
        .iter()
        .filter(is_above)
        .filter_map(|row| row.step)
        .collect();
    if !steps.is_empty() {
        series.doubt(format!(
            "The speed in {} is above that of shear waves, {shear:.4}. A crack that opens does not grow so fast. It has \
             jumped, or a new crack ahead has joined it, or a wide zone fails at once. So this is no speed of a crack.",
            listed(&steps)
        ));
    }
}

fn add_speed(window: usize, series: &mut Series) {
    let points: Vec<Option<(f64, f64)>> = (series.rows.iter())
        .map(|row| row.time.zip(row.values[EXTENSION]))
        .collect();
    let mut has_none = false;
    for (n, row) in series.rows.iter_mut().enumerate() {
        if points[n].is_none() {
            has_none |= row.values[EXTENSION].is_some();
            continue;
        }
        let first = n.saturating_sub((window - 1) / 2);
        let end = (n + window / 2 + 1).min(points.len());
        let some: Vec<(f64, f64)> = points[first..end].iter().flatten().copied().collect();
        row.values[SPEED] = slope(&some);
    }
    if has_none {
        series.note("There is no speed where the run names no time.");
    }
}

/// Of the line with the least squares.
fn slope(points: &[(f64, f64)]) -> Option<f64> {
    let count = points.len() as f64;
    let mean = |of: fn(&(f64, f64)) -> f64| points.iter().map(of).sum::<f64>() / count;
    let (x, y) = (mean(|p| p.0), mean(|p| p.1));
    let across: f64 = points.iter().map(|p| (p.0 - x).powi(2)).sum();
    let both: f64 = points.iter().map(|p| (p.0 - x) * (p.1 - y)).sum();
    (across > 0.0)
        .then_some(both / across)
        .filter(|x| x.is_finite())
}
