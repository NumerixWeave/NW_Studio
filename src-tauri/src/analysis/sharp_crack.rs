//! J and the stress intensity factors along the front of a sharp crack, from the results of a run.
//!
//! `fracture` has the mechanics. Here the front is found from the chosen nodes, and what the run or the
//! user says becomes its input. Only the elements in the rings around the front are kept in memory with
//! their values. The stress of all elements is read too, because only forces at nodes without a load
//! show that the stress, the order of its points and the shape of the body are right.

use serde::Deserialize;
use std::collections::BTreeSet;
use std::sync::{Arc, PoisonError};

use super::body::{dot, length, minus, times, Body, Vector};
use super::compared;
use super::forces::Balance;
use super::fracture::{self, end_of_face, fracture, Crack, Fracture, Motion, Seen, MOST_RINGS};
use super::front_error;
use super::inputs::{Inputs, Known, Measure, Stress};
use super::job::{complete, listed, over_some, Job, Problem, Progress};
use super::load::Loader;
use super::question::{Chosen, Possible};
use super::selection::Kind;
use super::series::{Column, Notes, Row, Series, Status};
use super::units::{self, Units, MIXED};
use super::values::{alive, for_each_element, length_of};
use super::window::shown;
use crate::elements::Rule;
use crate::view::facts::{Analysis, Law, DISPLACEMENT, PLASTIC_STRAIN, VELOCITY};
use crate::view::index::{Cells, Step};

