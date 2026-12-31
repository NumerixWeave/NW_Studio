//! Force and moment on chosen nodes, or through a plane, for the steps of a run.

use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::body::{cross, dot, length, mean, minus, plus, times, Body, Vector};
use super::fits;
use super::inputs::{Constant, Inputs, Known, Measure, Stress};
use super::job::{complete, listed, over_some, Job, Problem};
use super::load::{Loader, Rows};
use super::mass::for_each_mass;
use super::nodal::{in_shares, judge, of_elements, Check, Faults, Nodal, SAME};
use super::orders::{Order, Orders};
use super::outline::Outline;
use super::question::Chosen;
use super::selection::Selected;
use super::series::{Column, Notes, Series, Status};
use super::solver_tables::{self, Pair, Table, OF_SUPPORTS, REACTIONS, SMALL};
use super::units::{self, Kind, Units, MIXED};
use crate::view::facts::{Analysis, ACCELERATION, DISPLACEMENT};
use crate::view::facts::{INTERNAL_FORCE, NODAL_MASS, STRESS};
use crate::view::index::Step;

#[derive(Debug, Clone, Copy)]
pub enum Pick {
    /// Only the check of the nodes without a load.
    Nothing,
    /// With the point of the moment.
    Nodes(Option<Vector>),
    Plane {
        point: Vector,
        normal: Vector,
        about: Option<Vector>,
    },
}

/// Masses at the nodes, or the density of each region.
pub enum Masses<'a> {
    Nodal(Known<'a>),
    /// All in the same unit.
    ByRegion(BTreeMap<i64, f64>, Option<&'a str>),
}

/// Mass times acceleration.
struct Inertia<'a> {
    acceleration: Known<'a>,
    masses: Masses<'a>,
    /// Gives it the unit of the forces.
    factor: f64,
}

/// What the forces are made of. It follows from the index and the user alone, so whatever is missing is
/// known before anything is read.
pub struct Basis<'a> {
    inputs: &'a Inputs<'a>,
    pick: Pick,
    /// `None` when the run has the forces themselves.
    stress: Option<Stress<'a>>,
    solver_force: Option<Known<'a>>,
    /// With the factor that gives it the unit of the mesh.
    displacement: Option<(Known<'a>, f64)>,
    inertia: Option<Inertia<'a>>,
    /// All forces that act on a node without a load are known.
    can_check: bool,
    units: Units,
    /// Give the units of the table.
    force_factor: f64,
    length_factor: f64,
}

/// What is the same in all steps.
pub struct Work<'a> {
    basis: Basis<'a>,
    inputs: &'a Inputs<'a>,
    loader: Loader<'a>,
    pick: Pick,
    /// Before any displacement.
    places: Vec<Vector>,
    /// There when nodes without a load can be checked.
    outline: Option<Outline>,
    is_picked: Vec<bool>,
    is_part: Option<Arc<Selected>>,
    about: Vector,
}

/// Something in place of what the run says, to see whether the nodes balance with it.
#[derive(Default)]
pub struct Trial {
    order: Option<Order>,
    /// The stress is a small strain one, whatever its name is.
    is_small: bool,
}

impl Trial {
    pub fn of(order: Order) -> Self {
        Self {
            order: Some(order),
            is_small: false,
        }
    }
}

/// Forces of one step, in the units of the stress and the mesh.
#[derive(Default)]
pub struct Found {
    force: Vector,
    moment: Vector,
    /// The longest arm of a force in the moment.
    reach: f64,
    pub check: Check,
    /// Of the plane, turned with the elements that it cuts.
    normal: Option<Vector>,
    faults: Faults,
    eroded: usize,
    /// Some chosen element has picked nodes.
    has_picked: bool,
    /// Some chosen element has both picked nodes and others.
    is_crossed: bool,
}

/// What forces on nodes, or through a plane, need of a run.
pub fn needs(inputs: &Inputs, regions: &BTreeSet<i64>, on_nodes: bool) -> Vec<Result<(), String>> {
    let stress = inputs.stress_for_forces();
    let mut all = Vec::new();
    if let Ok(stress) = &stress {
        all.push(inputs.displacement_for(stress).map(|_| ()));
    }
    all.push(stress.map(|_| ()));
    if on_nodes {
        let acceleration = inputs.acceleration();
        if inputs.analysis() == Ok(Analysis::Dynamic) {
            all.push(masses(inputs, regions, true).map(|_| ()));
        }
        all.push(acceleration.map(|_| ()));
    }
    all
}

/// Masses at the nodes from the run, for all elements only; else from the densities.
pub fn masses<'a>(
    inputs: &'a Inputs<'a>,
    regions: &BTreeSet<i64>,
    is_whole: bool,
) -> Result<Masses<'a>, String> {
    if let (true, Ok(known)) = (is_whole, inputs.field(NODAL_MASS)) {
        return Ok(Masses::Nodal(known));
    }
    for cells in &inputs.mesh.cells {
        inputs.mass_rule(cells)?;
    }
    let densities = inputs.densities(regions)?;
    let mut units = Units::default();
    for density in densities.values() {
        units.add(Kind::Density, density.unit);
    }
    let unit = densities.values().next().and_then(|density| density.unit);
    let is_same = densities.values().all(|density| density.unit == unit);
    if !is_same && !units.are_known() {
        return Err(
            "The densities of the regions have different units, and one is not named, or not \
                    known."
                .into(),
        );
    }
    let of_region = |(place, (region, density)): (usize, (i64, Constant))| {
        (region, density.value * units.relative(place, 0))
    };
    let all = densities.into_iter().enumerate().map(of_region).collect();
    Ok(Masses::ByRegion(all, unit))
}

