//! What a run does not say and an analysis needs, as questions for the window. A question stays when
//! the user has answered it, and nothing is answered in advance.

use serde::Serialize;
use std::collections::BTreeSet;

use super::inputs::{has_named_units, length_unit_of, quantity_of, Inputs, Known, Measure};
use super::mesh_error::Norm;
use super::question::{Given, Question, Wanted};
use super::units::{self, Kind};
use crate::elements::{is_own_order, Rule};
use crate::view::facts::WORK_DENSITY;
use crate::view::facts::{Analysis, Law, ACCELERATION, DISPLACEMENT, INTERNAL_FORCE, NODAL_MASS};
use crate::view::facts::{PLASTIC_STRAIN, PLASTIC_WORK_DENSITY, QUANTITIES, STRESS, VELOCITY};
use crate::view::index::{Field, Results, Shape};

/// Where the answer belongs in [`Given`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    /// Of everything in the run at once.
    Units,
    Analysis,
    /// The name of the field that is a quantity.
    Field {
        quantity: &'static str,
    },
    /// The unit of a field.
    Unit {
        quantity: &'static str,
        name: String,
    },
    Measure {
        name: String,
    },
    LengthUnit,
    PointOrder,
    /// Goes before the order that the run names.
    CorrectedOrder,
    /// `key` is the constant in [`crate::view::facts::Material`].
    Material {
        region: Option<i64>,
        key: &'static str,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct Ask {
    pub what: What,
    pub label: String,
    /// The value and the words for each. Empty when a number is asked for.
    pub choices: Vec<[String; 2]>,
    /// For a number that has one.
    pub units: Vec<&'static str>,
    /// What the answer is good for.
    pub about: String,
    /// A number that the run says without a unit. The user can take it and add the unit.
    pub said: Option<f64>,
    /// Something that was asked for cannot be computed without an answer.
    pub is_needed: bool,
}

fn same(name: &str) -> [String; 2] {
    [name.into(), name.into()]
}

fn both(value: &str, words: &str) -> [String; 2] {
    [value.into(), words.into()]
}

struct Asking<'a> {
    /// What the run says alone.
    run: Inputs<'a>,
    /// With what the user has said.
    now: &'a Inputs<'a>,
    regions: &'a BTreeSet<i64>,
    /// The constants count where the material is not damaged.
    can_be_damaged: bool,
    all: Vec<Ask>,
}

impl<'a> Asking<'a> {
    fn add(&mut self, ask: Ask) {
        match self.all.iter_mut().find(|known| known.what == ask.what) {
            Some(known) => known.is_needed |= ask.is_needed,
            None => self.all.push(ask),
        }
    }

