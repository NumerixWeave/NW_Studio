//! Whether the units of length and the elastic constants fit the strain that the run has stored.
//!
//! A wrong unit or a wrong constant gives numbers that look right, and a balance of forces does not
//! show it. The strain does: it follows from the displacement over the size of the mesh, and an
//! elastic stress follows from it. What the strain cannot tell stays open. Nothing here changes a
//! number, and constants that would fit are only named.

use std::collections::BTreeMap;

use super::body::{Group, Vector};
use super::inputs::Inputs;
use super::load::Loader;
use super::selection::Selected;
use super::series::{Series, Status};
use super::units::{self, Kind, Units};
use crate::view::facts::{is_modulus, is_ratio, DISPLACEMENT, PLASTIC_STRAIN};
use crate::view::index::{At, Field};
use crate::view::strain::{dot, follows, is_far, spread, Kind as Measure, Pair, Six};
use crate::view::tensor;

/// A stress that is further from the law than this, as a part of it, does not follow the law.
const MOST_ERROR: f64 = 0.05;
/// Other constants are named only when the stress follows from them so closely.
const CLEAR: f64 = 0.01;
/// The part of the squares of the strains that must be left without their mean, or nothing tells the
/// slope of the stress from a stress that was there before.
const VARIED: f64 = 1e-4;
/// The work between two steps can be wrong when more of the strain than this is not linear in the
/// displacement.
const BENT: f64 = 0.05;

/// The strain of the run: its name, the places of its components, and what makes a shear half the
/// change of the angle: both ways where the run does not say which it is.
struct Strain<'a> {
    name: &'a str,
    field: &'a Field,
    places: [usize; 6],
    shears: Vec<f64>,
}

impl<'a> Strain<'a> {
    /// The field that is named as strain, by its quantity or else its name. That it is the whole
    /// strain is not taken for granted: only one that fits says something.
    fn of(inputs: &Inputs<'a>) -> Option<Self> {
        let all = inputs.results.steps.iter().flat_map(|step| &step.fields);
        let mut named: Vec<(&str, &Field)> = Vec::new();
        for (name, field) in all {
            let is_strain = match field.quantity.as_deref() {
                Some(quantity) => quantity == "strain",
                None => name.eq_ignore_ascii_case("strain"),
            };
            if is_strain && !named.iter().any(|(known, _)| known == name) {
                named.push((name, field));
            }
        }
        let plain = named
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case("strain"));
        let (name, field) = match (&named[..], plain) {
            ([one], _) => *one,
            (_, Some(place)) => named[place],
            _ => return None,
        };
        let is_turned = field.measure.as_deref() == Some("Green-Lagrange")
            && field.frame.as_deref() == Some("deformed");
        let is_usable = field.at == At::Point
            && !is_turned
            && !field.values.dtype.is_whole()
            && tensor::is_without_unit(field);
        let [xx, yy, zz, xy, yz, xz] = tensor::named(field).filter(|_| is_usable)?;
        Some(Self {
            name,
            field,
            places: [xx, yy, zz, xy, xz, yz],
            shears: match field.shear.as_deref() {
                Some("tensor") => vec![1.],
                Some("engineering") => vec![0.5],
                _ => vec![1., 0.5],
            },
        })
    }

    fn points(&self) -> usize {
        self.field.values.shape[1]
    }

    fn six(&self, row: &[f64]) -> Six {
        self.places.map(|place| row[place])
    }
}

fn with_shear(six: Six, shear: f64) -> Six {
    let [xx, yy, zz, xy, xz, yz] = six;
    [xx, yy, zz, shear * xy, shear * xz, shear * yz]
}