impl Masses<'_> {
    pub fn add_to(&self, units: &mut Units) -> usize {
        match self {
            Self::Nodal(known) => units.add(Kind::Mass, known.unit),
            Self::ByRegion(_, unit) => units.add(Kind::Density, *unit),
        }
    }

    /// For the masses that follow, from the place of their unit and the factor of the lengths.
    pub fn factor(&self, units: &Units, place: usize, length: f64) -> f64 {
        match self {
            Self::Nodal(_) => units.factor(place),
            Self::ByRegion(..) => units.factor(place) * length.powi(3),
        }
    }
}

impl<'a> Basis<'a> {
    /// `is_whole` when all elements count. `regions` are those of the whole mesh.
    pub fn new(
        inputs: &'a Inputs<'a>,
        regions: &BTreeSet<i64>,
        pick: Pick,
        is_whole: bool,
    ) -> Result<Self, String> {
        Self::with(inputs, regions, pick, is_whole, true)
    }

    /// Without `takes_solver` the forces follow from the stress also where the solver has written them.
    fn with(
        inputs: &'a Inputs<'a>,
        regions: &BTreeSet<i64>,
        pick: Pick,
        is_whole: bool,
        takes_solver: bool,
    ) -> Result<Self, String> {
        let mut units = Units::default();
        let mesh_unit = units.add(Kind::Length, inputs.length_unit());
        // The forces of the solver hold what the stress does not show. They are those of all elements.
        let solver_force = match (pick, is_whole) {
            (Pick::Nodes(_), true) if takes_solver => inputs.field(INTERNAL_FORCE).ok(),
            _ => None,
        };
        let (stress, displacement, force_unit) = match &solver_force {
            Some(known) => (
                None,
                inputs.field(DISPLACEMENT).ok(),
                units.add(Kind::Force, known.unit),
            ),
            None => {
                let stress = inputs.stress_for_forces()?;
                let displacement = inputs.displacement_for(&stress)?;
                let unit = units.add(Kind::Stress, stress.known.unit);
                (Some(stress), displacement, unit)
            }
        };
        let displacement = displacement.map(|known| {
            let unit = units.add(Kind::Displacement, known.unit);
            (known, units.relative(unit, mesh_unit))
        });
        let is_on_nodes = matches!(pick, Pick::Nodes(_));
        let mut all_units = units.clone();
        let mut of_inertia = || -> Result<_, String> {
            let Some(acceleration) = inputs.acceleration()? else {
                return Ok(None);
            };
            let masses = masses(inputs, regions, is_whole || !is_on_nodes)?;
            let mass_unit = masses.add_to(&mut all_units);
            let unit = all_units.add(Kind::Acceleration, acceleration.unit);
            all_units.can_add()?;
            let length = all_units.factor(mesh_unit);
            let force = match stress {
                Some(_) => all_units.factor(force_unit) * length.powi(2),
                None => all_units.factor(force_unit),
            };
            let mass = masses.factor(&all_units, mass_unit, length);
            Ok(Some(Inertia {
                acceleration,
                masses,
                factor: mass * all_units.factor(unit) / force,
            }))
        };
        // Only a force on nodes needs masses. Elsewhere they just allow the check.
        let (inertia, can_check) = match of_inertia() {
            Ok(inertia) => (inertia, stress.is_some()),
            Err(reason) if is_on_nodes => return Err(reason),
            Err(_) => (None, false),
        };
        if is_on_nodes {
            units = all_units;
        }
        let length_factor = units.factor(mesh_unit);
        let force_factor = match stress {
            Some(_) => units.factor(force_unit) * length_factor.powi(2),
            None => units.factor(force_unit),
        };
        Ok(Self {
            inputs,
            pick,
            stress,
            solver_force,
            displacement,
            inertia,
            can_check,
            units,
            force_factor,
            length_factor,
        })
    }

    /// The fields that a step must have.
    pub fn fields(&self) -> Vec<&'a str> {
        let mut all: Vec<_> = self.stress.iter().map(|stress| stress.known.name).collect();
        all.extend(self.solver_force.iter().map(|known| known.name));
        all.extend(self.displacement.iter().map(|(known, _)| known.name));
        // Elsewhere a step without them only has no check.
        if matches!(self.pick, Pick::Nodes(_)) {
            all.extend(self.inertia_fields());
        }
        all
    }

    /// The same, and those with which the result is compared.
    pub fn reads(&self) -> Vec<&'a str> {
        let mut all = self.fields();
        let other = match self.solver_force {
            Some(_) => STRESS,
            None => INTERNAL_FORCE,
        };
        all.extend(self.inputs.field(other).ok().map(|known| known.name));
        all
    }

    fn inertia_fields(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.inertia.iter().flat_map(|inertia| {
            let mass = match &inertia.masses {
                Masses::Nodal(known) => Some(known.name),
                Masses::ByRegion(..) => None,
            };
            std::iter::once(inertia.acceleration.name).chain(mass)
        })
    }

    fn has_inertia(&self, step: u64) -> bool {
        let results = self.inputs.results;
        let is_there =
            |name| (results.field(step, name)).is_ok_and(|f| results.check(&f.values).is_ok());
        self.inertia_fields().all(is_there)
    }
}

impl<'a> Work<'a> {
    pub fn new(
        inputs: &'a Inputs<'a>,
        chosen: &Chosen,
        pick: Pick,
        job: &Job<'a>,
    ) -> Result<Self, String> {
        Self::with(inputs, chosen, pick, job, true)
    }

