//! The difference of two runs: a number of this run less the same number of another one, at the places
//! of this run.
//!
//! When both have the same mesh, the numbers at the same node or element are compared. Otherwise the
//! other run is read at the places of this one: the shape functions of the element around a place give
//! its value from those at the nodes, which are recovered for a field at integration points. An element
//! has the mean of such values over a few points, because its own number is a mean over it too.
//!
//! Steps go together by their time or their number. No value is made up between two steps.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use super::asks::{about_field, Ask, Needed};
use super::body::{length, minus, Inner, Vector};
use super::containing::{Elements, Inside, Search, There};
use super::curves;
use super::fits::short;
use super::inputs::{with_answers, Measure, TimeUnit};
use super::job::{over_some, Problem, Progress};
use super::question::Given;
use super::selection::{Change, Kind, Rule as Choosing, Selection};
use super::series::{Column, Row, Series};
use super::units::{between, kind_of};
use super::values::{alive, length_of, volumes, Which};
use crate::elements::Rule;
use crate::view::facts::STRESS;
use crate::view::field::{own, Over, Reduce, Reducer};
use crate::view::index::{At, Field, Mesh, Number, Shape, Step};
use crate::view::open::{Opened, Wanted};
use crate::view::recovery::{points_of, Everywhere, Regions};
use crate::view::surface::NONE;
use crate::view::tensor::{is_without_unit, Choice, Invariant};

/// A relative difference needs a value of the other run that is at least this part of its largest one.
const LEAST_SHARE: f64 = 0.01;
/// Entries of the list of the largest differences, and how far they are apart, as a part of the size of
/// the body. Without that all of them would lie around one place.
const LISTED: usize = 10;
const APART: f64 = 0.05;
/// Of so many largest differences the list is made.
const LOOKED_AT: usize = 100_000;
/// Times that differ less than this part of the largest one are the same.
const SAME_TIME: f64 = 1e-6;
/// Two bodies whose sizes differ by more than this factor have different units, unless both are named.
const OTHER_UNIT: f64 = 9.;
/// A difference of an edge of the bodies that is said, as part of the size.
const OTHER_SIZE: f64 = 0.01;
/// Two sides of a crack have the same value up to this part of it.
const SAME_VALUE: f64 = 1e-6;
/// Places in the other mesh are kept in memory, 32 bytes each.
const MOST_PLACES: usize = 100_000_000;
/// Items that one processor takes at a time.
const SHARE: usize = 1 << 10;

/// Which steps of the two runs go together.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Matching {
    /// Each is the nearest in time to the other one.
    Time,
    Number,
    /// This step of the other run, for all.
    Step(u64),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Asked {
    pub field: String,
    pub reduce: Reduce,
    #[serde(default)]
    pub over: Over,
    /// Values at nodes, recovered from those at the integration points.
    #[serde(default)]
    pub recovered: bool,
    /// The field of the other run. Without it, the one of the same name.
    #[serde(default)]
    pub other_field: Option<String>,
    pub matching: Matching,
    /// In percent of the other run, where that has a meaning.
    #[serde(default)]
    pub is_relative: bool,
    /// The user has said that what only one run names is the same in the other.
    #[serde(default)]
    pub is_agreed: bool,
    /// What the user says about this run, and about the other one.
    #[serde(default)]
    pub given: Given,
    #[serde(default)]
    pub other_given: Given,
    /// For the texts.
    pub other_name: String,
}

/// The same number in both runs, with what the user has said about it.
struct Pair {
    field: Field,
    other: Field,
    other_name: String,
    /// What the number is made of in the other run, whose components can have other places.
    other_reduce: Reduce,
    choice: Choice,
    /// Gives a number of the other run the unit of this one.
    factor: f64,
    /// Gives a place of this run the unit of the other one.
    length: f64,
    times: Times,
    /// The unit of length of both runs is known.
    has_lengths: bool,
    /// That of this run.
    length_unit: Option<String>,
    /// What only one run names, and what each run has a question for.
    needs: [Needed; 2],
    /// What only one run names and no question asks.
    asks: Vec<String>,
    /// What none of them names.
    unnamed: Vec<String>,
    /// What the user has said about each run.
    stated: Vec<String>,
}