/// Of the steps that have a field, the last, the middle and the first one.
fn some_steps(inputs: &Inputs, steps: &[u64], fields: &[&str]) -> Vec<u64> {
    let results = inputs.results;
    let has = |step: u64, name: &str| {
        let field = results.field(step, name);
        field.is_ok_and(|field| results.check(&field.values).is_ok())
    };
    let is_there = |step: &&u64| fields.iter().all(|name| has(**step, name));
    let steps: Vec<u64> = steps.iter().filter(is_there).copied().collect();
    let mut some: Vec<u64> = Vec::new();
    if let Some(last) = steps.len().checked_sub(1) {
        for place in [last, last / 2, 0] {
            if !some.contains(&steps[place]) {
                some.push(steps[place]);
            }
        }
    }
    some
}

/// What the strain says about the units of the mesh and of the displacement.
#[derive(Debug, Clone, PartialEq)]
pub enum Lengths {
    /// They fit together, and the user has not given both.
    Fit,
    /// Why nothing could say it about a unit that the user has given.
    Open(String),
    /// The strain is 100 times too large: it is in percent, or the units are wrong.
    Doubtful,
    /// The run has named the units, or no number has one.
    NotAsked,
}

impl Lengths {
    /// Say it in a table. The answer is the status that the numbers have at best.
    pub fn tell(&self, series: &mut Series) -> Status {
        match self {
            Self::Fit => series.note(
                "The strain of the run fits the units of length of the mesh and the displacement.",
            ),
            Self::Open(why) => series.explain(why),
            Self::Doubtful => {
                series.explain(
                    "The strain of the run is 100 times that of the displacement in the mesh. It is in \
                     percent, or the units of length are wrong.",
                );
                return Status::Unchecked;
            }
            Self::NotAsked => {}
        }
        Status::Checked
    }
}

/// An error when the units cannot be right, with those that would be. `is_moved` when the displacement
/// is brought to the unit of the mesh.
pub fn lengths(
    inputs: &Inputs,
    loader: &Loader,
    steps: &[u64],
    is_moved: bool,
) -> Result<Lengths, String> {
    let mesh_unit = inputs
        .length_unit()
        .filter(|unit| units::is_known(Kind::Length, Some(unit)));
    if mesh_unit.is_none() && !is_moved {
        return Ok(Lengths::NotAsked);
    }
    let is_given = inputs.has_given_length();
    let open = |why: &str| match (is_given, mesh_unit) {
        (true, Some(_)) => Lengths::Open(format!(
            "The length unit of the mesh is from you, and Studio could not check it: {why}."
        )),
        _ => Lengths::NotAsked,
    };
    let Some((name, unit, is_given_too)) = displacement(inputs) else {
        return Ok(open("the run names no displacement"));
    };
    let unit = unit.filter(|unit| units::is_known(Kind::Displacement, Some(unit)));
    if unit.is_none() && !is_moved {
        return Ok(open("the displacement has no unit"));
    }
    let Some(strain) = Strain::of(inputs) else {
        return Ok(open(
            "the run has no strain at the integration points that Studio can read",
        ));
    };
    let mut both = Units::default();
    let places = [(Kind::Length, mesh_unit), (Kind::Displacement, unit)];
    let [mesh, own] = places.map(|(kind, unit)| both.add(kind, unit));
    let taken = both.relative(own, mesh);
    // A strain that was added up over the steps can be ten times too large in one of them. So the
    // other steps count too, also those that were not chosen.
    let all: Vec<u64> = inputs.results.steps.iter().map(|step| step.step).collect();
    let names = [strain.name, name];
    let mut some = some_steps(inputs, steps, &names);
    some.extend(some_steps(inputs, &all, &names));
    let mut known: BTreeMap<u64, Vec<Pair>> = BTreeMap::new();
    for step in &some {
        if !known.contains_key(step) {
            let pairs = pairs(inputs, loader, *step, &strain, name);
            loader.go_on()?;
            known.insert(*step, pairs.unwrap_or_default());
        }
    }
    let mut factors = some
        .iter()
        .filter_map(|step| factor(&strain, &known[step], taken));
    let Some(factor) = factors.next() else {
        return Ok(open(
            "the strain of the run does not follow from the displacement",
        ));
    };
    if known
        .values()
        .any(|pairs| is_far_from(&strain, pairs, factor))
    {
        return Ok(open(
            "the strain of the run does not follow from the displacement in the same way in all steps",
        ));
    }
    if factor == taken {
        return Ok(match (unit, is_given && is_given_too) {
            (None, _) => open("the displacement has no unit"),
            (_, true) => open("the unit of the displacement is from you too"),
            _ => Lengths::Fit,
        });
    }
    if strain.field.unit.is_none() && (factor / taken - 100.).abs() < 1e-6 {
        return Ok(Lengths::Doubtful);
    }
    let mesh = (mesh_unit, is_given);
    Err(wrong(mesh, (unit, is_given_too), factor))
}