    fn with(
        inputs: &'a Inputs<'a>,
        chosen: &Chosen,
        pick: Pick,
        job: &Job<'a>,
        takes_solver: bool,
    ) -> Result<Self, String> {
        let loader = Loader::new(inputs.results, inputs.mesh, job.is_stopped);
        let is_whole = chosen.elements.is_none();
        let basis = Basis::with(inputs, &loader.regions(None)?, pick, is_whole, takes_solver)?;
        let places = loader.vectors(&inputs.mesh.points)?;
        let (is_picked, about) = picked(pick, chosen, &places)?;
        let outline = match basis.can_check {
            true => Some(Outline::find(inputs.run, inputs.mesh)?),
            false => None,
        };
        Ok(Self {
            basis,
            inputs,
            loader,
            pick,
            places,
            outline,
            is_picked,
            is_part: chosen.elements.clone(),
            about,
        })
    }

    fn vectors(&self, step: u64, known: &Known) -> Result<Vec<Vector>, String> {
        let field = self.inputs.results.field(step, known.name)?;
        self.loader.vectors(&field.values)
    }

    pub fn at_step(&self, step: u64, trial: &Trial) -> Result<(Found, Nodal), String> {
        let mut moved = self.places.clone();
        if let Some((known, factor)) = &self.basis.displacement {
            let displacement = self.vectors(step, known)?;
            (moved.par_iter_mut().zip(&displacement))
                .for_each(|(place, by)| *place = plus(*place, times(*factor, *by)));
        }
        let mut nodal = Nodal::new(self.places.len());
        let mut found = Found::default();
        if let Some(stress) = &self.basis.stress {
            self.add_stress(step, stress, trial, &moved, &mut nodal, &mut found)?;
        }
        if let Some(known) = &self.basis.solver_force {
            for (node, force) in self.vectors(step, known)?.into_iter().enumerate() {
                if self.is_picked[node] {
                    found.add(force, minus(moved[node], self.about));
                }
            }
            (found.has_picked, found.is_crossed) = (true, true);
        }
        if self.basis.has_inertia(step) {
            if let Some(inertia) = &self.basis.inertia {
                self.add_inertia(step, inertia, &moved, &mut nodal, &mut found)?;
            }
            found.check = self.check(self.shape(&moved, trial), &nodal);
        }
        Ok((found, nodal))
    }

    /// The forces that the solver has written at the picked nodes, in the units of the table. `None` in a
    /// step without them.
    fn solver_force(
        &self,
        known: &Known,
        factor: f64,
        step: u64,
    ) -> Result<Option<Vector>, String> {
        let results = self.inputs.results;
        let is_there = (results.field(step, known.name))
            .is_ok_and(|field| results.check(&field.values).is_ok());
        if !is_there {
            return Ok(None);
        }
        let all = self.vectors(step, known)?;
        let own = all.iter().zip(&self.is_picked).filter(|(_, is)| **is);
        Ok(Some(own.fold([0.; 3], |sum, (force, _)| {
            plus(sum, times(factor, *force))
        })))
    }