/// How the times of the two runs go together.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Times {
    /// This gives a time of the other run the unit of this one.
    By(f64),
    /// Nothing tells both units. They are compared as they are, and the text can say more.
    Unknown(Option<[&'static str; 2]>),
    /// The units of this run and of the other one differ, and the user has not named both.
    Apart([&'static str; 2]),
}

impl Times {
    fn of(run: &Opened, other: &Opened, given: &[Given; 2]) -> Result<Self, String> {
        let of = |run: &Opened, given: &Given| TimeUnit::of(&run.results, given);
        let names = ["this run", "the other run"];
        Ok(match [of(run, &given[0])?, of(other, &given[1])?] {
            [Some(own), Some(other)] if own.in_si == other.in_si => Self::By(1.),
            [Some(own), Some(other)] if own.is_given && other.is_given => {
                Self::By(other.in_si / own.in_si)
            }
            [Some(own), Some(other)] => Self::Apart([own.name(), other.name()]),
            [Some(own), None] if own.is_given => Self::Unknown(Some([own.name(), names[1]])),
            [None, Some(other)] if other.is_given => Self::Unknown(Some([other.name(), names[0]])),
            _ => Self::Unknown(None),
        })
    }

    fn factor(self) -> f64 {
        match self {
            Self::By(factor) => factor,
            _ => 1.,
        }
    }

    fn check(self, matching: Matching) -> Result<(), String> {
        match (self, matching) {
            (Self::Apart([own, other]), Matching::Time) => Err(format!(
                "By their units the times are in {own} here and in {other} in the other run, so steps cannot \
                 go together by time. Name the units of both runs as one of the systems, or match the steps \
                 by their number."
            )),
            _ => Ok(()),
        }
    }

    fn note(self) -> String {
        let start = "Steps go together when each is the nearest in time to the other one.";
        let rest = match self {
            Self::By(1.) => "By their units both runs have the same unit of time.",
            Self::By(_) => {
                "The times of the other run are converted to the unit of time of this one."
            }
            _ => "A run names no unit of time, so the times are compared as they are.",
        };
        format!("{start} {rest}")
    }

    /// `None` when the times can be compared.
    fn doubt(self, matching: Matching) -> Option<String> {
        match (self, matching) {
            (Self::Unknown(Some([unit, run])), Matching::Time) => Some(format!(
                "One run has its times in {unit}, and nothing tells the unit of time of {run}. The steps go \
                 together only when it is the same."
            )),
            _ => None,
        }
    }
}

/// What two names say about each other.
enum Same {
    Yes,
    No,
    /// Only one is there.
    Half,
    /// None is there.
    Unnamed,
}

fn compared<T>(own: Option<T>, other: Option<T>, is_same: impl Fn(&T, &T) -> bool) -> Same {
    match (own, other) {
        (Some(a), Some(b)) if is_same(&a, &b) => Same::Yes,
        (Some(_), Some(_)) => Same::No,
        (None, None) => Same::Unnamed,
        _ => Same::Half,
    }
}

fn quoted(name: Option<&str>) -> String {
    name.map_or("nothing".into(), |name| format!("{name:?}"))
}

fn first_field<'a>(run: &'a Opened, name: &str) -> Option<&'a Field> {
    let mut steps = run.results.steps.iter();
    steps.find_map(|step| step.fields.get(name))
}

fn has_quantity(field: &Field, wanted: &str) -> bool {
    field.quantity.as_deref() == Some(wanted)
}

fn is_tensor(field: &Field) -> bool {
    matches!(field.quantity.as_deref(), Some("stress" | "strain"))
}

impl Pair {
    /// The error says why these two numbers have no difference.
    fn new(run: &Opened, other: &Opened, asked: &Asked) -> Result<Self, String> {
        let field = first_field(run, &asked.field)
            .ok_or_else(|| format!("This run has no field {:?}.", asked.field))?;
        let other_name = asked.other_field.as_ref().unwrap_or(&asked.field);
        let of_other = first_field(other, other_name).ok_or_else(|| {
            format!("The other run has no field {other_name:?}. Choose the field that is the same.")
        })?;
        let given = [
            asked.given.of_field(&asked.field),
            asked.other_given.of_field(other_name),
        ];
        let times = Times::of(run, other, &given);
        let (field, own_length) = with_answers(&run.results, &given[0], &asked.field, field)?;
        let (of_other, other_length) =
            with_answers(&other.results, &given[1], other_name, of_other)
                .map_err(|why| format!("In the other run: {why}"))?;
        let both = [&field, &of_other];
        let mut needs = [Needed::default(); 2];
        let (mut asks, mut unnamed) = (Vec::new(), Vec::new());
        let mut check = |found: Same, what: &str, refusal: String| match found {
            Same::Yes => Ok(()),
            Same::No => Err(refusal),
            Same::Half => {
                asks.push(what.to_string());
                Ok(())
            }
            Same::Unnamed => {
                unnamed.push(what.to_string());
                Ok(())
            }
        };
        let quantities = both.map(|field| field.quantity.as_deref());
        if quantities.contains(&Some("eroded")) {
            return Err("Eroded elements have no difference here. Compare the cracks.".into());
        }
        if quantities != [None, None] {
            let found = compared(quantities[0], quantities[1], |a, b| a == b);
            let refusal = format!(
                "The two fields are not the same quantity: {} here and {} in the other run.",
                quoted(quantities[0]),
                quoted(quantities[1])
            );
            check(found, "what the field is", refusal)?;
        }
        let has_measure = both
            .iter()
            .any(|field| field.measure.is_some() || is_tensor(field));
        if has_measure {
            let words = both.map(|field| field.measure.as_deref().map(str::trim));
            // "Cauchy" and "Cauchy stress" are one measure.
            let is_same = |a: &&str, b: &&str| {
                let known = Measure::read(a);
                a.eq_ignore_ascii_case(b) || (known.is_some() && known == Measure::read(b))
            };
            let found = compared(words[0], words[1], is_same);
            let refusal = format!(
                "The two runs have different measures: {} here and {} in the other run. Their \
                 difference would also be that of the measures, not only of the runs.",
                quoted(words[0]),
                quoted(words[1])
            );
            let silent = usize::from(words[0].is_some());
            match found {
                Same::Half if has_quantity(both[silent], STRESS) => needs[silent].measure = true,
                found => check(found, "the measure of the stress or strain", refusal)?,
            }
        }
        let is_strain = quantities.contains(&Some("strain"));
        let power = match asked.reduce {
            Reduce::Invariant(which) if which.jumps() => {
                return Err(
                    "The signed equivalent stress jumps between plus and minus, so a small \
                            change would look like a large difference. Take the equivalent stress."
                        .into(),
                )
            }
            Reduce::Invariant(which) => which.power(),
            _ => 1,
        };
        let mut factor = 1.;
        if power != 0 {
            let units = both.map(|field| match is_strain && is_without_unit(field) {
                true => Some(""),
                false => field.unit.as_deref(),
            });
            let found = compared(units[0], units[1], |a, b| between(b, a).is_some());
            let refusal = format!(
                "The units are {} here and {} in the other run, and Studio cannot convert them.",
                quoted(units[0]),
                quoted(units[1])
            );
            let silent = usize::from(units[0].is_some());
            let kind = both[silent].quantity.as_deref().and_then(kind_of);
            match found {
                Same::Half if kind.is_some() => needs[silent].unit = true,
                found => check(found, "the unit of the field", refusal)?,
            }
            if let [Some(own), Some(other)] = units {
                factor = between(other, own).unwrap_or(1.).powi(power);
            }
        }
        let other_reduce = match asked.reduce {
            Reduce::Component(place) => {
                let name = field.components.get(place);
                match (name, of_other.components.is_empty()) {
                    (Some(name), false) => {
                        let place = place_of(name, &of_other).ok_or_else(|| {
                            format!("The field of the other run has no component {name:?}.")
                        })?;
                        let shears = both.map(|field| field.shear.as_deref());
                        let mut letters = name.chars();
                        if is_strain && letters.next() != letters.next() {
                            let found = compared(shears[0], shears[1], |a, b| a == b);
                            let refusal =
                                "The shear strain is half the change of an angle in one run \
                                           and all of it in the other.";
                            check(found, "the kind of the shear strain", refusal.into())?;
                        }
                        Reduce::Component(place)
                    }
                    (None, true) if field.width() == of_other.width() => asked.reduce,
                    _ if field.width() == of_other.width() => {
                        check(Same::Half, "the order of the components", String::new())?;
                        asked.reduce
                    }
                    _ => {
                        return Err(format!(
                            "The fields have {} and {} numbers at a place.",
                            field.width(),
                            of_other.width()
                        ))
                    }
                }
            }
            reduce => reduce,
        };
        Reducer::new(asked.reduce, &field)?;
        Reducer::new(other_reduce, &of_other).map_err(|why| format!("In the other run: {why}"))?;
        let units = [own_length.as_deref(), other_length.as_deref()];
        let refusal = format!(
            "The lengths are in {} here and in {} in the other run, and Studio cannot convert them.",
            quoted(units[0]),
            quoted(units[1])
        );
        let found = compared(units[0], units[1], |a, b| between(a, b).is_some());
        match found {
            Same::Half => needs[usize::from(units[0].is_some())].length = true,
            found => check(found, "the unit of length", refusal)?,
        }
        let length = match units {
            [Some(own), Some(other)] => between(own, other).unwrap_or(1.),
            _ => 1.,
        };
        let has_lengths = !units.contains(&None);
        let stated = [
            (&given[0], run, "this run"),
            (&given[1], other, "the other run"),
        ];
        let stated = stated.into_iter().filter_map(|(given, run, name)| {
            let words = given.stated(run, |_| true)?;
            Some(words.replacen("not from the run", &format!("not from {name}"), 1))
        });
        Ok(Self {
            choice: Choice::new(asked.reduce, &field),
            other_name: other_name.clone(),
            other_reduce,
            factor,
            length,
            times: times?,
            has_lengths,
            stated: stated.collect(),
            length_unit: own_length,
            needs,
            asks,
            unnamed,
            field,
            other: of_other,
        })
    }

    /// Before anything is computed, the user has to say what only one run names.
    fn check_agreed(&self, asked: &Asked) -> Result<(), String> {
        self.times.check(asked.matching)?;
        for (needed, name) in self.needs.iter().zip(["this run", "the other run"]) {
            let all = [
                (needed.unit, "the unit of the field"),
                (needed.length, "the unit of length"),
                (needed.measure, "the measure of the stress"),
            ];
            let all = all.iter().filter(|(is_needed, _)| *is_needed);
            let all: Vec<_> = all.map(|(_, what)| *what).collect();
            if !all.is_empty() {
                return Err(format!(
                    "Only one of the two runs names {}. Answer the questions about {name}.",
                    all.join(" and ")
                ));
            }
        }
        match self.asks.is_empty() || asked.is_agreed {
            true => Ok(()),
            false => Err(format!(
                "Only one of the two runs names {}. Say that it is the same in both.",
                self.asks.join(", ")
            )),
        }
    }

    /// What has to stand beside the numbers.
    fn doubts(&self) -> Vec<String> {
        let mut all = self.stated.clone();
        if !self.asks.is_empty() {
            all.push(format!(
                "From the user, not from the runs: the same in both is {}.",
                self.asks.join(", ")
            ));
        }
        if !self.unnamed.is_empty() {
            all.push(format!(
                "None of the two runs names {}. The difference holds only when it is the same in both.",
                self.unnamed.join(", ")
            ));
        }
        all
    }
}

/// xy stands for yx too in a symmetric tensor.
fn place_of(name: &str, field: &Field) -> Option<usize> {
    let place = |name: &str| field.components.iter().position(|other| other == name);
    let is_symmetric = is_tensor(field) && field.width() == 6;
    let turned = || name.chars().rev().collect::<String>();
    place(name).or_else(|| is_symmetric.then(turned).and_then(|name| place(&name)))
}

/// What the user can say about both runs.
#[derive(Debug, Serialize)]
pub struct Facts {
    pub own: Vec<Ask>,
    pub other: Vec<Ask>,
}

/// The questions stay when they are answered, and also when the numbers cannot be compared, because an
/// answer can be the reason.
pub(crate) fn facts(run: &Opened, other: &Opened, asked: &Asked) -> Facts {
    let pair = Pair::new(run, other, asked);
    let [own, of_other] = pair.map_or_else(|_| Default::default(), |pair| pair.needs);
    let of = |run: &Opened, given: &Given, name: &str, needed: Needed| {
        let field = first_field(run, name);
        field.map_or_else(Vec::new, |field| {
            about_field(&run.results, given, (name, field), needed)
        })
    };
    let other_name = asked.other_field.as_ref().unwrap_or(&asked.field);
    Facts {
        own: of(run, &asked.given, &asked.field, own),
        other: of(other, &asked.other_given, other_name, of_other),
    }
}

/// For each step of this run, the place of the one of the other run that goes with it. `factor` gives a time
/// of the other run the unit of this one.
pub fn partners(
    own: &[Step],
    other: &[Step],
    matching: Matching,
    factor: f64,
) -> Vec<Option<usize>> {
    let nearest = |time: f64, all: &[Step], factor: f64| {
        let ways = all.iter().enumerate();
        let ways = ways.filter_map(|(n, step)| Some((n, (step.time? * factor - time).abs())));
        ways.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n)
    };
    let of_step = |(n, step): (usize, &Step)| match matching {
        Matching::Number => other.iter().position(|one| one.step == step.step),
        Matching::Step(number) => other.iter().position(|one| one.step == number),
        Matching::Time => {
            let partner = nearest(step.time?, other, factor)?;
            // Else many steps would go with the last one of a run that ended earlier.
            (nearest(other[partner].time? * factor, own, 1.)? == n).then_some(partner)
        }
    };
    own.iter().enumerate().map(of_step).collect()
}

fn no_partner(step: &Step, other: &[Step], matching: Matching) -> String {
    match matching {
        Matching::Time if step.time.is_none() || other.iter().all(|one| one.time.is_none()) => {
            "The times of the steps are not named in both runs. Match them by their number.".into()
        }
        Matching::Time => format!(
            "No step of the other run goes with step {}: its time {:?} lies nearest to none of them. \
             Nothing is computed between steps. Choose a step of the other run.",
            step.step,
            step.time.unwrap_or(f64::NAN)
        ),
        _ => format!(
            "The other run has no step {}.",
            match matching {
                Matching::Step(number) => number,
                _ => step.step,
            }
        ),
    }
}

/// How far two times are apart, when they are not the same, in the unit of this run. `None` also when their
/// units differ and nobody has named them.
fn apart(own: Option<f64>, other: Option<f64>, times: Times) -> Option<f64> {
    if matches!(times, Times::Apart(_)) {
        return None;
    }
    let (own, other) = (own?, other? * times.factor());
    let way = (other - own).abs();
    (way > SAME_TIME * own.abs().max(other.abs())).then_some(way)
}

/// What gets a number: elements, nodes, or the sides of nodes where regions meet.
enum Items {
    Elements(usize),
    Nodes {
        /// An element at each node, `NONE` for one that has none.
        element: Vec<u32>,
        /// The other sides of nodes at which several regions meet: node, region, and an element of it.
        more: Vec<(u32, i64, u32)>,
    },
}

impl Items {
    fn nodes(elements: &Elements, regions: Option<&Regions>) -> Self {
        let mut element = vec![NONE; elements.places.len()];
        let mut more = Vec::new();
        for number in 0..elements.count() {
            for node in elements.of(number).1 {
                let first = &mut element[*node as usize];
                if *first == NONE {
                    *first = number as u32;
                } else if let Some(regions) = regions {
                    let region = regions.of(number as u32);
                    if region != regions.of(*first) {
                        more.push((*node, region, number as u32));
                    }
                }
            }
        }
        more.par_sort_unstable();
        more.dedup_by_key(|(node, region, _)| (*node, *region));
        Self::Nodes { element, more }
    }

    fn count(&self) -> usize {
        match self {
            Self::Elements(count) => *count,
            Self::Nodes { element, more } => element.len() + more.len(),
        }
    }

    /// The element or the node of an item, for the reader.
    fn number(&self, item: usize) -> usize {
        match self {
            Self::Nodes { element, more } if item >= element.len() => {
                more[item - element.len()].0 as usize
            }
            _ => item,
        }
    }

    /// An element that the item belongs to.
    fn element(&self, item: usize) -> Option<u32> {
        let element = match self {
            Self::Elements(_) => item as u32,
            Self::Nodes { element, more } => match item.checked_sub(element.len()) {
                None => element[item],
                Some(place) => more[place].2,
            },
        };
        (element != NONE).then_some(element)
    }