    /// Find a field, and ask for it and its unit where the run does not name them.
    fn field(
        &mut self,
        quantity: &'static str,
        unit: Option<Kind>,
        needed: bool,
    ) -> Option<Known<'a>> {
        let words = quantity.replace('_', " ");
        let known = self.now.field(quantity).ok();
        if self.run.field(quantity).is_err() {
            let names = self.run.candidates(quantity);
            if !names.is_empty() {
                self.add(Ask {
                    said: None,
                    what: What::Field { quantity },
                    label: format!("Which field is the {words}?"),
                    choices: names.into_iter().map(same).collect(),
                    units: Vec::new(),
                    about: match quantity {
                        WORK_DENSITY => WORK_WORDS,
                        _ => "The run does not name one, or several.",
                    }
                    .into(),
                    is_needed: needed && known.is_none(),
                });
            }
        }
        let known = known?;
        if let Some(kind) = unit.filter(|kind| !units::is_known(*kind, known.field.unit.as_deref()))
        {
            self.add(unit_of(quantity, kind, known.name));
        }
        Some(known)
    }

    fn length_unit(&mut self) {
        if !units::is_known(Kind::Length, self.run.length_unit()) {
            self.add(unit_of_length(self.run.results));
        }
    }

    /// The stress, what it is, and where its points are. `is_worked` when forces do work, which needs
    /// the displacement in any case.
    fn stress(&mut self, is_worked: bool, what: &str) {
        let Some(stress) = self.field(STRESS, Some(Kind::Stress), true) else {
            return;
        };
        let own = stress.field.measure.as_deref().and_then(Measure::read);
        let now = self.now.stress().ok().map(|stress| stress.measure);
        if own.is_none() {
            self.add(Ask {
                is_needed: now.is_none(),
                ..measure_of(stress.name, what)
            });
        }
        let is_moved = now.is_some_and(|measure| measure != Measure::SmallStrain);
        if is_worked || is_moved {
            self.field(DISPLACEMENT, Some(Kind::Displacement), true);
        }
        let points = points_of(&stress);
        let mut orders: Vec<&str> = Vec::new();
        let mut taken: Vec<&str> = Vec::new();
        let mut is_open = false;
        for cells in &self.now.mesh.cells {
            let own = cells.point_order.as_deref();
            let is_known = Rule::name_of(cells.vtk_type, points, own).is_some() && own.is_some();
            // No answer can be right for points of an own table.
            if is_known || is_own_order(own) {
                continue;
            }
            let names: Vec<_> = Rule::names(cells.vtk_type, points).collect();
            if names.len() > 1 {
                let usual = Rule::name_of(cells.vtk_type, points, None);
                taken.extend(usual.filter(|_| own.is_none()));
                is_open |= own.is_none() && usual.is_none();
                orders.extend(names);
            }
        }
        if orders.is_empty() {
            return;
        }
        let about = match &taken[..] {
            _ if is_open => "The run does not name it, and for these elements there is no usual one. A \
                             wrong answer gives wrong moments, which the check of the forces hardly \
                             ever finds."
                .to_string(),
            [] => "Studio does not know the order that the run names.".to_string(),
            [name, ..] => format!(
                "The run does not name it, or not for all elements. The answer counts for those without \
                 a name. Without one Studio takes {name:?}, and gives no force when the check shows that \
                 another order is right."
            ),
        };
        self.add(Ask {
            said: None,
            what: What::PointOrder,
            label: "Order of the integration points".into(),
            choices: orders.into_iter().map(same).collect(),
            units: Vec::new(),
            about,
            is_needed: (is_open || taken.is_empty()) && self.now.stress_for_forces().is_err(),
        });
    }

    /// Whether masses count.
    fn analysis(&mut self, needed: bool, about: &str) -> Option<Analysis> {
        let now = self.now.analysis().ok();
        if self.run.analysis().is_err() {
            self.add(Ask {
                said: None,
                what: What::Analysis,
                label: "Is the run static or dynamic?".into(),
                choices: vec![
                    both("static", "static: masses play no part"),
                    both("dynamic", "dynamic"),
                ],
                units: Vec::new(),
                about: about.into(),
                is_needed: needed && now.is_none(),
            });
        }
        now
    }

    /// The masses, from the run when it has them for all elements.
    fn masses(&mut self, is_whole: bool, needed: bool) {
        if is_whole && self.now.field(NODAL_MASS).is_ok() {
            self.field(NODAL_MASS, Some(Kind::Mass), needed);
            return;
        }
        self.length_unit();
        for region in self.regions {
            let of = BTreeSet::from([*region]);
            let own = self.run.densities(&of).ok();
            let own = own.map(|own| (own[region].value, own[region].unit.map(str::to_string)));
            if matches!(&own, Some((_, unit)) if units::is_known(Kind::Density, unit.as_deref())) {
                continue;
            }
            self.add(Ask {
                units: units::names(Kind::Density).collect(),
                said: own.as_ref().map(|(value, _)| *value),
                about: own.map_or(String::new(), |(value, _)| without_unit(value)),
                is_needed: needed && self.now.densities(&of).is_err(),
                ..self.material(*region, "density", "Density")
            });
        }
    }

    /// A question about the material of a region, for a number without a unit.
    fn material(&self, region: i64, key: &'static str, name: &str) -> Ask {
        let has_regions = self.now.mesh.element_region.is_some();
        let of = match has_regions {
            true => format!(" of {}", self.now.name_of(region)),
            false => String::new(),
        };
        Ask {
            said: None,
            what: What::Material {
                region: has_regions.then_some(region),
                key,
            },
            label: format!("{name}{of}"),
            choices: Vec::new(),
            units: Vec::new(),
            about: String::new(),
            is_needed: false,
        }
    }

    /// The run has a field for a quantity, whether it names it or not.
    fn can_have(&self, quantity: &'static str) -> bool {
        self.now.field(quantity).is_ok() || !self.now.candidates(quantity).is_empty()
    }

    /// The run has the fields for stored energy, whatever its materials are.
    fn can_store(&self) -> bool {
        let is_there = match self.now.stress().map(|stress| stress.measure) {
            Ok(Measure::FirstPiola) => false,
            Ok(Measure::Cauchy) => self.can_have(DISPLACEMENT),
            _ => true,
        };
        is_there && self.can_have(STRESS)
    }

    /// The constants for stored energy, and with `is_worked` what plastic work must know.
    fn laws(&mut self, is_worked: bool) {
        for region in self.regions {
            // A damaged material has no stored energy that follows from the stress, whatever its law is.
            let is_left_out = self.now.has_damage(*region) && !self.can_be_damaged;
            if is_left_out && !(is_worked && self.can_have(PLASTIC_STRAIN)) {
                continue;
            }
            let is_known = |inputs: &Inputs| inputs.law(*region).is_some();
            if !is_known(&self.run) {
                let laws = vec![
                    both("elastic", "linear elastic, isotropic, without damage"),
                    both("von_mises", "the same, with plastic flow after von Mises"),
                    both(
                        "elastic_with_damage",
                        "linear elastic, isotropic, with damage that lowers the stiffness",
                    ),
                    both("other", "another one"),
                ];
                let kind = self.run.kind(*region);
                self.add(Ask {
                    choices: laws,
                    about: kind.map_or(String::new(), |kind| {
                        format!(
                            "The run says {kind:?}. It does not say whether the material has an equation \
                             of state or another yield surface, which would be another law."
                        )
                    }),
                    is_needed: !is_known(self.now),
                    ..self.material(*region, "law", "Law")
                });
            }
            if is_worked && self.now.asks_for_hardening(*region) {
                let answers = vec![
                    both("false", "no, the yield surface only grows"),
                    both("true", "yes, the yield surface moves"),
                ];
                let key = "has_kinematic_hardening";
                self.add(Ask {
                    choices: answers,
                    is_needed: self.now.hardening(*region).is_none(),
                    ..self.material(*region, key, "Kinematic hardening")
                });
            }
            let is_damaged = self.now.law(*region) == Some(&Law::ElasticWithDamage);
            if !(self.now.is_linear(*region) || is_damaged && self.can_be_damaged) {
                continue;
            }
            let of = |inputs: &Inputs| inputs.moduli(*region);
            let (own, now) = (of(&self.run), of(self.now));
            let stress = self.now.field(STRESS).ok().and_then(|stress| stress.unit);
            let has_unit = units::is_known(Kind::Stress, stress);
            if own.0.is_none_or(|(_, unit)| !unit) {
                self.add(Ask {
                    units: units::names(Kind::Modulus).collect(),
                    said: own.0.map(|(value, _)| value),
                    about: own
                        .0
                        .map_or(String::new(), |(value, _)| without_unit(value)),
                    is_needed: now.0.is_none_or(|(_, unit)| has_unit && !unit),
                    ..self.material(*region, "youngs_modulus", "Young's modulus")
                });
            }
            if own.1.is_none() {
                self.add(Ask {
                    is_needed: now.1.is_none(),
                    ..self.material(*region, "poissons_ratio", "Poisson's ratio")
                });
            }
            if !has_unit && now.0.is_some_and(|(_, unit)| unit) {
                for ask in &mut self.all {
                    ask.is_needed |= matches!(
                        ask.what,
                        What::Unit {
                            quantity: STRESS,
                            ..
                        }
                    );
                }
            }
        }
    }
}