/// What the chosen nodes are.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    Front,
    /// Those of a face of the crack, or of its plane. The crack ends within it.
    Face,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Growth {
    Along(Vector),
    AwayFrom(Vector),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asked {
    pub of: Of,
    /// Of the crack plane. Without it that of the mesh counts, where the mesh shows one.
    #[serde(default)]
    pub normal: Option<Vector>,
    /// Without it the mesh shows the growth, or in a half model the displacement of each step.
    #[serde(default)]
    pub growth: Option<Growth>,
    /// `None` while the user has not said it. It is needed only where the mesh does not show it.
    #[serde(default)]
    pub is_half: Option<bool>,
    #[serde(default)]
    pub is_plane_stress: Option<bool>,
    pub rings: usize,
    /// A row for each node of the front in one step, in place of a row for each step.
    #[serde(default)]
    pub is_along: bool,
}

/// The nodes that were chosen, what they are, and the number of rings.
type Key = (Vec<u32>, Of, usize);

/// The front in the mesh, and the elements around it.
pub struct Near {
    pub seen: Seen,
    /// Rising.
    pub elements: Vec<u32>,
    pub regions: BTreeSet<i64>,
}

/// The last one, or why there was none, because each answer of the user asks for it again.
pub type Last = Option<(Key, Result<Arc<Near>, String>)>;

/// More nodes are no crack front, but a face or a body. A front has some thousand, and several at each place where
/// elements are collapsed onto it.
const MOST_NODES: usize = 100_000;

/// The elements in the first rings around some nodes. Those of a ring share a node with the ring before.
fn around(inputs: &Inputs, nodes: &[u32], rings: usize) -> Result<Vec<u32>, String> {
    let mut is_reached = vec![false; inputs.mesh.node_count()];
    let mut is_in = vec![false; inputs.mesh.element_count()];
    let mut new = nodes.to_vec();
    for _ in 0..rings {
        for node in new.drain(..) {
            is_reached[node as usize] = true;
        }
        for_each_element(inputs.results, inputs.mesh, |element, nodes| {
            if !is_in[element] && nodes.iter().any(|node| is_reached[*node as usize]) {
                is_in[element] = true;
                new.extend(nodes);
            }
        })?;
    }
    let all = (0..).zip(is_in).filter(|(_, is_in)| *is_in);
    Ok(all.map(|(element, _)| element).collect())
}

/// Elements for questions about their shape only, so any integration points will do.
fn shape_of(loader: &Loader, elements: &[u32]) -> Result<Body, String> {
    let any = |cells: &Cells| {
        let mut counts = [1, 4, 6, 8].into_iter();
        let rule = counts.find_map(|count| Rule::of_shape(cells.vtk_type, count));
        rule.ok_or_else(|| "The crack front lies in elements that are not covered.".to_string())
    };
    Ok(loader.body(Some(elements), None, &[], &any)?.0)
}

impl Near {
    pub(crate) fn find(
        inputs: &Inputs,
        chosen: &Chosen,
        asked: &Asked,
    ) -> Result<Arc<Self>, String> {
        let nodes = chosen.nodes.as_ref().ok_or("No nodes are chosen.")?;
        if chosen.elements.is_some() {
            return Err("J takes all elements around the front. Do not choose elements.".into());
        }
        if !(1..=MOST_RINGS).contains(&asked.rings) {
            return Err(format!(
                "The number of rings must be from 1 to {MOST_RINGS}."
            ));
        }
        let key: Key = (nodes.numbers(), asked.of, asked.rings);
        let last = &inputs.run.front;
        // Locked during the search, so that a second question waits for the first.
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = last.as_ref().filter(|(of, _)| *of == key) {
            return known.clone();
        }
        let near = Self::search(inputs, &key).map(Arc::new);
        *last = Some((key, near.clone()));
        near
    }

    fn search(inputs: &Inputs, (nodes, of, rings): &Key) -> Result<Self, String> {
        if *of == Of::Front && nodes.len() > MOST_NODES {
            return Err(format!(
                "{} nodes are too many for a crack front. Choose only the nodes of one front.",
                nodes.len()
            ));
        }
        let loader = Loader::new(inputs.results, inputs.mesh, &|| false);
        let first = shape_of(&loader, &around(inputs, nodes, 1)?)?;
        let seen = match of {
            Of::Front => Seen::find(&first, nodes)?,
            Of::Face => {
                let front = end_of_face(&first, nodes)?;
                Seen::find(&shape_of(&loader, &around(inputs, &front, 1)?)?, &front)?
            }
        };
        let elements = around(inputs, &seen.nodes, *rings)?;
        Ok(Self {
            regions: loader.regions(Some(&elements))?,
            seen,
            elements,
        })
    }

    /// The crack, from the mesh and the user together, or all that is missing or does not fit.
    fn crack(&self, places: &[Vector], asked: &Asked) -> Result<Crack, Vec<String>> {
        let seen = &self.seen;
        let mut missing = Vec::new();
        let is_half = match (seen.is_sharp, asked.is_half) {
            (true, Some(true)) => {
                missing.push(
                    "The mesh has both faces of the crack at this front, so it is no half model."
                        .into(),
                );
                false
            }
            (true, _) => false,
            (false, Some(true)) => true,
            (false, Some(false)) => {
                missing.push(
                    "No sharp crack ends at these nodes: they lie in a flat outer face of the mesh. In a \
                     whole model two faces of the mesh lie on each other and end at the front."
                        .into(),
                );
                false
            }
            (false, None) => {
                missing.push(
                    "The front lies in a flat outer face of the mesh. Say whether this is a half model \
                     with the crack in its plane of symmetry."
                        .into(),
                );
                false
            }
        };
        let is_way = |way: &Vector| {
            let size = length(*way);
            size > 0. && size.is_finite()
        };
        let normal = match (asked.normal, seen.normal) {
            (Some(normal), _) if !is_way(&normal) => {
                missing
                    .push("The normal of the crack plane needs a number that is not zero.".into());
                normal
            }
            (Some(normal), Some(own)) if dot(own, normal).abs() < 0.99 * length(normal) => {
                missing.push(format!(
                    "The normal {normal:?} does not fit: the faces at the front have the normal {}.",
                    shown(own)
                ));
                normal
            }
            (Some(normal), _) | (None, Some(normal)) => normal,
            (None, None) => {
                missing.push(
                    "The faces at the front do not lie in one plane. Give the normal of the crack plane."
                        .into(),
                );
                [0.; 3]
            }
        };
        let growth = asked.growth.map(|growth| {
            let of = |node: &u32| match growth {
                Growth::Along(way) => way,
                Growth::AwayFrom(point) => minus(places[*node as usize], point),
            };
            seen.nodes.iter().map(of).collect::<Vec<_>>()
        });
        if let Some(growth) = &growth {
            if !growth.iter().all(is_way) {
                missing.push("The direction of growth needs a number that is not zero.".into());
            } else if let Some(own) = seen.growth {
                // The mesh knows it in the middle, and the user must not mean another side there.
                if dot(growth[seen.nodes.len() / 2], own) <= 0. {
                    missing.push(format!(
                        "The direction of growth points into the open crack. The mesh shows {}.",
                        shown(own)
                    ));
                }
            }
        }
        match missing.is_empty() {
            true => Ok(Crack {
                front: seen.nodes.clone(),
                normal,
                growth,
                is_half,
            }),
            false => Err(missing),
        }
    }
}

/// The inputs of `fracture`, with the factors that bring all of them to the units of the stress and the
/// mesh.
pub(super) struct Basis<'a> {
    pub(super) stress: Stress<'a>,
    displacement: (Known<'a>, f64),
    /// The work of the stress. Without it the energy is that of an elastic material.
    pub(super) energy: Option<(Known<'a>, f64)>,
    pub(super) plastic: Option<Known<'a>>,
    pub(super) material: Option<fracture::Material>,
    /// Why there is none.
    pub(super) no_k: Option<String>,
    /// The accelerations with the density, in a dynamic run.
    pub(super) motion: Option<(Known<'a>, f64)>,
    /// The velocities where they count, with a factor that makes half of the square the kinetic energy.
    pub(super) velocity: Option<(Known<'a>, f64)>,
    pub(super) waves: Option<Waves>,
    /// The regions in the rings may be of different materials.
    may_differ: bool,
    /// All materials are named as elastic, so nothing flows.
    is_elastic: bool,
    pub(super) units: Units,
    /// Of J, K and the stress in the table.
    pub(super) factors: [f64; 3],
}

/// What the speed of a crack is compared with, in the SI or all in the units of the run.
#[derive(Debug, Clone, Copy)]
pub(super) struct Waves {
    density: f64,
    long: f64,
    pull: f64,
    time: f64,
}

impl Waves {
    /// A way in the unit of the mesh and a time of the run, as a part of the speed of shear waves.
    pub(super) fn part(&self, material: &fracture::Material, way: f64, time: f64) -> f64 {
        let shear = (material.shear() * self.pull / self.density).sqrt();
        way * self.long / (time * self.time) / shear
    }
}

/// How far the elements that J is taken from are damaged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Stiffness {
    /// The material must have no damage at all.
    Whole,
    /// The material can lose stiffness. Each element is compared with the constants, and the damaged ones
    /// are left out.
    Compared,
}

/// What J needs and does not have, and the same for K alone.
#[derive(Default)]
pub(super) struct Missing {
    pub(super) j: Notes,
    pub(super) k: Notes,
}

/// Young's modulus and Poisson's ratio are the same, but for the rounding when units are changed.
pub fn are_equal(one: (f64, f64), other: (f64, f64)) -> bool {
    (one.0 - other.0).abs() <= 1e-9 * one.0 && (one.1 - other.1).abs() <= 1e-9
}

impl<'a> Basis<'a> {
    pub(super) fn new(
        inputs: &'a Inputs<'a>,
        regions: &BTreeSet<i64>,
        is_plane_stress: Option<bool>,
        stiffness: Stiffness,
    ) -> Result<Self, Missing> {
        let mut missing = Missing::default();
        let mut units = Units::default();
        let mesh = units.add(units::Kind::Length, inputs.length_unit());
        let need = |notes: &mut Notes, reason: String| notes.add(reason);
        let stress = inputs
            .stress_for_forces()
            .map_err(|reason| need(&mut missing.j, reason))
            .ok();
        let displacement = inputs
            .field(DISPLACEMENT)
            .map_err(|reason| need(&mut missing.j, reason))
            .ok();
        let stress_name = stress.and_then(|stress| stress.known.unit);
        let stress_unit = units.add(units::Kind::Stress, stress_name);
        let displacement = displacement.map(|known| {
            let unit = units.add(units::Kind::Displacement, known.unit);
            (known, units.relative(unit, mesh))
        });

        let has_own = inputs.gives_its_energy(regions, stiffness == Stiffness::Compared);
        let energy = if has_own {
            Ok(None)
        } else {
            inputs.work_density()
        };
        let energy = energy.unwrap_or_else(|reason| {
            need(&mut missing.j, reason);
            None
        });
        let energy = energy.map(|known| {
            let is_known = |kind, unit| units::is_known(kind, unit);
            let both = [
                is_known(units::Kind::WorkDensity, known.unit),
                is_known(units::Kind::Stress, stress_name),
            ];
            // They are added up, so an unknown factor between them is an error.
            if both[0] != both[1] {
                need(
                    &mut missing.j,
                    format!(
                        "The work density {:?} and the stress are added up. The unit of one of them is \
                         known and that of the other is not. Name it.",
                        known.name
                    ),
                );
            }
            let unit = units.add(units::Kind::WorkDensity, known.unit);
            (known, units.relative(unit, stress_unit))
        });

        let elastic = match stiffness {
            Stiffness::Whole => inputs.elastic(regions),
            Stiffness::Compared => inputs.elastic_where_whole(regions),
        };
        let elastic = elastic.and_then(|all| {
            let mut found: Option<(f64, f64)> = None;
            for (modulus, ratio) in all.into_values() {
                let unit = units.add(units::Kind::Modulus, modulus.unit);
                let modulus = modulus.value * units.relative(unit, stress_unit);
                if let Some((own, other)) = found {
                    if !are_equal((own, other), (modulus, ratio)) {
                        return Err(BORDER.to_string());
                    }
                }
                found = Some((modulus, ratio));
            }
            found.ok_or_else(|| "There are no elements around the front.".to_string())
        });
        // Equal constants tell that it is one material only when nothing but them counts.
        let is_one = |region: &i64| inputs.law(*region) == Some(&Law::Elastic);
        let is_elastic = regions.iter().all(is_one);
        let may_differ = regions.len() > 1 && !(elastic.is_ok() && is_elastic);
        let elastic = elastic.and_then(|(young, poisson)| {
            if !(0. ..0.5).contains(&poisson) {
                return Err(format!(
                    "J and K need a Poisson's ratio from 0 to below 0.5, not {poisson}."
                ));
            }
            let is_plane_stress = is_plane_stress.ok_or(
                "Say whether the crack is in plane strain, as inside a thick part, or in plane stress, \
                 as in a thin sheet.",
            )?;
            Ok(fracture::Material {
                young,
                poisson,
                is_plane_stress,
            })
        });
        let no_k = elastic.as_ref().err().cloned();
        if let Some(reason) = &no_k {
            // A border between two materials spoils J too, whatever its energy comes from.
            match energy.is_none() || reason == BORDER {
                true => need(&mut missing.j, reason.clone()),
                false => need(&mut missing.k, reason.clone()),
            }
            if energy.is_none() && reason != BORDER {
                need(
                    &mut missing.j,
                    "A field with the work of the stress at the integration points would do in place of \
                     an elastic material."
                        .into(),
                );
            }
        }
        let plastic = match inputs.is_plastic(regions) {
            true => inputs
                .field(PLASTIC_STRAIN)
                .map_err(|reason| {
                    let why = "The material can flow, and only the plastic strain shows where.";
                    need(&mut missing.j, format!("{why} {reason}"));
                })
                .ok(),
            false => inputs.field(PLASTIC_STRAIN).ok(),
        };

        let mut motion = None;
        let (mut velocity, mut velocity_unit) = (None, None);
        match inputs.analysis() {
            Err(reason) => need(&mut missing.j, reason),
            Ok(Analysis::Static) => {}
            Ok(Analysis::Dynamic) => {
                let acceleration = inputs.acceleration();
                let densities = inputs.densities(regions).and_then(|all| {
                    let mut all = all.into_values();
                    let first = all
                        .next()
                        .ok_or("There are no elements around the front.")?;
                    match all.all(|one| (one.value, one.unit) == (first.value, first.unit)) {
                        true => Ok(first),
                        false => Err(BORDER.to_string()),
                    }
                });
                match (acceleration, densities) {
                    (Ok(Some(known)), Ok(density)) => {
                        let mass = units.add(units::Kind::Density, density.unit);
                        let unit = units.add(units::Kind::Acceleration, known.unit);
                        motion = Some((known, density.value, mass, unit));
                        if stiffness == Stiffness::Compared {
                            velocity = inputs.field(VELOCITY).ok();
                        }
                        let speed = velocity
                            .map(|known| (known, units.add(units::Kind::Velocity, known.unit)));
                        velocity_unit = speed.map(|(_, unit)| unit);
                        // Forces of inertia are added to those of the stress.
                        if let Err(reason) = units.can_add() {
                            need(&mut missing.j, reason);
                        }
                    }
                    (acceleration, densities) => {
                        for reason in [acceleration.err(), densities.err()].into_iter().flatten() {
                            need(&mut missing.j, reason);
                        }
                    }
                }
            }
        }
        let (Some(stress), Some(displacement), true) =
            (stress, displacement, missing.j.0.is_empty())
        else {
            return Err(missing);
        };
        let (long, pull) = (units.factor(mesh), units.factor(stress_unit));
        let waves = motion.map(|(known, density, mass, _)| Waves {
            density: units.factor(mass) * density,
            long,
            pull,
            // The run names no unit of its times.
            time: match known.unit.filter(|_| units.are_known()) {
                Some(unit) if unit.contains("ms") => 1e-3,
                _ => 1.,
            },
        });
        let velocity = velocity.zip(velocity_unit).zip(waves);
        let velocity = velocity.map(|((known, unit), waves): (_, Waves)| {
            (known, units.factor(unit) * (waves.density / pull).sqrt())
        });
        let motion = motion.map(|(known, density, mass, unit)| {
            let factor = units.factor(mass) * units.factor(unit) * long / pull;
            (known, factor * density)
        });
        // In kJ/m², MPa√m and MPa.
        let factors = match units.are_known() {
            true => [1e-3 * pull * long, 1e-6 * pull * long.sqrt(), 1e-6 * pull],
            false => [1.; 3],
        };
        Ok(Self {
            stress,
            displacement,
            energy,
            plastic,
            material: elastic.ok(),
            no_k,
            motion,
            velocity,
            waves,
            may_differ,
            is_elastic,
            units,
            factors,
        })
    }

    /// The fields that a step must have.
    pub(super) fn fields(&self) -> Vec<&'a str> {
        let mut all = vec![self.stress.known.name, self.displacement.0.name];
        all.extend(self.motion.iter().map(|(known, _)| known.name));
        all.extend(self.velocity.iter().map(|(known, _)| known.name));
        all.extend(self.at_points());
        all
    }

    /// Those that are read for the elements near the front only.
    pub(super) fn at_points(&self) -> impl Iterator<Item = &'a str> + '_ {
        let energy = self.energy.iter().map(|(known, _)| known.name);
        energy.chain(self.plastic.iter().map(|known| known.name))
    }

    /// Some elements with their values in a step.
    pub(super) fn read(
        &self,
        inputs: &Inputs,
        loader: &Loader,
        elements: &[u32],
        step: u64,
    ) -> Result<Fields, String> {
        let results = inputs.results;
        let mut names = vec![self.stress.known.name];
        names.extend(self.at_points());
        let fields = names.iter().map(|name| results.field(step, name));
        let fields = fields.collect::<Result<Vec<_>, _>>()?;
        let rule_of = |cells: &Cells| inputs.rule(cells, self.stress.points);
        let (body, rows) = loader.body(Some(elements), None, &fields, &rule_of)?;
        let read = |(known, factor): (Known, f64)| -> Result<Vec<Vector>, String> {
            let field = results.field(step, known.name)?;
            let mut all = loader.vectors(&field.values)?;
            all.iter_mut().for_each(|x| *x = times(factor, *x));
            Ok(all)
        };
        let displacement = read(self.displacement)?;
        let acceleration = match self.motion {
            Some((known, _)) => read((known, 1.))?,
            None => Vec::new(),
        };
        let velocity = self.velocity.map(read).transpose()?;
        let places = self.stress.places;
        let mut at_points = rows.fields.into_iter();
        let stress = at_points.next().unwrap_or_default();
        let stress = stress.chunks_exact(self.stress.known.field.width());
        let (mut six, mut nine) = (Vec::new(), Vec::new());
        match self.stress.measure {
            Measure::FirstPiola => nine.extend(
                stress.map(|row| [0, 1, 2].map(|i| [0, 1, 2].map(|j| row[places[3 * i + j]]))),
            ),
            _ => {
                let [xx, xy, xz, _, yy, yz, _, _, zz] = places;
                six.extend(stress.map(|row| [xx, yy, zz, xy, xz, yz].map(|place| row[place])));
            }
        }
        let energy = self.energy.and_then(|(_, factor)| {
            let mut all = at_points.next()?;
            all.iter_mut().for_each(|x| *x *= factor);
            Some(all)
        });
        let plastic = self.plastic.and_then(|_| at_points.next());
        Ok(Fields {
            body,
            displacement,
            acceleration,
            velocity,
            density: self.motion.map(|(_, density)| density),
            measure: self.stress.measure,
            six,
            nine,
            energy,
            plastic,
        })
    }

    /// What one has to know of the inputs.
    pub(super) fn explain(&self, inputs: &Inputs, series: &mut Series, notes: &mut Notes) {
        if let Some((known, _)) = &self.energy {
            series.explain(format!(
                "J takes {:?} as the work of the stress since the start, elastic, plastic and of damage, for each \
                 volume of the body before the displacement. With another energy J is wrong.",
                known.name
            ));
            if self.plastic.is_none() && !self.is_elastic {
                series.explain(
                    "The run does not say whether the material flows. If it does, J holds only while the \
                     load has grown in proportion everywhere, and K does not hold.",
                );
            }
        }
        if let Some(reason) = &self.no_k {
            series.explain(format!("There is no K and no T-stress: {reason}"));
        }
        if self.units.are_mixed() {
            series.explain(MIXED);
        }
        let is_dynamic = self.motion.is_some();
        if let Some(stated) = inputs.stated(|key| match key {
            "density" | "acceleration" => is_dynamic,
            "velocity" => self.velocity.is_some(),
            key => !matches!(key, "nodal_mass" | "internal_force"),
        }) {
            series.explain(stated);
        }
        notes.add(format!(
            "The stress is taken as {}.",
            self.stress.measure.words()
        ));
    }
}

/// Elements in memory, with their values in the units of the stress and the mesh.
pub(super) struct Fields {
    pub(super) body: Body,
    displacement: Vec<Vector>,
    acceleration: Vec<Vector>,
    pub(super) velocity: Option<Vec<Vector>>,
    density: Option<f64>,
    measure: Measure,
    /// The stress with six components, or with nine where it is a first Piola-Kirchhoff one.
    six: Vec<[f64; 6]>,
    nine: Vec<[Vector; 3]>,
    energy: Option<Vec<f64>>,
    plastic: Option<Vec<f64>>,
}

impl Fields {
    pub(super) fn step(&self) -> fracture::Step<'_> {
        fracture::Step {
            displacement: &self.displacement,
            stress: match self.measure {
                Measure::SmallStrain => fracture::Stress::Small(&self.six),
                Measure::Cauchy => fracture::Stress::Cauchy(&self.six),
                Measure::FirstPiola => fracture::Stress::Piola(&self.nine),
            },
            energy: self.energy.as_deref(),
            plastic_strain: self.plastic.as_deref(),
            motion: match self.density {
                Some(density) => Motion::Dynamic {
                    density,
                    acceleration: &self.acceleration,
                },
                None => Motion::Static,
            },
        }
    }
}

/// A negative J of this part of the largest one is no sign of an error.
pub(super) const ROUNDING: f64 = 0.01;

pub(super) fn negative(place: &str) -> String {
    format!(
        "J is negative in {place}. A crack does not gain energy by growing, so an input is wrong there, or the \
         load was taken back after plastic flow."
    )
}

const BORDER: &str =
    "The rings reach over regions with different constants. J does not hold across a \
    border between two materials. Take fewer rings.";
/// The size of the elements may take this part from J, and half of it from KI, before it is a doubt.
const MOST_MISSING: f64 = 0.02;

/// Sentences about single steps. Those that differ only in their numbers are said once.
#[derive(Default)]
pub(super) struct Said(Vec<Sentence>);

struct Sentence {
    steps: Vec<u64>,
    /// Of the step with the largest number, and of the first of several alike.
    text: String,
    size: f64,
    worst: u64,
    is_same: bool,
}

impl Said {
    /// `size` is the number that makes one of them worse than another, or zero.
    pub(super) fn add(&mut self, step: u64, size: f64, text: &str) {
        let start = |text: &str| -> String {
            let words = text.chars().take_while(|c| !c.is_ascii_digit());
            words.collect()
        };
        let mut all = self.0.iter_mut();
        let Some(known) = all.find(|known| start(&known.text) == start(text)) else {
            return self.0.push(Sentence {
                steps: vec![step],
                text: text.into(),
                size,
                worst: step,
                is_same: true,
            });
        };
        known.steps.push(step);
        known.is_same &= known.text == text;
        if size > known.size {
            (known.text, known.size, known.worst) = (text.into(), size, step);
        }
    }

    /// `count` is the number of steps with an answer.
    pub(super) fn sentences(&self, count: usize) -> impl Iterator<Item = String> + '_ {
        self.0.iter().map(move |one| {
            let Sentence { text, worst, .. } = one;
            if count == 1 {
                return text.clone();
            }
            let steps = match one.steps.len() == count {
                true => "all steps".into(),
                false => listed(&one.steps),
            };
            match (one.is_same, one.size > 0.) {
                (true, _) => format!("In {steps}: {text}"),
                (false, true) => format!("In {steps}, worst in step {worst}: {text}"),
                (false, false) => format!("In {steps}, with the numbers of step {worst}: {text}"),
            }
        })
    }
}

