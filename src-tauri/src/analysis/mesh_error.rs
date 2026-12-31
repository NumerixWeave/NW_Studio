//! How much the stress would change with a finer mesh, after Zienkiewicz and Zhu (1987, 1992).
//!
//! The recovered stress is smoother and mostly nearer to the truth than the stress of the elements. The
//! norm of their difference is taken as the error of the stress. With the elastic constants the norm
//! is that of the energy, the root of the integral of `d : C⁻¹ : d` with `d` as the difference; without
//! them it is the plain one, the root of the integral of `d : d`.
//!
//! It is an estimate and no bound. A run stores the stress at the integration points only, and at some
//! of them it is better than elsewhere in the element. So where a run has few points, the stress is
//! continued through the element, as the shape functions allow it, and compared there too.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError};

use super::body::{plus_times, Body, Inner, Vector};
use super::compare::{largest_of, packed, spread};
use super::containing::Elements;
use super::inputs::{Inputs, Known, Measure, Stress};
use super::job::{complete, listed, over_some, Job, Problem};
use super::load::{Loader, Rows, CHANGED};
use super::nodal::in_shares;
use super::question::Question;
use super::question::Wanted as Analysis;
use super::series::{Column, Row, Series, Status};
use super::units::{Kind, Units, MIXED};
use super::values::length_of;
use crate::elements::{Element, Point, Rule};
use crate::view::facts::{DISPLACEMENT, PLASTIC_STRAIN, STRESS};
use crate::view::field::own;
use crate::view::index::{Mesh, Step};
use crate::view::open::{Opened, Wanted};
use crate::view::recovery::{points_of, Everywhere};

/// The part of the squared error that "most of it" means.
const MOST_OF_IT: f64 = 0.5;
/// Percent, when nobody names another aim.
const AIM: f64 = 5.;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Norm {
    Energy,
    Plain,
}

/// What a number in the picture is.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// The norm of the error in each element.
    Error,
    /// By how much an element should be smaller for the wanted error.
    Finer,
}

pub const NO_BOUND: &str = "It is an estimate from the recovered stress, not a bound: the true error \
    can be larger or smaller. It sees only the error of the mesh, not that of the model, the time steps \
    or the solver.";
const EIGHT_OF_TWENTY: &str = "An element with 20 nodes has its stress at 8 points here and is continued from \
    them. In tests this made the estimate about a fifth to a quarter too large, also at a crack tip.";
const SINGULAR: &str = "At a crack tip, a sharp corner that points into the body or a load on a point or line, \
    the stress has no limit. The error stays large there with any mesh, and the estimate is less exact.";
const NO_REGIONS: &str =
    "The run names no regions. Where two materials meet, a jump of the stress is \
    right, but it counts as an error here.";
const FLOW: &str =
    "The material can flow plastically. Where it has, this is the error of the stress \
    only and says little about that of the plastic strain.";
const PLAIN: &str =
    "Without the elastic constants this is the plain norm of the difference of the \
    stresses, not an energy. It weighs materials of different stiffness wrongly.";

/// Four and four points near corners and faces and six near edges: exact for products of up to five
/// coordinates.
fn tetrahedron_points() -> Vec<Point> {
    const NEAR: [(f64, f64); 2] = [
        (0.092_735_250_310_891_2, 0.012_248_840_519_393_66),
        (0.310_885_919_263_300_5, 0.018_781_320_953_002_64),
    ];
    const EDGE: (f64, f64) = (0.045_503_704_125_649_7, 0.007_091_003_462_846_911);
    let mut points = Vec::new();
    let mut add = |shares: [f64; 4], weight| {
        points.push(Point {
            at: [shares[1], shares[2], shares[3]],
            weight,
        });
    };
    for (share, weight) in NEAR {
        for corner in 0..4 {
            let mut shares = [share; 4];
            shares[corner] = 1. - 3. * share;
            add(shares, weight);
        }
    }
    for (a, b) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
        let mut shares = [EDGE.0; 4];
        shares[a] = 0.5 - EDGE.0;
        shares[b] = 0.5 - EDGE.0;
        add(shares, EDGE.1);
    }
    points
}

