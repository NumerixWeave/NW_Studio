//! Energies of a run at its saved steps, and the work between them.
//!
//! Kinetic and stored energy follow from the values of one step. Work depends on the way between the
//! steps, of which nothing is known: between two steps it is the mean of the forces at both times the
//! change of the displacement. How much that can miss is shown by a second sum that leaves out every
//! second step.
//!
//! The work from step `i` to step `m` is half of `f_i (u_m - u_i) + f_m (u_m - u_i)`, and each product
//! has the stress of one step only. So each step is read once, and gives its products with the changes
//! to the steps near it. An element that is eroded in one of two steps gives no work between them: its
//! nodes may be far apart then, and the force along that way is not known.

use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use super::body::{cofactors_of, dot, minus, plus, times, Body, Inner, Vector, SMALL_STRAIN};
use super::fits::{self, short, Constants, Law};
use super::forces::{masses, Masses, Pick, Work, F_BAR, HOURGLASS, NO_UNIT_OF_TABLE};
use super::inputs::{Inputs, Known, Measure, Stress};
use super::job::{complete, listed, over_some, Job, Problem};
use super::load::{Loader, Rows, CHANGED};
use super::mass::for_each_mass;
use super::nodal::{in_shares, judge, of_elements, Check, ElementForces, Faults, Nodal};
use super::orders::Orders;
use super::question::Chosen;
use super::selection::{self, Selected};
use super::series::{Column, Notes, Series, Status};
use super::solver_tables::{self, Pair, Table, ENERGIES};
use super::units::{self, Kind, Units, MIXED};
use super::values::alive;
use crate::view::facts::{Analysis, Law as Named, DISPLACEMENT, INTERNAL_FORCE, VELOCITY};
use crate::view::facts::{PLASTIC_WORK_DENSITY, WORK_DENSITY};
use crate::view::index::{Field, Step};

#[derive(Debug, Clone, Copy)]
pub struct Start {
    pub by_region: bool,
    pub starts_unloaded: bool,
}

/// What each energy needs of a run.
pub struct Needs {
    pub kinetic: Vec<Result<(), String>>,
    pub elastic: Vec<Result<(), String>>,
    pub internal: Vec<Result<(), String>>,
    pub plastic: Vec<Result<(), String>>,
    pub external: Vec<Result<(), String>>,
    /// Work that the solver has written at the integration points; empty without it.
    pub given: Vec<Result<(), String>>,
}

fn done<T>(found: Result<T, String>) -> Result<(), String> {
    found.map(|_| ())
}

impl Needs {
    /// `is_whole` when all elements count, and not each region alone.
    pub fn of(inputs: &Inputs, regions: &BTreeSet<i64>, is_whole: bool) -> Self {
        let mass = || done(masses(inputs, regions, is_whole));
        let still = "The run is static, so it has no kinetic energy.";
        let stress = || match inputs.true_stress() {
            Ok(stress) => vec![done(inputs.displacement_for(&stress))],
            Err(reason) => vec![Err(reason)],
        };
        let with = |mut all: Vec<_>, more: Vec<_>| {
            all.extend(more);
            all
        };
        let internal = || {
            let displacement = done(inputs.field(DISPLACEMENT));
            vec![done(inputs.stress_for_forces()), displacement]
        };
        Self {
            kinetic: match inputs.analysis() {
                Ok(Analysis::Static) => vec![Err(still.into())],
                _ => vec![done(inputs.field(VELOCITY)), mass()],
            },
            elastic: with(stress(), vec![done(inputs.elastic(regions))]),
            internal: internal(),
            plastic: with(stress(), vec![done(inputs.plastic_strain(regions))]),
            external: match inputs.acceleration() {
                Ok(None) => internal(),
                Ok(Some(_)) => with(internal(), vec![mass()]),
                Err(reason) => with(internal(), vec![Err(reason)]),
            },
            given: (DENSITIES.iter())
                .filter_map(|(quantity, _)| Some(done(density(inputs, quantity)?)))
                .collect(),
        }
    }
}

/// Work at the integration points that a solver can write, and the name of its sum.
const DENSITIES: [(&str, &str); 2] = [
    (
        WORK_DENSITY,
        "internal work, from the solver's work density",
    ),
    (
        PLASTIC_WORK_DENSITY,
        "plastic work, from the solver's work density",
    ),
];

/// Such a field, when somebody names one and the places of its points are known.
fn density<'a>(inputs: &Inputs<'a>, quantity: &'static str) -> Option<Result<Known<'a>, String>> {
    let known = match inputs.density_of_work(quantity) {
        Ok(known) => known?,
        Err(reason) => return Some(Err(reason)),
    };
    if known.field.frame.as_deref() == Some("deformed") {
        return Some(Err(format!(
            "The field {:?} is for each volume of the deformed body, and Studio needs it for that before \
             any displacement.",
            known.name
        )));
    }
    let points = known.field.values.shape[1];
    let mut rules = inputs
        .mesh
        .cells
        .iter()
        .map(|cells| inputs.rule(cells, points));
    let problem = rules.find_map(Result::err);
    Some(problem.map_or(Ok(known), Err))
}

/// Products of the values of one step with the changes to the steps near it, see [`NEAR`].
type Changes = [f64; 4];

/// The steps near one: the last, the next, and those two steps away.
const NEAR: [i64; 4] = [-1, 1, -2, 2];

/// Sums over some elements in one step.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    kinetic: f64,
    elastic: f64,
    internal: Changes,
    plastic: Changes,
    /// Of [`DENSITIES`], since the start of the run.
    given: [f64; 2],
}

impl Tally {
    fn add(&mut self, other: &Self) {
        self.kinetic += other.kinetic;
        self.elastic += other.elastic;
        self.given = [0, 1].map(|i| self.given[i] + other.given[i]);
        for i in 0..NEAR.len() {
            self.internal[i] += other.internal[i];
            self.plastic[i] += other.plastic[i];
        }
    }
}

/// The sums of a step: by region, and the products of the forces on the chosen nodes.
#[derive(Debug, Clone, Default)]
struct Sums {
    regions: BTreeMap<i64, Tally>,
    external: Changes,
    /// The step has no numbers for this one of [`DENSITIES`].
    lacks: [bool; 2],
    /// The largest elastic strain, where the energy depends on the law of a large deformation: of materials
    /// named as elastic, and of others.
    strain: [f64; 2],
    faults: Faults,
    eroded: usize,
    check: Check,
}

/// Sums of the squares of a stress, and its trace.
fn squares([xx, xy, xz, yy, yz, zz]: [f64; 6]) -> (f64, f64) {
    let square = xx * xx + yy * yy + zz * zz + 2. * (xy * xy + xz * xz + yz * yz);
    (square, xx + yy + zz)
}

/// The second Piola-Kirchhoff stress that belongs to a Cauchy stress, with the volume before the
/// displacement. `slopes` are those of the undeformed element, whose nodes have come to `moved`.
fn undeformed(
    [xx, xy, xz, yy, yz, zz]: [f64; 6],
    volume: f64,
    slopes: &[Vector],
    moved: impl Iterator<Item = Vector>,
) -> ([f64; 6], f64) {
    let mut f = [[0.; 3]; 3];
    for (place, slope) in moved.zip(slopes) {
        for (row, x) in f.iter_mut().zip(place) {
            *row = plus(*row, times(x, *slope));
        }
    }
    let (turned, growth) = cofactors_of(&f);
    let stress = [[xx, xy, xz], [xy, yy, yz], [xz, yz, zz]];
    // S = J F^-1 sigma F^-T, and the rows of the inverse are the columns of `turned` over J.
    let back = [0, 1, 2].map(|i| turned.map(|row| row[i]));
    let of = |i: usize, j: usize| dot(back[i], stress.map(|row| dot(row, back[j]))) / growth;
    let second = [of(0, 0), of(0, 1), of(0, 2), of(1, 1), of(1, 2), of(2, 2)];
    (second, volume / growth.abs())
}

impl Sums {
    fn whole(&self) -> Tally {
        let mut all = Tally::default();
        self.regions.values().for_each(|own| all.add(own));
        self.without_lacking(all)
    }

    fn of_region(&self, region: i64) -> Tally {
        let own = self.regions.get(&region).copied();
        self.without_lacking(own.unwrap_or_default())
    }

    /// Zero would look like a result.
    fn without_lacking(&self, mut all: Tally) -> Tally {
        for (given, lacks) in all.given.iter_mut().zip(self.lacks) {
            *given = if lacks { f64::NAN } else { *given };
        }
        all
    }

    fn is_number(&self) -> bool {
        let Tally {
            kinetic,
            elastic,
            internal,
            plastic,
            // They have a column of their own, which can lack a number alone.
            given: _,
        } = self.whole();
        let changes = internal.iter().chain(&plastic).chain(&self.external);
        let mut all = changes.chain([&kinetic, &elastic]);
        all.all(|x| x.is_finite())
    }
}