/// What is the same in all steps.
struct Front<'a> {
    inputs: &'a Inputs<'a>,
    near: Arc<Near>,
    crack: Crack,
    /// Of all nodes.
    places: Vec<Vector>,
    basis: Basis<'a>,
    loader: Loader<'a>,
    balance: Balance<'a>,
    rings: usize,
    /// KI, and the largest of KII and KIII along the front, of each step that has them.
    modes: Vec<[f64; 2]>,
    /// The part of J that is missing because of the size of the elements, or why it is not known, from the
    /// first loaded step that has K.
    missing: Option<Result<f64, &'static str>>,
    /// See [`front_error::special`], once it was looked for.
    special: Option<Option<&'static str>>,
    doubts: Said,
    notes: Said,
    /// Steps without numbers, and why.
    refused: Said,
}

impl Front<'_> {
    /// `None` for a step that has no J, for a reason that is kept.
    fn at_step(&mut self, step: u64) -> Result<Option<Fracture>, String> {
        let results = self.inputs.results;
        if let Some(alive) = alive(results, step, Kind::Elements)? {
            let gone = self.near.elements.iter().filter(|n| !alive[**n as usize]);
            let count = gone.count();
            if count > 0 {
                self.refused.add(
                    step,
                    count as f64,
                    &format!(
                        "In the rings around the front, elements are eroded: {count}. The crack is then no longer the sharp one of the mesh. Take fewer rings. For \
                         a crack that grows by erosion, take J from force and displacement with the crack \
                         size of each step."
                    ),
                );
                return Ok(None);
            }
        }
        self.balance.look(step, "J")?;
        match self.fracture_at(step)? {
            Ok(found) => {
                found
                    .doubts
                    .iter()
                    .for_each(|doubt| self.doubts.add(step, doubt.size, &doubt.text));
                found
                    .notes
                    .iter()
                    .for_each(|text| self.notes.add(step, 0., text));
                if let Some((k, [_, two, three])) = found.value.k.zip(found.largest_k) {
                    let shear = two.value.abs().max(three.value.abs());
                    self.modes.push([k[0], shear]);
                    let (inputs, places) = (self.inputs, &self.places);
                    if self.special.is_none() {
                        self.special = Some(front_error::special(inputs, places, &found)?);
                    }
                    let is_plain = self.special == Some(None) && self.basis.motion.is_none();
                    if self.missing.is_none() && is_plain && found.value.j > 0. {
                        let field = results.field(step, self.basis.displacement.0.name)?;
                        let seen = front_error::Seen {
                            places,
                            displacement: &self.loader.vectors(&field.values)?,
                            found: &found,
                            is_half: self.crack.is_half,
                        };
                        let points = self.basis.stress.points;
                        self.missing = Some(front_error::missing(inputs, &seen, points)?);
                    }
                }
                Ok(Some(found))
            }
            Err(reason) => {
                self.refused.add(step, 0., &reason);
                Ok(None)
            }
        }
    }

    /// The outer error is one of the files, the inner one that of the mechanics.
    fn fracture_at(&self, step: u64) -> Result<Result<Fracture, String>, String> {
        let (inputs, elements) = (self.inputs, &self.near.elements);
        let fields = self.basis.read(inputs, &self.loader, elements, step)?;
        let material = self.basis.material.as_ref();
        Ok(fracture(
            &fields.body,
            &fields.step(),
            &self.crack,
            material,
            self.rings,
        ))
    }

    /// K of modes that a half model does not have would look like a result.
    fn modes(&self) -> &'static [&'static str] {
        match (&self.basis.material, self.crack.is_half) {
            (None, _) => &[],
            (_, true) => &["KI"],
            (_, false) => &["KI", "KII", "KIII"],
        }
    }

    fn columns(&self, is_along: bool) -> Vec<Column> {
        let units = &self.basis.units;
        let [j, k, stress] = ["kJ/m²", "MPa√m", "MPa"].map(|unit| units.name(unit));
        let has_k = self.basis.material.is_some();
        let mut all = Vec::new();
        if is_along {
            let unit = self.inputs.length_unit().map(str::to_string);
            all.push(Column::new("place along the front", unit));
            all.push(Column::place("node"));
            all.push(Column::new("J", j.clone()).drawn(true));
            for mode in self.modes() {
                all.push(Column::new(*mode, k.clone()).drawn(true));
                let name = format!("{mode} from the opening of the crack");
                all.push(Column::new(name, k.clone()));
            }
            if has_k {
                all.push(Column::new("J of K", j));
                all.push(Column::new("T-stress", stress));
            }
            return all;
        }
        all.push(Column::new("J, mean along the front", j.clone()).drawn(true));
        all.push(Column::new("J, largest along the front", j.clone()).drawn(true));
        all.push(Column::place("node with the largest J"));
        for mode in self.modes() {
            let name = format!("{mode}, mean along the front");
            all.push(Column::new(name, k.clone()).drawn(*mode == "KI"));
            all.push(Column::new(
                format!("{mode}, largest along the front"),
                k.clone(),
            ));
        }
        if has_k {
            all.push(Column::new("J of K, mean along the front", j));
            all.push(Column::new("T-stress, mean along the front", stress));
        }
        let name = "ring dependence: largest less smallest J of the rings, as a part of J";
        all.push(Column::new(name, Some(String::new())));
        all
    }

    /// For the columns of a row for each step.
    fn row(&self, found: &Fracture) -> Vec<f64> {
        let [j, k, stress] = self.basis.factors;
        let number = |x: Option<f64>| x.unwrap_or(f64::NAN);
        let mut all = vec![
            j * found.value.j,
            j * found.largest_j.value,
            f64::from(found.nodes[found.largest_j.at].node),
        ];
        for mode in 0..self.modes().len() {
            all.push(k * number(found.value.k.map(|own| own[mode])));
            all.push(k * number(found.largest_k.map(|own| own[mode].value)));
        }
        if self.basis.material.is_some() {
            all.push(j * number(found.value.j_from_k));
            let t_stress = found.value.t_stress.filter(|_| found.value.k.is_some());
            all.push(stress * number(t_stress));
        }
        all.push(number(found.ring_dependence));
        all
    }

    fn rows_along(&self, found: &Fracture) -> Vec<Row> {
        let [j, k, stress] = self.basis.factors;
        let of_node = |node: &fracture::FrontNode| {
            let mut all = vec![
                Some(node.along),
                Some(f64::from(node.node)),
                Some(j * node.value.j),
            ];
            for mode in 0..self.modes().len() {
                all.push(node.value.k.map(|own| k * own[mode]));
                all.push(node.k_from_opening.map(|own| k * own[mode]));
            }
            if self.basis.material.is_some() {
                all.push(node.value.j_from_k.map(|own| j * own));
                let t_stress = node.value.t_stress.filter(|_| node.value.k.is_some());
                all.push(t_stress.map(|own| stress * own));
            }
            let finite = |x: Option<f64>| x.map(|x| x + 0.).filter(|x| x.is_finite());
            Row {
                step: None,
                time: None,
                values: all.into_iter().map(finite).collect(),
            }
        };
        found.nodes.iter().map(of_node).collect()
    }

    /// All that one has to know of the numbers. Those that must be seen without a click are reasons.
    fn explain(&self, series: &mut Series) {
        let basis = &self.basis;
        let mut notes = Notes::default();
        let differs = compared::Sort {
            inputs: self.inputs,
            regions: &self.near.regions,
            measure: basis.stress.measure,
            points: basis.stress.points,
            has_own_energy: basis.energy.is_some(),
            is_plane_stress: basis.material.as_ref().map(|own| own.is_plane_stress),
            modes: &self.modes,
            special: self.special.flatten(),
        }
        .differs();
        let mut status = match differs.is_empty() {
            // The error of the mesh is estimated, not checked.
            true => Status::Computed,
            false => {
                series.explain(compared::on_trial(&differs));
                Status::Trial
            }
        };
        let what = "forces at nodes, and with them J,";
        status = status.max(self.balance.tell(what, series, &mut notes));
        let unknown = match self.missing {
            Some(Err(reason)) => Some(reason),
            _ => self.special.flatten(),
        };
        if let Some(reason) = unknown {
            status = status.max(Status::Estimate);
            series.explain(format!(
                "How much J misses by the size of the elements at the front is not estimated: {reason}."
            ));
        }
        if let Some(Ok(missing)) = self.missing {
            let text = format!(
                "By the size of the elements at the front, J is too low by about {:.1} %, and K by about half of \
                 that. In solver runs with known solutions the error was between half and twice this \
                 estimate.",
                100. * missing
            );
            match missing > MOST_MISSING {
                true => {
                    status = status.max(Status::Estimate);
                    series.explain(format!("{text} Take smaller elements there."));
                }
                false => notes.add(text),
            }
        }
        let count = self.balance.count();
        for text in self.doubts.sentences(count) {
            status = status.max(Status::Estimate);
            series.explain(text);
        }
        for text in self.refused.sentences(usize::MAX) {
            series.explain(format!("There are no numbers. {text}"));
        }
        if basis.may_differ {
            series.explain(format!(
                "The rings reach over {} regions. J holds only when they have the same material.",
                self.near.regions.len()
            ));
        }
        basis.explain(self.inputs, series, &mut notes);
        notes.add(self.about());
        // These go without saying when the constants are the reason, which stands above, or when the law is
        // known to be elastic.
        let is_said = |text: &String| {
            let is_known =
                basis.is_elastic && text.contains("does not say whether the material flows");
            !is_known && !text.contains("no elastic constants are given")
        };
        for text in self.notes.sentences(count).filter(is_said) {
            notes.add(text);
        }
        if self.modes().len() > 1 {
            notes.add(
                "KII is positive where the side of the crack to which the normal points slides in the direction \
                 of growth, and KIII where that side moves along the growth times the normal. With the normal \
                 turned round, KII changes its sign.",
            );
        }
        basis.units.note("J and K", &mut notes);
        series.add_notes(notes);
        for column in &mut series.columns {
            column.status = Some(status);
        }
    }

    fn about(&self) -> String {
        format!(
            "{} The crack is computed as {}, with the normal {}.",
            about(&self.near, self.inputs),
            match self.crack.is_half {
                true => "one half of the body",
                false => "a whole one",
            },
            shown(times(1. / length(self.crack.normal), self.crack.normal))
        )
    }

    fn title(&self) -> String {
        let nodes = &self.near.seen.nodes;
        let what = if self.modes().is_empty() {
            "J"
        } else {
            "J and K"
        };
        match self.near.seen.is_closed {
            true => format!("{what} of the closed crack front at node {}", nodes[0]),
            false => format!(
                "{what} of the crack front from node {} to {}",
                nodes[0],
                nodes[nodes.len() - 1]
            ),
        }
    }
}