/// The displacement with its unit, and whether the user has given that. One that nobody has named
/// counts when no other field can be it, because only one that fits says something.
fn displacement<'a>(inputs: &Inputs<'a>) -> Option<(&'a str, Option<&'a str>, bool)> {
    if let Ok(known) = inputs.field(DISPLACEMENT) {
        return Some((
            known.name,
            known.unit,
            known.unit != known.field.unit.as_deref(),
        ));
    }
    let [name] = inputs.candidates(DISPLACEMENT)[..] else {
        return None;
    };
    let mut steps = inputs.results.steps.iter();
    let field = steps.find_map(|step| step.fields.get(name))?;
    Some((name, field.unit.as_deref(), false))
}

fn pairs(
    inputs: &Inputs,
    loader: &Loader,
    step: u64,
    strain: &Strain,
    displacement: &str,
) -> Result<Vec<Pair>, String> {
    let results = inputs.results;
    let numbers: Vec<u32> = spread(inputs.mesh.element_count())
        .map(|n| n as u32)
        .collect();
    let field = results.field(step, strain.name)?;
    let points = strain.points();
    let rule_of = |cells: &_| inputs.rule(cells, points);
    let (body, rows) = loader.body(Some(&numbers), Some(step), &[field], &rule_of)?;
    let moved = loader.vectors(&results.field(step, displacement)?.values)?;
    let mut stored = rows.fields[0].chunks_exact(points * field.width());
    let mut pairs = Vec::new();
    for group in &body.groups {
        let at = group.rule.points.iter();
        let slopes: Vec<_> = at.map(|point| group.element.slopes(point.at)).collect();
        for nodes in group.nodes.chunks_exact(group.element.nodes.len()) {
            let of = |all: &[[f64; 3]]| nodes.iter().map(|n| all[*n as usize]).collect::<Vec<_>>();
            let (places, moved) = (of(&body.places), of(&moved));
            let rows = stored
                .next()
                .unwrap_or_default()
                .chunks_exact(field.width());
            pairs.extend(Pair::of(
                &slopes,
                &places,
                &moved,
                rows.map(|row| strain.six(row)),
            ));
        }
    }
    Ok(pairs)
}

fn is_that_of(pairs: &[Pair], shear: f64, factor: f64) -> bool {
    let pairs = sheared(pairs, shear);
    let mut kinds = [Measure::Small, Measure::Green].into_iter();
    kinds.any(|kind| follows(&pairs, kind, factor))
}

fn sheared(pairs: &[Pair], shear: f64) -> Vec<Pair> {
    let mut pairs = pairs.to_vec();
    (pairs.iter_mut()).for_each(|pair| pair.stored = with_shear(pair.stored, shear));
    pairs
}

/// Whatever the shear is, see [`is_far`].
fn is_far_from(strain: &Strain, pairs: &[Pair], factor: f64) -> bool {
    let mut shears = strain.shears.iter();
    shears.all(|shear| is_far(&sheared(pairs, *shear), factor))
}