fn unit_of(quantity: &'static str, kind: Kind, name: &str) -> Ask {
    let name = name.to_string();
    Ask {
        said: None,
        label: format!("Unit of {name:?} ({})", quantity.replace('_', " ")),
        what: What::Unit { quantity, name },
        choices: units::names(kind).map(same).collect(),
        units: Vec::new(),
        about: NO_UNIT.into(),
        is_needed: false,
    }
}

fn unit_of_length(results: &Results) -> Ask {
    Ask {
        said: None,
        what: What::LengthUnit,
        label: "Unit of length of the mesh".into(),
        choices: units::names(Kind::Length).map(same).collect(),
        units: Vec::new(),
        about: format!("{NO_UNIT}{}", scaled(results)),
        is_needed: false,
    }
}

/// `what` is what a wrong answer spoils, as "the forces are".
fn measure_of(name: &str, what: &str) -> Ask {
    let name = name.to_string();
    Ask {
        said: None,
        label: format!("Which stress is {name:?}?"),
        what: What::Measure { name },
        choices: measures(),
        units: Vec::new(),
        about: format!("With a wrong answer {what} wrong."),
        is_needed: false,
    }
}

/// What one of two compared runs must say about itself, because the other one does.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Needed {
    pub length: bool,
    pub unit: bool,
    pub measure: bool,
}