/// What the mesh shows, in words.
fn about(near: &Near, inputs: &Inputs) -> String {
    let seen = &near.seen;
    let (first, last) = (seen.nodes[0], seen.nodes[seen.nodes.len() - 1]);
    let unit = inputs.length_unit().map(|unit| format!(" {unit}"));
    let mut text = format!(
        "The front has {} corner nodes, {}, and is {}{} long.",
        seen.nodes.len(),
        match seen.is_closed {
            true => "closes on itself".into(),
            false => format!("goes from node {first} to node {last}"),
        },
        format!("{:.4e}", seen.length)
            .parse()
            .unwrap_or(seen.length),
        unit.unwrap_or_default()
    );
    if let Some(normal) = seen.normal {
        text += &format!(" Its faces have the normal {}.", shown(normal));
    }
    if let Some(growth) = seen.growth {
        text += &format!(
            " In the middle of the front the crack grows along {}.",
            shown(growth)
        );
    }
    text
}

/// What can be said before the start.
pub(crate) struct Before {
    pub analyses: Vec<Possible>,
    pub found: Vec<String>,
    /// Of the elements in the rings; of the whole mesh while there is no front.
    pub regions: BTreeSet<i64>,
}

/// Bytes for each node of the mesh and for each integration point near the front, by the sizes of the
/// arrays. The first number is that of the check of forces.
const FOR_A_NODE: usize = 400;
const FOR_A_POINT: usize = 250;
const FOR_AN_ELEMENT: usize = 1500;
/// Seconds for each element in the rings, measured with 5 processors, and for each byte that is read.
const TIME_OF_ELEMENT: f64 = 3e-5;
const TIME_OF_BYTE: f64 = 2e-9;