    /// That of a node, seen from an element.
    fn of_node(&self, node: u32, owner: u32, regions: Option<&Regions>) -> usize {
        let (Self::Nodes { element, more }, Some(regions)) = (self, regions) else {
            return node as usize;
        };
        let region = regions.of(owner);
        let place =
            more.binary_search_by_key(&(node, region), |(node, region, _)| (*node, *region));
        place.map_or(node as usize, |place| element.len() + place)
    }

    fn is_nodes(&self) -> bool {
        matches!(self, Self::Nodes { .. })
    }

    fn noun(&self, count: usize) -> &'static str {
        match (self, count) {
            (Self::Elements(_), 1) => "element",
            (Self::Elements(_), _) => "elements",
            (_, 1) => "node",
            _ => "nodes",
        }
    }
}

/// Places of the items in the other mesh.
struct Places {
    /// For each item.
    count: usize,
    /// `None` outside of the other body.
    at: Vec<Option<Inside>>,
    /// The part of each place in the number of its item.
    shares: Vec<f32>,
    /// Where the other mesh has a crack and this one has none: the place in `at`, and the element on
    /// another side.
    more: Vec<(usize, Inside)>,
}

/// The elements on other sides than that of the first, at a place where the other mesh is split.
fn split(search: &Search, place: Vector, towards: &[Option<Vector>], first: Inside) -> Vec<Inside> {
    let mut sides = vec![first];
    for towards in towards {
        search.more_sides(place, *towards, &mut sides);
    }
    sides.split_off(1)
}

impl Places {
    fn find(
        items: &Items,
        (own, regions): (&Elements, Option<&Regions>),
        other: &Elements,
        length: f64,
        points: usize,
    ) -> Result<Self, String> {
        let search = Search::new(other)?;
        let scaled = |place: Vector| place.map(|x| length * x);
        if items.is_nodes() {
            let of_item = |item: usize| {
                let middle = scaled(own.middle(items.element(item)? as usize));
                search.find(scaled(own.places[items.number(item)]), Some(middle), None)
            };
            let there: Vec<_> = (0..items.count()).into_par_iter().map(of_item).collect();
            // On a face of a crack of this body too, all elements of the node are on one side.
            let is_split = |there: &Option<There>| there.as_ref().is_some_and(|one| one.is_split);
            let splits = there.iter().enumerate().filter(|(_, one)| is_split(one));
            let mut middles: HashMap<usize, Vec<Option<Vector>>> =
                splits.map(|(item, _)| (item, Vec::new())).collect();
            if !middles.is_empty() {
                for number in 0..own.count() {
                    for node in own.of(number).1 {
                        let item = items.of_node(*node, number as u32, regions);
                        if let Some(all) = middles.get_mut(&item) {
                            all.push(Some(scaled(own.middle(number))));
                        }
                    }
                }
            }
            let at: Vec<_> = there
                .iter()
                .map(|one| one.as_ref().map(|one| one.inside))
                .collect();
            let of_split = |(item, middles): (usize, Vec<_>)| {
                let place = scaled(own.places[items.number(item)]);
                let sides = at[item].map(|first| split(&search, place, &middles, first));
                let sides = sides.unwrap_or_default().into_iter();
                sides.map(move |side| (item, side)).collect::<Vec<_>>()
            };
            return Ok(Self {
                count: 1,
                shares: vec![1.; at.len()],
                more: middles.into_par_iter().flat_map_iter(of_split).collect(),
                at,
            });
        }
        let kinds: Vec<Vec<Inner>> = [10, 12, 13, 24, 25]
            .map(|vtk_type| inner_points(vtk_type, points))
            .into();
        let of_kind = |vtk_type: u8| match vtk_type {
            10 => &kinds[0],
            12 => &kinds[1],
            13 => &kinds[2],
            24 => &kinds[3],
            _ => &kinds[4],
        };
        let kinds_there = (0..own.count()).into_par_iter();
        let count = kinds_there
            .map(|n| of_kind(own.of(n).0.vtk_type).len())
            .max();
        let count = count.unwrap_or(1);
        if own.count().saturating_mul(count) > MOST_PLACES {
            return Err(format!(
                "This mesh has {} elements, too many to look up in another mesh.",
                own.count()
            ));
        }
        let mut at = vec![None; own.count() * count];
        let mut shares = vec![0_f32; at.len()];
        let more = Mutex::new(Vec::new());
        let work = at
            .par_chunks_mut(count * SHARE)
            .zip(shares.par_chunks_mut(count * SHARE));
        work.enumerate().for_each(|(block, (at, shares))| {
            let mut last = None;
            let (mut corners, mut slopes) = (Vec::new(), Vec::new());
            let rows = at.chunks_mut(count).zip(shares.chunks_mut(count));
            for (row, (at, shares)) in rows.enumerate() {
                let number = block * SHARE + row;
                let (element, nodes) = own.of(number);
                corners.clear();
                corners.extend(nodes.iter().map(|node| own.places[*node as usize]));
                let mut whole = 0.;
                let inner = of_kind(element.vtk_type);
                let points = at.iter_mut().zip(shares.iter_mut()).zip(inner);
                for (n, ((at, share), inner)) in points.enumerate() {
                    let volume = inner.place(&corners, &mut slopes).unwrap_or(f64::NAN).abs();
                    whole += volume;
                    *share = volume as f32;
                    let place = scaled(own.place(number, &inner.shape));
                    let there = search.find(place, None, last);
                    *at = there.as_ref().map(|there| there.inside);
                    last = at.map(|inside| inside.element);
                    if let Some(There {
                        inside,
                        is_split: true,
                    }) = there
                    {
                        // The point is in the middle of the material here, so all sides count.
                        let sides = split(&search, place, &[None], inside).into_iter();
                        let sides = sides.map(|side| (number * count + n, side));
                        let mut more = more.lock().unwrap_or_else(PoisonError::into_inner);
                        more.extend(sides);
                    }
                }
                // One without a usable shape keeps shares that are not a number, and gets no value.
                shares.iter_mut().for_each(|share| *share /= whole as f32);
            }
        });
        let more = more.into_inner().unwrap_or_else(PoisonError::into_inner);
        Ok(Self {
            count,
            at,
            shares,
            more,
        })
    }
}

/// Points over which the mean of an element is taken. A single integration point stands for itself.
fn inner_points(vtk_type: u8, points: usize) -> Vec<Inner> {
    let element = crate::elements::Element::of(vtk_type).expect("the kind is known");
    let rule = match vtk_type {
        10 | 12 if points == 1 => Rule::of(vtk_type, 1, None),
        10 | 24 => Rule::of(24, 4, None),
        13 => Rule::of_shape(13, 6),
        12 | 25 => Rule::of(12, 8, None),
        _ => None,
    };
    let middle = crate::elements::Point {
        at: element.middle(),
        weight: element.volume,
    };
    let points = rule.map_or(vec![middle], |rule| rule.points);
    points
        .iter()
        .map(|point| Inner::new(element, point))
        .collect()
}

/// The fits of a run, for the eroded elements that the text names.
type Fits = Mutex<Option<(String, Arc<Everywhere>)>>;

/// What stays the same in all steps.
struct Fixed {
    is_same_mesh: bool,
    /// Edges of the boxes around the two bodies in the unit of this run, when they differ.
    edges: Option<[Vector; 2]>,
    items: Items,
    own: Elements,
    other: Elements,
    regions: Option<Regions>,
    /// Without them the numbers at the same items are compared.
    places: Option<Places>,
    /// Volume behind each item, or why there is none.
    weights: Result<Vec<f32>, String>,
    own_fits: Fits,
    other_fits: Fits,
    /// Why the values between the points of the other run are those of its elements.
    no_fits: Option<String>,
}

fn mesh_of(run: &Opened) -> Result<&Mesh, String> {
    match &run.results.shape {
        Shape::Mesh(mesh) => Ok(mesh),
        Shape::Grid(_) => Err("This run has a grid, not a mesh.".into()),
    }
}

/// Everything that decides whether [`Fixed`] can be used again.
type Key = (String, String, bool, String, bool, u64);

fn key_of(other: &Opened, pair: &Pair, asked: &Asked) -> Key {
    let other_field = asked.other_field.as_ref().unwrap_or(&asked.field);
    (
        other.name(),
        asked.field.clone(),
        asked.recovered,
        other_field.clone(),
        asked.over == Over::Mean,
        pair.length.to_bits(),
    )
}

fn rounding(mesh: &Mesh) -> f64 {
    match mesh.points.dtype {
        Number::Float32 => f64::from(f32::EPSILON),
        _ => f64::EPSILON,
    }
}

impl Fixed {
    fn new(run: &Opened, other: &Opened, pair: &Pair, asked: &Asked) -> Result<Self, String> {
        let (mesh, other_mesh) = (mesh_of(run)?, mesh_of(other)?);
        let own = Elements::read(&run.results, mesh)?;
        let of_other = Elements::read(&other.results, other_mesh)?;
        let edges = [own.edges(), of_other.edges().map(|x| x / pair.length)];
        let sizes = edges.map(length);
        if !pair.has_lengths && sizes[0].max(sizes[1]) > OTHER_UNIT * sizes[0].min(sizes[1]) {
            return Err(format!(
                "The part is {} long here and {} in the other run, and the unit of length of both is not \
                 known, so these are probably two units. Answer the questions about the units of both.",
                short(sizes[0]),
                short(sizes[1])
            ));
        }
        let is_other = (0..3).any(|i| (edges[0][i] - edges[1][i]).abs() > OTHER_SIZE * sizes[0]);
        let rounding = rounding(mesh).max(rounding(other_mesh));
        let is_same_mesh = own.is_same(&of_other, pair.length, rounding);
        let is_at_nodes = pair.field.at == At::Node;
        let other_is_at_nodes = pair.other.at == At::Node;
        let is_direct = is_same_mesh && is_at_nodes == other_is_at_nodes;
        if asked.recovered {
            points_of(mesh, &pair.field)?;
        }
        let no_fits = points_of(other_mesh, &pair.other)
            .err()
            .filter(|_| !other_is_at_nodes);
        if let (true, Some(why)) = (asked.recovered, &no_fits) {
            return Err(format!(
                "The other run has no recovered values to compare with. {why} Show the raw values."
            ));
        }
        let points = |field: &Field| match field.at {
            At::Point => field.values.shape[1],
            _ => 1,
        };
        if asked.over != Over::Mean && !asked.recovered {
            let is_alike = is_direct && points(&pair.field) == points(&pair.other);
            if points(&pair.field) > 1 && !is_alike {
                return Err(
                    "The largest or smallest number at the points of an element depends on \
                            the mesh and on the number of points, which differ here. Show the mean \
                            of each element, \"Raw\"."
                        .into(),
                );
            }
        }
        let regions = match asked.recovered && mesh.element_region.is_some() {
            true => Some(Regions::read(&run.results, mesh)?),
            false => None,
        };
        let items = match is_at_nodes || asked.recovered {
            true => Items::nodes(&own, regions.as_ref()),
            false => Items::Elements(own.count()),
        };
        run.results.go_on()?;
        let places = match is_direct {
            true => None,
            false => {
                // One value for the element is a mean over it.
                let points = match pair.field.at {
                    At::Element => 0,
                    _ => points(&pair.field),
                };
                let here = (&own, regions.as_ref());
                Some(Places::find(&items, here, &of_other, pair.length, points)?)
            }
        };
        run.results.go_on()?;
        let weights = volumes(&run.results, mesh, &Which::All);
        let weights = weights.map(|volumes| match &items {
            Items::Elements(_) => volumes,
            nodes => shared(nodes, &own, &volumes, regions.as_ref()),
        });
        Ok(Self {
            is_same_mesh,
            edges: is_other.then_some(edges),
            items,
            own,
            other: of_other,
            regions,
            places,
            weights,
            own_fits: Mutex::default(),
            other_fits: Mutex::default(),
            no_fits,
        })
    }