    /// The forces of the table beside those that the solver has written.
    fn beside_solver(
        &self,
        chosen: &Chosen,
        rows: &[(u64, Found)],
        job: &Job<'a>,
        notes: &mut Notes,
    ) -> Result<Vec<Pair>, String> {
        let results = self.inputs.results;
        let mut pairs = Vec::new();
        // The solver has forces of all elements only.
        if self.is_part.is_some() {
            return Ok(pairs);
        }
        let scale = self.basis.force_factor;
        let unit = self.basis.units.name("N");
        let most = rows.iter().map(|(_, row)| scale * length(row.force));
        let most = most.filter(|x| x.is_finite()).fold(0., f64::max);
        let of_axes = |what: &str, both: Vec<(u64, Vector, Vector)>| -> Vec<Pair> {
            let of_axis = |(axis, name): (usize, &str)| Pair {
                name: format!("{what}, {name}"),
                unit: unit.clone(),
                rows: (both.iter())
                    .map(|(step, a, b)| (*step, a[axis], b[axis]))
                    .collect(),
                most: Some(most),
                why: WHAT_FORCES.into(),
                is_same: true,
            };
            ["x", "y", "z"]
                .into_iter()
                .enumerate()
                .map(of_axis)
                .collect()
        };
        if self.basis.solver_force.is_some() {
            if let Ok(own) = Self::with(self.inputs, chosen, self.pick, job, false) {
                if own.basis.units.are_known() == self.basis.units.are_known() {
                    let mut both = Vec::new();
                    for (step, row) in rows {
                        let fields = own.basis.fields();
                        let is_there = |name: &&str| {
                            (results.field(*step, name))
                                .is_ok_and(|field| results.check(&field.values).is_ok())
                        };
                        if fields.iter().all(is_there) {
                            let (found, _) = own.at_step(*step, &Trial::default())?;
                            let found = times(own.basis.force_factor, found.force);
                            both.push((*step, found, times(scale, row.force)));
                        }
                    }
                    let what = OF_STRESS;
                    pairs.extend(of_axes(what, both));
                }
            }
        } else if let Ok(known) = self.inputs.field(INTERNAL_FORCE) {
            let factor = units::in_si(Kind::Force, known.unit.unwrap_or_default());
            if factor.is_some() == self.basis.units.are_known() {
                let mut both = Vec::new();
                for (step, row) in rows {
                    if let Some(force) = self.solver_force(&known, factor.unwrap_or(1.), *step)? {
                        both.push((*step, times(scale, row.force), force));
                    }
                }
                let what = "force from the stress and nodal forces of the solver on that side";
                pairs.extend(of_axes(what, both));
            }
        }
        if !results.has_table(REACTIONS) {
            return Ok(pairs);
        }
        let factor = self.inputs.unit_of_table(Kind::Force);
        let factor = factor.and_then(|unit| units::in_si(Kind::Force, unit));
        if factor.is_some() != self.basis.units.are_known() {
            notes.add(NO_UNIT_OF_TABLE);
            return Ok(pairs);
        }
        let factor = factor.unwrap_or(1.);
        let table = Table::read(results, REACTIONS)?;
        let force_of = |force: &[&[f64]; 3], step: u64| {
            let step = results.steps.iter().find(|one| one.step == step)?;
            let row = table.row_of(step)?;
            Some(times(factor, force.map(|own| own[row])))
        };
        for set in solver_tables::sets(results) {
            let (Some(array), Some(force)) = (
                self.inputs.mesh.node_sets.get(&set),
                solver_tables::force_in(&table, &set),
            ) else {
                continue;
            };
            let nodes = results.whole_numbers(array, 1, 1, self.places.len())?;
            let count = nodes
                .iter()
                .filter(|node| self.is_picked[**node as usize])
                .count();
            let all = |row: &(u64, Found)| Some((row.0, force_of(&force, row.0)?));
            match self.pick {
                Pick::Nodes(_) => {
                    let own: BTreeSet<_> = nodes.iter().collect();
                    let picked = self.is_picked.iter().filter(|is| **is).count();
                    if count != nodes.len() || own.len() != picked {
                        continue;
                    }
                    let both = rows.iter().filter_map(|row| {
                        let (step, force) = all(row)?;
                        Some((step, times(scale, row.1.force), force))
                    });
                    let what = format!("force on the node set {set:?} and that of its supports");
                    pairs.extend(of_axes(&what, both.collect()).into_iter().map(|pair| Pair {
                        why: format!("{OF_SUPPORTS} {WHAT_FORCES}"),
                        is_same: false,
                        ..pair
                    }));
                }
                // In a static run the section holds what acts on the body on one side of it.
                Pick::Plane { normal, .. }
                    if self.inputs.analysis() == Ok(Analysis::Static)
                        && (count == 0 || count == nodes.len()) =>
                {
                    let sign = if count == 0 { -1. } else { 1. };
                    let both = rows.iter().filter_map(|row| {
                        let (step, force) = all(row)?;
                        let normal =
                            (row.1.normal).unwrap_or_else(|| times(1. / length(normal), normal));
                        let own = scale * dot(row.1.force, normal);
                        Some((step, own, sign * dot(force, normal)))
                    });
                    let both: Vec<_> = both.collect();
                    // A support that does not act along the normal says nothing about this force.
                    if solver_tables::greatest(both.iter().map(|(_, _, force)| force)) < 1e-3 * most
                    {
                        continue;
                    }
                    pairs.push(Pair {
                        name: format!("normal force and the solver's force on the node set {set:?}"),
                        unit: unit.clone(),
                        rows: both,
                        most: Some(most),
                        why: "They are the same only when nothing else acts along the normal on that \
                              side of the plane."
                            .into(),
                        is_same: false,
                    });
                }
                _ => {}
            }
        }
        Ok(pairs)
    }

    /// The other orders of the integration points that the elements can have.
    pub fn orders(&self) -> Result<Orders, String> {
        Orders::new(self.inputs, self.basis.stress.as_ref())
    }

    pub fn can_check(&self) -> bool {
        self.outline.is_some()
    }

    /// The body to which the stress belongs.
    fn shape<'b>(&'b self, moved: &'b [Vector], trial: &Trial) -> &'b [Vector] {
        match self.basis.stress.map(|stress| stress.measure) {
            Some(Measure::Cauchy) if !trial.is_small => moved,
            _ => &self.places,
        }
    }

    fn check(&self, shape: &[Vector], nodal: &Nodal) -> Check {
        let is_on_nodes = matches!(self.pick, Pick::Nodes(_));
        self.outline.as_ref().map_or(Check::Impossible, |outline| {
            nodal.left(outline, shape, |node| is_on_nodes && self.is_picked[node])
        })
    }

    /// The same for a step whose forces of the elements are in `nodal` already.
    pub fn check_elements(
        &self,
        step: u64,
        shape: &[Vector],
        nodal: &mut Nodal,
    ) -> Result<Check, String> {
        if !self.basis.has_inertia(step) {
            return Ok(Check::Impossible);
        }
        if let Some(inertia) = &self.basis.inertia {
            self.add_inertia(step, inertia, shape, nodal, &mut Found::default())?;
        }
        Ok(self.check(shape, nodal))
    }

    fn is_part(&self, element: u32) -> bool {
        (self.is_part.as_ref()).is_none_or(|all| all.marks[element as usize])
    }