pub(crate) fn before(inputs: &Inputs, chosen: &Chosen, asked: &Asked) -> Result<Before, String> {
    let loader = Loader::new(inputs.results, inputs.mesh, &|| false);
    let mut found = Vec::new();
    let mut missing = Missing::default();
    let regions = match Near::find(inputs, chosen, asked) {
        Ok(near) => {
            let places = loader.vectors(&inputs.mesh.points)?;
            if let Err(reasons) = near.crack(&places, asked) {
                reasons.into_iter().for_each(|reason| missing.j.add(reason));
            }
            found.push(about(&near, inputs));
            let steps = &inputs.results.steps;
            let basis = Basis::new(
                inputs,
                &near.regions,
                asked.is_plane_stress,
                Stiffness::Whole,
            );
            let bytes = |step| bytes_of(inputs, basis.as_ref().ok(), near.elements.len(), step);
            let bytes = steps.iter().map(bytes).max();
            found.push(effort(
                inputs,
                near.elements.len(),
                "in the rings",
                bytes.unwrap_or(0),
            ));
            let mut steps = steps.iter();
            if steps.any(|step| inputs.results.erosion_array(step.step).is_some()) {
                found.push(
                    "The run takes out elements. J ends with the step in which one of those in the rings is \
                     eroded. For a crack that grows so, take force and displacement with the crack of each step."
                        .into(),
                );
            }
            near.regions.clone()
        }
        Err(reason) => {
            missing.j.add(reason);
            loader.regions(None)?
        }
    };
    let no_k = match Basis::new(inputs, &regions, asked.is_plane_stress, Stiffness::Whole) {
        Ok(basis) => basis.no_k,
        Err(more) => {
            more.j
                .0
                .into_iter()
                .for_each(|reason| missing.j.add(reason));
            more.k.0.into_iter().next()
        }
    };
    // K needs all that J needs, which is not said twice.
    let k = no_k
        .filter(|_| missing.j.0.is_empty())
        .map(|reason| Possible {
            key: "k",
            name: "K and T-stress",
            missing: vec![reason],
        });
    let j = Possible {
        key: "j",
        name: "J",
        missing: missing.j.0,
    };
    Ok(Before {
        analyses: std::iter::once(j).chain(k).collect(),
        found,
        regions,
    })
}