    /// The middle of an element, or the place of a node.
    fn place(&self, item: usize) -> Vector {
        match self.items.is_nodes() {
            true => self.own.places[self.items.number(item)],
            false => self.own.middle(item),
        }
    }
}

/// Each node gets an equal part of the volume of its elements.
fn shared(
    items: &Items,
    elements: &Elements,
    volumes: &[f32],
    regions: Option<&Regions>,
) -> Vec<f32> {
    let mut all = vec![0_f64; items.count()];
    for (number, volume) in volumes.iter().enumerate() {
        let (_, nodes) = elements.of(number);
        for node in nodes {
            all[items.of_node(*node, number as u32, regions)] +=
                f64::from(*volume) / nodes.len() as f64;
        }
    }
    all.into_iter().map(|x| x as f32).collect()
}

/// The fits at all nodes of a run, kept while the same elements are there.
fn fits_of(run: &Opened, field: &Field, step: u64, fits: &Fits) -> Result<Arc<Everywhere>, String> {
    let mut last = fits.lock().unwrap_or_else(PoisonError::into_inner);
    let (alive, eroded) = run.alive(step)?;
    if let Some((_, known)) = last.as_ref().filter(|(key, _)| *key == eroded.key) {
        return Ok(known.clone());
    }
    // Both together would need twice the memory.
    *last = None;
    let found = Everywhere::new(&run.results, mesh_of(run)?, field, alive.as_deref())?;
    let found = Arc::new(found);
    *last = Some((eroded.key, found.clone()));
    Ok(found)
}

/// Recovered components at the sides of all nodes, and the reduction that takes them.
fn recovered(
    run: &Opened,
    (field, step): (&Field, u64),
    name: &str,
    reducer: Reducer,
    fits: &Everywhere,
) -> Result<(Vec<f64>, usize, Reducer), String> {
    let width = field.width();
    let (columns, narrow) = reducer.narrow(width);
    let count = columns.len();
    let values = &run.results.field(step, name)?.values;
    run.results.check(values)?;
    let mut gathered = fits.gather(columns, width);
    run.results
        .for_each_piece(values, width * values.shape[1], |rows| {
            gathered.take(rows);
            Ok(())
        })?;
    Ok((gathered.values(), count, narrow))
}

/// Why an item has no difference.
#[derive(Clone, Copy, PartialEq)]
enum Gap {
    Outside,
    Eroded,
    /// On a crack of the other run, whose sides have two values, inside of this body.
    Crack,
    /// One of the runs has no number there.
    Empty,
}

/// Where the values of the other run between its points come from.
enum Between {
    Nodes(Vec<f64>),
    Sides(Arc<Everywhere>, Vec<f64>),
    Elements(Vec<f64>),
}

/// The numbers of both runs in a step, one for each item, in the unit of this run.
struct Both {
    own: Vec<f64>,
    other: Vec<f64>,
    gaps: Vec<Option<Gap>>,
    /// Sides of nodes in each run whose recovered value is only a mean.
    means: [usize; 2],
}

impl Fixed {
    fn both(
        &self,
        run: &Opened,
        other: &Opened,
        pair: &Pair,
        asked: &Asked,
        steps: [u64; 2],
    ) -> Result<Both, String> {
        let own = self.of_run(run, asked, &pair.field, steps[0])?;
        run.results.go_on()?;
        let (of_other, mut gaps) = match &self.places {
            None => {
                let there = Asked {
                    field: pair.other_name.clone(),
                    reduce: pair.other_reduce,
                    ..asked.clone()
                };
                let found = self.at_same(other, &there, &pair.other, steps[1])?;
                (found, vec![None; self.items.count()])
            }
            Some(places) => self.between(other, pair, places, steps[1])?,
        };
        let of_other: Vec<f64> = of_other.into_iter().map(|x| x * pair.factor).collect();
        // Elements that are gone, in this run and, with the same mesh, in the other one.
        let kind = match self.items.is_nodes() {
            true => Kind::Nodes,
            false => Kind::Elements,
        };
        let mut gone = vec![alive(&run.results, steps[0], kind)?];
        if self.is_same_mesh {
            gone.push(alive(&other.results, steps[1], kind)?);
        }
        let all = gaps.par_iter_mut().zip(&own).zip(&of_other).enumerate();
        all.for_each(|(item, ((gap, own), other))| {
            let number = self.items.number(item);
            if gone.iter().flatten().any(|alive| !alive[number]) {
                *gap = Some(Gap::Eroded);
            } else if gap.is_none() && !(own.is_finite() && other.is_finite()) {
                *gap = Some(Gap::Empty);
            }
        });
        Ok(Both {
            own,
            other: of_other,
            gaps,
            means: [&self.own_fits, &self.other_fits].map(|fits| {
                let last = fits.lock().unwrap_or_else(PoisonError::into_inner);
                last.as_ref().map_or(0, |(_, fits)| fits.sources.means)
            }),
        })
    }

    /// The numbers of this run at its items.
    fn of_run(
        &self,
        run: &Opened,
        asked: &Asked,
        field: &Field,
        step: u64,
    ) -> Result<Vec<f64>, String> {
        if !asked.recovered {
            return run
                .results
                .exact_values(step, &asked.field, (asked.reduce, asked.over));
        }
        let fits = fits_of(run, field, step, &self.own_fits)?;
        self.at_sides(run, asked, field, step, &fits)
    }

    /// Those of a run with the same nodes and elements.
    fn at_same(
        &self,
        other: &Opened,
        asked: &Asked,
        field: &Field,
        step: u64,
    ) -> Result<Vec<f64>, String> {
        if !asked.recovered {
            let how = (asked.reduce, asked.over);
            return other.results.exact_values(step, &asked.field, how);
        }
        let fits = fits_of(other, field, step, &self.other_fits)?;
        self.at_sides(other, asked, field, step, &fits)
    }

    fn at_sides(
        &self,
        run: &Opened,
        asked: &Asked,
        field: &Field,
        step: u64,
        fits: &Everywhere,
    ) -> Result<Vec<f64>, String> {
        let reducer = Reducer::new(asked.reduce, field)?;
        let (values, count, reducer) = recovered(run, (field, step), &asked.field, reducer, fits)?;
        let of_item = |item: usize| {
            let element = self.items.element(item)?;
            let side = fits.side(self.items.number(item) as u32, element)?;
            Some(reducer.of(&values[side * count..][..count]))
        };
        let items = (0..self.items.count()).into_par_iter();
        Ok(items
            .map(|item| of_item(item).unwrap_or(f64::NAN))
            .collect())
    }

    /// Those of a run with another mesh, at the places of this one.
    fn between(
        &self,
        other: &Opened,
        pair: &Pair,
        places: &Places,
        step: u64,
    ) -> Result<(Vec<f64>, Vec<Option<Gap>>), String> {
        let results = &other.results;
        let reducer = Reducer::new(pair.other_reduce, &pair.other)?;
        let (columns, narrow) = reducer.narrow(pair.other.width());
        let count = columns.len();
        // One column after the other, each for all nodes or elements.
        let column_by_column = |columns: &[usize]| -> Result<Vec<f64>, String> {
            let mut all = Vec::new();
            for (n, column) in columns.iter().enumerate() {
                let how = (Reduce::Component(*column), Over::Mean);
                let values = results.exact_values(step, &pair.other_name, how)?;
                all.resize(values.len() * columns.len(), 0.);
                let rows = all.par_chunks_exact_mut(columns.len());
                rows.zip(values).for_each(|(row, x)| row[n] = x);
            }
            Ok(all)
        };
        let values = match pair.other.at {
            At::Node => Between::Nodes(column_by_column(&columns)?),
            _ if self.no_fits.is_none() => {
                let fits = fits_of(other, &pair.other, step, &self.other_fits)?;
                let field = (&pair.other, step);
                let (values, ..) = recovered(other, field, &pair.other_name, reducer, &fits)?;
                Between::Sides(fits, values)
            }
            _ => Between::Elements(column_by_column(&columns)?),
        };
        let alive = alive(results, step, Kind::Elements)?;
        let of_item = |sum: &mut Vec<f64>, item: usize, swap: Option<&(usize, Inside)>| {
            sum.fill(0.);
            let own = item * places.count..(item + 1) * places.count;
            for (n, share) in own.clone().zip(&places.shares[own]) {
                // An element with fewer points than others.
                if *share == 0. {
                    continue;
                }
                let share = f64::from(*share);
                let there = swap.filter(|one| one.0 == n).map(|one| one.1);
                let Some(Inside {
                    element: number,
                    at,
                }) = there.or(places.at[n])
                else {
                    return (f64::NAN, Some(Gap::Outside));
                };
                if alive.as_ref().is_some_and(|alive| !alive[number as usize]) {
                    return (f64::NAN, Some(Gap::Eroded));
                }
                let mut add = |share: f64, row: usize, values: &[f64]| {
                    let row = &values[row * count..][..count];
                    sum.iter_mut()
                        .zip(row)
                        .for_each(|(sum, x)| *sum += share * x);
                };
                let (element, nodes) = self.other.of(number as usize);
                let shape = element.shape_and_slopes(at).map(|(shape, _)| shape);
                match &values {
                    Between::Elements(values) => add(share, number as usize, values),
                    Between::Nodes(values) => shape
                        .zip(nodes)
                        .for_each(|(part, node)| add(share * part, *node as usize, values)),
                    Between::Sides(fits, values) => {
                        for (part, node) in shape.zip(nodes) {
                            match fits.side(*node, number) {
                                Some(side) => add(share * part, side, values),
                                None => return (f64::NAN, Some(Gap::Empty)),
                            }
                        }
                    }
                }
            }
            (narrow.of(sum), None)
        };
        let items = (0..self.items.count()).into_par_iter();
        let found = items.map_init(
            || vec![0.; count],
            |sum, item| match self.items.element(item) {
                Some(_) => of_item(sum, item, None),
                None => (f64::NAN, Some(Gap::Empty)),
            },
        );
        let (mut values, mut gaps): (Vec<f64>, Vec<Option<Gap>>) = found.unzip();
        let mut sum = vec![0.; count];
        for more in &places.more {
            let item = more.0 / places.count;
            if gaps[item].is_some() {
                continue;
            }
            let (there, gap) = of_item(&mut sum, item, Some(more));
            let most = there.abs().max(values[item].abs());
            gaps[item] = match gap {
                None if (there - values[item]).abs() <= SAME_VALUE * most => None,
                None => Some(Gap::Crack),
                gap => gap,
            };
            if gaps[item].is_some() {
                values[item] = f64::NAN;
            }
        }
        Ok((values, gaps))
    }
}