/// A place in an element at which both stresses are compared.
struct Place {
    inner: Inner,
    /// The part of each integration point in the stress of the element there.
    parts: Vec<f64>,
}

/// The places for elements of a kind, and how the stress of the run is continued to them.
fn places(element: &'static Element, rule: &Rule) -> Vec<Place> {
    let count = rule.points.len();
    let same = |points: &[Point]| -> Vec<Place> {
        let all = points.iter().enumerate();
        all.map(|(n, point)| Place {
            inner: Inner::new(element, point),
            parts: (0..count)
                .map(|other| f64::from(u8::from(other == n)))
                .collect(),
        })
        .collect()
    };
    let at = |points: Vec<Point>, parts: &dyn Fn(Vector) -> Vec<f64>| -> Vec<Place> {
        let place = |point: &Point| Place {
            inner: Inner::new(element, point),
            parts: parts(point.at),
        };
        points.iter().map(place).collect()
    };
    match (element.is_tetrahedron(), count) {
        // The stress is the same in the whole element.
        (true, 1) => at(tetrahedron_points(), &|_| vec![1.]),
        (false, 1) => {
            let points = Rule::of(12, 8, None).map_or(rule.points.clone(), |rule| rule.points);
            at(points, &|_| vec![1.])
        }
        // It is linear, which four points tell.
        (true, 4) => {
            let share = |of: Vector, corner: usize| match corner {
                0 => 1. - of.iter().sum::<f64>(),
                _ => of[corner - 1],
            };
            // Each point is as near to one corner as the others are far from it.
            let nearest = |point: &Point| {
                let all = (0..4).map(|corner| (share(point.at, corner), corner));
                all.fold(
                    (f64::MIN, 0),
                    |best, one| if one.0 > best.0 { one } else { best },
                )
            };
            let own: Vec<_> = rule.points.iter().map(nearest).collect();
            at(tetrahedron_points(), &|x| {
                let part = |(near, corner): &(f64, usize)| {
                    let far = (1. - near) / 3.;
                    (share(x, *corner) - far) / (near - far)
                };
                own.iter().map(part).collect()
            })
        }
        // With nodes between the corners, these eight points are better than the rest of the element.
        (false, 8) if element.is_curved() => {
            let points = Rule::of(25, 27, None).map_or(rule.points.clone(), |rule| rule.points);
            at(points, &|x| {
                let part = |point: &Point| {
                    let along = |i: usize| 0.5 * (1. + x[i] / point.at[i]);
                    along(0) * along(1) * along(2)
                };
                rule.points.iter().map(part).collect()
            })
        }
        _ => same(&rule.points),
    }
}

/// Twice the shear modulus and Poisson's ratio by one plus itself, in the unit of the stress.
type Constants = BTreeMap<i64, (f64, f64)>;

/// What the run must have, and what stays the same in all steps.
struct Basis<'a> {
    inputs: &'a Inputs<'a>,
    /// With the orders of the integration points that the user has named.
    mesh: Mesh,
    stress: Stress<'a>,
    /// With the factor that gives it the unit of the mesh.
    displacement: Option<(Known<'a>, f64)>,
    constants: Option<Constants>,
    /// Gives the squared norm the units of the SI.
    factor: f64,
    unit: Option<String>,
    units: Units,
    can_flow: bool,
}

/// Each condition with the reason why it fails.
pub fn needs(inputs: &Inputs, regions: &BTreeSet<i64>, norm: Norm) -> Vec<Result<(), String>> {
    let stress = match inputs.stress() {
        Ok(stress) if stress.measure == Measure::FirstPiola => Err(
            "The error of the mesh needs a Cauchy or small strain stress, not a first \
             Piola-Kirchhoff one."
                .into(),
        ),
        _ => inputs.true_stress(),
    };
    let recovery = stress.as_ref().map_err(Clone::clone).and_then(|stress| {
        let mesh = named_mesh(inputs, stress);
        points_of(&mesh, stress.known.field)?;
        Everywhere::check_size(&mesh)
    });
    let displacement = stress.and_then(|stress| inputs.displacement_for(&stress).map(|_| ()));
    let constants = match norm {
        Norm::Energy => (inputs.elastic(regions).map(|_| ()))
            .map_err(|why| format!("{why} The plain norm needs no constants.")),
        Norm::Plain => Ok(()),
    };
    vec![recovery, displacement, constants]
}