/// What a step needs, in words. `bytes` are those that it reads.
pub(super) fn effort(inputs: &Inputs, elements: usize, place: &str, bytes: u64) -> String {
    let points = inputs.stress().map_or(1, |stress| stress.points);
    let memory =
        FOR_A_NODE * inputs.mesh.node_count() + elements * (FOR_AN_ELEMENT + FOR_A_POINT * points);
    let time = TIME_OF_ELEMENT * elements as f64 + TIME_OF_BYTE * bytes as f64;
    format!(
        "{elements} elements lie {place}. The work needs about {} of memory and, on a computer that is \
         not busy, about {} for each step.",
        match memory as f64 / 1e9 {
            small if small < 0.1 => "0.1 GB or less".into(),
            size => format!("{size:.1} GB"),
        },
        match time {
            small if small < 1. => "a second or less".into(),
            long => format!("{long:.0} seconds"),
        }
    )
}

/// Bytes that a step reads, about, for so many elements near the front.
pub(super) fn bytes_of(
    inputs: &Inputs,
    basis: Option<&Basis>,
    elements: usize,
    step: &Step,
) -> u64 {
    let Some(basis) = basis else { return 0 };
    let part = elements as f64 / inputs.mesh.element_count().max(1) as f64;
    let of = |name: &str| {
        step.fields
            .get(name)
            .map_or(0, |field| length_of(&field.values))
    };
    let near: u64 = basis.at_points().map(of).sum();
    let whole: u64 = basis.fields().iter().map(|name| of(name)).sum::<u64>() - near;
    let cells = inputs
        .mesh
        .cells
        .iter()
        .map(|cells| length_of(&cells.nodes));
    let eroded = inputs.results.erosion_array(step.step).map_or(0, length_of);
    whole
        + cells.sum::<u64>()
        + length_of(&inputs.mesh.points)
        + eroded
        + (part * near as f64) as u64
}