/// The questions about the units of a run and the measure of a field, for a mesh or a grid.
pub fn about_field(
    results: &Results,
    given: &Given,
    (name, field): (&str, &Field),
    needed: Needed,
) -> Vec<Ask> {
    let quantity = quantity_of(given, name, field);
    let quantity = quantity.and_then(|own| QUANTITIES.into_iter().find(|name| *name == own));
    let mut all = Vec::new();
    if !units::is_known(Kind::Length, length_unit_of(results)) {
        all.push(Ask {
            is_needed: needed.length,
            ..unit_of_length(results)
        });
    }
    let kind = quantity.and_then(|quantity| Some((quantity, units::kind_of(quantity)?)));
    let kind = kind.filter(|(_, kind)| !units::is_known(*kind, field.unit.as_deref()));
    all.extend(kind.map(|(quantity, kind)| Ask {
        is_needed: needed.unit,
        ..unit_of(quantity, kind, name)
    }));
    let measure = field.measure.as_deref().and_then(Measure::read);
    if quantity == Some(STRESS) && measure.is_none() {
        all.push(Ask {
            is_needed: needed.measure,
            ..measure_of(name, "the difference is")
        });
    }
    with_units(all, results, given, |what| {
        matches!(what, What::LengthUnit | What::Unit { .. })
    })
}