/// The recovery takes the order of the points from the mesh, so what the user says goes there.
fn named_mesh(inputs: &Inputs, stress: &Stress) -> Mesh {
    let mut mesh = inputs.mesh.clone();
    for (cells, own) in mesh.cells.iter_mut().zip(&inputs.mesh.cells) {
        cells.point_order = inputs.order(own, stress.points).map(str::to_string);
    }
    mesh
}

impl<'a> Basis<'a> {
    fn new(inputs: &'a Inputs<'a>, regions: &BTreeSet<i64>, norm: Norm) -> Result<Self, String> {
        needs(inputs, regions, norm)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        let stress = inputs.true_stress()?;
        let mut units = Units::default();
        let length = units.add(Kind::Length, inputs.length_unit());
        let own = units.add(Kind::Stress, stress.known.unit);
        let displacement = inputs.displacement_for(&stress)?.map(|known| {
            let unit = units.add(Kind::Displacement, known.unit);
            (known, units.relative(unit, length))
        });
        let mut constants = None;
        if norm == Norm::Energy {
            let mut all = Constants::new();
            for (region, (modulus, ratio)) in inputs.elastic(regions)? {
                let unit = units.add(Kind::Modulus, modulus.unit);
                let modulus = modulus.value * units.relative(unit, own);
                all.insert(region, (modulus / (1. + ratio), ratio / (1. + ratio)));
            }
            constants = Some(all);
        }
        let of_stress = match norm {
            Norm::Energy => units.factor(own),
            Norm::Plain => units.factor(own).powi(2),
        };
        Ok(Self {
            mesh: named_mesh(inputs, &stress),
            factor: of_stress * units.factor(length).powi(3),
            unit: units.name(match norm {
                Norm::Energy => "√J",
                Norm::Plain => "Pa·√(m³)",
            }),
            can_flow: inputs.is_plastic(regions) || inputs.field(PLASTIC_STRAIN).is_ok(),
            inputs,
            stress,
            displacement,
            constants,
            units,
        })
    }

    /// The fields that a step must have.
    fn fields(&self) -> Vec<&'a str> {
        let displacement = self.displacement.iter().map(|(known, _)| known.name);
        std::iter::once(self.stress.known.name)
            .chain(displacement)
            .collect()
    }

    /// `d : C⁻¹ : d` or `d : d`, from xx, xy, xz, yx and so on.
    fn square(&self, d: &[f64; 9], region: i64) -> f64 {
        let square = d.iter().map(|x| x * x).sum::<f64>();
        let trace = d[0] + d[4] + d[8];
        match &self.constants {
            None => square,
            Some(all) => all.get(&region).map_or(f64::NAN, |(twice_shear, share)| {
                (square - share * trace * trace) / twice_shear
            }),
        }
    }

    fn has(&self, vtk_type: u8) -> bool {
        let mut cells = self.mesh.cells.iter();
        cells.any(|cells| cells.vtk_type == vtk_type)
    }

    /// Sentences that explain why the numbers are an estimate, and what the user has said for them.
    /// They stand below a saved picture too.
    fn doubts(&self) -> Vec<String> {
        let mut all = vec![NO_BOUND, SINGULAR];
        all.extend((self.stress.points == 8 && self.has(25)).then_some(EIGHT_OF_TWENTY));
        all.extend(self.mesh.element_region.is_none().then_some(NO_REGIONS));
        all.extend(self.can_flow.then_some(FLOW));
        all.extend(self.constants.is_none().then_some(PLAIN));
        all.extend(self.units.are_mixed().then_some(MIXED));
        let all = all.into_iter().map(String::from);
        let stated = self.inputs.stated(|key| match key {
            STRESS => true,
            DISPLACEMENT => self.displacement.is_some(),
            "youngs_modulus" | "poissons_ratio" | "law" => self.constants.is_some(),
            _ => false,
        });
        all.chain(stated).collect()
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = vec![match self.stress.measure {
            Measure::Cauchy => "Volumes are those of the deformed body.",
            _ => "Volumes are those before any displacement.",
        }
        .to_string()];
        if self.stress.points == 1 && self.has(12) {
            notes.push(
                "The run has the stress at one point of each hexahedron, so it counts as constant there. \
                 The stress that the elements themselves have can be better."
                    .into(),
            );
        }
        let mut words = super::series::Notes::default();
        self.units.note("Norms", &mut words);
        notes.extend(words.0);
        notes
    }
}