    fn add_stress(
        &self,
        step: u64,
        stress: &Stress,
        trial: &Trial,
        moved: &[Vector],
        nodal: &mut Nodal,
        found: &mut Found,
    ) -> Result<(), String> {
        let field = self.inputs.results.field(step, stress.known.name)?;
        let mut section: Vec<u32> = Vec::new();
        let mut body = Body {
            places: self.shape(moved, trial).to_vec(),
            groups: Vec::new(),
        };
        let rule_of = |cells: &_| Order::rule(trial.order, self.inputs, cells, stress.points);
        let take = |body: &Body, rows: &Rows| {
            let (group, rows) = (&body.groups[0], &rows.fields[0]);
            let all = in_shares(group, |share| {
                of_elements(body, &self.places, group, share, rows, &stress.places)
            });
            all.iter().for_each(|share| found.faults.add(share.faults));
            let forces = all.iter().flat_map(|share| &share.forces);
            let areas = all.iter().flat_map(|share| &share.areas);
            let count = group.element.nodes.len();
            let mut given = group.nodes.iter().zip(forces.zip(areas));
            for (number, nodes) in group.numbers.iter().zip(group.nodes.chunks_exact(count)) {
                let is_part = self.is_part(*number);
                let mut picked = 0;
                for (node, (force, area)) in given.by_ref().take(count) {
                    let node = *node as usize;
                    nodal.add(node, *force, *area);
                    if self.is_picked[node] && is_part {
                        picked += 1;
                        found.add(*force, minus(moved[node], self.about));
                    }
                }
                found.has_picked |= picked > 0;
                if (1..count).contains(&picked) {
                    found.is_crossed = true;
                    section.extend(nodes);
                }
            }
            Ok(())
        };
        found.eroded =
            (self.loader).for_each_block(&mut body, None, Some(step), &[field], &rule_of, take)?;
        if let (Pick::Plane { normal, about, .. }, Some(_)) = (self.pick, &self.basis.displacement)
        {
            let new = moved_plane(&section, &self.places, moved, self.about, normal);
            if let (Some([point, _]), None) = (new, about) {
                let arm = minus(self.about, point);
                found.moment = plus(found.moment, cross(arm, found.force));
            }
            found.normal = new.map(|[_, normal]| normal);
        }
        Ok(())
    }

    fn add_inertia(
        &self,
        step: u64,
        inertia: &Inertia,
        moved: &[Vector],
        nodal: &mut Nodal,
        found: &mut Found,
    ) -> Result<(), String> {
        let acceleration = self.vectors(step, &inertia.acceleration)?;
        // The elements that a plane cuts pass the same force whatever the masses at their nodes do.
        let is_on_nodes = matches!(self.pick, Pick::Nodes(_));
        let mut add = |node: usize, mass: f64, is_part: bool| {
            let force = times(inertia.factor * mass, acceleration[node]);
            nodal.add(node, force, [0.; 3]);
            if is_on_nodes && is_part && self.is_picked[node] {
                found.add(force, minus(moved[node], self.about));
            }
        };
        match &inertia.masses {
            Masses::Nodal(known) => {
                let field = self.inputs.results.field(step, known.name)?;
                let masses = self.loader.numbers(&field.values)?;
                (masses.iter().enumerate()).for_each(|(node, mass)| add(node, *mass, true));
                Ok(())
            }
            Masses::ByRegion(densities, _) => {
                let mut body = Body {
                    places: self.places.clone(),
                    groups: Vec::new(),
                };
                let add = |element, _, node, mass| add(node, mass, self.is_part(element));
                for_each_mass(
                    self.inputs,
                    &self.loader,
                    &mut body,
                    None,
                    step,
                    densities,
                    add,
                )
            }
        }
    }

    /// A sentence about the name of the stress, when nodes that do not balance would do so with another
    /// one. The numbers stay as they are: only somebody who knows the run can say what is right.
    pub fn hint(&self, checks: &[(u64, Check)]) -> Option<String> {
        let is_cauchy = (self.basis.stress).is_some_and(|s| s.measure == Measure::Cauchy);
        let failed = checks.iter();
        let failed = failed.filter_map(|(step, check)| Some((*step, check.failed_with()?)));
        let (step, _) = failed
            .filter(|_| is_cauchy)
            .max_by(|(_, a), (_, b)| a.total_cmp(b))?;
        let trial = Trial {
            is_small: true,
            ..Trial::default()
        };
        // This is only an advice, so a stop or a file that is gone does not take the numbers away.
        let left = self.at_step(step, &trial).ok()?.0.check.left()?;
        left.is_small().then(|| {
            format!(
                "In step {step} the nodes balance when the stress is taken as small strain, on the \
                 undeformed body. If the run does not follow the deformation of the body, its stress is \
                 not the Cauchy one that it is named. Then say \"small strain\"."
            )
        })
    }

