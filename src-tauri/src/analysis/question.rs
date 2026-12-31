//! What the window asks about forces, energies, sharp cracks and the error of the mesh: over which nodes and elements, and
//! what the user says that the run does not.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

use super::asks::{asks, corrections, units_of_table, Ask};
use super::body::Vector;
use super::forces::{Basis, Pick};
use super::inputs::{Inputs, Measure};
use super::job::{chosen, Job};
use super::load::Loader;
use super::selection::{Kind, Selected, Selection};
use super::series::{Notes, Series};
use super::values::length_of;
use super::{energies, far_crack, forces, mesh_error, sharp_crack, solver_tables, units};
use crate::view::facts::{Analysis, Deformation, Formulation, Material};
use crate::view::index::Shape;
use crate::view::open::Opened;

/// Which field of the run is a quantity.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct GivenField {
    pub name: String,
    pub unit: Option<String>,
    pub measure: Option<String>,
}

/// What the user says about the run. It goes before what the index says.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Given {
    /// By quantity, as `displacement`.
    pub fields: HashMap<String, GivenField>,
    /// Only the constants that are named here replace those of the index.
    pub materials: Vec<Material>,
    pub analysis: Option<Analysis>,
    pub formulation: Option<Formulation>,
    /// For the elements whose order the run does not name in a way that Studio knows.
    pub point_order: Option<String>,
    /// In place of the order that the run names, for all elements that can have it.
    pub corrected_order: Option<String>,
    pub length_unit: Option<String>,
    /// For everything whose unit neither the run nor another answer names, see [`units::systems`].
    pub units: Option<String>,
}

impl Given {
    /// Only the units, and what is said about one field.
    pub fn of_field(&self, name: &str) -> Self {
        let fields = self.fields.iter().filter(|(_, field)| field.name == name);
        Self {
            fields: fields
                .map(|(key, field)| (key.clone(), field.clone()))
                .collect(),
            length_unit: self.length_unit.clone(),
            units: self.units.clone(),
            ..Self::default()
        }
    }