/// Numbers of a whole step.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    /// Places with a difference, and those without one by the reason.
    pub compared: usize,
    pub outside: usize,
    pub eroded: usize,
    /// On a crack that only the other run has here.
    pub crack: usize,
    pub empty: usize,
    /// Too small in the other run for a relative difference.
    pub small: usize,
    pub mean: Option<f64>,
    pub mean_square: Option<f64>,
    /// The second one in percent of the root mean square of the other run.
    pub relative: Option<f64>,
    pub own_mean: Option<f64>,
    pub other_mean: Option<f64>,
    /// The lowest and the highest difference.
    pub ends: Option<[f64; 2]>,
    /// The numbers of their elements, nodes or cells.
    pub ends_at: Option<[usize; 2]>,
}

/// Adds up a summary place by place.
#[derive(Default)]
struct Sums {
    found: Summary,
    weight: f64,
    difference: f64,
    square: f64,
    own: f64,
    other: f64,
    other_square: f64,
}

impl Sums {
    fn add(&mut self, number: usize, weight: f64, own: f64, other: f64) {
        let difference = own - other;
        self.found.compared += 1;
        self.weight += weight;
        self.difference += weight * difference;
        self.square += weight * difference * difference;
        self.own += weight * own;
        self.other += weight * other;
        self.other_square += weight * other * other;
        let ends = self.found.ends.get_or_insert([difference; 2]);
        let at = self.found.ends_at.get_or_insert([number; 2]);
        if difference < ends[0] {
            (ends[0], at[0]) = (difference, number);
        }
        if difference > ends[1] {
            (ends[1], at[1]) = (difference, number);
        }
    }

    fn miss(&mut self, gap: Gap) {
        *match gap {
            Gap::Outside => &mut self.found.outside,
            Gap::Eroded => &mut self.found.eroded,
            Gap::Crack => &mut self.found.crack,
            Gap::Empty => &mut self.found.empty,
        } += 1;
    }

    fn finish(self) -> Summary {
        let mean = |sum: f64| Some(sum / self.weight).filter(|x| x.is_finite());
        let relative = 100. * (self.square / self.other_square).sqrt();
        Summary {
            mean: mean(self.difference),
            mean_square: mean(self.square).map(f64::sqrt),
            relative: Some(relative).filter(|x| x.is_finite()),
            own_mean: mean(self.own),
            other_mean: mean(self.other),
            ..self.found
        }
    }
}

/// What a step gives, for the picture and for a click in it.
pub(crate) struct Kept {
    key: Key,
    /// `None` for a grid.
    fixed: Option<Arc<Fixed>>,
    step: Option<Arc<OfStep>>,
    /// For a grid, the least value of the other run that allows a relative difference.
    least: Option<(Asked, [u64; 2], f64)>,
}

pub(crate) type Last = Option<Kept>;

struct OfStep {
    asked: Asked,
    steps: [u64; 2],
    both: Both,
    /// What is drawn: the difference, or that in percent.
    drawn: Vec<f32>,
    small: usize,
}

/// The step of the other run, and all that one has to know about a difference.
#[derive(Debug, Serialize)]
pub struct Found {
    /// What is less what, for the picture.
    pub title: String,
    pub step: u64,
    pub time: Option<f64>,
    pub other_step: u64,
    /// In the unit of time of this run, where both are known.
    pub other_time: Option<f64>,
    /// The steps of this run that have a difference.
    pub steps: Vec<u64>,
    pub is_same_mesh: bool,
    /// Of the difference in the list and in the summary. That of the drawn numbers can be percent.
    pub unit: Option<String>,
    pub summary: Summary,
    pub largest: Series,
    /// What makes the numbers uncertain.
    pub doubts: Vec<String>,
    /// How they were made.
    pub notes: Vec<String>,
}

/// The same with percent in place of the difference, where the other run is far enough from zero.
fn relative(own: f64, other: f64, least: f64) -> f64 {
    match other.abs() >= least && other != 0. {
        true => 100. * (own - other) / other.abs(),
        false => f64::NAN,
    }
}

fn check_relative(pair: &Pair, asked: &Asked) -> Result<(), String> {
    let has_no_size = matches!(asked.reduce, Reduce::Invariant(Invariant::LodeParameter));
    let is_whole = pair.field.values.dtype.is_whole() || pair.other.values.dtype.is_whole();
    match asked.is_relative && (has_no_size || is_whole) {
        true => {
            Err("A relative difference has no meaning for this number. Show the difference.".into())
        }
        false => Ok(()),
    }
}

/// The step of this run and the one that goes with it. Both must have the field.
fn pair_of<'a>(
    run: &'a Opened,
    other: &'a Opened,
    pair: &Pair,
    asked: &Asked,
    step: u64,
) -> Result<[&'a Step; 2], String> {
    let (own, all) = (&run.results.steps, &other.results.steps);
    let place = (own.iter().position(|one| one.step == step))
        .ok_or_else(|| format!("This run has no step {step}."))?;
    let partner = partners(own, all, asked.matching, pair.times.factor())[place]
        .ok_or_else(|| no_partner(&own[place], all, asked.matching))?;
    for (step, name, which) in [
        (&own[place], &asked.field, "this"),
        (&all[partner], &pair.other_name, "the other"),
    ] {
        if !step.fields.contains_key(name) {
            return Err(format!(
                "Step {} of {which} run has no field {name:?}.",
                step.step
            ));
        }
    }
    Ok([&own[place], &all[partner]])
}

fn fixed_of(
    run: &Opened,
    other: &Opened,
    pair: &Pair,
    asked: &Asked,
) -> Result<Arc<Fixed>, String> {
    let key = key_of(other, pair, asked);
    let mut last = run.compared.lock().unwrap_or_else(PoisonError::into_inner);
    let known = last.as_ref().filter(|last| last.key == key);
    if let Some(fixed) = known.and_then(|last| last.fixed.clone()) {
        return Ok(fixed);
    }
    // Both together would need twice the memory.
    *last = None;
    let fixed = Arc::new(Fixed::new(run, other, pair, asked)?);
    *last = Some(Kept {
        key,
        fixed: Some(fixed.clone()),
        step: None,
        least: None,
    });
    Ok(fixed)
}

/// Computed once for the picture, the texts and the clicks.
fn step_of(
    run: &Opened,
    other: &Opened,
    pair: &Pair,
    asked: &Asked,
    steps: [u64; 2],
) -> Result<(Arc<Fixed>, Arc<OfStep>), String> {
    let fixed = fixed_of(run, other, pair, asked)?;
    let key = key_of(other, pair, asked);
    let mut last = run.compared.lock().unwrap_or_else(PoisonError::into_inner);
    let known = last
        .as_ref()
        .filter(|last| last.key == key)
        .and_then(|last| last.step.clone());
    let is_it = |step: &Arc<OfStep>| step.asked == *asked && step.steps == steps;
    if let Some(step) = known.filter(is_it) {
        return Ok((fixed, step));
    }
    let both = fixed.both(run, other, pair, asked, steps)?;
    let (own, of_other) = (&both.own, &both.other);
    let is_there = |item: usize| both.gaps[item].is_none();
    let most = (0..own.len()).filter(|item| is_there(*item));
    let least = LEAST_SHARE * most.fold(0., |most: f64, item| most.max(of_other[item].abs()));
    let drawn: Vec<f32> = (0..own.len())
        .into_par_iter()
        .map(|item| match (is_there(item), asked.is_relative) {
            (false, _) => f32::NAN,
            (true, false) => (own[item] - of_other[item]) as f32,
            (true, true) => relative(own[item], of_other[item], least) as f32,
        })
        .collect();
    let items = drawn.iter().enumerate();
    let small = items
        .filter(|(item, x)| x.is_nan() && is_there(*item))
        .count();
    let step = Arc::new(OfStep {
        asked: asked.clone(),
        steps,
        both,
        drawn,
        small,
    });
    if let Some(last) = last.as_mut().filter(|last| last.key == key) {
        last.step = Some(step.clone());
    }
    Ok((fixed, step))
}

fn sum_up(fixed: &Fixed, both: &Both) -> Sums {
    let mut sums = Sums::default();
    let loose = |item: usize| fixed.items.element(item).is_none();
    for (item, gap) in both.gaps.iter().enumerate() {
        match gap {
            // Points that belong to no element are no part of the body.
            _ if loose(item) => {}
            Some(gap) => sums.miss(*gap),
            None => {
                let weight = fixed
                    .weights
                    .as_ref()
                    .map_or(1., |all| f64::from(all[item]));
                sums.add(
                    fixed.items.number(item),
                    weight,
                    both.own[item],
                    both.other[item],
                );
            }
        }
    }
    sums
}

/// The largest first, each some way from those before it.
pub(super) fn spread(
    mut all: Vec<(f64, usize)>,
    size: f64,
    place: impl Fn(usize) -> Vector,
) -> Vec<(usize, Vector)> {
    all.par_sort_unstable_by(|a, b| b.0.abs().total_cmp(&a.0.abs()).then(a.1.cmp(&b.1)));
    let mut kept: Vec<(usize, Vector)> = Vec::new();
    for (difference, item) in all {
        if kept.len() == LISTED || difference == 0. {
            break;
        }
        let here = place(item);
        if kept
            .iter()
            .all(|(_, there)| length(minus(here, *there)) >= APART * size)
        {
            kept.push((item, here));
        }
    }
    kept
}