/// The units of the inputs of each energy, and what gives its sums the SI. Only what an energy is made
/// of can leave it without a unit.
#[derive(Default)]
struct Scale {
    units: Units,
    factor: f64,
}

/// What an energy is made of, where the run allows it.
pub struct Parts<'a> {
    velocity: Option<Known<'a>>,
    masses: Option<Masses<'a>>,
    /// Twice the shear modulus, and Poisson's ratio by one plus itself, for each region.
    elastic: Option<BTreeMap<i64, (f64, f64)>>,
    /// Young's modulus in the unit of the stress and how much its own unit is of that one, with the
    /// name of its own unit, and Poisson's ratio.
    constants: BTreeMap<i64, (f64, f64, Option<&'a str>, f64)>,
    stress: Option<Stress<'a>>,
    /// With the factor that gives it the unit of the mesh.
    displacement: Option<(Known<'a>, f64)>,
    plastic: Option<Known<'a>>,
    has_internal: bool,
    /// Those of [`DENSITIES`] that the run has.
    given: [Option<Known<'a>>; 2],
    /// Forces that the run has written, and mass times acceleration. The factors give them the unit of
    /// the stress times that of the area.
    solver_force: Option<(Known<'a>, f64)>,
    acceleration: Option<(Known<'a>, f64)>,
    /// `None` without external work.
    is_picked: Option<Arc<Selected>>,
    /// Why there is none, when the units are to blame.
    pub no_external: Option<String>,
    of_kinetic: Scale,
    of_elastic: Scale,
    of_internal: Scale,
    of_plastic: Scale,
    of_external: Scale,
    of_given: [Scale; 2],
}

impl Scale {
    /// The work that belongs to some products, see [`work`].
    fn work(&self, products: impl Iterator<Item = Changes>) -> (Vec<f64>, Vec<Option<f64>>) {
        let all = products.map(|own| own.map(|x| self.factor * x));
        work(&all.collect::<Vec<_>>())
    }
}

/// What is kept of a state while the states near it are computed.
struct Near {
    displacement: Vec<Vector>,
    alive: Option<Vec<bool>>,
}

struct Energies<'a> {
    inputs: &'a Inputs<'a>,
    loader: Loader<'a>,
    /// Their numbers, and the same as marks.
    elements: Option<&'a [u32]>,
    is_part: Option<Arc<Selected>>,
    /// Looks at the forces of all elements, where that is possible.
    check: Option<Work<'a>>,
    orders: Orders,
    /// A step in which the nodes balance with another order of the integration points only.
    better: Option<(u64, &'static str)>,
    places: Vec<Vector>,
    parts: Parts<'a>,
    /// The steps with all fields, and before them `None` for the body without load.
    states: Vec<Option<u64>>,
    /// The states near the one that is computed.
    near: BTreeMap<usize, Near>,
    /// The status of all work that is made of the forces.
    of_work: Status,
    /// Whether the stress of a region follows from its strain with the constants, where that is known.
    laws: BTreeMap<i64, Law>,
    /// Only for a stress on the deformed body. Otherwise the work of an elastic body is exact.
    watched: Option<fits::Watched>,
    /// What they show in each state so far.
    bent: Vec<fits::Bent>,
}

/// The status of the stored energy and of what is not recoverable, and since which step and why the
/// first is too large for the work.
type Judged = ([Status; 2], Option<(u64, &'static str)>);

impl Energies<'_> {
    /// The state that is `NEAR[which]` away. Only every second state looks two states away.
    fn state_near(&self, state: usize, which: usize) -> Option<usize> {
        let way = NEAR[which];
        let other = usize::try_from(state as i64 + way).ok()?;
        (other < self.states.len() && (way.abs() == 1 || state.is_multiple_of(2))).then_some(other)
    }

    fn load_near(&mut self, state: usize) -> Result<(), String> {
        self.near.retain(|other, _| other + 2 >= state);
        let near = (0..NEAR.len()).filter_map(|which| self.state_near(state, which));
        for wanted in near.chain([state]).collect::<Vec<_>>() {
            if self.near.contains_key(&wanted) {
                continue;
            }
            let (step, displacement) = (self.states[wanted], &self.parts.displacement);
            let displacement = match (step, displacement) {
                (Some(step), Some((known, factor))) => {
                    let field = self.inputs.results.field(step, known.name)?;
                    let all = self.loader.vectors(&field.values)?;
                    all.into_iter().map(|by| times(*factor, by)).collect()
                }
                (None, Some(_)) => vec![[0.; 3]; self.places.len()],
                (_, None) => Vec::new(),
            };
            let alive = match step {
                Some(step) => alive(self.inputs.results, step, selection::Kind::Elements)?,
                None => None,
            };
            let near = Near {
                displacement,
                alive,
            };
            self.near.insert(wanted, near);
        }
        Ok(())
    }

    fn is_part(&self, element: u32) -> bool {
        (self.is_part.as_ref()).is_none_or(|all| all.marks[element as usize])
    }

    fn is_alive(&self, state: usize, element: u32) -> bool {
        (self.near[&state].alive.as_ref()).is_none_or(|all| all[element as usize])
    }

    /// The energy of such a material is that of TiFEM's elastic law, after St. Venant and Kirchhoff.
    fn is_named_elastic(&self, region: i64) -> bool {
        self.inputs.law(region) == Some(&Named::Elastic)
    }

    /// Where the largest elastic strain is so large that the stored energy depends on the law.
    fn limits(&self, sums: &[Sums], is_compared: bool) -> Vec<String> {
        let texts = [
            "The stored energy of a material named as elastic is that of a law after St. Venant and Kirchhoff. \
             Its strain, that of Green and Lagrange,",
            "The stored energy of a material that is not only elastic holds for small elastic strain. This strain",
        ];
        let of = |place: usize| {
            let own = self.states.iter().zip(sums);
            let own = own.filter_map(|(step, own)| Some(((*step)?, own.strain[place])));
            let (step, most) = own.max_by(|a, b| a.1.total_cmp(&b.1))?;
            (most > SMALL_STRAIN && !(is_compared && place == 0)).then(|| {
                format!(
                    "{} is up to {:.2} %, in step {step}. With another law the energy can be wrong by about \
                     three times this.",
                    texts[place],
                    100. * most
                )
            })
        };
        (0..2).filter_map(of).collect()
    }

    /// Whether an element, which is there in this state, is also there in those near it.
    fn lives(&self, state: usize, element: u32) -> [bool; 4] {
        [0, 1, 2, 3].map(|which| {
            (self.state_near(state, which)).is_some_and(|other| self.is_alive(other, element))
        })
    }

    /// The change of the displacement of a node to the states near this one that are asked for.
    fn changes(&self, state: usize, node: usize, asked: [bool; 4]) -> [Option<Vector>; 4] {
        [0, 1, 2, 3].map(|which| {
            let other = self.state_near(state, which).filter(|_| asked[which])?;
            Some(minus(
                self.near[&other].displacement[node],
                self.near[&state].displacement[node],
            ))
        })
    }

    fn at_state(&mut self, state: usize) -> Result<Sums, String> {
        let mut sums = Sums::default();
        // Before the first step there is no force. Of the velocity nothing is known.
        let Some(step) = self.states[state] else {
            self.bent.push(fits::Bent::new());
            return Ok(sums);
        };
        self.load_near(state)?;
        let near = &self.near[&state];
        let bent = self
            .watched
            .as_ref()
            .map(|watched| watched.bent(&self.places, &near.displacement, near.alive.as_deref()));
        self.bent.push(bent.unwrap_or_default());
        if let Some(alive) = &self.near[&state].alive {
            let gone = (0..)
                .zip(alive)
                .filter(|(number, is)| !**is && self.is_part(*number));
            sums.eroded = gone.count();
        }
        for place in 0..DENSITIES.len() {
            if let Some(known) = &self.parts.given[place] {
                self.add_density(step, known, place, &mut sums)?;
            }
        }
        if self.parts.stress.is_some() {
            let (shape, nodal) = self.add_stress(state, step, &mut sums)?;
            if let (Some(check), Some(mut nodal)) = (&self.check, nodal) {
                sums.check = check.check_elements(step, &shape, &mut nodal)?;
                let apart = |_: &_, other: &Nodal| nodal.apart(other);
                let better = self.orders.look(check, step, sums.check, apart)?;
                self.better = self.better.or(better.map(|name| (step, name)));
            }
        }
        self.add_masses(state, step, &mut sums)?;
        if let (Some((known, factor)), Some(is_picked)) =
            (&self.parts.solver_force, &self.parts.is_picked)
        {
            let forces = self.inputs.results.field(step, known.name)?;
            let forces = self.loader.vectors(&forces.values)?;
            for node in (0..forces.len()).filter(|node| is_picked.marks[*node]) {
                let changes = self.changes(state, node, [true; 4]);
                sums.add_external(times(*factor, forces[node]), &changes);
            }
        }
        Ok(sums)
    }

    /// The integral of a work density over the body before any displacement.
    fn add_density(
        &self,
        step: u64,
        known: &Known,
        place: usize,
        sums: &mut Sums,
    ) -> Result<(), String> {
        let results = self.inputs.results;
        let field = results.field(step, known.name);
        let Some(field) = field
            .ok()
            .filter(|field| results.check(&field.values).is_ok())
        else {
            sums.lacks[place] = true;
            return Ok(());
        };
        let mut body = Body {
            places: self.places.clone(),
            groups: Vec::new(),
        };
        let points = field.values.shape[1];
        let rule_of = |cells: &_| self.inputs.rule(cells, points);
        let take = |body: &Body, rows: &Rows| {
            let group = &body.groups[0];
            let count = group.element.nodes.len();
            let inner = group.rule.points.iter();
            let inner: Vec<Inner> = inner.map(|p| Inner::new(group.element, p)).collect();
            let shares = in_shares(group, |share| {
                let (mut slopes, mut own) = (Vec::new(), BTreeMap::new());
                for element in share {
                    let nodes = &group.nodes[element * count..][..count];
                    let places: Vec<_> = nodes.iter().map(|n| body.places[*n as usize]).collect();
                    let values = &rows.fields[0][element * points..][..points];
                    let work = inner.iter().zip(values).map(|(inner, value)| {
                        inner.place(&places, &mut slopes).map_or(0., f64::abs) * value
                    });
                    *own.entry(rows.regions[element]).or_insert(0.) += work.sum::<f64>();
                }
                own
            });
            for (region, work) in shares.into_iter().flatten() {
                sums.regions.entry(region).or_default().given[place] += work;
            }
            Ok(())
        };
        (self.loader).for_each_block(
            &mut body,
            self.elements,
            Some(step),
            &[field],
            &rule_of,
            take,
        )?;
        Ok(())
    }

    /// The answer is the body to which the stress belongs, and the forces at its nodes for the check.
    fn add_stress(
        &self,
        state: usize,
        step: u64,
        sums: &mut Sums,
    ) -> Result<(Vec<Vector>, Option<Nodal>), String> {
        let parts = &self.parts;
        let stress = parts.stress.as_ref().ok_or("There is no stress.")?;
        let results = self.inputs.results;
        let mut places = self.places.clone();
        if stress.measure == Measure::Cauchy {
            (places.par_iter_mut().zip(&self.near[&state].displacement))
                .for_each(|(place, by)| *place = plus(*place, *by));
        }
        let mut body = Body {
            places,
            groups: Vec::new(),
        };
        let mut fields: Vec<&Field> = vec![results.field(step, stress.known.name)?];
        // Of the plastic strain in this state and near it: its place in `fields`. `None` where it is zero.
        let mut strains = [None; 5];
        if let Some(known) = &parts.plastic {
            let near = [0, 1, 2, 3].map(|which| self.state_near(state, which));
            for (place, state) in near.into_iter().chain([Some(state)]).enumerate() {
                if let Some(step) = state.and_then(|state| self.states[state]) {
                    strains[place] = Some(fields.len());
                    fields.push(results.field(step, known.name)?);
                }
            }
        }
        let rule_of = |cells: &_| self.inputs.rule(cells, stress.points);
        let mut nodal = self.check.as_ref().map(|_| Nodal::new(self.places.len()));
        let take = |body: &Body, rows: &Rows| {
            let group = &body.groups[0];
            if let Some(constants) = &parts.elastic {
                let mut own = group.numbers.iter().zip(&rows.regions);
                if own.any(|(number, region)| {
                    self.is_part(*number) && !constants.contains_key(region)
                }) {
                    return Err(CHANGED.into());
                }
            }
            let shares = in_shares(group, |share| {
                self.of_share(state, body, rows, share, stress, &strains)
            });
            let mut nodes = group.nodes.iter();
            for (share, of_all) in &shares {
                for (region, own) in &share.regions {
                    sums.regions.entry(*region).or_default().add(own);
                }
                for (all, own) in sums.external.iter_mut().zip(share.external) {
                    *all += own;
                }
                sums.faults.add(share.faults);
                for (most, own) in sums.strain.iter_mut().zip(share.strain) {
                    *most = most.max(own);
                }
                if let Some(nodal) = &mut nodal {
                    let given = of_all.forces.iter().zip(&of_all.areas);
                    for ((force, area), node) in given.zip(&mut nodes) {
                        nodal.add(*node as usize, *force, *area);
                    }
                }
            }
            Ok(())
        };
        // Nodes are in balance only with the forces of all elements.
        let elements = self.elements.filter(|_| self.check.is_none());
        (self.loader).for_each_block(&mut body, elements, Some(step), &fields, &rule_of, take)?;
        Ok((body.places, nodal))
    }

    fn of_share(
        &self,
        state: usize,
        body: &Body,
        rows: &Rows,
        share: Range<usize>,
        stress: &Stress,
        strains: &[Option<usize>; 5],
    ) -> (Sums, ElementForces) {
        let (group, parts, values) = (&body.groups[0], &self.parts, &rows.fields[0]);
        let of_all = of_elements(
            body,
            &self.places,
            group,
            share.clone(),
            values,
            &stress.places,
        );
        let mut sums = Sums {
            faults: of_all.faults,
            ..Default::default()
        };
        let (count, points) = (group.element.nodes.len(), group.rule.points.len());
        let width = values.len() / (group.numbers.len() * points);
        let is_moved = stress.measure == Measure::Cauchy;
        let inner = group.rule.points.iter();
        let inner: Vec<Inner> = inner.map(|p| Inner::new(group.element, p)).collect();
        let mut slopes = Vec::new();
        let forces = of_all.forces.chunks_exact(count);
        let of_element = forces.zip(of_all.volumes.chunks_exact(points));
        for (element, (forces, volumes)) in share.zip(of_element) {
            if !self.is_part(group.numbers[element]) {
                continue;
            }
            let lives = self.lives(state, group.numbers[element]);
            let region = rows.regions[element];
            let nodes = &group.nodes[element * count..][..count];
            let is_exact = is_moved && self.is_named_elastic(region);
            let before: Vec<Vector> = match is_exact && parts.elastic.is_some() {
                true => nodes.iter().map(|n| self.places[*n as usize]).collect(),
                false => Vec::new(),
            };
            let mut own = Tally::default();
            for (number, volume) in volumes.iter().enumerate() {
                let point = element * points + number;
                let row = &values[point * width..][..width];
                let [xx, xy, xz, _, yy, yz, _, _, zz] = stress.places.map(|place| row[place]);
                let here = [xx, xy, xz, yy, yz, zz];
                let (square, trace) = squares(here);
                if let Some(constants) = &parts.elastic {
                    let (twice_shear, share) = constants[&region];
                    let is_there =
                        !before.is_empty() && inner[number].place(&before, &mut slopes).is_some();
                    let (volume, square, trace) = match is_there {
                        true => {
                            let moved = nodes.iter().map(|n| body.places[*n as usize]);
                            let (second, volume) = undeformed(here, *volume, &slopes, moved);
                            let (square, trace) = squares(second);
                            (volume, square, trace)
                        }
                        false => (*volume, square, trace),
                    };
                    let both = square - share * trace * trace;
                    own.elastic += volume * both / (2. * twice_shear);
                    if is_moved {
                        // Of the strain that belongs to this stress.
                        let size = both - share * trace * trace * (1. - 3. * share);
                        let most = &mut sums.strain[usize::from(!is_exact)];
                        *most = most.max(size.max(0.).sqrt() / twice_shear);
                    }
                }
                if parts.plastic.is_some() {
                    let mises = (1.5 * (square - trace * trace / 3.)).max(0.).sqrt();
                    let strain =
                        |which: usize| strains[which].map_or(0., |field| rows.fields[field][point]);
                    for (which, sum) in own.plastic.iter_mut().enumerate() {
                        if lives[which] {
                            *sum += volume * mises * (strain(which) - strain(4));
                        }
                    }
                }
            }
            if parts.has_internal {
                for (force, node) in forces.iter().zip(&group.nodes[element * count..]) {
                    let node = *node as usize;
                    let changes = self.changes(state, node, lives);
                    for (sum, change) in own.internal.iter_mut().zip(changes) {
                        *sum += change.map_or(0., |change| dot(*force, change));
                    }
                    let is_picked = parts.is_picked.as_ref().is_some_and(|all| all.marks[node]);
                    if is_picked && parts.solver_force.is_none() {
                        sums.add_external(*force, &changes);
                    }
                }
            }
            sums.regions.entry(region).or_default().add(&own);
        }
        (sums, of_all)
    }

    /// Kinetic energy, and the work of the forces that accelerate the chosen nodes.
    fn add_masses(&self, state: usize, step: u64, sums: &mut Sums) -> Result<(), String> {
        let parts = &self.parts;
        let Some(masses) = &parts.masses else {
            return Ok(());
        };
        let read = |known: &Known| {
            let field = self.inputs.results.field(step, known.name)?;
            self.loader.vectors(&field.values)
        };
        let velocity = match &parts.velocity {
            Some(known) => Some(read(known)?),
            None => None,
        };
        let acceleration = match (&parts.acceleration, &parts.is_picked) {
            (Some((known, factor)), Some(is_picked)) => Some((read(known)?, *factor, is_picked)),
            _ => None,
        };
        let mut add = |element: Option<u32>, region: i64, node: usize, mass: f64| {
            if let Some(velocity) = &velocity {
                let energy = 0.5 * mass * dot(velocity[node], velocity[node]);
                sums.regions.entry(region).or_default().kinetic += energy;
            }
            if let Some((acceleration, factor, is_picked)) = &acceleration {
                if is_picked.marks[node] {
                    let force = times(factor * mass, acceleration[node]);
                    let lives = element.map_or([true; 4], |element| self.lives(state, element));
                    sums.add_external(force, &self.changes(state, node, lives));
                }
            }
        };
        match masses {
            Masses::Nodal(known) => {
                let field = self.inputs.results.field(step, known.name)?;
                let all = self.loader.numbers(&field.values)?;
                (all.iter().enumerate()).for_each(|(node, mass)| add(None, 0, node, *mass));
                Ok(())
            }
            Masses::ByRegion(densities, _) => {
                let mut body = Body {
                    places: self.places.clone(),
                    groups: Vec::new(),
                };
                let add = |element, region, node, mass| add(Some(element), region, node, mass);
                let elements = self.elements;
                for_each_mass(
                    self.inputs,
                    &self.loader,
                    &mut body,
                    elements,
                    step,
                    densities,
                    add,
                )
            }
        }
    }
}

impl Sums {
    fn add_external(&mut self, force: Vector, changes: &[Option<Vector>; 4]) {
        for (sum, change) in self.external.iter_mut().zip(changes) {
            *sum += change.map_or(0., |change| dot(force, change));
        }
    }
}

/// Work since the first state, and how far a sum over every second state is from it. The products are
/// in the order of [`NEAR`]. No numbers for a single state.
fn work(products: &[Changes]) -> (Vec<f64>, Vec<Option<f64>>) {
    if products.len() < 2 {
        // Zero would look like a result.
        return (vec![f64::NAN; products.len()], vec![None; products.len()]);
    }
    let (mut fine, mut coarse) = (vec![0.; products.len()], vec![0.; products.len()]);
    for state in 1..products.len() {
        let last = 0.5 * (products[state - 1][1] - products[state][0]);
        fine[state] = fine[state - 1] + last;
        coarse[state] = match state % 2 {
            0 => coarse[state - 2] + 0.5 * (products[state - 2][3] - products[state][2]),
            _ => coarse[state - 1] + last,
        };
    }
    let far = |state: usize| (state >= 2).then(|| (fine[state] - coarse[state]).abs());
    let apart = (0..fine.len()).map(far).collect();
    (fine, apart)
}

/// Which energies the run allows. The first reason against each other one goes to the notes.
#[derive(Debug, Clone, Copy)]
pub struct Has {
    kinetic: bool,
    elastic: bool,
    internal: bool,
    plastic: bool,
    external: bool,
    given: bool,
}

impl Has {
    pub fn new(needs: Needs, has_nodes: bool, notes: &mut Notes) -> Result<Self, String> {
        let mut has = |name: &str, needs: Vec<Result<(), String>>| {
            let reason = needs.into_iter().find_map(Result::err);
            if let Some(reason) = &reason {
                notes.add(format!("No {name}: {reason}"));
            }
            reason.is_none()
        };
        let all = Self {
            kinetic: has("kinetic energy", needs.kinetic),
            elastic: has("stored energy", needs.elastic),
            internal: has("internal work", needs.internal),
            plastic: has("plastic work", needs.plastic),
            external: has_nodes && has("work of the forces on nodes", needs.external),
            given: !needs.given.is_empty() && needs.given.iter().any(Result::is_ok),
        };
        for reason in needs.given.into_iter().filter_map(Result::err) {
            notes.add(reason);
        }
        match all.kinetic || all.elastic || all.internal || all.plastic || all.given {
            true => Ok(all),
            false => Err(format!(
                "This run allows no energies. {}",
                notes.0.join(" ")
            )),
        }
    }
}

impl<'a> Parts<'a> {
    pub fn new(
        inputs: &'a Inputs<'a>,
        has: Has,
        chosen: &Chosen,
        regions: &BTreeSet<i64>,
        is_whole: bool,
        notes: &mut Notes,
    ) -> Result<Self, String> {
        let wanted = |is_wanted: bool, quantity| match is_wanted {
            true => inputs.field(quantity).map(Some),
            false => Ok(None),
        };
        let stress = match has.elastic || has.internal || has.plastic {
            true => Some(inputs.stress()?),
            false => None,
        };
        let displacement = match &stress {
            Some(stress) if !has.internal => inputs.displacement_for(stress)?,
            _ => wanted(has.internal, DISPLACEMENT)?,
        };
        let length = |units: &mut Units| units.add(Kind::Length, inputs.length_unit());
        let mut parts = Self {
            velocity: wanted(has.kinetic, VELOCITY)?,
            masses: None,
            elastic: None,
            constants: BTreeMap::new(),
            stress,
            displacement: None,
            plastic: match has.plastic {
                true => Some(inputs.plastic_strain(regions)?),
                false => None,
            },
            has_internal: has.internal,
            given: DENSITIES.map(|(quantity, _)| density(inputs, quantity)?.ok()),
            solver_force: None,
            acceleration: None,
            is_picked: None,
            no_external: None,
            of_kinetic: Scale::default(),
            of_elastic: Scale::default(),
            of_internal: Scale::default(),
            of_plastic: Scale::default(),
            of_external: Scale::default(),
            of_given: Default::default(),
        };
        for (known, scale) in parts.given.iter().zip(&mut parts.of_given) {
            if let Some(known) = known {
                let mesh = scale.units.add(Kind::Length, inputs.length_unit());
                let own = scale.units.add(Kind::WorkDensity, known.unit);
                scale.factor = scale.units.factor(own) * scale.units.factor(mesh).powi(3);
            }
        }

        // Products of a stress and a volume. The shape of the body has the unit of the displacement only
        // where the stress belongs to the deformed one.
        let of_stress = |units: &mut Units, is_moved: bool| {
            let mesh = length(units);
            let own = units.add(Kind::Stress, stress.and_then(|stress| stress.known.unit));
            let displacement = displacement.filter(|_| is_moved);
            let factor = displacement.map(|known| {
                let unit = units.add(Kind::Displacement, known.unit);
                (known, units.relative(unit, mesh))
            });
            (mesh, own, factor)
        };
        let is_moved = stress.is_some_and(|stress| stress.measure == Measure::Cauchy);
        let work = |units: Units, (mesh, own): (usize, usize)| Scale {
            factor: units.factor(own) * units.factor(mesh).powi(3),
            units,
        };
        let mut units = Units::default();
        let (mesh, own, factor) = of_stress(&mut units, true);
        parts.displacement = factor;
        let of_forces = units.clone();
        parts.of_internal = work(units, (mesh, own));
        let mut units = Units::default();
        of_stress(&mut units, is_moved);
        let mut of_elastic = units.clone();
        parts.of_plastic = work(units, (mesh, own));
        if has.elastic {
            let mut all = BTreeMap::new();
            for (region, (modulus, ratio)) in inputs.elastic(regions)? {
                let unit = of_elastic.add(Kind::Modulus, modulus.unit);
                let relative = of_elastic.relative(unit, own);
                let known = (modulus.value * relative, relative, modulus.unit, ratio);
                parts.constants.insert(region, known);
                let modulus = known.0;
                all.insert(region, (modulus / (1. + ratio), ratio / (1. + ratio)));
            }
            parts.elastic = Some(all);
        }
        parts.of_elastic = work(of_elastic, (mesh, own));

        let acceleration = match has.external {
            true => inputs.acceleration()?,
            false => None,
        };
        if has.kinetic || acceleration.is_some() {
            parts.masses = Some(masses(inputs, regions, is_whole)?);
        }
        if let (Some(velocity), Some(masses)) = (&parts.velocity, &parts.masses) {
            let mut units = Units::default();
            let unit = units.add(Kind::Velocity, velocity.unit);
            let mass = masses.add_to(&mut units);
            let length = match masses {
                Masses::Nodal(_) => 1.,
                Masses::ByRegion(..) => {
                    let mesh = length(&mut units);
                    units.factor(mesh)
                }
            };
            let factor = masses.factor(&units, mass, length) * units.factor(unit).powi(2);
            parts.of_kinetic = Scale { units, factor };
        }
        if has.external {
            // The forces of the solver are those of all elements.
            let solver_force = match chosen.elements {
                None => inputs.field(INTERNAL_FORCE).ok(),
                Some(_) => None,
            };
            let mut units = of_forces;
            let force_unit = solver_force.map(|known| units.add(Kind::Force, known.unit));
            let mass_unit = match (&parts.masses, acceleration) {
                (Some(masses), Some(known)) => {
                    let mass = masses.add_to(&mut units);
                    Some((masses, mass, units.add(Kind::Acceleration, known.unit)))
                }
                _ => None,
            };
            if let (Err(reason), true) =
                (units.can_add(), force_unit.is_some() || mass_unit.is_some())
            {
                notes.add(format!("No work of the forces on nodes: {reason}"));
                parts.no_external = Some(reason);
                return Ok(parts);
            }
            let force = units.factor(own) * units.factor(mesh).powi(2);
            let of_solver = force_unit.map(|unit| units.factor(unit) / force);
            let of_mass = mass_unit.map(|(masses, mass, unit)| {
                masses.factor(&units, mass, units.factor(mesh)) * units.factor(unit) / force
            });
            parts.solver_force = solver_force.zip(of_solver);
            parts.acceleration = acceleration.zip(of_mass);
            parts.of_external = work(units, (mesh, own));
            parts.is_picked = chosen.nodes.clone();
        }
        Ok(parts)
    }

    /// Those of the energies that there are.
    fn scales(&self) -> impl Iterator<Item = &Scale> {
        let all = [
            (self.velocity.is_some(), &self.of_kinetic),
            (self.elastic.is_some(), &self.of_elastic),
            (self.has_internal, &self.of_internal),
            (self.plastic.is_some(), &self.of_plastic),
            (self.is_picked.is_some(), &self.of_external),
            (self.given[0].is_some(), &self.of_given[0]),
            (self.given[1].is_some(), &self.of_given[1]),
        ];
        all.into_iter()
            .filter(|(is_there, _)| *is_there)
            .map(|(_, scale)| scale)
    }

    /// Some volume or area of the mesh is part of a number.
    fn has_lengths(&self) -> bool {
        self.stress.is_some()
            || self.given.iter().any(Option::is_some)
            || matches!(self.masses, Some(Masses::ByRegion(..)))
    }

    /// The fields that are read.
    pub fn reads(&self) -> Vec<&'a str> {
        let given = self.given.iter().flatten().map(|known| known.name);
        self.fields().into_iter().chain(given).collect()
    }

    /// The fields that a step must have.
    pub fn fields(&self) -> Vec<&'a str> {
        let mut all: Vec<&str> = Vec::new();
        all.extend(self.stress.iter().map(|stress| stress.known.name));
        all.extend(self.plastic.iter().map(|known| known.name));
        all.extend(self.velocity.iter().map(|known| known.name));
        let pairs = [&self.displacement, &self.solver_force, &self.acceleration];
        all.extend(pairs.into_iter().flatten().map(|(known, _)| known.name));
        if let Some(Masses::Nodal(known)) = &self.masses {
            all.push(known.name);
        }
        all
    }
}

/// The masses at the nodes do not say to which region they belong.
pub fn is_whole(chosen: &Chosen, start: Start) -> bool {
    chosen.elements.is_none() && !start.by_region
}

pub fn series(
    inputs: &Inputs,
    chosen: &Chosen,
    start: Start,
    steps: &[&Step],
    job: &Job,
) -> Result<Series, String> {
    let loader = Loader::new(inputs.results, inputs.mesh, job.is_stopped);
    let numbers = chosen.elements.as_ref().map(|elements| elements.numbers());
    let elements = numbers.as_deref();
    let regions = loader.regions(elements)?;
    let is_whole = is_whole(chosen, start);
    let needs = Needs::of(inputs, &regions, is_whole);
    let mut notes = Notes::default();
    let has = Has::new(needs, chosen.nodes.is_some(), &mut notes)?;
    let parts = Parts::new(inputs, has, chosen, &regions, is_whole, &mut notes)?;
    let mut series = Series::new(title(chosen), Vec::new());
    let complete = complete(inputs.results, steps, &parts.fields(), &mut series)?;
    let lengths = match parts.has_lengths() {
        true => fits::lengths(inputs, &loader, &complete, parts.displacement.is_some())?,
        false => fits::Lengths::NotAsked,
    };
    let laws = match parts.elastic.is_some() {
        true => {
            let of = |(region, known): (&i64, &(f64, _, _, f64))| (*region, [known.0, known.3]);
            let constants: BTreeMap<i64, Constants> = parts.constants.iter().map(of).collect();
            let is_part = chosen.elements.as_deref();
            let is_sure = lengths == fits::Lengths::Fit;
            fits::laws(inputs, &loader, &complete, is_part, &constants, is_sure)?
        }
        false => BTreeMap::new(),
    };
    let check = match has.internal {
        true => {
            let check = Work::new(inputs, &Chosen::default(), Pick::Nothing, job)?;
            Some(check).filter(Work::can_check)
        }
        false => None,
    };
    let orders = check.as_ref().map(Work::orders).transpose()?;
    let watched = match (&parts.stress, parts.elastic.is_some() && has.internal) {
        (Some(stress), true) if stress.measure == Measure::Cauchy => {
            let is_part = chosen.elements.as_deref();
            Some(fits::Watched::new(inputs, &loader, is_part, stress.points)?)
        }
        _ => None,
    };
    let before = usize::from(start.starts_unloaded);
    let states = complete.iter().map(|step| Some(*step));
    let mut energies = Energies {
        inputs,
        elements,
        is_part: chosen.elements.clone(),
        check,
        orders: orders.unwrap_or_default(),
        better: None,
        places: loader.vectors(&inputs.mesh.points)?,
        loader,
        parts,
        states: std::iter::repeat_n(None, before).chain(states).collect(),
        near: BTreeMap::new(),
        of_work: Status::Estimate,
        laws,
        watched,
        bent: Vec::new(),
    };
    let mut sums: Vec<Sums> = Vec::new();
    if before > 0 {
        sums.push(energies.at_state(0)?);
    }
    // Work is a sum over the steps, and its columns depend on all of them. So the rows are filled at
    // the end.
    let of_step = |step: &Step| {
        if complete.contains(&step.step) {
            sums.push(energies.at_state(sums.len()).map_err(Problem::All)?);
        }
        Ok(Some(Vec::new()))
    };
    let mut series = over_some(
        inputs.results,
        steps,
        series,
        job.is_stopped,
        job.tell,
        of_step,
    )?;
    if sums.len() == before {
        return Err("Stopped.".into());
    }
    energies.states.truncate(sums.len());

    if has.internal {
        let checks = energies.states.iter().zip(&sums);
        let checks = checks.filter_map(|(step, own)| Some(((*step)?, own.check)));
        let checks: Vec<_> = checks.collect();
        let (status, why) = judge(&checks, &mut notes);
        energies.of_work = energies.of_work.max(status);
        if status != Status::Balanced {
            series.explain(why);
            if let Some((step, order)) = energies.better {
                series.explain(format!(
                    "In step {step} the nodes balance with the integration points in the order \
                     {order:?}. Then the work is wrong until the run, or you, name this order."
                ));
            }
            if let Some(hint) = energies.check.as_ref().and_then(|work| work.hint(&checks)) {
                series.explain(hint);
            }
            if inputs.may_be_f_bar() {
                series.explain(F_BAR);
            }
        }
        let what = "forces at nodes, which do the work,";
        (energies.orders).tell(status, what, &mut series);
    }
    if energies.parts.has_internal || energies.parts.plastic.is_some() {
        series.explain(match energies.has_work() {
            true => WORK,
            false => NO_WORK,
        });
    }
    series.status = series.status.max(lengths.tell(&mut series));
    energies.tell_laws(&mut series);
    if energies.parts.scales().any(|scale| scale.units.are_mixed()) {
        series.explain(MIXED);
    }
    if let Some(stated) = inputs.stated(|_| true) {
        series.explain(stated);
    }

    for (place, known) in energies.parts.given.iter().enumerate() {
        let lacks = |own: &Sums| !own.whole().given[place].is_finite();
        let steps = energies.states.iter().zip(&sums);
        let steps = steps.filter(|(_, own)| lacks(own));
        let steps: Vec<u64> = steps.filter_map(|(step, _)| *step).collect();
        if let (Some(known), false) = (known, steps.is_empty()) {
            series.doubt(format!(
                "The field {:?} is missing, cut short, or has values that are not numbers in {}. There is \
                 no {} there.",
                known.name,
                listed(&steps),
                DENSITIES[place].1
            ));
        }
    }

    // What the solver has summed over every step is better than a sum over the saved ones.
    let has_given = [0, 1].map(|place| energies.parts.given[place].is_some());
    let is_better = |name: &str| {
        (has_given[0] && name == "internal work") || (has_given[1] && name == "plastic work")
    };
    let mut columns: Vec<(Column, Vec<Option<f64>>)> = Vec::new();
    let mut add = |name: String, unit, status, values: &[Option<f64>]| {
        let is_drawn = DRAWN.contains(&&*name) && !is_better(&name);
        let column = Column::new(name, unit).with(status).drawn(is_drawn);
        columns.push((column, values[before..].to_vec()));
    };
    let whole: Vec<Tally> = sums.iter().map(Sums::whole).collect();
    let is_elastic = regions
        .iter()
        .all(|region| energies.is_named_elastic(*region));
    let can_compare = is_elastic && energies.parts.elastic.is_some() && has_given[0];
    let is_known = whole.iter().all(|own| own.given[0].is_finite());
    let scales = [&energies.parts.of_elastic, &energies.parts.of_given[0]];
    let is_one_unit = Units::can_add_all(&scales.map(|scale| &scale.units)).is_ok()
        && scales[0].units.name("J") == scales[1].units.name("J");
    let limits = energies.limits(&sums, can_compare && is_known && is_one_unit);
    let with_limits = |mut judged: [Status; 2]| {
        if !limits.is_empty() {
            judged = judged.map(|status| status.max(Status::Estimate));
        }
        judged
    };
    let (judged, fault) = energies.judge_stored(&whole, &regions);
    let judged = with_limits(judged);
    if let Some(fault) = fault {
        series.explain(too_much("", fault));
    }
    energies.add_columns(&whole, "", judged, &mut add, &mut notes);
    if start.by_region && inputs.mesh.element_region.is_some() {
        let mut faults = Groups::default();
        for region in &regions {
            let own: Vec<Tally> = sums.iter().map(|sums| sums.of_region(*region)).collect();
            let name = format!(", {}", inputs.name_of(*region));
            let (judged, fault) = energies.judge_stored(&own, &[*region].into());
            let judged = with_limits(judged);
            if let Some(fault) = fault {
                faults.add(fault, *region);
            }
            energies.add_columns(&own, &name, judged, &mut add, &mut notes);
        }
        for (fault, regions) in faults.0 {
            let of = format!(" of {}", names(inputs, &regions));
            series.explain(too_much(&of, fault));
        }
    }
    if energies.parts.is_picked.is_some() && energies.has_work() {
        energies.add_balance(&whole, &sums, &mut add, &mut notes);
    }
    if columns.is_empty() {
        let reasons = notes.0.iter().filter(|note| note.starts_with("No "));
        let reasons: Vec<&str> = reasons.map(String::as_str).collect();
        return Err(format!("{NO_WORK} {}", reasons.join(" ")));
    }
    limits.into_iter().for_each(|text| series.explain(text));
    if can_compare && is_one_unit {
        let of = |name: &str| {
            let found = columns.iter().find(|(column, _)| column.name == name);
            found
                .into_iter()
                .flat_map(|(_, values)| values.iter().map(|x| x.unwrap_or(f64::NAN)))
        };
        let both = of(STORED).zip(of(DENSITIES[0].1));
        let pair = Pair {
            name: "stored elastic energy and the solver's work density".into(),
            unit: scales[0].units.name("J"),
            rows: complete
                .iter()
                .zip(both)
                .map(|(step, (a, b))| (*step, a, b))
                .collect(),
            most: None,
            why: WHY_STORED.into(),
            is_same: true,
        };
        solver_tables::compare(&mut series, vec![pair]);
    }
    if chosen.elements.is_none() && inputs.results.has_table(ENERGIES) {
        let first = before == 0;
        match beside_solver(inputs, &complete, &columns, first, is_elastic, &mut notes) {
            Ok(pairs) => solver_tables::compare(&mut series, pairs),
            Err(reason) => notes.add(format!("Not all is compared with the solver. {reason}")),
        }
    }
    for row in &mut series.rows {
        let place = complete.iter().position(|step| Some(*step) == row.step);
        let value = |values: &Vec<Option<f64>>| {
            let value = values.get(place?).copied().flatten();
            value.map(|x| x + 0.0).filter(|x| x.is_finite())
        };
        row.values = columns.iter().map(|(_, values)| value(values)).collect();
    }
    series.columns = columns.into_iter().map(|(column, _)| column).collect();

    notes.add(match start.starts_unloaded {
        true => "Work counts from the body without load, before the first step.".to_string(),
        false => format!("Work counts from step {}, not from the start.", complete[0]),
    });
    energies.add_notes(&sums, &mut notes);
    series.add_notes(notes);
    Ok(series.finish())
}

/// The energies of the solver beside those of the table, for the whole part. `is_later` when work counts from
/// the first of the steps, and `is_elastic` when nothing can flow.
fn beside_solver(
    inputs: &Inputs,
    steps: &[u64],
    columns: &[(Column, Vec<Option<f64>>)],
    is_later: bool,
    is_elastic: bool,
    notes: &mut Notes,
) -> Result<Vec<Pair>, String> {
    solver_tables::check(inputs.results, ENERGIES)?;
    let table = Table::read(inputs.results, ENERGIES)?;
    let factor = inputs.unit_of_table(Kind::Energy);
    let factor = factor.and_then(|unit| units::in_si(Kind::Energy, unit));
    let rows: Vec<Option<usize>> = (steps.iter())
        .map(|step| table.row_of(inputs.results.steps.iter().find(|one| one.step == *step)?))
        .collect();
    if rows.iter().all(Option::is_none) {
        return Err("Its table of energies has no row for these steps.".into());
    }
    let own = |name: &str| columns.iter().find(|(column, _)| column.name == name);
    let of = |all: &[f64]| -> Vec<f64> {
        let at = |row: &Option<usize>| row.map_or(f64::NAN, |row| factor.unwrap_or(1.) * all[row]);
        rows.iter().map(at).collect()
    };
    let since = |all: Vec<f64>| -> Vec<f64> {
        let first = if is_later { all[0] } else { 0. };
        all.into_iter().map(|x| x - first).collect()
    };
    let mut pairs = Vec::new();
    let mut is_mixed = false;
    let mut add =
        |what: &str, unit: &Option<String>, a: Vec<f64>, b: Vec<f64>, why: &str, is_same| {
            if unit.is_some() != factor.is_some() {
                is_mixed = true;
                return;
            }
            let both = steps.iter().zip(a).zip(b);
            pairs.push(Pair {
                name: what.into(),
                unit: unit.clone(),
                rows: both.map(|((step, a), b)| (*step, a, b)).collect(),
                most: None,
                why: why.into(),
                is_same,
            });
        };
    let numbers = |all: &[Option<f64>]| all.iter().map(|x| x.unwrap_or(f64::NAN)).collect();
    let column = |name: &str| table.column(name).map(of);
    let is_finer = table.is_finer_than(steps, !is_later);
    // The solver takes the work in eroded elements out of these two, and Studio keeps it. The column of these elements
    // also has their kinetic energy, so it cannot be added here. Only the steps before the first of them compare.
    let gone = column("eroded").unwrap_or_default();
    let is_gone = gone.iter().any(|x| *x != 0.);
    let before = |mut all: Vec<f64>| {
        for (own, _) in all.iter_mut().zip(&gone).filter(|(_, gone)| **gone != 0.) {
            *own = f64::NAN;
        }
        all
    };
    let mut why_plastic = match is_finer {
        true => "Studio adds the work from one saved step to the next, the solver over every step \
                 between them."
            .to_string(),
        false => String::new(),
    };
    if is_gone {
        why_plastic += ONLY_BEFORE;
    }
    let mut why_work = why_plastic.clone();
    let mut more = vec!["cohesive forces"];
    more.extend(table.column("hourglass").map(|_| "hourglass control"));
    let more = more.join(" and ");
    why_work += &format!(
        " The internal work of the solver also holds that of {more}, which the stress does not show."
    );
    let why_work = why_work.trim();
    if let (Some((of_own, a)), Some(b)) = (own("kinetic energy"), column("kinetic")) {
        let why = "Masses from the density can be shared among the nodes in another way than in the solver.";
        add("kinetic energy", &of_own.unit, numbers(a), b, why, true);
    }
    for (place, name) in [(0, "internal"), (1, "plastic")] {
        let summed = ["internal work", "plastic work"][place];
        let given = DENSITIES[place].1;
        if let (Some((of_own, a)), Some(b)) = (own(given), column(name)) {
            let why = match place {
                0 => format!("The solver's sum also holds the work of {more}."),
                _ => String::new(),
            };
            add(given, &of_own.unit, numbers(a), b, &why, true);
        }
        if let (Some((of_own, a)), Some(b)) = (own(summed), column(name)) {
            // The density gives the right work then, and the sum over the saved steps is not drawn.
            let is_only = own(given).is_none();
            let why = if place == 0 {
                why_work
            } else {
                why_plastic.trim()
            };
            add(
                summed,
                &of_own.unit,
                numbers(a),
                before(since(b)),
                why,
                is_only,
            );
        }
    }
    if let (true, Some((of_own, a)), Some(inner)) = (is_elastic, own(STORED), column("internal")) {
        let what = "stored elastic energy and the solver's internal work";
        let why = format!("{WHY_STORED} The solver's sum also holds the work of {more}.");
        add(what, &of_own.unit, numbers(a), inner, &why, true);
    } else if let (Some((of_own, a)), Some(inner), Some(plastic)) =
        (own(STORED), column("internal"), column("plastic"))
    {
        let rest = inner.iter().zip(&plastic).map(|(a, b)| a - b).collect();
        let why = "The solver writes no stored energy. This is its internal work less its plastic work, \
                   which differ from the energy of the stress by the turning of the plastic flow within a \
                   step, by large elastic strains, and by the work of forces that the stress does not show.";
        let what = "stored elastic energy and the solver's internal less plastic work";
        add(what, &of_own.unit, numbers(a), rest, why, false);
    }
    let inner = own(DENSITIES[0].1);
    let is_whole = inner.is_some();
    if let (Some((of_kinetic, moving)), Some((of_own, inner)), Some(all)) = (
        own("kinetic energy"),
        inner.or(own("internal work")),
        solver_tables::total(&table),
    ) {
        if of_kinetic.unit == of_own.unit {
            let (moving, inner): (Vec<f64>, Vec<f64>) = (numbers(moving), numbers(inner));
            let first = match (is_later && !is_whole, column("internal")) {
                (true, Some(inner)) => inner[0],
                _ => 0.,
            };
            let own = moving.iter().zip(&inner).map(|(a, b)| a + b).collect();
            let all = of(&all).into_iter().map(|x| x - first).collect();
            let mut why = why_work.to_string();
            if is_gone {
                why = why.replace(ONLY_BEFORE, "");
                why += " The total of the solver keeps the kinetic energy that eroded elements had. It is missing here, \
                        and so is the work in them after the last saved step that has them.";
            }
            let what = "total: kinetic energy and internal work";
            add(what, &of_own.unit, own, all, &why, true);
        }
    }
    let outer = own("work of the forces on the chosen nodes");
    if let (Some((of_own, a)), Some(b)) = (outer, column("external_work")) {
        let why =
            "The solver counts the forces at all nodes and over every step, Studio those at the \
                   chosen nodes from one saved step to the next.";
        let what = "work of the forces on the chosen nodes and of all forces from outside";
        add(what, &of_own.unit, numbers(a), since(b), why, false);
    }
    if is_mixed {
        notes.add(NO_UNIT_OF_TABLE);
    }
    notes.add(solver_tables::what_internal(&table));
    Ok(pairs)
}

const STORED: &str = "stored elastic energy";
const WHY_STORED: &str = "Stored energy is that of a linear elastic law, with large deformation of one after \
    St. Venant and Kirchhoff. Another law, wrong constants, or stress from before the first step have another one.";
const ONLY_BEFORE: &str = " Only the steps before the first eroded element are compared.";
const NO_WORK: &str = "There is no work, because it needs two steps, or a start without load.";
/// The columns that are drawn at first.
const DRAWN: [&str; 7] = [
    "kinetic energy",
    "stored elastic energy",
    "internal work",
    "plastic work",
    "work of the forces on the chosen nodes",
    DENSITIES[0].1,
    DENSITIES[1].1,
];
const WORK: &str = "Work is a sum over the chosen steps. What happens between two of them is not seen, \
    for example a cycle of loading. The change with every second step left out is a hint how much that \
    is, not a bound.";

fn title(chosen: &Chosen) -> String {
    let of = match &chosen.elements {
        Some(part) => part.words(),
        None => "the whole part".into(),
    };
    let nodes = chosen.nodes.as_ref();
    let nodes = nodes.map(|nodes| format!(", with the work on {}", nodes.words()));
    format!("energies of {of}{}", nodes.unwrap_or_default())
}

/// Regions about which the same can be said, so that a run with many has few sentences.
struct Groups<T>(Vec<(T, Vec<i64>)>);

impl<T> Default for Groups<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: PartialEq> Groups<T> {
    fn add(&mut self, what: T, region: i64) {
        match self.0.iter_mut().find(|(known, _)| *known == what) {
            Some((_, regions)) => regions.push(region),
            None => self.0.push((what, vec![region])),
        }
    }
}

/// The first few by name, and how many others there are.
fn names(inputs: &Inputs, regions: &[i64]) -> String {
    let named = if regions.len() > 4 { 3 } else { regions.len() };
    let first = regions[..named]
        .iter()
        .map(|region| inputs.name_of(*region));
    let first = first.collect::<Vec<_>>().join(", ");
    match regions.len() - named {
        0 => first,
        more => format!("{first} and {more} more regions"),
    }
}

fn too_much(of: &str, (step, reasons): (u64, &str)) -> String {
    format!(
        "Stored energy{of} grows by more than the internal work, first in step {step}, which an \
         elastic body cannot do. {reasons}"
    )
}

/// Takes the name of a column, its unit and status, and a number for each state.
type Add<'a> = &'a mut dyn FnMut(String, Option<String>, Status, &[Option<f64>]);

impl Energies<'_> {
    fn has_work(&self) -> bool {
        self.states.len() > 1
    }

    /// Name the constants that do not fit the stress and the strain, with those that would.
    fn tell_laws(&self, series: &mut Series) {
        let mut groups = Groups::default();
        for (region, law) in &self.laws {
            if *law == Law::Fits {
                continue;
            }
            let (modulus, relative, unit, ratio) = self.parts.constants[region];
            let words = |modulus: f64, ratio: f64| {
                let unit = unit.map(|unit| format!(" {unit}")).unwrap_or_default();
                format!("{}{unit} and {}", short(modulus / relative), short(ratio))
            };
            let other = match law {
                Law::Other([modulus, ratio]) => Some(words(*modulus, *ratio)),
                _ => None,
            };
            let is_shear = *law == Law::UnknownShear;
            groups.add((words(modulus, ratio), other, is_shear), *region);
        }
        for ((own, other, is_shear), regions) in groups.0 {
            let names = names(self.inputs, &regions);
            let start = format!(
                "The stress of {names} does not follow from the strain of the run with Young's modulus \
                 and Poisson's ratio of {own}"
            );
            match other {
                Some(other) => series.explain(format!(
                    "{start}. It would with {other}. So these constants, or the unit of the stress, are \
                     probably wrong, and the stored energy with them."
                )),
                None if is_shear => series.note(format!(
                    "Studio could not check Young's modulus and Poisson's ratio of {own} for {names}: \
                     the run does not say whether its shear strain is the change of the angle or half \
                     of it."
                )),
                None => series.note(format!(
                    "{start}, nor clearly with others. Beside wrong constants, this can come from \
                     stress before the first step, thermal strain, damage, plastic flow, large strain or \
                     a rotation."
                )),
            }
        }
    }

    /// The status of the stored energy, and of what is not recoverable. An elastic body cannot store
    /// more than the work that is done in it.
    fn judge_stored(&self, tallies: &[Tally], regions: &BTreeSet<i64>) -> Judged {
        let laws = || regions.iter().map(|region| self.laws.get(region));
        let is_wrong = laws().any(|law| matches!(law, Some(Law::Other(_))));
        let is_right = laws().all(|law| law == Some(&Law::Fits));
        let with = |is_doubted: bool| match is_doubted {
            true => Status::NotBalanced,
            false => Status::Computed,
        };
        let of_stored = with(is_wrong);
        let judged = [of_stored, self.of_work.max(of_stored)];
        let (inner, stored) = (&self.parts.of_internal, &self.parts.of_elastic);
        // Forces that do not balance do wrong work, which says nothing about the stored energy.
        let is_there = self.parts.elastic.is_some() && self.parts.has_internal && self.has_work();
        if !is_there
            || is_wrong
            || self.of_work == Status::NotBalanced
            || Units::can_add_all(&[&inner.units, &stored.units]).is_err()
        {
            return (judged, None);
        }
        let (work, apart) = inner.work(tallies.iter().map(|own| own.internal));
        let gained = tallies
            .iter()
            .map(|own| stored.factor * (own.elastic - tallies[0].elastic));
        let gained: Vec<f64> = gained.collect();
        let most = gained.iter().fold(0., |most: f64, x| most.max(x.abs()));
        // Without flow the work between two steps does not depend on the way, unless the body turns.
        let is_plastic = self.inputs.is_plastic(regions);
        let mut unseen = 0.;
        for state in 1..gained.len() {
            unseen = apart[state].unwrap_or(0.).max(unseen);
            let is_known = !is_plastic || apart[state].is_some();
            let more = gained[state] - work[state];
            let is_more = gained[state] > 1e-3 * most && more > 0.2 * gained[state] + 3. * unseen;
            let Some(step) = self.states[state].filter(|_| is_known && is_more) else {
                continue;
            };
            let bent = &self.bent[..=state];
            let is_bent = regions.iter().any(|region| fits::is_bent(bent, *region));
            let reasons = match (is_right, is_bent) {
                (true, _) => {
                    "The constants fit the stress and the strain, so the work is not complete: stress \
                     before the first step, thermal strain, or what happens between two steps, such as \
                     a rotation."
                }
                (_, true) => {
                    "The body turns or deforms a lot, and with few steps the work is wrong then. Other \
                     reasons are Young's modulus, Poisson's ratio, the units, stress before the first \
                     step, thermal strain or damage."
                }
                _ => {
                    "Check Young's modulus, Poisson's ratio and the units. Other reasons are stress \
                     before the first step, thermal strain, damage, or what happens between two steps."
                }
            };
            let judged = [with(!is_right && !is_bent), Status::NotBalanced];
            return (judged, Some((step, reasons)));
        }
        (judged, None)
    }

    /// `of` ends each name, and `judged` is from [`Self::judge_stored`].
    fn add_columns(
        &self,
        tallies: &[Tally],
        of: &str,
        [of_stored, of_rest]: [Status; 2],
        add: Add,
        notes: &mut Notes,
    ) {
        let parts = &self.parts;
        let mut add = |name: &str, scale: &Scale, status, values: &[Option<f64>]| {
            add(format!("{name}{of}"), scale.units.name("J"), status, values);
        };
        let some = |all: &[f64]| all.iter().copied().map(Some).collect::<Vec<_>>();
        if parts.velocity.is_some() {
            let (name, scale) = ("kinetic energy", &parts.of_kinetic);
            let kinetic = tallies.iter().map(|own| Some(scale.factor * own.kinetic));
            let kinetic: Vec<_> = kinetic.collect();
            add(name, scale, Status::Computed, &kinetic);
            scale.units.note("Kinetic energy", notes);
        }
        for (place, (_, name)) in DENSITIES.iter().enumerate() {
            if parts.given[place].is_some() {
                let scale = &parts.of_given[place];
                let work: Vec<_> = (tallies.iter())
                    .map(|own| Some(scale.factor * own.given[place]))
                    .collect();
                add(name, scale, Status::Computed, &work);
                scale
                    .units
                    .note("Work from the solver's work density", notes);
                notes.add(
                    "The work density of the solver counts every step from the start of the run, also \
                     when other work here counts from the first saved step.",
                );
            }
        }
        let of_elastic = &parts.of_elastic;
        let stored = tallies.iter().map(|own| of_elastic.factor * own.elastic);
        let stored: Vec<f64> = stored.collect();
        if parts.elastic.is_some() {
            add(STORED, of_elastic, of_stored, &some(&stored));
            of_elastic.units.note("Stored elastic energy", notes);
        }
        if parts.has_internal && self.has_work() {
            let scale = &parts.of_internal;
            let (work, change) = scale.work(tallies.iter().map(|own| own.internal));
            add("internal work", scale, self.of_work, &some(&work));
            scale.units.note("Internal work", notes);
            let name = "internal work: change with every second step left out";
            add(name, scale, self.of_work, &change);
            let can_add = Units::can_add_all(&[&scale.units, &of_elastic.units]);
            if let (true, Err(reason)) = (parts.elastic.is_some(), &can_add) {
                notes.add(format!("What is not recoverable cannot be said. {reason}"));
            } else if parts.elastic.is_some() {
                let rest = work.iter().zip(&stored);
                let rest: Vec<_> = rest
                    .map(|(work, now)| Some(work - (now - stored[0])))
                    .collect();
                let name = "not recoverable: internal work less the change of stored energy";
                add(name, scale, of_rest, &rest);
            }
        }
        if parts.plastic.is_some() && self.has_work() {
            let scale = &parts.of_plastic;
            let (work, change) = scale.work(tallies.iter().map(|own| own.plastic));
            add("plastic work", scale, Status::Estimate, &some(&work));
            scale.units.note("Plastic work", notes);
            let name = "plastic work: change with every second step left out";
            add(name, scale, Status::Estimate, &change);
        }
    }

    fn add_balance(&self, whole: &[Tally], sums: &[Sums], add: Add, notes: &mut Notes) {
        let (kinetic, inner) = (&self.parts.of_kinetic, &self.parts.of_internal);
        let outer = &self.parts.of_external;
        let unit = outer.units.name("J");
        let (outside, _) = outer.work(sums.iter().map(|own| own.external));
        let values: Vec<_> = outside.iter().copied().map(Some).collect();
        let name = "work of the forces on the chosen nodes";
        add(name.into(), unit.clone(), self.of_work, &values);
        let words = "Work of the forces on the chosen nodes";
        outer.units.note(words, notes);
        if self.parts.velocity.is_none() && self.inputs.analysis() != Ok(Analysis::Static) {
            notes.add("There is no balance, because the kinetic energy is not known.");
            return;
        }
        if let Err(reason) = Units::can_add_all(&[&kinetic.units, &inner.units, &outer.units]) {
            notes.add(format!("There is no balance. {reason}"));
            return;
        }
        let (inside, _) = inner.work(whole.iter().map(|own| own.internal));
        let first = match self.parts.velocity {
            Some(_) => self.states.iter().take_while(|step| step.is_none()).count(),
            None => 0,
        };
        if let (1.., Some(step)) = (first, self.states[first]) {
            notes.add(format!(
                "The balance counts from step {step}. How fast the body was before it is not known."
            ));
        }
        let sum =
            |state: usize| kinetic.factor * whole[state].kinetic + inside[state] - outside[state];
        let rest = (0..whole.len()).map(|state| Some(sum(state) - sum(first)));
        let name = "balance: kinetic energy gained and internal work, less the work of the forces";
        let rest: Vec<_> = rest.collect();
        add(name.into(), unit, self.of_work, &rest);
        if self.parts.solver_force.is_none() {
            notes.add(
                "The forces on the chosen nodes follow from the same stress as the internal work. So \
                 the balance shows only whether forces at other nodes do work, not whether the \
                 stress is right.",
            );
        }
    }

    fn add_notes(&self, sums: &[Sums], notes: &mut Notes) {
        let parts = &self.parts;
        if let Some(stress) = &parts.stress {
            notes.add(format!(
                "Work and stored energy follow from the {}.",
                stress.measure.words()
            ));
        }
        if let (true, Some(stress)) = (parts.has_internal, &parts.stress) {
            if self.inputs.may_have_hourglass_forces(stress) {
                notes.add(HOURGLASS);
            }
        }
        if parts.elastic.is_some() {
            notes.add(
                "Stored energy is that of a linear isotropic material. With a stress on the deformed body it is \
                 that of a law after St. Venant and Kirchhoff where the material is named as elastic, and holds \
                 for small elastic strains elsewhere.",
            );
        }
        if parts.has_internal && parts.elastic.is_some() {
            notes.add(
                "What is not recoverable is not all dissipated. It also holds energy that hardening \
                 stores, the energy of eroded elements, and the error of the work.",
            );
        }
        if parts.plastic.is_some() {
            notes.add(
                "Plastic work is Mises stress times plastic strain. That holds for isotropic hardening, \
                 not for a yield surface that moves. Hardening can store a part of it.",
            );
        }
        match &parts.masses {
            Some(Masses::Nodal(_)) => {
                notes.add("The masses at the nodes are those that the run has written.")
            }
            Some(_) => {
                notes.add(
                    "The mass of an element is shared among its nodes in proportion to the integrals \
                     of the squares of their shape functions.",
                );
                (self.inputs.assumed_of_mass().into_iter()).for_each(|note| notes.add(note));
            }
            None => {}
        }
        if let Some(count @ 1..) = sums.iter().map(|own| own.eroded).max() {
            notes.add(format!(
                "Up to {count} elements are eroded in a step. They have no kinetic and no stored energy any more. The \
                 work in them stays in the sums, but not that between the last step that has them and the next."
            ));
        }
        let known =
            || (self.states.iter().zip(sums)).filter_map(|(step, own)| Some(((*step)?, own)));
        Faults::note(known().map(|(step, own)| (step, own.faults)), notes);
        let without = known().filter(|(_, own)| !own.is_number());
        let without: Vec<u64> = without.map(|(step, _)| step).collect();
        if !without.is_empty() {
            notes.add(format!(
                "Numbers are missing from {} on, because a field has values that are not numbers in {}.",
                listed(&without[..1]),
                listed(&without)
            ));
        }
    }
}