/// The errors of the elements in a step.
struct Errors {
    /// Squares, in the units of the table. Not a number for an element without a usable shape, and for
    /// eroded ones.
    squares: Vec<f64>,
    volumes: Vec<f32>,
    /// Of the stress itself.
    stress: f64,
    eroded: usize,
    /// Alive, but without a number.
    damaged: usize,
    /// Nodes whose recovered value is only the mean of the points around them.
    means: usize,
}

impl Errors {
    fn sum(&self) -> f64 {
        self.squares.iter().filter(|x| x.is_finite()).sum()
    }

    fn count(&self) -> usize {
        self.squares.iter().filter(|x| x.is_finite()).count()
    }

    /// Percent of the norm of the whole stress.
    fn relative(&self) -> f64 {
        let error = self.sum();
        match error + self.stress {
            whole if whole > 0. => 100. * (error / whole).sqrt(),
            _ => f64::NAN,
        }
    }

    /// The squared error that each element may have, when all have the same one.
    fn allowed(&self, aim: f64) -> f64 {
        (aim / 100.).powi(2) * (self.sum() + self.stress) / self.count() as f64
    }
}

/// The fits at all nodes, and the eroded elements to which they belong.
type Fits = Option<(String, Everywhere)>;

fn at_step(
    basis: &Basis,
    loader: &Loader,
    places_of: &[Vector],
    fits: &mut Fits,
    step: u64,
) -> Result<Errors, String> {
    let (inputs, stress) = (basis.inputs, &basis.stress);
    let results = inputs.results;
    let (alive, eroded) = inputs.run.alive(step)?;
    if fits.as_ref().is_none_or(|(key, _)| *key != eroded.key) {
        // Both together would need twice the memory.
        *fits = None;
        let found = Everywhere::new(results, &basis.mesh, stress.known.field, alive.as_deref())?;
        *fits = Some((eroded.key.clone(), found));
    }
    let (_, fits) = fits.as_ref().ok_or(CHANGED)?;
    loader.go_on()?;

    // Each component once, and where each of the nine is among them.
    let mut columns: Vec<usize> = stress.places.to_vec();
    columns.sort_unstable();
    columns.dedup();
    let count = columns.len();
    let of_nine = stress
        .places
        .map(|place| columns.partition_point(|column| *column < place));
    let field = results.field(step, stress.known.name)?;
    let width = field.width();
    results.check(&field.values)?;
    let mut gathered = fits.gather(columns, width);
    results.for_each_piece(&field.values, width * stress.points, |rows| {
        gathered.take(rows);
        loader.go_on()
    })?;
    let smooth = gathered.values();

    let mut moved = places_of.to_vec();
    if let Some((known, factor)) = &basis.displacement {
        let by = loader.vectors(&results.field(step, known.name)?.values)?;
        (moved.par_iter_mut().zip(by))
            .for_each(|(place, by)| *place = plus_times(*place, *factor, by));
    }
    let mut body = Body {
        places: moved,
        groups: Vec::new(),
    };
    let elements = basis.mesh.element_count();
    let mut errors = Errors {
        squares: vec![f64::NAN; elements],
        volumes: vec![0.; elements],
        stress: 0.,
        eroded: 0,
        damaged: 0,
        means: fits.sources.means,
    };
    let rule_of = |cells: &_| inputs.rule(cells, stress.points);
    let mut known: Vec<(u8, &str, Arc<Vec<Place>>)> = Vec::new();
    errors.eroded = loader.for_each_block(
        &mut body,
        None,
        Some(step),
        &[field],
        &rule_of,
        |body, rows: &Rows| {
            let group = &body.groups[0];
            let key = (group.element.vtk_type, group.rule.name);
            let places = match known.iter().find(|(kind, name, _)| (*kind, *name) == key) {
                Some((.., places)) => places.clone(),
                None => {
                    let places = Arc::new(places(group.element, &group.rule));
                    known.push((key.0, key.1, places.clone()));
                    places
                }
            };
            let nodes = group.element.nodes.len();
            let length = width * stress.points;
            let found = in_shares(group, |share| {
                let mut found = Vec::with_capacity(share.len());
                let (mut corners, mut slopes) = (Vec::new(), Vec::new());
                for element in share {
                    let own = &group.nodes[element * nodes..][..nodes];
                    corners.clear();
                    corners.extend(own.iter().map(|node| body.places[*node as usize]));
                    let number = group.numbers[element];
                    let sides: Vec<Option<usize>> =
                        own.iter().map(|node| fits.side(*node, number)).collect();
                    let values = &rows.fields[0][element * length..][..length];
                    let region = rows.regions[element];
                    let (mut error, mut whole, mut volume) = (0., 0., 0.);
                    for place in places.iter() {
                        let part = place.inner.place(&corners, &mut slopes).unwrap_or(f64::NAN);
                        let (mut raw, mut better) = ([0.; 9], [0.; 9]);
                        for (share, row) in place.parts.iter().zip(values.chunks_exact(width)) {
                            for (sum, column) in raw.iter_mut().zip(stress.places) {
                                *sum += share * row[column];
                            }
                        }
                        for (share, side) in place.inner.shape.iter().zip(&sides) {
                            let row = side.map(|side| &smooth[side * count..][..count]);
                            for (sum, column) in better.iter_mut().zip(of_nine) {
                                *sum += share * row.map_or(f64::NAN, |row| row[column]);
                            }
                        }
                        // A folded element has parts of both signs.
                        if part * volume < 0. {
                            volume = f64::NAN;
                        }
                        volume += part;
                        let part = part.abs();
                        let mut difference = better;
                        difference.iter_mut().zip(raw).for_each(|(a, b)| *a -= b);
                        error += part * basis.square(&difference, region);
                        whole += part * basis.square(&raw, region);
                    }
                    let is_there = (error + whole + volume).is_finite();
                    found.push(is_there.then_some((error, whole, volume.abs())));
                }
                found
            });
            for (number, found) in group.numbers.iter().zip(found.into_iter().flatten()) {
                let Some((error, whole, volume)) = found else {
                    errors.damaged += 1;
                    continue;
                };
                errors.squares[*number as usize] = basis.factor * error;
                errors.volumes[*number as usize] = volume as f32;
                errors.stress += basis.factor * whole;
            }
            Ok(())
        },
    )?;
    if errors.count() == 0 {
        return Err("No element has a number for the error.".into());
    }
    Ok(errors)
}