    /// All that the user has said, in one sentence for the table. `is_used` leaves out quantities, and
    /// constants by their names in [`Material`]. An answer that the run contradicts is marked.
    pub(crate) fn stated(&self, run: &Opened, is_used: impl Fn(&str) -> bool) -> Option<String> {
        let results = &run.results;
        let mesh = match &results.shape {
            Shape::Mesh(mesh) => Some(mesh),
            Shape::Grid(_) => None,
        };
        let although = |own: Option<String>| {
            own.map(|own| format!(", although the run says {own}"))
                .unwrap_or_default()
        };
        let mut all: Vec<String> = Vec::new();
        let mut fields: Vec<_> = self.fields.iter().filter(|(key, _)| is_used(key)).collect();
        fields.sort_unstable_by_key(|(quantity, _)| *quantity);
        for (quantity, field) in fields {
            let mut words = format!("the {} is {:?}", quantity.replace('_', " "), field.name);
            words.extend(field.measure.iter().map(|measure| format!(", {measure}")));
            let measure = field.measure.as_deref().and_then(Measure::read);
            let own = match (results.deformation, measure) {
                (Some(Deformation::Large), Some(Measure::SmallStrain)) => Some("large"),
                (Some(Deformation::Small), Some(Measure::Cauchy | Measure::FirstPiola)) => {
                    Some("small")
                }
                _ => None,
            };
            words.push_str(&although(
                own.map(|own| format!("that the deformation is {own}")),
            ));
            words.extend(field.unit.iter().map(|unit| format!(", in {unit}")));
            all.push(words);
        }
        if let Some(analysis) = self.analysis {
            let words = |analysis| match analysis {
                Analysis::Static => "static",
                Analysis::Dynamic => "dynamic",
            };
            let own = results.analysis.as_ref().and_then(|own| own.as_ref().ok());
            let own = own.filter(|own| **own != analysis).map(|own| words(*own));
            let own = although(own.map(String::from));
            all.push(format!("the run is {}{own}", words(analysis)));
        }
        if let Some(units) = self.units.as_ref().filter(|units| *units != units::EACH) {
            all.push(format!("the run uses {units}"));
        }
        let unit = self.length_unit.iter();
        all.extend(unit.map(|unit| format!("the mesh is in {unit}")));
        let orders = self.point_order.iter().chain(&self.corrected_order);
        all.extend(
            orders.map(|order| format!("the integration points are in the order {order:?}")),
        );
        for material in &self.materials {
            let of = match (material.region, mesh) {
                (Some(region), Some(mesh)) => format!(" of {}", mesh.region_words(region)),
                _ => String::new(),
            };
            let mut known = mesh.iter().flat_map(|mesh| mesh.materials.iter().flatten());
            let own = known.find(|own| own.region == material.region);
            let mut add = |key: &str, name: &str, value: Option<String>, own: Option<String>| {
                let value = value.filter(|_| is_used(key));
                let own = although(own);
                all.extend(value.map(|value| format!("{name}{of} {value}{own}")));
            };
            // Another unit can make another number of the same constant.
            let other = |value: fn(&Material) -> (Option<f64>, &Option<String>)| {
                let ((new, unit), (own, own_unit)) = (value(material), value(own?));
                let differs = new? != own? && (own_unit.is_none() || own_unit == unit);
                own.filter(|_| differs).map(|own| own.to_string())
            };
            let number = |value: Option<f64>, unit: &Option<String>| {
                let unit = unit.as_deref().unwrap_or("without a unit");
                value.map(|value| format!("{value} {unit}"))
            };
            let density = number(material.density, &material.density_unit);
            let own_value = other(|of| (of.density, &of.density_unit));
            add("density", "density", density, own_value);
            let modulus = number(material.youngs_modulus, &material.modulus_unit);
            let own_value = other(|of| (of.youngs_modulus, &of.modulus_unit));
            add("youngs_modulus", "Young's modulus", modulus, own_value);
            let ratio = material.poissons_ratio.map(|ratio| ratio.to_string());
            let own_value = other(|of| (of.poissons_ratio, &None));
            add("poissons_ratio", "Poisson's ratio", ratio, own_value);
            let law = material.law.as_ref().map(|law| law.words().to_string());
            let own_law = own.and_then(|own| own.law.as_ref());
            let own_law = own_law.filter(|own| material.law.as_ref() != Some(own));
            add(
                "law",
                "law",
                law,
                own_law.map(|own| own.words().to_string()),
            );
            let hardening = material.has_kinematic_hardening;
            let hardening = hardening.map(|is| if is { "yes" } else { "no" }.to_string());
            add(
                "has_kinematic_hardening",
                "kinematic hardening",
                hardening,
                None,
            );
        }
        (!all.is_empty()).then(|| format!("From the user, not from the run: {}.", all.join("; ")))
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Wanted {
    /// Force and moment on the chosen nodes, from the chosen elements.
    NodeForce {
        /// Of the moment. Without it, the middle of the chosen nodes before the displacement.
        about: Option<Vector>,
    },
    /// Force and moment through a plane. It cuts the body before the displacement.
    PlaneForce {
        point: Vector,
        normal: Vector,
        /// Of the moment. Without it, `point`.
        about: Option<Vector>,
    },
    /// All energies that the run allows.
    Energies {
        #[serde(default)]
        by_region: bool,
        /// Before the first step of the run the body had no stress and no displacement, so work
        /// counts from there.
        #[serde(default)]
        starts_unloaded: bool,
    },
    /// What the solver itself has written for every step.
    SolverEnergies,
    /// The same for the force on a node set.
    SolverForce {
        set: String,
        /// Against the mean displacement along x, y or z in place of the time.
        #[serde(default)]
        along: Option<usize>,
    },
    /// J and K. The chosen nodes are the front of the crack, or one of its faces.
    SharpCrack(sharp_crack::Asked),
    /// The error of the stress that comes from the mesh, of the whole part.
    MeshError { norm: mesh_error::Norm },
    /// J of a crack of eroded or damaged elements, from the elements far from its end.
    FarCrack(far_crack::Asked),
}

impl Wanted {
    fn pick(&self) -> Option<Pick> {
        match *self {
            Self::NodeForce { about } => Some(Pick::Nodes(about)),
            Self::PlaneForce {
                point,
                normal,
                about,
            } => Some(Pick::Plane {
                point,
                normal,
                about,
            }),
            _ => None,
        }
    }

    /// The table that has the answer.
    pub fn table(&self) -> Option<&'static str> {
        match self {
            Self::SolverEnergies => Some(solver_tables::ENERGIES),
            Self::SolverForce { .. } => Some(solver_tables::REACTIONS),
            _ => None,
        }
    }

    fn start(&self) -> energies::Start {
        let (by_region, starts_unloaded) = match *self {
            Self::Energies {
                by_region,
                starts_unloaded,
            } => (by_region, starts_unloaded),
            _ => (false, false),
        };
        energies::Start {
            by_region,
            starts_unloaded,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Question {
    pub analysis: Wanted,
    /// The nodes whose forces are summed, or do work.
    #[serde(default)]
    pub nodes: Option<Selection>,
    /// Without them all elements take part.
    #[serde(default)]
    pub elements: Option<Selection>,
    /// All of the run when left out.
    #[serde(default)]
    pub steps: Option<Vec<u64>>,
    #[serde(default)]
    pub given: Given,
}

/// The nodes and elements that a question is about.
#[derive(Default)]
pub struct Chosen {
    pub nodes: Option<Arc<Selected>>,
    /// `None` when all count.
    pub elements: Option<Arc<Selected>>,
}

impl Chosen {
    fn of(run: &Opened, question: &Question) -> Result<Self, String> {
        let find = |selection: &Option<Selection>, of: Kind| {
            let Some(selection) = selection else {
                return Ok(None);
            };
            if selection.of != of {
                return Err(match of {
                    Kind::Nodes => "Select nodes here, not elements.",
                    Kind::Elements => "Select elements for a part of the mesh, not nodes.",
                }
                .to_string());
            }
            let found = run.selected(selection)?;
            match found.marks.contains(&true) {
                true => Ok(Some(found)),
                false => Err("Nothing is selected.".into()),
            }
        };
        // The run has fields of forces and masses for all elements only.
        let elements = find(&question.elements, Kind::Elements)?;
        Ok(Self {
            nodes: find(&question.nodes, Kind::Nodes)?,
            elements: elements.filter(|elements| elements.marks.contains(&false)),
        })
    }
}

pub(crate) fn answer(run: &Opened, question: &Question, job: &Job) -> Result<Series, String> {
    let inputs = Inputs::new(run, &question.given)?;
    match &question.analysis {
        Wanted::SolverEnergies => return solver_tables::energies(&inputs, job),
        Wanted::SolverForce { set, along } => {
            return solver_tables::reaction(&inputs, set, *along, job)
        }
        _ => {}
    }
    let steps = chosen(&run.results, question.steps.as_deref())?;
    let of = Chosen::of(run, question)?;
    if let Wanted::SharpCrack(asked) = &question.analysis {
        return sharp_crack::series(&inputs, &of, asked, &steps, job);
    }
    if let Wanted::MeshError { norm } = question.analysis {
        return mesh_error::series(&inputs, norm, &steps, job);
    }
    if let Wanted::FarCrack(asked) = &question.analysis {
        return far_crack::series(&inputs, asked, &steps, job);
    }
    match question.analysis.pick() {
        Some(pick) => forces::series(&inputs, &of, pick, &steps, job),
        None => energies::series(&inputs, &of, question.analysis.start(), &steps, job),
    }
}

/// An analysis, and what keeps the run from allowing it.
#[derive(Debug, Serialize)]
pub struct Possible {
    pub key: &'static str,
    pub name: &'static str,
    /// Empty when the analysis is possible.
    pub missing: Vec<String>,
}

/// What the user can know before the work begins.
#[derive(Debug, Serialize)]
pub struct Facts {
    /// At least one of them must be possible.
    pub analyses: Vec<Possible>,
    /// What the run does not say.
    pub asks: Vec<Ask>,
    /// What it says and can be wrong when the forces do not balance.
    pub corrections: Vec<Ask>,
    /// What Studio has found in the mesh, and how much the work needs.
    pub found: Vec<String>,
}

/// Follows from the index, the regions and the selection. No values are read.
pub(crate) fn facts(run: &Opened, question: &Question) -> Result<Facts, String> {
    let inputs = Inputs::new(run, &question.given)?;
    if let Some(table) = question.analysis.table() {
        let problem = solver_tables::check(&run.results, table).err();
        return Ok(Facts {
            analyses: vec![Possible {
                key: "solver",
                name: "numbers of the solver",
                missing: problem.into_iter().collect(),
            }],
            asks: units_of_table(&inputs)?,
            corrections: Vec::new(),
            found: Vec::new(),
        });
    }
    let of = Chosen::of(run, question)?;
    let before = match &question.analysis {
        Wanted::SharpCrack(asked) => Some(sharp_crack::before(&inputs, &of, asked)?),
        Wanted::FarCrack(asked) => Some(far_crack::before(&inputs, asked)?),
        _ => None,
    };
    if let Some(before) = before {
        return Ok(Facts {
            analyses: before.analyses,
            corrections: corrections(&inputs, question)?,
            asks: asks(&inputs, question, &before.regions, false)?,
            found: before.found,
        });
    }
    let loader = Loader::new(&run.results, inputs.mesh, &|| false);
    let pick = question.analysis.pick();
    // Forces are checked with those of all elements.
    let part = of.elements.as_ref().filter(|_| pick.is_none());
    let numbers = part.map(|elements| elements.numbers());
    let regions = loader.regions(numbers.as_deref())?;
    let reasons = |all: Vec<Result<(), String>>| {
        let mut reasons = Notes::default();
        all.into_iter()
            .filter_map(Result::err)
            .for_each(|reason| reasons.add(reason));
        reasons.0
    };
    let is_whole = of.elements.is_none();
    let mut analyses = Vec::new();
    let mut add = |key, name, missing| analyses.push(Possible { key, name, missing });
    if let Wanted::MeshError { norm } = question.analysis {
        let missing = reasons(mesh_error::needs(&inputs, &regions, norm));
        add("mesh_error", "error of the mesh", missing);
    } else if let Some(pick) = pick {
        let is_on_nodes = matches!(pick, Pick::Nodes(_));
        // The forces of the run itself need nothing else.
        let basis = Basis::new(&inputs, &regions, pick, is_whole);
        let missing = match basis {
            Ok(_) => Vec::new(),
            Err(problem) => {
                let mut all = forces::needs(&inputs, &regions, is_on_nodes);
                all.push(Err(problem));
                reasons(all)
            }
        };
        match is_on_nodes {
            true => add("node_force", "force and moment on nodes", missing),
            false => add("plane_force", "force and moment through a plane", missing),
        }
    } else {
        let is_whole = energies::is_whole(&of, question.analysis.start());
        let needs = || energies::Needs::of(&inputs, &regions, is_whole);
        let own = needs();
        let mut external = reasons(own.external);
        if external.is_empty() && of.nodes.is_some() {
            let notes = &mut Notes::default();
            let has = energies::Has::new(needs(), true, notes)?;
            let parts = energies::Parts::new(&inputs, has, &of, &regions, is_whole, notes)?;
            external.extend(parts.no_external);
        }
        add("kinetic_energy", "kinetic energy", reasons(own.kinetic));
        add(
            "elastic_energy",
            "stored elastic energy",
            reasons(own.elastic),
        );
        add("internal_work", "internal work", reasons(own.internal));
        add("plastic_work", "plastic work", reasons(own.plastic));
        if !own.given.is_empty() {
            let missing = reasons(own.given);
            add(
                "solver_work",
                "work from the solver's work density",
                missing,
            );
        }
        if of.nodes.is_some() {
            add("external_work", "work of the forces on nodes", external);
        }
    }
    Ok(Facts {
        analyses,
        corrections: corrections(&inputs, question)?,
        asks: asks(&inputs, question, &regions, is_whole)?,
        found: solver_tables::hint(&run.results, pick.is_some())
            .into_iter()
            .collect(),
    })
}

/// Bytes that the work reads, about.
pub(crate) fn size(run: &Opened, question: &Question) -> Result<u64, String> {
    if let Some(table) = question.analysis.table() {
        return solver_tables::size(&run.results, table);
    }
    let inputs = Inputs::new(run, &question.given)?;
    let steps = chosen(&run.results, question.steps.as_deref())?;
    let of = Chosen::of(run, question)?;
    if let Wanted::SharpCrack(asked) = &question.analysis {
        return sharp_crack::size(&inputs, &of, asked, &steps);
    }
    if let Wanted::MeshError { norm } = question.analysis {
        return mesh_error::size(&inputs, norm, &steps);
    }
    if let Wanted::FarCrack(asked) = &question.analysis {
        return far_crack::size(&inputs, asked, &steps);
    }
    let loader = Loader::new(&run.results, inputs.mesh, &|| false);
    let regions = loader.regions(None)?;
    let is_whole = of.elements.is_none();
    let fields = match question.analysis.pick() {
        Some(pick) => Basis::new(&inputs, &regions, pick, is_whole)?.reads(),
        None => {
            let numbers = of.elements.as_ref().map(|elements| elements.numbers());
            let regions = loader.regions(numbers.as_deref())?;
            let notes = &mut Notes::default();
            let is_whole = energies::is_whole(&of, question.analysis.start());
            let needs = energies::Needs::of(&inputs, &regions, is_whole);
            let has = energies::Has::new(needs, of.nodes.is_some(), notes)?;
            energies::Parts::new(&inputs, has, &of, &regions, is_whole, notes)?.reads()
        }
    };
    let cells = inputs
        .mesh
        .cells
        .iter()
        .map(|cells| length_of(&cells.nodes));
    let cells: u64 = cells.sum();
    let of_step = |step: &&crate::view::index::Step| {
        let fields = fields.iter().filter_map(|name| step.fields.get(*name));
        let fields: u64 = fields.map(|field| length_of(&field.values)).sum();
        fields + cells + run.results.erosion_array(step.step).map_or(0, length_of)
    };
    let once = length_of(&inputs.mesh.points) + cells;
    Ok(once + steps.iter().map(of_step).sum::<u64>())
}