/// Those with the largest sizes, in no order. The list needs no more.
pub(super) fn largest_of(mut all: Vec<(f64, usize)>) -> Vec<(f64, usize)> {
    if all.len() > LOOKED_AT {
        all.select_nth_unstable_by(LOOKED_AT, |a, b| b.0.abs().total_cmp(&a.0.abs()));
        all.truncate(LOOKED_AT);
    }
    all
}

fn list(
    noun: &str,
    pair: &Pair,
    asked: &Asked,
    rows: Vec<(usize, Vector, f64, f64)>,
    least: f64,
) -> Series {
    let unit = &pair.choice.unit;
    let mut columns = vec![Column::place(noun)];
    columns.extend(["x", "y", "z"].map(|axis| Column::new(axis, pair.length_unit.clone())));
    columns.push(Column::new("this run", unit.clone()));
    columns.push(Column::new(
        format!("run {:?}", asked.other_name),
        unit.clone(),
    ));
    columns.push(Column::new("difference", unit.clone()));
    columns.push(Column::new("difference by the other run", Some("%".into())));
    let title = format!(
        "largest differences of {} to run {:?}",
        name_of(pair, asked),
        asked.other_name
    );
    let mut series = Series::new(title, columns);
    for (number, [x, y, z], own, other) in rows {
        let values = [
            number as f64,
            x,
            y,
            z,
            own,
            other,
            own - other,
            relative(own, other, least),
        ];
        let row = series.row(0, None, &values);
        series.rows.push(Row { step: None, ..row });
    }
    series
}

/// As "stress, xx".
fn name_of(pair: &Pair, asked: &Asked) -> String {
    let over = match asked.over {
        _ if asked.recovered => "recovered (SPR)",
        Over::Largest => "largest at a point",
        Over::Smallest => "smallest at a point",
        Over::Mean => "",
    };
    let measure = pair.field.measure.as_deref().unwrap_or_default();
    let parts = [&asked.field, &pair.choice.name, measure, over];
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join(", ")
}

/// How the numbers of a mesh were made, as notes, and what makes them uncertain.
fn words(fixed: &Fixed, pair: &Pair, asked: &Asked) -> (Vec<String>, Vec<String>) {
    let mut doubts = pair.doubts();
    let mut notes = vec!["The difference is this run less the other one.".to_string()];
    if pair.factor != 1. || pair.length != 1. {
        notes.push("The units of the other run are converted to those of this one.".into());
    }
    if fixed.is_same_mesh {
        notes.push("Both runs have the same mesh.".into());
    } else {
        notes.push("The meshes differ. The other run is read at the places of this one.".into());
    }
    if let Some(edges) = &fixed.edges {
        let [own, other] = edges.map(|edges| edges.map(short).join(" x "));
        let more = match pair.has_lengths {
            true => "",
            false => " The unit of length of both runs is not known, so check that it is the same.",
        };
        doubts.push(format!(
            "The two parts do not have the same size: {own} here and {other} in the other run.{more}"
        ));
    }
    if fixed.places.is_some() {
        let how = match (&fixed.no_fits, pair.other.at) {
            (_, At::Node) => "from its nodes, through the shape functions of the element there",
            (None, _) => {
                "from its recovered values (SPR) at the nodes, through the shape functions of the \
                 element there. Near a singular point these are smoother than the values at the \
                 integration points"
            }
            (Some(_), _) => {
                "the value of the whole element there, so differences of the size of its change from \
                 one element to the next mean nothing"
            }
        };
        doubts.push(format!("A value of the other run is {how}."));
        if fixed.no_fits.is_none() && pair.other.at == At::Point && !asked.recovered {
            doubts.push(
                "This run has raw values here, so two runs with the same stress would differ too where it \
                 changes fast, as at a crack tip. Show \"Recovered (SPR)\" to compare like with like."
                    .into(),
            );
        }
        notes.push(
            "A place that lies outside of the other body by more than 1 % of an element there has no \
             difference. Nor has one inside of this body on a crack of the other run, whose two sides \
             have different values."
                .into(),
        );
    }
    match (&fixed.weights, fixed.items.is_nodes()) {
        (Ok(_), false) => notes.push(
            "Means are weighted by the volume of each element before any displacement.".into(),
        ),
        (Ok(_), true) => notes.push(
            "Means are weighted by volume: each node has an equal part of that of its elements."
                .into(),
        ),
        (Err(why), _) => doubts.push(format!("All places count the same in the means: {why}.")),
    }
    if asked.is_relative {
        notes.push(relative_words());
    }
    (notes, doubts)
}

/// Recovered values that are none, for each run that has some.
fn only_means(counts: [usize; 2]) -> impl Iterator<Item = String> {
    let runs = counts.into_iter().zip(["this run", "the other run"]);
    runs.filter(|(count, _)| *count > 0).map(|(count, run)| {
        format!(
            "Recovered values of {run} are only the mean of the elements around the node at {count} \
             {}, because there are too few points for a fit.",
            if count == 1 { "node" } else { "nodes" }
        )
    })
}

fn relative_words() -> String {
    format!(
        "Percent are those of the size of the other run at the same place. Where that is below {} % of \
         its largest size in the step, there is no number.",
        100. * LEAST_SHARE
    )
}

fn check_shapes(run: &Opened, other: &Opened, pair: &Pair) -> Result<bool, String> {
    match (&run.results.shape, &other.results.shape) {
        (Shape::Mesh(_), Shape::Mesh(_)) => Ok(true),
        (Shape::Grid(own), Shape::Grid(other)) => {
            let near = |a: &[f64; 3], b: &[f64; 3]| {
                let size = |i: usize| own.shape[i] as f64 * own.spacing[i] * pair.length;
                (0..3).all(|i| (a[i] * pair.length - b[i]).abs() <= 1e-6 * size(i))
            };
            let far = [0, 1, 2].map(|i| own.spacing[i] * own.shape[i] as f64);
            let other_far = [0, 1, 2].map(|i| other.spacing[i] * other.shape[i] as f64);
            let is_same = own.shape == other.shape
                && near(&far, &other_far)
                && near(&own.origin, &other.origin);
            let words = |shape: [usize; 3]| shape.map(|n| n.to_string()).join(" x ");
            match is_same {
                true => Ok(false),
                false => Err(format!(
                    "Voxel grids are compared only when they are the same. This one has {} cells and \
                     the other {}, or their sizes or places differ.",
                    words(own.shape),
                    words(other.shape)
                )),
            }
        }
        _ => Err("One run has a mesh and the other a voxel grid. These are not compared.".into()),
    }
}

/// Goes through the cells of two grids, layer by layer: number, and the values of both.
fn for_each_cell(
    run: &Opened,
    other: &Opened,
    pair: &Pair,
    asked: &Asked,
    steps: [u64; 2],
    mut take: impl FnMut(usize, f64, f64),
) -> Result<(), String> {
    let Shape::Grid(grid) = &run.results.shape else {
        return Err("This run has a mesh, not a grid.".into());
    };
    let [nx, ny, nz] = grid.shape;
    for x in 0..nx {
        run.results.go_on()?;
        let [own, of_other] = layers(run, other, pair, asked, steps, (0, x))?;
        for at in 0..ny * nz {
            let place = at / nz + ny * (at % nz);
            take(x * ny * nz + at, own[place], of_other[place]);
        }
    }
    Ok(())
}

fn layers(
    run: &Opened,
    other: &Opened,
    pair: &Pair,
    asked: &Asked,
    steps: [u64; 2],
    (axis, place): (usize, usize),
) -> Result<[Vec<f64>; 2], String> {
    let own = run
        .results
        .exact_slice(steps[0], &asked.field, asked.reduce, axis, place)?;
    let of_other =
        (other.results).exact_slice(steps[1], &pair.other_name, pair.other_reduce, axis, place)?;
    Ok([own, of_other.into_iter().map(|x| x * pair.factor).collect()])
}

/// The size of a difference, the number of its cell, and the values of both runs.
type Cell = (f64, usize, f64, f64);

/// What a step gives of two runs with one grid, and how many cells of the other run are nearer to zero
/// than `nearest`.
fn sum_up_cells(
    run: &Opened,
    other: &Opened,
    pair: &Pair,
    asked: &Asked,
    steps: [u64; 2],
    nearest: f64,
) -> Result<(Sums, usize, Vec<Cell>), String> {
    let mut sums = Sums::default();
    let mut small = 0;
    // Only those that can still be among the largest are kept.
    let mut largest: Vec<Cell> = Vec::new();
    let mut least = 0.;
    for_each_cell(run, other, pair, asked, steps, |cell, own, other| {
        if !(own.is_finite() && other.is_finite()) {
            sums.miss(Gap::Empty);
            return;
        }
        sums.add(cell, 1., own, other);
        small += usize::from(relative(own, other, nearest).is_nan());
        let size = (own - other).abs();
        if size > least {
            largest.push((size, cell, own, other));
        }
        if largest.len() == 2 * LOOKED_AT {
            largest.select_nth_unstable_by(LOOKED_AT, |a, b| b.0.total_cmp(&a.0));
            largest.truncate(LOOKED_AT);
            least = largest
                .iter()
                .map(|one| one.0)
                .fold(f64::INFINITY, f64::min);
        }
    })?;
    Ok((sums, small, largest))
}

const OF_CELLS: &str = "Both runs have the same voxel grid. All cells have the same volume.";