/// The units of the whole run as one question, when the run names none. Each unit is asked for alone only
/// when the user wants that, or has answered it.
fn with_units(
    all: Vec<Ask>,
    run: &Results,
    given: &Given,
    is_unit: impl Fn(&What) -> bool,
) -> Vec<Ask> {
    if has_named_units(run) {
        return all;
    }
    let is_answered = |what: &What| match what {
        What::LengthUnit => given.length_unit.is_some(),
        What::Unit { quantity, .. } => {
            (given.fields.get(*quantity)).is_some_and(|field| field.unit.is_some())
        }
        What::Material { region, key } => given.materials.iter().any(|material| {
            let value = match *key {
                "density" => material.density,
                _ => material.youngs_modulus,
            };
            material.region == *region && value.is_some()
        }),
        _ => false,
    };
    let (units, mut rest): (Vec<Ask>, Vec<Ask>) =
        all.into_iter().partition(|ask| is_unit(&ask.what));
    if units.is_empty() {
        return rest;
    }
    let own = units
        .iter()
        .filter(|ask| matches!(ask.what, What::Material { .. }));
    let own: BTreeSet<String> = (own.filter(|ask| !ask.about.is_empty()))
        .map(|ask| format!("{}: {}", ask.label, ask.about))
        .collect();
    let mut choices: Vec<_> = units::systems().collect();
    choices.push(both(units::EACH, "others: ask for each unit"));
    let first = own.into_iter().next().unwrap_or_default();
    let is_each = given.units.as_deref() == Some(units::EACH);
    let ask = Ask {
        said: None,
        what: What::Units,
        label: "Units of the run".into(),
        choices,
        units: Vec::new(),
        about: format!("The run names no unit. {NO_UNIT}{} {first}", scaled(run))
            .trim()
            .into(),
        is_needed: units.iter().any(|ask| ask.is_needed) && given.units.is_none(),
    };
    let kept = units
        .into_iter()
        .filter(|ask| is_each || is_answered(&ask.what));
    rest.splice(0..0, [ask].into_iter().chain(kept));
    rest
}

/// The unit of the mesh file is not that of the run then. A sentence with a space before it, or nothing.
fn scaled(run: &Results) -> String {
    let words = |factor| {
        format!(
            " The run has multiplied the coordinates of its mesh file by {factor}. Give the unit after \
             that: a file in mm times 0.001 is in m."
        )
    };
    match &run.shape {
        Shape::Mesh(mesh) => mesh.scale_factor.map(words).unwrap_or_default(),
        Shape::Grid(_) => String::new(),
    }
}

/// For a constant of the run that counts only with a unit.
fn without_unit(value: f64) -> String {
    format!("The run says {value}, without a unit that Studio knows.")
}

fn points_of(stress: &Known) -> usize {
    stress.field.values.shape.get(1).copied().unwrap_or(0)
}

fn measures() -> Vec<[String; 2]> {
    vec![
        both("small strain", "small strain, on the undeformed body"),
        both("Cauchy", "Cauchy, on the deformed body"),
        both(
            "first Piola-Kirchhoff",
            "first Piola-Kirchhoff, on the undeformed body",
        ),
    ]
}