/// What the numbers of a step lack, for the texts.
fn gaps(errors: &Errors) -> Vec<String> {
    let mut all = Vec::new();
    if errors.damaged > 0 {
        all.push(format!(
            "{} elements have no number, because their shape or stress is not usable. Their error is \
             missing in the sum.",
            errors.damaged
        ));
    }
    if errors.means > 0 {
        all.push(format!(
            "At {} nodes the recovered stress is only the mean of the points around them, so the error \
             there is a guess.",
            errors.means
        ));
    }
    all
}

pub fn series(inputs: &Inputs, norm: Norm, steps: &[&Step], job: &Job) -> Result<Series, String> {
    let loader = Loader::new(inputs.results, inputs.mesh, job.is_stopped);
    let regions = loader.regions(None)?;
    let basis = Basis::new(inputs, &regions, norm)?;
    let [error, whole] = names(norm);
    let columns = vec![
        Column::new("estimated relative error of the stress", Some("%".into())).drawn(true),
        Column::new(error, basis.unit.clone()),
        Column::new(whole, basis.unit.clone()),
        Column::new(HOLD, Some("%".into())),
    ];
    let mut series = Series::new("error of the mesh, from the recovered stress", columns);
    series.status = Status::Estimate;
    basis
        .doubts()
        .into_iter()
        .for_each(|why| series.explain(why));
    basis.notes().into_iter().for_each(|note| series.note(note));
    let complete = complete(inputs.results, steps, &basis.fields(), &mut series)?;
    let places = loader.vectors(&inputs.mesh.points)?;
    let mut fits = None;
    let (mut damaged, mut means) = (Vec::new(), 0);
    let mut series = over_some(
        inputs.results,
        steps,
        series,
        job.is_stopped,
        job.tell,
        |step| {
            if !complete.contains(&step.step) {
                return Ok(Some(Vec::new()));
            }
            let errors =
                at_step(&basis, &loader, &places, &mut fits, step.step).map_err(Problem::Step)?;
            if errors.damaged > 0 {
                damaged.push(step.step);
            }
            means = means.max(errors.means);
            let (count, _) = holders(&errors);
            let share = 100. * count as f64 / errors.count() as f64;
            let row = [
                errors.relative(),
                errors.sum().sqrt(),
                errors.stress.sqrt(),
                share,
            ];
            Ok(Some(row.to_vec()))
        },
    )?;
    if !damaged.is_empty() {
        series.doubt(format!(
            "Elements without a usable shape or stress are missing in {}.",
            listed(&damaged)
        ));
    }
    if means > 0 {
        series.doubt(format!(
            "At up to {means} nodes the recovered stress is only the mean of the points around them, so \
             the error there is a guess."
        ));
    }
    Ok(series.finish())
}