/// What the shear of the strain can be: only one where the displacement shows it.
fn shears(
    inputs: &Inputs,
    loader: &Loader,
    steps: &[u64],
    strain: &Strain,
) -> Result<Vec<f64>, String> {
    let all = strain.shears.clone();
    let (2.., Some((name, unit, _))) = (all.len(), displacement(inputs)) else {
        return Ok(all);
    };
    let mut both = Units::default();
    let mesh = both.add(Kind::Length, inputs.length_unit());
    let own = both.add(Kind::Displacement, unit);
    let taken = both.relative(own, mesh);
    for step in some_steps(inputs, steps, &[strain.name, name]) {
        let pairs = pairs(inputs, loader, step, strain, name).unwrap_or_default();
        loader.go_on()?;
        let can_be = |shear: &f64| {
            let mut factors = (-9..=9).map(|power| taken * 10_f64.powi(power));
            factors.any(|factor| is_that_of(&pairs, *shear, factor))
        };
        let fitting: Vec<f64> = all.iter().copied().filter(can_be).collect();
        if fitting.len() == 1 {
            return Ok(fitting);
        }
    }
    Ok(all)
}

/// By how much the displacement must be multiplied to give the strain. `taken` is what the units say,
/// and another answer is a power of ten away from it. `None` when nothing shows it clearly.
fn factor(strain: &Strain, pairs: &[Pair], taken: f64) -> Option<f64> {
    let fits = |factor: f64| {
        let mut shears = strain.shears.iter();
        shears.any(|shear| is_that_of(pairs, *shear, factor))
    };
    if fits(taken) {
        return Some(taken);
    }
    if !is_far_from(strain, pairs, taken) {
        return None;
    }
    let others = (-9..=9).filter(|power| *power != 0);
    let mut others = others.map(|power| taken * 10_f64.powi(power));
    others.find(|factor| fits(*factor))
}

/// Why the units cannot be right, and which would fit. A unit that the run names is changed only when
/// the user has given neither.
fn wrong(
    (mesh, is_mesh_given): (Option<&str>, bool),
    (own, is_own_given): (Option<&str>, bool),
    factor: f64,
) -> String {
    let size = |unit: Option<&str>| unit.and_then(units::length_in_si);
    let is_open = |unit: Option<&str>, is_given: bool| {
        unit.is_none() || is_given || !(is_mesh_given || is_own_given)
    };
    let for_mesh = size(own).and_then(|own| units::length_named(own / factor));
    let for_own = size(mesh).and_then(|mesh| units::length_named(mesh * factor));
    let mut fitting = Vec::new();
    if let Some(unit) = for_mesh.filter(|_| is_open(mesh, is_mesh_given)) {
        fitting.push(format!("a mesh in {unit}"));
    }
    if let Some(unit) = for_own.filter(|_| is_open(own, is_own_given)) {
        fitting.push(format!("a displacement in {unit}"));
    }
    let start = "There are no numbers, because the units of length cannot be right:";
    let taken = match (mesh, own) {
        (Some(mesh), Some(own)) => format!(", not a mesh in {mesh} with a displacement in {own}"),
        _ => String::new(),
    };
    match fitting.is_empty() {
        true => format!(
            "{start} by the strain of the run, the displacement and the mesh are not in the units that \
             are named or taken for them. Name both."
        ),
        false => format!("{start} the strain of the run fits {}{taken}.", fitting.join(", or ")),
    }
}

/// The constants of a region in the unit of its stress: Young's modulus and Poisson's ratio.
pub type Constants = [f64; 2];

/// What the strain says about the constants of a region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Law {
    Fits,
    /// The stress follows from the strain with these constants.
    Other(Constants),
    /// It does not follow with any, or only roughly, or not enough of it is seen.
    Open,
    /// The answer depends on whether the shear is half the change of the angle, which nothing says.
    UnknownShear,
}

impl Law {
    fn is_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Other(one), Self::Other(other)) => {
                let mut both = one.iter().zip(other);
                both.all(|(a, b)| (a - b).abs() <= CLEAR * a.abs().max(b.abs()))
            }
            _ => self == other,
        }
    }
}