    /// A sum that is zero whatever the stress says nothing.
    fn check_choice(&self, found: &Found) -> Result<(), String> {
        let is_plane = matches!(self.pick, Pick::Plane { .. });
        let problem = match (is_plane, found.has_picked, found.is_crossed) {
            (true, _, false) => "The plane does not cut the chosen elements.",
            (false, false, _) => "None of the chosen nodes belongs to the chosen elements.",
            (false, true, false) if self.basis.inertia.is_none() => {
                "All nodes of the chosen elements are chosen. Their forces add up to zero, whatever \
                 the stress is. Choose the nodes of one support, or fewer elements."
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    /// Say in a table how far nodes without a load confirm the stress. `what` are the numbers of the table.
    pub fn tell(
        &self,
        checks: &[(u64, Check)],
        orders: &Orders,
        what: &str,
        series: &mut Series,
        notes: &mut Notes,
    ) -> Status {
        let (status, why) = judge(checks, notes);
        series.explain(why);
        if let Some(hint) = self.hint(checks) {
            series.explain(hint);
        }
        if status != Status::Balanced && self.inputs.may_be_f_bar() && self.basis.stress.is_some() {
            series.explain(F_BAR);
        }
        match orders.tell(status, what, series) {
            true => status.max(Status::Estimate),
            false => status,
        }
    }

    fn add_notes(&self, rows: &[(u64, Found)], notes: &mut Notes) {
        let [x, y, z] = self.about;
        let is_moved = matches!(self.pick, Pick::Plane { about: None, .. })
            && self.basis.displacement.is_some();
        let about = match is_moved {
            true => format!(
                "The moment is about the point that is at ({x}, {y}, {z}) in the units of the mesh before \
                 the displacement, and moves with the elements that the plane cuts."
            ),
            false => format!("The moment is about ({x}, {y}, {z}) in the units of the mesh."),
        };
        notes.add(match self.pick {
            Pick::Plane { .. } => format!(
                "The force is that of the part to which the normal points on the other part, so \
                 tension is positive. The plane cuts the body before any displacement; nodes in it \
                 belong to the other part. {about}"
            ),
            _ => format!(
                "The force is that from outside on the chosen nodes: of a support on the body, or a \
                 load. The force of the body on the support is the opposite. Weight, other body forces \
                 and pressure that act on the chosen nodes themselves are part of it, so the force of \
                 a support is this less those. {about}"
            ),
        });
        if matches!(self.pick, Pick::Plane { .. }) && self.basis.displacement.is_some() {
            notes.add(
                "Normal force, shear force, torsion and bending follow the plane as it turns with the \
                 elements that it cuts. The components along x, y and z do not turn.",
            );
        }
        notes.add(match self.basis.stress.map(|stress| stress.measure) {
            Some(measure) => format!("The forces follow from the {}.", measure.words()),
            None => "The forces are those that the run has written.".into(),
        });
        if self
            .basis
            .stress
            .is_some_and(|stress| self.inputs.may_have_hourglass_forces(&stress))
        {
            notes.add(HOURGLASS);
        }
        if self.basis.stress.is_some() {
            notes.add(
                "Contact, cohesive and damping forces between the chosen elements are not in the \
                 stress, so not in these forces.",
            );
        }
        if self.basis.inertia.is_some() && matches!(self.pick, Pick::Nodes(_)) {
            notes.add("Mass times acceleration is part of the force.");
            let masses = self.basis.inertia.as_ref().map(|inertia| &inertia.masses);
            if matches!(masses, Some(Masses::ByRegion(..))) {
                (self.inputs.assumed_of_mass().into_iter()).for_each(|note| notes.add(note));
            }
        }
        let is_plane = matches!(self.pick, Pick::Plane { .. });
        if is_plane && self.inputs.analysis() != Ok(Analysis::Static) {
            notes.add(
                "The force is that within the elements that the plane cuts. Where mass is \
                 accelerated, the force changes from one row of elements to the next.",
            );
        }
        let eroded = rows.iter().map(|(_, row)| row.eroded).max();
        if let Some(count @ 1..) = eroded {
            notes.add(format!(
                "Eroded elements take no part, up to {count} in a step."
            ));
        }
        Faults::note(rows.iter().map(|(step, row)| (*step, row.faults)), notes);
        let is_number = |row: &Found| {
            let mut all = row.force.iter().chain(&row.moment);
            all.all(|x| x.is_finite())
        };
        let without = rows.iter().filter(|(_, row)| !is_number(row));
        let without: Vec<u64> = without.map(|(step, _)| *step).collect();
        if !without.is_empty() {
            notes.add(format!(
                "There is no force in {}, because a field has values there that are not numbers.",
                listed(&without)
            ));
        }
    }

    fn columns(&self) -> Vec<Column> {
        let units = &self.basis.units;
        let (force, moment) = (units.name("N"), units.name("N m"));
        let of = |names: &[&str], unit: &Option<String>| -> Vec<Column> {
            let columns = names.iter().map(|name| Column::new(*name, unit.clone()));
            columns.collect()
        };
        let mut all = Vec::new();
        if matches!(self.pick, Pick::Plane { .. }) {
            let names = ["normal force, tension positive", "shear force, size"];
            let drawn = of(&names, &force).into_iter();
            all.extend(drawn.map(|column| column.drawn(true)));
            let names = ["bending moment, size", "torsion, about the normal"];
            all.extend(of(&names, &moment));
        }
        let names = ["x", "y", "z"].map(|axis| format!("force on the body, {axis}"));
        let is_drawn = matches!(self.pick, Pick::Nodes(_));
        all.extend(names.map(|name| Column::new(name, force.clone()).drawn(is_drawn)));
        all.push(Column::new("force on the body, size", force.clone()));
        let names = ["x", "y", "z"].map(|axis| format!("moment on the body, {axis}"));
        all.extend(names.map(|name| Column::new(name, moment.clone())));
        all.push(Column::new("moment on the body, size", moment));
        if self.can_check() {
            let name = "force left at nodes without a load: three quarters have less";
            all.push(Column::new(name, force));
            let name = "the same, as a part of the forces of the elements there";
            all.push(Column::new(name, Some(String::new())));
        }
        all
    }

    /// A number for each of the columns.
    fn row(&self, found: &Found) -> Vec<f64> {
        let factor = self.basis.force_factor;
        let force = times(factor, found.force);
        let moment = times(factor * self.basis.length_factor, found.moment);
        let mut all = Vec::new();
        if let Pick::Plane { normal, .. } = self.pick {
            let normal = found
                .normal
                .unwrap_or_else(|| times(1. / length(normal), normal));
            let along = |a: Vector| dot(a, normal);
            let across = |a: Vector| length(minus(a, times(along(a), normal)));
            all.extend([along(force), across(force), across(moment), along(moment)]);
        }
        for vector in [force, moment] {
            all.extend(vector);
            all.push(length(vector));
        }
        if self.can_check() {
            let left = found.check.left();
            all.push(left.map_or(f64::NAN, |left| factor * left.force));
            all.push(left.map_or(f64::NAN, |left| left.ratio));
        }
        all
    }
}

/// Looks in each step whether nodes without a load keep a force, for numbers that follow from the same
/// stress.
pub struct Balance<'a> {
    /// `None` where the run does not allow it.
    work: Option<Work<'a>>,
    orders: Orders,
    /// With the step.
    checks: Vec<(u64, Check)>,
}

impl<'a> Balance<'a> {
    pub fn new(inputs: &'a Inputs<'a>, job: &Job<'a>) -> Result<Self, String> {
        let work = Work::new(inputs, &Chosen::default(), Pick::Nothing, job)?;
        let work = Some(work).filter(Work::can_check);
        let orders = work.as_ref().map(Work::orders).transpose()?;
        Ok(Self {
            work,
            orders: orders.unwrap_or_default(),
            checks: Vec::new(),
        })
    }

    /// Steps that were looked at.
    pub fn count(&self) -> usize {
        self.checks.len()
    }

    /// The error is the reason why there is no `what` in any step.
    pub fn look(&mut self, step: u64, what: &str) -> Result<(), String> {
        let mut check = Check::Impossible;
        if let Some(work) = &self.work {
            let (found, nodal) = work.at_step(step, &Trial::default())?;
            let better = self
                .orders
                .look(work, step, found.check, |_, other| nodal.apart(other))?;
            if let Some(order) = better {
                return Err(other_order(order, what));
            }
            check = found.check;
        }
        self.checks.push((step, check));
        Ok(())
    }

    /// See [`Work::tell`].
    pub fn tell(&self, what: &str, series: &mut Series, notes: &mut Notes) -> Status {
        if let Some(work) = &self.work {
            return work.tell(&self.checks, &self.orders, what, series, notes);
        }
        series.explain(
            "It could not be checked whether nodes without a load keep a force, because masses or \
             accelerations are not known everywhere.",
        );
        Status::Unchecked
    }
}

/// Why there is no number, when nodes without a load are in balance only with another order.
pub fn other_order(order: &str, what: &str) -> String {
    format!(
        "Nodes without a load keep a force. With the integration points in the order {order:?} they do \
         not. There is no {what} until the run, or you, name the order."
    )
}

const OF_STRESS: &str = "force from the stress and nodal forces of the solver";
const WHAT_FORCES: &str =
    "The forces of the solver also hold what the stress does not show: cohesive \
    forces, hourglass control, and forces of elements that erode in that step.";
pub const NO_UNIT_OF_TABLE: &str =
    "The tables of the solver are not compared: their units are not named, \
    and those of the other numbers are, or the other way round.";
pub const F_BAR: &str = "The run does not say whether its elements are of the F-bar kind. If they \
    are, forces and work from the stress are wrong.";
pub const HOURGLASS: &str = "The elements have one integration point. If they have forces against \
    hourglass shapes, these are missing: the run does not say.";
/// Where a plane is after the elements that it cuts have moved: a point and the normal. They follow the
/// linear map that is nearest to the ways of the nodes of these elements. `None` without elements.
fn moved_plane(
    nodes: &[u32],
    places: &[Vector],
    moved: &[Vector],
    point: Vector,
    normal: Vector,
) -> Option<[Vector; 2]> {
    if nodes.is_empty() {
        return None;
    }
    let of = |all: &[Vector]| mean(nodes.iter().map(|node| all[*node as usize]));
    let (middle, new_middle) = (of(places), of(moved));
    let (mut own, mut both) = ([[0.; 3]; 3], [[0.; 3]; 3]);
    for node in nodes {
        let from = minus(places[*node as usize], middle);
        let to = minus(moved[*node as usize], new_middle);
        for i in 0..3 {
            own[i] = plus(own[i], times(from[i], from));
            both[i] = plus(both[i], times(to[i], from));
        }
    }
    let on = |rows: &[Vector; 3], a: Vector| rows.map(|row| dot(row, a));
    let cofactors = |[a, b, c]: [Vector; 3]| [cross(b, c), cross(c, a), cross(a, b)];
    // `own` is symmetric, so its inverse is that of its cofactors over the determinant. The map is
    // `both` times this inverse, and a normal turns with the cofactors of the map.
    let inverse = cofactors(own);
    let determinant = dot(own[0], inverse[0]);
    let way = times(1. / determinant, on(&inverse, minus(point, middle)));
    let point = plus(new_middle, on(&both, way));
    let normal = on(&cofactors(both), on(&own, normal));
    let normal = times(1. / length(normal), normal);
    let is_there = [point, normal].iter().flatten().all(|x| x.is_finite());
    is_there.then_some([point, normal])
}

impl Found {
    fn add(&mut self, force: Vector, arm: Vector) {
        self.force = plus(self.force, force);
        self.moment = plus(self.moment, cross(arm, force));
        self.reach = self.reach.max(length(arm));
    }

    /// By which part the force or the moment is another one. `None` when both are the same, or when
    /// they differ only as sums that should be zero do.
    fn apart(&self, other: &Self) -> Option<f64> {
        let most = self.check.left()?.most;
        let of = |a: Vector, b: Vector, tiny: f64| {
            let way = length(minus(a, b));
            let part = way / length(a).max(length(b));
            Some(part).filter(|part| way > 1e-4 * tiny && *part > SAME)
        };
        let force = of(self.force, other.force, most);
        let moment = of(self.moment, other.moment, most * self.reach);
        force.into_iter().chain(moment).reduce(f64::max)
    }
}

/// The nodes whose forces are summed, and the point of the moment.
fn picked(pick: Pick, chosen: &Chosen, places: &[Vector]) -> Result<(Vec<bool>, Vector), String> {
    match pick {
        Pick::Nothing => Ok((vec![false; places.len()], [0.; 3])),
        Pick::Nodes(about) => {
            let nodes = chosen.nodes.as_ref().ok_or("No nodes are chosen.")?;
            let own = places.iter().zip(&nodes.marks).filter(|(_, is_in)| **is_in);
            let about = about.unwrap_or_else(|| mean(own.map(|(place, _)| *place)));
            Ok((nodes.marks.clone(), about))
        }
        Pick::Plane {
            point,
            normal,
            about,
        } => {
            let size = length(normal);
            if !size.is_normal() || !point.iter().all(|x| x.is_finite()) {
                return Err("The plane needs a point and a direction.".into());
            }
            let ways = places.iter().map(|place| minus(*place, point));
            let far = ways.clone().map(length).fold(0., f64::max);
            // A node that is off the plane by rounding only counts as in it.
            let is_beyond = |way| dot(way, normal) > 1e-6 * far * size;
            Ok((ways.map(is_beyond).collect(), about.unwrap_or(point)))
        }
    }
}

pub fn series(
    inputs: &Inputs,
    chosen: &Chosen,
    pick: Pick,
    steps: &[&Step],
    job: &Job,
) -> Result<Series, String> {
    let work = Work::new(inputs, chosen, pick, job)?;
    let mut series = Series::new(title(pick, chosen), work.columns());
    let known = complete(inputs.results, steps, &work.basis.fields(), &mut series)?;
    let is_moved = work.basis.displacement.is_some();
    let lengths = fits::lengths(inputs, &work.loader, &known, is_moved)?;
    let mut rows: Vec<(u64, Found)> = Vec::new();
    let mut orders = work.orders()?;
    let of_step = |step: &Step| {
        let step = step.step;
        if !known.contains(&step) {
            return Ok(Some(Vec::new()));
        }
        let found = work.at_step(step, &Trial::default());
        let (found, _) = found.map_err(Problem::All)?;
        if rows.is_empty() {
            work.check_choice(&found).map_err(Problem::All)?;
        }
        let better = orders.look(&work, step, found.check, |other, _| found.apart(other));
        if let Some(order) = better.map_err(Problem::All)? {
            return Err(Problem::All(other_order(order, "force")));
        }
        let row = work.row(&found);
        rows.push((step, found));
        Ok(Some(row))
    };
    let mut series = over_some(
        inputs.results,
        steps,
        series,
        job.is_stopped,
        job.tell,
        of_step,
    )?;
    let mut notes = Notes::default();
    work.add_notes(&rows, &mut notes);
    let checks: Vec<_> = rows.iter().map(|(step, row)| (*step, row.check)).collect();
    let mut left = Vec::new();
    match work.beside_solver(chosen, &rows, job, &mut notes) {
        Ok(pairs) => {
            left = not_compared(&rows, &pairs);
            solver_tables::compare(&mut series, pairs);
        }
        Err(reason) => notes.add(format!("Not all is compared with the solver. {reason}")),
    }
    // Forces of the solver itself need no balance when the stress gives the same.
    let mut parts = series.compared.iter();
    let part = parts.try_fold(None::<f64>, |most, one| {
        match one.name.starts_with(OF_STRESS) {
            true => Some(Some(most.unwrap_or(0.).max(one.part?))),
            false => Some(most),
        }
    });
    let part = part.flatten();
    let part = part.filter(|part| *part <= SMALL && work.basis.solver_force.is_some());
    if let (Some(_), false) = (part, left.is_empty()) {
        series.explain(format!(
            "The stress gives the same forces as the solver has written in the other steps, but in {} there \
             is nothing to compare with.",
            listed(&left)
        ));
    }
    let mut status = match part {
        Some(part) if left.is_empty() => {
            series.explain(format!(
                "The stress gives the same forces as the solver has written, up to {part:.0e} of the \
                 greatest one."
            ));
            Status::Checked
        }
        _ => work.tell(&checks, &orders, "force or moment", &mut series, &mut notes),
    };
    status = status.max(lengths.tell(&mut series));
    if work.basis.units.are_mixed() {
        series.explain(MIXED);
    }
    let stated = inputs.stated(|key| match key {
        ACCELERATION | NODAL_MASS | "density" => inputs.analysis() == Ok(Analysis::Dynamic),
        key => matches!(key, STRESS | DISPLACEMENT | INTERNAL_FORCE),
    });
    if let Some(stated) = stated {
        series.explain(stated);
    }
    work.basis.units.note("Forces and moments", &mut notes);
    series.add_notes(notes);
    (series.columns.iter_mut()).for_each(|column| column.status = Some(status));
    Ok(series.finish())
}

/// The steps with a force that is not compared with that of the stress.
fn not_compared(rows: &[(u64, Found)], pairs: &[Pair]) -> Vec<u64> {
    let of_stress = |pair: &&Pair| pair.name.starts_with(OF_STRESS);
    let is_there = |step: u64, pair: &Pair| {
        let mut rows = pair.rows.iter();
        rows.any(|(own, a, b)| *own == step && a.is_finite() && b.is_finite())
    };
    let steps = rows
        .iter()
        .filter(|(_, row)| row.force.iter().all(|x| x.is_finite()));
    let steps = steps.map(|(step, _)| *step);
    let is_left = |step: &u64| !(pairs.iter().filter(of_stress)).all(|pair| is_there(*step, pair));
    steps.filter(is_left).collect()
}

fn title(pick: Pick, chosen: &Chosen) -> String {
    let part = chosen.elements.as_ref();
    let part = part.map(|part| format!(", in {}", part.words()));
    let of = match pick {
        Pick::Plane { point, normal, .. } => {
            let ([a, b, c], [x, y, z]) = (normal, point);
            format!("through the plane across ({a}, {b}, {c}) at ({x}, {y}, {z})")
        }
        _ => (chosen.nodes.as_ref())
            .map(|nodes| format!("on {}", nodes.words()))
            .unwrap_or_default(),
    };
    format!("force {of}{}", part.unwrap_or_default())
}