const HOLD: &str = "elements that hold half of the squared error, of all";

fn names(norm: Norm) -> [&'static str; 2] {
    match norm {
        Norm::Energy => ["energy norm of the error", "energy norm of the stress"],
        Norm::Plain => [
            "plain norm of the difference of the stresses (no energy)",
            "plain norm of the stress (no energy)",
        ],
    }
}

/// How many elements hold most of the error, the worst first, and their part of the volume.
fn holders(errors: &Errors) -> (usize, f64) {
    let mut all: Vec<(f64, f32)> = errors
        .squares
        .iter()
        .copied()
        .zip(errors.volumes.iter().copied())
        .collect();
    all.retain(|(square, _)| square.is_finite());
    all.par_sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let whole: f64 = all.iter().map(|(_, volume)| f64::from(*volume)).sum();
    let wanted = MOST_OF_IT * errors.sum();
    let (mut sum, mut volume, mut count) = (0., 0., 0);
    for (square, own) in all {
        if sum >= wanted {
            break;
        }
        sum += square;
        volume += f64::from(own);
        count += 1;
    }
    (count, volume / whole)
}

/// The error in each element of a step, for the picture.
pub(crate) struct Kept {
    /// The step and the question, as the window has sent it.
    key: (u64, String),
    errors: Vec<f32>,
    finer: Vec<f32>,
    found: Found,
}

pub(crate) type Last = Option<Arc<Kept>>;

#[derive(Debug, Clone, Deserialize)]
pub struct Asked {
    #[serde(flatten)]
    pub question: Question,
    /// The relative error that is wanted, in percent.
    pub aim: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub step: u64,
    pub time: Option<f64>,
    /// The steps that have all that is needed.
    pub steps: Vec<u64>,
    /// Percent.
    pub relative: Option<f64>,
    pub aim: f64,
    /// Of the norms.
    pub unit: Option<String>,
    /// What the norm of the error is, in words.
    pub name: String,
    pub error: f64,
    pub stress: f64,
    pub elements: usize,
    /// So many elements hold half of the squared error, in this part of the volume.
    pub holders: usize,
    pub holders_volume: f64,
    /// Elements with more than their part of the wanted error.
    pub too_large: usize,
    /// The places with the largest errors.
    pub largest: Series,
    pub doubts: Vec<String>,
    pub notes: Vec<String>,
}

fn norm_of(question: &Question) -> Result<Norm, String> {
    match question.analysis {
        Analysis::MeshError { norm } => Ok(norm),
        _ => Err("This is not a question about the error of the mesh.".into()),
    }
}