/// Sums over integration points, from which the constants that fit best follow. A stress is
/// `a` times the trace of the strain, on the diagonal, and `b` times the strain.
#[derive(Debug, Clone, Copy, Default)]
struct Sums {
    /// Trace by trace, strain by strain, traces of both, stress by strain, and stress by stress.
    trace: f64,
    strain: f64,
    traces: f64,
    both: f64,
    stress: f64,
    /// Of all points, to take away the means.
    count: f64,
    all_stress: Six,
    all_strain: Six,
}

fn trace([xx, yy, zz, ..]: &Six) -> f64 {
    xx + yy + zz
}

impl Sums {
    fn add(&mut self, stress: &Six, strain: &Six) {
        let size = dot(strain, strain);
        if !size.is_finite() || !dot(stress, stress).is_finite() {
            return;
        }
        self.trace += trace(strain).powi(2);
        self.strain += size;
        self.traces += trace(stress) * trace(strain);
        self.both += dot(stress, strain);
        self.stress += dot(stress, stress);
        self.count += 1.;
        for n in 0..6 {
            self.all_stress[n] += stress[n];
            self.all_strain[n] += strain[n];
        }
    }

    /// The sums of what differs from the mean stress and the mean strain.
    fn without_means(&self) -> Self {
        let (stress, strain) = (&self.all_stress, &self.all_strain);
        let less = |sum: f64, of_means: f64| sum - of_means / self.count;
        Self {
            trace: less(self.trace, trace(strain).powi(2)),
            strain: less(self.strain, dot(strain, strain)),
            traces: less(self.traces, trace(stress) * trace(strain)),
            both: less(self.both, dot(stress, strain)),
            stress: less(self.stress, dot(stress, stress)),
            ..*self
        }
    }

    /// How far the stress is from the law, as a part of it.
    fn error(&self, [a, b]: [f64; 2]) -> f64 {
        let law = a * a * 3. * self.trace + 2. * a * b * self.trace + b * b * self.strain;
        let left = self.stress - 2. * (a * self.traces + b * self.both) + law;
        (left.max(0.) / self.stress).sqrt()
    }

    /// The constants that fit best, when the strain shows both. They come from the changes of stress
    /// and strain alone, and must give the whole stress too: they do not when there was a stress before.
    fn best(&self) -> Option<Constants> {
        let own = self.without_means();
        let share = own.trace / (3. * own.strain);
        if own.strain < VARIED * self.strain || !(1e-3..=1. - 1e-3).contains(&share) {
            return None;
        }
        let size = 3. * own.trace * own.strain - own.trace * own.trace;
        let a = (own.traces * own.strain - own.trace * own.both) / size;
        let b = (3. * own.trace * own.both - own.trace * own.traces) / size;
        let (shear, ratio) = (b / 2., a / (2. * a + b));
        let modulus = 2. * shear * (1. + ratio);
        let is_usable = is_modulus(modulus) && is_ratio(ratio);
        (is_usable && self.error([a, b]) <= CLEAR).then_some([modulus, ratio])
    }

    fn judge(&self, [modulus, ratio]: Constants) -> Law {
        let twice_shear = modulus / (1. + ratio);
        let own = [twice_shear * ratio / (1. - 2. * ratio), twice_shear];
        match self.error(own) <= MOST_ERROR {
            true => Law::Fits,
            false => self.best().map_or(Law::Open, Law::Other),
        }
    }
}