pub(crate) fn size(
    inputs: &Inputs,
    chosen: &Chosen,
    asked: &Asked,
    steps: &[&Step],
) -> Result<u64, String> {
    let near = Near::find(inputs, chosen, asked)?;
    let basis = Basis::new(
        inputs,
        &near.regions,
        asked.is_plane_stress,
        Stiffness::Whole,
    );
    let bytes = |step: &&Step| bytes_of(inputs, basis.as_ref().ok(), near.elements.len(), step);
    Ok(steps.iter().map(bytes).sum())
}

pub(crate) fn series(
    inputs: &Inputs,
    chosen: &Chosen,
    asked: &Asked,
    steps: &[&Step],
    job: &Job,
) -> Result<Series, String> {
    if asked.is_along && steps.len() != 1 {
        return Err("The values along the front are those of one step. Choose one.".into());
    }
    let near = Near::find(inputs, chosen, asked)?;
    let loader = Loader::new(inputs.results, inputs.mesh, job.is_stopped);
    let places = loader.vectors(&inputs.mesh.points)?;
    let crack = near.crack(&places, asked).map_err(|all| all.join(" "))?;
    let basis = Basis::new(
        inputs,
        &near.regions,
        asked.is_plane_stress,
        Stiffness::Whole,
    )
    .map_err(|all| all.j.0.join(" "))?;
    let mut front = Front {
        inputs,
        near,
        crack,
        places,
        basis,
        loader,
        balance: Balance::new(inputs, job)?,
        rings: asked.rings,
        modes: Vec::new(),
        missing: None,
        special: None,
        doubts: Said::default(),
        notes: Said::default(),
        refused: Said::default(),
    };
    let mut series = Series::new(front.title(), front.columns(asked.is_along));
    let known = complete(inputs.results, steps, &front.basis.fields(), &mut series)?;
    if asked.is_along {
        let step = steps[0];
        (job.tell)(Progress::Start {
            columns: series.columns.clone(),
            steps: 1,
        });
        let found = front.at_step(step.step)?;
        let found = found.ok_or_else(|| front.refused.0[0].text.clone())?;
        series.title += &format!(", along the front in step {}", step.step);
        if let Some(time) = step.time {
            series.note(format!("The step has the time {time}."));
        }
        series.note(
            "Each value is the mean of the rings, smoothed with the two neighbours along the front.",
        );
        series.across = Some(0);
        series.rows = front.rows_along(&found);
        front.explain(&mut series);
        let most = found.largest_j.value.abs();
        let below = found
            .nodes
            .iter()
            .filter(|node| node.value.j < -ROUNDING * most);
        let below: Vec<u64> = below.map(|node| u64::from(node.node)).collect();
        if !below.is_empty() {
            series.explain(negative(&listed(&below).replacen("step", "node", 1)));
        }
        return Ok(series.finish());
    }
    let mut values = Vec::new();
    let of_step = |step: &Step| {
        if !known.contains(&step.step) {
            return Ok(Some(Vec::new()));
        }
        let found = front.at_step(step.step).map_err(Problem::All)?;
        let row = found.as_ref().map(|found| front.row(found));
        values.extend(found.map(|found| {
            let nodes = found.nodes.iter().map(|node| node.value.j);
            let least = nodes.fold(f64::INFINITY, f64::min);
            (step.step, found.value.j, least, found.largest_j.value.abs())
        }));
        Ok(Some(row.unwrap_or_default()))
    };
    let mut series = over_some(
        inputs.results,
        steps,
        series,
        job.is_stopped,
        job.tell,
        of_step,
    )?;
    if values.is_empty() {
        return Err(match front.refused.0.is_empty() {
            true => "Stopped.".into(),
            false => front
                .refused
                .sentences(usize::MAX)
                .collect::<Vec<_>>()
                .join(" "),
        });
    }
    front.explain(&mut series);
    // Rounding around zero is no sign of an error.
    let most = values.iter().fold(0_f64, |most, (.., j)| most.max(*j));
    let is_below = |j: f64| j < -ROUNDING * most;
    let (mut below, mut at_nodes) = (Vec::new(), Vec::new());
    for (step, mean, least, _) in &values {
        if is_below(*mean) {
            below.push(*step);
        } else if is_below(*least) {
            at_nodes.push(*step);
        }
    }
    if !below.is_empty() {
        series.explain(negative(&listed(&below)));
    }
    if !at_nodes.is_empty() {
        series.explain(format!(
            "{} The values along the front in such a step show where.",
            negative(&format!("{} at some nodes of the front", listed(&at_nodes)))
        ));
    }
    Ok(series.finish())
}