/// The error of the elements in one step. `text` is the question, which tells whether it is known.
fn kept(run: &Opened, asked: &Asked, text: &str, step: u64) -> Result<Arc<Kept>, String> {
    let mut last = run
        .mesh_error
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let key = (step, text.to_string());
    if let Some(known) = last.as_ref().filter(|known| known.key == key) {
        return Ok(known.clone());
    }
    *last = None;
    let aim = asked.aim.unwrap_or(AIM);
    if !(aim > 0. && aim < 100.) {
        return Err("The wanted error must be above 0 and below 100 %.".into());
    }
    let norm = norm_of(&asked.question)?;
    let inputs = Inputs::new(run, &asked.question.given)?;
    let loader = Loader::new(inputs.results, inputs.mesh, &|| false);
    let regions = loader.regions(None)?;
    let basis = Basis::new(&inputs, &regions, norm)?;
    let places = loader.vectors(&inputs.mesh.points)?;
    let errors = at_step(&basis, &loader, &places, &mut None, step)?;

    let allowed = errors.allowed(aim);
    let mut finer = Vec::with_capacity(errors.squares.len());
    for cells in &inputs.mesh.cells {
        let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
        // The error falls with this power of the size of the elements.
        let order = if element.is_curved() { 2. } else { 1. };
        let own = errors.squares[finer.len()..][..cells.nodes.shape[0]].iter();
        finer.extend(own.map(|square| (square / allowed).powf(0.5 / order) as f32));
    }
    let largest = list(&inputs, &errors, &finer)?;
    let (holders, holders_volume) = holders(&errors);
    let time = run.results.steps.iter().find(|one| one.step == step);
    let fields = basis.fields();
    let has_all = |step: &&Step| fields.iter().all(|name| step.fields.contains_key(*name));
    let steps = run.results.steps.iter().filter(has_all);
    let mut doubts: Vec<String> = basis.doubts();
    doubts.extend(gaps(&errors));
    let mut notes = basis.notes();
    notes.push(format!(
        "\"Finer\" says by what an element should be divided along each side, so that the whole has an \
         error of {aim} % and each element an equal part of it. It takes the error to fall with the size \
         of the elements as in a smooth stress. Near a singular point it falls more slowly."
    ));
    if errors.eroded > 0 {
        notes.push(format!("{} eroded elements take no part.", errors.eroded));
    }
    let found = Found {
        step,
        time: time.and_then(|step| step.time),
        steps: steps.map(|step| step.step).collect(),
        relative: Some(errors.relative()).filter(|x| x.is_finite()),
        aim,
        unit: basis.unit.clone(),
        name: names(norm)[0].into(),
        error: errors.sum().sqrt(),
        stress: errors.stress.sqrt(),
        elements: errors.count(),
        holders,
        holders_volume,
        too_large: finer.iter().filter(|x| **x > 1.).count(),
        largest,
        doubts,
        notes,
    };
    let kept = Arc::new(Kept {
        key,
        errors: errors.squares.iter().map(|x| x.sqrt() as f32).collect(),
        finer,
        found,
    });
    *last = Some(kept.clone());
    Ok(kept)
}

/// Where the largest errors are, each some way from those before it.
fn list(inputs: &Inputs, errors: &Errors, finer: &[f32]) -> Result<Series, String> {
    let elements = Elements::read(inputs.results, inputs.mesh)?;
    let unit = inputs.length_unit().map(str::to_string);
    let mut columns = vec![Column::place("element")];
    columns.extend(["x", "y", "z"].map(|axis| Column::new(axis, unit.clone())));
    columns.push(Column::new("part of the squared error", Some("%".into())));
    columns.push(Column::new("finer by", Some(String::new())));
    let mut series = Series::new("largest errors of the mesh", columns);
    let all = errors.squares.iter().copied().enumerate();
    let all = all.filter(|(_, square)| square.is_finite());
    let all = largest_of(all.map(|(number, square)| (square, number)).collect());
    let sum = errors.sum();
    for (number, [x, y, z]) in spread(all, elements.size(), |number| elements.middle(number)) {
        let (square, finer) = (errors.squares[number], f64::from(finer[number]));
        let row = series.row(
            0,
            None,
            &[number as f64, x, y, z, 100. * square / sum, finer],
        );
        series.rows.push(Row { step: None, ..row });
    }
    Ok(series)
}

pub(crate) fn step(run: &Opened, asked: &Asked, text: &str, step: u64) -> Result<Found, String> {
    Ok(kept(run, asked, text, step)?.found.clone())
}