/// Compare the stress of each region with the law of elasticity on the strain, in points that have
/// never yielded. A region is missing where the run does not say which these are, or has no strain.
/// `is_sure` when the strain is known not to be in percent.
pub fn laws(
    inputs: &Inputs,
    loader: &Loader,
    steps: &[u64],
    is_part: Option<&Selected>,
    constants: &BTreeMap<i64, Constants>,
    is_sure: bool,
) -> Result<BTreeMap<i64, Law>, String> {
    let mut sums: BTreeMap<i64, Vec<Sums>> = BTreeMap::new();
    let (Some(mut strain), Ok(stress)) = (Strain::of(inputs), inputs.true_stress()) else {
        return Ok(BTreeMap::new());
    };
    strain.shears = shears(inputs, loader, steps, &strain)?;
    let plastic = inputs.field(PLASTIC_STRAIN).ok();
    let is_like = |field: &Field| field.values.shape[1] == strain.points();
    if !is_like(stress.known.field) || plastic.is_some_and(|known| !is_like(known.field)) {
        return Ok(BTreeMap::new());
    }
    let mut names = vec![stress.known.name, strain.name];
    names.extend(plastic.iter().map(|known| known.name));
    let numbers = in_each_region(inputs, loader, is_part)?;
    let [xx, xy, xz, _, yy, yz, _, _, zz] = stress.places;
    let places = [xx, yy, zz, xy, xz, yz];
    for step in some_steps(inputs, steps, &names) {
        let fields = names.iter().map(|name| inputs.results.field(step, name));
        let fields: Vec<&Field> = fields.collect::<Result<_, _>>()?;
        let rule_of = |cells: &_| inputs.rule(cells, stress.points);
        let read = loader.body(Some(&numbers), Some(step), &fields, &rule_of);
        loader.go_on()?;
        let Ok((_, rows)) = read else {
            continue;
        };
        let rows_of = |n: usize| rows.fields[n].chunks_exact(fields[n].width());
        let all = rows_of(0).zip(rows_of(1)).enumerate();
        for (point, (stress, own)) in all {
            let region = rows.regions[point / strain.points()];
            let has_yielded = match rows.fields.get(2) {
                Some(plastic) => plastic[point].abs() > 1e-12,
                None => inputs.is_plastic(&[region].into()),
            };
            if has_yielded {
                continue;
            }
            let (stress, own) = (places.map(|place| stress[place]), strain.six(own));
            let known = sums.entry(region);
            let known = known.or_insert_with(|| vec![Sums::default(); strain.shears.len()]);
            for (sums, shear) in known.iter_mut().zip(&strain.shears) {
                sums.add(&stress, &with_shear(own, *shear));
            }
        }
    }
    let is_percent = |own: f64, other: f64| (other * 100. / own - 1.).abs() < MOST_ERROR;
    let is_sure = is_sure || strain.field.unit.is_some();
    let judge = |(region, sums): (i64, Vec<Sums>)| {
        let own = *constants.get(&region)?;
        // A body without load says nothing.
        let sums = sums
            .iter()
            .filter(|sums| sums.stress > 0. && sums.strain > 0.);
        let all: Vec<Law> = sums.map(|sums| sums.judge(own)).collect();
        let first = *all.first()?;
        let law = match first {
            _ if !all.iter().all(|law| law.is_like(&first)) => Law::UnknownShear,
            Law::Other([modulus, _]) if !is_sure && is_percent(own[0], modulus) => Law::Open,
            law => law,
        };
        Some((region, law))
    };
    Ok(sums.into_iter().filter_map(judge).collect())
}

/// Some elements of each region, to see whether the body turns or deforms a lot.
pub struct Watched {
    groups: Vec<Group>,
    regions: Vec<i64>,
}

/// For each region the sums of [`Pair::bent`] in one state.
pub type Bent = BTreeMap<i64, [f64; 2]>;

impl Watched {
    /// `points` are those of the stress.
    pub fn new(
        inputs: &Inputs,
        loader: &Loader,
        is_part: Option<&Selected>,
        points: usize,
    ) -> Result<Self, String> {
        let numbers = in_each_region(inputs, loader, is_part)?;
        let rule_of = |cells: &_| inputs.rule(cells, points);
        let (body, rows) = loader.body(Some(&numbers), None, &[], &rule_of)?;
        Ok(Self {
            groups: body.groups,
            regions: rows.regions,
        })
    }