/// What the run says about its stress, for a user who knows better.
pub fn corrections(inputs: &Inputs, question: &Question) -> Result<Vec<Ask>, String> {
    let nothing = Given::default();
    let run = Inputs::new(inputs.run, &nothing)?;
    let is_of_solver = matches!(question.analysis, Wanted::NodeForce { .. })
        && question.elements.is_none()
        && inputs.field(INTERNAL_FORCE).is_ok();
    let mut all = Vec::new();
    if is_of_solver {
        return Ok(all);
    }
    if let Ok(stress) = run.stress().map(|stress| stress.known) {
        let name = stress.name.to_string();
        let own = stress.field.measure.as_deref().unwrap_or_default();
        all.push(Ask {
            said: None,
            label: format!("Which stress is {name:?} really?"),
            what: What::Measure { name },
            choices: measures(),
            units: Vec::new(),
            about: format!("The run says {own:?}. Answer only when that is wrong."),
            is_needed: false,
        });
    }
    let points = inputs.field(STRESS).map_or(0, |stress| points_of(&stress));
    let (mut said, mut orders) = (BTreeSet::new(), BTreeSet::new());
    for cells in &inputs.mesh.cells {
        let names: Vec<_> = Rule::names(cells.vtk_type, points).collect();
        let own = cells.point_order.as_deref();
        if let Some(own) = own.filter(|own| names.len() > 1 && names.contains(own)) {
            said.insert(format!("{own:?}"));
            orders.extend(names);
        }
    }
    if !orders.is_empty() {
        let said: Vec<_> = said.into_iter().collect();
        all.push(Ask {
            said: None,
            what: What::CorrectedOrder,
            label: "What is the order of the integration points really?".into(),
            choices: orders.into_iter().map(same).collect(),
            units: Vec::new(),
            about: format!(
                "The run says {}. Answer only when that is wrong. The answer counts for all elements.",
                said.join(" and ")
            ),
            is_needed: false,
        });
    }
    // The strain of the run can show that they are wrong.
    if let Some(own) = run
        .length_unit()
        .filter(|unit| units::is_known(Kind::Length, Some(unit)))
    {
        all.push(Ask {
            said: None,
            what: What::LengthUnit,
            label: "What is the unit of length of the mesh really?".into(),
            choices: units::names(Kind::Length).map(same).collect(),
            units: Vec::new(),
            about: format!("The run says {own:?}. Answer only when that is wrong."),
            is_needed: false,
        });
    }
    let displacement = inputs.field(DISPLACEMENT).ok();
    let own = displacement.and_then(|known| Some((known.name, known.field.unit.as_deref()?)));
    let is_known = |unit: &str| units::is_known(Kind::Displacement, Some(unit));
    if let Some((name, own)) = own.filter(|(_, unit)| is_known(unit)) {
        all.push(Ask {
            said: None,
            what: What::Unit {
                quantity: DISPLACEMENT,
                name: name.into(),
            },
            label: format!("What is the unit of {name:?} really?"),
            choices: units::names(Kind::Displacement).map(same).collect(),
            units: Vec::new(),
            about: format!("The run says {own:?}. Answer only when that is wrong."),
            is_needed: false,
        });
    }
    Ok(all)
}

const WORK_WORDS: &str = "The run does not name one. It is the work of the stress since the start, elastic \
    and plastic, for each volume of the body before the displacement. A linear elastic material does not \
    need it.";
const NO_UNIT: &str = "Without it the numbers have no unit, or cannot be put together.";

/// For a table of the solver, which has no units of its own, see [`Inputs::unit_of_table`].
pub fn units_of_table(inputs: &Inputs) -> Result<Vec<Ask>, String> {
    let nothing = Given::default();
    let mut asking = Asking {
        run: Inputs::new(inputs.run, &nothing)?,
        now: inputs,
        regions: &BTreeSet::new(),
        can_be_damaged: false,
        all: Vec::new(),
    };
    asking.length_unit();
    if inputs.field(STRESS).is_ok() {
        asking.field(STRESS, Some(Kind::Stress), false);
    }
    let is_unit = |what: &What| matches!(what, What::LengthUnit | What::Unit { .. });
    Ok(with_units(
        asking.all,
        inputs.results,
        inputs.given(),
        is_unit,
    ))
}