pub(crate) fn step(
    run: &Opened,
    other: &Opened,
    asked: &Asked,
    step: u64,
) -> Result<Found, String> {
    let pair = Pair::new(run, other, asked)?;
    let is_mesh = check_shapes(run, other, &pair)?;
    pair.check_agreed(asked)?;
    check_relative(&pair, asked)?;
    let [own_step, other_step] = pair_of(run, other, &pair, asked, step)?;
    let steps = [own_step.step, other_step.step];
    let (summary, largest, notes, mut doubts, is_same_mesh);
    if is_mesh {
        let (fixed, found) = step_of(run, other, &pair, asked, steps)?;
        let both = &found.both;
        summary = Summary {
            small: found.small,
            ..sum_up(&fixed, both).finish()
        };
        let items = both.gaps.iter().enumerate();
        let there =
            items.filter(|(item, gap)| gap.is_none() && fixed.items.element(*item).is_some());
        let all = there
            .map(|(item, _)| (both.own[item] - both.other[item], item))
            .collect();
        let size = fixed.own.size();
        let kept = spread(largest_of(all), size, |item| fixed.place(item));
        let rows = kept.into_iter().map(|(item, place)| {
            (
                fixed.items.number(item),
                place,
                both.own[item],
                both.other[item],
            )
        });
        let noun = fixed.items.noun(1);
        let least = least_of(
            both.gaps
                .iter()
                .zip(&both.other)
                .filter(|(gap, _)| gap.is_none())
                .map(|(_, x)| *x),
        );
        largest = list(noun, &pair, asked, rows.collect(), least);
        (notes, doubts) = words(&fixed, &pair, asked);
        doubts.extend(only_means(both.means));
        is_same_mesh = fixed.is_same_mesh;
    } else {
        let Shape::Grid(grid) = &run.results.shape else {
            return Err("This run has a mesh, not a grid.".into());
        };
        let least = least_of_cells(run, other, &pair, asked, steps)?;
        let (sums, small, found) = sum_up_cells(run, other, &pair, asked, steps, least)?;
        let [_, ny, nz] = grid.shape;
        let place = |cell: usize| {
            let at = [cell / nz / ny, cell / nz % ny, cell % nz];
            [0, 1, 2].map(|i| grid.origin[i] + (at[i] as f64 + 0.5) * grid.spacing[i])
        };
        let size = length([0, 1, 2].map(|i| grid.shape[i] as f64 * grid.spacing[i]));
        let all = (0..found.len()).map(|n| (found[n].0, n)).collect();
        let kept = spread(all, size, |n| place(found[n].1));
        let rows = kept.into_iter().map(|(n, place)| {
            let (_, cell, own, other) = found[n];
            (cell, place, own, other)
        });
        largest = list("cell", &pair, asked, rows.collect(), least);
        summary = Summary {
            small: if asked.is_relative { small } else { 0 },
            ..sums.finish()
        };
        let first = "The difference is this run less the other one.".to_string();
        let more = asked.is_relative.then(relative_words);
        notes = [first, OF_CELLS.into()].into_iter().chain(more).collect();
        doubts = pair.doubts();
        is_same_mesh = true;
    }
    let mut notes = notes;
    if asked.matching == Matching::Time {
        notes.push(pair.times.note());
    }
    doubts.extend(pair.times.doubt(asked.matching));
    if let Some(way) = apart(own_step.time, other_step.time, pair.times) {
        doubts.push(format!(
            "The times differ by {way:?}: {:?} here and {:?} in the other run. Nothing is computed \
             between steps.",
            own_step.time.unwrap_or_default(),
            pair.times.factor() * other_step.time.unwrap_or_default()
        ));
    }
    let all = run.results.steps.iter().map(|step| step.step);
    let has_partner = |step: &u64| pair_of(run, other, &pair, asked, *step).is_ok();
    Ok(Found {
        title: format!(
            "{} of {} to run {:?}",
            if asked.is_relative {
                "Relative difference"
            } else {
                "Difference"
            },
            name_of(&pair, asked),
            asked.other_name
        ),
        steps: all.filter(has_partner).collect(),
        step,
        time: own_step.time,
        other_step: other_step.step,
        other_time: other_step.time.map(|time| time * pair.times.factor()),
        is_same_mesh,
        unit: pair.choice.unit.clone(),
        summary,
        largest,
        doubts,
        notes,
    })
}

fn least_of(others: impl Iterator<Item = f64>) -> f64 {
    LEAST_SHARE * others.fold(0., |most: f64, x| most.max(x.abs()))
}

/// The same for the cells of a whole step, so that it does not depend on the layer. It is kept, as each
/// layer needs it again.
fn least_of_cells(
    run: &Opened,
    other: &Opened,
    pair: &Pair,
    asked: &Asked,
    steps: [u64; 2],
) -> Result<f64, String> {
    let key = key_of(other, pair, asked);
    let mut last = run.compared.lock().unwrap_or_else(PoisonError::into_inner);
    let known = last.as_ref().filter(|last| last.key == key);
    let known = known.and_then(|last| last.least.as_ref());
    if let Some((.., least)) = known.filter(|(of, at, _)| of == asked && *at == steps) {
        return Ok(*least);
    }
    let mut most = 0_f64;
    for_each_cell(run, other, pair, asked, steps, |_, own, x| {
        most = most.max(if own.is_finite() && x.is_finite() {
            x.abs()
        } else {
            0.
        });
    })?;
    let least = LEAST_SHARE * most;
    *last = Some(Kept {
        key,
        fixed: None,
        step: None,
        least: Some((asked.clone(), steps, least)),
    });
    Ok(least)
}

/// The numbers for the picture, packed as [`Opened::numbers`] does it: of the faces that `wanted`
/// shows, or of a layer.
pub(crate) fn numbers(
    run: &Opened,
    other: &Opened,
    asked: &Asked,
    wanted: &Wanted,
) -> Result<Vec<u8>, String> {
    let pair = Pair::new(run, other, asked)?;
    let is_mesh = check_shapes(run, other, &pair)?;
    pair.check_agreed(asked)?;
    check_relative(&pair, asked)?;
    let steps = pair_of(run, other, &pair, asked, wanted.step)?.map(|step| step.step);
    if !is_mesh {
        let layer = wanted.layer.ok_or("A grid is shown in layers.")?;
        let [own, of_other] = layers(run, other, &pair, asked, steps, layer)?;
        let least = match asked.is_relative {
            true => least_of_cells(run, other, &pair, asked, steps)?,
            false => 0.,
        };
        let cells = own
            .iter()
            .zip(&of_other)
            .map(|(own, other)| match asked.is_relative {
                true => relative(*own, *other, least) as f32,
                false => (own - other) as f32,
            });
        let drawn: Vec<f32> = cells.collect();
        return Ok(packed(&drawn, |item| item, drawn.iter().copied()));
    }
    let (fixed, step) = step_of(run, other, &pair, asked, steps)?;
    let (surface, _) = run.faces(wanted.cut, wanted.without_eroded.then_some(wanted.step))?;
    let numbers = surface
        .corners
        .iter()
        .zip(&surface.owner)
        .flat_map(|(corners, owner)| {
            own(corners).map(|node| match fixed.items.is_nodes() {
                true => step.drawn[fixed.items.of_node(node, *owner, fixed.regions.as_ref())],
                false => step.drawn[*owner as usize],
            })
        });
    Ok(packed(
        &step.drawn,
        |item| fixed.items.number(item),
        numbers,
    ))
}

/// A mark for missing numbers, the lowest and the highest with their places, and the numbers of the
/// picture.
pub(super) fn packed(
    all: &[f32],
    number: impl Fn(usize) -> usize,
    drawn: impl Iterator<Item = f32>,
) -> Vec<u8> {
    let mut ends = [(f32::NAN, 0); 2];
    let mut is_all = true;
    for (item, x) in all.iter().enumerate() {
        if !x.is_finite() {
            is_all = false;
            continue;
        }
        if ends[0].0.is_nan() || *x < ends[0].0 {
            ends[0] = (*x, item);
        }
        if ends[1].0.is_nan() || *x > ends[1].0 {
            ends[1] = (*x, item);
        }
    }
    let mut bytes = Vec::new();
    bytes.extend((2 * u32::from(!is_all)).to_le_bytes());
    for (x, item) in ends {
        bytes.extend(x.to_le_bytes());
        bytes.extend((number(item) as u32).to_le_bytes());
    }
    for x in drawn {
        bytes.extend((if x.is_finite() { x } else { f32::NAN }).to_le_bytes());
    }
    bytes
}

/// The numbers of both runs at a node, an element or a cell.
#[derive(Debug, Serialize)]
pub struct BothAt {
    /// Where several regions meet at a node and each has its own numbers.
    pub region: Option<i64>,
    pub own: Option<f64>,
    pub other: Option<f64>,
    /// Why there is no difference.
    pub gap: Option<&'static str>,
}

pub(crate) fn at(
    run: &Opened,
    other: &Opened,
    asked: &Asked,
    step: u64,
    place: &[usize],
) -> Result<Vec<BothAt>, String> {
    let gone = "There is no such place in this field.";
    let pair = Pair::new(run, other, asked)?;
    let is_mesh = check_shapes(run, other, &pair)?;
    pair.check_agreed(asked)?;
    let steps = pair_of(run, other, &pair, asked, step)?.map(|step| step.step);
    let number = |x: f64| Some(x).filter(|x| x.is_finite());
    if !is_mesh {
        let own = run
            .results
            .probe(steps[0], &asked.field, asked.reduce, place)?;
        let there = &other.results;
        let other = there.probe(steps[1], &pair.other_name, pair.other_reduce, place)?;
        let (own, other) = (number(own.value), number(other.value * pair.factor));
        let gap =
            (own.is_none() || other.is_none()).then_some("one of the runs has no number there");
        return Ok(vec![BothAt {
            region: None,
            own,
            other,
            gap,
        }]);
    }
    let (fixed, step) = step_of(run, other, &pair, asked, steps)?;
    let place = *place.first().ok_or(gone)?;
    let mut items = vec![place];
    match &fixed.items {
        Items::Elements(count) if place >= *count => return Err(gone.into()),
        Items::Nodes { element, .. } if place >= element.len() => return Err(gone.into()),
        Items::Nodes { element, more } => items.extend(
            (more.iter().enumerate())
                .filter(|(_, side)| side.0 as usize == place)
                .map(|(n, _)| element.len() + n),
        ),
        _ => {}
    }
    let regions = fixed.regions.as_ref().filter(|_| items.len() > 1);
    let region = |item: usize| Some(regions?.of(fixed.items.element(item)?));
    let of_item = |item: usize| BothAt {
        region: region(item),
        own: number(step.both.own[item]),
        other: number(step.both.other[item]),
        gap: step.both.gaps[item].map(|gap| match gap {
            Gap::Outside => "it lies outside of the other body",
            Gap::Eroded => "it is eroded in one of the runs",
            Gap::Crack => {
                "it lies on a crack of the other run, whose two sides have different values"
            }
            Gap::Empty => "one of the runs has no number there",
        }),
    };
    Ok(items.into_iter().map(of_item).collect())
}

/// Bytes that a comparison over all steps reads, about.
pub(crate) fn size(run: &Opened, other: &Opened, asked: &Asked) -> Result<u64, String> {
    let pair = Pair::new(run, other, asked)?;
    let (own, all) = (&run.results.steps, &other.results.steps);
    let all = partners(own, all, asked.matching, pair.times.factor());
    let count = all.iter().flatten().count() as u64;
    Ok(count * (length_of(&pair.field.values) + length_of(&pair.other.values)))
}