    /// `moved` is in the unit of `places`. Eroded elements do not count, they can fly far away.
    pub fn bent(&self, places: &[Vector], moved: &[Vector], alive: Option<&[bool]>) -> Bent {
        let mut bent = Bent::new();
        let mut regions = self.regions.iter();
        for group in &self.groups {
            let at = group.rule.points.iter();
            let slopes: Vec<_> = at.map(|point| group.element.slopes(point.at)).collect();
            let elements = group.nodes.chunks_exact(group.element.nodes.len());
            for ((nodes, number), region) in elements.zip(&group.numbers).zip(&mut regions) {
                if alive.is_some_and(|all| !all[*number as usize]) {
                    continue;
                }
                let of =
                    |all: &[Vector]| nodes.iter().map(|n| all[*n as usize]).collect::<Vec<_>>();
                let (places, moved) = (of(places), of(moved));
                let sums = bent.entry(*region).or_default();
                for slopes in slopes.chunks(1) {
                    let pair = Pair::of(slopes, &places, &moved, std::iter::once([0.; 6]));
                    let own = pair.map_or([0.; 2], |pair| pair.bent());
                    (sums.iter_mut().zip(own)).for_each(|(sum, own)| *sum += own);
                }
            }
        }
        bent
    }
}

/// Work that is made of few steps can be wrong, because the body has turned or deformed a lot in one
/// of these states. The last one is that in which the work is looked at.
pub fn is_bent(states: &[Bent], region: i64) -> bool {
    let of = |bent: &Bent| bent.get(&region).copied().unwrap_or_default();
    let now = states.last().map_or(0., |bent| of(bent)[0]);
    states.iter().any(|bent| of(bent)[1] > BENT * now)
}

/// Some elements of each region, in rising order.
fn in_each_region(
    inputs: &Inputs,
    loader: &Loader,
    is_part: Option<&Selected>,
) -> Result<Vec<u32>, String> {
    let count = inputs.mesh.element_count();
    let is_in = |element: usize| is_part.is_none_or(|all| all.marks[element]);
    let each = |take: &mut dyn FnMut(i64, usize)| match &inputs.mesh.element_region {
        None => {
            (0..count).filter(|n| is_in(*n)).for_each(|n| take(0, n));
            Ok(())
        }
        Some(array) => {
            let mut first = 0;
            inputs.results.for_each_piece(array, 1, |rows| {
                for (n, region) in (first..).zip(rows).filter(|(n, _)| is_in(*n)) {
                    take(*region as i64, n);
                }
                first += rows.len();
                loader.go_on()
            })
        }
    };
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    each(&mut |region, _| *counts.entry(region).or_default() += 1)?;
    // The places among those of a region that are still to come, the next one last.
    let turned = |count: usize| {
        spread(count)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect()
    };
    let mut wanted: BTreeMap<i64, (usize, Vec<usize>)> = (counts.into_iter())
        .map(|(region, count)| (region, (0, turned(count))))
        .collect();
    let mut numbers = Vec::new();
    each(&mut |region, element| {
        let Some((seen, wanted)) = wanted.get_mut(&region) else {
            return;
        };
        if wanted.last() == Some(seen) {
            wanted.pop();
            numbers.push(element as u32);
        }
        *seen += 1;
    })?;
    Ok(numbers)
}

/// Three digits, for a sentence.
pub fn short(x: f64) -> String {
    if x == 0. || !x.is_finite() {
        return x.to_string();
    }
    let digits = 2 - x.abs().log10().floor() as i32;
    let unit = 10_f64.powi(digits);
    let round = format!("{:.*}", digits.max(0) as usize, (x * unit).round() / unit);
    match round.contains('.') {
        true => round.trim_end_matches('0').trim_end_matches('.').into(),
        false => round,
    }
}