/// `regions` are those of the chosen elements, and `is_whole` when all count.
pub fn asks(
    inputs: &Inputs,
    question: &Question,
    regions: &BTreeSet<i64>,
    is_whole: bool,
) -> Result<Vec<Ask>, String> {
    let nothing = Given::default();
    let mut asking = Asking {
        run: Inputs::new(inputs.run, &nothing)?,
        now: inputs,
        regions,
        can_be_damaged: matches!(question.analysis, Wanted::FarCrack(_)),
        all: Vec::new(),
    };
    asking.length_unit();
    match question.analysis {
        Wanted::NodeForce { .. } if is_whole && inputs.field(INTERNAL_FORCE).is_ok() => {
            asking.field(INTERNAL_FORCE, Some(Kind::Force), true);
            of_nodes(&mut asking, is_whole);
        }
        Wanted::NodeForce { .. } => {
            asking.stress(false, "the forces are");
            of_nodes(&mut asking, is_whole);
        }
        Wanted::PlaneForce { .. } => {
            asking.stress(false, "the forces are");
            let about = "Without it nobody can check whether the forces balance.";
            if asking.analysis(false, about) == Some(Analysis::Dynamic) {
                asking.field(ACCELERATION, Some(Kind::Acceleration), false);
                asking.masses(true, false);
            }
        }
        Wanted::Energies { by_region, .. } => {
            asking.stress(true, "the energies are");
            let about =
                "A static run has no kinetic energy. The work of forces, and the check of them, \
                need it too.";
            let analysis = asking.analysis(question.nodes.is_some(), about);
            if analysis == Some(Analysis::Dynamic) {
                let is_moving = asking.can_have(VELOCITY);
                let is_pushed = question.nodes.is_some() && asking.can_have(ACCELERATION);
                asking.field(VELOCITY, Some(Kind::Velocity), true);
                asking.field(
                    ACCELERATION,
                    Some(Kind::Acceleration),
                    question.nodes.is_some(),
                );
                asking.masses(is_whole && !by_region, is_moving || is_pushed);
            }
            if asking.can_store() {
                asking.laws(true);
            }
            if inputs.field(PLASTIC_STRAIN).is_ok() || inputs.is_plastic(regions) {
                asking.field(PLASTIC_STRAIN, None, true);
            }
            // Nobody needs them here, so a field without a name is no question.
            for quantity in [WORK_DENSITY, PLASTIC_WORK_DENSITY] {
                if inputs.field(quantity).is_ok() {
                    asking.field(quantity, Some(Kind::WorkDensity), false);
                }
            }
        }
        Wanted::MeshError { norm } => {
            asking.stress(false, "the error is");
            if norm == Norm::Energy {
                asking.laws(false);
            }
        }
        Wanted::SolverEnergies | Wanted::SolverForce { .. } => {}
        Wanted::SharpCrack(_) | Wanted::FarCrack(_) => {
            asking.stress(true, "J and K are");
            let about = "J needs the inertia of a run that moves.";
            if asking.analysis(true, about) == Some(Analysis::Dynamic) {
                asking.field(ACCELERATION, Some(Kind::Acceleration), true);
                if asking.can_be_damaged {
                    asking.field(VELOCITY, Some(Kind::Velocity), false);
                }
                asking.masses(false, true);
            }
            asking.laws(false);
            // The stress of an elastic material gives its energy, so nobody needs it there.
            if !inputs.gives_its_energy(regions, asking.can_be_damaged) {
                let has_constants = match asking.can_be_damaged {
                    true => inputs.elastic_where_whole(regions).is_ok(),
                    false => inputs.elastic(regions).is_ok(),
                };
                asking.field(WORK_DENSITY, Some(Kind::WorkDensity), !has_constants);
            }
            if inputs.field(PLASTIC_STRAIN).is_ok() || inputs.is_plastic(regions) {
                asking.field(PLASTIC_STRAIN, None, true);
            }
        }
    }
    let Asking { all, run, .. } = asking;
    let is_unit = |what: &What| match what {
        What::LengthUnit | What::Unit { .. } => true,
        What::Material { region, key } => {
            let region = region.unwrap_or(0);
            match *key {
                "density" => run.densities(&BTreeSet::from([region])).is_ok(),
                "youngs_modulus" => run.moduli(region).0.is_some(),
                _ => false,
            }
        }
        _ => false,
    };
    Ok(with_units(all, run.results, inputs.given(), is_unit))
}

fn of_nodes(asking: &mut Asking, is_whole: bool) {
    let about = "In a dynamic run mass times acceleration is part of a force on nodes.";
    if asking.analysis(true, about) == Some(Analysis::Dynamic) {
        asking.field(ACCELERATION, Some(Kind::Acceleration), true);
        let is_pushed = asking.can_have(ACCELERATION);
        asking.masses(is_whole, is_pushed);
    }
}