/// Packed as the difference of two runs.
pub(crate) fn numbers(
    run: &Opened,
    asked: &Asked,
    text: &str,
    shown: Shown,
    wanted: &Wanted,
) -> Result<Vec<u8>, String> {
    let kept = kept(run, asked, text, wanted.step)?;
    let all = match shown {
        Shown::Error => &kept.errors,
        Shown::Finer => &kept.finer,
    };
    let (surface, _) = run.faces(wanted.cut, wanted.without_eroded.then_some(wanted.step))?;
    let numbers = surface.corners.iter().zip(&surface.owner);
    let numbers = numbers.flat_map(|(corners, owner)| own(corners).map(|_| all[*owner as usize]));
    Ok(packed(all, |element| element, numbers))
}

/// Error and factor of an element.
pub(crate) fn at(
    run: &Opened,
    asked: &Asked,
    text: &str,
    step: u64,
    element: usize,
) -> Result<[Option<f32>; 2], String> {
    let kept = kept(run, asked, text, step)?;
    let of = |all: &[f32]| all.get(element).copied().filter(|x| x.is_finite());
    if element >= kept.errors.len() {
        return Err("There is no such element.".into());
    }
    Ok([of(&kept.errors), of(&kept.finer)])
}

/// Bytes that the work reads, about.
pub fn size(inputs: &Inputs, norm: Norm, steps: &[&Step]) -> Result<u64, String> {
    let loader = Loader::new(inputs.results, inputs.mesh, &|| false);
    let basis = Basis::new(inputs, &loader.regions(None)?, norm)?;
    let cells = inputs
        .mesh
        .cells
        .iter()
        .map(|cells| length_of(&cells.nodes));
    let once = length_of(&inputs.mesh.points) + 2 * cells.sum::<u64>();
    let of_step = |step: &&Step| {
        let fields = basis
            .fields()
            .into_iter()
            .filter_map(|name| step.fields.get(name));
        // The stress is read twice.
        2 * fields.map(|field| length_of(&field.values)).sum::<u64>() + once
    };
    Ok(steps.iter().map(of_step).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_of_a_tetrahedron_are_exact_for_five_factors() {
        // The integral of x^a y^b z^c is a! b! c! / (a + b + c + 3)!.
        let factorial = |n: i32| (1..=n).map(f64::from).product::<f64>();
        for a in 0..=5 {
            for b in 0..=5 - a {
                for c in 0..=5 - a - b {
                    let points = tetrahedron_points();
                    let term =
                        |p: &Point| p.weight * p.at[0].powi(a) * p.at[1].powi(b) * p.at[2].powi(c);
                    let sum: f64 = points.iter().map(term).sum();
                    let truth =
                        factorial(a) * factorial(b) * factorial(c) / factorial(a + b + c + 3);
                    assert!((sum - truth).abs() < 1e-14, "{a} {b} {c}: {sum} {truth}");
                }
            }
        }
    }

    #[test]
    fn the_stress_is_continued_from_its_points_in_any_order() {
        let field = |[x, y, z]: Vector| 1. + 2. * x - 3. * y + 0.5 * z;
        for (kind, count, name) in [
            (24, 4, None),
            (12, 8, None),
            (25, 8, Some("hex20-gauss-2x2x2-z-first")),
            (25, 8, Some("hex20-gauss-2x2x2-x-first")),
            (25, 27, None),
        ] {
            let rule = Rule::of(kind, count, name).unwrap();
            let own: Vec<f64> = rule.points.iter().map(|point| field(point.at)).collect();
            let element = Element::of(kind).unwrap();
            let mut volume = 0.;
            for place in places(element, &rule) {
                let share = place.inner.shape.iter().zip(element.nodes);
                let at = share.fold([0.; 3], |sum, (share, node)| plus_times(sum, *share, *node));
                let found: f64 = place.parts.iter().zip(&own).map(|(a, b)| a * b).sum();
                assert!((found - field(at)).abs() < 1e-12, "{kind} {count}");
                volume += place.inner.place(element.nodes, &mut Vec::new()).unwrap();
            }
            assert!((volume - element.volume).abs() < 1e-12);
        }
    }
}