/// The numbers of each step that has a partner.
pub(crate) fn series(
    run: &Opened,
    other: &Opened,
    asked: &Asked,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
) -> Result<Series, String> {
    let pair = Pair::new(run, other, asked)?;
    let is_mesh = check_shapes(run, other, &pair)?;
    pair.check_agreed(asked)?;
    let (own, all) = (&run.results.steps, &other.results.steps);
    let partners = partners(own, all, asked.matching, pair.times.factor());
    let steps: Vec<&Step> = own
        .iter()
        .zip(&partners)
        .filter(|(_, p)| p.is_some())
        .map(|(s, _)| s)
        .collect();
    if steps.is_empty() {
        return Err(match own.first() {
            Some(step) => no_partner(step, all, asked.matching),
            None => "This run has no steps.".into(),
        });
    }
    let fixed = match is_mesh {
        true => Some(Fixed::new(run, other, &pair, asked)?),
        false => None,
    };
    let noun = fixed.as_ref().map_or("cell", |fixed| fixed.items.noun(1));
    let (unit, name) = (&pair.choice.unit, format!("run {:?}", asked.other_name));
    let of = |name: String| Column::new(name, unit.clone());
    let percent = |name: &str| Column::new(name, Some("%".into()));
    let columns = vec![
        of("mean of this run".into()).drawn(true),
        of(format!("mean of {name}")).drawn(true),
        of("root mean square of the difference".into()).drawn(true),
        of("mean of the difference".into()),
        percent("root mean square of the difference, by that of the other run").drawn(true),
        percent("mean of the difference, by the root mean square of the other run"),
        of("lowest difference".into()),
        Column::place(format!("{noun} with the lowest")),
        of("highest difference".into()),
        Column::place(format!("{noun} with the highest")),
        Column::place(format!("step of {name}")),
        Column::place("places without a difference"),
    ];
    let title = format!("difference of {} to {name}", name_of(&pair, asked));
    let mut series = Series::new(title, columns);
    let (notes, mut doubts) = match &fixed {
        Some(fixed) => words(
            fixed,
            &pair,
            &Asked {
                is_relative: false,
                ..asked.clone()
            },
        ),
        None => (
            vec![
                "The difference is this run less the other one.".into(),
                OF_CELLS.into(),
            ],
            pair.doubts(),
        ),
    };
    notes.into_iter().for_each(|note| series.note(note));
    series.note(match asked.matching {
        Matching::Time => pair.times.note(),
        Matching::Number => "Steps with the same number go together.".into(),
        Matching::Step(_) => "All steps are compared with one step of the other run.".into(),
    });
    doubts.extend(pair.times.doubt(asked.matching));
    let (mut late, mut most_late) = (0, 0_f64);
    for (step, partner) in own.iter().zip(&partners) {
        if let Some(way) =
            partner.and_then(|partner| apart(step.time, all[partner].time, pair.times))
        {
            late += 1;
            most_late = most_late.max(way);
        }
    }
    if late > 0 {
        doubts.push(format!(
            "In {late} of {} pairs of steps the times differ, by up to {most_late:?}. Nothing is \
             computed between steps.",
            steps.len()
        ));
    }
    let left = own.len() - steps.len();
    if left > 0 {
        doubts.push(format!(
            "{left} of {} steps have no partner in the other run and are left out.",
            own.len()
        ));
    }
    doubts.into_iter().for_each(|doubt| series.doubt(doubt));
    let mut gaps = [0; 4];
    let mut means = [0; 2];
    let mut series = over_some(&run.results, &steps, series, is_stopped, tell, |step| {
        let steps = match pair_of(run, other, &pair, asked, step.step) {
            Ok(steps) => steps.map(|step| step.step),
            // One of the two steps lacks the field.
            Err(_) => return Ok(None),
        };
        other.results.go_on().map_err(Problem::All)?;
        let sums = match &fixed {
            Some(fixed) => fixed.both(run, other, &pair, asked, steps).map(|both| {
                means = [0, 1].map(|n| both.means[n].max(means[n]));
                sum_up(fixed, &both)
            }),
            None => sum_up_cells(run, other, &pair, asked, steps, 0.).map(|(sums, ..)| sums),
        };
        let sums = sums.map_err(Problem::Step)?;
        let square = (sums.other_square / sums.weight).sqrt();
        let found = sums.finish();
        for (most, own) in
            gaps.iter_mut()
                .zip([found.outside, found.eroded, found.crack, found.empty])
        {
            *most = own.max(*most);
        }
        let number = |x: Option<f64>| x.unwrap_or(f64::NAN);
        let end = |n: usize| found.ends.map_or(f64::NAN, |ends| ends[n]);
        let at = |n: usize| found.ends_at.map_or(f64::NAN, |ends| ends[n] as f64);
        Ok(Some(vec![
            number(found.own_mean),
            number(found.other_mean),
            number(found.mean_square),
            number(found.mean),
            number(found.relative),
            100. * number(found.mean) / square,
            end(0),
            at(0),
            end(1),
            at(1),
            steps[1] as f64,
            (found.outside + found.eroded + found.crack + found.empty) as f64,
        ]))
    })?;
    only_means(means).for_each(|text| series.doubt(format!("{text} That is the most of a step.")));
    let reasons = [
        "lie outside of the other body",
        "are eroded in one of the runs",
        "lie on a crack of the other run, whose two sides have different values,",
        "have no number in one of the runs",
    ];
    for (count, reason) in gaps.into_iter().zip(reasons) {
        if count > 0 {
            let words = format!(
                "Places that {reason} are left out of all means, at most {count} in a step."
            );
            match reason.contains("eroded") {
                true => series.note(words),
                false => series.doubt(words),
            }
        }
    }
    Ok(series.finish())
}

/// A curve of the other run in the unit of this one, for one chart. Its rows have the steps of this
/// run that go with them.
pub(crate) fn curve(
    run: &Opened,
    other: &Opened,
    asked: &Asked,
    of: &curves::Of,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
) -> Result<Series, String> {
    let pair = Pair::new(run, other, asked)?;
    let is_mesh = check_shapes(run, other, &pair)?;
    pair.check_agreed(asked)?;
    if !matches!(of, curves::Of::Whole) && is_mesh {
        let [own, there] = [run, other].map(|run| Elements::read(&run.results, mesh_of(run)?));
        let rounding = rounding(mesh_of(run)?).max(rounding(mesh_of(other)?));
        if !own?.is_same(&there?, pair.length, rounding) {
            return Err(
                "The meshes differ, so the numbers of nodes and elements stand for other \
                        places in the other run. Take the whole part."
                    .into(),
            );
        }
    }
    // A set, a region or a value can choose other places in the other run, and a box has the unit of
    // this one.
    let chosen = match of {
        curves::Of::Selection(selection) => {
            let found = run.selected(selection)?;
            let numbers = found.numbers();
            curves::Of::Selection(Selection {
                of: found.of,
                changes: vec![Change::Add(match found.of {
                    Kind::Nodes => Choosing::Nodes(numbers),
                    Kind::Elements => Choosing::Elements(numbers),
                })],
            })
        }
        of => of.clone(),
    };
    let there = curves::Asked {
        field: pair.other_name.clone(),
        reduce: pair.other_reduce,
        over: asked.over,
        recovered: asked.recovered,
        of: chosen,
        limit: None,
    };
    let mut series = curves::curve(other, &there, is_stopped, tell)?;
    series.title = format!("run {:?}: {}", asked.other_name, series.title);
    if matches!(of, curves::Of::Selection(_)) {
        series.note("The places are those that are selected in the shown run.");
    }
    // As the runs name them, without the answers of the user, which the other curves do not have.
    let named = |run: &Opened, name: &str, reduce: Reduce| {
        first_field(run, name).and_then(|field| Choice::new(reduce, field).unit)
    };
    let unit = named(other, &pair.other_name, pair.other_reduce);
    let own_unit = named(run, &asked.field, asked.reduce);
    if pair.factor != 1. {
        for n in 0..series.columns.len() {
            if series.columns[n].is_place || series.columns[n].unit != unit {
                continue;
            }
            for row in &mut series.rows {
                row.values[n] = row.values[n].map(|x| x * pair.factor);
            }
        }
        series.note("The unit is converted to that of the other curves.");
    }
    for column in series
        .columns
        .iter_mut()
        .filter(|column| !column.is_place && column.unit == unit)
    {
        column.unit = own_unit.clone();
    }
    if let (None, Some(unit)) = (&own_unit, &pair.choice.unit) {
        series.note(format!(
            "The numbers are in {unit}, as you have said for the shown run. The curves of that run have no \
             name of the unit, so this one has none either, and both are in one chart."
        ));
    }
    pair.doubts()
        .into_iter()
        .for_each(|doubt| series.doubt(doubt));
    let (own, all) = (&run.results.steps, &other.results.steps);
    let partners = partners(own, all, asked.matching, pair.times.factor());
    match pair.times {
        Times::Apart([unit, there]) => series.doubt(format!(
            "The times of that run are in {there} and those of the shown one in {unit}, by their units. They are \
             not converted, so do not read the two curves over the same time."
        )),
        Times::By(factor) if factor != 1. => {
            for row in &mut series.rows {
                row.time = row.time.map(|time| time * factor);
            }
            series.note("The times are converted to the unit of time of the shown run.");
        }
        _ => {}
    }
    (pair.times.doubt(asked.matching).into_iter()).for_each(|doubt| series.doubt(doubt));
    let mut without = 0;
    series.columns.push(Column::place("step of that run"));
    for row in &mut series.rows {
        row.values.push(row.step.map(|step| step as f64));
        let place = all.iter().position(|one| Some(one.step) == row.step);
        let mut partner = own.iter().zip(&partners);
        // With one step for all, a curve still goes over its own.
        let found = match asked.matching {
            Matching::Step(_) => own.iter().find(|one| Some(one.step) == row.step),
            _ => partner
                .find(|(_, of)| of.is_some() && **of == place)
                .map(|(one, _)| one),
        };
        without += usize::from(found.is_none());
        row.step = found.map(|one| one.step);
    }
    series.note(
        "The steps are those of the shown run that go with the steps of that run, whose own are in the \
         last column.",
    );
    if without > 0 {
        series.note(format!(
            "{without} of {} steps of that run have no partner in the shown run.",
            series.rows.len()
        ));
    }
    Ok(series.finish())
}
